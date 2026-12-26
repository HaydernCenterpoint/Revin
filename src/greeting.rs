//! The first words in a new chat: a hello, a quick look at the project, and what to do next. All of it
//! is made on this computer, so it costs nothing and is not part of what the agent reads.
use super::*;
use chrono::{Datelike, Local, NaiveDate, Timelike};
use sessions::leaders::{Leader, State};
use snapicon::Icon;
use std::{path::Path, sync::mpsc::Receiver};

/// What the files of a project say about it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Glance {
    about: String,
    kinds: Vec<&'static str>,
    empty: bool,
    /// Where an earlier agent stopped, and what comes next.
    next: String,
}

#[derive(Default)]
pub struct Greeting {
    folder: PathBuf,
    glance: Option<Glance>,
    rx: Option<Receiver<Glance>>,
}

const KINDS: [(&str, &str); 12] = [
    ("Cargo.toml", "Rust"),
    ("tsconfig.json", "TypeScript"),
    ("package.json", "Node.js"),
    ("pyproject.toml", "Python"),
    ("requirements.txt", "Python"),
    ("go.mod", "Go"),
    ("pom.xml", "Java"),
    ("build.gradle", "Gradle"),
    ("build.gradle.kts", "Gradle"),
    ("project.godot", "Godot"),
    ("default.project.json", "Roblox"),
    ("package.blood", "Blood"),
];

/// The first real sentence of a readme, without headings, badges and markup.
fn summary(readme: &str) -> String {
    let mut fenced = false;
    let line = readme.lines().map(str::trim).find(|line| {
        if line.starts_with("```") {
            fenced = !fenced;
            return false;
        }
        let words = line.split_whitespace().count();
        !fenced && words > 3 && !line.starts_with(['#', '<', '!', '|', '-', '*', '>', '=', '[']) && !line.contains("](http") | (words > 8)
    });
    // Text can end with the tag of the block around it.
    let mut pieces = line.unwrap_or_default().split('<');
    let mut line = pieces.next().unwrap_or_default().to_owned();
    pieces.for_each(|piece| line.push_str(piece.split_once('>').map_or("", |(_, rest)| rest)));
    let line = bots_page::strip_markdown_preview(&line);
    let end = line.find(". ").map_or(line.len(), |at| at + 1);
    short(&line[..end], 180)
}

