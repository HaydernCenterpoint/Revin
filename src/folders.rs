//! Sessions that work in several folders. One is the working directory, and the others are added to it.
use super::*;
use agent::{Backend, Chat};
use std::path::Path;

pub const MOST: usize = 8;

fn key(path: &Path) -> PathBuf {
    let text = path.to_string_lossy().replace('/', "\\");
    if cfg!(windows) { text.trim_end_matches('\\').to_lowercase().into() } else { path.components().collect() }
}

/// Why a folder cannot be added, or nothing when it can.
fn refusal(main: &Path, more: &[PathBuf], new: &Path) -> Option<String> {
    let name = model_picker::folder_name(new);
    let wanted = key(new);
    if let Some(home) = std::iter::once(main).chain(more.iter().map(PathBuf::as_path)).find(|dir| wanted.starts_with(key(dir))) {
        return Some(if key(home) == wanted {
            format!("{name} is already in this session.")
        } else {
            format!("{name} is inside {}, which is already in this session.", model_picker::folder_name(home))
        });
    }
    (more.len() >= MOST).then(|| format!("A session can work in {} folders at most.", MOST + 1))
}

/// "Shop +2" for a session with two more folders.
pub fn label(main: &Path, more: usize) -> String {
    let name = model_picker::folder_name(main);
    if more == 0 { name } else { format!("{name} +{more}") }
}

pub(super) fn local(chat: &Chat) -> bool {
    matches!(chat.backend, Backend::Local | Backend::Aicore | Backend::Acp { .. })
}

impl App {
    /// The folders that new sessions here get besides the working directory.
    pub(super) fn linked_folders(&self) -> Vec<PathBuf> {
        let linked = self.prefs.linked_folders.get(&self.folder).cloned().unwrap_or_default();
        linked.into_iter().filter(|dir| dir.is_dir()).collect()
    }

    /// The ones to show: those of the open session, or of the next one.
    pub(super) fn more_folders(&self) -> Vec<PathBuf> {
        if self.chatting && local(&self.chat) { self.chat.folders.clone() } else { self.linked_folders() }
    }

    pub(super) fn session_folders(&self, id: Option<&str>) -> Vec<PathBuf> {
        match id {
            Some(id) => {
                let saved = self.prefs.session_folders.get(id).cloned().unwrap_or_default();
                saved.into_iter().filter(|dir| dir.is_dir()).collect()
            }
            None => self.linked_folders(),
        }
    }

    pub(super) fn add_folders(&mut self, new: Vec<PathBuf>) {
        if self.folder == platform::no_project() && !self.chatting {
            let mut new = new.into_iter();
            if let Some(first) = new.next() {
                self.set_folder(first);
                self.add_folders(new.collect());
            }
            return;
        }
        let mut more = self.more_folders();
        let before = more.len();
        for dir in new {
            match refusal(&self.folder, &more, &dir) {
                Some(why) => self.notice = why,
                None => more.push(dir),
            }
        }
        if more.len() > before {
            self.set_more_folders(more);
        }
    }

    pub(super) fn drop_folder(&mut self, dir: &Path) {
        let mut more = self.more_folders();
        more.retain(|old| old != dir);
        self.set_more_folders(more);
    }

    pub(super) fn pick_more_folders(&mut self) {
        let start = self.folder.parent().unwrap_or(&self.folder).to_owned();
        if let Some(new) = rfd::FileDialog::new().set_directory(start).pick_folders() {
            self.add_folders(new);
        }
    }

    fn set_more_folders(&mut self, more: Vec<PathBuf>) {
        let here = self.chatting && local(&self.chat);
        if here && (self.chat.waiting || !self.chat.permissions.is_empty() || !self.chat.connected) {
            self.notice = "Change the folders when the agent has finished its turn.".into();
            return;
        }
        if more.is_empty() {
            self.prefs.linked_folders.remove(&self.folder);
        } else {
            self.prefs.linked_folders.insert(self.folder.clone(), more.clone());
        }
        if here {
            // An agent learns its folders when it opens a session, so this one is opened again.
            if let Some(id) = self.chat.id.clone().filter(|_| !self.chat.untouched()) {
                if more.is_empty() {
                    self.prefs.session_folders.remove(&id);
                } else {
                    self.prefs.session_folders.insert(id, more);
                }
            }
            self.transport = None;
            let mut chat = std::mem::take(&mut self.chat);
            let folder = self.folder.clone();
            self.transport = self.wake(&mut chat, &folder);
            self.chat = chat;
        }
        self.save_prefs();
    }

    /// A new session gets its ID from the agent. Its folders are kept under it from then on.
    pub(super) fn keep_session_folders(&mut self) {
        let chats = std::iter::once(&self.chat).chain(self.background.iter().map(|tab| &tab.chat));
        let new: Vec<(String, Vec<PathBuf>)> = chats
            .filter(|chat| !chat.folders.is_empty() && !chat.untouched())
            .filter_map(|chat| Some((chat.id.clone()?, chat.folders.clone())))
            .filter(|(id, _)| !self.prefs.session_folders.contains_key(id))
            .collect();
        if !new.is_empty() {
            self.prefs.session_folders.extend(new);
            self.save_prefs();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_added_once_and_never_inside_another() {
        let root = if cfg!(windows) { "C:\\Work" } else { "/work" };
        let at = |name: &str| PathBuf::from(root).join(name);
        let more = [at("api")];
        assert_eq!(refusal(&at("shop"), &more, &at("shop-old")), None);
        assert!(refusal(&at("shop"), &more, &at("shop")).unwrap().contains("already in this session"));
        assert!(refusal(&at("shop"), &more, &at("api").join("src")).unwrap().contains("inside api"));
        let many: Vec<PathBuf> = (0..MOST).map(|i| at(&format!("p{i}"))).collect();
        assert!(refusal(&at("shop"), &many, &at("one-more")).unwrap().contains("at most"));
        assert_eq!((label(&at("shop"), 0), label(&at("shop"), 2)), ("shop".into(), "shop +2".into()));
        if cfg!(windows) {
            assert!(refusal(Path::new("C:\\Work\\Shop"), &[], Path::new("c:/work/shop/")).is_some());
        }
    }
}
