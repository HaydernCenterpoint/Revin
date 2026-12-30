//! Start a transport before replacing the active conversation or consuming its draft.
use super::{App, Backend, Chat, FollowUp, Selection, Transport, View, short};
use crate::{model_picker::SendTarget, workspaces::Remote};
use std::path::PathBuf;

/// What the built-in agent can put into its answers.
const SHOWS: &str = "\
Your answers are shown as Markdown in the Revin app. When it helps the user, you can show:
- Diagrams: a ```mermaid block.
- Charts: a ```chart block with one JSON object in the shape of Chart.js: type (bar, line, area, pie, doughnut, \
scatter), title, unit, data.labels and data.datasets. Use numbers you have, never invented ones.
- Pictures, GIFs, videos and sound from this computer: ![caption](path), alone on its line. The path can start at the workspace.";

impl App {
    pub fn send_target(&self) -> SendTarget {
        if self.aicore_mode {
            SendTarget::Aicore
        } else if self.cloud_mode {
            SendTarget::Cloud
        } else {
            SendTarget::Local
        }
    }

    pub fn set_send_target(&mut self, target: SendTarget) {
        if target != SendTarget::Cloud {
            self.desktop.local_target = Some(target);
        } else if self.send_target() != SendTarget::Cloud {
            self.desktop.local_target = Some(self.send_target());
        }
        self.cloud_mode = target == SendTarget::Cloud;
        self.aicore_mode = target == SendTarget::Aicore;
        self.prefs.run_in_cloud = self.cloud_mode;
        self.prefs.run_with_aicore = self.aicore_mode;
        self.save_prefs();
    }

    pub(super) fn prepare_session(
        &self,
        backend: Backend,
        id: Option<String>,
        title: String,
    ) -> Result<(Chat, Transport), String> {
        self.prepare_session_in_org(backend, None, id, title)
    }

    fn prepare_session_in_org(
        &self,
        backend: Backend,
        org: Option<String>,
        id: Option<String>,
        title: String,
    ) -> Result<(Chat, Transport), String> {
        let backend = match (self.leader_at(&self.folder), &backend) {
            (Some(leader), Backend::Local | Backend::Acp { .. }) => {
                if id.is_some() && leader.source.is_empty() != matches!(backend, Backend::Local) {
                    return Err("This session belongs to another source. Open it from Leadership.".into());
                }
                self.leader_backend(leader)?
            }
            _ => backend,
        };
        let mut chat = Chat::new(backend, id, title);
        if matches!(chat.backend, Backend::Local | Backend::Cloud)
            && let Some(import) = chat.id.as_deref().and_then(crate::import::recall)
        {
            chat.show_import(import, true);
        }
        if matches!(chat.backend, Backend::Local | Backend::Aicore | Backend::Acp { .. }) {
            chat.folders = self.session_folders(chat.id.as_deref());
        }
        let ctx = self.ctx.clone();
        let transport = match &chat.backend {
            Backend::Local | Backend::Cloud => {
                chat.desired_mode = self.mode_for(chat.target());
                chat.desired_model = self.model_for(chat.target());
                chat.desired_thought = self.thought_for();
                chat.desired_speed = self.speed_for();
                if chat.is_cloud() {
                    if !crate::cloud::api::configured() {
                        return Err(crate::cloud::api::SET_PAT.into());
                    }
                    let mut org_id = org.unwrap_or_else(|| self.cloud.snap.billing.org_id.clone());
                    if org_id.is_empty() {
                        org_id.clone_from(&self.cloud.org_pref);
                    }
                    Transport::connect_cloud(ctx, org_id)
                } else {
                    chat.servers.extend(self.prefs.desktop.memory_servers(&self.folder));
                    self.dress_leader(&mut chat, &self.folder);
                    let model = chat.id.is_none().then_some(chat.desired_model.as_str());
                    Transport::start(ctx, &self.folder, model)
                        .map_err(|e| format!("Could not start Devin: {e}"))?
                }
            }
            Backend::Analysis(profile) => Transport::analysis(ctx, &self.folder, *profile)
                .map_err(|e| format!("Could not start {}: {e}", profile.label()))?,
            Backend::Aicore => {
                chat.model_source = Some(self.prefs.aicore.model_source());
                let config = self.aicore_config(chat.id.as_deref());
                chat.desired_mode = config.mode.id().into();
                chat.desired_model = config.model.clone();
                chat.servers = self.prefs.desktop.mcp_servers();
                chat.servers.extend(self.prefs.desktop.memory_servers(&self.folder));
                Transport::aicore(ctx, config)
            }
            Backend::Remote(remote) => {
                chat.desired_mode = self.prefs.mode.clone();
                chat.desired_model = self.prefs.model.clone();
                remote
                    .agent()
                    .and_then(|cmd| Transport::remote(ctx, cmd))
                    .map_err(|e| e.to_string())?
            }
            Backend::Acp { name, cmd, args, env } => {
                chat.servers = self.prefs.desktop.computer_server().into_iter().collect();
                chat.servers.extend(self.prefs.desktop.memory_servers(&self.folder));
                chat.desired_mode = self.prefs.mode.clone();
                chat.desired_model = self.prefs.model.clone();
                Transport::acp(ctx, &self.folder, cmd, args, env)
                    .map_err(|e| format!("Could not start {name}: {e}"))?
            }
        };
        if chat.is_third_party() {
            self.dress_leader(&mut chat, &self.folder);
        }
        Ok((chat, transport))
    }

