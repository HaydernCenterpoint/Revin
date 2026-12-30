//! Settings > Agents: Devin's own agents, then every agent in the public registry.
use super::*;
use agent::market::{self, Installed, Listing, Source};
use model_picker::SendTarget;
use snapicon::Icon;
use std::path::Path;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, Sender},
};

const ROW: f32 = 60.;

enum Event {
    Listed(Result<Vec<Listing>, String>),
    Icon(String, Vec<u8>),
    Installed(String, Result<Installed, String>),
}

pub struct AgentStore {
    pub(crate) chooser: bool,
    pub(crate) login_error: String,
    login: Option<CodexLogin>,
    started_login: Option<std::time::Instant>,
    cancelled: HashSet<String>,
    /// An agent to install and use as soon as the list is there.
    pub(super) wanted: Option<&'static str>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    list: Vec<Listing>,
    icons: HashMap<String, TextureHandle>,
    installing: HashSet<String>,
    errors: HashMap<String, String>,
    loading: bool,
    started: bool,
    error: String,
    /// The agent whose environment variables are being edited, and the row being typed.
    env_open: Option<String>,
    env_name: String,
    env_value: String,
}

impl Default for AgentStore {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            chooser: false,
            login_error: String::new(),
            login: None,
            started_login: None,
            cancelled: HashSet::new(),
            tx,
            rx,
            list: Vec::new(),
            icons: HashMap::new(),
            installing: HashSet::new(),
            errors: HashMap::new(),
            loading: false,
            started: false,
            wanted: None,
            error: String::new(),
            env_open: None,
            env_name: String::new(),
            env_value: String::new(),
        }
    }
}

struct CodexLogin {
    transport: agent::Transport,
    authenticating: bool,
}

impl CodexLogin {
    fn poll(&mut self) -> Result<bool, &'static str> {
        for _ in 0..32 {
            let msg = match self.transport.events.try_recv() {
                Ok(Ok(msg)) => msg,
                Err(mpsc::TryRecvError::Empty) => break,
                _ => return Err("Codex disconnected. Check the installation and retry."),
            };
            if msg.get("method").is_some() { continue; }
            let id = if self.authenticating { 4 } else { 1 };
            if msg["id"] != id { continue; }
            if msg.get("error").is_some() || !msg["result"].is_object() {
                return Err("Codex could not sign in. Try again in your browser.");
            }
            if self.authenticating {
                return Ok(true);
            }
            // Never substitute an API-key login for a ChatGPT subscription.
            if !msg["result"]["authMethods"].as_array().is_some_and(|methods| methods.iter().any(|m| m["id"] == "chatgpt")) {
                return Err("This Codex agent does not offer ChatGPT login. Update Codex ACP.");
            }
            self.authenticating = true;
            self.transport.send(serde_json::json!({"id":4,"method":"authenticate","params":{"methodId":"chatgpt"}}));
        }
        Ok(false)
    }
}

#[test]
fn codex_login_waits_for_chatgpt_and_never_sends_a_prompt() {
    use serde_json::json;
    let (transport, incoming, outgoing) = agent::Transport::simulated();
    let mut login = CodexLogin { transport, authenticating: false };
    incoming.send(Ok(json!({"id":1,"result":{"authMethods":[{"id":"openai-api-key"},{"id":"chatgpt"}]}}))).unwrap();
    assert!(!login.poll().unwrap());
    let request = outgoing.try_recv().unwrap();
    assert_eq!(request["method"], "authenticate");
    assert_eq!(request["params"]["methodId"], "chatgpt");
    incoming.send(Ok(json!({"id":2,"result":{}}))).unwrap();
    assert!(!login.poll().unwrap());
    incoming.send(Ok(json!({"id":4,"result":{}}))).unwrap();
    assert!(login.poll().unwrap());
    assert!(outgoing.try_recv().is_err());
}

#[test]
fn codex_login_rejects_api_only_and_cancelled_sign_in() {
    use serde_json::json;
    for auth in [false, true] {
        let (transport, incoming, outgoing) = agent::Transport::simulated();
        let mut login = CodexLogin { transport, authenticating: auth };
        let reply = if auth { json!({"id":4,"error":{"message":"Cancelled"}}) }
            else { json!({"id":1,"result":{"authMethods":[{"id":"openai-api-key"}]}}) };
        incoming.send(Ok(reply)).unwrap();
        assert!(login.poll().is_err());
        assert!(outgoing.try_recv().is_err());
    }
}

