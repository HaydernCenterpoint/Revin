//! Public Devin endpoints only. The CLI manages its own sign-in.
use super::{CloudSession, CloudSnapshot, OrgInfo, curl_json};
use chrono::DateTime;
use serde_json::Value;
use std::sync::Mutex;

pub const SET_PAT: &str = "Choose Cloud on Home to sign in with a personal access token.";
static PAT: Mutex<Option<String>> = Mutex::new(None);

/// Called at startup before any worker threads or child processes exist.
pub fn take_pat() {
    let token = std::env::var("DEVIN_PAT").unwrap_or_default();
    // SAFETY: main calls this first, while the process is single-threaded.
    // Terminals, third-party agents and the local CLI must not inherit the PAT.
    unsafe { std::env::remove_var("DEVIN_PAT") };
    if valid_pat(&token) {
        *PAT.lock().unwrap() = Some(token);
    }
}

fn valid_pat(value: &str) -> bool {
    value.strip_prefix("cog_").is_some_and(|key| {
        !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
    })
}

/// A candidate must pass /self before the UI can store or activate it.
pub struct VerifiedPat(String);

impl VerifiedPat {
    pub fn check(token: String) -> Result<Self, String> {
        if !valid_pat(&token) {
            return Err("Enter a personal access token starting with cog_.".into());
        }
        Access::authenticate(format!("Bearer {token}"), "")?;
        Ok(Self(token))
    }

    pub fn bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    pub fn activate(self) {
        *PAT.lock().unwrap() = Some(self.0);
    }
}

pub fn configured() -> bool {
    PAT.lock().unwrap().is_some()
}

