//! The agent loop: prompt -> model stream -> tool calls (gated) -> results -> repeat.

use crate::error::Result;
use crate::events::{CoreEvent, PermissionRequest};
use crate::mcp::McpServer;
use crate::message::{Block, Message, Role, StopReason, Usage};
use crate::permission::{Decision, Gate, PermissionMode, Verdict};
use crate::provider::{ChatRequest, Provider, StreamEvent};
use crate::store::{self, Transcript};
use crate::tools::{ToolCtx, ToolOutput, ToolRegistry};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// What the engine needs from whoever is driving it.
pub trait Host {
    fn emit(&mut self, ev: CoreEvent);
    fn approve(&mut self, req: &PermissionRequest) -> Decision;
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub model: String,
    pub system: String,
    pub max_tokens: u32,
    pub max_iterations: u32,
    pub workspace: PathBuf,
    /// Other folders that file tools may use.
    pub more: Vec<PathBuf>,
}

pub fn default_system_prompt(workspace: &std::path::Path) -> String {
    format!(
        "You are a capable assistant running inside a local agent core with tools.\n\
         Workspace: {}\nOS: {}\nToday: {}\n\
         Use tools to inspect files before changing them, keep edits minimal, and explain what you did. \
         Tool calls that change files or run commands may require user approval; if one is denied, adapt instead of retrying it.",
        workspace.display(),
        std::env::consts::OS,
        store::today()
    )
}

pub struct Session {
    pub id: String,
    pub created: u64,
    pub cfg: SessionConfig,
    pub messages: Vec<Message>,
    pub usage: Usage,
    pub tools: ToolRegistry,
    pub gate: Gate,
    provider: Box<dyn Provider>,
    cancel: Arc<AtomicBool>,
    mcp: Vec<Arc<McpServer>>,
}

impl Session {
    pub fn new(provider: Box<dyn Provider>, cfg: SessionConfig, tools: ToolRegistry, mode: PermissionMode) -> Self {
        Session {
            id: store::new_id(),
            created: store::now_secs(),
            cfg,
            messages: Vec::new(),
            usage: Usage::default(),
            tools,
            gate: Gate::new(mode),
            provider,
            cancel: Arc::new(AtomicBool::new(false)),
            mcp: Vec::new(),
        }
    }

    pub fn resume(&mut self, t: Transcript) {
        self.id = t.id;
        self.created = t.created;
        self.messages = t.messages;
        self.usage = t.usage;
    }

    /// Keep MCP server processes alive for the session's lifetime.
    pub fn attach_mcp(&mut self, servers: Vec<Arc<McpServer>>) {
        self.mcp.extend(servers);
    }

    pub fn cancel_handle(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn provider_name(&self) -> &'static str {
        self.provider.name()
    }

    pub fn list_models(&self) -> Result<Vec<String>> {
        self.provider.list_models()
    }

    pub fn ready_event(&self) -> CoreEvent {
        CoreEvent::Ready {
            protocol: crate::events::PROTOCOL_VERSION,
            session_id: self.id.clone(),
            provider: self.provider.name().into(),
            model: self.cfg.model.clone(),
            mode: serde_json::to_value(self.gate.mode).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
            workspace: self.cfg.workspace.display().to_string(),
            tools: self.tools.names(),
        }
    }

    pub fn clear(&mut self) {
        self.id = store::new_id();
        self.created = store::now_secs();
        self.messages.clear();
        self.usage = Usage::default();
    }

    pub fn save(&self) -> Result<PathBuf> {
        store::save(&Transcript {
            id: self.id.clone(),
            created: self.created,
            updated: store::now_secs(),
            provider: self.provider.name().into(),
            model: self.cfg.model.clone(),
            workspace: self.cfg.workspace.display().to_string(),
            usage: self.usage,
            messages: self.messages.clone(),
        })
    }

    /// Run one user turn to completion (including any tool round-trips).
    pub fn send(&mut self, text: &str, host: &mut dyn Host) -> Result<StopReason> {
        self.cancel.store(false, Ordering::Relaxed);
        let before = self.messages.len();
        // After an interrupted or failed turn the history may already end with a
        // user message (tool results); append to it so roles keep alternating.
        match self.messages.last_mut() {
            Some(m) if m.role == Role::User => m.content.push(Block::Text { text: text.to_string() }),
            _ => self.messages.push(Message::user_text(text)),
        }
        let mut calls = 0;
        let result = self.run_loop(host, &mut calls);
        match &result {
            Ok(stop) => host.emit(CoreEvent::TurnComplete { stop_reason: *stop, usage: self.usage, model_calls: calls }),
            Err(e) => {
                if calls <= 1 && self.messages.len() == before + 1 {
                    self.messages.pop();
                } else if calls <= 1 {
                    if let Some(m) = self.messages.last_mut() {
                        m.content.pop();
                    }
                }
                host.emit(CoreEvent::Error { message: e.0.clone() });
                host.emit(CoreEvent::TurnComplete { stop_reason: StopReason::Error, usage: self.usage, model_calls: calls });
            }
        }
        if !self.messages.is_empty() {
            let _ = self.save();
        }
        result
    }