impl AgentStore {
    fn refresh(&mut self, ctx: &Context, dir: PathBuf, force: bool) {
        self.started = true;
        self.loading = true;
        self.error.clear();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = market::load(&dir, force);
            let agents = result.clone().unwrap_or_default();
            let _ = tx.send(Event::Listed(result));
            ctx.request_repaint();
            for (id, mask) in market::icons(&dir, &agents) {
                let _ = tx.send(Event::Icon(id, mask));
            }
            ctx.request_repaint();
        });
    }

    fn install(&mut self, ctx: &Context, dir: PathBuf, agent: Listing) {
        if !self.installing.insert(agent.id.clone()) {
            return;
        }
        self.errors.remove(&agent.id);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = market::install(&dir, &agent);
            let _ = tx.send(Event::Installed(agent.id, result));
            ctx.request_repaint();
        });
    }
}

enum Pick {
    Enable(Listing),
    Disable(String),
    Default(String),
    Star(String),
    Open(String),
    Variables(String),
    Unset(String, String),
    Set(String),
}

impl App {
    pub(crate) fn provider_workspace(&self) -> Option<&str> {
        if self.send_target() != SendTarget::Local { return None; }
        let id = &self.prefs.selected_acp_agent;
        let agent = self.source_agent(id).ok()?;
        Some(match id.as_str() {
            "codex-acp" => "ChatGPT / Codex",
            "grok-build" => "Grok Build",
            _ => &agent.name,
        })
    }

    pub(crate) fn choosing_workspace(&self) -> bool {
        let store = &self.desktop.agent_store;
        self.prefs.choose_workspace || store.chooser || store.wanted.is_some() || !store.login_error.is_empty()
    }

    pub(crate) fn start_with(&mut self, id: &'static str) {
        let dir = self.agents_dir();
        let store = &mut self.desktop.agent_store;
        if store.wanted.is_some() { return; }
        store.wanted = Some(id);
        store.cancelled.remove(id);
        store.login_error.clear();
        store.errors.remove(id);
        store.started_login = Some(std::time::Instant::now());
        if !store.loading && !self.desktop.acp_agents.iter().any(|a| a.id == id && a.available && a.enabled)
            && !store.list.iter().any(|a| a.id == id) {
            store.refresh(&self.ctx, dir, true);
        }
        self.ctx.request_repaint();
    }

    pub(crate) fn cancel_provider_login(&mut self) {
        let store = &mut self.desktop.agent_store;
        if let Some(id) = store.wanted.take() && store.installing.contains(id) {
            store.cancelled.insert(id.into());
        }
        store.login = None;
        store.started_login = None;
        store.login_error.clear();
    }

