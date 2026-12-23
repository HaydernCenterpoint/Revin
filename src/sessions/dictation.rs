//! Speech to text for the prompt, the way the Devin app does it: the microphone records until the
//! user is done, and Devin's transcription service turns the recording into text.
use super::*;
use crate::audio;
use serde_json::json;
use snapicon::Icon;
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};

const LONGEST: usize = 5 * 60 * audio::SAMPLE_RATE as usize * 2;
const BARS: usize = 14;

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Recording {
        _mic: audio::Mic,
        chunks: Receiver<Vec<u8>>,
        since: Instant,
    },
    Writing(Receiver<Result<String, String>>),
    /// The recording is kept, so that nothing has to be said twice.
    Failed,
}

#[derive(Default)]
pub struct Dictation {
    stage: Stage,
    pcm: Vec<u8>,
    levels: Vec<f32>,
    /// The tab whose prompt gets the text.
    tab: u64,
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

fn transcribe(pcm: &[u8]) -> Result<String, String> {
    let creds = cloud::Credentials::load().ok_or("Sign in to Devin first.")?;
    let url = format!("{}/exa.api_server_pb.ApiServerService/GetTranscription", creds.api_server_url);
    let body = json!({
        "metadata": {
            "apiKey": creds.api_key,
            "ideName": "windsurf",
            "ideVersion": "1.141.2",
            "extensionVersion": "0.2.0"
        },
        "audioData": voice::b64_encode(&wav(pcm))
    });
    let headers = [
        ("Content-Type", "application/json"),
        ("Connect-Protocol-Version", "1"),
        ("X-Api-Key", creds.api_key.as_str()),
    ];
    let answer = cloud::curl_json_within(150, "POST", &url, &headers, Some(&body))?;
    Ok(answer["transcribedText"].as_str().unwrap_or_default().trim().to_owned())
}

/// Puts what was said after what is already written.
fn append(draft: &mut String, text: &str) {
    if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
        draft.push(' ');
    }
    draft.push_str(text);
}

impl Dictation {
    fn write(&mut self, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        let (pcm, ctx) = (self.pcm.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(transcribe(&pcm));
            ctx.request_repaint();
        });
        self.stage = Stage::Writing(rx);
    }

    /// Takes in what the microphone heard. Returns whether the longest recording is reached.
    fn listen(&mut self) -> Result<bool, String> {
        let Stage::Recording { chunks, .. } = &self.stage else { return Ok(false) };
        loop {
            match chunks.try_recv() {
                Ok(chunk) => {
                    self.levels.push(audio::level(&chunk));
                    self.pcm.extend(chunk);
                }
                Err(TryRecvError::Empty) => return Ok(self.pcm.len() >= LONGEST),
                Err(TryRecvError::Disconnected) => return Err("The microphone was disconnected.".into()),
            }
        }
    }
}

impl App {
    fn start_dictation(&mut self) {
        self.focus_prompt = true;
        if !self.auth.is_ready() {
            // Without a Devin account the system's own dictation is all there is.
            if let Err(hint) = voice::start_dictation() {
                self.notice = hint.into();
            }
            return;
        }
        match audio::Mic::open() {
            Ok((mic, chunks)) => {
                self.desktop.dictation = Dictation {
                    stage: Stage::Recording { _mic: mic, chunks, since: Instant::now() },
                    tab: self.chat.tab_id,
                    ..Default::default()
                };
            }
            Err(error) => self.notice = error,
        }
    }

    fn finish_dictation(&mut self) {
        let dictation = &mut self.desktop.dictation;
        let _ = dictation.listen();
        if dictation.levels.iter().all(|level| *level < 0.12) {
            *dictation = Dictation::default();
            self.notice = "I could not hear anything. Check your microphone.".into();
            return;
        }
        dictation.write(&self.ctx);
    }

    pub(crate) fn poll_dictation(&mut self) {
        match self.desktop.dictation.listen() {
            Ok(true) => self.finish_dictation(),
            Ok(false) => {}
            Err(error) => {
                self.notice = error;
                self.finish_dictation();
            }
        }
        let Stage::Writing(rx) = &self.desktop.dictation.stage else { return };
        match rx.try_recv() {
            Ok(Ok(text)) => {
                let tab = std::mem::take(&mut self.desktop.dictation).tab;
                if text.is_empty() {
                    self.notice = "I could not make out any words.".into();
                } else if let Some(other) =
                    self.background.iter_mut().find(|other| other.chat.tab_id == tab && self.chat.tab_id != tab)
                {
                    append(&mut other.draft, &text);
                } else {
                    append(&mut self.draft, &text);
                    self.focus_prompt = true;
                }
            }
            Ok(Err(error)) => {
                self.desktop.dictation.stage = Stage::Failed;
                self.notice = format!("Could not turn your speech into text: {error}");
            }
            Err(_) => {}
        }
    }

