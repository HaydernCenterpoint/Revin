//! The public Agent Client Protocol registry: which agents exist, and installing them on request.
use crate::platform;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const REGISTRY: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
const FRESH: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Archive {
        url: String,
        cmd: String,
        sha256: Option<String>,
    },
    Npx(String),
    Uvx(String),
    /// Nothing is published for this system.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub repository: String,
    pub license: String,
    pub icon: String,
    pub source: Source,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// How to start an agent that was enabled in Settings.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    pub name: String,
    pub version: String,
    pub cmd: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

impl Listing {
    /// What enabling this agent does, in words.
    pub fn origin(&self) -> String {
        match &self.source {
            Source::Archive { url, .. } => {
                let host = url.trim_start_matches("https://").split('/').next();
                format!("Downloads from {}", host.unwrap_or_default())
            }
            Source::Npx(package) => format!("Runs {package} with npx"),
            Source::Uvx(package) => format!("Runs {package} with uvx"),
            Source::Unavailable => "Not published for this system".into(),
        }
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

pub fn parse(json: &str, platform: &str) -> Vec<Listing> {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().trim().to_owned();
    let mut agents: Vec<Listing> = root["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = text(&item["id"]);
            let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            // The app already has Devin itself, and the id becomes a folder name.
            if id.is_empty() || id == "devin" || !id.chars().all(safe) {
                return None;
            }
            let dist = &item["distribution"];
            let binary = &dist["binary"][platform];
            let (source, spec) = if binary["archive"]
                .as_str()
                .is_some_and(|url| url.starts_with("https://"))
            {
                let source = Source::Archive {
                    url: text(&binary["archive"]),
                    cmd: text(&binary["cmd"]),
                    sha256: binary["sha256"].as_str().map(str::to_ascii_lowercase),
                };
                (source, binary)
            } else if let Some(package) = dist["npx"]["package"].as_str() {
                (Source::Npx(package.into()), &dist["npx"])
            } else if let Some(package) = dist["uvx"]["package"].as_str() {
                (Source::Uvx(package.into()), &dist["uvx"])
            } else {
                (Source::Unavailable, binary)
            };
            let env = spec["env"].as_object().into_iter().flatten();
            Some(Listing {
                name: item["name"].as_str().unwrap_or(&id).to_owned(),
                version: text(&item["version"]),
                description: text(&item["description"]),
                repository: text(&item["repository"]),
                license: text(&item["license"]),
                icon: text(&item["icon"]),
                args: strings(&spec["args"]),
                env: env
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect(),
                source,
                id,
            })
        })
        .collect();
    agents.sort_by_key(|a| a.name.to_lowercase());
    agents
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = platform::curl()
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not start curl: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// The registry, from the copy on disk while it is fresh. An old copy is used when offline.
pub fn load(dir: &Path, force: bool) -> Result<Vec<Listing>, String> {
    let file = dir.join("registry.json");
    let platform = super::registry::platform_key();
    let read = || {
        let agents = parse(&fs::read_to_string(&file).ok()?, platform);
        (!agents.is_empty()).then_some(agents)
    };
    let fresh = fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < FRESH));
    if !force
        && fresh
        && let Some(agents) = read()
    {
        return Ok(agents);
    }
    let result = curl(&["--max-time", "20", REGISTRY]).and_then(|body| {
        let body = String::from_utf8(body).map_err(|e| e.to_string())?;
        let agents = parse(&body, platform);
        if agents.is_empty() {
            return Err("The agent registry returned no agents.".into());
        }
        let _ = fs::create_dir_all(dir).and_then(|_| fs::write(&file, &body));
        Ok(agents)
    });
    result.or_else(|error| read().ok_or(error))
}

/// Icons are single-color SVGs. Each becomes a white 64 pixel mask to tint later.
pub fn icons(dir: &Path, agents: &[Listing]) -> Vec<(String, Vec<u8>)> {
    let dir = dir.join("icons");
    let _ = fs::create_dir_all(&dir);
    let file = |a: &Listing| dir.join(format!("{}.svg", a.id));
    let missing: Vec<&Listing> = agents
        .iter()
        .filter(|a| a.icon.starts_with("https://") && !file(a).exists())
        .collect();
    for batch in missing.chunks(16) {
        let mut cmd = platform::curl();
        cmd.args(["-fsSL", "-Z", "--max-time", "20", "--proto", "=https"]);
        for agent in batch {
            cmd.arg("-o").arg(file(agent)).arg(&agent.icon);
        }
        let _ = cmd.stdin(Stdio::null()).output();
    }
    agents
        .iter()
        .filter_map(|a| Some((a.id.clone(), mask(&fs::read_to_string(file(a)).ok()?)?)))
        .collect()
}

