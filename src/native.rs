//! GPUI workspace and retained controls share one event loop.
mod paint;
mod surface;
mod window;
pub(super) use window::run;

use crate::ui::{self, Rect, Ui};
use crate::{
    App, Entry, Selection, View, account::SettingsTab, board::Status, model_picker::SendTarget,
    rail::SidePanel, theme,
};
use std::sync::{Arc, mpsc};
use surface::Surface;

#[derive(Clone, PartialEq)]
struct Region {
    rect: Rect,
    clip: Rect,
    content: Content,
}

#[derive(Clone, PartialEq)]
enum Content {
    Layout(bool),
    Project(Project),
    Menu {
        popup: ui::Id,
        kind: Menu,
        label: String,
    },
    Send {
        tab: u64,
        id: ui::Id,
        stop: bool,
        enabled: bool,
    },
    Navigation {
        active: View,
        desktop: bool,
        alerts: bool,
    },
    Home {
        draft: bool,
        target: SendTarget,
    },
    Prompt {
        tab: u64,
        value: String,
        hint: String,
        submit: bool,
        revision: u64,
        bot: bool,
    },
    Sessions {
        list: bool,
        rows: Arc<Vec<Row>>,
    },
    Recent {
        total: usize,
        rows: Arc<Vec<Row>>,
    },
}

#[derive(Clone, PartialEq)]
pub(super) struct Project {
    pub(super) id: ui::Id,
    pub(super) name: String,
    pub(super) count: usize,
    pub(super) collapsed: bool,
    pub(super) selected: bool,
    pub(super) running: bool,
    pub(super) unread: bool,
    pub(super) pinned: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Add,
    Slash,
    Mode,
    Folder,
    Model,
    Agent,
    SendOptions,
}

#[derive(Clone, PartialEq)]
struct Row {
    id: Selection,
    title: String,
    space: String,
    source: &'static str,
    detail: String,
    pr: Option<String>,
    status: Status,
    unread: bool,
    pinned: bool,
    selected: bool,
}

impl Row {
    fn from_entry(e: &Entry, hide_space: bool, selected: Option<&Selection>) -> Self {
        Self {
            id: e.sel.clone(),
            title: e.title.clone(),
            space: if hide_space {
                String::new()
            } else {
                e.space().to_owned()
            },
            source: e.agent(),
            detail: e.detail(),
            pr: e.pr_badge().map(str::to_owned),
            status: e.status,
            unread: e.unread,
            pinned: e.pinned,
            selected: selected == Some(&e.sel),
        }
    }
}

#[derive(Clone, PartialEq)]
struct Frame {
    width: f32,
    height: f32,
    zoom: f32,
    theme: theme::ThemeId,
    contrast: bool,
    focus: bool,
    regions: Vec<Region>,
}

#[derive(Clone)]
enum Command {
    Layout(bool),
    ToggleProject(ui::Id, bool),
    ScrollProjects(f32),
    Menu(ui::Id),
    Send(u64, ui::Id, bool),
    Home,
    Bots,
    Board,
    Review,
    Automations,
    Inbox,
    Security,
    Palette,
    AllSessions,
    Filter(Status),
    Open(Selection, String),
    Target(SendTarget),
    Edit(u64, u64, String),
    Focus(u64, bool),
    Enter(u64),
    Scroll(f32),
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
    send: Option<(u64, ui::Id, bool)>,
    focus: bool,
    pub(super) scroll: f32,
    pub(super) project_scroll: f32,
}

impl Host {
    fn new(rx: mpsc::Receiver<Command>) -> Self {
        Self {
            rx,
            regions: Vec::new(),
            revision: 0,
            focused: None,
            enter: None,
            send: None,
            focus: false,
            scroll: 0.,
            project_scroll: 0.,
        }
    }

    pub(super) fn begin(&mut self) {
        self.regions.clear();
        self.focus = false;
    }

