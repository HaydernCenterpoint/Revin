//! GPUI workspace and retained controls share one event loop.
mod paint;
mod surface;
mod window;
pub(super) use window::run;

use crate::ui::{self, Rect, Ui};
use crate::{App, theme};
use std::sync::mpsc;
use surface::Surface;

#[derive(Clone, PartialEq)]
struct Region {
    rect: Rect,
    clip: Rect,
    content: Content,
}

#[derive(Clone, PartialEq)]
enum Content {
    Prompt {
        tab: u64,
        value: String,
        hint: String,
        submit: bool,
        revision: u64,
        bot: bool,
    },
}

#[derive(Clone, PartialEq)]
struct Frame {
    width: f32,
    height: f32,
    zoom: f32,
    theme: theme::ThemeId,
    contrast: bool,
    look: u64,
    focus: bool,
    regions: Vec<Region>,
}

#[derive(Clone)]
enum Command {
    Edit(u64, u64, String),
    Focus(u64, bool),
    Enter(u64),
    Recall(u64, bool),
    Files(Vec<std::path::PathBuf>),
    Image(Vec<u8>),
}

#[derive(Clone)]
struct Output {
    tx: mpsc::Sender<Command>,
    ctx: ui::Context,
}
impl Output {
    fn send(&self, command: Command) {
        if self.tx.send(command).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

pub(super) struct Host {
    rx: mpsc::Receiver<Command>,
    regions: Vec<Region>,
    revision: u64,
    focused: Option<u64>,
    enter: Option<u64>,
    focus: bool,
}

impl Host {
    /// A host without a window.
    #[cfg(test)]
    pub(super) fn detached() -> Self {
        Self::new(mpsc::channel().1)
    }

    fn new(rx: mpsc::Receiver<Command>) -> Self {
        Self {
            rx,
            regions: Vec::new(),
            revision: 0,
            focused: None,
            enter: None,
            focus: false,
        }
    }

    pub(super) fn begin(&mut self) {
        self.regions.clear();
        self.focus = false;
    }

    fn place(&mut self, ui: &Ui, rect: Rect, content: Content) {
        let clip = rect.intersect(ui.clip_rect());
        if clip.is_positive() {
            self.regions.push(Region {
                rect,
                clip,
                content,
            });
        }
    }

    pub(super) fn focused(&self, tab: u64) -> bool {
        self.focused == Some(tab)
    }

}

impl App {
    pub(super) fn native_prompt(
        &mut self,
        ui: &Ui,
        rect: Rect,
        hint: &str,
        submit: bool,
        bot: bool,
    ) -> bool {
        let tab = self.chat.tab_id;
        // Headless previews have no native text input layer.
        #[cfg(test)]
        if !self.draft.is_empty() && rect.is_positive() {
            let painter = ui.painter().with_clip_rect(rect);
            let lines = painter.layout(self.draft.clone(), crate::composer::Composer::font(), theme::fg(), rect.width());
            painter.galley(rect.min, lines, theme::fg());
        }
        self.native.focus |= self.focus_prompt && !bot;
        self.native.place(
            ui,
            rect,
            Content::Prompt {
                tab,
                value: self.draft.clone(),
                hint: hint.to_owned(),
                submit,
                revision: self.native.revision,
                bot,
            },
        );
        self.native.enter.take() == Some(tab)
    }

    pub(super) fn drain_native(&mut self) {
        self.native.enter = None;
        while let Ok(command) = self.native.rx.try_recv() {
            match command {
                Command::Edit(tab, revision, value) if tab == self.chat.tab_id => {
                    self.native.revision = revision;
                    self.draft = value;
                }
                Command::Focus(tab, focused) if tab == self.chat.tab_id => {
                    self.native.focused = focused.then_some(tab);
                }
                Command::Enter(tab) if tab == self.chat.tab_id => self.native.enter = Some(tab),
                Command::Recall(tab, up) if tab == self.chat.tab_id => self.recall_prompt(up),
                Command::Files(paths) => self.attach_paths(paths),
                Command::Image(bytes) => self.attach_pasted_image(bytes),
                Command::Edit(..) | Command::Focus(..) | Command::Enter(..) | Command::Recall(..) => (),
            }
        }
    }

    fn frame(&mut self) -> Frame {
        let host = &mut self.native;
        let screen = self.ctx.content_rect();
        if !host
            .regions
            .iter()
            .any(|r| matches!(r.content, Content::Prompt { .. }))
        {
            host.focused = None;
            host.focus = false;
        }
        Frame {
            width: screen.width(),
            height: screen.height(),
            zoom: self.ctx.zoom_factor(),
            theme: self.prefs.theme,
            contrast: theme::high_contrast(),
            look: crate::appearance::revision(),
            focus: host.focus && !ui::Popup::is_any_open(&self.ctx),
            regions: std::mem::take(&mut host.regions),
        }
    }
}
