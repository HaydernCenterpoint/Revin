//! What needs the user, the goals and the team of a leader: the card above its chat and its place in
//! the sidebar.
use super::*;
use crate::agent::ModelEntry;
use serde::{Deserialize, Serialize};
use sessions::leaders::{self, Leader, State, desk};
use snapicon::Icon;
use std::path::Path;

const HEAD: f32 = 46.;
const ROW: f32 = 34.;
const GOAL: f32 = 46.;
const TALLEST: f32 = 300.;
/// How much a click adds to the spending limit, in dollars.
const RAISE: f64 = 5.;

/// A decision that is the user's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub choices: Vec<String>,
    pub at_ns: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub id: String,
    pub question: String,
    pub answer: String,
    /// The leader got it.
    pub told: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Point {
    pub value: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub proof: String,
    pub measured: bool,
    pub unit: String,
    pub baseline: f64,
    pub target: f64,
    pub points: Vec<Point>,
    pub note: String,
    pub state: String,
    pub at_ns: i64,
}

impl Goal {
    fn now(&self) -> f64 {
        self.points.last().map_or(self.baseline, |point| point.value)
    }

    /// How far it got from the baseline to the target, in either direction.
    fn share(&self) -> f32 {
        let way = self.target - self.baseline;
        if way == 0. { 0. } else { ((self.now() - self.baseline) / way).clamp(0., 1.) as f32 }
    }
}

fn plain(number: f64) -> String {
    let text = format!("{number:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub fn money(dollars: f64) -> String {
    if dollars > 0. && dollars < 0.01 { "under $0.01".into() } else { format!("${dollars:.2}") }
}

/// What a session cost at the list prices of its model. Devin writes down the tokens of every reply.
pub fn spent(session: &str, model: &ModelEntry) -> Option<f64> {
    if model.is_free {
        return Some(0.);
    }
    let path = platform::config_dir().join("devin/cli/sessions.db");
    let db = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.busy_timeout(std::time::Duration::from_millis(200)).ok()?;
    spent_in(&db, session, model)
}

fn spent_in(db: &rusqlite::Connection, session: &str, model: &ModelEntry) -> Option<f64> {
    let sum = |name: &str| format!("coalesce(sum(json_extract(chat_message, '$.metadata.metrics.{name}')), 0)");
    let query = format!(
        "SELECT {}, {}, {}, {} FROM message_nodes WHERE session_id = ?1 AND instr(chat_message, '\"generation_model\"')",
        sum("input_tokens"),
        sum("cache_creation_tokens"),
        sum("cache_read_tokens"),
        sum("output_tokens"),
    );
    let used: [f64; 4] = db.query_row(&query, [session], |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?])).ok()?;
    let input = model.input_cost?;
    let cached = model.cached_label.trim_start_matches('$').parse().unwrap_or(input);
    Some(((used[0] + used[1]) * input + used[2] * cached + used[3] * model.output_cost?) / 1e6)
}

/// Rules can be edited by the user as well as by the leader.
pub fn page(leader: &str, file: &str) -> String {
    fs::read_to_string(desk(leader).join(file)).unwrap_or_default()
}

pub fn save_page(leader: &str, file: &str, text: &str) -> bool {
    let changed = page(leader, file).trim() != text.trim();
    changed && fs::write(desk(leader).join(file), text.trim()).is_ok()
}

// ---- commands

const GOAL_HEAD: &str = "[Revin] The user sets a goal.";
const SWARM_HEAD: &str = "[Revin] The user wants many members to work side by side.";

