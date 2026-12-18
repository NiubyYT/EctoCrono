//! Ventana superpuesta: capa transparente, siempre encima, sin foco y transparente a los clics.
//! Se dibuja con GDI+ por procesador (no usa la tarjeta de video) y solo cuando cambia algo.

use crate::config::Kind;
use crate::util::{now, w};
use crate::{App, St, try_with, with};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "EctoCronoOverlay";
const PIXEL_FORMAT_32BPP_PARGB: i32 = 0xE200B;
const WARN_COLOR: u32 = 0xFF5A5A;
const ACCENT: u32 = 0x8CD8FF;

struct Gfx {
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut c_void,
    w: i32,
    h: i32,
    font: String,
    fam: *mut GpFontFamily,
    fmt: *mut GpStringFormat,
}

thread_local! {
    static OVERLAY: Cell<HWND> = const { Cell::new(null_mut()) };
    static SHOWN: Cell<bool> = const { Cell::new(false) };
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
    static G: RefCell<Gfx> = const { RefCell::new(Gfx {
        dc: null_mut(), dib: null_mut(), old: null_mut(), bits: null_mut(), w: 0, h: 0,
        font: String::new(), fam: null_mut(), fmt: null_mut(),
    }) };
}

fn hwnd() -> HWND {
    OVERLAY.with(|c| c.get())
}

pub fn create() {
    unsafe {
        let hinst = crate::hinstance();
        let cls = w(CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc_);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = cls.as_ptr();
        RegisterClassExW(&wc);
        let (x, y) = with(|a| (a.cfg.x, a.cfg.y));
        let (x, y) = on_screen(x, y);
        with(|a| (a.cfg.x, a.cfg.y) = (x, y));
        let title = w(crate::APP_NAME);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            x,
            y,
            1,
            1,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        OVERLAY.with(|c| c.set(h));
        G.with(|g| {
            let mut g = g.borrow_mut();
            g.dc = CreateCompatibleDC(null_mut());
            let mut base = null_mut();
            GdipStringFormatGetGenericTypographic(&mut base);
            GdipCloneStringFormat(base, &mut g.fmt);
            GdipSetStringFormatFlags(g.fmt, StringFormatFlagsNoWrap);
        });
    }
    apply_capture();
}

/// Si la posición guardada quedó fuera de todos los monitores, vuelve a la esquina.
fn on_screen(x: i32, y: i32) -> (i32, i32) {
    let p = POINT { x: x + 20, y: y + 20 };
    if unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) }.is_null() { (40, 40) } else { (x, y) }
}

pub fn apply_capture() {
    let hide = with(|a| a.cfg.hide_capture);
    unsafe { SetWindowDisplayAffinity(hwnd(), if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
}

pub fn set_click_through(on: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd(), GWL_EXSTYLE);
        let t = WS_EX_TRANSPARENT as isize;
        SetWindowLongPtrW(hwnd(), GWL_EXSTYLE, if on { ex | t } else { ex & !t });
    }
}

