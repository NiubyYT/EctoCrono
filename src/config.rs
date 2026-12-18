//! Configuración: tipos, valores predeterminados y archivo `config.ini` (UTF-8).
//!
//! Se guarda en `%APPDATA%\EctoCrono\config.ini`. Si existe un `config.ini`
//! junto al .exe, se usa ese (modo portátil).

use std::path::PathBuf;

// Códigos de tecla virtual del teclado numérico.
pub const VK_NUM0: u16 = 0x60;

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub secs: u32,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Cuenta hacia arriba (cronómetro), con marcas opcionales.
    Up,
    /// Cuenta regresiva desde `duration`.
    Down,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimerCfg {
    pub name: String,
    pub kind: Kind,
    pub duration: u32,
    pub warn: u32,
    pub marks: Vec<Mark>,
    /// 0xRRGGBB
    pub color: u32,
    /// Tecla en formato del control de Windows: byte bajo = tecla virtual, byte alto = modificadores.
    pub key_start: u16,
    pub key_stop: u16,
    pub sound: bool,
    /// Índice del temporizador que se inicia al detener/terminar este (-1 = ninguno).
    pub chain: i32,
}

impl Default for TimerCfg {
    fn default() -> Self {
        TimerCfg {
            name: "Nuevo".into(),
            kind: Kind::Down,
            duration: 60,
            warn: 10,
            marks: vec![],
            color: 0xFFFFFF,
            key_start: 0,
            key_stop: 0,
            sound: true,
            chain: -1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub timers: Vec<TimerCfg>,
    pub x: i32,
    pub y: i32,
    /// Tamaño en %.
    pub scale: u32,
    /// Opacidad del fondo en %.
    pub bg: u32,
    pub font: String,
    pub only_active: bool,
    pub tenths: bool,
    pub hide_capture: bool,
    pub visible: bool,
    pub key_toggle: u16,
    pub key_stop_all: u16,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            timers: default_timers(),
            x: 40,
            y: 40,
            scale: 100,
            bg: 35,
            font: "Segoe UI".into(),
            only_active: false,
            tenths: false,
            hide_capture: false,
            visible: true,
            key_toggle: VK_NUM0 + 9,
            key_stop_all: VK_NUM0,
        }
    }
}

/// Valores de Phasmophobia (editables desde la configuración).
pub fn default_timers() -> Vec<TimerCfg> {
    vec![
        TimerCfg {
            name: "Cacería".into(),
            kind: Kind::Up,
            color: 0xFF6E6E,
            key_start: VK_NUM0 + 1,
            key_stop: VK_NUM0 + 4,
            chain: 2,
            ..Default::default()
        },
        TimerCfg {
            name: "Incienso".into(),
            kind: Kind::Up,
            marks: marks_from_string("60=Demon, 90=Normal, 180=Spirit"),
            color: 0xAAD2FF,
            key_start: VK_NUM0 + 2,
            key_stop: VK_NUM0 + 5,
            ..Default::default()
        },
        TimerCfg {
            name: "Enfriamiento".into(),
            kind: Kind::Down,
            duration: 25,
            warn: 5,
            color: 0xFFCD78,
            key_start: VK_NUM0 + 3,
            key_stop: VK_NUM0 + 6,
            ..Default::default()
        },
    ]
}

fn fmt_secs(s: u32) -> String {
    if s >= 60 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        s.to_string()
    }
}

