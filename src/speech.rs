//! Turns speech into text on this computer with whisper.cpp. The program and its model are
//! downloaded once, from fixed addresses with known checksums. No recording leaves the computer.
use crate::{agent::market, audio, platform, ui::Context};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

const BUILD: &str = "b5907";

struct Download {
    name: &'static str,
    sha256: &'static str,
    bytes: u64,
}

/// The archive for this computer and the program inside it.
const PROGRAM: Option<(Download, &str)> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some((
        Download {
            name: "whisper-bin-x64.zip",
            sha256: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
            bytes: 9_000_000,
        },
        "Release/whisper-cli.exe",
    ))
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some((
        Download {
            name: "whisper-bin-win-cpu-arm64.zip",
            sha256: "4e522946827dcbc517d3cd7ee8d6cfe760e8143076924ac8513622694aa3ccfd",
            bytes: 4_000_000,
        },
        "Release/whisper-cli.exe",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some((
        Download {
            name: "whisper-bin-ubuntu-x64.tar.gz",
            sha256: "a6199027fe5b4239c84171d2bca4c0ff44ec86a515494d5a39b237b212d429bd",
            bytes: 10_000_000,
        },
        "whisper-bin-ubuntu-x64/whisper-cli",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some((
        Download {
            name: "whisper-bin-ubuntu-arm64.tar.gz",
            sha256: "da2e86ac058e1db0281167355428665b82c0d92e4506d186a3894bec55ceefef",
            bytes: 4_000_000,
        },
        "whisper-bin-ubuntu-arm64/whisper-cli",
    ))
} else {
    None
};

pub const SUPPORTED: bool = PROGRAM.is_some();

const FAST: Download = Download {
    name: "ggml-small-q5_1.bin",
    sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    bytes: 190_085_487,
};

const PRECISE: Download = Download {
    name: "ggml-large-v3-turbo-q5_0.bin",
    sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    bytes: 574_041_195,
};

fn model(fast: bool) -> &'static Download {
    if fast { &FAST } else { &PRECISE }
}

pub fn megabytes(fast: bool) -> u64 {
    model(fast).bytes / 1_000_000
}

fn home() -> PathBuf {
    platform::app_dir().join("speech")
}

fn program(home: &Path) -> Option<PathBuf> {
    PROGRAM.map(|(_, cmd)| home.join(BUILD).join(cmd))
}

pub fn installed(fast: bool) -> bool {
    let home = home();
    program(&home).is_some_and(|path| path.is_file()) && home.join(model(fast).name).is_file()
}

/// A download in progress. Dropping it stops the download and removes what was fetched.
pub struct Install {
    rx: Receiver<Result<(), String>>,
    stop: Arc<AtomicBool>,
    part: PathBuf,
    bytes: u64,
}

impl Install {
    pub fn start(ctx: &Context, fast: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (home, model, ctx) = (home(), model(fast), ctx.clone());
        let part = home.join(format!("{}.{}.part", model.name, std::process::id()));
        let (halt, file) = (stop.clone(), part.clone());
        std::thread::spawn(move || {
            let result = install(&home, model, &file, &halt);
            let _ = fs::remove_file(&file);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        Self { rx, stop, part, bytes: model.bytes }
    }

    pub fn finished(&self) -> Option<Result<(), String>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The download stopped.".into())),
        }
    }

    pub fn percent(&self) -> u64 {
        fs::metadata(&self.part).map_or(0, |file| (file.len() * 100 / self.bytes).min(99))
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Waits for a program, and ends it when it is no longer wanted or takes too long.
fn wait(mut child: Child, stop: &AtomicBool, limit: Duration) -> Result<std::process::ExitStatus, String> {
    let since = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }
        if stop.load(Ordering::Relaxed) || since.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err("It was stopped.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn fetch(url: &str, file: &Download, to: &Path, stop: &AtomicBool) -> Result<(), String> {
    let child = platform::curl()
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "-o"])
        .arg(to)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start curl: {e}"))?;
    if !wait(child, stop, Duration::from_secs(3600))?.success() {
        return Err("Check your connection and try again.".into());
    }
    if market::sha256(to)? != file.sha256 {
        return Err("The download is damaged, so it was not kept.".into());
    }
    Ok(())
}

fn install(home: &Path, model: &Download, part: &Path, stop: &AtomicBool) -> Result<(), String> {
    let (archive, cmd) = PROGRAM.as_ref().ok_or("This system has no voice typing.")?;
    fs::create_dir_all(home).map_err(|e| e.to_string())?;
    let target = home.join(BUILD);
    if !target.join(cmd).is_file() {
        let work = tempfile::tempdir_in(home).map_err(|e| e.to_string())?;
        let packed = work.path().join(archive.name);
        let url = format!("https://github.com/ggml-org/whisper.cpp/releases/download/{BUILD}/{}", archive.name);
        fetch(&url, archive, &packed, stop)?;
        let files = work.path().join("files");
        fs::create_dir(&files).map_err(|e| e.to_string())?;
        market::unpack(&packed, archive.name, &files, cmd)?;
        if !files.join(cmd).is_file() {
            return Err("The download does not contain the expected program.".into());
        }
        let _ = fs::remove_dir_all(&target);
        fs::rename(&files, &target).map_err(|e| e.to_string())?;
    }
    let file = home.join(model.name);
    if !file.is_file() {
        let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", model.name);
        fetch(&url, model, part, stop)?;
        fs::rename(part, &file).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn wav(pcm: &[u8]) -> Vec<u8> {
    let rate = audio::SAMPLE_RATE;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend(b"RIFF");
    out.extend((36 + pcm.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    // PCM with one channel of 16 bits.
    for part in [1_u16, 1] {
        out.extend(part.to_le_bytes());
    }
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    for part in [2_u16, 16] {
        out.extend(part.to_le_bytes());
    }
    out.extend(b"data");
    out.extend((pcm.len() as u32).to_le_bytes());
    out.extend(pcm);
    out
}

/// The model looks at 30 seconds at a time. Looking at less is faster when less was said.
fn context(pcm: &[u8]) -> Option<&'static str> {
    let seconds = pcm.len() as f32 / (audio::SAMPLE_RATE * 2) as f32;
    (seconds < 9.).then_some("512")
}

pub fn transcribe(pcm: &[u8], fast: bool) -> Result<String, String> {
    let home = home();
    let program = program(&home).ok_or("This system has no voice typing.")?;
    let work = tempfile::tempdir_in(&home).map_err(|e| e.to_string())?;
    fs::write(work.path().join("speech.wav"), wav(pcm)).map_err(|e| e.to_string())?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() * 3 / 5).clamp(2, 12);
    let mut cmd = Command::new(program);
    // Short relative paths, because the program cannot open every letter a user name can have.
    cmd.current_dir(work.path())
        .args(["-m", &format!("../{}", model(fast).name), "-f", "speech.wav", "-l", "auto", "-nt", "-np", "-sns"])
        .args(["-otxt", "-of", "text", "-t", &threads.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(context) = context(pcm) {
        cmd.args(["-ac", context]);
    }
    let child = platform::background(&mut cmd).spawn().map_err(|e| e.to_string())?;
    let status = wait(child, &AtomicBool::new(false), Duration::from_secs(600))?;
    if status.code() == Some(0xC000_0135_u32 as i32) {
        return Err("Install the Microsoft Visual C++ Redistributable, then try again.".into());
    }
    if !status.success() {
        return Err(format!("The speech program stopped ({status})."));
    }
    let text = fs::read(work.path().join("text.txt")).map_err(|e| e.to_string())?;
    Ok(tidy(&String::from_utf8_lossy(&text)))
}

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_have_a_correct_header() {
        let file = wav(&[1, 0, 2, 0]);
        assert_eq!(file.len(), 48);
        assert_eq!((&file[..4], &file[8..16], &file[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 24_000);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 4);
    }

    #[test]
    fn short_recordings_use_a_short_context() {
        let second = audio::SAMPLE_RATE as usize * 2;
        assert_eq!(context(&vec![0; second * 5]), Some("512"));
        assert_eq!(context(&vec![0; second * 12]), None);
        assert_eq!(tidy(" Sửa lỗi.\n Chạy test.\n"), "Sửa lỗi. Chạy test.");
    }

    /// `SPEECH=file.wav`, 24 kHz, mono, 16 bits. Downloads the model when it is missing.
    #[test]
    #[ignore = "downloads a speech model"]
    fn live_transcription() {
        let file = fs::read(std::env::var_os("SPEECH").unwrap()).unwrap();
        let fast = std::env::var_os("PRECISE").is_none();
        if !installed(fast) {
            let part = home().join("test.part");
            install(&home(), model(fast), &part, &AtomicBool::new(false)).unwrap();
        }
        let since = Instant::now();
        println!("SPEECH {} in {:?}", transcribe(&file[44..], fast).unwrap(), since.elapsed());
    }
}
