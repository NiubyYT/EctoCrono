//! Ventana de configuración moderna (egui). Corre en su propio proceso (`EctoCrono.exe --config`)
//! y solo existe mientras está abierta: el cronómetro del juego sigue igual de ligero.
//!
//! Se comunica con el cronómetro guardando `config.ini` y avisándole con mensajes de Windows.

use crate::config::{self, Config, Kind, Mark, TimerCfg};
use crate::util::{self, HK_ALT, HK_CTRL, HK_EXT, HK_SHIFT, key_label, w};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout, Margin, RichText,
    Sense, Stroke, TextStyle, Vec2, pos2, vec2,
};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// ---------- Paleta ----------
const BG: Color32 = Color32::from_rgb(0x12, 0x10, 0x19);
const CARD: Color32 = Color32::from_rgb(0x1B, 0x18, 0x25);
const CARD_HI: Color32 = Color32::from_rgb(0x24, 0x20, 0x33);
const FIELD: Color32 = Color32::from_rgb(0x0E, 0x0C, 0x14);
const LINE: Color32 = Color32::from_rgb(0x2E, 0x29, 0x42);
const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEA, 0xF4);
const MUTED: Color32 = Color32::from_rgb(0x9A, 0x95, 0xAE);
const ACCENT: Color32 = Color32::from_rgb(0x7C, 0x5C, 0xFF);
const ACCENT_HI: Color32 = Color32::from_rgb(0x96, 0x7B, 0xFF);
const DANGER: Color32 = Color32::from_rgb(0xFF, 0x5A, 0x6E);

const PRESETS: [u32; 8] = [0xFF6E6E, 0xFFCD78, 0xFFF08C, 0x8CF0A0, 0x8CD8FF, 0xAAD2FF, 0xC8A0FF, 0xFFFFFF];
const FONTS: [&str; 7] = ["Segoe UI", "Bahnschrift", "Arial", "Verdana", "Trebuchet MS", "Consolas", "Impact"];

fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

// ---------- Captura de teclas ----------
// Un gancho de teclado (solo en este proceso) atrapa la tecla mientras se está asignando una.

static CAPTURING: AtomicBool = AtomicBool::new(false);
/// 0 = nada; 0x1_0000 | tecla = capturada; 0x2_0000 = cancelada con Esc.
static CAPTURED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn capture_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && CAPTURING.load(Ordering::Relaxed) {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp as u32 == WM_KEYDOWN || wp as u32 == WM_SYSKEYDOWN;
        let vk = k.vkCode as u16;
        let is_mod = matches!(
            vk,
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN
        );
        if !is_mod {
            if down {
                let v = if vk == VK_ESCAPE {
                    0x2_0000
                } else {
                    let pressed = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k as i32) } < 0;
                    let mut m = 0u16;
                    if pressed(VK_SHIFT) {
                        m |= HK_SHIFT;
                    }
                    if pressed(VK_CONTROL) {
                        m |= HK_CTRL;
                    }
                    if pressed(VK_MENU) {
                        m |= HK_ALT;
                    }
                    if k.flags & LLKHF_EXTENDED != 0 {
                        m |= HK_EXT;
                    }
                    0x1_0000 | ((m as u32) << 8) | (vk as u32 & 0xFF)
                };
                CAPTURED.store(v, Ordering::Relaxed);
            }
            return 1; // la tecla no sigue a la ventana mientras se asigna
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Start(usize),
    Stop(usize),
    Toggle,
    StopAll,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Timers,
    Look,
    General,
}

struct App {
    cfg: Config,
    saved: Config,
    own_mtime: Option<SystemTime>,
    sel: usize,
    tab: Tab,
    capture: Option<Slot>,
    edit_mode: bool,
    startup: bool,
    last_poll: f64,
    saved_at: f64,
    icon: Option<egui::TextureHandle>,
    confirm_reset: bool,
}

fn mtime() -> Option<SystemTime> {
    std::fs::metadata(config::path()).and_then(|m| m.modified()).ok()
}

fn main_hwnd() -> HWND {
    let c = w(util::MAIN_CLASS);
    unsafe { FindWindowW(c.as_ptr(), std::ptr::null()) }
}

