//! Agent Client Protocol (ACP) agent on top of the engine.
//!
//! Transport-neutral: messages arrive on a channel and leave through a callback,
//! so the same agent runs over stdio (`aicore acp`) or in-process inside a GUI.

use crate::engine::{default_system_prompt, Host, Session, SessionConfig};
use crate::events::{CoreEvent, PermissionRequest};
use crate::mcp::{self, McpServerConfig};
use crate::message::{Block, Message, Role, StopReason};
use crate::permission::{Decision, PermissionMode};
use crate::provider::{self, Provider, ProviderConfig};
use crate::store;
use crate::tools::ToolRegistry;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const PROTOCOL_VERSION: u64 = 1;

pub type ProviderFactory = Arc<dyn Fn() -> Box<dyn Provider> + Send + Sync>;
pub type Outbox = Arc<dyn Fn(Value) + Send + Sync>;

#[derive(Clone)]
pub struct AgentConfig {
    pub make_provider: ProviderFactory,
    pub model: String,
    /// Extra models offered in the client's model picker.
    pub models: Vec<String>,
    pub mode: PermissionMode,
    pub max_tokens: u32,
    pub max_iterations: u32,
    pub system: Option<String>,
    pub mcp_config: Option<PathBuf>,
    pub tools: bool,
}

impl AgentConfig {
    pub fn new(provider: ProviderConfig, model: impl Into<String>) -> Self {
        AgentConfig {
            make_provider: Arc::new(move || provider::build(provider.clone())),
            model: model.into(),
            models: Vec::new(),
            mode: PermissionMode::Ask,
            max_tokens: 8192,
            max_iterations: 40,
            system: None,
            mcp_config: None,
            tools: true,
        }
    }
}

struct Settings {
    model: String,
    mode: PermissionMode,
}

struct Slot {
    session: Mutex<Session>,
    settings: Mutex<Settings>,
    cancel: Arc<AtomicBool>,
    busy: AtomicBool,
}

struct Shared {
    out: Outbox,
    pending: Mutex<HashMap<u64, Sender<Value>>>,
    next_id: AtomicU64,
}

impl Shared {
    fn send(&self, mut v: Value) {
        v["jsonrpc"] = json!("2.0");
        (self.out)(v);
    }
    fn respond(&self, id: &Value, result: Value) {
        self.send(json!({"id": id, "result": result}));
    }
    fn fail(&self, id: &Value, code: i64, message: impl Into<String>) {
        self.send(json!({"id": id, "error": {"code": code, "message": message.into()}}));
    }
    fn update(&self, sid: &str, update: Value) {
        self.send(json!({"method": "session/update", "params": {"sessionId": sid, "update": update}}));
    }
    fn request(&self, method: &str, params: Value) -> (u64, Receiver<Value>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.send(json!({"id": id, "method": method, "params": params}));
        (id, rx)
    }
}

fn text_chunk(kind: &str, text: &str) -> Value {
    json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}})
}

