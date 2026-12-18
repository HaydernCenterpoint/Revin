use super::{
    ConfigChoice, SlashCommand, Transport, config::parse_config_options, devin_cmd, init_request,
};
use eframe::egui::Context;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};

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
}