/// `/goal` and `/swarm` in a leader's chat.
fn command(text: &str) -> Option<String> {
    let text = text.trim();
    let after = |name: &str| {
        let rest = text.strip_prefix(name)?;
        (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
    };
    if let Some(goal) = after("/goal") {
        let goal = if goal.is_empty() { "List the active goals and ask what to add or change." } else { goal };
        return Some(format!(
            "{GOAL_HEAD}\n\n{goal}\n\nHow: when it is a new goal, find out how to prove it. If a number shows it, measure where it stands now \
             and set it with set_goal, `measured`, that baseline and the target. Otherwise name the result that proves it. Then plan the work, \
             give it to your team, and report on the goal after every step that you checked."
        ));
    }
    let work = after("/swarm").filter(|work| !work.is_empty())?;
    Some(format!(
        "{SWARM_HEAD}\n\n{work}\n\nHow: set a goal for it first. Then choose one way. To move one number: try several ideas at the same time, measure \
         each, keep the best and go on from there. For many similar items: write the full list into your notes, give out a few items for each piece of \
         work, and count what is done. For one large build: split it into parts that do not touch the same files, build them side by side, and put \
         them together at the end. Start with a small first wave, check it, and only then give out the rest."
    ))
}

pub(crate) fn readable_prompt(body: &str) -> Option<String> {
    let (name, rest) = if let Some(rest) = body.strip_prefix(GOAL_HEAD) {
        ("/goal", rest)
    } else {
        ("/swarm", body.strip_prefix(SWARM_HEAD)?)
    };
    Some(format!("{name} {}", rest.split_once("\n\nHow: ").map_or(rest, |(text, _)| text).trim()))
}

// ---- the card

enum Row {
    Limit(f64),
    Question(Question),
    /// A member asks before it does something.
    Member { job: String, tab: u64, title: String, wants: String, simple: bool },
    Goal(Goal),
    Work { job: String, title: String, model: String, seconds: u64 },
}

impl Row {
    fn height(&self, width: f32) -> f32 {
        match self {
            Self::Question(question) => {
                let lines = (question.text.chars().count() as f32 * 6.9 / (width - 60.).max(120.)).ceil().clamp(1., 6.);
                lines * 18. + 46.
            }
            Self::Goal(_) => GOAL,
            _ => ROW,
        }
    }

    fn needs_you(&self) -> bool {
        matches!(self, Self::Limit(_) | Self::Question(_) | Self::Member { .. })
    }
}

enum Act {
    Raise,
    Answer(Question, String),
    Member(u64, bool),
    Open(String),
}

impl App {
    fn desk_rows(&self, leader: &Leader) -> Vec<Row> {
        let Some(crew) = self.crew(&leader.id) else { return Vec::new() };
        let mut rows = Vec::new();
        if crew.over(leader) {
            rows.push(Row::Limit(crew.spent()));
        }
        rows.extend(crew.questions.iter().cloned().map(Row::Question));
        let running = || crew.jobs.iter().filter(|job| matches!(job.state(), State::Starting | State::Working));
        for job in running() {
            if let Some(request) = self.swarm_tab(job.tab()).and_then(|(chat, _)| chat.permissions.first()) {
                rows.push(Row::Member {
                    job: leaders::job_id(job).to_owned(),
                    tab: job.tab(),
                    title: job.title().to_owned(),
                    wants: requests::title(request).to_owned(),
                    simple: !requests::is_question(request),
                });
            }
        }
        rows.extend(crew.goals.iter().filter(|goal| goal.state == "active").cloned().map(Row::Goal));
        rows.extend(running().map(|job| Row::Work {
            job: leaders::job_id(job).to_owned(),
            title: job.title().to_owned(),
            model: job.model().to_owned(),
            seconds: leaders::job_seconds(job).unwrap_or(0),
        }));
        rows
    }

    pub(crate) fn leader_height(&self, width: f32) -> f32 {
        let leader = self.leader_at(&self.folder).filter(|_| self.chatting);
        let rows = leader.map(|leader| self.desk_rows(leader)).unwrap_or_default();
        if rows.is_empty() {
            return 0.;
        }
        HEAD + 8. + rows.iter().map(|row| row.height(width)).sum::<f32>().min(TALLEST)
    }

    pub(crate) fn leader_desk(&mut self, ui: &mut Ui, r: Rect) {
        let Some(leader) = self.leader_at(&self.folder).cloned() else { return };
        let rows = self.desk_rows(&leader);
        let asks = rows.iter().filter(|row| row.needs_you()).count();
        let working = rows.iter().filter(|row| matches!(row, Row::Work { .. })).count();
        ui.painter().rect_filled(r, 12, theme::desktop_card());
        let edge = if asks > 0 { theme::amber().gamma_multiply(0.7) } else { theme::border() };
        ui.painter().rect_stroke(r, 12, Stroke::new(1., edge), StrokeKind::Inside);
        let y = r.top() + HEAD / 2. + 1.;
        leaders_page::paint_face(ui, &leader, pos2(r.left() + 27., y), 14.);
        let money = self.crew(&leader.id).map(|crew| crew.spent()).filter(|_| leader.paid).map(|spent| {
            if leader.budget > 0. { format!("{} of {}", money(spent), money(leader.budget)) } else { money(spent) }
        });
        let mut end = r.right() - 16.;
        if let Some(money) = money {
            let tip = "What the team cost so far, estimated from the list prices";
            let text = ui.painter().text(pos2(end, y), Align2::RIGHT_CENTER, money, FontId::proportional(12.), theme::sub());
            ui.interact(text, ui.scope_id().with("desk_money"), Sense::hover()).on_hover_text(tip);
            end = text.left() - 14.;
        }
        let status = match (asks, working) {
            (0, 0) => "Works toward its goals".to_owned(),
            (0, n) => format!("{n} {} at work", if n == 1 { "member" } else { "members" }),
            (n, _) => format!("Needs you: {n}"),
        };
        let name = centered_label(ui, pos2(r.left() + 50., y), &leader.name, semi(13.5), theme::fg(), 200.);
        let ink = if asks > 0 { theme::amber() } else { theme::sub() };
        centered_label(ui, pos2(name.right() + 10., y), &status, FontId::proportional(12.5), ink, end - name.right() - 10.);

        let mut act = None;
        let area = Rect::from_min_max(pos2(r.left() + 8., r.top() + HEAD), pos2(r.right() - 8., r.bottom() - 6.));
        let mut list = child(ui, area, "leader_desk");
        ScrollArea::vertical().id_salt("leader_desk").show(&mut list, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for row in &rows {
                let (line, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row.height(area.width())), Sense::hover());
                self.desk_row(ui, line, &resp, row, &mut act);
            }
        });
        match act {
            Some(Act::Raise) => {
                if let Some(known) = self.prefs.leaders.iter_mut().find(|other| other.id == leader.id) {
                    let spent = self.desktop.desks.crew(&known.id).map_or(0., |crew| crew.spent());
                    known.budget = (spent.max(known.budget) + RAISE).ceil();
                    self.save_prefs();
                }
            }
            Some(Act::Answer(question, answer)) => self.answer_leader(&leader.id, question, answer),
            Some(Act::Member(tab, yes)) => self.answer_member(tab, yes),
            Some(Act::Open(job)) => self.open_job(&leader.id, &job),
            None => {}
        }
    }

    fn desk_row(&mut self, ui: &mut Ui, r: Rect, resp: &Response, row: &Row, act: &mut Option<Act>) {
        let mark = pos2(r.left() + 19., r.top() + ROW / 2.);
        let left = r.left() + 40.;
        let small = FontId::proportional(12.);
        let buttons = |ui: &mut Ui, labels: &[&str]| -> (f32, Option<usize>) {
            let (mut x, mut clicked) = (r.right() - 6., None);
            for (i, label) in labels.iter().enumerate().rev() {
                let w = text_width(ui, label, FontId::proportional(12.5)) + 22.;
                let button = if i + 1 == labels.len() {
                    Button::new(RichText::new(*label).size(12.5).color(theme::on_primary())).fill(theme::primary())
                } else {
                    Button::new(RichText::new(*label).size(12.5))
                };
                if ui.place(rect(pos2(x - w, mark.y - 13.), w, 26.), button.corner_radius(7)).clicked() {
                    clicked = Some(i);
                }
                x -= w + 6.;
            }
            (x, clicked)
        };
        match row {
            Row::Limit(spent) => {
                snapicon::paint(ui.painter(), mark, Icon::Gauge, 15., theme::amber(), 0.);
                let (end, clicked) = buttons(ui, &["Allow $5 more"]);
                let text = format!("Spending limit reached at {}. The team waits.", money(*spent));
                centered_label(ui, pos2(left, mark.y), &text, FontId::proportional(13.), theme::fg(), end - left);
                if clicked.is_some() {
                    *act = Some(Act::Raise);
                }
            }
            Row::Member { job, tab, title, wants, simple } => {
                snapicon::paint(ui.painter(), mark, Icon::ShieldCheck, 15., theme::amber(), 0.);
                let (end, clicked) = buttons(ui, if *simple { &["Open", "Reject", "Allow"] } else { &["Open"] });
                let name = centered_label(ui, pos2(left, mark.y), title, semi(12.5), theme::fg(), (end - left) * 0.45);
                centered_label(ui, pos2(name.right() + 9., mark.y), wants, small, theme::fg2(), end - name.right() - 14.);
                resp.clone().on_hover_text(wants);
                match clicked {
                    Some(0) => *act = Some(Act::Open(job.clone())),
                    Some(i) => *act = Some(Act::Member(*tab, i == 2)),
                    None => {}
                }
            }
            Row::Question(question) => {
                ui.push_id(&question.id, |ui| {
                    snapicon::paint(ui.painter(), mark, Icon::HelpCircle, 16., theme::amber(), 0.);
                    let mut body = child(ui, Rect::from_min_max(pos2(left, r.top() + 8.), r.max - vec2(8., 4.)), "question");
                    body.add(Label::new(RichText::new(&question.text).size(13.).color(theme::fg())).wrap());
                    let mut bar = child(ui, Rect::from_min_max(pos2(left, r.bottom() - 34.), r.max - vec2(8., 6.)), "answers");
                    bar.horizontal(|ui| {
                        for choice in &question.choices {
                            if ui.button(RichText::new(choice).size(12.5)).clicked() {
                                *act = Some(Act::Answer(question.clone(), choice.clone()));
                            }
                        }
                        let room = (ui.available_width() - 70.).max(60.);
                        let reply = self.desktop.desks.replies.entry(question.id.clone()).or_default();
                        let field = ui.add(TextEdit::singleline(reply).hint_text("Your own answer").desired_width(room));
                        let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                        if enter && !reply.trim().is_empty() {
                            *act = Some(Act::Answer(question.clone(), reply.trim().to_owned()));
                        }
                        if ui.button("Skip").on_hover_text("The leader decides itself").clicked() {
                            *act = Some(Act::Answer(question.clone(), String::new()));
                        }
                    });
                });
            }
            Row::Goal(goal) => goal_row(ui, r, goal),
            Row::Work { job, title, model, seconds } => {
                let open = hit(ui, r, &format!("desk_work {job}")).on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().rect_filled(r.shrink2(vec2(0., 1.)), 8, motion::hover_fill(ui.ctx(), &open, 14));
                let time = ui.input(|input| input.time);
                art::revin_loader_at(ui.painter(), mark, 16., theme::fg(), time);
                ui.ctx().request_repaint();
                let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
                let end = ui.painter().text(pos2(r.right() - 10., mark.y), Align2::RIGHT_CENTER, clock, small, theme::sub()).left();
                model_picker::paint_brand(ui, pos2(end - 16., mark.y), 13., model);
                centered_label(ui, pos2(left, mark.y), title, FontId::proportional(13.), theme::fg(), end - left - 34.);
                if open.on_hover_text(format!("{model}. Open its session")).clicked() {
                    *act = Some(Act::Open(job.clone()));
                }
            }
        }
    }

    /// Leaders with their teams, above the other sessions.
    pub(crate) fn leader_list(&mut self, ui: &mut Ui) {
        if self.prefs.leaders.is_empty() || self.guest() || !self.search.trim().is_empty() {
            return;
        }
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
        centered_label(ui, header.left_center() + vec2(10., 0.), "Leaders", semi(12.), theme::sub(), header.width() - 20.);
        let (mut chat, mut open) = (None, None);
        for leader in &self.prefs.leaders {
            let crew = self.crew(&leader.id);
            let here = self.chatting && self.view == View::Sessions && self.folder == leader.office;
            let (row, resp) = hover_row(ui, 34.);
            if here {
                ui.painter().rect_filled(row, 7, theme::tint(18));
            }
            paint_face(ui, leader, row.left_center() + vec2(17., 0.), 11.);
            let asks = self.desk_rows(leader).iter().filter(|row| row.needs_you()).count();
            let active = crew.map_or(0, |crew| crew.active());
            let mut end = row.right() - 10.;
            if asks + active > 0 {
                let ink = if asks > 0 { theme::amber() } else { theme::primary() };
                let count = if asks > 0 { asks } else { active }.to_string();
                let badge = Rect::from_center_size(pos2(end - 9., row.center().y), vec2(20., 17.));
                ui.painter().rect_filled(badge, 8, ink.gamma_multiply(0.22));
                ui.painter().text(badge.center(), Align2::CENTER_CENTER, count, semi(11.), ink);
                end = badge.left() - 6.;
            }
            centered_label(ui, row.left_center() + vec2(36., 0.), &leader.name, semi(13.), theme::fg(), end - row.left() - 36.);
            let tip = if asks > 0 { "Needs you" } else if active > 0 { "Its team is at work" } else { "Open its chat" };
            if resp.on_hover_text(tip).clicked() {
                chat = Some(leader.id.clone());
            }
            // Work that is not over, and what ended last.
            let jobs = crew.into_iter().flat_map(|crew| crew.jobs.iter().rev());
            let (going, over): (Vec<_>, Vec<_>) = jobs.partition(|job| !matches!(job.state(), State::Done | State::Failed | State::Stopped));
            for job in going.into_iter().take(6).chain(over.into_iter().take(2)) {
                let (row, resp) = hover_row(ui, 26.);
                let at = row.left_center() + vec2(36., 0.);
                let line = Stroke::new(1., theme::border());
                ui.painter().line_segment([pos2(row.left() + 17., row.top()), pos2(row.left() + 17., at.y)], line);
                ui.painter().line_segment([pos2(row.left() + 17., at.y), pos2(at.x - 8., at.y)], line);
                ui.painter().circle_filled(at, 3.2, leaders_page::state_ink(job.state()));
                centered_label(ui, at + vec2(11., 0.), job.title(), FontId::proportional(12.5), theme::fg2(), row.right() - at.x - 18.);
                if resp.on_hover_text(format!("{} · {}", job.state().label(), job.model())).clicked() {
                    open = Some((leader.id.clone(), leaders::job_id(job).to_owned()));
                }
            }
        }
        ui.add_space(8.);
        if let Some(id) = chat {
            self.open_leader(&id, false);
        } else if let Some((leader, job)) = open {
            self.open_job(&leader, &job);
        }
    }

    /// Whether the sidebar already shows this session with its leader.
    pub(crate) fn is_led(&self, folder: &Path) -> bool {
        !self.prefs.leaders.is_empty() && !self.guest() && self.search.trim().is_empty() && folder.starts_with(platform::app_dir().join("leaders"))
    }

    /// Turns `/goal` and `/swarm` in a leader's chat into what the leader should do.
    pub(crate) fn leader_command(&self) -> Option<String> {
        self.leader_at(&self.folder).filter(|_| self.chatting)?;
        command(&self.draft)
    }
}