fn look(folder: &Path) -> Glance {
    let names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .take(500)
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .collect();
    let mut kinds: Vec<&'static str> = Vec::new();
    for (file, kind) in KINDS {
        if names.iter().any(|name| name == file) && !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    if kinds.contains(&"TypeScript") {
        kinds.retain(|kind| *kind != "Node.js");
    }
    let readme = names.iter().find(|name| name.eq_ignore_ascii_case("readme.md"));
    let readme = readme.and_then(|name| fs::read_to_string(folder.join(name)).ok()).unwrap_or_default();
    Glance {
        about: summary(&readme),
        kinds,
        empty: names.iter().all(|name| name.starts_with('.')),
        next: parts::next_step(folder),
    }
}

fn hello(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

fn wish(day: NaiveDate, hour: u32) -> &'static str {
    match (day.month(), day.day(), hour) {
        (12, 24..=26, _) => "Merry Christmas!",
        (12, 31, _) | (1, 1..=2, _) => "Happy New Year!",
        (_, _, 5..=11) => "I hope your day starts well.",
        (_, _, 12..=17) => "I hope your day is going well.",
        (_, _, 18..=22) => "I hope you had a good day.",
        _ => "It is late, so take good care of yourself.",
    }
}

/// How a leader says hello. The ready-made characters have their own way.
fn introduction(leader: &Leader, name: &str, hello: &str, wish: &str) -> String {
    let me = &leader.name;
    let to = if name.is_empty() { String::new() } else { format!(", {name}") };
    let friend = if name.is_empty() { "friend" } else { name };
    match leaders_page::character_name(&leader.persona) {
        Some("E-mail writer") => format!("Dear {},\n\nMy name is {me}, and I will lead your team. {wish}", if name.is_empty() { "Sir or Madam" } else { name }),
        Some("Anime hero") => format!("{hello}{to}! I'm {me}, and our adventure starts today! {wish}"),
        Some("Pirate captain") => format!("Ahoy, {friend}! Captain {me} here, and the crew is on deck. {wish}"),
        Some("Strict coach") => format!("{hello}{to}. I'm {me}. We do this properly or not at all. {wish}"),
        Some("Wise teacher") => format!("{hello}{to}. I'm {me}. Good questions make good work. {wish}"),
        Some("Detective") => format!("{hello}{to}. The name is {me}. Every project has its clues. {wish}"),
        Some("Best friend") => format!("Hey {friend}! It's {me}. So good to see you. {wish}"),
        _ => format!("{hello}{to}! I'm {me}. {wish}"),
    }
}

fn can_do(leader: &Leader) -> String {
    let mut out = String::new();
    if !leader.about.trim().is_empty() {
        out.push_str(&format!("I'm here for this: {}\n\n", leader.about.trim()));
    }
    out.push_str("I can find or create projects, split a goal into pieces, give them to my team and check the result. ");
    out.push_str(if leader.paid { "My team runs on the cheap models you chose. " } else { "My team runs on free models. " });
    out.push_str(if leader.overpower {
        "I may work in every folder on this computer, and I act without asking."
    } else {
        "I only work in projects that I create or that you add."
    });
    out
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A button under the greeting: its label and what it puts in the prompt.
type Idea = (Icon, String, String);

struct Words {
    first: String,
    look: Option<String>,
    ask: String,
    ideas: Vec<Idea>,
}

impl App {
    fn first_name(&self) -> String {
        let (name, _) = self.user_identity();
        if self.guest() || name == "Devin user" { String::new() } else { name.split_whitespace().next().unwrap_or_default().to_owned() }
    }

    /// Whether the open chat is new and nobody has said anything.
    pub(crate) fn greets(&self) -> bool {
        let chat = &self.chat;
        let quiet = self.prefs.desktop.no_greeting || !self.chatting || chat.is_cloud() || chat.parent.is_some();
        if quiet || chat.waiting && chat.connected || !chat.items.is_empty() || !chat.pending.is_empty() || !chat.queue.is_empty() {
            return false;
        }
        match self.leader_at(&self.folder) {
            // A saved conversation is empty for a moment while it loads.
            Some(leader) => chat.id.is_none() && self.selected.is_none() || chat.id.is_some() && chat.id != leader.session,
            None => chat.untouched() && chat.draft_bot.is_none(),
        }
    }

    fn glance(&mut self, ctx: &Context) -> Option<Glance> {
        let greeting = &mut self.desktop.greeting;
        if greeting.folder != self.folder {
            let (tx, rx) = std::sync::mpsc::channel();
            let (folder, ctx) = (self.folder.clone(), ctx.clone());
            *greeting = Greeting { folder: folder.clone(), glance: None, rx: Some(rx) };
            std::thread::spawn(move || {
                let _ = tx.send(look(&folder));
                ctx.request_repaint();
            });
        }
        if let Some(found) = greeting.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (greeting.glance, greeting.rx) = (Some(found), None);
        }
        greeting.glance.clone()
    }

    fn leader_words(&self, leader: &Leader) -> Words {
        let now = Local::now();
        let first = introduction(leader, &self.first_name(), hello(now.hour()), wish(now.date_naive(), now.hour()));
        let mut look = can_do(leader);
        let mut ideas: Vec<Idea> = Vec::new();
        let crew = self.crew(&leader.id);
        let projects = crew.map(|crew| crew.projects.as_slice()).unwrap_or_default();
        if !projects.is_empty() {
            let names: Vec<&str> = projects.iter().take(3).map(|project| project.name.as_str()).collect();
            let more = if projects.len() > 3 { format!(" and {} more", projects.len() - 3) } else { String::new() };
            look.push_str(&format!("\n\nMy projects so far: {}{more}.", names.join(", ")));
            ideas.push((Icon::Search, "Where do we stand?".into(), "Check all your projects and work, and tell me in a few lines where each one stands and what comes next.".into()));
        }
        let paused = crew.into_iter().flat_map(|crew| &crew.jobs).filter(|job| job.state() == State::Paused).count();
        if paused > 0 {
            look.push_str(&format!(" {} stopped halfway.", count(paused, "piece of work", "pieces of work")));
            ideas.push((Icon::Repeat, "Go on with paused work".into(), "Go on with the work that is paused.".into()));
        }
        ideas.push((Icon::Folder, "Start a new project".into(), "Start a new project: ".into()));
        ideas.push((Icon::CircleCheck, "Set a goal".into(), "/goal ".into()));
        ideas.push((Icon::BookOpen, "Agree on rules".into(), "From now on, ".into()));
        Words { first, look: Some(look), ask: "What should we work on?".into(), ideas }
    }

    fn session_words(&self, glance: Option<&Glance>) -> Words {
        let now = Local::now();
        let name = self.first_name();
        let to = if name.is_empty() { String::new() } else { format!(", {name}") };
        let first = format!("{}{to}! {} What do you need today?", hello(now.hour()), wish(now.date_naive(), now.hour()));
        let project = model_picker::folder_name(&self.folder);
        if self.folder == platform::no_project() || !platform::is_project(&self.folder) {
            let ideas = vec![
                (Icon::Code, "Write a small script".into(), "Write a small script that ".into()),
                (Icon::HelpCircle, "Ask something".into(), "Explain to me ".into()),
            ];
            return Words { first, look: None, ask: "Tell me about it, and I will start.".into(), ideas };
        }
        let Some(glance) = glance else { return Words { first, look: None, ask: String::new(), ideas: Vec::new() } };
        if glance.empty {
            let ideas = vec![(Icon::Sparkles, "Plan a new project".into(), "Plan a new project in this folder: ".into())];
            return Words { first, look: Some(format!("I had a quick look: **{project}** is still empty.")), ask: "What should we build?".into(), ideas };
        }
        let mut look = format!("I had a quick look at **{project}**");
        if !glance.kinds.is_empty() {
            look.push_str(&format!(", a {} project", glance.kinds.iter().take(3).copied().collect::<Vec<_>>().join(" and ")));
        }
        look.push('.');
        if !glance.about.is_empty() {
            look.push_str(&format!(" {}", glance.about));
        }
        let mut ideas: Vec<Idea> = Vec::new();
        let git = &self.git;
        if !git.loading && git.folder == self.folder && git.info.is_repo {
            let changed = git.info.changed.len();
            let state = if changed == 0 { "everything is committed".into() } else { format!("{} not committed yet", count(changed, "file is", "files are")) };
            look.push_str(&format!("\n\n- You are on `{}`, and {state}.", git.info.branch));
            if let Some(commit) = git.info.commits.first() {
                look.push_str(&format!("\n- Last commit: {} ({})", bots_page::strip_markdown_preview(&short(&commit.subject, 90)), commit.when));
            }
            if changed > 0 {
                ideas.push((Icon::Eye, "Review my changes".into(), "Review my uncommitted changes. Tell me about bugs and risks first, and change nothing yet.".into()));
            }
        }
        let here = self.hub.sessions.iter().filter(|session| session.cwd == self.folder && self.chat.id.as_ref() != Some(&session.id));
        if let Some(last) = here.max_by(|a, b| a.updated_at.cmp(&b.updated_at)) {
            look.push_str(&format!("\n- Your last session here: {}", bots_page::strip_markdown_preview(&short(&last.title, 90))));
        }
        if !glance.next.is_empty() {
            look.push_str(&format!("\n- Next step from last time: {}", bots_page::strip_markdown_preview(&short(&glance.next, 160))));
            ideas.insert(0, (Icon::Repeat, "Go on from last time".into(), format!("Go on from last time. The next step was: {}", glance.next)));
        }
        ideas.push((Icon::BookOpen, "Explain this project".into(), "Explain this project to me: what it does, how it is built, and where the main parts are.".into()));
        ideas.push((Icon::Bug, "Look for bugs".into(), "Look for real bugs in this project. List what you find with the file and line, and change nothing yet.".into()));
        ideas.truncate(4);
        Words { first, look: Some(look), ask: "What should I do next?".into(), ideas }
    }

    pub(crate) fn greeting(&mut self, ui: &mut Ui, r: Rect) {
        if r.height() < 120. {
            return;
        }
        let leader = self.leader_at(&self.folder).cloned();
        let words = match &leader {
            Some(leader) => self.leader_words(leader),
            None => {
                let glance = self.glance(ui.ctx());
                self.session_words(glance.as_ref())
            }
        };
        let tab = self.chat.tab_id;
        let mut idea = None;
        let mut area = child(ui, r, "greeting");
        ScrollArea::vertical().id_salt(("greeting", tab)).auto_shrink([false, false]).show(&mut area, |ui| {
            ui.add_space(14.);
            let width = r.width();
            // One message after the other, as if somebody were typing them.
            let step = |ui: &mut Ui, order: usize, delay: f32, add: &mut dyn FnMut(&mut Ui)| -> bool {
                let t = motion::appear_after(ui.ctx(), Id::unique(("greeting", tab, order)), delay, 0.35);
                if t <= 0. {
                    return false;
                }
                ui.scope(|ui| {
                    ui.multiply_opacity(t);
                    ui.add_space((1. - t) * 8.);
                    add(ui);
                });
                ui.add_space(12.);
                true
            };
            step(ui, 0, 0.05, &mut |ui| {
                let (head, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
                let at = head.left_center() + vec2(16., 0.);
                let name = match &leader {
                    Some(leader) => {
                        leaders_page::paint_face(ui, leader, at, 15.);
                        leader.name.as_str()
                    }
                    None => {
                        art::revin_logo_sized(ui.painter(), at, 22., theme::fg());
                        "Revin"
                    }
                };
                centered_label(ui, head.left_center() + vec2(42., 0.), name, semi(13.5), theme::fg(), width - 50.);
                chat_markdown::show(ui, &words.first, theme::fg());
            });
            if let Some(look) = &words.look {
                step(ui, 1, 0.7, &mut |ui| chat_markdown::show(ui, look, theme::fg()));
            }
            if words.ask.is_empty() {
                return;
            }
            step(ui, 2, 1.3, &mut |ui| {
                chat_markdown::show(ui, &words.ask, theme::fg());
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    for (icon, label, prompt) in &words.ideas {
                        let font = FontId::proportional(12.5);
                        let size = vec2(text_width(ui, label, font.clone()) + 44., 30.);
                        let (chip, resp) = ui.allocate_exact_size(size, Sense::click());
                        ui.painter().rect_filled(chip, 15, theme::desktop_card());
                        ui.painter().rect_filled(chip, 15, motion::hover_fill(ui.ctx(), &resp, 16));
                        ui.painter().rect_stroke(chip, 15, Stroke::new(1., theme::border()), StrokeKind::Inside);
                        snapicon::paint_resp(ui, chip.left_center() + vec2(18., 0.), *icon, 13., theme::fg2(), &resp);
                        ui.painter().text(chip.left_center() + vec2(31., 0.), Align2::LEFT_CENTER, label, font, theme::fg());
                        if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Puts it in the prompt").clicked() {
                            idea = Some(prompt.clone());
                        }
                    }
                });
            });
        });
        if let Some(prompt) = idea {
            self.draft = prompt;
            self.focus_prompt = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_readme_gives_its_first_real_sentence() {
        let readme = "# Shop\n\n[![CI](https://x/y.svg)](https://x)\n<p align=\"center\">\n```sh\nnpm run dev and wait here\n```\nA small **web shop** for [bikes](https://b). It is fast.\n";
        assert_eq!(summary(readme), "A small web shop for bikes.");
        assert_eq!(summary("Run it on <b>your</b> computer today.</p>"), "Run it on your computer today.");
        assert_eq!(summary("# Only a title\n"), "");
    }

    #[test]
    fn a_folder_is_known_by_its_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(look(dir.path()).empty);
        fs::write(dir.path().join("package.json"), "{}").unwrap();
        fs::write(dir.path().join("tsconfig.json"), "{}").unwrap();
        let glance = look(dir.path());
        assert_eq!((glance.kinds, glance.empty), (vec!["TypeScript"], false));
    }

    #[test]
    fn leaders_say_hello_in_character() {
        let mut leader = Leader { name: "Himmel".into(), ..Default::default() };
        let day = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        assert_eq!(introduction(&leader, "Ada", hello(9), wish(day(3, 3), 9)), "Good morning, Ada! I'm Himmel. I hope your day starts well.");
        assert_eq!(introduction(&leader, "", hello(23), wish(day(12, 25), 23)), "Good evening! I'm Himmel. Merry Christmas!");
        leader.persona = leaders_page::character_text("Pirate captain").into();
        assert!(introduction(&leader, "Ada", "", "").starts_with("Ahoy, Ada! Captain Himmel"));
        assert!(can_do(&leader).contains("only work in projects"));
        leader.overpower = true;
        assert!(can_do(&leader).contains("without asking"));
    }
}
