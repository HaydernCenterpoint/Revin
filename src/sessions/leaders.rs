//! Leaders: agents on a strong model that find and create projects and give the work to a team on
//! free or cheap models. The leader's tools are a small program written in Blood, which keeps
//! projects, work and questions as files. This runs the work and brings the reports back.
use super::{discord, swarm::*, *};
use crate::{
    agent::{Backend, ModelEntry},
    leader_desk::{self, Answer, Goal, Question},
    parts,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[path = "orchestration.rs"]
mod orchestration;
pub(crate) use orchestration::Action as JobAction;

const LOOK_EVERY: Duration = Duration::from_millis(600);
/// Reports that come close together are brought together.
const HOLD: Duration = Duration::from_secs(5);
const COUNT_EVERY: Duration = Duration::from_secs(20);
const LIMIT: &str = "The spending limit was reached";
const SKY_EVERY: Duration = Duration::from_secs(20);
const LONGEST_REPORT: usize = 3_000;
const MOST_KNOWN: usize = 60;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Leader {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The character it plays when it talks.
    pub persona: String,
    pub model: String,
    /// Empty means Devin. Store only the registry ID, never the CLI environment.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Keep the previous Devin model list when disabling that quota pool.
    pub external_only: bool,
    /// It may work in every folder and is never asked. Otherwise only in its own projects.
    pub overpower: bool,
    /// The team runs on the models in `team` instead of the usual free ones.
    pub paid: bool,
    pub team: Vec<String>,
    /// Other agents in the team, such as Codex with a ChatGPT account.
    pub helpers: Vec<String>,
    pub parallel: usize,
    pub isolate_jobs: bool,
    pub review_all: bool,
    pub no_retries: bool,
    pub rust_checks: bool,
    /// Its team may also work in Devin Cloud, with at most so many compute units for each piece.
    pub cloud: bool,
    pub cloud_limit: u32,
    /// The one from the library, while its text is unchanged.
    pub character: String,
    /// The most its team may cost, in dollars. Zero is no limit.
    pub budget: f64,
    /// Where it creates projects.
    pub root: PathBuf,
    /// The folder its own session runs in.
    pub office: PathBuf,
    pub session: Option<String>,
    /// An otter in this outfit, on this color, unless there is a picture.
    pub outfit: usize,
    pub color: usize,
    pub picture: bool,
    /// Zoom steps and horizontal/vertical framing. Zero is the original centered crop.
    pub crop: [i8; 3],
    /// The library character a picture came from. Empty means the user chose it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture_character: String,
    pub discord: discord::Link,
}

impl Leader {
    pub(crate) fn helper_source(&self, model: &str) -> Result<&str, String> {
        if let Some(id) = model.strip_prefix("agent:") {
            return self.helpers.iter().find(|s| **s == id && !s.is_empty()).map(String::as_str)
                .ok_or_else(|| format!("Helper {id} is not enabled. No other account was used."));
        }
        if self.external_only {
            if !model.is_empty() {
                return Err("Devin helpers are disabled. Choose an enabled agent.".into());
            }
            return self.helpers.first().filter(|s| !s.is_empty()).map(String::as_str)
                .ok_or_else(|| "Choose an external helper first.".into());
        }
        Ok("")
    }

    /// Commands in the safe mode are checked by Devin before they run.
    fn mode(&self) -> &'static str {
        if self.overpower { "bypass" } else { "smart" }
    }
}

pub fn desk(id: &str) -> PathBuf {
    platform::app_dir().join("leaders").join(id)
}

// ---- models

fn line_and_version(family: &str) -> (String, Vec<u32>) {
    let mut line = String::new();
    let mut version = Vec::new();
    for word in family.split_whitespace() {
        let (kind, number) = word.rsplit_once('-').unwrap_or(("", word));
        let digits = number.trim_start_matches(['V', 'v', 'K', 'k']);
        if version.is_empty() && digits.starts_with(|c: char| c.is_ascii_digit()) {
            version = digits.split('.').filter_map(|part| part.parse().ok()).collect();
            line.push_str(kind);
        } else if !word.chars().all(|c| c.is_ascii_digit()) {
            line.push_str(word);
        }
        line.push(' ');
    }
    (line.trim().to_lowercase(), version)
}

/// One variant for each family, with a middle or high effort and at the normal price.
fn families<'a>(models: &'a [ModelEntry], fits: impl Fn(&ModelEntry) -> bool) -> Vec<&'a ModelEntry> {
    let mut out: BTreeMap<&str, &ModelEntry> = BTreeMap::new();
    let rank = |entry: &ModelEntry| {
        ["-high", "-medium"].iter().position(|end| entry.id.ends_with(end)).unwrap_or(2)
    };
    for entry in models.iter().filter(|entry| fits(entry)) {
        let name = format!("{} {}", entry.id, entry.name).to_lowercase();
        if paid(&name) || entry.id.ends_with("-fast") || ["Fusion", "Adaptive"].contains(&entry.family.as_str()) {
            continue;
        }
        let best = out.entry(&entry.family).or_insert(entry);
        if rank(entry) < rank(best) {
            *best = entry;
        }
    }
    out.into_values().collect()
}

/// Only the newest version of each line, such as the latest Opus.
fn newest(list: Vec<&ModelEntry>) -> Vec<&ModelEntry> {
    let known: Vec<_> = list.iter().map(|entry| line_and_version(&entry.family)).collect();
    let keep = |i: usize| !known.iter().any(|other| other.0 == known[i].0 && other.1 > known[i].1);
    list.iter().enumerate().filter(|(i, _)| keep(*i)).map(|(_, entry)| *entry).collect()
}

/// How the leader names an agent that is not Devin.
fn helper_id(agent: &str) -> String {
    format!("agent:{agent}")
}

fn price(entry: &ModelEntry) -> f64 {
    entry.output_cost.unwrap_or(0.)
}

/// The strongest models, which are also the most expensive ones. Best first.
pub fn frontier(models: &[ModelEntry]) -> Vec<&ModelEntry> {
    let mut list = newest(families(models, |entry| price(entry) >= 20.));
    // An old generation can still be expensive.
    let maker = |entry: &ModelEntry| entry.family.split([' ', '-']).next().unwrap_or_default().to_owned();
    let major = |entry: &ModelEntry| line_and_version(&entry.family).1.first().copied().unwrap_or(0);
    let mut latest: HashMap<String, u32> = HashMap::new();
    for entry in models {
        let top = latest.entry(maker(entry)).or_default();
        *top = (*top).max(major(entry));
    }
    list.retain(|entry| major(entry) == latest[&maker(entry)]);
    list.sort_by(|a, b| price(b).total_cmp(&price(a)).then(a.family.cmp(&b.family)));
    list
}

/// Models that cost little and still work well with tools. The dearest, and so usually the best, first.
pub fn cheap(models: &[ModelEntry]) -> Vec<&ModelEntry> {
    let fits = |entry: &ModelEntry| {
        !entry.is_free
            && (0.01..=2.5).contains(&price(entry))
            && entry.input_cost.is_some_and(|cost| cost <= 0.6)
            && !entry.family.starts_with("SWE")
    };
    let mut list = newest(families(models, fits));
    list.sort_by(|a, b| price(b).total_cmp(&price(a)).then(a.family.cmp(&b.family)));
    list
}

fn explicitly_boosted(entry: &ModelEntry, speed: &str) -> bool {
    if entry.is_free {
        return false;
    }
    let main = entry.id.split("-sidekick-").next().unwrap_or_default();
    let has = |tag| main.split('-').any(|part| part == tag);
    match speed {
        "fast" | "fast-mode" => has("fast") || has("priority"),
        "priority" => has("priority"),
        "lightning" | "ultrafast" => has("lightning") || has("ultrafast"),
        _ => false,
    }
}

pub fn free(models: &[ModelEntry]) -> Vec<&ModelEntry> {
    let mut list: Vec<&ModelEntry> = ["swe-2-1-medium", "swe-2-1-high", "swe-2-flash-high"]
        .iter()
        .filter_map(|id| models.iter().find(|entry| entry.id == *id && entry.is_free))
        .collect();
    let new = newest(families(models, |entry| entry.is_free));
    list.extend(new.into_iter().filter(|entry| entry.family.starts_with("SWE") && !list.iter().any(|known| known.family == entry.family)).collect::<Vec<_>>());
    list
}

pub fn price_label(entry: &ModelEntry) -> String {
    if entry.is_free { "Free".into() } else { format!("{} in · {} out", entry.input_label, entry.output_label) }
}

/// The models the team may use. The first one is the usual choice.
pub fn team<'a>(leader: &Leader, models: &'a [ModelEntry]) -> Vec<&'a ModelEntry> {
    if leader.external_only {
        return Vec::new();
    }
    if !leader.paid {
        return free(models);
    }
    leader.team.iter().filter_map(|id| models.iter().find(|entry| entry.id == *id)).collect()
}

/// What to tick at first: the best cheap DeepSeek and GLM.
pub fn usual_team(models: &[ModelEntry]) -> Vec<String> {
    let list = cheap(models);
    let first = |maker: &str| list.iter().find(|entry| entry.family.starts_with(maker)).map(|entry| entry.id.clone());
    let mut team: Vec<String> = ["DeepSeek", "GLM"].iter().filter_map(|maker| first(maker)).collect();
    if team.is_empty() {
        team.extend(list.first().map(|entry| entry.id.clone()));
    }
    team
}

// ---- files the leader's program and Revin share

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub about: String,
    pub made: bool,
    pub at_ns: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Work {
    id: String,
    project: String,
    title: String,
    task: String,
    files: Vec<String>,
    model: String,
    after: Vec<String>,
    place: String,
    /// The other leader that answers, for a question.
    leader: String,
    at_ns: i64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Ask {
    work: String,
    kind: String,
    text: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Trait {
    pub id: String,
    pub text: String,
    pub at_ns: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Waiting,
    /// The session starts. Nothing is sent until its model is confirmed.
    Starting,
    Working,
    Preparing,
    Checking,
    Review,
    Done,
    Failed,
    Stopped,
    /// Revin was closed in the middle.
    Paused,
}

impl State {
    fn running(self) -> bool {
        matches!(self, Self::Preparing | Self::Starting | Self::Working | Self::Checking)
    }

    fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Stopped)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Starting => "Starting",
            Self::Working => "Working",
            Self::Preparing => "Preparing",
            Self::Checking => "Checking",
            Self::Review => "Review",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Paused => "Paused",
        }
    }
}

