//! EctoCrono: cronómetro superpuesto para Phasmophobia.
//!
//! - Ventana superpuesta transparente a los clics (no estorba al juego).
//! - Ícono en la bandeja de Windows para desbloquearla, moverla y configurarla.
//! - Teclas globales que NO se tragan la tecla: el juego la sigue recibiendo.

#![windows_subsystem = "windows"]

mod config;
mod overlay;
mod settings;
mod util;

use config::{Config, Kind};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use util::{now, w};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::GdiPlus::{GdiplusShutdown, GdiplusStartup, GdiplusStartupInput};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const APP_NAME: &str = "EctoCrono";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/NiubyYT/EctoCrono";
const MAIN_CLASS: &str = "EctoCronoMain";

pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_KEY: u32 = WM_APP + 2;
pub const WM_APP_OPEN: u32 = WM_APP + 3;
const NIN_KEYSELECT_: u32 = NIN_SELECT | 1;
const TICK_ID: usize = 1;

const ID_SHOW: usize = 1001;
const ID_EDIT: usize = 1002;
const ID_SETTINGS: usize = 1003;
const ID_STOPALL: usize = 1004;
const ID_GITHUB: usize = 1005;
const ID_EXIT: usize = 1006;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum St {
    Idle,
    Running,
    /// Cronómetro detenido: muestra el tiempo final.
    Stopped,
    /// Cuenta regresiva que llegó a cero (parpadea unos segundos).
    Done,
}

#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub st: St,
    pub start: u64,
    pub frozen: u64,
    pub done_at: u64,
    pub marks: usize,
}

impl Default for Run {
    fn default() -> Self {
        Run { st: St::Idle, start: 0, frozen: 0, done_at: 0, marks: 0 }
    }
}

pub struct App {
    pub cfg: Config,
    pub run: Vec<Run>,
    pub edit: bool,
}

thread_local! {
    static APP: RefCell<App> = RefCell::new(App { cfg: Config::default(), run: vec![], edit: false });
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static TICKING: Cell<bool> = const { Cell::new(false) };
    static TICKS: Cell<u32> = const { Cell::new(0) };
    static KEYDOWN: RefCell<[bool; 256]> = const { RefCell::new([false; 256]) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Acceso al estado. No llamar a Win32 que mande mensajes dentro del cierre.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(&mut a.borrow_mut()))
}

/// Igual que `with`, pero si el estado ya está en uso (mensaje reentrante) no hace nada.
pub fn try_with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().map(|mut g| f(&mut g)))
}

pub fn main_hwnd() -> HWND {
    MAIN.with(|c| c.get())
}

pub fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}

/// Tiempo transcurrido de un temporizador, en ms.
pub fn elapsed(a: &App, i: usize, n: u64) -> u64 {
    let r = &a.run[i];
    match r.st {
        St::Running => n.saturating_sub(r.start),
        St::Stopped => r.frozen,
        St::Done => a.cfg.timers[i].duration as u64 * 1000,
        St::Idle => 0,
    }
}

fn start_timer(a: &mut App, i: usize, n: u64) {
    a.run[i] = Run { st: St::Running, start: n, ..Default::default() };
}

fn chain_target(a: &App, i: usize) -> Option<usize> {
    let t = a.cfg.timers[i].chain;
    (t >= 0 && (t as usize) < a.run.len() && t as usize != i).then_some(t as usize)
}

#[derive(Clone, Copy)]
enum Act {
    Start(usize),
    Stop(usize),
    StartStop(usize),
    StopAll,
    Toggle,
}

/// Inicia (o reinicia) un temporizador.
pub fn timer_start(i: usize) {
    do_actions(&[Act::Start(i)]);
}

fn do_actions(acts: &[Act]) {
    let n = now();
    let mut toggle = false;
    with(|a| {
        for &act in acts {
            match act {
                Act::Start(i) if i < a.run.len() => start_timer(a, i, n),
                Act::StartStop(i) if i < a.run.len() => {
                    if a.run[i].st == St::Running {
                        stop_one(a, i, n)
                    } else {
                        start_timer(a, i, n)
                    }
                }
                Act::Stop(i) if i < a.run.len() => stop_one(a, i, n),
                Act::StopAll => a.run.iter_mut().for_each(|r| r.st = St::Idle),
                Act::Toggle => toggle = true,
                _ => {}
            }
        }
    });
    if toggle {
        toggle_visible();
    }
    ensure_ticking();
    overlay::refresh(false);
}