    fn aicore_config(&self, id: Option<&str>) -> aicore::acp::AgentConfig {
        let mut config = self.prefs.aicore.agent_config();
        let mut system = aicore::engine::default_system_prompt(&self.folder);
        system.push('\n');
        system.push_str(SHOWS);
        system.push('\n');
        system.push_str(&self.prefs.desktop.instructions);
        if let Some(bot) = self
            .prefs
            .bots
            .iter()
            .find(|bot| Some(bot.id.as_str()) == id)
        {
            system.push('\n');
            system.push_str(&bot.system());
        }
        config.system = Some(system);
        config
    }

    pub(super) fn activate_session(&mut self, chat: Chat, transport: Transport) {
        self.transport = Some(transport);
        self.chat = chat;
        self.chatting = true;
        self.renaming = false;
        self.notice.clear();
    }

    pub fn start_session(&mut self, title: String, prompt: Option<String>) {
        let backend = if self.send_target() == SendTarget::Local
            && !self.prefs.selected_acp_agent.is_empty()
        {
            let a = match self.source_agent(&self.prefs.selected_acp_agent).cloned() {
                Ok(agent) => agent,
                Err(error) => { self.notice = error; return; }
            };
            Backend::Acp {
                name: a.name,
                cmd: a.cmd,
                args: a.args,
                env: a.env,
            }
        } else {
            match self.send_target() {
                SendTarget::Local => Backend::Local,
                SendTarget::Cloud => Backend::Cloud,
                SendTarget::Aicore => Backend::Aicore,
            }
        };
        match self.prepare_session(backend, None, title) {
            Ok((mut chat, transport)) => {
                if chat.is_cloud() {
                    chat.cloud_platform = self.desktop.cloud_platform;
                }
                // A voice-only connection has no startup prompt to carry the files.
                if let Some(prompt) = prompt {
                    chat.inline_edit = self.chat.inline_edit.take();
                    chat.pending = prompt;
                    chat.pending_attachments = std::mem::take(&mut self.attachments);
                }
                self.draft.clear();
                self.activate_session(chat, transport);
            }
            Err(error) => self.notice = error,
        }
    }

