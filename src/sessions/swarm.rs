//! `/swarm <goal>`: SWE-2.1 splits a goal into tasks, free SWE models work on them side by side,
//! each in its own Git worktree, and SWE-2.1 reviews the merged result. Short tasks always go to
//! SWE-2 Flash and everything else to SWE-2.1. The user's own files change only on Apply.
use super::*;
use agent::ModelEntry;
use serde_json::Value;
use snapicon::Icon;
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

const PARALLEL: usize = 4;
const MAX_TASKS: usize = 8;
/// Heights in the card.
const HEAD: f32 = 66.;
const ROW: f32 = 34.;
const FOOT: f32 = 48.;
/// Folder names show in the session list.
const LEAD: &str = "swarm-lead";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Engine {
    Flash,
    Full,
}

impl Engine {
    fn label(self) -> &'static str {
        match self {
            Self::Flash => "SWE-2 Flash",
            Self::Full => "SWE-2.1",
        }
    }

    fn family(self) -> &'static str {
        match self {
            Self::Flash => "swe-2-flash",
            Self::Full => "swe-2-1",
        }
    }

    /// The free variant to run. Priority and Ultrafast variants cost money and never match.
    fn model(self, hard: bool, models: &[ModelEntry]) -> Option<String> {
        let efforts: &[&str] = match (self, hard) {
            (Self::Flash, _) => &["-medium", "-high", "-max"],
            (Self::Full, true) => &["-high", "-xhigh", "", "-medium"],
            (Self::Full, false) => &["-medium", "", "-high", "-low"],
        };
        efforts.iter().find_map(|effort| {
            let id = format!("{}{effort}", self.family());
            models.iter().any(|m| m.id == id && m.is_free).then_some(id)
        })
    }

    /// Whether a session really runs this engine for free.
    fn runs(self, model: &str) -> bool {
        let model = model.to_lowercase().replace('.', "-");
        model.starts_with(self.family()) && !paid(&model)
    }
}

pub(super) fn paid(name: &str) -> bool {
    ["lightning", "priority", "ultrafast", "fast-mode"].iter().any(|word| name.contains(word))
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    /// Waits for a free place, or for tasks it depends on.
    Waiting,
    /// Git is creating the worktree.
    Preparing,
    /// The session starts. The prompt is sent once the model is confirmed.
    Starting,
    Working,
    /// Git is saving and merging the work.
    Saving,
    Done,
    /// Finished, but the lead has to merge it.
    Conflict,
    Failed(String),
}

impl State {
    fn ended(&self) -> bool {
        matches!(self, Self::Done | Self::Conflict | Self::Failed(_))
    }

    fn running(&self) -> bool {
        matches!(self, Self::Preparing | Self::Starting | Self::Working | Self::Saving)
    }
}

#[derive(Clone, Debug)]
struct Task {
    title: String,
    prompt: String,
    files: Vec<String>,
    after: Vec<usize>,
    engine: Engine,
    hard: bool,
    enabled: bool,
    state: State,
    tab: u64,
    session: Option<String>,
    summary: String,
    /// Why SWE-2 Flash handed the task over.
    escalated: Option<String>,
    since: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    Preparing,
    Planning,
    /// The user looks at the plan.
    Ready,
    Running,
    Reviewing,
    Saving,
    Finished,
    Applied,
    Failed(String),
}

enum Job {
    Prepared(Result<(PathBuf, String, usize), String>),
    Worktree(usize, Result<(), String>),
    Saved(usize, Result<bool, String>),
    Reviewed(Result<String, String>),
    Applied(Result<(), String>),
    Cleaned,
}

pub struct Swarm {
    id: String,
    goal: String,
    repo: PathBuf,
    root: PathBuf,
    base: String,
    lead: u64,
    lead_ready: bool,
    asked_again: bool,
    /// How often each tab was asked to go on after a passing failure.
    nudges: std::collections::HashMap<u64, u8>,
    /// What the lead was doing when it failed.
    interrupted: Option<Stage>,
    stage: Stage,
    tasks: Vec<Task>,
    /// Files with changes that are not committed, which the swarm does not see.
    dirty: usize,
    result: String,
    mode: String,
    tx: Sender<Job>,
    rx: Receiver<Job>,
    /// One Git change at a time in this repository.
    lock: Arc<Mutex<()>>,
}

impl Swarm {
    fn lead_dir(&self) -> PathBuf {
        self.root.join(LEAD)
    }

    fn dir(&self, task: usize) -> PathBuf {
        self.root.join(format!("swarm-task-{}", task + 1))
    }

    fn branch(&self, name: &str) -> String {
        format!("swarm/{}/{name}", self.id)
    }

    fn job(&self, ctx: &Context, work: impl FnOnce() -> Job + Send + 'static) {
        let (tx, ctx, lock) = (self.tx.clone(), ctx.clone(), self.lock.clone());
        std::thread::spawn(move || {
            let guard = lock.lock();
            let done = work();
            drop(guard);
            let _ = tx.send(done);
            ctx.request_repaint();
        });
    }

    pub(super) fn owns(&self, tab: u64) -> bool {
        tab != 0 && (self.lead == tab || self.tasks.iter().any(|task| task.tab == tab))
    }

    fn over(&self) -> bool {
        matches!(self.stage, Stage::Finished | Stage::Applied | Stage::Failed(_))
    }
}

pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    let out = platform::background(&mut cmd)
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Git could not run: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned());
    }
    let text = if out.stderr.is_empty() { out.stdout } else { out.stderr };
    let text = String::from_utf8_lossy(&text);
    Err(text.trim().lines().next_back().unwrap_or("Git failed").to_owned())
}

/// Who the temporary commits are from when Git does not know the user.
fn identity(dir: &Path) -> &'static [&'static str] {
    if git(dir, &["config", "user.email"]).is_ok_and(|email| !email.is_empty()) {
        &[]
    } else {
        &["-c", "user.name=Revin", "-c", "user.email=revin@localhost"]
    }
}

/// Commits everything in a swarm worktree. These commits stay on temporary branches, so they skip
/// hooks; the user's own commit after Apply runs them.
fn save(dir: &Path, message: &str) -> Result<(), String> {
    git(dir, &["add", "-A"])?;
    if git(dir, &["status", "--porcelain"])?.is_empty() {
        return Ok(());
    }
    let commit = [identity(dir), &["commit", "--no-verify", "-q", "-m", message]].concat();
    git(dir, &commit).map(|_| ())
}

fn prepare(folder: &Path, root: &Path, branch: &str) -> Result<(PathBuf, String, usize), String> {
    let top = git(folder, &["rev-parse", "--show-toplevel"])
        .map_err(|_| "/swarm needs a Git repository. Open one and try again.".to_owned())?;
    let repo = PathBuf::from(top);
    let base = git(&repo, &["rev-parse", "--verify", "HEAD"])
        .map_err(|_| "/swarm needs at least one commit in this repository.".to_owned())?;
    let dirty = git(&repo, &["status", "--porcelain"])?.lines().count();
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let lead = root.join(LEAD);
    let lead = lead.to_string_lossy();
    git(&repo, &["worktree", "add", "-q", "-b", branch, &lead, &base])?;
    Ok((repo, base, dirty))
}

/// Tool servers set up for other programs can take 700 MB in every session. Workers go without.
const LIGHT: &str = r#"{"read_config_from":{"claude":false,"cursor":false,"windsurf":false}}"#;

