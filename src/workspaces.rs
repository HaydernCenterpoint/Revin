//! Create a local Git worktree or launch Devin ACP on a configured SSH/WSL host.
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::process::Command;
use std::sync::mpsc;

#[derive(Clone, Copy, Default, PartialEq)]
enum Host {
    #[default]
    Local,
    Wsl,
    Ssh,
}

#[derive(Clone, Default)]
pub struct Remote {
    host: Host,
    name: String,
    pub cwd: String,
}

fn valid_host(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.@".contains(&c))
}

fn quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

impl Remote {
    pub fn display(&self) -> String {
        format!("{} · {}", self.name, self.cwd)
    }

    fn command(&self, script: &str) -> io::Result<Command> {
        if !valid_host(&self.name)
            || !self.cwd.starts_with('/')
            || self.cwd.contains(['\n', '\r', '\0'])
        {
            return Err(io::Error::other(
                "Enter a host alias and an absolute Linux path.",
            ));
        }
        let mut cmd = match self.host {
            Host::Wsl => {
                let mut cmd = Command::new("wsl.exe");
                cmd.args(["--distribution", &self.name, "--exec", "sh", "-lc", script]);
                cmd
            }
            Host::Ssh => {
                let mut cmd = Command::new("ssh");
                cmd.args([
                    "-T",
                    "-o",
                    "BatchMode=yes",
                    "-o",
                    "ConnectTimeout=12",
                    "--",
                    &self.name,
                    script,
                ]);
                cmd
            }
            Host::Local => return Err(io::Error::other("Choose a remote host.")),
        };
        platform::background(&mut cmd);
        Ok(cmd)
    }

    pub fn agent(&self) -> io::Result<Command> {
        self.command(&format!("cd {} && exec devin acp", quote(&self.cwd)))
    }
}

#[derive(Default)]
pub struct Workspaces {
    pub open: bool,
    remote: Remote,
    branch: String,
    worktree: bool,
    error: String,
    task: Option<mpsc::Receiver<Result<Destination, String>>>,
}

enum Destination {
    Local(PathBuf),
    Remote(Remote),
}

/// A new branch of this computer's repository in a folder of its own.
pub fn local_worktree(repo: PathBuf, branch: String) -> Result<PathBuf, String> {
    match create_worktree(repo, Remote::default(), branch)? {
        Destination::Local(path) => Ok(path),
        Destination::Remote(_) => Err("The worktree is on another computer.".into()),
    }
}

fn create_worktree(repo: PathBuf, remote: Remote, branch: String) -> Result<Destination, String> {
    if !valid_host(&branch) || branch.contains('@') {
        return Err("Use letters, numbers, dashes, dots or underscores for the new branch.".into());
    }
    let (mut cmd, destination) = if remote.host == Host::Local {
        let mut hash = DefaultHasher::new();
        repo.canonicalize().map_err(|e| e.to_string())?.hash(&mut hash);
        let root = platform::app_dir()
            .join("worktrees")
            .join(format!("{:016x}", hash.finish()));
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let target = root.join(&branch);
        let mut cmd = Command::new("git");
        platform::background(&mut cmd)
            .current_dir(repo)
            .args(["worktree", "add", "-b", &branch, "--"])
            .arg(&target)
            .arg("HEAD");
        (cmd, Destination::Local(target))
    } else {
        let target = format!("{}-{}", remote.cwd.trim_end_matches('/'), branch);
        let script = format!(
            "git -C {} worktree add -b {} -- {} HEAD",
            quote(&remote.cwd),
            quote(&branch),
            quote(&target)
        );
        let cmd = remote.command(&script).map_err(|e| e.to_string())?;
        (
            cmd,
            Destination::Remote(Remote {
                cwd: target,
                ..remote
            }),
        )
    };
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(destination)
}

