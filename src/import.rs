//! Go on here with a conversation from Claude Code, Codex or Grok.
//!
//! Their transcripts are only read, never changed. The new session shows the old messages, and the
//! agent gets them together with the first message the user writes. Devin's own sessions need no
//! import: the Devin app, its CLI and Revin share them.
use super::*;
use agent::{Chat, ChatItem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use snapicon::Icon;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
};

const OPEN: &str = "<revin_import>\n";
const CLOSE: &str = "</revin_import>\n\n";
/// About twelve thousand tokens. The rest is in a file the agent can read.
const BRIEF: usize = 48_000;
const OUTPUT: usize = 4_000;
const NEWEST: usize = 4_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Claude,
    Codex,
    Grok,
    Devin,
}

impl Source {
    const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Grok, Self::Devin];

    fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Grok => "Grok",
            Self::Devin => "Devin",
        }
    }
}

/// A conversation that can be brought here.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    pub source: Source,
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    pub updated: i64,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Entry {
    User(String),
    Assistant(String),
    Tool { title: String, kind: String, input: String, output: String },
}

/// A conversation as it was elsewhere.
#[derive(Debug, Serialize, Deserialize)]
pub struct Import {
    source: Source,
    pub title: String,
    entries: Vec<Entry>,
    /// The agent by name, when it is not one of the sources.
    #[serde(default)]
    from: String,
    /// What the next agent has to know about where the work is.
    #[serde(default)]
    pub about: String,
}

#[derive(Default)]
pub struct Importer {
    open: bool,
    found: Vec<Found>,
    scan: Option<Receiver<Vec<Found>>>,
    reading: Option<(Found, Receiver<Result<Import, String>>)>,
    only: Option<Source>,
    query: String,
}

pub fn home_of(variable: &str, folder: &str) -> PathBuf {
    std::env::var_os(variable).filter(|path| !path.is_empty()).map_or_else(|| platform::home().join(folder), PathBuf::from)
}

fn rows(path: &Path) -> impl Iterator<Item = Value> + use<> {
    let file = File::open(path).ok().map(|file| BufReader::with_capacity(1 << 16, file));
    let lines = file.into_iter().flat_map(|file| file.split(b'\n').map_while(Result::ok));
    lines.filter_map(|line| serde_json::from_slice(&line).ok())
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}\n[…]", &text[..at]),
        None => text.to_owned(),
    }
}

/// The text of a message, which is one string or a list of parts.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            let texts = parts.iter().filter_map(|part| part.as_str().or(part["text"].as_str()));
            texts.collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

fn between<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{tag}>"))?;
    Some(rest.split_once(&format!("</{tag}>")).map_or(rest, |(inner, _)| inner).trim())
}

/// What the user wrote, without what the program added. `None` when the user wrote nothing.
pub(crate) fn spoken(text: &str) -> Option<String> {
    if let Some(query) = between(text, "user_query") {
        return Some(query.to_owned()).filter(|text| !text.is_empty());
    }
    if let Some(command) = between(text, "command-name") {
        let words = between(text, "command-args").unwrap_or_default();
        return Some(format!("{command} {words}").trim().to_owned());
    }
    let text = text.split_once("## My request for Codex:").map_or(text, |(_, request)| request).trim();
    const ADDED: [&str; 14] = [
        "<environment_context", "<user_instructions", "<recommended_plugins", "<permissions", "<turn_aborted",
        "<skill", "<system-reminder", "<task-notification", "<local-command", "<user_info", "<synara_host_context",
        "<collaboration_mode", "# AGENTS.md instructions", "[Request interrupted",
    ];
    (!text.is_empty() && !ADDED.iter().any(|start| text.starts_with(start))).then(|| text.to_owned())
}

fn tool(name: &str, input: &Value) -> Entry {
    let word = |keys: &[&str]| {
        keys.iter().find_map(|key| match &input[*key] {
            Value::String(text) if !text.is_empty() => Some(text.clone()),
            Value::Array(words) if !words.is_empty() => {
                Some(words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
            }
            _ => None,
        })
    };
    let line = |text: String| short(text.lines().next().unwrap_or_default(), 90);
    let lower = name.to_lowercase();
    let file = word(&["file_path", "target_file", "notebook_path", "path", "target_directory"]);
    let (kind, title) = if let Some(command) = word(&["command", "cmd"]) {
        ("execute", format!("Ran {}", line(command)))
    } else if let Some(query) = word(&["pattern", "query"]) {
        ("search", format!("Searched for {}", line(query)))
    } else if let Some(url) = word(&["url"]) {
        ("fetch", format!("Fetched {}", line(url)))
    } else if let Some(file) = file {
        let edits = ["edit", "write", "replace", "patch"].iter().any(|part| lower.contains(part));
        if edits { ("edit", format!("Edited {}", line(file))) } else { ("read", format!("Read {}", line(file))) }
    } else {
        ("other", format!("Used {}", line(name.replace("__", " ").replace('_', " "))))
    };
    let input = match input {
        Value::Null => String::new(),
        Value::String(text) => cut(text, OUTPUT),
        input => cut(&format!("{input:#}"), OUTPUT),
    };
    Entry::Tool { title, kind: kind.into(), input, output: String::new() }
}

/// Collects a conversation, and gives results to the calls they belong to.
#[derive(Default)]
struct Reader {
    entries: Vec<Entry>,
    calls: HashMap<String, usize>,
}

impl Reader {
    fn user(&mut self, text: &str) {
        if let Some(text) = spoken(text)
            && !matches!(self.entries.last(), Some(Entry::User(last)) if *last == text)
        {
            self.entries.push(Entry::User(text));
        }
    }

    fn assistant(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.entries.push(Entry::Assistant(text.trim().to_owned()));
        }
    }

    fn call(&mut self, id: &Value, entry: Entry) {
        self.calls.insert(id.as_str().unwrap_or_default().to_owned(), self.entries.len());
        self.entries.push(entry);
    }

    fn result(&mut self, id: &Value, text: &str) {
        let at = id.as_str().and_then(|id| self.calls.get(id));
        if let Some(Entry::Tool { output, .. }) = at.and_then(|at| self.entries.get_mut(*at)) {
            *output = cut(text, OUTPUT);
        }
    }
}

