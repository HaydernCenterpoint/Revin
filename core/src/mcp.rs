//! Model Context Protocol client over stdio (newline-delimited JSON-RPC 2.0).
//! Reads the same `{"mcpServers": {...}}` shape as `claude_desktop_config.json`.

use crate::error::{CoreError, Result};
use crate::message::ToolSpec;
use crate::tools::{no_window, Risk, Tool, ToolCtx, ToolOutput};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const PROTOCOL_VERSION: &str = "2025-06-18";

#[derive(Debug, Clone, Deserialize)]
pub struct McpServerConfig {
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub disabled: bool,
}

pub fn load_config(path: &Path) -> Result<BTreeMap<String, McpServerConfig>> {
    let text = std::fs::read_to_string(path).map_err(|e| CoreError::new(format!("cannot read {}: {e}", path.display())))?;
    let v: Value = serde_json::from_str(&text)?;
    Ok(serde_json::from_value(v.get("mcpServers").cloned().unwrap_or(json!({})))?)
}

/// Where Claude Desktop keeps its config on this OS.
pub fn claude_desktop_config_path() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Claude").join("claude_desktop_config.json"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Claude/claude_desktop_config.json"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/Claude/claude_desktop_config.json"))
    }
}

type Pending = Arc<Mutex<HashMap<u64, Sender<std::result::Result<Value, String>>>>>;

pub struct McpServer {
    pub name: String,
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Pending,
    next_id: AtomicU64,
    child: Mutex<Child>,
    pub server_info: Value,
}

fn write_line(stdin: &Mutex<ChildStdin>, v: &Value) -> std::io::Result<()> {
    let mut s = stdin.lock().unwrap();
    let mut line = serde_json::to_vec(v)?;
    line.push(b'\n');
    s.write_all(&line)?;
    s.flush()
}

