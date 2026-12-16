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
    pub desktop: crate::desktop::Preferences,
    #[serde(default)]
    pub bots: Vec<crate::bots::LocalBot>,
    #[serde(default)]
    pub done_ids: HashSet<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub recent_folders: Vec<PathBuf>,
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
    pub aicore: crate::byom::AicorePrefs,
}

pub fn load(path: &Path) -> io::Result<Vec<Session>> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}

pub fn load_prefs(path: &Path) -> Prefs {
    fs::read(path)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

pub fn save_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec_pretty(value)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

pub fn save(path: &Path, items: &[Session]) -> io::Result<()> {
    save_json(path, items)
}

pub fn save_prefs(path: &Path, prefs: &Prefs) -> io::Result<()> {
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
    save(&path, &items)?;
    items[0].done = true;
    save(&path, &items)?;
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
    save_prefs(&path, &p)?;
    let saved = load_prefs(&path);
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
fn prefs_round_trip() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("prefs.json");
    let mut p = load_prefs(&path);
    p.done_ids.insert("slimy-slipper".into());
    p.mode = "smart".into();
    p.model = "swe-2-flash-medium".into();
    save_prefs(&path, &p)?;
    let loaded = load_prefs(&path);
    assert!(loaded.done_ids.contains("slimy-slipper"));
    assert_eq!(loaded.mode, "smart");
    Ok(())
}