use leaders_page::paint_face;

/// A goal with how far it is.
pub(super) fn goal_row(ui: &mut Ui, r: Rect, goal: &Goal) {
    let y = r.top() + 16.;
    let reached = goal.state == "reached";
    let ink = if reached { theme::green() } else { theme::primary() };
    snapicon::paint(ui.painter(), pos2(r.left() + 19., y), if reached { Icon::CircleCheck } else { Icon::Signpost }, 14., ink, 0.);
    let left = r.left() + 40.;
    let mut end = r.right() - 10.;
    if goal.measured {
        let text = format!("{} → {} {}", plain(goal.now()), plain(goal.target), goal.unit);
        end = ui.painter().text(pos2(end, y), Align2::RIGHT_CENTER, text.trim(), semi(12.), theme::fg2()).left() - 10.;
        // How the number moved, when there is enough to see.
        if goal.points.len() > 2 && end - left > 220. {
            let values: Vec<f64> = goal.points.iter().map(|point| point.value).collect();
            let (low, high) = values.iter().fold((f64::MAX, f64::MIN), |(low, high), v| (low.min(*v), high.max(*v)));
            let area = Rect::from_center_size(pos2(end - 28., y), vec2(56., 14.));
            let at = |i: usize| {
                let up = if high > low { (values[i] - low) / (high - low) } else { 0.5 };
                pos2(area.left() + area.width() * i as f32 / (values.len() - 1) as f32, area.bottom() - area.height() * up as f32)
            };
            for i in 1..values.len() {
                ui.painter().line_segment([at(i - 1), at(i)], Stroke::new(1.4, ink));
            }
            end = area.left() - 10.;
        }
    }
    centered_label(ui, pos2(left, y), &goal.title, FontId::proportional(13.), theme::fg(), end - left);
    let below = r.top() + 34.;
    if goal.measured {
        let track = Rect::from_min_max(pos2(left, below - 2.), pos2(r.right() - 10., below + 2.));
        ui.painter().rect_filled(track, 2, theme::tint(26));
        let filled = Rect::from_min_max(track.min, pos2(track.left() + track.width() * goal.share(), track.bottom()));
        ui.painter().rect_filled(filled, 2, ink);
    } else {
        let text = if goal.note.is_empty() { &goal.proof } else { &goal.note };
        centered_label(ui, pos2(left, below), text, FontId::proportional(11.5), theme::sub(), r.right() - left - 10.);
    }
    let tip = if goal.note.is_empty() { format!("Proof: {}", goal.proof) } else { format!("{}\n\nProof: {}", goal.note, goal.proof) };
    ui.interact(r, ui.scope_id().with(("goal", &goal.id)), Sense::hover()).on_hover_text(tip);
}

