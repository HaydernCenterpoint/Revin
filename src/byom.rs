//! "Bring your own model": the in-process aicore agent as a second chat backend.
//! aicore speaks the same Agent Client Protocol as `devin acp`, so the chat UI
//! drives it through an ordinary `Transport`.

use crate::agent::{ConfigChoice, RefreshClock};
use aicore::acp::AgentConfig;
use aicore::provider::{self, ProviderConfig, ProviderKind};
use aicore::PermissionMode;
use crate::ui::Context;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct AicorePrefs {
    /// "anthropic" or "openai".
    pub provider: String,
    /// Empty: AICORE_BASE_URL, then ANTHROPIC_BASE_URL / OPENAI_BASE_URL, then the official API.
    pub base_url: String,
    /// Name of the environment variable holding the key; the key itself is never stored.
    pub api_key_env: String,
    pub model: String,
    /// Extra models offered in the chat's model picker.
    pub models: Vec<String>,
    pub mode: String,
    /// JSON file with an `mcpServers` object.
    pub mcp_config: String,
    pub claude_desktop_mcp: bool,
    pub max_tokens: u32,
}

impl Default for AicorePrefs {
    fn default() -> Self {
        Self {
            provider: "anthropic".into(),
            base_url: String::new(),
            api_key_env: String::new(),
            model: String::new(),
            models: Vec::new(),
            mode: "ask".into(),
            mcp_config: String::new(),
            claude_desktop_mcp: false,
            max_tokens: 8192,
        }
    }
}

pub type ModelSource = (String, String, String);

impl AicorePrefs {
    pub fn model_source(&self) -> ModelSource {
        (self.provider.clone(), self.base_url.clone(), self.api_key_env.clone())
    }

    pub fn kind(&self) -> ProviderKind {
        ProviderKind::parse(&self.provider).unwrap_or(ProviderKind::Anthropic)
    }

    pub fn provider_config(&self) -> ProviderConfig {
        ProviderConfig::resolve(self.kind(), Some(self.base_url.clone()), Some(&self.api_key_env))
    }

    pub fn effective_model(&self) -> String {
        let m = self.model.trim();
        if m.is_empty() { provider::default_model(self.kind()).to_string() } else { m.to_string() }
    }

    pub fn effective_mode(&self) -> PermissionMode {
        PermissionMode::parse(&self.mode).unwrap_or(PermissionMode::Ask)
    }

    pub fn agent_config(&self) -> AgentConfig {
        let mut cfg = AgentConfig::new(self.provider_config(), self.effective_model());
        cfg.models = self.models.iter().map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect();
        cfg.mode = self.effective_mode();
        cfg.max_tokens = self.max_tokens.clamp(256, 128_000);
        cfg.mcp_config = if !self.mcp_config.trim().is_empty() {
            Some(PathBuf::from(self.mcp_config.trim()))
        } else if self.claude_desktop_mcp {
            aicore::mcp::claude_desktop_config_path()
        } else {
            None
        };
        cfg
    }

    /// Where the key would come from, without revealing it.
    pub fn key_status(&self) -> String {
        let named = self.api_key_env.trim();
        let candidates: Vec<&str> = if !named.is_empty() {
            vec![named]
        } else {
            match self.kind() {
                ProviderKind::Anthropic => vec!["AICORE_API_KEY", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"],
                ProviderKind::OpenAi => vec!["AICORE_API_KEY", "OPENAI_API_KEY"],
            }
        };
        match candidates.iter().find(|n| std::env::var(n).is_ok_and(|v| !v.trim().is_empty())) {
            Some(n) => format!("from {n}"),
            None => format!("none set ({}); fine for local gateways", candidates.join(", ")),
        }
    }

    /// Requests to the official API cannot work without a key; a custom gateway may not need one.
    pub fn needs_key(&self) -> bool {
        let gateway = match self.kind() {
            ProviderKind::Anthropic => "ANTHROPIC_BASE_URL",
            ProviderKind::OpenAi => "OPENAI_BASE_URL",
        };
        self.base_url.trim().is_empty()
            && [gateway, "AICORE_BASE_URL"].iter().all(|n| std::env::var(n).map_or(true, |v| v.trim().is_empty()))
            && !self.key_status().starts_with("from ")
    }

    pub fn mode_choices() -> Vec<ConfigChoice> {
        PermissionMode::ALL
            .iter()
            .map(|m| ConfigChoice { value: m.id().into(), name: m.label().into(), description: m.description().into(), icon: String::new() })
            .collect()
    }

    pub fn model_choices(&self) -> Vec<ConfigChoice> {
        let mut out: Vec<String> = vec![self.effective_model()];
        for m in &self.models {
            let m = m.trim();
            if !m.is_empty() && !out.iter().any(|x| x == m) {
                out.push(m.to_string());
            }
        }
        out.into_iter().map(|m| ConfigChoice { name: m.clone(), value: m, description: String::new(), icon: String::new() }).collect()
    }
}

/// Discovered models belong to one provider, not to the saved manual list.
#[derive(Default)]
pub struct ModelProbe {
    source: Option<ModelSource>,
    clock: RefreshClock,
    rx: Option<Receiver<Result<Vec<String>, String>>>,
    pub models: Vec<String>,
    pub status: String,
}

impl ModelProbe {
    pub fn choices(&self, prefs: &AicorePrefs) -> Vec<ConfigChoice> {
        let mut choices = prefs.model_choices();
        if self.source.as_ref() == Some(&prefs.model_source()) {
            let manual = choices.len();
            for id in &self.models {
                if !choices[..manual].iter().any(|m| m.value == *id) {
                    choices.push(ConfigChoice { value: id.clone(), name: id.clone(), ..Default::default() });
                }
            }
        }
        choices
    }

