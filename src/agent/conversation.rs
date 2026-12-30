use super::config::SessionConfig;
use serde_json::{Value, json};
use std::{collections::HashMap, io, path::Path};

#[derive(Default, Clone, Debug)]
pub struct ToolCallState {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub input: String,
    pub output: String,
    /// Raw terminal output, streamed while a command runs.
    pub live: String,
    pub expanded: bool,
    pub file: Option<ToolFile>,
}

#[derive(Clone, Debug)]
pub struct ToolFile {
    pub path: String,
    pub counts: Option<(usize, usize)>,
}

/// Starts the list of folders for an agent that cannot take them with the session.
const FOLDERS: &str = "\n\nThis session also works in these folders. Use whole paths for them:\n";

const LIVE_LIMIT: usize = 64 * 1024;

/// What a terminal would show: no escape sequences, and progress lines overwrite themselves.
fn terminal_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut line = 0;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => {
                while chars.next_if_eq(&'\r').is_some() {}
                if chars.peek().is_some_and(|c| *c != '\n') {
                    out.truncate(line);
                }
            }
            '\x08' => {
                if out.len() > line {
                    out.pop();
                }
            }
            '\n' => {
                out.push(c);
                line = out.len();
            }
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

impl ToolCallState {
    pub fn running(&self) -> bool {
        !matches!(self.status.as_str(), "completed" | "failed")
    }

    /// A command that is running and has printed something.
    pub fn streaming(&self) -> bool {
        self.running()
            && !self.output.is_empty()
            && (self.kind == "execute" || !self.live.is_empty())
    }