impl App {
    pub fn workspace_dialog(&mut self, ctx: &Context) {
        let state = &mut self.desktop.workspaces;
        let mut destination = None;
        if let Some(rx) = &state.task {
            match rx.try_recv() {
                Ok(result) => {
                    state.task = None;
                    match result {
                        Ok(target) => destination = Some(target),
                        Err(e) => state.error = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.task = None;
                    state.error = "Worktree worker stopped unexpectedly.".into();
                }
                Err(_) => {}
            }
        }
        let panel = Modal::new(Id::unique("workspaces")).show(ctx, |ui| {
            motion::modal(ui, Id::unique("workspaces_anim"));
            ui.set_width((ctx.content_rect().width() - 48.).min(420.));
            ui.heading("Session workspace");
            if state.task.is_some() { ui.spinner(); return; }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.remote.host,Host::Local,"Local Git");
                if cfg!(windows) { ui.selectable_value(&mut state.remote.host,Host::Wsl,"WSL"); }
                ui.selectable_value(&mut state.remote.host,Host::Ssh,"SSH");
            });
            let local = state.remote.host == Host::Local;
            if local {
                ui.label(self.folder.display().to_string());
                ui.horizontal(|ui| {
                    ui.strong("Existing worktrees");
                    if self.git.loading {
                        ui.spinner();
                    } else if ui.small_button("Refresh").clicked() {
                        self.git.refresh(ctx.clone(), &self.folder);
                    }
                });
                ScrollArea::vertical().max_height(128.).show(ui, |ui| {
                    for (path, branch) in &self.git.info.worktrees {
                        let item = ui.selectable_label(path == &self.folder, branch)
                            .on_hover_text(path.display().to_string());
                        if item.clicked() && path != &self.folder {
                            if path.is_dir() {
                                destination = Some(Destination::Local(path.clone()));
                            } else {
                                state.error = "Worktree unavailable. Refresh the list.".into();
                            }
                        }
                    }
                });
                ui.separator();
            } else {
                ui.label("Use a Linux host with Devin CLI installed and signed in. Editor and terminal use the local folder.");
                let name = if state.remote.host == Host::Wsl { "Distribution" } else { "SSH config alias or user@host" };
                ui.add(TextEdit::singleline(&mut state.remote.name).hint_text(name));
                ui.add(TextEdit::singleline(&mut state.remote.cwd).hint_text("/path/to/project"));
                ui.checkbox(&mut state.worktree,"Create a Git worktree");
            }
            let create = local || state.worktree;
            if create {
                ui.label("New branch from HEAD");
                ui.text_edit_singleline(&mut state.branch);
                if local {
                    ui.small(format!("Stored under {}", platform::app_dir().join("worktrees").display()));
                } else {
                    ui.small("Created beside the remote project directory.");
                }
            }
            if !state.error.is_empty() { ui.colored_label(theme::amber(),&state.error); }
            ui.horizontal(|ui| {
                if ui.button(if create { "Create and open" } else { "Connect" }).clicked() {
                    state.error.clear();
                    if create {
                        let repo = self.folder.clone();
                        let remote = state.remote.clone();
                        let branch = state.branch.clone();
                        let (tx,rx) = mpsc::channel();
                        state.task = Some(rx);
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(create_worktree(repo,remote,branch));
                            ctx.request_repaint();
                        });
                    } else { destination = Some(Destination::Remote(state.remote.clone())); }
                }
                if ui.button("Cancel").clicked() { state.open = false; }
            });
        });
        if panel.should_close() && state.task.is_none() {
            state.open = false;
        }
        if let Some(destination) = destination {
            state.open = false;
            state.branch.clear();
            match destination {
                Destination::Local(path) => {
                    if self.chatting {
                        self.park_chat();
                    }
                    self.cloud_mode = false;
                    self.set_folder(path);
                    self.goto_view(View::Sessions);
                }
                Destination::Remote(remote) => {
                    state.remote = remote.clone();
                    state.worktree = false;
                    if let Err(e) = self.remote_session(remote) {
                        self.desktop.workspaces.error = e;
                        self.desktop.workspaces.open = true;
                    }
                }
            }
        }
    }
}

#[test]
fn validates_remote_and_preserves_quoted_paths() {
    assert!(!valid_host("-options"));
    assert!(!valid_host("alias with spaces"));
    assert!(valid_host("user@host-01"));
    assert_eq!(
        quote("/home/me/it's a project"),
        "'/home/me/it'\\''s a project'"
    );
}