/// Serve ACP until `incoming` closes.
pub fn run(cfg: AgentConfig, incoming: Receiver<Value>, out: Outbox) {
    let shared = Arc::new(Shared { out, pending: Mutex::default(), next_id: AtomicU64::new(1000) });
    let mut sessions: HashMap<String, Arc<Slot>> = HashMap::new();
    for msg in incoming {
        let id = msg.get("id").cloned().filter(|v| !v.is_null());
        let Some(method) = msg["method"].as_str().map(String::from) else {
            if let Some(n) = id.as_ref().and_then(Value::as_u64) {
                if let Some(tx) = shared.pending.lock().unwrap().remove(&n) {
                    let _ = tx.send(msg);
                }
            }
            continue;
        };
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        let sid = params["sessionId"].as_str().unwrap_or_default().to_string();
        match (method.as_str(), id) {
            ("initialize", Some(id)) => shared.respond(
                &id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "agentCapabilities": {
                        "loadSession": true,
                        "promptCapabilities": {"image": false, "audio": false, "embeddedContext": true},
                        "mcpCapabilities": {"http": false, "sse": false},
                        "sessionCapabilities": {"additionalDirectories": {}}
                    },
                    "authMethods": [],
                    "agentInfo": {"name": "aicore", "title": "aicore", "version": env!("CARGO_PKG_VERSION")}
                }),
            ),
            ("authenticate", Some(id)) => shared.respond(&id, json!({})),
            ("session/new", Some(id)) => {
                let cwd = workspace_from(&params);
                let (session, warnings) = build_session(&cfg, cwd, more_from(&params), &params["mcpServers"]);
                let sid = session.id.clone();
                let slot = Arc::new(slot_for(session, &cfg));
                let mut state = session_state(&slot, &cfg);
                state["sessionId"] = json!(sid);
                shared.respond(&id, state);
                for w in warnings {
                    shared.update(&sid, text_chunk("agent_message_chunk", &format!("⚠ {w}\n")));
                }
                sessions.insert(sid, slot);
            }
            ("session/load", Some(id)) => {
                if sessions.get(&sid).is_some_and(|s| s.busy.load(Ordering::Relaxed)) {
                    shared.fail(&id, -32000, "session is busy");
                    continue;
                }
                match store::load(&sid) {
                    Ok(t) => {
                        let cwd = workspace_from(&params);
                        let cwd = if params["cwd"].as_str().is_some() { cwd } else { PathBuf::from(&t.workspace) };
                        let (mut session, warnings) = build_session(&cfg, cwd, more_from(&params), &params["mcpServers"]);
                        let model = if t.model.is_empty() { cfg.model.clone() } else { t.model.clone() };
                        session.resume(t);
                        session.cfg.model = model.clone();
                        replay(&shared, &sid, &session.messages);
                        let slot = Arc::new(slot_for(session, &cfg));
                        slot.settings.lock().unwrap().model = model;
                        shared.respond(&id, session_state(&slot, &cfg));
                        for w in warnings {
                            shared.update(&sid, text_chunk("agent_message_chunk", &format!("⚠ {w}\n")));
                        }
                        sessions.insert(sid, slot);
                    }
                    Err(e) => shared.fail(&id, -32002, format!("cannot load session {sid}: {e}")),
                }
            }
            ("session/prompt", Some(id)) => {
                let Some(slot) = sessions.get(&sid).cloned() else {
                    shared.fail(&id, -32602, format!("unknown session {sid}"));
                    continue;
                };
                if slot.busy.swap(true, Ordering::SeqCst) {
                    shared.fail(&id, -32000, "a prompt is already running in this session");
                    continue;
                }
                let text = prompt_text(&params["prompt"]);
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let mut session = slot.session.lock().unwrap();
                    {
                        let st = slot.settings.lock().unwrap();
                        session.cfg.model = st.model.clone();
                        session.gate.mode = st.mode;
                    }
                    let mut host = AcpHost {
                        shared: &shared,
                        sid: &sid,
                        cancel: slot.cancel.clone(),
                        workspace: session.cfg.workspace.clone(),
                        more: session.cfg.more.clone(),
                        calls: HashMap::new(),
                    };
                    let result = session.send(&text, &mut host);
                    drop(session);
                    slot.busy.store(false, Ordering::SeqCst);
                    match result {
                        Ok(stop) => shared.respond(&id, json!({"stopReason": acp_stop_reason(stop)})),
                        Err(e) => shared.fail(&id, -32603, e.0),
                    }
                });
            }
            ("session/cancel", None) => {
                if let Some(slot) = sessions.get(&sid) {
                    slot.cancel.store(true, Ordering::Relaxed);
                }
            }
            ("session/set_mode", Some(id)) => match (sessions.get(&sid), params["modeId"].as_str().and_then(PermissionMode::parse)) {
                (Some(slot), Some(mode)) => {
                    slot.settings.lock().unwrap().mode = mode;
                    shared.respond(&id, json!({}));
                    shared.update(&sid, json!({"sessionUpdate": "current_mode_update", "currentModeId": mode.id()}));
                }
                (None, _) => shared.fail(&id, -32602, format!("unknown session {sid}")),
                (_, None) => shared.fail(&id, -32602, "unknown mode"),
            },
            ("session/set_model", Some(id)) => match (sessions.get(&sid), params["modelId"].as_str()) {
                (Some(slot), Some(m)) if !m.is_empty() => {
                    slot.settings.lock().unwrap().model = m.to_string();
                    shared.respond(&id, json!({}));
                }
                _ => shared.fail(&id, -32602, "unknown session or model"),
            },
            ("session/set_config_option", Some(id)) => {
                let Some(slot) = sessions.get(&sid) else {
                    shared.fail(&id, -32602, format!("unknown session {sid}"));
                    continue;
                };
                let value = params["value"].as_str().unwrap_or_default();
                match params["configId"].as_str().unwrap_or_default() {
                    "mode" => {
                        // Unknown values (e.g. another agent's mode ids) are ignored; the
                        // returned options tell the client what is actually selected.
                        if let Some(m) = PermissionMode::parse(value) {
                            slot.settings.lock().unwrap().mode = m;
                        }
                    }
                    "model" if !value.is_empty() => slot.settings.lock().unwrap().model = value.to_string(),
                    _ => {}
                }
                shared.respond(&id, json!({"configOptions": config_options(slot, &cfg)}));
            }
            (_, Some(id)) => shared.fail(&id, -32601, format!("method not found: {method}")),
            _ => {}
        }
    }
    for slot in sessions.values() {
        slot.cancel.store(true, Ordering::Relaxed);
    }
}

