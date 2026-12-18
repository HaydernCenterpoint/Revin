#![windows_subsystem = "windows"]
mod account;
mod add_menu;
mod agent;
mod art;
mod audio;
mod automations;
mod bots;
#[cfg_attr(target_os = "linux", path = "browser_linux.rs")]
mod browser;
mod byom;
mod chat;
mod cloud;
mod dashboard;
mod desktop;
mod directory;
mod editor;
mod git;
mod github;
mod ide;
#[cfg(not(windows))]
mod ide_unix;
#[cfg(windows)]
mod ide_win;
mod model_picker;
mod motion;
mod platform;
mod rail;
mod sessions;
mod slash_menu;
mod snapicon;
mod snapicons_data;
mod store;
mod tools_view;
mod voice;
mod workspaces;
mod ws;

use chrono::Local;
use eframe::egui::*;
use std::{env, fs, path::PathBuf};
use store::{Prefs, Session};

const FG: Color32 = Color32::from_gray(236);
const FG2: Color32 = Color32::from_gray(205);
const SUB: Color32 = Color32::from_gray(148);
const BLUE: Color32 = Color32::from_rgb(88, 150, 255);
const PURPLE: Color32 = Color32::from_rgb(166, 120, 245);
const GREEN: Color32 = Color32::from_rgb(63, 185, 80);
const RED: Color32 = Color32::from_rgb(240, 90, 80);
const AMBER: Color32 = Color32::from_rgb(230, 180, 70);
const CHROME: Color32 = Color32::from_gray(25);
const TOP_BAR: f32 = 44.;
const SIDEBAR_W: f32 = 214.;

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash, Debug)]
pub enum View {
    #[default]
    Sessions,
    Editor,
    Split,
    Browser,
    Tools,
    Settings,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Selection {
    Remote(String),
    Cloud(String),
    Draft(usize),
    /// A saved conversation with the built-in aicore agent.
    Aicore(String),
}

/// One row in the session lists: a local ACP session, a Devin Cloud session or an unsent draft.
#[derive(Clone)]
pub struct Entry {
    pub sel: Selection,
    pub title: String,
    pub when: String,
    pub hint: String,
    pub stamp: i64,
    pub cloud: bool,
    pub cwd: PathBuf,
    pub done: bool,
}

fn rect(p: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_min_size(p, vec2(w, h))
}
fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}
/// Paints one line of text cut off with an ellipsis at max_w and returns the painted rect.
fn text_fit(ui: &Ui, pos: Pos2, s: &str, size: f32, color: Color32, max_w: f32) -> Rect {
    text_fit_font(ui, pos, s, FontId::proportional(size), color, max_w)
}
fn text_fit_font(ui: &Ui, pos: Pos2, s: &str, font: FontId, color: Color32, max_w: f32) -> Rect {
    let mut job = eframe::egui::text::LayoutJob::single_section(
        s.lines().next().unwrap_or_default().to_owned(),
        TextFormat::simple(font, color),
    );
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(max_w.max(10.));
    let galley = ui.painter().layout_job(job);
    let painted = Rect::from_min_size(pos, galley.size());
    ui.painter().galley(pos, galley, color);
    painted
}
fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(s.to_owned(), font, FG).size().x
}
/// Invisible click target with the fading hover highlight used by every icon button.
fn hit(ui: &mut Ui, r: Rect, salt: &str) -> Response {
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click());
    ui.painter()
        .rect_filled(r, 6, motion::hover_fill(ui.ctx(), &resp, 16));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
fn pill(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, 8, Color32::from_gray(36));
    ui.painter().rect_stroke(
        r,
        8,
        Stroke::new(1., Color32::from_white_alpha(10)),
        StrokeKind::Inside,
    );
}
/// List row with the shared fading hover highlight.
fn hover_row(ui: &mut Ui, height: f32) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    ui.painter()
        .rect_filled(r, 7, motion::hover_fill(ui.ctx(), &resp, 11));
    (r, resp.on_hover_cursor(CursorIcon::PointingHand))
}
/// Translucent card with a hairline border, used on the chat and tools screens.
fn card_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_white_alpha(7))
        .stroke(Stroke::new(1., Color32::from_white_alpha(16)))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 12))
}
/// Search box in a pill with a magnifier icon.
fn search_field(ui: &mut Ui, r: Rect, value: &mut String, hint: &str) -> Response {
    pill(ui, r);
    art::glyph(
        ui.painter(),
        pos2(r.left() + 15., r.center().y),
        '\u{e721}',
        11.5,
        SUB,
    );
    ui.place(
        Rect::from_min_max(
            pos2(r.left() + 28., r.center().y - 10.),
            pos2(r.right() - 10., r.center().y + 10.),
        ),
        TextEdit::singleline(value)
            .frame(Frame::NONE)
            .font(FontId::proportional(13.))
            .hint_text(RichText::new(hint).color(SUB)),
    )
}
/// Pill-shaped segmented control whose highlight slides to the active tab; returns the index that was clicked.
fn segmented(
    ui: &mut Ui,
    origin: Pos2,
    labels: &[String],
    active: usize,
    salt: &str,
) -> Option<usize> {
    let font = FontId::proportional(13.);
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| text_width(ui, label, font.clone()) + 24.)
        .collect();
    pill(ui, rect(origin, widths.iter().sum::<f32>() + 6., 30.));
    let active_x: f32 = widths.iter().take(active).sum();
    let slide = ui.scope_id().with((salt, "slide"));
    let x = ui
        .ctx()
        .animate_value_with_time(slide.with("x"), active_x, 0.2);
    let w = ui.ctx().animate_value_with_time(
        slide.with("w"),
        widths.get(active).copied().unwrap_or(0.),
        0.2,
    );
    ui.painter().rect_filled(
        rect(pos2(origin.x + 3. + x, origin.y + 3.), w, 24.),
        6,
        Color32::from_gray(60),
    );
    let mut x = origin.x + 3.;
    let mut clicked = None;
    for (i, (label, width)) in labels.iter().zip(&widths).enumerate() {
        let r = rect(pos2(x, origin.y + 3.), *width, 24.);
        let resp = ui
            .interact(r, ui.scope_id().with((salt, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if i != active {
            ui.painter()
                .rect_filled(r, 6, motion::hover_fill(ui.ctx(), &resp, 10));
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            if i == active { FG } else { FG2 },
        );
        if resp.clicked() {
            clicked = Some(i);
        }
        x += width;
    }
    clicked
}
/// Width of a mode or model picker label including its padding.
fn label_w(ui: &Ui, label: &str, max_w: f32) -> f32 {
    text_width(ui, label, FontId::proportional(13.5)).min(max_w) + 14.
}
/// Text button used for the mode and model pickers; a newly picked label slides in.
fn label_button(ui: &mut Ui, r: Rect, label: &str, salt: &str) -> Response {
    let resp = hit(ui, r, salt);
    let t = motion::appear(ui.ctx(), ui.scope_id().with((salt, label)), motion::OPEN);
    let pos = pos2(r.left() + 7., r.center().y - 9. + (1. - t) * 5.);
    text_fit(ui, pos, label, 13.5, FG2.gamma_multiply(t), r.width() - 12.);
    resp
}
/// "1,204".
fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    grouped
}
/// "1 session", "1,204 sessions".
fn count_label(n: u64, one: &str, other: &str) -> String {
    format!("{} {}", group_digits(n), if n == 1 { one } else { other })
}
fn short(s: &str, n: usize) -> String {
    let line = s.lines().next().unwrap_or_default();
    if line.chars().count() > n {
        format!("{}...", line.chars().take(n).collect::<String>())
    } else {
        line.into()
    }
}
fn child(ui: &mut Ui, r: Rect, salt: &str) -> Ui {
    let mut sub = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(r));
    sub.set_clip_rect(r.intersect(ui.clip_rect()));
    sub
}
fn stamp(s: &str) -> i64 {
    cloud::parse_time(s).map(|t| t.timestamp()).unwrap_or(0)
}