    fn run_loop(&mut self, host: &mut dyn Host, calls: &mut u32) -> Result<StopReason> {
        for _ in 0..self.cfg.max_iterations {
            *calls += 1;
            let specs = self.tools.specs();
            let req = ChatRequest {
                model: &self.cfg.model,
                system: &self.cfg.system,
                messages: &self.messages,
                tools: &specs,
                max_tokens: self.cfg.max_tokens,
            };
            let turn = self.provider.stream(&req, &self.cancel, &mut |ev| match ev {
                StreamEvent::Text(t) => host.emit(CoreEvent::TextDelta { text: t.to_string() }),
                StreamEvent::Thinking(t) => host.emit(CoreEvent::ThinkingDelta { text: t.to_string() }),
                StreamEvent::ToolStart { .. } => {}
            })?;
            self.usage.add(turn.usage);
            let uses: Vec<(String, String, Value)> = turn
                .content
                .iter()
                .filter_map(|b| match b {
                    Block::ToolUse { id, name, input } => Some((id.clone(), name.clone(), input.clone())),
                    _ => None,
                })
                .collect();
            if !turn.content.is_empty() {
                self.messages.push(Message { role: Role::Assistant, content: turn.content });
            }
            if turn.stop == StopReason::Cancelled {
                return Ok(StopReason::Cancelled);
            }
            if uses.is_empty() {
                return Ok(turn.stop);
            }
            let mut results = Vec::with_capacity(uses.len());
            for (id, name, input) in uses {
                // Every tool_use must get a tool_result or the next request is rejected.
                let block = if self.cancel.load(Ordering::Relaxed) {
                    Block::ToolResult { tool_use_id: id, content: "cancelled by user".into(), is_error: true }
                } else {
                    self.run_tool(id, name, input, host)
                };
                results.push(block);
            }
            self.messages.push(Message { role: Role::User, content: results });
            if self.cancel.load(Ordering::Relaxed) {
                return Ok(StopReason::Cancelled);
            }
        }
        host.emit(CoreEvent::Error { message: format!("stopped after {} model calls (max_iterations)", self.cfg.max_iterations) });
        Ok(StopReason::MaxIterations)
    }

    fn run_tool(&mut self, id: String, name: String, input: Value, host: &mut dyn Host) -> Block {
        host.emit(CoreEvent::ToolCall { id: id.clone(), name: name.clone(), input: input.clone() });
        let out = match self.tools.get(&name) {
            None => ToolOutput::err(format!("unknown tool `{name}`")),
            Some(tool) => {
                let risk = tool.risk(&input);
                let scope = tool.scope(&input);
                let permitted = match self.gate.verdict(&scope, risk) {
                    Verdict::Allow => Ok(()),
                    Verdict::Deny(r) => Err(r),
                    Verdict::Ask => {
                        let d = host.approve(&PermissionRequest { id: id.clone(), tool: name.clone(), input: input.clone(), risk });
                        self.gate.record(&scope, &d);
                        match d {
                            Decision::Allow | Decision::AllowAlways => Ok(()),
                            Decision::Deny(r) => Err(r),
                        }
                    }
                };
                match permitted {
                    Ok(()) => tool.call(&input, &ToolCtx { workspace: self.cfg.workspace.clone(), more: self.cfg.more.clone(), cancel: self.cancel.clone() }),
                    Err(r) => ToolOutput::err(format!("Permission denied: {r}")),
                }
            }
        };
        host.emit(CoreEvent::ToolResult { id: id.clone(), name, content: out.content.clone(), is_error: out.is_error });
        Block::ToolResult { tool_use_id: id, content: out.content, is_error: out.is_error }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Turn;
    use serde_json::json;
    use std::sync::Mutex;

    /// Scripted provider: returns queued turns and records the requests it saw.
    struct Scripted {
        turns: Mutex<Vec<Turn>>,
        seen: Arc<Mutex<Vec<Vec<Message>>>>,
    }

    impl Provider for Scripted {
        fn name(&self) -> &'static str {
            "scripted"
        }
        fn stream(&self, req: &ChatRequest, _: &AtomicBool, on: &mut dyn FnMut(StreamEvent)) -> Result<Turn> {
            self.seen.lock().unwrap().push(req.messages.to_vec());
            let t = self.turns.lock().unwrap().remove(0);
            for b in &t.content {
                if let Block::Text { text } = b {
                    on(StreamEvent::Text(text));
                }
            }
            Ok(t)
        }
        fn list_models(&self) -> Result<Vec<String>> {
            Ok(vec![])
        }
    }