pub const ICON: u32 = 64;

fn mask(svg: &str) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let svg = svg.replace("currentColor", "#fff");
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(ICON, ICON)?;
    let size = tree.size();
    let scale = ICON as f32 / size.width().max(size.height());
    let shift = |side: f32| (ICON as f32 - side * scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate(shift(size.width()), shift(size.height()));
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(pixmap.pixels().iter().map(|p| p.alpha()).collect())
}

pub fn sha256(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        match file.read(&mut buf).map_err(|e| e.to_string())? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The program inside an unpacked archive. It must not point outside of it.
fn program(root: &Path, cmd: &str) -> Option<PathBuf> {
    let relative = Path::new(cmd);
    let inside = relative
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    let mut path = root.to_owned();
    path.extend(
        relative
            .components()
            .filter(|c| matches!(c, Component::Normal(_))),
    );
    (inside && path != root).then_some(path)
}

pub fn unpack(archive: &Path, name: &str, target: &Path, cmd: &str) -> Result<(), String> {
    let lower = name.to_ascii_lowercase();
    let packed = [".zip", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar"];
    if !packed.iter().any(|end| lower.ends_with(end)) {
        let to = program(target, cmd).ok_or("The registry entry has an unsafe path.")?;
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        return fs::copy(archive, to).map(|_| ()).map_err(|e| e.to_string());
    }
    let mut tool = if cfg!(windows) {
        // Git's tar comes first on some PATHs and cannot open zip files.
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        Command::new(PathBuf::from(system).join("System32").join("tar.exe"))
    } else if cfg!(target_os = "linux") && lower.ends_with(".zip") {
        let mut unzip = Command::new("unzip");
        unzip.arg("-q").arg(archive).arg("-d").arg(target);
        unzip
    } else {
        Command::new("tar")
    };
    if !tool.get_program().to_string_lossy().ends_with("unzip") {
        tool.arg("-xf").arg(archive).arg("-C").arg(target);
    }
    let out = platform::background(&mut tool)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not unpack the download: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &[".cmd", ".exe"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |end| dir.join(format!("{name}{end}"))))
        .find(|path| path.is_file())
}

/// Run a package manager once, so problems show up now and the first session starts quickly.
fn prepare(tool: &Path, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new(tool);
    let out = platform::background(&mut cmd)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&out.stderr);
    let line = error.lines().rfind(|l| !l.trim().is_empty());
    Err(line.unwrap_or("The package could not be installed.").trim().to_owned())
}

