//! A copy of a session up to an older message. The agent keeps everything it knew at that point,
//! and the original goes on, even in the middle of a turn.
use super::*;
use crate::agent::{Chat, ChatItem};
use serde_json::{Value, json};
use std::{path::Path, sync::mpsc::Receiver};

/// A copy the agent is making.
pub struct Request {
    /// The message the copy ends before, counted from the latest one.
    from_end: usize,
    /// That message, when the user wants to write it again.
    text: String,
    worktree: bool,
    request: u64,
}

/// A copy that is ready to open.
pub struct Ready {
    session: String,
    text: String,
    worktree: bool,
}

/// A copy that waits for its own checkout.
pub struct Checkout {
    copy: Ready,
    title: String,
    folder: Receiver<Result<PathBuf, String>>,
}

impl Request {
    pub fn answers(&self, id: Option<u64>) -> bool {
        id == Some(self.request)
    }
}

impl Chat {
    /// Asks for a copy that ends before the message at `item`.
    pub fn start_copy(&mut self, item: usize, rewrite: bool, worktree: bool) -> Option<Value> {
        let Some(ChatItem::User(body)) = self.items.get(item) else {
            return None;
        };
        let text = body.split("\n[Attached: ").next().unwrap_or_default().trim();
        let text = if rewrite { text.to_owned() } else { String::new() };
        let later = self.items[item + 1..].iter();
        let from_end = later.filter(|item| matches!(item, ChatItem::User(_))).count();
        let request = self.next_request();
        self.copying = Some(Request { from_end, text, worktree, request });
        Some(self.copy_call(request, "listSteps", json!({})))
    }

    fn copy_call(&self, id: u64, method: &str, mut params: Value) -> Value {
        params["sessionId"] = json!(self.id);
        json!({ "id": id, "method": format!("_cognition.ai/revert/{method}"), "params": params })
    }

    /// The reply to the copy request in flight: first the steps, then the new session.
    pub fn copy_reply(&mut self, msg: &Value) -> Vec<Value> {
        let next = self.next_request();
        let Some(mut copy) = self.copying.take() else {
            return vec![];
        };
        let result = &msg["result"];
        if let Some(session) = result["forkedSessionId"].as_str() {
            let session = session.to_owned();
            self.copied = Some(Ok(Ready { session, text: copy.text, worktree: copy.worktree }));
            return vec![];
        }
        let steps = result["steps"].as_array().into_iter().flatten();
        let mut prompts = steps.filter(|step| step["kind"] == "prompt").rev();
        if let Some(step) = prompts.nth(copy.from_end).and_then(|step| step["stepId"].as_str()) {
            let call = self.copy_call(next, "forkFromStep", json!({ "stepId": step }));
            copy.request = next;
            self.copying = Some(copy);
            return vec![call];
        }
        let reason = msg["error"]["message"].as_str().unwrap_or("the agent no longer has that point");
        self.copied = Some(Err(format!("Could not duplicate the session: {reason}")));
        vec![]
    }
}

/// A checkout of the last commit for one copy. Returns the folder that matches `folder` in it.
pub(super) fn checkout(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let prefix = sessions::swarm::git(folder, &["rev-parse", "--show-prefix"])?;
    let root = workspaces::local_worktree(folder.to_owned(), name.to_owned())?;
    Ok(root.join(prefix))
}

impl App {
    pub(crate) fn poll_copies(&mut self) {
        match self.chat.copied.take() {
            Some(Ok(copy)) => {
                let title = format!("Copy of {}", self.chat.title.trim_start_matches("Copy of "));
                if copy.worktree {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (ctx, folder) = (self.ctx.clone(), self.folder.clone());
                    let name = format!("copy-{}", copy.session);
                    std::thread::spawn(move || {
                        let _ = tx.send(checkout(&folder, &name));
                        ctx.request_repaint();
                    });
                    self.notice = "Setting up a separate worktree…".into();
                    self.desktop.checkout = Some(Checkout { copy, title, folder: rx });
                } else {
                    self.open_copy(copy, title, self.folder.clone());
                }
            }
            Some(Err(error)) => self.notice = error,
            None => {}
        }
        let done = self.desktop.checkout.as_ref().and_then(|wait| wait.folder.try_recv().ok());
        if let Some(folder) = done
            && let Some(Checkout { copy, title, .. }) = self.desktop.checkout.take()
        {
            match folder {
                Ok(folder) => self.open_copy(copy, title, folder),
                Err(error) => {
                    // Without its folder nobody would find this copy again.
                    self.hub.delete_session(&copy.session);
                    self.notice = format!("Could not create the worktree: {error}");
                }
            }
        }
    }

    fn open_copy(&mut self, copy: Ready, title: String, folder: PathBuf) {
        self.hub.rename_session(&copy.session, &title);
        let separate = copy.worktree;
        self.open_saved(Selection::Remote(copy.session), folder, title);
        if !copy.text.is_empty() && self.draft.is_empty() {
            self.draft = copy.text;
        }
        self.focus_prompt = true;
        if self.notice.is_empty() {
            self.notice = if separate {
                "This copy works in its own worktree. Changes that were not committed are not in it."
            } else {
                "This is a copy. It works in the same folder as the original, and files stay as they are now."
            }
            .into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Backend;

    #[test]
    fn a_copy_ends_before_the_chosen_message_while_the_agent_works() {
        let mut chat = Chat::new(Backend::Local, Some("s".into()), String::new());
        for text in ["one", "two\n[Attached: a.png]", "three"] {
            chat.items.push(ChatItem::User(text.into()));
            chat.items.push(ChatItem::Assistant("ok".into()));
        }
        chat.waiting = true;
        let folder = Path::new(".");
        let list = chat.start_copy(2, true, true).unwrap();
        let steps = json!([{"kind": "prompt", "stepId": "p1"}, {"kind": "prompt", "stepId": "p2"},
            {"kind": "questionAnswer", "stepId": "q"}, {"kind": "prompt", "stepId": "p3"}]);
        let next = chat.handle(json!({"id": list["id"], "result": {"steps": steps}}), folder);
        let fork = next.unwrap().remove(0);
        assert_eq!(fork["method"], "_cognition.ai/revert/forkFromStep");
        assert_eq!(fork["params"], json!({"sessionId": "s", "stepId": "p2"}));
        let result = json!({"forkedSessionId": "s2"});
        chat.handle(json!({"id": fork["id"], "result": result}), folder).unwrap();
        let Some(Ok(copy)) = chat.copied.take() else { panic!() };
        assert_eq!((copy.session.as_str(), copy.text.as_str(), copy.worktree), ("s2", "two", true));
        // The original keeps its session and its turn.
        assert_eq!((chat.id.as_deref(), chat.waiting, chat.items.len()), (Some("s"), true, 6));
    }

    #[test]
    fn a_refused_copy_only_says_so() {
        let mut chat = Chat::new(Backend::Local, Some("s".into()), String::new());
        chat.items.push(ChatItem::User("one".into()));
        assert!(chat.start_copy(5, false, false).is_none());
        let list = chat.start_copy(0, false, false).unwrap();
        let error = json!({"id": list["id"], "error": {"message": "no such session"}});
        assert!(chat.handle(error, Path::new(".")).unwrap().is_empty());
        assert!(matches!(chat.copied.take(), Some(Err(text)) if text.ends_with("no such session")));
        assert_eq!(chat.items.len(), 1);
    }
}