/// Pregunta al cronómetro si está en modo «mover». Devuelve None si no está abierto.
fn query_edit() -> Option<bool> {
    let h = main_hwnd();
    if h.is_null() {
        return None;
    }
    let mut res = 0usize;
    let ok = unsafe { SendMessageTimeoutW(h, util::WM_APP_QUERY, 0, 0, SMTO_ABORTIFHUNG, 300, &mut res) };
    (ok != 0).then_some(res != 0)
}

fn post(msg: u32, wp: usize) {
    let h = main_hwnd();
    if !h.is_null() {
        unsafe { PostMessageW(h, msg, wp, 0) };
    }
}

impl App {
    fn new() -> Self {
        let cfg = config::load();
        // Opciones para abrir en una pestaña concreta (útil para capturas): --tab look|general --sel N
        let args: Vec<String> = std::env::args().collect();
        let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
        let tab = match arg("--tab").as_deref() {
            Some("look") => Tab::Look,
            Some("general") => Tab::General,
            _ => Tab::Timers,
        };
        let sel = arg("--sel").and_then(|v| v.parse().ok()).unwrap_or(0);
        App {
            saved: cfg.clone(),
            cfg,
            own_mtime: mtime(),
            sel,
            tab,
            capture: None,
            edit_mode: query_edit().unwrap_or(false),
            startup: util::startup_enabled(),
            last_poll: 0.0,
            saved_at: -10.0,
            icon: None,
            confirm_reset: false,
        }
    }

    fn sync(&mut self, now: f64) {
        if self.cfg != self.saved {
            config::save(&self.cfg);
            self.saved = self.cfg.clone();
            self.own_mtime = mtime();
            self.saved_at = now;
            post(util::WM_APP_RELOAD, 0);
        }
        // Cambios hechos desde el cronómetro (moverlo, rueda del mouse, mostrar/ocultar).
        if now - self.last_poll > 0.5 {
            self.last_poll = now;
            let m = mtime();
            if m.is_some() && m != self.own_mtime {
                self.cfg = config::load();
                self.saved = self.cfg.clone();
                self.own_mtime = m;
            }
            if let Some(e) = query_edit() {
                self.edit_mode = e;
            }
        }
        self.sel = self.sel.min(self.cfg.timers.len().saturating_sub(1));
    }

    fn poll_capture(&mut self) {
        let Some(slot) = self.capture else { return };
        let v = CAPTURED.swap(0, Ordering::Relaxed);
        if v == 0 {
            return;
        }
        if v & 0x1_0000 != 0 {
            let hk = (v & 0xFFFF) as u16;
            match slot {
                Slot::Start(i) => self.cfg.timers[i].key_start = hk,
                Slot::Stop(i) => self.cfg.timers[i].key_stop = hk,
                Slot::Toggle => self.cfg.key_toggle = hk,
                Slot::StopAll => self.cfg.key_stop_all = hk,
            }
        }
        self.capture = None;
        CAPTURING.store(false, Ordering::Relaxed);
    }
}

// ---------- Piezas de interfaz ----------

fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(RichText::new(title.to_uppercase()).size(11.5).color(MUTED).family(semibold()));
                ui.add_space(6.0);
            }
            add(ui)
        })
        .inner
}

/// Fila con etiqueta a la izquierda (ancho fijo) y el control a la derecha.
fn row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(170.0, 32.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.5),
            TEXT,
        );
        add(ui)
    })
    .inner
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(MUTED));
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Interruptor tipo Windows 11.
fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = vec2(44.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let r = rect.height() / 2.0;
    let bg = mix(FIELD, ACCENT, t);
    ui.painter().rect_filled(rect, CornerRadius::same(r as u8), bg);
    ui.painter().rect_stroke(rect, CornerRadius::same(r as u8), Stroke::new(1.0, mix(LINE, ACCENT, t)), egui::StrokeKind::Inside);
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    let knob = if resp.hovered() { r * 0.72 } else { r * 0.62 };
    ui.painter().circle_filled(pos2(x, rect.center().y), knob, mix(MUTED, Color32::WHITE, t));
    resp
}