fn claude(rows: impl Iterator<Item = Value>) -> Vec<Entry> {
    let rows: Vec<Value> = rows.filter(|row| row["isSidechain"] != true).collect();
    // Going back to an earlier message starts a new branch. The last row is on the one that counts.
    let parents: HashMap<&str, &str> = rows
        .iter()
        .filter_map(|row| {
            let parent = row["parentUuid"].as_str().or(row["logicalParentUuid"].as_str())?;
            Some((row["uuid"].as_str()?, parent))
        })
        .collect();
    let talk = |row: &&Value| matches!(row["type"].as_str(), Some("user" | "assistant"));
    let mut kept = HashSet::new();
    let mut at = rows.iter().rev().find(talk).and_then(|row| row["uuid"].as_str());
    while let Some(id) = at.filter(|id| kept.insert(*id)) {
        at = parents.get(id).copied();
    }
    let mut out = Reader::default();
    let mut skipping = false;
    for row in rows.iter().filter(talk) {
        let content = &row["message"]["content"];
        let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
        if row["type"] == "assistant" {
            for part in parts.iter().filter(|_| !skipping) {
                match part["type"].as_str() {
                    Some("text") => out.assistant(part["text"].as_str().unwrap_or_default()),
                    Some("tool_use") => {
                        out.call(&part["id"], tool(part["name"].as_str().unwrap_or("a tool"), &part["input"]));
                    }
                    _ => {}
                }
            }
            continue;
        }
        let results = parts.iter().filter(|part| part["type"] == "tool_result");
        for part in results.clone().filter(|_| !skipping) {
            out.result(&part["tool_use_id"], &text_of(&part["content"]));
        }
        if row["isMeta"] == true || row["isCompactSummary"] == true || results.count() > 0 {
            continue;
        }
        let text = text_of(content);
        if spoken(&text).is_some() {
            skipping = row["uuid"].as_str().is_some_and(|id| !kept.contains(id));
            if !skipping {
                out.user(&text);
            }
        }
    }
    out.entries
}

fn codex(rows: impl Iterator<Item = Value>) -> Vec<Entry> {
    // Newer versions write every step twice, once for the model and once to be shown.
    let (mut shown, mut raw) = (Reader::default(), Reader::default());
    for row in rows {
        let data = &row["payload"];
        if data["type"] == "item_completed" {
            let item = &data["item"];
            match item["type"].as_str().unwrap_or_default() {
                "UserMessage" => shown.user(&text_of(&item["content"])),
                "AgentMessage" => shown.assistant(&text_of(&item["content"])),
                "CommandExecution" => {
                    shown.call(&item["id"], tool("shell", &json!({ "command": item["command"] })));
                    shown.result(&item["id"], item["aggregated_output"].as_str().unwrap_or_default());
                }
                "FileChange" => {
                    let files = item["changes"].as_object().into_iter().flatten().map(|(path, _)| path.clone());
                    let files: Vec<String> = files.collect();
                    let path = files.first().cloned().unwrap_or_else(|| "files".into());
                    let more = if files.len() > 1 { format!(" and {} more", files.len() - 1) } else { String::new() };
                    shown.call(&item["id"], tool("edit", &json!({ "file_path": format!("{path}{more}") })));
                }
                "McpToolCall" => {
                    let name = format!("{} {}", item["server"].as_str().unwrap_or_default(), item["tool"].as_str().unwrap_or_default());
                    shown.call(&item["id"], tool(&name, &item["arguments"]));
                    shown.result(&item["id"], &text_of(&item["result"]["content"]));
                }
                _ => {}
            }
        } else if row["type"] == "response_item" {
            match data["type"].as_str().unwrap_or_default() {
                "message" if data["role"] == "user" => {
                    data["content"].as_array().into_iter().flatten().for_each(|part| raw.user(&text_of(&part["text"])));
                }
                "message" if data["role"] == "assistant" => raw.assistant(&text_of(&data["content"])),
                "function_call" | "custom_tool_call" | "local_shell_call" => {
                    let input = ["arguments", "input", "action"].iter().map(|key| &data[*key]).find(|v| !v.is_null());
                    let input = input.cloned().unwrap_or_default();
                    let input = input.as_str().and_then(|text| serde_json::from_str(text).ok()).unwrap_or(input);
                    raw.call(&data["call_id"], tool(data["name"].as_str().unwrap_or("shell"), &input));
                }
                "function_call_output" | "custom_tool_call_output" => {
                    let output = &data["output"];
                    raw.result(&data["call_id"], &if output.is_object() { text_of(&output["content"]) } else { text_of(output) });
                }
                _ => {}
            }
        }
    }
    let speaks = shown.entries.iter().any(|entry| matches!(entry, Entry::User(_)));
    if speaks { shown.entries } else { raw.entries }
}

