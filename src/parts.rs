//! What agents can reuse and go on with: parts of earlier projects, goals and handoffs. A small
//! program written in Blood keeps them as files and answers the agents. Revin starts it and shows the files.
use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const NAME: &str = "agent-memory";

/// The program in this build, which is compiled from `agent-memory` with Blood.
#[cfg(all(windows, target_arch = "x86_64"))]
const BUILT: Option<&[u8]> = Some(include_bytes!("../assets/memory/agent-memory-windows-x64.exe"));
#[cfg(not(all(windows, target_arch = "x86_64")))]
const BUILT: Option<&[u8]> = None;

/// Writes the program next to Revin's data when it is missing or from another version.
pub(crate) fn unpack() {
    if let Some(program) = BUILT
        && let Err(error) = unpack_to(&platform::app_dir().join("memory"), program)
    {
        eprintln!("The memory program could not be written: {error}");
    }
}

fn unpack_to(dir: &Path, program: &[u8]) -> std::io::Result<()> {
    let [file, old, new] = ["agent-memory.exe", "agent-memory.old.exe", "agent-memory.new.exe"].map(|name| dir.join(name));
    if fs::read(&file).is_ok_and(|have| have == program) {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    fs::write(&new, program)?;
    // A program that runs cannot be replaced on Windows, but it can be moved out of the way.
    let _ = fs::remove_file(&old);
    if file.exists() {
        fs::rename(&file, &old)?;
    }
    fs::rename(&new, &file)
}

pub(crate) fn program() -> Option<PathBuf> {
    let file = platform::app_dir().join("memory").join(if cfg!(windows) { "agent-memory.exe" } else { NAME });
    file.is_file().then_some(file)
}

fn store() -> PathBuf {
    std::env::var_os("AGENT_MEMORY_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| platform::home().join(".agent-memory"), PathBuf::from)
}

/// How a session starts the program, when it is on this computer.
pub(crate) fn server() -> Option<Value> {
    program().map(|command| json!({ "name": NAME, "command": command, "args": ["serve"], "env": [] }))
}

/// The tools of a leader, or of one that answers another leader.
pub(crate) fn leader_server(role: &str, desk: &Path) -> Option<Value> {
    program().map(|command| json!({ "name": "leadership", "command": command, "args": [role, desk], "env": [] }))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    id: String,
    title: String,
    solves: String,
    project: String,
    text: String,
    doing: String,
    next: String,
    agent: String,
    reached: bool,
    worked: bool,
    #[serde(alias = "saved_ns")]
    at_ns: i64,
}

/// The newest first. A file that cannot be read is left out.
fn read(dir: &Path, kind: &str) -> Vec<Item> {
    let files = fs::read_dir(dir.join(kind)).into_iter().flatten().flatten();
    let mut out: Vec<Item> = files
        .filter(|file| file.path().extension().is_some_and(|end| end == "json"))
        .filter_map(|file| serde_json::from_slice(&fs::read(file.path()).ok()?).ok())
        .collect();
    out.sort_by_key(|item| std::cmp::Reverse(item.at_ns));
    out
}

#[derive(Default)]
pub struct Page {
    at: Option<Instant>,
    cards: Vec<(Item, usize)>,
    goals: Vec<Item>,
    handoffs: Vec<Item>,
}

impl Page {
    fn refresh(&mut self) {
        if self.at.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.at = Some(Instant::now());
        let dir = store();
        let uses = read(&dir, "reuses");
        let worked = |id: &str| uses.iter().filter(|used| used.id == id && used.worked).count();
        self.cards = read(&dir, "cards").into_iter().map(|card| (worked(&card.id), card)).map(|(n, card)| (card, n)).collect();
        self.goals = read(&dir, "goals").into_iter().filter(|goal| !goal.reached).collect();
        self.handoffs = read(&dir, "handoffs");
        self.handoffs.truncate(8);
    }
}

/// What the last agent in this project left for the next one, unless it is old.
pub(crate) fn next_step(folder: &Path) -> String {
    let plain = |path: &str| path.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let here = plain(&folder.to_string_lossy());
    let fresh = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0) - 30 * 86_400 * 1_000_000_000;
    let last = read(&store(), "handoffs").into_iter().find(|item| plain(&item.project) == here);
    last.filter(|item| item.at_ns > fresh).map(|item| item.next).unwrap_or_default()
}

fn forget(id: &str) -> Result<(), String> {
    let program = program().ok_or("The memory program is missing.")?;
    let mut cmd = std::process::Command::new(program);
    let out = platform::background(&mut cmd).args(["forget", id]).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// One entry with a button that deletes it. Returns whether it was pressed.
fn row(ui: &mut Ui, title: &str, about: &str, foot: &str) -> bool {
    ui.add_space(6.);
    ui.horizontal(|ui| {
        let width = ui.available_width() - 70.;
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.add(Label::new(RichText::new(title).size(13.).color(theme::fg())).wrap());
            if !about.is_empty() {
                ui.add(Label::new(RichText::new(about).size(12.).color(theme::fg2())).wrap());
            }
            ui.label(RichText::new(foot).size(11.5).color(theme::sub()));
        });
        ui.button("Forget").clicked()
    })
    .inner
}

