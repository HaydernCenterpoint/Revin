//! App Settings shared with the Devin app: alerts, chat behavior, and what Devin Local may do.
use super::*;
use desktop::settings_row;
use serde_json::Value;

/// Devin Local reads its permissions from this file. The Devin app and CLI use the same one.
#[derive(Default)]
pub struct DevinConfig {
    loaded: bool,
    root: Value,
    error: String,
    drafts: [String; 3],
}

const LISTS: [(&str, &str, &str); 3] = [
    ("allow", "Allow", "Tools and commands that run without asking"),
    ("ask", "Ask", "Tools and commands that need your confirmation"),
    ("deny", "Deny", "Tools and commands that never run"),
];
const HINT: &str = "Exec(git push), Read(/path/**), Write(/path/**), Fetch(domain:example.com) or a tool name";

fn path() -> PathBuf {
    // The CLI uses ~/.config on macOS too.
    let base = if cfg!(target_os = "macos") {
        platform::home().join(".config")
    } else {
        platform::config_dir()
    };
    base.join("devin").join("config.json")
}

/// Whether Devin understands this permission pattern.
fn valid_pattern(text: &str) -> bool {
    if let Some((kind, rest)) = text.split_once('(') {
        let known = ["Exec", "ExecExact", "Read", "Write", "Fetch"].contains(&kind);
        return known && rest.strip_suffix(')').is_some_and(|inner| !inner.trim().is_empty());
    }
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-*".contains(c))
}

fn matches_everything(text: &str) -> bool {
    matches!(text, "*" | "Exec(*)" | "Exec(**)" | "Write(**)" | "Write(/**)")
}

impl DevinConfig {
    fn load(&mut self) {
        self.loaded = true;
        self.error.clear();
        self.root = serde_json::json!({});
        match fs::read_to_string(path()) {
            Ok(text) if text.trim().is_empty() => {}
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(root) if root.is_object() => self.root = root,
                _ => {
                    self.error =
                        "config.json has comments or an error, so it can only be edited as text.".into();
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => self.error = format!("Could not read config.json: {e}"),
        }
    }

    fn list(&self, key: &str) -> Vec<String> {
        self.root["permissions"][key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    }

    /// Apply one change to the current file, so edits made elsewhere are kept.
    fn change(&mut self, edit: impl FnOnce(&mut Value)) {
        self.load();
        if !self.error.is_empty() {
            return;
        }
        edit(&mut self.root);
        if let Err(e) = write(&path(), &self.root) {
            self.error = format!("Could not save config.json: {e}");
        }
    }
}

fn write(file: &std::path::Path, root: &Value) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or_else(|| std::path::Path::new("."));
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut temp, &serde_json::to_vec_pretty(root)?)?;
    temp.as_file().sync_all()?;
    temp.persist(file).map(|_| ()).map_err(|e| e.error)
}

pub(super) fn switch(ui: &mut Ui, title: &str, about: &str, on: &mut bool) -> bool {
    let slot = settings_row(ui, title, about, 38.);
    let bounds = Rect::from_center_size(slot.center(), vec2(38., 21.));
    let mut toggle = child(ui, bounds, title);
    let clicked = model_picker::toggle_switch(&mut toggle, title, *on).clicked();
    *on ^= clicked;
    clicked
}

fn choice(ui: &mut Ui, title: &str, about: &str, labels: [&str; 2], first: &mut bool) -> bool {
    let slot = settings_row(ui, title, about, 170.);
    let mut picker = child(ui, slot, title);
    let before = *first;
    ComboBox::from_id_salt(title)
        .width(slot.width())
        .selected_text(labels[usize::from(!before)])
        .show_ui(&mut picker, |ui| {
            ui.selectable_value(first, true, labels[0]);
            ui.selectable_value(first, false, labels[1]);
        });
    *first != before
}

impl App {
    pub(super) fn alert_settings(&mut self, ui: &mut Ui) {
        self.focus_settings(ui);
        let p = &mut self.prefs.desktop;
        let mut changed = switch(
            ui,
            "Agent notifications",
            "Notify when a session finishes or needs you while the app is in the background",
            &mut p.system_alerts,
        );
        changed |= switch(
            ui,
            "Play sound with notifications",
            "Plays a sound when a session needs your attention",
            &mut p.alert_sound,
        );
        if changed {
            if p.system_alerts && !self.desktop.focus.quiet {
                platform::notify("Revin", "Notifications are on.", p.alert_sound);
            }
            self.save_prefs();
        }
    }