fn file_uri(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

impl McpServer {
    pub fn spawn(name: &str, cfg: &McpServerConfig, workspace: &Path, log_dir: &Path) -> Result<Arc<Self>> {
        let command = cfg.command.as_deref().ok_or_else(|| CoreError::new("only stdio servers (with `command`) are supported"))?;
        let build = |via_shell: bool| {
            let mut c = if via_shell {
                let mut c = Command::new("cmd.exe");
                c.arg("/C").arg(command).args(&cfg.args);
                c
            } else {
                let mut c = Command::new(command);
                c.args(&cfg.args);
                c
            };
            c.envs(&cfg.env).current_dir(workspace).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            no_window(&mut c);
            c
        };
        // On Windows `npx`, `uvx` etc. are .cmd shims that CreateProcess cannot start directly.
        let mut child = match build(false).spawn() {
            Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::NotFound => build(true).spawn(),
            r => r,
        }
        .map_err(|e| CoreError::new(format!("cannot start `{command}`: {e}")))?;

        let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let pending: Pending = Arc::default();

        let _ = std::fs::create_dir_all(log_dir);
        let log_path = log_dir.join(format!("mcp-server-{}.log", sanitize(name)));
        std::thread::spawn(move || {
            let mut log = std::fs::File::create(log_path).ok();
            for line in BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                if let Some(f) = log.as_mut() {
                    let _ = writeln!(f, "{line}");
                }
            }
        });

        let (p, w, ws) = (pending.clone(), stdin.clone(), workspace.to_path_buf());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
                let id = msg.get("id").cloned();
                if let Some(method) = msg["method"].as_str() {
                    // Server -> client request: answer the ones we support.
                    if let Some(id) = id {
                        let reply = match method {
                            "ping" => json!({"jsonrpc":"2.0","id":id,"result":{}}),
                            "roots/list" => json!({"jsonrpc":"2.0","id":id,"result":{"roots":[{"uri":file_uri(&ws),"name":"workspace"}]}}),
                            _ => json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"method not supported by client"}}),
                        };
                        let _ = write_line(&w, &reply);
                    }
                    continue;
                }
                if let Some(id) = id.and_then(|i| i.as_u64()) {
                    if let Some(tx) = p.lock().unwrap().remove(&id) {
                        let r = match msg.get("error") {
                            Some(e) => Err(e["message"].as_str().unwrap_or("error").to_string()),
                            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                        };
                        let _ = tx.send(r);
                    }
                }
            }
            // Server exited: fail everything still waiting.
            for (_, tx) in p.lock().unwrap().drain() {
                let _ = tx.send(Err("server exited".into()));
            }
        });

        let mut server =
            McpServer { name: name.to_string(), stdin, pending, next_id: AtomicU64::new(1), child: Mutex::new(child), server_info: Value::Null };
        let init = server.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"roots": {"listChanged": false}},
                "clientInfo": {"name": "aicore", "version": env!("CARGO_PKG_VERSION")}
            }),
            Duration::from_secs(60),
        )?;
        server.server_info = init;
        server.notify("notifications/initialized", json!({}))?;
        Ok(Arc::new(server))
    }

    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        write_line(&self.stdin, &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .map_err(|e| CoreError::new(format!("{}: write failed: {e}", self.name)))?;
        match rx.recv_timeout(timeout) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(CoreError::new(format!("{} {method}: {e}", self.name))),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                let _ = self.notify("notifications/cancelled", json!({"requestId": id, "reason": "timeout"}));
                Err(CoreError::new(format!("{} {method}: timed out", self.name)))
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<()> {
        Ok(write_line(&self.stdin, &json!({"jsonrpc":"2.0","method":method,"params":params}))?)
    }

    pub fn list_tools(&self) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let params = match &cursor {
                Some(c) => json!({"cursor": c}),
                None => json!({}),
            };
            let r = self.request("tools/list", params, Duration::from_secs(60))?;
            out.extend(r["tools"].as_array().cloned().unwrap_or_default());
            match r["nextCursor"].as_str() {
                Some(c) if !c.is_empty() => cursor = Some(c.to_string()),
                _ => return Ok(out),
            }
        }
    }

    pub fn call_tool(&self, name: &str, args: &Value) -> ToolOutput {
        match self.request("tools/call", json!({"name": name, "arguments": args}), Duration::from_secs(600)) {
            Ok(r) => ToolOutput { content: render_content(&r), is_error: r["isError"].as_bool().unwrap_or(false) },
            Err(e) => ToolOutput::err(e.0),
        }
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Flatten an MCP CallToolResult into text for the model.
pub fn render_content(r: &Value) -> String {
    let mut parts = Vec::new();
    for c in r["content"].as_array().into_iter().flatten() {
        match c["type"].as_str().unwrap_or("") {
            "text" => parts.push(c["text"].as_str().unwrap_or_default().to_string()),
            "image" | "audio" => parts.push(format!("[{} content: {}]", c["type"].as_str().unwrap_or(""), c["mimeType"].as_str().unwrap_or("?"))),
            "resource" => parts.push(
                c["resource"]["text"].as_str().map(String::from).unwrap_or_else(|| format!("[resource {}]", c["resource"]["uri"].as_str().unwrap_or("?"))),
            ),
            "resource_link" => parts.push(format!("[resource link {}]", c["uri"].as_str().unwrap_or("?"))),
            _ => parts.push(c.to_string()),
        }
    }
    if parts.is_empty() {
        if let Some(s) = r.get("structuredContent") {
            return s.to_string();
        }
    }
    parts.join("\n")
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

/// `mcp__<server>__<tool>` — the same namespacing Claude apps use, capped at 64 chars.
pub fn qualified_name(server: &str, tool: &str) -> String {
    let mut n = format!("mcp__{}__{}", sanitize(server), sanitize(tool));
    n.truncate(64);
    n
}

pub struct McpTool {
    server: Arc<McpServer>,
    remote_name: String,
    spec: ToolSpec,
    read_only: bool,
}

impl McpTool {
    pub fn from_listing(server: Arc<McpServer>, t: &Value) -> Option<Self> {
        let remote = t["name"].as_str()?.to_string();
        let mut schema = t.get("inputSchema").cloned().unwrap_or(json!({"type":"object"}));
        if schema.get("type").is_none() {
            schema["type"] = json!("object");
        }
        let spec = ToolSpec {
            name: qualified_name(&server.name, &remote),
            description: t["description"].as_str().unwrap_or("").chars().take(1024).collect(),
            input_schema: schema,
        };
        let read_only = t["annotations"]["readOnlyHint"].as_bool().unwrap_or(false);
        Some(McpTool { server, remote_name: remote, spec, read_only })
    }
}

impl Tool for McpTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }
    fn risk(&self, _: &Value) -> Risk {
        if self.read_only { Risk::Read } else { Risk::Execute }
    }
    fn call(&self, input: &Value, _: &ToolCtx) -> ToolOutput {
        self.server.call_tool(&self.remote_name, input)
    }
}