/// What Revin knows about a piece of work. The leader's program reads it too.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Status {
    id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    source: String,
    state: State,
    model: String,
    note: String,
    report: String,
    session: Option<String>,
    /// In dollars, estimated from the list prices.
    cost: f64,
    /// Its session in Devin Cloud.
    cloud: Option<String>,
    /// When the cloud got the last message, in seconds.
    asked: i64,
    /// The leader got the report.
    told: bool,
    retries: u8,
    tree: Option<PathBuf>,
    base: Option<String>,
    history: Vec<orchestration::Event>,
    accepted: bool,
    pending: Option<String>,
    check_failed: bool,
    received: Vec<String>,
}

pub struct Job {
    work: Work,
    status: Status,
    saved: Status,
    folder: PathBuf,
    tab: u64,
    runtime: orchestration::Runtime,
    since: Option<Instant>,
    ended: Option<Instant>,
    counted: Option<Instant>,
    sky: Option<Receiver<Sky>>,
    looked: Option<Instant>,
}

/// What a request to Devin Cloud brought.
enum Sky {
    Started(Result<String, String>),
    Told(Result<(), String>),
    Seen(Result<cloud::api::Progress, String>),
}

impl Job {
    fn saved_source(&self) -> &str {
        if self.status.source.is_empty() {
            self.work.model.strip_prefix("agent:").unwrap_or_default()
        } else {
            &self.status.source
        }
    }

    pub fn title(&self) -> &str {
        &self.work.title
    }

    pub fn project(&self) -> &str {
        &self.work.project
    }

    pub fn state(&self) -> State {
        self.status.state
    }

    pub fn model(&self) -> &str {
        &self.status.model
    }

    pub fn tab(&self) -> u64 {
        self.tab
    }

    pub fn in_cloud(&self) -> bool {
        self.work.place == "cloud"
    }

    pub fn note(&self) -> &str {
        if self.runtime.save_error { return "Could not save checkpoint"; }
        &self.status.note
    }

    fn end(&mut self, state: State, note: &str, report: String) {
        self.status.state = state;
        self.status.note = note.to_owned();
        self.status.report = report;
        self.status.told = false;
        self.ended = Some(Instant::now());
    }
}

#[derive(Default)]
pub struct Crew {
    pub projects: Vec<Project>,
    /// The newest last.
    pub jobs: Vec<Job>,
    pub learned: Vec<Trait>,
    pub goals: Vec<Goal>,
    /// What the user has not answered yet.
    pub questions: Vec<Question>,
    news: Vec<Answer>,
    loaded: bool,
}

#[derive(Default)]
pub struct Desks {
    crews: HashMap<String, Crew>,
    looked: Option<Instant>,
    pub form: Option<Leader>,
    pub form_tab: crate::leader_form::LeaderTab,
    /// A picture that was picked and is not saved yet.
    pub picture: Option<(Vec<u8>, crate::leaders_page::Avatar)>,
    pub error: String,
    /// The rules in the form, for the leader and for its team.
    pub rules: [String; 2],
    pub replies: HashMap<String, String>,
    pub faces: HashMap<String, leader_desk::Face>,
}

impl Desks {
    #[cfg(test)]
    pub(crate) fn preview_crew(&mut self, id: &str, dir: &Path) {
        self.crews.entry(id.into()).or_default().refresh(dir);
    }
    pub fn crew(&self, leader: &str) -> Option<&Crew> {
        self.crews.get(leader)
    }
}

fn read<T: for<'a> Deserialize<'a>>(dir: &Path) -> Vec<(PathBuf, T)> {
    let files = fs::read_dir(dir).into_iter().flatten().flatten().map(|file| file.path());
    files
        .filter(|path| path.extension().is_some_and(|end| end == "json"))
        .filter_map(|path| Some((path.clone(), serde_json::from_slice(&fs::read(&path).ok()?).ok()?)))
        .collect()
}

fn write(path: &Path, value: &impl Serialize) {
    let half = path.with_extension("part");
    if let Some(dir) = path.parent()
        && fs::create_dir_all(dir).is_ok()
        && let Ok(text) = serde_json::to_vec(value)
        && fs::write(&half, text).is_ok()
    {
        let _ = fs::rename(&half, path);
    }
}

impl Crew {
    /// Takes in new projects and work.
    fn refresh(&mut self, dir: &Path) {
        self.projects = read(&dir.join("projects")).into_iter().map(|(_, project)| project).collect();
        self.projects.sort_by_key(|project: &Project| std::cmp::Reverse(project.at_ns));
        self.learned = read(&dir.join("character")).into_iter().map(|(_, learned)| learned).collect();
        self.learned.sort_by_key(|learned: &Trait| learned.at_ns);
        self.goals = read(&dir.join("goals")).into_iter().map(|(_, goal)| goal).collect();
        self.goals.sort_by_key(|goal: &Goal| goal.at_ns);
        let answers: Vec<Answer> = read(&dir.join("answers")).into_iter().map(|(_, answer)| answer).collect();
        self.questions = read(&dir.join("questions")).into_iter().map(|(_, question)| question).collect();
        self.questions.retain(|question: &Question| !answers.iter().any(|answer| answer.id == question.id));
        self.questions.sort_by_key(|question| question.at_ns);
        self.news = answers.into_iter().filter(|answer| !answer.told).collect();
        for entry in fs::read_dir(dir.join("work")).into_iter().flatten().flatten() {
            let path = entry.path();
            let id = path.file_stem().unwrap_or_default().to_string_lossy();
            if path.extension().is_none_or(|end| end != "json") || self.jobs.iter().any(|job| job.work.id == id) {
                continue;
            }
            let Some(work) = fs::read(&path).ok().and_then(|raw| serde_json::from_slice::<Work>(&raw).ok()) else { continue };
            if work.id != id || id.is_empty() || matches!(id.as_ref(), "." | "..") { continue; }
            let old = fs::read(dir.join("status").join(format!("{id}.json")));
            let mut status: Status = match old {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Status::default(),
                result => match result.ok().and_then(|raw| serde_json::from_slice::<Status>(&raw).ok()) {
                    Some(status) if status.id.is_empty() || status.id == work.id => status,
                    _ => Status { state: State::Paused, note: "Unreadable checkpoint. Inspect before recovery.".into(), ..Default::default() },
                },
            };
            status.id = work.id.clone();
            let saved = status.clone();
            if status.state == State::Checking {
                status.state = State::Review;
                status.check_failed = true;
                status.note = "Verification interrupted. Run checks again.".into();
            } else if status.state.running() && status.cloud.is_some() {
                // The cloud went on while Revin was closed.
                status.state = State::Working;
            } else if status.state.running() {
                status.state = State::Paused;
                status.note = "Interrupted. Inspect the last session before resuming.".into();
            }
            let folder = self.projects.iter().find(|project| project.id == work.project).map(|project| project.path.clone());
            self.jobs.push(Job {
                work,
                status,
                folder: saved.tree.clone().or(folder).unwrap_or_default(),
                saved,
                tab: 0,
                runtime: Default::default(),
                since: None,
                ended: None,
                counted: None,
                sky: None,
                looked: None,
            });
        }
        self.jobs.sort_by_key(|job| job.work.at_ns);
        self.loaded = true;
    }

    fn save(&mut self, dir: &Path) {
        for job in &mut self.jobs {
            job.checkpoint(dir);
        }
    }

    pub fn spent(&self) -> f64 {
        self.jobs.iter().map(|job| job.status.cost).sum()
    }

    pub fn over(&self, leader: &Leader) -> bool {
        !leader.external_only && leader.paid && leader.budget > 0. && self.spent() >= leader.budget
    }

    pub fn active(&self) -> usize {
        self.jobs.iter().filter(|job| job.status.state.running()).count()
    }

    fn open(&self) -> bool {
        self.jobs.iter().any(|job| job.status.state.running() || job.status.state == State::Waiting || job.runtime.save_error)
    }

    /// The work to start now: what it waits for is done, a place is free, and nobody else changes the
    /// same files. Work that does not name its files has the project for itself.
    fn startable(&self, places: usize) -> Vec<usize> {
        let mut busy: Vec<usize> = (0..self.jobs.len()).filter(|i| self.jobs[*i].status.state.running()).collect();
        let mut out = Vec::new();
        for (i, job) in self.jobs.iter().enumerate() {
            let clash = |other: &usize| {
                let other = &self.jobs[*other];
                job.conflicts(other, true)
            };
            let met = job.work.after.iter().all(|id| {
                self.jobs.iter().find(|other| other.work.id == *id).is_some_and(|other| other.status.state == State::Done && !other.runtime.save_error)
            });
            if job.status.state == State::Waiting && !job.runtime.save_error && met && busy.len() < places && !busy.iter().any(clash)
                && !self.jobs.iter().any(|other| other.state() == State::Review && job.conflicts(other, true)) {
                busy.push(i);
                out.push(i);
            }
        }
        out
    }
}

// ---- what is said

const WORK_HEAD: &str = "You are a member of a team of agents. Your leader";
const REPORT_HEAD: &str = "[Revin] News from your team.";
const ASK_HEAD: &str = "[Revin] Another leader asks you.";

