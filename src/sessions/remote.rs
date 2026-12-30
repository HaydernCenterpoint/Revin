//! Work with Revin from the Devin app on a phone.
//!
//! The phone talks to a Devin Cloud session. That session connects to this computer with Devin's
//! Local Hands and runs `revin-remote`, which asks the open Revin window to list, start and talk to
//! its sessions. What they answer goes back the same way.
use super::*;
use crate::agent::devin_cmd;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) const FLAG: &str = "--remote";
/// What to write on the phone.
const HELLO: &str = "Connect to my computer and run revin-remote";
/// Tools give up on commands that stay quiet for long, so an answer that takes longer is fetched
/// with `wait`.
const PATIENCE: Duration = Duration::from_secs(75);
const MAX_REQUEST: u64 = 1024 * 1024;
const MAX_ANSWER: usize = 14_000;

const HELP: &str = "\
revin-remote talks to Revin, the app with the user's local coding agents, on this computer.

  revin-remote list                       Projects and sessions
  revin-remote new \"PROJECT\" \"TASK\"       Start a session in a project (a name or a path)
  revin-remote ask SESSION \"MESSAGE\"      Send a message to a session and get its answer
  revin-remote wait SESSION               Get the answer of a session that is still working
  revin-remote read SESSION               The last part of a conversation
  revin-remote answer SESSION NUMBER      Answer a question that a session asks
  revin-remote stop SESSION               Stop what a session is doing

A MESSAGE or TASK of - is read from standard input.

You are the messenger between the user, who is on a phone, and these sessions:
- Pass the user's request on in the user's own words. Do not do the work yourself, and do not
  change files on this computer yourself, unless the user asks for that.
- Keep using the same session until the user names another one. If it is not clear which project
  or session is meant, run list and ask.
- Give the answer back as it is. Shorten it only when it is long, and say so.
- When a session needs an approval, show the user what it wants to do and the choices, and wait.
  Never pick a choice yourself.
- When a session is still working, run wait again. Tell the user what it does if it takes long.
";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub on: bool,
    /// Accept connections that a session started on the user's phone asks for.
    pub connect: bool,
}

struct Request {
    args: Vec<String>,
    answer: Sender<String>,
}

/// Someone waits for this session to finish or to need the user.
struct Waiting {
    tab: u64,
    since: Instant,
    answer: Sender<String>,
}

#[derive(Default)]
pub struct Remote {
    door: Option<Door>,
    watcher: Option<Watcher>,
    waiting: Vec<Waiting>,
    error: String,
}

fn address_file() -> PathBuf {
    platform::app_dir().join("remote.json")
}

/// A folder that is on the PATH of every user.
fn command_folder() -> PathBuf {
    if cfg!(windows) {
        platform::data_dir().join("Microsoft/WindowsApps")
    } else {
        platform::home().join(".local/bin")
    }
}

fn install_command() -> io::Result<()> {
    let program = std::env::current_exe()?;
    let program = program.display().to_string();
    let folder = command_folder();
    fs::create_dir_all(&folder)?;
    let script = folder.join("revin-remote");
    let quoted = program.replace('\\', "/").replace('\'', "'\\''");
    fs::write(&script, format!("#!/bin/sh\nexec '{quoted}' {FLAG} \"$@\"\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    }
    if cfg!(windows) {
        fs::write(folder.join("revin-remote.cmd"), format!("@\"{program}\" {FLAG} %*\r\n"))?;
    }
    Ok(())
}

fn remove_command() {
    for name in ["revin-remote", "revin-remote.cmd"] {
        let _ = fs::remove_file(command_folder().join(name));
    }
    let _ = fs::remove_file(address_file());
}

/// Takes requests from `revin-remote`. Only programs of this user can read the secret.
struct Door {
    requests: Receiver<Request>,
    open: Arc<AtomicBool>,
}

impl Door {
    fn open(ctx: Context) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let secret = crate::media::secret();
        let body = json!({ "port": listener.local_addr()?.port(), "secret": secret }).to_string();
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(address_file())?.write_all(body.as_bytes())?;
        let (tx, requests) = mpsc::channel();
        let open = Arc::new(AtomicBool::new(true));
        let running = open.clone();
        thread::spawn(move || {
            while running.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (secret, tx, ctx) = (secret.clone(), tx.clone(), ctx.clone());
                        thread::spawn(move || {
                            let _ = serve(stream, &secret, &tx, &ctx);
                        });
                    }
                    Err(_) => thread::sleep(Duration::from_millis(60)),
                }
            }
        });
        Ok(Self { requests, open })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.open.store(false, Ordering::Relaxed);
    }
}