fn switch_row(ui: &mut egui::Ui, label: &str, desc: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).color(TEXT));
            if !desc.is_empty() {
                hint(ui, desc);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = switch(ui, on).changed();
        });
    });
    changed
}

fn button(ui: &mut egui::Ui, text: &str, primary: bool) -> egui::Response {
    let (fill, stroke, color) = if primary { (ACCENT, ACCENT, Color32::WHITE) } else { (CARD_HI, LINE, TEXT) };
    ui.add(
        egui::Button::new(RichText::new(text).color(color).family(semibold()))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 32.0)),
    )
}

fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(DANGER).family(semibold()))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, DANGER.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 32.0)),
    )
}

/// Control segmentado (dos o más opciones en una píldora).
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    Frame::new().fill(FIELD).corner_radius(CornerRadius::same(9)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            for (v, label) in options {
                let on = *value == *v;
                let b = egui::Button::new(RichText::new(*label).color(if on { Color32::WHITE } else { MUTED }).family(semibold()))
                    .fill(if on { ACCENT } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(7))
                    .min_size(vec2(0.0, 28.0));
                if ui.add(b).clicked() {
                    *value = *v;
                }
            }
        });
    });
}

fn to_c32(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn fmt_secs(s: u32) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

/// Botón que muestra la tecla asignada; al pulsarlo espera la siguiente tecla.
fn key_button(ui: &mut egui::Ui, capture: &mut Option<Slot>, slot: Slot, value: &mut u16) {
    let active = *capture == Some(slot);
    let t = ui.input(|i| i.time) as f32;
    let (text, fill, stroke) = if active {
        let pulse = (t * 4.0).sin() * 0.5 + 0.5;
        ("Pulsa una tecla…  (Esc cancela)".to_string(), mix(CARD_HI, ACCENT, 0.25 + 0.25 * pulse), ACCENT)
    } else if *value == 0 {
        ("Sin asignar".to_string(), FIELD, LINE)
    } else {
        (key_label(*value), FIELD, LINE)
    };
    let color = if *value == 0 && !active { MUTED } else { TEXT };
    let r = ui.add(
        egui::Button::new(RichText::new(text).color(color).family(semibold()))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(210.0, 32.0)),
    );
    if r.clicked() {
        if active {
            *capture = None;
            CAPTURING.store(false, Ordering::Relaxed);
        } else {
            CAPTURED.store(0, Ordering::Relaxed);
            *capture = Some(slot);
            CAPTURING.store(true, Ordering::Relaxed);
        }
    }
    if *value != 0 && !active {
        let x = ui.add(egui::Button::new(RichText::new("✕").color(MUTED)).frame(false)).on_hover_text("Quitar tecla");
        if x.clicked() {
            *value = 0;
        }
    }
}

// ---------- Pantallas ----------

