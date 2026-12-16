//! Events the core emits to its host (terminal, GUI, or an NDJSON client).

use crate::message::{StopReason, Usage};
use crate::tools::Risk;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreEvent {
    Ready { protocol: u32, session_id: String, provider: String, model: String, mode: String, workspace: String, tools: Vec<String> },
    McpStatus { server: String, ok: bool, detail: String },
    TextDelta { text: String },
    ThinkingDelta { text: String },
    ToolCall { id: String, name: String, input: Value },
    PermissionRequest { id: String, tool: String, input: Value, risk: Risk },
    ToolResult { id: String, name: String, content: String, is_error: bool },
    TurnComplete { stop_reason: StopReason, usage: Usage, model_calls: u32 },
    Error { message: String },
}

#[derive(Debug, Clone)]
pub struct PermissionRequest {
    pub id: String,
    pub tool: String,
    pub input: Value,
    pub risk: Risk,
}

pub const PROTOCOL_VERSION: u32 = 1;