    fn update_output(&mut self, update: &Value) {
        let mut files = Vec::new();
        let output = extract_tool_content(update, &mut files, self.kind == "execute");
        if let Some(data) = update["_meta"]["terminal_output"]["data"].as_str() {
            self.live.push_str(data);
            if self.live.len() > LIVE_LIMIT {
                let cut = self.live.ceil_char_boundary(self.live.len() - LIVE_LIMIT);
                self.live.drain(..cut);
            }
            self.output = terminal_text(&self.live);
        } else if !output.is_empty() && self.live.is_empty() {
            self.output = output;
        }
        // A status-only update must retain the previous edit and its counts.
        if !files.is_empty() {
            self.file = if files.len() == 1 { files.pop() } else { None };
        } else if let Some(locations) = update["locations"].as_array() {
            let path = match locations.as_slice() {
                [location] => location["path"].as_str(),
                _ => None,
            };
            if self.file.as_ref().map(|file| file.path.as_str()) != path {
                self.file = path.map(|path| ToolFile {
                    path: path.into(),
                    counts: None,
                });
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum ChatItem {
    User(String),
    Assistant(String),
    Thought { text: String, expanded: bool },
    Tool(ToolCallState),
    Notice(String),
    Image(std::sync::Arc<crate::pictures::Picture>),
}

#[derive(Clone, Debug)]
pub struct PlanStep {
    pub content: String,
    pub status: String,
}

#[derive(Clone, Debug, Default)]
pub struct UsageStats {
    pub used: u64,
    pub size: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub total_credits: f64,
    pub total_acus: f64,
}

#[derive(Clone, Debug)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub hint: String,
    pub is_skill: bool,
    pub display_name: String,
    pub namespace: String,
    pub source_path: String,
    pub aliases: Vec<String>,
    pub icon: String,
}

pub fn parse_available_commands(cmds: &[Value]) -> Vec<SlashCommand> {
    let mut seen = std::collections::HashSet::new();
    cmds.iter()
        .filter_map(|c| {
            let name = c["name"].as_str().filter(|n| !n.is_empty())?.to_string();
            if !seen.insert(name.clone()) {
                return None;
            }
            let meta = &c["_meta"];
            let is_skill = meta["cognition.ai/category"].as_str() == Some("Skills");
            let aliases = meta["cognition.ai/aliases"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Some(SlashCommand {
                name,
                description: c["description"].as_str().unwrap_or_default().to_string(),
                hint: c["input"]["hint"].as_str().unwrap_or_default().to_string(),
                is_skill,
                display_name: meta["cognition.ai/displayName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                namespace: meta["cognition.ai/namespace"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                source_path: meta["cognition.ai/sourcePath"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                aliases,
                icon: meta["cognition.ai/icon"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

#[derive(Clone, Default)]
pub enum Backend {
    #[default]
    Local,
    Cloud,
    Aicore,
    Acp {
        name: String,
        cmd: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    Remote(crate::workspaces::Remote),
    Analysis(crate::analysis::Profile),
}

/// A way to sign in to a third-party agent.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Arguments and environment for signing in inside a terminal.
    pub terminal: Option<(Vec<String>, Vec<(String, String)>)>,
    /// Environment variables the agent expects instead.
    pub variables: Vec<String>,
}

impl AuthMethod {
    fn parse(v: &Value) -> Option<Self> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let id = v["id"].as_str()?.to_owned();
        let terminal = (v["type"] == "terminal").then(|| {
            let args = v["args"].as_array().into_iter().flatten();
            let env = v["env"].as_object().into_iter().flatten();
            (
                args.map(text).collect(),
                env.map(|(k, v)| (k.clone(), text(v))).collect(),
            )
        });
        let vars = v["vars"].as_array().into_iter().flatten();
        Some(Self {
            name: v["name"].as_str().unwrap_or(&id).to_owned(),
            description: text(&v["description"]),
            variables: vars.map(|v| text(&v["name"])).collect(),
            terminal,
            id,
        })
    }
}

#[derive(Default)]
pub struct Chat {
    pub auth_methods: Vec<AuthMethod>,
    pub auth_needed: bool,
    /// The agent lists modes the older way, which are set with `session/set_mode`.
    plain_modes: bool,
    pub backend: Backend,
    pub model_source: Option<crate::byom::ModelSource>,
    pub tab_id: u64,
    pub inline_edit: Option<crate::editor::InlineEdit>,
    /// A cloud bot has no session ID until its first message starts a session.
    pub draft_bot: Option<String>,
    pub parent: Option<u64>,
    pub queue: std::collections::VecDeque<crate::sessions::FollowUp>,
    /// The next queued prompt waits for its files.
    pub loading_next: bool,
    /// Unlike a turn's stop flag, this survives unrelated text and voice prompts.
    pub queue_paused: bool,
    pub queue_manager: Option<crate::sessions::QueueManager>,
    pub servers: Vec<Value>,
    /// Folders the session works in besides its working directory.
    pub folders: Vec<std::path::PathBuf>,
    /// The agent takes them with the session. Others are told in the first message.
    takes_folders: bool,
    told_folders: bool,
    pub id: Option<String>,
    pub title: String,
    pub web_url: String,
    pub reconnecting: Option<String>,
    /// The conversation from another agent that this session goes on with.
    pub import: Option<std::sync::Arc<crate::import::Import>>,
    /// The agent has got it.
    pub import_given: bool,
    /// The session still needs the name of the conversation.
    pub import_unnamed: bool,
    /// Messages in the language of the user, by their place.
    pub translations: HashMap<usize, crate::translate::Translation>,
    /// Its agent was stopped to save memory. It starts again when the session is opened.
    pub asleep: bool,
    pub items: Vec<ChatItem>,
    /// When a message came, in milliseconds, by its place in `items`.
    pub times: HashMap<usize, i64>,
    /// The message the last text belongs to. Devin sends several in a row.
    message: Option<String>,
    /// ACP v2 message updates replace text by ID, even after a tool or another message.
    cloud_messages: HashMap<(String, String), usize>,
    pub transcript_layout: crate::chat::TranscriptLayout,
    pub plan: Vec<PlanStep>,
    pub usage: UsageStats,
    pub commands: Vec<SlashCommand>,
    pub permissions: Vec<Value>,
    pub form: Option<crate::requests::Form>,
    /// The command in the permission card, once it was edited: request and text.
    pub edited_command: Option<(Value, String)>,
    pub supports_undo: bool,
    pub undo: Option<crate::requests::Undo>,
    pub undone: Option<crate::requests::Undone>,
    pub copying: Option<crate::duplicate::Request>,
    pub copied: Option<Result<crate::duplicate::Ready, String>>,
    /// Subagents that are running now.
    pub subagents: Vec<crate::mascot::Helper>,
    /// The row of each subagent, and the calls it already lists.
    pub(super) agent_rows: HashMap<String, String>,
    pub(super) agent_steps: std::collections::HashSet<String>,
    pub waiting: bool,
    pub connected: bool,
    pub supports_images: bool,
    /// Takes a message while it works, and acts on it at its next step.
    pub supports_steering: bool,
    /// It runs a command of the user without asking a model.
    pub supports_shell: bool,
    pub pending: String,
    pub pending_attachments: Vec<crate::attachments::Attachment>,
    pub desired_mode: String,
    pub desired_model: String,
    pub cloud_platform: super::CloudPlatform,
    platform_request: Option<u64>,
    pub desired_thought: String,
    pub desired_speed: String,
    pub config: SessionConfig,
    pub stopped: bool,
    next_prompt_id: u64,
    active_prompt_id: Option<u64>,
    // ACP v2 synchronizes foreground state before session/resume returns.
    cloud_active: bool,
    pending_user_echo: Option<String>,
}

fn tool_diff(item: &Value, budget: &mut usize) -> (ToolFile, String) {
    let path = item["path"].as_str().unwrap_or("file");
    let old_s = item["oldText"].as_str().unwrap_or_default();
    let new_s = item["newText"].as_str().unwrap_or_default();
    let mut text = format!("diff {path}\n");
    let bytes = old_s.len() + new_s.len();
    let counts = if bytes <= *budget {
        *budget -= bytes;
        let diff = similar::TextDiff::configure()
            .timeout(std::time::Duration::from_millis(5))
            .diff_lines(old_s, new_s);
        let mut added = 0;
        let mut removed = 0;
        for change in diff.iter_all_changes() {
            match change.tag() {
                similar::ChangeTag::Equal => continue,
                similar::ChangeTag::Insert => added += 1,
                similar::ChangeTag::Delete => removed += 1,
            }
            if added + removed <= 120 {
                text.push(if change.tag() == similar::ChangeTag::Insert {
                    '+'
                } else {
                    '-'
                });
                text.push_str(&change.to_string());
            } else if added + removed == 121 {
                text.push_str("[truncated]\n");
            }
        }
        Some((added, removed))
    } else {
        for (prefix, source) in [('-', old_s), ('+', new_s)] {
            for line in source.lines().take(60) {
                text.push(prefix);
                text.push_str(line);
                text.push('\n');
            }
        }
        None
    };
    (
        ToolFile {
            path: path.into(),
            counts,
        },
        text,
    )
}

fn extract_tool_content(val: &Value, files: &mut Vec<ToolFile>, keep_end: bool) -> String {
    let mut parts = Vec::new();
    // ACP events are processed on the UI thread. Bound work across the entire event.
    let mut diff_budget = 64 * 1024;
    if let Some(arr) = val["content"].as_array() {
        for item in arr {
            if let Some(t) = item["content"]["text"].as_str() {
                parts.push(t.to_string());
            } else if let Some(t) = item["text"].as_str() {
                parts.push(t.to_string());
            } else if item["type"].as_str() == Some("diff") {
                let (file, text) = tool_diff(item, &mut diff_budget);
                files.push(file);
                parts.push(text);
            }
        }
    }
    if parts.is_empty() && !val["rawOutput"].is_null() {
        if let Some(s) = val["rawOutput"].as_str() {
            parts.push(s.to_string());
        } else if let Ok(pretty) = serde_json::to_string_pretty(&val["rawOutput"]) {
            parts.push(pretty);
        }
    }
    let joined = parts.join("\n");
    if joined.len() > 8000 && keep_end {
        let start = joined.ceil_char_boundary(joined.len() - 8000);
        format!("[truncated]
{}", &joined[start..])
    } else if joined.len() > 8000 {
        format!(
            "{}...\n[truncated]",
            &joined[..joined.floor_char_boundary(8000)]
        )
    } else {
        joined
    }
}

impl Chat {
    pub fn next_tab_id() -> u64 {
        static NEXT_TAB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        NEXT_TAB.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn draft(title: String) -> Self {
        Self {
            tab_id: Self::next_tab_id(),
            title: if title.is_empty() {
                "Draft".into()
            } else {
                title
            },
            ..Default::default()
        }
    }

    pub fn new(backend: Backend, id: Option<String>, title: String) -> Self {
        let web_url = match (&id, &backend) {
            (Some(sid), Backend::Cloud) => format!("https://app.devin.ai/sessions/{sid}"),
            _ => String::new(),
        };
        Self {
            id,
            backend,
            web_url,
            waiting: true,
            ..Self::draft(title)
        }
    }

    pub fn is_cloud(&self) -> bool {
        matches!(self.backend, Backend::Cloud)
    }

    pub fn is_third_party(&self) -> bool {
        matches!(self.backend, Backend::Acp { .. })
    }

    pub fn is_aicore(&self) -> bool {
        matches!(self.backend, Backend::Aicore)
    }

    fn push_user(&mut self, text: &str) {
        if let Some(ChatItem::User(body)) = self.items.last_mut() {
            body.push_str(text);
        } else {
            self.items.push(ChatItem::User(text.to_string()));
        }
    }

    fn consume_user_echo(&mut self, text: &str) -> bool {
        let Some(remaining) = self.pending_user_echo.take() else {
            return false;
        };
        if let Some(rest) = remaining.strip_prefix(text) {
            if !rest.is_empty() {
                self.pending_user_echo = Some(rest.to_string());
            }
            return true;
        }
        false
    }

    fn matches_last_turn_item(&self, is_user: bool, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        for item in self.items.iter().rev() {
            match item {
                ChatItem::User(body) if is_user => return body.trim() == trimmed,
                ChatItem::Assistant(body) if !is_user => return body.trim() == trimmed,
                ChatItem::User(_) | ChatItem::Assistant(_) => return false,
                _ => continue,
            }
        }
        false
    }

    fn dedupe_trailing_assistant(&mut self) {
        if !self.cloud_messages.is_empty() {
            // Identical text with different v2 message IDs is intentional.
            return;
        }
        let mut seen = self
            .items
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(idx, item)| match item {
                ChatItem::Assistant(body) => Some((idx, body.trim())),
                _ => None,
            });
        let Some((last_idx, last_body)) = seen.next() else {
            return;
        };
        let Some((prev_idx, prev_body)) = seen.next() else {
            return;
        };
        let has_user_between = self.items[prev_idx + 1..last_idx]
            .iter()
            .any(|item| matches!(item, ChatItem::User(_)));
        if !has_user_between && !last_body.is_empty() && prev_body == last_body {
            self.items.remove(last_idx);
        }
    }

    /// Whether this text starts another message right after one of the same side.
    fn new_message(&mut self, u: &Value) -> bool {
        let meta = &u["_meta"];
        let id = [&meta["cognition.ai/streamingMessageId"], &meta["cognition.ai/eventId"], &u["messageId"]];
        let Some(id) = id.into_iter().find_map(Value::as_str) else {
            return false;
        };
        let new = self.message.as_deref().is_some_and(|last| last != id);
        self.message = Some(id.to_owned());
        new && matches!(self.items.last(), Some(ChatItem::Assistant(_) | ChatItem::User(_)))
    }

    fn note_time(&mut self, u: &Value) {
        if let Some(at) = u["_meta"]["cognition.ai/createdAtMs"].as_i64() {
            self.times.entry(self.items.len() - 1).or_insert(at);
        }
    }

    fn push_assistant(&mut self, text: &str) {
        if let Some(ChatItem::Assistant(body)) = self.items.last_mut() {
            body.push_str(text);
        } else {
            self.items.push(ChatItem::Assistant(text.to_string()));
        }
    }

    fn push_thought(&mut self, text: &str) {
        if let Some(ChatItem::Thought { text: body, .. }) = self.items.last_mut() {
            body.push_str(text);
        } else {
            self.items.push(ChatItem::Thought {
                text: text.to_string(),
                expanded: false,
            });
        }
    }

    /// Opened ahead of its first prompt, which has not come yet.
    pub fn untouched(&self) -> bool {
        self.items.is_empty() && self.pending.is_empty() && self.title == super::NEW_SESSION
    }

    /// What a message says, without the names of its files. They stay when there is nothing else.
    pub fn prompt_text(body: &str) -> &str {
        match body.rsplit_once("\n[Attached: ") {
            Some((text, names)) if names.ends_with(']') => {
                if text.trim().is_empty() { &names[..names.len() - 1] } else { text }
            }
            _ => body,
        }
    }

    pub fn prompt(
        &mut self,
        prompt: String,
        attachments: &[crate::attachments::Attachment],
    ) -> Value {
        let query = match self.backend {
            Backend::Analysis(profile) if self.items.is_empty() => profile.prompt(&prompt),
            _ => self.with_import(prompt.clone()),
        };
        let echo = query.clone();
        let blocks = {
            // Other computers cannot open files by their path here.
            let local = !matches!(self.backend, Backend::Cloud | Backend::Remote(_));
            crate::attachments::prompt_blocks(query, attachments, local)
        };
        let blocks = self.with_folders(blocks);
        if let Some(edit) = &mut self.inline_edit {
            if edit.attached(attachments) {
                edit.response_start = Some(self.items.len() + 1);
            } else if edit.response_start.is_some() {
                self.inline_edit = None;
            }
        }
        self.dedupe_trailing_assistant();
        if self.untouched() && !prompt.trim().is_empty() {
            self.title = crate::short(prompt.trim(), 64);
        }
        self.items.push(ChatItem::User(if attachments.is_empty() {
            prompt.clone()
        } else {
            let names: Vec<&str> = attachments.iter().map(|(n, _)| n.as_str()).collect();
            format!("{prompt}\n[Attached: {}]", names.join(", "))
        }));
        for block in &blocks {
            self.push_image(block, true);
        }
        self.pending_user_echo = (!echo.is_empty()).then_some(echo);
        self.waiting = true;
        self.stopped = false;
        let id = self.next_request();
        self.active_prompt_id = Some(id);
        json!({
            "id": id,
            "method": "session/prompt",
            "params": {
                "sessionId": self.id,
                "prompt": blocks
            }
        })
    }

    /// Tells an agent that knows only one folder about the others, once.
    fn with_folders(&mut self, mut blocks: Vec<Value>) -> Vec<Value> {
        if self.folders.is_empty() || self.takes_folders || std::mem::replace(&mut self.told_folders, true) {
            return blocks;
        }
        let list: Vec<String> = self.folders.iter().map(|dir| dir.display().to_string()).collect();
        blocks.push(json!({ "type": "text", "text": format!("{FOLDERS}{}", list.join("\n")) }));
        blocks
    }

    /// What the user typed into this session. `!git status` runs the command itself, without a model.
    /// Text from anywhere else must not come here, because the command is not asked about.
    pub fn typed(&mut self, text: String, files: &[crate::attachments::Attachment]) -> Value {
        let command = text.trim().strip_prefix('!').map(|command| command.trim().to_owned());
        let Some(command) = command.filter(|command| self.supports_shell && files.is_empty() && !command.is_empty())
        else {
            return self.prompt(text, files);
        };
        self.dedupe_trailing_assistant();
        self.items.push(ChatItem::User(format!("!{command}")));
        self.pending_user_echo = Some(command.clone());
        self.waiting = true;
        self.stopped = false;
        let id = self.next_request();
        self.active_prompt_id = Some(id);
        let block = json!({ "type": "text", "text": command, "_meta": { "cognition.ai/userShellCommand": true } });
        json!({ "id": id, "method": "session/prompt", "params": { "sessionId": self.id, "prompt": [block] } })
    }

    fn update_config(&mut self, options: &Value) {
        // ACP v2 publishes a complete snapshot. Local agents can send partial updates.
        if self.is_cloud() {
            self.config = Default::default();
        }
        self.config.update(options);
    }

    pub fn set_config(&mut self, config_id: &str, value: &str) -> Option<Value> {
        if self.is_cloud() && !self.config.setting_mut(config_id)?.offers(value) {
            return None;
        }
        let sid = self.id.as_ref()?;
        let id = self.next_prompt_id.max(100);
        self.next_prompt_id = id + 1;
        if config_id == "platform" {
            // Only the server can confirm the machine for a pending prompt.
            self.config.platform.current.clear();
        } else if let Some(setting) = self.config.setting_mut(config_id) {
            setting.current = value.into();
        }
        if config_id == "mode" && self.plain_modes && !self.is_cloud() {
            return Some(json!({
                "id": id,
                "method": "session/set_mode",
                "params": { "sessionId": sid, "modeId": value }
            }));
        }
        let mut params = json!({ "sessionId": sid, "configId": config_id, "value": value });
        if self.is_cloud() {
            params["type"] = json!("id");
        }
        Some(json!({ "id": id, "method": "session/set_config_option", "params": params }))
    }

    /// Sign in with a method the agent offers, then open the session again.
    pub fn authenticate(&mut self, method: &str) -> Value {
        self.auth_needed = false;
        self.waiting = true;
        json!({ "id": 4, "method": "authenticate", "params": { "methodId": method } })
    }

    /// Open the session after signing in elsewhere, such as in a terminal.
    pub fn retry_session(&mut self, folder: &Path) -> Option<Value> {
        self.auth_needed = false;
        if self.connected {
            return None;
        }
        self.waiting = true;
        Some(self.session_request(folder))
    }

    fn session_request(&mut self, folder: &Path) -> Value {
        if self.reconnecting.is_some() && self.id.is_some() {
            // Server replays the transcript on resume; clear to prevent duplicate rows.
            self.items.clear();
            self.times.clear();
            self.message = None;
            self.cloud_messages.clear();
            self.translations.clear();
            self.pending_user_echo = None;
            self.transcript_layout = Default::default();
            if let Some(import) = self.import.clone() {
                self.show_import(import, self.import_given);
            }
        }
        let cwd_val = match &self.backend {
            Backend::Cloud => json!("/"),
            Backend::Remote(remote) => json!(remote.cwd),
            Backend::Local | Backend::Aicore | Backend::Acp { .. } | Backend::Analysis(_) => {
                json!(folder)
            }
        };
        let mut params = json!({
            "cwd": cwd_val,
            "additionalDirectories": if self.takes_folders { json!(self.folders) } else { json!([]) },
            "mcpServers": self.servers
        });
        let method = if let Some(id) = &self.id {
            params["sessionId"] = json!(id);
            if self.is_cloud() {
                params["replayFrom"] = json!({"type": "start"});
                "session/resume"
            } else {
                "session/load"
            }
        } else {
            "session/new"
        };
        json!({ "id": 2, "method": method, "params": params })
    }

    fn session_ready(&mut self, res: &Value) -> io::Result<Vec<Value>> {
        // An old session replays the subagents it once had.
        self.stop_subagents();
        for item in &mut self.items {
            if let ChatItem::User(body) = item
            {
                if let Some(message) = crate::import::readable(body) {
                    *body = message.to_owned();
                }
                if let Some(at) = body.find(FOLDERS) {
                    body.truncate(at);
                }
            }
        }
        if self.id.is_none() {
            let sid = res["sessionId"]
                .as_str()
                .ok_or_else(|| io::Error::other("Missing session ID"))?
                .to_string();
            if self.is_cloud() {
                self.web_url = format!("https://app.devin.ai/sessions/{sid}");
            }
            self.id = Some(sid);
        }
        if let Some(m) = res["modes"]["currentModeId"].as_str() {
            self.config.mode.current = m.to_string();
        }
        self.update_config(&res["configOptions"]);
        if let Some(commands) = res["availableCommands"].as_array() {
            self.commands = parse_available_commands(commands);
        }
        if !self.is_cloud() && self.config.mode.choices.is_empty() {
            self.config.mode.choices = res["modes"]["availableModes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|mode| {
                    let id = mode["id"].as_str()?;
                    Some(super::ConfigChoice {
                        value: id.into(),
                        name: mode["name"].as_str().unwrap_or(id).into(),
                        description: mode["description"].as_str().unwrap_or_default().into(),
                        icon: String::new(),
                    })
                })
                .collect();
            self.plain_modes = !self.config.mode.choices.is_empty();
        }
        // The first prompt provisions the machine. Wait for the user's explicit
        // platform choice to succeed before releasing any pending content.
        if self.is_cloud()
            && let Some(value) = self.cloud_platform.value()
        {
            let platform = &self.config.platform;
            let value =
                if value == "linux" && !platform.offers("linux") && platform.offers("ubuntu") {
                    "ubuntu"
                } else {
                    value
                };
            if !platform.offers(value) {
                return Err(io::Error::other(format!(
                    "{} is unavailable for this Cloud session",
                    self.cloud_platform.label()
                )));
            }
            let request = self
                .set_config("platform", value)
                .ok_or_else(|| io::Error::other("Missing Cloud session ID"))?;
            self.platform_request = request["id"].as_u64();
            return Ok(vec![request]);
        }
        Ok(self.finish_connecting())
    }

    fn finish_connecting(&mut self) -> Vec<Value> {
        self.connected = true;
        self.reconnecting = None;

        let mut replies = self.initial_settings();
        if !self.supports_images && crate::attachments::has_image(&self.pending_attachments) {
            self.waiting = false;
            self.items.push(ChatItem::Notice(
                "This agent cannot accept images. Remove them or choose a different agent.".into(),
            ));
        } else if !self.pending.is_empty() || !self.pending_attachments.is_empty() {
            let prompt = std::mem::take(&mut self.pending);
            let mut atts = std::mem::take(&mut self.pending_attachments);
            if crate::attachments::settle(&mut atts) {
                replies.push(self.prompt(prompt, &atts));
            } else {
                self.waiting = false;
                self.queue.push_front(crate::sessions::FollowUp { text: prompt, files: atts });
            }
        } else {
            self.waiting = self.cloud_active;
        }
        replies
    }

    fn initial_settings(&mut self) -> Vec<Value> {
        let config = &self.config;
        let mut changes = Vec::new();
        // A Devin mode is only sent to another agent that has one of the same name.
        if ((!self.is_third_party() && !self.is_cloud()) || config.mode.offers(&self.desired_mode))
            && let Some(mode) = config.mode.change(&self.desired_mode)
        {
            changes.push(("mode", mode));
        }
        // Models require an advertised choice. Older agents may omit thought and speed choices.
        if config.model.offers(&self.desired_model)
            && let Some(model) = config.model.change(&self.desired_model)
        {
            changes.push(("model", model));
        }
        if ((!self.is_cloud() && config.thought.choices.is_empty()) || config.thought.offers(&self.desired_thought))
            && let Some(thought) = config.thought.change(&self.desired_thought)
        {
            changes.push(("thought_level", thought));
        }
        if let Some(speed) = config.speed.speed_change(&self.desired_speed) {
            changes.push(("speed", speed));
        }
        changes
            .into_iter()
            .filter_map(|(id, value)| self.set_config(id, &value))
            .collect()
    }

    pub fn handle(&mut self, msg: Value, folder: &Path) -> io::Result<Vec<Value>> {
        if self.platform_request.is_some()
            && msg["id"].as_u64() == self.platform_request
            && msg.get("method").is_none()
        {
            self.platform_request = None;
            let label = self.cloud_platform.label();
            let Some(result) = msg["result"].as_object() else {
                let reason = msg["error"]["message"]
                    .as_str()
                    .unwrap_or("No confirmation");
                return Err(io::Error::other(format!(
                    "Could not select {label}: {reason}"
                )));
            };
            if let Some(options) = result.get("configOptions") {
                self.update_config(options);
            }
            let current = self.config.platform.current.as_str();
            if self.cloud_platform.value() != Some(current)
                && !(self.cloud_platform == super::CloudPlatform::Ubuntu && current == "ubuntu")
            {
                return Err(io::Error::other(format!("Cloud did not confirm {label}")));
            }
            self.cloud_platform = Default::default();
            return Ok(self.finish_connecting());
        }
        if msg.get("method").is_none()
            && self.undo.as_ref().is_some_and(|undo| undo.answers(msg["id"].as_u64()))
        {
            return Ok(self.undo_reply(&msg));
        }
        if msg.get("method").is_none()
            && self.copying.as_ref().is_some_and(|copy| copy.answers(msg["id"].as_u64()))
        {
            return Ok(self.copy_reply(&msg));
        }
        if let Some(err) = msg.get("error") {
            let is_config_err = msg["id"]
                .as_u64()
                .is_some_and(|i| i >= 100 && Some(i) != self.active_prompt_id);
            if is_config_err {
                let detail = err["data"]["uri"]
                    .as_str()
                    .or_else(|| err["data"].as_str())
                    .or_else(|| err["message"].as_str())
                    .unwrap_or("Could not update session setting");
                if !detail.starts_with("Unknown configId:") && !detail.starts_with("Unknown config_id:") {
                    self.items.push(ChatItem::Notice(detail.to_string()));
                }
                return Ok(vec![]);
            }
            // A failed prompt ends that turn; the session stays usable for a retry.
            if msg["id"].as_u64().is_some() && msg["id"].as_u64() == self.active_prompt_id {
                self.waiting = false;
                self.active_prompt_id = None;
                self.pending_user_echo = None;
                self.dedupe_trailing_assistant();
                self.permissions.clear();
                let text = err["message"].as_str().unwrap_or("The request failed");
                self.items.push(ChatItem::Notice(format!("Error: {text}")));
                // Some agents only notice a missing sign-in when the first message arrives.
                let answered = self.items.iter().any(|i| matches!(i, ChatItem::Assistant(_)));
                self.auth_needed = !self.auth_methods.is_empty()
                    && (err["code"] == -32000 || !answered);
                return Ok(vec![]);
            }
            // -32000 is the protocol's "authentication required".
            let signing_in = msg["id"].as_u64() == Some(4);
            if !self.auth_methods.is_empty()
                && (signing_in || (msg["id"].as_u64() == Some(2) && err["code"] == -32000))
            {
                self.auth_needed = true;
                self.waiting = false;
                if signing_in {
                    let text = err["message"].as_str().unwrap_or("Sign-in failed");
                    self.items.push(ChatItem::Notice(format!("Sign-in failed: {text}")));
                }
                return Ok(vec![]);
            }
            return Err(io::Error::other(
                err["message"]
                    .as_str()
                    .unwrap_or("Devin request failed")
                    .to_owned(),
            ));
        }

        if let Some(method) = msg["method"].as_str() {
            let params = &msg["params"];
            match method {
                "_revin/reconnecting" => {
                    self.platform_request = None;
                    self.active_prompt_id = None;
                    self.cloud_active = false;
                    self.permissions.clear();
                    let attempt = params["attempt"].as_u64().unwrap_or(1);
                    let delay = params["delaySecs"].as_u64().unwrap_or(1);
                    self.connected = false;
                    self.reconnecting = Some(if delay == 0 {
                        "Reconnecting to Devin Cloud...".into()
                    } else {
                        format!("Reconnecting to Devin Cloud (attempt {attempt}, {delay}s)...")
                    });
                }
                "session/update" => {
                    if self.is_cloud() && let Some(session) = params["sessionId"].as_str()
                        && self.id.as_deref() != Some(session)
                    {
                        return Ok(vec![]);
                    }
                    self.handle_update(&params["update"]);
                }
                "session/request_permission" if !self.stopped => self.permissions.push(msg),
                _ if crate::requests::is_form(&msg) && !self.stopped => self.permissions.push(msg),
                _ if crate::requests::is_question(&msg) => {
                    return Ok(vec![json!({ "id": msg["id"], "result": { "action": "cancel" } })]);
                }
                "$/cancel_request" => {
                    self.permissions.retain(|request| {
                        request["id"] != params["requestId"] && request["id"] != params["id"]
                    });
                }
                _ if msg.get("id").is_some() => {
                    return Ok(vec![json!({
                        "id": msg["id"],
                        "error": { "code": -32601, "message": "Unsupported client request" }
                    })]);
                }
                _ => {}
            }
            return Ok(vec![]);
        }

        let Some(rid) = msg["id"].as_u64() else {
            return Ok(vec![]);
        };
        match rid {
            1 if self.is_cloud() => {
                let prompt = &msg["result"]["capabilities"]["session"]["prompt"];
                self.supports_images = prompt["image"].is_object();
                self.supports_steering = true;
                return Ok(vec![self.session_request(folder)]);
            }
            1 => {
                self.supports_images =
                    msg["result"]["agentCapabilities"]["promptCapabilities"]["image"] == true;
                self.supports_undo =
                    msg["result"]["agentCapabilities"]["_meta"]["cognition.ai/revert"] == true;
                self.takes_folders =
                    msg["result"]["agentCapabilities"]["sessionCapabilities"]["additionalDirectories"].is_object();
                self.supports_shell = matches!(self.backend, Backend::Local)
                    && msg["result"]["agentCapabilities"]["_meta"]["cognition.ai/userShellCommand"] == true;
                self.supports_steering =
                    msg["result"]["agentCapabilities"]["_meta"]["cognition.ai/midTurnPrompts"] == true;
                self.auth_methods = msg["result"]["authMethods"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(AuthMethod::parse)
                    .collect();
                return Ok(vec![self.session_request(folder)]);
            }
            4 if self.connected => {
                self.waiting = false;
                self.items.push(ChatItem::Notice("Signed in. Send your message again.".into()));
            }
            4 => return Ok(vec![self.session_request(folder)]),
            2 => return self.session_ready(&msg["result"]),
            // In v2 this only acknowledges insertion. Work continues until idle.
            id if self.is_cloud() && Some(id) == self.active_prompt_id => {
                self.active_prompt_id = None;
            }
            id if !self.is_cloud() && (Some(id) == self.active_prompt_id || id == 3) => {
                self.waiting = false;
                self.active_prompt_id = None;
                self.pending_user_echo = None;
                self.dedupe_trailing_assistant();
                self.permissions.clear();
                let stop = msg["result"]["stopReason"].as_str().unwrap_or("end_turn");
                if stop != "end_turn" {
                    self.stop_subagents();
                    self.items
                        .push(ChatItem::Notice(format!("Stopped: {stop}")));
                }
            }
            _ => {
                if let Some(opts) = msg["result"].get("configOptions") {
                    self.update_config(opts);
                }
            }
        }
        Ok(vec![])
    }

    pub(crate) fn handle_update(&mut self, u: &Value) {
        if self.subagent_update(u) {
            return;
        }
        if self.is_cloud() && self.cloud_message(u) {
            return;
        }
        if let Some(blocks) = u["content"].as_array()
            && matches!(u["sessionUpdate"].as_str(), Some("user_message" | "agent_message" | "agent_thought"))
        {
            let mut message = u.clone();
            let text: String = blocks.iter().filter_map(|b| b["text"].as_str()).collect();
            if !text.is_empty() {
                message["content"] = json!({"type":"text", "text":text});
                self.apply_update(&message);
            }
            for block in blocks {
                self.push_image(block, u["sessionUpdate"] == "user_message");
            }
            return;
        }
        self.apply_update(u);
        match u["sessionUpdate"].as_str().unwrap_or_default() {
            "agent_message_chunk" | "agent_message" => self.push_image(&u["content"], false),
            "user_message_chunk" | "user_message" => self.push_image(&u["content"], true),
            "tool_call" | "tool_call_update" => {
                for item in u["content"].as_array().into_iter().flatten() {
                    self.push_image(&item["content"], false);
                }
            }
            _ => {}
        }
    }

    fn cloud_message(&mut self, update: &Value) -> bool {
        let Some(id) = update["messageId"].as_str() else { return false };
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        let role = kind.strip_suffix("_chunk").unwrap_or(kind);
        if !matches!(role, "agent_message" | "user_message" | "agent_thought") {
            return false;
        }
        let key = (role.to_owned(), id.to_owned());
        let Some(content) = update.get("content") else { return true };
        let chunk = role != kind;
        let blocks = if chunk {
            std::slice::from_ref(content)
        } else {
            content.as_array().map(Vec::as_slice).unwrap_or_default()
        };
        let text: String = blocks.iter().filter_map(|block| block["text"].as_str()).collect();
        let mine = role == "user_message";
        if mine && self.consume_user_echo(&text) {
            if let Some(index) = self.items.iter().rposition(|item| matches!(item, ChatItem::User(_))) {
                self.cloud_messages.insert(key, index);
            }
            return true;
        }
        let existing = self.cloud_messages.get(&key).copied();
        if let Some(index) = existing
            && let Some(ChatItem::Assistant(body) | ChatItem::User(body) | ChatItem::Thought { text: body, .. }) =
                self.items.get_mut(index)
        {
            if !chunk {
                body.clear();
            }
            body.push_str(&text);
            self.translations.remove(&index);
        } else if !text.is_empty() {
            let item = match role {
                "agent_message" => ChatItem::Assistant(text),
                "user_message" => ChatItem::User(text),
                _ => ChatItem::Thought { text, expanded: false },
            };
            self.cloud_messages.insert(key, self.items.len());
            self.items.push(item);
            self.note_time(update);
        }
        for block in blocks {
            self.push_image(block, mine);
        }
        true
    }

    /// Shows an image block once per turn. Agents repeat a tool's content with every update.
    fn push_image(&mut self, block: &Value, mine: bool) {
        if block["type"] == "resource_link" {
            // A file the agent made. Only ones on this computer are shown.
            let url = block["uri"].as_str().unwrap_or_default();
            let Some(path) = crate::pictures::local_path(url).filter(|path| crate::media::is_media(path)) else { return };
            let name = block["name"].as_str().unwrap_or_default().replace(['[', ']', '\n'], " ");
            let line = format!("![{name}](<{}>)", path.display().to_string().replace('\\', "/"));
            let shown = self.items.iter().rev().take_while(|item| !matches!(item, ChatItem::User(_)))
                .any(|item| matches!(item, ChatItem::Assistant(body) if body.contains(&line)));
            if !shown && !mine {
                self.items.push(ChatItem::Assistant(line));
            }
            return;
        }
        let data = match block["type"].as_str() {
            Some("image") => &block["data"],
            Some("resource")
                if block["resource"]["mimeType"]
                    .as_str()
                    .is_some_and(|mime| mime.starts_with("image/")) =>
            {
                &block["resource"]["blob"]
            }
            _ => return,
        };
        let Some(data) = data.as_str().filter(|data| !data.is_empty()) else {
            return;
        };
        let shown = self
            .items
            .iter()
            .rev()
            .take_while(|item| !matches!(item, ChatItem::User(_)))
            .any(|item| matches!(item, ChatItem::Image(picture) if picture.same(data)));
        if !shown {
            let picture = crate::pictures::Picture::data(data.to_owned(), mine);
            self.items.push(ChatItem::Image(picture.into()));
        }
    }

    fn apply_update(&mut self, u: &Value) {
        let kind = u["sessionUpdate"].as_str().unwrap_or_default();
        match kind {
            "state_update" if self.is_cloud() => {
                let was_active = self.waiting && self.connected;
                self.cloud_active = u["state"] != "idle";
                self.waiting = self.cloud_active;
                if !self.cloud_active {
                    self.active_prompt_id = None;
                    self.pending_user_echo = None;
                    self.permissions.clear();
                    self.dedupe_trailing_assistant();
                    if was_active && let Some(reason) = u["stopReason"].as_str().filter(|reason| *reason != "end_turn") {
                        self.stop_subagents();
                        self.items.push(ChatItem::Notice(format!("Stopped: {reason}")));
                    }
                }
            }
            "agent_message_chunk" | "agent_message" => {
                if let Some(text) = u["content"]["text"].as_str() {
                    let fresh = self.new_message(u);
                    let starts_new = fresh || !matches!(self.items.last(), Some(ChatItem::Assistant(_)));
                    if !((kind == "agent_message" || starts_new)
                        && self.matches_last_turn_item(false, text))
                    {
                        if fresh {
                            self.items.push(ChatItem::Assistant(String::new()));
                        }
                        self.push_assistant(text);
                        self.note_time(u);
                    }
                }
            }
            "user_message_chunk" | "user_message" => {
                if let Some(text) = u["content"]["text"].as_str()
                    && !self.consume_user_echo(text)
                    && !(kind == "user_message" && self.matches_last_turn_item(true, text))
                {
                    if self.new_message(u) {
                        self.items.push(ChatItem::User(String::new()));
                    }
                    self.push_user(text);
                    self.note_time(u);
                }
            }
            "agent_thought_chunk" | "agent_thought" => {
                if let Some(text) = u["content"]["text"].as_str().or_else(|| u["text"].as_str()) {
                    self.push_thought(text);
                }
            }
            "tool_call" | "tool_call_update" => {
                let id = u["toolCallId"].as_str().unwrap_or_default().to_string();
                let title = u["title"].as_str().unwrap_or("Running tool");
                // A command of the user has no better name than itself.
                let own = u["rawInput"]["command"].as_str().filter(|_| title == "Execute");
                let title = own.map_or(title.to_string(), |command| format!("Run {command}"));
                let tkind = u["kind"]
                    .as_str()
                    .or_else(|| u["_meta"]["cognition.ai/inferenceToolName"].as_str())
                    .unwrap_or("tool")
                    .to_string();
                let input = if !u["rawInput"].is_null() {
                    serde_json::to_string_pretty(&u["rawInput"]).unwrap_or_default()
                } else {
                    String::new()
                };
                if let Some(ChatItem::Tool(existing)) = self
                    .items
                    .iter_mut()
                    .rev()
                    .find(|it| matches!(it, ChatItem::Tool(t) if !id.is_empty() && t.id == id))
                {
                    if u["title"].is_string() {
                        existing.title = title;
                    }
                    existing.update_output(u);
                    if let Some(status) = u["status"].as_str() {
                        existing.status = status.into();
                    }
                    if !input.is_empty() {
                        existing.input = input;
                    }
                } else if kind == "tool_call_update" && !self.is_cloud() {
                    if u["status"] == "failed" {
                        self.items.push(ChatItem::Notice(
                            u["title"].as_str().unwrap_or("Tool failed").to_string(),
                        ));
                    }
                } else {
                    let mut tool = ToolCallState {
                        id,
                        title,
                        kind: tkind,
                        status: u["status"].as_str().unwrap_or("in_progress").to_string(),
                        input,
                        output: String::new(),
                        live: String::new(),
                        file: None,
                        expanded: own.is_some(),
                    };
                    tool.update_output(u);
                    self.items.push(ChatItem::Tool(tool));
                }
            }
            "plan" | "plan_update" => {
                let plan = u.get("plan").unwrap_or(u);
                if let Some(entries) = plan["entries"].as_array() {
                    self.plan = entries
                        .iter()
                        .filter_map(|e| {
                            Some(PlanStep {
                                content: e["content"].as_str()?.to_string(),
                                status: e["status"].as_str().unwrap_or("pending").to_string(),
                            })
                        })
                        .collect();
                }
            }
            "usage_update" => {
                self.usage.used = u["used"].as_u64().unwrap_or(self.usage.used);
                self.usage.size = u["size"].as_u64().unwrap_or(self.usage.size);
                let m = &u["_meta"];
                if let Some(v) = m["cognition.ai/inputTokens"].as_u64() {
                    self.usage.input_tokens = v;
                }
                if let Some(v) = m["cognition.ai/outputTokens"].as_u64() {
                    self.usage.output_tokens = v;
                }
                if let Some(v) = m["cognition.ai/cachedWriteTokens"].as_u64() {
                    self.usage.cached_tokens = v;
                }
                if let Some(v) = m["cognition.ai/totalCreditCost"].as_f64() {
                    self.usage.total_credits = v;
                }
                if let Some(v) = m["cognition.ai/totalAcuCost"].as_f64() {
                    self.usage.total_acus = v;
                }
            }
            "available_commands_update" => {
                if let Some(cmds) = u["availableCommands"].as_array() {
                    self.commands = parse_available_commands(cmds);
                }
            }
            "current_mode_update" => {
                if let Some(m) = u["currentModeId"].as_str() {
                    self.config.mode.current = m.to_string();
                }
            }
            "config_option_update" => {
                self.update_config(&u["configOptions"]);
            }
            _ => {}
        }
    }

    /// Who the user is talking to, for labels.
    pub fn agent_name(&self) -> &str {
        match &self.backend {
            Backend::Analysis(profile) => profile.label(),
            Backend::Aicore => "aicore",
            Backend::Acp { name, .. } => name.as_str(),
            Backend::Cloud => "Devin Cloud",
            Backend::Local | Backend::Remote(_) => "Devin",
        }
    }

    pub fn reply_question(&mut self, result: Value) -> Value {
        let msg = self.permissions.remove(0);
        self.form = None;
        json!({ "id": msg["id"], "result": result })
    }

    pub fn next_request(&mut self) -> u64 {
        let id = self.next_prompt_id.max(10);
        self.next_prompt_id = id + 1;
        id
    }

    pub fn answer(&mut self, option: Option<&str>) -> Value {
        let msg = self.permissions.remove(0);
        if crate::requests::is_question(&msg) {
            return json!({ "id": msg["id"], "result": { "action": "cancel" } });
        }
        let mut outcome = match option {
            Some(id) => json!({ "outcome": "selected", "optionId": id }),
            None => json!({ "outcome": "cancelled" }),
        };
        if let Some((id, command)) = self.edited_command.take()
            && option.is_some()
            && id == msg["id"]
        {
            outcome["_meta"] = json!({ "cognition.ai/updatedInput": { "command": command } });
        }
        json!({ "id": msg["id"], "result": { "outcome": outcome } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_output_streams_until_the_command_ends() {
        let mut chat = Chat::new(Backend::Local, None, String::new());
        chat.handle_update(&json!({"sessionUpdate":"tool_call","toolCallId":"t","title":"build","kind":"execute"}));
        for data in ["\u{1b}[32mone\u{1b}[0m\r\n10%\r", "100%\r\n"] {
            chat.handle_update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"t",
                "_meta":{"terminal_output":{"terminal_id":"t","data":data}}}));
        }
        let Some(ChatItem::Tool(tool)) = chat.items.last() else { panic!() };
        assert!(tool.running());
        assert_eq!(tool.output, "one\n100%\n");
        chat.handle_update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed","rawOutput":{"exit":0}}));
        let Some(ChatItem::Tool(tool)) = chat.items.last() else { panic!() };
        assert!(!tool.running());
        assert_eq!(tool.output, "one\n100%\n");
    }

    #[test]
    fn an_edited_command_goes_back_with_the_approval() {
        let mut chat = Chat::new(Backend::Local, None, String::new());
        chat.permissions.push(json!({"id": 5, "params": {}}));
        chat.edited_command = Some((json!(5), "ls".into()));
        let reply = chat.answer(Some("once"));
        assert_eq!(
            reply["result"]["outcome"]["_meta"]["cognition.ai/updatedInput"]["command"],
            "ls"
        );
        chat.permissions.push(json!({"id": 6, "params": {}}));
        chat.edited_command = Some((json!(5), "old".into()));
        assert!(chat.answer(Some("once"))["result"]["outcome"].get("_meta").is_none());
    }

    #[test]
    fn a_tool_image_shows_once() {
        let mut chat = Chat::new(Backend::Local, None, String::new());
        let content = json!([{"type":"content","content":{"type":"image","mimeType":"image/png","data":"AAAA"}}]);
        chat.handle_update(&json!({"sessionUpdate":"tool_call","toolCallId":"t","title":"shot","content":content}));
        chat.handle_update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed","content":content}));
        assert_eq!(chat.items.iter().filter(|i| matches!(i, ChatItem::Image(_))).count(), 1);
    }

    #[test]
    fn file_summary_counts_only_changed_lines_and_survives_completion() {
        let mut chat = Chat::default();
        for update in [
            json!({"sessionUpdate":"tool_call", "kind":"edit", "toolCallId":"t"}),
            json!({"sessionUpdate":"tool_call_update", "toolCallId":"t", "content":[
                {"type":"diff","path":"src/lib.rs","oldText":"a\nb\nc","newText":"a\nè\nx\nc"}
            ]}),
            json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}),
        ] {
            chat.handle(
                json!({"method":"session/update","params":{"update":update}}),
                Path::new("."),
            )
            .unwrap();
        }
        let ChatItem::Tool(tool) = &chat.items[0] else {
            panic!("missing tool")
        };
        let file = tool.file.as_ref().unwrap();
        assert_eq!(file.path, "src/lib.rs");
        assert_eq!(file.counts, Some((2, 1)));
        assert_eq!(tool.output, "diff src/lib.rs\n-b\n+è\n+x\n");
    }

    #[test]
    fn other_folders_go_with_the_session_or_the_first_message() {
        let start = |capabilities: Value| {
            let mut chat = Chat { folders: vec!["/work/api".into()], ..Default::default() };
            let answer = json!({"id": 1, "result": {"agentCapabilities": capabilities}});
            let new = chat.handle(answer, Path::new("/work/shop")).unwrap();
            (chat, new[0]["params"]["additionalDirectories"].clone())
        };
        let (mut chat, sent) = start(json!({"sessionCapabilities": {"additionalDirectories": {}}}));
        assert_eq!(sent, json!(["/work/api"]));
        assert_eq!(chat.prompt("hi".into(), &[])["params"]["prompt"].as_array().unwrap().len(), 1);

        let (mut chat, sent) = start(json!({}));
        assert_eq!(sent, json!([]));
        let first = chat.prompt("hi".into(), &[])["params"]["prompt"].clone();
        assert!(first[1]["text"].as_str().unwrap().ends_with("/work/api"));
        assert!(matches!(&chat.items[0], ChatItem::User(text) if text == "hi"));
        assert_eq!(chat.prompt("again".into(), &[])["params"]["prompt"].as_array().unwrap().len(), 1);
        // The agent repeats it with the old messages, and it is not something the user wrote.
        chat.items = vec![ChatItem::User(format!("hi{}", first[1]["text"].as_str().unwrap()))];
        chat.session_ready(&json!({"sessionId": "s"})).unwrap();
        assert!(matches!(&chat.items[0], ChatItem::User(text) if text == "hi"));
    }

    #[test]
    fn file_names_stay_out_of_the_message() {
        assert_eq!(Chat::prompt_text("look\nhere\n[Attached: Pasted image, a.pdf]"), "look\nhere");
        assert_eq!(Chat::prompt_text("\n[Attached: a.pdf]"), "a.pdf");
        assert_eq!(Chat::prompt_text("why\n[Attached: x] is shown"), "why\n[Attached: x] is shown");
    }

    #[test]
    fn sends_supported_settings_before_the_first_prompt() {
        let mut chat = Chat {
            desired_mode: "ask".into(),
            desired_model: "m".into(),
            desired_thought: "high".into(),
            desired_speed: "ultrafast".into(),
            pending: "hello".into(),
            ..Default::default()
        };
        let response = json!({"id":2, "result":{
            "sessionId":"abc",
            "configOptions":[
                {"id":"model","options":[{"options":[{"value":"m"}]}]},
                {"id":"speed","options":[{"value":"fast"}]}
            ]
        }});
        let replies = chat.handle(response, Path::new(".")).unwrap();
        assert_eq!(replies.len(), 5);
        for (reply, (id, value)) in replies.iter().zip([
            ("mode", "ask"),
            ("model", "m"),
            ("thought_level", "high"),
            ("speed", "fast"),
        ]) {
            assert_eq!(reply["method"], "session/set_config_option");
            assert_eq!(reply["params"]["configId"], id);
            assert_eq!(reply["params"]["value"], value);
        }
        assert_eq!(replies[4]["method"], "session/prompt");
        assert_eq!(replies[4]["id"], 104);
        chat.desired_model = "unavailable".into();
        assert!(chat.initial_settings().is_empty());
    }

    #[test]
    fn new_session_stream_thought_tools_usage_and_followup() {
        let mut chat = Chat {
            pending: "fix tests".into(),
            ..Default::default()
        };
        let dir = Path::new("C:/code");
        let new = chat.handle(json!({"id":1,"result":{}}), dir).unwrap();
        assert_eq!(new[0]["method"], "session/new");
        let reqs = chat
            .handle(json!({"id":2,"result":{"sessionId":"abc"}}), dir)
            .unwrap();
        assert_eq!(reqs[0]["params"]["prompt"][0]["text"], "fix tests");
        let prompt_id = reqs[0]["id"].as_u64().unwrap();

        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","content":{"text":"thinking..."}}}}),
            dir,
        )
        .unwrap();
        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Run cargo test","rawInput":{"cmd":"cargo test"}}}}),
            dir,
        )
        .unwrap();
        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"ok"}}}),
            dir,
        )
        .unwrap();
        chat.handle(
            json!({"method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":5000,"size":200000,"_meta":{"cognition.ai/totalAcuCost":0.12}}}}),
            dir,
        )
        .unwrap();
        for part in ["hello", " world"] {
            chat.handle(
                json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":part}}}}),
                dir,
            )
            .unwrap();
        }
        assert_eq!(chat.usage.used, 5000);
        assert!((chat.usage.total_acus - 0.12).abs() < 1e-6);
        assert!(matches!(&chat.items[1], ChatItem::Thought { text, .. } if text == "thinking..."));
        assert!(
            matches!(&chat.items[2], ChatItem::Tool(t) if t.status == "completed" && t.output == "ok")
        );
        assert!(matches!(&chat.items[3], ChatItem::Assistant(s) if s == "hello world"));

        assert!(
            chat.handle(
                json!({"id":"perm","method":"session/request_permission","params":{}}),
                dir
            )
            .unwrap()
            .is_empty()
        );
        let reply = chat.answer(Some("once"));
        assert_eq!(reply["id"], "perm");
        assert_eq!(reply["result"]["outcome"]["optionId"], "once");

        chat.handle(
            json!({"id": prompt_id, "result":{"stopReason":"end_turn"}}),
            dir,
        )
        .unwrap();
        assert!(!chat.waiting);
        assert_eq!(
            chat.prompt("continue".into(), &[])["params"]["sessionId"],
            "abc"
        );
    }

