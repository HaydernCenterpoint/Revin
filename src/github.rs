//! Pull requests from GitHub: the signed-in user's PRs plus recent PRs of local git repos.
//! The token comes from Git Credential Manager, so no extra sign-in is needed.
use crate::cloud::CloudPr;
use eframe::egui::Context;
use serde_json::Value;
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const API: &str = "https://api.github.com";
const REFRESH_EVERY: Duration = Duration::from_secs(300);

fn git(args: &[&str], dir: &Path, input: Option<&str>) -> Option<String> {
    let mut cmd = Command::new("git");
    crate::platform::background(&mut cmd);
    let mut child = cmd
        .args(args)
        .current_dir(dir)
        // Never let Git Credential Manager open a sign-in window from the background.
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.unwrap_or_default().as_bytes());
    }
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// GitHub token stored by Git Credential Manager, trying each saved GitHub account.
fn credential_token() -> Option<String> {
    let home = std::env::temp_dir();
    let accounts = git(&["credential-manager", "github", "list"], &home, None).unwrap_or_default();
    let mut requests: Vec<String> = accounts
        .lines()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| format!("protocol=https\nhost=github.com\nusername={a}\n\n"))
        .collect();
    requests.push("protocol=https\nhost=github.com\n\n".into());
    requests.iter().find_map(|request| {
        let out = git(&["credential", "fill"], &home, Some(request))?;
        out.lines()
            .find_map(|line| line.strip_prefix("password="))
            .map(str::to_owned)
            .filter(|t| !t.is_empty())
    })
}

/// "owner/repo" for a github.com remote in https or ssh form.
pub fn repo_slug(remote: &str) -> Option<String> {
    let rest = remote
        .trim()
        .split_once("github.com")
        .map(|(_, rest)| rest.trim_start_matches([':', '/']))?;
    let slug = rest.trim_end_matches('/').trim_end_matches(".git");
    (slug.split('/').count() == 2).then(|| slug.to_string())
}

/// Maps a PR from the search API or the pulls API to the card's row data.
pub fn parse_pr(p: &Value) -> Option<CloudPr> {
    let url = p["html_url"].as_str()?.to_string();
    let merged_at = p["merged_at"].as_str().or_else(|| p["pull_request"]["merged_at"].as_str());
    let merged = merged_at.is_some();
    let state = match (merged, p["state"].as_str(), p["draft"].as_bool()) {
        (true, _, _) => "MERGED",
        (false, Some("open"), Some(true)) => "DRAFT",
        (false, Some("open"), _) => "OPEN",
        _ => "CLOSED",
    };
    let repo = p["base"]["repo"]["full_name"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| p["repository_url"].as_str().and_then(|u| u.split("/repos/").nth(1)).map(str::to_owned))
        .unwrap_or_default();
    Some(CloudPr {
        number: p["number"].as_u64().unwrap_or(0),
        title: p["title"].as_str().unwrap_or_default().to_string(),
        state: state.to_string(),
        repo,
        author: p["user"]["login"].as_str().unwrap_or_default().to_string(),
        updated_at: p["updated_at"].as_str().unwrap_or_default().to_string(),
        created_at: p["created_at"].as_str().unwrap_or_default().to_string(),
        merged_at: merged_at.unwrap_or_default().to_string(),
        url,
    })
}

/// The signed-in GitHub login and the PRs to show.
fn fetch(repos: &[PathBuf]) -> Result<(String, Vec<CloudPr>), String> {
    let token = std::env::var("GH_TOKEN")
        .or_else(|_| std::env::var("GITHUB_TOKEN"))
        .ok()
        .or_else(credential_token)
        .ok_or("Sign in to GitHub with Git (Git Credential Manager) to see your pull requests.")?;
    let auth = format!("Bearer {token}");
    let get = |path: &str| {
        crate::cloud::curl_json(
            "GET",
            &format!("{API}{path}"),
            &[
                ("Authorization", &auth),
                ("Accept", "application/vnd.github+json"),
                ("User-Agent", "devin-rust"),
            ],
            None,
        )
    };
    let login = get("/user")?["login"].as_str().unwrap_or_default().to_string();

    let mut prs = Vec::new();
    if !login.is_empty() {
        // Every PR you touched in the 26 weeks the Activity card covers (up to 300).
        let since = (chrono::Local::now().date_naive() - chrono::Days::new(26 * 7)).to_string();
        for page in 1..=3 {
            let found = get(&format!(
                "/search/issues?q=is:pr+author:{login}+updated:>={since}&sort=updated&order=desc&per_page=100&page={page}"
            ))?;
            let items = found["items"].as_array().cloned().unwrap_or_default();
            prs.extend(items.iter().filter_map(parse_pr));
            if items.len() < 100 {
                break;
            }
        }
    }
    let mut seen = HashSet::new();
    let slugs = repos
        .iter()
        .filter(|dir| dir.is_dir())
        .filter_map(|dir| git(&["remote", "get-url", "origin"], dir, None))
        .filter_map(|remote| repo_slug(&remote))
        .filter(|slug| seen.insert(slug.to_lowercase()))
        .take(12);
    for slug in slugs {
        // A repo that disappeared or is private to another account just has no PRs to show.
        if let Ok(list) = get(&format!("/repos/{slug}/pulls?state=all&sort=updated&direction=desc&per_page=10")) {
            prs.extend(list.as_array().into_iter().flatten().filter_map(parse_pr));
        }
    }

    let mut urls = HashSet::new();
    prs.retain(|pr| urls.insert(pr.url.clone()));
    prs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok((login, prs))
}

