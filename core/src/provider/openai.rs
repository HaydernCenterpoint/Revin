//! OpenAI-compatible Chat Completions (`POST /v1/chat/completions`, `stream: true`).
//! Works with OpenAI, OpenRouter, Ollama, LM Studio, vLLM and most local gateways.

use super::{finish_blocks, get_json, http_agent, model_ids, post_stream, ChatRequest, Partial, Provider, StreamEvent, Turn};
use crate::error::{CoreError, Result};
use crate::message::{sanitize, Block, Message, Role, StopReason};
use crate::sse;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct OpenAi {
    root: String,
    api_key: Option<String>,
    agent: ureq::Agent,
}

impl OpenAi {
    pub fn new(base_url: &str, api_key: Option<String>) -> Self {
        OpenAi { root: super::api_root(base_url), api_key, agent: http_agent() }
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        self.api_key.iter().map(|k| ("authorization", format!("Bearer {k}"))).collect()
    }

    pub(crate) fn body(req: &ChatRequest) -> Value {
        let mut body = json!({
            "model": req.model,
            "max_tokens": req.max_tokens,
            "stream": true,
            "stream_options": {"include_usage": true},
            "messages": to_wire(req.system, &sanitize(req.messages)),
        });
        if !req.tools.is_empty() {
            body["tools"] = req
                .tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.input_schema}}))
                .collect();
        }
        body
    }
}

/// Neutral messages -> chat-completions messages. Tool results become `role: tool`
/// messages; thinking blocks are dropped (no portable way to replay them).
pub(crate) fn to_wire(system: &str, messages: &[Message]) -> Vec<Value> {
    let mut out = Vec::new();
    if !system.is_empty() {
        out.push(json!({"role": "system", "content": system}));
    }
    for m in messages {
        match m.role {
            Role::User => {
                let mut text = String::new();
                for b in &m.content {
                    match b {
                        Block::ToolResult { tool_use_id, content, is_error } => {
                            let content = if *is_error { format!("ERROR: {content}") } else { content.clone() };
                            out.push(json!({"role": "tool", "tool_call_id": tool_use_id, "content": content}));
                        }
                        Block::Text { text: t } => text.push_str(t),
                        _ => {}
                    }
                }
                if !text.is_empty() {
                    out.push(json!({"role": "user", "content": text}));
                }
            }
            Role::Assistant => {
                let text = m.text();
                let calls: Vec<Value> = m
                    .tool_uses()
                    .into_iter()
                    .map(|(id, name, input)| json!({"id": id, "type": "function", "function": {"name": name, "arguments": input.to_string()}}))
                    .collect();
                let mut msg = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) }});
                if !calls.is_empty() {
                    msg["tool_calls"] = json!(calls);
                }
                out.push(msg);
            }
        }
    }
    out
}

#[derive(Default)]
pub(crate) struct Decoder {
    text: String,
    tools: Vec<Partial>,
    pub turn: Turn,
}

impl Decoder {
    pub fn feed(&mut self, data: &Value, on: &mut dyn FnMut(StreamEvent)) -> Result<()> {
        if let Some(err) = data.get("error") {
            let msg = err["message"].as_str().map(String::from).unwrap_or_else(|| err.to_string());
            return Err(CoreError::new(format!("model stream error: {msg}")));
        }
        if let Some(u) = data.get("usage").filter(|u| u.is_object()) {
            self.turn.usage.input_tokens = u["prompt_tokens"].as_u64().unwrap_or(self.turn.usage.input_tokens);
            self.turn.usage.output_tokens = u["completion_tokens"].as_u64().unwrap_or(self.turn.usage.output_tokens);
        }
        let Some(choice) = data["choices"].get(0) else { return Ok(()) };
        let d = &choice["delta"];
        for key in ["reasoning_content", "reasoning"] {
            if let Some(s) = d[key].as_str().filter(|s| !s.is_empty()) {
                on(StreamEvent::Thinking(s));
            }
        }
        if let Some(s) = d["content"].as_str().filter(|s| !s.is_empty()) {
            self.text.push_str(s);
            on(StreamEvent::Text(s));
        }
        if let Some(calls) = d["tool_calls"].as_array() {
            for (n, c) in calls.iter().enumerate() {
                let idx = c["index"].as_u64().map(|i| i as usize).unwrap_or(n);
                while self.tools.len() <= idx {
                    let i = self.tools.len();
                    self.tools.push(Partial::Tool { id: format!("call_{i}"), name: String::new(), json: String::new() });
                }
                if let Partial::Tool { id, name, json } = &mut self.tools[idx] {
                    if let Some(s) = c["id"].as_str().filter(|s| !s.is_empty()) {
                        *id = s.to_string();
                    }
                    if let Some(s) = c["function"]["name"].as_str() {
                        let first = name.is_empty();
                        name.push_str(s);
                        if first && !name.is_empty() {
                            on(StreamEvent::ToolStart { id: id.as_str(), name: name.as_str() });
                        }
                    }
                    if let Some(s) = c["function"]["arguments"].as_str() {
                        json.push_str(s);
                    }
                }
            }
        }
        if let Some(r) = choice["finish_reason"].as_str() {
            self.turn.stop = StopReason::from_openai(r);
        }
        Ok(())
    }

