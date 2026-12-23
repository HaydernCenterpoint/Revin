use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use crate::ui::Context;
use serde_json::{Value, json};
pub mod connections;
pub mod notifications;
pub mod quota;
use std::{
    fs,
    io::Write,
    process::Stdio,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default)]
pub struct Credentials {
    pub api_key: String,
    pub api_server_url: String,
    pub devin_api_url: String,
    pub devin_webapp_host: String,
    pub org_id: String,
}

impl Credentials {
    pub fn load() -> Option<Self> {
        // Written by the Devin desktop app and `devin auth login` in the per-user config folder.
        let devin_dir = crate::platform::config_dir().join("Devin");
        let cred_path = devin_dir.join("credentials.toml");
        let raw = fs::read_to_string(&cred_path).ok()?;
        let mut creds = parse_credentials_toml(&raw)?;
        let cfg_path = devin_dir.join("config.json");
        if let Ok(cfg_raw) = fs::read_to_string(&cfg_path)
            && let Ok(v) = serde_json::from_str::<Value>(&cfg_raw)
            && let Some(oid) = v["devin"]["org_id"].as_str()
        {
            creds.org_id = oid.to_string();
        }
        Some(creds)
    }
}

pub fn parse_credentials_toml(raw: &str) -> Option<Credentials> {
    let mut c = Credentials {
        api_server_url: "https://server.codeium.com".into(),
        devin_api_url: "https://api.devin.ai".into(),
        devin_webapp_host: "app.devin.ai".into(),
        ..Default::default()
    };
    for line in raw.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let Some((k, v)) = s.split_once('=') else {
            continue;
        };
        let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
        match k.trim() {
            "windsurf_api_key" => c.api_key = val,
            "api_server_url" if !val.is_empty() => {
                c.api_server_url = val.trim_end_matches('/').into()
            }
            "devin_api_url" if !val.is_empty() => {
                c.devin_api_url = val.trim_end_matches('/').into()
            }
            "devin_webapp_host" if !val.is_empty() => c.devin_webapp_host = val,
            _ => {}
        }
    }
    if c.api_key.is_empty() { None } else { Some(c) }
}