pub struct StartReport {
    pub server: String,
    pub result: std::result::Result<usize, String>,
}

/// Start every enabled server in parallel; returns live servers, their tools and per-server status.
pub fn start_all(
    configs: &BTreeMap<String, McpServerConfig>,
    workspace: &Path,
    log_dir: &Path,
) -> (Vec<Arc<McpServer>>, Vec<Arc<dyn Tool>>, Vec<StartReport>) {
    let handles: Vec<_> = configs
        .iter()
        .filter(|(_, c)| !c.disabled)
        .map(|(name, cfg)| {
            let (name, cfg, ws, logs) = (name.clone(), cfg.clone(), workspace.to_path_buf(), log_dir.to_path_buf());
            std::thread::spawn(move || {
                let r = McpServer::spawn(&name, &cfg, &ws, &logs).and_then(|s| {
                    let listing = s.list_tools()?;
                    Ok((s.clone(), listing.iter().filter_map(|t| McpTool::from_listing(s.clone(), t)).collect::<Vec<_>>()))
                });
                (name, r)
            })
        })
        .collect();
    let (mut servers, mut tools, mut reports) = (Vec::new(), Vec::<Arc<dyn Tool>>::new(), Vec::new());
    for h in handles {
        let Ok((name, r)) = h.join() else { continue };
        match r {
            Ok((s, ts)) => {
                reports.push(StartReport { server: name, result: Ok(ts.len()) });
                servers.push(s);
                tools.extend(ts.into_iter().map(|t| Arc::new(t) as Arc<dyn Tool>));
            }
            Err(e) => reports.push(StartReport { server: name, result: Err(e.0) }),
        }
    }
    (servers, tools, reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualifies_and_sanitizes_names() {
        assert_eq!(qualified_name("my server", "do.thing"), "mcp__my_server__do_thing");
        assert!(qualified_name(&"x".repeat(80), "y").len() <= 64);
    }

    #[test]
    fn renders_call_results() {
        let r = json!({"content":[{"type":"text","text":"a"},{"type":"image","mimeType":"image/png","data":"..."}]});
        assert_eq!(render_content(&r), "a\n[image content: image/png]");
        assert_eq!(render_content(&json!({"content":[],"structuredContent":{"k":1}})), "{\"k\":1}");
    }

    #[test]
    fn parses_claude_desktop_config_shape() {
        let dir = std::env::temp_dir().join(format!("aicore-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("c.json");
        std::fs::write(&p, r#"{"mcpServers":{"fs":{"command":"npx","args":["-y","x"],"env":{"A":"1"}},"web":{"url":"https://x"}},"preferences":{}}"#).unwrap();
        let c = load_config(&p).unwrap();
        assert_eq!(c["fs"].args, vec!["-y", "x"]);
        assert!(c["web"].command.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
