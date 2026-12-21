use super::*;
use account::{DEVIN_WEB, SettingsTab, section};
use serde::{Deserialize, Serialize};
use tools_view::ToolsTab;
mod marketplace;
mod notifications;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Server {
    name: String,
    command: String,
    args: String,
    disabled: bool,
}

impl Server {
    fn editor(&mut self, ui: &mut Ui, servers: &[Server], editing: Option<usize>) -> bool {
        let label = if editing.is_some() {
            "Edit"
        } else {
            "Add server"
        };
        let button = ui.small_button(label);
        if button.clicked() {
            *self = editing.map(|i| servers[i].clone()).unwrap_or_default();
        }
        Popup::from_toggle_button_response(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(320.);
                ui.add(TextEdit::singleline(&mut self.name).hint_text("Server name"));
                ui.add(TextEdit::singleline(&mut self.command).hint_text("Executable path"));
                ui.add(
                    TextEdit::multiline(&mut self.args)
                        .desired_rows(2)
                        .hint_text("One argument per line"),
                );
                let duplicate = servers
                    .iter()
                    .enumerate()
                    .any(|(i, s)| Some(i) != editing && s.name == self.name);
                if duplicate {
                    ui.label("Choose a unique server name.");
                }
                let save = ui
                    .add_enabled(self.valid() && !duplicate, Button::new("Save"))
                    .clicked();
                if save {
                    ui.close();
                }
                save
            })
            .is_some_and(|response| response.inner)
    }

    fn valid(&self) -> bool {
        !self.name.is_empty()
            && self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            && !self.command.trim().is_empty()
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivitySource {
    #[default]
    Devin,
    Github,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub board: board::Board,
    pub split_fraction: Option<f32>,
    pub zoom: f32,
    /// None follows system settings. Older explicit boolean choices deserialize as Some.
    pub high_contrast: Option<bool>,
    pub keep_errors: bool,
    pub celebration_effects: bool,
    pub wide_chat: bool,
    pub hide_thoughts: bool,
    pub show_finished: bool,
    pub show_permissions: bool,
    pub show_errors: bool,
    pub flash_window: bool,
    pub instructions: String,
    pub servers: Vec<Server>,
    pub editor_size: f32,
    pub word_wrap: bool,
    pub queue: bool,
    pub animated_bg: bool,
    #[serde(default)]
    /// Older setting that could only turn the horizon on. `horizon` replaces it.
    pub horizon_bg: bool,
    pub horizon: Option<bool>,
    pub icon_color: Option<[u8; 3]>,
    pub compact_settings: bool,
    pub compact_tools: bool,
    pub shifted_shortcuts: std::collections::BTreeSet<String>,
    pub activity_source: ActivitySource,
    pub github_activity_user: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            board: Default::default(),
            split_fraction: None,
            zoom: 1.,
            high_contrast: None,
            keep_errors: false,
            celebration_effects: true,
            wide_chat: false,
            hide_thoughts: false,
            show_finished: true,
            show_permissions: true,
            show_errors: true,
            flash_window: false,
            instructions: String::new(),
            servers: vec![],
            editor_size: 13.,
            word_wrap: false,
            queue: true,
            animated_bg: true,
            horizon_bg: false,
            horizon: None,
            icon_color: None,
            compact_settings: false,
            compact_tools: false,
            shifted_shortcuts: Default::default(),
            activity_source: ActivitySource::Devin,
            github_activity_user: String::new(),
        }
    }
}

impl Preferences {
    pub fn horizon(&self) -> Option<bool> {
        self.horizon.or(self.horizon_bg.then_some(true))
    }

    pub fn mcp_servers(&self) -> Vec<serde_json::Value> {
        self.servers
            .iter()
            .filter(|s| !s.disabled && s.valid())
            .map(|s| {
                serde_json::json!({
                    "name": s.name, "command": s.command.trim(),
                    "args": s.args.lines().collect::<Vec<_>>(), "env": []
                })
            })
            .collect()
    }
}