fn more_from(params: &Value) -> Vec<PathBuf> {
    let list = params["additionalDirectories"].as_array().into_iter().flatten();
    list.filter_map(|dir| dir.as_str().map(PathBuf::from)).filter(|dir| dir.is_absolute() && dir.is_dir()).collect()
}

fn workspace_from(params: &Value) -> PathBuf {
    params["cwd"]
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn slot_for(session: Session, cfg: &AgentConfig) -> Slot {
    let cancel = session.cancel_handle();
    let settings = Settings { model: session.cfg.model.clone(), mode: cfg.mode };
    Slot { session: Mutex::new(session), settings: Mutex::new(settings), cancel, busy: AtomicBool::new(false) }
}

fn build_session(cfg: &AgentConfig, cwd: PathBuf, more: Vec<PathBuf>, acp_servers: &Value) -> (Session, Vec<String>) {
    let mut warnings = Vec::new();
    let mut tools = if cfg.tools { ToolRegistry::with_builtins() } else { ToolRegistry::default() };
    let mut live = Vec::new();
    if cfg.tools {
        let mut servers: BTreeMap<String, McpServerConfig> = BTreeMap::new();
        if let Some(p) = &cfg.mcp_config {
            match mcp::load_config(p) {
                Ok(m) => servers.extend(m),
                Err(e) => warnings.push(format!("MCP config: {e}")),
            }
        }
        for s in acp_servers.as_array().into_iter().flatten() {
            let (Some(name), Some(command)) = (s["name"].as_str(), s["command"].as_str()) else { continue };
            let env = s["env"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| Some((e["name"].as_str()?.to_string(), e["value"].as_str()?.to_string())))
                .collect();
            let args = s["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
            servers.insert(name.to_string(), McpServerConfig { command: Some(command.to_string()), args, env, disabled: false });
        }
        if !servers.is_empty() {
            let (servers_live, mcp_tools, reports) = mcp::start_all(&servers, &cwd, &store::data_dir().join("logs"));
            for r in reports {
                if let Err(e) = r.result {
                    warnings.push(format!("MCP server `{}` failed: {e}", r.server));
                }
            }
            for t in mcp_tools {
                tools.add(t);
            }
            live = servers_live;
        }
    }
    let mut system = cfg.system.clone().unwrap_or_else(|| default_system_prompt(&cwd));
    if !more.is_empty() {
        let list: Vec<String> = more.iter().map(|dir| dir.display().to_string()).collect();
        system.push_str(&format!("\nThe workspace has more folders. Use whole paths for them: {}", list.join(", ")));
    }
    let scfg = SessionConfig {
        model: cfg.model.clone(),
        system,
        max_tokens: cfg.max_tokens,
        max_iterations: cfg.max_iterations.max(1),
        workspace: cwd,
        more,
    };
    let mut session = Session::new((cfg.make_provider)(), scfg, tools, cfg.mode);
    session.attach_mcp(live);
    (session, warnings)
}

fn config_options(slot: &Slot, cfg: &AgentConfig) -> Value {
    let st = slot.settings.lock().unwrap();
    let mut models: Vec<String> = Vec::new();
    for m in std::iter::once(&cfg.model).chain(&cfg.models).chain(std::iter::once(&st.model)) {
        if !m.is_empty() && !models.contains(m) {
            models.push(m.clone());
        }
    }
    json!([
        {
            "id": "mode", "name": "Mode", "type": "select", "currentValue": st.mode.id(),
            "options": PermissionMode::ALL.iter().map(|m| json!({"value": m.id(), "name": m.label(), "description": m.description()})).collect::<Vec<_>>()
        },
        {
            "id": "model", "name": "Model", "type": "select", "currentValue": st.model,
            "options": models.iter().map(|m| json!({"value": m, "name": m})).collect::<Vec<_>>()
        }
    ])
}

fn session_state(slot: &Slot, cfg: &AgentConfig) -> Value {
    let mode = slot.settings.lock().unwrap().mode;
    json!({
        "modes": {
            "currentModeId": mode.id(),
            "availableModes": PermissionMode::ALL.iter().map(|m| json!({"id": m.id(), "name": m.label(), "description": m.description()})).collect::<Vec<_>>()
        },
        "configOptions": config_options(slot, cfg)
    })
}

fn prompt_text(blocks: &Value) -> String {
    let mut out = String::new();
    for b in blocks.as_array().into_iter().flatten() {
        let piece = match b["type"].as_str().unwrap_or("") {
            "text" => b["text"].as_str().unwrap_or_default().to_string(),
            "resource" => {
                let r = &b["resource"];
                match r["text"].as_str() {
                    Some(t) => format!("<file uri=\"{}\">\n{t}\n</file>", r["uri"].as_str().unwrap_or("")),
                    None => format!("[attached resource {}]", r["uri"].as_str().unwrap_or("?")),
                }
            }
            "resource_link" => format!("[file: {}]", b["uri"].as_str().unwrap_or("?")),
            "image" | "audio" => format!("[{} attachment omitted: not supported]", b["type"].as_str().unwrap_or("")),
            _ => continue,
        };
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&piece);
    }
    out
}

fn acp_stop_reason(s: StopReason) -> &'static str {
    match s {
        StopReason::MaxTokens => "max_tokens",
        StopReason::MaxIterations => "max_turn_requests",
        StopReason::Refusal => "refusal",
        StopReason::Cancelled => "cancelled",
        _ => "end_turn",
    }
}

