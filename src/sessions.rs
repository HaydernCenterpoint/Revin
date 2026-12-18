//! A live tab retains its transport, working directory, composer and permission queue.
mod connection;
mod queue;
pub use queue::QueueManager;

use super::*;
use agent::{Backend, Chat, ChatItem, Transport};
use std::path::Path;

pub struct FollowUp {
    pub text: String,
    pub files: Vec<crate::attachments::Attachment>,
}

/// Enough information to reopen a tab without retaining the live agent or terminal.
pub(super) struct ClosedTab {
    page: Page,
    nav_history: Vec<Page>,
    nav_pos: usize,
    bot: Option<bots_page::ActiveBot>,
    selected: Option<Selection>,
    folder: PathBuf,
}

pub struct Tab {
    page: Page,
    nav_history: Vec<Page>,
    nav_pos: usize,
    bot: Option<bots_page::ActiveBot>,
    terminal: editor::TerminalPane,
    chatting: bool,
    pub chat: Chat,
    transport: Option<Transport>,
    folder: PathBuf,
    pub selected: Option<Selection>,
    draft: String,
    attachments: Vec<crate::attachments::Attachment>,
}

impl Tab {
    pub(super) fn title(&self) -> &str {
        match self.page {
            Page::Settings(tab) => tab.title(),
            Page::Tools(_) => "Customize",
            Page::View(View::Board) => "Sessions",
            Page::View(View::Editor) => "Editor",
            Page::View(View::Browser) => "Browser",
            Page::View(View::Sessions)
                if !self.chatting && self.draft.is_empty() && self.attachments.is_empty() =>
            {
                "New session"
            }
            _ => &self.chat.title,
        }
    }

    pub fn has_unsent(&self) -> bool {
        self.chat.has_unsent(&self.draft, &self.attachments)
    }

    pub fn cloud_in_use(&self) -> bool {
        self.chat.is_cloud() && (self.chat.waiting || self.has_unsent())
    }
}

pub struct Alert {
    tab_id: u64,
    title: String,
    status: &'static str,
    pub read: bool,
}

#[derive(Default)]
struct Changes {
    connected: bool,
    completed_models: Vec<String>,
    finished: bool,
    permission: bool,
    failed: bool,
}

impl Chat {
    pub fn pause_queue(&mut self) {
        self.queue_paused = !self.queue.is_empty();
    }

    fn restore_unsent_prompt(
        &mut self,
        draft: &mut String,
        files: &mut Vec<crate::attachments::Attachment>,
    ) {
        if self.waiting || (self.pending.is_empty() && self.pending_attachments.is_empty()) {
            return;
        }
        prepend_prompt(draft, files, std::mem::take(&mut self.pending),
            std::mem::take(&mut self.pending_attachments));
    }

    fn can_send_next(&self) -> bool {
        self.connected
            && !self.waiting
            && self.permissions.is_empty()
            && self.queue_manager.is_none()
            && (self.supports_images
                || self
                    .queue
                    .front()
                    .is_none_or(|item| !crate::attachments::has_image(&item.files)))
    }

    fn send_next(&mut self, transport: &Transport) -> bool {
        if !self.can_send_next() {
            return false;
        }
        let Some(next) = self.queue.pop_front() else {
            return false;
        };
        self.queue_paused = false;
        transport.send(self.prompt(next.text, &next.files));
        true
    }

    pub fn has_unsent(&self, draft: &str, attachments: &[crate::attachments::Attachment]) -> bool {
        !draft.is_empty()
            || !attachments.is_empty()
            || !self.queue.is_empty()
            || !self.pending.is_empty()
            || !self.pending_attachments.is_empty()
    }

    pub fn matches_text(&self, query: &str) -> bool {
        self.items.iter().any(|item| match item {
            ChatItem::User(body) | ChatItem::Assistant(body) => body.to_lowercase().contains(query),
            _ => false,
        })
    }

    fn last_reply(&self) -> Option<&str> {
        self.items.iter().rev().find_map(|item| match item {
            ChatItem::Assistant(body) => Some(body.as_str()),
            _ => None,
        })
    }

    fn selection(&self) -> Option<Selection> {
        let id = self.id.clone()?;
        match self.backend {
            Backend::Local | Backend::Analysis(_) => Some(Selection::Remote(id)),
            Backend::Cloud => Some(Selection::Cloud(id)),
            Backend::Aicore => Some(Selection::Aicore(id)),
            Backend::Remote(_) => None,
        }
    }

    fn receive(&mut self, transport: &mut Option<Transport>, folder: &Path) -> Changes {
        let mut changes = Changes::default();
        let Some(t) = transport.as_ref() else {
            return changes;
        };
        // Drain initial session/load replay quickly; bound live streaming so busy tabs stay responsive.
        let budget = if self.connected { 256 } else { 8192 };
        for _ in 0..budget {
            let event = match t.events.try_recv() {
                Ok(event) => event,
                Err(std::sync::mpsc::TryRecvError::Empty) => return changes,
                Err(_) => Err(std::io::Error::other("Agent disconnected")),
            };
            let was_connected = self.connected;
            let waiting = self.waiting;
            let had_permission = !self.permissions.is_empty();
            let failed = event.as_ref().is_ok_and(|v| v.get("error").is_some());
            let interrupted = event.as_ref().is_ok_and(|v| {
                v["result"]["stopReason"]
                    .as_str()
                    .is_some_and(|s| s != "end_turn")
            });
            let replies = match event.and_then(|msg| self.handle(msg, folder)) {
                Ok(replies) => replies,
                Err(e) => {
                    self.pause_queue();
                    self.connected = false;
                    self.waiting = false;
                    self.permissions.clear();
                    self.items.push(ChatItem::Notice(e.to_string()));
                    *transport = None;
                    changes.failed = true;
                    return changes;
                }
            };
            for reply in replies {
                t.send(reply);
            }
            changes.connected |= !was_connected && self.connected;
            if !was_connected && self.connected && !self.queue_paused {
                self.send_next(t);
            }
            if !was_connected && self.connected {
                return changes;
            }
            if was_connected && !self.connected {
                self.pause_queue();
            }
            changes.permission |= !had_permission && !self.permissions.is_empty();
            if waiting && !self.waiting && was_connected {
                self.stopped |= interrupted;
                changes.failed |= failed;
                if failed || self.stopped {
                    self.pause_queue();
                } else if matches!(self.backend, Backend::Local | Backend::Aicore) {
                    // Record each successful turn before a queued prompt starts.
                    let model = &self.config.model;
                    let label = model
                        .choices
                        .iter()
                        .find(|option| option.value == model.current)
                        .map(|option| option.name.as_str())
                        .unwrap_or(&model.current);
                    changes.completed_models.push(if label.is_empty() {
                        "Unknown model".to_owned()
                    } else {
                        label.to_owned()
                    });
                }
                if self.queue_paused || !self.send_next(t) {
                    changes.finished = true;
                }
            }
        }
        changes
    }
}