pub(super) const GOAL_ROW: f32 = GOAL;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goals_move_both_ways() {
        let goal = |baseline, target, now| Goal { measured: true, baseline, target, points: vec![Point { value: now }], ..Default::default() };
        assert_eq!(goal(40., 100., 70.).share(), 0.5);
        assert_eq!(goal(800., 200., 650.).share(), 0.25);
        assert_eq!(goal(10., 20., 5.).share(), 0.);
        assert_eq!((plain(70.50), plain(3.), plain(100.)), ("70.5".into(), "3".into(), "100".into()));
    }

    #[test]
    fn commands_reach_the_leader_and_read_well() {
        let goal = command("/goal all tests pass").unwrap();
        assert_eq!(readable_prompt(&goal).as_deref(), Some("/goal all tests pass"));
        let swarm = command(" /swarm check every page ").unwrap();
        assert_eq!(readable_prompt(&swarm).as_deref(), Some("/swarm check every page"));
        assert!(command("/swarm").is_none() && command("/goals").is_none() && command("go").is_none());
        assert!(command("/goal").unwrap().contains("active goals"));
        assert_eq!(readable_prompt("hello"), None);
    }

    #[test]
    fn a_session_costs_what_its_tokens_cost() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE message_nodes (session_id TEXT, chat_message TEXT)").unwrap();
        let reply = r#"{"metadata":{"generation_model":"m","metrics":{"input_tokens":1000000,"cache_creation_tokens":null,"cache_read_tokens":2000000,"output_tokens":500000}}}"#;
        for (session, message) in [("a", reply), ("a", reply), ("a", r#"{"role":"user"}"#), ("b", reply)] {
            db.execute("INSERT INTO message_nodes VALUES (?1, ?2)", [session, message]).unwrap();
        }
        let list = "GLM (glm)\n  glm-high  GLM High  [1K context, $0.3 / 1M Input · $0.05 / 1M Cached input · $1.2 / 1M Output]\n";
        let model = &agent::parse_models_list(list)[0];
        let cost = spent_in(&db, "a", model).unwrap();
        assert!((cost - 2.).abs() < 1e-9, "{cost}");
        assert_eq!(spent_in(&db, "none", model), Some(0.));
    }
}
