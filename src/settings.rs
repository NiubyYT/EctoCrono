//! Ventana de configuración (controles nativos de Windows). Los cambios se aplican al momento
//! y se guardan al cerrar.

use crate::config::{self, Kind, TimerCfg};
use crate::util::{from_w, w};
use crate::{Run, with};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "EctoCronoSettings";
const CLIENT_W: i32 = 660;
const CLIENT_H: i32 = 584;

const IDC_LIST: i32 = 100;
const IDC_ADD: i32 = 101;
const IDC_DEL: i32 = 102;
const IDC_UP: i32 = 103;
const IDC_DOWN: i32 = 104;
const IDC_DEFAULTS: i32 = 105;
const IDC_NAME: i32 = 110;
const IDC_KIND: i32 = 111;
const IDC_DUR: i32 = 112;
const IDC_WARN: i32 = 113;
const IDC_MARKS: i32 = 114;
const IDC_COLOR: i32 = 115;
const IDC_SWATCH: i32 = 116;
const IDC_KSTART: i32 = 117;
const IDC_KSTOP: i32 = 118;
const IDC_SOUND: i32 = 119;
const IDC_CHAIN: i32 = 120;
const IDC_TEST: i32 = 121;
const IDC_SCALE: i32 = 130;
const IDC_BG: i32 = 131;
const IDC_FONT: i32 = 132;
const IDC_ONLYACT: i32 = 133;
const IDC_TENTHS: i32 = 134;
const IDC_HIDECAP: i32 = 135;
const IDC_STARTUP: i32 = 136;
const IDC_KTOGGLE: i32 = 137;
const IDC_KSTOPALL: i32 = 138;
const IDC_EDITMODE: i32 = 139;
const IDC_CLOSE: i32 = 150;
const IDC_HELP: i32 = 151;
const IDC_STATIC: i32 = -1;

const TIMER_CTLS: [i32; 13] = [
    IDC_NAME, IDC_KIND, IDC_DUR, IDC_WARN, IDC_MARKS, IDC_COLOR, IDC_KSTART, IDC_KSTOP, IDC_SOUND, IDC_CHAIN, IDC_TEST, IDC_DEL, IDC_SWATCH,
];

struct Ctl {
    h: HWND,
    x: i32,
    y: i32,
    w: i32,
    hh: i32,
}