/// Download or prepare an agent. Nothing is replaced until the new version is complete.
pub fn install(dir: &Path, agent: &Listing) -> Result<Installed, String> {
    let mut args = agent.args.clone();
    let cmd = match &agent.source {
        Source::Unavailable => return Err(agent.origin()),
        Source::Npx(package) => {
            let npx = find_tool("npx").ok_or("This agent needs Node.js. Install it, then try again.")?;
            prepare(&npx, &["-y", &format!("--package={package}"), "--", "node", "-e", "0"])?;
            args.splice(0..0, ["-y".to_owned(), package.clone()]);
            npx
        }
        Source::Uvx(package) => {
            let uvx = find_tool("uvx").ok_or("This agent needs uv. Install it, then try again.")?;
            prepare(&uvx, &["--from", package, "python", "-c", "pass"])?;
            args.insert(0, package.clone());
            uvx
        }
        Source::Archive { url, cmd, sha256: expected } => {
            let expected = expected.as_ref().ok_or(
                "The publisher gives no checksum for this download, so it was not installed.",
            )?;
            let home = dir.join("agents").join(&agent.id);
            fs::create_dir_all(&home).map_err(|e| e.to_string())?;
            let work = tempfile::tempdir_in(&home).map_err(|e| e.to_string())?;
            let archive = work.path().join("download");
            let to = archive.to_string_lossy().into_owned();
            curl(&["--max-time", "900", "-o", &to, url])?;
            if sha256(&archive)? != *expected {
                return Err("The download does not match its published checksum, so it was not installed.".into());
            }
            let files = work.path().join("files");
            fs::create_dir(&files).map_err(|e| e.to_string())?;
            let name = url.split(['?', '#']).next().unwrap_or(url);
            unpack(&archive, name, &files, cmd)?;
            let built = program(&files, cmd)
                .filter(|path| path.is_file())
                .ok_or("The download does not contain the expected program.")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&built, fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            #[cfg(not(unix))]
            let _ = built;
            let version: String = agent
                .version
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' })
                .collect();
            let version = version.trim_matches('.');
            let target = home.join(if version.is_empty() { "current" } else { version });
            if target.exists() {
                fs::remove_dir_all(&target)
                    .map_err(|e| format!("Close sessions that use {} first. {e}", agent.name))?;
            }
            fs::rename(&files, &target).map_err(|e| e.to_string())?;
            program(&target, cmd).ok_or("The registry entry has an unsafe path.")?
        }
    };
    Ok(Installed {
        name: agent.name.clone(),
        version: agent.version.clone(),
        cmd: cmd.to_string_lossy().into_owned(),
        args,
        env: agent.env.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"version":"1.0.0","agents":[
        {"id":"zed-bin","name":"Zed bin","version":"1.2.0","distribution":{
            "binary":{"windows-x86_64":{"archive":"https://x.dev/a.zip","cmd":"./bin/a.exe","sha256":"AB","args":["acp"]}},
            "npx":{"package":"zed@1"}}},
        {"id":"mid","name":"mid","version":"1","distribution":{"uvx":{"package":"mid==1","env":{"A":"b"}}}},
        {"id":"alpha","name":"Alpha","version":"2","distribution":{"npx":{"package":"alpha@2","args":["--acp"]}}},
        {"id":"mac","name":"Only Mac","version":"1","distribution":{"binary":{"darwin-aarch64":{"archive":"https://x/y","cmd":"y"}}}},
        {"id":"http","name":"Plain","version":"1","distribution":{"binary":{"windows-x86_64":{"archive":"http://x/y","cmd":"y"}}}},
        {"id":"devin","name":"Devin","distribution":{"npx":{"package":"d"}}},
        {"id":"../up","name":"Bad","distribution":{"npx":{"package":"d"}}}]}"#;

    #[test]
    fn listings_prefer_binaries_and_skip_unsafe_entries() {
        let agents = parse(SAMPLE, "windows-x86_64");
        let ids: Vec<_> = agents.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["alpha", "mid", "mac", "http", "zed-bin"]);
        assert_eq!(agents[0].source, Source::Npx("alpha@2".into()));
        assert_eq!(agents[0].args, ["--acp"]);
        assert_eq!(agents[1].env["A"], "b");
        assert_eq!(agents[2].source, Source::Unavailable);
        assert_eq!(agents[3].source, Source::Unavailable);
        assert!(matches!(&agents[4].source, Source::Archive { sha256: Some(s), .. } if s == "ab"));
    }

    #[test]
    fn archives_without_checksum_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut agent = parse(SAMPLE, "windows-x86_64").pop().unwrap();
        agent.source = Source::Archive { url: "https://invalid.invalid/a.zip".into(), cmd: "./a".into(), sha256: None };
        let err = install(dir.path(), &agent).unwrap_err();
        assert!(err.contains("no checksum"), "{err}");
        assert!(!dir.path().join("agents").exists());
    }

    #[test]
    fn programs_stay_inside_their_folder() {
        let root = Path::new("root");
        assert_eq!(program(root, "./bin/a"), Some(root.join("bin").join("a")));
        for bad in ["../a", "bin/../../a", "", "."] {
            assert_eq!(program(root, bad), None, "{bad}");
        }
        assert_eq!(program(root, if cfg!(windows) { "C:\\a.exe" } else { "/bin/sh" }), None);
    }

    #[test]
    fn icons_become_masks() {
        let alpha = mask(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M0 0h8v16H0z"/></svg>"##).unwrap();
        assert_eq!(alpha.len(), (ICON * ICON) as usize);
        assert_eq!((alpha[10], alpha[60]), (255, 0));
    }

    /// Reads the live registry and installs one small agent of each kind.
    #[test]
    #[ignore = "downloads agents from the public registry"]
    fn live_registry_installs_agents() {
        let dir = tempfile::tempdir().unwrap();
        let agents = load(dir.path(), true).unwrap();
        assert!(agents.len() > 30);
        assert!(icons(dir.path(), &agents).len() > 30);
        for id in ["amp-acp", "pi-acp"] {
            let agent = agents.iter().find(|a| a.id == id).unwrap();
            let done = install(dir.path(), agent).unwrap();
            assert!(Path::new(&done.cmd).is_file(), "{done:?}");
        }
    }
}
