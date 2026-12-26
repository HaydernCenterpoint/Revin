use super::{Command, Content, Frame, Output};
use gpui_kit::{
    component::{
        RopeExt, Theme, ThemeMode,
        input::{InputEvent, MoveDown, MoveUp, Textarea, TextareaState},
    },
    *,
};

pub(super) struct Surface {
    pub(super) runtime: super::window::Runtime,
    pub(super) output: Output,
    pub(super) frame: Option<Frame>,
    pub(super) editor: Entity<TextareaState>,
    pub(super) tab: Option<u64>,
    revision: u64,
    submit: bool,
    _input: Subscription,
}

impl Surface {
    pub(super) fn new(
        runtime: super::window::Runtime,
        output: Output,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true));
        let subscription =
            cx.subscribe_in(&editor, window, |this: &mut Self, state, event, _, cx| {
                let Some(tab) = this.tab else { return };
                let command = match event {
                    InputEvent::Change => {
                        this.revision += 1;
                        Command::Edit(tab, this.revision, state.read(cx).value().to_string())
                    }
                    InputEvent::Focus => Command::Focus(tab, true),
                    InputEvent::Blur => Command::Focus(tab, false),
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } if this.submit => Command::Enter(tab),
                    _ => return,
                };
                this.output.send(command);
            });
        Self {
            runtime,
            output,
            frame: None,
            editor,
            tab: None,
            revision: 0,
            submit: true,
            _input: subscription,
        }
    }

    pub(super) fn apply(&mut self, frame: Frame, window: &mut Window, cx: &mut Context<Self>) {
        if self.frame.as_ref().is_some_and(|prev| {
            (prev.theme, prev.zoom, prev.contrast, prev.look)
                != (frame.theme, frame.zoom, frame.contrast, frame.look)
        }) {
            let theme = frame.theme;
            let zoom = frame.zoom;
            let contrast = frame.contrast;
            window.on_next_frame(move |_, cx| {
                apply_theme_values(theme, zoom, contrast, cx);
            });
        }
        let mut active = false;
        for region in &frame.regions {
            let Content::Prompt {
                tab,
                value,
                hint,
                submit,
                revision,
                ..
            } = &region.content;
            {
                active = true;
                let changed_tab = self.tab != Some(*tab);
                if changed_tab {
                    self.revision = *revision;
                }
                self.tab = Some(*tab);
                self.submit = *submit;
                self.editor.update(cx, |editor, cx| {
                    // Acknowledgements from the host must never replace a newer keystroke.
                    if *revision >= self.revision
                        && (changed_tab || editor.value().as_ref() != value.as_str())
                    {
                        editor.set_value(value.clone(), window, cx);
                        if frame.focus {
                            let end = editor.text().offset_to_position(value.len());
                            editor.set_cursor_position(end, window, cx);
                        }
                    }
                    if editor.presentation().placeholder().as_ref() != hint.as_str() {
                        editor.set_placeholder(hint.clone(), window, cx);
                    }
                    editor.set_submit_on_enter(*submit, cx);
                    if frame.focus {
                        editor.focus(window, cx);
                    }
                });
            }
        }
        if !active && !frame.regions.is_empty() {
            self.tab = None;
        }
        self.frame = Some(frame);
    }

}

impl Surface {
    pub(super) fn slots(&self, mut root: Div) -> Div {
        let Some(frame) = &self.frame else {
            return root;
        };
        for region in &frame.regions {
            let r = region.rect;
            // The outer rectangles are measured by the host in logical points. Use rem within them.
            let mut slot = div()
                .absolute()
                .left(px(r.left() * frame.zoom))
                .top(px(r.top() * frame.zoom))
                .w(px(r.width() * frame.zoom))
                .h(px(r.height() * frame.zoom))
                .overflow_hidden();
            let content = match &region.content {
                Content::Prompt { bot, .. } => div()
                    .size_full()
                    // The editor binds the arrows, so they never arrive as plain keys.
                    .capture_action(recall::<MoveUp>(self.tab, &self.output, true))
                    .capture_action(recall::<MoveDown>(self.tab, &self.output, false))
                    .child(
                        Textarea::new(&self.editor)
                            .appearance(false)
                            .bordered(false)
                            .h(relative(1.))
                            .w_full()
                            .on_paste({
                                let output = self.output.clone();
                                move |item, _, _| paste(item, &output)
                            })
                            .aria_label(if *bot { "Message bot" } else { crate::guest::word("Message Devin", "Message the agent") }),
                    )
                    .into_any_element(),
            };
            let clip = region.clip;
            slot = slot
                .left(px((r.left() - clip.left()) * frame.zoom))
                .top(px((r.top() - clip.top()) * frame.zoom));
            root = root.child(
                div()
                    .absolute()
                    .left(px(clip.left() * frame.zoom))
                    .top(px(clip.top() * frame.zoom))
                    .w(px(clip.width() * frame.zoom))
                    .h(px(clip.height() * frame.zoom))
                    .overflow_hidden()
                    .child(slot.child(content)),
            );
        }
        root
    }
}

