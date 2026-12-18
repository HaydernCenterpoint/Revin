use super::*;
use account::{DEVIN_WEB, SettingsTab, section};
use serde::{Deserialize, Serialize};
use tools_view::ToolsTab;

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

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub board: board::Board,
    pub split_fraction: Option<f32>,
    pub zoom: f32,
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
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            board: Default::default(),
            split_fraction: None,
            zoom: 1.,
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
        }
    }
}

impl Preferences {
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
    pub automations: automations::Automations,
    pub palette: bool,
    pub analysis: Option<analysis::Request>,
    pub query: String,
    cursor: usize,
    filter: String,
    pub settings_search: String,
    pub cloud_platform: agent::CloudPlatform,
    server: Server,
    pub bot: bots::LocalBot,
    pub archived: bool,
    pub inbox: bool,
    pub unread_only: bool,
    pub alerts: Vec<sessions::Alert>,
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
    Tab(usize),
    Child,
    Export,
    Analysis(analysis::Profile),
    Hosted(&'static str),
    Theme(theme::ThemeId),
}

fn action_meta(action: Action) -> (snapicon::Icon, &'static str, Option<Color32>) {
    match action {
        Action::New => (snapicon::Icon::Plus, "Ctrl+N", None),
        Action::View(View::Editor) => (snapicon::Icon::Code, "View", None),
        Action::View(View::Split) => (snapicon::Icon::PanelLeft, "View", None),
        Action::View(View::Bots) => (snapicon::Icon::Bot, "View", None),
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

fn paint_keycap_pill(ui: &Ui, r: Rect, label: &str) {
    ui.painter().rect_filled(r, 5, theme::surface_alt());
    ui.painter().rect_stroke(r, 5, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.), theme::sub());
}

impl App {
    pub fn desktop_settings(&mut self, ui: &mut Ui) {
        let p = &mut self.prefs.desktop;
        let mut changed = false;
        section(ui, "General", |ui| {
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
            ui.collapsing("Editor settings", |ui| {
                changed |= ui
                    .add(Slider::new(&mut p.editor_size, 10.0..=24.0).text("Editor font size"))
                    .changed();
                changed |= ui
                    .checkbox(&mut p.word_wrap, "Wrap long lines in the editor")
                    .changed();
            });
            if ui.button("Reset session filters and layout").clicked() {
                p.board = Default::default();
                p.split_fraction = None;
                self.search.clear();
                changed = true;
            }
            changed |= ui
                .checkbox(&mut p.animated_bg, "Animated theme background")
                .changed();
        });
        section(ui, "Agents", |ui| {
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

    pub(super) fn keyboard_shortcuts(ui: &mut Ui) {
        section(ui, "Keyboard shortcuts", |ui| {
            Grid::new("shortcuts").spacing([24., 8.]).show(ui, |ui| {
                for (key, label) in [
                    ("Ctrl+J or Ctrl+`", "Toggle terminal"),
                    ("Ctrl+K", "Command palette"),
                    ("Ctrl+L", "Quote chat or code selection"),
                    ("Ctrl+I", "Request an edit to selected code"),
                    ("Ctrl+N", "New session"),
                    ("Ctrl+B", "Toggle sidebar"),
                    ("Ctrl+E", "Switch Agents / IDE view"),
                    ("Ctrl+,", "Desktop settings"),
                    ("Ctrl+Enter", "Send or queue a message"),
                    ("Ctrl+S", "Save file"),
                    ("Ctrl+F", "Find in editor or settings"),
                    ("Ctrl+H", "Replace in editor"),
                ] {
                    ui.monospace(key.replace("Ctrl+", platform::SHORTCUT));
                    ui.label(label);
                    ui.end_row();
                }
            });
        });
    }

    pub fn notifications(&mut self, ui: &mut Ui) {
        let p = &mut self.prefs.desktop;
        let mut changed = false;
        section(ui, "Session inbox on this device", |ui| {
            changed |= ui
                .checkbox(&mut p.show_finished, "Finished turns")
                .changed();
            changed |= ui
                .checkbox(&mut p.show_permissions, "Permission requests")
                .changed();
            changed |= ui.checkbox(&mut p.show_errors, "Session errors").changed();
            changed |= ui.checkbox(&mut p.flash_window, "Highlight the app when it’s in the background").changed();
            if ui.button("Open inbox").clicked() {
                self.desktop.inbox = true;
            }
            ui.hyperlink_to(
                "Cloud and mobile notifications",
                format!("{DEVIN_WEB}/settings/notifications"),
            );
        });
        if changed {
            self.save_prefs();
        }
    }

    pub fn connections(&mut self, ui: &mut Ui) {
        section(ui, "Connected tools", |ui| {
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
                    self.open_tools(ToolsTab::RulesSkills);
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
    }

    pub fn desktop_shortcuts(&mut self, ctx: &Context) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) || !self.chat.permissions.is_empty() {
            return;
        }
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if key(Key::K) {
            self.open_command_palette();
        } else if key(Key::N) {
            self.open_new();
            self.goto_view(View::Sessions);
        } else if key(Key::B) {
            self.toggle_sidebar();
        } else if key(Key::E) {
            self.toggle_editor();
        } else if key(Key::J) || key(Key::Backtick) {
            self.terminal.open = !self.terminal.open;
        } else if key(Key::Comma) {
            self.open_settings(SettingsTab::Desktop);
        }
    }

    pub fn desktop_dialogs(&mut self, ctx: &Context) {
        if self.desktop.workspaces.open {
            self.workspace_dialog(ctx);
        } else if self.desktop.inbox {
            self.session_inbox(ctx);
        } else if self.desktop.analysis.is_some() {
            self.analysis_dialog(ctx);
        } else if self.desktop.palette {
            self.command_palette(ctx);
        }
    }

    fn command_palette(&mut self, ctx: &Context) {
        use rail::SidePanel;
        let entries = self.entries();
        let mut choices = vec![
            ("New session", Action::New),
            ("Sessions", Action::View(View::Board)),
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
            (
                "Desktop settings and shortcuts",
                Action::Settings(SettingsTab::Desktop),
            ),
            (
                "Notifications",
                Action::Settings(SettingsTab::Notifications),
            ),
            ("Connections", Action::Settings(SettingsTab::Connections)),
            ("Cloud settings", Action::Settings(SettingsTab::Directory)),
            ("Organization", Action::Settings(SettingsTab::Organization)),
            ("Account", Action::Settings(SettingsTab::Account)),
            ("Harness", Action::Settings(SettingsTab::Harness)),
            ("Models", Action::Tools(ToolsTab::Models)),
            ("MCP servers", Action::Tools(ToolsTab::Mcp)),
            (
                "Rules, skills and plugins",
                Action::Tools(ToolsTab::RulesSkills),
            ),
            ("Usage and billing", Action::Tools(ToolsTab::Account)),
            ("Automations", Action::Settings(SettingsTab::Automations)),
            ("Browser and design picker", Action::Hosted("")),
            ("Wiki", Action::Hosted("/wiki")),
            ("Cloud bots and outcomes", Action::Hosted("/bots")),
            ("Theme: Desktop Light", Action::Theme(theme::ThemeId::DesktopLight)),
            ("Theme: Desktop Dark", Action::Theme(theme::ThemeId::DesktopDark)),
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
        if self.chatting {
            choices.push(("Export transcript", Action::Export));
            if self.chat.id.is_some() {
                choices.push(("Start child session", Action::Child));
            }
        }
        for (i, tab) in self.background.iter().enumerate() {
            choices.push((&tab.chat.title, Action::Tab(i)));
        }
        for (i, e) in entries.iter().enumerate() {
            choices.push((&e.title, Action::Session(i)));
        }
        let mut picked = None;
        let d = &mut self.desktop;
        let scrim = if theme::is_light() {
            Color32::from_rgba_unmultiplied(13, 27, 42, 72)
        } else {
            Color32::from_black_alpha(150)
        };
        let frame = Frame::new()
            .fill(theme::surface())
            .stroke(Stroke::new(1., theme::border()))
            .corner_radius(14)
            .inner_margin(Margin::same(0))
            .shadow(epaint::Shadow {
                offset: [0, 12],
                blur: 32,
                spread: 0,
                color: Color32::from_black_alpha(if theme::is_light() { 48 } else { 140 }),
            });
        let dialog = Modal::new(Id::unique("command_palette"))
            .frame(frame)
            .backdrop_color(scrim)
            .show(ctx, |ui| {
            let w = 540.;
            ui.set_width(w);
            let (down, up, enter) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                )
            });

            // Top integrated search bar with leading icon and Esc keycap.
            let (hdr_r, _) = ui.allocate_exact_size(vec2(w, 48.), Sense::hover());
            snapicon::paint(
                ui.painter(),
                pos2(hdr_r.left() + 22., hdr_r.center().y),
                snapicon::Icon::Search,
                14.5,
                theme::primary(),
                0.,
            );
            let esc_r = rect(pos2(hdr_r.right() - 44., hdr_r.center().y - 10.), 30., 20.);
            paint_keycap_pill(ui, esc_r, "Esc");
            let field = ui.place(
                Rect::from_min_max(
                    pos2(hdr_r.left() + 40., hdr_r.top() + 11.),
                    pos2(esc_r.left() - 10., hdr_r.bottom() - 11.),
                ),
                TextEdit::singleline(&mut d.query)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(15.))
                    .text_color(theme::fg())
                    .hint_text(
                        RichText::new("Search commands, themes, and sessions...")
                            .color(theme::sub()),
                    ),
            );
            field.request_focus();
            if field.changed() {
                d.cursor = 0;
            }
            ui.painter().line_segment(
                [pos2(hdr_r.left(), hdr_r.bottom()), pos2(hdr_r.right(), hdr_r.bottom())],
                Stroke::new(1., theme::border_subtle()),
            );

            let q = d.query.trim().to_lowercase();
            choices.retain(|(name, _)| name.to_lowercase().contains(&q));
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

            let total = choices.len();
            Frame::new()
                .inner_margin(Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.set_width(w - 16.);
                    if choices.is_empty() {
                        let (er, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.), Sense::hover());
                        ui.painter().text(
                            er.center(),
                            Align2::CENTER_CENTER,
                            "No matching commands or sessions",
                            FontId::proportional(13.5),
                            theme::sub(),
                        );
                    } else {
                        ScrollArea::vertical().max_height(340.).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            for (i, (label, action)) in choices.iter().enumerate() {
                                let selected = i == d.cursor;
                                let (row_r, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 34.),
                                    Sense::click(),
                                );
                                let fill = if selected {
                                    theme::primary().gamma_multiply(if theme::is_light() { 0.13 } else { 0.22 })
                                } else {
                                    motion::hover_fill(ui.ctx(), &resp, 11)
                                };
                                ui.painter().rect_filled(row_r, 8, fill);
                                if selected {
                                    ui.painter().rect_filled(
                                        rect(
                                            pos2(row_r.left() + 2., row_r.top() + 7.),
                                            3.,
                                            row_r.height() - 14.,
                                        ),
                                        2,
                                        theme::primary(),
                                    );
                                }
                                let (icon, tag, swatch) = action_meta(*action);
                                let icon_col = if selected { theme::primary() } else { theme::sub() };
                                if let Some(col) = swatch {
                                    ui.painter().circle_filled(
                                        pos2(row_r.left() + 19., row_r.center().y),
                                        5.5,
                                        col,
                                    );
                                    ui.painter().circle_stroke(
                                        pos2(row_r.left() + 19., row_r.center().y),
                                        5.5,
                                        Stroke::new(1., theme::border()),
                                    );
                                } else {
                                    snapicon::paint_resp(
                                        ui,
                                        pos2(row_r.left() + 19., row_r.center().y),
                                        icon,
                                        13.5,
                                        icon_col,
                                        &resp,
                                    );
                                }
                                let tag_txt = tag.replace("Ctrl+", platform::SHORTCUT);
                                let tag_w = text_width(ui, &tag_txt, FontId::proportional(11.)) + 14.;
                                let tag_r = rect(
                                    pos2(row_r.right() - tag_w - 8., row_r.center().y - 9.5),
                                    tag_w,
                                    19.,
                                );
                                paint_keycap_pill(ui, tag_r, &tag_txt);
                                let text_col = if selected { theme::primary() } else { theme::fg() };
                                let font = if selected { semi(13.5) } else { FontId::proportional(13.5) };
                                text_fit_font(
                                    ui,
                                    pos2(row_r.left() + 36., row_r.center().y - 8.5),
                                    label,
                                    font,
                                    text_col,
                                    (tag_r.left() - row_r.left() - 44.).max(80.),
                                );
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                if resp.hovered() && !down && !up {
                                    d.cursor = i;
                                }
                                if resp.clicked() {
                                    picked = Some(*action);
                                }
                                if selected && (down || up || field.changed()) {
                                    resp.scroll_to_me(None);
                                }
                            }
                        });
                    }
                });

