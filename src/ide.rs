//! IDE view wrapping RSCode (VS Code rebuilt in Rust) alongside the live Devin AI panel,
//! with a two-way loopback bridge for active file/selection context, diagnostics, and quick AI actions.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
use crate::ide_win::Host as PlatformHost;
#[cfg(not(windows))]
use crate::ide_unix::Host as PlatformHost;

const EXT_PACKAGE_JSON: &str = include_str!("../assets/rscode-devin-ai/package.json");
const EXT_JS: &str = include_str!("../assets/rscode-devin-ai/extension.js");
const WATERMARK_SVG: &str = include_str!("../assets/rscode-devin-ai/letterpress.svg");
const OLD_WATERMARK: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"2 2 44 44\" width=\"44\" height=\"44\"><path fill=\"#000\"";
const RSCODE_WATERMARK_PREFIX: &[u8] =
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"172 172 680 680\"";
const RSCODE_WATERMARK_MARKER: &[u8] = b"M442 172H582A120";
/// The RSCode release Revin installs. Update the version and every hash together.
const RSCODE_VERSION: &str = "1.151.0.5";
const RSCODE_ASSETS: [(&str, &str); 5] = [
    ("win32-x64.zip", "bda955378a8b51e3e4481ce4b23425f1699152d5098457753d9d64132aff39f8"),
    ("darwin-arm64.zip", "5ca6c4f791cfd3e8e1f9e1ed0463c2b95e01f5b8c295b16280d05745202a75eb"),
    ("darwin-x64.zip", "06f7ac94354d9c9070d7cc38bb0c19061d248490dcc3b262872419978c752606"),
    ("linux-arm64.tar.gz", "170a2eaebd65049ee42bdd34840a79ed6caf28f0086e87577139d5532951089e"),
    ("linux-x64.tar.gz", "f8e2db834aff73436fda7116a53b5c308b80310004fe53dca269244ce1873a43"),
];
const MAX_HTTP_BODY: usize = 256 * 1024;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdeEngine {
    #[default]
    RsCode,
    BuiltIn,
}

#[derive(Default, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IdeContext {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub relative_path: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub start_line: usize,
    #[serde(default)]
    pub end_line: usize,
    #[serde(default)]
    pub selection: String,
    #[serde(default)]
    pub diagnostics_count: usize,
    #[serde(default)]
    pub diagnostics_summary: String,
}