#[derive(Clone, Debug, Default)]
pub struct CloudBilling {
    pub org_id: String,
    pub org_name: String,
    pub account_id: String,
    pub plan_name: String,
    pub teams_tier: String,
    pub subscription_slug: String,
    pub subscription_status: String,
    pub credit_balance: f64,
    pub available_flex_credits: i64,
    pub overage_dollars: f64,
    pub daily_quota_pct: Option<i64>,
    pub weekly_quota_pct: Option<i64>,
    pub reset_label: String,
    pub total_acus: f64,
    pub total_dollars: f64,
    pub enabled_models_count: usize,
    pub total_client_models: usize,
    pub user_name: String,
    pub user_email: String,
    pub user_id: String,
    /// Spend this billing cycle from /personal-analytics/usage-limit, in dollars or ACUs.
    pub cycle_used: Option<f64>,
    pub cycle_limit: Option<f64>,
    pub cycle_in_dollars: bool,
    pub cycle_resets: String,
    /// Current billing cycle as local dates [start, end), used to bucket local sessions into "This month".
    pub cycle_window: Option<(NaiveDate, NaiveDate)>,
    /// When the weekly quota resets, as a Unix timestamp (0 if unknown).
    pub weekly_reset_unix: i64,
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
pub struct BotTemplate {
    pub template_id: String,
    pub name: String,
    pub description: String,
    pub tier: String,
    pub icon: String,
    pub avatar_url: String,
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

/// One day of /personal-analytics/activity.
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
        .args(["-sS", "-w", "\n%{http_code}", "-K", "-"])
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

/// Store a bot picture and return its URL. `key` names a built-in cog, so other clients draw it live.
pub fn upload_bot_avatar(org_id: &str, png: &[u8], key: Option<&str>) -> Result<String, String> {
    let creds = Credentials::load().ok_or("No Devin credentials found")?;
    let token = exchange_devin_token(&creds)?;
    let org = if org_id.is_empty() { &creds.org_id } else { org_id };
    let mut file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    file.write_all(png).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    let path = file.path().display().to_string().replace('\\', "/");
    let mut cfg = format!(
        "url = \"{}/{org}/automations/slack-bot-icon\"\nconnect-timeout = 8\nmax-time = 40\n",
        creds.devin_api_url
    );
    let auth = format!("Bearer {token}");
    for (name, value) in api_headers(&auth, org) {
        // curl sets the multipart content type itself, with its boundary.
        if !name.eq_ignore_ascii_case("content-type") {
            cfg.push_str(&format!("header = \"{name}: {value}\"\n"));
        }
    }
    cfg.push_str(&format!(
        "form = \"file=@\\\"{path}\\\";type=image/png;filename=avatar.png\"\n"
    ));
    if let Some(key) = key {
        cfg.push_str(&format!("form-string = \"avatar_key={key}\"\n"));
    }
    let v = run_curl(&cfg)?;
    v["url"]
        .as_str()
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "The upload did not return a picture".into())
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

pub fn exchange_devin_token(creds: &Credentials) -> Result<String, String> {
    if creds.api_key.starts_with("devin-session-token$") {
        return Ok(creds.api_key.clone());
    }
    static CACHE: OnceLock<Mutex<Option<(String, String, Instant)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some((key, tok, at)) = guard.as_ref()
        && key == &creds.api_key
        && at.elapsed() < Duration::from_secs(600)
    {
        return Ok(tok.clone());
    }
    let url = format!(
        "{}/exa.seat_management_pb.SeatManagementService/GetSelfDevinSessionToken",
        creds.api_server_url
    );
    let body = json!({
        "metadata": {
            "apiKey": creds.api_key,
            "ideName": "windsurf",
            "ideVersion": "1.141.2",
            "extensionVersion": "0.2.0"
        }
    });
    let res = curl_json(
        "POST",
        &url,
        &[
            ("Content-Type", "application/json"),
            ("Connect-Protocol-Version", "1"),
            ("X-Api-Key", &creds.api_key),
        ],
        Some(&body),
    )?;
    let token = res["sessionToken"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "Empty Devin session token".to_string())?;
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((creds.api_key.clone(), token.clone(), Instant::now()));
    }
    Ok(token)
}

pub fn format_unix_reset(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    Utc.timestamp_opt(ts, 0)
        .single()
        .map(|dt| format!("Resets {}", dt.with_timezone(&Local).format("%b %-d")))
        .unwrap_or_default()
}

/// IANA zone for the local UTC offset, e.g. Etc/GMT-7 for UTC+7 (the Etc/ signs are inverted).
fn local_timezone() -> String {
    let secs = Local::now().offset().local_minus_utc();
    if secs == 0 || secs % 3600 != 0 {
        return "UTC".into();
    }
    format!("Etc/GMT{:+}", -secs / 3600)
}

pub fn parse_activity(v: &Value) -> Option<Activity> {
    let count = |day: &Value, key: &str| day[key].as_u64().unwrap_or(0);
    let days = v["days"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|day| {
            Some(ActivityDay {
                date: day["date"].as_str()?.to_string(),
                sessions: count(day, "sessions"),
                prs_opened: count(day, "prs_opened"),
                prs_merged: count(day, "prs_merged"),
                lines: count(day, "lines_changed"),
            })
        })
        .collect();
    Some(Activity {
        start: v["start"].as_str()?.to_string(),
        end: v["end"].as_str()?.to_string(),
        days,
    })
}

/// Reads /personal-analytics/usage-limit the way the Devin Usage widget does:
/// orgs billed in dollars report cents, everyone else reports ACUs.
pub fn parse_usage_limit(v: &Value, billing: &mut CloudBilling) {
    billing.cycle_in_dollars =
        v["limit_unit"].as_str() == Some("dollars") && v["cycle_usage_cents"].is_number();
    if billing.cycle_in_dollars {
        billing.cycle_used = v["cycle_usage_cents"].as_f64().map(|c| c / 100.);
        billing.cycle_limit = v["cycle_limit_cents"].as_f64().map(|c| c / 100.);
    } else {
        billing.cycle_used = v["cycle_usage"].as_f64();
        billing.cycle_limit = v["cycle_usage_limit"].as_f64();
    }
    billing.cycle_resets = v["cycle_end"]
        .as_str()
        .and_then(parse_time)
        .map(|t| t.with_timezone(&Local).format("%b %-d").to_string())
        .unwrap_or_default();
    let local_day = |key: &str| {
        v[key]
            .as_str()
            .and_then(parse_time)
            .map(|t| t.with_timezone(&Local).date_naive())
    };
    billing.cycle_window = local_day("cycle_start").zip(local_day("cycle_end"));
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

pub fn parse_user_status(v: &Value, billing: &mut CloudBilling) {
    let us = &v["userStatus"];
    billing.user_name = us["name"].as_str().unwrap_or_default().to_string();
    billing.user_id = us["userId"].as_str().unwrap_or_default().to_owned();
    billing.user_email = us["email"].as_str().unwrap_or_default().to_string();
    let ps = &us["planStatus"];
    let pi = &ps["planInfo"];
    if let Some(p) = pi["planName"].as_str() {
        billing.plan_name = p.to_string();
    }
    if let Some(t) = pi["teamsTier"].as_str() {
        billing.teams_tier = t.to_string();
    }
    billing.available_flex_credits = ps["availableFlexCredits"].as_i64().unwrap_or(0);
    let parse_unix = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<i64>().ok())
            .or_else(|| v.as_i64())
            .unwrap_or(0)
    };
    let parse_pct = |v: &Value| {
        v.as_i64()
            .or_else(|| v.as_f64().map(|n| n.round() as i64))
            .or_else(|| {
                v.as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .map(|n| n.round() as i64)
            })
    };
    let hide_daily = pi["hideDailyQuota"].as_bool().unwrap_or(false);
    let weekly_reset = parse_unix(&ps["weeklyQuotaResetAtUnix"]);
    let daily_reset = parse_unix(&ps["dailyQuotaResetAtUnix"]);
    // Proto3 JSON omits integer 0 when remaining quota is exhausted.
    billing.daily_quota_pct = if hide_daily {
        None
    } else {
        parse_pct(&ps["dailyQuotaRemainingPercent"]).or_else(|| (daily_reset > 0).then_some(0))
    };
    billing.weekly_quota_pct = parse_pct(&ps["weeklyQuotaRemainingPercent"])
        .or_else(|| (weekly_reset > 0 && hide_daily).then_some(0));
    if let Some(micros) = ps["overageBalanceMicros"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| ps["overageBalanceMicros"].as_f64())
    {
        billing.overage_dollars = micros / 1_000_000.0;
    }
    let reset_ts = if billing.weekly_quota_pct.is_some() {
        weekly_reset
    } else if daily_reset > 0 {
        daily_reset
    } else {
        weekly_reset
    };
    if reset_ts > 0 {
        billing.reset_label = format_unix_reset(reset_ts);
    }
    billing.weekly_reset_unix = if billing.weekly_quota_pct.is_some() {
        weekly_reset
    } else {
        0
    };
    if let Some(cmcs) = us["cascadeModelConfigData"]["clientModelConfigs"].as_array() {
        billing.total_client_models = cmcs.len();
        billing.enabled_models_count = cmcs
            .iter()
            .filter(|m| !m["disabled"].as_bool().unwrap_or(false))
            .count();
    }
}

