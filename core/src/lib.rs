//! aicore — a provider-neutral agent core.
//!
//! Layering (bottom-up): `sse` -> `provider` (Anthropic / OpenAI-compatible streaming)
//! -> `tools` + `mcp` (built-in and MCP tools) -> `permission` (gate) -> `engine`
//! (agent loop emitting `events`) -> hosts (terminal, NDJSON `serve`, `acp`, or your GUI).

pub mod acp;
pub mod engine;
pub mod error;
pub mod events;
pub mod mcp;
pub mod message;
pub mod permission;
pub mod provider;
pub mod sse;
pub mod store;
pub mod tools;

pub use engine::{Host, Session, SessionConfig};
pub use error::{CoreError, Result};
pub use events::{CoreEvent, PermissionRequest};
pub use permission::{Decision, PermissionMode};
pub use provider::{ProviderConfig, ProviderKind};