fn serve(stream: TcpStream, secret: &str, tx: &Sender<Request>, ctx: &Context) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new(stream.try_clone()?.take(MAX_REQUEST)).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line)?;
    if request["secret"].as_str() != Some(secret) {
        return Ok(());
    }
    let args = request["args"].as_array().into_iter().flatten();
    let args = args.filter_map(|arg| arg.as_str().map(str::to_owned)).collect();
    let (answer, answers) = mpsc::channel();
    if tx.send(Request { args, answer }).is_err() {
        return Ok(());
    }
    // An answer must not wait for the window to be looked at.
    let end = Instant::now() + PATIENCE + Duration::from_secs(20);
    let text = loop {
        ctx.request_repaint();
        match answers.recv_timeout(Duration::from_millis(250)) {
            Ok(text) => break text,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < end => {}
            Err(_) => break "Error: Revin did not answer in time.".to_owned(),
        }
    };
    (&stream).write_all(text.as_bytes())
}

pub(crate) fn requested() -> bool {
    std::env::args().nth(1).is_some_and(|arg| arg == FLAG)
}

/// The `revin-remote` command.
pub(crate) fn run() {
    let mut args: Vec<String> = std::env::args().skip(2).collect();
    if args.last().is_some_and(|arg| arg == "-") {
        let mut text = String::new();
        let _ = io::stdin().take(MAX_REQUEST / 2).read_to_string(&mut text);
        args.pop();
        args.push(text);
    }
    let help = matches!(args.first().map(String::as_str), None | Some("help" | "--help" | "-h"));
    if help {
        args = vec!["list".into()];
    }
    let text = send(&args).unwrap_or_else(|_| {
        "Error: Revin is not open on this computer, or its phone setting is off (Settings > Phone)."
            .to_owned()
    });
    let mut out = io::stdout().lock();
    let _ = if help { writeln!(out, "{HELP}\n{text}") } else { writeln!(out, "{text}") };
    if text.starts_with("Error: ") {
        drop(out);
        std::process::exit(1);
    }
}

fn send(args: &[String]) -> io::Result<String> {
    let place: Value = serde_json::from_slice(&fs::read(address_file())?)?;
    let port = place["port"].as_u64().and_then(|port| u16::try_from(port).ok()).ok_or(io::ErrorKind::InvalidData)?;
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    writeln!(stream, "{}", json!({ "secret": place["secret"], "args": args }))?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    if text.is_empty() { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(text) }
}

/// The end of a text, cut at a character.
fn tail(text: &str) -> String {
    if text.len() <= MAX_ANSWER {
        return text.to_owned();
    }
    let cut = text.ceil_char_boundary(text.len() - MAX_ANSWER);
    format!("[The start is left out]\n{}", &text[cut..])
}

impl Chat {
    pub(super) fn remote_name(&self) -> String {
        self.id.clone().unwrap_or_else(|| format!("tab-{}", self.tab_id))
    }

    fn remote_choices(request: &Value) -> Vec<(&str, &str)> {
        let options = request["params"]["options"].as_array().into_iter().flatten();
        options.filter_map(|option| Some((option["optionId"].as_str()?, option["name"].as_str()?))).collect()
    }

    pub(super) fn remote_busy(&self) -> bool {
        self.permissions.is_empty()
            && (self.waiting || !self.pending.is_empty() || !self.queue.is_empty() && !self.queue_paused)
    }