    #[test]
    fn reopen_does_not_resubmit() {
        let mut chat = Chat {
            id: Some("abc".into()),
            ..Default::default()
        };
        let dir = Path::new("C:/code");
        assert_eq!(
            chat.handle(json!({"id":1}), dir).unwrap()[0]["method"],
            "session/load"
        );
        assert!(
            chat.handle(json!({"id":2,"result":{}}), dir)
                .unwrap()
                .is_empty()
        );
        assert!(chat.connected && !chat.waiting);
    }

    #[test]
    fn messages_in_a_row_stay_apart() {
        let mut chat = Chat::new(Backend::Cloud, Some("devin-1".into()), "Bot".into());
        let mut say = |kind: &str, id: &str, text: &str| {
            let meta = json!({"cognition.ai/streamingMessageId": id, "cognition.ai/createdAtMs": 5});
            let update = json!({"sessionUpdate": kind, "content": {"text": text}, "_meta": meta});
            chat.handle(json!({"method": "session/update", "params": {"update": update}}), Path::new("/")).unwrap();
        };
        say("agent_message_chunk", "a", "Hi, I'm Vera.");
        say("agent_message_chunk", "b", "I take ");
        say("agent_message_chunk", "b", "work.");
        say("user_message_chunk", "c", "one");
        say("user_message_chunk", "d", "two");
        let texts: Vec<_> = chat
            .items
            .iter()
            .map(|item| match item {
                ChatItem::Assistant(text) => format!("bot {text}"),
                ChatItem::User(text) => format!("me {text}"),
                _ => "?".into(),
            })
            .collect();
        assert_eq!(texts, ["bot Hi, I'm Vera.", "bot I take work.", "me one", "me two"]);
        assert_eq!(chat.times.len(), 4);
    }