pub fn parse_cloud_sessions(v: &Value) -> Vec<CloudSession> {
    let mut out: Vec<CloudSession> = Vec::new();
    let mut indices = std::collections::HashMap::<String, usize>::new();
    let mut push_arr = |arr: &Value, is_done: bool, pinned: bool, space: &str| {
        let Some(list) = arr.as_array() else {
            return;
        };
        for item in list {
            let Some(id) = item["devin_id"]
                .as_str()
                .or_else(|| item["session_id"].as_str())
                .or_else(|| item["id"].as_str())
            else {
                continue;
            };
            // Virtual sections and folders can contain the same session.
            let pinned = pinned || item["is_pinned"].as_bool().unwrap_or(false);
            if let Some(&index) = indices.get(id) {
                out[index].pinned |= pinned;
                if !space.is_empty() {
                    out[index].space = space.to_owned();
                }
                continue;
            }
            indices.insert(id.to_owned(), out.len());
            let title = item["title"]
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(id)
                .to_string();
            let created = item["created_at"].as_str().unwrap_or_default().to_string();
            let updated = item["updated_at"].as_str().unwrap_or(&created).to_string();
            let acus = item["acu_usage"]
                .as_f64()
                .or_else(|| item["acus"].as_f64())
                .unwrap_or(0.0);
            out.push(CloudSession {
                pinned,
                id: id.to_string(),
                title,
                updated_at: updated,
                done: is_done,
                status: item["status_enum"].as_str().unwrap_or_default().to_owned(),
                space: space.to_owned(),
                unread: item["is_unread"].as_bool().unwrap_or_default(),
                pull_request: item["pull_requests"].as_array().and_then(|prs| {
                    if prs.is_empty() {
                        return Some("No PR".into());
                    }
                    let pr = &prs[0];
                    if pr["merged_at"].as_str().is_some_and(|date| !date.is_empty()) {
                        return Some("Merged".into());
                    }
                    match pr["state"].as_str()?.to_ascii_lowercase().as_str() {
                        "open" => Some("Open".into()),
                        "merged" => Some("Merged".into()),
                        "closed" => Some("Closed".into()),
                        _ => None,
                    }
                }),
                acus,
            });
        }
    };

    if let Some(vs) = v["virtual_sections"].as_array() {
        for sec in vs {
            let is_done = sec["key"].as_str() == Some("done");
            push_arr(&sec["sessions"], is_done, sec["key"] == "pinned", "");
        }
    }
    if let Some(folders) = v["folders"].as_array() {
        for f in folders {
            push_arr(
                &f["sessions"],
                f["archived"].as_bool().unwrap_or(false),
                false,
                f["name"].as_str().unwrap_or_default(),
            );
        }
    }
    out
}

pub fn parse_cloud_prs(v: &Value) -> Vec<CloudPr> {
    let arr = v["prs"].as_array().or_else(|| v.as_array());
    let Some(list) = arr else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|p| {
            let title = p["title"].as_str()?.to_string();
            let number = p["number"].as_u64().unwrap_or(0);
            let state = if p["merged_at"].as_str().is_some_and(|s| !s.is_empty()) {
                "MERGED".to_string()
            } else {
                p["state"].as_str().unwrap_or("OPEN").to_uppercase()
            };
            let repo = p["repo_full_name"].as_str().unwrap_or_default().to_string();
            let author = p["user"]["login"]
                .as_str()
                .or_else(|| p["author"].as_str())
                .unwrap_or(&repo)
                .to_string();
            let updated_at = p["updated_at"].as_str().unwrap_or_default().to_string();
            let url = p["html_url"]
                .as_str()
                .or_else(|| p["pr_url"].as_str())
                .unwrap_or_default()
                .to_string();
            Some(CloudPr {
                number,
                title,
                state,
                repo,
                author,
                updated_at,
                created_at: p["created_at"].as_str().unwrap_or_default().to_string(),
                merged_at: p["merged_at"].as_str().unwrap_or_default().to_string(),
                url,
            })
        })
        .collect()
}