    pub(super) fn chat_settings(&mut self, ui: &mut Ui) {
        let p = &mut self.prefs.desktop;
        let send = format!("{}Enter", platform::SHORTCUT);
        let mut changed = choice(
            ui,
            "Send messages with",
            "The other key starts a new line",
            ["Enter", &send],
            &mut p.enter_sends,
        );
        changed |= choice(
            ui,
            guest::word("Messages while Devin works", "Messages while the agent works"),
            "Choose what happens to follow-up prompts",
            ["Queue message", "Send immediately"],
            &mut p.queue,
        );
        changed |= choice(
            ui,
            "Pull request links",
            "Where links to GitHub pull requests open",
            ["Review", "Web browser"],
            &mut p.pr_in_review,
        );
        if speech::SUPPORTED {
            changed |= choice(
                ui,
                "Voice typing",
                "On-device Whisper works without Devin. Precise is slower. Only the text you send goes to your agent.",
                ["Fast", "Precise"],
                &mut p.speech_fast,
            );
        }
        if cfg!(windows) {
            changed |= switch(
                ui,
                "Computer Use for other agents",
                guest::word(
                    "New sessions with aicore and installed agents can see and operate your apps. You approve each app. Devin has its own",
                    "New sessions with aicore and installed agents can see and operate your apps. You approve each app",
                ),
                &mut p.computer_use,
            );
            if p.computer_use {
                changed |= switch(
                    ui,
                    "Let them use the mouse and keyboard",
                    "For what cannot be done in the background. You approve each app, a banner shows it, and Esc stops it",
                    &mut p.computer_input,
                );
            }
        }
        if cfg!(not(target_os = "linux")) {
            changed |= switch(
                ui,
                "Open links in Browser tab",
                "Open links in the chat inside the app",
                &mut p.links_in_app,
            );
        }
        if cfg!(windows) {
            changed |= switch(
                ui,
                "Let idle sessions sleep",
                "A session that is done gives its memory back after 10 minutes in the background. Opening it takes a few seconds",
                &mut p.sleep_sessions,
            );
        }
        let mut greets = !p.no_greeting;
        if switch(ui, "Greet me in new chats", "A hello and a quick look at the project. It is made on this computer and uses no tokens", &mut greets) {
            p.no_greeting = !greets;
            changed = true;
        }
        changed |= switch(
            ui,
            "Hide reasoning in chat",
            "Leave out the thought process of the agent",
            &mut p.hide_thoughts,
        );
        // Devin does the translation.
        if !guest::on() {
            let slot = desktop::settings_row(ui, "Translate messages to", "Used by the translate button beside a message", 180.);
            let known = !p.translate_to.is_empty();
            let label = if known { p.translate_to.as_str() } else { "Ask first" };
            let button = settings_ui::select(ui, slot, "language", known.then_some(label), label);
            let mut language = None;
            Popup::menu(&button).width(200.).show(|ui| {
                ScrollArea::vertical().max_height(330.).show(ui, |ui| {
                    for name in translate::LANGUAGES {
                        if settings_ui::menu_row(ui, Some(name), name, p.translate_to == name) {
                            language = Some(name.to_owned());
                        }
                    }
                });
            });
            if let Some(language) = language {
                p.translate_to = language;
                changed = true;
            }
        }
        if changed {
            chat_markdown::set_links_in_app(p.links_in_app);
            self.save_prefs();
        }
    }

    pub(super) fn devin_local_settings(&mut self, ui: &mut Ui) {
        let config = &mut self.desktop.devin_config;
        if !config.loaded {
            config.load();
        }
        let editable = config.error.is_empty();
        ui.label(
            RichText::new("These settings apply to new Devin Local sessions, in every app that runs Devin on this computer.")
                .size(12.5)
                .color(theme::sub()),
        );
        ui.add_space(6.);
        if !editable {
            ui.label(RichText::new(&config.error).size(12.5).color(theme::amber()));
        }
        ui.add_enabled_ui(editable, |ui| {
            for (i, (key, title, about)) in LISTS.into_iter().enumerate() {
                pattern_list(ui, config, i, key, title, about);
            }
            let mut subagents = config.root["subagents_enabled"].as_bool().unwrap_or(true);
            if switch(
                ui,
                "Subagents",
                "Allow the agent to delegate work to subagents",
                &mut subagents,
            ) {
                config.change(|root| root["subagents_enabled"] = subagents.into());
            }
            let mut ignored = config.root["respect_gitignore"].as_bool() != Some(true);
            if switch(
                ui,
                "Access ignored files",
                "Let Devin read and edit files listed in .gitignore",
                &mut ignored,
            ) {
                config.change(|root| root["respect_gitignore"] = (!ignored).into());
            }
        });
        let slot = settings_row(ui, "Configuration file", &path().display().to_string(), 170.);
        let half = (slot.width() - 8.) * 0.5;
        let open = ui.place(rect(slot.min, half, slot.height()), Button::new("Open"));
        let reload = ui.place(
            rect(slot.min + vec2(half + 8., 0.), half, slot.height()),
            Button::new("Reload"),
        );
        if reload.clicked() {
            config.load();
        }
        if open.clicked() {
            let file = path();
            let made = if file.exists() {
                Ok(())
            } else {
                write(&file, &serde_json::json!({}))
            };
            match made {
                Ok(()) => {
                    self.open_file_in_editor(file);
                }
                Err(e) => self.notice = format!("Could not create config.json: {e}"),
            }
        }
    }

