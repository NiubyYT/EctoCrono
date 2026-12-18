//! Utilidades: cadenas anchas de Windows, reloj y sonidos.

use std::sync::OnceLock;
use std::time::Instant;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// Texto Rust → UTF-16 terminado en cero para Win32.
pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Búfer UTF-16 (hasta el primer cero) → String.
pub fn from_w(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// Milisegundos desde que arrancó el programa (monotónico).
pub fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

#[derive(Clone, Copy)]
pub enum Beep {
    /// Se alcanzó una marca (p. ej. «Demon»).
    Mark,
    /// Una cuenta regresiva llegó a cero.
    Done,
}

/// Arma un WAV PCM de 16 bits en memoria con una serie de tonos (Hz, ms).
fn make_wav(notes: &[(f32, u32)]) -> Vec<u8> {
    const SR: u32 = 22050;
    let mut samples: Vec<i16> = Vec::new();
    for &(freq, ms) in notes {
        let n = SR * ms / 1000;
        for i in 0..n {
            let t = i as f32 / SR as f32;
            let attack = i as f32 / (SR as f32 * 0.005);
            let release = (n - i) as f32 / (SR as f32 * 0.04);
            let env = attack.min(release).min(1.0);
            let v = (2.0 * std::f32::consts::PI * freq * t).sin() * env * 0.28;
            samples.push((v * i16::MAX as f32) as i16);
        }
        samples.extend(std::iter::repeat_n(0, (SR * 35 / 1000) as usize));
    }
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SR.to_le_bytes());
    out.extend_from_slice(&(SR * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Suena sin depender del esquema de sonidos de Windows.
pub fn play(kind: Beep) {
    static MARK: OnceLock<Vec<u8>> = OnceLock::new();
    static DONE: OnceLock<Vec<u8>> = OnceLock::new();
    let data = match kind {
        Beep::Mark => MARK.get_or_init(|| make_wav(&[(988.0, 110)])),
        Beep::Done => DONE.get_or_init(|| make_wav(&[(880.0, 120), (1318.5, 180)])),
    };
    unsafe {
        PlaySoundW(
            data.as_ptr() as *const u16,
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

// ---------- Compartido entre el cronómetro y la ventana de configuración ----------

use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const MAIN_CLASS: &str = "EctoCronoMain";
/// Título exacto de la ventana de configuración (el cronómetro ignora sus teclas mientras está al frente).
pub const CONFIG_TITLE: &str = "EctoCrono · Configuración";

pub const WM_APP_RELOAD: u32 = 0x8000 + 4;
pub const WM_APP_EDIT: u32 = 0x8000 + 5;
pub const WM_APP_TEST: u32 = 0x8000 + 6;
pub const WM_APP_QUERY: u32 = 0x8000 + 7;

// Banderas del byte alto de una tecla guardada.
pub const HK_SHIFT: u16 = 1;
pub const HK_CTRL: u16 = 2;
pub const HK_ALT: u16 = 4;
pub const HK_EXT: u16 = 8;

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

/// Nombre legible: «Num 1», «Ctrl + F5», «Re Pág».
pub fn key_label(hk: u16) -> String {
    if hk == 0 {
        return "Sin asignar".into();
    }
    let mods = hk >> 8;
    let vk = norm_vk((hk & 0xFF) as u32, mods & HK_EXT != 0);
    let mut s = String::new();
    if mods & HK_CTRL != 0 {
        s += "Ctrl + ";
    }
    if mods & HK_ALT != 0 {
        s += "Alt + ";
    }
    if mods & HK_SHIFT != 0 {
        s += "Mayús + ";
    }
    let name = match vk {
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x6A => "Num *".into(),
        0x6B => "Num +".into(),
        0x6D => "Num -".into(),
        0x6E => "Num .".into(),
        0x6F => "Num /".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x20 => "Espacio".into(),
        _ => {
            let sc = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) };
            let mut lp = (sc << 16) as i32;
            if mods & HK_EXT != 0 {
                lp |= 1 << 24;
            }
            let mut buf = [0u16; 64];
            if unsafe { GetKeyNameTextW(lp, buf.as_mut_ptr(), 64) } > 0 {
                title_case(&from_w(&buf))
            } else {
                format!("Tecla 0x{vk:02X}")
            }
        }
    };
    s + &name
}

fn title_case(s: &str) -> String {
    s.to_lowercase()
        .split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn startup_enabled() -> bool {
    let (k, v) = (w(RUN_KEY), w("EctoCrono"));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) == 0
    }
}

pub fn startup_set(on: bool) {
    let (k, v) = (w(RUN_KEY), w("EctoCrono"));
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