impl App {
    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(icon) = &self.icon {
                ui.add(egui::Image::new(egui::load::SizedTexture::new(icon.id(), vec2(40.0, 40.0))));
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("EctoCrono").size(22.0).color(TEXT).family(semibold()));
                hint(ui, &format!("Cronómetro para Phasmophobia · v{}", crate::VERSION));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut vis = self.cfg.visible;
                if switch(ui, &mut vis).changed() {
                    self.cfg.visible = vis;
                }
                ui.label(RichText::new("Visible").color(MUTED));
                ui.add_space(14.0);
                let label = if self.edit_mode { "✔  Listo, bloquear" } else { "✥  Mover en pantalla" };
                if button(ui, label, self.edit_mode).on_hover_text("Desbloquea el cronómetro para arrastrarlo. La rueda del mouse cambia el tamaño.").clicked() {
                    post(util::WM_APP_EDIT, 2);
                    self.edit_mode = !self.edit_mode;
                }
            });
        });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            for (tab, label) in [(Tab::Timers, "Temporizadores"), (Tab::Look, "Apariencia"), (Tab::General, "Teclas y sistema")] {
                let on = self.tab == tab;
                let r = ui.add(
                    egui::Button::new(RichText::new(label).size(15.0).color(if on { TEXT } else { MUTED }).family(semibold()))
                        .frame(false)
                        .min_size(vec2(0.0, 30.0)),
                );
                let line = r.rect.left_bottom() + vec2(0.0, 2.0);
                if on {
                    ui.painter().line_segment([line, line + vec2(r.rect.width(), 0.0)], Stroke::new(3.0, ACCENT));
                }
                if r.clicked() {
                    self.tab = tab;
                }
                ui.add_space(16.0);
            }
        });
    }

    fn timers_tab(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("lista")
            .show_separator_line(false)
            .exact_size(236.0)
            .resizable(false)
            .frame(Frame::new().inner_margin(Margin { left: 0, right: 14, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let mut clicked = None;
                    for (i, t) in self.cfg.timers.iter().enumerate() {
                        let on = i == self.sel;
                        let resp = Frame::new()
                            .fill(if on { CARD_HI } else { CARD })
                            .stroke(Stroke::new(if on { 1.5 } else { 1.0 }, if on { ACCENT } else { LINE }))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                                    ui.painter().circle_filled(r.center(), 5.0, to_c32(t.color));
                                    ui.add_space(2.0);
                                    ui.vertical(|ui| {
                                        let name = if t.name.trim().is_empty() { "(sin nombre)" } else { &t.name };
                                        ui.label(RichText::new(name).color(TEXT).family(semibold()));
                                        let kind = match t.kind {
                                            Kind::Up => "Cronómetro".to_string(),
                                            Kind::Down => format!("Regresiva {}", fmt_secs(t.duration)),
                                        };
                                        let key = if t.key_start == 0 { String::new() } else { format!(" · {}", key_label(t.key_start)) };
                                        ui.label(RichText::new(kind + &key).size(12.5).color(MUTED));
                                    });
                                });
                            })
                            .response
                            .interact(Sense::click());
                        if resp.clicked() {
                            clicked = Some(i);
                        }
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.add_space(6.0);
                    }
                    if let Some(i) = clicked {
                        self.sel = i;
                        self.capture = None;
                    }
                    ui.add_space(4.0);
                    let add = ui.add_sized(
                        vec2(ui.available_width(), 36.0),
                        egui::Button::new(RichText::new("+  Agregar temporizador").color(ACCENT_HI).family(semibold()))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.6)))
                            .corner_radius(CornerRadius::same(10)),
                    );
                    if add.clicked() {
                        self.cfg.timers.push(TimerCfg::default());
                        self.sel = self.cfg.timers.len() - 1;
                    }
                    ui.add_space(10.0);
                    let reset = ui.add(egui::Button::new(RichText::new("Restaurar los de Phasmophobia").size(12.5).color(MUTED)).frame(false));
                    if reset.clicked() {
                        self.confirm_reset = true;
                    }
                    if self.confirm_reset {
                        hint(ui, "¿Reemplazar todos tus temporizadores?");
                        ui.horizontal(|ui| {
                            if danger_button(ui, "Sí, restaurar").clicked() {
                                self.cfg.timers = config::default_timers();
                                self.sel = 0;
                                self.confirm_reset = false;
                            }
                            if button(ui, "No", false).clicked() {
                                self.confirm_reset = false;
                            }
                        });
                    }
                });
            });

        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.cfg.timers.is_empty() {
                ui.centered_and_justified(|ui| hint(ui, "No hay temporizadores. Agrega uno a la izquierda."));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.timer_editor(ui));
        });
    }

    fn timer_editor(&mut self, ui: &mut egui::Ui) {
        let i = self.sel;
        let n = self.cfg.timers.len();
        let names: Vec<String> = self.cfg.timers.iter().map(|t| t.name.clone()).collect();
        let mut action: Option<&str> = None;
        {
            let capture = &mut self.capture;
            let t = &mut self.cfg.timers[i];

            card(ui, "Temporizador", |ui| {
                row(ui, "Nombre", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut t.name).desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
                });
                ui.add_space(4.0);
                row(ui, "Tipo", |ui| segmented(ui, &mut t.kind, &[(Kind::Up, "↑  Cronómetro"), (Kind::Down, "↓  Cuenta regresiva")]));
            });
            ui.add_space(10.0);

            card(ui, "Tiempo", |ui| match t.kind {
                Kind::Down => {
                    row(ui, "Duración", |ui| {
                        ui.add(egui::DragValue::new(&mut t.duration).range(1..=86_400).suffix(" s").speed(0.5));
                        hint(ui, &fmt_secs(t.duration));
                    });
                    row(ui, "Ponerse en rojo al faltar", |ui| {
                        ui.add(egui::DragValue::new(&mut t.warn).range(0..=3600).suffix(" s").speed(0.3));
                    });
                }
                Kind::Up => {
                    hint(ui, "Marcas: avisan cuando pasa ese tiempo (por ejemplo, cuándo puede volver a cazar cada fantasma).");
                    ui.add_space(6.0);
                    let mut remove = None;
                    for (k, m) in t.marks.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut m.secs).range(1..=86_400).suffix(" s").speed(0.5));
                            hint(ui, &fmt_secs(m.secs));
                            ui.add(egui::TextEdit::singleline(&mut m.text).desired_width(180.0).hint_text("Texto").margin(vec2(8.0, 5.0)));
                            if ui.add(egui::Button::new(RichText::new("✕").color(MUTED)).frame(false)).on_hover_text("Quitar marca").clicked() {
                                remove = Some(k);
                            }
                        });
                    }
                    if let Some(k) = remove {
                        t.marks.remove(k);
                    }
                    let mut sorted = t.marks.clone();
                    sorted.sort_by_key(|m| m.secs);
                    if sorted != t.marks && !ui.ctx().egui_is_using_pointer() && !ui.ctx().egui_wants_keyboard_input() {
                        t.marks = sorted;
                    }
                    if button(ui, "+  Agregar marca", false).clicked() {
                        let next = t.marks.last().map(|m| m.secs + 30).unwrap_or(60);
                        t.marks.push(Mark { secs: next, text: String::new() });
                    }
                }
            });
            ui.add_space(10.0);

            card(ui, "Teclas", |ui| {
                row(ui, "Iniciar / reiniciar", |ui| key_button(ui, capture, Slot::Start(i), &mut t.key_start));
                row(ui, "Detener", |ui| key_button(ui, capture, Slot::Stop(i), &mut t.key_stop));
                hint(ui, "Detener una vez congela el tiempo; otra vez lo pone en cero. Misma tecla en los dos = alterna.");
            });
            ui.add_space(10.0);

            card(ui, "Color y comportamiento", |ui| {
                row(ui, "Color", |ui| {
                    for p in PRESETS {
                        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        let on = t.color == p;
                        ui.painter().circle_filled(r.center(), if resp.hovered() { 11.0 } else { 10.0 }, to_c32(p));
                        if on {
                            ui.painter().circle_stroke(r.center(), 12.0, Stroke::new(2.0, TEXT));
                        }
                        if resp.clicked() {
                            t.color = p;
                        }
                    }
                    let mut rgb = [(t.color >> 16) as u8, (t.color >> 8) as u8, t.color as u8];
                    if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Otro color").changed() {
                        t.color = (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32;
                    }
                });
                ui.add_space(4.0);
                row(ui, "Al detener o terminar, iniciar", |ui| {
                    let current = if t.chain >= 0 && (t.chain as usize) < n && t.chain as usize != i { names[t.chain as usize].clone() } else { "Nada".into() };
                    egui::ComboBox::from_id_salt("chain").selected_text(current).width(220.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut t.chain, -1, "Nada");
                        for (j, name) in names.iter().enumerate() {
                            if j != i {
                                ui.selectable_value(&mut t.chain, j as i32, name);
                            }
                        }
                    });
                });
                ui.add_space(4.0);
                switch_row(ui, "Sonido", "Un pitido en cada marca y al terminar.", &mut t.sound);
            });
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if button(ui, "▶  Probar", true).on_hover_text("Lo inicia en pantalla").clicked() {
                action = Some("test");
            }
            if button(ui, "↑", false).on_hover_text("Subir").clicked() {
                action = Some("up");
            }
            if button(ui, "↓", false).on_hover_text("Bajar").clicked() {
                action = Some("down");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "Eliminar").clicked() {
                    action = Some("delete");
                }
            });
        });
        ui.add_space(8.0);

        match action {
            Some("test") => {
                self.sync(ui.input(|i| i.time)); // guarda antes de probar
                post(util::WM_APP_TEST, i);
            }
            Some("up") if i > 0 => self.swap(i, i - 1),
            Some("down") if i + 1 < n => self.swap(i, i + 1),
            Some("delete") => {
                self.cfg.timers.remove(i);
                for t in self.cfg.timers.iter_mut() {
                    if t.chain == i as i32 {
                        t.chain = -1;
                    } else if t.chain > i as i32 {
                        t.chain -= 1;
                    }
                }
                self.sel = i.saturating_sub(1);
                self.capture = None;
            }
            _ => {}
        }
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.cfg.timers.swap(a, b);
        for t in self.cfg.timers.iter_mut() {
            if t.chain == a as i32 {
                t.chain = b as i32;
            } else if t.chain == b as i32 {
                t.chain = a as i32;
            }
        }
        self.sel = b;
    }

    fn look_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let c = &mut self.cfg;
            card(ui, "Tamaño y fondo", |ui| {
                row(ui, "Tamaño", |ui| {
                    ui.spacing_mut().slider_width = 320.0;
                    ui.add(egui::Slider::new(&mut c.scale, 50..=400).suffix(" %"));
                });
                row(ui, "Opacidad del fondo", |ui| {
                    ui.spacing_mut().slider_width = 320.0;
                    ui.add(egui::Slider::new(&mut c.bg, 0..=100).suffix(" %"));
                });
                hint(ui, "También puedes cambiar el tamaño con la rueda del mouse en modo «Mover en pantalla».");
            });
            ui.add_space(10.0);
            card(ui, "Texto", |ui| {
                row(ui, "Fuente", |ui| {
                    egui::ComboBox::from_id_salt("font").selected_text(c.font.clone()).width(220.0).show_ui(ui, |ui| {
                        for f in FONTS {
                            ui.selectable_value(&mut c.font, f.to_string(), f);
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut c.font).desired_width(160.0).hint_text("u otra instalada").margin(vec2(8.0, 6.0)));
                });
                ui.add_space(4.0);
                switch_row(ui, "Décimas de segundo", "Muestra 0:24.7 en vez de 0:25.", &mut c.tenths);
                ui.add_space(4.0);
                switch_row(ui, "Mostrar solo los activos", "Oculta los temporizadores que están en cero.", &mut c.only_active);
            });
        });
    }

    fn general_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, "Teclas globales", |ui| {
                row(ui, "Mostrar / ocultar todo", |ui| key_button(ui, &mut self.capture, Slot::Toggle, &mut self.cfg.key_toggle));
                row(ui, "Detener todos", |ui| key_button(ui, &mut self.capture, Slot::StopAll, &mut self.cfg.key_stop_all));
                hint(ui, "Las teclas funcionan dentro del juego y el juego las sigue recibiendo. Sin Ctrl/Alt/Mayús, funcionan aunque estés corriendo o agachado.");
            });
            ui.add_space(10.0);
            card(ui, "Sistema", |ui| {
                let mut s = self.startup;
                if switch_row(ui, "Iniciar con Windows", "Se abre solo al encender la PC, en la bandeja.", &mut s) {
                    util::startup_set(s);
                    self.startup = util::startup_enabled();
                }
                ui.add_space(4.0);
                switch_row(
                    ui,
                    "Ocultar de capturas",
                    "OBS, Discord y las capturas de pantalla no lo ven. Útil si ya tienes tu cronómetro en el directo.",
                    &mut self.cfg.hide_capture,
                );
            });
            ui.add_space(10.0);
            card(ui, "Archivos y ayuda", |ui| {
                hint(ui, &format!("Configuración: {}", config::path().display()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if button(ui, "Abrir carpeta", false).clicked()
                        && let Some(dir) = config::path().parent()
                    {
                        crate::open_url(&dir.display().to_string());
                    }
                    if button(ui, "Página del proyecto", false).clicked() {
                        crate::open_url(crate::REPO_URL);
                    }
                });
                ui.add_space(6.0);
                hint(ui, "Si no se ve encima del juego, ponlo en «Ventana sin bordes».");
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = ui.input(|i| i.time);
        self.poll_capture();
        if self.icon.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../res/icon64.rgba"));
            self.icon = Some(ui.ctx().load_texture("icono", img, egui::TextureOptions::LINEAR));
        }

        egui::Panel::top("cabecera")
            .show_separator_line(false)
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 22, right: 22, top: 18, bottom: 0 }))
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("estado")
            .show_separator_line(false)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(22, 10)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    hint(ui, "Los cambios se aplican al instante.");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if now - self.saved_at < 1.5 {
                            ui.label(RichText::new("✔ Guardado").size(12.5).color(ACCENT_HI));
                        } else if main_hwnd().is_null() {
                            ui.label(RichText::new("El cronómetro no está abierto").size(12.5).color(DANGER));
                        }
                    });
                });
            });
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 22, right: 22, top: 16, bottom: 6 }))
            .show(ui, |ui| match self.tab {
                Tab::Timers => self.timers_tab(ui),
                Tab::Look => self.look_tab(ui),
                Tab::General => self.general_tab(ui),
            });

        self.sync(now);
        let next = if self.capture.is_some() { 0.03 } else { 0.5 };
        ui.ctx().request_repaint_after(Duration::from_secs_f64(next));
    }
}

