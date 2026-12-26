use aicore::events::{CoreEvent, PermissionRequest};
use aicore::mcp;
use aicore::provider::{self, ProviderConfig, ProviderKind};
use aicore::store;
use aicore::tools::ToolRegistry;
use aicore::{Decision, Host, PermissionMode, Session, SessionConfig};
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, OnceLock};

const HELP: &str = "aicore — provider-neutral agent core

USAGE: aicore [OPTIONS] [COMMAND] [ARGS]

COMMANDS:
  chat              Interactive terminal session (default)
  run <prompt...>   One-shot: answer a single prompt, then exit
  serve             NDJSON protocol on stdin/stdout for GUIs (see README)
  acp               Agent Client Protocol agent on stdin/stdout (Zed, Revin, ...)
  models            List models the provider advertises
  mcp               Start configured MCP servers and list their tools
  sessions          List saved sessions

OPTIONS:
  --provider anthropic|openai   API dialect      [env AICORE_PROVIDER, default anthropic]
  --base-url URL                API base URL     [env AICORE_BASE_URL, ANTHROPIC_BASE_URL / OPENAI_BASE_URL]
  --api-key-env NAME            Env var holding the API key [default AICORE_API_KEY, then provider's usual var]
  --model ID                    Model id         [env AICORE_MODEL]
  --workspace DIR               Root for file tools and commands [default: current dir]
  --mode ask|accept-edits|auto|read-only   Permission mode [default ask]
  --mcp-config FILE             JSON file with an `mcpServers` object
  --claude-desktop-mcp          Use the MCP servers from Claude Desktop's config
  --system TEXT                 Replace the default system prompt
  --max-tokens N                Output token limit per model call [default 8192]
  --max-iterations N            Model calls per turn [default 40]
  --no-tools                    Plain chat, no tools
  --resume ID                   Continue a saved session

API keys are read from the environment only, never from the command line.";

struct Opts {
    provider: ProviderKind,
    base_url: Option<String>,
    api_key_env: Option<String>,
    model: Option<String>,
    workspace: Option<PathBuf>,
    mode: PermissionMode,
    mcp_config: Option<PathBuf>,
    claude_desktop_mcp: bool,
    system: Option<String>,
    max_tokens: u32,
    max_iterations: u32,
    no_tools: bool,
    resume: Option<String>,
    command: String,
    rest: Vec<String>,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.trim().is_empty())
}

fn parse_args() -> Result<Opts, String> {
    let mut o = Opts {
        provider: env("AICORE_PROVIDER").and_then(|s| ProviderKind::parse(&s)).unwrap_or(ProviderKind::Anthropic),
        base_url: env("AICORE_BASE_URL"),
        api_key_env: None,
        model: env("AICORE_MODEL"),
        workspace: None,
        mode: PermissionMode::Ask,
        mcp_config: None,
        claude_desktop_mcp: false,
        system: None,
        max_tokens: 8192,
        max_iterations: 40,
        no_tools: false,
        resume: None,
        command: String::new(),
        rest: Vec::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "-h" | "--help" | "help" if o.command.is_empty() => o.command = "help".into(),
            "--provider" => o.provider = ProviderKind::parse(&val("--provider")?).ok_or("unknown provider")?,
            "--base-url" => o.base_url = Some(val("--base-url")?),
            "--api-key-env" => o.api_key_env = Some(val("--api-key-env")?),
            "--model" | "-m" => o.model = Some(val("--model")?),
            "--workspace" | "-w" => o.workspace = Some(PathBuf::from(val("--workspace")?)),
            "--mode" => o.mode = PermissionMode::parse(&val("--mode")?).ok_or("unknown mode")?,
            "--mcp-config" => o.mcp_config = Some(PathBuf::from(val("--mcp-config")?)),
            "--claude-desktop-mcp" => o.claude_desktop_mcp = true,
            "--system" => o.system = Some(val("--system")?),
            "--max-tokens" => o.max_tokens = val("--max-tokens")?.parse().map_err(|_| "bad --max-tokens")?,
            "--max-iterations" => o.max_iterations = val("--max-iterations")?.parse().map_err(|_| "bad --max-iterations")?,
            "--no-tools" => o.no_tools = true,
            "--resume" => o.resume = Some(val("--resume")?),
            "--api-key" => return Err("pass keys through the environment (see --api-key-env), not the command line".into()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ if o.command.is_empty() => o.command = a,
            _ => o.rest.push(a),
        }
    }
    if o.command.is_empty() {
        o.command = "chat".into();
    }
    Ok(o)
}