    /// The microphone, or what takes its place while it is in use. Its right edge is at `right`.
    /// Returns the left edge.
    pub(crate) fn dictation_button(&mut self, ui: &mut Ui, right: f32, y: f32) -> f32 {
        let p = ui.painter().clone();
        let dictation = &self.desktop.dictation;
        if matches!(dictation.stage, Stage::Idle) {
            let r = Rect::from_center_size(pos2(right - 13., y), vec2(26., 26.));
            let tip = if self.auth.is_ready() { "Dictate" } else { voice::DICTATION_TIP };
            let mic = hit(ui, r, "voice_mic").on_hover_text(tip);
            art::icon_resp(ui, r.center(), Icon::Mic, 13.5, theme::fg2(), &mic);
            if mic.clicked() {
                self.start_dictation();
            }
            return r.left();
        }
        let failed = matches!(dictation.stage, Stage::Failed);
        let width = if failed { 116. } else { 168. };
        let pill = rect(pos2(right - width, y - 13.), width, 26.);
        p.rect_filled(pill, 13, theme::tint(26));
        let cancel_r = rect(pill.min, 26., 26.);
        let cancel = hit(ui, cancel_r, "dictation_cancel").on_hover_text("Discard the recording (Esc)");
        art::icon_resp(ui, cancel_r.center(), Icon::Close, 11., theme::fg2(), &cancel);
        let (mut done, mut again) = (false, false);
        let middle = pos2(pill.left() + 30., y);
        match &dictation.stage {
            Stage::Recording { since, .. } => {
                let shown = dictation.levels.iter().rev().take(BARS).collect::<Vec<_>>();
                for i in 0..BARS {
                    let level = shown.get(BARS - 1 - i).map_or(0., |level| **level);
                    let bar = Rect::from_center_size(pos2(middle.x + 3. + i as f32 * 5., y), vec2(2.6, 3. + level * 15.));
                    p.rect_filled(bar, 1.3, theme::red());
                }
                let seconds = since.elapsed().as_secs();
                let time = format!("{}:{:02}", seconds / 60, seconds % 60);
                let font = FontId::proportional(11.5);
                p.text(pos2(pill.right() - 30., y), Align2::RIGHT_CENTER, time, font, theme::fg2());
                let done_r = Rect::from_center_size(pos2(pill.right() - 13., y), vec2(22., 22.));
                let finish = hit(ui, done_r, "dictation_done").on_hover_text("Write it into the prompt");
                p.circle_filled(done_r.center(), 10., theme::primary());
                snapicon::paint_resp(ui, done_r.center(), Icon::Check, 11., theme::on_primary(), &finish);
                done = finish.clicked();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
            }
            Stage::Writing(_) => {
                let spin = Rect::from_center_size(pos2(middle.x + 7., y), vec2(13., 13.));
                Spinner::new().size(13.).color(theme::fg2()).paint_at(ui, spin);
                centered_label(ui, pos2(middle.x + 21., y), "Writing it down", FontId::proportional(12.), theme::fg2(), 110.);
            }
            _ => {
                let r = Rect::from_min_max(pos2(middle.x - 2., pill.top()), pill.max);
                let retry = hit(ui, r, "dictation_retry").on_hover_text("Your recording is still here");
                let ink = if retry.hovered() { theme::fg() } else { theme::amber() };
                centered_label(ui, middle, "Try again", FontId::proportional(12.), ink, 80.);
                again = retry.clicked();
            }
        }
        if cancel.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.desktop.dictation = Dictation::default();
        } else if done {
            self.finish_dictation();
        } else if again {
            self.desktop.dictation.write(&self.ctx);
        }
        pill.left()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_goes_after_what_is_written() {
        let mut draft = String::new();
        append(&mut draft, "Sửa lỗi.");
        append(&mut draft, "Chạy test.");
        assert_eq!(draft, "Sửa lỗi. Chạy test.");
        draft.push('\n');
        append(&mut draft, "Xong.");
        assert!(draft.ends_with("test.\nXong."));
    }

    #[test]
    fn recordings_have_a_correct_header() {
        let file = wav(&[1, 0, 2, 0]);
        assert_eq!(file.len(), 48);
        assert_eq!((&file[..4], &file[8..16], &file[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 24_000);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 4);
    }

    /// `SPEECH=file.wav`, 24 kHz, mono, 16 bits.
    #[test]
    #[ignore = "sends a recording to Devin"]
    fn live_transcription() {
        let file = fs::read(std::env::var_os("SPEECH").unwrap()).unwrap();
        println!("{}", transcribe(&file[44..]).unwrap());
    }
}
