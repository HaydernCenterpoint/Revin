//! Pull requests from GitHub: the signed-in user's PRs plus recent PRs of local git repos.
//! The token comes from Git Credential Manager, so no extra sign-in is needed.
use crate::cloud::CloudPr;
use chrono::{DateTime, Local, NaiveDate};
use crate::ui::Context;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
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

/// Lets the user sign in to GitHub in the browser. Git keeps the token, as it does for `git push`.
fn sign_in() -> Result<(), String> {
    let mut cmd = Command::new("git");
    let out = crate::platform::background(&mut cmd)
        .args(["credential-manager", "github", "login", "--browser"])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "Install Git first, then connect GitHub.".to_owned())?;
    if out.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&out.stderr).into_owned();
    if error.contains("is not a git command") {
        return Err("Install Git Credential Manager first, then connect GitHub.".into());
    }
    let line = error.lines().map(str::trim).find(|line| !line.is_empty());
    Err(format!("GitHub was not connected. {}", line.unwrap_or("The sign-in was not finished.")))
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
    let valid = |s: &str| {
        !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    let mut parts = slug.split('/');
    let ok = matches!((parts.next(), parts.next(), parts.next()), (Some(owner), Some(repo), None) if valid(owner) && valid(repo));
    ok.then(|| slug.to_string())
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

const GRAPHQL_API: &str = "https://api.github.com/graphql";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GithubRepoCommit {
    pub name: String,
    pub full_name: String,
    pub commits: u64,
    pub language: String,
    pub private: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GithubEventItem {
    pub kind: String,
    pub repo: String,
    pub title: String,
    pub time: String,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GithubDayActivity {
    pub contributions: u64,
    pub level: u8,
    pub commits: u64,
    pub prs_opened: u64,
    pub prs_merged: u64,
    pub reviews: u64,
    pub issues: u64,
    pub repos_created: u64,
    pub commit_repos: Vec<(String, u64)>,
    pub repo_details: Vec<GithubRepoCommit>,
    pub pr_notes: Vec<String>,
    pub events: Vec<GithubEventItem>,
}

#[derive(Clone, Debug, Default)]
pub struct GithubActivity {
    pub login: String,
    pub start: String,
    pub end: String,
    pub total_contributions: u64,
    pub total_commits: u64,
    pub total_prs_opened: u64,
    pub total_prs_merged: u64,
    pub total_reviews: u64,
    pub total_issues: u64,
    pub total_repos_created: u64,
    pub days: BTreeMap<NaiveDate, GithubDayActivity>,
}

pub fn normalize_username(raw: &str) -> Result<Option<String>, String> {
    let clean = raw.trim().trim_start_matches('@').trim();
    if clean.is_empty() {
        return Ok(None);
    }
    let valid = clean.len() <= 39
        && !clean.starts_with('-')
        && !clean.ends_with('-')
        && clean.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !valid {
        return Err("Enter a valid GitHub username.".into());
    }
    Ok(Some(clean.to_owned()))
}

pub fn github_token() -> Result<String, String> {
    std::env::var("GH_TOKEN")
        .or_else(|_| std::env::var("GITHUB_TOKEN"))
        .ok()
        .or_else(credential_token)
        .ok_or_else(|| {
            "Sign in to GitHub with Git (Git Credential Manager) to see your GitHub activity."
                .into()
        })
}

fn short_repo(full: &str) -> String {
    full.rsplit('/').next().unwrap_or(full).to_owned()
}

fn parse_local_day(ts: &str) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|dt| dt.with_timezone(&Local).date_naive())
}

fn parse_local_time(ts: &str) -> String {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|dt| dt.with_timezone(&Local).format("%-I:%M %p").to_string())
        .unwrap_or_default()
}

fn push_event(entry: &mut GithubDayActivity, item: GithubEventItem) {
    if !entry
        .events
        .iter()
        .any(|e| e.kind == item.kind && e.repo == item.repo && e.title == item.title)
    {
        entry.events.push(item);
    }
}

