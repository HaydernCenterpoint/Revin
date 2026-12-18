use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use eframe::egui::Context;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::Stdio,
    sync::mpsc::{self, Receiver},
    thread,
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
#[derive(Clone, Debug, Default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub description: String,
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

/// One billing cycle of /personal-analytics/pr-stats.
#[derive(Clone, Debug, Default)]
pub struct PrCycle {
    pub sessions_created: i64,
    pub merged: i64,
}

#[derive(Clone, Debug)]
pub struct CloudSession {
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
    pub pr_cycles: Vec<PrCycle>,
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
    let mut cfg = format!(
        "url = \"{}\"\nrequest = \"{}\"\nconnect-timeout = 8\nmax-time = 15\n",
        url, method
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
    drop(body_file);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let (resp_body, code_str) = stdout.rsplit_once('\n').unwrap_or((stdout.as_ref(), "0"));
    let code: u16 = code_str.trim().parse().unwrap_or(0);
    if !(200..300).contains(&code) {
        let err_snippet: String = resp_body.chars().take(180).collect();
        return Err(format!("HTTP {code}: {err_snippet}"));
    }
    serde_json::from_str(resp_body).map_err(|e| format!("Invalid JSON: {e}"))
}

pub fn exchange_devin_token(creds: &Credentials) -> Result<String, String> {
    if creds.api_key.starts_with("devin-session-token$") {
        return Ok(creds.api_key.clone());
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
    res["sessionToken"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "Empty Devin session token".into())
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

pub fn parse_pr_cycles(v: &Value) -> Vec<PrCycle> {
    v["cycles"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| PrCycle {
            sessions_created: c["sessions_created"].as_i64().unwrap_or(0),
            merged: c["merged"].as_i64().unwrap_or(0),
        })
        .collect()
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
    billing.daily_quota_pct = ps["dailyQuotaRemainingPercent"].as_i64();
    billing.weekly_quota_pct = ps["weeklyQuotaRemainingPercent"].as_i64();
    if let Some(micros) = ps["overageBalanceMicros"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| ps["overageBalanceMicros"].as_f64())
    {
        billing.overage_dollars = micros / 1_000_000.0;
    }
    let reset_ts = ps["weeklyQuotaResetAtUnix"]
        .as_str()
        .and_then(|s| s.parse::<i64>().ok())
        .or_else(|| {
            ps["dailyQuotaResetAtUnix"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
        })
        .unwrap_or(0);
    if reset_ts > 0 {
        billing.reset_label = format_unix_reset(reset_ts);
    }
    billing.weekly_reset_unix = ps["weeklyQuotaResetAtUnix"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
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
    let mut push_arr = |arr: &Value, is_done: bool, space: &str| {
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
            if let Some(&index) = indices.get(id) {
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
            push_arr(&sec["sessions"], is_done, "");
        }
    }
    if let Some(folders) = v["folders"].as_array() {
        for f in folders {
            push_arr(
                &f["sessions"],
                f["archived"].as_bool().unwrap_or(false),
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
                id: b["bot_id"]
                    .as_str()
                    .or_else(|| b["id"].as_str())?
                    .to_string(),
                name: b["name"]
                    .as_str()
                    .or_else(|| b["display_name"].as_str())
                    .unwrap_or("Bot")
                    .to_string(),
                description: b["description"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect()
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

    if let Ok(sub) = curl_json(
        "GET",
        &format!("{}/billing/subscription", creds.devin_api_url),
        hdrs,
        None,
    ) {
        snap.billing.subscription_slug = sub["slug"].as_str().unwrap_or_default().to_string();
        snap.billing.subscription_status = sub["status"].as_str().unwrap_or_default().to_string();
        snap.billing.credit_balance = sub["credit_balance"].as_f64().unwrap_or(0.0);
    }

    let today = Local::now().date_naive();
    let start_date = (today - chrono::Days::new(182)).to_string();
    let end_date = today.to_string();
    if !org_id.is_empty() {
        if let Ok(usage) = curl_json(
            "GET",
            &format!(
                "{}/organizations/{org_id}/metrics/usage?start_date={start_date}&end_date={end_date}",
                creds.devin_api_url
            ),
            hdrs,
            None,
        ) {
            let sm = &usage["sessions_metrics"];
            snap.billing.total_acus = sm["total_acus"].as_f64().unwrap_or(0.0);
            snap.billing.total_dollars = sm["total_dollars"].as_f64().unwrap_or(0.0);
        }
    }

    // The same personal analytics the Devin home widgets read.
    let personal = |path: &str| {
        curl_json(
            "GET",
            &format!("{}/personal-analytics/{path}", creds.devin_api_url),
            hdrs,
            None,
        )
    };
    let weeks = format!(
        "activity?weeks=26&timezone={}",
        crate::ws::percent_encode(&local_timezone())
    );
    snap.activity = personal(&weeks).ok().as_ref().and_then(parse_activity);
    if let Ok(usage) = personal("usage-limit?include_unlimited_usage=true") {
        parse_usage_limit(&usage, &mut snap.billing);
    }
    if let Ok(stats) = personal("pr-stats") {
        snap.pr_cycles = parse_pr_cycles(&stats);
    }
    if !org_id.is_empty() {
        let org_get =
            |path: String| curl_json("GET", &format!("{}{path}", creds.devin_api_url), hdrs, None);
        if let Ok(members) = org_get(format!("/organizations/{org_id}/members")) {
            snap.members = parse_members(&members);
        }
        if let Ok(bots) = org_get(format!("/{org_id}/bots")) {
            snap.bots = parse_bots(&bots);
        }
    }

    if let Ok(sf) = curl_json(
        "GET",
        &format!("{}/sessions/folder?view=saved", creds.devin_api_url),
        hdrs,
        None,
    ) {
        snap.sessions = parse_cloud_sessions(&sf);
    }

    if let Ok(prs) = curl_json(
        "GET",
        &format!(
            "{}/pr-review/user-prs?provider=github&host=github.com",
            creds.devin_api_url
        ),
        hdrs,
        None,
    ) {
        snap.prs = parse_cloud_prs(&prs);
    }

    snap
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
    fn folders_enrich_sessions_without_losing_status_or_unread_state() {
        let sessions = parse_cloud_sessions(&json!({
            "virtual_sections": [{"key":"done", "sessions":[
                {"id":"one", "title":"Original", "is_unread":true,
                 "pull_requests":[{"state":"closed","merged_at":"2026-10-10"}]}
            ]}],
            "folders":[{"name":"Team", "sessions":[
                {"id":"one"}, {"id":"two","pull_requests":[]}, {"id":"three"}
            ]}]
        }));
        assert_eq!(sessions.len(), 3);
        assert_eq!(sessions[0].title, "Original");
        assert!(sessions[0].done && sessions[0].unread);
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
        let cycles = parse_pr_cycles(
            &json!({"cycles": [{"sessions_created": 213, "merged": 57}, {"sessions_created": 36, "merged": 7}]}),
        );
        assert_eq!(
            cycles[1].sessions_created - cycles[0].sessions_created,
            -177
        );
    }
}