/// Session list row: grey bullet, title, relative time and a globe for Devin Cloud sessions.
fn row(ui: &mut Ui, e: &Entry, active: bool, height: f32) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let pad = (height - 38.) / 2.;
    let selected = ui
        .ctx()
        .animate_bool_with_time(res.id.with("active"), active, 0.15);
    let alpha = (selected * 18.).max(motion::hover(ui.ctx(), &res) * 11.);
    ui.painter()
        .rect_filled(r, 7, Color32::from_white_alpha(alpha as u8));
    ui.painter().circle_filled(
        r.min + vec2(14., pad + 9.5),
        2.,
        if active { FG } else { Color32::from_gray(100) },
    );
    let max_w = r.width() - 34.;
    text_fit(ui, r.min + vec2(26., pad), &e.title, 13.5, FG, max_w);
    let sub = if e.cloud {
        format!("{} ·", e.when)
    } else {
        e.when.clone()
    };
    let sub_r = text_fit(
        ui,
        r.min + vec2(26., pad + 19.),
        &sub,
        12.,
        SUB,
        max_w - 18.,
    );
    if e.cloud {
        art::glyph(
            ui.painter(),
            pos2(sub_r.right() + 9., sub_r.center().y + 0.5),
            '\u{e774}',
            11.,
            SUB,
        );
    }
    res.on_hover_text(format!("{}\n{}", e.title, e.hint))
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

struct App {
    desktop: desktop::Desktop,
    background: Vec<sessions::Tab>,
    ctx: Context,
    auth: agent::Auth,
    hub: agent::Hub,
    cloud: cloud::CloudState,
    catalog: agent::ModelCatalog,
    git: git::GitState,
    github: github::GithubPrs,
    transport: Option<agent::Transport>,
    chat: agent::Chat,
    chatting: bool,
    cloud_mode: bool,
    /// Run new sessions with aicore and your own model (takes precedence over cloud_mode).
    aicore_mode: bool,
    aicore_sessions: Vec<byom::SavedSession>,
    model_probe: byom::ModelProbe,
    call: Option<voice::Call>,
    /// Start a voice call as soon as the current session is connected.
    want_call: bool,
    settings_tab: account::SettingsTab,
    side_panel: rail::SidePanel,
    /// A browser sign-in is in progress (shown on the sign-in screen).
    signing_in: bool,
    /// Focus the title bar search box on the next frame.
    focus_search: bool,
    /// Which screen is showing and when it opened, for the screen transition.
    screen_key: Id,
    screen_since: f64,
    speaker: voice::Speaker,
    focus_prompt: bool,
    editor: editor::Editor,
    ide: ide::IdeState,
    terminal: editor::TerminalPane,
    art: art::Horizon,
    path: PathBuf,
    prefs_path: PathBuf,
    prefs: Prefs,
    sessions: Vec<Session>,
    history_read_only: bool,
    selected: Option<Selection>,
    draft: String,
    attachments: Vec<(String, String)>,
    /// Workspace files and folders for the composer's + menu.
    context: add_menu::ContextIndex,
    /// Search and selection state for the composer's / menu.
    slash: slash_menu::SlashState,
    /// Search state for the composer's model picker.
    model_picker_state: model_picker::PickerState,
    search: String,
    folder: PathBuf,
    notice: String,
    sidebar: bool,
    view: View,
    nav_history: Vec<View>,
    nav_pos: usize,
    tools_tab: tools_view::ToolsTab,
    model_filter: String,
    skill_filter: String,
    renaming: bool,
    rename_buf: String,
}

impl App {
    pub fn goto_view(&mut self, v: View) {
        if self.view != v {
            self.nav_history.truncate(self.nav_pos + 1);
            self.nav_history.push(v);
            self.nav_pos = self.nav_history.len() - 1;
            self.view = v;
        }
    }

    pub fn open_tools(&mut self, tab: tools_view::ToolsTab) {
        self.tools_tab = tab;
        self.goto_view(View::Tools);
    }

    /// Dimmed horizon behind the chat and tools screens so text stays readable.
    pub fn backdrop(&mut self, ui: &Ui, area: Rect) {
        let painted = self.art.background(ui, area);
        ui.painter()
            .rect_filled(painted, 0, Color32::from_black_alpha(205));
    }

    /// Mic (Windows voice typing) and waveform (live voice call) buttons ending at right.
    /// Returns the left edge of the mic button.
    pub fn voice_buttons(&mut self, ui: &mut Ui, right: f32, y: f32) -> f32 {
        let p = ui.painter().clone();
        let wave_r = Rect::from_center_size(pos2(right - 13., y), vec2(26., 26.));
        let mic_r = Rect::from_center_size(pos2(right - 41., y), vec2(26., 26.));
        let mic = hit(ui, mic_r, "voice_mic").on_hover_text(voice::DICTATION_TIP);
        if mic.clicked() {
            self.focus_prompt = true;
            if let Err(hint) = voice::start_dictation() {
                self.notice = hint.into();
            }
        }
        art::glyph_resp(ui, mic_r.center(), '\u{e720}', 13., FG2, &mic);
        let in_call = self.call.is_some() || self.want_call;
        if in_call {
            p.rect_filled(wave_r, 6, Color32::from_rgb(38, 60, 104));
        }
        let wave_tip = if in_call {
            "End voice call"
        } else {
            "Start a voice call with Devin"
        };
        let wave = hit(ui, wave_r, "voice_wave").on_hover_text(wave_tip);
        if wave.clicked() {
            if in_call {
                self.end_call();
            } else {
                self.start_call();
            }
        }
        art::icon_resp(
            ui,
            wave_r.center(),
            snapicon::Icon::Waveform,
            13.5,
            if in_call { BLUE } else { FG2 },
            &wave,
        );
        mic_r.left()
    }

    /// Like the Devin app's call button: calls the open session, or starts a new one for the call.
    pub fn start_call(&mut self) {
        if !self.aicore_mode && !self.auth.is_ready() {
            self.login();
            return;
        }
        if !(self.chatting && self.transport.is_some()) {
            let prompt = self.draft.trim().to_owned();
            // A voice-only connection has no startup prompt to carry the files.
            let atts = if prompt.is_empty() {
                Vec::new()
            } else {
                std::mem::take(&mut self.attachments)
            };
            if self.aicore_mode {
                self.connect_aicore_session(None, "Voice call".into(), prompt, atts);
            } else if self.cloud_mode {
                self.connect_cloud_session(None, "Voice call".into(), prompt, atts);
            } else {
                self.connect_session(None, "Voice call".into(), prompt, atts);
            }
        }
        self.want_call = self.chatting;
    }

    /// Reloads GitHub PRs for the signed-in user and for every repo a local session ran in.
    pub fn refresh_github(&mut self) {
        let mut repos = vec![self.folder.clone()];
        repos.extend(self.hub.sessions.iter().map(|s| s.cwd.clone()));
        repos.sort();
        repos.dedup();
        self.github.refresh(self.ctx.clone(), repos);
    }

    pub fn end_call(&mut self) {
        self.call = None;
        self.want_call = false;
        self.speaker.stop();
    }

