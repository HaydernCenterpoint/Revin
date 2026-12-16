//! Plain-JSON session transcripts under the data directory.

use crate::error::{CoreError, Result};
use crate::message::{Message, Usage};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transcript {
    pub id: String,
    pub created: u64,
    pub updated: u64,
    pub provider: String,
    pub model: String,
    pub workspace: String,
    pub usage: Usage,
    pub messages: Vec<Message>,
}

/// `AICORE_HOME`, else `%LOCALAPPDATA%\aicore` / `~/.local/share/aicore`.
pub fn data_dir() -> PathBuf {
    if let Some(h) = std::env::var_os("AICORE_HOME") {
        return PathBuf::from(h);
    }
    if cfg!(windows) {
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(l).join("aicore");
        }
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/aicore")).unwrap_or_else(|| PathBuf::from(".aicore"))
}

pub fn sessions_dir() -> PathBuf {
    data_dir().join("sessions")
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn new_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("s{:x}{:04x}", nanos / 1000, std::process::id() & 0xffff)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn save(t: &Transcript) -> Result<PathBuf> {
    if !valid_id(&t.id) {
        return Err(CoreError::new("invalid session id"));
    }
    let dir = sessions_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", t.id));
    let tmp = dir.join(format!("{}.json.tmp", t.id));
    std::fs::write(&tmp, serde_json::to_vec_pretty(t)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn load(id: &str) -> Result<Transcript> {
    if !valid_id(id) {
        return Err(CoreError::new("invalid session id"));
    }
    let path = sessions_dir().join(format!("{id}.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| CoreError::new(format!("cannot read {}: {e}", path.display())))?;
    Ok(serde_json::from_str(&text)?)
}

pub fn delete(id: &str) -> Result<()> {
    if !valid_id(id) {
        return Err(CoreError::new("invalid session id"));
    }
    Ok(std::fs::remove_file(sessions_dir().join(format!("{id}.json")))?)
}

/// Newest first.
pub fn list() -> Vec<Transcript> {
    let mut out: Vec<Transcript> = std::fs::read_dir(sessions_dir())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    out.sort_by(|a, b| b.updated.cmp(&a.updated));
    out
}

/// UTC calendar date, YYYY-MM-DD (Hinnant's civil-from-days).
pub fn today() -> String {
    let z = (now_secs() / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_path_safe() {
        assert!(valid_id(&new_id()));
        assert!(!valid_id("../x"));
    }

    #[test]
    fn today_looks_like_a_date() {
        let t = today();
        assert_eq!(t.len(), 10);
        assert!(t.starts_with("20"));
    }
}