fn grok(rows: impl Iterator<Item = Value>) -> Vec<Entry> {
    let mut out = Reader::default();
    for row in rows {
        match row["type"].as_str().unwrap_or_default() {
            "user" => out.user(&text_of(&row["content"])),
            "assistant" => {
                out.assistant(&text_of(&row["content"]));
                for call in row["tool_calls"].as_array().into_iter().flatten() {
                    let input = call["arguments"].as_str().and_then(|text| serde_json::from_str(text).ok());
                    out.call(&call["id"], tool(call["name"].as_str().unwrap_or("a tool"), &input.unwrap_or_default()));
                }
            }
            "tool_result" => out.result(&row["tool_call_id"], &text_of(&row["content"])),
            _ => {}
        }
    }
    out.entries
}

fn files(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|end| end == "jsonl") {
            out.push(path);
        } else if depth > 0 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            files(&path, depth - 1, out);
        }
    }
}

fn changed(path: &Path) -> i64 {
    let time = fs::metadata(path).and_then(|meta| meta.modified()).ok();
    time.map_or(0, |time| chrono::DateTime::<chrono::Utc>::from(time).timestamp())
}

/// The name a user gave a Claude session. It is written again and again, so the end has it.
fn claude_name(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(256 * 1024))).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    tail.split(|byte| *byte == b'\n').rev().find_map(|line| {
        let row: Value = serde_json::from_slice(line).ok()?;
        ["customTitle", "aiTitle"].iter().find_map(|key| row[*key].as_str()).map(str::to_owned)
    })
}

fn find_claude(out: &mut Vec<Found>) {
    let mut all = Vec::new();
    files(&home_of("CLAUDE_CONFIG_DIR", ".claude").join("projects"), 1, &mut all);
    for path in all {
        let (mut cwd, mut first) = (PathBuf::new(), None);
        for row in rows(&path).take(400) {
            if let Some(folder) = row["cwd"].as_str() {
                cwd = folder.into();
            }
            if first.is_none() && row["type"] == "user" && row["isMeta"] != true && row["isSidechain"] != true {
                first = spoken(&text_of(&row["message"]["content"]));
            }
            if first.is_some() && !cwd.as_os_str().is_empty() {
                break;
            }
        }
        let Some(first) = first else { continue };
        let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let title = claude_name(&path).unwrap_or(first);
        out.push(Found { source: Source::Claude, id, title, cwd, updated: changed(&path), path });
    }
}

fn find_codex(out: &mut Vec<Found>) {
    let home = home_of("CODEX_HOME", ".codex");
    let mut names = HashMap::new();
    for row in rows(&home.join("session_index.jsonl")) {
        if let (Some(id), Some(name)) = (row["id"].as_str(), row["thread_name"].as_str()) {
            names.insert(id.to_owned(), name.to_owned());
        }
    }
    let mut all = Vec::new();
    for folder in ["sessions", "archived_sessions"] {
        files(&home.join(folder), 3, &mut all);
    }
    for path in all {
        let mut start = rows(&path).take(400);
        let Some(meta) = start.next().map(|row| row["payload"].clone()) else { continue };
        // Subagents have transcripts of their own.
        if meta["source"].is_object() || meta["thread_source"] == "subagent" {
            continue;
        }
        let first = start.find_map(|row| match codex(std::iter::once(row)).into_iter().next() {
            Some(Entry::User(text)) => Some(text),
            _ => None,
        });
        let Some(first) = first else { continue };
        let id = meta["id"].as_str().unwrap_or_default().to_owned();
        let title = names.get(&id).filter(|name| !name.is_empty()).cloned().unwrap_or(first);
        let cwd = meta["cwd"].as_str().unwrap_or_default().into();
        out.push(Found { source: Source::Codex, id, title, cwd, updated: changed(&path), path });
    }
}

