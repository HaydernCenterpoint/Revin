//! Devin CLI and Agent Client Protocol integration.
mod auth;
mod catalog;
mod config;
mod conversation;
mod subagents;
pub mod hub;
pub mod market;
pub mod registry;
mod transport;

#[cfg(test)]
mod aicore_tests;

pub use auth::Auth;
pub use catalog::{ModelCatalog, ModelEntry};
pub use config::ConfigChoice;
pub use conversation::{Backend, Chat, ChatItem, SlashCommand, ToolCallState};
pub use hub::Hub;
pub use registry::AcpAgent;
pub use transport::Transport;

#[cfg(test)]
pub use {
    catalog::parse_models_list,
    conversation::{ToolFile, parse_available_commands},
};

use serde_json::{Value, json};
use std::process::Command;

pub use crate::platform::devin_binary;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum CloudPlatform {
    #[default]
    Automatic,
    Ubuntu,
    MacOs,
    Windows,
}

impl CloudPlatform {
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Auto",
            Self::Ubuntu => "Ubuntu",
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
        }
    }

    fn value(self) -> Option<&'static str> {
        match self {
            Self::Automatic => None,
            Self::Ubuntu => Some("linux"),
            Self::MacOs => Some("macos"),
            Self::Windows => Some("windows"),
        }
    }
}

/// The title of a session until its first prompt names it.
pub const NEW_SESSION: &str = "New session";

pub fn devin_cmd() -> Command {
    let mut cmd = Command::new(devin_binary());
    crate::platform::background(&mut cmd).env("NO_COLOR", "1");
    cmd
}

pub fn client_capabilities_meta() -> Value {
    json!({
        "cognition.ai/groupedSessionConfigOptions": true,
        "cognition.ai/mcp": true,
        "cognition.ai/plugins": true,
        "cognition.ai/revert": true,
        "cognition.ai/loadStats": true,
        "cognition.ai/subagentSupport": true,
        "cognition.ai/multiRootWorkspace": true,
        "cognition.ai/partialContent": true,
        "cognition.ai/messageGrouping": true
    })
}

/// Devin's own CLI needs the API key; third-party ACP agents must never see it.
fn init_request(id: u64, devin_credentials: bool) -> Value {
    let mut meta = client_capabilities_meta();
    // Shell commands stream their output instead of reporting it once at the end.
    meta["terminal_output"] = json!(true);
    let mut params = json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
            "elicitation": { "form": {} },
            "_meta": meta
        },
        "clientInfo": { "name": "revin", "version": "0.2.0" }
    });
    if devin_credentials && let Some(creds) = crate::cloud::Credentials::load() {
        params["_meta"] = json!({
            "cognition.ai/clientEnvironment": {
                "acpBackend": "windsurf",
                "apiKey": creds.api_key,
                "apiServerUrl": creds.api_server_url
            }
        });
    }
    json!({
        "id": id,
        "method": "initialize",
        "params": params
    })
}

#[cfg(test)]
mod tests {
    use super::auth::parse_auth_status;
    use super::*;

    #[test]
    fn only_devin_gets_the_api_key() {
        let acp = init_request(1, false);
        assert!(acp["params"].get("_meta").is_none());
        assert_eq!(acp["method"], "initialize");
    }

    #[test]
    fn parses_auth_and_models() {
        let raw = "Logged in (via Devin).\nUser:\n  Name: Alice\n  Email: a@b.com\nAccount:\n  Tier: Devin Free\n  Plan: Free\n  Allowed models: 1402 explicitly allowed\n";
        let info = parse_auth_status(raw);
        assert!(info.logged_in);
        assert_eq!(info.name, "Alice");
        assert_eq!(info.tier, "Devin Free");
        assert_eq!(info.allowed_models, "1402 explicitly allowed");

        let mraw = "Available models (2 families)\n\nSWE-2 Flash (swe-2-flash)\n  swe-2-flash-medium  SWE-2 Flash Medium  [$0.1 / 1M Input]\n";
        let models = parse_models_list(mraw);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "swe-2-flash-medium");
        assert_eq!(models[0].family, "SWE-2 Flash");
    }
}
