use super::{devin_binary, devin_cmd};
use crate::ui::Context;
use std::{
    io,
    sync::mpsc::{self, Receiver},
    thread,
};

#[derive(Clone, Debug, Default)]
pub struct AccountInfo {
    pub logged_in: bool,
    pub name: String,
    pub email: String,
    pub tier: String,
    pub plan: String,
    pub team_membership: String,
    pub allowed_models: String,
    pub api_server: String,
    pub devin_webapp: String,
    pub binary_source: String,
}

pub fn parse_auth_status(raw: &str) -> AccountInfo {
    let lower = raw.to_lowercase();
    let offline = [
        "not logged in",
        "not authenticated",
        "not signed in",
        "logged out",
    ]
    .iter()
    .any(|s| lower.contains(s));
    let logged_in = !offline
        && (lower.contains("logged in")
            || lower.contains("authenticated")
            || lower.contains("signed in"));

    let mut info = AccountInfo {
        logged_in,
        binary_source: devin_binary().display().to_string(),
        ..Default::default()
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let val = v.trim().to_string();
        match k.trim() {
            "Name" => info.name = val,
            "Email" => info.email = val,
            "Tier" => info.tier = val,
            "Plan" => info.plan = val,
            "Team membership" => info.team_membership = val,
            "Allowed models" => info.allowed_models = val,
            "API server" => info.api_server = val,
            "Devin webapp" => info.devin_webapp = val,
            _ => {}
        }
    }
    info
}

pub enum Auth {
    Checking(Receiver<io::Result<AccountInfo>>),
    Ready(AccountInfo),
    Offline,
    Failed(String),
}

/// Optionally runs `devin auth login` (opens the browser), then reads `devin auth status`.
fn auth_status(login: bool) -> io::Result<AccountInfo> {
    read_status(login).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => io::Error::other(
            "Devin is not on this computer yet. Install the Devin desktop app or its command line tool, then try again.",
        ),
        _ => error,
    })
}

fn read_status(login: bool) -> io::Result<AccountInfo> {
    if login {
        let status = crate::platform::own_console(&mut devin_cmd())
            .args(["auth", "login"])
            .status()?;
        if !status.success() {
            return Err(io::Error::other("Sign-in did not finish. Try again."));
        }
    }
    let out = devin_cmd().args(["auth", "status"]).output()?;
    let raw = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut info = parse_auth_status(&raw);
    if login && out.status.success() {
        info.logged_in = true;
    }
    if !info.logged_in && !out.status.success() && !raw.to_lowercase().contains("not ") {
        return Err(io::Error::other(
            "Could not check Devin login. Run devin auth status.",
        ));
    }
    Ok(info)
}

impl Auth {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    pub fn check(ctx: Context, login: bool) -> Self {
        Self::spawn(ctx, move || auth_status(login))
    }

    /// Signs out, then signs in again in the browser so a different Devin account can be picked.
    pub fn switch_account(ctx: Context) -> Self {
        Self::spawn(ctx, || {
            devin_cmd().args(["auth", "logout"]).output()?;
            auth_status(true)
        })
    }

    fn spawn(ctx: Context, job: impl FnOnce() -> io::Result<AccountInfo> + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        Self::Checking(rx)
    }

    pub fn logout(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = devin_cmd().args(["auth", "logout"]).output();
            let _ = tx.send(Ok(AccountInfo::default()));
            ctx.request_repaint();
        });
        Self::Checking(rx)
    }

    pub fn poll(&mut self) -> bool {
        if let Self::Checking(rx) = self
            && let Ok(result) = rx.try_recv()
        {
            *self = match result {
                Ok(info) if info.logged_in => Self::Ready(info),
                Ok(_) => Self::Offline,
                Err(e) => Self::Failed(e.to_string()),
            };
            return true;
        }
        false
    }
}