pub fn marks_to_string(marks: &[Mark]) -> String {
    marks
        .iter()
        .map(|m| format!("{}={}", fmt_secs(m.secs), m.text))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Lee «60=Demon, 1:30=Normal; 180=Spirit». Ignora lo que no entienda.
pub fn marks_from_string(s: &str) -> Vec<Mark> {
    let mut out: Vec<Mark> = s
        .split([',', ';'])
        .filter_map(|part| {
            let (t, text) = part.split_once('=')?;
            let secs = parse_secs(t.trim())?;
            let text = text.trim();
            (!text.is_empty()).then(|| Mark { secs, text: text.to_string() })
        })
        .collect();
    out.sort_by_key(|m| m.secs);
    out
}

fn parse_secs(t: &str) -> Option<u32> {
    match t.split_once(':') {
        Some((m, s)) => Some(m.trim().parse::<u32>().ok()? * 60 + s.trim().parse::<u32>().ok()?),
        None => t.parse().ok(),
    }
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default()
}

pub fn path() -> PathBuf {
    let portable = exe_dir().join("config.ini");
    if portable.exists() {
        return portable;
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(exe_dir);
    base.join("EctoCrono").join("config.ini")
}

pub fn exists() -> bool {
    path().exists()
}

fn hex(v: &str) -> Option<u32> {
    u32::from_str_radix(v.trim().trim_start_matches('#'), 16).ok()
}

fn boolv(v: &str) -> bool {
    matches!(v.trim(), "1" | "true" | "si" | "sí")
}

pub fn load() -> Config {
    let Ok(text) = std::fs::read_to_string(path()) else {
        return Config::default();
    };
    let mut cfg = Config { timers: vec![], ..Config::default() };
    let mut section = String::new();
    let mut have_timers = false;
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = s.trim().to_string();
            if let Some(n) = section.strip_prefix("Timer").and_then(|n| n.parse::<usize>().ok()) {
                have_timers = true;
                while cfg.timers.len() <= n {
                    cfg.timers.push(TimerCfg::default());
                }
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if section == "General" {
            match k {
                "X" => cfg.x = v.parse().unwrap_or(cfg.x),
                "Y" => cfg.y = v.parse().unwrap_or(cfg.y),
                "Scale" => cfg.scale = v.parse().unwrap_or(cfg.scale),
                "BgOpacity" => cfg.bg = v.parse().unwrap_or(cfg.bg),
                "Font" if !v.is_empty() => cfg.font = v.to_string(),
                "OnlyActive" => cfg.only_active = boolv(v),
                "Tenths" => cfg.tenths = boolv(v),
                "HideFromCapture" => cfg.hide_capture = boolv(v),
                "Visible" => cfg.visible = boolv(v),
                "KeyToggle" => cfg.key_toggle = v.parse().unwrap_or(0),
                "KeyStopAll" => cfg.key_stop_all = v.parse().unwrap_or(0),
                _ => {}
            }
        } else if let Some(n) = section.strip_prefix("Timer").and_then(|n| n.parse::<usize>().ok()) {
            let t = &mut cfg.timers[n];
            match k {
                "Name" => t.name = v.to_string(),
                "Kind" => t.kind = if v.eq_ignore_ascii_case("down") { Kind::Down } else { Kind::Up },
                "Duration" => t.duration = v.parse().unwrap_or(t.duration),
                "Warn" => t.warn = v.parse().unwrap_or(t.warn),
                "Marks" => t.marks = marks_from_string(v),
                "Color" => t.color = hex(v).unwrap_or(t.color),
                "KeyStart" => t.key_start = v.parse().unwrap_or(0),
                "KeyStop" => t.key_stop = v.parse().unwrap_or(0),
                "Sound" => t.sound = boolv(v),
                "Chain" => t.chain = v.parse().unwrap_or(-1),
                _ => {}
            }
        }
    }
    if !have_timers {
        cfg.timers = default_timers();
    }
    cfg.scale = cfg.scale.clamp(50, 400);
    cfg.bg = cfg.bg.min(100);
    cfg
}

pub fn save(cfg: &Config) {
    use std::fmt::Write;
    let b = |v: bool| if v { 1 } else { 0 };
    let mut s = String::new();
    let _ = writeln!(s, "; EctoCrono: configuración. Se puede editar a mano con el programa cerrado.");
    let _ = writeln!(s, "; Teclas: número del control de Windows (byte bajo = tecla, byte alto = Mayús 1, Ctrl 2, Alt 4).");
    let _ = writeln!(s, "[General]");
    let _ = writeln!(s, "X={}\nY={}\nScale={}\nBgOpacity={}\nFont={}", cfg.x, cfg.y, cfg.scale, cfg.bg, cfg.font);
    let _ = writeln!(
        s,
        "OnlyActive={}\nTenths={}\nHideFromCapture={}\nVisible={}\nKeyToggle={}\nKeyStopAll={}",
        b(cfg.only_active),
        b(cfg.tenths),
        b(cfg.hide_capture),
        b(cfg.visible),
        cfg.key_toggle,
        cfg.key_stop_all
    );
    let _ = writeln!(s, "Timers={}", cfg.timers.len());
    for (i, t) in cfg.timers.iter().enumerate() {
        let _ = writeln!(s, "\n[Timer{i}]");
        let _ = writeln!(s, "Name={}", t.name);
        let _ = writeln!(s, "Kind={}", if t.kind == Kind::Down { "down" } else { "up" });
        let _ = writeln!(s, "Duration={}\nWarn={}", t.duration, t.warn);
        let _ = writeln!(s, "Marks={}", marks_to_string(&t.marks));
        let _ = writeln!(s, "Color={:06X}", t.color & 0xFFFFFF);
        let _ = writeln!(s, "KeyStart={}\nKeyStop={}", t.key_start, t.key_stop);
        let _ = writeln!(s, "Sound={}\nChain={}", b(t.sound), t.chain);
    }
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Escribe a un temporal y lo reemplaza, para no dejar el archivo a medias.
    let tmp = p.with_extension("ini.tmp");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_roundtrip() {
        let m = marks_from_string("90=Normal; 60=Demon, 3:00=Spirit, basura, 10=");
        assert_eq!(m.iter().map(|m| m.secs).collect::<Vec<_>>(), vec![60, 90, 180]);
        assert_eq!(marks_from_string(&marks_to_string(&m)), m);
    }
}
