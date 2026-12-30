use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone)]
pub struct Session {
    #[serde(default)]
    pub agent_id: Option<String>,
    pub prompt: String,
    pub folder: PathBuf,
    pub done: bool,
    pub day: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Prefs {
    #[serde(default)]
    pub local_usage: crate::dashboard::LocalUsage,
    #[serde(default)]
    pub theme: crate::theme::ThemeId,
    #[serde(default)]
    pub desktop: crate::desktop::Preferences,
    #[serde(default)]
    pub bots: Vec<crate::bots::LocalBot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provider_bots: Vec<crate::provider_bots::Profile>,
    #[serde(default)]
    pub done_ids: HashSet<String>,
    #[serde(default)]
    pub pinned_ids: HashSet<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub thought_level: String,
    #[serde(default)]
    pub speed: String,
    #[serde(default)]
    pub pinned_models: Vec<String>,
    #[serde(default)]
    pub recent_models: Vec<String>,
    #[serde(default)]
    pub recent_folders: Vec<PathBuf>,
    /// The last choice was to work without a project.
    #[serde(default)]
    pub no_project: bool,
    /// Devin organization picked in Settings; empty means the primary one.
    #[serde(default)]
    pub org_id: String,
    #[serde(default)]
    pub run_in_cloud: bool,
    /// Run new sessions with the built-in aicore agent and your own model.
    #[serde(default)]
    pub run_with_aicore: bool,
    /// Use the app without a Devin account (aicore only).
    #[serde(default)]
    pub aicore_only: bool,
    #[serde(default)]
    pub choose_workspace: bool,
    /// Selected third-party ACP registry agent ID; empty uses Local / Cloud / aicore.
    #[serde(default)]
    pub selected_acp_agent: String,
    #[serde(default)]
    pub aicore: crate::byom::AicorePrefs,
    #[serde(default)]
    pub cloud: CloudPrefs,
    /// Third-party agents enabled in Settings, by registry id.
    #[serde(default)]
    pub agents: std::collections::BTreeMap<String, crate::agent::market::Installed>,
    #[serde(default)]
    pub starred_agents: Vec<String>,
    #[serde(default)]
    pub leaders: Vec<crate::sessions::leaders::Leader>,
    #[serde(default)]
    pub groups: Vec<crate::sessions::groups::Group>,
    /// Folders that sessions in a working directory get besides it.
    #[serde(default)]
    pub linked_folders: std::collections::BTreeMap<PathBuf, Vec<PathBuf>>,
    /// The same for sessions that exist, by session ID.
    #[serde(default)]
    pub session_folders: std::collections::BTreeMap<String, Vec<PathBuf>>,
    /// Pictures picked here, by local bot id or cloud avatar URL: kind (0 cog, 1 icon, 2 image),
    /// shape and color.
    #[serde(default)]
    pub bot_avatars: std::collections::HashMap<String, (u8, usize, usize)>,
}

/// Devin Cloud has its own modes and models. The choices come from the last cloud session.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct CloudPrefs {
    pub remember_login: bool,
    pub mode: String,
    pub model: String,
    pub modes: Vec<crate::agent::ConfigChoice>,
    pub models: Vec<crate::agent::ConfigChoice>,
    pub groups: std::collections::HashMap<String, String>,
}

/// Saves preferences in order on one thread. Only the newest of several waiting copies is written.
pub struct PrefsWriter {
    tx: Option<std::sync::mpsc::Sender<Prefs>>,
    thread: Option<std::thread::JoinHandle<()>>,
    errors: std::sync::mpsc::Receiver<io::Error>,
    path: PathBuf,
}

impl PrefsWriter {
    pub fn new(path: PathBuf) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Prefs>();
        let (failed, errors) = std::sync::mpsc::channel();
        let file = path.clone();
        let thread = std::thread::spawn(move || {
            while let Ok(mut prefs) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    prefs = newer;
                }
                if let Err(e) = save_json(&file, &prefs) {
                    let _ = failed.send(e);
                }
            }
        });
        Self {
            tx: Some(tx),
            thread: Some(thread),
            errors,
            path,
        }
    }

    pub fn save(&self, prefs: Prefs) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(prefs);
        }
    }

    pub fn error(&self) -> Option<io::Error> {
        self.errors.try_recv().ok()
    }

    /// Wait until everything queued is on disk, then keep accepting saves.
    pub fn flush(&mut self) {
        let path = self.path.clone();
        *self = Self::new(path);
    }
}