fn setup_style(ctx: &egui::Context) {
    // Segoe UI de Windows para que se vea nativo de Windows 11.
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
    let load = |fonts: &mut FontDefinitions, key: &str, file: &str| -> bool {
        match std::fs::read(dir.clone() + file) {
            Ok(bytes) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let mut normal = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut bold = normal.clone();
    if load(&mut fonts, "segoe", "segoeui.ttf") {
        normal.insert(0, "segoe".into());
        bold.insert(0, "segoe".into());
    }
    if load(&mut fonts, "segoe_sb", "seguisb.ttf") {
        bold.insert(0, "segoe_sb".into());
    }
    if load(&mut fonts, "symbols", "seguisym.ttf") {
        normal.push("symbols".into());
        bold.push("symbols".into());
    }
    fonts.families.insert(FontFamily::Proportional, normal);
    fonts.families.insert(semibold(), bold);
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(14.0, 6.0);
        s.spacing.interact_size = vec2(40.0, 30.0);
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = CARD;
        v.override_text_color = None;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
        v.selection.stroke = Stroke::new(1.0, ACCENT_HI);
        v.hyperlink_color = ACCENT_HI;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(10);
        let wv = &mut v.widgets;
        for (st, fill) in [(&mut wv.inactive, FIELD), (&mut wv.hovered, CARD_HI), (&mut wv.active, CARD_HI), (&mut wv.open, CARD_HI)] {
            st.bg_fill = fill;
            st.weak_bg_fill = fill;
            st.corner_radius = CornerRadius::same(8);
            st.bg_stroke = Stroke::new(1.0, LINE);
            st.fg_stroke = Stroke::new(1.5, TEXT);
        }
        wv.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.7));
        wv.active.bg_stroke = Stroke::new(1.0, ACCENT);
        wv.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        wv.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        wv.noninteractive.corner_radius = CornerRadius::same(8);
    });
}

pub fn run() {
    // Una sola ventana de configuración: si ya hay una, se trae al frente.
    let name = w("Local\\EctoCrono.Config");
    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let t = w(util::CONFIG_TITLE);
            let h = FindWindowW(std::ptr::null(), t.as_ptr());
            if !h.is_null() {
                ShowWindow(h, SW_RESTORE);
                SetForegroundWindow(h);
            }
            return;
        }
    }
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(capture_hook), crate::hinstance(), 0) };

    let icon = egui::IconData { rgba: include_bytes!("../res/icon64.rgba").to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(util::CONFIG_TITLE)
            .with_inner_size(Vec2::new(860.0, 640.0))
            .with_min_inner_size(Vec2::new(760.0, 520.0))
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        util::CONFIG_TITLE,
        options,
        Box::new(|cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    );
    if !hook.is_null() {
        unsafe { UnhookWindowsHookEx(hook) };
    }
}