pub fn parse_activity_response(body: &Value) -> Result<GithubActivity, String> {
    if let Some(err) = body["errors"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|e| e["message"].as_str())
    {
        return Err(err.to_owned());
    }
    let user = if !body["data"]["viewer"].is_null() {
        &body["data"]["viewer"]
    } else if !body["data"]["user"].is_null() {
        &body["data"]["user"]
    } else {
        return Err("GitHub user not found.".into());
    };
    let login = user["login"].as_str().unwrap_or_default().to_owned();
    let cc = &user["contributionsCollection"];
    let cal = &cc["contributionCalendar"];
    let mut days: BTreeMap<NaiveDate, GithubDayActivity> = BTreeMap::new();
    let mut first_date: Option<String> = None;
    let mut last_date: Option<String> = None;
    for week in cal["weeks"].as_array().into_iter().flatten() {
        for day in week["contributionDays"].as_array().into_iter().flatten() {
            let Some(date_str) = day["date"].as_str() else {
                continue;
            };
            let Ok(date) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
                continue;
            };
            if first_date.is_none() {
                first_date = Some(date_str.to_owned());
            }
            last_date = Some(date_str.to_owned());
            let level = match day["contributionLevel"].as_str().unwrap_or_default() {
                "FIRST_QUARTILE" => 1,
                "SECOND_QUARTILE" => 2,
                "THIRD_QUARTILE" => 3,
                "FOURTH_QUARTILE" => 4,
                _ => 0,
            };
            let entry = days.entry(date).or_default();
            entry.contributions = day["contributionCount"].as_u64().unwrap_or(0);
            entry.level = level;
        }
    }

    let mut repo_counts: HashMap<NaiveDate, HashMap<String, GithubRepoCommit>> = HashMap::new();
    for by_repo in cc["commitContributionsByRepository"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let full_name = by_repo["repository"]["nameWithOwner"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let repo_name = short_repo(&full_name);
        let language = by_repo["repository"]["primaryLanguage"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let private = by_repo["repository"]["isPrivate"].as_bool().unwrap_or(false);
        for node in by_repo["contributions"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let count = node["commitCount"].as_u64().unwrap_or(0);
            if count == 0 {
                continue;
            }
            let Some(date) = node["occurredAt"].as_str().and_then(parse_local_day) else {
                continue;
            };
            days.entry(date).or_default().commits += count;
            if !repo_name.is_empty() {
                let repo_entry = repo_counts
                    .entry(date)
                    .or_default()
                    .entry(repo_name.clone())
                    .or_insert_with(|| GithubRepoCommit {
                        name: repo_name.clone(),
                        full_name: full_name.clone(),
                        commits: 0,
                        language: language.clone(),
                        private,
                    });
                repo_entry.commits += count;
            }
        }
    }
    for (date, map) in repo_counts {
        let mut details: Vec<GithubRepoCommit> = map.into_values().collect();
        details.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.name.cmp(&b.name)));
        let day = days.entry(date).or_default();
        day.commit_repos = details
            .iter()
            .map(|r| (r.name.clone(), r.commits))
            .collect();
        day.repo_details = details;
    }

    let mut total_prs_merged = 0u64;
    for node in cc["pullRequestContributions"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let pr = &node["pullRequest"];
        let num = pr["number"].as_u64().unwrap_or(0);
        let title = pr["title"].as_str().unwrap_or_default();
        let repo = short_repo(pr["repository"]["nameWithOwner"].as_str().unwrap_or_default());
        let is_draft = pr["isDraft"].as_bool().unwrap_or(false);
        let additions = pr["additions"].as_u64().unwrap_or(0);
        let deletions = pr["deletions"].as_u64().unwrap_or(0);
        let changed_files = pr["changedFiles"].as_u64().unwrap_or(0);
        let pr_title = format!("#{num} {title}");
        let tag = if repo.is_empty() {
            format!("#{num} {title}")
        } else {
            format!("#{num} {repo} — {title}")
        };
        let occurred = node["occurredAt"].as_str().unwrap_or_default();
        if let Some(date) = parse_local_day(occurred) {
            let entry = days.entry(date).or_default();
            entry.prs_opened += 1;
            let note = format!("Opened {tag}");
            if !entry.pr_notes.contains(&note) {
                entry.pr_notes.push(note);
            }
            push_event(
                entry,
                GithubEventItem {
                    kind: if is_draft { "DRAFT" } else { "OPENED" }.to_owned(),
                    repo: repo.clone(),
                    title: pr_title.clone(),
                    time: parse_local_time(
                        pr["createdAt"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(occurred),
                    ),
                    additions,
                    deletions,
                    changed_files,
                },
            );
        }
        if pr["merged"].as_bool() == Some(true)
            && let Some(merged_at) = pr["mergedAt"].as_str()
            && let Some(date) = parse_local_day(merged_at)
        {
            let entry = days.entry(date).or_default();
            entry.prs_merged += 1;
            total_prs_merged += 1;
            let note = format!("Merged {tag}");
            if !entry.pr_notes.contains(&note) {
                entry.pr_notes.push(note);
            }
            push_event(
                entry,
                GithubEventItem {
                    kind: "MERGED".to_owned(),
                    repo,
                    title: pr_title,
                    time: parse_local_time(merged_at),
                    additions,
                    deletions,
                    changed_files,
                },
            );
        }
    }

    for node in cc["pullRequestReviewContributions"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let occurred = node["occurredAt"].as_str().unwrap_or_default();
        let Some(date) = parse_local_day(occurred) else {
            continue;
        };
        let pr = &node["pullRequest"];
        let num = pr["number"].as_u64().unwrap_or(0);
        let title = pr["title"].as_str().unwrap_or_default();
        let repo = short_repo(pr["repository"]["nameWithOwner"].as_str().unwrap_or_default());
        let state = node["pullRequestReview"]["state"]
            .as_str()
            .unwrap_or("REVIEWED");
        let kind = match state {
            "APPROVED" => "APPROVED",
            "CHANGES_REQUESTED" => "CHANGES",
            _ => "REVIEW",
        };
        let entry = days.entry(date).or_default();
        entry.reviews += 1;
        push_event(
            entry,
            GithubEventItem {
                kind: kind.to_owned(),
                repo,
                title: format!("#{num} {title}"),
                time: parse_local_time(occurred),
                ..Default::default()
            },
        );
    }

    for node in cc["issueContributions"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let occurred = node["occurredAt"].as_str().unwrap_or_default();
        let Some(date) = parse_local_day(occurred) else {
            continue;
        };
        let issue = &node["issue"];
        let num = issue["number"].as_u64().unwrap_or(0);
        let title = issue["title"].as_str().unwrap_or_default();
        let repo = short_repo(issue["repository"]["nameWithOwner"].as_str().unwrap_or_default());
        let entry = days.entry(date).or_default();
        entry.issues += 1;
        push_event(
            entry,
            GithubEventItem {
                kind: "ISSUE".to_owned(),
                repo,
                title: format!("#{num} {title}"),
                time: parse_local_time(occurred),
                ..Default::default()
            },
        );
    }

    for node in cc["repositoryContributions"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let occurred = node["occurredAt"].as_str().unwrap_or_default();
        let Some(date) = parse_local_day(occurred) else {
            continue;
        };
        let r = &node["repository"];
        let full = r["nameWithOwner"].as_str().unwrap_or_default();
        let lang = r["primaryLanguage"]["name"].as_str().unwrap_or_default();
        let label = if lang.is_empty() {
            full.to_owned()
        } else {
            format!("{full} · {lang}")
        };
        let entry = days.entry(date).or_default();
        entry.repos_created += 1;
        push_event(
            entry,
            GithubEventItem {
                kind: "REPO".to_owned(),
                repo: short_repo(full),
                title: label,
                time: parse_local_time(occurred),
                ..Default::default()
            },
        );
    }

    Ok(GithubActivity {
        login,
        start: first_date.unwrap_or_default(),
        end: last_date.unwrap_or_default(),
        total_contributions: cal["totalContributions"].as_u64().unwrap_or(0),
        total_commits: cc["totalCommitContributions"].as_u64().unwrap_or(0),
        total_prs_opened: cc["totalPullRequestContributions"].as_u64().unwrap_or(0),
        total_prs_merged,
        total_reviews: cc["totalPullRequestReviewContributions"]
            .as_u64()
            .unwrap_or(0),
        total_issues: cc["totalIssueContributions"].as_u64().unwrap_or(0),
        total_repos_created: cc["totalRepositoryContributions"].as_u64().unwrap_or(0),
        days,
    })
}

