//! Leaders: agents on a strong model that find and create projects and give the work to a team on
//! free or cheap models. The leader's tools are a small program written in Blood, which keeps
//! projects, work and questions as files. This runs the work and brings the reports back.
use super::{swarm::*, *};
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
    time::{Duration, Instant},
};

const LOOK_EVERY: Duration = Duration::from_millis(600);
/// Reports that come close together are brought together.
const HOLD: Duration = Duration::from_secs(5);
const COUNT_EVERY: Duration = Duration::from_secs(20);
const LIMIT: &str = "The spending limit was reached";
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
    /// It may work in every folder and is never asked. Otherwise only in its own projects.
    pub overpower: bool,
    /// The team runs on the chosen cheap models instead of the free ones.
    pub paid: bool,
    pub team: Vec<String>,
    pub parallel: usize,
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
}

impl Leader {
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

fn free(models: &[ModelEntry]) -> Vec<&ModelEntry> {
    ["swe-2-1-medium", "swe-2-1-high", "swe-2-flash-high"]
        .iter()
        .filter_map(|id| models.iter().find(|entry| entry.id == *id && entry.is_free))
        .collect()
}

pub fn price_label(entry: &ModelEntry) -> String {
    if entry.is_free { "Free".into() } else { format!("{} in · {} out", entry.input_label, entry.output_label) }
}

/// The models the team may use. The first one is the usual choice.
fn team<'a>(leader: &Leader, models: &'a [ModelEntry]) -> Vec<&'a ModelEntry> {
    if !leader.paid {
        return free(models);
    }
    cheap(models).into_iter().filter(|entry| leader.team.contains(&entry.id)).collect()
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
    Done,
    Failed,
    Stopped,
    /// Revin was closed in the middle.
    Paused,
}

impl State {
    fn running(self) -> bool {
        matches!(self, Self::Starting | Self::Working)
    }

    fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Stopped)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Starting => "Starting",
            Self::Working => "Working",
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
    state: State,
    model: String,
    note: String,
    report: String,
    session: Option<String>,
    /// In dollars, estimated from the list prices.
    cost: f64,
    /// The leader got the report.
    told: bool,
}

pub struct Job {
    work: Work,
    status: Status,
    saved: Status,
    folder: PathBuf,
    tab: u64,
    /// Sent instead of the task, when the leader has something to add.
    message: Option<String>,
    nudges: u8,
    since: Option<Instant>,
    ended: Option<Instant>,
    counted: Option<Instant>,
}

impl Job {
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

    pub fn note(&self) -> &str {
        &self.status.note
    }