#[derive(Default)]
pub struct Desktop {
    pub workspaces: workspaces::Workspaces,
    pub browser: browser::Browser,
    pub browser_sidebar: bool,
    pub sidebar_overlay: bool,
    pub automations: automations::Automations,
    pub palette: bool,
    pub(super) closed_tab: Option<sessions::ClosedTab>,
    pub analysis: Option<analysis::Request>,
    pub query: String,
    cursor: usize,
    category: Category,
    filter: String,
    pub settings_search: String,
    agent_filter: String,
    gallery: marketplace::Gallery,
    shortcut_filter: String,
    editor_settings: bool,
    modified_shortcuts: bool,
    pub cloud_platform: agent::CloudPlatform,
    server: Server,
    pub bot: bots::LocalBot,
    pub archived: bool,
    pub inbox: bool,
    pub inbox_filter: usize,
    pub properties: bool,
    pub acp_agents: Vec<agent::AcpAgent>,
    pub pages: pages::PagesState,
    pub alerts: Vec<sessions::Alert>,
    pub session_error: Option<(String, std::time::Instant)>,
    pub merge_effect: Option<std::time::Instant>,
    pub activity_panel: bool,
    pub github_user_draft: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Category {
    #[default]
    All,
    Sessions,
    Bots,
    Apps,
    Actions,
}

impl Category {
    const TABS: [(Self, &'static str); 5] = [
        (Self::All, "All"),
        (Self::Sessions, "Sessions"),
        (Self::Bots, "Bots"),
        (Self::Apps, "Apps"),
        (Self::Actions, "Actions"),
    ];

    fn cycle(self, backwards: bool) -> Self {
        let count = Self::TABS.len();
        let index = Self::TABS.iter().position(|(tab, _)| *tab == self).unwrap();
        Self::TABS[(index + if backwards { count - 1 } else { 1 }) % count].0
    }
}

#[derive(Clone, Copy)]
enum Action {
    New,
    View(View),
    Settings(SettingsTab),
    Tools(ToolsTab),
    Terminal,
    Sidebar,
    Folder,
    Workspaces,
    Panel(rail::SidePanel),
    Inbox,
    Session(usize),
    SessionLayout { list: bool },
    CloudBot(usize),
    LocalBot(usize),
    Tab(usize),
    Child,
    Export,
    Analysis(analysis::Profile),
    Hosted(&'static str),
    Theme(theme::ThemeId),
}

impl Action {
    fn category(self) -> Category {
        match self {
            Self::Session(_)
            | Self::SessionLayout { .. }
            | Self::Tab(_)
            | Self::View(View::Board)
            | Self::New => Category::Sessions,
            Self::CloudBot(_)
            | Self::LocalBot(_)
            | Self::View(View::Bots)
            | Self::Settings(SettingsTab::Bots) => Category::Bots,
            Self::Hosted(_) | Self::Tools(_) | Self::View(View::Browser) => Category::Apps,
            _ => Category::Actions,
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::New | Self::View(View::Board) => "",
            Self::LocalBot(_) | Self::CloudBot(_) => "Bots",
            Self::Session(_) | Self::Tab(_) => "Recent",
            Self::Hosted(_) | Self::Tools(_) => "Apps",
            _ => "Actions",
        }
    }
}

fn action_meta(action: Action) -> (snapicon::Icon, &'static str, Option<Color32>) {
    match action {
        Action::New => (snapicon::Icon::Plus, "", None),
        Action::CloudBot(_) | Action::LocalBot(_) => (snapicon::Icon::Bot, "", None),
        Action::View(View::Board) => (snapicon::Icon::Search, "", None),
        Action::SessionLayout { .. } => (snapicon::Icon::PanelLeft, "View", None),
        Action::View(View::Editor) => (snapicon::Icon::Code, "View", None),
        Action::View(View::Split) => (snapicon::Icon::PanelLeft, "View", None),
        Action::View(View::Bots) => (snapicon::Icon::Bot, "View", None),
        Action::View(View::Security) => (snapicon::Icon::ShieldCheck, "View", None),
        Action::View(View::Review) => (snapicon::Icon::GitPr, "View", None),
        Action::View(View::Wiki) => (snapicon::Icon::BookOpen, "View", None),
        Action::View(View::Apps) => (snapicon::Icon::Globe, "View", None),
        Action::View(_) => (snapicon::Icon::Home, "View", None),
        Action::Folder => (snapicon::Icon::Folder, "Workspace", None),
        Action::Workspaces => (snapicon::Icon::GitBranch, "Remote", None),
        Action::Sidebar => (snapicon::Icon::PanelLeft, "Ctrl+B", None),
        Action::Terminal => (snapicon::Icon::Terminal, "Ctrl+J", None),
        Action::Panel(rail::SidePanel::Bots) => (snapicon::Icon::Bot, "Panel", None),
        Action::Panel(rail::SidePanel::Review) => (snapicon::Icon::GitPr, "Panel", None),
        Action::Panel(_) => (snapicon::Icon::Home, "Panel", None),
        Action::Inbox => (snapicon::Icon::Inbox, "Inbox", None),
        Action::Settings(SettingsTab::Desktop) => (snapicon::Icon::Settings, "Ctrl+,", None),
        Action::Settings(_) => (snapicon::Icon::Settings, "Settings", None),
        Action::Tools(_) => (snapicon::Icon::Wrench, "Tools", None),
        Action::Session(_) => (snapicon::Icon::MessageCircle, "Session", None),
        Action::Tab(_) => (snapicon::Icon::History, "Open tab", None),
        Action::Child => (snapicon::Icon::GitBranch, "Session", None),
        Action::Export => (snapicon::Icon::FileText, "Export", None),
        Action::Analysis(_) => (snapicon::Icon::Search, "Analyze", None),
        Action::Hosted(_) => (snapicon::Icon::Globe, "Web", None),
        Action::Theme(id) => (snapicon::Icon::Sparkles, "Theme", Some(id.palette().primary)),
    }
}

fn paint_shortcut(ui: &Ui, right: f32, y: f32, shortcut: &str) -> f32 {
    let mut keys: Vec<_> = shortcut.split('+').collect();
    if cfg!(target_os = "macos") {
        if keys.starts_with(&["Cmd", "Shift"]) {
            keys.swap(0, 1);
        }
        for part in &mut keys {
            *part = match *part {
                "Cmd" => "⌘",
                "Ctrl" => "⌃",
                "Shift" => "⇧",
                "Alt" => "⌥",
                symbol => symbol,
            };
        }
    }
    model_picker::paint_shortcut_caps(ui, right, y, &keys)
}

fn paint_keycap_pill(ui: &Ui, r: Rect, label: &str) {
    ui.painter().rect_filled(r, 5, theme::surface_alt());
    ui.painter().rect_stroke(r, 5, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.), theme::sub());
}

pub(super) fn settings_row(ui: &mut Ui, title: &str, description: &str, width: f32) -> Rect {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
    let start = row.left_center();
    let available = row.width() - width - 12.;
    centered_label(
        ui,
        start - vec2(0., 10.),
        title,
        FontId::proportional(14.),
        theme::fg(),
        available,
    );
    centered_label(
        ui,
        start + vec2(0., 10.),
        description,
        FontId::proportional(13.),
        theme::fg2(),
        available,
    );
    rect(row.right_center() - vec2(width, 14.), width, 28.)
}

fn university_icon(p: &Painter, center: Pos2) {
    let stroke = Stroke::new(1.4, theme::fg());
    let left = center - vec2(11., 3.);
    let right = center + vec2(11., -3.);
    let top = vec![left, center - vec2(0., 8.), right, center + vec2(0., 2.)];
    p.add(Shape::closed_line(top, stroke));
    p.line_segment([right, right + vec2(0., 7.)], stroke);
    let brim = vec![
        center + vec2(-6., 0.),
        center + vec2(-6., 5.),
        center + vec2(0., 8.),
        center + vec2(6., 5.),
        center + vec2(6., 0.),
    ];
    p.add(Shape::line(brim, stroke));
}

impl App {
    fn app_controls(&mut self, ui: &mut Ui) {
        let general = card_frame().inner_margin(Margin::symmetric(18, 11));
        account::section_with_frame(ui, "General", general, |ui| {
            ui.spacing_mut().item_spacing.y = 12.;
            ui.spacing_mut().button_padding = vec2(6., 3.);
            let action = settings_row(
                ui,
                "Customize application icon",
                "Choose a preset color for the application icon",
                80.,
            );
            let anchor = ui.place(action, Button::new(RichText::new("Customize").size(13.)));
            motion::menu(&anchor, 164., |ui| {
                for (label, color) in [
                    ("White", None),
                    ("Midnight", Some([15, 23, 42])),
                    ("Blue", Some([34, 92, 202])),
                    ("Violet", Some([108, 67, 185])),
                    ("Forest", Some([21, 119, 86])),
                ] {
                    if ui
                        .selectable_label(self.prefs.desktop.icon_color == color, label)
                        .clicked()
                    {
                        self.prefs.desktop.icon_color = color;
                        let icon = color
                            .map(art::application_icon)
                            .unwrap_or_else(art::window_icon);
                        ui.ctx()
                            .send_viewport_cmd(ViewportCommand::Icon(Some(icon.into())));
                        self.save_prefs();
                        ui.close();
                    }
                }
            });
            let open = settings_row(
                ui,
                "Open editor settings",
                "Change the editor font size and line wrapping",
                50.,
            );
            if ui
                .place(open, Button::new(RichText::new("Open").size(13.)))
                .clicked()
            {
                self.desktop.editor_settings = true;
            }
        });
        section(ui, "Extensions", |ui| self.marketplace_settings(ui));
        section(ui, "Agents", |ui| {
            use model_picker::SendTarget;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
            search_field(ui, r, &mut self.desktop.agent_filter, "Search agents...");
            let filter = self.desktop.agent_filter.trim().to_lowercase();
            let mut found = false;
            for (target, title, description, icon) in [
                (
                    SendTarget::Cloud,
                    "Devin Cloud",
                    "Sessions run on Devin’s machine in the cloud",
                    snapicon::Icon::Cloud,
                ),
                (
                    SendTarget::Local,
                    "Devin Local",
                    "Devin coding agent via Devin CLI",
                    snapicon::Icon::Terminal,
                ),
                (
                    SendTarget::Aicore,
                    "aicore",
                    "Use your own model",
                    snapicon::Icon::Sparkles,
                ),
            ] {
                if !title.to_lowercase().contains(&filter)
                    && !description.to_lowercase().contains(&filter)
                {
                    continue;
                }
                found = true;
                let (row, resp) = hover_row(ui, 60.);
                let selected = self.send_target() == target;
                art::icon_resp(
                    ui,
                    row.left_center() + vec2(29., 0.),
                    icon,
                    26.,
                    theme::fg(),
                    &resp,
                );
                let start = row.left_center() + vec2(61., 0.);
                centered_label(
                    ui,
                    start - vec2(0., 10.),
                    title,
                    FontId::proportional(14.),
                    theme::fg(),
                    row.width() - 150.,
                );
                centered_label(
                    ui,
                    start + vec2(0., 10.),
                    description,
                    FontId::proportional(12.),
                    theme::fg2(),
                    row.width() - 150.,
                );
                if selected || resp.hovered() {
                    ui.painter().text(
                        row.right_center() - vec2(10., 0.),
                        Align2::RIGHT_CENTER,
                        if selected { "Default" } else { "Set default" },
                        FontId::proportional(12.),
                        if selected {
                            theme::green()
                        } else {
                            theme::fg()
                        },
                    );
                }
                if resp
                    .on_hover_text("Set the default for new sessions")
                    .clicked()
                {
                    self.set_send_target(target);
                }
            }
            if !found {
                ui.label("No matching agents");
            }
        });
    }