fn clean_path(p: PathBuf) -> PathBuf {
    let p = std::fs::canonicalize(&p).unwrap_or(p);
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

fn provider_config(o: &Opts) -> ProviderConfig {
    ProviderConfig::resolve(o.provider, o.base_url.clone(), o.api_key_env.as_deref())
}

fn model_or_default(o: &Opts) -> String {
    o.model.clone().unwrap_or_else(|| provider::default_model(o.provider).to_string())
}

fn build_session(o: &Opts, host: &mut dyn Host, with_mcp: bool) -> Result<Session, String> {
    let workspace = clean_path(o.workspace.clone().unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| ".".into())));
    let model = model_or_default(o);
    let cfg = SessionConfig {
        system: o.system.clone().unwrap_or_else(|| aicore::engine::default_system_prompt(&workspace)),
        model,
        max_tokens: o.max_tokens,
        max_iterations: o.max_iterations.max(1),
        workspace: workspace.clone(),
        more: Vec::new(),
    };
    let mut tools = if o.no_tools { ToolRegistry::default() } else { ToolRegistry::with_builtins() };
    let mut servers = Vec::new();
    if with_mcp && !o.no_tools {
        let path = o.mcp_config.clone().or_else(|| o.claude_desktop_mcp.then(mcp::claude_desktop_config_path).flatten());
        if let Some(path) = path {
            let configs = mcp::load_config(&path).map_err(|e| e.0)?;
            let (live, mcp_tools, reports) = mcp::start_all(&configs, &workspace, &store::data_dir().join("logs"));
            for r in reports {
                let (ok, detail) = match r.result {
                    Ok(n) => (true, format!("{n} tools")),
                    Err(e) => (false, e),
                };
                host.emit(CoreEvent::McpStatus { server: r.server, ok, detail });
            }
            for t in mcp_tools {
                tools.add(t);
            }
            servers = live;
        }
    }
    let mut s = Session::new(provider::build(provider_config(o)), cfg, tools, o.mode);
    s.attach_mcp(servers);
    if let Some(id) = &o.resume {
        s.resume(store::load(id).map_err(|e| e.0)?);
    }
    Ok(s)
}

// ---------- terminal host ----------

static CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
mod console {
    use std::sync::atomic::Ordering;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(n: u32) -> *mut core::ffi::c_void;
        fn GetConsoleMode(h: *mut core::ffi::c_void, m: *mut u32) -> i32;
        fn SetConsoleMode(h: *mut core::ffi::c_void, m: u32) -> i32;
        fn SetConsoleCtrlHandler(f: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }
    unsafe extern "system" fn on_ctrl(kind: u32) -> i32 {
        // Ctrl+C during a turn interrupts the turn; otherwise default handling exits.
        if kind == 0 && super::BUSY.load(Ordering::Relaxed) {
            if let Some(c) = super::CANCEL.get() {
                c.store(true, Ordering::Relaxed);
                return 1;
            }
        }
        0
    }
    pub fn init() {
        unsafe {
            for n in [-11i32 as u32, -12i32 as u32] {
                let h = GetStdHandle(n);
                let mut m = 0;
                if GetConsoleMode(h, &mut m) != 0 {
                    SetConsoleMode(h, m | 0x4);
                }
            }
            SetConsoleCtrlHandler(Some(on_ctrl), 1);
        }
    }
}
#[cfg(not(windows))]
mod console {
    pub fn init() {}
}