fn fetch_activity(target: Option<&str>) -> Result<GithubActivity, String> {
    let token = github_token()?;
    let auth = format!("Bearer {token}");
    let to = chrono::Utc::now();
    let from = to - chrono::Duration::days(182);
    let fields = r#"
        login
        contributionsCollection(from: $from, to: $to) {
          totalCommitContributions
          totalPullRequestContributions
          totalPullRequestReviewContributions
          totalIssueContributions
          totalRepositoryContributions
          contributionCalendar {
            totalContributions
            weeks {
              contributionDays {
                date
                contributionCount
                contributionLevel
              }
            }
          }
          commitContributionsByRepository(maxRepositories: 30) {
            repository {
              nameWithOwner
              isPrivate
              primaryLanguage { name }
            }
            contributions(first: 100) {
              nodes { occurredAt commitCount }
            }
          }
          pullRequestContributions(first: 100) {
            nodes {
              occurredAt
              pullRequest {
                number
                title
                state
                isDraft
                additions
                deletions
                changedFiles
                createdAt
                merged
                mergedAt
                repository { nameWithOwner }
              }
            }
          }
          pullRequestReviewContributions(first: 100) {
            nodes {
              occurredAt
              pullRequestReview { state }
              pullRequest {
                number
                title
                repository { nameWithOwner }
              }
            }
          }
          issueContributions(first: 100) {
            nodes {
              occurredAt
              issue {
                number
                title
                state
                repository { nameWithOwner }
              }
            }
          }
          repositoryContributions(first: 50) {
            nodes {
              occurredAt
              repository {
                nameWithOwner
                isPrivate
                primaryLanguage { name }
              }
            }
          }
        }
    "#;
    let body = if let Some(login) = target {
        serde_json::json!({
            "query": format!("query($login: String!, $from: DateTime!, $to: DateTime!) {{ user(login: $login) {{ {fields} }} }}"),
            "variables": {
                "login": login,
                "from": from.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "to": to.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            }
        })
    } else {
        serde_json::json!({
            "query": format!("query($from: DateTime!, $to: DateTime!) {{ viewer {{ {fields} }} }}"),
            "variables": {
                "from": from.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "to": to.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            }
        })
    };
    let resp = crate::cloud::curl_json(
        "POST",
        GRAPHQL_API,
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", "revin"),
        ],
        Some(&body),
    )?;
    parse_activity_response(&resp)
}

