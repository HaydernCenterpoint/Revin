#![windows_subsystem = "windows"]
mod account;
mod add_menu;
mod agent;
mod agents_window;
mod analysis;
mod art;
mod attachments;
mod audio;
mod automations;
mod board;
mod bots;
mod bots_page;
#[cfg_attr(target_os = "linux", path = "browser_linux.rs")]
mod browser;
mod byom;
mod chat;
mod chat_markdown;
mod cloud;
mod composer;
mod dashboard;
mod desktop;
mod directory;
mod editor;
mod git;
mod github;
mod harness;
mod horizon;
mod ide;
#[cfg(not(windows))]
mod ide_unix;
#[cfg(windows)]
mod ide_win;
mod model_picker;
mod motion;
mod native;
mod ui;
mod pages;
mod platform;
mod quotes;
mod rail;
mod sessions;
mod slash_menu;
mod snapicon;
// Generated SVG coordinates happen to include 3.14 and 6.28.
#[allow(clippy::approx_constant)]
mod snapicons_data;
mod store;
mod theme;
mod tools_view;
mod voice;
mod workspaces;
mod ws;

use chrono::Local;
use composer::Composer;
use crate::ui::*;
use std::{env, fs, path::PathBuf};
use store::{Prefs, Session};

const TOP_BAR: f32 = 40.;
const SIDEBAR_W: f32 = 300.;
const RESIZE_MARGIN: f32 = 5.;

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash, Debug)]
pub enum View {
    #[default]
    Sessions,
    Board,
    Editor,
    Split,
    Browser,
    Bots,
    Tools,
    Settings,
    Security,
    Review,
    Wiki,
    Apps,
}

#[derive(PartialEq, Eq, Clone, Copy, Hash, Debug)]
enum RightTab {
    Explorer(editor::SidebarMode),
    Browser,
    Terminal,
    Progress,
}

impl RightTab {
    const ALL: [Self; 6] = [
        Self::Explorer(editor::SidebarMode::Files),
        Self::Explorer(editor::SidebarMode::Search),
        Self::Explorer(editor::SidebarMode::Git),
        Self::Browser,
        Self::Terminal,
        Self::Progress,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Explorer(editor::SidebarMode::Files) => "Files",
            Self::Explorer(editor::SidebarMode::Search) => "Search",
            Self::Explorer(editor::SidebarMode::Git) => "Changes",
            Self::Browser => "Browser",
            Self::Terminal => "Terminal",
            Self::Progress => "Progress",
        }
    }

    fn icon(self) -> snapicon::Icon {
        use snapicon::Icon;
        match self {
            Self::Explorer(editor::SidebarMode::Files) => Icon::FileText,
            Self::Explorer(editor::SidebarMode::Search) => Icon::Search,
            Self::Explorer(editor::SidebarMode::Git) => Icon::GitBranch,
            Self::Browser => Icon::Globe,
            Self::Terminal => Icon::Terminal,
            Self::Progress => Icon::Clock,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    View(View),
    Settings(account::SettingsTab),
    Tools(tools_view::ToolsTab),
}

impl Page {
    fn view(self) -> View {
        match self {
            Self::Settings(_) => View::Settings,
            Self::Tools(_) => View::Tools,
            Self::View(view) => view,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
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
    pub pinned: bool,
    pub sel: Selection,
    pub title: String,
    pub when: String,
    pub hint: String,
    pub stamp: i64,
    pub cwd: PathBuf,
    pub done: bool,
    pub status: board::Status,
    pub pull_request: Option<String>,
    pub space: String,
    pub unread: bool,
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
    paint_label(ui, pos, s, font, color, max_w, Align2::LEFT_TOP)
}

/// Center a single-line label on its adjacent icon, including when truncated.
fn centered_label(ui: &Ui, pos: Pos2, s: &str, font: FontId, color: Color32, max_w: f32) -> Rect {
    paint_label(ui, pos, s, font, color, max_w, Align2::LEFT_CENTER)
}

fn paint_label(
    ui: &Ui,
    pos: Pos2,
    s: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
    anchor: Align2,
) -> Rect {
    let mut job = crate::ui::text::LayoutJob::single_section(
        s.lines().next().unwrap_or_default().to_owned(),
        TextFormat::simple(font, color),
    );
    job.wrap = crate::ui::text::TextWrapping::truncate_at_width(max_w.max(10.));
    let galley = ui.painter().layout_job(job);
    let painted = anchor.anchor_size(pos, galley.size());
    ui.painter().galley(painted.min, galley, color);
    painted
}
fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(s.to_owned(), font, theme::fg()).size().x
}
/// Invisible click target with the fading hover highlight used by every icon button.
fn hit(ui: &mut Ui, r: Rect, salt: &str) -> Response {
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click());
    ui.painter()
        .rect_filled(r, 6, motion::hover_fill(ui.ctx(), &resp, 16));
    focus_outline(ui.painter(), r, 6, &resp);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Selection stays visible after the pointer leaves a row or tab.
fn selection_fill(ui: &Ui, r: Rect, response: &Response, active: bool) {
    let t = motion::reveal(ui.ctx(), response.id.with("active"), active);
    let fill = if theme::current_id() == theme::ThemeId::DesktopDark {
        theme::tint(24)
    } else {
        theme::primary().gamma_multiply(if theme::is_light() { 0.10 } else { 0.16 })
    };
    ui.painter()
        .rect_filled(r, 8, motion::hover_fill(ui.ctx(), response, 14));
    ui.painter().rect_filled(r, 8, fill.gamma_multiply(t));
    focus_outline(ui.painter(), r, 8, response);
}
fn pill(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, 8, theme::surface());
    ui.painter().rect_stroke(
        r,
        8,
        Stroke::new(1., theme::border_subtle()),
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
    let s = theme::surface();
    let fill = Color32::from_rgba_unmultiplied(
        s.r(),
        s.g(),
        s.b(),
        if theme::is_light() { 246 } else { 232 },
    );
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1., theme::border()))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(18, 15))
}
fn search_field(ui: &mut Ui, r: Rect, value: &mut String, hint: &str) -> Response {
    search_with_trailing_space(ui, r, value, hint, 12.)
}

/// Keep the icon, placeholder, cursor and trailing actions on the same centerline.
fn search_with_trailing_space(
    ui: &mut Ui,
    r: Rect,
    value: &mut String,
    hint: &str,
    trailing: f32,
) -> Response {
    if hint == "Search sessions" {
        ui.painter().rect_filled(r, 6, theme::tint(11));
    } else {
        pill(ui, r);
    }
    let input = r.shrink2(vec2(0., 2.));
    let input = Rect::from_min_max(input.min + vec2(32., 0.), input.max - vec2(trailing, 0.));
    let font = FontId::proportional(13.);
    let lens = Rect::from_min_max(r.min, pos2(input.left(), r.bottom()));
    let lens_clicked = ui
        .interact(
            lens,
            ui.scope_id().with(("search_icon", hint)),
            Sense::CLICK,
        )
        .clicked();
    let response = ui.place(
        input,
        TextEdit::singleline(value)
            .frame(Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(input.width())
            .min_size(input.size())
            .font(font.clone())
            .hint_text(RichText::new(hint).font(font).color(theme::sub())),
    );
    if lens_clicked {
        response.request_focus();
    }
    art::glyph(
        ui.painter(),
        pos2(r.left() + 17., r.center().y),
        '\u{e721}',
        12.,
        if response.has_focus() {
            theme::primary()
        } else {
            theme::sub()
        },
    );
    focus_outline(ui.painter(), r, 6, &response);
    response
}

fn composer_toolbar_top(r: Rect) -> f32 {
    r.bottom() - 44. - model_picker::extra_height(r.width())
}

fn composer_frame(ui: &Ui, r: Rect, radius: u8) {
    let p = ui.painter();
    if theme::desktop() {
        p.rect_filled(r, radius, theme::surface());
        p.rect_stroke(r, radius, Stroke::new(1., theme::border()), StrokeKind::Inside);
        return;
    }
    p.rect_filled(r, radius, theme::surface());
    let toolbar = Rect::from_min_max(pos2(r.left(), composer_toolbar_top(r)), r.max);
    let corners = CornerRadius {
        sw: radius,
        se: radius,
        ..CornerRadius::ZERO
    };
    p.rect_filled(toolbar, corners, theme::surface_alt());
    p.line_segment(
        [toolbar.left_top(), toolbar.right_top()],
        Stroke::new(1., theme::border_subtle()),
    );
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1., theme::border()),
        StrokeKind::Inside,
    );
}