const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const RED: &str = "\x1b[31m";
const RESET: &str = "\x1b[0m";

fn summarize(input: &Value) -> String {
    let s = match input {
        Value::Object(m) => {
            m.iter().map(|(k, v)| format!("{k}: {}", v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))).collect::<Vec<_>>().join(", ")
        }
        other => other.to_string(),
    };
    let s = s.replace('\n', "⏎");
    if s.chars().count() > 120 { format!("{}…", s.chars().take(120).collect::<String>()) } else { s }
}

#[derive(Default)]
struct TtyHost {
    mid_line: bool,
    thinking: bool,
}

impl TtyHost {
    fn newline(&mut self) {
        if self.mid_line {
            println!();
            self.mid_line = false;
        }
        if self.thinking {
            print!("{RESET}");
            self.thinking = false;
        }
    }
}

impl Host for TtyHost {
    fn emit(&mut self, ev: CoreEvent) {
        let mut out = io::stdout();
        match ev {
            CoreEvent::TextDelta { text } => {
                if self.thinking {
                    self.newline();
                }
                print!("{text}");
                self.mid_line = !text.ends_with('\n');
            }
            CoreEvent::ThinkingDelta { text } => {
                if !self.thinking {
                    self.newline();
                    print!("{DIM}✻ ");
                    self.thinking = true;
                }
                print!("{text}");
                self.mid_line = true;
            }
            CoreEvent::ToolCall { name, input, .. } => {
                self.newline();
                println!("{CYAN}⏺ {name}{RESET}({})", summarize(&input));
            }
            CoreEvent::ToolResult { content, is_error, .. } => {
                let color = if is_error { RED } else { DIM };
                let lines: Vec<&str> = content.lines().collect();
                for (i, l) in lines.iter().take(6).enumerate() {
                    let l: String = l.chars().take(160).collect();
                    println!("{color}  {} {l}{RESET}", if i == 0 { "⎿" } else { " " });
                }
                if lines.len() > 6 {
                    println!("{DIM}    … {} more lines{RESET}", lines.len() - 6);
                }
            }
            CoreEvent::McpStatus { server, ok, detail } => {
                println!("{}mcp {server}: {detail}{RESET}", if ok { DIM } else { RED });
            }
            CoreEvent::TurnComplete { stop_reason, usage, model_calls } => {
                self.newline();
                println!(
                    "{DIM}── {stop_reason:?} · {model_calls} call(s) · {} in / {} out tokens (session){RESET}",
                    usage.input_tokens, usage.output_tokens
                );
            }
            CoreEvent::Error { message } => {
                self.newline();
                eprintln!("{RED}error: {message}{RESET}");
            }
            CoreEvent::Ready { .. } | CoreEvent::PermissionRequest { .. } => {}
        }
        let _ = out.flush();
    }

    fn approve(&mut self, req: &PermissionRequest) -> Decision {
        self.newline();
        let scope = if req.tool == "run_command" { "command" } else { "tool" };
        print!("{CYAN}? Allow {} ({:?})?{RESET} [y]es / [a]lways for this {scope} / [n]o: ", req.tool, req.risk);
        let _ = io::stdout().flush();
        let mut line = String::new();
        match io::stdin().lock().read_line(&mut line) {
            Ok(n) if n > 0 => match line.trim().to_ascii_lowercase().as_str() {
                "y" | "yes" => Decision::Allow,
                "a" | "always" => Decision::AllowAlways,
                other if !other.is_empty() && !matches!(other, "n" | "no") => Decision::Deny(format!("user said: {other}")),
                _ => Decision::Deny("user declined".into()),
            },
            _ => Decision::Deny("no answer".into()),
        }
    }
}

fn run_turn(session: &mut Session, host: &mut TtyHost, text: &str) -> bool {
    BUSY.store(true, Ordering::Relaxed);
    let ok = session.send(text, host).is_ok();
    BUSY.store(false, Ordering::Relaxed);
    ok
}