fn work_prompt(leader: &str, work: &Work, project: &Project, crew: &str) -> String {
    let crew = if crew.trim().is_empty() { String::new() } else { format!("\n\nRules of the team:\n{}", crew.trim()) };
    let about = if project.about.is_empty() { String::new() } else { format!(" ({})", project.about) };
    let files = if work.files.is_empty() { String::new() } else { format!("\n\nOnly change these: {}", work.files.join(", ")) };
    format!(
        "{WORK_HEAD} {leader} gives you this work in the project {}{about}.\n\nYour work: {}\n\n{}{files}\n\nRules:\n\
         - Stay in this folder. Do not push, publish, install programs or delete anything outside your work.\n\
         - Nobody can answer questions. Decide sensibly, and say what you decided.\n\
         - Check your work the way the project allows, such as running its tests or the program. One good check is enough.\n\
         - End with a short report: what you did, which files you changed, how you checked it, and what is left.{crew}",
        project.name, work.title, work.task
    )
}

fn ask_prompt(from: &str, question: &str, last: &str) -> String {
    let last = if last.is_empty() { String::new() } else { format!("\n\nWhat you said last to the user, for context:\n{last}") };
    format!("{ASK_HEAD}\n\n{from} asks: {question}\n\nAnswer in a few sentences. Look things up when you need to, and change nothing.{last}")
}

fn report_prompt(jobs: &[&Job], answers: &[Answer]) -> String {
    let mut out = format!("{REPORT_HEAD}\n");
    for Answer { id, question, answer, .. } in answers {
        let said = if answer.is_empty() { "The user leaves it to you. If it cannot be undone, do not do it." } else { answer };
        out.push_str(&format!("\n## Answer from the user (id: {id})\nYour question: {question}\nThe user: {said}\n"));
    }
    for job in jobs {
        let state = job.status.state.label().to_lowercase();
        out.push_str(&format!("\n## {} · {state} (id: {})\n", job.work.title, job.work.id));
        if !job.status.note.is_empty() {
            out.push_str(&format!("{}\n", job.status.note));
        }
        out.push_str(&format!("{}\n", job.status.report));
    }
    out.push_str("\nGo on with your goal: check, correct or assign what comes next, or tell the user the result.");
    out
}

/// The messages Revin writes itself, as the part a person wants to read.
pub(crate) fn readable_prompt(body: &str) -> Option<String> {
    if let Some(text) = leader_desk::readable_prompt(body).or_else(|| groups::readable_prompt(body)).or_else(|| discord::readable_prompt(body)) {
        return Some(text);
    }
    if body.starts_with(WORK_HEAD) {
        let (_, rest) = body.split_once("Your work: ")?;
        Some(rest.split_once("\n\n").map_or(rest, |(title, _)| title).to_owned())
    } else if body.starts_with(ASK_HEAD) {
        let (_, rest) = body.split_once("\n\n")?;
        Some(rest.split_once("\n\nAnswer in").map_or(rest, |(text, _)| text).to_owned())
    } else if body.starts_with(REPORT_HEAD) {
        let asked = body.lines().filter_map(|line| line.strip_prefix("Your question: "));
        let said = body.lines().filter_map(|line| line.strip_prefix("The user: "));
        let answers: Vec<String> = asked.zip(said).map(|(asked, answer)| format!("{asked}\n{answer}")).collect();
        let answers = answers.join("\n\n");
        let titles = body.lines().filter_map(|line| line.strip_prefix("## "));
        let titles: Vec<&str> = titles.map(|line| line.rsplit_once(" (id: ").map_or(line, |(title, _)| title)).filter(|title| *title != "Answer from the user").collect();
        let news = if titles.is_empty() { String::new() } else { format!("News from the team\n{}", titles.join("\n")) };
        Some(format!("{answers}\n\n{news}").trim().to_owned())
    } else {
        None
    }
}

fn end_of(text: &str, most: usize) -> &str {
    &text[text.char_indices().rev().nth(most).map_or(0, |(at, _)| at)..]
}

/// Devin writes names with dots in some places and with dashes in others.
fn same_model(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.to_lowercase().replace(['.', ' '], "-");
    plain(a) == plain(b)
}

/// `owner/name` of a repository that Devin Cloud can reach.
fn repository(remote: &str) -> Option<String> {
    let remote = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    let (host, path) = match remote.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => remote.split_once(':')?,
    };
    let host = host.rsplit('@').next()?;
    let known = ["github.com", "gitlab.com", "bitbucket.org"].contains(&host);
    let safe = path.contains('/') && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b)) && !path.contains("..");
    (known && safe).then(|| path.to_owned())
}

/// Whether a session runs the wanted model, or another effort of it at the same price.
pub(super) fn runs(models: &[ModelEntry], started: &str, wanted: &ModelEntry) -> bool {
    models.iter().find(|entry| same_model(&entry.id, started) || entry.name == started).is_some_and(|is| same_price(is, wanted))
}

fn same_price(a: &ModelEntry, b: &ModelEntry) -> bool {
    (&a.family, a.is_free, a.input_cost, a.output_cost) == (&b.family, b.is_free, b.input_cost, b.output_cost)
}

impl App {
    pub(crate) fn crew(&self, leader: &str) -> Option<&Crew> {
        self.desktop.desks.crews.get(leader)
    }

    /// The leader whose session runs in this folder.
    pub(crate) fn leader_at(&self, folder: &Path) -> Option<&Leader> {
        self.prefs.leaders.iter().find(|leader| leader.office == folder)
    }

    pub(crate) fn leader_tab(&self, leader: &Leader) -> Option<u64> {
        let here = self.chatting && self.folder == leader.office && self.chat.parent.is_none();
        let current = here.then_some(self.chat.tab_id);
        let parked = self.background.iter().find(|tab| tab.chatting && tab.folder == leader.office && tab.chat.parent.is_none());
        current.or_else(|| parked.map(|tab| tab.chat.tab_id))
    }

    pub(crate) fn source_agent(&self, id: &str) -> Result<&agent::AcpAgent, String> {
        self.desktop.acp_agents.iter().find(|a| a.id == id && a.enabled && a.available)
            .ok_or_else(|| format!("{id} is unavailable. Enable it in Settings > App Settings > Agents. No other account was used."))
    }

    pub(crate) fn leader_model_label<'a>(&'a self, leader: &'a Leader) -> &'a str {
        if !leader.source.is_empty() {
            return self.source_agent(&leader.source).map_or(&leader.source, |agent| &agent.name);
        }
        self.catalog.models.iter().find(|m| m.id == leader.model).map_or(&leader.model, |m| &m.name)
    }

    pub(super) fn leader_backend(&self, leader: &Leader) -> Result<Backend, String> {
        if leader.source.is_empty() {
            return self.auth.is_ready().then_some(Backend::Local).ok_or_else(|| "Sign in to Devin or choose a different leader source.".into());
        }
        let agent = self.source_agent(&leader.source)?;
        Ok(Backend::Acp {
            name: agent.name.clone(), cmd: agent.cmd.clone(), args: agent.args.clone(), env: agent.env.clone(),
        })
    }

