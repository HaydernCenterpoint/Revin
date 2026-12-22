//! Discovers third-party ACP agents from local registry.json files without auto-downloading binaries.
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpAgent {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub cmd: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub enabled: bool,
    pub available: bool,
}

pub fn platform_key() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("macos", "aarch64") => "darwin-aarch64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        _ => "linux-x86_64",
    }
}

fn registry_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA") {
        let base = PathBuf::from(appdata);
        out.push(base.join("Devin").join("User").join("acp").join("registry.json"));
        out.push(base.join("Code").join("User").join("acp").join("registry.json"));
    }
    if let Some(home) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        let h = PathBuf::from(home);
        out.push(h.join(".windsurf").join("acp").join("registry.json"));
        out.push(h.join(".config").join("devin").join("acp").join("registry.json"));
        out.push(
            h.join("Library")
                .join("Application Support")
                .join("Devin")
                .join("User")
                .join("acp")
                .join("registry.json"),
        );
    }
    out
}

fn enabled_map() -> HashMap<String, bool> {
    let mut out = HashMap::new();
    let path = crate::platform::config_dir()
        .join("Devin")
        .join("User")
        .join("settings.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return out;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return out;
    };
    if let Some(map) = val["devin.acp.enabledAgents"].as_object() {
        for (k, v) in map {
            if let Some(b) = v.as_bool() {
                out.insert(k.clone(), b);
            }
        }
    }
    out
}

fn command_exists(cmd: &str) -> bool {
    if cmd.trim().is_empty() {
        return false;
    }
    let p = Path::new(cmd);
    if p.is_absolute() || cmd.contains(std::path::MAIN_SEPARATOR) || cmd.contains('/') {
        return p.exists();
    }
    env::var_os("PATH")
        .map(|paths| {
            env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(cmd);
                candidate.is_file()
                    || (cfg!(windows) && dir.join(format!("{cmd}.exe")).is_file())
            })
        })
        .unwrap_or(false)
}

pub fn parse_registry(json: &str, key: &str, enabled_flags: &HashMap<String, bool>) -> Vec<AcpAgent> {
    let Ok(val) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let Some(list) = val["agents"].as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let id = item["id"].as_str()?.trim();
            if id.is_empty() {
                return None;
            }
            let bin = &item["distribution"]["binary"][key];
            let cmd = bin["cmd"].as_str().unwrap_or_default().trim().to_string();
            let args = bin["args"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let name = item["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(id)
                .to_string();
            let enabled = enabled_flags.get(id).copied().unwrap_or(true);
            let available = !cmd.is_empty() && command_exists(&cmd);
            Some(AcpAgent {
                id: id.to_string(),
                name,
                version: item["version"].as_str().unwrap_or_default().to_string(),
                description: item["description"].as_str().unwrap_or_default().to_string(),
                cmd,
                args,
                env: Vec::new(),
                enabled,
                available,
            })
        })
        .collect()
}

pub fn discover() -> Vec<AcpAgent> {
    let key = platform_key();
    let flags = enabled_map();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for path in registry_paths() {
        let Ok(raw) = fs::read_to_string(path) else {
            continue;
        };
        for agent in parse_registry(&raw, key, &flags) {
            if seen.insert(agent.id.clone()) {
                out.push(agent);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_registry_schema_and_respects_enabled_flags() {
        let sample = r#"{
            "version": "1.0.0",
            "agents": [
                {
                    "id": "antigravity-acp",
                    "name": "Antigravity",
                    "version": "1.0.0",
                    "description": "Gemini CLI",
                    "distribution": {
                        "binary": {
                            "windows-x86_64": {
                                "archive": "",
                                "cmd": "C:\\missing\\agy.exe",
                                "args": ["acp"]
                            }
                        }
                    }
                }
            ]
        }"#;
        let mut flags = HashMap::new();
        flags.insert("antigravity-acp".into(), false);
        let parsed = parse_registry(sample, "windows-x86_64", &flags);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "antigravity-acp");
        assert_eq!(parsed[0].args, vec!["acp"]);
        assert!(!parsed[0].enabled);
        assert!(!parsed[0].available);
    }
}
