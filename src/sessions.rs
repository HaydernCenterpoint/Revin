//! A live tab retains its transport, working directory, composer and permission queue.
mod connection;
pub(crate) mod dictation;
pub(super) mod panes;
pub(crate) mod discord;
pub(crate) mod groups;
pub(crate) mod leaders;
pub(crate) mod swarm;
mod queue;
pub(super) mod sleep;
pub(crate) mod remote;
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
    pub(super) fn works_in(&self, folder: &Path) -> bool {
        self.chatting && self.folder.starts_with(folder)
    }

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

    pub(super) fn is_session(&self) -> bool {
        self.chatting && matches!(self.page.view(), View::Sessions | View::Split)
    }

    pub fn has_unsent(&self) -> bool {
        self.chat.has_unsent(&self.draft, &self.attachments)
    }

    pub fn cloud_in_use(&self) -> bool {
        self.chat.is_cloud() && (self.chat.waiting || self.has_unsent())
    }
}

const TAB_IN_USE: &str =
    "This tab is still working or has unsent content. Stop it or clear the draft, then close it.";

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
    pub(super) fn target(&self) -> SendTarget {
        if self.is_aicore() {
            SendTarget::Aicore
        } else if self.is_cloud() {
            SendTarget::Cloud
        } else {
            SendTarget::Local
        }
    }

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

    /// Whether a message can reach the agent in the middle of its work.
    pub(super) fn can_steer(&self) -> bool {
        self.supports_steering && self.connected && self.waiting && !self.stopped && self.permissions.is_empty()
    }

    fn send_next(&mut self, transport: &Transport) -> bool {
        if !self.can_send_next() {
            return false;
        }
        if let Some(next) = self.queue.front_mut()
            && !crate::attachments::settle(&mut next.files)
        {
            self.loading_next = true;
            return false;
        }
        self.loading_next = false;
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

    pub(super) fn selection(&self) -> Option<Selection> {
        let id = self.id.clone()?;
        match self.backend {
            Backend::Local | Backend::Analysis(_) => Some(Selection::Remote(id)),
            Backend::Cloud => Some(Selection::Cloud(id)),
            Backend::Aicore => Some(Selection::Aicore(id)),
            Backend::Remote(_) | Backend::Acp { .. } => None,
        }
    }

    fn receive(&mut self, transport: &mut Option<Transport>, folder: &Path) -> Changes {
        let mut changes = Changes::default();
        let Some(t) = transport.as_ref() else {
            return changes;
        };
        if (self.loading_next || !self.queue.is_empty() && !self.waiting) && !self.queue_paused {
            self.send_next(t);
        }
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
                    .or_else(|| v["params"]["update"]["stopReason"].as_str())
                    .is_some_and(|s| s != "end_turn")
            });
            let replies = match event.and_then(|msg| self.handle(msg, folder)) {
                Ok(replies) => replies,
                Err(e) => {
                    self.pause_queue();
                    self.connected = false;
                    self.waiting = false;
                    self.stop_subagents();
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
        let sweep = Id::unique("rest_pictures");
        let now = self.ctx.input(|i| i.time);
        if now - self.ctx.data(|d| d.get_temp::<f64>(sweep).unwrap_or(0.)) > 10. {
            self.ctx.data_mut(|d| d.insert_temp(sweep, now));
            for chat in std::iter::once(&self.chat).chain(self.background.iter().map(|tab| &tab.chat)) {
                for item in &chat.items {
                    if let ChatItem::Image(picture) = item {
                        picture.rest();
                    }
                }
            }
        }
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
        if !self.desktop.focus.quiet && !self.chat.permissions.is_empty()
            && (self.view == View::Editor
                || self.view == View::Browser && !self.desktop.browser.split)
        {
            self.goto_view(View::Sessions);
        }
        if changes.finished && !self.desktop.focus.quiet
            && !changes.failed
            && !self.chat.stopped
            && self
                .call
                .as_ref()
                .is_some_and(|c| !c.is_deafened())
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
        let members = self.member_tabs();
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
                    Backend::Remote(_) | Backend::Acp { .. } => {}
                }
                refresh_files |= changes.finished
                    && matches!(chat.backend, Backend::Local | Backend::Aicore);
            }
            let p = &self.prefs.desktop;
            let status = if changes.failed && p.show_errors {
                if !self.desktop.focus.quiet {
                    self.desktop.session_error = Some((
                        format!("Session error · {}", chat.title),
                        std::time::Instant::now(),
                    ));
                }
                "Error"
            } else if changes.permission && !chat.permissions.is_empty() && p.show_permissions {
                if chat.permissions.first().is_some_and(requests::is_question) {
                    "Has a question"
                } else {
                    "Needs permission"
                }
            } else if changes.finished && !changes.failed && !chat.stopped && p.show_finished && !members.contains(&chat.tab_id) {
                "Finished"
            } else {
                continue;
            };
            let quiet = self.desktop.focus.quiet;
            let background = !self.ctx.input(|i| i.focused);
            if quiet {
                self.desktop.focus.record(chat.tab_id, status);
            }
            if !quiet && p.system_alerts && background {
                platform::notify(&chat.title, status, p.alert_sound);
            }
            if !quiet && p.flash_window && background {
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
                    read: read && !quiet && !background,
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

    fn open_chats(&self) -> impl Iterator<Item = (&Chat, &PathBuf)> {
        std::iter::once((&self.chat, &self.folder))
            .filter(|_| self.chatting)
            .chain(self.background.iter().map(|tab| (&tab.chat, &tab.folder)))
    }

    pub fn tab_needs_approval(&self, sel: &Selection) -> bool {
        self.open_chats()
            .any(|(chat, _)| !chat.permissions.is_empty() && chat.selection().as_ref() == Some(sel))
    }

    /// Sessions running in this window are listed before their agent has saved them.
    pub(super) fn add_live_sessions(&self, entries: &mut Vec<Entry>) {
        for (chat, folder) in self.open_chats().filter(|(chat, _)| chat.waiting || chat.untouched()) {
            let (Some(sel), Some(id)) = (chat.selection(), chat.id.as_ref()) else {
                continue;
            };
            let bot = self.prefs.bots.iter().any(|bot| bot.id == *id)
                || self.cloud.snap.bots.iter().any(|bot| bot.devin_id == *id);
            if bot || entries.iter().any(|e| e.sel == sel) {
                continue;
            }
            entries.push(Entry {
                pinned: self.prefs.pinned_ids.contains(id),
                sel,
                title: chat.title.clone(),
                when: "Now".into(),
                hint: folder.display().to_string(),
                stamp: Local::now().timestamp(),
                cwd: folder.clone(),
                done: false,
                status: if chat.waiting { board::Status::Running } else { board::Status::Recent },
                pull_request: None,
                space: String::new(),
                unread: false,
            });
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
            || self.desktop.dictation.owns_draft(self.chat.tab_id)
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
                if self.chat.tab_id != 0 {
                    chat.tab_id = self.chat.tab_id;
                }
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
        if self.chat.asleep {
            let mut chat = std::mem::take(&mut self.chat);
            let folder = self.folder.clone();
            self.transport = self.wake(&mut chat, &folder);
            self.chat = chat;
        }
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
        let tab = self.background.remove(index);
        self.park_tab(Some(self.page(self.view)));
        self.restore_window_tab(tab);
    }

    /// Move to the next or previous tab as they appear in the title bar.
    pub(super) fn cycle_window_tab(&mut self, forward: bool) {
        let next = self.desktop.tab_strip.neighbour(self.chat.tab_id, forward, true);
        if let Some(index) = self.background_index(next) {
            self.select_window_tab(index);
        }
    }

    pub(super) fn background_index(&self, id: Option<u64>) -> Option<usize> {
        self.background
            .iter()
            .position(|tab| Some(tab.chat.tab_id) == id)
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
            self.notice = TAB_IN_USE.into();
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
        let strip = &self.desktop.tab_strip;
        let next = strip
            .neighbour(self.chat.tab_id, true, false)
            .or_else(|| strip.neighbour(self.chat.tab_id, false, false));
        self.clear_chat();
        if !self.background.is_empty() {
            let index = self.background_index(next).unwrap_or(0);
            let tab = self.background.remove(index);
            self.restore_window_tab(tab);
        } else {
            self.goto_view(View::Sessions);
        }
    }

    /// Close a tab that is not in front, with the same protection as the active one.
    pub(super) fn close_background_tab(&mut self, index: usize) {
        let Some(tab) = self.background.get(index) else {
            return;
        };
        let id = tab.chat.tab_id;
        if tab.chat.waiting
            || tab.has_unsent()
            || tab.terminal.active()
            || !tab.terminal.input.is_empty()
            || self.chat.parent == Some(id)
            || self.background.iter().any(|t| t.chat.parent == Some(id))
        {
            self.notice = TAB_IN_USE.into();
            return;
        }
        if tab.chatting && tab.selected.is_none() {
            self.notice = "This session cannot be reopened yet.".into();
            return;
        }
        let tab = self.background.remove(index);
        self.desktop.closed_tab = Some(ClosedTab {
            page: tab.page,
            nav_history: tab.nav_history,
            nav_pos: tab.nav_pos,
            bot: tab.bot,
            selected: tab.selected,
            folder: tab.folder,
        });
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

    pub(crate) fn jump_to_tab(&mut self, id: u64) {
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
        let mut shown_header = false;
        let mut activate = None;
        let mut close = None;
        let query = self.search.to_lowercase();
        let reply = self.chat.last_reply();
        let mut share = None;
        let mut led = self.leader_tabs();
        led.extend(self.group_tabs());
        for (i, tab) in self.background.iter().enumerate() {
            let chat = &tab.chat;
            if tab.chatting && (led.contains(&chat.tab_id) && query.is_empty() || self.is_led(&tab.folder)) {
                continue;
            }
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
            } else if chat.asleep {
                "Asleep"
            } else if tab.transport.is_none() {
                "Disconnected"
            } else if chat.parent.is_some() {
                "Child session"
            } else {
                "Ready"
            };
            if !shown_header {
                let (header, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
                ui.painter().text(
                    header.left_center() + vec2(10., 0.),
                    Align2::LEFT_CENTER,
                    "Open tabs",
                    semi(12.),
                    theme::sub(),
                );
                shown_header = true;
            }
            let can_close = !chat.waiting
                && !tab.has_unsent()
                && !tab.terminal.active()
                && tab.terminal.input.is_empty()
                && (!tab.chatting || tab.selected.is_some())
                && !self
                    .background
                    .iter()
                    .any(|other| other.chat.parent == Some(chat.tab_id))
                && self.chat.parent != Some(chat.tab_id);
            let can_attach = reply.is_some() && !self.chat.waiting;
            ui.push_id(chat.tab_id, |ui| {
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                let title = tab.title();
                let actions = usize::from(can_close) + usize::from(can_attach);
                let end = row.right() - 26. * actions as f32;
                let body = Rect::from_min_max(row.min, pos2(end, row.bottom()));
                let open = hit(ui, body, "open").on_hover_text(format!("{title} · {status}"));
                open.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, format!("{title}, {status}"))
                });
                if open.clicked() {
                    activate = Some(i);
                }
                let icon = if tab.chatting {
                    snapicon::Icon::MessageCircle
                } else {
                    snapicon::Icon::FileText
                };
                art::icon_resp(
                    ui,
                    row.left_center() + vec2(16., 0.),
                    icon,
                    14.,
                    theme::sub(),
                    &open,
                );
                let status_font = FontId::proportional(12.);
                let status_w = text_width(ui, status, status_font.clone());
                let show_status = body.width() >= status_w + 86.;
                let text_w = body.width() - 38. - if show_status { status_w + 8. } else { 0. };
                centered_label(
                    ui,
                    row.left_center() + vec2(32., 0.),
                    title,
                    FontId::proportional(13.),
                    theme::fg(),
                    text_w,
                );
                if show_status {
                    ui.painter().text(
                        body.right_center() - vec2(6., 0.),
                        Align2::RIGHT_CENTER,
                        status,
                        status_font,
                        if !chat.permissions.is_empty() {
                            theme::primary()
                        } else {
                            theme::sub()
                        },
                    );
                }
                let mut x = end;
                let mut action = |icon, label: &str, tip: &str| {
                    let r = rect(pos2(x, row.center().y - 12.), 24., 24.);
                    x += 26.;
                    let button = hit(ui, r, label).on_hover_text(tip);
                    button.widget_info(|| {
                        WidgetInfo::labeled(Role::Button, true, format!("{label} {title}"))
                    });
                    art::icon_resp(ui, r.center(), icon, 12., theme::sub(), &button);
                    button.clicked()
                };
                if can_attach
                    && action(
                        snapicon::Icon::Paperclip,
                        "Attach reply to",
                        "Attach the current session’s latest reply",
                    )
                {
                    share = Some(i);
                }
                if can_close && action(snapicon::Icon::Close, "Close tab", "Close tab") {
                    close = Some(i);
                }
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
        if shown_header {
            ui.separator();
        }
    }

    pub fn session_inbox(&mut self, ctx: &Context) {
        let open_t = ctx.animate_bool_with_time_and_easing(
            Id::unique("notifications_drawer"),
            self.desktop.inbox,
            0.22,
            emath::easing::cubic_out,
        );
        if open_t <= 0.001 {
            return;
        }
        let screen = ctx.content_rect();
        let mut close = false;
        if self.desktop.inbox && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            close = true;
        }
        let scrim_alpha = ((if theme::is_light() { 48. } else { 72. }) * open_t) as u8;
        let scrim_color = if theme::is_light() {
            Color32::from_rgba_unmultiplied(13, 27, 42, scrim_alpha)
        } else {
            Color32::from_black_alpha(scrim_alpha)
        };
        Area::new(Id::unique("notifications_scrim"))
            .order(Order::Foreground)
            .fixed_pos(pos2(screen.left(), screen.top() + TOP_BAR))
            .show(ctx, |ui| {
                let r = Rect::from_min_max(
                    pos2(screen.left(), screen.top() + TOP_BAR),
                    screen.max,
                );
                let resp = ui.allocate_rect(r, Sense::click());
                ui.painter().rect_filled(r, 0, scrim_color);
                if self.desktop.inbox && resp.clicked() {
                    close = true;
                }
            });

        let w = 360_f32.min((screen.width() - 24.).max(260.));
        let x = screen.right() - w + (1. - open_t) * 32.;
        let drawer_h = (screen.height() - TOP_BAR).max(160.);
        let mut jump_tab = None;
        let mut jump_bot = None;
        let mut open_settings = false;
        let bot_items: Vec<(String, String, String, bool)> = self
            .cloud
            .snap
            .bots
            .iter()
            .filter(|b| !b.archived && !b.hidden && (b.is_unread || b.has_unseen_asks))
            .map(|b| {
                let msg = if !b.latest_message.trim().is_empty() {
                    b.latest_message.trim().to_owned()
                } else {
                    "Needs your review".to_owned()
                };
                (b.id.clone(), b.name.clone(), msg, b.has_unseen_asks)
            })
            .collect();
        let d = &mut self.desktop;
        Area::new(Id::unique("notifications_drawer_panel"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, screen.top() + TOP_BAR))
            .show(ctx, |ui| {
                ui.multiply_opacity(open_t);
                let panel_r = rect(pos2(x, screen.top() + TOP_BAR), w, drawer_h);
                // Claim the space, or the scrim below takes every click.
                ui.allocate_rect(panel_r, Sense::hover());
                let p = ui.painter();
                p.rect_filled(panel_r, 0, theme::surface());
                p.line_segment(
                    [panel_r.left_top(), panel_r.left_bottom()],
                    Stroke::new(1., theme::border()),
                );
                let mut panel_ui = ui.new_child(
                    UiBuilder::new()
                        .id_salt("notifications_drawer_body")
                        .max_rect(panel_r),
                );
                panel_ui.set_clip_rect(panel_r.intersect(screen));
                let ui = &mut panel_ui;
                let unread_alerts = d.alerts.iter().filter(|a| !a.read).count();
                let total_unread = unread_alerts + bot_items.len();
                let needs_count = d
                    .alerts
                    .iter()
                    .filter(|a| {
                        let s = a.status.to_ascii_lowercase();
                        s.contains("permission") || s.contains("wait") || s.contains("need")
                    })
                    .count()
                    + bot_items.iter().filter(|b| b.3).count();
                let total_all = d.alerts.len() + bot_items.len();

                let hdr_r = rect(panel_r.min, w, 92.);
                ui.painter().rect_filled(hdr_r, 0, theme::chrome());
                ui.painter().line_segment(
                    [hdr_r.left_bottom(), hdr_r.right_bottom()],
                    Stroke::new(1., theme::border_subtle()),
                );
                snapicon::paint(
                    ui.painter(),
                    pos2(hdr_r.left() + 20., hdr_r.top() + 26.),
                    snapicon::Icon::Bell,
                    14.5,
                    theme::primary(),
                    0.,
                );
                ui.painter().text(
                    pos2(hdr_r.left() + 36., hdr_r.top() + 26.),
                    Align2::LEFT_CENTER,
                    "Notifications",
                    semi(15.),
                    theme::fg(),
                );
                if total_unread > 0 {
                    let badge = total_unread.to_string();
                    let title_w = text_width(ui, "Notifications", semi(15.));
                    let bw = text_width(ui, &badge, semi(11.)) + 14.;
                    let br = rect(pos2(hdr_r.left() + 44. + title_w, hdr_r.top() + 17.), bw, 18.);
                    ui.painter().rect_filled(
                        br,
                        99,
                        theme::primary().gamma_multiply(if theme::is_light() { 0.14 } else { 0.24 }),
                    );
                    ui.painter().text(br.center(), Align2::CENTER_CENTER, badge, semi(11.), theme::primary());
                }
                let close_r = rect(pos2(hdr_r.right() - 34., hdr_r.top() + 13.), 26., 26.);
                let close_btn = hit(ui, close_r, "notif_close").on_hover_text("Close (Esc)");
                art::icon_resp(ui, close_r.center(), snapicon::Icon::Close, 13., theme::fg2(), &close_btn);
                if close_btn.clicked() {
                    close = true;
                }
                let gear_r = rect(pos2(hdr_r.right() - 62., hdr_r.top() + 13.), 26., 26.);
                let gear_btn = hit(ui, gear_r, "notif_settings").on_hover_text("Notification settings");
                art::icon_resp(ui, gear_r.center(), snapicon::Icon::Settings, 13., theme::fg2(), &gear_btn);
                if gear_btn.clicked() {
                    open_settings = true;
                }
                if unread_alerts > 0 {
                    let mr = rect(pos2(hdr_r.right() - 148., hdr_r.top() + 14.), 80., 24.);
                    let mark_btn = hit(ui, mr, "notif_mark_all");
                    ui.painter().text(
                        mr.center(),
                        Align2::CENTER_CENTER,
                        "Mark read",
                        FontId::proportional(11.5),
                        if mark_btn.hovered() { theme::fg() } else { theme::fg2() },
                    );
                    if mark_btn.clicked() {
                        for alert in &mut d.alerts {
                            alert.read = true;
                        }
                    }
                }
                let labels = vec![
                    format!("All {total_all}"),
                    format!("Unread {total_unread}"),
                    format!("Needs you {needs_count}"),
                ];
                if let Some(pick) = segmented(
                    ui,
                    pos2(hdr_r.left() + 14., hdr_r.top() + 50.),
                    &labels,
                    d.inbox_filter.min(2),
                    "notif_filter",
                ) {
                    d.inbox_filter = pick;
                }

                let list_r = Rect::from_min_max(
                    pos2(panel_r.left() + 10., hdr_r.bottom() + 10.),
                    pos2(panel_r.right() - 10., panel_r.bottom() - 10.),
                );
                let mut list = child(ui, list_r, "notif_list");
                ScrollArea::vertical().show(&mut list, |ui| {
                    let mut count = 0usize;
                    for (bot_id, name, msg, is_ask) in &bot_items {
                        if d.inbox_filter == 2 && !*is_ask {
                            continue;
                        }
                        count += 1;
                        let (row_r, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 58.),
                            Sense::click(),
                        );
                        let bg = theme::primary().gamma_multiply(if theme::is_light() { 0.06 } else { 0.12 });
                        ui.painter().rect_filled(row_r, 10, bg);
                        ui.painter().rect_filled(row_r, 10, motion::hover_fill(ui.ctx(), &resp, 14));
                        ui.painter().rect_stroke(row_r, 10, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                        let badge = if *is_ask { "Bot ask" } else { "Bot reply" };
                        let badge_col = if *is_ask { theme::amber() } else { theme::primary() };
                        let bw = text_width(ui, badge, semi(10.5)) + 12.;
                        let br = rect(pos2(row_r.left() + 12., row_r.top() + 8.), bw, 17.);
                        ui.painter().rect_filled(br, 99, badge_col.gamma_multiply(0.18));
                        ui.painter().text(br.center(), Align2::CENTER_CENTER, badge, semi(10.5), badge_col);
                        text_fit_font(ui, pos2(br.right() + 8., row_r.top() + 9.), name, semi(12.5), theme::fg(), (row_r.right() - br.right() - 20.).max(40.));
                        text_fit_font(ui, pos2(row_r.left() + 12., row_r.top() + 31.), msg, FontId::proportional(12.), theme::fg2(), (row_r.width() - 24.).max(40.));
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            jump_bot = Some(bot_id.clone());
                        }
                        ui.add_space(6.);
                    }
                    for alert in d.alerts.iter_mut() {
                        let st_lower = alert.status.to_ascii_lowercase();
                        let is_need = st_lower.contains("permission")
                            || st_lower.contains("question")
                            || st_lower.contains("wait")
                            || st_lower.contains("need");
                        if (d.inbox_filter == 1 && alert.read)
                            || (d.inbox_filter == 2 && !is_need)
                        {
                            continue;
                        }
                        count += 1;
                        let status_col = if st_lower.contains("error") || st_lower.contains("fail") {
                            theme::red()
                        } else if is_need {
                            theme::amber()
                        } else {
                            theme::green()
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
                        ui.painter().rect_filled(row_r, 10, motion::hover_fill(ui.ctx(), &resp, 14));
                        ui.painter().rect_stroke(row_r, 10, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                        if !alert.read {
                            ui.painter().rect_filled(
                                rect(pos2(row_r.left() + 2., row_r.top() + 10.), 3., row_r.height() - 20.),
                                2,
                                theme::primary(),
                            );
                        }
                        let st_w = text_width(ui, &alert.status, semi(10.5)) + 12.;
                        let st_r = rect(pos2(row_r.left() + 12., row_r.top() + 8.), st_w, 17.);
                        ui.painter().rect_filled(st_r, 99, status_col.gamma_multiply(if theme::is_light() { 0.15 } else { 0.24 }));
                        ui.painter().text(st_r.center(), Align2::CENTER_CENTER, &alert.status, semi(10.5), status_col);
                        let right_limit = if !alert.read {
                            let mr = rect(pos2(row_r.right() - 56., row_r.center().y - 10.), 46., 20.);
                            if ui.place(mr, Button::new(RichText::new("Read").size(11.)).corner_radius(6)).clicked() {
                                alert.read = true;
                            }
                            mr.left() - 6.
                        } else {
                            row_r.right() - 10.
                        };
                        text_fit_font(
                            ui,
                            pos2(row_r.left() + 12., row_r.top() + 30.),
                            &short(&alert.title, 48),
                            if !alert.read { semi(12.5) } else { FontId::proportional(12.5) },
                            theme::fg(),
                            (right_limit - row_r.left() - 12.).max(60.),
                        );
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            alert.read = true;
                            jump_tab = Some(alert.tab_id);
                        }
                        ui.add_space(6.);
                    }
                    if count == 0 {
                        let (er, _) = ui.allocate_exact_size(vec2(ui.available_width(), 160.), Sense::hover());
                        let c = pos2(er.center().x, er.center().y - 18.);
                        ui.painter().circle_filled(
                            c,
                            22.,
                            theme::primary().gamma_multiply(if theme::is_light() { 0.12 } else { 0.20 }),
                        );
                        snapicon::paint(ui.painter(), c, snapicon::Icon::Bell, 18., theme::primary(), 0.);
                        ui.painter().text(
                            pos2(er.center().x, c.y + 34.),
                            Align2::CENTER_CENTER,
                            match d.inbox_filter {
                                1 => "No unread notifications",
                                2 => "Nothing waiting on you",
                                _ => "All caught up",
                            },
                            semi(14.),
                            theme::fg(),
                        );
                        ui.painter().text(
                            pos2(er.center().x, c.y + 54.),
                            Align2::CENTER_CENTER,
                            "Completions, approvals, and bot asks appear here.",
                            FontId::proportional(12.),
                            theme::sub(),
                        );
                    }
                });
            });
        if close {
            self.desktop.inbox = false;
        }
        if open_settings {
            self.desktop.inbox = false;
            self.open_settings(account::SettingsTab::Notifications);
        }
        if let Some(bot_id) = jump_bot {
            self.desktop.inbox = false;
            self.open_cloud_bot_page(&bot_id);
        }
        if let Some(id) = jump_tab {
            self.desktop.inbox = false;
            self.jump_to_tab(id);
        }
    }

    /// Animated right-anchored Session Properties drawer showing metadata, usage, and loaded customizations.
    pub fn properties_drawer(&mut self, ctx: &Context) {
        let open_t = ctx.animate_bool_with_time_and_easing(
            Id::unique("properties_drawer"),
            self.desktop.properties,
            0.22,
            emath::easing::cubic_out,
        );
        if open_t <= 0.001 {
            return;
        }
        let screen = ctx.content_rect();
        let mut close = false;
        if self.desktop.properties && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            close = true;
        }
        let scrim_alpha = ((if theme::is_light() { 40. } else { 64. }) * open_t) as u8;
        Area::new(Id::unique("properties_scrim"))
            .order(Order::Foreground)
            .fixed_pos(pos2(screen.left(), screen.top() + TOP_BAR))
            .show(ctx, |ui| {
                let r = Rect::from_min_max(pos2(screen.left(), screen.top() + TOP_BAR), screen.max);
                let resp = ui.allocate_rect(r, Sense::click());
                ui.painter().rect_filled(r, 0, Color32::from_black_alpha(scrim_alpha));
                if self.desktop.properties && resp.clicked() {
                    close = true;
                }
            });

        let w = 360_f32.min((screen.width() - 24.).max(260.));
        let x = screen.right() - w + (1. - open_t) * 32.;
        let h = (screen.height() - TOP_BAR).max(160.);
        let mut do_copy = false;
        let mut do_pin = false;
        let mut do_done = false;
        let mut do_custom = false;
        let sel = self.selected.clone();
        let is_pinned = sel.as_ref().is_some_and(|s| self.is_pinned(s));
        let is_done = sel.as_ref().is_some_and(|s| self.is_done(s));
        Area::new(Id::unique("properties_drawer_panel"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, screen.top() + TOP_BAR))
            .show(ctx, |ui| {
                ui.multiply_opacity(open_t);
                let panel_r = rect(pos2(x, screen.top() + TOP_BAR), w, h);
                ui.painter().rect_filled(panel_r, 0, theme::surface());
                ui.painter().line_segment(
                    [panel_r.left_top(), panel_r.left_bottom()],
                    Stroke::new(1., theme::border()),
                );
                ui.allocate_rect(panel_r, Sense::hover());
                let mut panel = ui.new_child(UiBuilder::new().id_salt("props_body").max_rect(panel_r));
                panel.set_clip_rect(panel_r.intersect(screen));
                let hdr_r = rect(panel_r.min, w, 52.);
                panel.painter().rect_filled(hdr_r, 0, theme::chrome());
                panel.painter().line_segment([hdr_r.left_bottom(), hdr_r.right_bottom()], Stroke::new(1., theme::border_subtle()));
                snapicon::paint(panel.painter(), pos2(hdr_r.left() + 20., hdr_r.center().y), snapicon::Icon::Sliders, 14., theme::primary(), 0.);
                panel.painter().text(pos2(hdr_r.left() + 36., hdr_r.center().y), Align2::LEFT_CENTER, "Session properties", semi(14.5), theme::fg());
                let close_r = rect(pos2(hdr_r.right() - 34., hdr_r.center().y - 13.), 26., 26.);
                let close_btn = hit(&mut panel, close_r, "props_close").on_hover_text("Close (Esc)");
                art::icon_resp(&panel, close_r.center(), snapicon::Icon::Close, 13., theme::fg2(), &close_btn);
                if close_btn.clicked() {
                    close = true;
                }
                let body = Rect::from_min_max(pos2(panel_r.left() + 14., hdr_r.bottom() + 12.), pos2(panel_r.right() - 14., panel_r.bottom() - 12.));
                let mut list = child(&mut panel, body, "props_scroll");
                let kv = |ui: &mut Ui, label: &str, value: String| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(label).size(12.).color(theme::sub()));
                        ui.add_space(10.);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(Label::new(RichText::new(value).font(semi(12.)).color(theme::fg())).truncate());
                        });
                    });
                };
                ScrollArea::vertical().show(&mut list, |ui| {
                    let status = if !self.chat.permissions.is_empty() {
                        ("Approval required", theme::amber())
                    } else if self.chat.waiting {
                        ("Working", theme::primary())
                    } else if is_done {
                        ("Finished", theme::green())
                    } else if self.chat.id.is_some() {
                        ("Ready", theme::fg2())
                    } else {
                        ("Draft", theme::sub())
                    };
                    ui.label(RichText::new(status.0).font(semi(11.5)).color(status.1));
                    ui.add_space(4.);
                    ui.label(RichText::new(self.chat_title()).font(semi(15.)).color(theme::fg()));
                    ui.add_space(12.);

                    Frame::new().fill(theme::surface_alt()).stroke(Stroke::new(1., theme::border_subtle())).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.;
                        kv(ui, "Agent", self.chat.agent_name().to_string());
                        let mode = self.mode_for(self.chat.target());
                        if !mode.is_empty() {
                            kv(ui, "Mode", mode);
                        }
                        let model = self.model_for(self.chat.target());
                        if !model.is_empty() {
                            kv(ui, "Model", model);
                        }
                        let folder = if self.chat.is_cloud() { "Devin Cloud".to_string() } else { model_picker::folder_name(&self.folder) };
                        kv(ui, "Workspace", folder);
                        if !self.git.info.branch.is_empty() {
                            kv(ui, "Branch", format!("{} ({} changed)", self.git.info.branch, self.git.info.changed.len()));
                        }
                        if let Some(id) = &self.chat.id {
                            kv(ui, "Session ID", short(id, 22));
                        }
                    });
                    ui.add_space(12.);

                    let u = &self.chat.usage;
                    if u.size > 0 || u.total_acus > 0. {
                        ui.label(RichText::new("Usage").font(semi(12.5)).color(theme::fg2()));
                        ui.add_space(4.);
                        Frame::new().fill(theme::surface_alt()).stroke(Stroke::new(1., theme::border_subtle())).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.;
                            if u.size > 0 {
                                kv(ui, "Context", format!("{} / {}", chat::format_commas(u.used), chat::format_commas(u.size)));
                            }
                            kv(ui, "Input", chat::format_commas(u.input_tokens));
                            kv(ui, "Output", chat::format_commas(u.output_tokens));
                            kv(ui, "Cached", chat::format_commas(u.cached_tokens));
                            if u.total_acus > 0. {
                                kv(ui, "ACUs", format!("{:.3}", u.total_acus));
                            }
                        });
                        ui.add_space(12.);
                    }

                    ui.label(RichText::new("Loaded customizations").font(semi(12.5)).color(theme::fg2()));
                    ui.add_space(4.);
                    Frame::new().fill(theme::surface_alt()).stroke(Stroke::new(1., theme::border_subtle())).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.;
                        let active_mcp = self.hub.mcp_servers.iter().filter(|m| !m.disabled).count();
                        kv(ui, "MCP servers", format!("{active_mcp} / {}", self.hub.mcp_servers.len()));
                        kv(ui, "Plugins", self.hub.plugins.len().to_string());
                        kv(ui, "Rules", self.hub.rules.len().to_string());
                        kv(ui, "Skills", self.hub.skills.len().to_string());
                    });
                    ui.add_space(12.);

                    ui.horizontal_wrapped(|ui| {
                        if ui.add(Button::new("Copy link / ID").corner_radius(7)).clicked() {
                            do_copy = true;
                        }
                        if sel.as_ref().is_some_and(|s| !matches!(s, Selection::Draft(_)))
                            && ui.add(Button::new(if is_pinned { "Unpin" } else { "Pin" }).corner_radius(7)).clicked()
                        {
                            do_pin = true;
                        }
                        if sel.is_some()
                            && ui.add(Button::new(if is_done { "Reopen" } else { "Mark done" }).corner_radius(7)).clicked()
                        {
                            do_done = true;
                        }
                        if ui.add(Button::new("Customizations").corner_radius(7)).clicked() {
                            do_custom = true;
                        }
                    });
                });
            });
        if close {
            self.desktop.properties = false;
        }
        if do_copy {
            self.copy_session_ref(ctx);
        }
        if do_pin && let Some(s) = sel.clone() {
            self.toggle_pin(s);
        }
        if do_done && let Some(s) = sel {
            self.toggle_done(s);
        }
        if do_custom {
            self.desktop.properties = false;
            self.open_tools(tools_view::ToolsTab::Plugins);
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
                {"configId":"platform","options":[{"value":value}]}
            ]}});
            let setup = chat.handle(created, folder).unwrap();
            assert_eq!(setup.len(), 1);
            assert_eq!(setup[0]["method"], "session/set_config_option");
            assert_eq!(
                setup[0]["params"],
                json!({
                    "sessionId":"abc","configId":"platform","type":"id","value":value
                })
            );
            assert!(!chat.connected && chat.waiting);
            let ack = json!({"id":setup[0]["id"],"result":{"configOptions":[
                {"configId":"platform","currentValue":value}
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
                {"configId":"platform","currentValue":"windows","options":[{"value":"windows"}]}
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
            .send(Ok(json!({"id":2,"result":{"sessionId":"abc","configOptions":[
                {"configId":"platform","options":[{"value":"windows"}]}
            ]}})))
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
            json!({"method":"_revin/reconnecting"}),
            json!({"id":1,"result":{}}),
            json!({"id":2,"result":{}}),
        ] {
            incoming.send(Ok(event)).unwrap();
        }
        chat.receive(&mut transport, Path::new("."));
        assert_eq!(outgoing.try_recv().unwrap()["method"], "session/resume");
        assert!(chat.connected && chat.queue_paused);
        let voice = chat.prompt("voice transcript".into(), &[]);
        incoming
            .send(Ok(
                json!({"id":voice["id"],"result":{"messageId":"new"}}),
            ))
            .unwrap();
        incoming.send(Ok(json!({"method":"session/update","params":{"update":{
            "sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"
        }}}))).unwrap();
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
