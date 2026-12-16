//! 24 kHz mono 16-bit PCM microphone capture and playback for voice calls:
//! winmm on Windows, cpal (CoreAudio / ALSA) on macOS and Linux. Both expose `Mic` and `Player`.
#[cfg(not(windows))]
#[path = "audio_unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "audio_win.rs"]
mod imp;

pub use imp::{Mic, Player};

pub const SAMPLE_RATE: u32 = 24_000;

/// Loudness of a PCM16 chunk mapped to 0..1 (-50 dB to -10 dB), like Devin's mic meter.
pub fn level(pcm: &[u8]) -> f32 {
    let (sum, count) = pcm.chunks_exact(2).fold((0f32, 0usize), |(sum, count), b| {
        let v = i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.;
        (sum + v * v, count + 1)
    });
    if count == 0 || sum == 0. {
        return 0.;
    }
    let db = 20. * (sum / count as f32).sqrt().log10();
    ((db + 50.) / 40.).clamp(0., 1.)
}