fn prepend_prompt(
    draft: &mut String,
    attachments: &mut Vec<crate::attachments::Attachment>,
    mut text: String,
    mut files: Vec<crate::attachments::Attachment>,
) {
    if !draft.is_empty() && !text.is_empty() {
        text.push_str("\n\n");
    }
    draft.insert_str(0, &text);
    files.append(attachments);
    *attachments = files;
}

impl App {
    pub(super) fn restore_prompt(&mut self, text: String, files: Vec<crate::attachments::Attachment>) {
        prepend_prompt(&mut self.draft, &mut self.attachments, text, files);
    }

    pub(super) fn restore_bot_draft(&mut self, bot_id: &str) {
        // The server may have assigned a session while a different tab was open.
        if let Some(index) = self
            .background
            .iter()
            .position(|tab| tab.chat.draft_bot.as_deref() == Some(bot_id))
        {
            let tab = &mut self.background[index];
            let text = std::mem::take(&mut tab.draft);
            let files = std::mem::take(&mut tab.attachments);
            tab.chat.draft_bot = None;
            if !tab.terminal.active() && tab.terminal.input.is_empty() {
                self.background.remove(index);
            }
            self.restore_prompt(text, files);
        }
    }

    pub(super) fn recover_bot_draft(&mut self, bot_id: String, draft: String, attachments: Vec<crate::attachments::Attachment>) {
        if self.chat.draft_bot.as_ref() == Some(&bot_id) {
            self.restore_prompt(draft, attachments);
            return;
        }
        if let Some(tab) = self
            .background
            .iter_mut()
            .find(|tab| tab.chat.draft_bot.as_ref() == Some(&bot_id))
        {
            prepend_prompt(&mut tab.draft, &mut tab.attachments, draft, attachments);
            self.notice = "Bot message returned to its draft.".into();
            return;
        }
        let mut chat = Chat::draft(short(&draft, 40));
        chat.draft_bot = Some(bot_id);
        self.background.push(Tab {
            page: Page::View(View::Sessions),
            nav_history: Vec::new(),
            nav_pos: 0,
            bot: None,
            chatting: false,
            chat,
            draft,
            attachments,
            terminal: Default::default(),
            transport: None,
            selected: None,
            folder: self.folder.clone(),
        });
        self.notice = "Bot message saved as an unsent draft.".into();
    }