    pub fn desktop_settings(&mut self, ui: &mut Ui) {
        self.app_controls(ui);
        let p = &mut self.prefs.desktop;
        let mut changed = false;
        section(ui, "Appearance", |ui| {
            if ui
                .add(
                    Slider::new(&mut p.zoom, 0.8..=1.65)
                        .step_by(0.05)
                        .text("Interface scale"),
                )
                .changed()
            {
                ui.ctx().set_zoom_factor(p.zoom);
                changed = true;
            }
            if ui.button("Reset session filters and layout").clicked() {
                p.board = Default::default();
                p.split_fraction = None;
                self.search.clear();
                changed = true;
            }
            changed |= ui
                .checkbox(&mut p.animated_bg, "Animated theme background")
                .changed();
            let mut horizon = theme::classic_horizon();
            if ui.checkbox(&mut horizon, "Horizon background").changed() {
                p.horizon = Some(horizon);
                theme::set_horizon(p.horizon);
                changed = true;
            }
        });
        section(ui, "Chat", |ui| {
            changed |= ui
                .checkbox(&mut p.hide_thoughts, "Hide reasoning in chat")
                .changed();
            changed |= ui
                .checkbox(&mut p.queue, "Queue follow-ups while an agent is working")
                .changed();
        });
        section(ui, "Instructions for new aicore connections", |ui| {
            changed |= ui
                .add(
                    TextEdit::multiline(&mut p.instructions)
                        .hint_text("Coding conventions and preferences")
                        .desired_width(f32::INFINITY),
                )
                .changed();
        });
        if changed {
            self.save_prefs();
        }
        let mut picked_theme = None;
        section(ui, "Theme", |ui| {
            ui.label(
                RichText::new("Pick a color palette for Devin Rust, the halftone wallpaper, and the embedded Devin IDE.")
                    .size(12.5)
                    .color(theme::sub()),
            );
            ui.add_space(8.);
            let active = self.prefs.theme;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                for id in theme::ThemeId::ALL {
                    let pal = id.palette();
                    let selected = id == active;
                    let (r, resp) = ui.allocate_exact_size(vec2(174., 88.), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(r, 10, pal.surface);
                    let banner = Rect::from_min_max(r.min, pos2(r.right(), r.top() + 36.));
                    p.rect_filled(
                        banner,
                        CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 },
                        pal.bg,
                    );
                    for step in 0..15 {
                        let t = step as f32 / 14.;
                        let x = banner.left() + 10. + t * (banner.width() - 20.);
                        let wy = banner.center().y + (t * 4.4 - 0.8).sin() * 6.5;
                        p.circle_filled(pos2(x, wy - 3.2), 3.1, pal.primary);
                        p.circle_filled(pos2(x + 2., wy + 2.6), 2.5, pal.accent);
                        p.circle_filled(pos2(x - 1., wy + 7.2), 1.4, pal.primary.gamma_multiply(0.55));
                    }
                    p.circle_filled(pos2(banner.left() + 14., banner.top() + 8.), 1.6, pal.accent);
                    p.circle_filled(pos2(banner.right() - 16., banner.top() + 9.), 1.6, pal.primary);
                    p.text(
                        pos2(r.left() + 10., banner.bottom() + 14.),
                        Align2::LEFT_CENTER,
                        pal.name,
                        semi(13.),
                        pal.fg,
                    );
                    let mode_tag = if id == theme::ThemeId::Tide {
                        "Cognition"
                    } else if pal.light {
                        "Light"
                    } else {
                        "Dark"
                    };
                    p.text(
                        pos2(r.right() - 10., banner.bottom() + 14.),
                        Align2::RIGHT_CENTER,
                        mode_tag,
                        FontId::proportional(10.5),
                        pal.sub,
                    );
                    let sw_y = r.bottom() - 16.;
                    for (idx, col) in [pal.bg, pal.surface, pal.primary, pal.accent, pal.fg]
                        .into_iter()
                        .enumerate()
                    {
                        let sr = rect(pos2(r.left() + 10. + idx as f32 * 22., sw_y - 6.), 18., 12.);
                        p.rect_filled(sr, 3, col);
                        p.rect_stroke(
                            sr,
                            3,
                            Stroke::new(0.8, Color32::from_rgba_unmultiplied(pal.fg.r(), pal.fg.g(), pal.fg.b(), 40)),
                            StrokeKind::Inside,
                        );
                    }
                    let hover_t = motion::hover(ui.ctx(), &resp);
                    let stroke = if selected {
                        Stroke::new(2., pal.primary)
                    } else if hover_t > 0.05 {
                        Stroke::new(1.5, pal.primary.gamma_multiply(0.55 * hover_t))
                    } else {
                        Stroke::new(1., theme::border())
                    };
                    p.rect_stroke(r, 10, stroke, StrokeKind::Inside);
                    if selected {
                        let badge = pos2(r.right() - 14., r.bottom() - 16.);
                        p.circle_filled(badge, 7.5, pal.primary);
                        art::glyph(p, badge, '\u{e73e}', 9.5, pal.on_primary);
                    }
                    if resp
                        .on_hover_text(format!("{} — {}", pal.name, pal.tagline))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        picked_theme = Some(id);
                    }
                }
            });
        });
        if let Some(id) = picked_theme {
            self.set_theme(id);
        }

    }

    pub(super) fn keyboard_shortcuts(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let shifted = &mut self.prefs.desktop.shifted_shortcuts;
        ui.horizontal_wrapped(|ui| {
            let width =
                (ui.available_width() - if theme::desktop() { 110. } else { 212. }).max(110.);
            let (r, _) = ui.allocate_exact_size(vec2(width, 28.), Sense::hover());
            search_field(ui, r, &mut self.desktop.shortcut_filter, "Search shortcuts");
            if theme::desktop() {
                let (tabs, _) = ui.allocate_exact_size(vec2(102., 26.), Sense::hover());
                ui.painter().rect_filled(tabs, 7, theme::surface_alt());
                for (modified, label, offset, width) in
                    [(false, "All", 2., 32.), (true, "Modified", 34., 66.)]
                {
                    let tab = rect(tabs.min + vec2(offset, 2.), width, 22.);
                    let response = hit(ui, tab, label);
                    if response.clicked() {
                        self.desktop.modified_shortcuts = modified;
                    }
                    let active = self.desktop.modified_shortcuts == modified;
                    selection_fill(ui, tab, &response, active);
                    ui.painter().text(
                        tab.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.),
                        if active { theme::fg() } else { theme::fg2() },
                    );
                }
            } else {
                ui.selectable_value(&mut self.desktop.modified_shortcuts, false, "All");
                ui.selectable_value(&mut self.desktop.modified_shortcuts, true, "Modified");
            }
            if !theme::desktop()
                && ui
                    .add_enabled(!shifted.is_empty(), Button::new("Reset all"))
                    .clicked()
            {
                shifted.clear();
                changed = true;
            }
        });
        ui.add_space(26.);
        let query = self.desktop.shortcut_filter.trim().to_lowercase();
        let frame = card_frame().inner_margin(Margin::symmetric(18, 5));
        account::section_with_frame(ui, "General", frame, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let mut found = false;
            let base = platform::SHORTCUT;
            let shifted_base = format!("{base}Shift+");
            for (key, label, prefix) in [
                (Key::N, "New session", base),
                (Key::Quote, "Toggle Cloud / Local", base),
                (Key::OpenBracket, "Back", base),
                (Key::CloseBracket, "Forward", base),
                (Key::L, "Copy link", &shifted_base),
                (Key::E, "Mark session done", &shifted_base),
                (Key::Backspace, "Stop Devin", &shifted_base),
                (Key::K, "Command palette", base),
                (Key::Questionmark, "Show keyboard shortcuts", "Shift+"),
                (Key::A, "Search sessions", &shifted_base),
                (Key::ArrowUp, "Previous session", "Alt+"),
                (Key::ArrowDown, "Next session", "Alt+"),
                (Key::W, "Close window tab", base),
                (Key::Tab, "Next window tab", "Ctrl+"),
                (Key::Tab, "Previous window tab", "Ctrl+Shift+"),
                (Key::T, "New window tab", base),
                (Key::T, "Reopen closed window tab", &shifted_base),
                (Key::B, "Toggle sidebar", base),
                (Key::E, "Switch Agents / IDE view", base),
                (Key::Comma, "App Settings", base),
                (Key::J, "Toggle terminal", base),
                (Key::Backtick, "Toggle terminal", base),
                (Key::L, "Quote chat or code selection", base),
                (Key::I, "Request an edit to selected code", base),
                (Key::Enter, "Send or queue a message", base),
                (Key::S, "Save file", base),
                (Key::F, "Find in editor or settings", base),
                (Key::H, "Replace in editor", base),
                (Key::P, "Go to File", base),
                (Key::G, "Go to Line", base),
            ] {
                let editable = matches!(
                    key,
                    Key::N | Key::K | Key::B | Key::E | Key::Comma | Key::J | Key::Backtick
                );
                let modified = editable && shifted.contains(key.name());
                let symbol = match key {
                    Key::Comma => ",",
                    Key::Backtick => "`",
                    Key::OpenBracket => "[",
                    Key::CloseBracket => "]",
                    Key::Questionmark => "?",
                    Key::ArrowUp => "↑",
                    Key::ArrowDown => "↓",
                    _ => key.name(),
                };
                let alternate = match key {
                    Key::OpenBracket => Some(format!("{base}←")),
                    Key::CloseBracket => Some(format!("{base}→")),
                    Key::ArrowUp => Some("Alt+K".into()),
                    Key::ArrowDown => Some("Alt+J".into()),
                    Key::Tab if prefix == "Ctrl+" => Some(format!("{shifted_base}]")),
                    Key::Tab => Some(format!("{shifted_base}[")),
                    _ => None,
                };
                let shortcut = if modified {
                    format!("{shifted_base}{symbol}")
                } else {
                    format!("{prefix}{symbol}")
                };
                if (self.desktop.modified_shortcuts && !modified)
                    || (!label.to_lowercase().contains(&query)
                        && !shortcut.to_lowercase().contains(&query)
                        && !alternate
                            .as_ref()
                            .is_some_and(|s| s.to_lowercase().contains(&query)))
                {
                    continue;
                }
                found = true;
                let (row, resp) = if editable {
                    hover_row(ui, 38.)
                } else {
                    ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover())
                };
                let inset = if row.width() > 520. { 56. } else { 8. };
                let right = row.right() - inset;
                let mut width = 0.;
                if row.width() >= 380.
                    && let Some(alt) = alternate
                {
                    width = paint_shortcut(ui, right, row.center().y, &alt);
                    ui.painter().text(
                        pos2(right - width - 5., row.center().y),
                        Align2::CENTER_CENTER,
                        "·",
                        FontId::proportional(12.),
                        theme::fg2(),
                    );
                    width += 13.;
                }
                width += paint_shortcut(ui, right - width, row.center().y, &shortcut);
                centered_label(
                    ui,
                    row.left_center(),
                    label,
                    FontId::proportional(14.),
                    theme::fg(),
                    row.width() - width - inset - 17.,
                );
                if editable {
                    let anchor = resp.on_hover_text("Change shortcut");
                    motion::menu(&anchor, 168., |ui| {
                        for (use_shift, name) in [
                            (false, format!("{base}{symbol}")),
                            (true, format!("{base}Shift+{symbol}")),
                        ] {
                            if ui.selectable_label(modified == use_shift, name).clicked() {
                                changed |= if use_shift {
                                    shifted.insert(key.name().into())
                                } else {
                                    shifted.remove(key.name())
                                };
                                ui.close();
                            }
                        }
                    });
                }
            }
            if !found {
                ui.label("No matching shortcuts");
            }
        });
        if changed {
            self.save_prefs();
        }
    }

    pub fn notifications(&mut self, ui: &mut Ui) {
        if self.cloud.snap.connected {
            self.account_notifications(ui);
            ui.add_space(20.);
            ui.collapsing("Session inbox on this device", |ui| {
                self.device_notifications(ui)
            });
        } else {
            self.device_notifications(ui);
        }
    }

    fn device_notifications(&mut self, ui: &mut Ui) {
        let p = &mut self.prefs.desktop;
        let mut changed = false;
        let notifications = format!("{DEVIN_WEB}/settings/notifications");
        let inbox = |ui: &mut Ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.;
            for (label, detail, local) in [
                (
                    "My sessions",
                    "Sessions that need you, finish, or can be restarted.",
                    Some(&mut p.show_finished),
                ),
                (
                    "Usage & billing",
                    "Usage limits, budgets and contract dates.",
                    None,
                ),
                (
                    "Requests & approvals",
                    "Requests waiting on you, and answers to your own requests.",
                    Some(&mut p.show_permissions),
                ),
                (
                    "Automations & integrations",
                    "Failed runs, disconnected integrations and disabled webhooks.",
                    None,
                ),
                (
                    "Security",
                    "Changes to your organization’s security settings.",
                    None,
                ),
            ] {
                let id = ui.make_persistent_id(("notification_group", label));
                let mut expanded = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
                let mut header = row;
                header.max.x -= 50.;
                let response = hit(ui, header, label).on_hover_text(detail);
                if response.clicked() {
                    expanded = !expanded;
                    ui.data_mut(|d| d.insert_temp(id, expanded));
                }
                let dir = chat::chevron_dir(ui, &response, expanded);
                art::chevron(
                    ui.painter(),
                    row.left_center() + vec2(12., 0.),
                    dir,
                    theme::sub(),
                );
                let mut text = child(
                    ui,
                    Rect::from_min_max(header.min + vec2(36., 0.), header.max),
                    label,
                );
                settings_row(&mut text, label, detail, 0.);
                let action =
                    Rect::from_center_size(row.right_center() - vec2(19., 0.), vec2(38., 21.));
                if let Some(enabled) = local {
                    let mut toggle = child(ui, action, &format!("toggle_{label}"));
                    let tip = if label == "My sessions" {
                        "Notify me when a turn finishes on this device"
                    } else {
                        "Notify me about requests on this device"
                    };
                    if model_picker::toggle_switch(&mut toggle, label, *enabled)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        *enabled = !*enabled;
                        changed = true;
                    }
                } else {
                    let link = hit(ui, action, &format!("manage_{label}"))
                        .on_hover_text("Manage in Devin");
                    art::icon_resp(
                        ui,
                        action.center(),
                        snapicon::Icon::ExternalLink,
                        15.,
                        theme::fg2(),
                        &link,
                    );
                    if link.clicked() {
                        cloud::open_url(&notifications);
                    }
                }
                let reveal_t = motion::reveal(ui.ctx(), id.with("body"), expanded);
                if reveal_t > 0.01 {
                    ui.indent(id, |ui| {
                        ui.multiply_opacity(reveal_t);
                        if label == "My sessions" {
                            changed |= ui
                                .checkbox(&mut p.show_errors, "Session errors on this device")
                                .changed();
                            changed |= ui
                                .checkbox(
                                    &mut p.flash_window,
                                    "Highlight the app when it’s in the background",
                                )
                                .changed();
                        }
                        ui.hyperlink_to(format!("Manage {label} in Devin"), &notifications);
                    });
                }
            }
        };
        if theme::desktop() {
            card_frame()
                .inner_margin(Margin::symmetric(18, 11))
                .fill(theme::desktop_card())
                .show(ui, inbox);
        } else {
            section(ui, "Session inbox on this device", inbox);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open inbox").clicked() {
                self.desktop.inbox = true;
            }
            ui.hyperlink_to("Cloud and mobile notifications", &notifications);
        });
        if changed {
            self.save_prefs();
        }
    }

    pub fn connections(&mut self, ui: &mut Ui) {
        use cloud::{Request, connections::Plan};
        let connected = self.cloud.snap.connected && !self.cloud.loading;
        if connected {
            if ui.input(|i| i.events.contains(&Event::WindowFocused(true))) {
                self.cloud.connections.refresh();
            }
            self.cloud
                .connections
                .poll(ui.ctx(), &self.cloud.snap.billing.org_id);
        }
        let plan = self.cloud.connections.plan();
        let plan_status = match plan {
            Some(Plan::Linked(_)) => "ChatGPT account linked",
            Some(Plan::NotConnected) => "Not linked",
            Some(Plan::Ineligible) => "Unavailable for this account",
            Some(Plan::Error) => "Check connection",
            None => "",
        };
        let phone_state = self.cloud.connections.imessage();
        let retry_phone = matches!(phone_state, Request::Unavailable);
        let (phone, phone_hint) = match phone_state {
            Request::Ready(true) => ("Linked", "Manage your number from a Bot’s settings"),
            Request::Ready(false) => ("Not linked", "Link your number from a Bot’s settings"),
            Request::Loading(_) => ("Checking connection…", "Phone number or Apple ID"),
            Request::Unavailable => ("Could not load iMessage status", "Phone number or Apple ID"),
            Request::Idle => (
                "Phone number or Apple ID",
                "Manage iMessage from a Bot’s settings",
            ),
        };
        let frame = card_frame()
            .fill(theme::desktop_card())
            .inner_margin(Margin::symmetric(18, 11));
        let banner = frame.inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().interact_size.y = 18.;
                let (icon, _) = ui.allocate_exact_size(vec2(15., 16.), Sense::hover());
                ui.painter().circle_filled(icon.center(), 7.5, theme::primary());
                ui.painter().text(icon.center(), Align2::CENTER_CENTER, "i", semi(11.), theme::bg());
                ui.label(RichText::new("MCPs are now in Customize").font(semi(14.)));
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.spacing_mut().interact_size.y = 18.;
                ui.label(RichText::new("Connect your MCPs alongside skills, rules, and hooks across cloud and local using plugins.").size(13.).color(theme::fg2()));
                ui.hyperlink_to("Learn more", "https://docs.devin.ai/cli/extensibility/plugins/overview");
            });
            ui.add_space(6.);
            if ui.add(Button::new(RichText::new("Go to Customize").color(theme::bg())).fill(theme::fg())).clicked() {
                self.open_tools(ToolsTab::Mcp);
            }
        });
        let bounds = banner.response.rect.shrink(3.);
        ui.painter().vline(
            bounds.left(),
            bounds.y_range(),
            Stroke::new(3., theme::primary()),
        );
        ui.add_space(28.);
        let connections = format!("{DEVIN_WEB}/account/connections");
        const IMESSAGE: &str = "iMessage";
        const CHATGPT: &str = "ChatGPT subscription";
        for (group, title, detail, action) in [
            (
                None,
                "Devin University",
                "Learn how to use Devin most effectively",
                "Log in to Devin University",
            ),
            (
                Some(IMESSAGE),
                phone,
                phone_hint,
                if retry_phone { "Retry" } else { "Open Bots" },
            ),
            (
                Some(CHATGPT),
                "ChatGPT account",
                "Link your account to use your ChatGPT plan in Devin.",
                "Manage in browser",
            ),
        ] {
            if let Some(group) = group {
                ui.label(RichText::new(group).size(14.));
                if group == IMESSAGE {
                    ui.label(
                        RichText::new("The number or Apple ID you text your Bots from")
                            .color(theme::fg2()),
                    );
                }
                ui.add_space(6.);
            }
            let status = if group == Some(CHATGPT) {
                plan_status
            } else {
                ""
            };
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                let open = if ui.available_width() >= 520. {
                    ui.spacing_mut().button_padding.x = 6.;
                    let width = text_width(ui, action, FontId::proportional(14.)) + 16.;
                    let slot = if group.is_none() {
                        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
                        university_icon(ui.painter(), row.left_center() + vec2(13., 0.));
                        let bounds = Rect::from_min_max(row.min + vec2(36., 0.), row.max);
                        settings_row(&mut child(ui, bounds, "university"), title, detail, width)
                    } else {
                        settings_row(ui, title, detail, width)
                    };
                    if !status.is_empty() {
                        let label = FontId::proportional(13.);
                        let status_width = text_width(ui, status, label.clone());
                        let left = slot.left() - 12. - status_width;
                        if left - ui.min_rect().left() > text_width(ui, detail, label.clone()) + 10. {
                            ui.painter().text(
                                slot.left_center() - vec2(12., 0.),
                                Align2::RIGHT_CENTER, status, label, theme::fg2(),
                            );
                        } else {
                            ui.label(status);
                        }
                    }
                    ui.place(slot, Button::new(action)).clicked()
                } else {
                    ui.strong(title);
                    ui.label(detail);
                    if !status.is_empty() {
                        ui.label(status);
                    }
                    ui.button(action).clicked()
                };
                if open {
                    match group {
                        None => cloud::open_url(&format!("{connections}#personal-university")),
                        Some(IMESSAGE) if retry_phone => {
                            self.cloud.connections.refresh();
                            ui.ctx().request_repaint();
                        }
                        Some(IMESSAGE) => self.open_bots_page(),
                        _ => cloud::open_url(&format!("{connections}?viewer=web#personal-chatgpt-account")),
                    }
                }
                if group == Some(CHATGPT) {
                    ui.add_space(4.);
                    let title = "Use your ChatGPT plan";
                    if let Some(Plan::Linked(on)) = plan {
                        let slot = account::appearance_row(
                            ui, title,
                            "Run supported models on your ChatGPT subscription instead of your Devin plan.",
                            38.,
                        );
                        let bounds = Rect::from_center_size(slot.center(), vec2(38., 21.));
                        let mut toggle = child(ui, bounds, title);
                        if !connected {
                            toggle.disable();
                        }
                        if model_picker::toggle_switch(&mut toggle, title, on).clicked() {
                            self.cloud.connections.toggle(ui.ctx(), &self.cloud.snap.billing.org_id);
                        }
                    } else if self.cloud.connections.pending() {
                        ui.spinner();
                    } else {
                        ui.label(title);
                        ui.label(RichText::new("Manage supported models and subscription preferences in Devin Connections.").size(13.).color(theme::fg2()));
                        if plan == Some(Plan::Error) && ui.button("Retry").clicked() {
                            self.cloud.connections.refresh();
                            ui.ctx().request_repaint();
                        }
                    }
                }
            });
            ui.add_space(28.);
        }
        section(ui, "Integrations", |ui| {
            ui.hyperlink_to("Manage personal integrations", &connections);
            ui.label(if self.hub.ready {
                "Devin CLI connected"
            } else {
                "Devin CLI offline"
            });
            if !self.github.login.is_empty() {
                ui.label(format!("GitHub · {}", self.github.login));
            }
            for server in &self.hub.mcp_servers {
                ui.label(format!("{} · {}", server.id, server.status));
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Manage Devin MCPs").clicked() {
                    self.open_tools(ToolsTab::Mcp);
                }
                if ui.button("Plugins and rules").clicked() {
                    self.open_tools(ToolsTab::Plugins);
                }
                if ui.button("Model providers").clicked() {
                    self.open_settings(SettingsTab::Harness);
                }
            });
        });
        section(ui, "Local MCP servers for aicore", |ui| {
            ui.label("Enabled servers start with each new aicore connection. Arguments are stored locally. Use environment variables for secrets.");
            let mut changed = false;
            let mut remove = None;
            let list = &mut self.prefs.desktop.servers;
            let form = &mut self.desktop.server;
            for i in 0..list.len() {
                ui.push_id(&list[i].name.clone(), |ui| {
                    ui.horizontal(|ui| {
                        let mut enabled = !list[i].disabled;
                        if ui.checkbox(&mut enabled, &list[i].name).changed() {
                            list[i].disabled = !enabled;
                            changed = true;
                        }
                        if form.editor(ui, list, Some(i)) {
                            list[i] = std::mem::take(form);
                            changed = true;
                        }
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    })
                });
            }
            if let Some(i) = remove {
                list.remove(i);
                changed = true;
            }
            if form.editor(ui, list, None) {
                list.push(std::mem::take(form));
                changed = true;
            }
            if changed {
                self.save_prefs();
            }
        });
        self.cloud_directory(ui, true);
    }

    pub fn cloud_directory(&mut self, ui: &mut Ui, connections: bool) {
        if connections {
            ui.hyperlink_to(
                "Manage cloud connections",
                format!("{DEVIN_WEB}/settings/connections"),
            );
        } else {
            ui.label(
                "Hosted settings open in a browser. Access depends on your organization and plan.",
            );
            ui.add(
                TextEdit::singleline(&mut self.desktop.filter).hint_text("Filter cloud settings"),
            );
        }
        let query = self.desktop.filter.trim().to_lowercase();
        let mut last = "";
        for &(group, name, path) in directory::PAGES {
            if connections {
                if !path.starts_with("/settings/connections/") {
                    continue;
                }
            } else if !format!("{group} {name} {path}")
                .to_lowercase()
                .contains(&query)
            {
                continue;
            }
            if last != group {
                ui.add_space(8.);
                ui.strong(group);
                last = group;
            }
            if ui.link(name).on_hover_text(path).clicked() {
                self.browse(&format!("{DEVIN_WEB}{path}"));
            }
        }
    }

    pub fn open_command_palette(&mut self) {
        self.desktop.palette = true;
        self.desktop.query.clear();
        self.desktop.cursor = 0;
        self.desktop.category = Category::All;
    }

    fn adjacent_session(&mut self, forward: bool) {
        let entries = self.matching_sessions();
        let current = entries
            .iter()
            .position(|entry| Some(&entry.sel) == self.selected.as_ref());
        let target = match (current, forward) {
            (Some(index), true) => entries.get(index + 1),
            (Some(index), false) => index.checked_sub(1).and_then(|i| entries.get(i)),
            (None, true) => entries.first(),
            (None, false) => entries.last(),
        };
        if let Some(entry) = target {
            self.open_entry(entry.clone());
        }
    }

    pub fn desktop_shortcuts(&mut self, ctx: &Context) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) || !self.chat.permissions.is_empty() {
            return;
        }
        let pressed = |modifiers: Modifiers, key: Key| {
            ctx.input_mut(|input| {
                let count = input.events.len();
                input.events.retain(|event| {
                    !matches!(
                        event,
                        Event::Key { key: k, pressed: true, modifiers: m, .. }
                            if *k == key && m.matches_exact(modifiers)
                    )
                });
                input.events.len() != count
            })
        };
        let key = |k: Key| {
            let mut modifiers = Modifiers::COMMAND;
            modifiers.shift = self.prefs.desktop.shifted_shortcuts.contains(k.name());
            pressed(modifiers, k)
        };
        let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
        let typing = ctx.wants_keyboard_input();
        if self.view == View::Split
            || (self.view == View::Editor && self.ide.engine == ide::IdeEngine::BuiltIn)
        {
            let line = pressed(Modifiers::COMMAND, Key::G);
            if line || pressed(Modifiers::COMMAND, Key::P) {
                self.editor.open_picker(&self.folder, line);
                return;
            }
        }
        if pressed(shifted, Key::A) {
            self.open_command_palette();
            self.desktop.category = Category::Sessions;
        } else if pressed(shifted, Key::L) {
            if self.chatting && self.chat.is_cloud() && !self.chat.web_url.is_empty() {
                ctx.copy_text(self.chat.web_url.clone());
                self.notice = "Copied session link".into();
            } else if self.chatting && let Some(id) = self.chat.id.clone() {
                ctx.copy_text(id.clone());
                self.notice = format!("Copied session ID {id}");
            } else {
                self.notice = "Open a session to copy its link or ID.".into();
            }
        } else if pressed(shifted, Key::E) {
            if self.chatting && let Some(sel) = self.selected.clone() {
                self.toggle_done(sel);
            }
        } else if pressed(Modifiers::COMMAND, Key::Quote) {
            let next = if self.cloud_mode {
                model_picker::SendTarget::Local
            } else {
                model_picker::SendTarget::Cloud
            };
            self.set_send_target(next);
            self.notice = match next {
                model_picker::SendTarget::Cloud => "Switched to Devin Cloud".into(),
                _ => "Switched to Local".into(),
            };
        } else if !typing
            && (pressed(Modifiers::SHIFT, Key::Questionmark)
                || pressed(Modifiers::SHIFT, Key::Slash))
        {
            self.open_settings(SettingsTab::Shortcuts);
        } else if pressed(Modifiers::CTRL, Key::Tab) || pressed(shifted, Key::CloseBracket) {
            self.select_window_tab(0);
        } else if pressed(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)
            || pressed(shifted, Key::OpenBracket)
        {
            self.select_window_tab(self.background.len().saturating_sub(1));
        } else if pressed(Modifiers::COMMAND, Key::W) {
            self.close_window_tab();
        } else if pressed(shifted, Key::T) {
            self.reopen_window_tab();
        } else if pressed(Modifiers::COMMAND, Key::T) {
            self.new_window_tab();
        } else if pressed(Modifiers::COMMAND, Key::OpenBracket)
            || (!typing && pressed(Modifiers::COMMAND, Key::ArrowLeft))
        {
            self.navigate_history(false);
        } else if pressed(Modifiers::COMMAND, Key::CloseBracket)
            || (!typing && pressed(Modifiers::COMMAND, Key::ArrowRight))
        {
            self.navigate_history(true);
        } else if !typing
            && (pressed(Modifiers::ALT, Key::ArrowUp) || pressed(Modifiers::ALT, Key::K))
        {
            self.adjacent_session(false);
        } else if !typing
            && (pressed(Modifiers::ALT, Key::ArrowDown) || pressed(Modifiers::ALT, Key::J))
        {
            self.adjacent_session(true);
        } else if key(Key::K) {
            self.open_command_palette();
        } else if key(Key::N) {
            self.open_new();
            self.goto_view(View::Sessions);
        } else if key(Key::B) {
            self.toggle_sidebar();
        } else if key(Key::E) {
            self.toggle_editor();
        } else if key(Key::J) || key(Key::Backtick) {
            self.toggle_terminal();
        } else if key(Key::Comma) {
            self.open_settings(SettingsTab::Desktop);
        }
    }

    pub fn desktop_dialogs(&mut self, ctx: &Context) {
        if self.chat.permissions.is_empty() && self.editor.show_picker(ctx) {
            return;
        }
        if self.desktop.editor_settings {
            let dialog = Modal::new(Id::unique("editor_settings")).show(ctx, |ui| {
                motion::modal(ui, Id::unique("editor_settings_anim"));
                ui.set_width((ctx.content_rect().width() - 70.).min(420.));
                ui.heading("Editor settings");
                let prefs = &mut self.prefs.desktop;
                let size = ui
                    .add(Slider::new(&mut prefs.editor_size, 10.0..=24.0).text("Editor font size"));
                let wrap = ui.checkbox(&mut prefs.word_wrap, "Wrap long lines in the editor");
                if size.changed() || wrap.changed() {
                    self.save_prefs();
                }
                if ui.button("Done").clicked() {
                    ui.close();
                }
            });
            if dialog.should_close() {
                self.desktop.editor_settings = false;
            }
        } else if self.desktop.workspaces.open {
            self.workspace_dialog(ctx);
        } else if self.desktop.analysis.is_some() {
            self.analysis_dialog(ctx);
        } else if self.desktop.palette {
            self.command_palette(ctx);
        } else if self.desktop.sidebar_overlay {
            if !self.needs_sidebar_overlay() {
                self.desktop.sidebar_overlay = false;
                return;
            }
            let id = Id::unique("sidebar_overlay");
            let dialog = Modal::new(id)
                .area(Modal::default_area(id).anchor(Align2::LEFT_TOP, vec2(rail::RAIL_W, 40.)))
                .frame(Frame::NONE.fill(theme::bg()))
                .show(ctx, |ui| {
                    let t = motion::appear(ui.ctx(), id.with("slide"), motion::OPEN);
                    ui.ctx().set_transform_layer(
                        ui.layer_id(),
                        crate::ui::emath::TSTransform::from_translation(vec2(
                            -(1. - t) * 28.,
                            0.,
                        )),
                    );
                    ui.multiply_opacity(t);
                    let size = vec2(SIDEBAR_W, ctx.content_rect().height() - 46.);
                    let (panel, _) = ui.allocate_exact_size(size, Sense::hover());
                    self.side_panel_ui(ui, panel);
                });
            if dialog.should_close() || self.desktop.inbox {
                self.desktop.sidebar_overlay = false;
            }
        }
    }

    fn command_palette(&mut self, ctx: &Context) {
        use rail::SidePanel;
        let entries = self.entries();
        let mut choices = vec![
            ("Start session with a prompt...", Action::New),
            ("Search sessions...", Action::View(View::Board)),
            ("Board view", Action::SessionLayout { list: false }),
            ("List view", Action::SessionLayout { list: true }),
            ("Agents", Action::View(View::Sessions)),
            ("Open folder", Action::Folder),
            (
                if cfg!(windows) {
                    "Git worktree, WSL or SSH session"
                } else {
                    "Git worktree or SSH session"
                },
                Action::Workspaces,
            ),
            ("Toggle sidebar", Action::Sidebar),
            ("Toggle terminal", Action::Terminal),
            ("IDE view (Devin)", Action::View(View::Editor)),
            ("Split editor", Action::View(View::Split)),
            ("Bots", Action::View(View::Bots)),
            ("Security", Action::View(View::Security)),
            ("Review pull requests", Action::View(View::Review)),
            ("Wiki", Action::View(View::Wiki)),
            ("Apps", Action::View(View::Apps)),
            (
                "Create or manage local bots",
                Action::Settings(SettingsTab::Bots),
            ),
            (
                "Quick Review · local changes",
                Action::Analysis(analysis::Profile::Review),
            ),
            (
                "Codemaps · trace local code",
                Action::Analysis(analysis::Profile::Codemap),
            ),
            ("Review pull requests", Action::Panel(SidePanel::Review)),
            ("Inbox", Action::Inbox),
            ("App Settings", Action::Settings(SettingsTab::Desktop)),
            (
                "Notifications",
                Action::Settings(SettingsTab::Notifications),
            ),
            (
                "Keyboard Shortcuts",
                Action::Settings(SettingsTab::Shortcuts),
            ),
            ("My Analytics", Action::Settings(SettingsTab::Analytics)),
            ("Connections", Action::Settings(SettingsTab::Connections)),
            ("Cloud settings", Action::Settings(SettingsTab::Directory)),
            ("Organization", Action::Settings(SettingsTab::Organization)),
            (
                "Preferences and account",
                Action::Settings(SettingsTab::Account),
            ),
            ("Harness", Action::Settings(SettingsTab::Harness)),
            ("Models", Action::Tools(ToolsTab::Models)),
            ("MCP servers", Action::Tools(ToolsTab::Mcp)),
            ("Rules", Action::Tools(ToolsTab::Rules)),
            ("Skills", Action::Tools(ToolsTab::Skills)),
            ("Customize plugins", Action::Tools(ToolsTab::Plugins)),
            ("Usage and billing", Action::Tools(ToolsTab::Account)),
            ("Automations", Action::Settings(SettingsTab::Automations)),
            ("Browser and design picker", Action::Hosted("")),
            ("Wiki", Action::Hosted("/wiki")),
            ("Cloud bots and outcomes", Action::Hosted("/bots")),
            ("Theme: Desktop Light", Action::Theme(theme::ThemeId::DesktopLight)),
            ("Theme: Desktop Dark", Action::Theme(theme::ThemeId::DesktopDark)),
            ("Theme: Flexoki Light (GPUI Kit)", Action::Theme(theme::ThemeId::FlexokiLight)),
            ("Theme: Tokyo Night (GPUI Kit)", Action::Theme(theme::ThemeId::TokyoNight)),
            ("Theme: Tide (Cognition)", Action::Theme(theme::ThemeId::Tide)),
            ("Theme: Ember", Action::Theme(theme::ThemeId::Ember)),
            ("Theme: Moss", Action::Theme(theme::ThemeId::Moss)),
            ("Theme: Clay", Action::Theme(theme::ThemeId::Clay)),
            ("Theme: Dusk", Action::Theme(theme::ThemeId::Dusk)),
            ("Theme: Fern", Action::Theme(theme::ThemeId::Fern)),
            ("Theme: Cherry", Action::Theme(theme::ThemeId::Cherry)),
            ("Theme: Saffron", Action::Theme(theme::ThemeId::Saffron)),
            ("Theme: Abyss", Action::Theme(theme::ThemeId::Abyss)),
            ("Theme: Bloom", Action::Theme(theme::ThemeId::Bloom)),
            ("Theme: Devin Dark", Action::Theme(theme::ThemeId::DevinDark)),
        ];
        for &(_, name, path) in tools_view::HOSTED {
            choices.push((name, Action::Hosted(path)));
        }
        if self.chatting {
            choices.push(("Export transcript", Action::Export));
            if self.chat.id.is_some() {
                choices.push(("Start child session", Action::Child));
            }
        }
        for (i, tab) in self.background.iter().enumerate() {
            choices.push((tab.title(), Action::Tab(i)));
        }
        for (i, e) in entries.iter().enumerate() {
            choices.push((&e.title, Action::Session(i)));
        }
        for (i, bot) in self.cloud.snap.bots.iter().enumerate() {
            if !bot.archived && !bot.hidden {
                choices.push((&bot.name, Action::CloudBot(i)));
            }
        }
        for (i, bot) in self.prefs.bots.iter().enumerate() {
            if !bot.archived {
                choices.push((&bot.name, Action::LocalBot(i)));
            }
        }
        choices.sort_by_key(|(_, action)| match action.group() {
            "" => 0,
            "Bots" => 1,
            "Recent" => 2,
            "Apps" => 3,
            _ => 4,
        });
        let mut picked = None;
        let d = &mut self.desktop;
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.).min(670.);
        let top = (screen.height() * 0.15).min((screen.height() - 310.).max(8.));
        let id = Id::unique("command_palette");
        let dialog = Modal::new(id)
            .area(Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0., top)))
            .frame(
                Frame::popup(&ctx.global_style())
                    .stroke(Stroke::new(1., theme::border()))
                    .fill(theme::desktop_card())
                    .corner_radius(12)
                    .inner_margin(0),
            )
            .backdrop_color(Color32::from_black_alpha(100))
            .show(ctx, |ui| {
                motion::popup_enter(ui, id.with("open_anim"), 0.97, 10.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.;
                let (down, up, enter, tab, back) = ui.input_mut(|i| {
                    (
                        i.consume_key(Modifiers::NONE, Key::ArrowDown),
                        i.consume_key(Modifiers::NONE, Key::ArrowUp),
                        i.consume_key(Modifiers::NONE, Key::Enter),
                        !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Tab),
                        i.consume_key(Modifiers::SHIFT, Key::Tab),
                    )
                });
                let (header, _) = ui.allocate_exact_size(vec2(width, 58.), Sense::hover());
                snapicon::paint(
                    ui.painter(),
                    header.left_center() + vec2(27., 0.),
                    snapicon::Icon::Search,
                    18.,
                    theme::fg2(),
                    0.,
                );
                let field = ui.place(
                    header.shrink2(vec2(45., 10.)),
                    TextEdit::singleline(&mut d.query)
                        .frame(Frame::NONE)
                        .font(FontId::proportional(17.))
                        .align(Align2::LEFT_CENTER)
                        .min_size(vec2(0., 38.))
                        .hint_text(RichText::new("Type a command or search...").size(17.)),
                );
                field.request_focus();
                ui.painter().hline(
                    header.x_range(),
                    header.bottom(),
                    Stroke::new(1., theme::border_subtle()),
                );
                let previous = d.category;
                if tab || back {
                    d.category = d.category.cycle(back);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.);
                    ui.spacing_mut().item_spacing.x = 2.;
                    ui.set_min_height(44.);
                    for (category, name) in Category::TABS {
                        let size = vec2(text_width(ui, name, FontId::proportional(13.)) + 24., 28.);
                        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                        if resp.clicked() {
                            d.category = category;
                        }
                        let active = category == d.category;
                        selection_fill(ui, r, &resp, active);
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            name,
                            FontId::proportional(13.),
                            if active { theme::fg() } else { theme::fg2() },
                        );
                    }
                });
                let reset = previous != d.category || field.changed();
                if reset {
                    d.cursor = 0;
                }
                let query = d.query.trim().to_lowercase();
                choices.retain(|(name, action)| {
                    (d.category == Category::All || action.category() == d.category)
                        && (name.to_lowercase().contains(&query)
                            || (matches!(action, Action::New) && "new session".contains(&query)))
                });
                let last = choices.len().saturating_sub(1);
                d.cursor = d.cursor.min(last);
                if down {
                    d.cursor = (d.cursor + 1).min(last);
                }
                if up {
                    d.cursor = d.cursor.saturating_sub(1);
                }
                if enter {
                    picked = choices.get(d.cursor).map(|c| c.1);
                }
                ui.add_space(5.);
                let available =
                    (screen.height() - top - ui.min_rect().height() - 52.).clamp(36., 357.);
                let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                let mut scroll = ScrollArea::vertical()
                    .max_height(available)
                    .auto_shrink([false, false]);
                if reset {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    if choices.is_empty() {
                        ui.centered_and_justified(|ui| {
                            ui.label("No results");
                        });
                    }
                    let mut group = "";
                    for (index, &(label, action)) in choices.iter().enumerate() {
                        if group != action.group() {
                            group = action.group();
                            let (heading, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 36.),
                                Sense::hover(),
                            );
                            ui.painter().text(
                                heading.left_center() + vec2(16., 5.),
                                Align2::LEFT_CENTER,
                                group,
                                FontId::proportional(12.),
                                theme::fg2(),
                            );
                        }
                        let (row, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
                        if response.clicked() {
                            picked = Some(action);
                        }
                        if moved && response.hovered() {
                            d.cursor = index;
                        }
                        if d.cursor == index {
                            ui.painter()
                                .rect_filled(row.shrink2(vec2(8., 0.)), 6, theme::tint(13));
                            if down || up {
                                response.scroll_to_me(None);
                            }
                        }
                        if !ui.is_rect_visible(row) {
                            continue;
                        }
                        let (icon, tag, swatch) = action_meta(action);
                        let center = row.left_center() + vec2(27., 0.);
                        if let Action::CloudBot(index) = action {
                            let bot = &self.cloud.snap.bots[index];
                            if !bot.avatar_url.is_empty() {
                                self.bots_page.request_avatar(ctx, &bot.avatar_url);
                            }
                            bots_page::paint_avatar(
                                ui,
                                self.bots_page.avatars.get(&bot.avatar_url),
                                center,
                                8.,
                                label,
                                theme::primary(),
                            );
                        } else if let Action::Session(i) = action {
                            let color = match entries[i].status {
                                board::Status::Running => theme::primary(),
                                board::Status::Review => theme::green(),
                                _ => theme::sub(),
                            };
                            ui.painter().circle_filled(center, 4., color);
                        } else if matches!(action, Action::New) {
                            art::devin_logo_sized(ui.painter(), center, 16., theme::fg());
                        } else if let Some(color) = swatch {
                            ui.painter().circle_filled(center, 6., color);
                        } else {
                            snapicon::paint_resp(ui, center, icon, 15., theme::fg2(), &response);
                        }
                        let tag = match action {
                            Action::Session(i) => {
                                let entry = &entries[i];
                                if entry.status == board::Status::Running && width >= 420. {
                                    format!("Working · {}", entry.when)
                                } else {
                                    entry.when.clone()
                                }
                            }
                            _ => {
                                let mut text = tag.replace("Ctrl+", platform::SHORTCUT);
                                if let Some(key) = tag.strip_prefix("Ctrl+") {
                                    let key = if key == "," { Key::Comma.name() } else { key };
                                    if self.prefs.desktop.shifted_shortcuts.contains(key) {
                                        text = text.replace('+', "+Shift+");
                                    }
                                }
                                text
                            }
                        };
                        let mut end = row.right() - 20.;
                        if !tag.is_empty() {
                            if matches!(action, Action::Session(_)) {
                                let font = FontId::proportional(12.);
                                let limit = (width * 0.4).min(180.);
                                end -= text_width(ui, &tag, font.clone()).min(limit);
                                centered_label(
                                    ui,
                                    pos2(end, center.y),
                                    &tag,
                                    font,
                                    theme::sub(),
                                    limit,
                                );
                            } else {
                                let tag_width =
                                    text_width(ui, &tag, FontId::proportional(11.)) + 14.;
                                end -= tag_width;
                                paint_keycap_pill(
                                    ui,
                                    rect(pos2(end, center.y - 9.), tag_width, 18.),
                                    &tag,
                                );
                            }
                        }
                        let start = center + vec2(19., 0.);
                        let available = (end - center.x - 26.).max(0.);
                        let font = FontId::proportional(14.);
                        if matches!(action, Action::New) {
                            let title = centered_label(
                                ui,
                                start,
                                "Start session",
                                font.clone(),
                                theme::fg(),
                                available,
                            );
                            let suffix = title.right_center() + vec2(4., 0.);
                            centered_label(
                                ui,
                                suffix,
                                "with a prompt...",
                                font,
                                theme::fg2(),
                                (end - suffix.x).max(0.),
                            );
                        } else {
                            centered_label(ui, start, label, font, theme::fg(), available);
                        }
                    }
                });
                let (footer, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
                let y = footer.center().y;
                let hint = |right: f32, keys: &[&str], label: &str| {
                    model_picker::paint_keycaps(ui, right, y, keys, theme::fg2());
                    ui.painter().text(
                        pos2(right + 8., y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(12.),
                        theme::fg2(),
                    );
                };
                if width >= 412. {
                    hint(footer.left() + 56., &["↑", "↓"], "Navigate");
                    hint(footer.left() + 162., &["tab"], "Category");
                    hint(footer.left() + 272., &["esc"], "Close");
                } else {
                    model_picker::paint_keycaps(
                        ui,
                        footer.left() + 122.,
                        y,
                        &["↑", "↓", "tab", "esc"],
                        theme::fg2(),
                    );
                }
                hint(footer.right() - 60., &["↵"], "Select");
            });
        if dialog.should_close() || picked.is_some() {
            d.palette = false;
        }
        match picked {
            Some(Action::New) => {
                self.open_new();
                self.goto_view(View::Sessions);
            }
            Some(Action::CloudBot(i)) => {
                self.open_cloud_bot_page(&self.cloud.snap.bots[i].id.clone())
            }
            Some(Action::LocalBot(i)) => {
                self.goto_view(View::Bots);
                self.select_local_bot(self.prefs.bots[i].clone());
            }
            Some(Action::View(View::Board)) => {
                self.goto_view(View::Board);
                self.focus_search = true;
            }
            Some(Action::Folder) => self.pick_folder(),
            Some(Action::Workspaces) => self.desktop.workspaces.open = true,
            Some(Action::View(View::Bots)) => self.open_bots_page(),
            Some(Action::View(View::Editor)) => self.open_editor_mode(ide::IdeEngine::RsCode),
            Some(Action::View(v)) => self.goto_view(v),
            Some(Action::Settings(t)) => self.open_settings(t),
            Some(Action::Tools(t)) => self.open_tools(t),
            Some(Action::Sidebar) => self.toggle_sidebar(),
            Some(Action::Terminal) => self.toggle_terminal(),
            Some(Action::Panel(p)) => self.show_panel(p),
            Some(Action::Inbox) => self.desktop.inbox = true,
            Some(Action::Session(i)) => self.open_entry(entries[i].clone()),
            Some(Action::SessionLayout { list }) => self.open_session_layout(list),
            Some(Action::Tab(i)) => self.select_window_tab(i),
            Some(Action::Child) => self.start_child(),
            Some(Action::Export) => self.export_chat(),
            Some(Action::Analysis(profile)) => {
                if self.auth.is_ready() {
                    self.desktop.analysis = Some(analysis::Request {
                        profile,
                        subject: String::new(),
                    });
                } else {
                    self.notice = "Sign in to Devin to use local analysis.".into();
                }
            }
            Some(Action::Hosted("")) => self.browse(""),
            Some(Action::Hosted(path)) => self.browse(&format!("{DEVIN_WEB}{path}")),
            Some(Action::Theme(id)) => self.set_theme(id),
            None => {}
        }
    }
}