    /// Opens an empty session in a project right away, ready to type in.
    pub fn new_session_in(&mut self, folder: PathBuf) {
        if !folder.is_dir() {
            self.notice = format!("{} is not there any more.", folder.display());
            return;
        }
        // A second click does not pile up empty sessions.
        if self.chatting && self.folder == folder && self.chat.untouched() && self.transport.is_some() {
            self.goto_view(View::Sessions);
            self.focus_prompt = true;
            return;
        }
        let waiting = |tab: &super::Tab| tab.chatting && tab.folder == folder && tab.chat.untouched() && (tab.transport.is_some() || tab.chat.asleep);
        if let Some(index) = self.background.iter().position(waiting) {
            self.activate_tab(index);
            return;
        }
        if self.send_target() == SendTarget::Cloud {
            self.set_send_target(self.desktop.local_target.unwrap_or(SendTarget::Local));
        }
        if !self.aicore_mode && self.prefs.selected_acp_agent.is_empty() && !self.auth.is_ready() {
            self.login();
            return;
        }
        self.park_chat();
        self.set_folder(folder);
        self.start_session(crate::agent::NEW_SESSION.into(), None);
        self.goto_view(View::Sessions);
        self.focus_prompt = true;
    }

    pub fn open_saved(&mut self, selected: Selection, cwd: PathBuf, title: String) {
        self.open_saved_in_view(selected, cwd, title, false);
    }

    pub fn open_saved_in_view(
        &mut self,
        selected: Selection,
        cwd: PathBuf,
        title: String,
        keep_view: bool,
    ) {
        let (backend, id) = match &selected {
            Selection::Remote(id) => (Backend::Local, id.clone()),
            Selection::Cloud(id) => (Backend::Cloud, id.clone()),
            Selection::Aicore(id) => (Backend::Aicore, id.clone()),
            Selection::Draft(i) => return self.open_draft(*i),
        };
        if self.resume_tab_in(&selected, keep_view) {
            return;
        }
        if !cwd.as_os_str().is_empty() && cwd.is_dir() {
            self.set_folder(cwd);
        }
        self.selected = Some(selected);
        match self.prepare_session(backend, Some(id), title) {
            Ok((chat, transport)) => self.activate_session(chat, transport),
            Err(error) => self.notice = error,
        }
    }

    pub fn connect_cloud_session_in_org(
        &mut self,
        org: Option<String>,
        session_id: Option<String>,
        title: String,
        pending: String,
        attachments: Vec<crate::attachments::Attachment>,
    ) {
        match self.prepare_session_in_org(Backend::Cloud, org, session_id, title) {
            Ok((mut chat, transport)) => {
                chat.pending = pending;
                chat.pending_attachments = attachments;
                self.activate_session(chat, transport);
            }
            Err(error) => {
                if !pending.is_empty() || !attachments.is_empty() {
                    self.restore_prompt(pending, attachments);
                }
                self.notice = error;
            }
        }
    }

    pub fn start_analysis(
        &mut self,
        profile: crate::analysis::Profile,
        prompt: String,
    ) -> Result<(), String> {
        let (mut chat, transport) =
            self.prepare_session(Backend::Analysis(profile), None, profile.label().into())?;
        chat.pending = prompt;
        self.park_chat();
        self.activate_session(chat, transport);
        self.goto_view(View::Sessions);
        Ok(())
    }

    pub fn remote_session(&mut self, remote: Remote) -> Result<(), String> {
        let title = remote.display();
        let (chat, transport) = self.prepare_session(Backend::Remote(remote), None, title)?;
        if self.chatting {
            self.park_chat();
        }
        self.selected = None;
        self.activate_session(chat, transport);
        self.focus_prompt = true;
        self.goto_view(View::Sessions);
        Ok(())
    }

    pub fn reconnect(&mut self) {
        let title = match &self.chat.backend {
            Backend::Remote(remote) => remote.display(),
            _ => self.chat.title.clone(),
        };
        // Nothing was written into a new import, so its session was never saved.
        let id = self.chat.id.clone().filter(|_| self.chat.import.is_none() || self.chat.import_given);
        match self.prepare_session(self.chat.backend.clone(), id, title) {
            Ok((mut chat, transport)) => {
                chat.restore_tab(&mut self.chat);
                if matches!(chat.backend, Backend::Remote(_)) {
                    self.focus_prompt = true;
                    self.selected = None;
                }
                self.activate_session(chat, transport);
                if self.view != View::Bots {
                    self.goto_view(View::Sessions);
                }
            }
            Err(error) => self.notice = error,
        }
    }

