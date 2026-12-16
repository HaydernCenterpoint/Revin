//! Tool registry and built-in workspace tools.

use crate::message::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Reads data only.
    Read,
    /// Changes files inside the workspace.
    Write,
    /// Runs programs or calls external servers.
    Execute,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
}

impl ToolOutput {
    pub fn ok(s: impl Into<String>) -> Self {
        ToolOutput { content: s.into(), is_error: false }
    }
    pub fn err(s: impl Into<String>) -> Self {
        ToolOutput { content: s.into(), is_error: true }
    }
}

pub struct ToolCtx {
    pub workspace: PathBuf,
    pub cancel: Arc<AtomicBool>,
}

pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;
    fn risk(&self, input: &Value) -> Risk;
    fn call(&self, input: &Value, ctx: &ToolCtx) -> ToolOutput;
}

#[derive(Default, Clone)]
pub struct ToolRegistry {
    tools: Vec<Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn with_builtins() -> Self {
        let mut r = ToolRegistry::default();
        r.add(Arc::new(ReadFile));
        r.add(Arc::new(ListDir));
        r.add(Arc::new(WriteFile));
        r.add(Arc::new(EditFile));
        r.add(Arc::new(RunCommand));
        r
    }

    pub fn add(&mut self, t: Arc<dyn Tool>) {
        let name = t.spec().name;
        self.tools.retain(|x| x.spec().name != name);
        self.tools.push(t);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.iter().find(|t| t.spec().name == name).cloned()
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|t| t.spec()).collect()
    }

    pub fn names(&self) -> Vec<String> {
        self.tools.iter().map(|t| t.spec().name).collect()
    }
}

const MAX_READ: usize = 256 * 1024;
const MAX_OUTPUT: usize = 30_000;

fn str_arg<'a>(input: &'a Value, key: &str) -> Result<&'a str, ToolOutput> {
    input[key].as_str().ok_or_else(|| ToolOutput::err(format!("missing string argument `{key}`")))
}

/// Lexically normalize and confine `p` to `root`. Symlinks are not resolved.
pub fn resolve_in(root: &Path, p: &str) -> Result<PathBuf, ToolOutput> {
    let joined = if Path::new(p).is_absolute() { PathBuf::from(p) } else { root.join(p) };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    let norm = |x: &Path| x.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_ascii_lowercase();
    let (r, o) = (norm(root), norm(&out));
    if o == r || o.starts_with(&format!("{r}/")) {
        Ok(out)
    } else {
        Err(ToolOutput::err(format!("path `{p}` is outside the workspace {}", root.display())))
    }
}

fn truncate(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s.push_str("\n…[truncated]");
    }
    s
}

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

pub struct ReadFile;
impl Tool for ReadFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read_file".into(),
            description: "Read a UTF-8 text file from the workspace. Returns numbered lines. Use offset/limit (1-based line numbers) for large files.".into(),
            input_schema: json!({"type":"object","properties":{
                "path":{"type":"string","description":"File path, relative to the workspace"},
                "offset":{"type":"integer","description":"First line to return (1-based)"},
                "limit":{"type":"integer","description":"Maximum number of lines"}},
                "required":["path"]}),
        }
    }
    fn risk(&self, _: &Value) -> Risk {
        Risk::Read
    }
    fn call(&self, input: &Value, ctx: &ToolCtx) -> ToolOutput {
        let path = tri!(resolve_in(&ctx.workspace, tri!(str_arg(input, "path"))));
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return ToolOutput::err(format!("cannot read {}: {e}", path.display())),
        };
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_READ)]);
        let offset = input["offset"].as_u64().unwrap_or(1).max(1) as usize;
        let limit = input["limit"].as_u64().unwrap_or(2000) as usize;
        let body: Vec<String> =
            text.lines().enumerate().skip(offset - 1).take(limit).map(|(i, l)| format!("{:>6}\t{l}", i + 1)).collect();
        let mut out = body.join("\n");
        if bytes.len() > MAX_READ {
            out.push_str("\n…[file larger than 256 KB; showing the start]");
        }
        ToolOutput::ok(if out.is_empty() { "(empty)".to_string() } else { out })
    }
}

pub struct ListDir;
impl Tool for ListDir {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_dir".into(),
            description: "List the entries of a workspace directory. Directories end with '/'.".into(),
            input_schema: json!({"type":"object","properties":{
                "path":{"type":"string","description":"Directory, relative to the workspace (default '.')"}}}),
        }
    }
    fn risk(&self, _: &Value) -> Risk {
        Risk::Read
    }
    fn call(&self, input: &Value, ctx: &ToolCtx) -> ToolOutput {
        let path = tri!(resolve_in(&ctx.workspace, input["path"].as_str().unwrap_or(".")));
        let rd = match std::fs::read_dir(&path) {
            Ok(r) => r,
            Err(e) => return ToolOutput::err(format!("cannot list {}: {e}", path.display())),
        };
        let mut names: Vec<String> = rd
            .filter_map(|e| e.ok())
            .map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { format!("{n}/") } else { n }
            })
            .collect();
        names.sort();
        ToolOutput::ok(truncate(if names.is_empty() { "(empty)".into() } else { names.join("\n") }, MAX_OUTPUT))
    }
}