    /// Like `swarm_session`, with another agent than Devin.
    pub(crate) fn helper_session(&mut self, folder: &Path, title: String, agent: agent::AcpAgent, mode: &str, parent: Option<u64>, session: Option<String>) -> Result<u64, String> {
        let agent::AcpAgent { name, cmd, args, env, .. } = agent;
        let transport = Transport::acp(self.ctx.clone(), folder, &cmd, &args, &env).map_err(|e| format!("Could not start {name}: {e}"))?;
        let mut chat = Chat::new(Backend::Acp { name, cmd, args, env }, session, title);
        chat.desired_mode = mode.to_owned();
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

    /// Settings the leader's program works by.
    pub(crate) fn write_desk(&self, leader: &Leader) {
        let models = team(leader, &self.catalog.models);
        let models: Vec<Value> =
            models.iter().map(|entry| json!({ "id": entry.id, "name": entry.name, "price": price_label(entry) })).collect();
        let helpers = leader.helpers.iter().filter_map(|id| self.source_agent(id).ok());
        let helpers = helpers.map(|agent| json!({ "id": helper_id(&agent.id), "name": agent.name, "price": "configured CLI account or API billing" }));
        let models: Vec<Value> = models.into_iter().chain(helpers).collect();
        let peers = self.prefs.leaders.iter().filter(|other| other.id != leader.id);
        let peers: Vec<Value> = peers
            .map(|other| {
                let names = self.crew(&other.id).map(|crew| crew.projects.iter().take(8).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
                let works = names.filter(|names| !names.is_empty()).map(|names| format!(" Projects: {names}.")).unwrap_or_default();
                json!({ "id": other.id, "name": other.name, "about": format!("{}{works}", other.about) })
            })
            .collect();
        let mut known: Vec<PathBuf> = Vec::new();
        if leader.overpower {
            let seen = self.prefs.recent_folders.iter().chain(self.hub.sessions.iter().map(|session| &session.cwd));
            for folder in seen {
                if known.len() < MOST_KNOWN && !known.contains(folder) && platform::is_project(folder) {
                    known.push(folder.clone());
                }
            }
        }
        write(
            &desk(&leader.id).join("leader.json"),
            &json!({
                "name": leader.name, "about": leader.about, "persona": leader.persona,
                "reach": if leader.overpower { "all" } else { "projects" },
                "root": leader.root, "models": models, "parallel": leader.parallel.clamp(1, 6), "peers": peers, "known": known, "cloud": leader.cloud && cloud::api::configured(),
            }),
        );
    }

    /// Makes a session in a leader's office the leader.
    pub(super) fn dress_leader(&self, chat: &mut Chat, folder: &Path) {
        let Some(leader) = self.leader_at(folder) else { return };
        self.write_desk(leader);
        chat.servers.extend(parts::leader_server("lead", &desk(&leader.id)));
        chat.servers.extend(discord::server(leader));
        chat.desired_model = if leader.source.is_empty() { leader.model.clone() } else { String::new() };
        // The exact catalog ID already includes effort and speed.
        chat.desired_thought.clear();
        chat.desired_speed.clear();
        chat.desired_mode = if leader.source.is_empty() { leader.mode().into() } else { String::new() };
        if chat.folders.is_empty() && !leader.overpower && leader.root.is_dir() {
            chat.folders.push(leader.root.clone());
        }
    }

    /// Saves a leader and prepares its folders. Returns why it cannot be saved.
    pub(crate) fn save_leader(&mut self, mut leader: Leader) -> Result<String, String> {
        leader.name = leader.name.trim().to_owned();
        if leader.name.is_empty() {
            return Err("Give the leader a name.".into());
        }
        if self.prefs.leaders.iter().any(|other| other.id != leader.id && other.name.eq_ignore_ascii_case(&leader.name)) {
            return Err("Another leader has this name. They call each other by name.".into());
        }
        if !leader.source.is_empty() {
            self.source_agent(&leader.source)?;
        } else if leader.model.is_empty() {
            return Err("Choose the model it thinks with.".into());
        }
        if leader.external_only {
            self.source_agent(leader.helper_source("")?)?;
        } else if leader.paid && leader.team.is_empty() {
            return Err("Choose at least one model for the team.".into());
        }
        if let Some(old) = self.prefs.leaders.iter().find(|old| old.id == leader.id) {
            if old.source != leader.source {
                if self.leader_tab(old).is_some() {
                    return Err("Close the leader's chat before changing accounts. The new source starts a fresh session.".into());
                }
                leader.session = None;
            } else {
                leader.session.clone_from(&old.session);
            }
        }
        if characters::find(&leader.character).is_none_or(|known| known.persona != leader.persona.trim()) {
            leader.character.clear();
        }
        if leader.id.is_empty() {
            leader.id = format!("l{:x}", chrono::Utc::now().timestamp_millis());
            let plain: String = leader.name.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
            let plain = if plain.trim().is_empty() { "Leader" } else { plain.trim() };
            leader.office = desk(&leader.id).join(plain);
        }
        for folder in [&leader.office, &leader.root] {
            fs::create_dir_all(folder).map_err(|e| format!("{} could not be created: {e}", folder.display()))?;
        }
        let id = leader.id.clone();
        let old = self.prefs.leaders.iter().position(|other| other.id == id);
        let old_leader = old.map(|i| self.prefs.leaders[i].clone());
        characters::sync_picture(&self.ctx, old_leader.as_ref(), &leader);
        // A running session has read its settings already.
        let stale = old.is_some_and(|i| {
            let old = &self.prefs.leaders[i];
            (&old.name, &old.about, &old.persona, &old.model, old.overpower, old.cloud) != (&leader.name, &leader.about, &leader.persona, &leader.model, leader.overpower, leader.cloud)
        });
        match old {
            Some(i) => {
                // Connecting is kept right away, so the form can be older.
                leader.discord = self.prefs.leaders[i].discord.clone();
                self.prefs.leaders[i] = leader;
            }
            None => self.prefs.leaders.push(leader),
        }
        self.save_prefs();
        for leader in self.prefs.leaders.clone() {
            self.write_desk(&leader);
        }
        let [own, team] = std::mem::take(&mut self.desktop.desks.rules);
        let ruled = leader_desk::save_page(&id, "RULES.md", &own);
        leader_desk::save_page(&id, "CREW.md", &team);
        if stale || old.is_some() && ruled {
            self.restart_leader(&id);
        }
        Ok(id)
    }

    /// Opens the session again, so that it gets the new settings. A turn in progress goes on as it is.
    pub(super) fn restart_leader(&mut self, id: &str) {
        let Some(leader) = self.prefs.leaders.iter().find(|leader| leader.id == id).cloned() else { return };
        let Some(tab) = self.leader_tab(&leader) else { return };
        let busy = self.swarm_tab(tab).is_some_and(|(chat, _)| chat.waiting || !chat.permissions.is_empty());
        if busy {
            self.notice = format!("{} uses the new settings the next time you open its chat.", leader.name);
        } else if self.chat.tab_id == tab {
            self.transport = None;
            let mut chat = std::mem::take(&mut self.chat);
            // The settings decide, and not what the session used before.
            chat.config.model.current.clear();
            chat.config.thought.current.clear();
            chat.config.speed.current.clear();
            chat.config.mode.current.clear();
            self.transport = self.wake(&mut chat, &leader.office);
            self.chat = chat;
        } else {
            self.background.retain(|other| other.chat.tab_id != tab);
        }
    }

    /// The leader goes. Its projects and the sessions of its team stay.
    pub(crate) fn delete_leader(&mut self, id: &str) {
        let Some(at) = self.prefs.leaders.iter().position(|leader| leader.id == id) else { return };
        let leader = self.prefs.leaders[at].clone();
        if self.crew(id).is_some_and(|crew| crew.active() > 0) {
            self.notice = format!("The team of {} is still working. Stop it first.", leader.name);
            return;
        }
        let sure = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(format!("Delete {}?", leader.name))
            .set_description("Its character, its list of work and its settings are deleted. Projects and sessions stay on this computer.")
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes;
        if !sure {
            return;
        }
        if let Some(tab) = self.leader_tab(&leader) {
            self.background.retain(|other| other.chat.tab_id != tab);
            if self.chat.tab_id == tab {
                self.clear_chat();
            }
        }
        self.discord_unlink(id);
        self.prefs.leaders.remove(at);
        self.desktop.desks.crews.remove(id);
        self.save_prefs();
        let _ = fs::remove_dir_all(desk(id));
        for leader in self.prefs.leaders.clone() {
            self.write_desk(&leader);
        }
    }

    pub(crate) fn open_leader(&mut self, id: &str, anew: bool) {
        let Some(leader) = self.prefs.leaders.iter().find(|leader| leader.id == id).cloned() else { return };
        let backend = match self.leader_backend(&leader) {
            Ok(backend) => backend,
            Err(error) => { self.notice = error; return; }
        };
        if !anew && let Some(tab) = self.leader_tab(&leader) {
            self.jump_to_tab(tab);
            self.goto_view(View::Sessions);
            return;
        }
        if let Err(error) = fs::create_dir_all(&leader.office) {
            self.notice = error.to_string();
            return;
        }
        self.write_desk(&leader);
        match leader.session.clone().filter(|_| !anew) {
            Some(session) if leader.source.is_empty() => self.open_saved(Selection::Remote(session), leader.office, leader.name),
            session => {
                self.park_chat();
                self.set_folder(leader.office.clone());
                self.selected = None;
                match self.prepare_session(backend, session, leader.name) {
                    Ok((chat, transport)) => self.activate_session(chat, transport),
                    Err(error) => self.notice = error,
                }
            }
        }
        self.goto_view(View::Sessions);
        self.focus_prompt = true;
    }

    pub(crate) fn open_job(&mut self, leader: &str, id: &str) {
        let Some(job) = self.crew(leader).and_then(|crew| crew.jobs.iter().find(|job| job.work.id == id)) else { return };
        let (tab, session, folder, title) = (job.tab, job.status.session.clone(), job.folder.clone(), job.work.title.clone());
        let sky = job.status.cloud.clone();
        if let Some(id) = sky {
            self.open_saved(Selection::Cloud(id), PathBuf::from("/"), title);
            self.goto_view(View::Sessions);
        } else if self.swarm_tab(tab).is_some() {
            self.jump_to_tab(tab);
            self.goto_view(View::Sessions);
        } else if let Some(session) = session {
            if !job.saved_source().is_empty() {
                let source = job.saved_source().to_owned();
                let answer = job.work.leader.clone();
                let staff = if answer.is_empty() { leader } else { &answer };
                if !self.prefs.leaders.iter().any(|l| l.id == staff && l.helpers.contains(&source)) {
                    self.notice = "Enable this session's original helper first.".into();
                    return;
                }
                let opened = self.source_agent(&source).cloned().and_then(|agent| {
                    self.helper_session(&folder, title, agent, "", None, Some(session))
                });
                match opened {
                    Ok(tab) => {
                        self.dress_answer(&answer, tab);
                        self.jump_to_tab(tab);
                    }
                    Err(error) => { self.notice = error; return; }
                }
            } else {
                self.open_saved(Selection::Remote(session), folder, title);
            }
            self.goto_view(View::Sessions);
        } else {
            self.notice = "This work has no session yet.".into();
        }
    }

    /// Answers what a member asked, without opening its session.
    pub(crate) fn answer_member(&mut self, tab: u64, yes: bool) {
        let (chat, transport) = if self.chat.tab_id == tab {
            (&mut self.chat, &self.transport)
        } else if let Some(tab) = self.background.iter_mut().find(|other| other.chat.tab_id == tab) {
            (&mut tab.chat, &tab.transport)
        } else {
            return;
        };
        let Some(request) = chat.permissions.first() else { return };
        let choice = permission_card::simple_answer(&request["params"]["options"], yes);
        if yes && choice.is_none() {
            self.notice = "Open the session to answer this one.".into();
            return;
        }
        if let Some(transport) = transport {
            let reply = chat.answer(choice.as_deref());
            transport.send(reply);
        }
    }

    /// Members report to their leader, so the user is not told when one finishes.
    pub(super) fn member_tabs(&self) -> Vec<u64> {
        let crews = self.desktop.desks.crews.values();
        crews.flat_map(|crew| crew.jobs.iter().map(|job| job.tab)).chain(self.group_tabs()).filter(|tab| *tab != 0).collect()
    }

    /// Keeps the user's answer. The leader gets it when it has time.
    pub(crate) fn answer_leader(&mut self, leader: &str, question: Question, answer: String) {
        self.desktop.desks.replies.remove(&question.id);
        // The id names a file.
        if question.id.is_empty() || !question.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return;
        }
        let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let kept = Answer { id: question.id.clone(), question: one_line(&question.text), answer: one_line(&answer), told: false };
        write(&desk(leader).join("answers").join(format!("{}.json", question.id)), &kept);
        if let Some(crew) = self.desktop.desks.crews.get_mut(leader) {
            crew.questions.retain(|other| other.id != question.id);
        }
        self.desktop.desks.looked = None;
    }

    pub(crate) fn add_leader_project(&mut self, id: &str) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else { return };
        let name = model_picker::folder_name(&folder);
        let at = chrono::Utc::now().timestamp_micros();
        let project = json!({ "id": format!("added-{at}"), "name": name, "path": folder, "about": "", "made": false, "at_ns": at * 1000 });
        if self.crew(id).is_some_and(|crew| crew.projects.iter().any(|known| known.path == folder)) {
            self.notice = format!("{name} is already there.");
            return;
        }
        write(&desk(id).join("projects").join(format!("added-{at}.json")), &project);
        self.desktop.desks.looked = None;
    }

