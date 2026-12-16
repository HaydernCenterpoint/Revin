//! 24 kHz mono 16-bit PCM capture and playback through the Windows waveIn / waveOut API.
use std::{
    collections::VecDeque,
    ffi::c_void,
    ptr::{null_mut, read_volatile},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

pub const SAMPLE_RATE: u32 = 24_000;
/// 100 ms per chunk, the same size Devin's pcm-capture worklet sends.
const CHUNK_BYTES: usize = (SAMPLE_RATE / 10) as usize * 2;
const WAVE_MAPPER: u32 = u32::MAX;
const WHDR_DONE: u32 = 1;
const HDR_SIZE: u32 = size_of::<WaveHdr>() as u32;

type HWave = *mut c_void;

#[repr(C)]
struct WaveFormat {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_sec: u32,
    block_align: u16,
    bits: u16,
    extra: u16,
}

#[repr(C)]
struct WaveHdr {
    data: *mut u8,
    len: u32,
    recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut WaveHdr,
    reserved: usize,
}

#[link(name = "winmm", kind = "raw-dylib")]
unsafe extern "system" {
    fn waveInOpen(h: *mut HWave, dev: u32, fmt: *const WaveFormat, cb: usize, inst: usize, flags: u32) -> u32;
    fn waveInPrepareHeader(h: HWave, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveInUnprepareHeader(h: HWave, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveInAddBuffer(h: HWave, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveInStart(h: HWave) -> u32;
    fn waveInReset(h: HWave) -> u32;
    fn waveInClose(h: HWave) -> u32;
    fn waveOutOpen(h: *mut HWave, dev: u32, fmt: *const WaveFormat, cb: usize, inst: usize, flags: u32) -> u32;
    fn waveOutPrepareHeader(h: HWave, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutUnprepareHeader(h: HWave, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutWrite(h: HWave, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutReset(h: HWave) -> u32;
    fn waveOutClose(h: HWave) -> u32;
}

fn pcm_format() -> WaveFormat {
    WaveFormat {
        tag: 1,
        channels: 1,
        rate: SAMPLE_RATE,
        bytes_per_sec: SAMPLE_RATE * 2,
        block_align: 2,
        bits: 16,
        extra: 0,
    }
}

fn header(buf: &mut [u8]) -> WaveHdr {
    WaveHdr {
        data: buf.as_mut_ptr(),
        len: buf.len() as u32,
        recorded: 0,
        user: 0,
        flags: 0,
        loops: 0,
        next: null_mut(),
        reserved: 0,
    }
}

/// The driver sets WHDR_DONE from its own thread, so the flag is read volatile.
fn done(hdr: &WaveHdr) -> bool {
    let flags = unsafe { read_volatile(&hdr.flags) };
    flags & WHDR_DONE != 0
}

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

/// Records the default microphone in 100 ms chunks until dropped.
pub struct Mic {
    stop: Arc<AtomicBool>,
}

impl Mic {
    pub fn open() -> Result<(Self, Receiver<Vec<u8>>), String> {
        let (chunks_tx, chunks) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        thread::spawn(move || record(chunks_tx, ready_tx, stop_thread));
        ready.recv().map_err(|_| "The microphone thread stopped.".to_string())??;
        Ok((Self { stop }, chunks))
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn record(chunks: Sender<Vec<u8>>, ready: Sender<Result<(), String>>, stop: Arc<AtomicBool>) {
    let mut h: HWave = null_mut();
    let rc = unsafe { waveInOpen(&mut h, WAVE_MAPPER, &pcm_format(), 0, 0, 0) };
    if rc != 0 {
        let _ = ready.send(Err(format!("Could not open the microphone (error {rc}).")));
        return;
    }
    let mut bufs: Vec<Vec<u8>> = (0..4).map(|_| vec![0u8; CHUNK_BYTES]).collect();
    let mut hdrs: Vec<WaveHdr> = bufs.iter_mut().map(|b| header(b)).collect();
    unsafe {
        for hdr in &mut hdrs {
            waveInPrepareHeader(h, hdr, HDR_SIZE);
            waveInAddBuffer(h, hdr, HDR_SIZE);
        }
        waveInStart(h);
    }
    let _ = ready.send(Ok(()));
    'run: while !stop.load(Ordering::SeqCst) {
        for (hdr, buf) in hdrs.iter_mut().zip(&bufs) {
            if !done(hdr) {
                continue;
            }
            if chunks.send(buf[..hdr.recorded as usize].to_vec()).is_err() {
                break 'run;
            }
            hdr.flags &= !WHDR_DONE;
            unsafe { waveInAddBuffer(h, hdr, HDR_SIZE) };
        }
        thread::sleep(Duration::from_millis(10));
    }
    unsafe {
        waveInReset(h);
        for hdr in &mut hdrs {
            waveInUnprepareHeader(h, hdr, HDR_SIZE);
        }
        waveInClose(h);
    }
}

enum PlayerCmd {
    Pcm(Vec<u8>),
    Interrupt,
}

/// Plays queued PCM chunks on the default output device.
pub struct Player {
    cmds: Sender<PlayerCmd>,
    playing: Arc<AtomicBool>,
}

impl Player {
    pub fn open() -> Result<Self, String> {
        let (cmds, cmds_rx) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let playing = Arc::new(AtomicBool::new(false));
        let playing_thread = playing.clone();
        thread::spawn(move || playback(cmds_rx, ready_tx, playing_thread));
        ready.recv().map_err(|_| "The speaker thread stopped.".to_string())??;
        Ok(Self { cmds, playing })
    }

    pub fn play(&self, pcm: Vec<u8>) {
        let _ = self.cmds.send(PlayerCmd::Pcm(pcm));
    }

    /// Drops everything queued, used when the user talks over Devin.
    pub fn interrupt(&self) {
        let _ = self.cmds.send(PlayerCmd::Interrupt);
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }
}

fn playback(cmds: Receiver<PlayerCmd>, ready: Sender<Result<(), String>>, playing: Arc<AtomicBool>) {
    let mut h: HWave = null_mut();
    let rc = unsafe { waveOutOpen(&mut h, WAVE_MAPPER, &pcm_format(), 0, 0, 0) };
    if rc != 0 {
        let _ = ready.send(Err(format!("Could not open the speakers (error {rc}).")));
        return;
    }
    let _ = ready.send(Ok(()));
    // Each header stays boxed next to its buffer until the driver marks it done.
    let mut queued: VecDeque<(Box<WaveHdr>, Vec<u8>)> = VecDeque::new();
    loop {
        match cmds.recv_timeout(Duration::from_millis(10)) {
            Ok(PlayerCmd::Pcm(mut pcm)) if pcm.len() >= 2 => {
                let mut hdr = Box::new(header(&mut pcm));
                unsafe {
                    waveOutPrepareHeader(h, &mut *hdr, HDR_SIZE);
                    waveOutWrite(h, &mut *hdr, HDR_SIZE);
                }
                queued.push_back((hdr, pcm));
            }
            Ok(PlayerCmd::Pcm(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(PlayerCmd::Interrupt) => unsafe {
                waveOutReset(h);
            },
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while queued.front().is_some_and(|(hdr, _)| done(hdr)) {
            if let Some((mut hdr, _)) = queued.pop_front() {
                unsafe { waveOutUnprepareHeader(h, &mut *hdr, HDR_SIZE) };
            }
        }
        playing.store(!queued.is_empty(), Ordering::SeqCst);
    }
    unsafe {
        waveOutReset(h);
        for (hdr, _) in &mut queued {
            waveOutUnprepareHeader(h, &mut **hdr, HDR_SIZE);
        }
        waveOutClose(h);
    }
}

