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
