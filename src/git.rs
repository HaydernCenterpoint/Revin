use eframe::egui::Context;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Debug, Default)]
pub struct ChangedFile {
    pub status: String,
    pub path: String,
}

#[derive(Clone, Debug, Default)]
pub struct CommitInfo {
    pub hash: String,
    pub when: String,
    pub subject: String,
}

#[derive(Clone, Debug, Default)]
pub struct RepoInfo {
    pub is_repo: bool,
    pub branch: String,
    pub remote: String,
    pub changed: Vec<ChangedFile>,
    pub commits: Vec<CommitInfo>,
}

#[derive(Default)]
pub struct GitState {
    pub info: RepoInfo,
    pub folder: PathBuf,
    pub loading: bool,
    rx: Option<Receiver<RepoInfo>>,
}

fn run_cmd(bin: &str, args: &[&str], dir: &Path) -> Option<String> {
    let out = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn parse_status(raw: &str) -> Vec<ChangedFile> {
    raw.lines()
        .filter_map(|line| {
            if line.len() < 4 {
                return None;
            }
            let status = line[..2].trim().to_string();
            let rest = line[3..].trim();
            let path = rest
                .rsplit_once(" -> ")
                .map(|(_, new)| new)
                .unwrap_or(rest)
                .trim_matches('"')
                .to_string();
            Some(ChangedFile { status, path })
        })
        .collect()
}

pub fn parse_log(raw: &str) -> Vec<CommitInfo> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.split('\x1f');
            let hash = parts.next()?.trim().to_string();
            let when = parts.next()?.trim().to_string();
            let subject = parts.next()?.trim().to_string();
            if hash.is_empty() {
                return None;
            }
            Some(CommitInfo {
                hash,
                when,
                subject,
            })
        })
        .collect()
}

pub fn diff_file(folder: &Path, rel: &str) -> String {
    if let Some(d) = run_cmd("git", &["diff", "--", rel], folder)
        && !d.trim().is_empty()
    {
        return d;
    }
    if let Some(d) = run_cmd("git", &["diff", "--cached", "--", rel], folder)
        && !d.trim().is_empty()
    {
        return d;
    }
    let full = folder.join(rel);
    match fs::read_to_string(&full) {
        Ok(body) => {
            let mut out = format!("--- /dev/null\n+++ b/{rel}\n");
            for line in body.lines().take(400) {
                out.push('+');
                out.push_str(line);
                out.push('\n');
            }
            out
        }
        Err(e) => format!("No diff available ({e})"),
    }
}

impl GitState {
    pub fn refresh(&mut self, ctx: Context, folder: &Path) {
        self.folder = folder.to_path_buf();
        self.loading = true;
        let dir = folder.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let mut info = RepoInfo::default();
            if let Some(branch) = run_cmd("git", &["rev-parse", "--abbrev-ref", "HEAD"], &dir) {
                info.is_repo = true;
                info.branch = branch.trim().to_string();
                if let Some(remote) = run_cmd("git", &["remote", "get-url", "origin"], &dir) {
                    info.remote = remote.trim().to_string();
                }
                if let Some(st) = run_cmd("git", &["status", "--porcelain"], &dir) {
                    info.changed = parse_status(&st);
                }
                if let Some(log) =
                    run_cmd("git", &["log", "-n", "10", "--format=%h%x1f%ar%x1f%s"], &dir)
                {
                    info.commits = parse_log(&log);
                }
            }
            let _ = tx.send(info);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx
            && let Ok(info) = rx.try_recv()
        {
            self.info = info;
            self.loading = false;
            self.rx = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_and_log() {
        let st = parse_status(" M src/main.rs\n?? src/git.rs\nR  old.rs -> new.rs\n");
        assert_eq!(st.len(), 3);
        assert_eq!(st[0].status, "M");
        assert_eq!(st[0].path, "src/main.rs");
        assert_eq!(st[1].status, "??");
        assert_eq!(st[2].path, "new.rs");

        let log = parse_log("a1b2c3d\x1f2 hours ago\x1fAdd git panel\n");
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].hash, "a1b2c3d");
        assert_eq!(log[0].subject, "Add git panel");
    }
}