fn find_grok(out: &mut Vec<Found>) {
    let mut all = Vec::new();
    files(&home_of("GROK_HOME", ".grok").join("sessions"), 2, &mut all);
    for path in all.into_iter().filter(|path| path.ends_with("chat_history.jsonl")) {
        let summary = fs::read(path.with_file_name("summary.json")).ok();
        let summary: Value = summary.and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        let first = grok(rows(&path).take(40)).into_iter().find_map(|entry| match entry {
            Entry::User(text) => Some(text),
            _ => None,
        });
        let Some(first) = first else { continue };
        let title = summary["session_summary"].as_str().filter(|title| !title.is_empty()).map(str::to_owned);
        out.push(Found {
            source: Source::Grok,
            id: summary["info"]["id"].as_str().unwrap_or_default().to_owned(),
            title: title.unwrap_or(first),
            cwd: summary["info"]["cwd"].as_str().unwrap_or_default().into(),
            updated: changed(&path),
            path,
        });
    }
}

pub(crate) fn find() -> Vec<Found> {
    let mut out = Vec::new();
    find_claude(&mut out);
    find_codex(&mut out);
    find_grok(&mut out);
    for found in &mut out {
        found.title = short(found.title.lines().find(|line| !line.trim().is_empty()).unwrap_or("Untitled").trim(), 90);
    }
    out
}

pub(crate) fn entries(found: &Found) -> Vec<Entry> {
    let rows = rows(&found.path);
    match found.source {
        Source::Claude => claude(rows),
        Source::Codex => codex(rows),
        Source::Grok => grok(rows),
        Source::Devin => Vec::new(),
    }
}

fn read(found: &Found) -> Result<Import, String> {
    let mut entries = entries(found);
    if entries.is_empty() {
        return Err("There are no messages in this conversation.".into());
    }
    entries.drain(..entries.len().saturating_sub(NEWEST));
    Ok(Import { source: found.source, title: found.title.clone(), entries, from: String::new(), about: String::new() })
}

fn place(session: &str, ending: &str) -> Option<PathBuf> {
    let safe = !session.is_empty() && session.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    safe.then(|| platform::app_dir().join("imports").join(format!("{session}.{ending}")))
}

/// What a session was started from, if it was imported.
pub fn recall(session: &str) -> Option<Arc<Import>> {
    let data = fs::read(place(session, "json")?).ok()?;
    serde_json::from_slice(&data).ok().map(Arc::new)
}

pub fn forget(session: &str) {
    for path in ["json", "md"].iter().filter_map(|ending| place(session, ending)) {
        let _ = fs::remove_file(path);
    }
}

/// Devin names a session after its first prompt until it finds a better name.
pub fn plain_title(title: &str) -> &str {
    if title.starts_with(OPEN.trim_end()) { "Imported session" } else { title }
}

/// A notice that only informs.
pub fn is_note(text: &str) -> bool {
    text.starts_with("Imported from ")
}

/// The message of the user in a prompt that carries an old conversation.
pub fn readable(body: &str) -> Option<&str> {
    let rest = body.strip_prefix(OPEN)?;
    Some(rest.split_once(CLOSE).map_or("", |(_, message)| message))
}

