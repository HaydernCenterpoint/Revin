use eframe::egui::Context;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Instant,
};

pub use crate::platform::devin_binary;

pub fn devin_cmd() -> Command {
    let mut cmd = Command::new(devin_binary());
    crate::platform::background(&mut cmd).env("NO_COLOR", "1");
    cmd
}

pub fn client_capabilities_meta() -> Value {
    json!({
        "cognition.ai/groupedSessionConfigOptions": true,
        "cognition.ai/mcp": true,
        "cognition.ai/plugins": true,
        "cognition.ai/revert": true,
        "cognition.ai/loadStats": true,
        "cognition.ai/subagentSupport": true,
        "cognition.ai/multiRootWorkspace": true,
        "cognition.ai/partialContent": true,
        "cognition.ai/messageGrouping": true
    })
}

fn init_request(id: u64) -> Value {
    let mut params = json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
            "_meta": client_capabilities_meta()
        },
        "clientInfo": { "name": "devin-rust", "version": "0.2.0" }
    });
    if let Some(creds) = crate::cloud::Credentials::load() {
        params["_meta"] = json!({
            "cognition.ai/clientEnvironment": {
                "acpBackend": "windsurf",
                "apiKey": creds.api_key,
                "apiServerUrl": creds.api_server_url
            }
        });
    }
    json!({
        "id": id,
        "method": "initialize",
        "params": params
    })
}

#[derive(Clone, Debug, Default)]
pub struct AccountInfo {
    pub logged_in: bool,
    pub name: String,
    pub email: String,
    pub tier: String,
    pub plan: String,
    pub team_membership: String,
    pub allowed_models: String,
    pub api_server: String,
    pub devin_webapp: String,
    pub binary_source: String,
}

pub fn parse_auth_status(raw: &str) -> AccountInfo {
    let lower = raw.to_lowercase();
    let offline = [
        "not logged in",
        "not authenticated",
        "not signed in",
        "logged out",
    ]
    .iter()
    .any(|s| lower.contains(s));
    let logged_in = !offline
        && (lower.contains("logged in")
            || lower.contains("authenticated")
            || lower.contains("signed in"));

    let mut info = AccountInfo {
        logged_in,
        binary_source: devin_binary().display().to_string(),
        ..Default::default()
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let val = v.trim().to_string();
        match k.trim() {
            "Name" => info.name = val,
            "Email" => info.email = val,
            "Tier" => info.tier = val,
            "Plan" => info.plan = val,
            "Team membership" => info.team_membership = val,
            "Allowed models" => info.allowed_models = val,
            "API server" => info.api_server = val,
            "Devin webapp" => info.devin_webapp = val,
            _ => {}
        }
    }
    info
}

pub enum Auth {
    Checking(Receiver<io::Result<AccountInfo>>),
    Ready(AccountInfo),
    Offline,
    Failed(String),
}

/// Optionally runs `devin auth login` (opens the browser), then reads `devin auth status`.
fn auth_status(login: bool) -> io::Result<AccountInfo> {
    if login {
        let status = crate::platform::own_console(&mut devin_cmd())
            .args(["auth", "login"])
            .status()?;
        if !status.success() {
            return Err(io::Error::other("Sign-in did not finish. Try again."));
        }
    }
    let out = devin_cmd().args(["auth", "status"]).output()?;
    let raw = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut info = parse_auth_status(&raw);
    if login && out.status.success() {
        info.logged_in = true;
    }
    if !info.logged_in && !out.status.success() && !raw.to_lowercase().contains("not ") {
        return Err(io::Error::other(
            "Could not check Devin login. Run devin auth status.",
        ));
    }
    Ok(info)
}

impl Auth {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    pub fn check(ctx: Context, login: bool) -> Self {
        Self::spawn(ctx, move || auth_status(login))
    }

    /// Signs out, then signs in again in the browser so a different Devin account can be picked.
    pub fn switch_account(ctx: Context) -> Self {
        Self::spawn(ctx, || {
            devin_cmd().args(["auth", "logout"]).output()?;
            auth_status(true)
        })
    }

    fn spawn(ctx: Context, job: impl FnOnce() -> io::Result<AccountInfo> + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        Self::Checking(rx)
    }

    pub fn logout(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = devin_cmd().args(["auth", "logout"]).output();
            let _ = tx.send(Ok(AccountInfo::default()));
            ctx.request_repaint();
        });
        Self::Checking(rx)
    }

    pub fn poll(&mut self) -> bool {
        if let Self::Checking(rx) = self
            && let Ok(result) = rx.try_recv()
        {
            *self = match result {
                Ok(info) if info.logged_in => Self::Ready(info),
                Ok(_) => Self::Offline,
                Err(e) => Self::Failed(e.to_string()),
            };
            return true;
        }
        false
    }
}

#[derive(Clone, Debug)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub family: String,
    pub pricing: String,
    pub context: String,
    pub is_free: bool,
    pub is_new: bool,
    pub input_cost: Option<f64>,
    pub output_cost: Option<f64>,
    pub input_label: String,
    pub cached_label: String,
    pub output_label: String,
}

fn parse_price_segment(seg: &str, keyword: &str) -> Option<(f64, String)> {
    if !seg.contains(keyword) {
        return None;
    }
    let dollar = seg.find('$')?;
    let rest = &seg[dollar + 1..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let num_s = &rest[..end];
    let val = num_s.parse::<f64>().ok()?;
    let mut lbl = String::from("$");
    lbl.push_str(num_s);
    Some((val, lbl))
}

fn parse_pricing_meta(
    pricing: &str,
) -> (
    String,
    bool,
    bool,
    Option<f64>,
    Option<f64>,
    String,
    String,
    String,
) {
    let mut context = String::new();
    let mut is_free = false;
    let mut is_new = false;
    let mut input_cost = None;
    let mut output_cost = None;
    let mut input_label = String::new();
    let mut cached_label = String::new();
    let mut output_label = String::new();

    for comma_part in pricing.split(',') {
        let part = comma_part.trim();
        if part.ends_with("context") {
            context = part.to_string();
        } else if part.eq_ignore_ascii_case("free") {
            is_free = true;
        } else if part.eq_ignore_ascii_case("new") {
            is_new = true;
        } else {
            for seg in part.split('·') {
                let s = seg.trim();
                if s.contains("Sidekick") {
                    continue;
                }
                if let Some((_, lbl)) = parse_price_segment(s, "Cached input") {
                    cached_label = lbl;
                } else if let Some((v, lbl)) = parse_price_segment(s, "Input") {
                    input_cost = Some(v);
                    input_label = lbl;
                } else if let Some((v, lbl)) = parse_price_segment(s, "Output") {
                    output_cost = Some(v);
                    output_label = lbl;
                }
            }
        }
    }
    (
        context,
        is_free,
        is_new,
        input_cost,
        output_cost,
        input_label,
        cached_label,
        output_label,
    )
}

pub fn parse_models_list(raw: &str) -> Vec<ModelEntry> {
    let mut out = Vec::new();
    let mut family = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Available models")
            || trimmed.starts_with("Pass a family")
            || trimmed.starts_with("or switch models")
            || trimmed.starts_with("aliases:")
        {
            continue;
        }
        if !line.starts_with(' ') {
            family = trimmed
                .split(" (")
                .next()
                .unwrap_or(trimmed)
                .trim()
                .to_string();
            continue;
        }
        let Some((left, pricing_part)) = trimmed.split_once('[') else {
            continue;
        };
        let pricing = pricing_part.trim_end_matches(']').trim().to_string();
        let mut parts = left.split_whitespace();
        let Some(id) = parts.next() else {
            continue;
        };
        let rest = left[id.len()..].trim();
        let name = if rest.is_empty() { id } else { rest }.to_string();
        let (
            context,
            is_free,
            is_new,
            input_cost,
            output_cost,
            input_label,
            cached_label,
            output_label,
        ) = parse_pricing_meta(&pricing);
        out.push(ModelEntry {
            id: id.to_string(),
            name,
            family: family.clone(),
            pricing,
            context,
            is_free,
            is_new,
            input_cost,
            output_cost,
            input_label,
            cached_label,
            output_label,
        });
    }
    out
}