pub fn keep_topmost() {
    if SHOWN.with(|s| s.get()) {
        unsafe {
            SetWindowPos(hwnd(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
}

struct Row {
    name: String,
    time: String,
    sub: String,
    color: u32,
    alpha: f32,
}

struct Frame {
    rows: Vec<Row>,
    visible: bool,
    edit: bool,
    scale: u32,
    bg: u32,
    font: String,
    x: i32,
    y: i32,
}

pub fn fmt_time(ms: u64, tenths: bool, ceil: bool) -> String {
    let secs = if ceil && !tenths { ms.div_ceil(1000) } else { ms / 1000 };
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    let mut out = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") };
    if tenths {
        out += &format!(".{}", (ms / 100) % 10);
    }
    out
}

fn build(a: &App, n: u64) -> Frame {
    let mut rows = vec![];
    for (i, c) in a.cfg.timers.iter().enumerate() {
        let r = &a.run[i];
        let active = r.st != St::Idle;
        if !a.edit && a.cfg.only_active && !active {
            continue;
        }
        let el = crate::elapsed(a, i, n);
        let mut row = Row { name: c.name.clone(), time: String::new(), sub: String::new(), color: c.color, alpha: if active { 1.0 } else { 0.55 } };
        match c.kind {
            Kind::Up => {
                row.time = fmt_time(el, a.cfg.tenths, false);
                if active && !c.marks.is_empty() {
                    let passed = c.marks.iter().filter(|m| m.secs as u64 * 1000 <= el).count();
                    let mut parts = vec![];
                    if passed > 0 {
                        parts.push(format!("{} ✓", c.marks[passed - 1].text));
                    }
                    if let Some(m) = c.marks.get(passed) {
                        let rem = m.secs as u64 * 1000 - el;
                        parts.push(format!("{} en {}", m.text, fmt_time(rem, false, true)));
                    }
                    row.sub = parts.join("  ·  ");
                }
            }
            Kind::Down => {
                let dur = c.duration as u64 * 1000;
                let rem = if r.st == St::Idle { dur } else { dur.saturating_sub(el) };
                row.time = fmt_time(rem, a.cfg.tenths, true);
                if r.st == St::Done {
                    let blink = (n.saturating_sub(r.done_at) / 400) % 2 == 0;
                    row.color = if blink { WARN_COLOR } else { c.color };
                    row.sub = "¡Listo!".into();
                } else if r.st == St::Running && rem <= c.warn as u64 * 1000 {
                    row.color = WARN_COLOR;
                }
            }
        }
        rows.push(row);
    }
    Frame {
        rows,
        visible: a.cfg.visible,
        edit: a.edit,
        scale: a.cfg.scale.clamp(50, 400),
        bg: a.cfg.bg.min(100),
        font: a.cfg.font.clone(),
        x: a.cfg.x,
        y: a.cfg.y,
    }
}

/// Vuelve a dibujar si algo cambió (o siempre, con `force`).
pub fn refresh(force: bool) {
    let ov = hwnd();
    if ov.is_null() {
        return;
    }
    let n = now();
    let Some(f) = try_with(|a| build(a, n)) else { return };
    let show = (f.visible || f.edit) && (!f.rows.is_empty() || f.edit);
    if !show {
        if SHOWN.with(|s| s.replace(false)) {
            unsafe { ShowWindow(ov, SW_HIDE) };
        }
        LAST.with(|l| l.borrow_mut().clear());
        return;
    }
    let dpi = unsafe { GetDpiForWindow(ov) }.max(96);
    let s = dpi as f32 / 96.0 * f.scale as f32 / 100.0;
    let mut sig = format!("{dpi}|{}|{}|{}|{}|{}|{}", f.scale, f.bg, f.font, f.edit, f.x, f.y);
    for r in &f.rows {
        sig += &format!("|{}|{}|{}|{:x}|{}", r.name, r.time, r.sub, r.color, r.alpha);
    }
    let same = LAST.with(|l| *l.borrow() == sig);
    if !force && same && SHOWN.with(|s| s.get()) {
        return;
    }
    LAST.with(|l| *l.borrow_mut() = sig);

    let (iw, ih, dc) = G.with(|g| {
        let mut g = g.borrow_mut();
        let (iw, ih) = unsafe { render(&mut g, &f, s) };
        (iw, ih, g.dc)
    });
    unsafe {
        let dst = POINT { x: f.x, y: f.y };
        let size = SIZE { cx: iw, cy: ih };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(ov, null_mut(), &dst, &size, dc, &src, 0, &blend, ULW_ALPHA);
        if !SHOWN.with(|s| s.replace(true)) {
            ShowWindow(ov, SW_SHOWNOACTIVATE);
            keep_topmost();
        }
    }
}

fn argb(rgb: u32, a: f32) -> u32 {
    (((a.clamp(0.0, 1.0) * 255.0) as u32) << 24) | (rgb & 0xFFFFFF)
}

unsafe fn ensure_font(g: &mut Gfx, name: &str) {
    if g.font == name && !g.fam.is_null() {
        return;
    }
    unsafe {
        if !g.fam.is_null() {
            GdipDeleteFontFamily(g.fam);
            g.fam = null_mut();
        }
        let n = w(name);
        if GdipCreateFontFamilyFromName(n.as_ptr(), null_mut(), &mut g.fam) != 0 || g.fam.is_null() {
            let seg = w("Segoe UI");
            GdipCreateFontFamilyFromName(seg.as_ptr(), null_mut(), &mut g.fam);
        }
    }
    g.font = name.to_string();
}

unsafe fn ensure_dib(g: &mut Gfx, w: i32, h: i32) {
    if w <= g.w && h <= g.h && !g.dib.is_null() {
        return;
    }
    let (w, h) = (w.max(g.w), h.max(g.h));
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // de arriba hacia abajo
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let dib = CreateDIBSection(g.dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(g.dc, dib);
        if g.dib.is_null() {
            g.old = old;
        } else {
            DeleteObject(g.dib);
        }
        g.dib = dib;
        g.bits = bits;
        g.w = w;
        g.h = h;
    }
}

/// Ancho del texto en píxeles (desde el origen).
unsafe fn measure(g: &Gfx, text: &str, px: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeWinding, &mut path);
        add_text(g, path, text, 0.0, 0.0, px);
        let mut b = RectF::default();
        GdipGetPathWorldBounds(path, &mut b, null(), null());
        GdipDeletePath(path);
        if b.Width > 0.0 { b.X + b.Width } else { 0.0 }
    }
}

unsafe fn add_text(g: &Gfx, path: *mut GpPath, text: &str, x: f32, y: f32, px: f32) {
    let ws: Vec<u16> = text.encode_utf16().collect();
    let r = RectF { X: x, Y: y, Width: 0.0, Height: 0.0 };
    unsafe { GdipAddPathString(path, ws.as_ptr(), ws.len() as i32, g.fam, FontStyleBold, px, &r, g.fmt) };
}

/// Texto con contorno oscuro para que se lea sobre cualquier fondo del juego.
unsafe fn draw_text(gr: *mut GpGraphics, g: &Gfx, text: &str, x: f32, y: f32, px: f32, color: u32, s: f32) {
    if text.is_empty() {
        return;
    }
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeWinding, &mut path);
        add_text(g, path, text, x, y, px);
        let a = (color >> 24) as f32 / 255.0;
        let mut pen = null_mut();
        GdipCreatePen1(argb(0x000000, 0.85 * a), (3.2 * s).max(2.0), UnitPixel, &mut pen);
        GdipSetPenLineJoin(pen, LineJoinRound);
        GdipDrawPath(gr, pen, path);
        GdipDeletePen(pen);
        let mut br = null_mut();
        GdipCreateSolidFill(color, &mut br);
        GdipFillPath(gr, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeletePath(path);
    }
}

unsafe fn round_rect(path: *mut GpPath, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let d = r * 2.0;
    unsafe {
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
}

unsafe fn render(g: &mut Gfx, f: &Frame, s: f32) -> (i32, i32) {
    unsafe { ensure_font(g, &f.font) };
    let pad = 10.0 * s;
    let (name_px, time_px, sub_px, hint_px) = (13.0 * s, 30.0 * s, 14.0 * s, 12.0 * s);
    let (name_lh, time_lh, hint_lh) = (18.0 * s, 38.0 * s, 17.0 * s);
    let gap = 6.0 * s;
    let sub_gap = 10.0 * s;
    let hint = "Arrastra para mover · rueda: tamaño · clic derecho: menú";

    // Medidas. El tiempo se mide con ceros para que el ancho no tiemble al cambiar los dígitos.
    let mut widths = vec![];
    let (mut wmax, mut h) = (0.0f32, 0.0f32);
    for r in &f.rows {
        let zeros: String = r.time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        let (nw, tw, uw) = unsafe { (measure(g, &r.name, name_px), measure(g, &zeros, time_px), measure(g, &r.sub, sub_px)) };
        wmax = wmax.max(nw).max(tw + if uw > 0.0 { sub_gap + uw } else { 0.0 });
        widths.push(tw);
        h += name_lh + time_lh + gap;
    }
    if f.edit {
        wmax = wmax.max(unsafe { measure(g, hint, hint_px) });
        h += hint_lh;
    } else if h > 0.0 {
        h -= gap;
    }
    let wf = (wmax + 2.0 * pad).max(120.0 * s);
    let hf = h + 2.0 * pad;
    let (iw, ih) = (wf.ceil() as i32, hf.ceil() as i32);

    unsafe {
        ensure_dib(g, iw, ih);
        let mut bmp = null_mut();
        GdipCreateBitmapFromScan0(iw, ih, g.w * 4, PIXEL_FORMAT_32BPP_PARGB, g.bits as *const u8, &mut bmp);
        let mut gr = null_mut();
        GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut gr);
        GdipSetSmoothingMode(gr, SmoothingModeAntiAlias);
        GdipSetCompositingQuality(gr, CompositingQualityHighQuality);
        GdipGraphicsClear(gr, 0);

        let bg = if f.edit { (f.bg as f32 / 100.0).max(0.6) } else { f.bg as f32 / 100.0 };
        let mut path = null_mut();
        GdipCreatePath(FillModeWinding, &mut path);
        round_rect(path, 1.0, 1.0, wf - 2.0, hf - 2.0, 8.0 * s);
        if bg > 0.0 {
            let mut br = null_mut();
            GdipCreateSolidFill(argb(0x0A0C14, bg), &mut br);
            GdipFillPath(gr, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        if f.edit {
            let mut pen = null_mut();
            GdipCreatePen1(argb(ACCENT, 1.0), (2.0 * s).max(1.5), UnitPixel, &mut pen);
            GdipDrawPath(gr, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);

        let mut y = pad;
        for (r, tw) in f.rows.iter().zip(widths) {
            draw_text(gr, g, &r.name, pad, y, name_px, argb(0xFFFFFF, 0.82 * r.alpha), s);
            y += name_lh;
            draw_text(gr, g, &r.time, pad, y, time_px, argb(r.color, r.alpha), s);
            let sy = y + (time_px - sub_px) * 0.78;
            draw_text(gr, g, &r.sub, pad + tw + sub_gap, sy, sub_px, argb(0xFFFFFF, 0.9 * r.alpha), s);
            y += time_lh + gap;
        }
        if f.edit {
            draw_text(gr, g, hint, pad, y, hint_px, argb(ACCENT, 1.0), s);
        }

        GdipDeleteGraphics(gr);
        GdipDisposeImage(bmp as *mut GpImage);
    }
    (iw, ih)
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let edit = || try_with(|a| a.edit).unwrap_or(false);
    match m {
        WM_NCHITTEST => {
            if edit() { HTCAPTION as LRESULT } else { HTTRANSPARENT as LRESULT }
        }
        WM_SETCURSOR if edit() => {
            unsafe { SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL)) };
            1
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_MOUSEWHEEL => {
            let d = ((wp >> 16) & 0xFFFF) as i16;
            let changed = try_with(|a| {
                if a.edit {
                    a.cfg.scale = (a.cfg.scale as i32 + if d > 0 { 10 } else { -10 }).clamp(50, 400) as u32;
                }
                a.edit
            });
            if changed == Some(true) {
                refresh(true);
                crate::settings::sync_general();
            }
            0
        }
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut pt) };
            crate::show_menu(pt);
            0
        }
        WM_MOVE => {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe { GetWindowRect(h, &mut r) };
            try_with(|a| (a.cfg.x, a.cfg.y) = (r.left, r.top));
            0
        }
        WM_EXITSIZEMOVE => {
            crate::save_config();
            0
        }
        WM_DPICHANGED => {
            refresh(true);
            0
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_time;

    #[test]
    fn formato() {
        assert_eq!(fmt_time(0, false, false), "0:00");
        assert_eq!(fmt_time(24_100, false, true), "0:25");
        assert_eq!(fmt_time(24_100, true, true), "0:24.1");
        assert_eq!(fmt_time(3_725_000, false, false), "1:02:05");
    }
}