    fn select_source(&mut self, prefs: &AicorePrefs) {
        if let Some((provider, base, key)) = &self.source
            && (*provider != prefs.provider || *base != prefs.base_url || *key != prefs.api_key_env)
        {
            // Drop the receiver too: a delayed response from the old endpoint must not win.
            *self = Self::default();
        }
    }

    pub fn update(&mut self, ctx: &Context, prefs: &AicorePrefs, active: bool) {
        self.select_source(prefs);
        self.poll();
        if active && !self.busy() && self.clock.due(ctx) && !prefs.needs_key() {
            self.start(ctx.clone(), prefs);
        }
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    pub fn start(&mut self, ctx: Context, prefs: &AicorePrefs) {
        self.select_source(prefs);
        if self.busy() {
            return;
        }
        self.source = Some(prefs.model_source());
        let cfg = prefs.provider_config();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.status = format!("Connecting to {}...", cfg.base_url);
        thread::spawn(move || {
            let r = provider::build(cfg).list_models().map_err(|e| e.0);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Model lookup stopped".into()),
        };
        self.rx = None;
        match result {
            Ok(mut models) => {
                models.retain(|m| !m.trim().is_empty());
                models.sort();
                models.dedup();
                self.clock.finish(!models.is_empty());
                self.status = format!("Connected · {} models", models.len());
                if !models.is_empty() {
                    self.models = models;
                }
            }
            Err(e) => {
                self.clock.finish(false);
                self.status = format!("Failed: {e}");
            }
        }
    }
}

/// A saved aicore conversation for the session list.
#[derive(Clone)]
pub struct SavedSession {
    pub id: String,
    pub title: String,
    pub model: String,
    pub workspace: PathBuf,
    pub updated: i64,
}

pub fn saved_sessions() -> Vec<SavedSession> {
    let mut sessions: Vec<_> = aicore::store::summaries()
        .filter_map(|t| {
            let title = t
                .prompt?
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("aicore session")
                .trim()
                .chars()
                .take(64)
                .collect();
            Some(SavedSession {
                id: t.id,
                title,
                model: t.model,
                workspace: PathBuf::from(t.workspace),
                updated: t.updated as i64,
            })
        })
        .collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
    sessions
}

pub fn iso(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map(|d| d.to_rfc3339()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_preserves_manual_choices_and_isolates_providers() {
        let mut prefs = AicorePrefs { model: "mine".into(), models: vec!["extra".into()], ..Default::default() };
        let mut probe = ModelProbe { source: Some(prefs.model_source()), ..Default::default() };
        for result in [Ok(vec!["extra".into(), "new".into(), "new".into()]), Err("offline".into())] {
            let (tx, rx) = mpsc::channel();
            probe.rx = Some(rx);
            tx.send(result).unwrap();
            probe.poll();
            let ids: Vec<_> = probe.choices(&prefs).into_iter().map(|m| m.value).collect();
            assert_eq!(ids, ["mine", "extra", "new"]);
        }
        prefs.base_url = "https://other.invalid".into();
        probe.update(&Context::default(), &prefs, false);
        assert!(probe.models.is_empty());
        assert_eq!(probe.choices(&prefs).len(), 2);
    }

    #[test]
    fn prefs_round_trip_and_defaults() {
        let p: AicorePrefs = serde_json::from_str(r#"{"provider":"openai","model":"m1","models":["m2","m1"," "]}"#).unwrap();
        assert_eq!(p.kind(), ProviderKind::OpenAi);
        assert_eq!(p.mode, "ask");
        let names: Vec<String> = p.model_choices().into_iter().map(|c| c.value).collect();
        assert_eq!(names, vec!["m1", "m2"]);
        assert_eq!(AicorePrefs::default().effective_model(), provider::default_model(ProviderKind::Anthropic));
    }

    #[test]
    fn agent_config_carries_prefs() {
        let p = AicorePrefs { mode: "accept-edits".into(), model: "x".into(), max_tokens: 10, ..Default::default() };
        let c = p.agent_config();
        assert_eq!(c.model, "x");
        assert_eq!(c.mode, PermissionMode::AcceptEdits);
        assert_eq!(c.max_tokens, 256);
    }
}
