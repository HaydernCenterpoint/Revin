use crate::{audio, ws::WsTransport};
use crate::ui::Context;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use crate::platform::background;

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
}

pub const DICTATION_TIP: &str = if cfg!(windows) {
    "Dictate with Windows voice typing"
} else if cfg!(target_os = "macos") {
    "Dictate with macOS Dictation"
} else {
    "Dictation"
};

/// Opens Windows voice typing (Win+H), which types dictated speech into the focused text field.
#[cfg(windows)]
pub fn start_dictation() -> Result<(), &'static str> {
    const VK_LWIN: u8 = 0x5B;
    const VK_H: u8 = 0x48;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    unsafe {
        keybd_event(VK_LWIN, 0, 0, 0);
        keybd_event(VK_H, 0, 0, 0);
        keybd_event(VK_H, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_LWIN, 0, KEYEVENTF_KEYUP, 0);
    }
    Ok(())
}

/// macOS Dictation and Linux have no API an app can trigger, so this explains what to do instead.
#[cfg(not(windows))]
pub fn start_dictation() -> Result<(), &'static str> {
    Err(if cfg!(target_os = "macos") {
        "Press Fn twice (or your Dictation shortcut) to dictate into the prompt."
    } else {
        "Linux has no built-in dictation. Type your prompt, or start a voice call from a Devin Cloud session."
    })
}

/// Text-to-speech programs that read stdin aloud: Windows speech, `say` on macOS, eSpeak or
/// speech-dispatcher on Linux. The first one that starts is used.
fn speech_commands() -> Vec<Command> {
    let command = |program: &str, args: &[&str]| {
        let mut cmd = Command::new(program);
        cmd.args(args);
        cmd
    };
    if cfg!(windows) {
        let script = "[Console]::InputEncoding = [Text.Encoding]::UTF8; \
            Add-Type -AssemblyName System.Speech; \
            $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
            $s.Speak([Console]::In.ReadToEnd())";
        vec![command("powershell", &["-NoProfile", "-NonInteractive", "-Command", script])]
    } else if cfg!(target_os = "macos") {
        vec![command("say", &["-f", "-"])]
    } else {
        vec![
            command("espeak-ng", &["--stdin"]),
            command("espeak", &["--stdin"]),
            command("spd-say", &["-w", "-e"]),
        ]
    }
}

/// Plain text suitable for reading aloud: code blocks and markdown symbols removed, capped in length.
pub fn speakable(text: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let clean: String = line
            .chars()
            .filter(|c| !matches!(c, '*' | '#' | '`' | '>' | '_'))
            .collect();
        let clean = clean.trim();
        if !clean.is_empty() {
            out.push_str(clean);
            out.push(' ');
        }
    }
    out.trim().chars().take(1500).collect()
}

/// Reads text aloud with the system speech synthesizer.
#[derive(Default)]
pub struct Speaker {
    child: Option<Child>,
}

impl Speaker {
    pub fn speak(&mut self, text: &str) {
        self.stop();
        if text.is_empty() {
            return;
        }
        let spawned = speech_commands().into_iter().find_map(|mut cmd| {
            background(&mut cmd)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        });
        let Some(mut child) = spawned else {
            return;
        };
        // Written on a thread so a slow speech program start never blocks the UI on a full pipe.
        if let Some(mut stdin) = child.stdin.take() {
            let text = text.to_owned();
            thread::spawn(move || {
                let _ = stdin.write_all(text.as_bytes());
            });
        }
        self.child = Some(child);
    }