/// Primera pulsación: detiene (el cronómetro conserva su tiempo). Segunda: vuelve a cero.
fn stop_one(a: &mut App, i: usize, n: u64) {
    match a.run[i].st {
        St::Running => {
            if a.cfg.timers[i].kind == Kind::Up {
                a.run[i].frozen = n.saturating_sub(a.run[i].start);
                a.run[i].st = St::Stopped;
                if let Some(t) = chain_target(a, i) {
                    start_timer(a, t, n);
                }
            } else {
                a.run[i].st = St::Idle;
            }
        }
        _ => a.run[i].st = St::Idle,
    }
}

fn ensure_ticking() {
    let active = with(|a| a.run.iter().any(|r| matches!(r.st, St::Running | St::Done)));
    if active && !TICKING.with(|t| t.get()) {
        unsafe { SetTimer(main_hwnd(), TICK_ID, 100, None) };
        TICKING.with(|t| t.set(true));
    }
}

fn tick() {
    let n = now();
    let (mut mark, mut done) = (false, false);
    let active = with(|a| {
        let mut to_start = vec![];
        for i in 0..a.run.len() {
            let c = &a.cfg.timers[i];
            let r = &mut a.run[i];
            match r.st {
                St::Running => {
                    let el = n.saturating_sub(r.start);
                    if c.kind == Kind::Up {
                        while r.marks < c.marks.len() && el >= c.marks[r.marks].secs as u64 * 1000 {
                            r.marks += 1;
                            mark |= c.sound;
                        }
                    } else if el >= c.duration as u64 * 1000 {
                        r.st = St::Done;
                        r.done_at = n;
                        done |= c.sound;
                        to_start.push(i);
                    }
                }
                St::Done if n.saturating_sub(r.done_at) >= 5000 => r.st = St::Idle,
                _ => {}
            }
        }
        for i in to_start {
            if let Some(t) = chain_target(a, i) {
                start_timer(a, t, n);
            }
        }
        a.run.iter().any(|r| matches!(r.st, St::Running | St::Done))
    });
    if done {
        util::play(util::Beep::Done);
    } else if mark {
        util::play(util::Beep::Mark);
    }
    let t = TICKS.with(|t| {
        t.set(t.get().wrapping_add(1));
        t.get()
    });
    if t % 20 == 0 {
        overlay::keep_topmost();
    }
    overlay::refresh(false);
    if !active {
        unsafe { KillTimer(main_hwnd(), TICK_ID) };
        TICKING.with(|t| t.set(false));
    }
}

pub fn save_config() {
    let cfg = with(|a| a.cfg.clone());
    config::save(&cfg);
}

pub fn toggle_visible() {
    with(|a| a.cfg.visible = !a.cfg.visible);
    overlay::refresh(true);
    save_config();
}

pub fn set_edit(on: bool) {
    with(|a| a.edit = on);
    overlay::set_click_through(!on);
    overlay::refresh(true);
    settings::sync_edit_button();
    if !on {
        save_config();
    }
}

/// Llamar después de cambiar la lista de temporizadores o su configuración.
pub fn timers_changed() {
    with(|a| {
        let n = a.cfg.timers.len();
        a.run.resize(n, Run::default());
    });
    overlay::apply_capture();
    overlay::refresh(true);
}

// ---------- Teclas globales ----------

/// Las teclas del teclado numérico con Bloq Num apagado (o con Mayús, al correr en el juego)
/// llegan como flechas/Inicio/Fin. Las devolvemos a su número para que el atajo funcione igual.
pub fn norm_vk(vk: u32, extended: bool) -> u32 {
    if extended {
        return vk;
    }
    let n = match vk as u16 {
        VK_INSERT => 0,
        VK_END => 1,
        VK_DOWN => 2,
        VK_NEXT => 3,
        VK_LEFT => 4,
        VK_CLEAR => 5,
        VK_RIGHT => 6,
        VK_HOME => 7,
        VK_UP => 8,
        VK_PRIOR => 9,
        VK_DELETE => return VK_DECIMAL as u32,
        _ => return vk,
    };
    VK_NUMPAD0 as u32 + n
}

fn hk_match(hk: u16, vk: u32, mods: u8) -> bool {
    if hk == 0 {
        return false;
    }
    let hmods = (hk >> 8) as u8;
    let hv = norm_vk((hk & 0xFF) as u32, hmods & HOTKEYF_EXT as u8 != 0);
    let need = hmods & (HOTKEYF_SHIFT | HOTKEYF_CONTROL | HOTKEYF_ALT) as u8;
    // Sin modificadores: vale aunque se esté corriendo (Mayús) o agachado (Ctrl).
    hv == vk && (need == 0 || need == mods)
}