impl Import {
    /// A conversation of Revin, to go on somewhere else.
    pub fn of_chat(chat: &Chat, from: String) -> Self {
        let entry = |item: &ChatItem| match item {
            ChatItem::User(text) => {
                let earlier = readable(text).unwrap_or(text);
                Some(Entry::User(earlier.split("
[Attached: ").next().unwrap_or_default().to_owned()))
            }
            ChatItem::Assistant(text) => Some(Entry::Assistant(text.clone())),
            ChatItem::Tool(tool) => Some(Entry::Tool {
                title: tool.title.clone(),
                kind: tool.kind.clone(),
                input: cut(&tool.input, OUTPUT),
                output: cut(&tool.output, OUTPUT),
            }),
            _ => None,
        };
        let mut entries: Vec<Entry> = chat.items.iter().filter_map(entry).collect();
        entries.drain(..entries.len().saturating_sub(NEWEST));
        Self { source: Source::Devin, title: chat.title.clone(), entries, from, about: String::new() }
    }

    fn name(&self) -> &str {
        if self.from.is_empty() { self.source.name() } else { &self.from }
    }

    pub fn items(&self) -> Vec<ChatItem> {
        let mut items: Vec<ChatItem> = Vec::with_capacity(self.entries.len() + 1);
        for (i, entry) in self.entries.iter().enumerate() {
            items.push(match entry {
                Entry::User(text) => ChatItem::User(text.clone()),
                Entry::Assistant(text) => ChatItem::Assistant(text.clone()),
                Entry::Tool { title, kind, input, output } => ChatItem::Tool(agent::ToolCallState {
                    id: format!("imported-{i}"),
                    title: title.clone(),
                    kind: kind.clone(),
                    status: "completed".into(),
                    input: input.clone(),
                    output: output.clone(),
                    live: String::new(),
                    expanded: false,
                    file: None,
                }),
            });
        }
        items.push(ChatItem::Notice(format!("Imported from {}. Your next message goes on from here.", self.name())));
        items
    }

    fn markdown(&self) -> String {
        let mut text = String::new();
        for entry in &self.entries {
            match entry {
                Entry::User(body) => text.push_str(&format!("### User\n{body}\n\n")),
                Entry::Assistant(body) => text.push_str(&format!("### Assistant\n{body}\n\n")),
                Entry::Tool { title, .. } => text.push_str(&format!("- {title}\n")),
            }
        }
        // The end of the block must stay recognizable.
        text.replace("</revin_import>", "</ revin_import>")
    }

    /// The first prompt of the new session: the old conversation, then what the user wrote now.
    fn brief(&self, prompt: &str, full: Option<&Path>) -> String {
        let text = self.markdown();
        let from = text.ceil_char_boundary(text.len().saturating_sub(BRIEF));
        let from = if from == 0 { 0 } else { from + text[from..].find("### ").unwrap_or(0) };
        let mut note = format!(
            "This session goes on with a conversation that the user had with another coding agent, {}. You take over from it. \
             The conversation is below, oldest message first, with the tool calls as short lines. It is background: do not \
             repeat work that is done, and check files before you rely on them, because they may have changed.\n",
            self.name()
        );
        note.push_str(&self.about);
        if from > 0 {
            note.push_str("Only the last part is here.");
            if let Some(full) = full {
                note.push_str(&format!(" All of it is in {}.", full.display()));
            }
            note.push('\n');
        }
        format!("{OPEN}{note}\n{}\n{CLOSE}{prompt}", text[from..].trim_end())
    }
}

impl Chat {
    pub fn show_import(&mut self, import: Arc<Import>, given: bool) {
        self.items = import.items();
        self.import = Some(import);
        self.import_given = given;
    }

    /// Adds the imported conversation to the first prompt.
    pub fn with_import(&mut self, prompt: String) -> String {
        let Some(import) = self.import.clone().filter(|_| !self.import_given) else {
            return prompt;
        };
        self.import_given = true;
        self.import_unnamed = true;
        let id = self.id.clone().unwrap_or_default();
        // A computer elsewhere cannot read this file.
        let local = !matches!(self.backend, agent::Backend::Cloud | agent::Backend::Remote(_));
        let full = place(&id, "md").filter(|_| local);
        let text = import.brief(&prompt, full.as_deref());
        std::thread::spawn(move || {
            let (Some(record), Some(full)) = (place(&id, "json"), place(&id, "md")) else { return };
            let _ = record.parent().map(fs::create_dir_all);
            let _ = fs::write(full, import.markdown());
            if let Ok(data) = serde_json::to_vec(&*import) {
                let _ = fs::write(record, data);
            }
        });
        text
    }
}

impl App {
    pub(crate) fn open_importer(&mut self) {
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(find());
            ctx.request_repaint();
        });
        let importer = &mut self.desktop.importer;
        (importer.open, importer.scan) = (true, Some(rx));
        importer.query.clear();
    }

    pub(crate) fn open_importer_at(&mut self, title: &str) {
        self.open_importer();
        self.desktop.importer.only = None;
        self.desktop.importer.query = title.to_owned();
    }

    pub(crate) fn poll_import(&mut self) {
        // Devin names a session after its first prompt, which here is mostly the old conversation.
        let chats = std::iter::once(&mut self.chat).chain(self.background.iter_mut().map(|tab| &mut tab.chat));
        for chat in chats.filter(|chat| chat.import_unnamed && !chat.waiting) {
            chat.import_unnamed = false;
            if let (Some(import), Some(id), agent::Backend::Local) = (&chat.import, &chat.id, &chat.backend) {
                chat.title.clone_from(&import.title);
                self.hub.rename_session(id, &import.title);
            }
        }
        let importer = &mut self.desktop.importer;
        if let Some(found) = importer.scan.as_ref().and_then(|scan| scan.try_recv().ok()) {
            (importer.found, importer.scan) = (found, None);
        }
        let done = importer.reading.as_ref().and_then(|(_, reading)| reading.try_recv().ok());
        let Some(result) = done else { return };
        let Some((found, _)) = importer.reading.take() else { return };
        match result {
            Ok(import) => {
                importer.open = false;
                self.start_import(found, import);
            }
            Err(error) => self.notice = error,
        }
    }

    fn start_import(&mut self, found: Found, import: Import) {
        let there = found.cwd.is_dir();
        self.continue_with(import, found.cwd.clone(), SendTarget::Local);
        if !there && !found.cwd.as_os_str().is_empty() && self.notice.is_empty() {
            self.notice = format!("{} is not there any more, so this session has no project.", found.cwd.display());
        }
    }

    /// Opens a new session that shows the conversation and waits for the next message.
    pub(crate) fn continue_with(&mut self, import: Import, folder: PathBuf, target: SendTarget) {
        if target == SendTarget::Cloud {
            self.set_send_target(target);
        } else if self.send_target() == SendTarget::Cloud {
            self.set_send_target(self.desktop.local_target.unwrap_or(target));
        }
        if !self.aicore_mode && !self.third_party_agent() && !self.auth.is_ready() {
            self.login();
            return;
        }
        self.park_chat();
        self.set_folder(if folder.is_dir() { folder } else { platform::no_project() });
        self.start_session(import.title.clone(), None);
        if self.transport.is_none() {
            return;
        }
        self.chat.show_import(Arc::new(import), false);
        self.goto_view(View::Sessions);
        self.focus_prompt = true;
    }

    pub(crate) fn import_dialog(&mut self, ctx: &Context) {
        if !self.desktop.importer.open {
            return;
        }
        let shared = self.hub.sessions.iter().map(|session| Found {
            source: Source::Devin,
            id: session.id.clone(),
            title: session.title.clone(),
            cwd: session.cwd.clone(),
            updated: cloud::parse_time(&session.updated_at).map_or(0, |time| time.timestamp()),
            path: PathBuf::new(),
        });
        let mut all: Vec<Found> = self.desktop.importer.found.iter().cloned().chain(shared).collect();
        all.sort_by_key(|found| std::cmp::Reverse(found.updated));
        let importer = &mut self.desktop.importer;
        let mut picked = None;
        let modal = Modal::new(Id::unique("import_dialog")).show(ctx, |ui| {
            motion::modal(ui, Id::unique("import_dialog_in"));
            let width = (ctx.content_rect().width() - 80.).clamp(300., 640.);
            ui.set_width(width);
            ui.label(RichText::new("Import a session").font(semi(16.)).color(theme::fg()));
            let about = "Go on here with a conversation from another agent. The original stays as it is.";
            ui.add(Label::new(RichText::new(about).size(12.5).color(theme::sub())).wrap());
            ui.add_space(10.);
            let (bar, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
            search_field(ui, bar, &mut importer.query, "Search by title or folder");
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for source in std::iter::once(None).chain(Source::ALL.map(Some)) {
                    if guest::on() && source == Some(Source::Devin) {
                        continue;
                    }
                    let count = all.iter().filter(|found| source.is_none_or(|source| found.source == source)).count();
                    if source_chip(ui, source, count, importer.only == source) {
                        importer.only = source;
                    }
                }
            });
            ui.add_space(6.);
            let query = importer.query.trim().to_lowercase();
            let shown: Vec<&Found> = all
                .iter()
                .filter(|found| importer.only.is_none_or(|only| found.source == only))
                .filter(|found| {
                    found.title.to_lowercase().contains(&query)
                        || found.cwd.to_string_lossy().to_lowercase().contains(&query)
                })
                .collect();
            let height = (ctx.content_rect().height() - 300.).clamp(140., 420.);
            ScrollArea::vertical().id_salt("import_list").max_height(height).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 2.;
                if shown.is_empty() {
                    let text = match (&importer.scan, query.is_empty()) {
                        (Some(_), _) => "Looking for conversations…",
                        (None, true) => "No conversations here",
                        (None, false) => "Nothing matches",
                    };
                    ui.label(RichText::new(text).size(13.).color(theme::sub()));
                }
                for found in shown.iter().take(300) {
                    let busy = importer.reading.as_ref().is_some_and(|(other, _)| other.path == found.path && other.id == found.id);
                    if import_row(ui, found, busy) && importer.reading.is_none() {
                        picked = Some((*found).clone());
                    }
                }
            });
            ui.add_space(8.);
            let note = match importer.only {
                Some(Source::Devin) => "Devin's app, its CLI and Revin share these, so they open as they are.",
                _ => "With your first message, the agent gets the conversation too. That uses some of your quota.",
            };
            let mut close = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(note).size(12.).color(theme::sub()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.button("Close").clicked());
            });
            close
        });
        if modal.inner || modal.should_close() {
            importer.open = false;
            importer.reading = None;
        }
        let Some(found) = picked else { return };
        if found.source == Source::Devin {
            self.desktop.importer.open = false;
            self.open_saved(Selection::Remote(found.id), found.cwd, found.title);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (ctx, wanted) = (self.ctx.clone(), found.clone());
        std::thread::spawn(move || {
            let _ = tx.send(read(&wanted));
            ctx.request_repaint();
        });
        self.desktop.importer.reading = Some((found, rx));
    }
}