/// Human title, ACP tool kind and file locations for a tool call.
fn describe(name: &str, input: &Value, ws: &Path) -> (String, &'static str, Vec<Value>) {
    let path = input["path"].as_str();
    let loc = |p: Option<&str>| p.map(|p| vec![json!({"path": ws.join(p)})]).unwrap_or_default();
    let shown = path.unwrap_or("file");
    match name {
        "read_file" => (format!("Read {shown}"), "read", loc(path)),
        "list_dir" => (format!("List {}", path.unwrap_or(".")), "search", loc(path.or(Some(".")))),
        "write_file" => (format!("Write {shown}"), "edit", loc(path)),
        "edit_file" => (format!("Edit {shown}"), "edit", loc(path)),
        "run_command" => {
            let cmd: String = input["command"].as_str().unwrap_or_default().chars().take(80).collect();
            (format!("Run `{cmd}`"), "execute", Vec::new())
        }
        n if n.starts_with("mcp__") => {
            let rest = &n[5..];
            let (server, tool) = rest.split_once("__").unwrap_or(("mcp", rest));
            (format!("{server}: {tool}"), "other", Vec::new())
        }
        _ => (name.to_string(), "other", Vec::new()),
    }
}

struct PendingCall {
    name: String,
    input: Value,
    before: Option<String>,
}

