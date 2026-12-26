//! Sessions that nobody looks at give their memory back.
//!
//! Every Devin session runs its own agent and its own copy of each MCP server, which is often more
//! than half a gigabyte. A session that is done and stays in the background for a while is closed.
//! Its messages stay on screen, and it is loaded again when it is opened.
use super::*;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(10 * 60);
const LOOK_EVERY: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct Sleep {
    /// When each tab was last in use.
    used: HashMap<u64, Instant>,
    looked: Option<Instant>,
}

impl Tab {
    /// Whether nothing would be lost if the agent of this tab stopped now.
    fn at_rest(&self) -> bool {
        let chat = &self.chat;
        self.chatting
            && matches!(chat.backend, Backend::Local | Backend::Analysis(_))
            && chat.connected
            && chat.id.is_some()
            && !chat.waiting
            && chat.permissions.is_empty()
            && chat.subagents.is_empty()
            && chat.queue.is_empty()
            && chat.pending.is_empty()
            && chat.undo.is_none()
            && (chat.import.is_none() || chat.import_given)
            && chat.copying.is_none()
            && !self.terminal.active()
    }
}

impl App {
    pub(crate) fn poll_sleep(&mut self) {
        // Only Windows tells reliably which programs an agent still runs.
        if !cfg!(windows) || !self.prefs.desktop.sleep_sessions {
            return;
        }
        let sleep = &mut self.desktop.sleep;
        if sleep.looked.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return;
        }
        let now = Instant::now();
        sleep.looked = Some(now);
        let idle = std::env::var("REVIN_SLEEP_AFTER").ok().and_then(|s| s.parse().ok()).map_or(IDLE, Duration::from_secs);
        let mut used = std::mem::take(&mut sleep.used);
        used.retain(|id, _| self.background.iter().any(|tab| tab.chat.tab_id == *id));
        let mut waiting = false;
        let leading = self.leader_tabs();
        for tab in &mut self.background {
            let id = tab.chat.tab_id;
            let shown = self.desktop.panes.contains(id) || self.desktop.swarm.as_ref().is_some_and(|swarm| swarm.owns(id)) || leading.contains(&id);
            let Some(transport) = tab.transport.as_ref().filter(|_| !shown && tab.at_rest()) else {
                used.remove(&id);
                continue;
            };
            let since = *used.entry(id).or_insert(now);
            if now - since < idle {
                waiting = true;
            } else if transport.process().is_none_or(platform::runs_work) {
                // A server or a build that the agent started goes on. Look again later.
                used.insert(id, now);
                waiting = true;
            } else {
                tab.transport = None;
                tab.chat.connected = false;
                tab.chat.asleep = true;
                used.remove(&id);
            }
        }
        self.desktop.sleep.used = used;
        if waiting {
            self.ctx.request_repaint_after(LOOK_EVERY);
        }
    }

    /// Starts the agent of a sleeping session again. It keeps its model and mode.
    pub(crate) fn wake(&mut self, chat: &mut Chat, folder: &Path) -> Option<Transport> {
        // An empty session was never saved, so it simply starts anew.
        let id = chat.id.clone().filter(|_| !chat.untouched());
        chat.asleep = false;
        let own = std::mem::replace(&mut self.folder, folder.to_owned());
        let session = self.prepare_session(chat.backend.clone(), id, chat.title.clone());
        self.folder = own;
        match session {
            Ok((new, transport)) => {
                let old = std::mem::replace(chat, new);
                chat.wake_from(old);
                Some(transport)
            }
            Err(error) => {
                self.notice = error;
                None
            }
        }
    }
}

impl Chat {
    fn wake_from(&mut self, mut old: Chat) {
        self.restore_tab(&mut old);
        let config = &old.config;
        for (wanted, current) in [
            (&mut self.desired_mode, &config.mode.current),
            (&mut self.desired_model, &config.model.current),
            (&mut self.desired_thought, &config.thought.current),
            (&mut self.desired_speed, &config.speed.current),
        ] {
            if !current.is_empty() {
                wanted.clone_from(current);
            }
        }
        self.config = old.config;
        self.usage = old.usage;
        self.commands = old.commands;
        self.web_url = old.web_url;
        // The messages stay until the agent sends them again.
        self.items = old.items;
        self.times = old.times;
        self.transcript_layout = old.transcript_layout;
        self.reconnecting = Some("Waking up…".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_session_wakes_with_its_messages_model_and_mode() {
        let mut old = Chat::new(Backend::Local, Some("calm-otter".into()), "Fix".into());
        old.config.model.current = "swe-2-1-high".into();
        old.config.mode.current = "ask".into();
        old.items.push(ChatItem::User("go".into()));
        let id = old.tab_id;
        let mut chat = Chat::new(Backend::Local, Some("calm-otter".into()), "Fix".into());
        chat.desired_model = "the default".into();
        chat.wake_from(old);
        assert_eq!((chat.tab_id, chat.items.len()), (id, 1));
        assert_eq!((chat.desired_model.as_str(), chat.desired_mode.as_str()), ("swe-2-1-high", "ask"));
        // The agent repeats the conversation, so it must not show twice.
        let load = chat.handle(json!({"id":1,"result":{"agentCapabilities":{}}}), Path::new(".")).unwrap();
        assert_eq!(load[0]["method"], "session/load");
        assert!(chat.items.is_empty());
    }
}