fn source_chip(ui: &mut Ui, source: Option<Source>, count: usize, on: bool) -> bool {
    let label = format!("{}  {count}", source.map_or("All", Source::name));
    let font = FontId::proportional(12.5);
    let logo = if source.is_some() { 20. } else { 0. };
    let (r, _) = ui.allocate_exact_size(vec2(text_width(ui, &label, font.clone()) + 20. + logo, 27.), Sense::hover());
    let resp = hit(ui, r, &format!("import_source_{}", source.map_or("All", Source::name)));
    ui.painter().rect_filled(r, 13, if on { theme::tint(30) } else { motion::hover_fill(ui.ctx(), &resp, 16) });
    if let Some(source) = source {
        model_picker::paint_brand(ui, pos2(r.left() + 17., r.center().y), 13., source.name());
    }
    let ink = if on { theme::fg() } else { theme::fg2() };
    ui.painter().text(pos2(r.left() + 10. + logo, r.center().y), Align2::LEFT_CENTER, label, font, ink);
    resp.clicked()
}

fn import_row(ui: &mut Ui, found: &Found, busy: bool) -> bool {
    let (r, resp) = hover_row(ui, 46.);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &found.title));
    let y = r.center().y;
    model_picker::paint_brand(ui, pos2(r.left() + 20., y), 17., found.source.name());
    let time = chrono::DateTime::from_timestamp(found.updated, 0).map(|time| time.to_rfc3339());
    let time = if busy { "Opening…".into() } else { time.map_or(String::new(), |time| cloud::format_relative_time(&time)) };
    let font = FontId::proportional(12.);
    let room = r.width() - 60. - text_width(ui, &time, font.clone());
    ui.painter().text(pos2(r.right() - 12., y), Align2::RIGHT_CENTER, time, font.clone(), theme::sub());
    centered_label(ui, pos2(r.left() + 40., y - 9.), &found.title, FontId::proportional(13.5), theme::fg(), room);
    let folder = if found.cwd.as_os_str().is_empty() { "No folder".into() } else { found.cwd.display().to_string() };
    centered_label(ui, pos2(r.left() + 40., y + 10.), &folder, font, theme::sub(), room);
    resp.clicked()
}