    pub fn speaking(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn speakable_skips_code_and_markdown() {
    let reply = "## Done\nFixed **two** bugs.\n```rust\nfn main() {}\n```\nAll `tests` pass.";
    assert_eq!(speakable(reply), "Done Fixed two bugs. All tests pass.");
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for group in data.chunks(3) {
        let n = group.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= group.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn b64_decode(text: &str) -> Vec<u8> {
    let mut table = [255u8; 256];
    for (value, byte) in B64.iter().enumerate() {
        table[*byte as usize] = value as u8;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = table[c as usize];
        if v == 255 {
            continue;
        }
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub enum CallKind {
    /// Devin's realtime voice agent, attached to a Devin Cloud session.
    Cloud,
    /// Windows speech recognition feeding a local session, replies spoken aloud.
    Local,
}

enum CallEvent {
    Live,
    Turn { user: bool, text: String },
    Heard(String),
    Ended(Option<String>),
}

/// A live voice conversation with Devin.
pub struct Call {
    pub kind: CallKind,
    pub connected_at: Option<Instant>,
    pub muted: Arc<AtomicBool>,
    pub deafened: Arc<AtomicBool>,
    /// Microphone level in percent, drives the waveform.
    pub volume: Arc<AtomicU32>,
    /// Recent mic levels (0..1), oldest first, for the call bar waveform.
    pub levels: Vec<f32>,
    /// Push-to-talk (Space) is held.
    pub talking: bool,
    last_level: Instant,
    /// Latest spoken line, shown in the call bar.
    pub caption: String,
    /// Speech recognized on a local call that has not been sent to Devin yet.
    pub heard: String,
    pub ended: Option<Option<String>>,
    events: Receiver<CallEvent>,
    stop: Arc<AtomicBool>,
    recognizer: Option<Child>,
}

impl Call {
    fn new(kind: CallKind) -> (Self, Sender<CallEvent>) {
        let (tx, events) = mpsc::channel();
        let call = Self {
            kind,
            connected_at: None,
            muted: Arc::default(),
            deafened: Arc::default(),
            volume: Arc::default(),
            levels: vec![0.; 24],
            talking: false,
            last_level: Instant::now(),
            caption: String::new(),
            heard: String::new(),
            ended: None,
            events,
            stop: Arc::default(),
            recognizer: None,
        };
        (call, tx)
    }

    /// Calls the Devin Cloud session `devin_id` the way the Devin app does:
    /// /voice/{id}/realtime hands out a voice agent socket that streams 24 kHz PCM both ways.
    pub fn cloud(ctx: Context, devin_id: String, org_id: String) -> Self {
        let (call, tx) = Self::new(CallKind::Cloud);
        let shared = (call.muted.clone(), call.deafened.clone(), call.volume.clone(), call.stop.clone());
        thread::spawn(move || {
            let result = run_cloud(&ctx, &devin_id, &org_id, &tx, shared);
            let _ = tx.send(CallEvent::Ended(result.err()));
            ctx.request_repaint();
        });
        call
    }

    /// Listens with Windows speech recognition. Recognized phrases collect in `heard`.
    /// macOS and Linux have no speech recognition a desktop app can drive from the command line,
    /// so there the call ends right away with a hint to call a Devin Cloud session instead.
    pub fn local(ctx: Context) -> Self {
        let (mut call, tx) = Self::new(CallKind::Local);
        if !cfg!(windows) {
            call.ended = Some(Some(
                "Local voice calls use Windows speech recognition. On macOS and Linux, start the call from a Devin Cloud session.".into(),
            ));
            return call;
        }
        let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
            Add-Type -AssemblyName System.Speech; \
            $r = New-Object System.Speech.Recognition.SpeechRecognitionEngine; \
            $r.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar)); \
            $r.SetInputToDefaultAudioDevice(); \
            Register-ObjectEvent $r SpeechRecognized -SourceIdentifier heard | Out-Null; \
            $r.RecognizeAsync([System.Speech.Recognition.RecognizeMode]::Multiple); \
            [Console]::Out.WriteLine('READY'); \
            while ($true) { \
              [Console]::Out.WriteLine('L ' + $r.AudioLevel); \
              foreach ($e in @(Get-Event -SourceIdentifier heard -ErrorAction SilentlyContinue)) { \
                $res = $e.SourceEventArgs.Result; \
                if ($res.Confidence -gt 0.3) { [Console]::Out.WriteLine('T ' + $res.Text) }; \
                Remove-Event -EventIdentifier $e.EventIdentifier \
              }; \
              Start-Sleep -Milliseconds 80 \
            }";
        let spawned = background(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => {
                call.ended = Some(Some(format!("Could not start Windows speech recognition: {e}")));
                return call;
            }
        };
        let stdout = child.stdout.take();
        call.recognizer = Some(child);
        let volume = call.volume.clone();
        thread::spawn(move || {
            for line in stdout.into_iter().flat_map(|s| BufReader::new(s).lines()).map_while(Result::ok) {
                if line == "READY" {
                    let _ = tx.send(CallEvent::Live);
                } else if let Some(level) = line.strip_prefix("L ") {
                    volume.store(level.trim().parse().unwrap_or(0), Ordering::Relaxed);
                    continue;
                } else if let Some(text) = line.strip_prefix("T ") {
                    let _ = tx.send(CallEvent::Heard(text.trim().to_string()));
                }
                ctx.request_repaint();
            }
            let _ = tx.send(CallEvent::Ended(Some("Windows speech recognition stopped.".into())));
            ctx.request_repaint();
        });
        call
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn is_deafened(&self) -> bool {
        self.deafened.load(Ordering::Relaxed)
    }

    pub fn toggle(flag: &AtomicBool) {
        flag.fetch_xor(true, Ordering::Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    /// Applies background events. `ignore_speech` drops phrases picked up while Devin is talking.
    pub fn poll(&mut self, ignore_speech: bool) {
        if self.last_level.elapsed() >= Duration::from_millis(70) {
            self.last_level = Instant::now();
            let level = if self.is_muted() { 0. } else { self.volume.load(Ordering::Relaxed) as f32 / 100. };
            self.levels.remove(0);
            self.levels.push(level);
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                CallEvent::Live => self.connected_at = Some(Instant::now()),
                CallEvent::Turn { user, text } => {
                    self.caption = if user { format!("You: {text}") } else { format!("Devin: {text}") };
                }
                CallEvent::Heard(text) if !ignore_speech && !self.is_muted() && !text.is_empty() => {
                    self.caption = format!("You: {text}");
                    if !self.heard.is_empty() {
                        self.heard.push(' ');
                    }
                    self.heard.push_str(&text);
                }
                CallEvent::Heard(_) => {}
                CallEvent::Ended(reason) => self.ended = Some(reason),
            }
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(mut child) = self.recognizer.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

type CallFlags = (Arc<AtomicBool>, Arc<AtomicBool>, Arc<AtomicU32>, Arc<AtomicBool>);

/// Splits "wss://host/path?query" into host and path-with-query for WinHTTP.
fn split_wss(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("wss://")?;
    let slash = rest.find('/').unwrap_or(rest.len());
    let path = if slash == rest.len() { "/" } else { &rest[slash..] };
    Some((&rest[..slash], path))
}

fn run_cloud(ctx: &Context, devin_id: &str, org_id: &str, tx: &Sender<CallEvent>, flags: CallFlags) -> Result<(), String> {
    let (muted, deafened, volume, stop) = flags;
    let creds = crate::cloud::Credentials::load().ok_or("No Devin credentials found. Sign in first.")?;
    let token = crate::cloud::exchange_devin_token(&creds)?;
    let org = if org_id.is_empty() { creds.org_id.clone() } else { org_id.to_string() };
    let api_host = creds.devin_api_url.trim_start_matches("https://").split('/').next().unwrap_or("api.devin.ai");
    let origin = format!("https://{}", creds.devin_webapp_host);
    let path = format!(
        "/voice/{devin_id}/realtime?token={}&org_id={}",
        crate::ws::percent_encode(&token),
        crate::ws::percent_encode(&org)
    );
    let control = WsTransport::connect(ctx.clone(), api_host, &path, &origin).map_err(|e| e.to_string())?;
    control.send_raw(json!({ "type": "start" }));

    let mut last_ping = Instant::now();
    let mut end_after_reply = false;
    let handle_control = |msg: Value, end_after_reply: &mut bool| -> Result<Option<Value>, String> {
        match msg["type"].as_str().unwrap_or_default() {
            "session" => return Ok(Some(msg)),
            "user_transcript" => {
                let text = msg["text"].as_str().unwrap_or_default().to_string();
                let _ = tx.send(CallEvent::Turn { user: true, text });
                ctx.request_repaint();
            }
            "devin_message" if msg["end_call"].as_bool() == Some(true) => *end_after_reply = true,
            "error" => return Err("Devin's voice model reported an error.".into()),
            _ => {}
        }
        Ok(None)
    };

    let session = loop {
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        match control.events.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(msg)) => {
                if let Some(session) = handle_control(msg, &mut end_after_reply)? {
                    break session;
                }
            }
            Ok(Err(e)) => return Err(voice_close_reason(&e.to_string())),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("The voice call closed.".into()),
        }
    };
    let url = session["url"].as_str().unwrap_or_default();
    let (agent_host, agent_path) = split_wss(url).ok_or("Devin sent an unexpected voice agent address.")?;
    let agent = WsTransport::connect(ctx.clone(), agent_host, agent_path, &origin).map_err(|e| e.to_string())?;
    agent.send_raw(json!({ "type": "conversation_initiation_client_data" }));

    let player = audio::Player::open()?;
    let (_mic, chunks) = audio::Mic::open()?;
    let _ = tx.send(CallEvent::Live);
    ctx.request_repaint();

    while !stop.load(Ordering::SeqCst) {
        while let Ok(pcm) = chunks.try_recv() {
            let silent = muted.load(Ordering::Relaxed);
            let level = if silent { 0. } else { audio::level(&pcm) };
            volume.store((level * 100.) as u32, Ordering::Relaxed);
            // Muted calls keep streaming silence so the agent's turn timing stays intact.
            let payload = if silent { vec![0u8; pcm.len()] } else { pcm };
            agent.send_raw(json!({ "user_audio_chunk": b64_encode(&payload) }));
            ctx.request_repaint();
        }
        while let Ok(event) = agent.events.try_recv() {
            let msg = event.map_err(|e| e.to_string())?;
            match msg["type"].as_str().unwrap_or_default() {
                "audio" if !deafened.load(Ordering::Relaxed) => {
                    player.play(b64_decode(msg["audio_event"]["audio_base_64"].as_str().unwrap_or_default()));
                }
                "interruption" => player.interrupt(),
                "ping" => agent.send_raw(json!({ "type": "pong", "event_id": msg["ping_event"]["event_id"] })),
                "agent_response" => {
                    let text = msg["agent_response_event"]["agent_response"].as_str().unwrap_or_default().trim();
                    if !text.is_empty() {
                        let _ = tx.send(CallEvent::Turn { user: false, text: text.to_string() });
                        ctx.request_repaint();
                    }
                }
                _ => {}
            }
        }
        while let Ok(event) = control.events.try_recv() {
            let msg = event.map_err(|e| voice_close_reason(&e.to_string()))?;
            handle_control(msg, &mut end_after_reply)?;
        }
        if end_after_reply && !player.playing() {
            return Ok(());
        }
        if last_ping.elapsed() >= Duration::from_secs(20) {
            control.send_raw(json!({ "type": "ping" }));
            last_ping = Instant::now();
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Turns the server's close reasons into the messages the Devin app shows.
fn voice_close_reason(raw: &str) -> String {
    let known = [
        ("Too many calls", "Too many voice calls are running. Try again in a moment."),
        ("A voice call is already active", "A voice call is already active for this session."),
        ("Voice mode is not enabled", "Voice mode is not enabled for your Devin organization."),
        ("Voice calls are not available in Free mode", "Voice calls are not available on the Free plan."),
        ("Voice call has ended", "The voice call ended."),
    ];
    known
        .iter()
        .find(|(reason, _)| raw.contains(reason))
        .map(|(_, message)| message.to_string())
        .unwrap_or_else(|| format!("Voice call closed: {raw}"))
}

#[test]
fn base64_round_trip() {
    for data in [&b""[..], b"a", b"ab", b"abc", b"\x00\xff\x10devin"] {
        assert_eq!(b64_decode(&b64_encode(data)), data);
    }
    assert_eq!(b64_encode(b"Devin"), "RGV2aW4=");
    assert_eq!(split_wss("wss://agent.example/v1/convai?sig=1"), Some(("agent.example", "/v1/convai?sig=1")));
}

#[test]
#[ignore = "opens the real microphone"]
fn microphone_records_chunks() {
    let (_mic, chunks) = audio::Mic::open().expect("microphone");
    let mut peak = 0f32;
    for _ in 0..20 {
        let pcm = chunks.recv_timeout(Duration::from_secs(2)).expect("chunk");
        assert_eq!(pcm.len(), 4800);
        peak = peak.max(audio::level(&pcm));
    }
    eprintln!("mic peak level {peak:.2}");
    // Silent PCM exercises waveOut without making a sound.
    let player = audio::Player::open().expect("speakers");
    player.play(vec![0u8; 4800]);
    thread::sleep(Duration::from_millis(50));
    assert!(player.playing());
    thread::sleep(Duration::from_millis(400));
    assert!(!player.playing());
}