impl Drop for PrefsWriter {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn load(path: &Path) -> io::Result<Vec<Session>> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}

/// An unreadable history must not prevent startup or be replaced by an empty list.
pub struct StartupHistory {
    pub sessions: Vec<Session>,
    pub read_only: bool,
}

pub fn load_for_startup(path: &Path) -> StartupHistory {
    match load(path) {
        Ok(sessions) => StartupHistory {
            sessions,
            read_only: false,
        },
        Err(_) => StartupHistory {
            sessions: Vec::new(),
            read_only: true,
        },
    }
}

pub const HISTORY_READ_ONLY_NOTICE: &str =
    "Local history is read-only. Back up and repair sessions.json, then restart.";

/// Unreadable preferences fall back to defaults. They hold bots and MCP servers, so the original
/// file is copied aside first; if that fails, nothing may be saved over it.
#[derive(Default)]
pub struct StartupPrefs {
    pub prefs: Prefs,
    pub read_only: bool,
    pub notice: Option<String>,
}

pub fn load_prefs(path: &Path) -> StartupPrefs {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return StartupPrefs::default(),
        Err(_) => return prefs_read_only(),
    };
    if let Ok(prefs) = serde_json::from_slice(&data) {
        return StartupPrefs {
            prefs,
            ..Default::default()
        };
    }
    let backup = path.with_extension(format!(
        "corrupt-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    match fs::write(&backup, &data) {
        Ok(()) => StartupPrefs {
            notice: Some(format!(
                "Settings could not be read and were reset. The old file was kept as {}.",
                backup.display()
            )),
            ..Default::default()
        },
        Err(_) => prefs_read_only(),
    }
}

fn prefs_read_only() -> StartupPrefs {
    StartupPrefs {
        read_only: true,
        notice: Some(PREFS_READ_ONLY_NOTICE.into()),
        ..Default::default()
    }
}

pub const PREFS_READ_ONLY_NOTICE: &str =
    "Settings are read-only. Back up and repair prefs.json, then restart.";

pub fn save_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut writer = io::BufWriter::new(&mut tmp);
        serde_json::to_writer_pretty(&mut writer, value)?;
        writer.flush()?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

pub fn save_history(path: &Path, items: &[Session], read_only: bool) -> io::Result<()> {
    if read_only {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            HISTORY_READ_ONLY_NOTICE,
        ));
    }
    save_json(path, items)
}

pub fn save_prefs(path: &Path, prefs: &Prefs, read_only: bool) -> io::Result<()> {
    if read_only {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            PREFS_READ_ONLY_NOTICE,
        ));
    }
    save_json(path, prefs)
}

#[test]
fn persists_completion_and_rejects_corrupt_history() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sessions.json");
    let mut items = load(&path)?;
    items.push(Session {
        agent_id: None,
        prompt: "one\n'quoted'".into(),
        folder: "D:/a b".into(),
        done: false,
        day: "2026-12-16".into(),
    });
    save_history(&path, &items, false)?;
    items[0].done = true;
    save_history(&path, &items, false)?;
    let saved = load(&path)?;
    assert!(saved[0].done);
    assert_eq!(saved[0].prompt, "one\n'quoted'");
    fs::write(&path, "[")?;
    assert!(load(&path).is_err());
    Ok(())
}

