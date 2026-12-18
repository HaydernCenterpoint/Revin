//! Metrics shared by the session, new task, editor and bot input boxes.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Composer {
    pub inset: f32,
    pub radius: u8,
    min_input: f32,
}

impl Composer {
    pub fn new(width: f32, home: bool) -> Self {
        if width < 540. {
            Self {
                inset: 9.,
                radius: 12,
                min_input: 44.,
            }
        } else {
            Self {
                inset: 13.,
                radius: 20,
                min_input: if home { 68. } else { 54. },
            }
        }
    }

    /// The running Cloud session keeps a full-size prompt even in a narrow split.
    pub fn session(width: f32, running_cloud: bool) -> Self {
        if running_cloud {
            Self {
                inset: 13.,
                radius: 20,
                min_input: 54.,
            }
        } else {
            Self::new(width, false)
        }
    }

    pub fn height(self, ui: &Ui, width: f32, draft: &str, attached: bool, reserved: f32) -> f32 {
        let wrap = (width - 2. * (self.inset + 4.) - reserved).max(1.);
        let input = if draft.is_empty() {
            self.min_input
        } else {
            let text = ui
                .painter()
                .layout(draft.to_owned(), Self::font(), theme::fg(), wrap);
            (text.size().y + 8.).clamp(self.min_input, 250.)
        };
        input + self.inset * 2. + 28. + if attached { 40. } else { 0. }
    }

    fn font() -> FontId {
        FontId::proportional(14.)
    }

    pub fn toolbar_top(self, r: Rect) -> f32 {
        r.bottom() - self.inset - 28.
    }

    pub fn send(self, r: Rect) -> Rect {
        if theme::desktop() {
            rect(
                pos2(r.right() - self.inset - 55., self.toolbar_top(r)),
                55.,
                28.,
            )
        } else {
            rect(r.max - vec2(72., 35.), 56., 26.)
        }
    }
}

impl App {
    /// The action strip stays pinned as the editor grows and starts scrolling.
    pub(super) fn prompt_field(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        home: bool,
        reserved: f32,
        radius: u8,
        running_cloud: bool,
    ) {
        let desktop = theme::desktop();
        let layout = if home {
            Composer::new(r.width(), true)
        } else {
            Composer::session(r.width(), running_cloud)
        };
        let padding = if desktop { layout.inset + 4. } else { 18. };
        let mut top = r.top() + if desktop { padding + 1. } else { 14. };
        let right = r.right() - padding - reserved;
        if !self.attachments.is_empty() {
            let row = rect(
                pos2(r.left() + padding, top),
                right - r.left() - padding,
                24.,
            );
            let mut chips = child(ui, row, "composer_files");
            self.attachment_chips(&mut chips);
            top += if desktop { 40. } else { 28. };
        }
        let bottom = if running_cloud {
            layout.toolbar_top(r)
        } else if desktop {
            layout.toolbar_top(r) - model_picker::extra_height(r.width())
        } else {
            composer_toolbar_top(r) - 4.
        };
        let bounds = Rect::from_min_max(pos2(r.left() + padding, top), pos2(right, bottom));
        let mut input = child(ui, bounds, "prompt");
        let id = if home {
            Id::unique("home_prompt")
        } else {
            Id::unique(("chat_prompt", self.chat.tab_id))
        };
        let queue_hint = running_cloud && self.prefs.desktop.queue && !self.chat.stopped;
        let hint = match (desktop, home) {
            (false, true) => "What should Devin work on?",
            (false, false) => "Ask Devin a follow-up",
            (true, true) => "Describe a task for Devin...",
            _ if !self.chat.waiting => "Ask a question or give direction",
            _ if self.prefs.desktop.queue && !self.chat.stopped => "Send to the queue",
            _ => "Guide Devin while it works",
        };
        let font = if desktop {
            Composer::font()
        } else {
            FontId::proportional(if home { 16. } else { 14.5 })
        };
        let hint = RichText::new(hint)
            .font(font.clone())
            .extra_letter_spacing(if desktop { -0.23 } else { 0. });
        let hint = if queue_hint {
            let color = if theme::is_light() || theme::high_contrast() {
                theme::fg2()
            } else {
                Color32::from_gray(153)
            };
            let mut job = text::LayoutJob::default();
            let style = TextFormat {
                extra_letter_spacing: -0.16,
                ..TextFormat::simple(font.clone(), color)
            };
            job.append("Guide Devin while it works, or press ", 0., style.clone());
            let modifier = if cfg!(target_os = "macos") {
                " ⌘ "
            } else {
                " Ctrl "
            };
            for key in [modifier, " ↵ "] {
                job.append(
                    key,
                    2.,
                    TextFormat {
                        background: theme::tint(12),
                        ..TextFormat::simple(FontId::proportional(11.), color)
                    },
                );
            }
            job.append(" to queue", 1., style);
            WidgetText::from(job)
        } else {
            WidgetText::from(hint)
        };
        ScrollArea::vertical().id_salt(id).show(&mut input, |ui| {
            let prompt = ui.add(
                TextEdit::multiline(&mut self.draft)
                    .id(id)
                    .desired_width(f32::INFINITY)
                    .min_size(bounds.size())
                    .desired_rows(1)
                    .frame(Frame::NONE)
                    .font(font)
                    .text_color(theme::fg())
                    .hint_text(hint),
            );
            if self.focus_prompt {
                prompt.request_focus();
                self.focus_prompt = false;
            }
            if !desktop {
                focus_outline(&ui.painter().with_clip_rect(r), r, radius, &prompt);
            }
        });
        let y = if running_cloud {
            layout.toolbar_top(r) + 14.
        } else {
            model_picker::toolbar_y(r)
        };
        let start = if desktop { layout.inset + 14. } else { 26. };
        let add_r = Rect::from_center_size(pos2(r.left() + start, y), Vec2::splat(26.));
        let add = hit(ui, add_r, "composer_add").on_hover_text("Add context");
        self.add_menu(&add);
        art::icon_resp(
            ui,
            add_r.center(),
            snapicon::Icon::Plus,
            14.,
            theme::fg2(),
            &add,
        );
        let slash_r = add_r.translate(vec2(if running_cloud { 29. } else { 28. }, 0.));
        let slash = hit(ui, slash_r, "composer_slash").on_hover_text("Commands and skills");
        art::icon_resp(
            ui,
            slash_r.center(),
            snapicon::Icon::SlashBox,
            14.,
            theme::fg2(),
            &slash,
        );
        self.slash_menu(&slash);
        self.slash_suggestions(ui, r, home);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_prompt_keeps_room_for_the_toolbar_as_text_grows() {
        let ctx = Context::default();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            for width in [242., 343., 565.] {
                let cloud = Composer::session(width, true);
                assert_eq!(cloud.height(ui, width, "", false, 0.), 108.);
                assert_eq!(cloud.toolbar_top(rect(Pos2::ZERO, width, 108.)), 67.);
            }
            for (width, home, height) in
                [(351., false, 90.), (700., false, 108.), (700., true, 122.)]
            {
                let layout = Composer::new(width, home);
                assert_eq!(layout.height(ui, width, "", false, 0.), height);
                assert_eq!(layout.height(ui, width, "Città", true, 0.), height + 40.);
                let long = layout.height(ui, width, &"line\n".repeat(50), false, 84.);
                let bounds = rect(Pos2::ZERO, width, long);
                assert_eq!(layout.toolbar_top(bounds) - layout.inset, 250.);
            }
        });
        output.textures_delta.clear();
    }
}