    /// Pull requests open in Review unless the user prefers the browser.
    pub(super) fn open_pull_request(&mut self, url: &str) {
        if self.prefs.desktop.pr_in_review && pull_request::parse_url(url).is_some() {
            self.desktop.pages.review_hide_pane = false;
            self.desktop.pages.review_selected = Some(url.to_owned());
            self.goto_view(View::Review);
        } else {
            cloud::open_url(url);
        }
    }
}

fn pattern_list(
    ui: &mut Ui,
    config: &mut DevinConfig,
    index: usize,
    key: &'static str,
    title: &str,
    about: &str,
) {
    settings_row(ui, title, about, 0.);
    let items = config.list(key);
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        for (i, item) in items.iter().enumerate() {
            let (tip, ink) = if !valid_pattern(item) {
                ("Not a valid pattern, so it has no effect. Click to remove.", theme::amber())
            } else if key == "allow" && matches_everything(item) {
                ("This matches everything. Click to remove.", theme::amber())
            } else {
                ("Click to remove", theme::fg())
            };
            let label = RichText::new(format!("{item}  ×")).monospace().size(12.).color(ink);
            if ui.add(Button::new(label)).on_hover_text(tip).clicked() {
                remove = Some(i);
            }
        }
    });
    let mut add = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 70.).max(80.);
        let field = ui.add(
            TextEdit::singleline(&mut config.drafts[index])
                .id(Id::unique(("devin_permission", key)))
                .hint_text(HINT)
                .desired_width(width),
        );
        add = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        add |= ui.button("Add").clicked();
    });
    ui.add_space(8.);
    let text = config.drafts[index].trim().to_owned();
    if add && !text.is_empty() {
        if !valid_pattern(&text) {
            config.drafts[index] = text;
            ui.label(RichText::new(format!("Use {HINT}.")).size(12.).color(theme::amber()));
            return;
        }
        config.drafts[index].clear();
        config.change(|root| edit_list(root, key, |list| {
            if !list.contains(&text) {
                list.push(text.clone());
            }
        }));
    } else if let Some(item) = remove.and_then(|i| items.get(i)) {
        config.change(|root| edit_list(root, key, |list| list.retain(|v| v != item)));
    }
}

fn edit_list(root: &mut Value, key: &str, edit: impl FnOnce(&mut Vec<String>)) {
    if !root["permissions"].is_object() {
        root["permissions"] = serde_json::json!({});
    }
    let mut list: Vec<String> =
        serde_json::from_value(root["permissions"][key].clone()).unwrap_or_default();
    edit(&mut list);
    root["permissions"][key] = list.into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_patterns_are_checked() {
        for ok in ["Exec(git push)", "Read(/a/**)", "Fetch(domain:x.dev)", "mcp__a__b", "web_search"] {
            assert!(valid_pattern(ok), "{ok}");
        }
        for bad in ["", "Exec()", "Run(a)", "Exec(a", "git push"] {
            assert!(!valid_pattern(bad), "{bad}");
        }
        assert!(matches_everything("Exec(*)") && !matches_everything("Exec(git *)"));
    }

    #[test]
    fn edits_keep_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("devin").join("config.json");
        let mut root = serde_json::json!({"version": 1, "devin": {"org_id": "o"}});
        edit_list(&mut root, "deny", |list| list.push("Exec(rm)".into()));
        write(&file, &root).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["devin"]["org_id"], "o");
        assert_eq!(saved["permissions"]["deny"][0], "Exec(rm)");
        edit_list(&mut root, "deny", |list| list.clear());
        assert_eq!(root["permissions"]["deny"], serde_json::json!([]));
    }
}