    /// What the session has to say now that it does not work any more.
    fn remote_answer(&self) -> String {
        let name = self.remote_name();
        if let Some(request) = self.permissions.first() {
            if requests::is_question(request) {
                let about = request["params"]["message"].as_str().unwrap_or("It asks the user a question.");
                return format!("[{name}] NEEDS THE USER at the computer to fill in a form in Revin:\n{about}");
            }
            let call = &request["params"]["toolCall"];
            // Some agents only name the call here and described it before.
            let known = self.items.iter().rev().find_map(|item| match item {
                ChatItem::Tool(tool) if call["toolCallId"] == tool.id.as_str() => Some(tool),
                _ => None,
            });
            let title = call["title"].as_str().or(known.map(|tool| tool.title.as_str())).unwrap_or("a tool call");
            let input = match &call["rawInput"] {
                Value::Null => known.map(|tool| tool.input.clone()).unwrap_or_default(),
                input => serde_json::to_string_pretty(input).unwrap_or_default(),
            };
            let mut text = format!("[{name}] NEEDS AN APPROVAL from the user: {title}
");
            if !input.is_empty() {
                text.push_str(&format!("{}
", tail(&input)));
            }
            for (i, (_, choice)) in Self::remote_choices(request).iter().enumerate() {
                text.push_str(&format!("  {}. {choice}\n", i + 1));
            }
            return format!("{text}Ask the user which one, then run: revin-remote answer {name} NUMBER");
        }
        let start = self.items.iter().rposition(|item| matches!(item, ChatItem::User(_))).map_or(0, |at| at + 1);
        let said: Vec<&str> = self.items[start..]
            .iter()
            .filter_map(|item| match item {
                ChatItem::Assistant(text) | ChatItem::Notice(text) => Some(text.trim()),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect();
        let said = if said.is_empty() { "It finished without a message.".to_owned() } else { said.join("\n\n") };
        format!("[{name}] {}\n\n{}", self.title, tail(&said))
    }

    /// The approval it waits for, for the user in Discord.
    pub(super) fn discord_question(&self) -> String {
        let text = self.remote_answer();
        let text = text.split_once("] ").map_or(text.as_str(), |(_, text)| text);
        match text.rsplit_once("Ask the user which one, then run: ") {
            Some((text, _)) => format!("{text}Reply to this message with the number."),
            None => text.to_owned(),
        }
    }

    fn remote_progress(&self) -> String {
        let step = self.items.iter().rev().find_map(|item| match item {
            ChatItem::Tool(tool) => Some(tool.title.as_str()),
            _ => None,
        });
        let name = self.remote_name();
        let step = step.unwrap_or("Thinking");
        format!("[{name}] STILL WORKING. Latest step: {step}\nRun: revin-remote wait {name}")
    }

    fn remote_transcript(&self) -> String {
        let mut text = String::new();
        for item in &self.items {
            match item {
                ChatItem::User(body) => text.push_str(&format!("USER: {body}\n\n")),
                ChatItem::Assistant(body) => text.push_str(&format!("AGENT: {body}\n\n")),
                ChatItem::Tool(tool) => text.push_str(&format!("  > {}\n", tool.title)),
                ChatItem::Notice(body) => text.push_str(&format!("  ({body})\n")),
                _ => {}
            }
        }
        tail(text.trim_end())
    }
}

impl App {
    pub(crate) fn poll_remote(&mut self) {
        let settings = self.prefs.desktop.remote.clone();
        if settings.on && self.desktop.remote.door.is_none() && self.desktop.remote.error.is_empty() {
            match install_command().and_then(|()| Door::open(self.ctx.clone())) {
                Ok(door) => self.desktop.remote.door = Some(door),
                Err(error) => self.desktop.remote.error = format!("Could not start: {error}"),
            }
        }
        let watch = settings.on && settings.connect && crate::cloud::api::configured();
        if watch && self.desktop.remote.watcher.is_none() {
            let org = &self.cloud.snap.billing.org_id;
            let org = if org.is_empty() { &self.cloud.org_pref } else { org };
            self.desktop.remote.watcher = Some(Watcher::start(self.ctx.clone(), org.clone()));
        } else if !watch {
            self.desktop.remote.watcher = None;
        }
        while let Some(request) = self.desktop.remote.door.as_ref().and_then(|door| door.requests.try_recv().ok()) {
            match self.remote_request(&request.args) {
                Ok(Reply::Text(text)) => {
                    let _ = request.answer.send(text);
                }
                Ok(Reply::After(tab)) => {
                    let waiting = Waiting { tab, since: Instant::now(), answer: request.answer };
                    self.desktop.remote.waiting.push(waiting);
                }
                Err(error) => {
                    let _ = request.answer.send(format!("Error: {error}"));
                }
            }
        }
        let mut waiting = std::mem::take(&mut self.desktop.remote.waiting);
        waiting.retain(|wait| {
            let text = match self.remote_chat(wait.tab) {
                Some(chat) if !chat.remote_busy() => chat.remote_answer(),
                Some(chat) if wait.since.elapsed() > PATIENCE => chat.remote_progress(),
                Some(_) => return true,
                None => "Error: The session was closed in Revin.".into(),
            };
            let _ = wait.answer.send(text);
            false
        });
        self.desktop.remote.waiting = waiting;
    }

    fn remote_chat(&self, tab: u64) -> Option<&Chat> {
        self.open_chats().map(|(chat, _)| chat).find(|chat| chat.tab_id == tab)
    }

    fn remote_parts(&mut self, tab: u64) -> Option<(&mut Chat, &Option<Transport>)> {
        if self.chatting && self.chat.tab_id == tab {
            return Some((&mut self.chat, &self.transport));
        }
        let tab = self.background.iter_mut().find(|other| other.chat.tab_id == tab)?;
        Some((&mut tab.chat, &tab.transport))
    }

    /// Sessions of this computer. A phone reaches Cloud sessions without Revin.
    fn remote_entries(&self) -> Vec<Entry> {
        let mut entries = self.entries();
        entries.retain(|entry| matches!(entry.sel, Selection::Remote(_) | Selection::Aicore(_)) && !entry.done);
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.stamp));
        entries
    }

    fn remote_list(&self) -> String {
        let entries = self.remote_entries();
        let mut projects: Vec<(&str, &Path)> = Vec::new();
        let recent = self.prefs.recent_folders.iter().map(|folder| {
            (folder.file_name().and_then(|name| name.to_str()).unwrap_or_default(), folder.as_path())
        });
        for (name, path) in recent.chain(entries.iter().map(|entry| (entry.space(), entry.cwd.as_path()))) {
            if !name.is_empty() && name != "Swarm" && path.is_dir() && !projects.iter().any(|(_, other)| *other == path) {
                projects.push((name, path));
            }
        }
        let mut text = String::from("PROJECTS\n");
        for (name, path) in projects.iter().take(25) {
            text.push_str(&format!("  {name}  ({})\n", path.display()));
        }
        text.push_str("  No project  (for questions that need no folder)\n\nSESSIONS, newest first\n");
        for entry in entries.iter().take(20) {
            let (Selection::Remote(id) | Selection::Aicore(id)) = &entry.sel else { continue };
            let open = self.open_chats().find(|(chat, _)| chat.selection().as_ref() == Some(&entry.sel));
            let state = match open {
                Some((chat, _)) if !chat.permissions.is_empty() => ", NEEDS THE USER",
                Some((chat, _)) if chat.waiting => ", working",
                Some(_) => ", open",
                None => "",
            };
            text.push_str(&format!("  {id}  [{}] {} ({}{state})\n", entry.space(), entry.title, entry.when));
        }
        text
    }

    fn remote_folder(&self, name: &str) -> Result<PathBuf, String> {
        if name.trim().eq_ignore_ascii_case("no project") {
            let folder = platform::no_project();
            return fs::create_dir_all(&folder).map(|()| folder).map_err(|error| error.to_string());
        }
        let path = PathBuf::from(name);
        if path.is_absolute() && path.is_dir() {
            return Ok(path);
        }
        let entries = self.remote_entries();
        let folders = self.prefs.recent_folders.iter().chain(entries.iter().map(|entry| &entry.cwd));
        let mut found: Vec<&PathBuf> = Vec::new();
        for folder in folders {
            let own = folder.file_name().and_then(|own| own.to_str()).unwrap_or_default();
            if own.eq_ignore_ascii_case(name.trim()) && folder.is_dir() && !found.contains(&folder) {
                found.push(folder);
            }
        }
        match found[..] {
            [folder] => Ok(folder.clone()),
            [] => Err(format!("There is no project named {name}. Run revin-remote list, or give a full path.")),
            _ => {
                let paths: Vec<_> = found.iter().map(|folder| folder.display().to_string()).collect();
                Err(format!("Several projects have that name. Give the path of one: {}", paths.join(", ")))
            }
        }
    }

    /// Opens a session in the background, so that nobody at the computer is interrupted.
    pub(super) fn remote_open(&mut self, backend: Backend, id: Option<String>, folder: PathBuf, title: String, prompt: String) -> Result<u64, String> {
        if matches!(backend, Backend::Local) && !self.auth.is_ready() {
            return Err("Revin is not signed in to Devin.".into());
        }
        let selected = id.clone().and_then(|id| match backend {
            Backend::Acp { .. } => None,
            Backend::Aicore => Some(Selection::Aicore(id)),
            _ => Some(Selection::Remote(id)),
        });
        let own = std::mem::replace(&mut self.folder, folder.clone());
        let session = self.prepare_session(backend, id, title);
        self.folder = own;
        let (mut chat, transport) = session?;
        chat.pending = prompt;
        chat.waiting = true;
        let tab = chat.tab_id;
        self.background.push(Tab {
            page: Page::View(View::Sessions),
            nav_history: Vec::new(),
            nav_pos: 0,
            bot: None,
            terminal: Default::default(),
            chatting: true,
            chat,
            transport: Some(transport),
            folder,
            selected,
            draft: String::new(),
            attachments: Vec::new(),
        });
        Ok(tab)
    }

    fn remote_tab(&self, name: &str) -> Option<u64> {
        let mut chats = self.open_chats().map(|(chat, _)| chat);
        chats.find(|chat| !chat.is_cloud() && (chat.id.as_deref() == Some(name) || chat.remote_name() == name)).map(|chat| chat.tab_id)
    }

    pub(super) fn remote_request(&mut self, args: &[String]) -> Result<Reply, String> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let open = |app: &Self, name: &str| {
            app.remote_tab(name)
                .ok_or_else(|| format!("No open session is named {name}. Run revin-remote list. A closed one opens with ask."))
        };
        match args[..] {
            ["list"] => Ok(Reply::Text(self.remote_list())),
            ["new", project, task] if !task.trim().is_empty() => {
                let folder = self.remote_folder(project)?;
                let backend = if self.aicore_mode { Backend::Aicore } else { Backend::Local };
                let tab = self.remote_open(backend, None, folder, short(task.trim(), 64), task.to_owned())?;
                Ok(Reply::After(tab))
            }
            ["ask", name, message] if !message.trim().is_empty() => {
                let Some(tab) = self.remote_tab(name) else {
                    let entry = self.remote_entries().into_iter().find(|entry| {
                        matches!(&entry.sel, Selection::Remote(id) | Selection::Aicore(id) if id == name)
                    });
                    let entry = entry.ok_or_else(|| format!("There is no session named {name}. Run revin-remote list."))?;
                    if !entry.cwd.is_dir() {
                        return Err(format!("Its folder {} is not there any more.", entry.cwd.display()));
                    }
                    let backend = if matches!(entry.sel, Selection::Aicore(_)) { Backend::Aicore } else { Backend::Local };
                    let id = Some(name.to_owned());
                    return Ok(Reply::After(self.remote_open(backend, id, entry.cwd, entry.title, message.to_owned())?));
                };
                if let Some(at) = self.background.iter().position(|other| other.chat.tab_id == tab && other.chat.asleep) {
                    let mut sleeper = self.background.remove(at);
                    sleeper.transport = self.wake(&mut sleeper.chat, &sleeper.folder);
                    let awake = sleeper.transport.is_some();
                    if awake {
                        sleeper.chat.pending = message.to_owned();
                        sleeper.chat.waiting = true;
                    }
                    self.background.insert(at, sleeper);
                    return if awake { Ok(Reply::After(tab)) } else { Err(std::mem::take(&mut self.notice)) };
                }
                let (chat, transport) = self.remote_parts(tab).ok_or("The session was closed.")?;
                let transport = transport.as_ref().ok_or("This session lost its connection. Reconnect it in Revin.")?;
                if !chat.permissions.is_empty() {
                    return Ok(Reply::Text(chat.remote_answer()));
                }
                if chat.connected && !chat.waiting {
                    let request = chat.prompt(message.to_owned(), &[]);
                    transport.send(request);
                } else {
                    chat.queue.push_back(FollowUp { text: message.to_owned(), files: Vec::new() });
                }
                Ok(Reply::After(tab))
            }
            ["wait", name] => open(self, name).map(Reply::After),
            ["read", name] => {
                let tab = open(self, name)?;
                let chat = self.remote_chat(tab).ok_or("The session was closed.")?;
                Ok(Reply::Text(chat.remote_transcript()))
            }
            ["answer", name, number] => {
                let tab = open(self, name)?;
                let (chat, transport) = self.remote_parts(tab).ok_or("The session was closed.")?;
                let request = chat.permissions.first().ok_or("This session does not ask anything now.")?;
                if requests::is_question(request) {
                    return Err("This form can only be filled in at the computer.".into());
                }
                let choices = Chat::remote_choices(request);
                let choice = number.parse::<usize>().ok().and_then(|number| choices.get(number.checked_sub(1)?));
                let choice = choice.ok_or_else(|| format!("Give a number from 1 to {}.", choices.len()))?.0.to_owned();
                let reply = chat.answer(Some(&choice));
                transport.as_ref().ok_or("This session lost its connection.")?.send(reply);
                Ok(Reply::After(tab))
            }
            ["stop", name] => {
                let tab = open(self, name)?;
                let (chat, transport) = self.remote_parts(tab).ok_or("The session was closed.")?;
                chat.pause_queue();
                while !chat.permissions.is_empty() {
                    let reply = chat.answer(None);
                    if let Some(transport) = transport {
                        transport.send(reply);
                    }
                }
                if chat.waiting && let Some(transport) = transport {
                    chat.stopped = true;
                    transport.send(json!({ "method": "session/cancel", "params": { "sessionId": chat.id } }));
                }
                Ok(Reply::Text(format!("[{name}] Stopped.")))
            }
            _ => Err("That is not a command. Run revin-remote help.".into()),
        }
    }

    pub(crate) fn remote_settings(&mut self, ui: &mut Ui) {
        let before = self.prefs.desktop.remote.clone();
        let settings = &mut self.prefs.desktop.remote;
        app_settings::switch(
            ui,
            "Use Revin from your phone",
            "A Devin Cloud session on your phone can list your projects, start sessions here and pass messages on",
            &mut settings.on,
        );
        if settings.on {
            app_settings::switch(
                ui,
                "Connect without asking here",
                "Accept when a session you started on your phone asks for this computer. It can then run commands here, with the permissions you set in that session",
                &mut settings.connect,
            );
            let slot = desktop::settings_row(ui, "Write this on your phone", HELLO, 64.);
            if ui.place(slot, Button::new(RichText::new("Copy").size(13.))).clicked() {
                ui.ctx().copy_text(HELLO.into());
            }
            let remote = &self.desktop.remote;
            let report = remote.watcher.as_ref().map(|watcher| watcher.report.lock().unwrap().clone());
            let (text, ink) = match (&remote.error[..], report) {
                ("", Some(report)) if !report.is_empty() => (report, theme::sub()),
                ("", _) => ("Ready while Revin is open and this computer is awake.".to_owned(), theme::sub()),
                (error, _) => (error.to_owned(), theme::amber()),
            };
            ui.add(Label::new(RichText::new(text).size(12.5).color(ink)).wrap());
        }
        if self.prefs.desktop.remote != before {
            self.desktop.remote.error.clear();
            if !self.prefs.desktop.remote.on {
                self.desktop.remote.door = None;
                remove_command();
            }
            self.save_prefs();
        }
    }
}

pub(super) enum Reply {
    Text(String),
    /// Once this tab is done.
    After(u64),
}

/// Looks for Cloud sessions from the user's phone that ask for this computer.
struct Watcher {
    running: Arc<AtomicBool>,
    report: Arc<Mutex<String>>,
}

impl Watcher {
    fn start(ctx: Context, org: String) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let report = Arc::new(Mutex::new(String::new()));
        let (alive, tell) = (running.clone(), report.clone());
        thread::spawn(move || {
            while alive.load(Ordering::Relaxed) {
                let transport = Transport::connect_cloud(ctx.clone(), org.clone());
                watch(&transport, &alive, &tell);
                for _ in 0..60 {
                    if alive.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(500));
                    }
                }
            }
        });
        Self { running, report }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

/// Connections last as long as this. They end with Revin.
struct Hands(Vec<Child>);

impl Drop for Hands {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
        }
    }
}