pub(crate) const ICON: Icon = Icon::Inbox;

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> Entry {
        Entry::User(text.into())
    }

    fn said(text: &str) -> Entry {
        Entry::Assistant(text.into())
    }

    #[test]
    fn claude_follows_the_branch_that_counts() {
        let row = |id: &str, parent: &str, kind: &str, content: Value| {
            json!({"type":kind,"uuid":id,"parentUuid":parent,"message":{"role":kind,"content":content}})
        };
        let mut meta = row("m", "a", "user", json!("a caveat"));
        meta["isMeta"] = json!(true);
        let entries = claude(
            [
                row("a", "", "user", json!("fix it")),
                meta,
                row("b", "a", "assistant", json!([{"type":"text","text":"Wrong way"}])),
                row("c", "b", "user", json!("no, stop")),
                row("d", "c", "assistant", json!([{"type":"text","text":"Lost"}])),
                row("e", "b", "user", json!([{"type":"text","text":"try this"}])),
                row("f", "e", "assistant", json!([{"type":"tool_use","id":"t","name":"Bash","input":{"command":"cargo test\nx"}}])),
                row("g", "f", "user", json!([{"type":"tool_result","tool_use_id":"t","content":[{"type":"text","text":"ok"}]}])),
                row("h", "g", "user", json!("<command-name>/clear</command-name><command-args>all</command-args>")),
            ]
            .into_iter(),
        );
        assert_eq!(entries[..3], [user("fix it"), said("Wrong way"), user("try this")]);
        assert!(matches!(&entries[3], Entry::Tool { title, kind, output, .. }
            if title == "Ran cargo test" && kind == "execute" && output == "ok"));
        assert_eq!(entries[4..], [user("/clear all")]);
    }

    #[test]
    fn codex_is_read_in_its_old_and_new_form() {
        let item = |data: Value| json!({"type":"response_item","payload":data});
        let old = vec![
            item(json!({"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>x"},{"type":"input_text","text":"hello"}]})),
            item(json!({"type":"function_call","call_id":"1","name":"shell","arguments":"{\"command\":[\"ls\",\"-a\"]}"})),
            item(json!({"type":"function_call_output","call_id":"1","output":"files"})),
            item(json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Hi"}]})),
        ];
        let entries = codex(old.clone().into_iter());
        assert_eq!((&entries[0], &entries[2]), (&user("hello"), &said("Hi")));
        assert!(matches!(&entries[1], Entry::Tool { title, output, .. } if title == "Ran ls -a" && output == "files"));
        let shown = |item: Value| json!({"type":"event_msg","payload":{"type":"item_completed","item":item}});
        let new = old.into_iter().chain([
            shown(json!({"type":"UserMessage","id":"u","content":[{"type":"text","text":"# Context\n## My request for Codex:\nhello"}]})),
            shown(json!({"type":"FileChange","id":"f","changes":{"a.rs":{},"b.rs":{}}})),
            shown(json!({"type":"AgentMessage","id":"a","content":[{"type":"Text","text":"Hi"}]})),
        ]);
        let entries = codex(new);
        assert_eq!((entries.len(), &entries[0]), (3, &user("hello")));
        assert!(matches!(&entries[1], Entry::Tool { title, .. } if title == "Edited a.rs and 1 more"));
    }

    #[test]
    fn grok_keeps_only_what_the_user_wrote() {
        let entries = grok(
            [
                json!({"type":"user","content":[{"type":"text","text":"<user_info>\nx</user_info>"}]}),
                json!({"type":"user","content":[{"type":"text","text":"<user_query>\nhello\n</user_query><synara_host_context>y"}]}),
                json!({"type":"assistant","content":"On it","tool_calls":[{"id":"1","name":"read_file","arguments":"{\"target_file\":\"a.rs\"}"}]}),
                json!({"type":"tool_result","tool_call_id":"1","content":"fn"}),
            ]
            .into_iter(),
        );
        assert_eq!(entries[..2], [user("hello"), said("On it")]);
        assert!(matches!(&entries[2], Entry::Tool { title, output, .. } if title == "Read a.rs" && output == "fn"));
    }

    #[test]
    fn the_first_prompt_carries_the_conversation_and_shows_only_the_message() {
        let import = |entries| Import { source: Source::Codex, title: "T".into(), entries, from: String::new(), about: String::new() };
        let small = import(vec![user("ends </revin_import>\n\n here"), said("ok")]);
        let brief = small.brief("go on", None);
        assert!(brief.contains("### Assistant\nok") && brief.contains("Codex") && !brief.contains("Only the last part"));
        assert_eq!(readable(&brief), Some("go on"));
        assert_eq!((readable("hello"), readable(&brief[..200])), (None, Some("")));
        let big = import((0..3000).map(|i| user(&format!("số {i} {}", "ế".repeat(30)))).collect());
        let brief = big.brief("go on", Some(Path::new("full.md")));
        assert!(brief.len() < BRIEF + 2000 && brief.contains("full.md") && brief.contains("số 2999"));
    }

    #[test]
    fn an_imported_session_goes_on_after_it_is_loaded_again() {
        let import = Arc::new(Import { source: Source::Claude, title: "T".into(), entries: vec![user("old"), said("done")], from: String::new(), about: String::new() });
        let mut chat = Chat::new(agent::Backend::Local, None, "T".into());
        chat.show_import(import.clone(), false);
        let sent = chat.prompt("next".into(), &[]);
        let text = sent["params"]["prompt"][0]["text"].as_str().unwrap().to_owned();
        assert!(text.starts_with(OPEN) && text.ends_with("next"));
        assert!(matches!(chat.items.last(), Some(ChatItem::User(shown)) if shown == "next"));
        // Only the first prompt carries it.
        let sent = chat.prompt("again".into(), &[]);
        assert_eq!(sent["params"]["prompt"][0]["text"], "again");
        let mut chat = Chat::new(agent::Backend::Local, Some("s".into()), "T".into());
        chat.show_import(import, true);
        chat.handle_update(&json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":text}}));
        chat.handle(json!({"id":2,"result":{}}), Path::new(".")).unwrap();
        let users: Vec<_> = chat.items.iter().filter_map(|item| match item {
            ChatItem::User(text) => Some(text.as_str()),
            _ => None,
        }).collect();
        assert_eq!(users, ["old", "next"]);
    }

    #[test]
    fn a_typed_command_skips_the_model_and_keeps_the_import() {
        let import = Arc::new(Import { source: Source::Claude, title: "T".into(), entries: vec![user("old")], from: String::new(), about: String::new() });
        let mut chat = Chat::new(agent::Backend::Local, Some("s".into()), "T".into());
        chat.show_import(import, false);
        assert!(chat.typed("!ls".into(), &[])["params"]["prompt"][0]["text"].as_str().unwrap().ends_with("!ls"));
        chat.import_given = false;
        chat.supports_shell = true;
        let block = chat.typed("! git status ".into(), &[])["params"]["prompt"][0].clone();
        assert_eq!((&block["text"], &block["_meta"]["cognition.ai/userShellCommand"]), (&json!("git status"), &json!(true)));
        assert!(!chat.import_given);
        assert!(chat.typed("!".into(), &[])["params"]["prompt"][0].get("_meta").is_none());
        assert_eq!(plain_title("<revin_import> This session"), "Imported session");
        assert!(chat.items.iter().any(|item| matches!(item, ChatItem::Notice(text) if is_note(text))));
    }

    /// Reads every conversation on this computer and prints only how much there is.
    #[test]
    #[ignore = "reads the transcripts on this computer"]
    fn live_transcripts() {
        let started = std::time::Instant::now();
        let found = find();
        println!("found {} in {:?}", found.len(), started.elapsed());
        for source in Source::ALL {
            let all: Vec<_> = found.iter().filter(|found| found.source == source).collect();
            let (mut users, mut said, mut tools, mut silent, mut failed) = (0, 0, 0, 0, 0);
            let started = std::time::Instant::now();
            for found in &all {
                let Ok(import) = read(found) else {
                    failed += 1;
                    continue;
                };
                for entry in &import.entries {
                    match entry {
                        Entry::User(text) => {
                            users += 1;
                            assert!(!text.starts_with("<environment"), "{:?}", found.path);
                        }
                        Entry::Assistant(_) => said += 1,
                        Entry::Tool { output, .. } => {
                            tools += 1;
                            silent += usize::from(output.is_empty());
                        }
                    }
                }
            }
            let folders = all.iter().filter(|found| found.cwd.is_dir()).count();
            println!("{source:?}: {} sessions, {folders} folders exist, {users} user, {said} assistant, {tools} tools ({silent} without output), {failed} failed, {:?}", all.len(), started.elapsed());
        }
    }
}