    #[test]
    fn cloud_v2_updates_replace_messages_and_restore_activity() {
        let mut chat = Chat::new(Backend::Cloud, Some("devin-1".into()), "Task".into());
        let folder = Path::new(".");
        chat.handle(json!({"id":1,"result":{"protocolVersion":2}}), folder).unwrap();
        chat.handle_update(&json!({"sessionUpdate":"agent_message_chunk","messageId":"a",
            "content":{"type":"text","text":"one"}}));
        chat.handle_update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"t","title":"Read"}));
        chat.handle_update(&json!({"sessionUpdate":"agent_thought","messageId":"a",
            "content":[{"type":"text","text":"think"}]}));
        chat.handle_update(&json!({"sessionUpdate":"agent_message","messageId":"a",
            "content":[{"type":"text","text":"one "},{"type":"text","text":"two"}]}));
        chat.handle_update(&json!({"sessionUpdate":"state_update","state":"running"}));
        chat.handle(json!({"id":2,"result":{}}), folder).unwrap();
        assert!(chat.connected && chat.waiting);
        assert_eq!(chat.items.len(), 3);
        assert!(matches!(&chat.items[0], ChatItem::Assistant(body) if body == "one two"));
        assert!(matches!(&chat.items[2], ChatItem::Thought { text, .. } if text == "think"));
        let reply = chat.handle(json!({"method":"unknown","id":"request"}), folder).unwrap();
        assert_eq!(reply[0]["id"], "request");
        assert_eq!(reply[0]["error"]["code"], -32601);
    }

    #[test]
    fn cloud_reconnect_reattaches_without_duplicate_items() {
        let mut chat = Chat::new(Backend::Cloud, Some("devin-1".into()), "Cloud task".into());
        chat.desired_mode = "accept-edits".into();
        let dir = Path::new("C:/code");
        let load = chat.handle(json!({"id":1,"result":{}}), dir).unwrap();
        assert_eq!(load[0]["method"], "session/resume");
        assert_eq!(load[0]["params"]["replayFrom"]["type"], "start");
        assert_eq!(load[0]["params"]["cwd"], "/");
        chat.handle(json!({"id":2,"result":{}}), dir).unwrap();
        chat.items.push(ChatItem::Assistant("first".into()));

        chat.handle(
            json!({"method":"_revin/reconnecting","params":{"attempt":1,"delaySecs":1}}),
            dir,
        )
        .unwrap();
        assert!(!chat.connected);
        assert!(chat.reconnecting.is_some());

        let reload = chat.handle(json!({"id":1,"result":{}}), dir).unwrap();
        assert_eq!(reload[0]["method"], "session/resume");
        assert!(chat.items.is_empty());
        chat.handle(json!({"id":2,"result":{}}), dir).unwrap();
        assert!(chat.connected);
        assert!(chat.reconnecting.is_none());
    }

    #[test]
    fn ignores_echoed_prompt_and_duplicate_turn_messages() {
        let mut chat = Chat::new(Backend::Cloud, Some("devin-1".into()), "Bot".into());
        let dir = Path::new("C:/code");
        chat.handle(json!({"id":2,"result":{}}), dir).unwrap();
        let prompt_id = chat.prompt("hi".into(), &[])["id"].as_u64().unwrap();

        // Chunked echo matching the optimistic prompt is swallowed instead of producing "hihi".
        for update in [
            json!({"sessionUpdate":"user_message_chunk","content":{"text":"h"}}),
            json!({"sessionUpdate":"user_message_chunk","content":{"text":"i"}}),
            json!({"sessionUpdate":"agent_thought_chunk","content":{"text":"thinking"}}),
            json!({"sessionUpdate":"user_message","content":{"text":"hi"}}),
            json!({"sessionUpdate":"agent_message_chunk","content":{"text":"Hey. How's it going?"}}),
            json!({"sessionUpdate":"tool_call","toolCallId":"t1","title":"internal"}),
            json!({"sessionUpdate":"agent_message_chunk","content":{"text":"Hey. How's it going?"}}),
            json!({"sessionUpdate":"tool_call","toolCallId":"t2","title":"internal2"}),
            json!({"sessionUpdate":"agent_message_chunk","content":{"text":"Hey."}}),
            json!({"sessionUpdate":"agent_message_chunk","content":{"text":" How's it going?"}}),
        ] {
            chat.handle(json!({"method":"session/update","params":{"update":update}}), dir)
                .unwrap();
        }
        chat.handle(json!({"id":prompt_id,"result":{"messageId":"m"}}), dir).unwrap();
        assert!(chat.waiting);
        chat.handle_update(&json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}));
        assert!(!chat.waiting);
        let users: Vec<&str> = chat
            .items
            .iter()
            .filter_map(|i| match i {
                ChatItem::User(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        let assistants: Vec<&str> = chat
            .items
            .iter()
            .filter_map(|i| match i {
                ChatItem::Assistant(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(users, vec!["hi"]);
        assert_eq!(assistants, vec!["Hey. How's it going?"]);

        chat.prompt("hi".into(), &[]);
        let users_after: Vec<&str> = chat
            .items
            .iter()
            .filter_map(|i| match i {
                ChatItem::User(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(users_after, vec!["hi", "hi"]);
    }
}

#[cfg(test)]
mod third_party_tests {
    use super::*;

    fn agent() -> Chat {
        let backend = Backend::Acp {
            name: "Other".into(),
            cmd: String::new(),
            args: Vec::new(),
            env: Vec::new(),
        };
        let mut chat = Chat::new(backend, None, "t".into());
        chat.desired_mode = "bypass".into();
        chat.pending = "hello".into();
        let hello = json!({"id":1,"result":{"authMethods":[
            {"id":"login","name":"Log in"},
            {"id":"tty","name":"Terminal","type":"terminal","args":["login"]}]}});
        let sent = chat.handle(hello, Path::new("w")).unwrap();
        assert_eq!(sent[0]["method"], "session/new");
        chat
    }

    #[test]
    fn a_missing_sign_in_is_offered_and_the_session_continues_after_it() {
        let mut chat = agent();
        let error = json!({"id":2,"error":{"code":-32000,"message":"Authentication required"}});
        assert!(chat.handle(error, Path::new("w")).unwrap().is_empty());
        assert!(chat.auth_needed && !chat.waiting);
        assert_eq!(chat.auth_methods[1].terminal.as_ref().unwrap().0, ["login"]);
        assert_eq!(chat.authenticate("login")["params"]["methodId"], "login");
        let sent = chat.handle(json!({"id":4,"result":{}}), Path::new("w")).unwrap();
        assert_eq!(sent[0]["method"], "session/new");
    }

    #[test]
    fn older_modes_are_listed_and_devin_modes_are_not_forced() {
        let mut chat = agent();
        let ready = json!({"id":2,"result":{"sessionId":"s","modes":{"currentModeId":"plan",
            "availableModes":[{"id":"plan","name":"Plan"},{"id":"act","name":"Act"}]}}});
        let sent = chat.handle(ready, Path::new("w")).unwrap();
        assert!(sent.iter().all(|m| m["method"] == "session/prompt"), "{sent:?}");
        let set = chat.set_config("mode", "act").unwrap();
        assert_eq!((&set["method"], &set["params"]["modeId"]), (&json!("session/set_mode"), &json!("act")));
    }
}