#[test]
fn upgrades_preferences_and_persists_bot_and_mcp_choices() -> io::Result<()> {
    let mut p: Prefs = serde_json::from_str(r#"{"model":"old"}"#)?;
    assert_eq!(p.desktop.zoom, 1.);
    assert!(p.bots.is_empty());
    p.bots = serde_json::from_str(
        r#"[{"name":"Scout","memory":"remember","goals":[{"done":true,"description":"finished"},{"done":false,"description":"active"}]}]"#,
    )?;
    p.desktop.servers = serde_json::from_str(
        r#"[
        {"name":"docs","command":"example","args":"one\r\ntwo","disabled":false},
        {"name":"off","command":"other","args":"","disabled":true}
    ]"#,
    )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("settings.json");
    save_prefs(&path, &p, false)?;
    let saved = load_prefs(&path).prefs;
    assert_eq!(saved.model, "old");
    let servers = saved.desktop.mcp_servers();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0]["args"], serde_json::json!(["one", "two"]));
    let system = saved.bots[0].system();
    assert!(system.contains("remember") && system.contains("active"));
    assert!(!system.contains("finished"));
    Ok(())
}

#[test]
fn startup_protects_unreadable_history_until_restart() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sessions.json");
    let original = b"[incomplete";
    fs::write(&path, original)?;

    let startup = load_for_startup(&path);
    assert!(startup.sessions.is_empty());
    assert!(startup.read_only);
    let err = save_history(&path, &[], startup.read_only).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read(&path)?.as_slice(), original);

    // After the file has been restored, a fresh launch can save again.
    fs::write(&path, "[]")?;
    let restarted = load_for_startup(&path);
    assert!(!restarted.read_only);
    save_history(&path, &restarted.sessions, restarted.read_only)?;
    Ok(())
}

#[test]
fn first_launch_can_create_history() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sessions.json");
    let startup = load_for_startup(&path);
    assert!(!startup.read_only);
    assert!(startup.sessions.is_empty());
    save_history(&path, &startup.sessions, startup.read_only)?;
    assert!(path.is_file());
    Ok(())
}

#[test]
fn corrupt_prefs_are_kept_before_defaults_can_replace_them() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("prefs.json");
    let original = br#"{"bots":[{"name":"Scout""#;
    fs::write(&path, original)?;

    let startup = load_prefs(&path);
    assert!(startup.notice.is_some() && !startup.read_only);
    save_prefs(&path, &startup.prefs, startup.read_only)?;
    let kept = fs::read_dir(dir.path())?
        .filter_map(|e| Some(e.ok()?.path()))
        .find(|p| *p != path)
        .expect("backup");
    assert_eq!(fs::read(kept)?, original);
    assert!(load_prefs(&path).notice.is_none());

    assert!(save_prefs(&path, &startup.prefs, true).is_err());
    Ok(())
}

#[test]
fn queued_prefs_reach_the_disk_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    let mut writer = PrefsWriter::new(path.clone());
    for i in 0..50 {
        writer.save(Prefs {
            model: format!("m{i}"),
            ..Default::default()
        });
    }
    writer.flush();
    assert_eq!(load_prefs(&path).prefs.model, "m49");
    assert!(writer.error().is_none());
}

#[test]
fn prefs_round_trip() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("prefs.json");
    let mut p = load_prefs(&path).prefs;
    p.done_ids.insert("slimy-slipper".into());
    p.mode = "smart".into();
    p.model = "swe-2-flash-medium".into();
    let board = serde_json::json!({
        "list": true, "oldest_first": true, "hide_space": true,
        "filters": ["Running", "workspace", null, null]
    });
    p.desktop.board = serde_json::from_value(board.clone())?;
    p.desktop.split_fraction = Some(0.375);
    p.desktop.flash_window = true;
    assert_eq!(p.desktop.high_contrast, None);
    assert!(p.desktop.celebration_effects);
    p.desktop.high_contrast = Some(false);
    p.desktop.keep_errors = true;
    p.desktop.celebration_effects = false;
    save_prefs(&path, &p, false)?;
    let loaded = load_prefs(&path).prefs;
    assert!(loaded.done_ids.contains("slimy-slipper"));
    assert_eq!(loaded.mode, "smart");
    assert_eq!(serde_json::to_value(loaded.desktop.board)?, board);
    assert_eq!(loaded.desktop.split_fraction, Some(0.375));
    assert!(loaded.desktop.flash_window);
    assert_eq!(loaded.desktop.high_contrast, Some(false));
    assert!(loaded.desktop.keep_errors);
    assert!(!loaded.desktop.celebration_effects);
    Ok(())
}
