use super::config::{ConfigChoice, ParsedConfig, parse_config_options};
use serde_json::{Value, json};
use std::{io, path::Path};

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
                self.items.push(ChatItem::Notice(detail.to_string()));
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
                if !self.desired_speed.is_empty() && self.desired_speed != self.current_speed {
                    let target = if self.config_speeds.is_empty()
                        || self
                            .config_speeds
                            .iter()
                            .any(|s| s.value == self.desired_speed)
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
mod tests {
    use super::*;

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