    #[derive(Default)]
    struct Rec {
        events: Vec<CoreEvent>,
        answer: Option<Decision>,
        asked: Vec<String>,
    }

    impl Host for Rec {
        fn emit(&mut self, ev: CoreEvent) {
            self.events.push(ev);
        }
        fn approve(&mut self, req: &PermissionRequest) -> Decision {
            self.asked.push(req.input["command"].as_str().unwrap_or_default().into());
            self.answer.clone().unwrap_or(Decision::Deny("no".into()))
        }
    }

    fn session(turns: Vec<Turn>, mode: PermissionMode) -> (Session, Arc<Mutex<Vec<Vec<Message>>>>) {
        std::env::set_var("AICORE_HOME", std::env::temp_dir().join("aicore-engine-tests"));
        let seen = Arc::new(Mutex::new(vec![]));
        let p = Scripted { turns: Mutex::new(turns), seen: seen.clone() };
        let cfg = SessionConfig {
            model: "m".into(),
            system: String::new(),
            max_tokens: 100,
            max_iterations: 5,
            workspace: std::env::temp_dir(),
            more: Vec::new(),
        };
        (Session::new(Box::new(p), cfg, ToolRegistry::with_builtins(), mode), seen)
    }

    fn tool_turn(name: &str, input: Value) -> Turn {
        Turn { content: vec![Block::ToolUse { id: "t1".into(), name: name.into(), input }], stop: StopReason::ToolUse, usage: Usage::default() }
    }

    fn text_turn(s: &str) -> Turn {
        Turn { content: vec![Block::Text { text: s.into() }], stop: StopReason::EndTurn, usage: Usage { input_tokens: 3, output_tokens: 2 } }
    }

    #[test]
    fn runs_read_tool_then_answers() {
        let (mut s, seen) = session(vec![tool_turn("list_dir", json!({"path": "."})), text_turn("done")], PermissionMode::Ask);
        let mut host = Rec::default();
        assert_eq!(s.send("hi", &mut host).unwrap(), StopReason::EndTurn);
        assert_eq!(s.messages.len(), 4);
        let second = &seen.lock().unwrap()[1];
        assert!(matches!(&second[2].content[0], Block::ToolResult { tool_use_id, is_error: false, .. } if tool_use_id == "t1"));
        assert!(host.events.iter().any(|e| matches!(e, CoreEvent::TurnComplete { model_calls: 2, .. })));
    }

    #[test]
    fn denied_write_returns_error_result_to_model() {
        let (mut s, seen) =
            session(vec![tool_turn("write_file", json!({"path": "x.txt", "content": "y"})), text_turn("ok")], PermissionMode::Ask);
        let mut host = Rec::default();
        s.send("write", &mut host).unwrap();
        let second = &seen.lock().unwrap()[1];
        assert!(matches!(&second[2].content[0], Block::ToolResult { content, is_error: true, .. } if content.starts_with("Permission denied")));
    }

    #[test]
    fn always_allowing_a_command_does_not_allow_other_commands() {
        let run = |c: &str| tool_turn("run_command", json!({ "command": c }));
        let (mut s, _) = session(vec![run("echo one"), run("echo one"), run("echo two"), text_turn("ok")], PermissionMode::Ask);
        let mut host = Rec { answer: Some(Decision::AllowAlways), ..Default::default() };
        s.send("go", &mut host).unwrap();
        assert_eq!(host.asked, ["echo one", "echo two"]);
    }

    struct Failing;
    impl Provider for Failing {
        fn name(&self) -> &'static str {
            "failing"
        }
        fn stream(&self, _: &ChatRequest, _: &AtomicBool, _: &mut dyn FnMut(StreamEvent)) -> Result<Turn> {
            Err(crate::error::CoreError::new("HTTP 404"))
        }
        fn list_models(&self) -> Result<Vec<String>> {
            Ok(vec![])
        }
    }

    #[test]
    fn failed_turn_rolls_back_prompt_and_ends_with_turn_complete() {
        let (mut s, _) = session(vec![], PermissionMode::Ask);
        s.provider = Box::new(Failing);
        let mut host = Rec::default();
        assert!(s.send("hello", &mut host).is_err());
        assert!(s.messages.is_empty(), "prompt is rolled back so a retry doesn't duplicate it");
        assert!(matches!(host.events.last(), Some(CoreEvent::TurnComplete { stop_reason: StopReason::Error, .. })));
    }

    #[test]
    fn unknown_tool_is_reported_not_fatal() {
        let (mut s, _) = session(vec![tool_turn("nope", json!({})), text_turn("sorry")], PermissionMode::Auto);
        let mut host = Rec::default();
        assert_eq!(s.send("x", &mut host).unwrap(), StopReason::EndTurn);
        assert!(host.events.iter().any(|e| matches!(e, CoreEvent::ToolResult { is_error: true, .. })));
    }
}