fn on_key(vk: u32, mods: u8) {
    let s = settings::hwnd();
    if !s.is_null() && unsafe { GetForegroundWindow() } == s {
        return; // se está escribiendo una tecla en la configuración
    }
    let acts = with(|a| {
        let mut acts = vec![];
        if hk_match(a.cfg.key_toggle, vk, mods) {
            acts.push(Act::Toggle);
        }
        if hk_match(a.cfg.key_stop_all, vk, mods) {
            acts.push(Act::StopAll);
        }
        for (i, t) in a.cfg.timers.iter().enumerate() {
            let st = hk_match(t.key_start, vk, mods);
            let sp = hk_match(t.key_stop, vk, mods);
            match (st, sp) {
                (true, true) => acts.push(Act::StartStop(i)),
                (true, false) => acts.push(Act::Start(i)),
                (false, true) => acts.push(Act::Stop(i)),
                _ => {}
            }
        }
        acts
    });
    if !acts.is_empty() {
        do_actions(&acts);
    }
}

unsafe extern "system" fn kb_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let vk = norm_vk(k.vkCode, k.flags & LLKHF_EXTENDED != 0);
        let down = wp as u32 == WM_KEYDOWN || wp as u32 == WM_SYSKEYDOWN;
        let is_mod = matches!(
            vk as u16,
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN
        );
        if vk < 256 && !is_mod {
            let fire = KEYDOWN.with(|d| {
                let mut d = d.borrow_mut();
                let was = d[vk as usize];
                d[vk as usize] = down;
                down && !was // ignora la repetición al mantener la tecla
            });
            if fire {
                let pressed = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k as i32) } < 0;
                let mut mods = 0u8;
                if pressed(VK_SHIFT) {
                    mods |= HOTKEYF_SHIFT as u8;
                }
                if pressed(VK_CONTROL) {
                    mods |= HOTKEYF_CONTROL as u8;
                }
                if pressed(VK_MENU) {
                    mods |= HOTKEYF_ALT as u8;
                }
                unsafe { PostMessageW(main_hwnd(), WM_APP_KEY, vk as usize, mods as isize) };
            }
        }
    }
    // Nunca se traga la tecla: el juego la recibe igual.
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

/// Nombre legible de una tecla («Num 1», «Ctrl+F5»).
pub fn hotkey_name(hk: u16) -> String {
    if hk == 0 {
        return String::new();
    }
    let mods = (hk >> 8) as u32;
    let vk = (hk & 0xFF) as u32;
    let mut s = String::new();
    if mods & HOTKEYF_CONTROL != 0 {
        s += "Ctrl+";
    }
    if mods & HOTKEYF_ALT != 0 {
        s += "Alt+";
    }
    if mods & HOTKEYF_SHIFT != 0 {
        s += "Mayús+";
    }
    let sc = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) };
    let mut lp = (sc << 16) as i32;
    if mods & HOTKEYF_EXT != 0 {
        lp |= 1 << 24;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetKeyNameTextW(lp, buf.as_mut_ptr(), 64) };
    if n > 0 {
        s += &util::from_w(&buf);
    } else {
        s += &format!("0x{vk:02X}");
    }
    s
}

// ---------- Bandeja ----------

fn copy_w(dst: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..v.len()].copy_from_slice(&v);
    dst[v.len()] = 0;
}

fn tray_data(h: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = h;
    nid.uID = 1;
    nid
}

fn tray_add(h: HWND) {
    unsafe {
        let mut nid = tray_data(h);
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        LoadIconMetric(hinstance(), 1 as _, LIM_SMALL, &mut nid.hIcon);
        copy_w(&mut nid.szTip, "EctoCrono: clic derecho para opciones");
        Shell_NotifyIconW(NIM_ADD, &nid);
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &nid);
    }
}