fn focus_outline(p: &Painter, r: Rect, radius: u8, response: &Response) {
    if response.has_focus() {
        p.rect_stroke(
            r,
            radius,
            Stroke::new(1.5, theme::primary()),
            StrokeKind::Inside,
        );
    }
}

fn composer_focus(ui: &Ui, r: Rect, radius: u8, id: Id, focused: bool) {
    let t = motion::reveal(ui.ctx(), id.with("focus"), focused);
    if t > 0. {
        let stroke = Stroke::new(1.5, theme::primary().gamma_multiply(t));
        ui.painter()
            .rect_stroke(r, radius, stroke, StrokeKind::Inside);
    }
}

/// Slide in local coordinates so moving or resizing the whole strip never trails the pointer.
fn segment_track(ui: &Ui, origin: Pos2, widths: &[f32], active: usize, id: Id) {
    let track = rect(origin, widths.iter().sum::<f32>() + 6., 30.);
    let p = ui.painter();
    p.rect_filled(
        track,
        9,
        theme::tint(if theme::is_light() { 16 } else { 20 }),
    );
    let Some(&width) = widths.get(active) else {
        return;
    };
    let offset = motion::slide(ui.ctx(), id.with("offset"), widths[..active].iter().sum());
    let width = motion::slide(ui.ctx(), id.with("width"), width);
    let thumb = rect(origin + vec2(3. + offset, 3.), width, 24.);
    p.rect_filled(
        thumb.translate(vec2(0., 1.)),
        6,
        Color32::from_black_alpha(28),
    );
    p.rect_filled(thumb, 6, theme::desktop_card());
    p.rect_stroke(
        thumb,
        6,
        Stroke::new(1., theme::border()),
        StrokeKind::Inside,
    );
}

fn segment_button(ui: &Ui, r: Rect, id: Id, label: &str, selected: bool) -> Response {
    let response = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), selected, label));
    if !selected {
        ui.painter()
            .rect_filled(r, 6, motion::hover_fill(ui.ctx(), &response, 12));
    }
    focus_outline(ui.painter(), r, 6, &response);
    response
}

fn segmented(
    ui: &mut Ui,
    origin: Pos2,
    labels: &[String],
    active: usize,
    salt: &str,
) -> Option<usize> {
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| text_width(ui, label, semi(13.)) + 24.)
        .collect();
    let id = ui.scope_id().with(salt);
    segment_track(ui, origin, &widths, active, id);
    let mut start = origin + vec2(3., 3.);
    let mut clicked = None;
    for (i, (label, width)) in labels.iter().zip(widths).enumerate() {
        let r = rect(start, width, 24.);
        let resp = segment_button(ui, r, id.with(i), label, i == active);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            if i == active {
                semi(13.)
            } else {
                FontId::proportional(13.)
            },
            if i == active || resp.hovered() {
                theme::fg()
            } else {
                theme::sub()
            },
        );
        if resp.clicked() {
            clicked = Some(i);
        }
        start.x += width;
    }
    clicked
}

/// Use the actual label widths before falling back to icons. Every tab stays reachable.
fn icon_tabs<T: Copy + PartialEq, const N: usize>(
    ui: &Ui,
    bounds: Rect,
    align: Align,
    tabs: &[(T, snapicon::Icon, &str, &str); N],
    selected: T,
    salt: &str,
) -> Option<T> {
    let active = tabs.iter().position(|item| item.0 == selected)?;
    let mut widths = tabs.map(|(_, _, label, _)| text_width(ui, label, semi(12.)) + 36.);
    let compact = widths.iter().sum::<f32>() + 6. > bounds.width();
    if compact {
        widths.fill(((bounds.width() - 6.) / N as f32).clamp(0., 36.));
    }
    let size = vec2(widths.iter().sum::<f32>() + 6., 30.);
    let origin = Align2([align, Align::Center])
        .align_size_within_rect(size, bounds)
        .min;
    let id = ui.scope_id().with(salt);
    segment_track(ui, origin, &widths, active, id.with(compact));
    let mut start = origin + vec2(3., 3.);
    let mut clicked = None;
    for (i, &(value, icon, label, tip)) in tabs.iter().enumerate() {
        let r = rect(start, widths[i], 24.);
        let resp = segment_button(ui, r, id.with(i), label, i == active).on_hover_text(tip);
        let ink = if i == active || resp.hovered() {
            theme::fg()
        } else {
            theme::sub()
        };
        let center = if compact {
            r.center()
        } else {
            r.left_center() + vec2(14., 0.)
        };
        let icon_ink = if i == active { theme::primary() } else { ink };
        art::icon_resp(ui, center, icon, 13., icon_ink, &resp);
        if !compact {
            ui.painter().text(
                r.left_center() + vec2(26., 0.),
                Align2::LEFT_CENTER,
                label,
                if i == active {
                    semi(12.)
                } else {
                    FontId::proportional(12.)
                },
                ink,
            );
        }
        if resp.clicked() && i != active {
            clicked = Some(value);
        }
        start.x += widths[i];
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
    let pos = pos2(r.left() + 7., r.center().y + (1. - t) * 5.);
    centered_label(
        ui,
        pos,
        label,
        FontId::proportional(13.5),
        theme::fg2().gamma_multiply(t),
        r.width() - 12.,
    );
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

/// Scroll over the entire pane, keeping the text column centered independently
/// of the scrollbar. Margins can exceed the i8 range of content_margin.
fn scroll_column(pane: &mut Ui, scroll: ScrollArea, width: f32, contents: impl FnOnce(&mut Ui)) {
    let height = pane.available_height();
    if height <= 0. {
        return;
    }
    // A tall minimum thumb would leave no drag travel in a short pane.
    let style = &mut pane.spacing_mut().scroll;
    style.handle_min_length = style.handle_min_length.min(height * 0.5);
    scroll
        .auto_shrink([false, false])
        .min_scrolled_height(0.)
        .show(pane, |ui| {
            let bounds = ui.available_rect_before_wrap();
            let inset = ((bounds.width() - width) * 0.5).max(0.);
            let column = bounds.shrink2(vec2(inset, 0.));
            ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                let clip = Rect::from_x_y_ranges(column.x_range(), ui.clip_rect().y_range());
                ui.shrink_clip_rect(clip);
                ui.set_width(column.width());
                contents(ui);
            });
        });
}

fn stamp(s: &str) -> i64 {
    cloud::parse_time(s).map(|t| t.timestamp()).unwrap_or(0)
}

/// Show the source icon and title, wrapping the timestamp below them in narrow lists.
fn row(ui: &mut Ui, e: &Entry, active: bool, height: f32) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    selection_fill(ui, r, &res, active);
    let wide = r.width() >= 460.;
    let y = r.center().y - if wide { 0. } else { 9. };
    let icon = match e.sel {
        Selection::Draft(_) => snapicon::Icon::Edit,
        Selection::Cloud(_) => snapicon::Icon::Globe,
        Selection::Aicore(_) => snapicon::Icon::Bot,
        Selection::Remote(_) => snapicon::Icon::MessageCircle,
    };
    let color = if active {
        theme::primary()
    } else {
        theme::sub()
    };
    snapicon::paint(ui.painter(), pos2(r.left() + 16., y), icon, 13., color, 0.);
    let x = r.left() + 32.;
    let time_font = FontId::proportional(12.);
    let mut title_width = r.right() - x - 12.;
    let time_pos = if wide {
        let width = text_width(ui, &e.when, time_font.clone()).min(title_width * 0.4);
        title_width -= width + 18.;
        pos2(r.right() - width - 12., y)
    } else {
        pos2(x, y + 19.)
    };
    centered_label(
        ui,
        pos2(x, y),
        &e.title,
        FontId::proportional(13.),
        theme::fg(),
        title_width,
    );
    centered_label(
        ui,
        time_pos,
        &e.when,
        time_font,
        theme::sub(),
        r.right() - time_pos.x - 10.,
    );
    res.on_hover_text(format!("{}\n{}", e.title, e.hint))
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

