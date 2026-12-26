//! Finds new versions in the repository's GitHub releases, checks the download and installs it.
use super::*;
use serde_json::Value;
use std::{
    io::{Read, Write},
    path::Path,
    process::Stdio,
    sync::mpsc::{self, Receiver, Sender},
};

const LATEST: &str = "https://api.github.com/repos/HaydernCenterpoint/Revin/releases/latest";
pub const PAGE: &str = "https://github.com/HaydernCenterpoint/Revin/releases/latest";
const ASSET: &str = if cfg!(target_arch = "aarch64") { "RevinSetup-arm64.exe" } else { "RevinSetup.exe" };

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// API address of the installer, its size and its SHA-256.
    asset: Option<(String, u64, String)>,
}

enum Event {
    Checked(Result<Option<Release>, String>),
    Progress(f32),
    Ready(Result<PathBuf, String>),
}

pub struct Updates {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    pub checking: bool,
    pub checked: bool,
    pub available: Option<Release>,
    pub progress: Option<f32>,
    pub error: String,
    asked: bool,
    hidden: bool,
}

impl Default for Updates {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            checking: false,
            checked: false,
            available: None,
            progress: None,
            error: String::new(),
            asked: false,
            hidden: false,
        }
    }
}

fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    let out = [next()?, next()?, next()?];
    parts.next().is_none().then_some(out)
}

fn newer(candidate: &str, current: &str) -> bool {
    // A finished version replaces the betas before it.
    if let Some((base, _)) = current.split_once('-') {
        return matches!((numbers(candidate), numbers(base)), (Some(a), Some(b)) if a >= b);
    }
    matches!((numbers(candidate), numbers(current)), (Some(a), Some(b)) if a > b)
}

fn parse(release: &Value) -> Option<Release> {
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    numbers(version)?;
    let asset = release["assets"].as_array().into_iter().flatten().find_map(|a| {
        let hash = a["digest"].as_str()?.strip_prefix("sha256:")?;
        let url = a["url"].as_str()?;
        let safe = hash.len() == 64 && url.starts_with("https://api.github.com/");
        (a["name"] == ASSET && safe).then(|| {
            (url.to_owned(), a["size"].as_u64().unwrap_or(0), hash.to_ascii_lowercase())
        })
    });
    Some(Release {
        version: version.to_owned(),
        asset,
    })
}

