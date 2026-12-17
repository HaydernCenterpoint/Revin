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
    pub zoom: f32,
    pub hide_thoughts: bool,
    pub show_finished: bool,
    pub show_permissions: bool,
    pub show_errors: bool,
    pub instructions: String,
    pub servers: Vec<Server>,
    pub editor_size: f32,
    pub word_wrap: bool,
    pub queue: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            zoom: 1.,
            hide_thoughts: false,
            show_finished: true,
            show_permissions: true,
            show_errors: true,
            instructions: String::new(),
            servers: vec![],
            editor_size: 14.,
            word_wrap: false,
            queue: true,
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
    pub query: String,
    cursor: usize,
    filter: String,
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
    Hosted(&'static str),
}

impl App {
    pub fn desktop_settings(&mut self, ui: &mut Ui) {
        let p = &mut self.prefs.desktop;
        let mut changed = false;
        section(ui, "Appearance", |ui| {
            if ui
                .add(
                    Slider::new(&mut p.zoom, 0.8..=1.5)
                        .step_by(0.05)
                        .text("Interface scale"),
                )
                .changed()
            {
                ui.ctx().set_zoom_factor(p.zoom);
                changed = true;
            }
            changed |= ui
                .add(Slider::new(&mut p.editor_size, 10.0..=24.0).text("Editor font size"))
                .changed();
            changed |= ui
                .checkbox(&mut p.word_wrap, "Wrap long lines in the editor")
                .changed();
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
        section(ui, "Keyboard shortcuts", |ui| {
            Grid::new("shortcuts").spacing([24., 8.]).show(ui, |ui| {
                for (key, label) in [
                    ("Ctrl+J or Ctrl+`", "Toggle terminal"),
                    ("Ctrl+K", "Command palette"),
                    ("Ctrl+N", "New session"),
                    ("Ctrl+B", "Toggle sidebar"),
                    ("Ctrl+E", "Switch Agents / IDE view"),
                    ("Ctrl+,", "Desktop settings"),
                    ("Ctrl+Enter", "Send or queue a message"),
                    ("Ctrl+S", "Save file"),
                    ("Ctrl+F", "Find in editor"),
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

    pub fn desktop_shortcuts(&mut self, ctx: &Context) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) || !self.chat.permissions.is_empty() {
            return;
        }
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if key(Key::K) {
            self.desktop.palette = true;
            self.desktop.query.clear();
            self.desktop.cursor = 0;
        } else if key(Key::N) {
            self.open_new();
            self.goto_view(View::Sessions);
        } else if key(Key::B) {
            self.sidebar = !self.sidebar;
        } else if key(Key::E) {
            let next = if self.view == View::Editor {
                View::Sessions
            } else {
                View::Editor
            };
            self.goto_view(next);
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
        } else if self.desktop.palette {
            self.command_palette(ctx);
        }
    }

    fn command_palette(&mut self, ctx: &Context) {
        use rail::SidePanel;
        let entries = self.entries();
        let mut choices = vec![
            ("New session", Action::New),
            ("Sessions", Action::View(View::Sessions)),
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
            ("IDE view (RSCode + Devin AI)", Action::View(View::Editor)),
            ("Split editor", Action::View(View::Split)),
            ("Bots", Action::Panel(SidePanel::Bots)),
            (
                "Create or manage local bots",
                Action::Settings(SettingsTab::Bots),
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
        let dialog = Modal::new(Id::unique("command_palette")).show(ctx, |ui| {
            ui.set_width(480.);
            let (down, up, enter) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                )
            });
            let field = ui.add(
                TextEdit::singleline(&mut d.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Search commands and sessions"),
            );
            field.request_focus();
            if field.changed() {
                d.cursor = 0;
            }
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
            if choices.is_empty() {
                ui.label("No matches");
            }
            ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                for (i, (label, action)) in choices.iter().enumerate() {
                    let row = ui.selectable_label(i == d.cursor, *label);
                    if row.clicked() {
                        picked = Some(*action);
                    }
                    if i == d.cursor && (down || up || field.changed()) {
                        row.scroll_to_me(None);
                    }
                }
            });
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
            Some(Action::View(v)) => self.goto_view(v),
            Some(Action::Settings(t)) => self.open_settings(t),
            Some(Action::Tools(t)) => self.open_tools(t),
            Some(Action::Sidebar) => self.sidebar = !self.sidebar,
            Some(Action::Terminal) => self.terminal.open = !self.terminal.open,
            Some(Action::Panel(p)) => self.show_panel(p),
            Some(Action::Inbox) => self.desktop.inbox = true,
            Some(Action::Session(i)) => self.open_entry(entries[i].clone()),
            Some(Action::Tab(i)) => self.activate_tab(i),
            Some(Action::Child) => self.start_child(),
            Some(Action::Export) => self.export_chat(),
            Some(Action::Hosted("")) => self.browse(""),
            Some(Action::Hosted(path)) => self.browse(&format!("{DEVIN_WEB}{path}")),
            None => {}
        }
    }
}