struct App {
    native: native::Host,
    desktop: desktop::Desktop,
    background: Vec<sessions::Tab>,
    ctx: Context,
    auth: agent::Auth,
    hub: agent::Hub,
    cloud: cloud::CloudState,
    catalog: agent::ModelCatalog,
    git: git::GitState,
    github: github::GithubPrs,
    bots_page: bots_page::BotsPageState,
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
    prefs_read_only: bool,
    sessions: Vec<Session>,
    history_read_only: bool,
    selected: Option<Selection>,
    draft: String,
    attachments: Vec<crate::attachments::Attachment>,
    /// Search and selection state for the composer's / menu.
    slash: slash_menu::SlashState,
    /// Search state for the composer's model picker.
    model_picker_state: model_picker::PickerState,
    search: String,
    folder: PathBuf,
    notice: String,
    sidebar: bool,
    view: View,
    right_tab: RightTab,
    right_tab_key: RightTab,
    right_tab_since: f64,
    progress_filter: String,
    nav_history: Vec<Page>,
    nav_pos: usize,
    tools_tab: tools_view::ToolsTab,
    model_filter: String,
    skill_filter: String,
    renaming: bool,
    rename_buf: String,
}

impl App {
    fn page(&self, v: View) -> Page {
        match v {
            View::Settings => Page::Settings(self.settings_tab),
            View::Tools => Page::Tools(self.tools_tab),
            _ => Page::View(v),
        }
    }

    pub fn goto_view(&mut self, v: View) {
        self.desktop.sidebar_overlay = false;
        let page = self.page(v);
        if self.nav_history.get(self.nav_pos) != Some(&page) {
            self.nav_history.truncate(self.nav_pos + 1);
            self.nav_history.push(page);
            self.nav_pos = self.nav_history.len() - 1;
        }
        self.view = v;
    }

    pub fn set_theme(&mut self, id: theme::ThemeId) {
        self.prefs.theme = id;
        self.save_prefs();
        theme::apply_visuals(&self.ctx, id);
        self.art.sync_theme(&self.ctx, id);
        self.ide.sync_theme(id);
    }

    pub fn open_tools(&mut self, tab: tools_view::ToolsTab) {
        self.skill_filter.clear();
        self.tools_tab = tab.for_theme();
        self.goto_view(View::Tools);
    }

