use chrono::{DateTime, Local, NaiveDate};
use eframe::egui::Context;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
};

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DayCommit {
    pub hash: String,
    pub time: String,
    pub author: String,
    pub subject: String,
}

#[derive(Clone, Debug, Default)]
pub struct RepoInfo {
    pub worktrees: Vec<(PathBuf, String)>,
    pub is_repo: bool,
    pub branch: String,
    pub remote: String,
    pub changed: Vec<ChangedFile>,
    pub commits: Vec<CommitInfo>,
    pub commits_by_day: HashMap<NaiveDate, Vec<DayCommit>>,
}

#[derive(Default)]
pub struct GitState {
    pub info: RepoInfo,
    pub folder: PathBuf,
    pub loading: bool,
    rx: Option<Receiver<RepoInfo>>,
}

pub fn run_cmd(bin: &str, args: &[&str], dir: &Path) -> Option<String> {
    let out = crate::platform::background(Command::new(bin).args(args).current_dir(dir))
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

pub fn remote_repo_name(remote: &str) -> Option<&str> {
    let trimmed = remote.trim().trim_end_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let name = without_git.rsplit(['/', ':']).next()?.trim();
    (!name.is_empty()).then_some(name)
}

pub fn parse_commits_by_day(raw: &str) -> HashMap<NaiveDate, Vec<DayCommit>> {
    let mut map: HashMap<NaiveDate, Vec<DayCommit>> = HashMap::new();
    for line in raw.lines() {
        let mut parts = line.split('\x1f');
        let Some(hash) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(iso) = parts.next().map(str::trim) else {
            continue;
        };
        let Some(author) = parts.next().map(str::trim) else {
            continue;
        };
        let Some(subject) = parts.next().map(str::trim) else {
            continue;
        };
        let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
            continue;
        };
        let local = dt.with_timezone(&Local);
        map.entry(local.date_naive()).or_default().push(DayCommit {
            hash: hash.to_owned(),
            time: local.format("%-I:%M %p").to_string(),
            author: author.to_owned(),
            subject: subject.to_owned(),
        });
    }
    map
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

// Porcelain -z keeps spaces, quotes and newlines in paths intact.
fn worktrees(raw: &str) -> Vec<(PathBuf, String)> {
    raw.split("\0\0")
        .filter_map(|record| {
            let mut fields = record.split('\0');
            let path = fields.next()?.strip_prefix("worktree ")?;
            let mut name = "Detached HEAD";
            for field in fields {
                if field == "bare" || field.starts_with("prunable") {
                    return None;
                }
                if let Some(branch) = field.strip_prefix("branch refs/heads/") {
                    name = branch;
                }
            }
            Some((PathBuf::from(path), name.to_string()))
        })
        .collect()
}

impl GitState {
    pub fn refresh(&mut self, ctx: Context, folder: &Path) {
        self.folder = folder.to_path_buf();
        self.loading = true;
        let dir = folder.to_path_buf();
        self.info.worktrees.clear();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let mut info = RepoInfo::default();
            if let Some(branch) = run_cmd("git", &["rev-parse", "--abbrev-ref", "HEAD"], &dir) {
                info.is_repo = true;
                info.branch = branch.trim().to_string();
                if let Some(raw) = run_cmd("git", &["worktree", "list", "--porcelain", "-z"], &dir)
                {
                    info.worktrees = worktrees(&raw);
                }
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
                if let Some(history) = run_cmd(
                    "git",
                    &[
                        "log",
                        "--no-merges",
                        "--since=190.days.ago",
                        "--format=%h%x1f%aI%x1f%an%x1f%s",
                    ],
                    &dir,
                ) {
                    info.commits_by_day = parse_commits_by_day(&history);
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
    fn worktree_list_keeps_unusual_paths_and_skips_missing_checkouts() {
        let raw = "worktree /my repo\0branch refs/heads/fix/ui\0\0worktree /a\nb\0detached\0\0worktree /gone\0prunable missing\0\0";
        assert_eq!(
            worktrees(raw),
            vec![
                (PathBuf::from("/my repo"), "fix/ui".into()),
                (PathBuf::from("/a\nb"), "Detached HEAD".into()),
            ]
        );
    }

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

        assert_eq!(
            remote_repo_name("https://user@github.com/org/Devin-Rust.git"),
            Some("Devin-Rust")
        );
        assert_eq!(
            remote_repo_name("git@github.com:org/repo.git"),
            Some("repo")
        );
        let grouped = parse_commits_by_day(
            "abc1234\x1f2026-12-18T12:00:00Z\x1fAlice\x1fFix hover tooltip\n",
        );
        assert_eq!(grouped.values().map(Vec::len).sum::<usize>(), 1);
    }
}
