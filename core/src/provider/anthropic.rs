//! Anthropic Messages API (`POST /v1/messages`, `stream: true`).

use super::{finish_blocks, get_json, http_agent, model_ids, post_stream, ChatRequest, Partial, Provider, StreamEvent, Turn};
use crate::error::{CoreError, Result};
use crate::message::{sanitize, StopReason};
use crate::sse;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

const API_VERSION: &str = "2023-06-01";

pub struct Anthropic {
    root: String,
    api_key: Option<String>,
    agent: ureq::Agent,
}

impl Anthropic {
    pub fn new(base_url: &str, api_key: Option<String>) -> Self {
        Anthropic { root: super::api_root(base_url), api_key, agent: http_agent() }
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        let mut h = vec![("anthropic-version", API_VERSION.to_string())];
        if let Some(k) = &self.api_key {
            if k.starts_with("sk-ant-oat") {
                h.push(("authorization", format!("Bearer {k}")));
            } else {
                h.push(("x-api-key", k.clone()));
            }
        }
        h
    }

    pub(crate) fn body(req: &ChatRequest) -> Value {
        let mut body = json!({
            "model": req.model,
            "max_tokens": req.max_tokens,
            "stream": true,
            "messages": sanitize(req.messages),
        });
        if !req.system.is_empty() {
            body["system"] = json!(req.system);
        }
        if !req.tools.is_empty() {
            body["tools"] = json!(req.tools);
        }
        body
    }
}

/// State machine over Anthropic stream events; separated for unit testing.
#[derive(Default)]
pub(crate) struct Decoder {
    parts: Vec<Partial>,
    pub turn: Turn,
}

impl Decoder {
    pub fn feed(&mut self, data: &Value, on: &mut dyn FnMut(StreamEvent)) -> Result<()> {
        match data["type"].as_str().unwrap_or("") {
            "message_start" => {
                let u = &data["message"]["usage"];
                self.turn.usage.input_tokens = u["input_tokens"].as_u64().unwrap_or(0)
                    + u["cache_read_input_tokens"].as_u64().unwrap_or(0)
                    + u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
            }
            "content_block_start" => {
                let idx = data["index"].as_u64().unwrap_or(self.parts.len() as u64) as usize;
                let cb = &data["content_block"];
                let part = match cb["type"].as_str().unwrap_or("") {
                    "tool_use" | "server_tool_use" => {
                        let id = cb["id"].as_str().unwrap_or_default().to_string();
                        let name = cb["name"].as_str().unwrap_or_default().to_string();
                        on(StreamEvent::ToolStart { id: &id, name: &name });
                        Partial::Tool { id, name, json: String::new() }
                    }
                    "thinking" => Partial::Thinking {
                        text: cb["thinking"].as_str().unwrap_or_default().to_string(),
                        signature: cb["signature"].as_str().unwrap_or_default().to_string(),
                    },
                    _ => Partial::Text(cb["text"].as_str().unwrap_or_default().to_string()),
                };
                while self.parts.len() < idx {
                    self.parts.push(Partial::Text(String::new()));
                }
                if idx < self.parts.len() {
                    self.parts[idx] = part;
                } else {
                    self.parts.push(part);
                }
            }
            "content_block_delta" => {
                let idx = data["index"].as_u64().unwrap_or(0) as usize;
                let d = &data["delta"];
                let Some(part) = self.parts.get_mut(idx) else { return Ok(()) };
                match (d["type"].as_str().unwrap_or(""), part) {
                    ("text_delta", Partial::Text(t)) => {
                        let s = d["text"].as_str().unwrap_or_default();
                        t.push_str(s);
                        on(StreamEvent::Text(s));
                    }
                    ("thinking_delta", Partial::Thinking { text, .. }) => {
                        let s = d["thinking"].as_str().unwrap_or_default();
                        text.push_str(s);
                        on(StreamEvent::Thinking(s));
                    }
                    ("signature_delta", Partial::Thinking { signature, .. }) => {
                        signature.push_str(d["signature"].as_str().unwrap_or_default());
                    }
                    ("input_json_delta", Partial::Tool { json, .. }) => {
                        json.push_str(d["partial_json"].as_str().unwrap_or_default());
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(s) = data["delta"]["stop_reason"].as_str() {
                    self.turn.stop = StopReason::from_anthropic(s);
                }
                if let Some(n) = data["usage"]["output_tokens"].as_u64() {
                    self.turn.usage.output_tokens = n;
                }
            }
            "error" => {
                let msg = data["error"]["message"].as_str().unwrap_or("unknown stream error");
                return Err(CoreError::new(format!("model stream error: {msg}")));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn finish(mut self, cancelled: bool) -> Turn {
        self.turn.content = finish_blocks(self.parts, !cancelled);
        if cancelled {
            self.turn.stop = StopReason::Cancelled;
        }
        self.turn
    }
}

impl Provider for Anthropic {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    fn stream(&self, req: &ChatRequest, cancel: &AtomicBool, on: &mut dyn FnMut(StreamEvent)) -> Result<Turn> {
        let reader = post_stream(&self.agent, &format!("{}/messages", self.root), &self.headers(), &Self::body(req))?;
        let mut dec = Decoder::default();
        let mut cancelled = false;
        sse::for_each_event(reader, |ev| {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                return Ok(false);
            }
            let data: Value = match serde_json::from_str(&ev.data) {
                Ok(v) => v,
                Err(_) => return Ok(true),
            };
            dec.feed(&data, on)?;
            Ok(data["type"] != "message_stop")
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
    use crate::message::Block;

    #[test]
    fn decodes_text_and_tool_use_stream() {
        let events = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":12}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Let me "}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"look."}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"list_dir","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"pa"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"th\":\".\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":30}}),
        ];
        let mut dec = Decoder::default();
        let mut text = String::new();
        for e in &events {
            dec.feed(e, &mut |ev| {
                if let StreamEvent::Text(t) = ev {
                    text.push_str(t)
                }
            })
            .unwrap();
        }
        let turn = dec.finish(false);
        assert_eq!(text, "Let me look.");
        assert_eq!(turn.stop, StopReason::ToolUse);
        assert_eq!(turn.usage.input_tokens, 12);
        assert_eq!(turn.usage.output_tokens, 30);
        assert_eq!(turn.content[1], Block::ToolUse { id: "toolu_1".into(), name: "list_dir".into(), input: json!({"path":"."}) });
    }

    #[test]
    fn stream_error_event_is_an_error() {
        let mut dec = Decoder::default();
        let r = dec.feed(&json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}), &mut |_| {});
        assert!(r.unwrap_err().0.contains("Overloaded"));
    }
}