    /// Dimmed horizon behind the chat and tools screens so text stays readable.
    pub fn backdrop(&mut self, ui: &Ui, area: Rect) {
        self.art.still = true;
        let painted = self.art.background(ui, area);
        self.art.still = false;
        let bg = theme::bg();
        let alpha = if theme::is_light() { 216 } else { 205 };
        ui.painter().rect_filled(
            painted,
            0,
            Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), alpha),
        );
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
        art::glyph_resp(ui, mic_r.center(), '\u{e720}', 13., theme::fg2(), &mic);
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
            if in_call { theme::primary() } else { theme::fg2() },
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
            self.start_session("Voice call".into(), (!prompt.is_empty()).then_some(prompt));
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
        self.refresh_github_activity();
    }

    /// Reloads per-day GitHub contribution activity for the selected GitHub username (or signed-in viewer).
    pub fn refresh_github_activity(&mut self) {
        self.github
            .refresh_activity(self.ctx.clone(), &self.prefs.desktop.github_activity_user);
    }

    pub fn end_call(&mut self) {
        self.call = None;
        self.want_call = false;
        self.speaker.stop();
    }

    pub fn save_prefs(&mut self) {
        if let Err(e) = store::save_prefs(&self.prefs_path, &self.prefs, self.prefs_read_only) {
            self.notice = format!("Could not save preferences: {e}");
        }
    }

    pub fn mode_for(&self, aicore: bool) -> String {
        if aicore {
            self.prefs.aicore.effective_mode().id().to_string()
        } else if !self.prefs.mode.is_empty() {
            self.prefs.mode.clone()
        } else if !self.hub.config.mode.current.is_empty() {
            self.hub.config.mode.current.clone()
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
            self.hub.config.model.current.clone()
        }
    }

    pub fn thought_for(&self) -> String {
        if !self.prefs.thought_level.is_empty() {
            self.prefs.thought_level.clone()
        } else {
            self.hub.config.thought.current.clone()
        }
    }

    pub fn speed_for(&self) -> String {
        if !self.prefs.speed.is_empty() {
            self.prefs.speed.clone()
        } else {
            self.hub.config.speed.current.clone()
        }
    }

    pub fn set_folder(&mut self, dir: PathBuf) {
        if self.folder != dir {
            if self.terminal.active() || !self.terminal.input.is_empty() {
                self.park_chat();
            }
            self.editor.reset_search();
        }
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
        if let Some(paths) = rfd::FileDialog::new()
            .set_directory(&self.folder)
            .pick_files()
        {
            for path in paths {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.attach_path(&path, name.into_owned());
            }
        }
    }

    /// Cloud, local and draft sessions merged and sorted by most recent activity.
    pub fn entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        for cs in &self.cloud.snap.sessions {
            out.push(Entry {
                pinned: cs.pinned || self.prefs.pinned_ids.contains(&cs.id),
                sel: Selection::Cloud(cs.id.clone()),
                title: cs.title.clone(),
                when: cloud::format_relative_time(&cs.updated_at),
                hint: format!("Devin Cloud · {:.2} ACUs", cs.acus),
                stamp: stamp(&cs.updated_at),
                cwd: PathBuf::new(),
                status: board::Status::from_cloud(&cs.status),
                pull_request: cs.pull_request.clone(),
                space: cs.space.clone(),
                unread: cs.unread,
                done: cs.done || self.prefs.done_ids.contains(&cs.id),
            });
        }
        for s in &self.hub.sessions {
            let when = cloud::format_relative_time(&s.updated_at);
            out.push(Entry {
                pinned: self.prefs.pinned_ids.contains(&s.id),
                sel: Selection::Remote(s.id.clone()),
                title: s.title.clone(),
                when: if s.is_locked {
                    format!("{when} · Live")
                } else {
                    when
                },
                hint: s.cwd.display().to_string(),
                stamp: stamp(&s.updated_at),
                cwd: s.cwd.clone(),
                status: board::Status::Recent,
                pull_request: None,
                space: String::new(),
                unread: false,
                done: self.prefs.done_ids.contains(&s.id),
            });
        }
        for a in &self.aicore_sessions {
            if self.prefs.bots.iter().any(|bot| bot.id == a.id) {
                continue;
            }
            let iso = byom::iso(a.updated);
            out.push(Entry {
                pinned: self.prefs.pinned_ids.contains(&a.id),
                sel: Selection::Aicore(a.id.clone()),
                title: a.title.clone(),
                when: format!("{} · aicore", cloud::format_relative_time(&iso)),
                hint: format!("aicore · {} · {}", a.model, a.workspace.display()),
                stamp: a.updated,
                cwd: a.workspace.clone(),
                status: board::Status::Recent,
                pull_request: None,
                space: String::new(),
                unread: false,
                done: self.prefs.done_ids.contains(&a.id),
            });
        }
        for (i, d) in self.sessions.iter().enumerate() {
            if d.agent_id.is_some() {
                continue;
            }
            out.push(Entry {
                pinned: false,
                sel: Selection::Draft(i),
                title: d.prompt.clone(),
                when: format!("{} · Draft", cloud::format_relative_time(&d.day)),
                hint: d.folder.display().to_string(),
                stamp: stamp(&d.day),
                cwd: d.folder.clone(),
                status: board::Status::Draft,
                pull_request: None,
                space: String::new(),
                unread: false,
                done: d.done,
            });
        }
        self.add_live_sessions(&mut out);
        for entry in &mut out {
            if self.tab_needs_approval(&entry.sel) {
                entry.status = board::Status::Review;
            } else if self.tab_busy(&entry.sel) {
                entry.status = board::Status::Running;
            } else if entry.done {
                entry.status = board::Status::Done;
            }
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.stamp));
        out
    }

    fn right_pane(&mut self, ui: &mut Ui, frame: &mut gpui_kit::Window, area: Rect) {
        let bar = rect(area.min, area.width(), 36.);
        let body = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max);
        ui.painter().rect_filled(bar, 0, theme::chrome());
        ui.painter().line_segment(
            [bar.left_bottom(), bar.right_bottom()],
            Stroke::new(1., theme::border_subtle()),
        );
        let close_r = rect(pos2(bar.right() - 32., bar.center().y - 12.), 24., 24.);
        let close_btn = hit(ui, close_r, "right_pane_close").on_hover_text("Hide panel");
        close_btn.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Hide panel"));
        art::icon_resp(
            ui,
            close_r.center(),
            snapicon::Icon::Close,
            12.5,
            theme::fg2(),
            &close_btn,
        );
        if close_btn.clicked() {
            self.desktop.browser.split = false;
            self.goto_view(View::Sessions);
            return;
        }
        if matches!(self.right_tab, RightTab::Explorer(_)) {
            self.right_tab = RightTab::Explorer(self.editor.mode);
        }
        let tabs = RightTab::ALL.map(|tab| (tab, tab.icon(), tab.label(), tab.label()));
        let bounds = Rect::from_min_max(
            bar.min + vec2(8., 0.),
            pos2(close_r.left() - 8., bar.bottom()),
        );
        if let Some(tab) = icon_tabs(ui, bounds, Align::Min, &tabs, self.right_tab, "right_tabs") {
            self.right_tab = tab;
            if let RightTab::Explorer(mode) = tab {
                self.set_explorer_mode(mode);
                self.editor.split_explorer = true;
            }
            if self.view != View::Split {
                self.goto_view(View::Split);
            }
        }

        let now = ui.input(|i| i.time);
        if self.right_tab != self.right_tab_key {
            self.right_tab_key = self.right_tab;
            self.right_tab_since = now;
        }
        let tab_t = motion::progress(ui.ctx(), now - self.right_tab_since, 0.20);
        let shifted = body.translate(vec2((1. - tab_t) * 10., 0.));
        let mut body_ui = ui.new_child(UiBuilder::new().id_salt(("right_body", self.right_tab)).max_rect(shifted));
        body_ui.set_clip_rect(body);
        body_ui.multiply_opacity(tab_t);
        match self.right_tab {
            RightTab::Explorer(_) => self.workspace(&mut body_ui, shifted),
            RightTab::Browser => {
                if !self.browser_start(&mut body_ui, shifted)
                    && let Some(text) =
                        self.desktop.browser.show(&mut body_ui, frame, shifted, self.chatting)
                {
                    self.attachments
                        .push(("page-selection.txt".into(), text.into()));
                    self.goto_view(View::Sessions);
                    self.focus_prompt = true;
                }
            }
            RightTab::Terminal => self.terminal_drawer(&mut body_ui, shifted),
            RightTab::Progress => self.progress_pane(&mut body_ui, shifted),
        }
    }

    fn progress_pane(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let inner = area.shrink2(vec2(14., 12.));
        let mut panel = child(ui, inner, "progress_pane");
        panel.horizontal(|ui| {
            ui.label(RichText::new("Progress").font(semi(14.)).color(theme::fg()));
            if self.chat.waiting {
                ui.add_space(6.);
                art::devin_thinking_spinner(ui, 13., theme::primary());
            }
        });
        panel.add_space(6.);
        let (field, _) = panel.allocate_exact_size(vec2(panel.available_width(), 28.), Sense::hover());
        search_field(&mut panel, field, &mut self.progress_filter, "Filter activity");
        panel.add_space(8.);
        let query = self.progress_filter.trim().to_ascii_lowercase();
        ScrollArea::vertical().show(&mut panel, |ui| {
            if !self.chat.plan.is_empty() {
                let done = self
                    .chat
                    .plan
                    .iter()
                    .filter(|s| s.status.eq_ignore_ascii_case("completed"))
                    .count();
                let total = self.chat.plan.len();
                ui.label(RichText::new(format!("Plan  {done}/{total}")).font(semi(12.)).color(theme::fg2()));
                let (bar_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.), Sense::hover());
                ui.painter().rect_filled(bar_r, 3, theme::border_subtle());
                let frac = (done as f32 / total as f32).clamp(0., 1.);
                ui.painter().rect_filled(rect(bar_r.min, bar_r.width() * frac, 5.), 3, theme::primary());
                ui.add_space(4.);
                for step in &self.chat.plan {
                    let col = if step.status.eq_ignore_ascii_case("completed") {
                        theme::green()
                    } else if step.status.eq_ignore_ascii_case("in_progress") {
                        theme::primary()
                    } else {
                        theme::sub()
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").color(col));
                        ui.label(RichText::new(&step.content).size(12.).color(theme::fg()));
                    });
                }
                ui.add_space(10.);
                ui.separator();
                ui.add_space(6.);
            }
            let mut shown = 0usize;
            for item in self.chat.items.iter().rev() {
                match item {
                    agent::ChatItem::Tool(tc) => {
                        let text_match = query.is_empty()
                            || tc.title.to_ascii_lowercase().contains(&query)
                            || tc.kind.to_ascii_lowercase().contains(&query)
                            || tc.status.to_ascii_lowercase().contains(&query);
                        if !text_match {
                            continue;
                        }
                        shown += 1;
                        let st_lower = tc.status.to_ascii_lowercase();
                        let col = if st_lower.contains("fail") || st_lower.contains("error") {
                            theme::red()
                        } else if st_lower.contains("pend") || st_lower.contains("run") || st_lower.contains("prog") {
                            theme::amber()
                        } else {
                            theme::green()
                        };
                        Frame::new()
                            .fill(theme::surface())
                            .stroke(Stroke::new(1., theme::border_subtle()))
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&tc.status).size(10.5).color(col).font(semi(10.5)));
                                    if !tc.kind.is_empty() {
                                        ui.label(RichText::new(&tc.kind).size(10.5).color(theme::sub()));
                                    }
                                    if let Some(f) = &tc.file
                                        && let Some((add, del)) = f.counts
                                    {
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(RichText::new(format!("-{del}")).size(10.5).color(theme::red()));
                                            ui.label(RichText::new(format!("+{add}")).size(10.5).color(theme::green()));
                                        });
                                    }
                                });
                                ui.add(Label::new(RichText::new(&tc.title).size(12.).color(theme::fg())).truncate());
                            });
                        ui.add_space(5.);
                    }
                    agent::ChatItem::Thought { text, .. } => {
                        if !query.is_empty() && !text.to_ascii_lowercase().contains(&query) {
                            continue;
                        }
                        shown += 1;
                        Frame::new()
                            .fill(theme::surface_alt())
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new("Thought").size(10.5).color(theme::sub()).font(semi(10.5)));
                                let preview = text.lines().next().unwrap_or(text.as_str());
                                ui.add(Label::new(RichText::new(preview).size(11.5).color(theme::fg2())).truncate());
                            });
                        ui.add_space(5.);
                    }
                    _ => {}
                }
            }
            if shown == 0 {
                ui.add_space(28.);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if query.is_empty() {
                            "No tool activity yet"
                        } else {
                            "No matching events"
                        })
                        .size(13.)
                        .color(theme::sub()),
                    );
                });
            }
        });
    }

    pub fn open_entry(&mut self, e: Entry) {
        if let Selection::Cloud(id) = &e.sel
            && let Some(session) = self.cloud.snap.sessions.iter_mut().find(|s| s.id == *id)
        {
            session.unread = false;
        }
        self.open_saved(e.sel, e.cwd, e.title);
    }

    pub fn is_pinned(&self, sel: &Selection) -> bool {
        match sel {
            Selection::Cloud(id) => {
                self.prefs.pinned_ids.contains(id)
                    || self
                        .cloud
                        .snap
                        .sessions
                        .iter()
                        .any(|s| s.id == *id && s.pinned)
            }
            Selection::Remote(id) | Selection::Aicore(id) => self.prefs.pinned_ids.contains(id),
            Selection::Draft(_) => false,
        }
    }

    pub fn toggle_pin(&mut self, sel: Selection) {
        let id = match sel {
            Selection::Remote(id) | Selection::Cloud(id) | Selection::Aicore(id) => id,
            Selection::Draft(_) => return,
        };
        if !self.prefs.pinned_ids.remove(&id) {
            self.prefs.pinned_ids.insert(id);
        }
        self.save_prefs();
    }

    pub fn copy_session_ref(&mut self, ctx: &Context) {
        if self.chat.is_cloud() && !self.chat.web_url.is_empty() {
            ctx.copy_text(self.chat.web_url.clone());
            self.notice = "Copied session link".into();
        } else if let Some(id) = self.chat.id.clone() {
            ctx.copy_text(id.clone());
            self.notice = format!("Copied session ID {id}");
        } else {
            self.notice = "Open a session to copy its link or ID.".into();
        }
    }

    fn copy_entry_ref(&mut self, sel: &Selection) {
        match sel {
            Selection::Cloud(id) => {
                let url = format!("{}/sessions/{id}", account::DEVIN_WEB);
                self.ctx.copy_text(url);
                self.notice = "Copied session link".into();
            }
            Selection::Remote(id) | Selection::Aicore(id) => {
                self.ctx.copy_text(id.clone());
                self.notice = format!("Copied session ID {id}");
            }
            Selection::Draft(_) => {}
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
        if matches!(self.view, View::Board | View::Tools) {
            self.goto_view(View::Sessions);
        }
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
            self.open_saved(Selection::Remote(aid), s.folder, s.prompt);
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
        if prompt.is_empty() && self.attachments.is_empty() {
            self.notice = "Type a prompt first.".into();
            return;
        }
        if !run {
            if !self.attachments.is_empty() {
                self.park_chat();
                self.notice = "Draft with attachments kept in an open tab until you quit.".into();
                return;
            }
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
        let title = if prompt.is_empty() {
            &self.attachments[0].0
        } else {
            &prompt
        };
        self.start_session(short(title, 64), Some(prompt));
    }

    fn submit_background(&mut self) {
        self.submit(true);
        if self.chatting {
            let title = self.chat.title.clone();
            self.park_chat();
            self.notice = format!("Started \"{}\" in background", short(&title, 48));
        }
    }

    fn terminal_in_panel(&self) -> bool {
        self.view == View::Split && self.right_tab == RightTab::Terminal
    }

    fn toggle_terminal(&mut self) {
        if self.terminal_in_panel() {
            self.right_tab = RightTab::Explorer(self.editor.mode);
            self.terminal.open = false;
        } else {
            self.terminal.open = !self.terminal.open;
        }
    }

    pub fn open_terminal(&mut self) {
        self.notice = match platform::open_terminal(&self.folder) {
            Ok(()) => "Opened in a new terminal".into(),
            Err(e) => format!("Could not open terminal: {e}"),
        };
    }

    fn share_session(&mut self) {
        if self.chatting && self.chat.is_cloud() && !self.chat.web_url.is_empty() {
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
                (View::Board, "Sessions"),
                (View::Sessions, "Agents view"),
                (View::Editor, "IDE view (Devin)"),
                (View::Split, "Split view"),
                (View::Browser, "Browser"),
                (View::Bots, "Bots"),
                (View::Tools, "Tools & billing"),
            ] {
                let selected = self.view == view
                    && (view != View::Editor || self.ide.engine == ide::IdeEngine::RsCode);
                if ui.selectable_label(selected, label).clicked() {
                    action = Some(Some(view));
                }
            }
            ui.separator();
            if ui
                .selectable_label(self.terminal.open || self.terminal_in_panel(), "Terminal")
                .clicked()
            {
                self.toggle_terminal();
            }
            if ui.button("Command palette").clicked() {
                self.open_command_palette();
            }
            let native = self.view == View::Editor && self.ide.engine == ide::IdeEngine::BuiltIn;
            if ui
                .selectable_label(native, "Built-in Rust editor")
                .clicked()
            {
                self.open_editor_mode(ide::IdeEngine::BuiltIn);
            }
            if ui.button("Bots sidebar").clicked() {
                self.show_panel(rail::SidePanel::Bots);
            }
            if ui.button("MCP servers and tools").clicked() {
                self.open_tools(tools_view::ToolsTab::Mcp);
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
                self.git.refresh(self.ctx.clone(), &self.folder);
                self.refresh_github();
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
            Some(Some(View::Bots)) => self.open_bots_page(),
            Some(Some(View::Editor)) => self.open_editor_mode(ide::IdeEngine::RsCode),
            Some(Some(view)) => self.goto_view(view),
            Some(None) => self.pick_folder(),
            None => {}
        }
    }

    fn title_bar(&mut self, ui: &mut Ui, screen: Rect, signed_in: bool, agents_chrome_w: f32) {
        let bar = rect(screen.min, screen.width(), TOP_BAR);
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        const CAPTION_W: f32 = 46.;
        let mac = cfg!(target_os = "macos");
        let caption_w = if mac { 0. } else { CAPTION_W * 3. };
        let drag_bar = rect(bar.min, (bar.width() - caption_w).max(0.), bar.height());
        let drag = ui.interact(
            drag_bar,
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
        let in_ide = self.view == View::Editor;
        p.line_segment(
            [bar.left_bottom(), bar.right_bottom()],
            Stroke::new(1., theme::border()),
        );

        // Caption buttons at the top right (minimize, maximize / restore, close) on Windows and Linux.
        // macOS keeps its native traffic lights at the top left, drawn over the title bar.
        let captions = [
            ('\u{e921}', "Minimize"),
            if maximized {
                ('\u{e923}', "Restore down")
            } else {
                ('\u{e922}', "Maximize")
            },
            ('\u{e8bb}', "Close"),
        ];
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
                    theme::fg2().lerp_to_gamma(Color32::WHITE, t),
                )
            } else {
                (
                    theme::tint((t * 18.) as u8),
                    theme::fg2().lerp_to_gamma(theme::fg(), t),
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

        if !signed_in {
            p.rect_filled(rect(bar.min, bar.width() - caption_w, bar.height()), 0, theme::bg());
            return;
        }
        if self.desktop_shell() {
            self.desktop_title(ui, bar, caption_w);
            return;
        }
        if self.agents_window(screen.width()) {
            self.agents_title(ui, bar, caption_w, agents_chrome_w);
            return;
        }

        let start = bar.left() + if mac { 77. } else { 10. };
        let nav_x = if in_ide {
            self.editor_switcher(ui, pos2(start, y - 12.));
            start + 118.
        } else {
            let panel_r = rect(pos2(start, y - 14.), 30., 28.);
            let panel = hit(ui, panel_r, "tb_panel").on_hover_text("Toggle sidebar");
            if panel.clicked() {
                self.toggle_sidebar();
            }
            art::icon_resp(
                ui,
                panel_r.center(),
                snapicon::Icon::PanelLeft,
                13.5,
                theme::fg2(),
                &panel,
            );
            self.agents_switcher(ui, rect(pos2(panel_r.right(), y - 13.), 71., 26.));
            panel_r.right() + 75.
        };

        // Back / forward through visited views.
        let nav = rect(pos2(nav_x, y - 14.), 52., 28.);
        let back_ok = self.history_target(false).is_some();
        let fwd_ok = self.history_target(true).is_some();
        let back_r = rect(nav.min, 26., 28.);
        if hit(ui, back_r, "tb_back").clicked() && back_ok {
            self.navigate_history(false);
        }
        art::chevron(
            &p,
            back_r.center(),
            vec2(-1., 0.),
            if back_ok { theme::fg2() } else { theme::sub() },
        );
        let fwd_r = rect(nav.min + vec2(26., 0.), 26., 28.);
        if hit(ui, fwd_r, "tb_fwd").clicked() && fwd_ok {
            self.navigate_history(true);
        }
        art::chevron(
            &p,
            fwd_r.center(),
            vec2(1., 0.),
            if fwd_ok { theme::fg2() } else { theme::sub().gamma_multiply(0.55) },
        );

        let more_r = rect(pos2(nav.right() + 2., y - 12.), 24., 24.);
        let more = hit(ui, more_r, "tb_views").on_hover_text("More");
        art::icon_resp(
            ui,
            more_r.center(),
            snapicon::Icon::More,
            13.,
            theme::fg2(),
            &more,
        );
        self.app_menu(&more);
        if in_ide {
            self.ide_title_bar_extras(ui, bar, more_r.right() + 6., bar.right() - caption_w - 6.);
        } else {
            let search_min_left = more_r.right() + 12.;
            let search_max_right = bar.right() - caption_w - 112.;
            let avail_search = (search_max_right - search_min_left).max(0.);
            if avail_search >= 96. {
                let search_w = (screen.width() - 580.).clamp(140., 580.).min(avail_search);
                let search_cx = bar.center().x
                    .min(search_max_right - search_w * 0.5)
                    .max(search_min_left + search_w * 0.5);
                let search = Rect::from_center_size(pos2(search_cx, y), vec2(search_w, 28.));
                let search_resp = search_with_trailing_space(
                    ui,
                    search,
                    &mut self.search,
                    "Search sessions",
                    34.,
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
                let refresh_r =
                    Rect::from_center_size(pos2(search.right() - 16., y), vec2(24., 22.));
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
                art::glyph_resp(
                    ui,
                    refresh_r.center(),
                    '\u{e72c}',
                    12.,
                    theme::fg2(),
                    &refresh,
                );
            }

            // Share, new session, split editor.
            let actions = rect(pos2(bar.right() - caption_w - 100., y - 14.), 92., 28.);
            let share_r = Rect::from_center_size(pos2(actions.left() + 16., y), vec2(26., 24.));
            let share = hit(ui, share_r, "tb_share").on_hover_text("Share session");
            if share.clicked() {
                self.share_session();
            }
            art::glyph_resp(ui, share_r.center(), '\u{e72d}', 12.5, theme::fg2(), &share);
            let new_r = Rect::from_center_size(pos2(actions.left() + 46., y), vec2(26., 24.));
            let new_btn = hit(ui, new_r, "tb_new").on_hover_text("New session");
            if new_btn.clicked() {
                self.open_new();
                self.goto_view(View::Sessions);
            }
            art::glyph_resp(ui, new_r.center(), '\u{e710}', 12., theme::fg2(), &new_btn);
            let split_r = Rect::from_center_size(pos2(actions.left() + 76., y), vec2(26., 24.));
            let split_active = self.view == View::Split;
            let split = hit(ui, split_r, "tb_split").on_hover_text(if split_active {
                "Close split editor"
            } else {
                "Split editor"
            });
            if split_active {
                p.rect_filled(split_r, 6, theme::primary().gamma_multiply(0.14));
            }
            if split.clicked() {
                let next = if self.view == View::Split {
                    View::Sessions
                } else {
                    View::Split
                };
                self.goto_view(next);
            }
            art::icon_resp(
                ui,
                split_r.center(),
                snapicon::Icon::PanelLeft,
                14.,
                if split_active {
                    theme::primary()
                } else {
                    theme::fg2()
                },
                &split,
            );
        }
    }

    fn navigation(&mut self, ui: &mut Ui, r: Rect) {
        if !self.desktop_shell() {
            self.unified_sidebar(ui, r, 1.);
            return;
        }
        ui.painter().rect_filled(r, 0, theme::bg());
        ui.painter().vline(
            r.right(),
            r.y_range(),
            Stroke::new(1., theme::border_subtle()),
        );
        let top = self.sessions_header(ui, r);
        let row = rect(pos2(r.left() + 8., top), r.width() - 16., 32.);
        let new = hit(ui, row, "sidebar_new");
        selection_fill(ui, row, &new, false);
        art::icon_resp(
            ui,
            row.left_center() + vec2(17., 0.),
            snapicon::Icon::Plus,
            14.,
            theme::fg2(),
            &new,
        );
        ui.painter().text(
            row.left_center() + vec2(33., 0.),
            Align2::LEFT_CENTER,
            "New session",
            FontId::proportional(13.),
            theme::fg(),
        );
        if new.clicked() {
            self.open_new();
            self.goto_view(View::Sessions);
        }
        self.session_list_ui(
            ui,
            Rect::from_min_max(pos2(r.left(), row.bottom() + 4.), r.max - vec2(0., 6.)),
        );
    }

    fn session_list_ui(&mut self, ui: &mut Ui, r: Rect) {
        let entries = self.matching_sessions();
        let mut list = child(ui, r, "sessions");
        list.spacing_mut().scroll.bar_outer_margin = 1.;
        let mut open = None;
        scroll_column(&mut list, ScrollArea::vertical(), r.width() - 16., |ui| {
            if self.native.project_scroll != 0. {
                ui.scroll_with_delta(vec2(0., std::mem::take(&mut self.native.project_scroll)));
            }
            self.tab_list(ui);
            ui.spacing_mut().item_spacing.y = 1.;
            if entries.is_empty() && self.background.is_empty() {
                let message = if !self.search.is_empty() || self.prefs.desktop.board.has_filters() {
                    "No matching sessions"
                } else if self.hub.loading || self.cloud.loading {
                    "Loading sessions…"
                } else {
                    "No saved sessions"
                };
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    ui.add_space(10.);
                    ui.label(RichText::new(message).color(theme::sub()));
                });
            }
            if let Some((entry, action)) = self.session_groups(ui, &entries) {
                match action {
                    board::SidebarAction::Open => open = Some(entry),
                    board::SidebarAction::TogglePin => self.toggle_pin(entry.sel),
                    board::SidebarAction::ToggleDone => self.toggle_done(entry.sel),
                    board::SidebarAction::CopyLink => self.copy_entry_ref(&entry.sel),
                    board::SidebarAction::Properties => {
                        self.open_entry(entry);
                        self.desktop.properties = true;
                    }
                    board::SidebarAction::Delete => self.delete_session(entry.sel),
                }
            }
        });
        if let Some(e) = open {
            self.open_entry(e);
        }
    }

    fn history_target(&self, forward: bool) -> Option<usize> {
        if forward {
            (self.nav_pos + 1 < self.nav_history.len()).then_some(self.nav_pos + 1)
        } else {
            self.nav_pos.checked_sub(1)
        }
    }

    fn navigate_history(&mut self, forward: bool) {
        let Some(index) = self.history_target(forward) else {
            return;
        };
        self.nav_pos = index;
        self.desktop.sidebar_overlay = false;
        let page = self.nav_history[index];
        self.view = page.view();
        match page {
            Page::Settings(tab) => {
                self.desktop.settings_search.clear();
                self.settings_tab = tab;
            }
            Page::Tools(tab) => {
                self.skill_filter.clear();
                self.tools_tab = tab.for_theme();
            }
            Page::View(View::Bots) => self.resume_bot(),
            _ => {}
        }
    }

    fn split_divider(&mut self, ui: &mut Ui, area: Rect, agents: bool) -> f32 {
        let width = area.width();
        let minimum = 260_f32.min(width * 0.45);
        let default = if agents && self.chatting && self.chat.is_cloud() {
            // Keep the narrow composer until the other pane has room for its tools.
            (width - 489.).min(width * 0.55).max(371.)
        } else if agents {
            371.
        } else {
            width * 0.48
        };
        let left = self
            .prefs
            .desktop
            .split_fraction
            .map_or(default, |f| f * width);
        let mut x = area.left() + left.clamp(minimum, width - minimum);
        let handle = rect(pos2(x - 3., area.top()), 7., area.height());
        let drag = ui
            .interact(handle, Id::unique("split_divider"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal)
            .on_hover_text("Drag to resize · Double-click to reset");
        if drag.dragged()
            && let Some(pointer) = drag.interact_pointer_pos()
        {
            x = pointer
                .x
                .clamp(area.left() + minimum, area.right() - minimum);
            self.prefs.desktop.split_fraction = Some((x - area.left()) / width);
        }
        if drag.double_clicked() {
            self.prefs.desktop.split_fraction = None;
        }
        if drag.drag_stopped() || drag.double_clicked() {
            self.save_prefs();
        }
        let ink = if drag.hovered() || drag.dragged() {
            theme::primary()
        } else {
            theme::border()
        };
        ui.painter().vline(x, area.y_range(), Stroke::new(1., ink));
        x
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
        let margin = RESIZE_MARGIN;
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

impl App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut gpui_kit::Window) {
        self.native.begin();
        self.poll_background();
        let ctx = ui.ctx().clone();
        if self.prefs.desktop.high_contrast.is_none()
            && ctx.input(|i| i.events.contains(&Event::WindowFocused(true)))
        {
            let contrast = platform::high_contrast();
            if contrast != theme::high_contrast() {
                theme::set_high_contrast(contrast);
                theme::apply_visuals(&ctx, self.prefs.theme);
            }
        }
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0, theme::chrome());
        self.art.canvas = Rect::from_min_max(screen.min + vec2(0., TOP_BAR), screen.max);
        self.art.animated = self.prefs.desktop.animated_bg;
        let signed_in = self.auth.is_ready() || self.prefs.aicore_only;
        // The dashboard and its cards reveal their bars on hover.
        if self.view == View::Sessions && !self.chatting {
            ui.spacing_mut().scroll.dormant_handle_opacity = 0.;
        }
        if signed_in {
            self.desktop_shortcuts(&ctx);
        }
        let ease = emath::easing::cubic_out;
        let agents = signed_in && self.agents_window(screen.width());
        let desktop = signed_in && self.desktop_shell();
        let has_side_panel = supports_side_panel(self.view, agents);
        let side_open = if desktop && self.view == View::Browser {
            self.desktop.browser_sidebar && !self.needs_sidebar_overlay()
        } else if desktop {
            self.sidebar && agents && !self.needs_sidebar_overlay()
        } else {
            signed_in && self.sidebar && has_side_panel
        };
        let side_t = ctx.animate_bool_with_time_and_easing(
            Id::unique("sidebar_open"),
            side_open,
            motion::OPEN,
            ease,
        );
        let replace_rail = signed_in
            && !desktop
            && has_side_panel
            && self.side_panel == rail::SidePanel::Sessions;
        let agents_chrome_w = sidebar_chrome_width(replace_rail, side_t);
        self.title_bar(ui, screen, signed_in, agents_chrome_w);

        let mut area = Rect::from_min_max(screen.min + vec2(0., TOP_BAR), screen.max);

        // Terminal drawer slides up from the bottom edge.
        let term_t = ctx.animate_bool_with_time_and_easing(
            Id::unique("terminal_open"),
            self.terminal.open && !self.terminal_in_panel(),
            motion::OPEN,
            ease,
        );
        if term_t > 0. && !self.terminal_in_panel() {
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

        if desktop {
            ui.painter().rect_filled(area, 0, theme::window_bar());
            area.max -= vec2(6., 6.);
        }
        // Smoothly morph the single sidebar between 52 px (icon-only) and 300 px (icons + labels + sessions).
        if replace_rail {
            let side_rect = rect(area.min, agents_chrome_w, area.height());
            let mut side = ui.new_child(UiBuilder::new().id_salt("sidebar").max_rect(side_rect));
            side.set_clip_rect(side_rect);
            self.unified_sidebar(&mut side, side_rect, side_t);
            area.min.x += agents_chrome_w;
        } else {
            if signed_in && self.view != View::Editor {
                self.rail(ui, rect(area.min, rail::RAIL_W, area.height()));
                area.min.x += rail::RAIL_W;
            }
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
        }

        // Each new screen fades in while rising into place.
        let key = Id::unique((self.view, self.chatting, &self.chat.title, signed_in));
        let now = ctx.input(|i| i.time);
        if key != self.screen_key {
            self.screen_key = key;
            self.screen_since = now;
        }
        let screen_t = motion::progress(&ctx, now - self.screen_since, 0.32);
        if agents && !desktop {
            ui.painter().vline(area.left(), area.y_range(), Stroke::new(1., theme::border()));
            area = area.shrink2(vec2(1., 0.));
            area.min.y += 1.;
        }
        if desktop {
            ui.painter().rect_filled(area, 10, theme::bg());
        }
        let clip = area;
        let area = area.translate(vec2(0., (1. - screen_t) * 14.));
        let mut content = ui.new_child(UiBuilder::new().id_salt("screen").max_rect(area));
        content.set_clip_rect(clip);
        content.multiply_opacity(screen_t);
        {
            let ui = &mut content;
            match self.view {
                _ if !signed_in => self.login_screen(ui, screen),
                View::Board => self.session_board(ui, area),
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
                        page.min.x =
                            self.split_divider(ui, area, desktop && area.width() >= 760.) + 1.;
                        self.conversation(
                            ui,
                            Rect::from_min_max(area.min, pos2(page.left() - 1., area.bottom())),
                        );
                        if self.right_tab != RightTab::Browser {
                            self.right_tab = RightTab::Browser;
                        }
                        self.right_pane(ui, frame, page);
                    } else if !self.browser_start(ui, page)
                        && let Some(text) =
                            self.desktop.browser.show(ui, frame, page, self.chatting)
                    {
                        self.attachments
                            .push(("page-selection.txt".into(), text.into()));
                        self.goto_view(View::Sessions);
                        self.focus_prompt = true;
                    }
                }
                View::Split => {
                    let mid = self.split_divider(ui, area, agents);
                    let left_r = Rect::from_min_max(area.min, pos2(mid, area.max.y));
                    let right_r = Rect::from_min_max(pos2(mid + 1., area.min.y), area.max);
                    if self.chatting {
                        self.conversation(ui, left_r);
                    } else {
                        self.home(ui, left_r);
                    }
                    self.right_pane(ui, frame, right_r);
                }
                View::Bots => self.bots_screen(ui, area),
                View::Tools => self.tools_screen(ui, area),
                View::Settings => self.settings_screen(ui, area),
                View::Security => self.security_screen(ui, area),
                View::Review => self.review_screen(ui, area),
                View::Wiki => self.wiki_screen(ui, area),
                View::Apps => self.apps_screen(ui, area),
            }

            if signed_in && self.view == View::Sessions && !self.chatting && !theme::desktop() {
                let c = pos2(area.right() - 30., area.bottom() - 30.);
                let bug = Rect::from_center_size(c, vec2(32., 32.));
                let resp = ui
                    .interact(bug, ui.scope_id().with("diagnostics"), Sense::click())
                    .on_hover_text("Diagnostics: MCP servers and tools")
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().circle_filled(
                    c,
                    16.,
                    theme::surface()
                        .lerp_to_gamma(theme::surface_alt(), motion::hover(ui.ctx(), &resp)),
                );
                ui.painter()
                    .circle_stroke(c, 16., Stroke::new(1., theme::border()));
                art::glyph_resp(ui, c, '\u{ebe8}', 13., theme::fg2(), &resp);
                if resp.clicked() {
                    self.open_tools(tools_view::ToolsTab::Mcp);
                }
            }
        }

        if signed_in {
            self.desktop_dialogs(&ctx);
            self.session_inbox(&ctx);
            self.properties_drawer(&ctx);
        }
        #[cfg(not(target_os = "linux"))]
        self.desktop.browser.visibility(
            signed_in
                && (self.view == View::Browser
                    || (self.view == View::Split && self.right_tab == RightTab::Browser))
                && !self.desktop.palette
                && !self.desktop.inbox
                && !self.desktop.properties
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
                && !self.desktop.properties
                && !self.desktop.workspaces.open
                && self.chat.permissions.is_empty(),
        );
        self.editor.guard_exit(ui.ctx());
        if let Some(start) = self.desktop.merge_effect
            && (!self.prefs.desktop.celebration_effects
                || !motion::merge_confetti(&ctx, screen, start.elapsed().as_secs_f32()))
        {
            self.desktop.merge_effect = None;
        }
        if let Some((_, start)) = self.desktop.session_error.as_ref()
            && !self.prefs.desktop.keep_errors
        {
            let remaining = std::time::Duration::from_secs(10).saturating_sub(start.elapsed());
            if remaining.is_zero() {
                self.desktop.session_error = None;
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        let error = self.desktop.session_error.as_ref().map(|(text, _)| text);
        let message = error.unwrap_or(&self.notice);
        if !message.is_empty() {
            // Toasts rise and fade in each time the message changes.
            let t = motion::appear(&ctx, Id::unique(("notice", message)), motion::OPEN);
            let mut toast = ui.new_child(UiBuilder::new().id_salt("toast").max_rect(screen));
            toast.multiply_opacity(t);
            let ui = &mut toast;
            let message = short(message, 120);
            let w =
                (text_width(ui, &message, FontId::proportional(13.)) + 56.).min(area.width() - 40.);
            let bar = Rect::from_center_size(
                pos2(area.center().x, area.bottom() - 34. + (1. - t) * 18.),
                vec2(w, 32.),
            );
            ui.painter().rect_filled(bar, 9, theme::surface());
            ui.painter().rect_stroke(
                bar,
                9,
                Stroke::new(1., theme::border()),
                StrokeKind::Inside,
            );
            text_fit(ui, bar.min + vec2(14., 8.), &message, 13., theme::fg(), w - 48.);
            let close =
                Rect::from_center_size(pos2(bar.right() - 18., bar.center().y), vec2(22., 22.));
            let close_resp = hit(ui, close, "notice_close");
            if close_resp.clicked() {
                if error.is_some() {
                    self.desktop.session_error = None;
                } else {
                    self.notice.clear();
                }
            }
            art::glyph_resp(ui, close.center(), '\u{e711}', 9., theme::sub(), &close_resp);
        }
        self.resize_edges(ui, screen);
    }
}

fn main() {
    native::run();
}

fn workspace(ctx: &Context, host: native::Host) -> App {
    // The system UI font (Segoe UI, San Francisco, Ubuntu / Noto / DejaVu), its semibold,
    // and on Windows the Segoe MDL2 icon font. bundled fonts stay as fallbacks.
    let mut fonts = FontDefinitions::default();
    let bundled = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let (regular, semibold) = platform::ui_fonts();
    // macOS can provide both weights from the same variable font.
    let mut loaded = std::collections::HashMap::new();
    let mut first_readable = |paths: Vec<PathBuf>| {
        paths.into_iter().find_map(|path| {
            loaded
                .entry(path)
                .or_insert_with_key(|path| fs::read(path).ok().map(FontData::from_owned))
                .clone()
        })
    };
    let mut semi_family = Vec::new();
    // Position in the proportional family, so icons fall back from Segoe to the bundled font.
    for (name, font, position) in [
        (
            "Inter",
            Some(FontData::from_static(include_bytes!(
                "../assets/Inter-Regular.ttf"
            ))),
            Some(0),
        ),
        (
            "InterMedium",
            Some(FontData::from_static(include_bytes!(
                "../assets/Inter-Medium.ttf"
            ))),
            None,
        ),
        ("UI", first_readable(regular), Some(1)),
        ("UISemi", first_readable(semibold), None),
        (
            "Icons",
            platform::icon_font().map(FontData::from_owned),
            Some(2),
        ),
        (
            "BundledIcons",
            Some(FontData::from_static(include_bytes!(
                "../assets/devin-icons.ttf"
            ))),
            Some(3),
        ),
    ] {
        let Some(font) = font else {
            continue;
        };
        fonts.font_data.insert(name.into(), font.into());
        if let Some(position) = position {
            let list = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
            list.insert(position.min(list.len()), name.into());
        }
        semi_family.push(name.to_string());
    }
    // Semibold first, then the regular UI font, icons and the bundled fonts as fallbacks.
    semi_family.sort_by_key(|n| match n.as_str() {
        "InterMedium" => 0,
        "UISemi" => 1,
        "UI" => 2,
        _ => 3,
    });
    semi_family.extend(bundled);
    fonts
        .families
        .insert(FontFamily::Name("semi".into()), semi_family);
    fonts.font_data.insert(
        "Plex".into(),
        FontData::from_static(include_bytes!("../assets/IBMPlexMono-Regular.ttf")).into(),
    );
    let mut code_family = fonts.families[&FontFamily::Monospace].clone();
    code_family.insert(0, "Plex".into());
    fonts
        .families
        .insert(FontFamily::Name("code".into()), code_family);
    ctx.set_fonts(fonts);

    let dir = platform::data_dir().join("DevinRust");
    let path = dir.join("sessions.json");
    let prefs_path = dir.join("prefs.json");
    let history = store::load_for_startup(&path);
    let store::StartupPrefs {
        prefs,
        read_only: prefs_read_only,
        notice: prefs_notice,
    } = store::load_prefs(&prefs_path);
    theme::set_high_contrast(
        prefs
            .desktop
            .high_contrast
            .unwrap_or_else(platform::high_contrast),
    );
    theme::set_horizon(prefs.desktop.horizon());
    theme::apply_visuals(ctx, prefs.theme);
    if let Some(color) = prefs.desktop.icon_color {
        ctx.send_viewport_cmd(ViewportCommand::Icon(Some(
            art::application_icon(color).into(),
        )));
    }
    ctx.set_zoom_factor(prefs.desktop.zoom);
    let folder = env::current_dir().unwrap_or_else(|_| dir.clone());

    let mut cloud = cloud::CloudState::default();
    cloud.org_pref = prefs.org_id.clone();
    cloud.refresh(ctx.clone());
    let mut git = git::GitState::default();
    git.refresh(ctx.clone(), &folder);

    let mut desktop = desktop::Desktop::default();
    desktop.acp_agents = agent::registry::discover();
    App {
        native: host,
        desktop,
        background: Vec::new(),
        ctx: ctx.clone(),
        auth: agent::Auth::check(ctx.clone(), false),
        // poll_background starts the CLI hub and catalog after auth succeeds.
        hub: Default::default(),
        cloud,
        catalog: Default::default(),
        git,
        github: Default::default(),
        bots_page: Default::default(),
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
        prefs_read_only,
        selected: None,
        draft: String::new(),
        attachments: Vec::new(),
        slash: Default::default(),
        model_picker_state: Default::default(),
        search: String::new(),
        folder,
        notice: if history.read_only {
            store::HISTORY_READ_ONLY_NOTICE.into()
        } else {
            prefs_notice.unwrap_or_default()
        },
        sidebar: true,
        view: View::Sessions,
        right_tab: RightTab::Explorer(editor::SidebarMode::Files),
        right_tab_key: RightTab::Explorer(editor::SidebarMode::Files),
        right_tab_since: 0.,
        progress_filter: String::new(),
        nav_history: vec![Page::View(View::Sessions)],
        nav_pos: 0,
        tools_tab: tools_view::ToolsTab::Mcp,
        model_filter: String::new(),
        skill_filter: String::new(),
        renaming: false,
        rename_buf: String::new(),
    }
}

#[test]
fn split_tabs_stay_reachable_when_labels_no_longer_fit() {
    let ctx = Context::default();
    let mut fonts = FontDefinitions::default();
    let family = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .insert(FontFamily::Name("semi".into()), family);
    ctx.set_fonts(fonts);
    let tabs = RightTab::ALL.map(|tab| (tab, tab.icon(), tab.label(), tab.label()));
    // Include the old 420 px breakpoint where the last tab disappeared.
    for pane_width in [260., 420., 480., 720.] {
        let bounds = rect(pos2(8., 0.), pane_width - 48., 36.);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            icon_tabs(
                ui,
                bounds,
                Align::Min,
                &tabs,
                RightTab::Progress,
                "right_tabs",
            );
            let mut right = bounds.left();
            for (i, tab) in RightTab::ALL.iter().enumerate() {
                let id = ui.scope_id().with("right_tabs").with(i);
                let response = ui.ctx().read_response(id).expect("missing pane tab");
                let hit = response.interact_rect;
                assert!(
                    hit.width() >= 24. && hit.height() >= 24.,
                    "{tab:?} at {pane_width}"
                );
                assert!(
                    hit.left() >= right && hit.right() <= bounds.right(),
                    "{tab:?} at {pane_width}"
                );
                right = hit.right();
            }
        });
        output.textures_delta.clear();
    }
}