    pub fn poll_tabs(&mut self) {
        let mut updates = Vec::new();
        let changes = self.chat.receive(&mut self.transport, &self.folder);
        self.chat
            .restore_unsent_prompt(&mut self.draft, &mut self.attachments);
        if matches!(self.chat.backend, Backend::Local | Backend::Remote(_))
            && !self.chat.commands.is_empty()
            && self.hub.commands.is_empty()
        {
            self.hub.commands = self
                .chat
                .commands
                .iter()
                .filter(|c| !c.is_skill)
                .cloned()
                .collect();
        }
        if changes.failed && self.transport.is_none() {
            self.end_call();
        }
        if !self.chat.permissions.is_empty()
            && (self.view == View::Editor
                || self.view == View::Browser && !self.desktop.browser.split)
        {
            self.goto_view(View::Sessions);
        }
        if changes.finished
            && !changes.failed
            && !self.chat.stopped
            && self
                .call
                .as_ref()
                .is_some_and(|c| c.kind == voice::CallKind::Local && !c.is_deafened())
            && let Some(ChatItem::Assistant(body)) = self
                .chat
                .items
                .iter()
                .rev()
                .find(|item| matches!(item, ChatItem::Assistant(_)))
        {
            self.speaker.speak(&voice::speakable(body));
        }
        let visible = matches!(self.view, View::Sessions | View::Split);
        updates.push((&self.chat, &mut self.selected, changes, visible));
        for tab in &mut self.background {
            tab.terminal.poll();
            let changes = tab.chat.receive(&mut tab.transport, &tab.folder);
            tab.chat
                .restore_unsent_prompt(&mut tab.draft, &mut tab.attachments);
            updates.push((&tab.chat, &mut tab.selected, changes, false));
        }
        let mut drafts = None;
        let mut refresh_local = false;
        let mut refresh_core = false;
        let mut refresh_cloud = false;
        let mut refresh_files = false;
        let mut usage_changed = false;
        for (chat, selected, changes, read) in updates {
            if !changes.completed_models.is_empty() {
                let counts = &mut self.prefs.local_usage.today().models;
                for model in changes.completed_models {
                    *counts.entry(model).or_default() += 1;
                }
                usage_changed = true;
            }
            if changes.connected {
                if let (Some(Selection::Draft(i)), Some(Selection::Remote(id))) =
                    (&*selected, chat.selection())
                {
                    let items = drafts.get_or_insert_with(|| self.sessions.clone());
                    if let Some(item) = items.get_mut(*i) {
                        item.agent_id = Some(id);
                    }
                }
                *selected = chat.selection();
            }
            if changes.finished || changes.connected {
                match chat.backend {
                    Backend::Cloud => refresh_cloud = true,
                    Backend::Aicore => refresh_core = true,
                    Backend::Local | Backend::Analysis(_) => refresh_local = true,
                    Backend::Remote(_) => {}
                }
                refresh_files |= changes.finished
                    && matches!(chat.backend, Backend::Local | Backend::Aicore);
            }
            let p = &self.prefs.desktop;
            let status = if changes.failed && p.show_errors {
                self.desktop.session_error = Some((
                    format!("Session error · {}", chat.title),
                    std::time::Instant::now(),
                ));
                "Error"
            } else if changes.permission && !chat.permissions.is_empty() && p.show_permissions {
                "Needs permission"
            } else if changes.finished && !changes.failed && !chat.stopped && p.show_finished {
                "Finished"
            } else {
                continue;
            };
            if p.flash_window && !self.ctx.input(|i| i.focused) {
                self.ctx
                    .send_viewport_cmd(ViewportCommand::RequestUserAttention(
                        UserAttentionType::Informational,
                    ));
            }
            self.desktop.alerts.insert(
                0,
                Alert {
                    tab_id: chat.tab_id,
                    title: chat.title.clone(),
                    status,
                    read,
                },
            );
            self.desktop.alerts.truncate(100);
        }
        if usage_changed {
            self.save_prefs();
        }
        if let Some(items) = drafts {
            self.persist(items);
        }
        if refresh_local {
            self.hub.refresh_sessions();
        }
        if refresh_core {
            self.refresh_aicore_sessions();
        }
        if refresh_cloud {
            self.cloud.refresh(self.ctx.clone());
        }
        if refresh_files {
            self.editor.refresh();
            self.git.refresh(self.ctx.clone(), &self.folder);
        }
        if self.chat.waiting || self.background.iter().any(|t| t.chat.waiting) {
            self.ctx
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub fn tab_busy(&self, sel: &Selection) -> bool {
        (self.selected.as_ref() == Some(sel) && (self.chat.waiting || !self.chat.queue.is_empty()))
            || self.background.iter().any(|t| {
                t.selected.as_ref() == Some(sel) && (t.chat.waiting || !t.chat.queue.is_empty())
            })
    }

    pub fn has_draft(&self, sel: &Selection) -> bool {
        (self.selected.as_ref() == Some(sel)
            && (!self.draft.is_empty() || !self.attachments.is_empty()))
            || self.background.iter().any(|t| {
                t.selected.as_ref() == Some(sel)
                    && (!t.draft.is_empty() || !t.attachments.is_empty())
            })
    }

    pub fn draft_indices(&mut self, removed: Option<usize>) {
        let selections = self
            .background
            .iter_mut()
            .map(|t| &mut t.selected)
            .chain(std::iter::once(&mut self.selected))
            .chain(
                self.desktop
                    .closed_tab
                    .iter_mut()
                    .map(|tab| &mut tab.selected),
            );
        for sel in selections {
            if let Some(Selection::Draft(i)) = sel {
                match removed {
                    None => *i += 1,
                    Some(at) if *i > at => *i -= 1,
                    _ => {}
                }
            }
        }
    }

    pub fn close_selection(&mut self, sel: &Selection) {
        if self.selected.as_ref() == Some(sel) {
            self.clear_chat();
        }
        self.background.retain(|t| t.selected.as_ref() != Some(sel));
        if self
            .desktop
            .closed_tab
            .as_ref()
            .and_then(|tab| tab.selected.as_ref())
            == Some(sel)
        {
            self.desktop.closed_tab = None;
        }
    }

    pub fn clear_chat(&mut self) {
        self.terminal = Default::default();
        self.end_call();
        self.chatting = false;
        self.renaming = false;
        self.chat = Chat::default();
        self.transport = None;
        self.selected = None;
        self.draft.clear();
        self.attachments.clear();
        self.notice.clear();
    }

    pub fn park_chat(&mut self) {
        self.park_tab(None);
    }

    // Explicit window tabs also retain empty composers and the current settings/tools page.
    fn park_tab(&mut self, page: Option<Page>) {
        if page.is_some()
            || self.chatting
            || !self.draft.is_empty()
            || !self.attachments.is_empty()
            || self.terminal.active()
            || !self.terminal.input.is_empty()
        {
            if !self.chatting && self.chat.draft_bot.is_none() {
                let title = self
                    .attachments
                    .first()
                    .filter(|_| self.draft.trim().is_empty())
                    .map_or(self.draft.as_str(), |(name, _)| name.as_str());
                let mut chat = Chat::draft(short(title, 40));
                chat.inline_edit = self.chat.inline_edit.take();
                self.chat = chat;
            }
            self.background.push(Tab {
                page: page.unwrap_or(Page::View(View::Sessions)),
                nav_history: if page.is_some() {
                    std::mem::take(&mut self.nav_history)
                } else {
                    Vec::new()
                },
                nav_pos: if page.is_some() {
                    std::mem::take(&mut self.nav_pos)
                } else {
                    0
                },
                bot: self.bots_page.active.clone(),
                terminal: std::mem::take(&mut self.terminal),
                chatting: self.chatting,
                chat: std::mem::take(&mut self.chat),
                transport: self.transport.take(),
                folder: self.folder.clone(),
                selected: self.selected.take(),
                draft: std::mem::take(&mut self.draft),
                attachments: std::mem::take(&mut self.attachments),
            });
        }
        self.clear_chat();
    }

    pub fn resume_tab(&mut self, sel: &Selection) -> bool {
        self.resume_tab_in(sel, false)
    }

    pub fn resume_tab_in(&mut self, sel: &Selection, keep_view: bool) -> bool {
        if self.selected.as_ref() == Some(sel)
            && (self.transport.is_some()
                || !self.chatting && (!self.draft.is_empty() || !self.attachments.is_empty()))
        {
            if !keep_view {
                self.goto_view(View::Sessions);
            }
            return true;
        }
        if let Some(i) = self
            .background
            .iter()
            .position(|t| t.selected.as_ref() == Some(sel))
        {
            self.activate_tab_in(i, keep_view);
            return true;
        }
        if self.chatting && self.selected.as_ref() == Some(sel) && self.transport.is_none() {
            self.reconnect();
            return true;
        } else {
            self.park_chat();
        }
        if !keep_view && self.view != View::Split {
            self.goto_view(View::Sessions);
        }
        false
    }

    pub fn activate_tab(&mut self, index: usize) {
        self.activate_tab_in(index, false);
    }

    pub fn activate_tab_in(&mut self, index: usize, keep_view: bool) {
        let tab = self.background.remove(index);
        self.park_chat();
        self.restore_tab(tab);
        if !keep_view {
            self.goto_view(View::Sessions);
        }
    }

    fn restore_tab(&mut self, tab: Tab) {
        if self.folder != tab.folder {
            self.set_folder(tab.folder);
        }
        self.chat = tab.chat;
        self.terminal = tab.terminal;
        self.transport = tab.transport;
        self.selected = tab.selected;
        self.draft = tab.draft;
        self.attachments = tab.attachments;
        self.chatting = tab.chatting;
        self.focus_prompt = true;
        self.mark_read();
    }

    fn show_tab_page(&mut self, page: Page) {
        match page {
            Page::Settings(tab) => self.open_settings(tab),
            Page::Tools(tab) => self.open_tools(tab),
            Page::View(View::Bots) => self.open_bots_page(),
            Page::View(view) => self.goto_view(view),
        }
    }

    pub(super) fn new_window_tab(&mut self) {
        self.park_tab(Some(self.page(self.view)));
        self.goto_view(View::Sessions);
        self.focus_prompt = true;
    }

    fn restore_window_tab(&mut self, mut tab: Tab) {
        self.nav_history = std::mem::take(&mut tab.nav_history);
        self.nav_pos = tab.nav_pos;
        let page = tab.page;
        self.bots_page.active = tab.bot.take();
        self.restore_tab(tab);
        self.show_tab_page(page);
    }

    pub(super) fn select_window_tab(&mut self, index: usize) {
        if index >= self.background.len() {
            return;
        }
        // The active tab precedes the first background tab in the circular order.
        self.park_tab(Some(self.page(self.view)));
        self.background.rotate_left(index);
        let tab = self.background.remove(0);
        self.restore_window_tab(tab);
    }

    pub(super) fn close_window_tab(&mut self) {
        if self.chat.waiting
            || self.chat.has_unsent(&self.draft, &self.attachments)
            || self.terminal.active()
            || !self.terminal.input.is_empty()
            || self.call.is_some()
            || self.want_call
            || self
                .background
                .iter()
                .any(|tab| tab.chat.parent == Some(self.chat.tab_id))
        {
            self.notice = "This tab still has active work or unsent content.".into();
            return;
        }
        if self.chatting && self.selected.is_none() {
            self.notice = "This session cannot be reopened yet.".into();
            return;
        }
        self.desktop.closed_tab = Some(ClosedTab {
            page: self.page(self.view),
            nav_history: std::mem::take(&mut self.nav_history),
            nav_pos: std::mem::take(&mut self.nav_pos),
            bot: self.bots_page.active.clone(),
            selected: self.selected.take(),
            folder: self.folder.clone(),
        });
        self.clear_chat();
        if let Some(tab) = self.background.pop() {
            self.restore_window_tab(tab);
        } else {
            self.goto_view(View::Sessions);
        }
    }

    pub(super) fn reopen_window_tab(&mut self) {
        let Some(tab) = self.desktop.closed_tab.take() else {
            return;
        };
        let entry = if let Some(sel) = &tab.selected {
            let Some(entry) = self.entries().into_iter().find(|e| &e.sel == sel) else {
                self.notice = "The closed session is unavailable.".into();
                self.desktop.closed_tab = Some(tab);
                return;
            };
            Some(entry)
        } else {
            None
        };
        self.new_window_tab();
        if tab.folder != self.folder && tab.folder.is_dir() {
            self.set_folder(tab.folder);
        }
        self.bots_page.active = tab.bot;
        if let Some(entry) = entry {
            self.open_entry(entry);
        }
        self.nav_history = tab.nav_history;
        self.nav_pos = tab.nav_pos;
        self.show_tab_page(tab.page);
    }

    pub fn mark_read(&mut self) {
        for alert in &mut self.desktop.alerts {
            if alert.tab_id == self.chat.tab_id {
                alert.read = true;
            }
        }
    }

    fn jump_to_tab(&mut self, id: u64) {
        if self.chat.tab_id == id {
            self.goto_view(View::Sessions);
            self.mark_read();
        } else if let Some(i) = self.background.iter().position(|t| t.chat.tab_id == id) {
            self.activate_tab(i);
        } else {
            self.notice = "This tab has been closed.".into();
        }
    }

    pub fn tab_list(&mut self, ui: &mut Ui) {
        if self.background.is_empty() {
            return;
        }
        ui.label(RichText::new("Open tabs").color(theme::sub()));
        let mut activate = None;
        let mut close = None;
        let query = self.search.to_lowercase();
        let reply = self.chat.last_reply();
        let mut share = None;
        for (i, tab) in self.background.iter().enumerate() {
            let chat = &tab.chat;
            if !query.is_empty()
                && !tab.title().to_lowercase().contains(&query)
                && !chat.matches_text(&query)
                && !tab.draft.to_lowercase().contains(&query)
            {
                continue;
            }
            let status = if !tab.chatting && !tab.has_unsent() {
                "Open"
            } else if !tab.chatting {
                "Unsent draft"
            } else if !chat.permissions.is_empty() {
                "Needs permission"
            } else if chat.waiting {
                "Working"
            } else if tab.transport.is_none() {
                "Disconnected"
            } else if chat.parent.is_some() {
                "Child session"
            } else {
                "Ready"
            };
            ui.push_id(chat.tab_id, |ui| {
                ui.horizontal(|ui| {
                    let name = short(tab.title(), 18);
                    if ui.button(name).on_hover_text(tab.title()).clicked() {
                        activate = Some(i);
                    }
                    if !chat.waiting
                        && !tab.has_unsent()
                        && !tab.terminal.active()
                        && tab.terminal.input.is_empty()
                        && (!tab.chatting || tab.selected.is_some())
                        && !self
                            .background
                            .iter()
                            .any(|other| other.chat.parent == Some(chat.tab_id))
                        && self.chat.parent != Some(chat.tab_id)
                        && ui.small_button("×").on_hover_text("Close tab").clicked()
                    {
                        close = Some(i);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.small(status);
                    if reply.is_some()
                        && !self.chat.waiting
                        && ui
                            .small_button("Attach reply")
                            .on_hover_text("Add the current session’s latest reply to this draft")
                            .clicked()
                    {
                        share = Some(i);
                    }
                });
            });
        }
        if let (Some(i), Some(body)) = (share, reply) {
            self.background[i]
                .attachments
                .push(("session-reply.md".into(), body.into()));
            self.activate_tab(i);
        } else if let Some(i) = activate {
            self.select_window_tab(i);
        } else if let Some(i) = close {
            let tab = self.background.remove(i);
            self.desktop.closed_tab = Some(ClosedTab {
                page: tab.page,
                nav_history: tab.nav_history,
                nav_pos: tab.nav_pos,
                bot: tab.bot,
                selected: tab.selected,
                folder: tab.folder,
            });
        }
        ui.separator();
    }

    pub fn session_inbox(&mut self, ctx: &Context) {
        let mut jump = None;
        let d = &mut self.desktop;
        let scrim = if theme::is_light() {
            Color32::from_rgba_unmultiplied(13, 27, 42, 72)
        } else {
            Color32::from_black_alpha(150)
        };
        let frame = Frame::new()
            .fill(theme::surface())
            .stroke(Stroke::new(1., theme::border()))
            .corner_radius(14)
            .inner_margin(Margin::same(0))
            .shadow(epaint::Shadow {
                offset: [0, 12],
                blur: 32,
                spread: 0,
                color: Color32::from_black_alpha(if theme::is_light() { 48 } else { 140 }),
            });
        let dialog = Modal::new(Id::unique("session_inbox"))
            .frame(frame)
            .backdrop_color(scrim)
            .show(ctx, |ui| {
            let w = 480.;
            ui.set_width(w);
            let unread = d.alerts.iter().filter(|a| !a.read).count();

            // Header band with icon, unread badge, and Mark all read action.
            let (hdr_r, _) = ui.allocate_exact_size(vec2(w, 86.), Sense::hover());
            ui.painter().rect_filled(
                hdr_r,
                CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 },
                theme::chrome(),
            );
            ui.painter().line_segment(
                [pos2(hdr_r.left(), hdr_r.bottom()), pos2(hdr_r.right(), hdr_r.bottom())],
                Stroke::new(1., theme::border_subtle()),
            );
            snapicon::paint(
                ui.painter(),
                pos2(hdr_r.left() + 24., hdr_r.top() + 24.),
                snapicon::Icon::Inbox,
                15.,
                theme::primary(),
                0.,
            );
            ui.painter().text(
                pos2(hdr_r.left() + 40., hdr_r.top() + 24.),
                Align2::LEFT_CENTER,
                "Inbox",
                semi(16.5),
                theme::fg(),
            );
            if unread > 0 {
                let badge = format!("{unread} unread");
                let bw = text_width(ui, &badge, semi(11.)) + 16.;
                let br = rect(pos2(hdr_r.left() + 92., hdr_r.top() + 14.), bw, 20.);
                ui.painter().rect_filled(
                    br,
                    99,
                    theme::primary().gamma_multiply(if theme::is_light() { 0.14 } else { 0.24 }),
                );
                ui.painter().text(br.center(), Align2::CENTER_CENTER, badge, semi(11.), theme::primary());
            }
            if unread > 0 {
                let mr = rect(pos2(hdr_r.right() - 114., hdr_r.top() + 12.), 98., 24.);
                if ui.place(mr, Button::new("Mark all read").corner_radius(7)).clicked() {
                    for alert in &mut d.alerts {
                        alert.read = true;
                    }
                }
            }
            let labels = vec![
                format!("All  {}", d.alerts.len()),
                format!("Unread  {unread}"),
            ];
            let active = usize::from(d.unread_only);
            if let Some(pick) = segmented(ui, pos2(hdr_r.left() + 16., hdr_r.top() + 46.), &labels, active, "inbox_filter") {
                d.unread_only = pick == 1;
            }

            Frame::new()
                .inner_margin(Margin::symmetric(12, 12))
                .show(ui, |ui| {
                    ui.set_width(w - 24.);
                    ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        let mut count = 0;
                        for alert in d.alerts.iter_mut().filter(|a| !d.unread_only || !a.read) {
                            count += 1;
                            let status_col = match alert.status.to_ascii_lowercase().as_str() {
                                s if s.contains("error") || s.contains("fail") => theme::red(),
                                s if s.contains("permission") || s.contains("wait") || s.contains("need") => theme::amber(),
                                _ => theme::green(),
                            };
                            let (row_r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 54.),
                                Sense::click(),
                            );
                            let bg = if !alert.read {
                                theme::primary().gamma_multiply(if theme::is_light() { 0.08 } else { 0.14 })
                            } else {
                                theme::surface_alt()
                            };
                            ui.painter().rect_filled(row_r, 10, bg);
                            ui.painter().rect_stroke(
                                row_r,
                                10,
                                Stroke::new(1., theme::border_subtle()),
                                StrokeKind::Inside,
                            );
                            if !alert.read {
                                ui.painter().rect_filled(
                                    rect(pos2(row_r.left() + 2., row_r.top() + 10.), 3., row_r.height() - 20.),
                                    2,
                                    theme::primary(),
                                );
                            }
                            // Status badge pill.
                            let st_w = text_width(ui, &alert.status, semi(11.)) + 14.;
                            let st_r = rect(pos2(row_r.left() + 14., row_r.top() + 8.), st_w, 18.);
                            ui.painter().rect_filled(
                                st_r,
                                99,
                                status_col.gamma_multiply(if theme::is_light() { 0.15 } else { 0.24 }),
                            );
                            ui.painter().text(st_r.center(), Align2::CENTER_CENTER, &alert.status, semi(11.), status_col);

                            // Optional Mark read pill on the right.
                            let right_limit = if !alert.read {
                                let mr = rect(pos2(row_r.right() - 62., row_r.center().y - 11.), 52., 22.);
                                if ui.place(mr, Button::new(RichText::new("Read").size(11.5)).corner_radius(6)).clicked() {
                                    alert.read = true;
                                }
                                mr.left() - 8.
                            } else {
                                row_r.right() - 12.
                            };
                            text_fit_font(
                                ui,
                                pos2(row_r.left() + 14., row_r.top() + 30.),
                                &short(&alert.title, 60),
                                if !alert.read { semi(13.5) } else { FontId::proportional(13.5) },
                                theme::fg(),
                                (right_limit - row_r.left() - 14.).max(80.),
                            );
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                alert.read = true;
                                jump = Some(alert.tab_id);
                            }
                            ui.add_space(6.);
                        }
                        if count == 0 {
                            let (er, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.), Sense::hover());
                            let c = pos2(er.center().x, er.center().y - 20.);
                            ui.painter().circle_filled(
                                c,
                                22.,
                                theme::primary().gamma_multiply(if theme::is_light() { 0.12 } else { 0.20 }),
                            );
                            snapicon::paint(ui.painter(), c, snapicon::Icon::Inbox, 18., theme::primary(), 0.);
                            ui.painter().text(
                                pos2(er.center().x, c.y + 34.),
                                Align2::CENTER_CENTER,
                                if d.unread_only { "No unread notifications" } else { "All caught up" },
                                semi(14.5),
                                theme::fg(),
                            );
                            ui.painter().text(
                                pos2(er.center().x, c.y + 54.),
                                Align2::CENTER_CENTER,
                                "Session completions and permission requests appear here.",
                                FontId::proportional(12.5),
                                theme::sub(),
                            );
                        }
                    });
                });
        });
        if dialog.should_close() || jump.is_some() {
            d.inbox = false;
        }
        if let Some(id) = jump {
            self.jump_to_tab(id);
        }
    }

    pub fn return_to_parent(&mut self, include_reply: bool) {
        let Some(parent) = self.chat.parent else {
            return;
        };
        let reply = self
            .chat
            .last_reply()
            .filter(|_| include_reply)
            .map(str::to_owned);
        self.jump_to_tab(parent);
        if self.chat.tab_id == parent
            && let Some(body) = reply
        {
            self.attachments
                .push(("child-reply.md".into(), body.into()));
        }
    }

    pub fn export_chat(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("conversation.md")
            .save_file()
        else {
            return;
        };
        let transcript = transcript_markdown(&self.chat.title, &self.chat.items, true);
        self.notice = match fs::write(path, transcript) {
            Ok(()) => "Conversation exported".into(),
            Err(e) => e.to_string(),
        };
    }
}