    fn advance_login(&mut self, id: &'static str) -> Result<bool, &'static str> {
        let dir = self.agents_dir();
        let store = &mut self.desktop.agent_store;
        if store.started_login.is_some_and(|t| t.elapsed().as_secs() > 300) {
            return Err("Sign-in timed out. Please try again.");
        }
        if let Some(login) = &mut store.login { return login.poll(); }
        if let Some(agent) = self.desktop.acp_agents.iter().find(|a| a.id == id && a.enabled && a.available) {
            if id != "codex-acp" { return Ok(true); }
            if self.desktop.focus.quiet && !self.ctx.input(|i| i.focused) { return Ok(false); }
            let transport = agent::Transport::acp(self.ctx.clone(), &self.folder, &agent.cmd, &agent.args, &agent.env)
                .map_err(|_| "Codex could not start. Check its installation.")?;
            store.login = Some(CodexLogin { transport, authenticating: false });
        } else if store.errors.contains_key(id) {
            return Err("Installation failed. Check your connection and try again.");
        } else if let Some(agent) = store.list.iter().find(|a| a.id == id).cloned() {
            store.install(&self.ctx, dir, agent);
        } else if !store.loading {
            return Err("Agent unavailable. Refresh the catalog and try again.");
        }
        Ok(false)
    }

    pub(super) fn load_agent_icons(&mut self) {
        if !self.desktop.agent_store.started {
            let dir = self.agents_dir();
            self.desktop.agent_store.refresh(&self.ctx, dir, false);
        }
    }

    /// The logo of an agent: its maker's in color, or the one from the registry.
    pub(super) fn paint_agent(&self, ui: &Ui, center: Pos2, size: f32, id: &str, name: &str) {
        let known = model_picker::paint_known_brand(ui, center, size, name)
            || model_picker::paint_known_brand(ui, center, size, id);
        if known {
            return;
        }
        match self.desktop.agent_store.icons.get(id) {
            Some(icon) => {
                let place = Rect::from_center_size(center, Vec2::splat(size + 1.));
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
                ui.painter().image(icon.id(), place, uv, theme::fg());
            }
            None => snapicon::paint(ui.painter(), center, Icon::Terminal, size - 1., theme::fg2(), 0.),
        }
    }

    /// New local sessions use an agent other than Devin.
    pub(super) fn third_party_agent(&self) -> bool {
        self.send_target() == SendTarget::Local
            && self
                .desktop
                .acp_agents
                .iter()
                .any(|a| a.id == self.prefs.selected_acp_agent && a.available)
    }

    fn agents_dir(&self) -> PathBuf {
        self.prefs_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("acp")
    }

    /// Agents offered next to Devin Local: enabled here, or set up by the Devin app.
    pub(super) fn sync_agents(&mut self) {
        let mut agents: Vec<agent::AcpAgent> = self
            .prefs
            .agents
            .iter()
            .map(|(id, a)| agent::AcpAgent {
                id: id.clone(),
                name: a.name.clone(),
                version: a.version.clone(),
                description: String::new(),
                cmd: a.cmd.clone(),
                args: a.args.clone(),
                env: a.env.clone().into_iter().collect(),
                enabled: true,
                available: Path::new(&a.cmd).is_file(),
            })
            .collect();
        for found in agent::registry::discover() {
            if !agents.iter().any(|a| a.id == found.id) {
                agents.push(found);
            }
        }
        agents.retain(|a| a.enabled);
        self.desktop.acp_agents = agents;
    }

    pub(super) fn poll_agents(&mut self) {
        self.poll_plugins();
        self.pick_guest_agent();
        while let Ok(event) = self.desktop.agent_store.rx.try_recv() {
            let store = &mut self.desktop.agent_store;
            match event {
                Event::Listed(result) => {
                    store.loading = false;
                    match result {
                        Ok(list) => store.list = list,
                        Err(error) => store.error = error,
                    }
                }
                Event::Icon(id, mask) => {
                    let side = market::ICON as usize;
                    let pixels = mask.into_iter().map(Color32::from_white_alpha).collect();
                    let image = ColorImage::new([side, side], pixels);
                    let icon = self.ctx.load_texture("agent_icon", image, TextureOptions::LINEAR);
                    store.icons.insert(id, icon);
                }
                Event::Installed(id, result) => {
                    store.installing.remove(&id);
                    match result {
                        Ok(agent) => {
                            self.notice = format!("{} is ready. Pick it under Local on Home.", agent.name);
                            let onboarding = store.cancelled.remove(&id) || store.wanted.is_some();
                            if !onboarding && self.guest() && self.prefs.selected_acp_agent.is_empty() {
                                self.notice = format!("{} is ready. New sessions use it.", agent.name);
                                self.prefs.selected_acp_agent = id.clone();
                                self.set_send_target(SendTarget::Local);
                            }
                            self.prefs.agents.insert(id, agent);
                            self.save_prefs();
                            self.sync_agents();
                        }
                        Err(error) => {
                            store.errors.insert(id, error);
                        }
                    }
                }
            }
        }
        if let Some(id) = self.desktop.agent_store.wanted {
            match self.advance_login(id) {
                Ok(false) => self.ctx.request_repaint_after(std::time::Duration::from_millis(500)),
                Ok(true) => {
                    self.cancel_provider_login();
                    self.enter_workspace(SendTarget::Local, id);
                }
                Err(message) => {
                    self.cancel_provider_login();
                    self.desktop.agent_store.login_error = message.into();
                }
            }
        }
    }

    pub(super) fn agents_settings(&mut self, ui: &mut Ui) {
        if !self.desktop.agent_store.started {
            let dir = self.agents_dir();
            self.desktop.agent_store.refresh(&self.ctx, dir, false);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        search_field(ui, r, &mut self.desktop.agent_filter, "Search agents...");
        ui.add_space(6.);
        let filter = self.desktop.agent_filter.trim().to_lowercase();
        let matches = |name: &str, about: &str| {
            name.to_lowercase().contains(&filter) || about.to_lowercase().contains(&filter)
        };
        let mut found = false;
        let mut target = None;
        let third_party = self.third_party_agent();
        let guest = self.guest();
        for (value, title, about, icon) in [
            (
                SendTarget::Cloud,
                "Devin Cloud",
                "Sessions run on Devin's machine in the cloud",
                Icon::Cloud,
            ),
            (
                SendTarget::Local,
                "Devin Local",
                "Devin coding agent via Devin CLI",
                Icon::Terminal,
            ),
            (SendTarget::Aicore, "aicore", "Use your own model", Icon::Sparkles),
        ] {
            if !matches(title, about) || guest && value != SendTarget::Aicore {
                continue;
            }
            found = true;
            let (row, resp) = hover_row(ui, ROW);
            let selected = self.send_target() == value && !third_party;
            if !settings_ui::paint_logo(ui, row.left_center() + vec2(29., 0.), 26., title) {
                art::icon_resp(ui, row.left_center() + vec2(29., 0.), icon, 26., theme::fg(), &resp);
            }
            labels(ui, row, title, about, theme::fg2(), 110.);
            if selected || resp.hovered() {
                let (text, ink) = if selected {
                    ("Default", theme::green())
                } else {
                    ("Set default", theme::fg())
                };
                ui.painter().text(
                    row.right_center() - vec2(12., 0.),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(12.),
                    ink,
                );
            }
            if resp.on_hover_text("Set the default for new sessions").clicked() {
                target = Some(value);
            }
        }
        if let Some(target) = target {
            self.prefs.selected_acp_agent.clear();
            self.set_send_target(target);
        }

        let store = &self.desktop.agent_store;
        let mut list: Vec<&Listing> = store
            .list
            .iter()
            .filter(|a| matches(&a.name, &a.description))
            .collect();
        let starred = &self.prefs.starred_agents;
        // Enabled agents first, then starred ones. The registry is already sorted by name.
        list.sort_by_key(|a| (!self.prefs.agents.contains_key(&a.id), !starred.contains(&a.id)));
        found |= !list.is_empty();
        let mut pick = None;
        let mut name = store.env_name.clone();
        let mut value = store.env_value.clone();
        for agent in list {
            if let Some(choice) = self.agent_row(ui, agent, third_party) {
                pick = Some(choice);
            }
            if store.env_open.as_ref() == Some(&agent.id)
                && let Some(installed) = self.prefs.agents.get(&agent.id)
                && let Some(choice) = variables(ui, &agent.id, installed, &mut name, &mut value)
            {
                pick = Some(choice);
            }
        }
        let (loading, error) = (store.loading, store.error.clone());
        if loading && store.list.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.);
                ui.add(Spinner::new().size(18.).color(theme::primary()));
                ui.label(RichText::new("Loading agents").size(13.).color(theme::sub()));
            });
        } else if !error.is_empty() {
            ui.label(RichText::new(format!("The agent list could not be loaded. {error}")).size(12.5).color(theme::amber()));
        } else if !found {
            ui.label("No matching agents");
        }
        let store = &mut self.desktop.agent_store;
        (store.env_name, store.env_value) = (name, value);
        ui.add_space(6.);
        if !loading && ui.button("Refresh list").clicked() {
            let dir = self.agents_dir();
            self.desktop.agent_store.refresh(&self.ctx, dir, true);
        }
        match pick {
            Some(Pick::Enable(agent)) => {
                let dir = self.agents_dir();
                self.desktop.agent_store.install(&self.ctx, dir, agent);
            }
            Some(Pick::Disable(id)) => {
                self.prefs.agents.remove(&id);
                if self.prefs.selected_acp_agent == id {
                    self.prefs.selected_acp_agent.clear();
                }
                self.save_prefs();
                self.sync_agents();
            }
            Some(Pick::Default(id)) => {
                self.prefs.selected_acp_agent = id;
                self.set_send_target(SendTarget::Local);
            }
            Some(Pick::Star(id)) => {
                let starred = &mut self.prefs.starred_agents;
                if let Some(at) = starred.iter().position(|s| *s == id) {
                    starred.remove(at);
                } else {
                    starred.push(id);
                }
                self.save_prefs();
            }
            Some(Pick::Open(url)) => cloud::open_url(&url),
            Some(Pick::Variables(id)) => {
                let store = &mut self.desktop.agent_store;
                store.env_open = (store.env_open.as_ref() != Some(&id)).then_some(id);
                store.env_name.clear();
                store.env_value.clear();
            }
            Some(Pick::Unset(id, name)) => {
                if let Some(agent) = self.prefs.agents.get_mut(&id) {
                    agent.env.remove(&name);
                }
                self.save_prefs();
                self.sync_agents();
            }
            Some(Pick::Set(id)) => {
                let store = &mut self.desktop.agent_store;
                let name = std::mem::take(&mut store.env_name).trim().to_owned();
                let value = std::mem::take(&mut store.env_value);
                if let Some(agent) = self.prefs.agents.get_mut(&id) {
                    agent.env.insert(name, value);
                }
                self.save_prefs();
                self.sync_agents();
            }
            None => {}
        }
    }

    fn agent_row(&self, ui: &mut Ui, agent: &Listing, third_party: bool) -> Option<Pick> {
        let store = &self.desktop.agent_store;
        let installed = self.prefs.agents.get(&agent.id);
        let busy = store.installing.contains(&agent.id);
        let default = third_party && self.prefs.selected_acp_agent == agent.id;
        let mut pick = None;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        if ui.rect_contains_pointer(row) {
            ui.painter().rect_filled(row, 8, theme::tint(8));
        }
        if !ui.is_rect_visible(row) {
            return None;
        }
        let center = row.left_center() + vec2(29., 0.);
        self.paint_agent(ui, center, 26., &agent.id, &agent.name);
        let (about, ink) = match store.errors.get(&agent.id) {
            Some(error) => (error.as_str(), theme::amber()),
            None if busy => ("Installing. This can take a minute.", theme::fg2()),
            None => (agent.description.as_str(), theme::fg2()),
        };
        let name = labels(ui, row, &agent.name, about, ink, 190.);

        let star_r = Rect::from_center_size(name.right_center() + vec2(17., 0.), Vec2::splat(22.));
        let on = self.prefs.starred_agents.contains(&agent.id);
        let tip = if on { "Remove from favorites" } else { "Keep near the top" };
        let star = hit(ui, star_r, &format!("agent_star_{}", agent.id)).on_hover_text(tip);
        let tone = if on || star.hovered() { theme::fg() } else { theme::sub() };
        paint_star(ui.painter(), star_r.center(), tone, on);
        if star.clicked() {
            pick = Some(Pick::Star(agent.id.clone()));
        }

        let more_r = Rect::from_center_size(row.right_center() - vec2(20., 0.), Vec2::splat(26.));
        let more = hit(ui, more_r, &format!("agent_more_{}", agent.id)).on_hover_text("More");
        art::icon_resp(ui, more_r.center(), Icon::More, 14., theme::fg2(), &more);
        motion::menu_end(&more, 250., |ui| {
            let note = |ui: &mut Ui, text: String| {
                ui.add(Label::new(RichText::new(text).size(11.5).color(theme::sub())).wrap());
            };
            note(ui, format!("Version {} · {}", agent.version, agent.license));
            note(ui, agent.origin());
            if let Source::Archive { sha256: None, .. } = agent.source {
                note(ui, "The publisher gives no checksum for this download, so it cannot be installed.".into());
            }
            ui.separator();
            if let Some(current) = installed {
                if !default && ui.button("Set as default").clicked() {
                    pick = Some(Pick::Default(agent.id.clone()));
                    ui.close();
                }
                if current.version != agent.version
                    && ui.button(format!("Update from {}", current.version)).clicked()
                {
                    pick = Some(Pick::Enable(agent.clone()));
                    ui.close();
                }
                if ui.button("Environment variables").clicked() {
                    pick = Some(Pick::Variables(agent.id.clone()));
                    ui.close();
                }
                if ui.button("Disable").clicked() {
                    pick = Some(Pick::Disable(agent.id.clone()));
                    ui.close();
                }
            }
            if agent.repository.starts_with("https://") && ui.button("Open repository").clicked() {
                pick = Some(Pick::Open(agent.repository.clone()));
                ui.close();
            }
        });

        let button = Rect::from_center_size(row.right_center() - vec2(74., 0.), vec2(72., 28.));
        if busy {
            let time = ui.input(|i| i.time);
            art::revin_loader_at(ui.painter(), button.center(), 20., theme::primary(), time);
            ui.ctx().request_repaint();
        } else if default {
            ui.painter().text(
                button.center(),
                Align2::CENTER_CENTER,
                "Default",
                FontId::proportional(12.5),
                theme::green(),
            );
        } else if installed.is_some() {
            if ui
                .place(button, Button::new("Use"))
                .on_hover_text("Make this the default for new sessions")
                .clicked()
            {
                pick = Some(Pick::Default(agent.id.clone()));
            }
        } else if agent.source == Source::Unavailable {
            ui.painter().text(
                button.center(),
                Align2::CENTER_CENTER,
                "Unavailable",
                FontId::proportional(12.),
                theme::sub(),
            );
        } else if ui
            .place(button, Button::new("Enable"))
            .on_hover_text(agent.origin())
            .clicked()
        {
            pick = Some(Pick::Enable(agent.clone()));
        }
        pick
    }
}