thread_local! {
    static WND: Cell<HWND> = const { Cell::new(null_mut()) };
    static CTLS: RefCell<Vec<Ctl>> = const { RefCell::new(vec![]) };
    static DPI: Cell<u32> = const { Cell::new(96) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    static SEL: Cell<i32> = const { Cell::new(0) };
    static LOADING: Cell<bool> = const { Cell::new(false) };
    static SWATCH: Cell<HBRUSH> = const { Cell::new(null_mut()) };
    static CUSTOM: RefCell<[u32; 16]> = const { RefCell::new([0x00FFFFFF; 16]) };
}

pub fn hwnd() -> HWND {
    WND.with(|c| c.get())
}

fn sc(v: i32) -> i32 {
    v * DPI.with(|d| d.get()) as i32 / 96
}

fn item(id: i32) -> HWND {
    unsafe { GetDlgItem(hwnd(), id) }
}

fn send(id: i32, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe { SendMessageW(item(id), msg, wp, lp) }
}

fn loading(on: bool) {
    LOADING.with(|l| l.set(on));
}

fn is_loading() -> bool {
    LOADING.with(|l| l.get())
}

fn add(cls: &str, text: &str, style: u32, id: i32, x: i32, y: i32, cw: i32, ch: i32, ex: u32) -> HWND {
    let (c, t) = (w(cls), w(text));
    let h = unsafe {
        CreateWindowExW(
            ex,
            c.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            sc(x),
            sc(y),
            sc(cw),
            sc(ch),
            hwnd(),
            id as isize as HMENU,
            crate::hinstance(),
            null(),
        )
    };
    CTLS.with(|v| v.borrow_mut().push(Ctl { h, x, y, w: cw, hh: ch }));
    h
}

fn label(text: &str, x: i32, y: i32, cw: i32) {
    add("STATIC", text, 0 /* SS_LEFT */, IDC_STATIC, x, y + 4, cw, 20, 0);
}

fn edit(id: i32, x: i32, y: i32, cw: i32, extra: u32) {
    add("EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32 | extra, id, x, y, cw, 24, WS_EX_CLIENTEDGE);
}

fn button(text: &str, id: i32, x: i32, y: i32, cw: i32) {
    add("BUTTON", text, WS_TABSTOP | BS_PUSHBUTTON as u32, id, x, y, cw, 26, 0);
}

fn check(text: &str, id: i32, x: i32, y: i32, cw: i32) {
    add("BUTTON", text, WS_TABSTOP | BS_AUTOCHECKBOX as u32, id, x, y, cw, 24, 0);
}

fn group(text: &str, x: i32, y: i32, cw: i32, ch: i32) {
    add("BUTTON", text, BS_GROUPBOX as u32, IDC_STATIC, x, y, cw, ch, 0);
}

fn hotkey(id: i32, x: i32, y: i32, cw: i32) {
    add("msctls_hotkey32", "", WS_TABSTOP, id, x, y, cw, 24, WS_EX_CLIENTEDGE);
}

fn combo(id: i32, x: i32, y: i32, cw: i32) {
    add("COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, id, x, y, cw, 220, 0);
}

fn create_controls() {
    group("Temporizadores", 12, 8, 190, 364);
    add("LISTBOX", "", WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32, IDC_LIST, 24, 30, 166, 196, WS_EX_CLIENTEDGE);
    button("Agregar", IDC_ADD, 24, 234, 80);
    button("Quitar", IDC_DEL, 110, 234, 80);
    button("Subir", IDC_UP, 24, 266, 80);
    button("Bajar", IDC_DOWN, 110, 266, 80);
    button("Restaurar predeterminados", IDC_DEFAULTS, 24, 298, 166);

    group("Temporizador seleccionado", 214, 8, 434, 364);
    let (lx, cx, cw) = (226, 380, 256);
    label("Nombre", lx, 32, 150);
    edit(IDC_NAME, cx, 32, cw, 0);
    label("Tipo", lx, 64, 150);
    combo(IDC_KIND, cx, 64, cw);
    label("Duración (segundos)", lx, 96, 150);
    edit(IDC_DUR, cx, 96, 80, ES_NUMBER as u32);
    label("Avisar al faltar (s)", lx, 128, 150);
    edit(IDC_WARN, cx, 128, 80, ES_NUMBER as u32);
    label("Marcas (segundos=texto)", lx, 160, 150);
    edit(IDC_MARKS, cx, 160, cw, 0);
    label("Color", lx, 192, 150);
    add("STATIC", "", 0x100 /* SS_NOTIFY */, IDC_SWATCH, cx, 192, 36, 24, WS_EX_CLIENTEDGE);
    button("Elegir color…", IDC_COLOR, cx + 46, 191, 120);
    label("Tecla iniciar / reiniciar", lx, 224, 150);
    hotkey(IDC_KSTART, cx, 224, 150);
    label("Tecla detener", lx, 256, 150);
    hotkey(IDC_KSTOP, cx, 256, 150);
    label("Al detener o terminar, iniciar", lx, 288, 152);
    combo(IDC_CHAIN, cx, 288, cw);
    check("Sonido en marcas y al terminar", IDC_SOUND, lx, 324, 260);
    button("Probar", IDC_TEST, cx + cw - 90, 323, 90);

    group("General", 12, 380, 636, 150);
    label("Tamaño (%)", 24, 404, 124);
    edit(IDC_SCALE, 150, 404, 80, ES_NUMBER as u32);
    label("Opacidad fondo %", 24, 436, 124);
    edit(IDC_BG, 150, 436, 80, ES_NUMBER as u32);
    label("Fuente", 24, 468, 124);
    edit(IDC_FONT, 150, 468, 80, 0);
    label("Mostrar / ocultar", 260, 404, 120);
    hotkey(IDC_KTOGGLE, 384, 404, 150);
    label("Detener todos", 260, 436, 120);
    hotkey(IDC_KSTOPALL, 384, 436, 150);
    button("Mover en pantalla", IDC_EDITMODE, 260, 467, 274);
    check("Solo los activos", IDC_ONLYACT, 24, 500, 130);
    check("Décimas", IDC_TENTHS, 160, 500, 90);
    check("Ocultar de capturas (OBS)", IDC_HIDECAP, 260, 500, 190);
    check("Iniciar con Windows", IDC_STARTUP, 460, 500, 180);

    button("Ayuda y novedades", IDC_HELP, 12, 546, 150);
    button("Cerrar", IDC_CLOSE, 548, 546, 100);

    let kinds = ["Cronómetro (cuenta hacia arriba)", "Cuenta regresiva"];
    for k in kinds {
        let t = w(k);
        send(IDC_KIND, CB_ADDSTRING, 0, t.as_ptr() as isize);
    }
    let cue = w("60=Demon, 90=Normal, 180=Spirit");
    send(IDC_MARKS, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
    let cue = w("Segoe UI");
    send(IDC_FONT, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);

}

fn apply_font() {
    unsafe {
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, ncm.cbSize, &mut ncm as *mut _ as *mut _, 0, DPI.with(|d| d.get()));
        let f = CreateFontIndirectW(&ncm.lfMessageFont);
        let old = FONT.with(|c| c.replace(f));
        CTLS.with(|v| {
            for c in v.borrow().iter() {
                SendMessageW(c.h, WM_SETFONT, f as usize, 1);
            }
        });
        if !old.is_null() {
            DeleteObject(old);
        }
    }
}

fn relayout() {
    CTLS.with(|v| {
        for c in v.borrow().iter() {
            unsafe { MoveWindow(c.h, sc(c.x), sc(c.y), sc(c.w), sc(c.hh), 1) };
        }
    });
    apply_font();
}

fn get_text(id: i32) -> String {
    let mut buf = vec![0u16; 512];
    unsafe { GetWindowTextW(item(id), buf.as_mut_ptr(), buf.len() as i32) };
    from_w(&buf)
}

fn set_text(id: i32, s: &str) {
    let t = w(s);
    unsafe { SetWindowTextW(item(id), t.as_ptr()) };
}

fn get_int(id: i32) -> Option<u32> {
    let mut ok = 0;
    let v = unsafe { GetDlgItemInt(hwnd(), id, &mut ok, 0) };
    (ok != 0).then_some(v)
}

fn set_int(id: i32, v: u32) {
    unsafe { SetDlgItemInt(hwnd(), id, v, 0) };
}

fn checked(id: i32) -> bool {
    send(id, BM_GETCHECK, 0, 0) == BST_CHECKED as isize
}

fn set_check(id: i32, on: bool) {
    send(id, BM_SETCHECK, if on { BST_CHECKED } else { BST_UNCHECKED } as usize, 0);
}

fn get_hk(id: i32) -> u16 {
    (send(id, HKM_GETHOTKEY, 0, 0) & 0xFFFF) as u16
}

fn set_hk(id: i32, k: u16) {
    send(id, HKM_SETHOTKEY, k as usize, 0);
}

fn sel() -> i32 {
    SEL.with(|s| s.get())
}

fn set_sel(i: i32) {
    SEL.with(|s| s.set(i));
}

fn list_label(t: &TimerCfg) -> String {
    if t.name.trim().is_empty() { "(sin nombre)".into() } else { t.name.clone() }
}

fn fill_list() {
    let names: Vec<String> = with(|a| a.cfg.timers.iter().map(list_label).collect());
    loading(true);
    send(IDC_LIST, LB_RESETCONTENT, 0, 0);
    for n in &names {
        let t = w(n);
        send(IDC_LIST, LB_ADDSTRING, 0, t.as_ptr() as isize);
    }
    let s = sel().min(names.len() as i32 - 1).max(if names.is_empty() { -1 } else { 0 });
    set_sel(s);
    send(IDC_LIST, LB_SETCURSEL, s as usize, 0);
    loading(false);
    load_timer();
}

fn load_timer() {
    let s = sel();
    let data = with(|a| {
        let names: Vec<String> = a.cfg.timers.iter().map(list_label).collect();
        a.cfg.timers.get(s.max(0) as usize).filter(|_| s >= 0).cloned().map(|t| (t, names))
    });
    for id in TIMER_CTLS {
        unsafe { EnableWindow(item(id), data.is_some() as i32) };
    }
    let Some((t, names)) = data else { return };
    loading(true);
    set_text(IDC_NAME, &t.name);
    send(IDC_KIND, CB_SETCURSEL, if t.kind == Kind::Down { 1 } else { 0 }, 0);
    set_int(IDC_DUR, t.duration);
    set_int(IDC_WARN, t.warn);
    set_text(IDC_MARKS, &config::marks_to_string(&t.marks));
    set_hk(IDC_KSTART, t.key_start);
    set_hk(IDC_KSTOP, t.key_stop);
    set_check(IDC_SOUND, t.sound);
    send(IDC_CHAIN, CB_RESETCONTENT, 0, 0);
    let none = w("(ninguno)");
    send(IDC_CHAIN, CB_ADDSTRING, 0, none.as_ptr() as isize);
    for (j, n) in names.iter().enumerate() {
        let label = if j as i32 == s { format!("{n} (este mismo: no)") } else { n.clone() };
        let l = w(&label);
        send(IDC_CHAIN, CB_ADDSTRING, 0, l.as_ptr() as isize);
    }
    let ch = if t.chain >= 0 && t.chain != s && (t.chain as usize) < names.len() { t.chain + 1 } else { 0 };
    send(IDC_CHAIN, CB_SETCURSEL, ch as usize, 0);
    loading(false);
    update_kind_enable();
    unsafe { InvalidateRect(item(IDC_SWATCH), null(), 1) };
}

fn update_kind_enable() {
    let down = send(IDC_KIND, CB_GETCURSEL, 0, 0) == 1;
    unsafe {
        EnableWindow(item(IDC_DUR), down as i32);
        EnableWindow(item(IDC_WARN), down as i32);
        EnableWindow(item(IDC_MARKS), (!down) as i32);
    }
}

fn load_general() {
    let c = with(|a| a.cfg.clone());
    let edit = with(|a| a.edit);
    loading(true);
    set_int(IDC_SCALE, c.scale);
    set_int(IDC_BG, c.bg);
    set_text(IDC_FONT, &c.font);
    set_check(IDC_ONLYACT, c.only_active);
    set_check(IDC_TENTHS, c.tenths);
    set_check(IDC_HIDECAP, c.hide_capture);
    set_check(IDC_STARTUP, startup_enabled());
    set_hk(IDC_KTOGGLE, c.key_toggle);
    set_hk(IDC_KSTOPALL, c.key_stop_all);
    loading(false);
    set_edit_text(edit);
}

fn set_edit_text(edit: bool) {
    set_text(IDC_EDITMODE, if edit { "Listo: bloquear (deja pasar los clics)" } else { "Mover en pantalla" });
}

/// Lee los campos del temporizador seleccionado y los aplica.
fn commit_timer() {
    let s = sel();
    if is_loading() || s < 0 {
        return;
    }
    let name = get_text(IDC_NAME);
    let kind = if send(IDC_KIND, CB_GETCURSEL, 0, 0) == 1 { Kind::Down } else { Kind::Up };
    let dur = get_int(IDC_DUR);
    let warn = get_int(IDC_WARN);
    let marks = config::marks_from_string(&get_text(IDC_MARKS));
    let (ks, kp) = (get_hk(IDC_KSTART), get_hk(IDC_KSTOP));
    let sound = checked(IDC_SOUND);
    let chain = send(IDC_CHAIN, CB_GETCURSEL, 0, 0) as i32 - 1;
    with(|a| {
        let Some(t) = a.cfg.timers.get_mut(s as usize) else { return };
        if t.kind != kind {
            a.run[s as usize] = Run::default();
        }
        t.name = name;
        t.kind = kind;
        if let Some(d) = dur {
            t.duration = d.min(24 * 3600);
        }
        if let Some(v) = warn {
            t.warn = v;
        }
        t.marks = marks;
        t.key_start = ks;
        t.key_stop = kp;
        t.sound = sound;
        t.chain = if chain == s { -1 } else { chain.max(-1) };
    });
    crate::timers_changed();
}

fn commit_general() {
    if is_loading() {
        return;
    }
    let scale = get_int(IDC_SCALE);
    let bg = get_int(IDC_BG);
    let font = get_text(IDC_FONT);
    let (oa, te, hc) = (checked(IDC_ONLYACT), checked(IDC_TENTHS), checked(IDC_HIDECAP));
    let (kt, ks) = (get_hk(IDC_KTOGGLE), get_hk(IDC_KSTOPALL));
    with(|a| {
        let c = &mut a.cfg;
        if let Some(v) = scale.filter(|v| *v >= 50) {
            c.scale = v.min(400);
        }
        if let Some(v) = bg {
            c.bg = v.min(100);
        }
        c.font = if font.trim().is_empty() { "Segoe UI".into() } else { font.trim().to_string() };
        c.only_active = oa;
        c.tenths = te;
        c.hide_capture = hc;
        c.key_toggle = kt;
        c.key_stop_all = ks;
    });
    crate::timers_changed();
}

/// Lo llama el overlay al cambiar el tamaño con la rueda.
pub fn sync_general() {
    if hwnd().is_null() {
        return;
    }
    let scale = with(|a| a.cfg.scale);
    loading(true);
    set_int(IDC_SCALE, scale);
    loading(false);
}

pub fn sync_edit_button() {
    if !hwnd().is_null() {
        set_edit_text(with(|a| a.edit));
    }
}

fn erase_timer(idx: usize) {
    with(|a| {
        a.cfg.timers.remove(idx);
        a.run.remove(idx);
        for t in a.cfg.timers.iter_mut() {
            if t.chain == idx as i32 {
                t.chain = -1;
            } else if t.chain > idx as i32 {
                t.chain -= 1;
            }
        }
    });
}

fn swap_timers(i: usize, j: usize) {
    with(|a| {
        a.cfg.timers.swap(i, j);
        a.run.swap(i, j);
        for t in a.cfg.timers.iter_mut() {
            if t.chain == i as i32 {
                t.chain = j as i32;
            } else if t.chain == j as i32 {
                t.chain = i as i32;
            }
        }
    });
}

fn pick_color() {
    let s = sel();
    let Some(cur) = with(|a| a.cfg.timers.get(s.max(0) as usize).map(|t| t.color)) else { return };
    let to_ref = |rgb: u32| ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF);
    let picked = CUSTOM.with(|c| unsafe {
        let mut c = c.borrow_mut();
        let mut cc: CHOOSECOLORW = std::mem::zeroed();
        cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = hwnd();
        cc.rgbResult = to_ref(cur);
        cc.lpCustColors = c.as_mut_ptr();
        cc.Flags = CC_RGBINIT | CC_FULLOPEN;
        (ChooseColorW(&mut cc) != 0).then_some(to_ref(cc.rgbResult))
    });
    if let Some(rgb) = picked {
        with(|a| {
            if let Some(t) = a.cfg.timers.get_mut(s as usize) {
                t.color = rgb;
            }
        });
        unsafe { InvalidateRect(item(IDC_SWATCH), null(), 1) };
        crate::timers_changed();
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn startup_enabled() -> bool {
    let (k, v) = (w(RUN_KEY), w(crate::APP_NAME));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as *mut _, &mut size) == ERROR_SUCCESS }
}

fn startup_set(on: bool) {
    let (k, v) = (w(RUN_KEY), w(crate::APP_NAME));
    unsafe {
        if on {
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let data = w(&format!("\"{exe}\""));
            RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), REG_SZ, data.as_ptr() as *const _, (data.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr());
        }
    }
}

fn on_command(id: i32, code: u32) {
    match id {
        IDC_LIST if code == LBN_SELCHANGE => {
            commit_timer();
            set_sel(send(IDC_LIST, LB_GETCURSEL, 0, 0) as i32);
            load_timer();
        }
        IDC_ADD => {
            commit_timer();
            let n = with(|a| {
                a.cfg.timers.push(TimerCfg::default());
                a.run.push(Run::default());
                a.cfg.timers.len() as i32
            });
            set_sel(n - 1);
            crate::timers_changed();
            fill_list();
            unsafe {
                SetFocus(item(IDC_NAME));
                SendMessageW(item(IDC_NAME), EM_SETSEL, 0, -1);
            }
        }
        IDC_DEL => {
            let s = sel();
            if s >= 0 && with(|a| (s as usize) < a.cfg.timers.len()) {
                erase_timer(s as usize);
                set_sel(s - 1);
                crate::timers_changed();
                fill_list();
            }
        }
        IDC_UP | IDC_DOWN => {
            commit_timer();
            let s = sel();
            let len = with(|a| a.cfg.timers.len()) as i32;
            let t = if id == IDC_UP { s - 1 } else { s + 1 };
            if s >= 0 && t >= 0 && t < len {
                swap_timers(s as usize, t as usize);
                set_sel(t);
                crate::timers_changed();
                fill_list();
            }
        }
        IDC_DEFAULTS => {
            let (txt, cap) = (w("¿Reemplazar todos los temporizadores por los predeterminados de Phasmophobia?"), w("EctoCrono"));
            if unsafe { MessageBoxW(hwnd(), txt.as_ptr(), cap.as_ptr(), MB_YESNO | MB_ICONQUESTION) } == IDYES {
                with(|a| {
                    a.cfg.timers = config::default_timers();
                    a.run = vec![Run::default(); a.cfg.timers.len()];
                });
                set_sel(0);
                crate::timers_changed();
                fill_list();
            }
        }
        IDC_NAME if code == EN_CHANGE => {
            commit_timer();
            let s = sel();
            if s >= 0 && !is_loading() {
                let label = with(|a| a.cfg.timers.get(s as usize).map(list_label)).unwrap_or_default();
                let t = w(&label);
                loading(true);
                send(IDC_LIST, LB_DELETESTRING, s as usize, 0);
                send(IDC_LIST, LB_INSERTSTRING, s as usize, t.as_ptr() as isize);
                send(IDC_LIST, LB_SETCURSEL, s as usize, 0);
                loading(false);
            }
        }
        IDC_DUR | IDC_WARN | IDC_MARKS | IDC_KSTART | IDC_KSTOP if code == EN_CHANGE => commit_timer(),
        IDC_KIND if code == CBN_SELCHANGE => {
            commit_timer();
            update_kind_enable();
        }
        IDC_CHAIN if code == CBN_SELCHANGE => commit_timer(),
        IDC_SOUND if code == BN_CLICKED => commit_timer(),
        IDC_COLOR | IDC_SWATCH if code == BN_CLICKED || code == STN_CLICKED => pick_color(),
        IDC_TEST => {
            commit_timer();
            if sel() >= 0 {
                crate::timer_start(sel() as usize);
            }
        }
        IDC_SCALE | IDC_BG | IDC_FONT | IDC_KTOGGLE | IDC_KSTOPALL if code == EN_CHANGE => commit_general(),
        IDC_ONLYACT | IDC_TENTHS | IDC_HIDECAP if code == BN_CLICKED => commit_general(),
        IDC_STARTUP if code == BN_CLICKED => startup_set(checked(IDC_STARTUP)),
        IDC_EDITMODE => {
            let e = with(|a| a.edit);
            crate::set_edit(!e);
        }
        IDC_HELP => crate::open_url(crate::REPO_URL),
        IDC_CLOSE | 2 /* IDCANCEL: Esc */ => unsafe {
            SendMessageW(hwnd(), WM_CLOSE, 0, 0);
        },
        _ => {}
    }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            if !is_loading() {
                on_command((wp & 0xFFFF) as i32, ((wp >> 16) & 0xFFFF) as u32);
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let ctl = lp as HWND;
            let hdc = wp as HDC;
            if ctl == item(IDC_SWATCH) {
                let s = sel();
                let rgb = with(|a| a.cfg.timers.get(s.max(0) as usize).map(|t| t.color)).unwrap_or(0x808080);
                let cref = ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF);
                let b = unsafe { CreateSolidBrush(cref) };
                let old = SWATCH.with(|c| c.replace(b));
                if !old.is_null() {
                    unsafe { DeleteObject(old) };
                }
                return b as LRESULT;
            }
            let mut cls = [0u16; 16];
            unsafe { GetClassNameW(ctl, cls.as_mut_ptr(), 16) };
            if from_w(&cls).eq_ignore_ascii_case("edit") {
                return unsafe { DefWindowProcW(h, m, wp, lp) };
            }
            unsafe {
                SetBkMode(hdc, TRANSPARENT as i32);
                GetSysColorBrush(COLOR_WINDOW) as LRESULT
            }
        }
        WM_DPICHANGED => {
            DPI.with(|d| d.set(((wp >> 16) & 0xFFFF) as u32));
            let r = unsafe { &*(lp as *const RECT) };
            unsafe { SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            relayout();
            0
        }
        WM_CLOSE => {
            commit_timer();
            commit_general();
            crate::save_config();
            unsafe { DestroyWindow(h) };
            0
        }
        WM_DESTROY => {
            WND.with(|c| c.set(null_mut()));
            CTLS.with(|v| v.borrow_mut().clear());
            for cell in [&FONT, &SWATCH] {
                let o = cell.with(|c| c.replace(null_mut()));
                if !o.is_null() {
                    unsafe { DeleteObject(o) };
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

pub fn open() {
    unsafe {
        let existing = hwnd();
        if !existing.is_null() {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        let hinst = crate::hinstance();
        let cls = w(CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc_);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
        wc.lpszClassName = cls.as_ptr();
        wc.hIcon = LoadIconW(hinst, 1 as _);
        RegisterClassExW(&wc); // si ya existe, falla sin problema

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let title = w(&format!("EctoCrono {}: configuración", crate::VERSION));
        let h = CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, null_mut(), null_mut(), hinst, null());
        if h.is_null() {
            return;
        }
        WND.with(|c| c.set(h));

        // Tamaño y posición según el monitor donde está el mouse.
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        DPI.with(|d| d.set(dx.max(96)));
        let mut r = RECT { left: 0, top: 0, right: sc(CLIENT_W), bottom: sc(CLIENT_H) };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dx.max(96));
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let wa = mi.rcWork;
        let x = wa.left + ((wa.right - wa.left) - ww) / 2;
        let y = wa.top + ((wa.bottom - wa.top) - wh) / 2;
        SetWindowPos(h, null_mut(), x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);
        // Si Windows lo puso en otro DPI, recalcula.
        DPI.with(|d| d.set(GetDpiForWindow(h).max(96)));

        loading(true);
        create_controls();
        apply_font();
        loading(false);
        let n = with(|a| a.cfg.timers.len()) as i32;
        set_sel(sel().clamp(if n > 0 { 0 } else { -1 }, n - 1));
        fill_list();
        load_general();
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
    }
}