#[derive(Default)]
pub struct GithubPrs {
    pub prs: Vec<CloudPr>,
    /// GitHub login the token belongs to; only this user's PRs count toward Activity and This month.
    pub login: String,
    pub error: String,
    pub loading: bool,
    last_refresh: Option<Instant>,
    rx: Option<Receiver<Result<(String, Vec<CloudPr>), String>>>,
}

impl GithubPrs {
    pub fn refresh(&mut self, ctx: Context, repos: Vec<PathBuf>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.last_refresh = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(fetch(&repos));
            ctx.request_repaint();
        });
    }

    /// True when the list has never loaded or is older than five minutes.
    pub fn stale(&self) -> bool {
        !self.loading && self.last_refresh.is_none_or(|t| t.elapsed() >= REFRESH_EVERY)
    }

    /// Report only the signed-in user's open-to-merged transitions across refreshes.
    pub fn poll(&mut self) -> bool {
        let Some(result) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return false;
        };
        self.loading = false;
        self.rx = None;
        match result {
            Ok((login, prs)) => {
                let merged = self.new_merge(&login, &prs);
                self.login = login;
                self.prs = prs;
                self.error.clear();
                merged
            }
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    fn new_merge(&self, login: &str, prs: &[CloudPr]) -> bool {
        if login.is_empty() || self.login != login {
            return false;
        }
        let open: HashSet<_> = self
            .prs
            .iter()
            .filter(|pr| matches!(pr.state.as_str(), "OPEN" | "DRAFT") && !pr.url.is_empty())
            .map(|pr| &pr.url)
            .collect();
        prs.iter().any(|pr| {
            pr.state == "MERGED" && pr.author.eq_ignore_ascii_case(login) && open.contains(&pr.url)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn celebrate_only_a_new_merge_for_the_same_user() {
        let mut github = GithubPrs::default();
        let mut pr = parse_pr(&json!({
            "html_url": "https://github.com/o/r/pull/4", "number": 4, "title": "Fix",
            "user": {"login": "Me"}, "merged_at": "2026-12-16T10:00:00Z",
            "base": {"repo": {"full_name": "o/r"}}
        }))
        .unwrap();
        let merged = [pr.clone()];
        github.login = "me".into();
        assert!(!github.new_merge("me", &merged));
        pr.state = "OPEN".into();
        github.prs.push(pr);
        assert!(!github.new_merge("other", &merged));
        assert!(github.new_merge("me", &merged));
        github.prs = merged.to_vec();
        assert!(!github.new_merge("me", &merged));
    }

    #[test]
    fn parses_remotes_and_prs() {
        assert_eq!(repo_slug("https://github.com/cognition/devin.git"), Some("cognition/devin".into()));
        assert_eq!(repo_slug("git@github.com:cognition/devin.git"), Some("cognition/devin".into()));
        assert_eq!(repo_slug("https://gitlab.com/a/b.git"), None);
        let searched = parse_pr(&json!({
            "html_url": "https://github.com/o/r/pull/7", "number": 7, "title": "Fix", "state": "closed",
            "user": {"login": "me"}, "updated_at": "2026-12-16T10:00:00Z",
            "repository_url": "https://api.github.com/repos/o/r", "pull_request": {"merged_at": "2026-12-16T10:00:00Z"}
        }))
        .unwrap();
        assert_eq!((searched.state.as_str(), searched.repo.as_str(), searched.author.as_str()), ("MERGED", "o/r", "me"));
        let listed = parse_pr(&json!({
            "html_url": "https://github.com/o/r/pull/8", "number": 8, "title": "Wip", "state": "open", "draft": true,
            "user": {"login": "you"}, "merged_at": null, "base": {"repo": {"full_name": "o/r"}}
        }))
        .unwrap();
        assert_eq!(listed.state, "DRAFT");
    }

    #[test]
    #[ignore = "requires a GitHub login in Git Credential Manager"]
    fn live_github_prs() {
        let (login, prs) = fetch(&[std::env::current_dir().unwrap()]).expect("GitHub PRs");
        let mine = prs.iter().filter(|pr| pr.author == login);
        eprintln!("PR mine {} merged {}", mine.clone().count(), mine.filter(|pr| !pr.merged_at.is_empty()).count());
        for pr in prs.iter().take(5) {
            eprintln!("PR {} {} #{} by {} · {}", pr.state, pr.repo, pr.number, pr.author, pr.updated_at);
        }
        eprintln!("PR total {}", prs.len());
    }
}