struct AcpHost<'a> {
    shared: &'a Shared,
    sid: &'a str,
    cancel: Arc<AtomicBool>,
    workspace: PathBuf,
    more: Vec<PathBuf>,
    calls: HashMap<String, PendingCall>,
}

impl AcpHost<'_> {
    fn diff(&self, call: &PendingCall) -> Option<Value> {
        let path = self.workspace.join(call.input["path"].as_str()?);
        match call.name.as_str() {
            "edit_file" => Some(json!({
                "type": "diff", "path": path,
                "oldText": call.input["old_string"], "newText": call.input["new_string"]
            })),
            "write_file" => Some(json!({
                "type": "diff", "path": path,
                "oldText": call.before.clone().map(Value::from).unwrap_or(Value::Null),
                "newText": call.input["content"]
            })),
            _ => None,
        }
    }
}

impl Host for AcpHost<'_> {
    fn emit(&mut self, ev: CoreEvent) {
        match ev {
            CoreEvent::TextDelta { text } => self.shared.update(self.sid, text_chunk("agent_message_chunk", &text)),
            CoreEvent::ThinkingDelta { text } => self.shared.update(self.sid, text_chunk("agent_thought_chunk", &text)),
            CoreEvent::ToolCall { id, name, input } => {
                let (title, kind, locations) = describe(&name, &input, &self.workspace);
                let before = (name == "write_file")
                    .then(|| input["path"].as_str())
                    .flatten()
                    .and_then(|p| crate::tools::resolve_among(&self.workspace, &self.more, p).ok())
                    .filter(|p| std::fs::metadata(p).map(|m| m.len() < 200_000).unwrap_or(false))
                    .and_then(|p| std::fs::read_to_string(p).ok());
                self.shared.update(
                    self.sid,
                    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": kind,
                           "status": "in_progress", "rawInput": input, "locations": locations}),
                );
                self.calls.insert(id, PendingCall { name, input, before });
            }
            CoreEvent::ToolResult { id, content, is_error, .. } => {
                let mut items = Vec::new();
                if let Some(call) = self.calls.remove(&id) {
                    if !is_error {
                        items.extend(self.diff(&call));
                    }
                }
                items.push(json!({"type": "content", "content": {"type": "text", "text": content}}));
                self.shared.update(
                    self.sid,
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": id,
                           "status": if is_error { "failed" } else { "completed" }, "content": items}),
                );
            }
            // Failures and limits are reported through the prompt response.
            _ => {}
        }
    }

    fn approve(&mut self, req: &PermissionRequest) -> Decision {
        let (title, kind, locations) = describe(&req.tool, &req.input, &self.workspace);
        let always = if req.tool == "run_command" { "Always allow this command" } else { "Always allow this tool" };
        let (rid, rx) = self.shared.request(
            "session/request_permission",
            json!({
                "sessionId": self.sid,
                "toolCall": {"toolCallId": req.id, "title": title, "kind": kind, "status": "pending",
                             "rawInput": req.input, "locations": locations},
                "options": [
                    {"optionId": "allow_once", "name": "Allow", "kind": "allow_once"},
                    {"optionId": "allow_always", "name": always, "kind": "allow_always"},
                    {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"}
                ]
            }),
        );
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(resp) => {
                    let outcome = &resp["result"]["outcome"];
                    return match (outcome["outcome"].as_str(), outcome["optionId"].as_str()) {
                        (Some("selected"), Some("allow_once")) => Decision::Allow,
                        (Some("selected"), Some("allow_always")) => Decision::AllowAlways,
                        (Some("selected"), _) => Decision::Deny("rejected by the user".into()),
                        (Some("cancelled"), _) => Decision::Deny("the user cancelled this request".into()),
                        _ => Decision::Deny(resp["error"]["message"].as_str().unwrap_or("no valid answer").to_string()),
                    };
                }
                Err(RecvTimeoutError::Timeout) if self.cancel.load(Ordering::Relaxed) => {
                    self.shared.pending.lock().unwrap().remove(&rid);
                    return Decision::Deny("turn cancelled".into());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Decision::Deny("client disconnected".into()),
            }
        }
    }
}