fn chat(o: &Opts) -> Result<(), String> {
    let mut host = TtyHost::default();
    let mut session = build_session(o, &mut host, true)?;
    let _ = CANCEL.set(session.cancel_handle());
    println!(
        "{DIM}aicore · {} · {} · mode {:?} · {} tools · session {}\n/help for commands, Ctrl+C interrupts a turn{RESET}",
        session.provider_name(),
        session.cfg.model,
        session.gate.mode,
        session.tools.names().len(),
        session.id
    );
    let stdin = io::stdin();
    loop {
        print!("\n{CYAN}›{RESET} ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (cmd, arg) = line.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((line, ""));
        match cmd {
            "/exit" | "/quit" => break,
            "/help" => println!("/model ID · /mode MODE · /tools · /clear · /save · /exit"),
            "/model" if !arg.is_empty() => {
                session.cfg.model = arg.to_string();
                println!("model → {arg}");
            }
            "/mode" => match PermissionMode::parse(arg) {
                Some(m) => {
                    session.gate.mode = m;
                    println!("mode → {m:?}");
                }
                None => println!("modes: ask, accept-edits, auto, read-only"),
            },
            "/tools" => println!("{}", session.tools.names().join("\n")),
            "/clear" => {
                session.clear();
                println!("new session {}", session.id);
            }
            "/save" => match session.save() {
                Ok(p) => println!("saved {}", p.display()),
                Err(e) => println!("{RED}{e}{RESET}"),
            },
            _ => {
                run_turn(&mut session, &mut host, line);
            }
        }
    }
    Ok(())
}

fn run_once(o: &Opts) -> Result<bool, String> {
    let prompt = o.rest.join(" ");
    if prompt.trim().is_empty() {
        return Err("usage: aicore run <prompt>".into());
    }
    let mut host = TtyHost::default();
    let mut session = build_session(o, &mut host, true)?;
    let _ = CANCEL.set(session.cancel_handle());
    Ok(run_turn(&mut session, &mut host, &prompt))
}

// ---------- NDJSON host ----------

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Inbound {
    User { text: String },
    PermissionResponse { id: String, decision: String, #[serde(default)] reason: Option<String> },
    Interrupt,
    SetModel { model: String },
    SetMode { mode: String },
    Clear,
    Shutdown,
}

struct NdjsonHost {
    rx: Receiver<Result<Inbound, String>>,
    queue: VecDeque<Result<Inbound, String>>,
}

impl NdjsonHost {
    fn next(&mut self) -> Option<Result<Inbound, String>> {
        self.queue.pop_front().or_else(|| self.rx.recv().ok())
    }
}

fn write_event(ev: &CoreEvent) {
    if let Ok(line) = serde_json::to_string(ev) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

impl Host for NdjsonHost {
    fn emit(&mut self, ev: CoreEvent) {
        write_event(&ev);
    }

    fn approve(&mut self, req: &PermissionRequest) -> Decision {
        write_event(&CoreEvent::PermissionRequest { id: req.id.clone(), tool: req.tool.clone(), input: req.input.clone(), risk: req.risk });
        loop {
            match self.rx.recv() {
                Ok(Ok(Inbound::PermissionResponse { id, decision, reason })) if id == req.id => {
                    return match decision.as_str() {
                        "allow" => Decision::Allow,
                        "allow_always" => Decision::AllowAlways,
                        _ => Decision::Deny(reason.unwrap_or_else(|| "user declined".into())),
                    };
                }
                Ok(Ok(Inbound::PermissionResponse { .. })) => {}
                Ok(Ok(Inbound::Shutdown)) => {
                    self.queue.push_back(Ok(Inbound::Shutdown));
                    return Decision::Deny("shutting down".into());
                }
                Ok(other) => self.queue.push_back(other),
                Err(_) => return Decision::Deny("client disconnected".into()),
            }
        }
    }
}

fn serve(o: &Opts) -> Result<(), String> {
    let (tx, rx) = channel();
    let mut host = NdjsonHost { rx, queue: VecDeque::new() };
    let mut session = build_session(o, &mut host, true)?;
    let cancel = session.cancel_handle();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(|l| l.ok()) {
            if line.trim().is_empty() {
                continue;
            }
            let msg = serde_json::from_str::<Inbound>(&line).map_err(|e| format!("bad message: {e}"));
            if let Ok(Inbound::Interrupt) = msg {
                cancel.store(true, Ordering::Relaxed);
                continue;
            }
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    host.emit(session.ready_event());
    while let Some(msg) = host.next() {
        match msg {
            Err(e) => host.emit(CoreEvent::Error { message: e }),
            Ok(Inbound::User { text }) => {
                let _ = session.send(&text, &mut host);
            }
            Ok(Inbound::SetModel { model }) => {
                session.cfg.model = model;
                host.emit(session.ready_event());
            }
            Ok(Inbound::SetMode { mode }) => match PermissionMode::parse(&mode) {
                Some(m) => {
                    session.gate.mode = m;
                    host.emit(session.ready_event());
                }
                None => host.emit(CoreEvent::Error { message: format!("unknown mode {mode}") }),
            },
            Ok(Inbound::Clear) => {
                session.clear();
                host.emit(session.ready_event());
            }
            Ok(Inbound::Shutdown) => break,
            Ok(Inbound::Interrupt | Inbound::PermissionResponse { .. }) => {}
        }
    }
    Ok(())
}

fn acp_agent(o: &Opts) -> Result<(), String> {
    let mut cfg = aicore::acp::AgentConfig::new(provider_config(o), model_or_default(o));
    cfg.mode = o.mode;
    cfg.max_tokens = o.max_tokens;
    cfg.max_iterations = o.max_iterations;
    cfg.system = o.system.clone();
    cfg.tools = !o.no_tools;
    cfg.mcp_config = o.mcp_config.clone().or_else(|| o.claude_desktop_mcp.then(mcp::claude_desktop_config_path).flatten());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(|l| l.ok()) {
            match serde_json::from_str::<Value>(&line) {
                Ok(v) => {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
                Err(e) => eprintln!("aicore acp: ignoring bad JSON line: {e}"),
            }
        }
    });
    let out = std::sync::Mutex::new(io::stdout());
    aicore::acp::run(
        cfg,
        rx,
        Arc::new(move |v| {
            let mut o = out.lock().unwrap();
            let _ = writeln!(o, "{v}");
            let _ = o.flush();
        }),
    );
    Ok(())
}

fn main() {
    console::init();
    let o = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    let result: Result<bool, String> = match o.command.as_str() {
        "help" => {
            println!("{HELP}");
            Ok(true)
        }
        "chat" => chat(&o).map(|_| true),
        "run" => run_once(&o),
        "serve" => serve(&o).map(|_| true),
        "acp" => acp_agent(&o).map(|_| true),
        "models" => {
            let mut host = TtyHost::default();
            build_session(&o, &mut host, false).and_then(|s| s.list_models().map_err(|e| e.0)).map(|ms| {
                ms.iter().for_each(|m| println!("{m}"));
                true
            })
        }
        "mcp" => {
            let mut host = TtyHost::default();
            build_session(&o, &mut host, true).map(|s| {
                s.tools.names().iter().filter(|n| n.starts_with("mcp__")).for_each(|n| println!("{n}"));
                true
            })
        }
        "sessions" => {
            for t in store::list() {
                let first = t.messages.first().map(|m| m.text()).unwrap_or_default().replace('\n', " ");
                println!("{}  {}  {}  {}", t.id, t.model, t.messages.len(), first.chars().take(60).collect::<String>());
            }
            Ok(true)
        }
        other => Err(format!("unknown command `{other}` (try --help)")),
    };
    match result {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("{RED}error: {e}{RESET}");
            std::process::exit(1);
        }
    }
}