pub struct ModelCatalog {
    pub models: Vec<ModelEntry>,
    pub loading: bool,
    rx: Option<Receiver<Vec<ModelEntry>>>,
}

impl Default for ModelCatalog {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            loading: false,
            rx: None,
        }
    }
}

impl ModelCatalog {
    pub fn fetch(&mut self, ctx: Context) {
        self.loading = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let models = devin_cmd()
                .args(["models", "list"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_models_list(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default();
            let _ = tx.send(models);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx
            && let Ok(models) = rx.try_recv()
        {
            self.models = models;
            self.loading = false;
            self.rx = None;
        }
    }
}

#[derive(Clone, Debug)]
pub struct RemoteSession {
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    /// When the session was started, for the local part of the Activity and This month cards.
    pub created_at: String,
    pub updated_at: String,
    pub is_locked: bool,
}

#[derive(Clone, Debug)]
pub struct ConfigChoice {
    pub value: String,
    pub name: String,
    pub description: String,
    pub icon: String,
}

#[derive(Clone, Debug)]
pub struct McpServer {
    pub id: String,
    pub status: String,
    pub disabled: bool,
    pub transport: String,
    pub source_path: String,
    pub error: String,
}

#[derive(Clone, Debug)]
pub struct RuleItem {
    pub name: String,
    pub path: String,
    pub provider: String,
    pub trigger: String,
    pub scope: String,
}

#[derive(Clone, Debug)]
pub struct SkillItem {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub path: String,
    pub scope: String,
}

#[derive(Clone, Debug)]
pub struct PluginItem {
    pub name: String,
    pub version: String,
    pub state: String,
    pub active: bool,
}

pub fn parse_session_list(result: &Value) -> Vec<RemoteSession> {
    let Some(arr) = result["sessions"].as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|s| {
            let id = s["sessionId"].as_str()?.to_string();
            let title = s["title"]
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(&id)
                .to_string();
            let cwd = PathBuf::from(s["cwd"].as_str().unwrap_or_default());
            let updated = s["updatedAt"].as_str().unwrap_or_default().to_string();
            let created_at = s["_meta"]["cognition.ai/createdAt"]
                .as_str()
                .unwrap_or(&updated)
                .to_string();
            let is_locked = s["_meta"]["cognition.ai/isLocked"]
                .as_bool()
                .unwrap_or(false);
            Some(RemoteSession {
                id,
                title,
                cwd,
                created_at,
                updated_at: updated,
                is_locked,
            })
        })
        .collect()
}

#[derive(Default, Clone, Debug)]
pub struct ParsedConfig {
    pub modes: Vec<ConfigChoice>,
    pub models: Vec<ConfigChoice>,
    pub thoughts: Vec<ConfigChoice>,
    pub speeds: Vec<ConfigChoice>,
    pub cur_mode: Option<String>,
    pub cur_model: Option<String>,
    pub cur_thought: Option<String>,
    pub cur_speed: Option<String>,
}

pub fn parse_config_options(options: &Value) -> ParsedConfig {
    let mut out = ParsedConfig::default();
    let Some(arr) = options.as_array() else {
        return out;
    };
    for opt in arr {
        let id = opt["id"].as_str().unwrap_or_default();
        let cur = opt["currentValue"].as_str().map(ToOwned::to_owned);
        let mut flat = Vec::new();
        if let Some(items) = opt["options"].as_array() {
            for item in items {
                if let Some(group_items) = item["options"].as_array() {
                    for g in group_items {
                        if let Some(v) = g["value"].as_str() {
                            flat.push(ConfigChoice {
                                value: v.to_string(),
                                name: g["name"].as_str().unwrap_or(v).to_string(),
                                description: g["description"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                                icon: g["_meta"]["cognition.ai/icon"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                            });
                        }
                    }
                } else if let Some(v) = item["value"].as_str() {
                    flat.push(ConfigChoice {
                        value: v.to_string(),
                        name: item["name"].as_str().unwrap_or(v).to_string(),
                        description: item["description"].as_str().unwrap_or_default().to_string(),
                        icon: item["_meta"]["cognition.ai/icon"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    });
                }
            }
        }
        match id {
            "mode" => {
                out.modes = flat;
                out.cur_mode = cur;
            }
            "model" => {
                out.models = flat;
                out.cur_model = cur;
            }
            "thought_level" => {
                out.thoughts = flat;
                out.cur_thought = cur;
            }
            "speed" => {
                out.speeds = flat;
                out.cur_speed = cur;
            }
            _ => {}
        }
    }
    out
}

#[derive(Clone, Copy)]
enum HubReq {
    Init,
    Sessions,
    Config,
    Mcp,
    Rules,
    Skills,
    Plugins,
    Mutate,
}

pub struct Hub {
    transport: Option<Transport>,
    next_id: u64,
    pending: HashMap<u64, HubReq>,
    cwd: PathBuf,
    last_mcp_refresh: Option<Instant>,
    pub ready: bool,
    pub loading: bool,
    pub agent_version: String,
    pub sessions: Vec<RemoteSession>,
    pub modes: Vec<ConfigChoice>,
    pub acp_models: Vec<ConfigChoice>,
    pub thought_levels: Vec<ConfigChoice>,
    pub speeds: Vec<ConfigChoice>,
    pub default_mode: String,
    pub default_model: String,
    pub default_thought: String,
    pub default_speed: String,
    pub mcp_servers: Vec<McpServer>,
    pub rules: Vec<RuleItem>,
    pub skills: Vec<SkillItem>,
    /// Cached non-skill slash commands learned from a local ACP session.
    pub commands: Vec<SlashCommand>,
    pub plugins: Vec<PluginItem>,
    pub last_error: String,
    mcp_toggle_rx: Option<Receiver<io::Result<String>>>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            transport: None,
            next_id: 1,
            pending: HashMap::new(),
            cwd: PathBuf::new(),
            last_mcp_refresh: None,
            ready: false,
            loading: false,
            agent_version: String::new(),
            sessions: Vec::new(),
            modes: vec![
                ConfigChoice {
                    value: "accept-edits".into(),
                    name: "Code".into(),
                    description: "Write and edit code".into(),
                    icon: "code".into(),
                },
                ConfigChoice {
                    value: "smart".into(),
                    name: "Smart".into(),
                    description: "Auto-approve safe actions".into(),
                    icon: "sparkles".into(),
                },
                ConfigChoice {
                    value: "ask".into(),
                    name: "Ask".into(),
                    description: "Answer questions without code changes".into(),
                    icon: "message-circle".into(),
                },
                ConfigChoice {
                    value: "plan".into(),
                    name: "Plan".into(),
                    description: "Plan changes before implementing".into(),
                    icon: "file-text".into(),
                },
                ConfigChoice {
                    value: "bypass".into(),
                    name: "Bypass Permissions".into(),
                    description: "Auto-approve all tool calls".into(),
                    icon: "shield-off".into(),
                },
            ],
            acp_models: Vec::new(),
            thought_levels: Vec::new(),
            speeds: Vec::new(),
            default_mode: "accept-edits".into(),
            default_model: String::new(),
            default_thought: String::new(),
            default_speed: String::new(),
            mcp_servers: Vec::new(),
            rules: Vec::new(),
            skills: Vec::new(),
            commands: Vec::new(),
            plugins: Vec::new(),
            last_error: String::new(),
            mcp_toggle_rx: None,
        }
    }
}

impl Hub {
    pub fn start(&mut self, ctx: Context, cwd: &Path) {
        self.cwd = cwd.to_path_buf();
        self.ready = false;
        self.loading = true;
        self.pending.clear();
        self.next_id = 1;
        match Transport::spawn(ctx, cwd, None, false) {
            Ok(t) => {
                let id = self.alloc(HubReq::Init);
                t.send(init_request(id));
                self.transport = Some(t);
                self.last_error.clear();
            }
            Err(e) => {
                self.loading = false;
                self.last_error = format!("Could not start Devin ACP hub: {e}");
            }
        }
    }

    fn alloc(&mut self, kind: HubReq) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, kind);
        id
    }

    fn call(&mut self, kind: HubReq, method: &str, params: Value) {
        if self.transport.is_some() {
            let id = self.alloc(kind);
            if let Some(t) = &self.transport {
                t.send(json!({ "id": id, "method": method, "params": params }));
            }
        }
    }

    pub fn refresh_all(&mut self, cwd: &Path) {
        self.cwd = cwd.to_path_buf();
        if !self.ready {
            return;
        }
        self.loading = true;
        let cwd_s = cwd.to_string_lossy().to_string();
        self.call(HubReq::Sessions, "session/list", json!({}));
        self.call(
            HubReq::Config,
            "_cognition.ai/session/defaultConfigOptions",
            json!({ "cwd": cwd_s }),
        );
        self.call(HubReq::Mcp, "_cognition.ai/mcp/listServers", json!({}));
        self.call(
            HubReq::Rules,
            "_cognition.ai/rules/list",
            json!({ "cwd": cwd_s }),
        );
        self.call(
            HubReq::Skills,
            "_cognition.ai/skills/list",
            json!({ "cwd": cwd_s }),
        );
        self.call(
            HubReq::Plugins,
            "_cognition.ai/plugins/list",
            json!({ "cwd": cwd_s }),
        );
    }

    pub fn refresh_sessions(&mut self) {
        if self.ready {
            self.call(HubReq::Sessions, "session/list", json!({}));
        }
    }

    pub fn rename_session(&mut self, session_id: &str, title: &str) {
        if self.ready {
            self.call(
                HubReq::Mutate,
                "_cognition.ai/session/rename",
                json!({ "sessionId": session_id, "title": title }),
            );
            self.refresh_sessions();
        }
    }

    pub fn delete_session(&mut self, session_id: &str) {
        if self.ready {
            self.call(
                HubReq::Mutate,
                "session/delete",
                json!({ "sessionId": session_id }),
            );
            self.refresh_sessions();
        }
    }

    pub fn toggle_mcp(&mut self, ctx: Context, server_id: String, enable: bool) {
        let (tx, rx) = mpsc::channel();
        self.mcp_toggle_rx = Some(rx);
        thread::spawn(move || {
            let sub = if enable { "enable" } else { "disable" };
            let res = devin_cmd()
                .args(["mcp", sub, &server_id])
                .output()
                .map(|o| {
                    if o.status.success() {
                        format!(
                            "MCP server '{server_id}' {}",
                            if enable { "enabled" } else { "disabled" }
                        )
                    } else {
                        String::from_utf8_lossy(&o.stderr).trim().to_string()
                    }
                });
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) -> Option<String> {
        let mut toast = None;
        if let Some(rx) = &self.mcp_toggle_rx
            && let Ok(res) = rx.try_recv()
        {
            self.mcp_toggle_rx = None;
            match res {
                Ok(msg) => {
                    toast = Some(msg);
                    if self.ready {
                        self.call(HubReq::Mcp, "_cognition.ai/mcp/listServers", json!({}));
                    }
                }
                Err(e) => toast = Some(format!("MCP toggle failed: {e}")),
            }
        }

        let mut events = Vec::new();
        if let Some(t) = &self.transport {
            while let Ok(ev) = t.events.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                Ok(msg) => self.handle_msg(msg),
                Err(e) => {
                    self.ready = false;
                    self.loading = false;
                    self.transport = None;
                    self.last_error = e.to_string();
                    break;
                }
            }
        }
        toast
    }

    fn handle_msg(&mut self, msg: Value) {
        if let Some(method) = msg["method"].as_str() {
            if method == "_cognition.ai/mcp/serversChanged" && self.ready {
                let due = self
                    .last_mcp_refresh
                    .is_none_or(|t| t.elapsed().as_secs() >= 2);
                if due {
                    self.last_mcp_refresh = Some(Instant::now());
                    self.call(HubReq::Mcp, "_cognition.ai/mcp/listServers", json!({}));
                }
            }
            return;
        }
        let Some(id) = msg["id"].as_u64() else {
            return;
        };
        let Some(kind) = self.pending.remove(&id) else {
            return;
        };
        if msg.get("error").is_some() {
            if matches!(kind, HubReq::Sessions) {
                self.loading = false;
            }
            return;
        }
        let res = &msg["result"];
        match kind {
            HubReq::Init => {
                self.ready = true;
                self.agent_version = res["agentInfo"]["version"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let cwd = self.cwd.clone();
                self.refresh_all(&cwd);
            }
            HubReq::Sessions => {
                self.sessions = parse_session_list(res);
                self.loading = false;
            }
            HubReq::Config => {
                let cfg = parse_config_options(&res["configOptions"]);
                if !cfg.modes.is_empty() {
                    self.modes = cfg.modes;
                }
                if !cfg.models.is_empty() {
                    self.acp_models = cfg.models;
                }
                if !cfg.thoughts.is_empty() {
                    self.thought_levels = cfg.thoughts;
                }
                if !cfg.speeds.is_empty() {
                    self.speeds = cfg.speeds;
                }
                if let Some(m) = cfg.cur_mode {
                    self.default_mode = m;
                }
                if let Some(m) = cfg.cur_model {
                    self.default_model = m;
                }
                if let Some(t) = cfg.cur_thought {
                    self.default_thought = t;
                }
                if let Some(s) = cfg.cur_speed {
                    self.default_speed = s;
                }
            }
            HubReq::Mcp => {
                if let Some(arr) = res["servers"].as_array() {
                    self.mcp_servers = arr
                        .iter()
                        .filter_map(|s| {
                            Some(McpServer {
                                id: s["serverId"].as_str()?.to_string(),
                                status: s["connectionStatus"]
                                    .as_str()
                                    .unwrap_or("unknown")
                                    .to_string(),
                                disabled: s["disabled"].as_bool().unwrap_or(false),
                                transport: s["transport"].as_str().unwrap_or("stdio").to_string(),
                                source_path: s["sourcePath"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                                error: s["error"].as_str().unwrap_or_default().to_string(),
                            })
                        })
                        .collect();
                }
            }
            HubReq::Rules => {
                if let Some(arr) = res["rules"].as_array() {
                    self.rules = arr
                        .iter()
                        .filter_map(|r| {
                            Some(RuleItem {
                                name: r["name"].as_str()?.to_string(),
                                path: r["path"].as_str().unwrap_or_default().to_string(),
                                provider: r["providerLabel"]
                                    .as_str()
                                    .or_else(|| r["provider"].as_str())
                                    .unwrap_or_default()
                                    .to_string(),
                                trigger: r["trigger"].as_str().unwrap_or_default().to_string(),
                                scope: r["scope"].as_str().unwrap_or_default().to_string(),
                            })
                        })
                        .collect();
                }
            }
            HubReq::Skills => {
                if let Some(arr) = res["skills"].as_array() {
                    self.skills = arr
                        .iter()
                        .filter_map(|s| {
                            let name = s["name"].as_str()?.to_string();
                            let display_name = s["displayName"]
                                .as_str()
                                .filter(|d| !d.is_empty())
                                .unwrap_or(&name)
                                .to_string();
                            Some(SkillItem {
                                name,
                                display_name,
                                description: s["description"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                                path: s["path"].as_str().unwrap_or_default().to_string(),
                                scope: s["scope"].as_str().unwrap_or_default().to_string(),
                            })
                        })
                        .collect();
                }
            }
            HubReq::Plugins => {
                if let Some(arr) = res["plugins"].as_array() {
                    self.plugins = arr
                        .iter()
                        .filter_map(|p| {
                            Some(PluginItem {
                                name: p["name"].as_str()?.to_string(),
                                version: p["version"].as_str().unwrap_or_default().to_string(),
                                state: p["state"].as_str().unwrap_or_default().to_string(),
                                active: p["active"].as_bool().unwrap_or(false),
                            })
                        })
                        .collect();
                }
            }
            HubReq::Mutate => {}
        }
    }
}

pub struct Transport {
    child: Option<Child>,
    send: Sender<Value>,
    pub events: Receiver<io::Result<Value>>,
}

impl Drop for Transport {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Transport {
    #[cfg(test)]
    pub fn simulated() -> (Self, Sender<io::Result<Value>>, Receiver<Value>) {
        let (send, outbound) = mpsc::channel();
        let (inbound, events) = mpsc::channel();
        (
            Self {
                child: None,
                send,
                events,
            },
            inbound,
            outbound,
        )
    }

    pub fn start(ctx: Context, folder: &Path, model: Option<&str>) -> io::Result<Self> {
        Self::spawn(ctx, folder, model, true)
    }

    pub fn connect_cloud(ctx: Context, org_hint: String) -> Self {
        let (send, rx_out) = mpsc::channel::<Value>();
        let (tx_ev, events) = mpsc::channel();
        thread::spawn(move || {
            const MAX_RETRIES: u32 = 6;
            let mut attempt: u32 = 0;
            let mut queued_out: Vec<Value> = Vec::new();
            let mut was_connected = false;

            'outer: loop {
                let setup = (|| -> io::Result<crate::ws::WsTransport> {
                    let creds = crate::cloud::Credentials::load().ok_or_else(|| {
                        io::Error::other("No Devin credentials found. Sign in first.")
                    })?;
                    let tok =
                        crate::cloud::exchange_devin_token(&creds).map_err(io::Error::other)?;
                    let org = if !org_hint.is_empty() {
                        org_hint.clone()
                    } else {
                        creds.org_id.clone()
                    };
                    let host = creds
                        .devin_api_url
                        .trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .split('/')
                        .next()
                        .unwrap_or("api.devin.ai");
                    let path = format!(
                        "/acp/live?token={}&org_id={}",
                        crate::ws::percent_encode(&tok),
                        crate::ws::percent_encode(&org)
                    );
                    let origin = format!("https://{}", creds.devin_webapp_host);
                    crate::ws::WsTransport::connect(ctx.clone(), host, &path, &origin)
                })();

                let ws = match setup {
                    Ok(ws) => {
                        attempt = 0;
                        ws
                    }
                    Err(e) => {
                        if !was_connected || attempt >= MAX_RETRIES {
                            let _ = tx_ev.send(Err(e));
                            ctx.request_repaint();
                            break 'outer;
                        }
                        attempt += 1;
                        let delay_secs = (1u64 << (attempt - 1)).min(15);
                        let _ = tx_ev.send(Ok(json!({
                            "method": "_devin_rust/reconnecting",
                            "params": { "attempt": attempt, "delaySecs": delay_secs, "reason": e.to_string() }
                        })));
                        ctx.request_repaint();
                        for _ in 0..(delay_secs * 10) {
                            match rx_out.try_recv() {
                                Ok(msg) => queued_out.push(msg),
                                Err(mpsc::TryRecvError::Disconnected) => break 'outer,
                                Err(mpsc::TryRecvError::Empty) => {}
                            }
                            thread::sleep(std::time::Duration::from_millis(100));
                        }
                        continue 'outer;
                    }
                };

                ws.send(json!({
                    "id": 1,
                    "method": "initialize",
                    "params": {
                        "protocolVersion": 1,
                        "clientCapabilities": {
                            "fs": { "readTextFile": false, "writeTextFile": false },
                            "terminal": false,
                            "_meta": {
                                "cognition.ai/messageGrouping": true,
                                "cognition.ai/connectionClosing": true,
                                "cognition.ai/groupedSessionConfigOptions": true
                            }
                        },
                        "clientInfo": { "name": "devin-rust", "version": "0.2.0" }
                    }
                }));
                for msg in queued_out.drain(..) {
                    ws.send(msg);
                }

                let mut planned_close = false;
                let drop_reason;

                loop {
                    while let Ok(msg) = rx_out.try_recv() {
                        ws.send(msg);
                    }
                    match ws.events.recv_timeout(std::time::Duration::from_millis(35)) {
                        Ok(Ok(msg)) => {
                            if msg.get("id") == Some(&json!(1)) && msg.get("result").is_some() {
                                was_connected = true;
                            }
                            if msg["method"].as_str() == Some("_cognition.ai/connection/closing") {
                                planned_close = true;
                                drop_reason = "Server requested planned reconnect".into();
                                break;
                            }
                            if tx_ev.send(Ok(msg)).is_err() {
                                break 'outer;
                            }
                            ctx.request_repaint();
                        }
                        Ok(Err(e)) => {
                            drop_reason = e.to_string();
                            break;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => match rx_out.try_recv() {
                            Ok(msg) => ws.send(msg),
                            Err(mpsc::TryRecvError::Disconnected) => break 'outer,
                            Err(mpsc::TryRecvError::Empty) => {}
                        },
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            drop_reason = "Devin Cloud WebSocket closed".into();
                            break;
                        }
                    }
                }

                drop(ws);
                if !was_connected {
                    let _ = tx_ev.send(Err(io::Error::other(drop_reason)));
                    ctx.request_repaint();
                    break 'outer;
                }
                attempt += 1;
                if attempt > MAX_RETRIES {
                    let _ = tx_ev.send(Err(io::Error::other(format!(
                        "Reconnect failed after {MAX_RETRIES} attempts: {drop_reason}"
                    ))));
                    ctx.request_repaint();
                    break 'outer;
                }
                let delay_secs = if planned_close {
                    0
                } else {
                    (1u64 << (attempt - 1)).min(15)
                };
                if tx_ev
                    .send(Ok(json!({
                        "method": "_devin_rust/reconnecting",
                        "params": { "attempt": attempt, "delaySecs": delay_secs, "reason": drop_reason }
                    })))
                    .is_err()
                {
                    break 'outer;
                }
                ctx.request_repaint();
                let wait_ticks = if delay_secs == 0 { 2 } else { delay_secs * 10 };
                for _ in 0..wait_ticks {
                    match rx_out.try_recv() {
                        Ok(msg) => queued_out.push(msg),
                        Err(mpsc::TryRecvError::Disconnected) => break 'outer,
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        });
        Self {
            child: None,
            send,
            events,
        }
    }

    /// The aicore agent running on a thread in this process, speaking ACP over channels.
    pub fn aicore(ctx: Context, cfg: aicore::acp::AgentConfig) -> Self {
        let (send, incoming) = mpsc::channel::<Value>();
        let (tx, events) = mpsc::channel();
        let out_tx = std::sync::Mutex::new(tx.clone());
        let wake = ctx.clone();
        thread::spawn(move || {
            let outbox: aicore::acp::Outbox = std::sync::Arc::new(move |msg| {
                let _ = out_tx.lock().unwrap().send(Ok(msg));
                wake.request_repaint();
            });
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aicore::acp::run(cfg, incoming, outbox)
            }));
            if result.is_err() {
                let _ = tx.send(Err(io::Error::other("aicore stopped unexpectedly.")));
                ctx.request_repaint();
            }
        });
        let transport = Self {
            child: None,
            send,
            events,
        };
        transport.send(json!({
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "devin-rust", "version": "0.2.0" }
            }
        }));
        transport
    }

    fn spawn(
        ctx: Context,
        folder: &Path,
        model: Option<&str>,
        auto_init: bool,
    ) -> io::Result<Self> {
        let mut cmd = devin_cmd();
        cmd.arg("acp");
        if let Some(m) = model
            && !m.trim().is_empty()
        {
            cmd.args(["--model", m.trim()]);
        }
        cmd.current_dir(folder);
        Self::pipe(ctx, cmd, auto_init)
    }

    pub fn remote(ctx: Context, cmd: Command) -> io::Result<Self> {
        Self::pipe(ctx, cmd, true)
    }

    fn pipe(ctx: Context, mut cmd: Command, auto_init: bool) -> io::Result<Self> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (send, rx) = mpsc::channel::<Value>();
        let (tx, events) = mpsc::channel();
        let errors = tx.clone();
        let wake = ctx.clone();
        thread::spawn(move || {
            for msg in rx {
                if let Err(e) = writeln!(input, "{msg}").and_then(|_| input.flush()) {
                    let _ = errors.send(Err(e));
                    wake.request_repaint();
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let event = line.and_then(|s| Ok(serde_json::from_str(&s)?));
                if tx.send(event).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            let _ = tx.send(Err(io::Error::other(
                "Devin disconnected. Check sign-in and reopen the session.",
            )));
            ctx.request_repaint();
        });
        let transport = Self {
            child: Some(child),
            send,
            events,
        };
        if auto_init {
            transport.send(init_request(1));
        }
        Ok(transport)
    }

    pub fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let _ = self.send.send(message);
    }
}

#[derive(Clone, Debug)]
pub struct ToolCallState {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub input: String,
    pub output: String,
    pub expanded: bool,
}

#[derive(Clone, Debug)]
pub enum ChatItem {
    User(String),
    Assistant(String),
    Thought { text: String, expanded: bool },
    Tool(ToolCallState),
    Notice(String),
}

#[derive(Clone, Debug)]
pub struct PlanStep {
    pub content: String,
    pub status: String,
}

#[derive(Clone, Debug, Default)]
pub struct UsageStats {
    pub used: u64,
    pub size: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub total_credits: f64,
    pub total_acus: f64,
}

#[derive(Clone, Debug)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub hint: String,
    pub is_skill: bool,
    pub display_name: String,
    pub namespace: String,
    pub source_path: String,
    pub aliases: Vec<String>,
    pub icon: String,
}

pub fn parse_available_commands(cmds: &[Value]) -> Vec<SlashCommand> {
    let mut seen = std::collections::HashSet::new();
    cmds.iter()
        .filter_map(|c| {
            let name = c["name"].as_str().filter(|n| !n.is_empty())?.to_string();
            if !seen.insert(name.clone()) {
                return None;
            }
            let meta = &c["_meta"];
            let is_skill = meta["cognition.ai/category"].as_str() == Some("Skills");
            let aliases = meta["cognition.ai/aliases"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Some(SlashCommand {
                name,
                description: c["description"].as_str().unwrap_or_default().to_string(),
                hint: c["input"]["hint"].as_str().unwrap_or_default().to_string(),
                is_skill,
                display_name: meta["cognition.ai/displayName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                namespace: meta["cognition.ai/namespace"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                source_path: meta["cognition.ai/sourcePath"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                aliases,
                icon: meta["cognition.ai/icon"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

#[derive(Default)]
pub struct Chat {
    pub remote: Option<crate::workspaces::Remote>,
    pub tab_id: u64,
    pub parent: Option<u64>,
    pub queue: std::collections::VecDeque<crate::sessions::FollowUp>,
    /// Unlike a turn's stop flag, this survives unrelated text and voice prompts.
    pub queue_paused: bool,
    pub servers: Vec<Value>,
    pub id: Option<String>,
    pub title: String,
    pub is_cloud: bool,
    /// Driven by the in-process aicore agent instead of Devin.
    pub is_aicore: bool,
    pub web_url: String,
    pub reconnecting: Option<String>,
    pub items: Vec<ChatItem>,
    pub transcript_layout: crate::chat::TranscriptLayout,
    pub plan: Vec<PlanStep>,
    pub usage: UsageStats,
    pub commands: Vec<SlashCommand>,
    pub permissions: Vec<Value>,
    pub waiting: bool,
    pub connected: bool,
    pub pending: String,
    pub pending_attachments: Vec<(String, String)>,
    pub desired_mode: String,
    pub desired_model: String,
    pub desired_thought: String,
    pub desired_speed: String,
    pub current_mode: String,
    pub current_model: String,
    pub current_thought: String,
    pub current_speed: String,
    pub config_modes: Vec<ConfigChoice>,
    pub config_models: Vec<ConfigChoice>,
    pub config_thoughts: Vec<ConfigChoice>,
    pub config_speeds: Vec<ConfigChoice>,
    pub stopped: bool,
    next_prompt_id: u64,
    active_prompt_id: Option<u64>,
}

fn extract_tool_content(val: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(arr) = val["content"].as_array() {
        for item in arr {
            if let Some(t) = item["content"]["text"].as_str() {
                parts.push(t.to_string());
            } else if let Some(t) = item["text"].as_str() {
                parts.push(t.to_string());
            } else if item["type"].as_str() == Some("diff") {
                let path = item["path"].as_str().unwrap_or("file");
                let old_s = item["oldText"].as_str().unwrap_or_default();
                let new_s = item["newText"].as_str().unwrap_or_default();
                let mut diff = format!("diff {path}\n");
                for l in old_s.lines().take(60) {
                    diff.push('-');
                    diff.push_str(l);
                    diff.push('\n');
                }
                for l in new_s.lines().take(60) {
                    diff.push('+');
                    diff.push_str(l);
                    diff.push('\n');
                }
                parts.push(diff);
            }
        }
    }
    if parts.is_empty() && !val["rawOutput"].is_null() {
        if let Some(s) = val["rawOutput"].as_str() {
            parts.push(s.to_string());
        } else if let Ok(pretty) = serde_json::to_string_pretty(&val["rawOutput"]) {
            parts.push(pretty);
        }
    }
    let joined = parts.join("\n");
    if joined.len() > 8000 {
        format!(
            "{}...\n[truncated]",
            &joined[..joined.floor_char_boundary(8000)]
        )
    } else {
        joined
    }
}

impl Chat {
    pub fn draft(title: String) -> Self {
        static NEXT_TAB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            tab_id: NEXT_TAB.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            title: if title.is_empty() {
                "Draft".into()
            } else {
                title
            },
            ..Default::default()
        }
    }

    pub fn new(
        id: Option<String>,
        title: String,
        is_cloud: bool,
        pending: String,
        pending_attachments: Vec<(String, String)>,
        desired_mode: String,
        desired_model: String,
    ) -> Self {
        let web_url = match (&id, is_cloud) {
            (Some(sid), true) => format!("https://app.devin.ai/sessions/{sid}"),
            _ => String::new(),
        };
        Self {
            id,
            is_cloud,
            web_url,
            pending,
            pending_attachments,
            desired_mode,
            desired_model,
            waiting: true,
            ..Self::draft(title)
        }
    }

    fn push_user(&mut self, text: &str) {
        if let Some(ChatItem::User(body)) = self.items.last_mut() {
            body.push_str(text);
        } else {
            self.items.push(ChatItem::User(text.to_string()));
        }
    }

    fn push_assistant(&mut self, text: &str) {
        if let Some(ChatItem::Assistant(body)) = self.items.last_mut() {
            body.push_str(text);
        } else {
            self.items.push(ChatItem::Assistant(text.to_string()));
        }
    }

    fn push_thought(&mut self, text: &str) {
        if let Some(ChatItem::Thought { text: body, .. }) = self.items.last_mut() {
            body.push_str(text);
        } else {
            self.items.push(ChatItem::Thought {
                text: text.to_string(),
                expanded: false,
            });
        }
    }

    pub fn prompt(&mut self, prompt: String, attachments: &[(String, String)]) -> Value {
        let mut full_prompt = prompt.clone();
        if !attachments.is_empty() {
            for (name, content) in attachments {
                full_prompt.push_str(&format!(
                    "\n\n<attached_file name=\"{name}\">\n{content}\n</attached_file>"
                ));
            }
        }
        self.items.push(ChatItem::User(if attachments.is_empty() {
            prompt
        } else {
            let names: Vec<&str> = attachments.iter().map(|(n, _)| n.as_str()).collect();
            format!("{prompt}\n[Attached: {}]", names.join(", "))
        }));
        self.waiting = true;
        self.stopped = false;
        let id = self.next_prompt_id.max(10);
        self.next_prompt_id = id + 1;
        self.active_prompt_id = Some(id);
        json!({
            "id": id,
            "method": "session/prompt",
            "params": {
                "sessionId": self.id,
                "prompt": [{ "type": "text", "text": full_prompt }]
            }
        })
    }

    pub fn set_config(&mut self, config_id: &str, value: &str) -> Option<Value> {
        let sid = self.id.as_ref()?;
        let id = self.next_prompt_id.max(100);
        self.next_prompt_id = id + 1;
        if config_id == "mode" {
            self.current_mode = value.to_string();
        } else if config_id == "model" {
            self.current_model = value.to_string();
        } else if config_id == "thought_level" {
            self.current_thought = value.to_string();
        } else if config_id == "speed" {
            self.current_speed = value.to_string();
        }
        Some(json!({
            "id": id,
            "method": "session/set_config_option",
            "params": {
                "sessionId": sid,
                "configId": config_id,
                "value": value
            }
        }))
    }

    fn apply_config(&mut self, cfg: ParsedConfig) {
        if !cfg.modes.is_empty() {
            self.config_modes = cfg.modes;
        }
        if !cfg.models.is_empty() {
            self.config_models = cfg.models;
        }
        if !cfg.thoughts.is_empty() {
            self.config_thoughts = cfg.thoughts;
        }
        if !cfg.speeds.is_empty() {
            self.config_speeds = cfg.speeds;
        }
        if let Some(m) = cfg.cur_mode {
            self.current_mode = m;
        }
        if let Some(m) = cfg.cur_model {
            self.current_model = m;
        }
        if let Some(t) = cfg.cur_thought {
            self.current_thought = t;
        }
        if let Some(s) = cfg.cur_speed {
            self.current_speed = s;
        }
    }

    pub fn handle(&mut self, msg: Value, folder: &Path) -> io::Result<Vec<Value>> {
        if let Some(err) = msg.get("error") {
            let is_config_err = msg["id"]
                .as_u64()
                .is_some_and(|i| i >= 100 && Some(i) != self.active_prompt_id);
            if is_config_err {
                let detail = err["data"]["uri"]
                    .as_str()
                    .or_else(|| err["data"].as_str())
                    .or_else(|| err["message"].as_str())
                    .unwrap_or("Could not update session setting");
                if !detail.starts_with("Unknown configId:") {
                    self.items.push(ChatItem::Notice(detail.to_string()));
                }
                return Ok(vec![]);
            }
            // A failed prompt ends that turn; the session stays usable for a retry.
            if msg["id"].as_u64().is_some() && msg["id"].as_u64() == self.active_prompt_id {
                self.waiting = false;
                self.active_prompt_id = None;
                self.permissions.clear();
                let text = err["message"].as_str().unwrap_or("The request failed");
                self.items.push(ChatItem::Notice(format!("Error: {text}")));
                return Ok(vec![]);
            }
            return Err(io::Error::other(
                err["message"]
                    .as_str()
                    .unwrap_or("Devin request failed")
                    .to_owned(),
            ));
        }

        if let Some(method) = msg["method"].as_str() {
            let params = &msg["params"];
            match method {
                "_devin_rust/reconnecting" => {
                    let attempt = params["attempt"].as_u64().unwrap_or(1);
                    let delay = params["delaySecs"].as_u64().unwrap_or(1);
                    self.connected = false;
                    self.reconnecting = Some(if delay == 0 {
                        "Reconnecting to Devin Cloud...".into()
                    } else {
                        format!("Reconnecting to Devin Cloud (attempt {attempt}, {delay}s)...")
                    });
                }
                "session/update" => self.handle_update(&params["update"]),
                "session/request_permission" if !self.stopped => self.permissions.push(msg),
                _ if msg.get("id").is_some() => {
                    return Ok(vec![json!({
                        "id": msg["id"],
                        "error": { "code": -32601, "message": "Unsupported client request" }
                    })]);
                }
                _ => {}
            }
            return Ok(vec![]);
        }

        let Some(rid) = msg["id"].as_u64() else {
            return Ok(vec![]);
        };
        match rid {
            1 => {
                if self.reconnecting.is_some() && self.id.is_some() {
                    // Server replays session transcript on session/load; clear to prevent duplicate rows.
                    self.items.clear();
                    self.transcript_layout = Default::default();
                }
                let cwd_val = if self.is_cloud {
                    json!("/")
                } else if let Some(remote) = &self.remote {
                    json!(remote.cwd)
                } else {
                    json!(folder)
                };
                let mut params = json!({
                    "cwd": cwd_val,
                    "additionalDirectories": [],
                    "mcpServers": self.servers
                });
                let method = if let Some(id) = &self.id {
                    params["sessionId"] = json!(id);
                    "session/load"
                } else {
                    "session/new"
                };
                return Ok(vec![json!({ "id": 2, "method": method, "params": params })]);
            }
            2 => {
                let res = &msg["result"];
                if self.id.is_none() {
                    let sid = res["sessionId"]
                        .as_str()
                        .ok_or_else(|| io::Error::other("Missing session ID"))?
                        .to_string();
                    if self.is_cloud {
                        self.web_url = format!("https://app.devin.ai/sessions/{sid}");
                    }
                    self.id = Some(sid);
                }
                if let Some(m) = res["modes"]["currentModeId"].as_str() {
                    self.current_mode = m.to_string();
                }
                self.apply_config(parse_config_options(&res["configOptions"]));
                self.connected = true;
                self.reconnecting = None;

                let mut replies = Vec::new();
                if !self.desired_mode.is_empty() && self.desired_mode != self.current_mode {
                    let dm = self.desired_mode.clone();
                    if let Some(req) = self.set_config("mode", &dm) {
                        replies.push(req);
                    }
                }
                if !self.desired_model.is_empty()
                    && self.desired_model != self.current_model
                    && self
                        .config_models
                        .iter()
                        .any(|m| m.value == self.desired_model)
                {
                    let dm = self.desired_model.clone();
                    if let Some(req) = self.set_config("model", &dm) {
                        replies.push(req);
                    }
                }
                if !self.desired_thought.is_empty()
                    && self.desired_thought != self.current_thought
                    && (self.is_aicore || !self.config_thoughts.is_empty())
                    && (self.config_thoughts.is_empty()
                        || self
                            .config_thoughts
                            .iter()
                            .any(|t| t.value == self.desired_thought))
                {
                    let dt = self.desired_thought.clone();
                    if let Some(req) = self.set_config("thought_level", &dt) {
                        replies.push(req);
                    }
                }
                if !self.desired_speed.is_empty()
                    && self.desired_speed != self.current_speed
                    && (self.is_aicore || !self.config_speeds.is_empty())
                {
                    let target = if self.config_speeds.is_empty()
                        || self.config_speeds.iter().any(|s| s.value == self.desired_speed)
                    {
                        Some(self.desired_speed.clone())
                    } else if self.desired_speed == "ultrafast"
                        && self.config_speeds.iter().any(|s| s.value == "fast")
                    {
                        Some("fast".into())
                    } else if self.desired_speed == "fast"
                        && self.config_speeds.iter().any(|s| s.value == "ultrafast")
                    {
                        Some("ultrafast".into())
                    } else {
                        None
                    };
                    if let Some(ds) = target
                        && ds != self.current_speed
                        && let Some(req) = self.set_config("speed", &ds)
                    {
                        replies.push(req);
                    }
                }
                if !self.pending.is_empty() {
                    let prompt = std::mem::take(&mut self.pending);
                    let atts = std::mem::take(&mut self.pending_attachments);
                    replies.push(self.prompt(prompt, &atts));
                } else {
                    self.waiting = false;
                }
                return Ok(replies);
            }
            id if Some(id) == self.active_prompt_id || id == 3 => {
                self.waiting = false;
                self.active_prompt_id = None;
                self.permissions.clear();
                let stop = msg["result"]["stopReason"].as_str().unwrap_or("end_turn");
                if stop != "end_turn" {
                    self.items
                        .push(ChatItem::Notice(format!("Stopped: {stop}")));
                }
            }
            _ => {
                if let Some(opts) = msg["result"].get("configOptions") {
                    self.apply_config(parse_config_options(opts));
                }
            }
        }
        Ok(vec![])
    }

    fn handle_update(&mut self, u: &Value) {
        let kind = u["sessionUpdate"].as_str().unwrap_or_default();
        match kind {
            "agent_message_chunk" | "agent_message" => {
                if let Some(text) = u["content"]["text"].as_str() {
                    self.push_assistant(text);
                }
            }
            "user_message_chunk" | "user_message" => {
                if let Some(text) = u["content"]["text"].as_str() {
                    self.push_user(text);
                }
            }
            "agent_thought_chunk" | "agent_thought" => {
                if let Some(text) = u["content"]["text"].as_str() {
                    self.push_thought(text);
                }
            }
            "tool_call" => {
                let id = u["toolCallId"].as_str().unwrap_or_default().to_string();
                let title = u["title"].as_str().unwrap_or("Running tool").to_string();
                let tkind = u["kind"]
                    .as_str()
                    .or_else(|| u["_meta"]["cognition.ai/inferenceToolName"].as_str())
                    .unwrap_or("tool")
                    .to_string();
                let input = if !u["rawInput"].is_null() {
                    serde_json::to_string_pretty(&u["rawInput"]).unwrap_or_default()
                } else {
                    String::new()
                };
                if let Some(ChatItem::Tool(existing)) = self
                    .items
                    .iter_mut()
                    .rev()
                    .find(|it| matches!(it, ChatItem::Tool(t) if !id.is_empty() && t.id == id))
                {
                    existing.title = title;
                    if !input.is_empty() {
                        existing.input = input;
                    }
                } else {
                    self.items.push(ChatItem::Tool(ToolCallState {
                        id,
                        title,
                        kind: tkind,
                        status: u["status"].as_str().unwrap_or("in_progress").to_string(),
                        input,
                        output: extract_tool_content(u),
                        expanded: false,
                    }));
                }
            }
            "tool_call_update" => {
                let id = u["toolCallId"].as_str().unwrap_or_default();
                let status = u["status"].as_str().unwrap_or("completed");
                let out = extract_tool_content(u);
                if let Some(ChatItem::Tool(existing)) = self
                    .items
                    .iter_mut()
                    .rev()
                    .find(|it| matches!(it, ChatItem::Tool(t) if !id.is_empty() && t.id == id))
                {
                    existing.status = status.to_string();
                    if let Some(t) = u["title"].as_str() {
                        existing.title = t.to_string();
                    }
                    if !out.is_empty() {
                        existing.output = out;
                    }
                } else if status == "failed" {
                    self.items.push(ChatItem::Notice(
                        u["title"].as_str().unwrap_or("Tool failed").to_string(),
                    ));
                }
            }
            "plan" => {
                if let Some(entries) = u["entries"].as_array() {
                    self.plan = entries
                        .iter()
                        .filter_map(|e| {
                            Some(PlanStep {
                                content: e["content"].as_str()?.to_string(),
                                status: e["status"].as_str().unwrap_or("pending").to_string(),
                            })
                        })
                        .collect();
                }
            }
            "usage_update" => {
                self.usage.used = u["used"].as_u64().unwrap_or(self.usage.used);
                self.usage.size = u["size"].as_u64().unwrap_or(self.usage.size);
                let m = &u["_meta"];
                if let Some(v) = m["cognition.ai/inputTokens"].as_u64() {
                    self.usage.input_tokens = v;
                }
                if let Some(v) = m["cognition.ai/outputTokens"].as_u64() {
                    self.usage.output_tokens = v;
                }
                if let Some(v) = m["cognition.ai/cachedWriteTokens"].as_u64() {
                    self.usage.cached_tokens = v;
                }
                if let Some(v) = m["cognition.ai/totalCreditCost"].as_f64() {
                    self.usage.total_credits = v;
                }
                if let Some(v) = m["cognition.ai/totalAcuCost"].as_f64() {
                    self.usage.total_acus = v;
                }
            }
            "available_commands_update" => {
                if let Some(cmds) = u["availableCommands"].as_array() {
                    self.commands = parse_available_commands(cmds);
                }
            }
            "current_mode_update" => {
                if let Some(m) = u["currentModeId"].as_str() {
                    self.current_mode = m.to_string();
                }
            }
            "config_option_update" => {
                self.apply_config(parse_config_options(&u["configOptions"]));
            }
            _ => {}
        }
    }

    /// Who the user is talking to, for labels.
    pub fn agent_name(&self) -> &'static str {
        if self.is_aicore {
            "aicore"
        } else if self.is_cloud {
            "Devin Cloud"
        } else {
            "Devin"
        }
    }

    pub fn answer(&mut self, option: Option<&str>) -> Value {
        let msg = self.permissions.remove(0);
        let outcome = match option {
            Some(id) => json!({ "outcome": "selected", "optionId": id }),
            None => json!({ "outcome": "cancelled" }),
        };
        json!({ "id": msg["id"], "result": { "outcome": outcome } })
    }
}

#[cfg(test)]
mod aicore_tests {
    use super::*;
    use crate::byom::AicorePrefs;
    use std::time::Duration;

    /// Pump transport events through `Chat::handle` like `poll_background` does, until `done`.
    fn drive(
        t: &Transport,
        chat: &mut Chat,
        folder: &Path,
        deny: bool,
        done: impl Fn(&Chat) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(180);
        while !done(chat) {
            assert!(
                Instant::now() < deadline,
                "timed out; items: {:?}",
                chat.items
            );
            let Ok(ev) = t.events.recv_timeout(Duration::from_millis(200)) else {
                continue;
            };
            for reply in chat
                .handle(ev.expect("transport error"), folder)
                .expect("chat error")
            {
                t.send(reply);
            }
            while deny && !chat.permissions.is_empty() {
                t.send(chat.answer(Some("reject_once")));
            }
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("devin-rust-aicore-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Keep test transcripts out of the user's real session list.
        unsafe {
            std::env::set_var(
                "AICORE_HOME",
                std::env::temp_dir().join("devin-rust-aicore-home"),
            )
        };
        dir
    }

    #[test]
    fn handshake_and_failed_prompt_keep_session_alive() {
        let folder = scratch("offline");
        let prefs = AicorePrefs {
            base_url: "http://127.0.0.1:9".into(),
            model: "m".into(),
            ..Default::default()
        };
        let t = Transport::aicore(Context::default(), prefs.agent_config());
        let mut chat = Chat::new(
            None,
            "t".into(),
            false,
            "hello".into(),
            vec![],
            "ask".into(),
            "m".into(),
        );
        chat.is_aicore = true;
        drive(&t, &mut chat, &folder, true, |c| c.connected && !c.waiting);
        assert!(chat.id.is_some());
        assert_eq!(
            chat.config_modes.len(),
            4,
            "aicore advertises its permission modes"
        );
        assert!(
            matches!(chat.items.last(), Some(ChatItem::Notice(n)) if n.starts_with("Error:")),
            "{:?}",
            chat.items
        );
        // Still connected: a mode change round-trips through set_config_option.
        t.send(chat.set_config("mode", "read-only").unwrap());
        drive(&t, &mut chat, &folder, true, |c| {
            c.current_mode == "read-only"
        });
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    #[ignore = "needs a model gateway: set AICORE_TEST_BASE_URL and AICORE_TEST_MODEL"]
    fn live_turn_with_tool_and_denied_command() {
        let (Ok(base), Ok(model)) = (
            std::env::var("AICORE_TEST_BASE_URL"),
            std::env::var("AICORE_TEST_MODEL"),
        ) else {
            return;
        };
        let folder = scratch("live");
        std::fs::write(folder.join("notes.txt"), "alpha\nbeta\n").unwrap();
        let prefs = AicorePrefs {
            base_url: base,
            model: model.clone(),
            mode: "ask".into(),
            ..Default::default()
        };
        let t = Transport::aicore(Context::default(), prefs.agent_config());
        let prompt = "Read notes.txt with read_file, then try `type notes.txt` with run_command, then tell me the second line.";
        let mut chat = Chat::new(
            None,
            "t".into(),
            false,
            prompt.into(),
            vec![],
            "ask".into(),
            model,
        );
        chat.is_aicore = true;
        drive(&t, &mut chat, &folder, true, |c| c.connected && !c.waiting);
        let tools: Vec<&ToolCallState> = chat
            .items
            .iter()
            .filter_map(|i| {
                if let ChatItem::Tool(t) = i {
                    Some(t)
                } else {
                    None
                }
            })
            .collect();
        assert!(
            tools
                .iter()
                .any(|t| t.kind == "read" && t.status == "completed"),
            "{tools:?}"
        );
        assert!(
            tools
                .iter()
                .any(|t| t.kind == "execute" && t.status == "failed"),
            "denied command shows as failed: {tools:?}"
        );
        let answer = chat
            .items
            .iter()
            .filter_map(|i| {
                if let ChatItem::Assistant(a) = i {
                    Some(a.as_str())
                } else {
                    None
                }
            })
            .collect::<String>();
        assert!(answer.contains("beta"), "{answer}");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires installed Windows Devin binary"]
    fn installed_devin_hub_syncs_real_sessions() {
        let mut hub = Hub::default();
        let cwd = std::env::current_dir().unwrap();
        hub.start(Context::default(), &cwd);
        let deadline = Instant::now() + std::time::Duration::from_secs(12);
        while Instant::now() < deadline {
            hub.poll();
            if hub.ready && !hub.loading && !hub.modes.is_empty() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(hub.ready, "Hub did not initialize: {}", hub.last_error);
        assert!(!hub.modes.is_empty(), "No modes returned");
        assert!(!hub.sessions.is_empty(), "No real sessions returned");
    }

    #[test]
    fn parses_auth_and_models() {
        let raw = "Logged in (via Devin).\nUser:\n  Name: Alice\n  Email: a@b.com\nAccount:\n  Tier: Devin Free\n  Plan: Free\n  Allowed models: 1402 explicitly allowed\n";
        let info = parse_auth_status(raw);
        assert!(info.logged_in);
        assert_eq!(info.name, "Alice");
        assert_eq!(info.tier, "Devin Free");
        assert_eq!(info.allowed_models, "1402 explicitly allowed");

        let mraw = "Available models (2 families)\n\nSWE-2 Flash (swe-2-flash)\n  swe-2-flash-medium  SWE-2 Flash Medium  [$0.1 / 1M Input]\n";
        let models = parse_models_list(mraw);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "swe-2-flash-medium");
        assert_eq!(models[0].family, "SWE-2 Flash");
    }

    #[test]
    fn new_session_stream_thought_tools_usage_and_followup() {
        let mut chat = Chat {
            pending: "fix tests".into(),
            ..Default::default()
        };
        let dir = Path::new("C:/code");
        let new = chat.handle(json!({"id":1,"result":{}}), dir).unwrap();
        assert_eq!(new[0]["method"], "session/new");
        let reqs = chat
            .handle(json!({"id":2,"result":{"sessionId":"abc"}}), dir)
            .unwrap();
        assert_eq!(reqs[0]["params"]["prompt"][0]["text"], "fix tests");
        let prompt_id = reqs[0]["id"].as_u64().unwrap();

        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","content":{"text":"thinking..."}}}}),
            dir,
        )
        .unwrap();
        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Run cargo test","rawInput":{"cmd":"cargo test"}}}}),
            dir,
        )
        .unwrap();
        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"ok"}}}),
            dir,
        )
        .unwrap();
        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":5000,"size":200000,"_meta":{"cognition.ai/totalAcuCost":0.12}}}}),
            dir,
        )
        .unwrap();
        for part in ["hello", " world"] {
            chat.handle(
                json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":part}}}}),
                dir,
            )
            .unwrap();
        }
        assert_eq!(chat.usage.used, 5000);
        assert!((chat.usage.total_acus - 0.12).abs() < 1e-6);
        assert!(matches!(&chat.items[1], ChatItem::Thought { text, .. } if text == "thinking..."));
        assert!(
            matches!(&chat.items[2], ChatItem::Tool(t) if t.status == "completed" && t.output == "ok")
        );
        assert!(matches!(&chat.items[3], ChatItem::Assistant(s) if s == "hello world"));

        assert!(
            chat.handle(
                json!({"id":"perm","method":"session/request_permission","params":{}}),
                dir
            )
            .unwrap()
            .is_empty()
        );
        let reply = chat.answer(Some("once"));
        assert_eq!(reply["id"], "perm");
        assert_eq!(reply["result"]["outcome"]["optionId"], "once");

        chat.handle(
            json!({"id": prompt_id, "result":{"stopReason":"end_turn"}}),
            dir,
        )
        .unwrap();
        assert!(!chat.waiting);
        assert_eq!(
            chat.prompt("continue".into(), &[])["params"]["sessionId"],
            "abc"
        );
    }

    #[test]
    fn reopen_does_not_resubmit() {
        let mut chat = Chat {
            id: Some("abc".into()),
            ..Default::default()
        };
        let dir = Path::new("C:/code");
        assert_eq!(
            chat.handle(json!({"id":1}), dir).unwrap()[0]["method"],
            "session/load"
        );
        assert!(
            chat.handle(json!({"id":2,"result":{}}), dir)
                .unwrap()
                .is_empty()
        );
        assert!(chat.connected && !chat.waiting);
    }

    #[test]
    fn cloud_reconnect_reattaches_without_duplicate_items() {
        let mut chat = Chat::new(
            Some("devin-1".into()),
            "Cloud task".into(),
            true,
            String::new(),
            vec![],
            "accept-edits".into(),
            String::new(),
        );
        let dir = Path::new("C:/code");
        let load = chat.handle(json!({"id":1,"result":{}}), dir).unwrap();
        assert_eq!(load[0]["method"], "session/load");
        assert_eq!(load[0]["params"]["cwd"], "/");
        chat.handle(json!({"id":2,"result":{}}), dir).unwrap();
        chat.items.push(ChatItem::Assistant("first".into()));

        chat.handle(
            json!({"method":"_devin_rust/reconnecting","params":{"attempt":1,"delaySecs":1}}),
            dir,
        )
        .unwrap();
        assert!(!chat.connected);
        assert!(chat.reconnecting.is_some());

        let reload = chat.handle(json!({"id":1,"result":{}}), dir).unwrap();
        assert_eq!(reload[0]["method"], "session/load");
        assert!(chat.items.is_empty());
        chat.handle(json!({"id":2,"result":{}}), dir).unwrap();
        assert!(chat.connected);
        assert!(chat.reconnecting.is_none());
    }
}