const LOOK_EVERY: Duration = Duration::from_secs(12);
const FIRST_ID: u64 = 100;

fn watch(transport: &Transport, alive: &AtomicBool, report: &Mutex<String>) {
    let mut hands = Hands(Vec::new());
    let mut asked = Asked::default();
    let (mut ready, mut next, mut looked) = (false, FIRST_ID, None::<Instant>);
    while alive.load(Ordering::Relaxed) {
        match transport.events.recv_timeout(Duration::from_millis(500)) {
            Ok(Ok(event)) => {
                if event["method"] == "_revin/reconnecting" {
                    ready = false;
                    asked.followed.clear();
                    looked = None;
                } else if event.get("method").is_some() && event.get("id").is_some() {
                    transport.send(json!({"id":event["id"],"error":{"code":-32601,"message":"Unsupported client request"}}));
                    continue;
                } else if event["id"] == 1 && event["result"]["protocolVersion"] == 2 {
                    ready = true;
                }
                asked.take(&event);
                for session in asked.fresh(&event, chrono::Utc::now().timestamp()) {
                    next += 1;
                    let params = json!({ "sessionId": session, "cwd": "/", "mcpServers": [], "replayFrom": {"type":"start"} });
                    transport.send(json!({ "id": next, "method": "session/resume", "params": params }));
                }
            }
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if ready && looked.is_none_or(|at| at.elapsed() > LOOK_EVERY) {
            looked = Some(Instant::now());
            next += 1;
            transport.send(json!({ "id": next, "method": "session/list", "params": {} }));
        }
        hands.0.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        for code in asked.due(chrono::Utc::now().timestamp()) {
            let mut cmd = devin_cmd();
            cmd.args(["connect", "--process-model", "in-process", &code]).current_dir(platform::home());
            let child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            *report.lock().unwrap() = match child {
                Ok(child) => {
                    hands.0.push(child);
                    platform::notify("Your phone is connected", "A Devin session can now use this computer", false);
                    format!("Connected to your phone at {}.", Local::now().format("%H:%M"))
                }
                Err(error) => format!("Could not connect to your phone: {error}"),
            };
        }
    }
}

struct Ask {
    code: String,
    session: String,
    expires: i64,
    since: Instant,
}

/// What is known about Cloud sessions that ask for a computer.
#[derive(Default)]
struct Asked {
    /// Sessions that are followed, and those with a message from the user's phone.
    followed: HashSet<String>,
    phones: HashSet<String>,
    open: HashMap<String, Ask>,
    done: HashSet<String>,
}

fn seconds(time: &Value) -> Option<i64> {
    let time = chrono::DateTime::parse_from_rfc3339(time.as_str()?).ok()?;
    Some(time.timestamp())
}

impl Asked {
    /// Sessions of a list that changed lately and are not followed yet.
    fn fresh(&mut self, event: &Value, now: i64) -> Vec<String> {
        let mut fresh = Vec::new();
        for session in event["result"]["sessions"].as_array().into_iter().flatten() {
            let changed = seconds(&session["updatedAt"]).or_else(|| seconds(&session["_meta"]["cognition.ai/createdAt"]));
            let Some(id) = session["sessionId"].as_str() else { continue };
            if changed.is_some_and(|at| now - at < 600) && fresh.len() < 4 && self.followed.insert(id.to_owned()) {
                fresh.push(id.to_owned());
            }
        }
        fresh
    }

    fn take(&mut self, event: &Value) {
        let (update, session) = (&event["params"]["update"], event["params"]["sessionId"].as_str());
        let (Some(session), meta) = (session, &update["_meta"]) else { return };
        let origin = meta["cognition.ai/sender"]["origin"].as_str().unwrap_or_default();
        if matches!(update["sessionUpdate"].as_str(), Some("user_message_chunk" | "user_message")) && matches!(origin, "android" | "ios" | "mobile") {
            self.phones.insert(session.to_owned());
        }
        let Some(request) = meta["cognition.ai/requestId"].as_str() else { return };
        if meta["cognition.ai/localAccessState"].is_string() {
            // Connected by another app, declined or expired.
            self.open.remove(request);
            self.done.insert(request.to_owned());
        } else if let Some(code) = meta["cognition.ai/pairingCode"].as_str()
            && let Some(expires) = seconds(&meta["cognition.ai/pairingCodeExpiresAt"])
            && code.bytes().all(|b| b.is_ascii_alphanumeric())
            && !self.done.contains(request)
        {
            self.open.entry(request.to_owned()).or_insert_with(|| Ask {
                code: code.to_owned(),
                session: session.to_owned(),
                expires,
                since: Instant::now(),
            });
        }
    }

    /// Codes to use now. A moment passes first, because an old session tells its whole story.
    fn due(&mut self, now: i64) -> Vec<String> {
        let ready: Vec<String> = self
            .open
            .iter()
            .filter(|(_, ask)| ask.since.elapsed() > Duration::from_secs(2) && self.phones.contains(&ask.session))
            .map(|(request, _)| request.clone())
            .collect();
        let asks = ready.into_iter().filter_map(|request| {
            let ask = self.open.remove(&request)?;
            self.done.insert(request);
            (ask.expires > now).then_some(ask.code)
        });
        asks.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wind_back(asked: &mut Asked) {
        for ask in asked.open.values_mut() {
            ask.since -= Duration::from_secs(5);
        }
    }

    #[test]
    fn only_a_session_from_the_phone_gets_this_computer_once() {
        let message = |session: &str, origin: &str| {
            json!({"params":{"sessionId":session,"update":{"sessionUpdate":"user_message_chunk",
                "_meta":{"cognition.ai/sender":{"origin":origin}}}}})
        };
        let ask = |session: &str, request: &str, code: &str| {
            json!({"params":{"sessionId":session,"update":{"sessionUpdate":"tool_call","_meta":{
                "cognition.ai/requestId":request,"cognition.ai/pairingCode":code,
                "cognition.ai/pairingCodeExpiresAt":"2026-12-23T11:55:28.299846Z"}}}})
        };
        let state = |session: &str, request: &str| {
            json!({"params":{"sessionId":session,"update":{"sessionUpdate":"tool_call_update","_meta":{
                "cognition.ai/requestId":request,"cognition.ai/localAccessState":"connected"}}}})
        };
        let before = seconds(&json!("2026-12-23T11:50:00Z")).unwrap();
        let mut asked = Asked::default();
        asked.take(&message("phone", "android"));
        asked.take(&message("web", "webapp"));
        asked.take(&ask("phone", "r1", "CODE1"));
        asked.take(&ask("web", "r2", "CODE2"));
        asked.take(&ask("phone", "r3", "CODE3"));
        asked.take(&state("phone", "r3"));
        asked.take(&ask("phone", "r4", "--public x"));
        assert!(asked.due(before).is_empty(), "too early");
        wind_back(&mut asked);
        assert_eq!(asked.due(before), ["CODE1"]);
        asked.take(&ask("phone", "r1", "CODE1"));
        asked.take(&ask("phone", "r5", "CODE5"));
        wind_back(&mut asked);
        assert!(asked.due(before + 3600).is_empty(), "used or expired");
    }

    #[test]
    fn lately_changed_sessions_are_followed_once() {
        let list = json!({"result":{"sessions":[
            {"sessionId":"new","updatedAt":"2026-12-23T11:49:00Z"},
            {"sessionId":"old","updatedAt":"2026-12-22T11:49:00Z"}]}});
        let now = seconds(&json!("2026-12-23T11:50:00Z")).unwrap();
        let mut asked = Asked::default();
        assert_eq!(asked.fresh(&list, now), ["new"]);
        assert!(asked.fresh(&list, now).is_empty());
    }

    #[test]
    fn a_session_tells_the_phone_its_answer_or_what_it_needs() {
        let mut chat = Chat::new(Backend::Local, Some("calm-otter".into()), "Fix".into());
        chat.waiting = false;
        for item in [
            ChatItem::Assistant("old".into()),
            ChatItem::User("go".into()),
            ChatItem::Assistant("First.".into()),
            ChatItem::Assistant("Done.".into()),
        ] {
            chat.items.push(item);
        }
        assert!(!chat.remote_busy());
        assert_eq!(chat.remote_answer(), "[calm-otter] Fix\n\nFirst.\n\nDone.");
        chat.waiting = true;
        assert!(chat.remote_busy());
        chat.permissions.push(json!({"id":7,"method":"session/request_permission","params":{
            "toolCall":{"title":"Run rm x","rawInput":{"command":"rm x"}},
            "options":[{"optionId":"a","name":"Allow once"},{"optionId":"b","name":"Reject"}]}}));
        assert!(!chat.remote_busy());
        let text = chat.remote_answer();
        assert!(text.contains("rm x") && text.contains("  2. Reject") && text.contains("answer calm-otter"), "{text}");
        chat.handle_update(&json!({"sessionUpdate":"tool_call","toolCallId":"t","title":"Run curl","rawInput":{"command":"curl x"}}));
        chat.permissions[0]["params"]["toolCall"] = json!({"toolCallId":"t"});
        let text = chat.remote_answer();
        assert!(text.contains("Run curl") && text.contains("curl x"), "{text}");
        assert!(tail(&"ế".repeat(20_000)).len() < MAX_ANSWER + 40);
    }

    #[test]
    fn only_the_right_secret_opens_the_door() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel::<Request>();
        thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let _ = serve(stream.unwrap(), "right", &tx, &Context::default());
            }
        });
        thread::spawn(move || {
            let request = rx.recv().unwrap();
            request.answer.send(request.args.join("+")).unwrap();
        });
        let ask = |secret: &str| {
            let mut stream = TcpStream::connect(address).unwrap();
            writeln!(stream, "{}", json!({"secret":secret,"args":["ask","a\nb"]})).unwrap();
            let mut text = String::new();
            let _ = stream.read_to_string(&mut text);
            text
        };
        assert_eq!(ask("wrong"), "");
        assert_eq!(ask("right"), "ask+a\nb");
    }
}