/// Re-send a saved transcript as session updates (for `session/load`).
fn replay(shared: &Shared, sid: &str, messages: &[Message]) {
    let ws = PathBuf::new();
    for m in messages {
        for b in &m.content {
            match (m.role, b) {
                (Role::User, Block::Text { text }) => shared.update(sid, text_chunk("user_message_chunk", text)),
                (Role::Assistant, Block::Text { text }) => shared.update(sid, text_chunk("agent_message_chunk", text)),
                (Role::Assistant, Block::Thinking { thinking, .. }) if !thinking.is_empty() => {
                    shared.update(sid, text_chunk("agent_thought_chunk", thinking))
                }
                (Role::Assistant, Block::ToolUse { id, name, input }) => {
                    let (title, kind, _) = describe(name, input, &ws);
                    shared.update(
                        sid,
                        json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": kind,
                               "status": "in_progress", "rawInput": input}),
                    );
                }
                (Role::User, Block::ToolResult { tool_use_id, content, is_error }) => shared.update(
                    sid,
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": tool_use_id,
                           "status": if *is_error { "failed" } else { "completed" },
                           "content": [{"type": "content", "content": {"type": "text", "text": content}}]}),
                ),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Usage;
    use crate::provider::{ChatRequest, StreamEvent, Turn};

    struct Scripted(Mutex<Vec<Turn>>);
    impl Provider for Scripted {
        fn name(&self) -> &'static str {
            "scripted"
        }
        fn stream(&self, _: &ChatRequest, _: &AtomicBool, on: &mut dyn FnMut(StreamEvent)) -> crate::Result<Turn> {
            let t = self.0.lock().unwrap().remove(0);
            for b in &t.content {
                if let Block::Text { text } = b {
                    on(StreamEvent::Text(text));
                }
            }
            Ok(t)
        }
        fn list_models(&self) -> crate::Result<Vec<String>> {
            Ok(vec![])
        }
    }

    fn start(turns: Vec<Turn>) -> (Sender<Value>, Receiver<Value>) {
        std::env::set_var("AICORE_HOME", std::env::temp_dir().join("aicore-acp-tests"));
        let turns = Arc::new(Mutex::new(Some(turns)));
        let mut cfg = AgentConfig::new(
            ProviderConfig { kind: provider::ProviderKind::Anthropic, base_url: "http://unused".into(), api_key: None },
            "test-model",
        );
        cfg.make_provider = Arc::new(move || Box::new(Scripted(Mutex::new(turns.lock().unwrap().take().unwrap_or_default()))));
        let (to_agent, incoming) = channel();
        let (tx, from_agent) = channel();
        let tx = Mutex::new(tx);
        std::thread::spawn(move || run(cfg, incoming, Arc::new(move |v| tx.lock().unwrap().send(v).unwrap())));
        (to_agent, from_agent)
    }

    fn recv_until(rx: &Receiver<Value>, pred: impl Fn(&Value) -> bool, log: &mut Vec<Value>) -> Value {
        loop {
            let v = rx.recv_timeout(Duration::from_secs(10)).expect("agent went quiet");
            log.push(v.clone());
            if pred(&v) {
                return v;
            }
        }
    }

    #[test]
    fn full_turn_with_permission_and_diff() {
        let ws = std::env::temp_dir().join(format!("aicore-acp-ws-{}", std::process::id()));
        std::fs::create_dir_all(&ws).unwrap();
        let turns = vec![
            Turn {
                content: vec![Block::ToolUse { id: "t1".into(), name: "write_file".into(), input: json!({"path": "out.txt", "content": "hi"}) }],
                stop: StopReason::ToolUse,
                usage: Usage::default(),
            },
            Turn { content: vec![Block::Text { text: "Wrote it.".into() }], stop: StopReason::EndTurn, usage: Usage::default() },
        ];
        let (tx, rx) = start(turns);
        let mut log = vec![];
        tx.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}})).unwrap();
        let init = recv_until(&rx, |v| v["id"] == 1, &mut log);
        assert_eq!(init["result"]["agentCapabilities"]["loadSession"], true);

        tx.send(json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd": ws, "mcpServers": []}})).unwrap();
        let created = recv_until(&rx, |v| v["id"] == 2, &mut log);
        let sid = created["result"]["sessionId"].as_str().unwrap().to_string();
        assert_eq!(created["result"]["configOptions"][1]["currentValue"], "test-model");

        tx.send(json!({"jsonrpc":"2.0","id":10,"method":"session/prompt","params":{"sessionId": sid, "prompt":[{"type":"text","text":"write"}]}})).unwrap();
        let ask = recv_until(&rx, |v| v["method"] == "session/request_permission", &mut log);
        assert_eq!(ask["params"]["toolCall"]["kind"], "edit");
        tx.send(json!({"jsonrpc":"2.0","id": ask["id"], "result":{"outcome":{"outcome":"selected","optionId":"allow_once"}}})).unwrap();

        let done = recv_until(&rx, |v| v["id"] == 10, &mut log);
        assert_eq!(done["result"]["stopReason"], "end_turn");
        assert_eq!(std::fs::read_to_string(ws.join("out.txt")).unwrap(), "hi");
        let update = log.iter().find(|v| v["params"]["update"]["sessionUpdate"] == "tool_call_update").unwrap();
        assert_eq!(update["params"]["update"]["content"][0]["type"], "diff");
        assert!(log.iter().any(|v| v["params"]["update"]["content"]["text"] == "Wrote it."));

        // The saved transcript can be loaded and is replayed as updates.
        tx.send(json!({"jsonrpc":"2.0","id":3,"method":"session/load","params":{"sessionId": sid, "cwd": ws, "mcpServers": []}})).unwrap();
        let mut replayed = vec![];
        let loaded = recv_until(&rx, |v| v["id"] == 3, &mut replayed);
        assert!(loaded.get("result").is_some(), "{loaded}");
        assert!(replayed.iter().any(|v| v["params"]["update"]["sessionUpdate"] == "user_message_chunk"));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn unknown_methods_and_sessions_are_errors() {
        let (tx, rx) = start(vec![]);
        let mut log = vec![];
        tx.send(json!({"jsonrpc":"2.0","id":5,"method":"nope"})).unwrap();
        assert_eq!(recv_until(&rx, |v| v["id"] == 5, &mut log)["error"]["code"], -32601);
        tx.send(json!({"jsonrpc":"2.0","id":6,"method":"session/prompt","params":{"sessionId":"missing","prompt":[]}})).unwrap();
        assert_eq!(recv_until(&rx, |v| v["id"] == 6, &mut log)["error"]["code"], -32602);
    }

    #[test]
    fn prompt_blocks_flatten_to_text() {
        let t = prompt_text(&json!([
            {"type":"text","text":"look"},
            {"type":"resource","resource":{"uri":"file:///a.rs","text":"fn main(){}"}}
        ]));
        assert!(t.starts_with("look\n\n<file uri=\"file:///a.rs\">"));
    }
}