/// Environment variables passed to an agent when it starts.
fn variables(
    ui: &mut Ui,
    id: &str,
    agent: &Installed,
    name: &mut String,
    value: &mut String,
) -> Option<Pick> {
    let mut pick = None;
    ui.indent(("agent_env", id), |ui| {
        ui.label(RichText::new("Environment variables").font(semi(13.)).color(theme::fg()));
        ui.label(
            RichText::new("Saved as plain text in this app's settings. Changes apply to new sessions.")
                .size(12.)
                .color(theme::sub()),
        );
        for key in agent.env.keys() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(key).monospace().size(12.5).color(theme::fg()));
                if ui.small_button("Remove").clicked() {
                    pick = Some(Pick::Unset(id.to_owned(), key.clone()));
                }
            });
        }
        ui.horizontal(|ui| {
            let width = ((ui.available_width() - 90.) * 0.5).max(60.);
            ui.add(
                TextEdit::singleline(name)
                    .id(Id::unique(("agent_env_name", id)))
                    .hint_text("Name")
                    .desired_width(width),
            );
            ui.add(
                TextEdit::singleline(value)
                    .id(Id::unique(("agent_env_value", id)))
                    .hint_text("Value")
                    .desired_width(width),
            );
            let ok = name
                .trim()
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
            let ready = ok && !name.trim().is_empty();
            if ui.add_enabled(ready, Button::new("Add")).clicked() {
                pick = Some(Pick::Set(id.to_owned()));
            }
        });
        ui.add_space(8.);
    });
    pick
}

/// Name over description. Returns where the name was drawn.
fn labels(ui: &Ui, row: Rect, title: &str, about: &str, ink: Color32, reserved: f32) -> Rect {
    let start = row.left_center() + vec2(61., 0.);
    let width = (row.width() - 61. - reserved).max(20.);
    let name = centered_label(
        ui,
        start - vec2(0., 10.),
        title,
        FontId::proportional(14.),
        theme::fg(),
        width,
    );
    centered_label(ui, start + vec2(0., 10.), about, FontId::proportional(12.), ink, width);
    name
}

fn paint_star(p: &Painter, c: Pos2, ink: Color32, filled: bool) {
    let points: Vec<Pos2> = (0..10)
        .map(|i| {
            let radius = if i % 2 == 0 { 7. } else { 3.1 };
            c + Vec2::angled((i as f32 * 36. - 90.).to_radians()) * radius
        })
        .collect();
    if filled {
        p.add(Shape::Path(epaint::PathShape {
            points: points.clone(),
            closed: true,
            fill: ink,
            stroke: epaint::PathStroke::NONE,
        }));
    }
    p.add(Shape::closed_line(points, Stroke::new(1.2, ink)));
}