pub fn parse_orgs(v: &Value) -> Vec<OrgInfo> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            Some(OrgInfo {
                org_id: o["org_id"].as_str()?.to_string(),
                name: o["display_name"]
                    .as_str()
                    .or_else(|| o["name"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                member_count: o["member_count"].as_u64().unwrap_or(0),
                is_primary: o["is_primary_org"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

pub fn parse_members(v: &Value) -> Vec<OrgMember> {
    let text = |m: &Value, key: &str| m[key].as_str().unwrap_or_default().to_string();
    v.as_array()
        .into_iter()
        .flatten()
        .map(|m| OrgMember {
            name: m["preferred_name"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| text(m, "name")),
            email: text(m, "email"),
            roles: m["roles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r.as_str().or_else(|| r["name"].as_str()).map(str::to_owned))
                .collect(),
            seat_type: text(m, "seat_type"),
        })
        .collect()
}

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
            title: t["title"].as_str().unwrap_or("Untitled").to_string(),
            status_id,
            priority: t["priority"].as_i64().unwrap_or(0),
            created_at: t["created_at"].as_str().unwrap_or_default().to_string(),
            updated_at: t["updated_at"].as_str().unwrap_or_default().to_string(),
        })
    }).collect();
    Some(BotInboxBoard { board_id, org_id: board["org_id"].as_str().unwrap_or_default().to_string(), tickets })
}

pub fn parse_bot_memory(v: &Value) -> Vec<BotMemoryFile> {
    v["files"].as_array().into_iter().flatten().map(|f| BotMemoryFile {
        path: f["path"].as_str().unwrap_or_default().to_string(),
        content: f["content"].as_str().unwrap_or_default().to_string(),
        is_binary: f["isBinary"].as_bool().or_else(|| f["is_binary"].as_bool()).unwrap_or(false),
    }).collect()
}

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

pub fn parse_bot_templates(v: &Value) -> Vec<BotTemplate> {
    v["templates"].as_array().or_else(|| v.as_array()).into_iter().flatten().map(|t| BotTemplate {
        template_id: t["template_id"].as_str().or_else(|| t["id"].as_str()).unwrap_or_default().to_string(),
        name: t["name"].as_str().unwrap_or_default().to_string(),
        description: t["description"].as_str().unwrap_or_default().to_string(),
        tier: t["tier"].as_str().unwrap_or_default().to_string(),
        icon: t["icon"].as_str().unwrap_or_default().to_string(),
        avatar_url: t["avatar_url"].as_str().unwrap_or_default().to_string(),
    }).filter(|t| !t.template_id.is_empty()).collect()
}

#[allow(dead_code)]
pub fn parse_session_info(v: &Value) -> Option<CloudSession> {
    let id = v["devin_id"].as_str().or_else(|| v["session_id"].as_str()).or_else(|| v["id"].as_str())?;
    Some(CloudSession {
        pinned: v["is_pinned"].as_bool().unwrap_or(false),
        id: id.to_string(),
        title: v["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(id).to_string(),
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

fn api_headers<'a>(token: &'a str, org_id: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut h = vec![("Authorization", token), ("Accept", "application/json"), ("Content-Type", "application/json")];
    if !org_id.is_empty() { h.push(("x-cog-org-id", org_id)); }
    h
}

fn api_json(method: &str, url: &str, org_id: &str, body: Option<&Value>) -> Result<Value, String> {
    let creds = Credentials::load().ok_or("No Devin credentials found")?;
    let tok = exchange_devin_token(&creds)?;
    let org = if org_id.is_empty() { creds.org_id.clone() } else { org_id.to_string() };
    let auth = format!("Bearer {tok}");
    let headers = api_headers(&auth, &org);
    curl_json(method, &format!("{}{url}", creds.devin_api_url), &headers, body)
}

pub fn fetch_bot_detail(bot_id: &str, org_id: &str, inbox_board_id: &str) -> Result<BotDetail, String> {
    let creds = Credentials::load().ok_or("No Devin credentials found")?;
    let token = exchange_devin_token(&creds)?;
    let effective_org = if org_id.is_empty() { creds.org_id.clone() } else { org_id.to_string() };
    let auth = format!("Bearer {token}");
    let headers = api_headers(&auth, &effective_org);
    let base = creds.devin_api_url.as_str();
    let hdrs = headers.as_slice();

    let (
        bot,
        session,
        working,
        memory,
        budget,
        default_mode,
        orch_mode,
        board,
        item_sessions,
    ) = thread::scope(|scope| {
        let bot_h = scope.spawn(|| {
            curl_json("GET", &format!("{base}/poke/bots/{bot_id}"), hdrs, None)
        });
        let session_h = scope.spawn(|| {
            curl_json("GET", &format!("{base}/poke/bots/{bot_id}/session"), hdrs, None)
        });
        let working_h = scope.spawn(|| {
            curl_json(
                "GET",
                &format!("{base}/poke/bots/{bot_id}/session/working-summary"),
                hdrs,
                None,
            )
        });
        let memory_h = scope.spawn(|| {
            curl_json("GET", &format!("{base}/poke/bots/{bot_id}/memory/files"), hdrs, None)
        });
        let budget_h = scope.spawn(|| {
            curl_json("GET", &format!("{base}/poke/bots/{bot_id}/budget"), hdrs, None)
        });
        let default_h = scope.spawn(|| {
            curl_json(
                "GET",
                &format!("{base}/poke/bots/{bot_id}/default-devin-mode"),
                hdrs,
                None,
            )
        });
        let orch_h = scope.spawn(|| {
            curl_json(
                "GET",
                &format!("{base}/poke/bots/{bot_id}/orchestrator-devin-mode"),
                hdrs,
                None,
            )
        });
        let inbox_h = scope.spawn(|| {
            let mut board_id = inbox_board_id.to_string();
            if board_id.is_empty() {
                if let Ok(v) = curl_json(
                    "GET",
                    &format!("{base}/{effective_org}/boards/inbox?agent_bot_id={bot_id}"),
                    hdrs,
                    None,
                ) {
                    board_id = v["board"]["board_id"]
                        .as_str()
                        .or_else(|| v["board_id"].as_str())
                        .unwrap_or_default()
                        .to_string();
                }
            }
            if board_id.is_empty() {
                return (None, None);
            }
            let results = parallel_gets(
                base,
                hdrs,
                vec![
                    ("board", format!("/{effective_org}/boards/{board_id}")),
                    ("items", format!("/{effective_org}/boards/{board_id}/inbox/item-sessions")),
                ],
            );
            let mut board = None;
            let mut items = None;
            for (key, result) in results {
                match (key, result) {
                    ("board", Ok(value)) => board = Some(value),
                    ("items", Ok(value)) => items = Some(value),
                    _ => {}
                }
            }
            (board, items)
        });
        let join_err = || Err("parallel request worker panicked".to_string());
        let bot = bot_h.join().unwrap_or_else(|_| join_err());
        let session = session_h.join().unwrap_or_else(|_| join_err());
        let working = working_h.join().unwrap_or_else(|_| join_err());
        let memory = memory_h.join().unwrap_or_else(|_| join_err());
        let budget = budget_h.join().unwrap_or_else(|_| join_err());
        let default_mode = default_h.join().unwrap_or_else(|_| join_err());
        let orch_mode = orch_h.join().unwrap_or_else(|_| join_err());
        let (board, item_sessions) = inbox_h.join().unwrap_or((None, None));
        (
            bot,
            session,
            working,
            memory,
            budget,
            default_mode,
            orch_mode,
            board,
            item_sessions,
        )
    });

    let mut detail = BotDetail {
        bot_id: bot_id.to_string(),
        org_id: effective_org.clone(),
        ..Default::default()
    };
    let bot = bot?;
    let b = if bot["bot"].is_object() { &bot["bot"] } else { &bot };
    detail.name = b["name"].as_str().unwrap_or_default().to_string();
    detail.avatar_url = b["avatar_url"].as_str().unwrap_or_default().to_string();
    detail.archived = b["archived"].as_bool().unwrap_or(false);
    detail.can_configure = b["can_configure"].as_bool().unwrap_or(false);
    detail.can_manage = b["can_manage"].as_bool().unwrap_or(false);
    detail.can_share = b["can_share"].as_bool().unwrap_or(false);
    detail.shared = b["shared"].as_bool().unwrap_or(false);
    detail.spawned_session_count = b["spawned_session_count"].as_u64().unwrap_or(0);
    detail.slack_dm_scope = b["slack_dm_scope"].as_str().unwrap_or_default().to_string();
    detail.teams_message_access = b["teams_message_access"].as_str().unwrap_or_default().to_string();
    detail.auto_approve_automations = b["auto_approve_automations"].as_bool().unwrap_or(false);
    if detail.org_id.is_empty() {
        detail.org_id = b["org_id"].as_str().unwrap_or_default().to_string();
    }
    if let Ok(sess) = session {
        if let Some(did) = sess["devin_id"]
            .as_str()
            .or_else(|| sess["session"]["devin_id"].as_str())
            .filter(|s| !s.is_empty())
        {
            detail.devin_id = did.to_string();
        }
        detail.session_status = sess["status"]
            .as_str()
            .or_else(|| sess["session"]["status"].as_str())
            .unwrap_or_default()
            .to_string();
        if let Some(count) = sess["working_count"]
            .as_u64()
            .or_else(|| sess["session"]["working_count"].as_u64())
        {
            detail.working_count = count;
        }
    }
    if let Ok(ws) = working {
        detail.working_summary = ws["summary"]
            .as_str()
            .or_else(|| ws["working_summary"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if let Some(count) = ws["working_count"].as_u64() {
            detail.working_count = count;
        }
    }
    if let Ok(memory) = memory {
        detail.memory_files = parse_bot_memory(&memory);
    }
    if let Ok(budget) = budget {
        detail.budget = Some(parse_bot_budget(&budget));
    }
    let default_mode = default_mode.ok();
    let orch_mode = orch_mode.ok();
    if default_mode.is_some() || orch_mode.is_some() {
        detail.modes = Some(parse_bot_modes(default_mode.as_ref(), orch_mode.as_ref()));
    }
    if let Some(board) = board.as_ref() {
        detail.inbox = parse_bot_inbox(board, item_sessions.as_ref());
    }
    Ok(detail)
}


pub fn fetch_bot_templates(org_id: &str) -> Result<Vec<BotTemplate>, String> {
    let v = api_json("GET", &format!("/poke/{org_id}/bot-templates"), org_id, None)?;
    Ok(parse_bot_templates(&v))
}

pub fn create_cloud_bot(
    org_id: &str,
    name: &str,
    template_id: Option<&str>,
    avatar_url: &str,
) -> Result<Bot, String> {
    let mut body = json!({ "name": name, "avatar_url": avatar_url });
    if let Some(template_id) = template_id.filter(|s| !s.is_empty()) { body["template_id"] = json!(template_id); }
    let v = api_json("POST", &format!("/poke/{org_id}/bots"), org_id, Some(&body))?;
    let bot_val = if v["bot"].is_object() { &v["bot"] } else { &v };
    parse_bots(&json!([bot_val.clone()])).into_iter().next().ok_or_else(|| "Create bot response did not include a bot".to_string())
}

pub fn ensure_bot_session(bot_id: &str, org_id: &str, initial_message: Option<&str>) -> Result<String, String> {
    let body = initial_message
        .map(|m| json!({ "initial_message": m }))
        .unwrap_or_else(|| json!({}));
    let v = api_json("POST", &format!("/poke/bots/{bot_id}/session"), org_id, Some(&body))?;
    v["devin_id"].as_str().or_else(|| v["session"]["devin_id"].as_str()).map(str::to_owned).ok_or_else(|| "Bot session response missing devin_id".to_string())
}

pub fn patch_bot(bot_id: &str, org_id: &str, body: Value) -> Result<(), String> {
    api_json("PATCH", &format!("/poke/bots/{bot_id}"), org_id, Some(&body)).map(|_| ())
}

pub fn set_bot_archived(bot_id: &str, org_id: &str, archived: bool) -> Result<(), String> {
    api_json("PUT", &format!("/poke/bots/{bot_id}/archived"), org_id, Some(&json!({"archived": archived}))).map(|_| ())
}

pub fn set_bot_default_mode(bot_id: &str, org_id: &str, mode: Option<&str>) -> Result<(), String> {
    api_json("PUT", &format!("/poke/bots/{bot_id}/default-devin-mode"), org_id, Some(&json!({"default_devin_mode": mode, "internal_model": null}))).map(|_| ())
}

/// The modes and models Devin offers now.
pub fn fetch_bot_modes(org_id: &str) -> Result<crate::bot_modes::Catalog, String> {
    let v = api_json("GET", "/toggleable-agent-versions?locale=en", org_id, None)?;
    let catalog = crate::bot_modes::Catalog::parse(&v);
    if catalog.is_empty() { Err("Devin sent no modes".into()) } else { Ok(catalog) }
}

pub fn set_bot_orchestrator_mode(bot_id: &str, org_id: &str, mode: Option<&str>) -> Result<(), String> {
    api_json("PUT", &format!("/poke/bots/{bot_id}/orchestrator-devin-mode"), org_id, Some(&json!({"orchestrator_devin_mode": mode}))).map(|_| ())
}

pub fn set_bot_budget_limit(bot_id: &str, org_id: &str, acu_limit: Option<f64>) -> Result<(), String> {
    api_json("PUT", &format!("/poke/bots/{bot_id}/budget"), org_id, Some(&json!({"acu_limit": acu_limit, "kind": "permanent"}))).map(|_| ())
}

pub fn mark_bot_chat_read(chat_id: &str, org_id: &str) -> Result<(), String> {
    api_json("PUT", &format!("/poke/chats/{chat_id}/read"), org_id, None).map(|_| ())
}

pub fn inbox_ticket_action(org_id: &str, board_id: &str, ticket_id: &str, action: &str, body: Option<Value>) -> Result<(), String> {
    api_json("POST", &format!("/{org_id}/boards/{board_id}/tickets/{ticket_id}/{action}"), org_id, body.as_ref()).map(|_| ())
}
fn parallel_gets(
    base: &str,
    headers: &[(&str, &str)],
    requests: Vec<(&'static str, String)>,
) -> Vec<(&'static str, Result<Value, String>)> {
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for (key, path) in requests {
            handles.push((key, scope.spawn(move || {
                curl_json("GET", &format!("{base}{path}"), headers, None)
            })));
        }
        handles
            .into_iter()
            .map(|(key, handle)| {
                (
                    key,
                    handle
                        .join()
                        .unwrap_or_else(|_| Err("parallel request worker panicked".to_string())),
                )
            })
            .collect()
    })
}

/// Loads everything the dashboard, account menu and settings show. `org_pref` picks the
/// organization when the user belongs to several; the primary (or first) one is used otherwise.
pub fn fetch_snapshot(org_pref: &str) -> CloudSnapshot {
    let Some(creds) = Credentials::load() else {
        return CloudSnapshot {
            error: "No Devin credentials found".into(),
            ..Default::default()
        };
    };
    let mut snap = CloudSnapshot::default();
    snap.billing.org_id = creds.org_id.clone();

    let us_url = format!(
        "{}/exa.seat_management_pb.SeatManagementService/GetUserStatus",
        creds.api_server_url
    );
    let us_body = json!({
        "metadata": {
            "apiKey": creds.api_key,
            "ideName": "windsurf",
            "ideVersion": "1.141.2",
            "extensionVersion": "0.2.0"
        }
    });
    if let Ok(us) = curl_json(
        "POST",
        &us_url,
        &[
            ("Content-Type", "application/json"),
            ("Connect-Protocol-Version", "1"),
        ],
        Some(&us_body),
    ) {
        parse_user_status(&us, &mut snap.billing);
        snap.connected = true;
    }

    let token = match exchange_devin_token(&creds) {
        Ok(t) => t,
        Err(e) => {
            snap.error = e;
            return snap;
        }
    };
    let auth_hdr = format!("Bearer {token}");

    if let Ok(orgs) = curl_json(
        "GET",
        &format!("{}/organizations", creds.devin_api_url),
        &[("Authorization", &auth_hdr), ("Accept", "application/json")],
        None,
    ) {
        snap.connected = true;
        snap.orgs = parse_orgs(&orgs);
        let list = orgs.as_array().cloned().unwrap_or_default();
        let chosen = list
            .iter()
            .find(|o| !org_pref.is_empty() && o["org_id"].as_str() == Some(org_pref))
            .or_else(|| {
                list.iter()
                    .find(|o| o["is_primary_org"].as_bool() == Some(true))
            })
            .or_else(|| list.first());
        if let Some(org) = chosen {
            if let Some(oid) = org["org_id"].as_str() {
                snap.billing.org_id = oid.to_string();
            }
            if let Some(name) = org["display_name"].as_str() {
                snap.billing.org_name = name.to_string();
            }
            if let Some(aid) = org["account_id"].as_str() {
                snap.billing.account_id = aid.to_string();
            }
        }
    }

    let org_id = snap.billing.org_id.clone();
    let hdrs_owned = [
        ("Authorization", auth_hdr.as_str()),
        ("x-cog-org-id", org_id.as_str()),
        ("Accept", "application/json"),
    ];
    let hdrs: &[(&str, &str)] = if org_id.is_empty() {
        &hdrs_owned[..1]
    } else {
        &hdrs_owned
    };

    let today = Local::now().date_naive();
    let start_date = (today - chrono::Days::new(182)).to_string();
    let end_date = today.to_string();
    let weeks = format!(
        "activity?weeks=26&timezone={}",
        crate::ws::percent_encode(&local_timezone())
    );
    let mut requests = vec![
        ("subscription", "/billing/subscription".to_string()),
        ("activity", format!("/personal-analytics/{weeks}")),
        (
            "usage_limit",
            "/personal-analytics/usage-limit?include_unlimited_usage=true".to_string(),
        ),
        ("bots", "/poke/bots".to_string()),
        ("chats", "/poke/chats".to_string()),
        ("sessions", "/sessions/folder?view=contents".to_string()),
        (
            "prs",
            "/pr-review/user-prs?provider=github&host=github.com".to_string(),
        ),
    ];
    if !org_id.is_empty() {
        requests.push((
            "usage",
            format!("/organizations/{org_id}/metrics/usage?start_date={start_date}&end_date={end_date}"),
        ));
        requests.push(("members", format!("/organizations/{org_id}/members")));
        requests.push(("inbox", format!("/{org_id}/boards/inbox/summaries")));
    }

    let results = parallel_gets(&creds.devin_api_url, hdrs, requests);
    let response = |key: &str| {
        results
            .iter()
            .find(|(name, _)| *name == key)
            .and_then(|(_, result)| result.as_ref().ok())
    };

    if let Some(sub) = response("subscription") {
        snap.billing.subscription_slug = sub["slug"].as_str().unwrap_or_default().to_string();
        snap.billing.subscription_status = sub["status"].as_str().unwrap_or_default().to_string();
        snap.billing.credit_balance = sub["credit_balance"].as_f64().unwrap_or(0.0);
    }
    if let Some(usage) = response("usage") {
        let sm = &usage["sessions_metrics"];
        snap.billing.total_acus = sm["total_acus"].as_f64().unwrap_or(0.0);
        snap.billing.total_dollars = sm["total_dollars"].as_f64().unwrap_or(0.0);
    }
    snap.activity = response("activity").and_then(parse_activity);
    if let Some(usage) = response("usage_limit") {
        parse_usage_limit(usage, &mut snap.billing);
    }
    if let Some(members) = response("members") {
        snap.members = parse_members(members);
    }

    let mut bots_val = response("bots").cloned();
    if !org_id.is_empty() && bots_val.as_ref().is_none_or(|v| parse_bots(v).is_empty()) {
        bots_val = curl_json(
            "GET",
            &format!("{}/poke/{org_id}/bots", creds.devin_api_url),
            hdrs,
            None,
        )
        .ok();
    }
    if !org_id.is_empty() && bots_val.as_ref().is_none_or(|v| parse_bots(v).is_empty()) {
        bots_val = curl_json(
            "GET",
            &format!("{}/{org_id}/bots", creds.devin_api_url),
            hdrs,
            None,
        )
        .ok();
    }
    if let Some(bots) = bots_val {
        snap.bots = parse_bots(&bots);
    }
    for bot in &mut snap.bots {
        if bot.org_id.is_empty() {
            bot.org_id = org_id.clone();
        }
    }
    if let Some(chats) = response("chats") {
        merge_poke_chats(&mut snap.bots, chats);
    }
    if let Some(summaries) = response("inbox") {
        merge_inbox_summaries(&mut snap.bots, summaries);
    }
    if let Some(sf) = response("sessions") {
        snap.sessions = parse_cloud_sessions(sf);
    }
    if let Some(prs) = response("prs") {
        snap.prs = parse_cloud_prs(prs);
    }

    snap
}

pub enum CloudEvent {
    Snapshot(CloudSnapshot),
    Archived(Result<String, String>),
}

/// A settings request starts when its page is opened. Dropping it on account
/// change also drops the receiver, so a late reply cannot update another account.
#[derive(Default)]
pub(crate) enum Request<T> {
    #[default]
    Idle,
    Loading(Receiver<Option<T>>),
    Ready(T),
    Unavailable,
}

impl<T: Send + 'static> Request<T> {
    fn start(&mut self, ctx: &Context, load: impl FnOnce() -> Option<T> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        *self = Self::Loading(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(load());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        if let Self::Loading(rx) = self {
            match rx.try_recv() {
                Ok(Some(data)) => *self = Self::Ready(data),
                Err(mpsc::TryRecvError::Empty) => {}
                _ => *self = Self::Unavailable,
            }
        }
    }
}

#[derive(Default)]
pub struct BillingSample {
    pub quota_used: Option<i64>,
    pub cycle_used: Option<f64>,
}

#[derive(Default)]
pub struct CloudState {
    pub notifications: notifications::Settings,
    pub quota: quota::History,
    pub connections: connections::Connections,
    /// Last observation per day in this process. Omitted dates have no measurements.
    pub daily_usage: std::collections::BTreeMap<NaiveDate, BillingSample>,
    pub snap: CloudSnapshot,
    pub loading: bool,
    /// Organization picked in Settings; empty means the primary one.
    pub org_pref: String,
    rx: Option<Receiver<CloudEvent>>,
    archives: Vec<Receiver<CloudEvent>>,
    refresh_after_archive: Option<Context>,
}

impl CloudState {
    fn record_usage(&mut self, billing: &CloudBilling, today: NaiveDate) {
        let previous = &self.snap.billing;
        if billing.org_id != previous.org_id
            || billing.user_id != previous.user_id
            || billing.account_id != previous.account_id
            || billing.cycle_window != previous.cycle_window
            || billing.cycle_in_dollars != previous.cycle_in_dollars
            || billing.weekly_quota_pct.is_some() != previous.weekly_quota_pct.is_some()
        {
            self.daily_usage.clear();
        }
        if let Some((first, end)) = billing.cycle_window
            && (first..end).contains(&today)
        {
            self.daily_usage.insert(
                today,
                BillingSample {
                    quota_used: billing
                        .weekly_quota_pct
                        .or(billing.daily_quota_pct)
                        .map(|pct| 100 - pct),
                    cycle_used: billing.cycle_used,
                },
            );
        }
    }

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
            CloudEvent::Snapshot(fetch_snapshot(&org_pref))
        }));
    }

    pub fn archive_session(&mut self, ctx: Context, id: String) {
        let org_hint = self.snap.billing.org_id.clone();
        self.rx = None;
        self.loading = false;
        self.refresh_after_archive = Some(ctx.clone());
        self.archives.push(Self::send_bg(ctx, move || {
            let res = (|| -> Result<String, String> {
                let creds = Credentials::load().ok_or("No Devin credentials found")?;
                let tok = exchange_devin_token(&creds)?;
                let auth = format!("Bearer {tok}");
                let oid = if org_hint.is_empty() {
                    creds.org_id.clone()
                } else {
                    org_hint
                };
                let body = json!({
                    "session_ids": [id],
                    "archive": true,
                    "close_pr_urls": []
                });
                let hdrs = [
                    ("Authorization", auth.as_str()),
                    ("x-cog-org-id", oid.as_str()),
                    ("Content-Type", "application/json"),
                ];
                let _ = curl_json(
                    "POST",
                    &format!("{}/sessions/bulk-archive", creds.devin_api_url),
                    &hdrs,
                    Some(&body),
                )?;
                Ok(id)
            })();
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
                self.quota = Default::default();
                if self.snap.billing.org_id != s.billing.org_id
                    || self.snap.billing.user_id != s.billing.user_id
                    || self.snap.billing.account_id != s.billing.account_id
                    || !s.connected
                {
                    self.connections = Default::default();
                    self.notifications = Default::default();
                }
                self.record_usage(&s.billing, Local::now().date_naive());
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

    #[test]
    fn parses_credentials_and_user_status() {
        let raw = "windsurf_api_key = \"devin-session-token$test\"\napi_server_url = \"https://server.codeium.com\"\ndevin_api_url = \"https://api.devin.ai\"\n";
        let c = parse_credentials_toml(raw).unwrap();
        assert_eq!(c.api_key, "devin-session-token$test");
        assert_eq!(c.devin_api_url, "https://api.devin.ai");

        let us = json!({
            "userStatus": {
                "planStatus": {
                    "planInfo": {"planName": "Free", "teamsTier": "TEAMS_TIER_DEVIN_FREE"},
                    "availableFlexCredits": 100,
                    "dailyQuotaRemainingPercent": 85,
                    "overageBalanceMicros": "10000000",
                    "weeklyQuotaResetAtUnix": "1797753600"
                },
                "cascadeModelConfigData": {
                    "clientModelConfigs": [
                        {"label": "SWE-2 Flash", "disabled": false},
                        {"label": "GPT-6.3", "disabled": true}
                    ]
                }
            }
        });
        let mut b = CloudBilling::default();
        parse_user_status(&us, &mut b);
        assert_eq!(b.plan_name, "Free");
        assert_eq!(b.available_flex_credits, 100);
        assert_eq!(b.daily_quota_pct, Some(85));
        assert!((b.overage_dollars - 10.0).abs() < 1e-6);
        assert_eq!(b.enabled_models_count, 1);
        assert_eq!(b.total_client_models, 2);
        assert!(b.reset_label.starts_with("Resets "));
    }

    #[test]
    fn parses_omitted_zero_weekly_quota_when_daily_hidden() {
        let us = json!({
            "userStatus": {
                "planStatus": {
                    "planInfo": {"planName": "Max", "hideDailyQuota": true},
                    "dailyQuotaRemainingPercent": 100,
                    "dailyQuotaResetAtUnix": "1797667200",
                    "weeklyQuotaResetAtUnix": "1797753600"
                }
            }
        });
        let mut b = CloudBilling::default();
        parse_user_status(&us, &mut b);
        assert_eq!(b.daily_quota_pct, None);
        assert_eq!(b.weekly_quota_pct, Some(0));
        assert_eq!(b.weekly_reset_unix, 1797753600);
    }

    #[test]
    fn folders_enrich_sessions_without_losing_status_or_unread_state() {
        let sessions = parse_cloud_sessions(&json!({
            "virtual_sections": [{"key":"done", "sessions":[
                {"id":"one", "title":"Original", "is_unread":true,
                 "pull_requests":[{"state":"closed","merged_at":"2026-10-10"}]}
            ]}, {"key":"pinned", "sessions":[{"id":"one"}]}],
            "folders":[{"name":"Team", "sessions":[
                {"id":"one"}, {"id":"two","pull_requests":[]}, {"id":"three"}
            ]}]
        }));
        assert_eq!(sessions.len(), 3);
        assert_eq!(sessions[0].title, "Original");
        assert!(sessions[0].done && sessions[0].unread && sessions[0].pinned);
        assert_eq!(sessions[0].space, "Team");
        assert_eq!(sessions[0].pull_request.as_deref(), Some("Merged"));
        assert_eq!(sessions[1].pull_request.as_deref(), Some("No PR"));
        assert!(sessions[2].pull_request.is_none());
    }

    #[test]
    fn parses_cloud_sessions_and_prs() {
        let sf = json!({
            "folders": [],
            "virtual_sections": [
                {"key": "recent", "sessions": [{"devin_id": "devin-123", "title": "Fix auth", "status_enum": "running", "created_at": "2026-12-15T10:00:00Z", "acu_usage": 1.25}]},
                {"key": "done", "sessions": [{"devin_id": "devin-456", "title": "Old task", "status_enum": "finished", "created_at": "2026-11-01T10:00:00Z"}]}
            ]
        });
        let sessions = parse_cloud_sessions(&sf);
        assert_eq!(sessions.len(), 2);
        assert!(!sessions[0].done);
        assert_eq!(sessions[0].status, "running");
        assert_eq!(sessions[0].pull_request, None);
        assert!(sessions[1].done);

        let prs_json = json!({
            "prs": [{"number": 42, "title": "Preview picker", "state": "open", "repo_full_name": "org/repo", "user": {"login": "alice"}, "html_url": "https://github.com/org/repo/pull/42"}]
        });
        let prs = parse_cloud_prs(&prs_json);
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].number, 42);
        assert_eq!(prs[0].author, "alice");
    }

    #[test]
    #[ignore = "requires live Devin Cloud credentials"]
    fn live_cloud_snapshot_fetches_billing() {
        let snap = fetch_snapshot("");
        assert!(snap.connected, "Cloud snapshot failed: {}", snap.error);
        assert!(!snap.billing.org_id.is_empty());
        assert!(!snap.billing.plan_name.is_empty());
    }

    #[test]
    fn billing_samples_replace_same_day_and_reset_on_account_changes() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let mut state = CloudState::default();
        let mut billing = CloudBilling {
            user_id: "first".into(),
            cycle_window: Some((today, today + chrono::Days::new(30))),
            weekly_quota_pct: Some(80),
            ..Default::default()
        };
        state.record_usage(&billing, today);
        state.snap.billing = billing.clone();
        billing.weekly_quota_pct = Some(60);
        state.record_usage(&billing, today);
        assert_eq!(state.daily_usage[&today].quota_used, Some(40));
        state.record_usage(&billing, today + chrono::Days::new(1));
        assert_eq!(state.daily_usage.len(), 2);
        billing.user_id = "second".into();
        state.record_usage(&billing, today + chrono::Days::new(1));
        assert!(!state.daily_usage.contains_key(&today));
    }

    #[test]
    fn parses_personal_analytics() {
        let activity = parse_activity(&json!({"start": "2026-06-22", "end": "2026-12-16", "days": [{"date": "2026-12-01", "sessions": 3, "prs_opened": 1, "prs_merged": 2, "lines_changed": 120}]})).unwrap();
        assert_eq!(
            (
                activity.days.len(),
                activity.days[0].lines,
                activity.end.as_str()
            ),
            (1, 120, "2026-12-16")
        );
        let mut billing = CloudBilling::default();
        parse_usage_limit(
            &json!({"limit_unit": "dollars", "cycle_usage_cents": 1250.0, "cycle_usage": 3.0, "cycle_end": "2026-12-17T00:00:00-08:00"}),
            &mut billing,
        );
        assert!(billing.cycle_in_dollars);
        assert_eq!(billing.cycle_used, Some(12.5));
        assert!(billing.cycle_resets.starts_with("Dec 1"));
        parse_usage_limit(
            &json!({"cycle_usage": 880.29, "cycle_usage_limit": 1000.0}),
            &mut billing,
        );
        assert_eq!(
            (
                billing.cycle_in_dollars,
                billing.cycle_used,
                billing.cycle_limit
            ),
            (false, Some(880.29), Some(1000.0))
        );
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
        let templates = parse_bot_templates(&json!({"templates":[{"template_id":"tpl","tier":"core","name":"Software Factory","description":"Build software","icon":"bot","avatar_url":"a"}]}));
        assert_eq!(templates[0].name, "Software Factory");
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