fn recall<A: Action>(
    tab: Option<u64>,
    output: &Output,
    up: bool,
) -> impl Fn(&A, &mut Window, &mut App) + use<A> {
    let output = output.clone();
    move |_, _, _| {
        if let Some(tab) = tab {
            output.send(Command::Recall(tab, up));
        }
    }
}

/// Images and copied files become attachments. Text, even with a picture of itself, stays text.
fn paste(item: &ClipboardItem, output: &Output) -> bool {
    // Files come first: the clipboard also offers their paths as text.
    let files = item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::ExternalPaths(paths) => Some(Command::Files(paths.paths().to_vec())),
        _ => None,
    });
    let image = || {
        item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(Command::Image(image.bytes.clone())),
            _ => None,
        })
    };
    let has_text = item.text().is_some_and(|text| !text.trim().is_empty());
    let command = files.or_else(|| if has_text { None } else { image() });
    let taken = command.is_some();
    if let Some(command) = command {
        output.send(command);
    }
    taken
}

#[cfg(test)]
mod paste_tests {
    use super::{Command, Output, paste};
    use gpui_kit::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat};

    fn pasted(entries: Vec<ClipboardEntry>) -> Option<Command> {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = crate::ui::Context::default();
        let mut item = ClipboardItem::new_string(String::new());
        item.entries = entries;
        let taken = paste(&item, &Output { tx, ctx });
        let command = rx.try_recv().ok();
        assert_eq!(taken, command.is_some());
        command
    }

    #[::core::prelude::v1::test]
    fn files_and_images_attach_but_text_stays_text() {
        let file = || ClipboardEntry::ExternalPaths(ExternalPaths(vec!["a.png".into()].into()));
        let image = || ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, vec![1]));
        let text = || ClipboardEntry::String("cell".to_string().into());
        assert!(matches!(pasted(vec![file()]), Some(Command::Files(_))));
        assert!(matches!(pasted(vec![image()]), Some(Command::Image(_))));
        assert!(pasted(vec![text(), image()]).is_none());
    }
}

fn color32_to_hsla(c: crate::ui::Color32) -> Hsla {
    Hsla::from(Rgba {
        r: c.r() as f32 / 255.,
        g: c.g() as f32 / 255.,
        b: c.b() as f32 / 255.,
        a: 1.,
    })
}

pub(super) fn apply_theme_values(
    theme_id: crate::theme::ThemeId,
    zoom: f32,
    contrast: bool,
    cx: &mut App,
) {
    let p = theme_id.palette();
    Theme::change(
        if p.light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    let color = color32_to_hsla;
    Theme::update(cx, |theme| {
        theme.font_size = px(15. * zoom);
        let (text, code) = crate::appearance::families();
        theme.font_family = text.into();
        theme.mono_font_family = code.into();
        let t = &mut theme.colors;
        // The window shows the desktop through this color in glass themes.
        t.background = color(p.bg);
        if crate::theme::glass_for(theme_id).is_some() && !contrast {
            t.background.a = 0.;
        }
        t.foreground = color(if contrast { crate::theme::fg() } else { p.fg });
        t.secondary = color(p.surface);
        t.secondary_foreground = t.foreground;
        t.muted = color(p.surface_alt);
        t.muted_foreground = color(if contrast { p.fg } else { p.sub });
        t.popover = color(crate::theme::desktop_card());
        t.popover_foreground = t.foreground;
        t.primary = color(p.primary);
        t.primary_hover = color(p.accent);
        t.primary_active = t.primary;
        t.primary_foreground = color(p.on_primary);
        t.tab_bar_segmented = t.muted;
        t.tab_active = t.secondary;
        t.tab_active_foreground = t.foreground;
        t.tab_foreground = t.muted_foreground;
        t.ring = t.primary;
        t.border = t.foreground.opacity(if contrast { 0.60 } else { 0.12 });
        t.sidebar = color(p.chrome);
        t.sidebar_foreground = t.foreground;
        t.sidebar_border = t.border;
        t.sidebar_accent = if theme_id == crate::theme::ThemeId::DesktopDark {
            t.foreground.opacity(0.10)
        } else {
            t.primary.opacity(if p.light { 0.12 } else { 0.20 })
        };
        t.sidebar_accent_foreground = t.foreground;
        t.list_hover = t.foreground.opacity(0.06);
        t.list_active = t.sidebar_accent;
    });
}