impl IdeContext {
    pub fn label(&self) -> String {
        let name = if !self.relative_path.is_empty() {
            self.relative_path.as_str()
        } else {
            Path::new(&self.file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
        };
        if name.is_empty() {
            return String::new();
        }
        if self.start_line > 0 && self.end_line > self.start_line {
            format!("{name}:{}-{}", self.start_line, self.end_line)
        } else if self.start_line > 0 {
            format!("{name}:{}", self.start_line)
        } else {
            name.to_owned()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdeAction {
    Ask,
    Explain,
    Fix,
    Review,
    Attach,
    ToggleAi,
    SwitchAgents,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum BridgeCommand {
    OpenFile {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<usize>,
    },
    OpenFolder {
        path: String,
    },
    RunCommand {
        command: String,
    },
}

#[derive(Clone, Debug)]
enum BridgeEvent {
    Context(IdeContext),
    Action(IdeAction, IdeContext),
}

#[derive(Deserialize)]
struct ActionPayload {
    action: String,
    #[serde(default)]
    context: IdeContext,
}

fn make_token() -> String {
    crate::media::secret()
}

/// `file` from the bridge, only when it lies inside the open project folder.
fn project_file(folder: &Path, file: &str) -> Option<PathBuf> {
    aicore::tools::resolve_in(folder, file).ok()
}

fn constant_eq(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    ab.iter()
        .zip(bb.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

pub struct IdeBridge {
    port: u16,
    token: String,
    stop: Arc<AtomicBool>,
    events: Arc<Mutex<VecDeque<BridgeEvent>>>,
    commands: Arc<Mutex<VecDeque<BridgeCommand>>>,
}

impl IdeBridge {
    pub fn start(ctx: Option<Context>) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let token = make_token();
        let stop = Arc::new(AtomicBool::new(false));
        let events = Arc::new(Mutex::new(VecDeque::new()));
        let commands = Arc::new(Mutex::new(VecDeque::new()));

        let stop_t = Arc::clone(&stop);
        let events_t = Arc::clone(&events);
        let commands_t = Arc::clone(&commands);
        let token_t = token.clone();
        thread::spawn(move || {
            while !stop_t.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        handle_http(stream, &token_t, &events_t, &commands_t, ctx.as_ref());
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            port,
            token,
            stop,
            events,
            commands,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn queue_open_file(&self, path: &Path, line: Option<usize>) {
        if let Ok(mut q) = self.commands.lock() {
            q.push_back(BridgeCommand::OpenFile {
                path: path.display().to_string(),
                line,
            });
        }
    }

    pub fn queue_open_folder(&self, path: &Path) {
        if let Ok(mut q) = self.commands.lock() {
            q.push_back(BridgeCommand::OpenFolder {
                path: path.display().to_string(),
            });
        }
    }

    pub fn queue_run_command(&self, command: &str) {
        if let Ok(mut q) = self.commands.lock() {
            q.push_back(BridgeCommand::RunCommand {
                command: command.to_owned(),
            });
        }
    }

    fn drain_events(&self) -> Vec<BridgeEvent> {
        self.events
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }
}

impl Drop for IdeBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn write_http(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
    // Closing with unread data resets the connection, and the answer can be lost with it.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let mut rest = [0; 4096];
    for _ in 0..64 {
        if !matches!(stream.read(&mut rest), Ok(1..)) {
            break;
        }
    }
}

fn handle_http(
    mut stream: TcpStream,
    expected_token: &str,
    events: &Arc<Mutex<VecDeque<BridgeEvent>>>,
    commands: &Arc<Mutex<VecDeque<BridgeCommand>>>,
    ctx: Option<&Context>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut content_len: usize = 0;
    let mut supplied_token = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("x-devin-token") {
                supplied_token = v.trim().to_owned();
            }
        }
    }

    if !constant_eq(&supplied_token, expected_token) {
        write_http(&mut stream, "401 Unauthorized", r#"{"error":"unauthorized"}"#);
        return;
    }
    if content_len > MAX_HTTP_BODY {
        write_http(&mut stream, "413 Payload Too Large", r#"{"error":"too_large"}"#);
        return;
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 && reader.read_exact(&mut body).is_err() {
        write_http(&mut stream, "400 Bad Request", r#"{"error":"bad_body"}"#);
        return;
    }

    match (method, path) {
        ("GET", "/health") => write_http(&mut stream, "200 OK", r#"{"ok":true}"#),
        ("GET", "/poll") => {
            let cmds: Vec<BridgeCommand> = commands
                .lock()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            let payload = serde_json::json!({ "commands": cmds }).to_string();
            write_http(&mut stream, "200 OK", &payload);
        }
        ("POST", "/context") => {
            if let Ok(ic) = serde_json::from_slice::<IdeContext>(&body) {
                if let Ok(mut q) = events.lock() {
                    q.push_back(BridgeEvent::Context(ic));
                }
                if let Some(c) = ctx {
                    c.request_repaint();
                }
                write_http(&mut stream, "200 OK", r#"{"ok":true}"#);
            } else {
                write_http(&mut stream, "400 Bad Request", r#"{"error":"invalid_json"}"#);
            }
        }
        ("POST", "/action") => {
            if let Ok(payload) = serde_json::from_slice::<ActionPayload>(&body) {
                let action = match payload.action.as_str() {
                    "ask" => Some(IdeAction::Ask),
                    "explain" => Some(IdeAction::Explain),
                    "fix" => Some(IdeAction::Fix),
                    "review" => Some(IdeAction::Review),
                    "attach" => Some(IdeAction::Attach),
                    "toggle_ai" => Some(IdeAction::ToggleAi),
                    "switch_agents" => Some(IdeAction::SwitchAgents),
                    _ => None,
                };
                if let Some(act) = action {
                    if let Ok(mut q) = events.lock() {
                        q.push_back(BridgeEvent::Action(act, payload.context));
                    }
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                }
                write_http(&mut stream, "200 OK", r#"{"ok":true}"#);
            } else {
                write_http(&mut stream, "400 Bad Request", r#"{"error":"invalid_json"}"#);
            }
        }
        _ => write_http(&mut stream, "404 Not Found", r#"{"error":"not_found"}"#),
    }
}

pub fn rscode_base_dir() -> PathBuf {
    platform::app_dir()
}

fn find_rscode_in_dir(dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let candidates = [dir.join("rscode.exe"), dir.join("bin").join("rscode.exe")];
    #[cfg(target_os = "macos")]
    let candidates = [
        dir.join("RSCode.app/Contents/MacOS/rscode"),
        dir.join("rscode"),
    ];
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let candidates = [dir.join("rscode"), dir.join("bin/rscode")];

    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                #[cfg(windows)]
                let sub = p.join("rscode.exe");
                #[cfg(target_os = "macos")]
                let sub = if p.extension().is_some_and(|e| e == "app") {
                    p.join("Contents/MacOS/rscode")
                } else {
                    p.join("RSCode.app/Contents/MacOS/rscode")
                };
                #[cfg(all(not(windows), not(target_os = "macos")))]
                let sub = p.join("rscode");
                if sub.is_file() {
                    return Some(sub);
                }
            }
        }
    }
    None
}

pub fn find_rscode_binary() -> Option<PathBuf> {
    if let Some(env_bin) = std::env::var_os("REVIN_RSCODE_BIN") {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Some(found) = find_rscode_in_dir(&dir.join("rscode"))
    {
        return Some(found);
    }
    if let Some(found) = find_rscode_in_dir(&rscode_base_dir().join("rscode")) {
        return Some(found);
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Programs/RSCode/rscode.exe");
            if p.is_file() {
                return Some(p);
            }
        }
        let scoop = platform::home().join("scoop/apps/rscode/current/rscode.exe");
        if scoop.is_file() {
            return Some(scoop);
        }
    }
    #[cfg(target_os = "macos")]
    {
        for p in [
            PathBuf::from("/Applications/RSCode.app/Contents/MacOS/rscode"),
            platform::home().join("Applications/RSCode.app/Contents/MacOS/rscode"),
        ] {
            if p.is_file() {
                return Some(p);
            }
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        for p in [
            PathBuf::from("/usr/bin/rscode"),
            PathBuf::from("/usr/local/bin/rscode"),
            platform::home().join(".local/bin/rscode"),
        ] {
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let bin_name = if cfg!(windows) { "rscode.exe" } else { "rscode" };
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(bin_name))
            .find(|p| p.is_file())
    })
}

pub(super) fn read_settings(file: &Path) -> io::Result<serde_json::Map<String, Value>> {
    match fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e),
    }
}

pub fn sync_rscode_theme(user_data: &Path, id: theme::ThemeId) -> io::Result<()> {
    let file = user_data.join("User/settings.json");
    let mut obj = read_settings(&file)?;
    let (base, custom) = theme::rscode_theme_settings(id);
    obj.insert("workbench.colorTheme".to_owned(), json!(base));
    obj.insert("workbench.colorCustomizations".to_owned(), custom);
    store::save_json(&file, &obj)
}

pub fn seed_rscode_settings(user_data: &Path) -> io::Result<()> {
    let file = user_data.join("User/settings.json");
    // RSCode can open JSON with comments. Leave such files for the editor to manage.
    let mut obj = match read_settings(&file) {
        Err(e) if e.kind() == io::ErrorKind::InvalidData => return Ok(()),
        result => result?,
    };

    let (base, custom) = theme::rscode_theme_settings(theme::current_id());
    let defaults: [(&str, Value); 9] = [
        ("workbench.iconTheme", json!(fileicon::THEME)),
        ("window.titleBarStyle", json!("native")),
        ("window.menuBarVisibility", json!("hidden")),
        ("window.commandCenter", json!(false)),
        ("workbench.layoutControl.enabled", json!(false)),
        ("workbench.colorTheme", json!(base)),
        ("security.workspace.trust.enabled", json!(false)),
        ("workbench.startupEditor", json!("none")),
        ("workbench.colorCustomizations", custom),
    ];
    let mut changed = !file.exists();
    for (k, v) in defaults {
        if !obj.contains_key(k) {
            obj.insert(k.to_owned(), v);
            changed = true;
        }
    }
    if changed {
        store::save_json(&file, &obj)?;
    }
    Ok(())
}

fn file_uri_json(path: &Path) -> Value {
    let raw = path.to_string_lossy().replace('\\', "/");
    let uri_path = if raw.starts_with('/') {
        raw
    } else {
        format!("/{raw}")
    };
    json!({
        "$mid": 1,
        "scheme": "file",
        "authority": "",
        "path": uri_path,
        "query": "",
        "fragment": ""
    })
}

pub fn materialize_devin_extension(extensions_dir: &Path) -> io::Result<()> {
    let folder_name = "devin.devin-ai-bridge-0.1.0";
    let ext_dir = extensions_dir.join(folder_name);
    fs::create_dir_all(&ext_dir)?;
    let pkg = ext_dir.join("package.json");
    if fs::read_to_string(&pkg).ok().as_deref() != Some(EXT_PACKAGE_JSON) {
        fs::write(&pkg, EXT_PACKAGE_JSON)?;
    }
    let js = ext_dir.join("extension.js");
    if fs::read_to_string(&js).ok().as_deref() != Some(EXT_JS) {
        fs::write(&js, EXT_JS)?;
    }
    register_extension(extensions_dir, "devin.devin-ai-bridge", "0.1.0", folder_name);
    Ok(())
}

/// The icons of the IDE view. An older copy leaves the list, so only one is offered.
pub fn materialize_icons(extensions_dir: &Path) -> io::Result<()> {
    let (folder, version) = fileicon::write_extension(extensions_dir)?;
    register_extension(extensions_dir, &format!("revin.{}", fileicon::THEME), &version, &folder);
    Ok(())
}

/// A profile that exists lists its extensions. Without one the IDE finds the folders by itself.
fn register_extension(extensions_dir: &Path, id: &str, version: &str, folder_name: &str) {
    let profile_path = extensions_dir.join("extensions.json");
    if profile_path.is_file()
        && let Ok(text) = fs::read_to_string(&profile_path)
        && let Ok(mut list) = serde_json::from_str::<Vec<Value>>(&text)
    {
        let same = |e: &Value| e["identifier"]["id"].as_str().is_some_and(|other| other.eq_ignore_ascii_case(id));
        if !list.iter().any(|e| same(e) && e["version"] == version) {
            list.retain(|e| !same(e));
            list.push(json!({
                "identifier": { "id": id },
                "version": version,
                "location": file_uri_json(&extensions_dir.join(folder_name)),
                "relativeLocation": folder_name
            }));
            if let Ok(pretty) = serde_json::to_string_pretty(&list) {
                let _ = fs::write(&profile_path, pretty);
            }
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Replaces RSCode's embedded empty-editor watermark SVG with the Revin mark inside Revin's
/// managed RSCode binary (exact byte length, space-padded before closing svg tag, idempotent).
pub fn patch_rscode_watermark_bytes(bytes: &mut [u8]) -> bool {
    // A runtime patched by an earlier version carries the mark of that time.
    let found = [
        (RSCODE_WATERMARK_PREFIX, RSCODE_WATERMARK_MARKER),
        (OLD_WATERMARK, OLD_WATERMARK),
    ]
    .into_iter()
    .find_map(|(prefix, marker)| Some((find_subslice(bytes, prefix)?, marker)));
    let Some((start, marker)) = found else {
        return false;
    };
    let tail = &bytes[start..bytes.len().min(start + 1024)];
    if find_subslice(tail, marker).is_none() {
        return false;
    }
    let Some(close_rel) = find_subslice(tail, b"</svg>") else {
        return false;
    };
    let slot_len = close_rel + b"</svg>".len();
    let clean = WATERMARK_SVG.trim();
    let Some(base) = clean.strip_suffix("</svg>") else {
        return false;
    };
    let needed = base.len() + b"</svg>".len();
    if needed > slot_len {
        return false;
    }
    let mut replacement = Vec::with_capacity(slot_len);
    replacement.extend_from_slice(base.as_bytes());
    replacement.resize(slot_len - b"</svg>".len(), b' ');
    replacement.extend_from_slice(b"</svg>");
    bytes[start..start + slot_len].copy_from_slice(&replacement);
    true
}

/// Exact-length in-place branding replacements for Revin's managed IDE runtime binary.
pub fn patch_ide_branding_bytes(bytes: &mut [u8]) -> bool {
    let mut changed = patch_rscode_watermark_bytes(bytes);
    const PAIRS: &[(&[u8], &[u8])] = &[
        (b"\"nameShort\": \"RSCode\"", b"\"nameShort\": \"Devin\" "),
        (b"\"nameLong\": \"RSCode\"", b"\"nameLong\": \"Devin\" "),
        (b"core editor in RSCode is", b"core editor in Devin  is"),
        (b"RSCode comes with the", b"Devin  comes with the"),
        (b"RSCode's IntelliSense", b"Devin's  IntelliSense"),
        (b"features in RSCode.", b"features in Devin ."),
        (b"\"RSCode: the extension", b"\"Devin:  the extension"),
        (b"\"The RSCode icon:", b"\"The Devin  icon:"),
        (b"\"RSCode: the look", b"\"Devin:  the look"),
        (b"releases of RSCode.", b"releases of Devin ."),
    ];
    for &(needle, replacement) in PAIRS {
        debug_assert_eq!(needle.len(), replacement.len());
        let mut offset = 0usize;
        while let Some(rel) = find_subslice(&bytes[offset..], needle) {
            let pos = offset + rel;
            bytes[pos..pos + needle.len()].copy_from_slice(replacement);
            offset = pos + needle.len();
            changed = true;
        }
    }
    changed
}

fn patch_managed_product_json(bin: &Path) {
    let Some(dir) = bin.parent() else {
        return;
    };
    let candidates = [
        dir.join("resources/app/product.json"),
        dir.join("../Resources/app/product.json"),
    ];
    for path in candidates {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let mut changed = false;
        for key in ["nameShort", "nameLong"] {
            if val[key].as_str() != Some("Devin") {
                val[key] = json!("Devin");
                changed = true;
            }
        }
        if changed && let Ok(pretty) = serde_json::to_string_pretty(&val) {
            let _ = fs::write(&path, pretty);
        }
    }
}

pub fn patch_managed_rscode_watermark(bin: &Path) {
    if !bin.starts_with(rscode_base_dir()) {
        return;
    }
    patch_managed_product_json(bin);
    let marker = bin.with_file_name(".revin-brand-v4");
    if marker.is_file() {
        return;
    }
    let Ok(mut bytes) = fs::read(bin) else {
        return;
    };
    if patch_ide_branding_bytes(&mut bytes) {
        let tmp = bin.with_extension("devin-tmp");
        if fs::write(&tmp, &bytes).is_ok() && fs::rename(&tmp, bin).is_ok() {
            #[cfg(target_os = "macos")]
            {
                let _ = std::process::Command::new("codesign")
                    .args(["--force", "--sign", "-"])
                    .arg(bin)
                    .output();
            }
            let _ = fs::write(&marker, b"1");
        } else {
            let _ = fs::remove_file(&tmp);
        }
    } else {
        let _ = fs::write(&marker, b"1");
    }
}

fn release_asset_suffix() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "win32-arm64.zip"
    }
    #[cfg(all(target_os = "windows", not(target_arch = "aarch64")))]
    {
        "win32-x64.zip"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "darwin-arm64.zip"
    }
    #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
    {
        "darwin-x64.zip"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64.tar.gz"
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        "linux-x64.tar.gz"
    }
}

fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let read_error = |e| format!("Could not check the Devin IDE download: {e}");
    let mut file = fs::File::open(path).map_err(read_error)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        match file.read(&mut buf).map_err(read_error)? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual == expected {
        Ok(())
    } else {
        Err("The Devin IDE download does not match its expected SHA-256, so it was not installed.".into())
    }
}

fn download_and_install_rscode() -> Result<PathBuf, String> {
    let curl = if cfg!(windows) { "curl.exe" } else { "curl" };
    let suffix = release_asset_suffix();
    let (_, sha256) = RSCODE_ASSETS
        .iter()
        .find(|(name, _)| *name == suffix)
        .ok_or_else(|| format!("Devin IDE is not available for {suffix}"))?;
    let url = format!(
        "https://github.com/rokartur/rscode/releases/download/v{RSCODE_VERSION}/RSCode-{RSCODE_VERSION}-{suffix}"
    );

    let dest = rscode_base_dir().join("rscode");
    fs::create_dir_all(&dest).map_err(|e| format!("Could not create Devin IDE directory: {e}"))?;
    let download = tempfile::tempdir().map_err(|e| format!("Could not create a download folder: {e}"))?;
    let archive = download.path().join(suffix);
    let dl = std::process::Command::new(curl)
        .args(["-fsSL", "-o"])
        .arg(&archive)
        .arg(&url)
        .output()
        .map_err(|e| format!("Failed downloading Devin IDE: {e}"))?;
    if !dl.status.success() {
        return Err(format!(
            "Devin IDE download failed: {}",
            String::from_utf8_lossy(&dl.stderr).trim()
        ));
    }
    verify_sha256(&archive, sha256)?;

    #[cfg(target_os = "macos")]
    let extract = std::process::Command::new("ditto")
        .args(["-x", "-k"])
        .arg(&archive)
        .arg(&dest)
        .output();
    #[cfg(not(target_os = "macos"))]
    let extract = {
        let tar = if cfg!(windows) { "tar.exe" } else { "tar" };
        std::process::Command::new(tar)
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(&dest)
            .output()
    };
    let extract = extract.map_err(|e| format!("Could not extract Devin IDE archive: {e}"))?;
    if !extract.status.success() {
        return Err(format!(
            "Devin IDE extract failed: {}",
            String::from_utf8_lossy(&extract.stderr).trim()
        ));
    }
    find_rscode_in_dir(&dest)
        .ok_or_else(|| format!("Devin IDE extracted to {}, but binary was not found.", dest.display()))
}

pub struct IdeState {
    pub engine: IdeEngine,
    pub ai_open: bool,
    pub split_ratio: f32,
    pub rscode_bin: Option<PathBuf>,
    pub context: IdeContext,
    pub viewport: Option<Rect>,
    pub error: String,
    pub installing: bool,
    extensions_requested: bool,
    install_rx: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    bridge: Option<IdeBridge>,
    host: PlatformHost,
    last_folder: PathBuf,
    last_launch: Option<Instant>,
    auto_restart_paused: bool,
}

impl Default for IdeState {
    fn default() -> Self {
        Self {
            engine: IdeEngine::RsCode,
            ai_open: true,
            split_ratio: 0.72,
            rscode_bin: find_rscode_binary(),
            context: IdeContext::default(),
            viewport: None,
            error: String::new(),
            installing: false,
            extensions_requested: false,
            install_rx: None,
            bridge: None,
            host: PlatformHost::default(),
            last_folder: PathBuf::new(),
            last_launch: None,
            auto_restart_paused: false,
        }
    }
}

impl IdeState {
    fn should_pause_restart(&self, now: Instant) -> bool {
        self.auto_restart_paused
            || self
                .last_launch
                .is_some_and(|launched| now.saturating_duration_since(launched) < Duration::from_secs(15))
    }

    pub fn start_install(&mut self, ctx: Context) {
        if self.installing {
            return;
        }
        self.installing = true;
        self.error.clear();
        let (tx, rx) = mpsc::channel();
        self.install_rx = Some(rx);
        thread::spawn(move || {
            let res = download_and_install_rscode();
            if let Ok(bin) = &res {
                patch_managed_rscode_watermark(bin);
            }
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    fn ensure_started(&mut self, ctx: &Context, folder: &Path) {
        if self.host.is_running() {
            return;
        }
        if self.auto_restart_paused {
            return;
        }
        if self.should_pause_restart(Instant::now()) {
            self.auto_restart_paused = true;
            self.error =
                "Devin IDE exited unexpectedly. Relaunch or switch to the built-in editor.".into();
            return;
        }
        let Some(bin) = self.rscode_bin.clone() else {
            return;
        };
        patch_managed_rscode_watermark(&bin);
        let base = rscode_base_dir();
        let user_data = base.join("rscode-data");
        let ext_dir = base.join("rscode-extensions");
        if let Err(e) = seed_rscode_settings(&user_data) {
            self.error = format!("Could not prepare Devin IDE settings: {e}");
            return;
        }
        let _ = sync_rscode_theme(&user_data, theme::current_id());
        if let Err(e) = materialize_devin_extension(&ext_dir) {
            self.error = format!("Could not prepare Devin AI bridge extension: {e}");
            return;
        }
        // The IDE works without them.
        if let Err(e) = materialize_icons(&ext_dir) {
            eprintln!("Could not prepare the file icons: {e}");
        }
        if self.bridge.is_none() {
            match IdeBridge::start(Some(ctx.clone())) {
                Ok(b) => self.bridge = Some(b),
                Err(e) => {
                    self.error = format!("Could not start IDE bridge: {e}");
                    return;
                }
            }
        }
        let (port, token) = match &self.bridge {
            Some(b) => (b.port(), b.token().to_owned()),
            None => (0, String::new()),
        };
        match self
            .host
            .launch(&bin, &user_data, &ext_dir, folder, port, &token)
        {
            Ok(()) => {
                self.error.clear();
                self.last_folder = folder.to_path_buf();
                self.last_launch = Some(Instant::now());
                self.auto_restart_paused = false;
            }
            Err(e) => self.error = e,
        }
    }

    pub fn restart(&mut self, ctx: &Context, folder: &Path) {
        self.host.stop();
        self.error.clear();
        self.last_launch = None;
        self.auto_restart_paused = false;
        self.rscode_bin = find_rscode_binary();
        self.ensure_started(ctx, folder);
    }

    pub fn open_folder(&mut self, folder: &Path) {
        if self.last_folder == folder {
            return;
        }
        self.last_folder = folder.to_path_buf();
        if let Some(b) = &self.bridge
            && self.host.is_running()
        {
            b.queue_open_folder(folder);
        }
    }

    pub fn open_file(&mut self, path: &Path, line: Option<usize>) {
        if let Some(b) = &self.bridge
            && self.host.is_running()
        {
            b.queue_open_file(path, line);
        }
    }

    pub fn open_extensions(&mut self) {
        self.extensions_requested = true;
    }

    pub fn run_command(&mut self, command: &str) {
        if let Some(b) = &self.bridge
            && self.host.is_running()
        {
            b.queue_run_command(command);
        }
    }

    pub fn sync_theme(&mut self, id: theme::ThemeId) {
        let user_data = rscode_base_dir().join("rscode-data");
        let _ = sync_rscode_theme(&user_data, id);
    }

    /// Use the same code font in the IDE, or give the choice back to it.
    pub fn sync_font(&mut self, family: Option<&str>) {
        let file = rscode_base_dir().join("rscode-data/User/settings.json");
        let Ok(mut settings) = read_settings(&file) else { return };
        for key in ["editor.fontFamily", "terminal.integrated.fontFamily"] {
            match family {
                Some(family) => {
                    let list = format!("'{}', monospace", family.replace('\'', ""));
                    settings.insert(key.into(), json!(list));
                }
                None => {
                    settings.remove(key);
                }
            }
        }
        let _ = store::save_json(&file, &settings);
    }

    pub fn sync_visibility(&mut self, ctx: &Context, active: bool) {
        let show = active
            && self.engine == IdeEngine::RsCode
            && self.viewport.is_some()
            && !ctx.memory(|m| m.top_modal_layer().is_some());
        // The IDE is a window of its own on top of this one, so menus need openings in it.
        #[cfg(windows)]
        if let Some(viewport) = self.viewport {
            let menus: Vec<Rect> = ctx.memory(|m| {
                m.areas
                    .iter()
                    .filter(|(layer, r)| {
                        layer.order != Order::Background && r.intersects(viewport)
                    })
                    .map(|(_, r)| r.translate(-viewport.min.to_vec2()))
                    .collect()
            });
            self.host.cut_out(&menus, ctx.pixels_per_point());
        }
        self.host.set_visible(show);
    }
}

fn paint_layout_icon(p: &Painter, c: Pos2, kind: u8, active: bool, col: Color32) {
    let r = Rect::from_center_size(c, vec2(14., 11.));
    p.rect_stroke(r, 2, Stroke::new(1.1, col), StrokeKind::Inside);
    match kind {
        0 => {
            let bar = Rect::from_min_max(r.min, pos2(r.left() + 4.5, r.max.y));
            if active {
                p.rect_filled(bar, 1, col);
            } else {
                p.line_segment([pos2(r.left() + 4.5, r.top()), pos2(r.left() + 4.5, r.bottom())], Stroke::new(1., col));
            }
        }
        1 => {
            let bar = Rect::from_min_max(pos2(r.left(), r.bottom() - 4.), r.max);
            if active {
                p.rect_filled(bar, 1, col);
            } else {
                p.line_segment([pos2(r.left(), r.bottom() - 4.), pos2(r.right(), r.bottom() - 4.)], Stroke::new(1., col));
            }
        }
        _ => {
            let bar = Rect::from_min_max(pos2(r.right() - 4.5, r.top()), r.max);
            if active {
                p.rect_filled(bar, 1, col);
            } else {
                p.line_segment([pos2(r.right() - 4.5, r.top()), pos2(r.right() - 4.5, r.bottom())], Stroke::new(1., col));
            }
        }
    }
}

impl App {
    pub fn poll_ide(&mut self) {
        if let Some(rx) = &self.ide.install_rx
            && let Ok(res) = rx.try_recv()
        {
            self.ide.installing = false;
            self.ide.install_rx = None;
            match res {
                Ok(bin) => {
                    self.ide.rscode_bin = Some(bin);
                    self.ide.error.clear();
                    self.notice = "Devin IDE installed and ready.".into();
                }
                Err(e) => {
                    self.ide.error = e.clone();
                    self.notice = e;
                }
            }
        }
        let events = self
            .ide
            .bridge
            .as_ref()
            .map(IdeBridge::drain_events)
            .unwrap_or_default();
        for ev in events {
            match ev {
                BridgeEvent::Context(ic) => self.ide.context = ic,
                BridgeEvent::Action(act, ic) => {
                    if !ic.file.is_empty() {
                        self.ide.context = ic.clone();
                    }
                    self.handle_ide_action(act, ic, true);
                }
            }
        }
    }

    fn attach_ide_context(&mut self, ic: &IdeContext) {
        let label = ic.label();
        if label.is_empty() {
            return;
        }
        let fence = "```";
        let body = if !ic.selection.trim().is_empty() {
            format!(
                "File: {}\nLines: {}-{}\n\n{fence}{}\n{}\n{fence}",
                ic.relative_path, ic.start_line, ic.end_line, ic.language, ic.selection
            )
        } else if let Some(file) = (!ic.file.is_empty()).then(|| project_file(&self.folder, &ic.file)).flatten() {
            fs::read_to_string(&file)
                .map(|s| {
                    let clipped: String = s.chars().take(16000).collect();
                    format!("File: {}\n\n{fence}{}\n{}\n{fence}", ic.relative_path, ic.language, clipped)
                })
                .unwrap_or_else(|_| format!("File: {}", ic.file))
        } else {
            return;
        };
        self.attachments.retain(|(n, _)| n != &label);
        self.attachments.push((label, body.into()));
    }

    /// Any local process with the bridge token can send actions, so theirs wait in the draft.
    fn send_ide_prompt(&mut self, prompt: String, ic: &IdeContext, from_bridge: bool) {
        self.ide.ai_open = true;
        if !ic.file.is_empty() {
            self.attach_ide_context(ic);
        }
        if !from_bridge
            && self.chatting
            && self.transport.is_some()
            && !self.chat.waiting
            && (self.chat.supports_images || !crate::attachments::has_image(&self.attachments))
        {
            let atts = std::mem::take(&mut self.attachments);
            let req = self.chat.prompt(prompt, &atts);
            if let Some(t) = &self.transport {
                t.send(req);
            }
        } else {
            self.draft = prompt;
            if !from_bridge && !self.chatting {
                self.submit(true);
            } else {
                self.focus_prompt = true;
            }
        }
    }

    fn handle_ide_action(&mut self, action: IdeAction, ic: IdeContext, from_bridge: bool) {
        match action {
            IdeAction::Ask => {
                self.ide.ai_open = true;
                self.attach_ide_context(&ic);
                self.focus_prompt = true;
            }
            IdeAction::Explain => {
                let target = ic.label();
                let prompt = if target.is_empty() {
                    "Explain the current file and how it fits into this workspace.".into()
                } else {
                    format!("Explain {target} clearly, including its purpose and any edge cases.")
                };
                self.send_ide_prompt(prompt, &ic, from_bridge);
            }
            IdeAction::Fix => {
                let target = ic.label();
                let prompt = if !ic.diagnostics_summary.is_empty() {
                    format!("Fix the errors in {target}:\n{}", ic.diagnostics_summary)
                } else if !target.is_empty() {
                    format!("Inspect and fix any bugs or issues in {target}.")
                } else {
                    "Check the workspace for compiler or lint errors and fix them.".into()
                };
                self.send_ide_prompt(prompt, &ic, from_bridge);
            }
            IdeAction::Review => {
                let target = ic.label();
                let prompt = if target.is_empty() {
                    "Review my uncommitted git changes and highlight any bugs or improvements.".into()
                } else {
                    format!("Review {target} for correctness, edge cases, and readability.")
                };
                self.send_ide_prompt(prompt, &ic, from_bridge);
            }
            IdeAction::Attach => {
                self.ide.ai_open = true;
                self.attach_ide_context(&ic);
                let label = ic.label();
                if !label.is_empty() {
                    self.notice = format!("Attached {label} to the prompt");
                }
            }
            IdeAction::ToggleAi => {
                self.ide.ai_open = !self.ide.ai_open;
            }
            IdeAction::SwitchAgents => {
                self.goto_view(View::Sessions);
            }
        }
    }

    /// Single-row IDE title bar matching Devin Desktop: menu bar, Go-to-File pill, layout icons, and avatar.
    pub fn ide_title_bar_extras(&mut self, ui: &mut Ui, bar: Rect, left_x: f32, right_x: f32) {
        let p = ui.painter().clone();
        let y = bar.center().y;

        // Right side: avatar pill + 3 layout toggles (laid out right-to-left).
        let mut rx = right_x;
        let (user_name, _) = self.user_identity();
        let av_r = rect(pos2(rx - 38., y - 13.), 36., 26.);
        let av_resp = hit(ui, av_r, "ide_tb_avatar").on_hover_text(&user_name);
        account::avatar(&p, pos2(av_r.left() + 13., y), 10., &user_name);
        art::chevron(&p, pos2(av_r.right() - 8., y), vec2(0., 1.), theme::sub());
        self.account_menu(&av_resp);
        rx = av_r.left() - 6.;

        for (salt, kind, tip, active, act) in [
            (
                "ide_ly_right",
                2u8,
                guest::word("Toggle Devin AI panel (Ctrl+Alt+D)", "Toggle AI panel (Ctrl+Alt+D)"),
                self.ide.ai_open,
                2u8,
            ),
            (
                "ide_ly_bottom",
                1u8,
                "Toggle Terminal / Panel",
                self.ide.engine == IdeEngine::BuiltIn && self.terminal.open,
                1u8,
            ),
            (
                "ide_ly_left",
                0u8,
                "Toggle Primary Side Bar",
                self.ide.engine != IdeEngine::BuiltIn || self.sidebar,
                0u8,
            ),
        ] {
            let r = rect(pos2(rx - 26., y - 12.), 24., 24.);
            let resp = hit(ui, r, salt).on_hover_text(tip);
            let col = if resp.hovered() || (kind == 2 && active) { theme::fg() } else { theme::sub() };
            paint_layout_icon(&p, r.center(), kind, active, col);
            if resp.clicked() {
                match act {
                    0 if self.ide.engine == IdeEngine::BuiltIn => self.sidebar = !self.sidebar,
                    1 if self.ide.engine == IdeEngine::BuiltIn => {
                        self.terminal.open = !self.terminal.open
                    }
                    0 => self
                        .ide
                        .run_command("workbench.action.toggleSidebarVisibility"),
                    1 => self.ide.run_command("workbench.action.togglePanel"),
                    _ => self.ide.ai_open = !self.ide.ai_open,
                }
            }
            rx = r.left() - 2.;
        }

        // Left side: VS Code menu bar items when space allows.
        let mut mx = left_x + 4.;
        let menus: [(&str, &[(&str, &str)]); 8] = [
            ("File", &[
                ("New Text File", "workbench.action.files.newUntitledFile"),
                ("Open Folder...", "__open_folder"),
                ("Save", "workbench.action.files.save"),
                ("Save All", "workbench.action.files.saveAll"),
                ("Settings", "workbench.action.openSettings"),
            ]),
            ("Edit", &[
                ("Undo", "undo"),
                ("Redo", "redo"),
                ("Find", "actions.find"),
                ("Replace", "editor.action.startFindReplaceAction"),
                ("Find in Files", "workbench.action.findInFiles"),
            ]),
            ("Selection", &[
                ("Select All", "editor.action.selectAll"),
                ("Expand Selection", "editor.action.smartSelect.expand"),
                ("Ask Devin about Selection", "__ask_selection"),
            ]),
            ("View", &[
                ("Command Palette...", "workbench.action.showCommands"),
                ("Explorer", "workbench.view.explorer"),
                ("Search", "workbench.view.search"),
                ("Source Control", "workbench.view.scm"),
                ("Extensions", "workbench.view.extensions"),
                ("Toggle Terminal", "workbench.action.terminal.toggleTerminal"),
                ("Toggle Devin AI Panel", "__toggle_ai"),
            ]),
            ("Go", &[
                ("Go to File...", "workbench.action.quickOpen"),
                ("Go to Symbol...", "workbench.action.gotoSymbol"),
                ("Go to Line...", "workbench.action.gotoLine"),
            ]),
            ("Run", &[
                ("Start Debugging", "workbench.action.debug.start"),
                ("Run Without Debugging", "workbench.action.debug.run"),
            ]),
            ("Terminal", &[
                ("New Terminal", "workbench.action.terminal.new"),
                ("Toggle Terminal", "workbench.action.terminal.toggleTerminal"),
            ]),
            ("Help", &[
                ("Show All Commands", "workbench.action.showCommands"),
                ("Keyboard Shortcuts", "workbench.action.openGlobalKeybindings"),
                ("Restart Devin IDE", "__restart_rscode"),
                ("Switch to Built-in Editor", "__toggle_engine"),
                ("Switch to Agents View", "__agents"),
            ]),
        ];
        let mut chosen_cmd: Option<&str> = None;
        if self.ide.engine == IdeEngine::RsCode && bar.width() >= 960. {
            for (title, items) in menus {
                let w = text_width(ui, title, FontId::proportional(12.5)) + 14.;
                if mx + w > rx - 230. {
                    break;
                }
                let mr = rect(pos2(mx, y - 12.), w, 24.);
                let resp = hit(ui, mr, title);
                p.text(
                    mr.center(),
                    Align2::CENTER_CENTER,
                    title,
                    FontId::proportional(12.5),
                    if resp.hovered() { theme::fg() } else { theme::fg2() },
                );
                motion::menu(&resp, 210., |ui| {
                    for (label, cmd) in items {
                        let (rr, rresp) = hover_row(ui, 28.);
                        ui.painter().text(
                            pos2(rr.left() + 12., rr.center().y),
                            Align2::LEFT_CENTER,
                            *label,
                            FontId::proportional(13.),
                            theme::fg(),
                        );
                        if rresp.clicked() {
                            chosen_cmd = Some(*cmd);
                            ui.close();
                        }
                    }
                });
                mx += w + 2.;
            }
        }
        if let Some(cmd) = chosen_cmd {
            match cmd {
                "__open_folder" => self.pick_folder(),
                "__ask_selection" => {
                    let ic = self.ide.context.clone();
                    self.handle_ide_action(IdeAction::Ask, ic, false);
                }
                "__toggle_ai" => self.ide.ai_open = !self.ide.ai_open,
                "__restart_rscode" => {
                    let folder = self.folder.clone();
                    self.ide.restart(&self.ctx, &folder);
                }
                "__toggle_engine" => {
                    self.ide.engine = match self.ide.engine {
                        IdeEngine::RsCode => IdeEngine::BuiltIn,
                        IdeEngine::BuiltIn => IdeEngine::RsCode,
                    };
                }
                "__agents" => self.toggle_editor(),
                other => self.ide.run_command(other),
            }
        }

        // Center command-center search pill matching Devin IDE (🔍 Project Name   Ctrl + P) + Devin mark.
        let min_l = mx + 10.;
        let max_r = rx - 34.;
        if self.ide.engine == IdeEngine::BuiltIn {
            if rx - min_l < 28. {
                return;
            }
            let compact = max_r - min_l < 140.;
            let width = if compact {
                26.
            } else {
                (max_r - min_l).min(360.)
            };
            let right = if compact { rx - 2. } else { max_r };
            let center = bar
                .center()
                .x
                .min(right - width / 2.)
                .max(min_l + width / 2.);
            let search = Rect::from_center_size(pos2(center, y), vec2(width, 26.));
            let button = hit(ui, search, "editor_file")
                .on_hover_text(format!("Go to File ({}P)", platform::SHORTCUT));
            if compact {
                art::icon_resp(
                    ui,
                    search.center(),
                    snapicon::Icon::Search,
                    14.,
                    theme::fg2(),
                    &button,
                );
            } else {
                p.rect_filled(search, 5, theme::tint(10));
                p.rect_stroke(
                    search,
                    5,
                    Stroke::new(1., theme::border()),
                    StrokeKind::Inside,
                );
                let folder = model_picker::folder_name(&self.folder);
                let label_w = text_width(ui, &folder, FontId::proportional(12.)).min(width - 36.);
                let start = center - (label_w + 18.) / 2.;
                art::icon_resp(
                    ui,
                    pos2(start + 6., y),
                    snapicon::Icon::Search,
                    12.,
                    theme::sub(),
                    &button,
                );
                centered_label(
                    ui,
                    pos2(start + 18., y),
                    &folder,
                    FontId::proportional(12.),
                    theme::fg2(),
                    label_w + 1.,
                );
            }
            if button.clicked() {
                self.editor.open_picker(&self.folder, false);
            }
            return;
        }
        if max_r - min_l >= 140. {
            let sw = (max_r - min_l).clamp(140., 380.);
            let scx = bar
                .center()
                .x
                .clamp(min_l + sw * 0.5, max_r - sw * 0.5);
            let sr = Rect::from_center_size(pos2(scx, y), vec2(sw, 24.));
            let sresp = hit(ui, sr, "ide_tb_search").on_hover_text(guest::word("Go to file in Devin (Ctrl+P)", "Go to file (Ctrl+P)"));
            p.rect_filled(sr, 6, theme::surface());
            p.rect_stroke(sr, 6, Stroke::new(1., theme::border()), StrokeKind::Inside);
            art::glyph(&p, pos2(sr.left() + 14., y), '\u{e721}', 11., theme::sub());
            let title = {
                let f = model_picker::folder_name(&self.folder);
                let active = self.ide.context.label();
                if active.is_empty() {
                    f
                } else {
                    format!("{f} - {active}")
                }
            };
            let badge = if cfg!(target_os = "macos") { "⌘ P" } else { "Ctrl + P" };
            let bw = text_width(ui, badge, FontId::proportional(10.5)) + 10.;
            let br = rect(pos2(sr.right() - bw - 5., y - 8.5), bw, 17.);
            p.rect_filled(br, 4, theme::surface_alt());
            p.rect_stroke(br, 4, Stroke::new(1., theme::border()), StrokeKind::Inside);
            p.text(br.center(), Align2::CENTER_CENTER, badge, FontId::proportional(10.5), theme::sub());
            text_fit(ui, pos2(sr.left() + 26., y - 7.5), &title, 12., theme::fg2(), (br.left() - sr.left() - 32.).max(40.));
            if sresp.clicked() {
                self.ide.run_command("workbench.action.quickOpen");
            }

            // Devin mark button right beside the search bar (toggles / focuses Devin AI).
            let dr = Rect::from_center_size(pos2(sr.right() + 16., y), vec2(24., 24.));
            let dresp = hit(ui, dr, "ide_tb_devin").on_hover_text(guest::word("Toggle Devin AI panel", "Toggle AI panel"));
            art::revin_logo_sized(&p, dr.center(), 16., if self.ide.ai_open || dresp.hovered() { theme::fg() } else { theme::sub() });
            if dresp.clicked() {
                self.ide.ai_open = !self.ide.ai_open;
                if self.ide.ai_open {
                    self.focus_prompt = true;
                }
            }
        }
    }

    pub fn ide_screen(&mut self, ui: &mut Ui, frame: &gpui_kit::Window, area: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(area, 0, theme::bg());

        // Full-bleed split right beneath the single unified title bar.
        let body = area;
        let (ide_pane, ai_pane) = if self.ide.ai_open && body.width() >= 680. {
            let min_ai = 320.0_f32;
            let min_ide = 320.0_f32;
            let split_x = (body.left() + body.width() * self.ide.split_ratio)
                .clamp(body.left() + min_ide, body.right() - min_ai);
            let splitter = rect(pos2(split_x - 3., body.top()), 6., body.height());
            let drag = ui
                .interact(splitter, ui.scope_id().with("ide_splitter"), Sense::drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if drag.dragged() {
                let next_x = (split_x + drag.drag_delta().x)
                    .clamp(body.left() + min_ide, body.right() - min_ai);
                self.ide.split_ratio = ((next_x - body.left()) / body.width()).clamp(0.35, 0.80);
            }
            let line_col = if drag.hovered() || drag.dragged() {
                theme::primary().gamma_multiply(0.7)
            } else {
                theme::tint(16)
            };
            p.line_segment(
                [pos2(split_x, body.top()), pos2(split_x, body.bottom())],
                Stroke::new(if drag.hovered() || drag.dragged() { 2. } else { 1. }, line_col),
            );
            (
                Rect::from_min_max(body.min, pos2(split_x - 1., body.max.y)),
                Some(Rect::from_min_max(pos2(split_x + 1., body.min.y), body.max)),
            )
        } else {
            (body, None)
        };

        match self.ide.engine {
            IdeEngine::BuiltIn => {
                self.ide.viewport = None;
                self.workspace(ui, ide_pane);
            }
            IdeEngine::RsCode => {
                if self.ide.rscode_bin.is_some() {
                    self.ide.viewport = Some(ide_pane);
                    let folder = self.folder.clone();
                    let ctx = self.ctx.clone();
                    self.ide.ensure_started(&ctx, &folder);
                    if self.ide.extensions_requested && self.ide.host.is_running() {
                        self.ide.run_command("workbench.view.extensions");
                        self.ide.extensions_requested = false;
                    }
                    self.ide.host.sync_bounds(frame, ui.ctx(), ide_pane);
                    self.rscode_backdrop(ui, ide_pane);
                } else {
                    self.ide.viewport = None;
                    self.rscode_setup_card(ui, ide_pane);
                }
            }
        }

        if let Some(ai_r) = ai_pane {
            self.ide_ai_sidebar(ui, ai_r);
        }
    }

    fn rscode_backdrop(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, theme::bg());
        let msg = if !self.ide.error.is_empty() {
            self.ide.error.as_str()
        } else if cfg!(windows) && self.ide.host.is_running() {
            ""
        } else if cfg!(windows) {
            "Starting Devin IDE..."
        } else {
            "Devin IDE is running in a linked window with Devin AI bridge active."
        };
        p.text(
            pos2(r.center().x, r.center().y - 14.),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(13.5),
            theme::sub(),
        );
        if !cfg!(windows) || !self.ide.error.is_empty() {
            let btn_r = Rect::from_center_size(pos2(r.center().x - 74., r.center().y + 22.), vec2(138., 30.));
            if ui.place(btn_r, Button::new("Relaunch Devin IDE")).clicked() {
                let folder = self.folder.clone();
                self.ide.restart(&self.ctx, &folder);
            }
            let fb_r = Rect::from_center_size(pos2(r.center().x + 74., r.center().y + 22.), vec2(138., 30.));
            if ui.place(fb_r, Button::new("Built-in editor")).clicked() {
                self.ide.engine = IdeEngine::BuiltIn;
            }
        }
    }

    fn rscode_setup_card(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, theme::bg());
        let card = Rect::from_center_size(r.center(), vec2(r.width().min(460.) - 40., 230.));
        p.rect_filled(card, 12, theme::surface());
        p.rect_stroke(card, 12, Stroke::new(1., theme::border()), StrokeKind::Inside);
        let mut inner = child(ui, card.shrink(22.), "rscode_setup");
        inner.vertical(|ui| {
            ui.label(RichText::new("Devin IDE").font(semi(16.)).color(theme::fg()));
            ui.add_space(6.);
            ui.label(
                RichText::new(
                    "Run Devin IDE inside this window alongside Devin AI, extensions, Git, and terminal.",
                )
                .size(13.)
                .color(theme::sub()),
            );
            if !self.ide.error.is_empty() {
                ui.add_space(8.);
                ui.label(RichText::new(&self.ide.error).size(12.).color(theme::red()));
            }
            ui.add_space(16.);
            ui.horizontal(|ui| {
                if self.ide.installing {
                    ui.spinner();
                    ui.label(RichText::new("Downloading and extracting Devin IDE...").color(theme::fg2()));
                } else {
                    if ui.button("Install Devin IDE").clicked() {
                        self.ide.start_install(self.ctx.clone());
                    }
                    if ui.button("Use Built-in Rust Editor").clicked() {
                        self.ide.engine = IdeEngine::BuiltIn;
                    }
                    if ui.button("Re-scan").clicked() {
                        self.ide.rscode_bin = find_rscode_binary();
                    }
                }
            });
        });
    }

    fn ide_ai_sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, theme::bg());

        // Top 34px session tab strip matching Devin IDE (Devin Local Session + | History, More, Close).
        let hdr = rect(r.min, r.width(), 34.);
        p.line_segment(
            [pos2(hdr.left(), hdr.bottom()), pos2(hdr.right(), hdr.bottom())],
            Stroke::new(1., theme::tint(12)),
        );
        let cy = hdr.center().y;
        let target_word = if self.aicore_mode {
            "aicore"
        } else if self.cloud_mode {
            "Cloud"
        } else {
            "Local"
        };
        let tab_title = if self.chatting && !self.chat.title.is_empty() {
            self.chat.title.clone()
        } else {
            format!("{}{target_word} Session", guest::word("Devin ", ""))
        };

        // Right-hand tab strip icons: History (clock), More (...), Close (x).
        let close_r = Rect::from_center_size(pos2(hdr.right() - 16., cy), vec2(22., 22.));
        let close_btn = hit(ui, close_r, "ide_ai_close").on_hover_text(guest::word("Close Devin panel", "Close panel"));
        art::icon_resp(ui, close_r.center(), snapicon::Icon::Close, 11.5, theme::sub(), &close_btn);
        if close_btn.clicked() {
            self.ide.ai_open = false;
        }

        let more_r = Rect::from_center_size(pos2(close_r.left() - 14., cy), vec2(22., 22.));
        let more_btn = hit(ui, more_r, "ide_ai_more").on_hover_text(guest::word("More Devin & IDE actions", "More actions"));
        art::icon_resp(ui, more_r.center(), snapicon::Icon::More, 12.5, theme::sub(), &more_btn);
        let mut more_pick: Option<u8> = None;
        motion::menu_end(&more_btn, 226., |ui| {
            for (idx, icon, label) in [
                (0u8, snapicon::Icon::Sparkles, "Explain active file"),
                (1u8, snapicon::Icon::Wrench, "Fix errors / selection"),
                (2u8, snapicon::Icon::GitPr, "Review active file"),
            ] {
                let (rr, resp) = hover_row(ui, 30.);
                snapicon::paint_resp(ui, pos2(rr.left() + 16., rr.center().y), icon, 12.5, theme::fg2(), &resp);
                ui.painter().text(pos2(rr.left() + 34., rr.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.), theme::fg());
                if resp.clicked() {
                    more_pick = Some(idx);
                    ui.close();
                }
            }
            ui.add_space(3.);
            ui.separator();
            ui.add_space(2.);
            let eng_label = if self.ide.engine == IdeEngine::RsCode {
                "Switch to Built-in editor"
            } else {
                "Switch to Devin IDE"
            };
            for (idx, icon, label) in [
                (3u8, snapicon::Icon::ExternalLink, "Open in Agents view"),
                (4u8, snapicon::Icon::Code, eng_label),
                (5u8, snapicon::Icon::Refresh, "Restart Devin IDE"),
            ] {
                if guest::on() && idx > 3 {
                    continue;
                }
                let (rr, resp) = hover_row(ui, 30.);
                snapicon::paint_resp(ui, pos2(rr.left() + 16., rr.center().y), icon, 12.5, theme::fg2(), &resp);
                ui.painter().text(pos2(rr.left() + 34., rr.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.), theme::fg2());
                if resp.clicked() {
                    more_pick = Some(idx);
                    ui.close();
                }
            }
        });
        match more_pick {
            Some(0) => {
                let ic = self.ide.context.clone();
                self.handle_ide_action(IdeAction::Explain, ic, false);
            }
            Some(1) => {
                let ic = self.ide.context.clone();
                self.handle_ide_action(IdeAction::Fix, ic, false);
            }
            Some(2) => {
                let ic = self.ide.context.clone();
                self.handle_ide_action(IdeAction::Review, ic, false);
            }
            Some(3) => self.goto_view(View::Sessions),
            Some(4) => {
                self.ide.engine = match self.ide.engine {
                    IdeEngine::RsCode => IdeEngine::BuiltIn,
                    IdeEngine::BuiltIn => IdeEngine::RsCode,
                };
            }
            Some(5) => {
                let folder = self.folder.clone();
                self.ide.restart(&self.ctx, &folder);
            }
            _ => {}
        }

        let hist_r = Rect::from_center_size(pos2(more_r.left() - 14., cy), vec2(22., 22.));
        let hist_btn = hit(ui, hist_r, "ide_ai_history").on_hover_text(guest::word("Recent Devin sessions", "Recent sessions"));
        art::icon_resp(ui, hist_r.center(), snapicon::Icon::Clock, 12., theme::sub(), &hist_btn);
        let mut open_hist: Option<Entry> = None;
        motion::menu_end(&hist_btn, 290., |ui| {
            let recent: Vec<Entry> = self
                .entries()
                .into_iter()
                .filter(|e| !e.done)
                .take(10)
                .collect();
            if recent.is_empty() {
                ui.label(RichText::new("No recent sessions yet").size(12.5).color(theme::sub()));
            } else {
                for entry in recent {
                    let (rr, resp) = hover_row(ui, 38.);
                    text_fit(ui, rr.min + vec2(10., 4.), &entry.title, 13., theme::fg(), rr.width() - 20.);
                    text_fit(ui, rr.min + vec2(10., 21.), &entry.when, 11.5, theme::sub(), rr.width() - 20.);
                    if resp.clicked() {
                        open_hist = Some(entry);
                        ui.close();
                    }
                }
            }
        });
        if let Some(entry) = open_hist {
            self.open_entry(entry);
            self.goto_view(View::Editor);
        }

        // Left active session tab + "+" new session button.
        let tab_max_w = (hist_r.left() - hdr.left() - 44.).max(60.);
        let tab_text_w = text_width(ui, &tab_title, semi(12.5)).min(tab_max_w - 30.);
        let tab_w = (tab_text_w + 36.).min(tab_max_w);
        art::revin_logo_sized(&p, pos2(hdr.left() + 16., cy), 15., theme::fg());
        text_fit(ui, pos2(hdr.left() + 30., cy - 8.), &tab_title, 12.5, theme::fg(), tab_w - 30.);
        let new_r = Rect::from_center_size(pos2(hdr.left() + tab_w + 14., cy), vec2(22., 22.));
        let new_btn = hit(ui, new_r, "ide_ai_new").on_hover_text(guest::word("New Devin session", "New session"));
        art::icon_resp(ui, new_r.center(), snapicon::Icon::Plus, 12., theme::sub(), &new_btn);
        if new_btn.clicked() {
            self.park_chat();
            self.focus_prompt = true;
        }

        let body = Rect::from_min_max(pos2(r.left(), hdr.bottom()), r.max);
        if self.chatting {
            self.conversation(ui, body);
        } else {
            let footer_h = 28.;
            let width = body.width() - 20.;
            let comp_h = model_picker::extra_height(width)
                + if theme::desktop() {
                    Composer::new(width, true).height(
                        ui,
                        width,
                        &self.draft,
                        !self.attachments.is_empty(),
                        0.,
                    )
                } else {
                    98. + if self.attachments.is_empty() { 0. } else { 28. }
                };
            let comp_r = Rect::from_min_max(
                pos2(body.left() + 10., body.bottom() - footer_h - comp_h - 4.),
                pos2(body.right() - 10., body.bottom() - footer_h - 4.),
            );

            // Centered clean empty state matching Devin IDE: [logo] Devin Local / Describe your task to Devin.
            let empty_r = Rect::from_min_max(body.min, pos2(body.right(), comp_r.top() - 8.));
            let ec = empty_r.center();
            let name = guest::word("Devin", "Revin");
            let w_devin = text_width(ui, name, semi(20.));
            let w_mode = text_width(ui, target_word, FontId::proportional(20.));
            let total_w = 26. + w_devin + 6. + w_mode;
            let start_x = ec.x - total_w * 0.5;
            art::revin_logo_sized(&p, pos2(start_x + 10., ec.y - 10.), 20., theme::fg());
            p.text(pos2(start_x + 26., ec.y - 10.), Align2::LEFT_CENTER, name, semi(20.), theme::fg());
            p.text(
                pos2(start_x + 26. + w_devin + 6., ec.y - 10.),
                Align2::LEFT_CENTER,
                target_word,
                FontId::proportional(20.),
                theme::sub(),
            );
            p.text(
                pos2(ec.x, ec.y + 15.),
                Align2::CENTER_CENTER,
                guest::word("Describe your task to Devin", "Describe your task"),
                FontId::proportional(13.),
                theme::sub(),
            );

            // Optional active RSCode file chip right above the composer card.
            let ctx_label = self.ide.context.label();
            if !ctx_label.is_empty() && empty_r.height() > 110. {
                let badge = if self.ide.context.diagnostics_count > 0 {
                    format!("{ctx_label} · {} issues", self.ide.context.diagnostics_count)
                } else {
                    ctx_label
                };
                let cw = (text_width(ui, &badge, FontId::proportional(11.5)) + 30.).min(comp_r.width());
                let cr = rect(pos2(comp_r.left(), comp_r.top() - 26.), cw, 20.);
                let cbtn = hit(ui, cr, "ide_ctx_attach")
                    .on_hover_text(guest::word("Attach active Devin IDE file/selection to prompt", "Attach the open file or selection to the prompt"));
                p.rect_filled(cr, 5, theme::tint(8));
                fileicon::paint_file(ui, pos2(cr.left() + 12., cr.center().y), 13., &self.ide.context.file);
                text_fit(ui, pos2(cr.left() + 22., cr.top() + 3.), &badge, 11.5, theme::fg2(), cw - 26.);
                if cbtn.clicked() {
                    let ic = self.ide.context.clone();
                    self.handle_ide_action(IdeAction::Attach, ic, false);
                }
            }

            // Matte dark composer card matching Devin IDE.
            self.composer_box(ui, comp_r, true);

            // Footer bar below composer matching Devin IDE: [🖥 Local v]  [📁 Folder]  [logo] Devin Local
            let foot = Rect::from_min_max(
                pos2(body.left() + 10., comp_r.bottom() + 2.),
                pos2(body.right() - 10., body.bottom() - 2.),
            );
            let fy = foot.center().y;
            let mut fx = foot.left() + 2.;

            let (t_icon, t_label) = if self.aicore_mode {
                (snapicon::Icon::Bot, "aicore")
            } else if self.cloud_mode {
                (snapicon::Icon::Cloud, "Cloud")
            } else {
                (snapicon::Icon::Monitor, "Local")
            };
            let tw = text_width(ui, t_label, FontId::proportional(12.)) + 38.;
            let tr = rect(pos2(fx, fy - 11.), tw, 22.);
            let tbtn = hit(ui, tr, "ide_foot_target").on_hover_text("Where to run");
            snapicon::paint_resp(ui, pos2(tr.left() + 10., fy), t_icon, 12., theme::sub(), &tbtn);
            p.text(pos2(tr.left() + 22., fy), Align2::LEFT_CENTER, t_label, FontId::proportional(12.), theme::fg2());
            art::chevron(&p, pos2(tr.right() - 7., fy), vec2(0., 1.), theme::sub());
            let mut target_pick = None;
            motion::menu(&tbtn, 196., |ui| {
                for (t, icon, label) in [
                    ((false, false), snapicon::Icon::Monitor, "Local"),
                    ((true, false), snapicon::Icon::Cloud, "Devin Cloud"),
                    ((false, true), snapicon::Icon::Bot, "aicore (your model)"),
                ] {
                    // Without an account "Local" is an installed agent.
                    if self.guest() && (t.0 || !t.1 && self.desktop.acp_agents.iter().all(|agent| !agent.available)) {
                        continue;
                    }
                    let active = (self.cloud_mode, self.aicore_mode) == t;
                    let (rr, resp) = hover_row(ui, 30.);
                    if active {
                        ui.painter().rect_filled(rr, 7, theme::tint(14));
                    }
                    snapicon::paint_resp(ui, pos2(rr.left() + 16., rr.center().y), icon, 12.5, theme::fg2(), &resp);
                    ui.painter().text(pos2(rr.left() + 34., rr.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.), theme::fg());
                    if active {
                        art::glyph(ui.painter(), pos2(rr.right() - 14., rr.center().y), '\u{e73e}', 12., theme::fg());
                    }
                    if resp.clicked() {
                        target_pick = Some(t);
                        ui.close();
                    }
                }
            });
            if let Some((cloud, aicore)) = target_pick {
                self.cloud_mode = cloud;
                self.aicore_mode = aicore;
                self.prefs.run_in_cloud = cloud;
                self.prefs.run_with_aicore = aicore;
                self.save_prefs();
            }
            fx = tr.right() + 6.;

            let fname = folders::label(&self.folder, self.more_folders().len());
            let fw = (text_width(ui, &fname, FontId::proportional(12.)) + 24.).min((foot.right() - fx - 96.).max(44.));
            let fr = rect(pos2(fx, fy - 11.), fw, 22.);
            let fbtn = hit(ui, fr, "ide_foot_folder").on_hover_text(self.folder.display().to_string());
            snapicon::paint_resp(ui, pos2(fr.left() + 9., fy), snapicon::Icon::Folder, 12., theme::sub(), &fbtn);
            text_fit(ui, pos2(fr.left() + 20., fy - 7.5), &fname, 12., theme::fg2(), (fw - 22.).max(20.));
            let more = self.more_folders();
            let action = model_picker::show_folder_menu(&fbtn, &self.folder, &more, &self.prefs.recent_folders);
            self.apply_folder_action(action);
            fx = fr.right() + 8.;

            if foot.right() - fx >= 82. {
                let badge = format!("{}{target_word}", guest::word("Devin ", ""));
                art::revin_logo_sized(&p, pos2(fx + 7., fy), 13., theme::sub());
                text_fit(
                    ui,
                    pos2(fx + 18., fy - 7.5),
                    &badge,
                    12.,
                    theme::sub(),
                    (foot.right() - fx - 20.).max(30.),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_files_stay_in_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("a.rs");
        fs::write(&inside, "x").unwrap();
        assert!(project_file(dir.path(), &inside.to_string_lossy()).is_some());
        let outside = tempfile::NamedTempFile::new().unwrap();
        assert_eq!(project_file(dir.path(), &outside.path().to_string_lossy()), None);
        assert_eq!(project_file(dir.path(), "../secret"), None);
    }

    #[test]
    fn bridge_tokens_are_random() {
        let (a, b) = (make_token(), make_token());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }

    fn http_roundtrip(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn bridge_authenticates_tracks_context_actions_and_poll_commands() {
        let bridge = IdeBridge::start(None).unwrap();
        let port = bridge.port();
        let tok = bridge.token();

        let denied = http_roundtrip(port, "GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(denied.starts_with("HTTP/1.1 401"));

        let ok = http_roundtrip(
            port,
            &format!("GET /health HTTP/1.1\r\nHost: localhost\r\nX-Devin-Token: {tok}\r\n\r\n"),
        );
        assert!(ok.starts_with("HTTP/1.1 200") && ok.contains("\"ok\":true"));

        let ctx_body = r#"{"file":"/repo/src/main.rs","relativePath":"src/main.rs","language":"rust","startLine":10,"endLine":22,"selection":"fn main() {}","diagnosticsCount":1,"diagnosticsSummary":"Line 10: unused"}"#;
        let post = http_roundtrip(
            port,
            &format!(
                "POST /context HTTP/1.1\r\nHost: localhost\r\nX-Devin-Token: {tok}\r\nContent-Length: {}\r\n\r\n{ctx_body}",
                ctx_body.len()
            ),
        );
        assert!(post.starts_with("HTTP/1.1 200"));

        let act_body = r#"{"action":"fix","context":{"file":"/repo/src/main.rs","relativePath":"src/main.rs","startLine":10,"endLine":10}}"#;
        let post_act = http_roundtrip(
            port,
            &format!(
                "POST /action HTTP/1.1\r\nHost: localhost\r\nX-Devin-Token: {tok}\r\nContent-Length: {}\r\n\r\n{act_body}",
                act_body.len()
            ),
        );
        assert!(post_act.starts_with("HTTP/1.1 200"));

        bridge.queue_open_file(Path::new("/repo/src/lib.rs"), Some(42));
        let polled = http_roundtrip(
            port,
            &format!("GET /poll HTTP/1.1\r\nHost: localhost\r\nX-Devin-Token: {tok}\r\n\r\n"),
        );
        assert!(polled.contains("openFile") && polled.contains("lib.rs") && polled.contains("42"));

        let evs = bridge.drain_events();
        assert_eq!(evs.len(), 2);
        match &evs[0] {
            BridgeEvent::Context(ic) => assert_eq!(ic.label(), "src/main.rs:10-22"),
            _ => panic!("expected context event"),
        }
        match &evs[1] {
            BridgeEvent::Action(act, _) => assert_eq!(*act, IdeAction::Fix),
            _ => panic!("expected action event"),
        }
    }

    #[test]
    fn seed_rscode_settings_preserves_existing_user_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let user_dir = tmp.path().join("User");
        fs::create_dir_all(&user_dir).unwrap();
        fs::write(
            user_dir.join("settings.json"),
            r#"{"editor.fontSize": 15, "workbench.colorTheme": "Custom"}"#,
        )
        .unwrap();
        seed_rscode_settings(tmp.path()).unwrap();
        let saved: Value =
            serde_json::from_str(&fs::read_to_string(user_dir.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(saved["editor.fontSize"], json!(15));
        assert_eq!(saved["workbench.colorTheme"], json!("Custom"));
        assert_eq!(saved["workbench.iconTheme"], json!(fileicon::THEME));
        assert_eq!(saved["window.titleBarStyle"], json!("native"));
        assert_eq!(saved["window.menuBarVisibility"], json!("hidden"));
    }

    #[test]
    fn materialize_extension_registers_into_existing_profile() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("extensions.json"), "[]").unwrap();
        materialize_devin_extension(tmp.path()).unwrap();
        let saved: Vec<Value> =
            serde_json::from_str(&fs::read_to_string(tmp.path().join("extensions.json")).unwrap())
                .unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0]["identifier"]["id"], json!("devin.devin-ai-bridge"));
        assert!(
            tmp.path()
                .join("devin.devin-ai-bridge-0.1.0/extension.js")
                .is_file()
        );
        materialize_icons(tmp.path()).unwrap();
        materialize_icons(tmp.path()).unwrap();
        let saved: Vec<Value> =
            serde_json::from_str(&fs::read_to_string(tmp.path().join("extensions.json")).unwrap())
                .unwrap();
        assert_eq!(saved.len(), 2);
        let folder = saved[1]["relativeLocation"].as_str().unwrap();
        assert!(tmp.path().join(folder).join("package.json").is_file());
    }

    #[test]
    fn patch_rscode_watermark_swaps_exact_byte_length_and_is_idempotent() {
        let mut fake_bin = Vec::new();
        fake_bin.extend_from_slice(b"HEADER");
        let orig_svg = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="172 172 680 680" width="680" height="680">"#,
            r##"<path fill="#000" fill-rule="evenodd" transform="skewX(-10) translate(90 0)" "##,
            r#"d="M442 172H582A120 120 0 0 1 702 292V732A120 120 0 0 1 582 852H442A120 120 0 0 1 322 732V292A120 120 0 0 1 442 172ZM450 350H490A14 14 0 0 1 504 364V424A14 14 0 0 1 490 438H450A14 14 0 0 1 436 424V364A14 14 0 0 1 450 350ZM574 350H614A14 14 0 0 1 628 364V424A14 14 0 0 1 614 438H574A14 14 0 0 1 560 424V364A14 14 0 0 1 574 350Z"/></svg>"#
        );
        fake_bin.extend_from_slice(orig_svg.as_bytes());
        fake_bin.extend_from_slice(b"\nTRAILER");
        let orig_len = fake_bin.len();

        assert!(patch_rscode_watermark_bytes(&mut fake_bin));
        assert_eq!(fake_bin.len(), orig_len);
        assert!(fake_bin.starts_with(b"HEADER"));
        assert!(fake_bin.ends_with(b"\nTRAILER"));
        let text = std::str::from_utf8(&fake_bin).unwrap();
        assert!(text.contains(WATERMARK_SVG.trim().trim_end_matches("</svg>")));
        assert!(!text.contains("M442 172H582A120"));
        assert!(!patch_rscode_watermark_bytes(&mut fake_bin));

        // The marks of earlier versions are replaced too.
        let former = WATERMARK_SVG.trim().replace("-4 -4 72 72", "2 2 44 44");
        let old = former.replace("</svg>", "   </svg>");
        let mut old = format!("HEADER{old}TRAILER").into_bytes();
        assert!(patch_rscode_watermark_bytes(&mut old));
        assert!(!patch_rscode_watermark_bytes(&mut old));
        assert!(old.starts_with(b"HEADER<svg") && old.ends_with(b"</svg>TRAILER"));
    }

    #[test]
    fn patch_ide_branding_rebrands_product_names_at_exact_length() {
        let mut fake = b"{\"nameShort\": \"RSCode\",\"nameLong\": \"RSCode\",\"cert\":\"0\\x06RSCode0\"}".to_vec();
        let orig_len = fake.len();
        assert!(patch_ide_branding_bytes(&mut fake));
        assert_eq!(fake.len(), orig_len);
        let text = std::str::from_utf8(&fake).unwrap();
        assert!(text.contains("\"nameShort\": \"Devin\" "));
        assert!(text.contains("\"nameLong\": \"Devin\" "));
        assert!(text.contains("0\\x06RSCode0"));
        assert!(!patch_ide_branding_bytes(&mut fake));
    }

    #[test]
    fn downloads_must_match_their_pinned_hash() {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), "abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(file.path(), abc).is_ok());
        assert!(verify_sha256(file.path(), RSCODE_ASSETS[0].1).is_err());
    }

    #[test]
    fn pauses_auto_restart_after_quick_crash() {
        let mut state = IdeState::default();
        let t0 = Instant::now();
        assert!(!state.should_pause_restart(t0));
        state.last_launch = Some(t0);
        assert!(state.should_pause_restart(t0 + Duration::from_secs(5)));
        assert!(!state.should_pause_restart(t0 + Duration::from_secs(20)));
    }
}
