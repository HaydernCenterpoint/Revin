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

pub struct Tab {
    chatting: bool,
    pub chat: Chat,
    transport: Option<Transport>,
    folder: PathBuf,
    pub selected: Option<Selection>,
    draft: String,
    attachments: Vec<crate::attachments::Attachment>,
}

impl Tab {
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
    finished: bool,
    permission: bool,
    failed: bool,
}

impl Chat {
    pub fn pause_queue(&mut self) {
        self.queue_paused = !self.queue.is_empty();
    }

    fn restore_unsupported_draft(
        &mut self,
        draft: &mut String,
        files: &mut Vec<crate::attachments::Attachment>,
    ) {
        if self.connected
            && !self.supports_images
            && crate::attachments::has_image(&self.pending_attachments)
        {
            if !draft.is_empty() {
                self.pending.push_str("\n\n");
            }
            draft.insert_str(0, &std::mem::take(&mut self.pending));
            files.append(&mut self.pending_attachments);
        }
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
        // Bound work on each tab so a busy stream cannot starve other tabs.
        for _ in 0..256 {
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
            if was_connected && !self.connected {
                self.pause_queue();
            }
            changes.permission |= !had_permission && !self.permissions.is_empty();
            if waiting && !self.waiting && was_connected {
                self.stopped |= interrupted;
                changes.failed |= failed;
                if failed || self.stopped {
                    self.pause_queue();
                }
                if self.queue_paused || !self.send_next(t) {
                    changes.finished = true;
                }
            }
        }
        changes
    }
}

impl App {
    pub fn poll_tabs(&mut self) {
        let mut updates = Vec::new();
        let changes = self.chat.receive(&mut self.transport, &self.folder);
        self.chat
            .restore_unsupported_draft(&mut self.draft, &mut self.attachments);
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
            let changes = tab.chat.receive(&mut tab.transport, &tab.folder);
            tab.chat
                .restore_unsupported_draft(&mut tab.draft, &mut tab.attachments);
            updates.push((&tab.chat, &mut tab.selected, changes, false));
        }
        let mut drafts = None;
        let mut refresh_local = false;
        let mut refresh_core = false;
        let mut refresh_cloud = false;
        let mut refresh_files = false;
        for (chat, selected, changes, read) in updates {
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
                "Error"
            } else if changes.permission && !chat.permissions.is_empty() && p.show_permissions {
                "Needs permission"
            } else if changes.finished && !changes.failed && !chat.stopped && p.show_finished {
                "Finished"
            } else {
                continue;
            };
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
            .chain(std::iter::once(&mut self.selected));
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
    }

    pub fn clear_chat(&mut self) {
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
        if self.chatting || !self.draft.is_empty() || !self.attachments.is_empty() {
            if !self.chatting {
                self.chat = Chat::draft(short(&self.draft, 40));
            }
            self.background.push(Tab {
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
        if self.selected.as_ref() == Some(sel)
            && (self.transport.is_some() || !self.chatting && !self.draft.is_empty())
        {
            self.goto_view(View::Sessions);
            return true;
        }
        if let Some(i) = self
            .background
            .iter()
            .position(|t| t.selected.as_ref() == Some(sel))
        {
            self.activate_tab(i);
            return true;
        }
        if self.chatting && self.selected.as_ref() == Some(sel) && self.transport.is_none() {
            self.reconnect();
            return true;
        } else {
            self.park_chat();
        }
        if self.view != View::Split {
            self.goto_view(View::Sessions);
        }
        false
    }

    pub fn activate_tab(&mut self, index: usize) {
        let tab = self.background.remove(index);
        self.park_chat();
        if self.folder != tab.folder {
            self.set_folder(tab.folder);
        }
        self.chat = tab.chat;
        self.transport = tab.transport;
        self.selected = tab.selected;
        self.draft = tab.draft;
        self.attachments = tab.attachments;
        self.chatting = tab.chatting;
        self.focus_prompt = true;
        self.goto_view(View::Sessions);
        self.mark_read();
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
                && !chat.title.to_lowercase().contains(&query)
                && !chat.matches_text(&query)
                && !tab.draft.to_lowercase().contains(&query)
            {
                continue;
            }
            let status = if !tab.chatting {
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
                    let name = short(&chat.title, 18);
                    if ui.button(name).on_hover_text(&chat.title).clicked() {
                        activate = Some(i);
                    }
                    if !chat.waiting
                        && !tab.has_unsent()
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
            self.activate_tab(i);
        } else if let Some(i) = close {
            self.background.remove(i);
        }
        ui.separator();
    }

    pub fn session_inbox(&mut self, ctx: &Context) {
        let mut jump = None;
        let d = &mut self.desktop;
        let dialog = Modal::new(Id::unique("session_inbox")).show(ctx, |ui| {
            ui.set_width(430.);
            ui.heading("Inbox");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.unread_only, false, "All");
                ui.selectable_value(&mut d.unread_only, true, "Unread");
                if ui.button("Mark all read").clicked() {
                    for alert in &mut d.alerts {
                        alert.read = true;
                    }
                }
            });
            ScrollArea::vertical().max_height(350.).show(ui, |ui| {
                let mut count = 0;
                for alert in d.alerts.iter_mut().filter(|a| !d.unread_only || !a.read) {
                    count += 1;
                    ui.horizontal_wrapped(|ui| {
                        if !alert.read && ui.small_button("Mark read").clicked() {
                            alert.read = true;
                        }
                        let text = format!("{} · {}", alert.status, short(&alert.title, 40));
                        if ui.selectable_label(!alert.read, text).clicked() {
                            alert.read = true;
                            jump = Some(alert.tab_id);
                        }
                    });
                }
                if count == 0 {
                    ui.label("No notifications");
                }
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
        let mut transcript = format!("# {}\n", self.chat.title);
        for item in &self.chat.items {
            let (role, body) = match item {
                ChatItem::Assistant(text) => ("Assistant", text),
                ChatItem::User(text) => ("You", text),
                ChatItem::Notice(text) => ("Notice", text),
                _ => continue,
            };
            transcript.push_str(&format!("\n## {role}\n\n{body}\n"));
        }
        self.notice = match fs::write(path, transcript) {
            Ok(()) => "Conversation exported".into(),
            Err(e) => e.to_string(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        chat.restore_unsupported_draft(&mut draft, &mut files);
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
        assert!(!chat.receive(&mut transport, folder).finished);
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
        assert!(chat.receive(&mut transport, folder).failed);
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
}