fn light_config(dir: &Path) -> PathBuf {
    dir.join(".devin").join("config.local.json")
}

pub(super) fn make_light(dir: &Path) {
    let file = light_config(dir);
    if !file.exists() && fs::create_dir_all(dir.join(".devin")).is_ok() {
        let _ = fs::write(file, LIGHT);
    }
}

/// The setting is only for the worker and must not end up in the user's project.
pub(super) fn drop_light(dir: &Path) {
    let file = light_config(dir);
    if fs::read_to_string(&file).is_ok_and(|text| text == LIGHT) {
        let _ = fs::remove_file(file);
        // Only goes when it is empty.
        let _ = fs::remove_dir(dir.join(".devin"));
    }
}

/// Saves a task and merges it into the lead's branch. `false` means the merge has conflicts.
fn finish(dir: &Path, lead: &Path, branch: &str, title: &str) -> Result<bool, String> {
    drop_light(dir);
    save(dir, &format!("swarm: {title}"))?;
    let message = format!("swarm: merge {title}");
    let args = ["merge", "--no-ff", "--no-verify", "-q", "-m", &message, branch];
    let Err(error) = git(lead, &[identity(lead), &args].concat()) else {
        return Ok(true);
    };
    if git(lead, &["diff", "--name-only", "--diff-filter=U"])?.is_empty() {
        return Err(error);
    }
    git(lead, &["merge", "--abort"])?;
    Ok(false)
}

/// Puts the result in the user's folder as staged changes, without a commit.
fn apply(repo: &Path, lead: &Path, branch: &str) -> Result<(), String> {
    save(lead, "swarm: result")?;
    let changed = git(repo, &["status", "--porcelain", "--untracked-files=no"])?;
    if !changed.is_empty() {
        return Err("Commit or stash your own changes first, so they cannot be mixed up.".into());
    }
    if let Err(error) = git(repo, &["merge", "--squash", branch]) {
        // The tree was clean, so this only takes back the merge.
        let _ = git(repo, &["reset", "--merge"]);
        return Err(format!("Your branch moved on and no longer fits: {error}"));
    }
    Ok(())
}