    pub(crate) fn unlearn(&mut self, leader: &str, id: &str) {
        if id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            let _ = fs::remove_file(desk(leader).join("character").join(format!("{id}.json")));
            self.desktop.desks.looked = None;
        }
    }

    pub(crate) fn stop_team(&mut self, leader: &str) {
        let Some(mut crew) = self.desktop.desks.crews.remove(leader) else { return };
        for i in 0..crew.jobs.len() {
            self.stop_job(&mut crew.jobs[i]);
        }
        crew.save(&desk(leader));
        self.desktop.desks.crews.insert(leader.to_owned(), crew);
    }

    fn stop_job(&mut self, job: &mut Job) {
        if job.status.state.ended() {
            return;
        }
        if let Some(id) = job.status.cloud.clone() {
            let org = self.cloud.snap.billing.org_id.clone();
            std::thread::spawn(move || cloud::api::Access::load(&org).and_then(|access| access.sleep(&id)));
        } else if job.status.state.running() {
            self.cancel_tab(job.tab);
        }
        job.end(State::Stopped, "It was stopped", String::new());
        job.status.told = true;
    }

    /// Leaders and members at work must not be put to sleep.
    pub(crate) fn leader_tabs(&self) -> Vec<u64> {
        let mut out = Vec::new();
        for leader in &self.prefs.leaders {
            let Some(crew) = self.crew(&leader.id).filter(|crew| crew.open()) else { continue };
            out.extend(self.leader_tab(leader));
            out.extend(crew.jobs.iter().filter(|job| job.status.state.running()).map(|job| job.tab));
        }
        out
    }

    pub(crate) fn poll_leaders(&mut self) {
        if self.prefs.leaders.is_empty() || parts::program().is_none() {
            return;
        }
        if self.desktop.desks.looked.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return;
        }
        self.desktop.desks.looked = Some(Instant::now());
        let mut more = false;
        for at in 0..self.prefs.leaders.len() {
            let leader = self.prefs.leaders[at].clone();
            let tab = self.leader_tab(&leader);
            let mut crew = self.desktop.desks.crews.remove(&leader.id).unwrap_or_default();
            if !crew.loaded || tab.is_some() || crew.open() || self.view == View::Leaders {
                self.crew_step(&leader, &mut crew, tab);
                more |= crew.open() || tab.is_some_and(|tab| self.swarm_tab(tab).is_some_and(|(chat, _)| chat.waiting));
            }
            self.desktop.desks.crews.insert(leader.id, crew);
        }
        if more {
            self.ctx.request_repaint_after(LOOK_EVERY);
        }
    }

    fn crew_step(&mut self, leader: &Leader, crew: &mut Crew, tab: Option<u64>) {
        let dir = desk(&leader.id);
        let known: Vec<String> = crew.questions.iter().map(|question| question.id.clone()).collect();
        let first = !crew.loaded;
        crew.refresh(&dir);
        if let Some(new) = crew.questions.iter().find(|question| !first && !known.contains(&question.id))
        {
            if self.desktop.focus.quiet {
                self.desktop.focus.leaders.insert(leader.id.clone());
            } else if self.prefs.desktop.system_alerts && !self.ctx.input(|input| input.focused) {
                platform::notify(&format!("{} needs you", leader.name), &new.text, self.prefs.desktop.alert_sound);
            }
        }
        // The newest conversation with the leader is the one that goes on.
        let session = tab.and_then(|tab| self.swarm_tab(tab)).filter(|(chat, _)| chat.items.iter().any(|item| matches!(item, ChatItem::User(_)))).and_then(|(chat, _)| chat.id.clone());
        if let Some(session) = session
            && leader.session.as_ref() != Some(&session)
        {
            if leader.source.is_empty() {
                self.hub.rename_session(&session, &leader.name);
            }
            if let Some(leader) = self.prefs.leaders.iter_mut().find(|other| other.id == leader.id) {
                leader.session = Some(session);
            }
            self.save_prefs();
        }
        for (path, ask) in read::<Ask>(&dir.join("asks")) {
            let Some(i) = crew.jobs.iter().position(|job| job.work.id == ask.work) else { continue };
            let job = &mut crew.jobs[i];
            let Some(key) = path.file_name().and_then(|s| s.to_str()) else { continue };
            if !job.status.received.iter().any(|old| old == key) {
                if ask.kind == "stop" {
                    self.stop_job(job);
                } else {
                    job.queue_instruction(ask.text);
                }
                job.status.received.push(key.to_owned());
            }
            if job.checkpoint(&dir) {
                let _ = fs::remove_file(path);
            }
        }
        for i in 0..crew.jobs.len() {
            let previous = crew.jobs[i].state();
            self.job_step(leader, &mut crew.jobs[i]);
            if previous != State::Review && crew.jobs[i].state() == State::Review {
                if self.desktop.focus.quiet {
                    self.desktop.focus.jobs.insert((leader.id.clone(), crew.jobs[i].work.id.clone()));
                } else if self.prefs.desktop.system_alerts && !self.ctx.input(|i| i.focused) {
                    platform::notify("Ready for review", crew.jobs[i].title(), self.prefs.desktop.alert_sound);
                }
            }
            self.count_cost(&mut crew.jobs[i]);
        }
        let over = crew.over(leader);
        for job in &mut crew.jobs {
            if over && matches!(job.state(), State::Working | State::Starting) && !job.in_cloud() {
                self.cancel_tab(job.tab);
                self.swarm_close(job.tab);
                job.status.state = State::Paused;
                job.status.note = LIMIT.into();
            } else if !over && job.status.state == State::Paused && job.status.note == LIMIT {
                job.queue_instruction(GO_ON.into());
            }
        }
        // Keep dependents queued: a human may recover the prerequisite later.
        for i in 0..crew.jobs.len() {
            if crew.jobs[i].state() == State::Waiting {
                let unmet = crew.jobs[i].work.after.iter().find(|id| {
                    !crew.jobs.iter().any(|other| other.work.id == **id && other.state() == State::Done)
                });
                let reason = unmet.map(|id| format!("Waiting for {id}")).unwrap_or_default();
                crew.jobs[i].status.note = if over { LIMIT.to_owned() } else { reason };
            }
        }
        crew.save(&dir);
        if !over {
            for i in crew.startable(leader.parallel.clamp(1, 6)) {
                if self.reserved_elsewhere(&crew.jobs[i]) {
                    crew.jobs[i].status.note = "Files reserved by another leader".into();
                } else {
                    self.start_job(leader, crew, i);
                }
            }
        }
        crew.save(&dir);
        if let Some(tab) = tab && !crew.jobs.iter().any(|job| job.runtime.save_error) {
            self.bring_news(crew, tab, &dir);
        }
        crew.save(&dir);
    }

    /// Looks up now and then what the work has cost, and once more when it ends.
    fn count_cost(&self, job: &mut Job) {
        if !job.status.source.is_empty() || job.work.model.starts_with("agent:") {
            return;
        }
        let due = match job.ended {
            Some(ended) => job.counted.is_none_or(|at| at < ended),
            None => job.status.state == State::Working && job.counted.is_none_or(|at| at.elapsed() > COUNT_EVERY),
        };
        if !due {
            return;
        }
        job.counted = Some(Instant::now());
        let model = self.catalog.models.iter().find(|entry| entry.name == job.status.model);
        if let (Some(model), Some(session)) = (model, &job.status.session)
            && let Some(cost) = leader_desk::spent(session, model)
        {
            job.status.cost = cost;
        }
    }

    /// Asks Devin Cloud in the background.
    fn ask_sky(&self, job: &mut Job, ask: impl FnOnce(cloud::api::Access) -> Sky + Send + 'static, lost: fn(String) -> Sky) {
        let (tx, rx) = mpsc::channel();
        let (ctx, org) = (self.ctx.clone(), self.cloud.snap.billing.org_id.clone());
        job.sky = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(cloud::api::Access::load(&org).map_or_else(lost, ask));
            ctx.request_repaint();
        });
    }

    fn start_in_cloud(&mut self, leader: &Leader, project: &Project, job: &mut Job) {
        if !leader.cloud || !cloud::api::configured() {
            return job.end(State::Failed, "Devin Cloud is not turned on for this leader, or you are not signed in to it", String::new());
        }
        let prompt = work_prompt(&leader.name, &job.work, project, &leader_desk::page(&leader.id, "CREW.md"));
        let prompt = format!("{prompt}\n- You work in the cloud, on a fresh copy of the repository. Put your changes on a new branch and open a pull request.{}\n{}",
            job.runtime.context, job.status.pending.as_deref().unwrap_or_default());
        let (title, folder, limit) = (job.work.title.clone(), project.path.clone(), leader.cloud_limit.max(1));
        job.folder = project.path.clone();
        job.status.model = "Devin Cloud".into();
        job.status.state = State::Starting;
        job.status.note.clear();
        job.since = Some(Instant::now());
        if !job.checkpoint(&desk(&leader.id)) {
            job.status.state = State::Waiting;
            return;
        }
        job.status.pending = None;
        self.ask_sky(job, move |access| {
            let remote = git(&folder, &["remote", "get-url", "origin"]).unwrap_or_default();
            let repo = repository(&remote);
            // Without a repository it would start on an empty machine and guess.
            Sky::Started(match repo {
                Some(repo) => access.start_work(&title, &prompt, Some(&repo), limit),
                None => Err("The project has no repository on GitHub or GitLab, so the cloud cannot see it. Push it first, or work on this computer.".into()),
            })
        }, |error| Sky::Started(Err(error)));
    }

    fn sky_step(&mut self, job: &mut Job) {
        if let Some(sky) = job.sky.as_ref().and_then(|rx| rx.try_recv().ok()) {
            job.sky = None;
            job.looked = Some(Instant::now());
            match sky {
                Sky::Started(Ok(id)) => {
                    (job.status.cloud, job.status.state) = (Some(id), State::Working);
                    self.cloud.refresh(self.ctx.clone());
                }
                Sky::Started(Err(error)) | Sky::Told(Err(error)) => return job.end(State::Failed, &error, String::new()),
                Sky::Told(Ok(())) => job.status.state = State::Working,
                // The network can be away for a moment. The next look tries again.
                Sky::Seen(Err(error)) => job.status.note = error,
                Sky::Seen(Ok(seen)) if seen.running => job.status.note = seen.note,
                // It has not taken the new message yet.
                Sky::Seen(Ok(seen)) if !seen.failed && seen.said.is_empty() && job.since.is_some_and(|at| at.elapsed() < Duration::from_secs(180)) => {}
                Sky::Seen(Ok(seen)) => {
                    let mut report = end_of(&seen.said, LONGEST_REPORT).to_owned();
                    if !seen.pull_request.is_empty() {
                        report.push_str(&format!("\n\nPull request: {}", seen.pull_request));
                    }
                    let state = if seen.failed || report.trim().is_empty() { State::Failed }
                        else if job.status.pending.is_some() { State::Waiting } else { State::Review };
                    return job.end(state, &seen.note, report);
                }
            }
        }
        if job.sky.is_none() && job.status.state == State::Working && job.looked.is_none_or(|at| at.elapsed() > SKY_EVERY) {
            let Some(id) = job.status.cloud.clone() else { return };
            let asked = job.status.asked;
            self.ask_sky(job, move |access| Sky::Seen(access.look(&id, asked)), |error| Sky::Seen(Err(error)));
        }
    }

    fn start_job(&mut self, leader: &Leader, crew: &mut Crew, i: usize) {
        crew.jobs[i].runtime.context = crew.dependency_context(i);
        if let Some(text) = crew.jobs[i].status.pending.clone() {
            let job = &mut crew.jobs[i];
            if job.status.session.is_some() || job.status.cloud.is_some() {
                job.status.state = State::Paused;
                self.tell_member(leader, job, text);
                return;
            }
        }
        if crew.jobs[i].in_cloud() {
            let project = crew.projects.iter().find(|project| project.id == crew.jobs[i].work.project).cloned().unwrap_or_default();
            return self.start_in_cloud(leader, &project, &mut crew.jobs[i]);
        }
        let job = &mut crew.jobs[i];
        let other = self.prefs.leaders.iter().find(|other| other.id == job.work.leader).cloned();
        let asks = !job.work.leader.is_empty();
        // A leader that answers another one does it on what its team costs, not on its own model.
        let staff = other.as_ref().unwrap_or(leader);
        if asks && other.is_none() {
            job.end(State::Failed, "That leader does not exist any more", String::new());
            return;
        }
        let folder = other.as_ref().map_or_else(|| job.folder.clone(), |other| {
            // The session list shows this name.
            other.office.with_file_name(format!("{} answers", model_picker::folder_name(&other.office)))
        });
        if asks {
            let _ = fs::create_dir_all(&folder);
        }
        if !folder.is_dir() {
            job.end(State::Failed, "The project's folder is not there any more", String::new());
            return;
        }
        let saved = if !job.status.source.is_empty() { Some(helper_id(&job.status.source)) }
            else if !job.status.model.is_empty() {
                let Some(model) = self.catalog.models.iter().find(|m| m.name == job.status.model) else {
                    return job.end(State::Failed, "The original model is unavailable. No other source was used.", String::new());
                };
                Some(model.id.clone())
            } else { None };
        let requested = saved.as_deref().unwrap_or(if asks { "" } else { job.work.model.as_str() });
        let source = match staff.helper_source(requested) {
            Ok(source) => source,
            Err(error) => return job.end(State::Failed, &error, String::new()),
        };
        let parent = self.leader_tab(leader);
        if job.isolated() && (job.status.base.is_none() || !job.folder.join(".git").exists()) {
            return job.end(State::Paused, "Inspect the interrupted worktree before resuming", String::new());
        }
        if !asks && leader.isolate_jobs && job.status.tree.is_none() {
            job.prepare_tree(&leader.id);
            return;
        }
        let (opened, name) = if !source.is_empty() {
            let agent = match self.source_agent(source).cloned() {
                Ok(agent) => agent,
                Err(error) => return job.end(State::Failed, &error, String::new()),
            };
            let name = agent.name.clone();
            let mode = if asks { "" } else if leader.overpower { "bypass" } else { "accept-edits" };
            (self.helper_session(&folder, job.work.title.clone(), agent, mode, parent, None), name)
        } else {
            if !self.auth.is_ready() || self.catalog.models.is_empty() {
                job.status.note = "Waiting for Devin sign-in and models".into();
                return;
            }
            let models = team(staff, &self.catalog.models);
            let wanted = if requested.is_empty() { models.first().copied() } else { models.into_iter().find(|entry| entry.id == requested) };
            let Some(model) = wanted.cloned() else {
                return job.end(State::Failed, "The requested Devin model is unavailable. No other source was used.", String::new());
            };
            let project = crew.projects.iter().find(|project| project.id == job.work.project);
            if project.is_some_and(|project| project.made) && !folder.join(".git").exists() {
                let _ = git(&folder, &["init", "-q"]);
            }
            if !asks {
                make_light(&folder);
            }
            let mode = if asks { "smart" } else { leader.mode() };
            (self.swarm_session(&folder, job.work.title.clone(), &model.id, mode, parent, None), model.name)
        };
        match opened {
            Ok(tab) => {
                self.dress_answer(&job.work.leader, tab);
                job.folder = folder;
                job.tab = tab;
                job.since = Some(Instant::now());
                job.runtime.last_change = Some(Instant::now());
                job.status.state = State::Starting;
                job.status.model = name;
                job.status.source = source.to_owned();
                job.status.note.clear();
            }
            Err(error) => job.end(State::Failed, &error, String::new()),
        }
    }

    /// Gives a session the knowledge of a leader, to answer for it.
    fn dress_answer(&mut self, leader: &str, tab: u64) {
        let Some(leader) = self.prefs.leaders.iter().find(|other| other.id == leader).cloned() else { return };
        self.write_desk(&leader);
        if let Some(tab) = self.background.iter_mut().find(|open| open.chat.tab_id == tab) {
            tab.chat.servers.extend(parts::leader_server("answer", &desk(&leader.id)));
            tab.chat.folders.push(leader.root);
        }
    }

    /// Passes on what the leader says, to a session that runs or to one that has to be opened again.
    fn tell_member(&mut self, leader: &Leader, job: &mut Job, text: String) {
        let staff = if job.work.leader.is_empty() {
            Some(leader)
        } else {
            self.prefs.leaders.iter().find(|other| other.id == job.work.leader)
        };
        if job.status.session.is_some()
            && !job.in_cloud()
            && !staff.is_some_and(|staff| {
                if job.saved_source().is_empty() {
                    !staff.external_only
                } else {
                    staff.helpers.iter().any(|id| id == job.saved_source())
                }
            })
        {
            return job.end(
                State::Failed,
                "Original helper source is disabled. Nothing was sent.",
                String::new(),
            );
        }
        if let Some(id) = job.status.cloud.clone() {
            if !leader.cloud || !cloud::api::configured() {
                return job.end(State::Failed, "Enable the original Cloud account first.", String::new());
            }
            job.status.asked = chrono::Utc::now().timestamp();
            job.status.state = State::Starting;
            job.status.note.clear();
            job.status.pending = None;
            if !job.checkpoint(&desk(&leader.id)) {
                job.status.pending = Some(text);
                job.status.state = State::Paused;
                return;
            }
            (job.since, job.ended) = (Some(Instant::now()), None);
            return self.ask_sky(
                job,
                move |access| Sky::Told(access.tell(&id, &text)),
                |error| Sky::Told(Err(error)),
            );
        }
        let open = self
            .swarm_tab(job.tab)
            .is_some_and(|(chat, connected)| connected && chat.connected && !chat.waiting);
        if !open {
            let Some(session) = job.status.session.clone() else {
                job.status.state = State::Waiting;
                return;
            };
            let id = self
                .catalog
                .models
                .iter()
                .find(|entry| entry.name == job.status.model)
                .map(|entry| entry.id.clone());
            let parent = self.leader_tab(leader);
            let title = job.work.title.clone();
            let opened = if !job.saved_source().is_empty() {
                self.source_agent(job.saved_source())
                    .cloned()
                    .and_then(|agent| self.helper_session(&job.folder, title, agent, "", parent, Some(session)))
            } else if let Some(id) = id {
                self.swarm_session(&job.folder, title, &id, leader.mode(), parent, Some(session))
            } else {
                Err("The original Devin model is unavailable.".into())
            };
            match opened {
                Ok(tab) => {
                    job.tab = tab;
                    self.dress_answer(&job.work.leader, tab);
                }
                Err(error) => return job.end(State::Failed, &error, String::new()),
            }
        }
        job.ended = None;
        job.status.state = State::Starting;
        job.status.note.clear();
        job.since = Some(Instant::now());
        job.runtime.last_change = job.since;
    }

    fn job_step(&mut self, leader: &Leader, job: &mut Job) {
        if job.poll_operation() { return; }
        if matches!(job.state(), State::Starting | State::Working) && !job.in_cloud() {
            job.observe(self.swarm_tab(job.tab).map(|(chat, _)| chat));
        }
        if job.in_cloud() {
            if job.status.state.running() {
                self.sky_step(job);
            }
            return;
        }
        match job.status.state {
            State::Starting => self.begin_job(leader, job),
            State::Working => {
                let (chat, connected) = self.swarm_tab(job.tab).unzip();
                let needs_you = chat.is_some_and(|chat| !chat.permissions.is_empty());
                let session = chat.and_then(|chat| chat.id.clone()).filter(|id| job.status.session.as_ref() != Some(id));
                let end = turn(chat, connected.unwrap_or(false));
                let edits = end.is_some() && chat.is_some_and(|c| c.items.iter().any(|item| matches!(item,
                    ChatItem::Tool(t) if t.file.is_some() || matches!(t.kind.as_str(), "edit" | "delete" | "move" | "execute"))));
                if let Some(id) = session {
                    self.hub.rename_session(&id, &job.work.title);
                    job.status.session = Some(id);
                }
                job.status.note = if needs_you { "Needs your permission".into() }
                    else if job.stalled() { "No activity for 10 minutes. Inspect before retrying.".into() }
                    else { String::new() };
                match end {
                    None => {}
                    Some(Ok(reply)) => {
                        let review = job.work.leader.is_empty() && (leader.review_all || edits || !job.work.files.is_empty() || job.status.tree.is_some());
                        if reply.trim().is_empty() {
                            job.end(State::Failed, "No completion report received", String::new());
                        } else {
                            job.end(if review { State::Review } else { State::Done }, "", end_of(&reply, LONGEST_REPORT).to_owned());
                        }
                        self.leave_job(job);
                        if job.status.pending.is_some() && job.state() != State::Failed {
                            job.status.state = State::Waiting;
                        } else if job.state() == State::Review {
                            job.check(leader, self.desktop.focus.quiet);
                        }
                    }
                    Some(Err(error)) if passing(&error) && !leader.no_retries && job.status.retries < 2 => {
                        job.status.retries += 1;
                        if job.checkpoint(&desk(&leader.id)) {
                            self.swarm_send(job.tab, GO_ON.into());
                        } else {
                            job.status.state = State::Paused;
                        }
                    }
                    Some(Err(error)) if error == "Stopped by you" => {
                        job.end(State::Stopped, "The user stopped it", String::new());
                        self.leave_job(job);
                    }
                    Some(Err(error)) => {
                        job.end(State::Failed, &error, String::new());
                        self.leave_job(job);
                    }
                }
            }
            _ => {}
        }
    }

    fn leave_job(&mut self, job: &Job) {
        self.swarm_close(job.tab);
        if job.work.leader.is_empty() && job.saved_source().is_empty() {
            drop_light(&job.folder);
        }
    }

    /// Sends the task once the session is up and really runs the model it should.
    fn begin_job(&mut self, leader: &Leader, job: &mut Job) {
        let Some((chat, connected)) = self.swarm_tab(job.tab) else {
            return job.end(State::Failed, "Its tab was closed", String::new());
        };
        if !connected {
            return job.end(State::Failed, "The agent did not start", String::new());
        }
        if chat.auth_needed {
            job.status.note = "Open it to sign in".into();
            return;
        }
        if !chat.connected || chat.waiting {
            return;
        }
        let helper = matches!(chat.backend, Backend::Acp { .. });
        let (model, speed) = (chat.config.model.current.clone(), chat.config.speed.current.to_lowercase());
        let entry = self.catalog.models.iter().find(|entry| same_model(&entry.id, &model) || entry.name == model);
        let wanted = self.catalog.models.iter().find(|entry| entry.name == job.status.model);
        // Devin can pick another effort. That is fine at the same price.
        let right = helper || entry.zip(wanted).is_some_and(|(is, wanted)| {
            let boosted = paid(&speed) || speed == "fast";
            same_price(is, wanted) && (!boosted || explicitly_boosted(wanted, &speed))
        });
        if let Some(entry) = entry.filter(|_| right && !helper) {
            job.status.model = entry.name.clone();
        } else if !right {
            self.swarm_close(job.tab);
            let note = format!("Devin started {model} instead of {}, so nothing was sent", job.status.model);
            return job.end(State::Failed, &note, String::new());
        }
        let resuming = job.status.session.is_some();
        let prompt = if resuming && job.status.pending.is_some() {
            job.status.pending.clone().unwrap_or_default()
        } else if job.work.leader.is_empty() {
            let crew = desk(&leader.id).join("projects").join(format!("{}.json", job.work.project));
            let project = fs::read(crew).ok().and_then(|raw| serde_json::from_slice::<Project>(&raw).ok()).unwrap_or_default();
            work_prompt(&leader.name, &job.work, &project, &leader_desk::page(&leader.id, "CREW.md"))
        } else {
            let other = self.prefs.leaders.iter().find(|other| other.id == job.work.leader);
            let last = other
                .and_then(|other| self.leader_tab(other))
                .and_then(|tab| self.swarm_tab(tab))
                .map(|(chat, _)| last_reply(chat))
                .unwrap_or_default();
            ask_prompt(&leader.name, &job.work.task, end_of(&last, 1_500))
        };
        let mut prompt = format!("{prompt}{}", job.runtime.context);
        if let Some(addition) = job.status.pending.as_ref().filter(|_| !resuming) {
            prompt.push_str(&format!("\n\nFollow-up: {addition}"));
        }
        job.status.session = chat.id.clone().or_else(|| job.status.session.clone());
        let pending = job.status.pending.take();
        job.status.state = State::Working;
        if !job.checkpoint(&desk(&leader.id)) {
            job.status.state = State::Paused;
            job.status.pending = pending;
            return;
        }
        self.swarm_send(job.tab, prompt);
    }

    /// Gives finished work to the leader when it has time.
    fn bring_news(&mut self, crew: &mut Crew, tab: u64, dir: &Path) {
        let fresh: Vec<usize> =
            (0..crew.jobs.len()).filter(|i| crew.jobs[*i].status.state.ended() && !crew.jobs[*i].status.told).take(6).collect();
        let ready = self.swarm_tab(tab).is_some_and(|(chat, connected)| {
            connected && chat.connected && !chat.waiting && chat.permissions.is_empty() && chat.queue.is_empty() && !chat.stopped
        });
        if fresh.is_empty() && crew.news.is_empty() || !ready {
            return;
        }
        let recent = |i: &usize| crew.jobs[*i].status.state == State::Done && crew.jobs[*i].ended.is_some_and(|at| at.elapsed() < HOLD);
        if crew.news.is_empty() && crew.active() > 0 && fresh.iter().all(recent) {
            return;
        }
        let answers = std::mem::take(&mut crew.news);
        let prompt = report_prompt(&fresh.iter().map(|i| &crew.jobs[*i]).collect::<Vec<_>>(), &answers);
        for mut answer in answers {
            answer.told = true;
            write(&dir.join("answers").join(format!("{}.json", answer.id)), &answer);
        }
        self.swarm_send(tab, prompt);
        for i in fresh {
            crew.jobs[i].status.told = true;
        }
    }

    /// The members at work for the open session, for the otters above the prompt.
    pub(crate) fn leader_helpers(&self) -> Vec<crate::mascot::Helper> {
        let crew = self.leader_at(&self.folder).filter(|_| self.chatting).and_then(|leader| self.crew(&leader.id));
        let jobs = crew.into_iter().flat_map(|crew| crew.jobs.iter().filter(|job| job.status.state.running()));
        jobs.map(|job| crate::mascot::Helper { id: job.work.id.clone(), name: job.work.title.clone() }).collect()
    }
}