#[test]
fn search_icon_focuses_input_and_typing_preserves_alignment() {
    let field = rect(pos2(20., 8.), 260., 28.);
    let lens = pos2(field.left() + 16., field.center().y);
    let click = |pressed| Event::PointerButton {
        pos: lens,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for scale in [1., 1.2, 1.65] {
        let ctx = Context::default();
        ctx.set_zoom_factor(scale);
        let mut query = String::new();
        let mut frame = |events| {
            let input = RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                search_with_trailing_space(ui, field, &mut query, "Search sessions", 34.);
            });
            output.textures_delta.clear();
            output
        };
        let check_center = |output: Scene, expected: &str| {
            let label = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    Shape::Text(text) if text.galley.text() == expected => Some(text),
                    _ => None,
                })
                .expect("expected the placeholder or typed search query");
            let center = label.pos.y + label.galley.size().y / 2.;
            assert!(
                (center - lens.y).abs() * scale <= 1.,
                "{expected} at {scale}x"
            );
        };
        check_center(frame(vec![]), "Search sessions");
        let _ = frame(vec![Event::PointerMoved(lens), click(true), click(false)]);
        let _ = frame(vec![Event::Text("editor".into())]);
        check_center(frame(vec![]), "editor");
    }
}

fn supports_side_panel(view: View, agents: bool) -> bool {
    agents || matches!(view, View::Tools | View::Settings | View::Browser)
}

