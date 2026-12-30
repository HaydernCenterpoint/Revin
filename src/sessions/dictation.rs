//! Speech to text for the prompt: the microphone records until the user is done, and a model on
//! this computer turns the recording into text.
use super::*;
use crate::{audio, speech};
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
    /// The speech model is not on this computer yet.
    Offer,
    Installing(speech::Install),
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

/// Puts what was said after what is already written.
fn append(draft: &mut String, text: &str) {
    if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
        draft.push(' ');
    }
    draft.push_str(text);
}

impl Dictation {
    pub(crate) fn active(&self) -> bool {
        !matches!(self.stage, Stage::Idle)
    }

    pub(super) fn owns_draft(&self, tab: u64) -> bool {
        self.tab == tab && matches!(self.stage, Stage::Recording { .. } | Stage::Writing(_) | Stage::Failed)
    }

    fn write(&mut self, ctx: &Context, fast: bool) {
        let (tx, rx) = mpsc::channel();
        let (pcm, ctx) = (self.pcm.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(speech::transcribe(&pcm, fast));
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
    #[cfg(test)]
    pub(crate) fn preview_recording(&mut self, pcm: Vec<u8>) {
        assert!(self.codex_dictation());
        self.chat.tab_id = Chat::next_tab_id();
        self.desktop.dictation = Dictation {
            levels: pcm.chunks(audio::SAMPLE_RATE as usize / 5).map(audio::level).collect(),
            pcm,
            tab: self.chat.tab_id,
            ..Default::default()
        };
        self.finish_dictation();
    }

    fn codex_dictation(&self) -> bool {
        if self.chatting {
            matches!(&self.chat.backend, Backend::Acp { name, .. } if name.to_lowercase().contains("codex"))
        } else {
            self.prefs.selected_acp_agent == "codex-acp" && self.third_party_agent()
        }
    }

    fn start_dictation(&mut self) {
        self.focus_prompt = true;
        if !speech::SUPPORTED {
            if let Err(hint) = voice::start_dictation() {
                self.notice = hint.into();
            }
            return;
        }
        if !speech::installed(self.prefs.desktop.speech_fast) {
            self.desktop.dictation.stage = Stage::Offer;
            return;
        }
        match audio::Mic::open() {
            Ok((mic, chunks)) => {
                if self.chat.tab_id == 0 {
                    self.chat.tab_id = Chat::next_tab_id();
                }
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
        dictation.write(&self.ctx, self.prefs.desktop.speech_fast);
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
        if let Stage::Installing(install) = &self.desktop.dictation.stage
            && let Some(result) = install.finished()
        {
            match result {
                Ok(()) => {
                    self.desktop.dictation.stage = Stage::Idle;
                    self.notice = "Voice typing is ready. Press the microphone and speak.".into();
                }
                Err(error) => {
                    self.desktop.dictation.stage = Stage::Offer;
                    self.notice = format!("Voice typing could not be set up. {error}");
                }
            }
        }
        let Stage::Writing(rx) = &self.desktop.dictation.stage else { return };
        match rx.try_recv() {
            Ok(Ok(text)) => {
                let tab = std::mem::take(&mut self.desktop.dictation).tab;
                let text = text.trim();
                if text.is_empty() {
                    self.notice = "I could not make out any words.".into();
                } else if self.chat.tab_id == tab {
                    append(&mut self.draft, text);
                    self.focus_prompt = true;
                } else if let Some(other) = self.background.iter_mut().find(|other| other.chat.tab_id == tab) {
                    append(&mut other.draft, text);
                    self.notice = "Voice typing added text to the original draft.".into();
                } else {
                    self.notice = "The original tab was closed. No text was added here.".into();
                }
            }
            Ok(Err(error)) => {
                self.desktop.dictation.stage = Stage::Failed;
                self.notice = format!("Could not turn your speech into text: {error}");
            }
            Err(TryRecvError::Disconnected) => {
                self.desktop.dictation.stage = Stage::Failed;
                self.notice = "Voice typing stopped. Try again or discard the recording.".into();
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    /// The microphone, or what takes its place while it is in use. Its right edge is at `right`.
    /// Returns the left edge.
    pub(crate) fn dictation_button(&mut self, ui: &mut Ui, right: f32, y: f32) -> f32 {
        let p = ui.painter().clone();
        let dictation = &self.desktop.dictation;
        let codex = self.codex_dictation() && speech::SUPPORTED;
        if matches!(dictation.stage, Stage::Idle) {
            if self.call.is_some() || self.want_call { return right; }
            let label = codex && !self.chatting && self.view == View::Sessions && right - ui.clip_rect().left() > 255.;
            let width = if label { 88. } else { 26. };
            let r = rect(pos2(right - width, y - 13.), width, 26.);
            let tip = if speech::SUPPORTED {
                "Dictate with on-device Whisper. Review the text before sending. No Devin account needed."
            } else { voice::DICTATION_TIP };
            let mic = hit(ui, r, "voice_mic").on_hover_text(tip);
            mic.widget_info(|| WidgetInfo::labeled(Role::Button, true, if speech::SUPPORTED { "Dictate on device" } else { "System dictation" }));
            if label {
                p.rect_filled(r, 8, theme::primary().gamma_multiply(0.10));
                p.text(r.left_center() + vec2(29., 0.), Align2::LEFT_CENTER, "Dictate", semi(12.), theme::primary());
            }
            p.rect_filled(r, 8, motion::hover_fill(ui.ctx(), &mic, 15));
            art::icon_resp(ui, r.left_center() + vec2(14., 0.), Icon::Mic, 14., if codex { theme::primary() } else { theme::fg2() }, &mic);
            if mic.clicked() {
                self.start_dictation();
            }
            return r.left();
        }
        let fast = self.prefs.desktop.speech_fast;
        let width = match dictation.stage {
            Stage::Failed => 116.,
            Stage::Offer => 200.,
            _ => 168.,
        };
        let pill = rect(pos2(right - width, y - 13.), width, 26.);
        p.rect_filled(pill, 13, theme::tint(26));
        let cancel_r = rect(pill.min, 26., 26.);
        let cancel = hit(ui, cancel_r, "dictation_cancel").on_hover_text(if matches!(dictation.stage, Stage::Offer | Stage::Installing(_)) { "Cancel (Esc)" } else { "Discard the recording (Esc)" });
        art::icon_resp(ui, cancel_r.center(), Icon::Close, 11., theme::fg2(), &cancel);
        let (mut done, mut again, mut get) = (false, false, false);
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
                let finish = hit(ui, done_r, "dictation_done").on_hover_text("Transcribe on this device and add to draft");
                finish.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add to draft"));
                p.circle_filled(done_r.center(), 10., theme::primary());
                snapicon::paint_resp(ui, done_r.center(), Icon::Check, 11., theme::on_primary(), &finish);
                done = finish.clicked();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
            }
            Stage::Writing(_) => {
                let spin = Rect::from_center_size(pos2(middle.x + 7., y), vec2(13., 13.));
                Spinner::new().size(13.).color(theme::fg2()).paint_at(ui, spin);
                centered_label(ui, pos2(middle.x + 21., y), "Transcribing locally", FontId::proportional(12.), theme::fg2(), 112.);
            }
            Stage::Offer => {
                let r = Rect::from_min_max(pos2(middle.x - 2., pill.top()), pill.max);
                let offer = hit(ui, r, "dictation_get").on_hover_text(
                    "Downloads a speech model once. After that your voice is turned into text on this computer and never leaves it",
                );
                let ink = if offer.hovered() { theme::fg() } else { theme::primary() };
                let label = format!("Get Whisper · {} MB", speech::megabytes(fast));
                centered_label(ui, middle, &label, FontId::proportional(12.), ink, 166.);
                get = offer.clicked();
            }
            Stage::Installing(install) => {
                let spin = Rect::from_center_size(pos2(middle.x + 7., y), vec2(13., 13.));
                Spinner::new().size(13.).color(theme::fg2()).paint_at(ui, spin);
                let label = format!("Downloading {}%", install.percent());
                centered_label(ui, pos2(middle.x + 21., y), &label, FontId::proportional(12.), theme::fg2(), 110.);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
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
        } else if get {
            self.desktop.dictation.stage = Stage::Installing(speech::Install::start(&self.ctx, fast));
        } else if done {
            self.finish_dictation();
        } else if again {
            self.desktop.dictation.write(&self.ctx, self.prefs.desktop.speech_fast);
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
}