fn clean_up(repo: &Path, root: &Path, id: &str) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let _ = git(repo, &["worktree", "remove", "--force", &path.to_string_lossy()]);
    }
    let _ = git(repo, &["worktree", "prune"]);
    let pattern = format!("refs/heads/swarm/{id}/*");
    let names = git(repo, &["for-each-ref", "--format=%(refname:short)", &pattern]);
    for branch in names.unwrap_or_default().lines() {
        let _ = git(repo, &["branch", "-D", branch]);
    }
    // A closing agent can hold its folder for a moment.
    for _ in 0..10 {
        if fs::remove_dir_all(root).is_ok() || !root.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// Short work goes to SWE-2 Flash, all other work to SWE-2.1.
fn route(size: &str, files: usize) -> Engine {
    if size.eq_ignore_ascii_case("short") && files <= 3 {
        Engine::Flash
    } else {
        Engine::Full
    }
}

fn parse_plan(reply: &str) -> Option<Vec<Task>> {
    let plan = reply.match_indices('{').find_map(|(at, _)| {
        let mut values = serde_json::Deserializer::from_str(&reply[at..]).into_iter::<Value>();
        let value = values.next()?.ok()?;
        value["tasks"].is_array().then_some(value)
    })?;
    let mut ids: Vec<String> = Vec::new();
    let mut tasks = Vec::new();
    for item in plan["tasks"].as_array()?.iter().take(MAX_TASKS) {
        let words = |key: &str| -> Vec<String> {
            let all = item[key].as_array().into_iter().flatten();
            all.map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect()
        };
        let prompt = item["prompt"].as_str().unwrap_or_default().trim();
        let title = item["title"].as_str().unwrap_or(prompt).trim();
        if prompt.is_empty() || title.is_empty() {
            continue;
        }
        let files: Vec<String> = words("files").iter().map(|f| f.replace('\\', "/")).collect();
        // Only earlier tasks count, so the order can never go in circles.
        let after = words("after");
        let after = after.iter().filter_map(|id| ids.iter().position(|known| known == id)).collect();
        let id = &item["id"];
        ids.push(id.as_str().map_or_else(|| id.to_string(), str::to_owned));
        tasks.push(Task {
            title: short(title, 70),
            prompt: prompt.to_owned(),
            engine: route(item["size"].as_str().unwrap_or_default(), files.len()),
            hard: item["hard"] == true,
            files,
            after,
            enabled: true,
            state: State::Waiting,
            tab: 0,
            session: None,
            summary: String::new(),
            escalated: None,
            since: None,
        });
    }
    (!tasks.is_empty()).then_some(tasks)
}

pub(super) fn overlap(a: &[String], b: &[String]) -> bool {
    let inside = |file: &str, dir: &str| {
        let dir = dir.trim_end_matches('/');
        file == dir || file.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'))
    };
    a.iter().any(|x| b.iter().any(|y| inside(x, y) || inside(y, x)))
}

/// The tasks to start now: their needs are met, a place is free, and no running task changes the
/// same files.
fn startable(tasks: &[Task]) -> Vec<usize> {
    let mut busy: Vec<usize> = (0..tasks.len()).filter(|i| tasks[*i].state.running()).collect();
    let mut out = Vec::new();
    // Short tasks go first, so they do not wait behind long ones.
    let mut order: Vec<usize> = (0..tasks.len()).collect();
    order.sort_by_key(|i| tasks[*i].engine != Engine::Flash);
    for i in order {
        let task = &tasks[i];
        let met = task.after.iter().all(|a| !tasks[*a].enabled || tasks[*a].state.ended());
        let free = !busy.iter().any(|b| overlap(&task.files, &tasks[*b].files));
        if task.enabled && task.state == State::Waiting && met && free && busy.len() < PARALLEL {
            busy.push(i);
            out.push(i);
        }
    }
    out.sort();
    out
}

fn escalation(reply: &str) -> Option<String> {
    let line = reply.lines().find_map(|line| {
        line.trim().trim_start_matches(['*', '#', ' ']).strip_prefix("ESCALATE")
    })?;
    Some(line.trim_matches([':', '*', ' ', '-']).to_owned())
}

const PLAN_HEAD: &str = "You lead a small team of coding agents.";
const TASK_HEAD: &str = "You are one of several agents working on a larger goal.";
const REVIEW_HEAD: &str = "The team has finished. Their work is merged into this folder.";

/// The instructions the swarm sends, as the part a person wants to read.
pub(crate) fn readable_prompt(body: &str) -> Option<String> {
    let between = |from: &str, to: &str| {
        let (_, rest) = body.split_once(from)?;
        Some(rest.split_once(to).map_or(rest, |(text, _)| text).trim().to_owned())
    };
    if body.starts_with(PLAN_HEAD) {
        between("Goal:\n", "\n\nRules:\n")
    } else if body.starts_with(TASK_HEAD) {
        between("Your task: ", "\n\n")
    } else if body.starts_with(REVIEW_HEAD) {
        Some("Review the team's work and finish it".into())
    } else {
        None
    }
}

/// The plan is JSON for the scheduler. People see a list instead, also while it is being written.
pub(crate) fn readable_plan(body: &str) -> Option<String> {
    let at = body.find("\"tasks\"")?;
    let start = body[..at].rfind('{')?;
    if !body[start + 1..at].trim().is_empty() {
        return None;
    }
    let intro = body[..start].trim_end().trim_end_matches("```json").trim_end_matches("```").trim();
    let mut out = String::new();
    if !intro.is_empty() {
        out.push_str(&format!("{intro}\n\n"));
    }
    let Some(tasks) = parse_plan(&body[start..]) else {
        out.push_str("Writing the plan…");
        return Some(out);
    };
    let count = tasks.len();
    out.push_str(&format!("**Plan: {count} {}**\n\n", if count == 1 { "task" } else { "tasks" }));
    for (i, task) in tasks.iter().enumerate() {
        out.push_str(&format!("{}. **{}** ({})", i + 1, task.title, task.engine.label()));
        if !task.files.is_empty() {
            let files: Vec<String> = task.files.iter().map(|file| format!("`{file}`")).collect();
            out.push_str(&format!(": {}", files.join(", ")));
        }
        if !task.after.is_empty() {
            let after: Vec<String> = task.after.iter().map(|a| (a + 1).to_string()).collect();
            out.push_str(&format!(", after {}", after.join(" and ")));
        }
        out.push('\n');
    }
    Some(out)
}

fn plan_prompt(goal: &str) -> String {
    format!(
        "{PLAN_HEAD} Look at this repository and split the goal below into tasks that \
         can be done side by side. Only read for now: change nothing.          Plan quickly: file lists, a few searches and the main files are enough, at most ten tool calls. The workers read the code they need.\n\nGoal:\n{goal}\n\nRules:\n\
         - 1 to {MAX_TASKS} tasks. Use one task when the goal is small. Never invent extra work.\n\
         - Each task is worked on alone, in its own copy of the repository, by an agent that sees only its prompt. Write \
         prompts that stand on their own: what to change, where, and how to check it.\n\
         - Give parallel tasks different files. When a task needs another one's result, list that task's id in \"after\".\n\
         - \"size\" is \"short\" for a small, clear change in one to three files that needs no investigation (a rename, a \
         text, a small fix, one simple test, docs). Everything else is \"long\". When unsure, use \"long\".\n\
         - \"hard\" is true for tricky logic, concurrency, security, or wide refactoring.\n\n\
         End your reply with only this JSON:\n\
         {{\"tasks\":[{{\"id\":\"a\",\"title\":\"…\",\"prompt\":\"…\",\"files\":[\"src/x\"],\"size\":\"short\",\"hard\":false,\"after\":[]}}]}}"
    )
}

fn task_prompt(goal: &str, tasks: &[Task], index: usize) -> String {
    let task = &tasks[index];
    let others: Vec<String> = tasks
        .iter()
        .enumerate()
        .filter(|(i, other)| *i != index && other.enabled)
        .map(|(_, other)| format!("- {}", other.title))
        .collect();
    let mut text = format!(
        "{TASK_HEAD} Do only your own task.\n\nYour task: {}\n\n{}\n",
        task.title, task.prompt
    );
    if !task.files.is_empty() {
        text.push_str(&format!("\nExpected files: {}\n", task.files.join(", ")));
    }
    text.push_str(&format!("\nThe larger goal, for context:\n{goal}\n"));
    if !others.is_empty() {
        text.push_str(&format!("\nOther agents do these. Leave them alone:\n{}\n", others.join("\n")));
    }
    if let Some(reason) = &task.escalated {
        text.push_str(&format!(
            "\nA smaller model started this in the same folder and stopped: {reason}\nCheck what it changed and finish the task.\n"
        ));
    }
    text.push_str(
        "\nIf the project has a CLAUDE.md or AGENTS.md, follow it. You are in a fresh Git worktree, so dependencies may need installing. Do not commit, push, switch branches or \
         edit files outside this folder. Check your work if you can.\n",
    );
    if task.engine == Engine::Flash {
        text.push_str(
            "If this turns out to be bigger than a short change, stop and reply with a line that starts with ESCALATE: and the reason.\n",
        );
    }
    text.push_str("End with a summary of at most five lines: what changed and what you checked.");
    text
}

fn review_prompt(swarm: &Swarm) -> String {
    let mut text = format!(
        "{REVIEW_HEAD}\n\nGoal:\n{}\n\nReports:\n",
        swarm.goal
    );
    for (i, task) in swarm.tasks.iter().enumerate().filter(|(_, task)| task.enabled) {
        let state = match &task.state {
            State::Conflict => {
                let branch = swarm.branch(&format!("t{}", i + 1));
                format!("NOT MERGED because of conflicts. Run `git merge {branch}` and resolve them.")
            }
            State::Failed(why) => format!("FAILED ({why}). Finish it yourself."),
            _ => task.summary.clone(),
        };
        text.push_str(&format!("\n## {}\n{state}\n", task.title));
    }
    text.push_str(&format!(
        "\nNow review everything with `git diff {}`. Merge what is missing, fix mistakes and parts that do not fit \
         together, and run the project's build and tests if it has them. Do not push or switch branches. End with a short \
         summary for the user: what works now, what you checked, and anything left open.",
        short_hash(&swarm.base)
    ));
    text
}

fn short_hash(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

pub(super) fn last_reply(chat: &Chat) -> String {
    let replies = chat.items.iter().rev().take_while(|item| !matches!(item, ChatItem::User(_)));
    let mut parts: Vec<&str> = replies
        .filter_map(|item| match item {
            ChatItem::Assistant(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    parts.reverse();
    parts.join("\n")
}

/// How a turn ended: still going, fine, or why not.
pub(super) fn turn(chat: Option<&Chat>, connected: bool) -> Option<Result<String, String>> {
    let Some(chat) = chat else {
        return Some(Err("Its tab was closed".into()));
    };
    if !connected {
        return Some(Err("The agent disconnected".into()));
    }
    if chat.waiting || !chat.permissions.is_empty() || !chat.queue.is_empty() {
        return None;
    }
    if chat.stopped {
        return Some(Err("Stopped by you".into()));
    }
    if let Some(ChatItem::Notice(text)) = chat.items.last() {
        return Some(Err(text.trim_start_matches("Error: ").to_owned()));
    }
    Some(Ok(last_reply(chat)))
}

pub(super) const GO_ON: &str = "Your last turn was cut off. Go on where you stopped, and finish as you were asked.";

/// Failures of the model or the network that are usually gone a moment later.
pub(super) fn passing(error: &str) -> bool {
    let error = error.to_lowercase();
    let lasting = ["quota", "credit", "billing", "sign in", "log in", "unauthorized", "stopped by you"];
    let short = [
        "without a response", "timed out", "timeout", "overloaded", "temporarily", "try again",
        "unavailable", "rate limit", "too many requests", "internal error", "internal server error",
        "bad gateway", "connection reset", "stream",
    ];
    !lasting.iter().any(|word| error.contains(word)) && short.iter().any(|word| error.contains(word))
}

pub(crate) fn doing(chat: &Chat) -> String {
    if !chat.permissions.is_empty() {
        return "Needs you".into();
    }
    let tool = chat.items.iter().rev().find_map(|item| match item {
        ChatItem::Tool(tool) => Some(tool.title.clone()),
        _ => None,
    });
    tool.unwrap_or_else(|| "Thinking".into())
}

impl App {
    pub(crate) fn swarm_tab(&self, id: u64) -> Option<(&Chat, bool)> {
        if id == 0 {
            return None;
        }
        if self.chat.tab_id == id {
            return Some((&self.chat, self.transport.is_some()));
        }
        let tab = self.background.iter().find(|tab| tab.chat.tab_id == id)?;
        Some((&tab.chat, tab.transport.is_some()))
    }

    pub(super) fn swarm_send(&mut self, id: u64, prompt: String) {
        let (chat, transport) = if self.chat.tab_id == id {
            (&mut self.chat, &self.transport)
        } else if let Some(tab) = self.background.iter_mut().find(|tab| tab.chat.tab_id == id) {
            (&mut tab.chat, &tab.transport)
        } else {
            return;
        };
        if let Some(transport) = transport {
            let request = chat.prompt(prompt, &[]);
            transport.send(request);
        }
    }

    /// Opens a session in the background. Its prompt is sent later, once its model is confirmed.
    pub(super) fn swarm_session(
        &mut self,
        folder: &Path,
        title: String,
        model: &str,
        mode: &str,
        parent: Option<u64>,
        session: Option<String>,
    ) -> Result<u64, String> {
        let first = Some(model).filter(|model| session.is_none() && !model.is_empty());
        let transport = Transport::start(self.ctx.clone(), folder, first)
            .map_err(|e| format!("Could not start Devin: {e}"))?;
        let mut chat = Chat::new(Backend::Local, session, title);
        chat.desired_mode = mode.to_owned();
        chat.desired_model = model.to_owned();
        chat.parent = parent;
        let id = chat.tab_id;
        self.background.push(Tab {
            page: Page::View(View::Sessions),
            nav_history: Vec::new(),
            nav_pos: 0,
            bot: None,
            terminal: Default::default(),
            chatting: true,
            chat,
            transport: Some(transport),
            folder: folder.to_owned(),
            selected: None,
            draft: String::new(),
            attachments: Vec::new(),
        });
        Ok(id)
    }

    /// Frees a finished session's process. The session itself stays in the list.
    pub(super) fn swarm_close(&mut self, id: u64) {
        self.background.retain(|tab| tab.chat.tab_id != id || !tab.draft.is_empty());
    }

    pub(crate) fn start_swarm(&mut self, goal: String) {
        let goal = goal.trim().to_owned();
        let stop = if goal.is_empty() {
            "Write what the swarm should do after /swarm."
        } else if !self.attachments.is_empty() {
            "/swarm takes text only. Remove the attachments first."
        } else if self.desktop.swarm.as_ref().is_some_and(|swarm| swarm.stage != Stage::Applied) {
            "A swarm is already open. Apply or discard it first."
        } else if !self.auth.is_ready() {
            "Sign in to Devin first. The swarm runs on Devin's SWE models."
        } else if self.catalog.models.is_empty() {
            "The model list is still loading. Try again in a moment."
        } else if Engine::Full.model(false, &self.catalog.models).is_none() {
            "Your plan has no free SWE-2.1 model, so the swarm did not start."
        } else {
            ""
        };
        if !stop.is_empty() {
            self.notice = stop.into();
            self.draft = format!("/swarm {goal}");
            self.focus_prompt = true;
            return;
        }
        let id = format!("{:x}", chrono::Utc::now().timestamp());
        let mode = match self.mode_for(SendTarget::Local).as_str() {
            "ask" | "plan" | "" => "accept-edits".to_owned(),
            mode => mode.to_owned(),
        };
        let (tx, rx) = mpsc::channel();
        let swarm = Swarm {
            root: platform::app_dir().join("worktrees").join(format!("swarm-{id}")),
            id,
            goal,
            repo: self.folder.clone(),
            base: String::new(),
            lead: 0,
            lead_ready: false,
            asked_again: false,
            nudges: Default::default(),
            interrupted: None,
            stage: Stage::Preparing,
            tasks: Vec::new(),
            dirty: 0,
            result: String::new(),
            mode,
            tx,
            rx,
            lock: Arc::default(),
        };
        let (folder, root, branch) = (self.folder.clone(), swarm.root.clone(), swarm.branch("lead"));
        swarm.job(&self.ctx, move || Job::Prepared(prepare(&folder, &root, &branch)));
        self.desktop.swarm = Some(swarm);
        self.notice = "Setting up the swarm…".into();
    }

    pub(crate) fn poll_swarm(&mut self) {
        let Some(mut swarm) = self.desktop.swarm.take() else {
            return;
        };
        while let Ok(job) = swarm.rx.try_recv() {
            if !self.swarm_job(&mut swarm, job) {
                return;
            }
        }
        self.swarm_step(&mut swarm);
        self.desktop.swarm = Some(swarm);
    }

    /// `false` when the swarm is gone.
    fn swarm_job(&mut self, swarm: &mut Swarm, job: Job) -> bool {
        match job {
            Job::Prepared(Ok((repo, base, dirty))) => {
                (swarm.repo, swarm.base, swarm.dirty) = (repo, base, dirty);
                let title = format!("Swarm: {}", short(&swarm.goal, 48));
                let model = Engine::Full.model(false, &self.catalog.models).unwrap_or_default();
                match self.swarm_session(&swarm.lead_dir(), title, &model, &swarm.mode, None, None) {
                    Ok(tab) => {
                        swarm.lead = tab;
                        swarm.stage = Stage::Planning;
                        self.notice.clear();
                        self.activate_tab(self.background.len() - 1);
                    }
                    Err(error) => swarm.stage = Stage::Failed(error),
                }
            }
            Job::Prepared(Err(error)) => {
                self.notice = error;
                self.draft = format!("/swarm {}", swarm.goal);
                self.focus_prompt = true;
                return false;
            }
            Job::Worktree(i, Ok(())) => self.swarm_worker(swarm, i),
            Job::Worktree(i, Err(error)) => swarm.tasks[i].state = State::Failed(error),
            Job::Saved(i, result) => {
                swarm.tasks[i].state = match result {
                    Ok(true) => State::Done,
                    Ok(false) => State::Conflict,
                    Err(error) => State::Failed(error),
                };
            }
            Job::Reviewed(Ok(result)) => {
                swarm.result = result;
                swarm.stage = Stage::Finished;
            }
            Job::Reviewed(Err(error)) => swarm.stage = Stage::Failed(error),
            Job::Applied(Ok(())) => {
                swarm.stage = Stage::Applied;
                self.notice = "The changes are in your project, staged but not committed.".into();
                self.git.refresh(self.ctx.clone(), &swarm.repo);
            }
            Job::Applied(Err(error)) => {
                swarm.stage = Stage::Finished;
                self.notice = error;
            }
            Job::Cleaned => {
                self.notice = "The swarm's temporary files are gone.".into();
                return false;
            }
        }
        true
    }

    fn swarm_worker(&mut self, swarm: &mut Swarm, i: usize) {
        let dir = swarm.dir(i);
        let task = &mut swarm.tasks[i];
        // Without a free Flash model its short tasks still run for free on SWE-2.1.
        let models = &self.catalog.models;
        let model = task.engine.model(task.hard, models).or_else(|| {
            task.engine = Engine::Full;
            Engine::Full.model(task.hard, models)
        });
        let Some(model) = model else {
            task.state = State::Failed("No free SWE model is available".into());
            return;
        };
        let title = task.title.clone();
        match self.swarm_session(&dir, title, &model, &swarm.mode, Some(swarm.lead), None) {
            Ok(tab) => {
                task.tab = tab;
                task.state = State::Starting;
                task.since = Some(Instant::now());
            }
            Err(error) => task.state = State::Failed(error),
        }
    }

    /// Sends the first prompt once the session is up and really runs a free SWE model.
    fn swarm_begin(&mut self, tab: u64, engine: Engine, prompt: impl FnOnce() -> String) -> Result<bool, String> {
        let Some((chat, connected)) = self.swarm_tab(tab) else {
            return Err("Its tab was closed".into());
        };
        if !connected {
            let notice = chat.items.iter().rev().find_map(|item| match item {
                ChatItem::Notice(text) => Some(text.clone()),
                _ => None,
            });
            return Err(notice.unwrap_or_else(|| "The agent disconnected".into()));
        }
        if !chat.connected || chat.waiting {
            return Ok(false);
        }
        let (model, speed) = (&chat.config.model.current, &chat.config.speed.current);
        if !engine.runs(model) || paid(&speed.to_lowercase()) {
            return Err(format!("Devin started {model} instead of {}, so nothing was sent", engine.label()));
        }
        self.swarm_send(tab, prompt());
        Ok(true)
    }

    /// Asks a session to go on after a passing failure, twice at most.
    fn swarm_nudge(&mut self, swarm: &mut Swarm, tab: u64) -> bool {
        const LIMIT: u8 = 2;
        let (chat, connected) = self.swarm_tab(tab).unzip();
        let failed = connected == Some(true) && matches!(turn(chat, true), Some(Err(error)) if passing(&error));
        let count = swarm.nudges.entry(tab).or_default();
        if !failed || *count >= LIMIT {
            return false;
        }
        *count += 1;
        self.swarm_send(tab, GO_ON.into());
        true
    }

    fn swarm_step(&mut self, swarm: &mut Swarm) {
        if swarm.stage == Stage::Reviewing || swarm.stage == Stage::Planning && swarm.lead_ready {
            if self.swarm_nudge(swarm, swarm.lead) {
                return;
            }
            swarm.interrupted = Some(swarm.stage.clone());
        }
        match swarm.stage {
            Stage::Planning if !swarm.lead_ready => {
                let goal = swarm.goal.clone();
                match self.swarm_begin(swarm.lead, Engine::Full, || plan_prompt(&goal)) {
                    Ok(sent) => swarm.lead_ready = sent,
                    Err(error) => swarm.stage = Stage::Failed(error),
                }
            }
            Stage::Planning => {
                let (chat, connected) = self.swarm_tab(swarm.lead).unzip();
                match turn(chat, connected.unwrap_or(false)) {
                    None => {}
                    Some(Err(error)) => swarm.stage = Stage::Failed(error),
                    Some(Ok(reply)) => match parse_plan(&reply) {
                        Some(tasks) => {
                            swarm.tasks = tasks;
                            swarm.stage = Stage::Ready;
                        }
                        None if !swarm.asked_again => {
                            swarm.asked_again = true;
                            let ask = "I could not read a plan in that. Reply with only the JSON, in the format I gave.";
                            self.swarm_send(swarm.lead, ask.into());
                        }
                        None => swarm.stage = Stage::Failed("The plan could not be read".into()),
                    },
                }
            }
            Stage::Running => self.swarm_run(swarm),
            Stage::Reviewing => {
                let (chat, connected) = self.swarm_tab(swarm.lead).unzip();
                match turn(chat, connected.unwrap_or(false)) {
                    None => {}
                    Some(Err(error)) => swarm.stage = Stage::Failed(error),
                    Some(Ok(_)) => {
                        swarm.stage = Stage::Saving;
                        let (dir, base) = (swarm.lead_dir(), swarm.base.clone());
                        swarm.job(&self.ctx, move || {
                            Job::Reviewed(
                                save(&dir, "swarm: review")
                                    .and_then(|()| git(&dir, &["diff", "--shortstat", &base, "HEAD"])),
                            )
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn swarm_run(&mut self, swarm: &mut Swarm) {
        for i in 0..swarm.tasks.len() {
            let tab = swarm.tasks[i].tab;
            if matches!(swarm.tasks[i].state, State::Working) && self.swarm_nudge(swarm, tab) {
                continue;
            }
            match swarm.tasks[i].state {
                State::Starting => {
                    let engine = swarm.tasks[i].engine;
                    let begun = self.swarm_begin(tab, engine, || task_prompt(&swarm.goal, &swarm.tasks, i));
                    match begun {
                        Ok(true) => swarm.tasks[i].state = State::Working,
                        Ok(false) => {}
                        Err(error) => swarm.tasks[i].state = State::Failed(error),
                    }
                }
                State::Working => {
                    let (chat, connected) = self.swarm_tab(tab).unzip();
                    // Without a name of its own the list shows the start of the instructions.
                    let named = chat.and_then(|chat| chat.id.clone()).filter(|id| swarm.tasks[i].session.as_ref() != Some(id));
                    let end = turn(chat, connected.unwrap_or(false));
                    if let Some(id) = named {
                        self.hub.rename_session(&id, &swarm.tasks[i].title);
                        swarm.tasks[i].session = Some(id);
                    }
                    let Some(end) = end else {
                        continue;
                    };
                    let flash = swarm.tasks[i].engine == Engine::Flash;
                    let handed = match &end {
                        Ok(reply) if flash => escalation(reply),
                        Err(error) if flash && error != "Stopped by you" => Some(error.clone()),
                        _ => None,
                    };
                    if let Some(reason) = handed {
                        self.swarm_close(tab);
                        let task = &mut swarm.tasks[i];
                        task.engine = Engine::Full;
                        task.escalated = Some(reason);
                        self.swarm_worker(swarm, i);
                        continue;
                    }
                    match end {
                        Ok(reply) => {
                            let start = reply.char_indices().rev().nth(1500).map_or(0, |(at, _)| at);
                            swarm.tasks[i].summary = reply[start..].to_owned();
                            swarm.tasks[i].state = State::Saving;
                            let (dir, lead) = (swarm.dir(i), swarm.lead_dir());
                            let branch = swarm.branch(&format!("t{}", i + 1));
                            let title = swarm.tasks[i].title.clone();
                            swarm.job(&self.ctx, move || Job::Saved(i, finish(&dir, &lead, &branch, &title)));
                            self.swarm_close(tab);
                        }
                        Err(error) => swarm.tasks[i].state = State::Failed(error),
                    }
                }
                _ => {}
            }
        }
        for i in startable(&swarm.tasks) {
            swarm.tasks[i].state = State::Preparing;
            let (repo, dir) = (swarm.repo.clone(), swarm.dir(i));
            let (branch, from) = (swarm.branch(&format!("t{}", i + 1)), swarm.branch("lead"));
            swarm.job(&self.ctx, move || {
                let path = dir.to_string_lossy();
                let args = ["worktree", "add", "-q", "-b", &branch, &path, &from];
                let made = git(&repo, &args).map(|_| make_light(&dir));
                Job::Worktree(i, made)
            });
        }
        if swarm.tasks.iter().all(|task| !task.enabled || task.state.ended()) {
            let prompt = review_prompt(swarm);
            match self.swarm_tab(swarm.lead) {
                Some((chat, true)) if !chat.waiting => {
                    self.swarm_send(swarm.lead, prompt);
                    swarm.stage = Stage::Reviewing;
                }
                // The user is talking to the lead. The review waits for that turn.
                Some((_, true)) => {}
                _ => swarm.stage = Stage::Failed("The lead session was closed".into()),
            }
        }
    }

    fn swarm_stop(&mut self) {
        let Some(swarm) = &mut self.desktop.swarm else {
            return;
        };
        let tabs: Vec<u64> = swarm.tasks.iter().map(|task| task.tab).chain([swarm.lead]).collect();
        for task in &mut swarm.tasks {
            if !task.state.ended() {
                task.state = State::Failed("Stopped by you".into());
            }
        }
        swarm.stage = Stage::Failed("Stopped by you".into());
        swarm.interrupted = None;
        tabs.into_iter().for_each(|tab| self.cancel_tab(tab));
    }

    /// Ends the turn of a session.
    pub(super) fn cancel_tab(&mut self, id: u64) {
        for (chat, transport) in std::iter::once((&mut self.chat, &self.transport))
            .chain(self.background.iter_mut().map(|tab| (&mut tab.chat, &tab.transport)))
        {
            if chat.tab_id == id && chat.waiting
                && let Some(transport) = transport
            {
                chat.stopped = true;
                while !chat.permissions.is_empty() {
                    transport.send(chat.answer(None));
                }
                transport.send(serde_json::json!({
                    "method": "session/cancel", "params": { "sessionId": chat.id }
                }));
            }
        }
    }

    fn swarm_discard(&mut self) {
        let Some(swarm) = &self.desktop.swarm else {
            return;
        };
        let kept = swarm.stage == Stage::Applied;
        let sure = kept
            || rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Discard the swarm?")
                .set_description("Its worktrees and branches are deleted, with all changes that were not applied.")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes;
        if !sure {
            return;
        }
        let tabs: Vec<u64> = swarm.tasks.iter().map(|task| task.tab).chain([swarm.lead]).collect();
        let (repo, root, id) = (swarm.repo.clone(), swarm.root.clone(), swarm.id.clone());
        // Their processes run inside the folders that are about to go.
        self.background.retain(|tab| !tabs.contains(&tab.chat.tab_id));
        if tabs.contains(&self.chat.tab_id) {
            self.clear_chat();
            self.set_folder(repo.clone());
        }
        if let Some(swarm) = &self.desktop.swarm {
            swarm.job(&self.ctx, move || {
                std::thread::sleep(std::time::Duration::from_millis(800));
                clean_up(&repo, &root, &id);
                Job::Cleaned
            });
        }
    }

    pub(crate) fn swarm_busy(&self) -> bool {
        self.desktop
            .swarm
            .as_ref()
            .is_some_and(|swarm| swarm.owns(self.chat.tab_id) && matches!(swarm.stage, Stage::Running))
    }

    /// The tasks of the open session's swarm that are being worked on.
    pub(crate) fn swarm_helpers(&self) -> Vec<crate::mascot::Helper> {
        let swarm = self.desktop.swarm.as_ref().filter(|swarm| swarm.owns(self.chat.tab_id));
        let tasks = swarm.into_iter().flat_map(|swarm| swarm.tasks.iter().enumerate());
        tasks
            .filter(|(_, task)| matches!(task.state, State::Starting | State::Working))
            .map(|(i, task)| crate::mascot::Helper { id: format!("task {i}"), name: task.title.clone() })
            .collect()
    }

    pub(crate) fn swarm_height(&self) -> f32 {
        match &self.desktop.swarm {
            Some(swarm) if swarm.owns(self.chat.tab_id) => {
                HEAD + FOOT + swarm.tasks.len().min(6) as f32 * ROW
            }
            _ => 0.,
        }
    }

    pub(crate) fn swarm_card(&mut self, ui: &mut Ui, r: Rect) {
        let Some(mut swarm) = self.desktop.swarm.take() else {
            return;
        };
        ui.painter().rect_filled(r, 12, theme::desktop_card());
        ui.painter()
            .rect_stroke(r, 12, Stroke::new(1., theme::border()), StrokeKind::Inside);
        let on = swarm.tasks.iter().filter(|task| task.enabled).count();
        let ended = swarm.tasks.iter().filter(|task| task.enabled && task.state.ended()).count();
        let (status, ink) = match &swarm.stage {
            Stage::Preparing => ("Setting up".to_owned(), theme::sub()),
            Stage::Planning => ("SWE-2.1 is planning".to_owned(), theme::sub()),
            Stage::Ready if swarm.dirty > 0 => {
                let note = format!("Check the plan. {} uncommitted changes are not included", swarm.dirty);
                (note, theme::amber())
            }
            Stage::Ready => ("Check the plan, then start".to_owned(), theme::sub()),
            Stage::Running => (format!("{ended} of {on} tasks done"), theme::primary()),
            Stage::Reviewing => ("SWE-2.1 is reviewing the result".to_owned(), theme::primary()),
            Stage::Saving => ("Saving".to_owned(), theme::sub()),
            Stage::Finished if swarm.result.is_empty() => ("Done, nothing changed".to_owned(), theme::green()),
            Stage::Finished => (swarm.result.clone(), theme::green()),
            Stage::Applied => ("Applied to your project".to_owned(), theme::green()),
            Stage::Failed(why) => (why.clone(), theme::red()),
        };
        let time = ui.input(|input| input.time);
        let p = ui.painter().clone();
        let mark = pos2(r.left() + 26., r.top() + 27.);
        let busy = matches!(
            swarm.stage,
            Stage::Preparing | Stage::Planning | Stage::Running | Stage::Reviewing | Stage::Saving
        );
        if busy {
            art::revin_loader_at(&p, mark, 25., theme::fg(), time);
            ui.ctx().request_repaint();
        } else {
            art::revin_logo_sized(&p, mark, 25., theme::fg());
        }
        let left = r.left() + 48.;
        let right = r.right() - 16.;
        let mut end = right;
        if on > 0 {
            let count = p.text(
                pos2(right, r.top() + 27.),
                Align2::RIGHT_CENTER,
                format!("{ended}/{on}"),
                semi(15.),
                theme::fg(),
            );
            end = count.left() - 14.;
        }
        centered_label(ui, pos2(left, r.top() + 19.), "Swarm", semi(13.5), theme::fg(), 80.);
        centered_label(ui, pos2(left, r.top() + 36.), &status, FontId::proportional(12.), ink, end - left);

        // One piece for each task, in the color of how it goes.
        let (from, wide) = (r.left() + 16., r.width() - 32.);
        let pieces = on.max(1) as f32;
        let mut colors: Vec<Color32> = Vec::new();
        for task in swarm.tasks.iter().filter(|task| task.enabled) {
            let pulse = 0.55 + 0.25 * ((time * 3.2 + colors.len() as f64 * 0.7).sin() as f32);
            colors.push(match &task.state {
                State::Done => theme::green(),
                State::Conflict => theme::amber(),
                State::Failed(_) => theme::red(),
                State::Waiting => theme::tint(26),
                _ => theme::primary().gamma_multiply(pulse),
            });
        }
        if colors.is_empty() {
            colors.push(theme::tint(26));
        }
        for (i, ink) in colors.into_iter().enumerate() {
            let step = wide / pieces;
            let piece = rect(pos2(from + step * i as f32, r.top() + 53.), (step - 3.).max(2.), 4.);
            p.rect_filled(piece, 2, ink);
        }

        let rows = Rect::from_min_max(pos2(r.left() + 8., r.top() + HEAD), pos2(r.right() - 8., r.bottom() - FOOT + 4.));
        let mut list = child(ui, rows, "swarm_tasks");
        let mut open = None;
        let editing = swarm.stage == Stage::Ready;
        ScrollArea::vertical().id_salt("swarm").show(&mut list, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for i in 0..swarm.tasks.len() {
                let live = self.swarm_tab(swarm.tasks[i].tab).map(|(chat, _)| doing(chat));
                if self.swarm_row(ui, &mut swarm.tasks[i], i, editing, live) {
                    open = Some(i);
                }
            }
        });
        let bar = Rect::from_min_max(pos2(r.left() + 14., r.bottom() - 38.), r.max - vec2(14., 8.));
        let mut bar = child(ui, bar, "swarm_actions");
        let (mut start, mut stop, mut discard, mut apply_it) = (false, false, false, false);
        let mut again = false;
        let mut lead = false;
        bar.horizontal(|ui| {
            let main = |ui: &mut Ui, label: &str, on: bool| {
                let label = RichText::new(label).color(theme::on_primary());
                ui.add_enabled(on, Button::new(label).fill(theme::primary()).corner_radius(7)).clicked()
            };
            match swarm.stage {
                Stage::Ready => start = main(ui, "Start the swarm", on > 0),
                Stage::Finished if !swarm.result.is_empty() => apply_it = main(ui, "Apply to my project", true),
                Stage::Failed(_) if swarm.interrupted.is_some() => {
                    let ready = self
                        .swarm_tab(swarm.lead)
                        .is_some_and(|(chat, connected)| connected && chat.connected && !chat.waiting);
                    again = main(ui, "Try again", ready);
                }
                _ => {}
            }
            if swarm.over() || editing {
                let label = if swarm.stage == Stage::Applied { "Clean up" } else { "Discard" };
                discard = ui.button(label).clicked();
            } else if swarm.stage != Stage::Preparing {
                stop = ui.button("Stop all").clicked();
            }
            if self.chat.tab_id != swarm.lead {
                lead = ui.button("Back to the lead").clicked();
            }
        });
        if start {
            swarm.stage = Stage::Running;
        }
        if again && let Some(stage) = swarm.interrupted.take() {
            swarm.nudges.clear();
            swarm.stage = stage;
            self.swarm_send(swarm.lead, GO_ON.into());
        }
        if apply_it {
            swarm.stage = Stage::Saving;
            let (repo, dir, branch) = (swarm.repo.clone(), swarm.lead_dir(), swarm.branch("lead"));
            swarm.job(&self.ctx, move || Job::Applied(apply(&repo, &dir, &branch)));
        }
        let target = open.map(|i| {
            let task = &swarm.tasks[i];
            (task.tab, task.session.clone(), swarm.dir(i), task.title.clone())
        });
        let target = target.or(lead.then(|| (swarm.lead, None, swarm.lead_dir(), String::new())));
        self.desktop.swarm = Some(swarm);
        if stop {
            self.swarm_stop();
        } else if discard {
            self.swarm_discard();
        } else if let Some((tab, session, dir, title)) = target {
            if let Some(index) = self.background.iter().position(|t| t.chat.tab_id == tab) {
                self.activate_tab(index);
            } else if let Some(id) = session {
                self.open_saved(Selection::Remote(id), dir, title);
                // The card stays with the reopened session.
                let tab = self.chat.tab_id;
                if let (Some(swarm), Some(i)) = (&mut self.desktop.swarm, open)
                    && swarm.tasks[i].state.ended()
                {
                    swarm.tasks[i].tab = tab;
                }
            }
        }
    }

    /// One task. Returns whether to open its session.
    fn swarm_row(&self, ui: &mut Ui, task: &mut Task, i: usize, editing: bool, live: Option<String>) -> bool {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let resp = hit(ui, row, &format!("swarm_row{i}"));
        let y = row.center().y;
        let mark = pos2(row.left() + 18., y);
        let time = ui.input(|input| input.time);
        let shape = row.shrink2(vec2(0., 1.));
        if task.state.running() && !editing {
            ui.painter().rect_filled(shape, 8, theme::primary().gamma_multiply(0.09));
        }
        ui.painter().rect_filled(shape, 8, motion::hover_fill(ui.ctx(), &resp, 14));
        let badge = |icon: Icon, ink: Color32| {
            ui.painter().circle_filled(mark, 9., ink.gamma_multiply(0.18));
            snapicon::paint(ui.painter(), mark, icon, 10.5, ink, 0.);
        };
        match &task.state {
            _ if editing && task.enabled => badge(Icon::Check, theme::primary()),
            _ if editing => badge(Icon::Close, theme::sub()),
            State::Done => badge(Icon::Check, theme::green()),
            State::Conflict => badge(Icon::Check, theme::amber()),
            State::Failed(_) => badge(Icon::Close, theme::red()),
            State::Waiting => {
                ui.painter().circle_stroke(mark, 4., Stroke::new(1.3, theme::sub().gamma_multiply(0.8)));
            }
            _ => {
                art::revin_loader_at(ui.painter(), mark, 17., theme::fg(), time);
                ui.ctx().request_repaint();
            }
        }
        // The model, with its logo. In the plan a click on it changes the model.
        let name = task.engine.label();
        let font = FontId::proportional(11.5);
        let pill_w = 32. + text_width(ui, "SWE-2 Flash", font.clone());
        let pill = rect(pos2(row.right() - pill_w - 6., y - 11.), pill_w, 22.);
        ui.painter().rect_filled(pill, 11, theme::tint(if editing { 24 } else { 14 }));
        model_picker::paint_brand(ui, pos2(pill.left() + 13., y), 13., name);
        let ink = if task.enabled { theme::fg2() } else { theme::sub() };
        ui.painter().text(pos2(pill.left() + 24., y), Align2::LEFT_CENTER, name, font, ink);
        let note = match &task.state {
            _ if editing && !task.enabled => "Skipped".into(),
            _ if editing => String::new(),
            State::Waiting => "Waiting".into(),
            State::Preparing | State::Starting => "Starting".into(),
            State::Working => live.unwrap_or_default(),
            State::Saving => "Merging".into(),
            State::Done if task.escalated.is_some() => "Done, handed over by Flash".into(),
            State::Done => "Done".into(),
            State::Conflict => "Done, the lead merges it".into(),
            State::Failed(why) => why.clone(),
        };
        let mut end = pill.left() - 12.;
        if task.state.running()
            && let Some(since) = task.since
        {
            let seconds = since.elapsed().as_secs();
            let text = if seconds < 60 { format!("{seconds}s") } else { format!("{}m {:02}s", seconds / 60, seconds % 60) };
            let font = FontId::proportional(11.5);
            end = ui.painter().text(pos2(end, y), Align2::RIGHT_CENTER, text, font, theme::sub()).left() - 12.;
        }
        let room = end - row.left() - 36.;
        let title_room = if note.is_empty() { room } else { room * 0.55 };
        let fg = if task.enabled { theme::fg() } else { theme::sub() };
        let title = pos2(row.left() + 36., y);
        let shown = centered_label(ui, title, &task.title, FontId::proportional(13.), fg, title_room);
        if !note.is_empty() {
            let at = pos2(shown.right() + 10., y);
            let ink = if note == "Needs you" { theme::amber() } else { theme::sub() };
            centered_label(ui, at, &note, FontId::proportional(12.), ink, end - at.x);
        }
        if editing {
            let over = ui.input(|input| input.pointer.pos.is_some_and(|p| pill.contains(p)));
            if resp.clicked() && over {
                task.engine = match task.engine {
                    Engine::Flash => Engine::Full,
                    Engine::Full => Engine::Flash,
                };
            } else if resp.clicked() {
                task.enabled = !task.enabled;
            }
            resp.on_hover_text(&task.prompt);
            return false;
        }
        resp.clicked() && (task.tab != 0 || task.session.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, is_free: bool) -> ModelEntry {
        let mut models = agent::parse_models_list(&format!(
            "F (f)\n  {id}  Name  [262K context, {}]\n",
            if is_free { "Free" } else { "$5 / 1M Input" }
        ));
        models.remove(0)
    }

    #[test]
    fn only_free_variants_are_used() {
        let models = [
            entry("swe-2-1-high", true),
            entry("swe-2-1-medium", true),
            entry("swe-2-1-high-lightning", false),
            entry("swe-2-flash-medium", false),
            entry("swe-2-flash-high", true),
        ];
        assert_eq!(Engine::Full.model(true, &models).as_deref(), Some("swe-2-1-high"));
        assert_eq!(Engine::Full.model(false, &models).as_deref(), Some("swe-2-1-medium"));
        assert_eq!(Engine::Flash.model(false, &models).as_deref(), Some("swe-2-flash-high"));
        assert_eq!(Engine::Flash.model(false, &models[..2]), None);
        assert!(Engine::Full.runs("SWE-2.1-high") && Engine::Flash.runs("swe-2-flash-medium"));
        for other in ["swe-2-1-high-lightning", "swe-2-1-priority", "claude-opus-5-6", "swe-2-high"] {
            assert!(!Engine::Full.runs(other), "{other}");
        }
    }

    #[test]
    fn short_work_goes_to_flash_and_the_rest_to_swe_2_1() {
        let reply = r#"Here {is} it: ```json
{"tasks":[
 {"id":"a","title":"Rename","prompt":"p","files":["README.md"],"size":"short","after":["b"]},
 {"id":"b","title":"API","prompt":"p","files":["src/api"],"size":"long","hard":true,"after":[]},
 {"id":"c","title":"Use API","prompt":"p","files":["src/api/x.rs"],"size":"short","after":["a","zzz"]},
 {"id":"d","title":"Odd","prompt":"p","files":["1","2","3","4"],"size":"short"},
 {"id":"e","title":"Empty","prompt":" "}]}
```"#;
        let mut tasks = parse_plan(reply).unwrap();
        let engines: Vec<Engine> = tasks.iter().map(|task| task.engine).collect();
        assert_eq!(engines, [Engine::Flash, Engine::Full, Engine::Flash, Engine::Full]);
        // A later id is not a dependency, so nothing can wait for itself.
        assert_eq!((tasks[0].after.len(), tasks[2].after.as_slice()), (0, &[0][..]));
        assert!(tasks[1].hard);
        assert_eq!(startable(&tasks), [0, 1, 3]);
        tasks[0].state = State::Done;
        tasks[1].state = State::Working;
        // Same files as a running task.
        assert_eq!(startable(&tasks), [3]);
        tasks[1].state = State::Failed("x".into());
        assert_eq!(startable(&tasks), [2, 3]);
        assert!(parse_plan("no plan").is_none());
    }

    #[test]
    fn people_see_a_list_instead_of_json() {
        let full = r#"Here: {"tasks":[{"id":"a","title":"Fix text","prompt":"Long","files":["README.md"],"size":"short"},
            {"id":"b","title":"Add parser","prompt":"Long","files":["x.js"],"size":"long","after":["a"]}]}"#;
        let plan = readable_plan(full).unwrap();
        assert!(plan.starts_with("Here:\n\n**Plan: 2 tasks**"));
        assert!(plan.contains("1. **Fix text** (SWE-2 Flash): `README.md`"));
        assert!(plan.contains("2. **Add parser** (SWE-2.1): `x.js`, after 1") && !plan.contains("Long"));
        assert_eq!(readable_plan(&full[..60]).as_deref(), Some("Here:\n\nWriting the plan…"));
        assert_eq!(readable_plan("The \"tasks\" field is a list"), None);
        assert_eq!(readable_prompt(&plan_prompt("Add dark mode")).as_deref(), Some("Add dark mode"));
        let tasks = parse_plan(&full[6..]).unwrap();
        assert_eq!(readable_prompt(&task_prompt("goal", &tasks, 1)).as_deref(), Some("Add parser"));
        assert_eq!(readable_prompt("hello"), None);
    }

    #[test]
    fn flash_can_hand_a_task_over() {
        assert_eq!(escalation("Looked.\n**ESCALATE:** needs a new API").as_deref(), Some("needs a new API"));
        assert_eq!(escalation("Done. No need to ESCALATE."), None);
        let tasks = parse_plan(r#"{"tasks":[{"id":1,"title":"T","prompt":"Do it","size":"short"}]}"#).unwrap();
        assert!(task_prompt("goal", &tasks, 0).contains("ESCALATE"));
    }

    #[test]
    fn only_passing_failures_are_tried_again() {
        for error in [
            "The model ended its turn without a response. Send a message to continue.",
            "The request timed out",
            "Model is overloaded, try again later",
        ] {
            assert!(passing(error), "{error}");
        }
        for error in ["Stopped by you", "Weekly quota reached, try again on Monday", "The agent disconnected"] {
            assert!(!passing(error), "{error}");
        }
    }

    #[test]
    fn work_is_merged_and_applied_without_a_commit() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let root = dir.path().join("swarm");
        fs::create_dir(&repo).unwrap();
        assert!(prepare(&repo, &root, "swarm/x/lead").is_err());
        git(&repo, &["init", "-q"]).unwrap();
        fs::write(repo.join("a"), "one\n").unwrap();
        save(&repo, "first").unwrap();
        let (_, base, dirty) = prepare(&repo, &root, "swarm/x/lead").unwrap();
        assert_eq!(dirty, 0);
        let lead = root.join(LEAD);
        for (name, file, text) in [("t1", "b", "new\n"), ("t2", "a", "two\n"), ("t3", "a", "three\n")] {
            let at = root.join(name);
            let branch = format!("swarm/x/{name}");
            git(&repo, &["worktree", "add", "-q", "-b", &branch, &at.to_string_lossy(), &base]).unwrap();
            fs::write(at.join(file), text).unwrap();
            make_light(&at);
            assert!(light_config(&at).is_file());
            assert_eq!(finish(&at, &lead, &branch, name), Ok(name != "t3"), "{name}");
        }
        fs::write(repo.join("a"), "mine\n").unwrap();
        assert!(apply(&repo, &lead, "swarm/x/lead").is_err());
        assert_eq!(fs::read_to_string(repo.join("a")).unwrap(), "mine\n");
        git(&repo, &["checkout", "-q", "a"]).unwrap();
        apply(&repo, &lead, "swarm/x/lead").unwrap();
        assert_eq!(fs::read_to_string(repo.join("a")).unwrap().trim(), "two");
        assert!(repo.join("b").is_file() && !repo.join(".devin").exists());
        assert_eq!(git(&repo, &["rev-parse", "HEAD"]).unwrap(), base);
        clean_up(&repo, &root, "x");
        assert!(!root.exists());
        assert_eq!(git(&repo, &["branch", "--list", "swarm/*"]).unwrap(), "");
    }
}
