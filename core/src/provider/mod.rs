//! Model providers. Each turns a neutral `ChatRequest` into a streamed `Turn`.

pub mod anthropic;
pub mod openai;

use crate::error::{CoreError, Result};
use crate::message::{Block, Message, StopReason, ToolSpec, Usage};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub struct ChatRequest<'a> {
    pub model: &'a str,
    pub system: &'a str,
    pub messages: &'a [Message],
    pub tools: &'a [ToolSpec],
    pub max_tokens: u32,
}

#[derive(Debug)]
pub enum StreamEvent<'a> {
    Text(&'a str),
    Thinking(&'a str),
    ToolStart { id: &'a str, name: &'a str },
}

#[derive(Debug, Default)]
pub struct Turn {
    pub content: Vec<Block>,
    pub stop: StopReason,
    pub usage: Usage,
}

pub trait Provider: Send {
    fn name(&self) -> &'static str;
    fn stream(&self, req: &ChatRequest, cancel: &AtomicBool, on: &mut dyn FnMut(StreamEvent)) -> Result<Turn>;
    fn list_models(&self) -> Result<Vec<String>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
}

impl ProviderKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "anthropic" | "claude" => Some(ProviderKind::Anthropic),
            "openai" | "openai-compatible" | "oai" => Some(ProviderKind::OpenAi),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
}

impl ProviderConfig {
    /// Non-empty explicit values win; otherwise `AICORE_BASE_URL` / `AICORE_API_KEY`, then the
    /// provider's usual variables, then the official endpoint. Keys only ever come from the environment.
    pub fn resolve(kind: ProviderKind, base_url: Option<String>, api_key_env: Option<&str>) -> Self {
        let env = |n: &str| std::env::var(n).ok().filter(|s| !s.trim().is_empty());
        let (base_env, default_base, key_envs): (&str, &str, &[&str]) = match kind {
            ProviderKind::Anthropic => ("ANTHROPIC_BASE_URL", "https://api.anthropic.com", &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]),
            ProviderKind::OpenAi => ("OPENAI_BASE_URL", "https://api.openai.com", &["OPENAI_API_KEY"]),
        };
        let base_url = base_url
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| env("AICORE_BASE_URL"))
            .or_else(|| env(base_env))
            .unwrap_or_else(|| default_base.to_string());
        let api_key = match api_key_env.map(str::trim).filter(|s| !s.is_empty()) {
            Some(name) => env(name),
            None => env("AICORE_API_KEY").or_else(|| key_envs.iter().find_map(|k| env(k))),
        };
        ProviderConfig { kind, base_url, api_key }
    }
}

pub fn default_model(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Anthropic => "claude-sonnet-5-5",
        ProviderKind::OpenAi => "gpt-5",
    }
}

pub fn build(cfg: ProviderConfig) -> Box<dyn Provider> {
    match cfg.kind {
        ProviderKind::Anthropic => Box::new(anthropic::Anthropic::new(&cfg.base_url, cfg.api_key)),
        ProviderKind::OpenAi => Box::new(openai::OpenAi::new(&cfg.base_url, cfg.api_key)),
    }
}

/// `http://host:1234`, `http://host:1234/` and `http://host:1234/v1` all become `http://host:1234/v1`.
pub fn api_root(base: &str) -> String {
    let b = base.trim().trim_end_matches('/');
    let b = b.strip_suffix("/v1").unwrap_or(b);
    format!("{b}/v1")
}

pub(crate) fn http_agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(600)))
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

pub(crate) fn post_stream(agent: &ureq::Agent, url: &str, headers: &[(&str, String)], body: &Value) -> Result<impl BufRead> {
    let mut req = agent.post(url).header("content-type", "application/json").header("accept", "text/event-stream");
    for (k, v) in headers {
        req = req.header(*k, v.as_str());
    }
    let resp = req.send(serde_json::to_vec(body)?)?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let text = resp.into_body().read_to_string().unwrap_or_default();
        return Err(CoreError::new(format!("{url} returned HTTP {status}: {}", error_message(&text))));
    }
    Ok(BufReader::new(resp.into_body().into_reader()))
}

pub(crate) fn get_json(agent: &ureq::Agent, url: &str, headers: &[(&str, String)]) -> Result<Value> {
    let mut req = agent.get(url);
    for (k, v) in headers {
        req = req.header(*k, v.as_str());
    }
    let resp = req.call()?;
    let status = resp.status().as_u16();
    let text = resp.into_body().read_to_string()?;
    if !(200..300).contains(&status) {
        return Err(CoreError::new(format!("{url} returned HTTP {status}: {}", error_message(&text))));
    }
    Ok(serde_json::from_str(&text)?)
}

pub(crate) fn model_ids(v: &Value) -> Vec<String> {
    v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Pull a human-readable message out of the common `{"error":{"message":..}}` shapes.
pub(crate) fn error_message(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        for p in ["/error/message", "/message", "/error"] {
            if let Some(s) = v.pointer(p).and_then(Value::as_str) {
                return s.to_string();
            }
        }
    }
    body.chars().take(500).collect()
}

/// Accumulates streamed blocks by index; shared by both providers.
#[derive(Debug)]
pub(crate) enum Partial {
    Text(String),
    Thinking { text: String, signature: String },
    Tool { id: String, name: String, json: String },
}

pub(crate) fn finish_blocks(parts: Vec<Partial>, keep_tools: bool) -> Vec<Block> {
    parts
        .into_iter()
        .filter_map(|p| match p {
            Partial::Text(text) => (!text.is_empty()).then_some(Block::Text { text }),
            Partial::Thinking { text, signature } => {
                (!text.is_empty() || !signature.is_empty()).then_some(Block::Thinking { thinking: text, signature })
            }
            Partial::Tool { id, name, json } if keep_tools => {
                let input = if json.trim().is_empty() {
                    Value::Object(Default::default())
                } else {
                    serde_json::from_str(&json).unwrap_or_else(|_| serde_json::json!({ "_unparsed": json }))
                };
                Some(Block::ToolUse { id, name, input })
            }
            Partial::Tool { .. } => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_api_root() {
        assert_eq!(api_root("http://h:1/"), "http://h:1/v1");
        assert_eq!(api_root("http://h:1/v1"), "http://h:1/v1");
        assert_eq!(api_root("https://api.anthropic.com"), "https://api.anthropic.com/v1");
    }

    #[test]
    fn extracts_error_messages() {
        assert_eq!(error_message(r#"{"type":"error","error":{"type":"x","message":"bad key"}}"#), "bad key");
        assert_eq!(error_message("plain"), "plain");
    }
}