            // Subtle bottom keyboard hints bar.
            let (foot_r, _) = ui.allocate_exact_size(vec2(w, 30.), Sense::hover());
            ui.painter().rect_filled(
                foot_r,
                CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 },
                theme::chrome(),
            );
            ui.painter().line_segment(
                [pos2(foot_r.left(), foot_r.top()), pos2(foot_r.right(), foot_r.top())],
                Stroke::new(1., theme::border_subtle()),
            );
            ui.painter().text(
                pos2(foot_r.left() + 14., foot_r.center().y),
                Align2::LEFT_CENTER,
                "Up/Down Navigate   ·   Enter Select   ·   Esc Close",
                FontId::proportional(11.),
                theme::sub(),
            );
            ui.painter().text(
                pos2(foot_r.right() - 14., foot_r.center().y),
                Align2::RIGHT_CENTER,
                format!("{total} results"),
                FontId::proportional(11.),
                theme::sub(),
            );
        });
        if dialog.should_close() || picked.is_some() {
            d.palette = false;
        }
        match picked {
            Some(Action::New) => {
                self.open_new();
                self.goto_view(View::Sessions);
            }
            Some(Action::Folder) => self.pick_folder(),
            Some(Action::Workspaces) => self.desktop.workspaces.open = true,
            Some(Action::View(View::Bots)) => self.open_bots_page(),
            Some(Action::View(View::Editor)) => self.open_editor_mode(ide::IdeEngine::RsCode),
            Some(Action::View(v)) => self.goto_view(v),
            Some(Action::Settings(t)) => self.open_settings(t),
            Some(Action::Tools(t)) => self.open_tools(t),
            Some(Action::Sidebar) => self.toggle_sidebar(),
            Some(Action::Terminal) => self.terminal.open = !self.terminal.open,
            Some(Action::Panel(p)) => self.show_panel(p),
            Some(Action::Inbox) => self.desktop.inbox = true,
            Some(Action::Session(i)) => self.open_entry(entries[i].clone()),
            Some(Action::Tab(i)) => self.activate_tab(i),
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