/// curl reads the address and token from standard input, so neither shows in the process list.
fn curl(url: &str, token: Option<&str>, accept: &str, extra: &str) -> std::io::Result<std::process::Child> {
    let mut config = format!(
        "url = \"{url}\"\nheader = \"Accept: {accept}\"\nuser-agent = \"revin\"\nproto = \"=https\"\nlocation\nconnect-timeout = 10\n{extra}"
    );
    if let Some(token) = token {
        config += &format!("header = \"Authorization: Bearer {token}\"\n");
    }
    let mut child = platform::curl()
        .args(["-sS", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(config.as_bytes())?;
    }
    Ok(child)
}

/// A private repository answers 404 without a token.
fn latest() -> Result<Option<Release>, String> {
    let ask = |token: Option<&str>| -> Result<(u16, String), String> {
        let extra = "max-time = 20\nwrite-out = \"\\n%{http_code}\"\n";
        let out = curl(LATEST, token, "application/vnd.github+json", extra)
            .and_then(|child| child.wait_with_output())
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let (body, code) = text.rsplit_once('\n').unwrap_or(("", "0"));
        Ok((code.trim().parse().unwrap_or(0), body.to_owned()))
    };
    let mut answer = ask(None)?;
    if answer.0 == 404
        && let Ok(token) = github::github_token()
    {
        answer = ask(Some(&token))?;
    }
    match answer.0 {
        200 => {}
        404 => return Ok(None),
        0 => return Err("GitHub could not be reached.".into()),
        code => return Err(format!("GitHub answered with status {code}.")),
    }
    let value: Value = serde_json::from_str(&answer.1).map_err(|e| e.to_string())?;
    Ok(parse(&value).filter(|r| newer(&r.version, env!("CARGO_PKG_VERSION"))))
}

fn sha256(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn download(release: &Release, dir: &Path, report: impl Fn(f32)) -> Result<PathBuf, String> {
    let (url, size, hash) = release.asset.as_ref().ok_or("This release has no installer.")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = dir.join(ASSET);
    let _ = fs::remove_file(&file);
    let token = github::github_token().ok();
    let path = file.display().to_string().replace('\\', "/");
    let extra = format!("fail\nmax-time = 1800\noutput = \"{path}\"\n");
    let mut child = curl(url, token.as_deref(), "application/octet-stream", &extra)
        .map_err(|e| format!("Could not start the download: {e}"))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        let have = fs::metadata(&file).map_or(0, |m| m.len());
        report((have as f32 / (*size).max(1) as f32).min(1.));
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    if !status.success() {
        return Err("The download failed. Check your connection and try again.".into());
    }
    if sha256(&file).map_err(|e| e.to_string())? != *hash {
        let _ = fs::remove_file(&file);
        return Err("The download does not match its checksum, so it was not installed.".into());
    }
    Ok(file)
}

impl App {
    pub(super) fn check_updates(&mut self) {
        let updates = &mut self.updates;
        if updates.checking || updates.progress.is_some() {
            return;
        }
        updates.checking = true;
        updates.error.clear();
        let (tx, ctx) = (updates.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Checked(latest()));
            ctx.request_repaint();
        });
    }

    fn start_update(&mut self) {
        let Some(release) = self.updates.available.clone() else { return };
        if !setup::installed() || release.asset.is_none() {
            cloud::open_url(PAGE);
            return;
        }
        self.updates.progress = Some(0.);
        self.updates.error.clear();
        let (tx, ctx) = (self.updates.tx.clone(), self.ctx.clone());
        let dir = platform::app_dir().join("updates");
        std::thread::spawn(move || {
            let result = download(&release, &dir, |done| {
                let _ = tx.send(Event::Progress(done));
                ctx.request_repaint();
            });
            let _ = tx.send(Event::Ready(result));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_updates(&mut self) {
        if !self.updates.asked {
            self.updates.asked = true;
            if self.prefs.desktop.auto_update && setup::installed() {
                self.check_updates();
            }
        }
        while let Ok(event) = self.updates.rx.try_recv() {
            let updates = &mut self.updates;
            match event {
                Event::Checked(result) => {
                    updates.checking = false;
                    match result {
                        Ok(found) => {
                            updates.checked = true;
                            updates.hidden = false;
                            updates.available = found;
                        }
                        Err(e) => updates.error = e,
                    }
                }
                Event::Progress(done) => updates.progress = Some(done),
                Event::Ready(result) => {
                    updates.progress = None;
                    match result.and_then(|file| {
                        std::process::Command::new(&file)
                            .arg("--update")
                            .spawn()
                            .map_err(|e| format!("Could not start the installer: {e}"))
                    }) {
                        // Closing asks about unsaved files first, as usual.
                        Ok(_) => self.ctx.send_viewport_cmd(ViewportCommand::Close),
                        Err(e) => updates.error = e,
                    }
                }
            }
        }
    }

    fn update_button(&mut self, ui: &mut Ui) {
        let Some(release) = &self.updates.available else { return };
        if let Some(done) = self.updates.progress {
            ui.add(Spinner::new().size(16.).color(theme::primary()));
            ui.label(format!("Downloading {}%", (done * 100.) as u32));
            return;
        }
        let label = format!("Update to {}", release.version);
        if ui.button(label).clicked() {
            let busy = self.chat.waiting || self.background.iter().any(|t| t.chat.waiting);
            if busy {
                self.notice = "Wait for running sessions to finish before updating.".into();
            } else {
                self.start_update();
            }
        }
    }

    pub(super) fn update_settings(&mut self, ui: &mut Ui) {
        let status = if self.updates.checking {
            "Checking for updates".into()
        } else if !self.updates.error.is_empty() {
            self.updates.error.clone()
        } else if let Some(release) = &self.updates.available {
            format!("Revin {} is available.", release.version)
        } else if self.updates.checked {
            "Revin is up to date.".into()
        } else {
            "Updates come from the Revin releases on GitHub.".into()
        };
        ui.label(RichText::new(status).size(13.).color(theme::fg2()));
        ui.add_space(6.);
        ui.horizontal(|ui| {
            self.update_button(ui);
            let idle = !self.updates.checking && self.updates.progress.is_none();
            if ui.add_enabled(idle, Button::new("Check for updates")).clicked() {
                self.check_updates();
            }
        });
        ui.add_space(6.);
        let mut auto = self.prefs.desktop.auto_update;
        if ui.checkbox(&mut auto, "Check when Revin starts").changed() {
            self.prefs.desktop.auto_update = auto;
            self.save_prefs();
        }
    }

    /// A small card in the corner once a new version is found.
    pub(super) fn update_card(&mut self, ctx: &Context) {
        if self.updates.available.is_none() || self.updates.hidden || self.view == View::Editor {
            return;
        }
        Area::new(Id::unique("update_card"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-18., -18.))
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        self.update_button(ui);
                        if self.updates.progress.is_none() && ui.button("Later").clicked() {
                            self.updates.hidden = true;
                        }
                    });
                    if !self.updates.error.is_empty() {
                        ui.label(RichText::new(&self.updates.error).size(12.).color(theme::amber()));
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.2.10", "0.2.10-beta.1") && newer("0.2.11", "0.2.10-beta.1") && !newer("0.2.9", "0.2.10-beta.1"));
        assert!(newer("0.10.0", "0.9.9") && newer("v1.0.0", "0.9.9"));
        for (a, b) in [("0.2.0", "0.2.0"), ("0.1.9", "0.2.0"), ("1.0", "0.2.0"), ("1.0.0-rc", "0.2.0")] {
            assert!(!newer(a, b), "{a}");
        }
    }

    #[test]
    fn only_a_checksummed_installer_from_github_is_accepted() {
        let hash = "AB".repeat(32);
        let make = |name: &str, url: &str, digest: Value| {
            serde_json::json!({"tag_name": "v0.3.0", "assets": [{"name": name, "url": url, "digest": digest, "size": 9}]})
        };
        let api = "https://api.github.com/repos/x/releases/assets/1";
        let good = parse(&make(ASSET, api, format!("sha256:{hash}").into())).unwrap();
        assert_eq!(good.asset.unwrap().2, hash.to_lowercase());
        for bad in [
            make("other.exe", api, format!("sha256:{hash}").into()),
            make(ASSET, "https://example.org/1", format!("sha256:{hash}").into()),
            make(ASSET, api, Value::Null),
        ] {
            assert!(parse(&bad).unwrap().asset.is_none());
        }
        assert!(parse(&serde_json::json!({"tag_name": "nightly"})).is_none());
    }

    #[test]
    #[ignore = "downloads the published release"]
    fn live_release_downloads_and_verifies() {
        let token = github::github_token().ok();
        let out = curl(LATEST, token.as_deref(), "application/vnd.github+json", "")
            .and_then(|child| child.wait_with_output())
            .unwrap();
        let release = parse(&serde_json::from_slice(&out.stdout).unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        assert!(download(&release, dir.path(), |_| ()).unwrap().is_file());
        assert_eq!(latest().unwrap(), None);
    }
}