    pub fn save_prefs(&mut self) {
        if let Err(e) = store::save_prefs(&self.prefs_path, &self.prefs) {
            self.notice = format!("Could not save preferences: {e}");
        }
    }

    pub fn mode_for(&self, aicore: bool) -> String {
        if aicore {
            self.prefs.aicore.effective_mode().id().to_string()
        } else if !self.prefs.mode.is_empty() {
            self.prefs.mode.clone()
        } else if !self.hub.default_mode.is_empty() {
            self.hub.default_mode.clone()
        } else {
            "accept-edits".into()
        }
    }

    pub fn model_for(&self, aicore: bool) -> String {
        if aicore {
            self.prefs.aicore.effective_model()
        } else if !self.prefs.model.is_empty() {
            self.prefs.model.clone()
        } else {
            self.hub.default_model.clone()
        }
    }

    pub fn thought_for(&self) -> String {
        if !self.prefs.thought_level.is_empty() {
            self.prefs.thought_level.clone()
        } else {
            self.hub.default_thought.clone()
        }
    }

    pub fn speed_for(&self) -> String {
        if !self.prefs.speed.is_empty() {
            self.prefs.speed.clone()
        } else if !self.hub.default_speed.is_empty() {
            self.hub.default_speed.clone()
        } else {
            "standard".into()
        }
    }

    pub fn set_folder(&mut self, dir: PathBuf) {
        self.folder = dir.clone();
        self.ide.open_folder(&dir);
        self.prefs.recent_folders.retain(|f| f != &dir);
        self.prefs.recent_folders.insert(0, dir.clone());
        self.prefs.recent_folders.truncate(8);
        self.save_prefs();
        self.editor.refresh();
        self.git.refresh(self.ctx.clone(), &self.folder);
        if self.hub.ready {
            self.hub.refresh_all(&self.folder);
        }
    }