fn note(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).size(12.5).color(theme::sub())).wrap());
}

impl App {
    pub(crate) fn parts_settings(&mut self, ui: &mut Ui) {
        if program().is_none() {
            return;
        }
        let page = &mut self.desktop.parts;
        page.refresh();
        let place = |item: &Item| model_picker::folder_name(Path::new(&item.project));
        let by = |item: &Item| if item.agent.is_empty() { String::new() } else { format!(" · by {}", item.agent) };
        let mut gone = None;
        account::section(ui, "Parts to reuse", |ui| {
            note(ui, "Agents save what works here, look here before they build something new, and ask you before they reuse it.");
            if page.cards.is_empty() {
                note(ui, "Nothing saved yet. Ask an agent to save a part of a project.");
            }
            for (card, worked) in &page.cards {
                let used = if *worked > 0 { format!(" · reused {worked} times") } else { String::new() };
                if row(ui, &card.title, &card.solves, &format!("{}{}{used}", place(card), by(card))) {
                    gone = Some(card.id.clone());
                }
            }
        });
        account::section(ui, "Goals and handoffs", |ui| {
            note(ui, "Where the last agent stopped, so that any other one can go on.");
            if page.goals.is_empty() && page.handoffs.is_empty() {
                note(ui, "Nothing yet. Tell an agent your goal, or ask it to hand over.");
            }
            for goal in &page.goals {
                if row(ui, &goal.text, "", &format!("Goal · {}{}", place(goal), by(goal))) {
                    gone = Some(goal.id.clone());
                }
            }
            for stop in &page.handoffs {
                if row(ui, &stop.doing, &format!("Next: {}", stop.next), &format!("Handoff · {}{}", place(stop), by(stop))) {
                    gone = Some(stop.id.clone());
                }
            }
        });
        if let Some(id) = gone {
            page.at = None;
            if let Err(error) = forget(&id) {
                self.notice = error;
            }
        }
    }
}

/// The commands that give it to agents in a terminal.
pub(crate) fn commands() -> Vec<(&'static str, String)> {
    let Some(program) = program() else { return Vec::new() };
    let program = program.display();
    vec![
        ("Claude Code · parts and handoffs", format!("claude mcp add --scope user {NAME} -- \"{program}\" serve")),
        ("Codex · parts and handoffs", format!("codex mcp add {NAME} -- \"{program}\" serve")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_program_writes() {
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let file = dir.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        write("cards/a-1.json", r#"{"id":"a-1","title":"A","solves":"x","project":"C:\\p","files":[{"path":"a","copy":"0.txt","bytes":1}],"saved_ns":5}"#);
        write("cards/b-2.json", r#"{"id":"b-2","title":"B","solves":"x","project":"C:\\p","files":[],"saved_ns":9}"#);
        write("cards/broken.json", "{");
        write("cards/c-3.json.part", "{}");
        write("handoffs/h.json", r#"{"id":"h","project":"C:\\p","doing":"login","next":"button","files":["a"],"at_ns":3}"#);
        let cards = read(dir.path(), "cards");
        assert_eq!(cards.iter().map(|card| card.title.as_str()).collect::<Vec<_>>(), ["B", "A"]);
        assert_eq!(read(dir.path(), "handoffs")[0].next, "button");
        assert!(read(dir.path(), "goals").is_empty());
    }

    #[test]
    fn the_program_is_written_once_and_replaced_when_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agent-memory.exe");
        unpack_to(dir.path(), b"one").unwrap();
        let first = fs::metadata(&file).unwrap().modified().unwrap();
        unpack_to(dir.path(), b"one").unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), first);
        unpack_to(dir.path(), b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(fs::read(dir.path().join("agent-memory.old.exe")).unwrap(), b"one");
    }
}