pub fn sign_out() {
    *PAT.lock().unwrap() = None;
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub struct Access {
    authorization: String,
    pub org: String,
    user: String,
    name: String,
}

fn v3(auth: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let url = format!("https://api.devin.ai/v3/{path}");
    let headers = [("Authorization", auth), ("Content-Type", "application/json")];
    // A response body can contain sensitive information. Only report status.
    curl_json(method, &url, &headers, body).map_err(|error| {
        let status = error.split(':').next().unwrap_or_default();
        if path == "self" && status == "HTTP 401" {
            "Invalid or expired token. Create a new personal access token.".into()
        } else if status.starts_with("HTTP ") {
            format!("Devin API request failed ({status})")
        } else {
            "Could not reach the Devin API or read its response.".into()
        }
    })
}

impl Access {
    pub fn load(org_hint: &str) -> Result<Self, String> {
        let authorization = {
            let pat = PAT.lock().unwrap();
            let token = pat.as_deref().ok_or(SET_PAT)?;
            format!("Bearer {token}")
        };
        Self::authenticate(authorization, org_hint)
    }

    fn authenticate(authorization: String, org_hint: &str) -> Result<Self, String> {
        // Service keys also start with cog_. Verify the principal before
        // forwarding a credential to ACP or operating on any organization.
        let identity = v3(&authorization, "GET", "self", None)?;
        let org = std::env::var("DEVIN_ORG_ID").unwrap_or_default();
        let selected = if org.is_empty() { org_hint } else { &org };
        Self::from_identity(authorization, &identity, selected)
    }

    fn from_identity(authorization: String, identity: &Value, selected: &str) -> Result<Self, String> {
        if identity["principal_type"] != "pat_user" {
            return Err("Use a personal access token. Service keys cannot sign in to Cloud.".into());
        }
        let org = if selected.is_empty() {
            identity["devin_sessions_org_id"].as_str().unwrap_or_default()
        } else {
            selected
        };
        if !org.is_empty() && (!org.starts_with("org-") || !valid_id(org)) {
            return Err("Invalid Devin organization ID.".into());
        }
        let user = identity["user_id"].as_str()
            // Accounts made with another service have a `|` in their id.
            .filter(|id| id.split('|').all(valid_id))
            .ok_or("Missing Devin user ID.")?;
        Ok(Self {
            authorization,
            org: org.into(),
            user: user.into(),
            name: identity["user_name"].as_str().unwrap_or_default().into(),
        })
    }

    pub fn authorization(&self) -> &str {
        &self.authorization
    }

    pub fn request(&self, method: &str, resource: &str, body: Option<&Value>) -> Result<Value, String> {
        if self.org.is_empty() {
            return Err("Set DEVIN_ORG_ID to your Devin organization ID.".into());
        }
        let path = format!("organizations/{}/{resource}", self.org);
        v3(&self.authorization, method, &path, body)
    }

    /// Starts a session. `limit` is the most compute units it may use.
    pub fn start_work(&self, title: &str, prompt: &str, repo: Option<&str>, limit: u32) -> Result<String, String> {
        let mut body = serde_json::json!({ "title": title, "prompt": prompt, "max_acu_limit": limit.max(1), "tags": ["revin"] });
        if let Some(repo) = repo {
            body["repos"] = serde_json::json!([repo]);
        }
        let made = self.request("POST", "sessions", Some(&body))?;
        made["session_id"].as_str().filter(|id| valid_id(id)).map(str::to_owned).ok_or_else(|| "Devin did not send the new session back.".into())
    }

    pub fn tell(&self, id: &str, message: &str) -> Result<(), String> {
        self.request("POST", &format!("sessions/{id}/messages"), Some(&serde_json::json!({ "message": message }))).map(|_| ())
    }

    pub fn sleep(&self, id: &str) -> Result<(), String> {
        self.request("POST", &format!("sessions/{id}/sleep"), None).map(|_| ())
    }

    /// What a session does now, with Devin's last message since `asked`.
    pub fn look(&self, id: &str, asked: i64) -> Result<Progress, String> {
        let session = self.request("GET", &format!("sessions/{id}"), None)?;
        let mut out = Progress::of(&session);
        if out.running {
            return Ok(out);
        }
        let mut path = format!("sessions/{id}/messages?first=200");
        for _ in 0..20 {
            let page = self.request("GET", &path, None)?;
            let said = page["items"].as_array().into_iter().flatten().filter(|item| {
                item["source"] == "devin" && item["created_at"].as_i64().unwrap_or(0) >= asked
            });
            if let Some(text) = said.filter_map(|item| item["message"].as_str()).last() {
                out.said = text.to_owned();
            }
            let Some(cursor) = page["end_cursor"].as_str().filter(|_| page["has_next_page"] == true) else { break };
            path = format!("sessions/{id}/messages?first=200&after={}", crate::ws::percent_encode(cursor));
        }
        Ok(out)
    }

    pub fn archive(&self, id: &str) -> Result<(), String> {
        if !valid_id(id) || !id.starts_with("devin-") {
            return Err("Invalid Devin session ID.".into());
        }
        self.request("POST", &format!("sessions/{id}/archive"), None)?;
        Ok(())
    }

    fn snapshot(self) -> Result<CloudSnapshot, String> {
        let mut snap = CloudSnapshot::default();
        let query = format!("sessions?first=200&is_archived=false&user_ids={}", crate::ws::percent_encode(&self.user));
        let mut path = query.clone();
        let mut cursors = std::collections::HashSet::new();
        loop {
            let page = self.request("GET", &path, None)?;
            let items = page["items"].as_array().ok_or("Missing Devin sessions.")?;
            snap.sessions.extend(items.iter().filter_map(parse_session));
            if page["has_next_page"] != true {
                break;
            }
            let cursor = page["end_cursor"].as_str().filter(|s| !s.is_empty())
                .ok_or("Missing Devin session cursor.")?;
            if !cursors.insert(cursor.to_owned()) {
                return Err("Repeated Devin session cursor.".into());
            }
            path = format!("{query}&after={}", crate::ws::percent_encode(cursor));
        }
        snap.connected = true;
        snap.billing.user_name = self.name;
        snap.billing.user_id = self.user;
        snap.billing.org_id = self.org.clone();
        snap.billing.org_name = self.org.clone();
        snap.orgs.push(OrgInfo { name: self.org.clone(), org_id: self.org, ..Default::default() });
        Ok(snap)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Progress {
    pub running: bool,
    pub failed: bool,
    /// Something the user should know, such as a limit.
    pub note: String,
    pub said: String,
    pub pull_request: String,
}

impl Progress {
    fn of(session: &Value) -> Self {
        let status = session["status"].as_str().unwrap_or_default();
        let detail = session["status_detail"].as_str().unwrap_or_default();
        let (running, failed, note) = match (status, detail) {
            ("new" | "claimed" | "resuming", _) => (true, false, "Starting"),
            (_, "finished" | "inactivity" | "user_request") => (false, false, ""),
            (_, "waiting_for_user") => (false, false, "It has a question"),
            (_, "waiting_for_approval") => (true, false, "Waits for your approval in Devin Cloud"),
            ("running", _) => (true, false, ""),
            ("exit", "") => (false, false, ""),
            (_, "" | "error") => (false, true, "It stopped with an error"),
            (_, other) => return Self { failed: true, note: format!("Devin Cloud stopped it: {}", other.replace('_', " ")), ..Default::default() },
        };
        let link = session["pull_requests"].as_array().and_then(|all| all.last()).and_then(|pr| pr["pr_url"].as_str());
        Self { running, failed, note: note.into(), said: String::new(), pull_request: link.unwrap_or_default().into() }
    }
}

pub fn fetch_snapshot(org: &str) -> CloudSnapshot {
    Access::load(org).and_then(Access::snapshot).unwrap_or_else(|error| CloudSnapshot {
        error,
        ..Default::default()
    })
}

fn parse_session(item: &Value) -> Option<CloudSession> {
    let id = item["session_id"].as_str()?;
    let updated = item["updated_at"].as_i64().or_else(|| item["created_at"].as_i64())?;
    let status = item["status_detail"].as_str().or_else(|| item["status"].as_str()).unwrap_or_default();
    let pull_request = item["pull_requests"].as_array().and_then(|prs| {
        let Some(pr) = prs.first() else { return Some("No PR".into()) };
        match pr["pr_state"].as_str()?.to_ascii_lowercase().as_str() {
            "merged" => Some("Merged".into()),
            "open" => Some("Open".into()),
            "closed" => Some("Closed".into()),
            _ => None,
        }
    });
    Some(CloudSession {
        id: id.into(),
        title: item["title"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(id).into(),
        updated_at: DateTime::from_timestamp(updated, 0)?.to_rfc3339(),
        done: status == "finished" || item["is_archived"] == true,
        status: status.into(),
        acus: item["acus_consumed"].as_f64().unwrap_or_default(),
        pull_request,
        space: String::new(),
        pinned: false,
        unread: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requires_a_personal_token_and_a_safe_organization() {
        assert!(valid_pat("cog_example-123"));
        for token in ["", "cog_", "legacy", "cog_a\nb", "cog_a b", "cog_x\""] {
            assert!(!valid_pat(token));
        }
        let mut identity = json!({"principal_type":"pat_user","user_id":"user-1","devin_sessions_org_id":"org-default"});
        let access = |data: &Value, org: &str| Access::from_identity(String::new(), data, org);
        assert_eq!(access(&identity, "").unwrap().org, "org-default");
        assert_eq!(access(&identity, "org-other").unwrap().org, "org-other");
        assert!(access(&identity, "org-x/../bad").is_err());
        identity["user_id"] = json!("github-oauth2|123");
        assert!(access(&identity, "").is_ok());
        identity["user_id"] = json!("a|&b");
        assert!(access(&identity, "").is_err());
        identity["user_id"] = json!("user-1");
        identity["principal_type"] = json!("windsurf_session");
        assert!(access(&identity, "").is_err());
        identity["principal_type"] = json!("service_user");
        assert!(access(&identity, "").is_err());
    }

    #[test]
    fn cloud_work_ends_when_devin_stops() {
        let of = |status: &str, detail: Value| Progress::of(&json!({"status": status, "status_detail": detail, "pull_requests": [{"pr_url": "https://github.com/a/b/pull/1"}]}));
        assert!(of("new", Value::Null).running && of("running", json!("working")).running);
        let done = of("running", json!("finished"));
        assert!(!done.running && !done.failed && done.pull_request.ends_with("/1"));
        assert_eq!(of("running", json!("waiting_for_user")).note, "It has a question");
        let broke = of("suspended", json!("out_of_credits"));
        assert!(broke.failed && broke.note.contains("out of credits"));
        assert!(of("error", Value::Null).failed && !of("exit", Value::Null).failed);
    }

    #[test]
    fn reads_v3_session_fields() {
        let session = parse_session(&json!({
            "session_id":"devin-test", "title":null, "updated_at":1700000000,
            "status":"suspended", "status_detail":"finished", "acus_consumed":2.5,
            "pull_requests":[{"pr_state":"merged"}]
        })).unwrap();
        assert_eq!(session.title, "devin-test");
        assert_eq!(session.updated_at, "2023-11-14T22:13:20+00:00");
        assert_eq!(session.acus, 2.5);
        assert!(session.done);
        assert_eq!(session.pull_request.as_deref(), Some("Merged"));
    }
}