    pub(super) fn active(&self, ui: &Ui) -> bool {
        !ui.ctx().memory(|m| m.top_modal_layer().is_some())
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

    pub(super) fn navigation(
        &mut self,
        ui: &Ui,
        rect: Rect,
        active: View,
        desktop: bool,
        alerts: bool,
    ) {
        self.place(
            ui,
            rect,
            Content::Navigation {
                active,
                desktop,
                alerts,
            },
        );
    }

    pub(super) fn home(&mut self, ui: &Ui, rect: Rect, draft: bool, target: SendTarget) {
        self.place(ui, rect, Content::Home { draft, target });
    }

    pub(super) fn project(&mut self, ui: &Ui, rect: Rect, project: Project) {
        self.place(ui, rect, Content::Project(project));
    }

    pub(super) fn menu(&mut self, ui: &Ui, anchor: &ui::Response, kind: Menu, label: &str) {
        let popup = ui::Popup::default_response_id(anchor);
        self.place(
            ui,
            anchor.rect,
            Content::Menu {
                popup,
                kind,
                label: label.to_owned(),
            },
        );
    }

    pub(super) fn send_button(
        &mut self,
        ui: &Ui,
        anchor: &ui::Response,
        tab: u64,
        stop: bool,
        enabled: bool,
    ) -> bool {
        let id = anchor.id;
        self.place(
            ui,
            anchor.rect,
            Content::Send {
                tab,
                id,
                stop,
                enabled,
            },
        );
        enabled && self.send == Some((tab, id, stop))
    }

    pub(super) fn focused(&self, tab: u64) -> bool {
        self.focused == Some(tab)
    }

    pub(super) fn sessions(
        &mut self,
        ui: &Ui,
        rect: Rect,
        entries: &[Entry],
        list: bool,
        hide: bool,
        selected: Option<&Selection>,
    ) {
        let rows = entries
            .iter()
            .map(|e| Row::from_entry(e, hide, selected))
            .collect();
        self.place(
            ui,
            rect,
            Content::Sessions {
                list,
                rows: Arc::new(rows),
            },
        );
    }

    pub(super) fn session_layout(&mut self, ui: &Ui, area: Rect, list: bool) {
        self.place(ui, area, Content::Layout(list));
    }

    pub(super) fn recent(
        &mut self,
        ui: &Ui,
        rect: Rect,
        entries: &[Entry],
        selected: Option<&Selection>,
    ) {
        let rows = entries
            .iter()
            .take(3)
            .map(|e| Row::from_entry(e, false, selected))
            .collect();
        self.place(
            ui,
            rect,
            Content::Recent {
                total: entries.len(),
                rows: Arc::new(rows),
            },
        );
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
        self.native.send = None;
        while let Ok(command) = self.native.rx.try_recv() {
            match command {
                Command::ScrollProjects(y) => self.native.project_scroll += y,
                Command::ToggleProject(id, collapsed) => {
                    self.ctx.data_mut(|data| data.insert_temp(id, collapsed));
                }
                Command::Layout(list) => {
                    if self.view == View::Board {
                        self.open_session_layout(list);
                    }
                }
                Command::Menu(id) => {
                    ui::Popup::open_id(&self.ctx, id);
                }
                Command::Send(tab, id, stop) => self.native.send = Some((tab, id, stop)),
                Command::Edit(tab, revision, value) if tab == self.chat.tab_id => {
                    self.native.revision = revision;
                    self.draft = value;
                }
                Command::Focus(tab, focused) if tab == self.chat.tab_id => {
                    self.native.focused = focused.then_some(tab);
                }
                Command::Enter(tab) if tab == self.chat.tab_id => self.native.enter = Some(tab),
                Command::Edit(..) | Command::Focus(..) | Command::Enter(..) => (),
                Command::Scroll(y) => self.native.scroll += y,
                Command::Home => {
                    self.open_new();
                    self.side_panel = SidePanel::Sessions;
                    self.goto_view(View::Sessions);
                }
                Command::Bots => self.open_bots_page(),
                Command::Palette => self.open_command_palette(),
                Command::Board => {
                    self.goto_view(View::Board);
                    self.focus_search = true;
                }
                Command::AllSessions => {
                    self.search.clear();
                    if self.prefs.desktop.board.has_filters() {
                        self.prefs.desktop.board.clear_filters();
                        self.save_prefs();
                    }
                    self.show_panel(SidePanel::Sessions);
                    self.goto_view(View::Board);
                }
                Command::Review => self.show_panel(SidePanel::Review),
                Command::Automations => self.open_settings(SettingsTab::Automations),
                Command::Inbox => self.desktop.inbox = true,
                Command::Security => self.goto_view(View::Security),
                Command::Filter(status) if self.view == View::Board => {
                    self.prefs.desktop.board.isolate(status);
                    self.save_prefs();
                }
                Command::Open(id, title) => {
                    if let Some(entry) = self.entries().into_iter().find(|e| {
                        e.sel == id && (!matches!(id, Selection::Draft(_)) || e.title == title)
                    }) {
                        self.open_entry(entry);
                    }
                }
                Command::Target(target) if !self.chatting => self.set_send_target(target),
                Command::Filter(_) | Command::Target(_) => (),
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
            focus: host.focus && !ui::Popup::is_any_open(&self.ctx),
            regions: std::mem::take(&mut host.regions),
        }
    }
}