    pub fn start_child(&mut self) {
        self.start_child_with(String::new(), vec![]);
    }

    pub fn start_child_with(&mut self, prompt: String, files: Vec<crate::attachments::Attachment>) {
        if !self.chatting || self.chat.id.is_none() {
            return;
        }
        let title = match &self.chat.backend {
            Backend::Remote(remote) => remote.display(),
            _ => format!("Child of {}", short(&self.chat.title, 40)),
        };
        match self.prepare_session(self.chat.backend.clone(), None, title) {
            Ok((mut chat, transport)) => {
                chat.parent = Some(self.chat.tab_id);
                chat.pending = prompt;
                chat.pending_attachments = files;
                self.park_chat();
                self.activate_session(chat, transport);
                self.goto_view(View::Sessions);
                self.focus_prompt = true;
            }
            Err(error) => {
                self.draft.push_str(&prompt);
                self.attachments.extend(files);
                self.notice = error;
            }
        }
    }
}

impl Chat {
    pub(super) fn restore_tab(&mut self, old: &mut Chat) {
        self.tab_id = old.tab_id;
        self.inline_edit = old
            .inline_edit
            .take()
            .filter(|edit| edit.response_start.is_none());
        self.parent = old.parent;
        if let Some(import) = old.import.take() {
            self.show_import(import, old.import_given);
        }
        self.queue = std::mem::take(&mut old.queue);
        self.queue_manager = old.queue_manager.take();
        if !old.pending.is_empty() || !old.pending_attachments.is_empty() {
            if let Some(manager) = &mut self.queue_manager {
                manager.prepend_pending();
            }
            self.queue.push_front(FollowUp {
                text: std::mem::take(&mut old.pending),
                files: std::mem::take(&mut old.pending_attachments),
            });
        }
        self.pause_queue();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn reconnect_keeps_the_unsent_prompt_first_and_waits_for_review() {
        let mut old = Chat::new(Backend::Local, None, "Child".into());
        old.parent = Some(42);
        old.pending = "first".into();
        old.pending_attachments
            .push(("notes".into(), "contents".into()));
        old.queue.push_back(FollowUp {
            text: "second".into(),
            files: vec![],
        });

        let mut chat = Chat::new(Backend::Local, None, old.title.clone());
        chat.restore_tab(&mut old);
        let replies = chat
            .handle(
                json!({"id":2, "result":{"sessionId":"new"}}),
                Path::new("."),
            )
            .unwrap();
        assert!(replies.is_empty());
        assert_eq!(chat.tab_id, old.tab_id);
        assert_eq!(chat.parent, Some(42));
        assert!(chat.queue_paused);
        assert_eq!(chat.queue.len(), 2);
        assert_eq!(chat.queue[0].text, "first");
        assert!(
            matches!(&chat.queue[0].files[0].1, crate::attachments::Content::Text(text) if text == "contents")
        );
        assert_eq!(chat.queue[1].text, "second");
    }

    #[test]
    fn backend_controls_acp_directory_and_history_selection() {
        let mut remote = Remote::default();
        remote.cwd = "/workspace".into();
        let folder = Path::new("local");
        for (backend, cwd, selection) in [
            (
                Backend::Local,
                "local",
                Some(Selection::Remote("id".into())),
            ),
            (Backend::Cloud, "/", Some(Selection::Cloud("id".into()))),
            (
                Backend::Aicore,
                "local",
                Some(Selection::Aicore("id".into())),
            ),
            (Backend::Remote(remote), "/workspace", None),
        ] {
            let mut chat = Chat::new(backend, Some("id".into()), "saved".into());
            let requests = chat.handle(json!({"id":1}), folder).unwrap();
            assert_eq!(requests[0]["method"], if chat.is_cloud() { "session/resume" } else { "session/load" });
            assert_eq!(requests[0]["params"]["cwd"], cwd);
            assert!(chat.selection() == selection);
        }
    }
}