pub struct WriteFile;
impl Tool for WriteFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_file".into(),
            description: "Create or overwrite a text file in the workspace with the given content.".into(),
            input_schema: json!({"type":"object","properties":{
                "path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}),
        }
    }
    fn risk(&self, _: &Value) -> Risk {
        Risk::Write
    }
    fn call(&self, input: &Value, ctx: &ToolCtx) -> ToolOutput {
        let path = tri!(resolve_in(&ctx.workspace, tri!(str_arg(input, "path"))));
        let content = tri!(str_arg(input, "content"));
        if let Some(parent) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return ToolOutput::err(format!("cannot create {}: {e}", parent.display()));
            }
        }
        match std::fs::write(&path, content) {
            Ok(()) => ToolOutput::ok(format!("wrote {} bytes to {}", content.len(), path.display())),
            Err(e) => ToolOutput::err(format!("cannot write {}: {e}", path.display())),
        }
    }
}

pub struct EditFile;
impl Tool for EditFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "edit_file".into(),
            description: "Replace one exact, unique occurrence of old_string with new_string in a workspace file. Read the file first.".into(),
            input_schema: json!({"type":"object","properties":{
                "path":{"type":"string"},"old_string":{"type":"string"},"new_string":{"type":"string"}},
                "required":["path","old_string","new_string"]}),
        }
    }
    fn risk(&self, _: &Value) -> Risk {
        Risk::Write
    }
    fn call(&self, input: &Value, ctx: &ToolCtx) -> ToolOutput {
        let path = tri!(resolve_in(&ctx.workspace, tri!(str_arg(input, "path"))));
        let (old, new) = (tri!(str_arg(input, "old_string")), tri!(str_arg(input, "new_string")));
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => return ToolOutput::err(format!("cannot read {}: {e}", path.display())),
        };
        match text.matches(old).count() {
            0 => ToolOutput::err("old_string not found"),
            1 => match std::fs::write(&path, text.replacen(old, new, 1)) {
                Ok(()) => ToolOutput::ok(format!("edited {}", path.display())),
                Err(e) => ToolOutput::err(format!("cannot write {}: {e}", path.display())),
            },
            n => ToolOutput::err(format!("old_string occurs {n} times; include more context to make it unique")),
        }
    }
}

pub struct RunCommand;
impl Tool for RunCommand {
    fn spec(&self) -> ToolSpec {
        let shell = if cfg!(windows) { "cmd.exe /C" } else { "sh -c" };
        ToolSpec {
            name: "run_command".into(),
            description: format!("Run a shell command ({shell}) in the workspace directory and return its exit code and output."),
            input_schema: json!({"type":"object","properties":{
                "command":{"type":"string"},
                "timeout_secs":{"type":"integer","description":"Default 120, max 600"}},"required":["command"]}),
        }
    }
    fn risk(&self, _: &Value) -> Risk {
        Risk::Execute
    }
    fn call(&self, input: &Value, ctx: &ToolCtx) -> ToolOutput {
        let command = tri!(str_arg(input, "command"));
        let timeout = Duration::from_secs(input["timeout_secs"].as_u64().unwrap_or(120).clamp(1, 600));
        run_shell(command, &ctx.workspace, timeout, &ctx.cancel)
    }
}

pub fn run_shell(command: &str, cwd: &Path, timeout: Duration, cancel: &AtomicBool) -> ToolOutput {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(command);
        no_window(&mut c);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(command);
        c
    };
    let mut child = match cmd.current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return ToolOutput::err(format!("failed to start: {e}")),
    };
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() > timeout || cancel.load(Ordering::Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return ToolOutput::err(format!("wait failed: {e}")),
        }
    };
    let (stdout, stderr) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    let mut text = String::new();
    if !stdout.is_empty() {
        text.push_str(&stdout);
    }
    if !stderr.is_empty() {
        text.push_str(&format!("\n[stderr]\n{stderr}"));
    }
    match status {
        Some(s) => {
            let code = s.code().unwrap_or(-1);
            ToolOutput { content: truncate(format!("exit code {code}\n{text}"), MAX_OUTPUT), is_error: code != 0 }
        }
        None => ToolOutput::err(truncate(format!("command stopped (timeout or interrupt)\n{text}"), MAX_OUTPUT)),
    }
}

#[cfg(windows)]
pub(crate) fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000);
}
#[cfg(not(windows))]
pub(crate) fn no_window(_: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(dir: &Path) -> ToolCtx {
        ToolCtx { workspace: dir.to_path_buf(), cancel: Arc::new(AtomicBool::new(false)) }
    }

    #[test]
    fn confines_paths_to_workspace() {
        let root = Path::new(if cfg!(windows) { "C:\\ws" } else { "/ws" });
        assert!(resolve_in(root, "a/../b.txt").is_ok());
        assert!(resolve_in(root, "../etc/passwd").is_err());
        assert!(resolve_in(root, if cfg!(windows) { "C:\\wsx\\f" } else { "/wsx/f" }).is_err());
    }

    #[test]
    fn write_edit_read_round_trip() {
        let dir = std::env::temp_dir().join(format!("aicore-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = ctx(&dir);
        assert!(!WriteFile.call(&json!({"path":"sub/a.txt","content":"one\ntwo\n"}), &c).is_error);
        assert!(!EditFile.call(&json!({"path":"sub/a.txt","old_string":"two","new_string":"2"}), &c).is_error);
        let r = ReadFile.call(&json!({"path":"sub/a.txt"}), &c);
        assert_eq!(r.content, "     1\tone\n     2\t2");
        assert_eq!(ListDir.call(&json!({}), &c).content, "sub/");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runs_shell_commands() {
        let r = run_shell("echo hello", &std::env::temp_dir(), Duration::from_secs(20), &AtomicBool::new(false));
        assert!(r.content.contains("hello"), "{r:?}");
        assert!(!r.is_error);
    }
}
