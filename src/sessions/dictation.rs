//! Delegate dictation to the operating system.
use super::*;
use snapicon::Icon;

impl App {
    pub(crate) fn dictation_button(&mut self, ui: &mut Ui, right: f32, y: f32) -> f32 {
        let r = Rect::from_center_size(pos2(right - 13., y), vec2(26., 26.));
        let mic = hit(ui, r, "voice_mic").on_hover_text(voice::DICTATION_TIP);
        art::icon_resp(ui, r.center(), Icon::Mic, 13.5, theme::fg2(), &mic);
        if mic.clicked() {
            self.focus_prompt = true;
            if let Err(hint) = voice::start_dictation() {
                self.notice = hint.into();
            }
        }
        r.left()
    }
}