pub(super) fn transcript_markdown(title: &str, items: &[ChatItem], notices: bool) -> String {
    let mut transcript = format!("# {title}\n");
    for item in items {
        let (role, body) = match item {
            ChatItem::Assistant(text) => ("Assistant", text),
            ChatItem::User(text) => ("You", text),
            ChatItem::Notice(text) if notices => ("Notice", text),
            _ => continue,
        };
        transcript.push_str(&format!("\n## {role}\n\n{body}\n"));
    }
    transcript
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_only_includes_dialogue_through_the_selected_response() {
        let items = [
            ChatItem::User("Città".into()),
            ChatItem::Notice("local diagnostic".into()),
            ChatItem::Assistant("Roma".into()),
            ChatItem::User("Later".into()),
        ];
        assert_eq!(
            transcript_markdown("Trip", &items[..=2], false),
            "# Trip\n\n## You\n\nCittà\n\n## Assistant\n\nRoma\n"
        );
    }
    use serde_json::json;

    #[test]
    fn cloud_waits_for_machine_confirmation_before_the_first_message() {
        use agent::CloudPlatform;
        let folder = Path::new(".");
        for (platform, value) in [
            (CloudPlatform::Ubuntu, "linux"),
            (CloudPlatform::Ubuntu, "ubuntu"),
            (CloudPlatform::MacOs, "macos"),
            (CloudPlatform::Windows, "windows"),
        ] {
            let mut chat = Chat::new(Backend::Cloud, None, "Test".into());
            chat.cloud_platform = platform;
            chat.pending = "hello".into();
            let created = json!({"id":2,"result":{"sessionId":"abc","configOptions":[
                {"id":"platform","options":[{"value":value}]}
            ]}});
            let setup = chat.handle(created, folder).unwrap();
            assert_eq!(setup.len(), 1);
            assert_eq!(setup[0]["method"], "session/set_config_option");
            assert_eq!(
                setup[0]["params"],
                json!({
                    "sessionId":"abc","configId":"platform","value":value
                })
            );
            assert!(!chat.connected && chat.waiting);
            let ack = json!({"id":setup[0]["id"],"result":{"configOptions":[
                {"id":"platform","currentValue":value}
            ]}});
            let replies = chat.handle(ack.clone(), folder).unwrap();
            assert!(chat.connected);
            assert_eq!(replies.len(), 1);
            assert_eq!(replies[0]["method"], "session/prompt");
            assert!(chat.handle(ack, folder).unwrap().is_empty());
            assert!(
                chat.handle(json!({"id":2,"result":{}}), folder)
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn cloud_requires_a_fresh_machine_confirmation() {
        let folder = Path::new(".");
        for result in [
            json!({}),
            json!({"configOptions":[]}),
            json!({"configOptions":[{"id":"platform","currentValue":"linux"}]}),
        ] {
            let mut chat = Chat::new(Backend::Cloud, None, "Test".into());
            chat.cloud_platform = agent::CloudPlatform::Windows;
            chat.pending = "hello".into();
            let created = json!({"id":2,"result":{"sessionId":"abc","configOptions":[
                {"id":"platform","currentValue":"windows"}
            ]}});
            let setup = chat.handle(created, folder).unwrap();
            let ack = json!({"id":setup[0]["id"],"result":result});
            assert!(chat.handle(ack, folder).is_err());
            assert!(!chat.connected);
            assert_eq!(chat.pending, "hello");
        }
    }

    #[test]
    fn rejected_cloud_machine_restores_text_and_attachments_without_sending() {
        let mut chat = Chat::new(Backend::Cloud, None, "Test".into());
        chat.cloud_platform = agent::CloudPlatform::Windows;
        chat.pending = "first".into();
        chat.pending_attachments
            .push(("one.txt".into(), "one".into()));
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let folder = Path::new(".");
        incoming
            .send(Ok(json!({"id":2,"result":{"sessionId":"abc"}})))
            .unwrap();
        assert!(!chat.receive(&mut transport, folder).connected);
        let request = outgoing.try_recv().unwrap();
        incoming
            .send(Ok(
                json!({"id":request["id"],"error":{"message":"Unavailable"}}),
            ))
            .unwrap();
        assert!(chat.receive(&mut transport, folder).failed);
        assert!(outgoing.try_recv().is_err());
        let mut draft = "later".to_owned();
        let mut files = vec![];
        chat.restore_unsent_prompt(&mut draft, &mut files);
        assert_eq!(draft, "first\n\nlater");
        assert_eq!(files[0].0, "one.txt");
    }

    #[test]
    fn unsupported_images_return_to_the_draft_and_cannot_leave_the_queue() {
        let mut chat = Chat::draft("Local".into());
        let folder = Path::new(".");
        let ctx = Context::default();
        let image = crate::attachments::Content::Image {
            mime: "image/png",
            data: "test".into(),
            preview: ctx.load_texture(
                "test",
                ColorImage::filled([1, 1], Color32::RED),
                TextureOptions::LINEAR,
            ),
        };
        chat.pending = "see screenshot".into();
        chat.pending_attachments.push(("capture".into(), image));
        chat.handle(
            json!({"id":1,"result":{"agentCapabilities":{"promptCapabilities":{"image":false}}}}),
            folder,
        )
        .unwrap();
        let replies = chat
            .handle(json!({"id":2,"result":{"sessionId":"test"}}), folder)
            .unwrap();
        assert!(replies.is_empty() && !chat.waiting);
        let mut draft = "another note".to_owned();
        let mut files = vec![];
        chat.restore_unsent_prompt(&mut draft, &mut files);
        assert_eq!(draft, "see screenshot\n\nanother note");
        assert_eq!(files.len(), 1);
        chat.queue.push_back(FollowUp { text: draft, files });
        let (transport, _, outgoing) = Transport::simulated();
        assert!(!chat.send_next(&transport));
        assert!(outgoing.try_recv().is_err());
        chat.handle(
            json!({"id":1,"result":{"agentCapabilities":{"promptCapabilities":{"image":true}}}}),
            folder,
        )
        .unwrap();
        chat.handle(json!({"id":2,"result":{}}), folder).unwrap();
        assert!(chat.send_next(&transport));
        assert_eq!(
            outgoing.try_recv().unwrap()["params"]["prompt"][1]["type"],
            "image"
        );
    }

    #[test]
    fn failed_bot_start_preserves_both_drafts_once() {
        let mut chat = Chat::new(Backend::Cloud, Some("bot".into()), "Test".into());
        chat.pending = "first".into();
        chat.pending_attachments
            .push(("first.txt".into(), "one".into()));
        let mut draft = "later".to_owned();
        let mut files = vec![("later.txt".into(), "two".into())];
        chat.restore_unsent_prompt(&mut draft, &mut files);
        assert_eq!(draft, "later");
        let (transport, incoming, _) = Transport::simulated();
        drop(incoming);
        assert!(chat.receive(&mut Some(transport), Path::new(".")).failed);
        chat.restore_unsent_prompt(&mut draft, &mut files);
        chat.restore_unsent_prompt(&mut draft, &mut files);
        assert_eq!(draft, "first\n\nlater");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].0, "first.txt");
        assert_eq!(files[1].0, "later.txt");
    }

    #[test]
    fn queue_is_per_tab_and_waits_for_success() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::draft("Parent".into());
        chat.connected = true;
        chat.id = Some("session".into());
        let folder = Path::new(".");
        let other = Chat::draft("Child".into());
        assert_ne!(other.tab_id, chat.tab_id);
        chat.set_config("mode", "ask");
        chat.config.model.current = "local-example".into();
        let first = chat.prompt("first".into(), &[]);
        for name in ["second", "third"] {
            chat.queue.push_back(FollowUp {
                text: name.into(),
                files: vec![("note".into(), "context".into())],
            });
        }
        incoming
            .send(Ok(
                json!({"id":"approval","method":"session/request_permission","params":{}}),
            ))
            .unwrap();
        assert!(chat.receive(&mut transport, folder).permission);
        assert!(outgoing.try_recv().is_err());
        assert!(other.permissions.is_empty());
        chat.answer(None);
        incoming
            .send(Ok(
                json!({"id":first["id"],"result":{"stopReason":"end_turn"}}),
            ))
            .unwrap();
        let changes = chat.receive(&mut transport, folder);
        assert!(!changes.finished);
        assert_eq!(changes.completed_models, ["local-example"]);
        let follow_up = outgoing.try_recv().unwrap();
        assert!(
            follow_up["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap()
                .contains("context")
        );
        assert_eq!(chat.queue.len(), 1);
        incoming
            .send(Ok(
                json!({"id":follow_up["id"],"error":{"message":"rejected"}}),
            ))
            .unwrap();
        let changes = chat.receive(&mut transport, folder);
        assert!(changes.failed);
        assert!(changes.completed_models.is_empty());
        assert!(!chat.waiting);
        assert!(outgoing.try_recv().is_err());
        assert_eq!(chat.queue.front().unwrap().text, "third");
        assert!(chat.queue_paused);
        chat.remove_queued(0);
        assert!(!chat.queue_paused);
    }

    #[test]
    fn interrupted_turn_keeps_next_message_for_review() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::draft("Parent".into());
        chat.connected = true;
        let request = chat.prompt("start".into(), &[]);
        chat.queue.push_back(FollowUp {
            text: "next".into(),
            files: vec![],
        });
        incoming
            .send(Ok(
                json!({"id":request["id"],"result":{"stopReason":"cancelled"}}),
            ))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(chat.stopped);
        assert_eq!(chat.queue.len(), 1);
        assert!(outgoing.try_recv().is_err());

        let unrelated = chat.prompt("different question".into(), &[]);
        incoming
            .send(Ok(
                json!({"id":unrelated["id"],"result":{"stopReason":"end_turn"}}),
            ))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(
            outgoing.try_recv().is_err(),
            "a fresh prompt must not release the queue"
        );
        assert_eq!(chat.queue.len(), 1);

        chat.queue.push_back(FollowUp {
            text: "last".into(),
            files: vec![],
        });
        assert!(chat.send_next(transport.as_ref().unwrap()));
        let resumed = outgoing.try_recv().unwrap();
        assert_eq!(resumed["params"]["prompt"][0]["text"], "next");
        assert!(!chat.send_next(transport.as_ref().unwrap()));
        incoming
            .send(Ok(
                json!({"id":resumed["id"],"result":{"stopReason":"end_turn"}}),
            ))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert_eq!(
            outgoing.try_recv().unwrap()["params"]["prompt"][0]["text"],
            "last"
        );
        assert!(chat.queue.is_empty());
    }

    #[test]
    fn cloud_reconnect_keeps_queued_files_paused() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::draft("Cloud".into());
        chat.backend = Backend::Cloud;
        chat.connected = true;
        chat.id = Some("session".into());
        chat.prompt("starting".into(), &[]);
        chat.queue.push_back(FollowUp {
            text: "review".into(),
            files: vec![("notes".into(), "attached text".into())],
        });
        for event in [
            json!({"method":"_devin_rust/reconnecting"}),
            json!({"id":1,"result":{}}),
            json!({"id":2,"result":{}}),
        ] {
            incoming.send(Ok(event)).unwrap();
        }
        chat.receive(&mut transport, Path::new("."));
        assert_eq!(outgoing.try_recv().unwrap()["method"], "session/load");
        assert!(chat.connected && chat.queue_paused);
        let voice = chat.prompt("voice transcript".into(), &[]);
        incoming
            .send(Ok(
                json!({"id":voice["id"],"result":{"stopReason":"end_turn"}}),
            ))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(outgoing.try_recv().is_err());
        assert!(chat.send_next(transport.as_ref().unwrap()));
        let sent = outgoing.try_recv().unwrap();
        assert!(
            sent["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap()
                .contains("attached text")
        );
    }

    #[test]
    fn attachment_only_startup_prompt_sends_once() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::new(Backend::Local, None, "file.txt".into());
        chat.pending_attachments
            .push(("file.txt".into(), "attached text".into()));
        incoming
            .send(Ok(json!({"id": 2, "result": {"sessionId": "local-1"}})))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        let sent = outgoing.try_recv().unwrap();
        assert_eq!(sent["method"], "session/prompt");
        assert!(
            sent["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap()
                .contains("attached text")
        );
        assert!(chat.pending_attachments.is_empty());
        chat.receive(&mut transport, Path::new("."));
        assert!(outgoing.try_recv().is_err());
    }

    #[test]
    fn queued_message_sends_once_connecting_session_becomes_ready() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::new(Backend::Cloud, Some("bot-1".into()), "Bot".into());
        chat.queue.push_back(FollowUp {
            text: "hello bot".into(),
            files: vec![],
        });
        incoming
            .send(Ok(json!({"id": 2, "result": {"sessionId": "bot-1"}})))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(chat.connected);
        assert!(chat.waiting);
        assert!(chat.queue.is_empty());
        let prompt = outgoing.try_recv().unwrap();
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "hello bot");
    }
}