fn sidebar_chrome_width(replace_rail: bool, side_t: f32) -> f32 {
    let t = side_t.clamp(0., 1.);
    if replace_rail {
        rail::RAIL_W + (SIDEBAR_W - rail::RAIL_W) * t
    } else {
        rail::RAIL_W + SIDEBAR_W * t
    }
}

#[test]
fn agents_sidebar_width_interpolates_smoothly_without_overshoot() {
    assert_eq!(sidebar_chrome_width(true, 0.), rail::RAIL_W);
    assert_eq!(sidebar_chrome_width(true, 1.), SIDEBAR_W);
    let mid = sidebar_chrome_width(true, 0.5);
    assert!(mid > rail::RAIL_W && mid < SIDEBAR_W);
    assert_eq!(sidebar_chrome_width(false, 0.), rail::RAIL_W);
    assert_eq!(sidebar_chrome_width(false, 1.), rail::RAIL_W + SIDEBAR_W);
}

#[test]
fn settings_tools_and_browser_support_the_side_panel() {
    assert!(supports_side_panel(View::Settings, false));
    assert!(supports_side_panel(View::Tools, false));
    assert!(supports_side_panel(View::Browser, false));
    assert!(supports_side_panel(View::Sessions, true));
    assert!(!supports_side_panel(View::Editor, false));
    assert!(!supports_side_panel(View::Split, false));
    assert!(!supports_side_panel(View::Bots, false));
}