    fn end(&mut self, state: State, note: &str, report: String) {
        self.status.state = state;
        self.status.note = note.to_owned();
        self.status.report = report;
        self.status.told = false;
        self.message = None;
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
    /// A picture that was picked and is not saved yet.
    pub picture: Option<(Vec<u8>, TextureHandle)>,
    pub error: String,
    /// The rules in the form, for the leader and for its team.
    pub rules: [String; 2],
    pub replies: HashMap<String, String>,
}

impl Desks {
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
            let old = fs::read(dir.join("status").join(format!("{id}.json"))).ok();
            let mut status: Status = old.and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
            status.id = work.id.clone();
            let saved = status.clone();
            if status.state.running() {
                status.state = State::Paused;
                status.note = "Revin was closed before it was finished".into();
            }
            let folder = self.projects.iter().find(|project| project.id == work.project).map(|project| project.path.clone());
            self.jobs.push(Job {
                work,
                status,
                saved,
                folder: folder.unwrap_or_default(),
                tab: 0,
                message: None,
                nudges: 0,
                since: None,
                ended: None,
                counted: None,
            });
        }
        self.jobs.sort_by_key(|job| job.work.at_ns);
        self.loaded = true;
    }

    fn save(&mut self, dir: &Path) {
        for job in &mut self.jobs {
            if job.status != job.saved {
                write(&dir.join("status").join(format!("{}.json", job.work.id)), &job.status);
                job.saved = job.status.clone();
            }
        }
    }

    pub fn spent(&self) -> f64 {
        self.jobs.iter().map(|job| job.status.cost).sum()
    }

    pub fn over(&self, leader: &Leader) -> bool {
        leader.paid && leader.budget > 0. && self.spent() >= leader.budget
    }

    pub fn active(&self) -> usize {
        self.jobs.iter().filter(|job| job.status.state.running()).count()
    }

    fn open(&self) -> bool {
        self.jobs.iter().any(|job| job.status.state.running() || job.status.state == State::Waiting)
    }

    /// The work to start now: what it waits for is done, a place is free, and nobody else changes the
    /// same files. Work that does not name its files has the project for itself.
    fn startable(&self, places: usize) -> Vec<usize> {
        let mut busy: Vec<usize> = (0..self.jobs.len()).filter(|i| self.jobs[*i].status.state.running()).collect();
        let mut out = Vec::new();
        for (i, job) in self.jobs.iter().enumerate() {
            let clash = |other: &usize| {
                let other = &self.jobs[*other];
                other.work.project == job.work.project
                    && job.work.leader.is_empty()
                    && other.work.leader.is_empty()
                    && (job.work.files.is_empty() || other.work.files.is_empty() || overlap(&job.work.files, &other.work.files))
            };
            let met = job.work.after.iter().all(|id| {
                self.jobs.iter().find(|other| other.work.id == *id).is_none_or(|other| other.status.state == State::Done)
            });
            if job.status.state == State::Waiting && met && busy.len() < places && !busy.iter().any(clash) {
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
    if let Some(text) = leader_desk::readable_prompt(body) {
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

    fn leader_tab(&self, leader: &Leader) -> Option<u64> {
        let here = self.chatting && self.folder == leader.office && self.chat.parent.is_none();
        let current = here.then_some(self.chat.tab_id);
        let parked = self.background.iter().find(|tab| tab.chatting && tab.folder == leader.office && tab.chat.parent.is_none());
        current.or_else(|| parked.map(|tab| tab.chat.tab_id))
    }

    /// Settings the leader's program works by.
    pub(crate) fn write_desk(&self, leader: &Leader) {
        let models = team(leader, &self.catalog.models);
        let models: Vec<Value> =
            models.iter().map(|entry| json!({ "id": entry.id, "name": entry.name, "price": price_label(entry) })).collect();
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
                "root": leader.root, "models": models, "parallel": leader.parallel.clamp(1, 6), "peers": peers, "known": known,
            }),
        );
    }

    /// Makes a session in a leader's office the leader.
    pub(super) fn dress_leader(&self, chat: &mut Chat, folder: &Path) {
        let Some(leader) = self.leader_at(folder) else { return };
        self.write_desk(leader);
        chat.servers.extend(parts::leader_server("lead", &desk(&leader.id)));
        chat.desired_model = leader.model.clone();
        chat.desired_mode = leader.mode().into();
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
        if leader.model.is_empty() {
            return Err("Choose the model it thinks with.".into());
        }
        if leader.paid && leader.team.is_empty() {
            return Err("Choose at least one model for the team.".into());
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
        // A running session has read its settings already.
        let stale = old.is_some_and(|i| {
            let old = &self.prefs.leaders[i];
            (&old.name, &old.about, &old.persona, &old.model, old.overpower) != (&leader.name, &leader.about, &leader.persona, &leader.model, leader.overpower)
        });
        match old {
            Some(i) => self.prefs.leaders[i] = leader,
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
    fn restart_leader(&mut self, id: &str) {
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
        if !self.auth.is_ready() {
            self.notice = "Sign in to Devin first. Leaders and their teams run on Devin's models.".into();
            return;
        }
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
            Some(session) => self.open_saved(Selection::Remote(session), leader.office, leader.name),
            None => {
                self.park_chat();
                self.set_folder(leader.office.clone());
                self.selected = None;
                match self.prepare_session(Backend::Local, None, leader.name) {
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
        if self.swarm_tab(tab).is_some() {
            self.jump_to_tab(tab);
            self.goto_view(View::Sessions);
        } else if let Some(session) = session {
            self.open_saved(Selection::Remote(session), folder, title);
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
        crews.flat_map(|crew| crew.jobs.iter().map(|job| job.tab)).filter(|tab| *tab != 0).collect()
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
        if job.status.state.running() {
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
            && self.prefs.desktop.system_alerts
            && !self.ctx.input(|input| input.focused)
        {
            platform::notify(&format!("{} needs you", leader.name), &new.text, self.prefs.desktop.alert_sound);
        }
        // The newest conversation with the leader is the one that goes on.
        let session = tab.and_then(|tab| self.swarm_tab(tab)).filter(|(chat, _)| chat.items.iter().any(|item| matches!(item, ChatItem::User(_)))).and_then(|(chat, _)| chat.id.clone());
        if let Some(session) = session
            && leader.session.as_ref() != Some(&session)
        {
            self.hub.rename_session(&session, &leader.name);
            if let Some(leader) = self.prefs.leaders.iter_mut().find(|other| other.id == leader.id) {
                leader.session = Some(session);
            }
            self.save_prefs();
        }
        for (path, ask) in read::<Ask>(&dir.join("asks")) {
            let _ = fs::remove_file(path);
            let Some(i) = crew.jobs.iter().position(|job| job.work.id == ask.work) else { continue };
            match ask.kind.as_str() {
                "stop" => {
                    self.stop_job(&mut crew.jobs[i]);
                }
                _ => self.tell_member(leader, &mut crew.jobs[i], ask.text),
            }
        }
        for i in 0..crew.jobs.len() {
            self.job_step(leader, &mut crew.jobs[i]);
            self.count_cost(&mut crew.jobs[i]);
        }
        let over = crew.over(leader);
        for job in &mut crew.jobs {
            if over && job.status.state.running() {
                self.cancel_tab(job.tab);
                self.swarm_close(job.tab);
                job.status.state = State::Paused;
                job.status.note = LIMIT.into();
            } else if !over && job.status.state == State::Paused && job.status.note == LIMIT {
                self.tell_member(leader, job, GO_ON.into());
            }
        }
        // What waits for failed work can never start.
        for i in 0..crew.jobs.len() {
            let lost = crew.jobs[i].work.after.iter().any(|id| {
                crew.jobs.iter().any(|other| other.work.id == *id && matches!(other.status.state, State::Failed | State::Stopped))
            });
            if crew.jobs[i].status.state == State::Waiting && lost {
                crew.jobs[i].end(State::Failed, "The work it waited for did not finish", String::new());
            }
        }
        if !over && self.auth.is_ready() && !self.catalog.models.is_empty() {
            for i in crew.startable(leader.parallel.clamp(1, 6)) {
                self.start_job(leader, crew, i);
            }
        }
        if let Some(tab) = tab {
            self.bring_news(crew, tab, &dir);
        }
        crew.save(&dir);
    }

    /// Looks up now and then what the work has cost, and once more when it ends.
    fn count_cost(&self, job: &mut Job) {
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

    fn start_job(&mut self, leader: &Leader, crew: &mut Crew, i: usize) {
        let job = &mut crew.jobs[i];
        let other = self.prefs.leaders.iter().find(|other| other.id == job.work.leader).cloned();
        let asks = !job.work.leader.is_empty();
        // A leader that answers another one does it on what its team costs, not on its own model.
        let staff = other.as_ref().unwrap_or(leader);
        let models: Vec<ModelEntry> = team(staff, &self.catalog.models).into_iter().cloned().collect();
        let wanted = models.iter().find(|entry| entry.id == job.work.model).or(models.first());
        let Some(model) = wanted.cloned() else {
            let why = if staff.paid { "None of the team's models is available. Choose others." } else { "Your plan has no free model for the team." };
            job.end(State::Failed, why, String::new());
            return;
        };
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
        let project = crew.projects.iter().find(|project| project.id == job.work.project);
        if project.is_some_and(|project| project.made) && !folder.join(".git").exists() {
            let _ = git(&folder, &["init", "-q"]);
        }
        if !asks {
            make_light(&folder);
        }
        let mode = if asks { "smart" } else { leader.mode() };
        let parent = self.leader_tab(leader);
        match self.swarm_session(&folder, job.work.title.clone(), &model.id, mode, parent, None) {
            Ok(tab) => {
                self.dress_answer(&job.work.leader, tab);
                job.folder = folder;
                job.tab = tab;
                job.since = Some(Instant::now());
                job.nudges = 0;
                job.status.state = State::Starting;
                job.status.model = model.name.clone();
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
        match job.status.state {
            State::Waiting => job.work.task.push_str(&format!("\n\nAlso: {text}")),
            State::Starting => job.message = Some(format!("{}{text}", job.message.take().map(|old| format!("{old}\n\n")).unwrap_or_default())),
            State::Working => {
                let next = FollowUp { text, files: Vec::new() };
                if self.chat.tab_id == job.tab {
                    self.chat.queue.push_back(next);
                } else if let Some(tab) = self.background.iter_mut().find(|tab| tab.chat.tab_id == job.tab) {
                    tab.chat.queue.push_back(next);
                }
            }
            _ => {
                let open = self.swarm_tab(job.tab).is_some_and(|(chat, connected)| connected && chat.connected && !chat.waiting);
                if !open {
                    let Some(session) = job.status.session.clone() else {
                        // It never got to start.
                        job.work.task.push_str(&format!("\n\nAlso: {text}"));
                        job.status.state = State::Waiting;
                        return;
                    };
                    let id = self.catalog.models.iter().find(|entry| entry.name == job.status.model).map(|entry| entry.id.clone());
                    let parent = self.leader_tab(leader);
                    match self.swarm_session(&job.folder, job.work.title.clone(), &id.unwrap_or_default(), leader.mode(), parent, Some(session)) {
                        Ok(tab) => {
                            job.tab = tab;
                            self.dress_answer(&job.work.leader, tab);
                        }
                        Err(error) => return job.end(State::Failed, &error, String::new()),
                    }
                }
                job.message = Some(text);
                job.ended = None;
                job.status.state = State::Starting;
                job.status.note.clear();
                job.since = Some(Instant::now());
            }
        }
    }

    fn job_step(&mut self, leader: &Leader, job: &mut Job) {
        match job.status.state {
            State::Starting => self.begin_job(leader, job),
            State::Working => {
                let (chat, connected) = self.swarm_tab(job.tab).unzip();
                let needs_you = chat.is_some_and(|chat| !chat.permissions.is_empty());
                let session = chat.and_then(|chat| chat.id.clone()).filter(|id| job.status.session.as_ref() != Some(id));
                let end = turn(chat, connected.unwrap_or(false));
                if let Some(id) = session {
                    self.hub.rename_session(&id, &job.work.title);
                    job.status.session = Some(id);
                }
                job.status.note = if needs_you { "Needs your permission".into() } else { String::new() };
                match end {
                    None => {}
                    Some(Ok(reply)) => {
                        job.end(State::Done, "", end_of(&reply, LONGEST_REPORT).to_owned());
                        self.leave_job(job);
                    }
                    Some(Err(error)) if passing(&error) && job.nudges < 2 => {
                        job.nudges += 1;
                        self.swarm_send(job.tab, GO_ON.into());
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
        if job.work.leader.is_empty() {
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
        if !chat.connected || chat.waiting {
            return;
        }
        let (model, speed) = (chat.config.model.current.clone(), chat.config.speed.current.to_lowercase());
        let entry = self.catalog.models.iter().find(|entry| same_model(&entry.id, &model) || entry.name == model);
        let wanted = self.catalog.models.iter().find(|entry| entry.name == job.status.model);
        // Devin can pick another effort. That is fine at the same price.
        let right = entry.zip(wanted).is_some_and(|(is, wanted)| same_price(is, wanted)) && !paid(&speed);
        if let Some(entry) = entry.filter(|_| right) {
            job.status.model = entry.name.clone();
        } else {
            self.swarm_close(job.tab);
            let note = format!("Devin started {model} instead of {}, so nothing was sent", job.status.model);
            return job.end(State::Failed, &note, String::new());
        }
        let prompt = if let Some(message) = job.message.take() {
            message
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
        self.swarm_send(job.tab, prompt);
        job.status.state = State::Working;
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
        assert_eq!(ids(team(&paid, &models)), ["glm-5-3-flash-high"], "a team never runs on an expensive model");
    }

    fn job(id: &str, project: &str, files: &[&str], after: &[&str], state: State) -> Job {
        let own = |list: &[&str]| list.iter().map(|text| (*text).to_owned()).collect();
        Job {
            work: Work { id: id.into(), title: id.to_uppercase(), project: project.into(), files: own(files), after: own(after), ..Default::default() },
            status: Status { id: id.into(), state, ..Default::default() },
            saved: Default::default(),
            folder: PathBuf::new(),
            tab: 0,
            message: None,
            nudges: 0,
            since: None,
            ended: None,
            counted: None,
        }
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