    pub fn finish(mut self, cancelled: bool) -> Turn {
        let mut parts = vec![Partial::Text(self.text)];
        parts.extend(self.tools);
        self.turn.content = finish_blocks(parts, !cancelled);
        if cancelled {
            self.turn.stop = StopReason::Cancelled;
        } else if self.turn.content.iter().any(|b| matches!(b, Block::ToolUse { .. })) {
            self.turn.stop = StopReason::ToolUse;
        }
        self.turn
    }
}

impl Provider for OpenAi {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn stream(&self, req: &ChatRequest, cancel: &AtomicBool, on: &mut dyn FnMut(StreamEvent)) -> Result<Turn> {
        let reader = post_stream(&self.agent, &format!("{}/chat/completions", self.root), &self.headers(), &Self::body(req))?;
        let mut dec = Decoder::default();
        let mut cancelled = false;
        sse::for_each_event(reader, |ev| {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                return Ok(false);
            }
            if ev.data.trim() == "[DONE]" {
                return Ok(false);
            }
            if let Ok(data) = serde_json::from_str::<Value>(&ev.data) {
                dec.feed(&data, on)?;
            }
            Ok(true)
        })?;
        Ok(dec.finish(cancelled))
    }

    fn list_models(&self) -> Result<Vec<String>> {
        Ok(model_ids(&get_json(&self.agent, &format!("{}/models", self.root), &self.headers())?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_tool_round_trip_to_wire() {
        let msgs = vec![
            Message::user_text("list"),
            Message {
                role: Role::Assistant,
                content: vec![Block::ToolUse { id: "c1".into(), name: "list_dir".into(), input: json!({"path":"."}) }],
            },
            Message {
                role: Role::User,
                content: vec![Block::ToolResult { tool_use_id: "c1".into(), content: "a.txt".into(), is_error: false }],
            },
        ];
        let w = to_wire("sys", &msgs);
        assert_eq!(w[0]["role"], "system");
        assert_eq!(w[2]["tool_calls"][0]["function"]["arguments"], "{\"path\":\".\"}");
        assert_eq!(w[2]["content"], Value::Null);
        assert_eq!(w[3], json!({"role":"tool","tool_call_id":"c1","content":"a.txt"}));
    }

    #[test]
    fn decodes_streamed_tool_calls() {
        let chunks = [
            json!({"choices":[{"delta":{"content":"ok "}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","function":{"name":"read_file","arguments":"{\"path\""}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":":\"x\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":7}}),
        ];
        let mut dec = Decoder::default();
        for c in &chunks {
            dec.feed(c, &mut |_| {}).unwrap();
        }
        let t = dec.finish(false);
        assert_eq!(t.stop, StopReason::ToolUse, "tool calls win over a 'stop' finish reason");
        assert_eq!(t.usage.output_tokens, 7);
        assert_eq!(t.content[1], Block::ToolUse { id: "call_a".into(), name: "read_file".into(), input: json!({"path":"x"}) });
    }
}