pub(crate) fn job_id(job: &Job) -> &str {
    &job.work.id
}

pub(crate) fn job_seconds(job: &Job) -> Option<u64> {
    job.since.filter(|_| job.status.state.running()).map(|since| since.elapsed().as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
Available models (9 families)

SWE-2.1 (swe-2.1)
  swe-2-1-medium            SWE-2.1 Medium            [262K context, Free]
  swe-2-1-medium-lightning  SWE-2.1 Ultrafast Medium  [262K context, $5 / 1M Input · $0.5 / 1M Cached input · $25 / 1M Output]
GPT-6.3 Astra (gpt-6.3-astra)
  gpt-6-3-astra-medium  GPT-6.3 Astra Medium  [1M context, $8 / 1M Input · $0.8 / 1M Cached input · $40 / 1M Output]
  gpt-6-3-astra-high    GPT-6.3 Astra High    [1M context, $8 / 1M Input · $0.8 / 1M Cached input · $40 / 1M Output]
GPT-6 Astra (gpt-6-astra)
  gpt-6-astra-high  GPT-6 Astra High  [1M context, $10 / 1M Input · $1 / 1M Cached input · $50 / 1M Output]
GPT-5.5 (gpt-5.5)
  gpt-5-5-high  GPT-5.5 High  [1M context, $5 / 1M Input · $0.5 / 1M Cached input · $30 / 1M Output]
Claude Opus 5.6 (claude-opus-5.6)
  claude-opus-5-6-high-fast  Claude Opus 5.6 High Fast  [1M context, $8 / 1M Input · $40 / 1M Output]
  claude-opus-5-6-high       Claude Opus 5.6 High       [1M context, $4 / 1M Input · $20 / 1M Output]
Claude Opus 4.8 (claude-opus-4.8)
  claude-opus-4-8-high  Claude Opus 4.8 High  [1M context, $5 / 1M Input · $25 / 1M Output]
DeepSeek V4 Flash (deepseek-v4-flash)
  deepseek-v4-flash-high  DeepSeek V4 Flash High  [1M context, $0.14 / 1M Input · $0.28 / 1M Output]
DeepSeek V4.1 Flash 1214 (deepseek-v4.1-flash-1214)
  deepseek-v4-1-flash-1214-high  DeepSeek V4.1 Flash 1214 High  [1M context, $0.3 / 1M Input · $1.2 / 1M Output]
GLM-5.3 Flash (glm-5.3-flash)
  glm-5-3-flash-high  GLM-5.3 Flash High  [200K context, $0.15 / 1M Input · $0.5 / 1M Output]
";

    #[test]
    fn quota_routes_preserve_old_leaders_and_never_substitute_devin() {
        let mut leader: Leader = serde_json::from_str(r#"{"model":"swe-2-1-medium","helpers":["codex-acp","gemini"]}"#).unwrap();
        assert_eq!(leader.source, "");
        assert_eq!(leader.helper_source("").unwrap(), "");
        assert_eq!(leader.helper_source("agent:gemini").unwrap(), "gemini");
        assert!(leader.helper_source("agent:removed").is_err());
        leader.source = "claude".into();
        leader.external_only = true;
        let mut saved: Leader = serde_json::from_slice(&serde_json::to_vec(&leader).unwrap()).unwrap();
        assert_eq!(saved.source, "claude");
        assert!(team(&saved, &agent::parse_models_list(LIST)).is_empty());
        assert!(saved.helper_source("swe-2-1-medium").is_err());
        assert_eq!(saved.helper_source("").unwrap(), "codex-acp");
        saved.helpers.clear();
        assert!(saved.helper_source("").is_err());
    }

    #[test]
    fn leaders_get_the_strongest_models_and_teams_the_cheap_ones() {
        let models = agent::parse_models_list(LIST);
        let ids = |list: Vec<&ModelEntry>| list.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(frontier(&models)), ["gpt-6-3-astra-high", "claude-opus-5-6-high"]);
        assert_eq!(ids(cheap(&models)), ["deepseek-v4-1-flash-1214-high", "glm-5-3-flash-high"]);
        let find = |id: &str| models.iter().find(|entry| entry.id == id).unwrap();
        assert!(same_price(find("gpt-6-3-astra-medium"), find("gpt-6-3-astra-high")));
        assert!(!same_price(find("swe-2-1-medium"), find("swe-2-1-medium-lightning")));
        assert!(!same_price(find("claude-opus-5-6-high"), find("claude-opus-5-6-high-fast")));
        assert_eq!(usual_team(&models), ["deepseek-v4-1-flash-1214-high", "glm-5-3-flash-high"]);
        assert_eq!(ids(team(&Leader::default(), &models)), ["swe-2-1-medium"]);
        let paid = Leader { paid: true, team: vec!["glm-5-3-flash-high".into(), "gpt-6-3-astra-high".into()], ..Default::default() };
        assert_eq!(ids(team(&paid, &models)), ["glm-5-3-flash-high", "gpt-6-3-astra-high"], "the user chooses, also the order");
        assert!(explicitly_boosted(find("swe-2-1-medium-lightning"), "ultrafast"));
        assert!(explicitly_boosted(find("claude-opus-5-6-high-fast"), "fast"));
        assert!(!explicitly_boosted(find("swe-2-1-medium"), "ultrafast"));
        assert!(!explicitly_boosted(find("claude-opus-5-6-high"), "fast"));
    }

    fn job(id: &str, project: &str, files: &[&str], after: &[&str], state: State) -> Job {
        let own = |list: &[&str]| list.iter().map(|text| (*text).to_owned()).collect();
        Job {
            work: Work { id: id.into(), title: id.to_uppercase(), project: project.into(), files: own(files), after: own(after), ..Default::default() },
            status: Status { id: id.into(), state, ..Default::default() },
            saved: Default::default(),
            folder: PathBuf::new(),
            tab: 0,
            runtime: Default::default(),
            since: None,
            ended: None,
            counted: None,
            sky: None,
            looked: None,
        }
    }

    #[test]
    fn ownership_and_review_block_only_conflicting_work() {
        let mut a = job("a", "p", &["src/**"], &[], State::Review);
        a.folder = "C:/Example".into();
        let mut b = job("b", "p", &["SRC\\nested\\file.rs"], &[], State::Waiting);
        b.folder = "c:/example".into();
        assert!(a.conflicts(&b, false));
        let mut crew = Crew { jobs: vec![a, b,
            job("c", "p", &["docs"], &["missing"], State::Waiting),
            job("d", "p", &["assets"], &[], State::Waiting),
            job("e", "p", &["tests"], &["a"], State::Waiting),
        ], ..Default::default() };
        assert_eq!(crew.startable(4), [3]);
        crew.jobs[0].end(State::Done, "Accepted", "Updated parser".into());
        assert_eq!(crew.startable(4), [1, 3, 4]);
        assert!(crew.dependency_context(4).contains("Updated parser"));
        assert!(crew.dependency_context(3).is_empty());
    }

    #[test]
    fn interrupted_checks_fail_closed_and_retain_retries_and_instructions() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("work/a.json"), &json!({"id":"a","project":"p"}));
        let mut task = job("a", "p", &[], &[], State::Checking);
        task.status.retries = 2;
        task.status.report = "Done".into();
        task.queue_instruction("Verify on Windows".into());
        assert!(task.checkpoint(dir.path()));
        let mut crew = Crew::default();
        crew.refresh(dir.path());
        let task = &mut crew.jobs[0];
        assert_eq!(task.retries(), 2);
        assert_eq!(task.state(), State::Review);
        assert!(!task.can_accept());
        assert!(task.detail().contains("Verify on Windows"));
        assert!(task.detail().contains("Checking"));
        task.status.pending = None;
        assert!(!task.can_accept());
    }

    #[test]
    fn failed_checkpoints_retry_instead_of_claiming_success() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("file");
        fs::write(&bad, "not a directory").unwrap();
        let mut j = job("a", "p", &[], &[], State::Working);
        assert!(!j.checkpoint(&bad));
        assert_ne!(j.status, j.saved);
        assert!(j.checkpoint(dir.path()));
        assert_eq!(j.status, j.saved);
        assert_eq!(j.status.history.len(), 1);
    }

    #[test]
    fn work_in_one_project_does_not_collide() {
        let crew = |jobs| Crew { jobs, ..Default::default() };
        let waiting = State::Waiting;
        let one = crew(vec![job("a", "p", &[], &[], waiting), job("b", "p", &["x"], &[], waiting), job("c", "q", &[], &[], waiting)]);
        assert_eq!(one.startable(3), [0, 2]);
        let two = crew(vec![job("a", "p", &["src/a"], &[], waiting), job("b", "p", &["src/b"], &[], waiting), job("c", "p", &["src"], &[], waiting)]);
        assert_eq!(two.startable(3), [0, 1]);
        assert_eq!(two.startable(1), [0]);
        let chain = crew(vec![job("a", "p", &["x"], &[], State::Working), job("b", "p", &["y"], &["a"], waiting)]);
        assert!(chain.startable(3).is_empty());
        let after = crew(vec![job("a", "p", &["x"], &[], State::Done), job("b", "p", &["y"], &["a"], waiting)]);
        assert_eq!(after.startable(3), [1]);
    }

    #[test]
    fn the_cloud_gets_the_repository_and_never_a_password() {
        for remote in ["https://github.com/acme/shop.git", "git@github.com:acme/shop.git", "https://me:secret@github.com/acme/shop/"] {
            assert_eq!(repository(remote).as_deref(), Some("acme/shop"), "{remote}");
        }
        for remote in ["", "C:/work/shop", "https://git.example.com/a/b", "https://github.com/../b"] {
            assert_eq!(repository(remote), None, "{remote}");
        }
        let mut far = job("b", "p", &[], &[], State::Waiting);
        far.work.place = "cloud".into();
        let crew = Crew { jobs: vec![job("a", "p", &[], &[], State::Working), far], ..Default::default() };
        assert_eq!(crew.startable(3), [1], "the cloud has its own copy");
    }

    #[test]
    fn messages_of_revin_read_like_messages() {
        let mut done = job("w-1", "p", &["a.rs"], &[], State::Done);
        done.status.report = "Made it.".into();
        let news = report_prompt(&[&done], &[]);
        assert!(news.contains("Made it.") && news.contains("(id: w-1)"));
        assert_eq!(readable_prompt(&news).as_deref(), Some("News from the team\nW-1 · done"));
        let answer = Answer { id: "q-1".into(), question: "Which color?".into(), answer: "Blue".into(), told: false };
        let news = report_prompt(&[], &[answer.clone()]);
        assert_eq!(readable_prompt(&news).as_deref(), Some("Which color?\nBlue"));
        assert!(report_prompt(&[&done], &[answer]).contains("The user: Blue"));
        let project = Project { name: "Shop".into(), ..Default::default() };
        done.work.task = "Do it.\n\nWell.".into();
        let task = work_prompt("Ada", &done.work, &project, "Write tests.");
        assert!(task.contains("Only change these: a.rs") && task.contains("Well.") && task.ends_with("Write tests."));
        assert_eq!(readable_prompt(&task).as_deref(), Some("W-1"));
        assert_eq!(readable_prompt(&ask_prompt("Ada", "How?", "x")).as_deref(), Some("Ada asks: How?"));
        assert_eq!(readable_prompt("hello"), None);
    }

    #[test]
    fn work_is_taken_from_files_and_unfinished_work_is_paused() {
        let dir = tempfile::tempdir().unwrap();
        let put = |path: &str, value: Value| write(&dir.path().join(path), &value);
        put("projects/p-1.json", json!({"id": "p-1", "name": "Shop", "path": "/work/shop", "at_ns": 1}));
        put("work/w-2.json", json!({"id": "w-2", "project": "p-1", "title": "Second", "task": "x", "at_ns": 9}));
        put("work/w-1.json", json!({"id": "w-1", "project": "p-1", "title": "First", "task": "x", "at_ns": 3}));
        put("status/w-1.json", json!({"id": "w-1", "state": "working", "session": "calm-otter"}));
        let mut crew = Crew::default();
        crew.refresh(dir.path());
        crew.refresh(dir.path());
        assert_eq!(crew.jobs.iter().map(Job::title).collect::<Vec<_>>(), ["First", "Second"]);
        assert_eq!((crew.jobs[0].state(), crew.jobs[1].state()), (State::Paused, State::Waiting));
        assert_eq!(crew.jobs[1].folder, PathBuf::from("/work/shop"));
        crew.save(dir.path());
        let saved = fs::read_to_string(dir.path().join("status/w-1.json")).unwrap();
        assert!(saved.contains("\"paused\"") && saved.contains("calm-otter"));
    }
}
