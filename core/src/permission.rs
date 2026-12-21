//! Permission gate: decides whether a tool call may run, asking the host when needed.

use crate::tools::Risk;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    /// Reads run freely; writes and commands ask.
    Ask,
    /// Reads and workspace edits run freely; commands ask.
    AcceptEdits,
    /// Everything runs without asking.
    Auto,
    /// Only reads run; everything else is refused.
    ReadOnly,
}

impl PermissionMode {
    pub const ALL: [PermissionMode; 4] = [Self::Ask, Self::AcceptEdits, Self::Auto, Self::ReadOnly];

    pub fn id(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::Auto => "auto",
            Self::ReadOnly => "read-only",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask",
            Self::AcceptEdits => "Accept edits",
            Self::Auto => "Auto",
            Self::ReadOnly => "Read-only",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Ask => "Ask before file edits and commands",
            Self::AcceptEdits => "Edit workspace files freely; ask before commands",
            Self::Auto => "Run everything without asking",
            Self::ReadOnly => "Only read; refuse edits and commands",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ask" | "default" => Some(Self::Ask),
            "accept-edits" | "acceptEdits" => Some(Self::AcceptEdits),
            "auto" | "bypass" => Some(Self::Auto),
            "read-only" | "plan" => Some(Self::ReadOnly),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    AllowAlways,
    Deny(String),
}

pub enum Verdict {
    Allow,
    Deny(String),
    Ask,
}

pub struct Gate {
    pub mode: PermissionMode,
    always: HashSet<String>,
}

impl Gate {
    pub fn new(mode: PermissionMode) -> Self {
        Gate { mode, always: HashSet::new() }
    }

    /// `scope` is what an "always allow" answer covers; see `Tool::scope`.
    pub fn verdict(&self, scope: &str, risk: Risk) -> Verdict {
        if risk == Risk::Read {
            return Verdict::Allow;
        }
        if self.mode == PermissionMode::ReadOnly {
            return Verdict::Deny("session is read-only".into());
        }
        if self.always.contains(scope) {
            return Verdict::Allow;
        }
        match (self.mode, risk) {
            (PermissionMode::Auto, _) => Verdict::Allow,
            (PermissionMode::AcceptEdits, Risk::Write) => Verdict::Allow,
            _ => Verdict::Ask,
        }
    }

    pub fn record(&mut self, scope: &str, d: &Decision) {
        if *d == Decision::AllowAlways {
            self.always.insert(scope.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_map_risk_to_verdicts() {
        let mut g = Gate::new(PermissionMode::Ask);
        assert!(matches!(g.verdict("read_file", Risk::Read), Verdict::Allow));
        assert!(matches!(g.verdict("write_file", Risk::Write), Verdict::Ask));
        g.record("write_file", &Decision::AllowAlways);
        assert!(matches!(g.verdict("write_file", Risk::Write), Verdict::Allow));
        g.mode = PermissionMode::AcceptEdits;
        assert!(matches!(g.verdict("edit_file", Risk::Write), Verdict::Allow));
        assert!(matches!(g.verdict("run_command", Risk::Execute), Verdict::Ask));
        g.mode = PermissionMode::ReadOnly;
        assert!(matches!(g.verdict("run_command", Risk::Execute), Verdict::Deny(_)));
    }
}
