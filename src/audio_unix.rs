//! 24 kHz mono 16-bit PCM capture and playback through cpal (CoreAudio on macOS, ALSA on Linux).
use super::SAMPLE_RATE;
use cpal::{
    FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
};

/// 100 ms per chunk, the same size Devin's pcm-capture worklet sends.
const CHUNK_BYTES: usize = (SAMPLE_RATE / 10) as usize * 2;

/// Records the default microphone in 100 ms chunks until dropped.
pub struct Mic {
    _stream: Stream,
}

impl Mic {
    pub fn open() -> Result<(Self, Receiver<Vec<u8>>), String> {
        let device = cpal::default_host().default_input_device().ok_or("No microphone found.")?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Could not open the microphone ({e})."))?;
        let (tx, rx) = mpsc::channel();
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => capture::<f32>(&device, config, tx),
            SampleFormat::I16 => capture::<i16>(&device, config, tx),
            SampleFormat::U16 => capture::<u16>(&device, config, tx),
            other => Err(format!("The microphone uses an unsupported sample format ({other}).")),
        }?;
        stream.play().map_err(|e| format!("Could not start the microphone ({e})."))?;
        Ok((Self { _stream: stream }, rx))
    }
}

/// Mixes the device's frames down to mono, resamples to 24 kHz and sends PCM16 chunks.
fn capture<T>(device: &cpal::Device, config: StreamConfig, tx: Sender<Vec<u8>>) -> Result<Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    let step = config.sample_rate as f32 / SAMPLE_RATE as f32;
    let mut phase = 0f32;
    let mut chunk = Vec::with_capacity(CHUNK_BYTES);
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                for frame in data.chunks(channels) {
                    phase += 1.;
                    while phase >= step {
                        phase -= step;
                        let mono = frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32;
                        chunk.extend_from_slice(&((mono.clamp(-1., 1.) * 32767.) as i16).to_le_bytes());
                        if chunk.len() >= CHUNK_BYTES {
                            let _ = tx.send(std::mem::take(&mut chunk));
                        }
                    }
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Could not open the microphone ({e})."))
}

/// Plays queued PCM chunks on the default output device.
pub struct Player {
    queue: Arc<Mutex<VecDeque<i16>>>,
    _stream: Stream,
}

impl Player {
    pub fn open() -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("No speakers found.")?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("Could not open the speakers ({e})."))?;
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => playback::<f32>(&device, config, queue.clone()),
            SampleFormat::I16 => playback::<i16>(&device, config, queue.clone()),
            SampleFormat::U16 => playback::<u16>(&device, config, queue.clone()),
            other => Err(format!("The speakers use an unsupported sample format ({other}).")),
        }?;
        stream.play().map_err(|e| format!("Could not start the speakers ({e})."))?;
        Ok(Self { queue, _stream: stream })
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, VecDeque<i16>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn play(&self, pcm: Vec<u8>) {
        self.queue().extend(pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
    }

    /// Drops everything queued, used when the user talks over Devin.
    pub fn interrupt(&self) {
        self.queue().clear();
    }

    pub fn playing(&self) -> bool {
        !self.queue().is_empty()
    }
}

/// Pulls 24 kHz samples at the device's rate and copies each one to every output channel.
fn playback<T>(device: &cpal::Device, config: StreamConfig, queue: Arc<Mutex<VecDeque<i16>>>) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels.max(1) as usize;
    let step = SAMPLE_RATE as f32 / config.sample_rate as f32;
    let mut phase = 0f32;
    device
        .build_output_stream::<T, _, _>(
            config,
            move |data: &mut [T], _| {
                let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
                for frame in data.chunks_mut(channels) {
                    let value = queue.front().map_or(0., |s| *s as f32 / 32768.);
                    phase += step;
                    while phase >= 1. {
                        queue.pop_front();
                        phase -= 1.;
                    }
                    frame.fill(T::from_sample(value));
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Could not open the speakers ({e})."))
}
