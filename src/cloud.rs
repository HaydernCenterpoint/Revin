use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use crate::ui::Context;
use serde_json::Value;
use std::{
    io::Write,
    process::Stdio,
    sync::mpsc::{self, Receiver},
    thread,
};

pub mod api;

#[derive(Clone, Debug, Default)]
pub struct CloudBilling {
    pub org_id: String,
    pub org_name: String,
    pub user_name: String,
    pub user_id: String,
}

/// A Devin organization the signed-in user belongs to.
#[derive(Clone, Debug, Default)]
pub struct OrgInfo {
    pub org_id: String,
    pub name: String,
    pub member_count: u64,
    pub is_primary: bool,
}

/// A member of the selected organization.
#[derive(Clone, Debug, Default)]
pub struct OrgMember {
    pub name: String,
    pub email: String,
    pub roles: Vec<String>,
    pub seat_type: String,
}

/// A Devin bot of the selected organization.
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub description: String,
    pub org_id: String,
    pub devin_id: String,
    pub avatar_url: String,
    pub chat_id: String,
    pub latest_message: String,
    pub latest_message_at: String,
    pub is_unread: bool,
    pub message_count: u64,
    pub enabled: bool,
    pub archived: bool,
    pub pinned: bool,
    pub hidden: bool,
    pub shared: bool,
    pub is_home: bool,
    pub can_configure: bool,
    pub can_manage: bool,
    pub spawned_session_count: u64,
    pub open_inbox_count: u64,
    pub ask_count: u64,
    pub has_unseen_asks: bool,
    pub inbox_board_id: String,
    pub member_user_ids: Vec<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct BotInboxTicket {
    pub ticket_id: String,
    pub title: String,
    pub status_id: String,
    pub status_label: String,
    pub status_category: String,
    pub priority: i64,
    pub created_at: String,
    pub updated_at: String,
    pub linked_devin_id: Option<String>,
    pub request_id: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct BotInboxBoard {
    pub board_id: String,
    pub org_id: String,
    pub tickets: Vec<BotInboxTicket>,
}

#[derive(Clone, Debug, Default)]
pub struct BotMemoryFile {
    pub path: String,
    pub content: String,
    pub is_binary: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct BotBudget {
    pub usage_acus: f64,
    pub projected_usage_acus: f64,
    pub acu_limit: Option<f64>,
    pub effective_acu_limit: Option<f64>,
    pub window_start: String,
    pub window_end: String,
    pub enforced: bool,
    pub owner_pays: bool,
    pub payer_name: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct BotModes {
    pub default_devin_mode: String,
    pub orchestrator_devin_mode: Option<String>,
    pub unset_devin_mode: String,
    /// What the bot itself uses while nothing is chosen.
    pub unset_orchestrator: String,
    pub unavailable_modes: Vec<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct BotDetail {
    pub bot_id: String,
    pub org_id: String,
    pub devin_id: String,
    pub name: String,
    pub avatar_url: String,
    pub archived: bool,
    pub can_configure: bool,
    pub can_manage: bool,
    pub can_share: bool,
    pub shared: bool,
    pub spawned_session_count: u64,
    pub slack_dm_scope: String,
    pub teams_message_access: String,
    pub auto_approve_automations: bool,
    pub inbox: Option<BotInboxBoard>,
    pub memory_files: Vec<BotMemoryFile>,
    pub budget: Option<BotBudget>,
    pub modes: Option<BotModes>,
    pub working_summary: Option<String>,
    pub working_count: u64,
    pub session_status: String,
}

/// A day on the activity chart.
#[derive(Clone, Debug, Default)]
pub struct ActivityDay {
    pub date: String,
    pub sessions: u64,
    pub prs_opened: u64,
    pub prs_merged: u64,
    pub lines: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Activity {
    pub start: String,
    pub end: String,
    pub days: Vec<ActivityDay>,
}

#[derive(Clone, Debug)]
pub struct CloudSession {
    pub pinned: bool,
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub done: bool,
    pub acus: f64,
    pub status: String,
    pub pull_request: Option<String>,
    pub space: String,
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct CloudPr {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub repo: String,
    pub author: String,
    pub updated_at: String,
    /// When the PR was opened and merged (empty if not merged), for the Activity and This month cards.
    pub created_at: String,
    pub merged_at: String,
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct CloudSnapshot {
    pub connected: bool,
    pub error: String,
    pub billing: CloudBilling,
    pub sessions: Vec<CloudSession>,
    pub prs: Vec<CloudPr>,
    pub activity: Option<Activity>,
    pub orgs: Vec<OrgInfo>,
    pub members: Vec<OrgMember>,
    pub bots: Vec<Bot>,
}

// Calls curl with -K - on stdin so Authorization tokens never appear on the command line.
pub fn curl_json(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Value, String> {
    curl_json_within(15, method, url, headers, body)
}

/// Like `curl_json`, for answers that take long.
pub fn curl_json_within(
    seconds: u32,
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Value, String> {
    // The URL goes into curl's config unescaped, so a quote or line break could add directives.
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || matches!(c, '"' | '\\')) {
        return Err("Refused unsafe API URL".into());
    }
    let mut cfg = format!(
        "url = \"{url}\"\nrequest = \"{method}\"\nproto = \"=https\"\nconnect-timeout = 8\nmax-time = {seconds}\n"
    );
    for (k, v) in headers {
        let escaped = v.replace('\\', "\\\\").replace('"', "\\\"");
        cfg.push_str(&format!("header = \"{k}: {escaped}\"\n"));
    }
    let body_file = if let Some(b) = body {
        let mut f = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec(b).map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        let p = f.path().display().to_string().replace('\\', "/");
        cfg.push_str(&format!("data-binary = \"@{p}\"\n"));
        Some(f)
    } else {
        None
    };

    let result = run_curl(&cfg);
    drop(body_file);
    result
}

fn run_curl(cfg: &str) -> Result<Value, String> {
    let mut child = crate::platform::curl()
        .args(["-q", "-sS", "-w", "\n%{http_code}", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl failed: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    let (resp_body, code_str) = stdout.rsplit_once('\n').unwrap_or((stdout.as_ref(), "0"));
    let code: u16 = code_str.trim().parse().unwrap_or(0);
    if !(200..300).contains(&code) {
        let err_snippet: String = resp_body.chars().take(180).collect();
        return Err(format!("HTTP {code}: {err_snippet}"));
    }
    serde_json::from_str(resp_body).map_err(|e| format!("Invalid JSON: {e}"))
}

/// Downloads binary content with the same stdin curl config used for API JSON, keeping tokens off the command line.
pub fn curl_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || matches!(c, '"' | '\\'))
    {
        return Err("Refused unsafe avatar URL".into());
    }
    let cfg = format!("url = \"{}\"
connect-timeout = 8
max-time = 15
", url);
    let mut child = crate::platform::curl()
        .args(["-fsSL", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl failed: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout)
}

/// Parses the timestamp formats returned by Devin ACP and api.devin.ai (RFC 3339, naive UTC, or a bare date).
pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(naive.and_utc());
    }
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d")
        .ok()?
        .and_hms_opt(0, 0, 0)
        .map(|naive| naive.and_utc())
}

pub fn format_relative_time(iso: &str) -> String {
    let Some(dt) = parse_time(iso) else {
        return iso.get(..10).unwrap_or(iso).to_string();
    };
    let secs = (Utc::now() - dt).num_seconds().max(0);
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        let m = secs / 60;
        if m == 1 {
            "1 minute ago".into()
        } else {
            format!("{m} minutes ago")
        }
    } else if secs < 86400 {
        let h = secs / 3600;
        if h == 1 {
            "1 hour ago".into()
        } else {
            format!("{h} hours ago")
        }
    } else if secs < 86400 * 30 {
        let d = secs / 86400;
        if d == 1 {
            "yesterday".into()
        } else {
            format!("{d} days ago")
        }
    } else if secs < 86400 * 60 {
        "last month".into()
    } else {
        format!("{} months ago", secs / (86400 * 30))
    }
}

#[cfg(test)]
pub fn parse_bots(v: &Value) -> Vec<Bot> {
    let list = v.as_array().or_else(|| v["bots"].as_array());
    list.into_iter()
        .flatten()
        .filter_map(|b| {
            Some(Bot {
                id: b["bot_id"].as_str().or_else(|| b["id"].as_str())?.to_string(),
                org_id: b["org_id"].as_str().unwrap_or_default().to_string(),
                name: b["name"].as_str().or_else(|| b["display_name"].as_str()).unwrap_or("Bot").to_string(),
                description: b["description"].as_str().unwrap_or_default().to_string(),
                devin_id: b["devin_id"].as_str().unwrap_or_default().to_string(),
                avatar_url: b["avatar_url"].as_str().unwrap_or_default().to_string(),
                enabled: b["enabled"].as_bool().unwrap_or(true),
                archived: b["archived"].as_bool().unwrap_or(false),
                pinned: b["pinned"].as_bool().unwrap_or(false),
                hidden: b["hidden"].as_bool().unwrap_or(false),
                shared: b["shared"].as_bool().unwrap_or(false),
                is_home: b["is_home"].as_bool().unwrap_or(false),
                can_configure: b["can_configure"].as_bool().unwrap_or(false),
                can_manage: b["can_manage"].as_bool().unwrap_or(false),
                spawned_session_count: b["spawned_session_count"].as_u64().unwrap_or(0),
                ..Default::default()
            })
        })
        .collect()
}

#[cfg(test)]
pub fn merge_poke_chats(bots: &mut [Bot], v: &Value) {
    let Some(chats) = v["chats"].as_array().or_else(|| v.as_array()) else { return };
    for chat in chats {
        let bot_id = chat["main_chat_of"].as_str().or_else(|| chat["bot_id"].as_str()).unwrap_or_default();
        if bot_id.is_empty() { continue; }
        let Some(bot) = bots.iter_mut().find(|b| b.id == bot_id) else { continue };
        bot.chat_id = chat["chat_id"].as_str().unwrap_or_default().to_string();
        bot.latest_message = chat["latest_message"].as_str().unwrap_or_default().to_string();
        bot.latest_message_at = chat["latest_message_at"].as_str().unwrap_or_default().to_string();
        bot.is_unread = chat["is_unread"].as_bool().unwrap_or(false);
        bot.message_count = chat["message_count"].as_u64().unwrap_or(0);
        bot.member_user_ids = chat["member_user_ids"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect();
    }
}

#[cfg(test)]
pub fn merge_inbox_summaries(bots: &mut [Bot], v: &Value) {
    let Some(inboxes) = v["inboxes"].as_array().or_else(|| v.as_array()) else { return };
    for inbox in inboxes {
        let bot_id = inbox["agent_bot_id"].as_str().unwrap_or_default();
        let Some(bot) = bots.iter_mut().find(|b| b.id == bot_id) else { continue };
        bot.inbox_board_id = inbox["board_id"].as_str().unwrap_or_default().to_string();
        bot.open_inbox_count = inbox["open_count"].as_u64().unwrap_or(0);
        bot.ask_count = inbox["ask_count"].as_u64().unwrap_or(0);
        bot.has_unseen_asks = inbox["has_unseen_asks"].as_bool().unwrap_or(false) || inbox["unseen_count"].as_u64().unwrap_or(0) > 0;
    }
}

#[cfg(test)]
pub fn parse_bot_inbox(board_val: &Value, item_sessions_val: Option<&Value>) -> Option<BotInboxBoard> {
    let board = &board_val["board"];
    let board_id = board["board_id"].as_str().or_else(|| board_val["board_id"].as_str())?.to_string();
    let mut labels = std::collections::HashMap::new();
    let mut categories = std::collections::HashMap::new();
    for st in board["statuses"].as_array().into_iter().flatten() {
        if let Some(id) = st["status_id"].as_str() {
            labels.insert(id.to_string(), st["label"].as_str().unwrap_or_default().to_string());
            categories.insert(id.to_string(), st["category"].as_str().unwrap_or_default().to_string());
        }
    }
    let mut links = std::collections::HashMap::new();
    let mut requests = std::collections::HashMap::new();
    if let Some(items) = item_sessions_val.and_then(|v| v["items"].as_array()) {
        for item in items {
            if let Some(tid) = item["ticket_id"].as_str() {
                if let Some(devin_id) = item["devin_id"].as_str().filter(|s| !s.is_empty()) {
                    links.insert(tid.to_string(), devin_id.to_string());
                }
                if let Some(request_id) = item["request_id"].as_str().filter(|s| !s.is_empty()) {
                    requests.insert(tid.to_string(), request_id.to_string());
                }
            }
        }
    }
    let tickets = board_val["tickets"].as_array().into_iter().flatten().filter_map(|t| {
        let ticket_id = t["ticket_id"].as_str()?.to_string();
        let status_id = t["status_id"].as_str().unwrap_or_default().to_string();
        Some(BotInboxTicket {
            linked_devin_id: links.get(&ticket_id).cloned(),
            request_id: requests.get(&ticket_id).cloned(),
            status_label: labels.get(&status_id).cloned().unwrap_or_else(|| status_id.clone()),
            status_category: categories.get(&status_id).cloned().unwrap_or_default(),
            ticket_id,
            title: crate::import::plain_title(t["title"].as_str().unwrap_or("Untitled")).to_string(),
            status_id,
            priority: t["priority"].as_i64().unwrap_or(0),
            created_at: t["created_at"].as_str().unwrap_or_default().to_string(),
            updated_at: t["updated_at"].as_str().unwrap_or_default().to_string(),
        })
    }).collect();
    Some(BotInboxBoard { board_id, org_id: board["org_id"].as_str().unwrap_or_default().to_string(), tickets })
}

#[cfg(test)]
pub fn parse_bot_memory(v: &Value) -> Vec<BotMemoryFile> {
    v["files"].as_array().into_iter().flatten().map(|f| BotMemoryFile {
        path: f["path"].as_str().unwrap_or_default().to_string(),
        content: f["content"].as_str().unwrap_or_default().to_string(),
        is_binary: f["isBinary"].as_bool().or_else(|| f["is_binary"].as_bool()).unwrap_or(false),
    }).collect()
}

#[cfg(test)]
pub fn parse_bot_budget(v: &Value) -> BotBudget {
    BotBudget {
        usage_acus: v["usage_acus"].as_f64().unwrap_or(0.),
        projected_usage_acus: v["projected_usage_acus"].as_f64().unwrap_or(0.),
        acu_limit: v["acu_limit"].as_f64(),
        effective_acu_limit: v["effective_acu_limit"].as_f64(),
        window_start: v["window_start"].as_str().unwrap_or_default().to_string(),
        window_end: v["window_end"].as_str().unwrap_or_default().to_string(),
        enforced: v["enforced"].as_bool().unwrap_or(false),
        owner_pays: v["owner_pays"].as_bool().unwrap_or(false),
        payer_name: v["payer_user_name"].as_str().or_else(|| v["payer_name"].as_str()).unwrap_or_default().to_string(),
    }
}

impl BotModes {
    /// The mode the bot talks with.
    pub fn orchestrator(&self) -> &str {
        let chosen = self.orchestrator_devin_mode.as_deref().filter(|mode| !mode.is_empty());
        chosen.or(Some(self.unset_orchestrator.as_str())).filter(|mode| !mode.is_empty()).unwrap_or("normal")
    }

    /// The mode of the sessions it starts.
    pub fn sessions(&self) -> &str {
        [&self.default_devin_mode, &self.unset_devin_mode]
            .into_iter()
            .find(|mode| !mode.is_empty())
            .map_or("normal", String::as_str)
    }
}

#[cfg(test)]
pub fn parse_bot_modes(default_val: Option<&Value>, orch_val: Option<&Value>) -> BotModes {
    let mode_from = |v: Option<&Value>, keys: &[&str]| -> String {
        v.and_then(|v| keys.iter().find_map(|k| v[k].as_str()).or_else(|| v.as_str())).unwrap_or_default().to_string()
    };
    let modes_from = |v: Option<&Value>| -> Vec<String> {
        v.and_then(|v| v["unavailable_devin_modes"].as_array().or_else(|| v["unavailable_modes"].as_array()).or_else(|| v["unavailableModes"].as_array()))
            .into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect()
    };
    BotModes {
        default_devin_mode: mode_from(default_val, &["default_devin_mode", "mode"]),
        orchestrator_devin_mode: orch_val.and_then(|v| v["orchestrator_devin_mode"].as_str().or_else(|| v.as_str()).filter(|s| !s.is_empty()).map(str::to_owned)),
        unset_devin_mode: mode_from(default_val, &["unset_devin_mode"]),
        unset_orchestrator: mode_from(orch_val, &["unset_devin_mode"]),
        unavailable_modes: modes_from(orch_val).into_iter().chain(modes_from(default_val)).collect(),
    }
}

#[allow(dead_code)]
#[cfg(test)]
pub fn parse_session_info(v: &Value) -> Option<CloudSession> {
    let id = v["devin_id"].as_str().or_else(|| v["session_id"].as_str()).or_else(|| v["id"].as_str())?;
    Some(CloudSession {
        pinned: v["is_pinned"].as_bool().unwrap_or(false),
        id: id.to_string(),
        title: v["title"].as_str().filter(|s| !s.is_empty()).map_or(id, crate::import::plain_title).to_string(),
        updated_at: v["updated_at"].as_str().or_else(|| v["created_at"].as_str()).unwrap_or_default().to_string(),
        done: v["is_done"].as_bool().unwrap_or_else(|| v["status"].as_str().is_some_and(|s| matches!(s, "done" | "finished" | "completed"))),
        acus: v["acu_usage"].as_f64().or_else(|| v["acus"].as_f64()).unwrap_or(0.),
        status: v["status_enum"].as_str().or_else(|| v["status"].as_str()).unwrap_or_default().to_string(),
        pull_request: None,
        space: String::new(),
        unread: v["is_unread"].as_bool().unwrap_or(false),
    })
}

pub fn extract_bot_accent_rgb(avatar_url: &str) -> Option<[u8; 3]> {
    let lower = avatar_url.to_ascii_lowercase();
    let pos = lower.find("hex2-")? + 5;
    let hex = lower.get(pos..pos + 6)?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn format_devin_mode(raw: &str) -> String {
    match raw {
        "" | "normal" => return "Normal".into(),
        "fast" => return "Fast".into(),
        "max" => return "Max".into(),
        "lite" => return "Lite".into(),
        "gpt-6-3-astra" => return "GPT-6.3 Astra".into(),
        _ => {}
    }
    let mut out = Vec::new();
    let mut it = raw.split('-').peekable();
    while let Some(part) = it.next() {
        if part.is_empty() { continue; }
        let lower = part.to_ascii_lowercase();
        let mut word = match lower.as_str() {
            "gpt" => "GPT".into(),
            "swe" => "SWE".into(),
            _ => {
                let mut chars = lower.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => lower.clone(),
                }
            }
        };
        if matches!(lower.as_str(), "gpt" | "claude" | "swe") {
            let mut version = Vec::new();
            while it.peek().is_some_and(|n| n.chars().all(|c| c.is_ascii_digit())) {
                version.push(it.next().unwrap());
            }
            if !version.is_empty() {
                word.push('-');
                word.push_str(&version.join("."));
            }
        }
        out.push(word);
    }
    out.join(" ")
}

// Keep the local bot editor independent of private Devin services.
pub const BOTS_DISABLED: &str = "Cloud bots are unavailable in Revin. Use a local bot or open Devin.";

pub fn upload_bot_avatar(_org_id: &str, _png: &[u8], _key: Option<&str>) -> Result<String, String> {
    Err(BOTS_DISABLED.into())
}

pub fn fetch_bot_detail(_bot_id: &str, _org_id: &str, _inbox_board_id: &str) -> Result<BotDetail, String> {
    Err(BOTS_DISABLED.into())
}

pub fn ensure_bot_session(_bot_id: &str, _org_id: &str, _initial_message: Option<&str>) -> Result<String, String> {
    Err(BOTS_DISABLED.into())
}

pub fn patch_bot(_bot_id: &str, _org_id: &str, _body: Value) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub fn set_bot_archived(_bot_id: &str, _org_id: &str, _archived: bool) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub fn set_bot_default_mode(_bot_id: &str, _org_id: &str, _mode: Option<&str>) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub fn fetch_bot_modes(_org_id: &str) -> Result<crate::bot_modes::Catalog, String> {
    Err(BOTS_DISABLED.into())
}

pub fn set_bot_orchestrator_mode(_bot_id: &str, _org_id: &str, _mode: Option<&str>) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub fn set_bot_budget_limit(_bot_id: &str, _org_id: &str, _acu_limit: Option<f64>) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub fn mark_bot_chat_read(_chat_id: &str, _org_id: &str) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub fn inbox_ticket_action(_org_id: &str, _board_id: &str, _ticket_id: &str, _action: &str, _body: Option<Value>) -> Result<(), String> {
    Err(BOTS_DISABLED.into())
}

pub enum CloudEvent {
    Snapshot(CloudSnapshot),
    Archived(Result<String, String>),
}

#[derive(Default)]
pub struct CloudState {
    pub snap: CloudSnapshot,
    pub loading: bool,
    /// Organization picked in Settings; empty means the primary one.
    pub org_pref: String,
    rx: Option<Receiver<CloudEvent>>,
    archives: Vec<Receiver<CloudEvent>>,
    refresh_after_archive: Option<Context>,
}

impl CloudState {
    fn send_bg<F>(ctx: Context, f: F) -> Receiver<CloudEvent>
    where
        F: FnOnce() -> CloudEvent + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let ev = f();
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
        rx
    }

    pub fn refresh(&mut self, ctx: Context) {
        if !self.archives.is_empty() {
            self.refresh_after_archive = Some(ctx);
            return;
        }
        self.loading = true;
        let org_pref = self.org_pref.clone();
        self.rx = Some(Self::send_bg(ctx, move || {
            CloudEvent::Snapshot(api::fetch_snapshot(&org_pref))
        }));
    }

    pub fn archive_session(&mut self, ctx: Context, id: String) {
        let org_hint = self.snap.billing.org_id.clone();
        self.rx = None;
        self.loading = false;
        self.refresh_after_archive = Some(ctx.clone());
        self.archives.push(Self::send_bg(ctx, move || {
            let res = api::Access::load(&org_hint).and_then(|access| access.archive(&id)).map(|_| id);
            CloudEvent::Archived(res)
        }));
    }

    pub fn poll(&mut self) -> Option<CloudEvent> {
        let ev = if self.archives.is_empty() {
            self.rx.as_ref()?.try_recv().ok()?
        } else {
            let (i, event) =
                self.archives
                    .iter()
                    .enumerate()
                    .find_map(|(i, rx)| match rx.try_recv() {
                        Ok(event) => Some((i, event)),
                        Err(mpsc::TryRecvError::Disconnected) => Some((
                            i,
                            CloudEvent::Archived(Err("Archive request interrupted".into())),
                        )),
                        Err(mpsc::TryRecvError::Empty) => None,
                    })?;
            self.archives.swap_remove(i);
            if let Some(ctx) = self.refresh_after_archive.take() {
                ctx.request_repaint();
                self.refresh(ctx);
            }
            event
        };
        match &ev {
            CloudEvent::Snapshot(s) => {
                self.rx = None;
                self.snap = s.clone();
                self.loading = false;
            }
            CloudEvent::Archived(Ok(id)) => {
                self.snap.sessions.retain(|s| s.id != *id);
            }
            CloudEvent::Archived(Err(_)) => {}
        }
        Some(ev)
    }
}

pub fn open_url(url: &str) {
    crate::platform::open_url(url);
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    #[test]
    fn cloud_bot_actions_are_disabled() {
        assert_eq!(upload_bot_avatar("", &[], None).unwrap_err(), BOTS_DISABLED);
        assert_eq!(ensure_bot_session("", "", None).unwrap_err(), BOTS_DISABLED);
    }

    #[test]
    fn parses_rich_bots_chats_and_inbox_summaries() {
        let bots = parse_bots(&json!([
            {"bot_id":"bot-1","org_id":"org-1","name":"Vera","avatar_url":"https://x/devin-avatar-led-d3r308-hex2-c40075.png","devin_id":"devin-1","enabled":true,"pinned":true,"hidden":false,"can_configure":true,"can_manage":true,"shared":true,"is_home":true}
        ]));
        assert_eq!(bots[0].id, "bot-1");
        assert!(bots[0].can_configure);
        assert_eq!(bots[0].avatar_url, "https://x/devin-avatar-led-d3r308-hex2-c40075.png");
        let legacy = parse_bots(&json!({"bots":[{"id":"b2","display_name":"Factory","description":"Builds"}]}));
        assert_eq!(legacy[0].name, "Factory");

        let mut bots = bots;
        merge_poke_chats(&mut bots, &json!({"chats":[{"chat_id":"chat-1","main_chat_of":"bot-1","latest_message":"**That** track","latest_message_at":"2026-01-01T00:00:00Z","is_unread":true,"message_count":19,"member_user_ids":["u1","u2"]}]}));
        assert_eq!(bots[0].chat_id, "chat-1");
        assert!(bots[0].is_unread);
        assert_eq!(bots[0].member_user_ids, vec!["u1", "u2"]);
        merge_inbox_summaries(&mut bots, &json!({"inboxes":[{"board_id":"board-1","agent_bot_id":"bot-1","open_count":2,"ask_count":1,"unseen_count":1,"has_unseen_asks":true}]}));
        assert_eq!(bots[0].inbox_board_id, "board-1");
        assert_eq!(bots[0].open_inbox_count, 2);
        assert!(bots[0].has_unseen_asks);
    }

    #[test]
    fn parses_bot_detail_payloads() {
        let board = json!({
            "board":{"board_id":"board-1","org_id":"org-1","statuses":[
                {"status_id":"s1","category":"started","label":"Active"},
                {"status_id":"s2","category":"backlog","label":"On hold"},
                {"status_id":"s3","category":"completed","label":"Done"}
            ]},
            "tickets":[
                {"ticket_id":"t1","title":"Question","status_id":"s1","priority":1,"created_at":"c","updated_at":"u"},
                {"ticket_id":"t2","title":"Later","status_id":"s2","priority":2,"created_at":"c","updated_at":"u"},
                {"ticket_id":"t3","title":"Finished","status_id":"s3","priority":3,"created_at":"c","updated_at":"u"}
            ]
        });
        let items = json!({"items":[{"ticket_id":"t1","devin_id":"devin-child","request_id":"req-1"}]});
        let parsed = parse_bot_inbox(&board, Some(&items)).unwrap();
        assert_eq!(parsed.tickets.len(), 3);
        assert_eq!(parsed.tickets[0].status_category, "started");
        assert_eq!(parsed.tickets[1].status_label, "On hold");
        assert_eq!(parsed.tickets[0].linked_devin_id.as_deref(), Some("devin-child"));
        assert_eq!(parsed.tickets[0].request_id.as_deref(), Some("req-1"));

        let files = parse_bot_memory(&json!({"files":[{"path":"MEMORY.md","content":"remember","isBinary":false}]}));
        assert_eq!(files[0].path, "MEMORY.md");
        assert!(!files[0].is_binary);
        let budget = parse_bot_budget(&json!({"usage_acus":3.375,"projected_usage_acus":4.0,"acu_limit":10.0,"effective_acu_limit":8.0,"window_start":"2026-01-01","window_end":"2026-02-01","enforced":true,"owner_pays":true,"payer_user_name":"Ada"}));
        assert_eq!(budget.usage_acus, 3.375);
        assert_eq!(budget.effective_acu_limit, Some(8.0));
        assert_eq!(budget.payer_name, "Ada");
        let modes = parse_bot_modes(Some(&json!({"default_devin_mode":"gpt-6-3-astra"})), Some(&json!({"orchestrator_devin_mode":"normal","unavailable_modes":["max"]})));
        assert_eq!(modes.default_devin_mode, "gpt-6-3-astra");
        assert_eq!(modes.orchestrator_devin_mode.as_deref(), Some("normal"));
        assert_eq!(modes.unavailable_modes, vec!["max"]);
        let sess = parse_session_info(&json!({"devin_id":"devin-x","title":"Child","created_at":"c","updated_at":"u","is_done":true,"status":"done"})).unwrap();
        assert_eq!(sess.id, "devin-x");
        assert!(sess.done);
    }

    #[test]
    fn extracts_bot_accent_and_formats_modes() {
        assert_eq!(extract_bot_accent_rgb("https://cdn/x/devin-avatar-led-d3r308-hex2-c40075.png"), Some([0xc4, 0x00, 0x75]));
        assert_eq!(extract_bot_accent_rgb("https://cdn/x/hex2-A0B1C2.png"), Some([0xa0, 0xb1, 0xc2]));
        assert_eq!(extract_bot_accent_rgb("avatar.png"), None);
        assert_eq!(format_devin_mode(""), "Normal");
        assert_eq!(format_devin_mode("normal"), "Normal");
        assert_eq!(format_devin_mode("gpt-6-3-astra"), "GPT-6.3 Astra");
        assert_eq!(format_devin_mode("fast"), "Fast");
        assert_eq!(format_devin_mode("max"), "Max");
        assert_eq!(format_devin_mode("lite"), "Lite");
        assert_eq!(format_devin_mode("claude-4-5-sonnet"), "Claude-4.5 Sonnet");
        assert_eq!(format_devin_mode("swe-2-1-medium"), "SWE-2.1 Medium");
    }

    #[test]
    fn curl_bytes_rejects_non_http_and_injected_urls() {
        assert!(curl_bytes("file:///etc/passwd").is_err());
        assert!(curl_bytes("https://example.com/a\"\noutput = \"pwn").is_err());
    }

    #[test]
    fn curl_json_rejects_injected_and_plain_http_urls() {
        for url in ["https://api.github.com/a\"\nurl = \"https://evil.example", "https://a\\b", "http://api.github.com/user"] {
            assert_eq!(curl_json("GET", url, &[], None).unwrap_err(), "Refused unsafe API URL", "{url}");
        }
    }

}