/// Read access to the GitHub API with one lookup of the stored token.
pub struct Api(String);

impl Api {
    pub fn new() -> Result<Self, String> {
        Ok(Self(format!("Bearer {}", github_token()?)))
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        crate::cloud::curl_json(
            "GET",
            &format!("{API}{path}"),
            &[
                ("Authorization", &self.0),
                ("Accept", "application/vnd.github+json"),
                ("User-Agent", "revin"),
            ],
            None,
        )
    }
}

/// The signed-in GitHub login and the PRs to show.
fn fetch(repos: &[PathBuf]) -> Result<(String, Vec<CloudPr>), String> {
    let api = Api::new()?;
    let get = |path: &str| api.get(path);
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
    pub activity: Option<GithubActivity>,
    pub activity_target: String,
    pub activity_loading: bool,
    pub activity_error: String,
    activity_rx: Option<Receiver<Result<GithubActivity, String>>>,
    sign_in_rx: Option<Receiver<Result<(), String>>>,
}

impl GithubPrs {
    pub fn connecting(&self) -> bool {
        self.sign_in_rx.is_some()
    }

    /// Uses the account Git already knows, or asks the user to sign in.
    pub fn connect(&mut self, ctx: Context) {
        let (tx, rx) = mpsc::channel();
        self.sign_in_rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(github_token().map(|_| ()).or_else(|_| sign_in()));
            ctx.request_repaint();
        });
    }

    pub fn poll_sign_in(&mut self) -> Option<Result<(), String>> {
        let result = self.sign_in_rx.as_ref()?.try_recv().ok()?;
        self.sign_in_rx = None;
        Some(result)
    }

    pub fn refresh_activity(&mut self, ctx: Context, target: &str) {
        let normalized = match normalize_username(target) {
            Ok(v) => v,
            Err(err) => {
                self.activity_loading = false;
                self.activity_rx = None;
                self.activity_error = err;
                return;
            }
        };
        let next_target = normalized.clone().unwrap_or_default();
        if self.activity_target != next_target {
            self.activity = None;
        }
        self.activity_target = next_target;
        self.activity_loading = true;
        self.activity_error.clear();
        let (tx, rx) = mpsc::channel();
        self.activity_rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(fetch_activity(normalized.as_deref()));
            ctx.request_repaint();
        });
    }

    pub fn poll_activity(&mut self) {
        let Some(result) = self.activity_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.activity_loading = false;
        self.activity_rx = None;
        match result {
            Ok(activity) => {
                if self.login.is_empty() && self.activity_target.is_empty() {
                    self.login = activity.login.clone();
                }
                self.activity = Some(activity);
                self.activity_error.clear();
            }
            Err(err) => {
                self.activity_error = err;
            }
        }
    }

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
        assert_eq!(repo_slug("https://github.com/a/b\"\nurl = \"evil.example"), None);
        assert_eq!(repo_slug("https://github.com/a/b c"), None);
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
    fn parses_github_graphql_activity_and_validates_usernames() {
        assert_eq!(normalize_username("  @HaydernCenterpoint ").unwrap(), Some("HaydernCenterpoint".into()));
        assert_eq!(normalize_username("   ").unwrap(), None);
        assert!(normalize_username("bad user!").is_err());
        assert!(normalize_username("-leading").is_err());

        let payload = json!({
            "data": {
                "viewer": {
                    "login": "HaydernCenterpoint",
                    "contributionsCollection": {
                        "totalCommitContributions": 12,
                        "totalPullRequestContributions": 2,
                        "contributionCalendar": {
                            "totalContributions": 15,
                            "weeks": [{
                                "contributionDays": [
                                    {"date": "2026-12-17", "contributionCount": 3, "contributionLevel": "FIRST_QUARTILE"},
                                    {"date": "2026-12-18", "contributionCount": 12, "contributionLevel": "FOURTH_QUARTILE"}
                                ]
                            }]
                        },
                        "commitContributionsByRepository": [{
                            "repository": {
                                "nameWithOwner": "HaydernCenterpoint/Revin",
                                "isPrivate": true,
                                "primaryLanguage": {"name": "Rust"}
                            },
                            "contributions": {"nodes": [
                                {"occurredAt": "2026-12-18T12:00:00Z", "commitCount": 10}
                            ]}
                        }],
                        "pullRequestContributions": {"nodes": [{
                            "occurredAt": "2026-12-18T12:30:00Z",
                            "pullRequest": {
                                "number": 14,
                                "title": "Desktop views",
                                "state": "MERGED",
                                "isDraft": false,
                                "additions": 240,
                                "deletions": 80,
                                "changedFiles": 5,
                                "createdAt": "2026-12-18T12:30:00Z",
                                "merged": true,
                                "mergedAt": "2026-12-18T13:00:00Z",
                                "repository": {"nameWithOwner": "HaydernCenterpoint/Revin"}
                            }
                        }]},
                        "totalPullRequestReviewContributions": 1,
                        "totalIssueContributions": 1,
                        "totalRepositoryContributions": 1,
                        "pullRequestReviewContributions": {"nodes": [{
                            "occurredAt": "2026-12-18T13:15:00Z",
                            "pullRequestReview": {"state": "APPROVED"},
                            "pullRequest": {
                                "number": 14,
                                "title": "Desktop views",
                                "repository": {"nameWithOwner": "HaydernCenterpoint/Revin"}
                            }
                        }]},
                        "issueContributions": {"nodes": [{
                            "occurredAt": "2026-12-18T14:00:00Z",
                            "issue": {
                                "number": 3,
                                "title": "Polish hover popup",
                                "state": "OPEN",
                                "repository": {"nameWithOwner": "HaydernCenterpoint/Revin"}
                            }
                        }]},
                        "repositoryContributions": {"nodes": [{
                            "occurredAt": "2026-12-18T14:30:00Z",
                            "repository": {
                                "nameWithOwner": "HaydernCenterpoint/demo-rs",
                                "isPrivate": false,
                                "primaryLanguage": {"name": "Rust"}
                            }
                        }]}
                    }
                }
            }
        });
        let act = parse_activity_response(&payload).unwrap();
        assert_eq!(act.login, "HaydernCenterpoint");
        assert_eq!(act.total_contributions, 15);
        assert_eq!(act.total_commits, 12);
        assert_eq!(act.total_prs_opened, 2);
        assert_eq!(act.total_prs_merged, 1);
        assert_eq!(act.total_reviews, 1);
        assert_eq!(act.total_issues, 1);
        assert_eq!(act.total_repos_created, 1);
        let d18 = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        assert_eq!(act.days[&d18].contributions, 12);
        assert_eq!(act.days[&d18].level, 4);
        assert_eq!(act.days[&d18].reviews, 1);
        assert_eq!(act.days[&d18].issues, 1);
        assert_eq!(act.days[&d18].repos_created, 1);
        assert_eq!(act.days[&d18].repo_details[0].language, "Rust");
        assert!(act.days[&d18].repo_details[0].private);
        assert!(act.days[&d18].events.iter().any(|e| e.kind == "MERGED" && e.additions == 240 && e.deletions == 80 && e.changed_files == 5));
        assert!(act.days[&d18].events.iter().any(|e| e.kind == "APPROVED"));
        assert!(act.days[&d18].events.iter().any(|e| e.kind == "ISSUE"));
        assert!(act.days[&d18].events.iter().any(|e| e.kind == "REPO"));
        let commit_sum: u64 = act.days.values().map(|d| d.commits).sum();
        assert_eq!(commit_sum, 10);
        assert_eq!(act.days.values().map(|d| d.prs_opened).sum::<u64>(), 1);
        assert_eq!(act.days.values().map(|d| d.prs_merged).sum::<u64>(), 1);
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