fn tray_balloon(title: &str, text: &str) {
    unsafe {
        let mut nid = tray_data(main_hwnd());
        nid.uFlags = NIF_INFO;
        copy_w(&mut nid.szInfoTitle, title);
        copy_w(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn tray_del(h: HWND) {
    let nid = tray_data(h);
    unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

pub fn show_menu(pt: POINT) {
    let (visible, edit, ktoggle, kstop) = with(|a| (a.cfg.visible, a.edit, a.cfg.key_toggle, a.cfg.key_stop_all));
    let with_key = |label: &str, k: u16| {
        if k == 0 { label.to_string() } else { format!("{label}\t{}", hotkey_name(k)) }
    };
    unsafe {
        let m = CreatePopupMenu();
        let add = |flags: u32, id: usize, text: &str| {
            let t = w(text);
            AppendMenuW(m, flags, id, t.as_ptr());
        };
        add(MF_STRING | if visible { MF_CHECKED } else { 0 }, ID_SHOW, &with_key("Mostrar cronómetro", ktoggle));
        add(MF_STRING | if edit { MF_CHECKED } else { 0 }, ID_EDIT, "Desbloquear (mover y cambiar tamaño)");
        add(MF_STRING, ID_SETTINGS, "Configuración…");
        add(MF_STRING, ID_STOPALL, &with_key("Detener todos", kstop));
        add(MF_SEPARATOR, 0, "");
        add(MF_STRING, ID_GITHUB, &format!("EctoCrono {VERSION} (página del proyecto)"));
        add(MF_SEPARATOR, 0, "");
        add(MF_STRING, ID_EXIT, "Salir");
        SetMenuDefaultItem(m, ID_SETTINGS as u32, 0);
        let h = main_hwnd();
        SetForegroundWindow(h);
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        let cmd = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | align, pt.x, pt.y, h, null());
        DestroyMenu(m);
        PostMessageW(h, WM_NULL, 0, 0);
        menu_command(cmd as usize);
    }
}

fn menu_command(id: usize) {
    match id {
        ID_SHOW => toggle_visible(),
        ID_EDIT => {
            let e = with(|a| a.edit);
            set_edit(!e)
        }
        ID_SETTINGS => settings::open(),
        ID_STOPALL => do_actions(&[Act::StopAll]),
        ID_GITHUB => open_url(REPO_URL),
        ID_EXIT => unsafe {
            let s = settings::hwnd();
            if !s.is_null() {
                DestroyWindow(s);
            }
            DestroyWindow(main_hwnd());
        },
        _ => {}
    }
}

pub fn open_url(url: &str) {
    let (op, u) = (w("open"), w(url));
    unsafe { ShellExecuteW(null_mut(), op.as_ptr(), u.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_APP_TRAY => {
            match (lp & 0xFFFF) as u32 {
                WM_CONTEXTMENU => {
                    let pt = POINT { x: (wp & 0xFFFF) as i16 as i32, y: ((wp >> 16) & 0xFFFF) as i16 as i32 };
                    show_menu(pt);
                }
                NIN_SELECT | NIN_KEYSELECT_ => settings::open(),
                _ => {}
            }
            0
        }
        WM_TIMER => {
            tick();
            0
        }
        WM_APP_KEY => {
            on_key(wp as u32, lp as u8);
            0
        }
        WM_APP_OPEN => {
            settings::open();
            0
        }
        WM_ENDSESSION => {
            save_config();
            0
        }
        WM_DESTROY => {
            tray_del(h);
            unsafe { PostQuitMessage(0) };
            0
        }
        _ if m != 0 && m == TASKBAR_CREATED.with(|c| c.get()) => {
            tray_add(h); // el Explorador se reinició
            0
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

fn main() {
    unsafe {
        let hinst = hinstance();
        let mutex = w("Local\\EctoCrono.Instance");
        let _mutex = CreateMutexW(null(), 0, mutex.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Ya está abierto: le pedimos que muestre la configuración.
            let cls = w(MAIN_CLASS);
            let h = FindWindowW(cls.as_ptr(), null());
            if !h.is_null() {
                PostMessageW(h, WM_APP_OPEN, 0, 0);
            }
            return;
        }

        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_HOTKEY_CLASS | ICC_WIN95_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let mut token = 0usize;
        let input = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        GdiplusStartup(&mut token, &input, null_mut());

        let first_run = !config::exists();
        let cfg = config::load();
        with(|a| {
            a.run = vec![Run::default(); cfg.timers.len()];
            a.cfg = cfg;
        });
        if first_run {
            save_config();
        }

        let cls = w(MAIN_CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(main_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
        let title = w(APP_NAME);
        let h = CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), hinst, null());
        MAIN.with(|c| c.set(h));
        let tb = w("TaskbarCreated");
        TASKBAR_CREATED.with(|c| c.set(RegisterWindowMessageW(tb.as_ptr())));

        overlay::create();
        tray_add(h);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), hinst, 0);
        overlay::refresh(true);

        if first_run {
            tray_balloon(
                "EctoCrono está en la bandeja",
                "Clic derecho en el fantasma (junto al reloj) para moverlo o configurarlo.",
            );
        }
        if first_run || std::env::args().any(|a| a == "--settings") {
            settings::open();
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let s = settings::hwnd();
            if !s.is_null() && IsDialogMessageW(s, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        save_config();
        GdiplusShutdown(token);
    }
}