    pub fn pick_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            if self.chatting {
                self.open_new();
            }
            self.set_folder(folder);
        }
    }

    pub fn attach_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_directory(&self.folder)
            .pick_file()
        {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            self.attach_path(&path, name);
        }
    }

    /// Attaches a text file up to 200 KB as context named `name`.
    pub fn attach_path(&mut self, path: &std::path::Path, name: String) {
        match fs::metadata(path) {
            Ok(m) if m.len() <= 200_000 => match fs::read_to_string(path) {
                Ok(content) if !content.contains('\0') => self.attachments.push((name, content)),
                Ok(_) => self.notice = "Binary files cannot be attached as text context.".into(),
                Err(e) => self.notice = format!("Could not read file: {e}"),
            },
            Ok(_) => self.notice = "Attach text files up to 200 KB.".into(),
            Err(e) => self.notice = e.to_string(),
        }
    }

    /// Cloud, local and draft sessions merged and sorted by most recent activity.
    pub fn entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        for cs in &self.cloud.snap.sessions {
            out.push(Entry {
                sel: Selection::Cloud(cs.id.clone()),
                title: cs.title.clone(),
                when: cloud::format_relative_time(&cs.updated_at),
                hint: format!("Devin Cloud · {:.2} ACUs", cs.acus),
                stamp: stamp(&cs.updated_at),
                cloud: true,
                cwd: PathBuf::new(),
                done: cs.done || self.prefs.done_ids.contains(&cs.id),
            });
        }
        for s in &self.hub.sessions {
            let when = cloud::format_relative_time(&s.updated_at);
            out.push(Entry {
                sel: Selection::Remote(s.id.clone()),
                title: s.title.clone(),
                when: if s.is_locked {
                    format!("{when} · Live")
                } else {
                    when
                },
                hint: s.cwd.display().to_string(),
                stamp: stamp(&s.updated_at),
                cloud: false,
                cwd: s.cwd.clone(),
                done: self.prefs.done_ids.contains(&s.id),
            });
        }
        for a in &self.aicore_sessions {
            if self.prefs.bots.iter().any(|bot| bot.id == a.id) {
                continue;
            }
            let iso = byom::iso(a.updated);
            out.push(Entry {
                sel: Selection::Aicore(a.id.clone()),
                title: a.title.clone(),
                when: format!("{} · aicore", cloud::format_relative_time(&iso)),
                hint: format!("aicore · {} · {}", a.model, a.workspace.display()),
                stamp: a.updated,
                cloud: false,
                cwd: a.workspace.clone(),
                done: self.prefs.done_ids.contains(&a.id),
            });
        }
        for (i, d) in self.sessions.iter().enumerate() {
            if d.agent_id.is_some() {
                continue;
            }
            out.push(Entry {
                sel: Selection::Draft(i),
                title: d.prompt.clone(),
                when: format!("{} · Draft", cloud::format_relative_time(&d.day)),
                hint: d.folder.display().to_string(),
                stamp: stamp(&d.day),
                cloud: false,
                cwd: d.folder.clone(),
                done: d.done,
            });
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.stamp));
        out
    }

    pub fn open_entry(&mut self, e: Entry) {
        match e.sel {
            Selection::Cloud(id) => self.open_cloud(id),
            Selection::Remote(id) => self.open_remote(id, e.cwd, e.title),
            Selection::Draft(i) => self.open_draft(i),
            Selection::Aicore(id) => self.open_aicore(id, e.cwd, e.title),
        }
    }

    pub fn is_done(&self, sel: &Selection) -> bool {
        match sel {
            Selection::Remote(id) | Selection::Cloud(id) | Selection::Aicore(id) => {
                self.prefs.done_ids.contains(id)
            }
            Selection::Draft(i) => self.sessions.get(*i).is_some_and(|s| s.done),
        }
    }

    pub fn toggle_done(&mut self, sel: Selection) {
        match sel {
            Selection::Remote(id) | Selection::Cloud(id) | Selection::Aicore(id) => {
                if !self.prefs.done_ids.remove(&id) {
                    self.prefs.done_ids.insert(id);
                }
                self.save_prefs();
            }
            Selection::Draft(i) if i < self.sessions.len() => {
                let mut items = self.sessions.clone();
                items[i].done = !items[i].done;
                self.persist(items);
            }
            _ => {}
        }
    }

    pub fn delete_session(&mut self, sel: Selection) {
        if self.tab_busy(&sel) {
            self.notice = "Stop Devin before deleting the active session.".into();
            return;
        }
        match sel {
            Selection::Remote(id) => {
                self.prefs.done_ids.remove(&id);
                self.save_prefs();
                self.hub.delete_session(&id);
                self.close_selection(&Selection::Remote(id.clone()));
                self.notice = format!("Deleted session {id}");
            }
            Selection::Cloud(id) => {
                self.cloud.archive_session(self.ctx.clone(), id);
            }
            Selection::Aicore(id) => {
                self.prefs.done_ids.remove(&id);
                self.save_prefs();
                self.notice = match aicore::store::delete(&id) {
                    Ok(()) => format!("Deleted aicore session {id}"),
                    Err(e) => format!("Could not delete session: {e}"),
                };
                self.close_selection(&Selection::Aicore(id));
                self.refresh_aicore_sessions();
            }
            Selection::Draft(i) if i < self.sessions.len() => {
                let mut items = self.sessions.clone();
                items.remove(i);
                if self.persist(items) {
                    self.close_selection(&Selection::Draft(i));
                    self.draft_indices(Some(i));
                    self.notice = "Deleted draft".into();
                }
            }
            _ => {}
        }
    }

    pub fn open_new(&mut self) {
        self.park_chat();
        if self.view == View::Tools {
            self.goto_view(View::Sessions);
        }
    }

    pub fn open_remote(&mut self, id: String, cwd: PathBuf, title: String) {
        if self.resume_tab(&Selection::Remote(id.clone())) {
            return;
        }
        if !cwd.as_os_str().is_empty() && cwd.is_dir() {
            self.set_folder(cwd);
        }
        self.selected = Some(Selection::Remote(id.clone()));
        if self.view == View::Tools || self.view == View::Editor {
            self.goto_view(View::Sessions);
        }
        self.connect_session(Some(id), title, String::new(), Vec::new());
    }

    pub fn open_cloud(&mut self, id: String) {
        if self.resume_tab(&Selection::Cloud(id.clone())) {
            return;
        }
        let title = self
            .cloud
            .snap
            .sessions
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| id.clone());
        self.selected = Some(Selection::Cloud(id.clone()));
        if self.view == View::Tools || self.view == View::Editor {
            self.goto_view(View::Sessions);
        }
        self.connect_cloud_session(Some(id), title, String::new(), Vec::new());
    }

    pub fn open_draft(&mut self, i: usize) {
        if self.resume_tab(&Selection::Draft(i)) {
            return;
        }
        if i >= self.sessions.len() {
            return;
        }
        let s = self.sessions[i].clone();
        if s.folder.is_dir() {
            self.set_folder(s.folder.clone());
        }
        if let Some(aid) = s.agent_id {
            self.open_remote(aid, s.folder, s.prompt);
            return;
        }
        self.transport = None;
        self.chat = Default::default();
        self.chatting = false;
        self.selected = Some(Selection::Draft(i));
        self.draft = s.prompt;
        self.goto_view(View::Sessions);
    }

    pub fn persist(&mut self, items: Vec<Session>) -> bool {
        match store::save_history(&self.path, &items, self.history_read_only) {
            Ok(()) => {
                self.sessions = items;
                true
            }
            Err(e) => {
                self.notice = e.to_string();
                false
            }
        }
    }

    fn submit(&mut self, run: bool) {
        if run && !self.aicore_mode && !self.auth.is_ready() {
            self.login();
            return;
        }
        let prompt = self.draft.trim().to_owned();
        if prompt.is_empty() {
            self.notice = "Type a prompt first.".into();
            return;
        }
        if !run {
            let mut items = self.sessions.clone();
            items.insert(
                0,
                Session {
                    agent_id: None,
                    prompt,
                    folder: self.folder.clone(),
                    done: false,
                    day: Local::now().date_naive().to_string(),
                },
            );
            if self.persist(items) {
                self.draft_indices(None);
                self.selected = None;
                self.notice = "Draft saved locally".into();
                self.draft.clear();
            }
            return;
        }
        let atts = std::mem::take(&mut self.attachments);
        let title = short(&prompt, 64);
        if self.aicore_mode {
            self.connect_aicore_session(None, title, prompt, atts);
        } else if self.cloud_mode {
            self.connect_cloud_session(None, title, prompt, atts);
        } else {
            self.connect_session(None, title, prompt, atts);
        }
    }

    fn submit_background(&mut self) {
        self.submit(true);
        if self.chatting {
            let title = self.chat.title.clone();
            self.park_chat();
            self.notice = format!("Started \"{}\" in background", short(&title, 48));
        }
    }

    pub fn open_terminal(&mut self) {
        self.notice = match platform::open_terminal(&self.folder) {
            Ok(()) => "Opened in a new terminal".into(),
            Err(e) => format!("Could not open terminal: {e}"),
        };
    }

    fn share_session(&mut self) {
        if self.chatting && self.chat.is_cloud && !self.chat.web_url.is_empty() {
            cloud::open_url(&self.chat.web_url);
        } else if let Some(id) = self.chat.id.clone() {
            self.ctx.copy_text(id.clone());
            self.notice = format!("Copied session ID {id}");
        } else {
            self.notice = "Open a session to share it.".into();
        }
    }

    /// Menu behind the "..." button in the sidebar and the chevron in the title bar.
    fn app_menu(&mut self, anchor: &Response) {
        let mut action = None;
        motion::menu(anchor, 200., |ui| {
            for (view, label) in [
                (View::Sessions, "Agents view"),
                (View::Editor, "IDE view (RSCode)"),
                (View::Split, "Split view"),
                (View::Browser, "Browser"),
                (View::Tools, "Tools & billing"),
            ] {
                if ui.selectable_label(self.view == view, label).clicked() {
                    action = Some(Some(view));
                }
            }
            ui.separator();
            if ui
                .selectable_label(self.terminal.open, "Terminal")
                .clicked()
            {
                self.terminal.open = !self.terminal.open;
            }
            if ui.button("Open folder...").clicked() {
                action = Some(None);
            }
            if ui.button("Refresh sessions").clicked() {
                if self.hub.ready {
                    self.hub.refresh_sessions();
                } else {
                    self.hub.start(self.ctx.clone(), &self.folder);
                }
                self.cloud.refresh(self.ctx.clone());
            }
            ui.separator();
            if self.auth.is_ready() {
                if ui.button("Sign out").clicked() {
                    self.log_out();
                }
            } else if ui.button("Sign in with Devin").clicked() {
                self.login();
            }
        });
        match action {
            Some(Some(view)) => self.goto_view(view),
            Some(None) => self.pick_folder(),
            None => {}
        }
    }

    fn title_bar(&mut self, ui: &mut Ui, screen: Rect) {
        let bar = rect(screen.min, screen.width(), TOP_BAR);
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let drag = ui.interact(
            bar,
            ui.scope_id().with("title_drag"),
            Sense::click_and_drag(),
        );
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let y = bar.center().y;
        let p = ui.painter().clone();

        // Caption buttons at the top right (minimize, maximize / restore, close) on Windows and Linux.
        // macOS keeps its native traffic lights at the top left, drawn over the title bar.
        const CAPTION_W: f32 = 46.;
        let mac = cfg!(target_os = "macos");
        let captions = [
            ('\u{e921}', "Minimize"),
            if maximized {
                ('\u{e923}', "Restore down")
            } else {
                ('\u{e922}', "Maximize")
            },
            ('\u{e8bb}', "Close"),
        ];
        let caption_w = if mac { 0. } else { CAPTION_W * 3. };
        for (i, (glyph, tip)) in captions.into_iter().enumerate().filter(|_| !mac) {
            let r = rect(
                pos2(bar.right() - CAPTION_W * (3 - i) as f32, bar.top()),
                CAPTION_W,
                TOP_BAR,
            );
            let resp = ui
                .interact(r, ui.scope_id().with(("caption", i)), Sense::click())
                .on_hover_text(tip);
            let t = motion::hover(&ctx, &resp);
            let (fill, ink) = if i == 2 {
                (
                    Color32::from_rgb(196, 43, 28).gamma_multiply(t),
                    FG2.lerp_to_gamma(Color32::WHITE, t),
                )
            } else {
                (
                    Color32::from_white_alpha((t * 18.) as u8),
                    FG2.lerp_to_gamma(FG, t),
                )
            };
            p.rect_filled(r, 0, fill);
            art::glyph(&p, r.center(), glyph, 10., ink);
            if resp.clicked() {
                ctx.send_viewport_cmd(match i {
                    0 => ViewportCommand::Minimized(true),
                    1 => ViewportCommand::Maximized(!maximized),
                    _ => ViewportCommand::Close,
                });
            }
        }

        // Sidebar toggle with the views menu chevron.
        let in_ide = self.view == View::Editor;
        if in_ide {
            p.rect_filled(bar, 0, Color32::from_rgb(20, 20, 20));
            p.line_segment(
                [pos2(bar.left(), bar.bottom()), pos2(bar.right(), bar.bottom())],
                Stroke::new(1., Color32::from_white_alpha(12)),
            );
        }
        let sb = rect(
            pos2(bar.left() + if mac { 80. } else { 10. }, y - 14.),
            if in_ide { 28. } else { 54. },
            28.,
        );
        if !in_ide {
            pill(ui, sb);
        }
        let panel_r = rect(sb.min, if in_ide { 28. } else { 30. }, 28.);
        let panel = hit(ui, panel_r, "tb_panel").on_hover_text("Toggle sidebar");
        if panel.clicked() {
            if in_ide && self.ide.engine == ide::IdeEngine::RsCode {
                self.ide
                    .run_command("workbench.action.toggleSidebarVisibility");
            } else {
                self.sidebar = !self.sidebar;
            }
        }
        art::icon_resp(
            ui,
            panel_r.center() + vec2(if in_ide { 0. } else { 2. }, 0.),
            snapicon::Icon::PanelLeft,
            13.5,
            FG2,
            &panel,
        );
        if !in_ide {
            let views_r = rect(sb.min + vec2(30., 0.), 24., 28.);
            let views = hit(ui, views_r, "tb_views").on_hover_text("Views");
            art::chevron(&p, views_r.center() + vec2(-2., 0.), vec2(0., 1.), FG2);
            self.app_menu(&views);
        }

        // Back / forward through visited views.
        let nav = rect(pos2(sb.right() + if in_ide { 2. } else { 6. }, y - 14.), 52., 28.);
        if !in_ide {
            pill(ui, nav);
        }
        let back_ok = self.nav_pos > 0;
        let fwd_ok = self.nav_pos + 1 < self.nav_history.len();
        let back_r = rect(nav.min, 26., 28.);
        if hit(ui, back_r, "tb_back").clicked() && back_ok {
            self.nav_pos -= 1;
            self.view = self.nav_history[self.nav_pos];
        }
        art::chevron(
            &p,
            back_r.center(),
            vec2(-1., 0.),
            if back_ok { FG2 } else { SUB },
        );
        let fwd_r = rect(nav.min + vec2(26., 0.), 26., 28.);
        if hit(ui, fwd_r, "tb_fwd").clicked() && fwd_ok {
            self.nav_pos += 1;
            self.view = self.nav_history[self.nav_pos];
        }
        art::chevron(
            &p,
            fwd_r.center(),
            vec2(1., 0.),
            if fwd_ok { FG2 } else { Color32::from_gray(90) },
        );

        // Mode switcher matching Devin Desktop: Agents <-> IDE (RSCode + Devin AI).
        let mode_label = if in_ide { "IDE" } else { "Agents" };
        let mode_w = text_width(ui, mode_label, semi(13.)) + 32.;
        let mode_r = rect(pos2(nav.right() + 6., y - 14.), mode_w, 28.);
        let mode_btn = hit(ui, mode_r, "tb_mode").on_hover_text(format!(
            "Switch between Agents view and IDE view ({}E)",
            platform::SHORTCUT
        ));
        if mode_btn.hovered() {
            pill(ui, mode_r);
        }
        p.text(
            pos2(mode_r.left() + 10., y),
            Align2::LEFT_CENTER,
            mode_label,
            semi(13.),
            if in_ide || mode_btn.hovered() { FG } else { FG2 },
        );
        art::chevron(
            &p,
            pos2(mode_r.right() - 12., y),
            vec2(0., 1.),
            if in_ide || mode_btn.hovered() { FG } else { SUB },
        );
        let mut mode_pick = None;
        motion::menu(&mode_btn, 226., |ui| {
            for (idx, icon, label, active) in [
                (0u8, snapicon::Icon::Bot, "Agents view", !in_ide),
                (1u8, snapicon::Icon::Code, "IDE view", in_ide),
            ] {
                let (r, resp) = hover_row(ui, 32.);
                if active {
                    ui.painter().rect_filled(r, 7, Color32::from_white_alpha(14));
                }
                snapicon::paint_resp(
                    ui,
                    pos2(r.left() + 16., r.center().y),
                    icon,
                    13.5,
                    if active || resp.hovered() { FG } else { FG2 },
                    &resp,
                );
                ui.painter().text(
                    pos2(r.left() + 34., r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    if active { semi(13.5) } else { FontId::proportional(13.5) },
                    FG,
                );
                if active {
                    art::glyph(ui.painter(), pos2(r.right() - 14., r.center().y), '', 12., FG);
                }
                if resp.clicked() {
                    mode_pick = Some(idx);
                    ui.close();
                }
            }
            ui.add_space(3.);
            ui.separator();
            ui.add_space(2.);
            for (idx, icon, label) in [
                (2u8, snapicon::Icon::FileText, "Built-in Rust editor"),
                (3u8, snapicon::Icon::Globe, "Browser preview"),
                (4u8, snapicon::Icon::Wrench, "Tools & billing"),
            ] {
                let (r, resp) = hover_row(ui, 30.);
                snapicon::paint_resp(
                    ui,
                    pos2(r.left() + 16., r.center().y),
                    icon,
                    13.,
                    if resp.hovered() { FG } else { FG2 },
                    &resp,
                );
                ui.painter().text(
                    pos2(r.left() + 34., r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    FG2,
                );
                if resp.clicked() {
                    mode_pick = Some(idx);
                    ui.close();
                }
            }
        });
        match mode_pick {
            Some(0) => self.goto_view(View::Sessions),
            Some(1) => {
                self.ide.engine = ide::IdeEngine::RsCode;
                self.goto_view(View::Editor);
            }
            Some(2) => {
                self.ide.engine = ide::IdeEngine::BuiltIn;
                self.goto_view(View::Editor);
            }
            Some(3) => self.goto_view(View::Browser),
            Some(4) => self.goto_view(View::Tools),
            _ => {}
        }

        // Search across sessions, centered on the window.
        if in_ide {
            self.ide_title_bar_extras(ui, bar, mode_r.right() + 6., bar.right() - caption_w - 6.);
        } else {
            let search_min_left = mode_r.right() + 12.;
            let search_max_right = bar.right() - caption_w - 112.;
            let avail_search = (search_max_right - search_min_left).max(140.);
            let search_w = (screen.width() - 580.).clamp(140., 580.).min(avail_search);
            let search_cx = bar
                .center()
                .x
                .clamp(search_min_left + search_w * 0.5, search_max_right - search_w * 0.5);
            let search = Rect::from_center_size(pos2(search_cx, y), vec2(search_w, 28.));
            pill(ui, search);
            art::glyph(&p, pos2(search.left() + 16., y), '\u{e721}', 12., SUB);
            let search_resp = ui.place(
                Rect::from_min_max(
                    pos2(search.left() + 30., y - 10.),
                    pos2(search.right() - 34., y + 10.),
                ),
                TextEdit::singleline(&mut self.search)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(13.))
                    .hint_text(RichText::new("Search sessions").color(SUB)),
            );
            if std::mem::take(&mut self.focus_search) {
                search_resp.request_focus();
            }
            if search_resp.changed() {
                self.sidebar = true;
                self.side_panel = rail::SidePanel::Sessions;
                if self.view != View::Sessions {
                    self.goto_view(View::Sessions);
                }
            }
            let refresh_r = Rect::from_center_size(pos2(search.right() - 16., y), vec2(24., 22.));
            let refresh = hit(ui, refresh_r, "tb_refresh")
                .on_hover_text("Refresh sessions, usage and pull requests");
            if refresh.clicked() {
                if self.hub.ready {
                    self.hub.refresh_sessions();
                } else {
                    self.hub.start(self.ctx.clone(), &self.folder);
                }
                self.cloud.refresh(self.ctx.clone());
                self.git.refresh(self.ctx.clone(), &self.folder);
                self.refresh_github();
            }
            art::glyph_resp(ui, refresh_r.center(), '\u{e72c}', 12., FG2, &refresh);

            // Share, new session, split editor.
            let actions = rect(pos2(bar.right() - caption_w - 100., y - 14.), 92., 28.);
            pill(ui, actions);
            let share_r = Rect::from_center_size(pos2(actions.left() + 16., y), vec2(26., 24.));
            let share = hit(ui, share_r, "tb_share").on_hover_text("Share session");
            if share.clicked() {
                self.share_session();
            }
            art::glyph_resp(ui, share_r.center(), '\u{e72d}', 12.5, FG2, &share);
            let new_r = Rect::from_center_size(pos2(actions.left() + 46., y), vec2(26., 24.));
            let new_btn = hit(ui, new_r, "tb_new").on_hover_text("New session");
            if new_btn.clicked() {
                self.open_new();
                self.goto_view(View::Sessions);
            }
            art::glyph_resp(ui, new_r.center(), '\u{e710}', 12., FG2, &new_btn);
            let split_r = Rect::from_center_size(pos2(actions.left() + 76., y), vec2(26., 24.));
            let split = hit(ui, split_r, "tb_split").on_hover_text("Split editor");
            if split.clicked() {
                let next = if self.view == View::Split {
                    View::Sessions
                } else {
                    View::Split
                };
                self.goto_view(next);
            }
            art::glyph_resp(ui, split_r.center(), '\u{e8c8}', 12.5, FG2, &split);
        }
    }

    fn navigation(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, CHROME);
        let head_y = r.top() + 20.;
        p.text(
            pos2(r.left() + 16., head_y),
            Align2::LEFT_CENTER,
            "Sessions",
            semi(15.),
            FG,
        );

        let more_r = Rect::from_center_size(pos2(r.right() - 66., head_y), vec2(24., 22.));
        let more = hit(ui, more_r, "nav_more").on_hover_text("More");
        art::glyph_resp(ui, more_r.center(), '\u{e712}', 12., FG2, &more);
        if self.cloud.snap.connected {
            p.circle_filled(more_r.center() + vec2(7., -7.), 3., BLUE);
        }
        self.app_menu(&more);

        let inbox_r = Rect::from_center_size(pos2(r.right() - 40., head_y), vec2(24., 22.));
        let inbox = hit(ui, inbox_r, "nav_inbox").on_hover_text("MCP servers and tools");
        if inbox.clicked() {
            self.open_tools(tools_view::ToolsTab::Mcp);
        }
        art::icon_resp(ui, inbox_r.center(), snapicon::Icon::Inbox, 13.5, FG2, &inbox);
        if self
            .hub
            .mcp_servers
            .iter()
            .any(|m| !m.disabled && m.status == "error")
        {
            p.circle_filled(inbox_r.center() + vec2(7., -7.), 3., RED);
        }

        let hide_r = Rect::from_center_size(pos2(r.right() - 16., head_y), vec2(24., 22.));
        let hide = hit(ui, hide_r, "nav_hide").on_hover_text("Hide sidebar");
        if hide.clicked() {
            self.sidebar = false;
        }
        art::icon_resp(ui, hide_r.center(), snapicon::Icon::PanelLeft, 13.5, FG2, &hide);

        let new = rect(pos2(r.left() + 10., r.top() + 40.), r.width() - 20., 30.);
        p.rect_filled(new, 7, Color32::from_gray(38));
        let new_resp = ui
            .interact(new, ui.scope_id().with("nav_new"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(new, 7, motion::hover_fill(ui.ctx(), &new_resp, 10));
        art::glyph_resp(
            ui,
            pos2(new.left() + 16., new.center().y),
            '\u{e710}',
            11.5,
            FG,
            &new_resp,
        );
        p.text(
            pos2(new.left() + 32., new.center().y),
            Align2::LEFT_CENTER,
            "New session",
            FontId::proportional(13.5),
            FG,
        );
        if new_resp.clicked() {
            self.open_new();
            self.goto_view(View::Sessions);
        }

        let query = self.search.to_lowercase();
        let entries: Vec<Entry> = self
            .entries()
            .into_iter()
            .filter(|e| {
                query.is_empty()
                    || e.title.to_lowercase().contains(&query)
                    || e.hint.to_lowercase().contains(&query)
                    || (self.selected.as_ref() == Some(&e.sel) && self.chat.matches_text(&query))
            })
            .collect();
        let mut list = child(
            ui,
            Rect::from_min_max(
                pos2(r.left() + 6., new.bottom() + 12.),
                pos2(r.right() - 6., r.bottom() - 40.),
            ),
            "sessions",
        );
        let mut open = None;
        ScrollArea::vertical().show(&mut list, |ui| {
            self.tab_list(ui);
            for (done, icon, label) in [(false, '\u{e823}', "Recent"), (true, '\u{e930}', "Done")] {
                let (head, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
                art::glyph(
                    ui.painter(),
                    pos2(head.left() + 14., head.center().y),
                    icon,
                    12.,
                    SUB,
                );
                ui.painter().text(
                    pos2(head.left() + 30., head.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    SUB,
                );
                for (n, e) in entries.iter().filter(|e| e.done == done).enumerate() {
                    let active = self.selected.as_ref() == Some(&e.sel);
                    // Rows cascade in when the sidebar opens or a new session appears.
                    let delay = n.min(14) as f32 * 0.025;
                    let t = motion::appear_after(
                        ui.ctx(),
                        ui.scope_id().with(("row", done, n)),
                        delay,
                        0.3,
                    );
                    let opacity = ui.opacity();
                    ui.multiply_opacity(t);
                    let clicked = row(ui, e, active, 45.);
                    ui.set_opacity(opacity);
                    if clicked {
                        open = Some(e.clone());
                    }
                }
                ui.add_space(12.);
            }
        });
        if let Some(e) = open {
            self.open_entry(e);
        }

        let online = self.cloud.snap.connected || self.hub.ready;
        let base = pos2(r.left() + 24., r.bottom() - 14.);
        art::status_mark(
            &p,
            base,
            if online {
                Color32::from_rgb(80, 225, 95)
            } else {
                SUB
            },
        );
        let status = if self.cloud.snap.connected && !self.cloud.snap.billing.org_name.is_empty() {
            format!(
                "{} · {} local sessions",
                self.cloud.snap.billing.org_name,
                self.hub.sessions.len()
            )
        } else if self.hub.ready {
            format!("Devin ACP {} connected", self.hub.agent_version)
        } else {
            "Connecting to Devin...".into()
        };
        if hit(
            ui,
            Rect::from_center_size(base + vec2(0., -8.), vec2(22., 26.)),
            "nav_status",
        )
        .on_hover_text(status)
        .clicked()
        {
            self.open_tools(tools_view::ToolsTab::Account);
        }
    }

    /// Lets the borderless window be resized from its edges.
    fn resize_edges(&self, ui: &Ui, screen: Rect) {
        let ctx = ui.ctx();
        // macOS resizes natively; elsewhere the window is borderless and resizes from its edges.
        if cfg!(target_os = "macos") || ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let Some(pos) = ctx.pointer_hover_pos() else {
            return;
        };
        let margin = 5.;
        let west = pos.x < screen.left() + margin;
        let east = pos.x > screen.right() - margin;
        let north = pos.y < screen.top() + margin;
        let south = pos.y > screen.bottom() - margin;
        let (direction, cursor) = match (west, east, north, south) {
            (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
            (_, true, true, _) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
            (true, _, _, true) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
            (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
            (true, ..) => (ResizeDirection::West, CursorIcon::ResizeWest),
            (_, true, ..) => (ResizeDirection::East, CursorIcon::ResizeEast),
            (_, _, true, _) => (ResizeDirection::North, CursorIcon::ResizeNorth),
            (_, _, _, true) => (ResizeDirection::South, CursorIcon::ResizeSouth),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.poll_background();
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0, CHROME);
        self.art.canvas = Rect::from_min_max(screen.min + vec2(0., TOP_BAR), screen.max);
        self.title_bar(ui, screen);

        let mut area = Rect::from_min_max(screen.min + vec2(0., TOP_BAR), screen.max);
        let ease = emath::easing::cubic_out;

        // Terminal drawer slides up from the bottom edge.
        let term_t = ctx.animate_bool_with_time_and_easing(
            Id::unique("terminal_open"),
            self.terminal.open,
            motion::OPEN,
            ease,
        );
        if term_t > 0. {
            let th = (area.height() * 0.28).clamp(150., 300.);
            let shown = th * term_t;
            let term_rect = rect(pos2(area.min.x, area.max.y - shown), area.width(), th);
            area.max.y -= shown;
            let mut drawer = ui.new_child(
                UiBuilder::new()
                    .id_salt("terminal_drawer")
                    .max_rect(term_rect),
            );
            drawer.set_clip_rect(term_rect.intersect(screen));
            self.terminal_drawer(&mut drawer, term_rect);
        }

        // Until someone is signed in only the sign-in screen shows; afterwards the icon rail is always there.
        let signed_in = self.auth.is_ready() || self.prefs.aicore_only;
        if signed_in {
            self.desktop_shortcuts(&ctx);
            if self.view != View::Editor {
                self.rail(ui, rect(area.min, rail::RAIL_W, area.height()));
                area.min.x += rail::RAIL_W;
            }
        }

        // Sidebar slides in from the left and pushes the screen over.
        let side_open =
            signed_in && self.sidebar && matches!(self.view, View::Sessions | View::Tools);
        let side_t = ctx.animate_bool_with_time_and_easing(
            Id::unique("sidebar_open"),
            side_open,
            motion::OPEN,
            ease,
        );
        if side_t > 0. {
            let shown = SIDEBAR_W * side_t;
            let full = rect(
                pos2(area.min.x + shown - SIDEBAR_W, area.min.y),
                SIDEBAR_W,
                area.height(),
            );
            let mut side = ui.new_child(UiBuilder::new().id_salt("sidebar").max_rect(full));
            side.set_clip_rect(rect(area.min, shown, area.height()));
            self.side_panel_ui(&mut side, full);
            area.min.x += shown;
        }

        // Each new screen fades in while rising into place.
        let key = Id::unique((self.view, self.chatting, &self.chat.title, signed_in));
        let now = ctx.input(|i| i.time);
        if key != self.screen_key {
            self.screen_key = key;
            self.screen_since = now;
        }
        let screen_t = motion::progress(&ctx, now - self.screen_since, 0.32);
        let clip = area;
        let area = area.translate(vec2(0., (1. - screen_t) * 14.));
        let mut content = ui.new_child(UiBuilder::new().id_salt("screen").max_rect(area));
        content.set_clip_rect(clip);
        content.multiply_opacity(screen_t);
        {
            let ui = &mut content;
            match self.view {
                _ if !signed_in => self.login_screen(ui, area),
                View::Sessions => {
                    if self.chatting {
                        self.conversation(ui, area);
                    } else {
                        self.home(ui, area);
                    }
                }
                View::Editor => self.ide_screen(ui, frame, area),
                View::Browser => {
                    let mut page = area;
                    if self.desktop.browser.split && self.chatting {
                        page.min.x = area.center().x;
                        self.conversation(
                            ui,
                            Rect::from_min_max(area.min, pos2(page.left(), area.bottom())),
                        );
                    }
                    if let Some(text) = self.desktop.browser.show(ui, frame, page, self.chatting) {
                        self.attachments.push(("page-selection.txt".into(), text));
                        self.goto_view(View::Sessions);
                        self.focus_prompt = true;
                    }
                }
                View::Split => {
                    let mid = area.min.x + area.width() * 0.48;
                    let left_r = Rect::from_min_max(area.min, pos2(mid - 1., area.max.y));
                    let right_r = Rect::from_min_max(pos2(mid + 1., area.min.y), area.max);
                    ui.painter().line_segment(
                        [pos2(mid, area.min.y), pos2(mid, area.max.y)],
                        Stroke::new(1., Color32::from_gray(45)),
                    );
                    if self.chatting {
                        self.conversation(ui, left_r);
                    } else {
                        self.home(ui, left_r);
                    }
                    self.workspace(ui, right_r);
                }
                View::Tools => self.tools_screen(ui, area),
                View::Settings => self.settings_screen(ui, area),
            }

            if signed_in && self.view == View::Sessions && !self.chatting {
                let c = pos2(area.right() - 30., area.bottom() - 30.);
                let bug = Rect::from_center_size(c, vec2(32., 32.));
                let resp = ui
                    .interact(bug, ui.scope_id().with("diagnostics"), Sense::click())
                    .on_hover_text("Diagnostics: MCP servers and tools")
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().circle_filled(
                    c,
                    16.,
                    Color32::from_gray(32)
                        .lerp_to_gamma(Color32::from_gray(48), motion::hover(ui.ctx(), &resp)),
                );
                ui.painter()
                    .circle_stroke(c, 16., Stroke::new(1., Color32::from_white_alpha(16)));
                art::glyph_resp(ui, c, '\u{ebe8}', 13., FG2, &resp);
                if resp.clicked() {
                    self.open_tools(tools_view::ToolsTab::Mcp);
                }
            }
        }

        if signed_in {
            self.desktop_dialogs(&ctx);
        }
        #[cfg(not(target_os = "linux"))]
        self.desktop.browser.visibility(
            signed_in
                && self.view == View::Browser
                && !self.desktop.palette
                && !self.desktop.inbox
                && !self.desktop.workspaces.open
                && self.chat.permissions.is_empty()
                && !ctx.memory(|m| m.top_modal_layer().is_some()),
        );
        self.ide.sync_visibility(
            &ctx,
            signed_in
                && self.view == View::Editor
                && !self.desktop.palette
                && !self.desktop.inbox
                && !self.desktop.workspaces.open
                && self.chat.permissions.is_empty(),
        );
        self.editor.guard_exit(ui.ctx());
        if !self.notice.is_empty() {
            // Toasts rise and fade in each time the message changes.
            let t = motion::appear(&ctx, Id::unique(("notice", &self.notice)), motion::OPEN);
            let mut toast = ui.new_child(UiBuilder::new().id_salt("toast").max_rect(screen));
            toast.multiply_opacity(t);
            let ui = &mut toast;
            let message = short(&self.notice, 120);
            let w =
                (text_width(ui, &message, FontId::proportional(13.)) + 56.).min(area.width() - 40.);
            let bar = Rect::from_center_size(
                pos2(area.center().x, area.bottom() - 34. + (1. - t) * 18.),
                vec2(w, 32.),
            );
            ui.painter().rect_filled(bar, 9, Color32::from_gray(34));
            ui.painter().rect_stroke(
                bar,
                9,
                Stroke::new(1., Color32::from_white_alpha(16)),
                StrokeKind::Inside,
            );
            text_fit(ui, bar.min + vec2(14., 8.), &message, 13., FG, w - 48.);
            let close =
                Rect::from_center_size(pos2(bar.right() - 18., bar.center().y), vec2(22., 22.));
            let close_resp = hit(ui, close, "notice_close");
            if close_resp.clicked() {
                self.notice.clear();
            }
            art::glyph_resp(ui, close.center(), '\u{e711}', 9., SUB, &close_resp);
        }
        self.resize_edges(ui, screen);
    }
}

fn main() -> eframe::Result {
    let viewport = ViewportBuilder::default()
        .with_title("Devin Rust")
        .with_inner_size([1460., 900.])
        .with_min_inner_size([960., 660.]);
    // macOS: native window with a transparent title bar, so the traffic lights sit on the app's own bar.
    let viewport = if cfg!(target_os = "macos") {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        viewport.with_decorations(false)
    };
    let opts = eframe::NativeOptions {
        viewport,
        wgpu_options: eframe::WgpuConfiguration {
            surface: eframe::SurfaceConfig::LOW_LATENCY,
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "Devin Rust",
        opts,
        Box::new(|cc| {
            let ctx = &cc.egui_ctx;
            // The system UI font (Segoe UI, San Francisco, Ubuntu / Noto / DejaVu), its semibold,
            // and on Windows the Segoe MDL2 icon font. egui's bundled fonts stay as fallbacks.
            let mut fonts = FontDefinitions::default();
            let bundled = fonts
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            let first_readable =
                |paths: Vec<PathBuf>| paths.into_iter().find_map(|path| fs::read(path).ok());
            let (regular, semibold) = platform::ui_fonts();
            let mut semi_family = Vec::new();
            let bundled_icons = include_bytes!("../assets/devin-icons.ttf").to_vec();
            // Position in the proportional family, so icons fall back from Segoe to the bundled font.
            for (name, bytes, position) in [
                ("UI", first_readable(regular), Some(0)),
                ("UISemi", first_readable(semibold), None),
                ("Icons", platform::icon_font(), Some(1)),
                ("BundledIcons", Some(bundled_icons), Some(2)),
            ] {
                let Some(bytes) = bytes else {
                    continue;
                };
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(bytes).into());
                if let Some(position) = position {
                    let list = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
                    list.insert(position.min(list.len()), name.into());
                }
                semi_family.push(name.to_string());
            }
            // Semibold first, then the regular UI font, icons and the bundled fonts as fallbacks.
            semi_family.sort_by_key(|n| match n.as_str() {
                "UISemi" => 0,
                "UI" => 1,
                _ => 2,
            });
            semi_family.extend(bundled);
            fonts
                .families
                .insert(FontFamily::Name("semi".into()), semi_family);
            ctx.set_fonts(fonts);

            let mut visuals = Visuals::dark();
            visuals.window_fill = Color32::from_gray(30);
            visuals.panel_fill = CHROME;
            visuals.extreme_bg_color = Color32::from_gray(18);
            visuals.faint_bg_color = Color32::from_gray(28);
            visuals.window_stroke = Stroke::new(1., Color32::from_white_alpha(18));
            visuals.window_corner_radius = CornerRadius::same(12);
            visuals.menu_corner_radius = CornerRadius::same(10);
            visuals.selection.bg_fill = Color32::from_rgb(44, 66, 104);
            visuals.selection.stroke = Stroke::new(1., FG);
            visuals.hyperlink_color = BLUE;
            for (widget, gray) in [
                (&mut visuals.widgets.inactive, 38),
                (&mut visuals.widgets.hovered, 48),
                (&mut visuals.widgets.active, 58),
                (&mut visuals.widgets.open, 44),
            ] {
                widget.bg_fill = Color32::from_gray(gray);
                widget.weak_bg_fill = Color32::from_gray(gray);
                widget.bg_stroke = Stroke::NONE;
                widget.corner_radius = CornerRadius::same(7);
                widget.expansion = 0.;
            }
            visuals.widgets.inactive.fg_stroke = Stroke::new(1., FG2);
            visuals.widgets.hovered.fg_stroke = Stroke::new(1., FG);
            visuals.widgets.active.fg_stroke = Stroke::new(1., FG);
            visuals.widgets.noninteractive.fg_stroke = Stroke::new(1., FG2);
            visuals.widgets.noninteractive.bg_stroke =
                Stroke::new(1., Color32::from_white_alpha(14));
            ctx.all_styles_mut(|style| {
                style.visuals = visuals.clone();
                style.animation_time = 0.2;
                style.spacing.button_padding = vec2(10., 5.);
                style.spacing.item_spacing = vec2(8., 6.);
                style.spacing.menu_margin = Margin::same(6);
                style
                    .text_styles
                    .insert(TextStyle::Body, FontId::proportional(13.5));
                style
                    .text_styles
                    .insert(TextStyle::Button, FontId::proportional(13.));
                style
                    .text_styles
                    .insert(TextStyle::Small, FontId::proportional(11.5));
                style
                    .text_styles
                    .insert(TextStyle::Monospace, FontId::monospace(12.5));
                style.text_styles.insert(TextStyle::Heading, semi(18.));
            });

            let dir = platform::data_dir().join("DevinRust");
            let path = dir.join("sessions.json");
            let prefs_path = dir.join("prefs.json");
            let history = store::load_for_startup(&path);
            let prefs = store::load_prefs(&prefs_path);
            ctx.set_zoom_factor(prefs.desktop.zoom);
            let folder = env::current_dir()?;

            let mut hub = agent::Hub::default();
            hub.start(ctx.clone(), &folder);
            let mut cloud = cloud::CloudState::default();
            cloud.org_pref = prefs.org_id.clone();
            cloud.refresh(ctx.clone());
            let mut catalog = agent::ModelCatalog::default();
            catalog.fetch(ctx.clone());
            let mut git = git::GitState::default();
            git.refresh(ctx.clone(), &folder);

            Ok(Box::new(App {
                desktop: Default::default(),
                background: Vec::new(),
                ctx: ctx.clone(),
                auth: agent::Auth::check(ctx.clone(), false),
                hub,
                cloud,
                catalog,
                git,
                github: Default::default(),
                chat: Default::default(),
                transport: None,
                chatting: false,
                cloud_mode: prefs.run_in_cloud,
                aicore_mode: prefs.run_with_aicore,
                aicore_sessions: byom::saved_sessions(),
                model_probe: Default::default(),
                call: None,
                want_call: false,
                settings_tab: Default::default(),
                side_panel: Default::default(),
                signing_in: false,
                focus_search: false,
                screen_key: Id::NULL,
                screen_since: 0.,
                speaker: voice::Speaker::default(),
                focus_prompt: false,
                editor: Default::default(),
                ide: Default::default(),
                terminal: Default::default(),
                art: art::Horizon::new(ctx),
                path,
                prefs_path,
                prefs,
                sessions: history.sessions,
                history_read_only: history.read_only,
                selected: None,
                draft: String::new(),
                attachments: Vec::new(),
                context: Default::default(),
                slash: Default::default(),
                model_picker_state: Default::default(),
                search: String::new(),
                folder,
                notice: if history.read_only {
                    store::HISTORY_READ_ONLY_NOTICE.into()
                } else {
                    String::new()
                },
                sidebar: true,
                view: View::Sessions,
                nav_history: vec![View::Sessions],
                nav_pos: 0,
                tools_tab: tools_view::ToolsTab::Mcp,
                model_filter: String::new(),
                skill_filter: String::new(),
                renaming: false,
                rename_buf: String::new(),
            }))
        }),
    )
}
