//! Native Devin Bots workspace: cloud bots, local aicore bots, inbox tickets and voice/chat composer.
use super::*;
use cogs::Mood;
use agent::ChatItem;
use bots::LocalBot;
use snapicon::Icon;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedBotMessage<T = String> {
    pub role: T,
    pub text: T,
}

pub fn is_internal_bot_prompt(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.contains("<onboarding_welcome>")
        || trimmed.starts_with("The user just opened their first conversation with you.")
}

/// Filters background system/housekeeping tool events from the bot typing/status bubble.
pub fn is_internal_bot_tool(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("session analysis")
        || lower.contains("acu usage reset")
        || lower == "stopped working"
        || lower.contains("devin_board_manage")
        || lower.contains("mcp")
        || lower.starts_with("connect")
        || lower.starts_with("list_mcp")
        || lower.starts_with("call_mcp")
}

/// Filters internal connection/MCP/config status notices from bot DM transcripts.
pub fn is_internal_bot_notice(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.contains("mcp")
        || lower.starts_with("connecting")
        || lower.starts_with("connected")
        || lower.starts_with("reconnecting")
        || lower.starts_with("syncing")
        || lower.starts_with("stopped:")
        || lower.starts_with("unknown configid")
        || lower.contains("config option 'speed'")
        || lower.contains("session analysis")
        || lower.contains("devin_board_manage")
}

fn paint_typing_dots(ui: &mut Ui, accent: Color32) {
    let time = ui.input(|i| i.time);
    ui.ctx().request_repaint();
    let (r, _) = ui.allocate_exact_size(vec2(32., 16.), Sense::hover());
    let p = ui.painter();
    for idx in 0..3 {
        let phase = (time * 5.2 - idx as f64 * 0.95).sin() as f32;
        let lift = phase.max(0.) * 3.8;
        let blend = (phase * 0.5 + 0.5).clamp(0., 1.);
        let color = theme::sub().lerp_to_gamma(accent, 0.25 + 0.65 * blend);
        let radius = 2.6 + 0.7 * phase.max(0.);
        p.circle_filled(
            pos2(r.left() + 6. + idx as f32 * 10., r.center().y + 1.2 - lift),
            radius,
            color,
        );
    }
}

fn safe_bot_cache_id(bot_id: &str) -> String {
    bot_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect()
}

fn bot_cache_path(bot_id: &str) -> Option<PathBuf> {
    let safe = safe_bot_cache_id(bot_id);
    if safe.is_empty() {
        return None;
    }
    Some(
        platform::app_dir()
            .join("bot-chats")
            .join(format!("{safe}.json")),
    )
}

fn load_cached_bot_messages_from(path: &Path) -> Vec<CachedBotMessage> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<CachedBotMessage>>(&raw).ok())
        .unwrap_or_default()
}

fn save_cached_bot_messages_to(path: &Path, items: &[ChatItem]) {
    let msgs: Vec<CachedBotMessage<&str>> = items
        .iter()
        .filter_map(|item| match item {
            ChatItem::User(t) if !t.trim().is_empty() && !is_internal_bot_prompt(t) => {
                Some(CachedBotMessage {
                    role: "user",
                    text: t,
                })
            }
            ChatItem::Assistant(t) if !t.trim().is_empty() => Some(CachedBotMessage {
                role: "assistant",
                text: t,
            }),
            ChatItem::Notice(t) if !t.trim().is_empty() && !is_internal_bot_notice(&t) => Some(CachedBotMessage {
                role: "notice",
                text: t,
            }),
            _ => None,
        })
        .collect();
    if msgs.is_empty() {
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec(&msgs) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &json).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

fn cached_to_chat_items(msgs: Vec<CachedBotMessage>) -> Vec<ChatItem> {
    msgs.into_iter()
        .map(|m| match m.role.as_str() {
            "user" => ChatItem::User(m.text),
            "notice" => ChatItem::Notice(m.text),
            _ => ChatItem::Assistant(m.text),
        })
        .collect()
}

fn paint_top_fade(painter: &Painter, r: Rect, bg: Color32) {
    let top = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 245);
    let bot = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 0);
    let mut mesh = Mesh::default();
    mesh.vertices = vec![
        epaint::Vertex { pos: r.left_top(), uv: epaint::WHITE_UV, color: top },
        epaint::Vertex { pos: r.right_top(), uv: epaint::WHITE_UV, color: top },
        epaint::Vertex { pos: r.right_bottom(), uv: epaint::WHITE_UV, color: bot },
        epaint::Vertex { pos: r.left_bottom(), uv: epaint::WHITE_UV, color: bot },
    ];
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    painter.add(Shape::mesh(mesh));
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ActiveBot {
    Cloud(String),
    Local(String),
}

#[derive(Clone)]
pub enum AvatarState {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub enum BotAsyncResult {
    Avatar { url: String, bytes: Result<Vec<u8>, String> },
    Picture {
        choice: (u8, usize, usize),
        result: Result<(String, String), String>,
    },
    Detail { bot_id: String, result: Result<cloud::BotDetail, String> },
    Templates(Result<Vec<cloud::BotTemplate>, String>),
    CreatedBot(Result<cloud::Bot, String>),
    EnsuredSession { bot_id: String, result: Result<String, String> },
    Mutation { bot_id: String, notice: Result<String, String>, refresh_detail: bool, refresh_snapshot: bool },
}

#[derive(Default)]
struct BubbleLayout {
    key: Option<Id>,
    width: Option<f32>,
    size: chat::RowSize,
}

impl BubbleLayout {
    fn width(&mut self, ui: &Ui, body: &str, max_width: f32) -> f32 {
        *self
            .width
            .get_or_insert_with(|| chat_markdown::bubble_width(ui, body, max_width))
    }
}

pub struct BotsPageState {
    pub active: Option<ActiveBot>,
    pub sidebar_open: bool,
    pub settings_open: bool,
    pub dm_expanded: bool,
    pub snoozed_expanded: bool,
    pub sessions_done_expanded: bool,
    pub show_archived: bool,
    pub show_activity: bool,
    pub details: HashMap<String, cloud::BotDetail>,
    pub detail_errors: HashMap<String, String>,
    pub loading_detail: HashSet<String>,
    pub avatars: HashMap<String, AvatarState>,
    pub templates: Vec<cloud::BotTemplate>,
    pub loading_templates: bool,
    pub templates_modal: bool,
    pub create_modal: bool,
    pub create_local: bool,
    pub create_step: u8,
    pub create_search: String,
    pub create_avatar_tab: u8,
    pub create_cog: usize,
    pub create_icon: usize,
    pub create_color: usize,
    pub create_upload_path: Option<PathBuf>,
    pub create_upload_tex: Option<TextureHandle>,
    pub create_error: String,
    pub creating_cloud: bool,
    pub create_name: String,
    pub create_template_id: Option<String>,
    pub create_instructions: String,
    /// Pictures picked here that still have to be written to the preferences.
    pub new_avatars: Vec<(String, (u8, usize, usize))>,
    pub picture_open: bool,
    pub settings_name_buf: String,
    pub settings_name_synced_for: String,
    pub settings_budget_buf: String,
    pub settings_budget_synced_for: String,
    pub selected_memory_path: String,
    pub(super) narrow_picker: bool,
    pub local_hands_open: bool,
    pub ensuring_session: Option<String>,
    pub pending_first_message: Option<(String, String, Vec<crate::attachments::Attachment>)>,
    pub rx: Option<Receiver<BotAsyncResult>>,
    pub tx: Option<Sender<BotAsyncResult>>,
    pub scroll_to_bottom: bool,
    pub ready_session_to_open: Option<(String, String)>,
    pub cached_bot_id: String,
    pub cached_messages: Vec<ChatItem>,
    pub last_saved_sig: (String, usize, usize),
    bubbles: Vec<BubbleLayout>,
    pub live_reasoning_open: bool,
    anim_bot_id: String,
    anim_seen: usize,
    anim_start: HashMap<usize, f64>,
}

impl BotsPageState {
    pub fn active_cloud_bot_id(&self) -> Option<&str> {
        match &self.active {
            Some(ActiveBot::Cloud(id)) => Some(id.as_str()),
            _ => None,
        }
    }
}

impl Default for BotsPageState {
    fn default() -> Self {
        Self {
            active: None,
            sidebar_open: true,
            settings_open: false,
            dm_expanded: true,
            snoozed_expanded: false,
            sessions_done_expanded: false,
            show_archived: false,
            show_activity: false,
            details: HashMap::new(),
            detail_errors: HashMap::new(),
            loading_detail: HashSet::new(),
            avatars: HashMap::new(),
            templates: Vec::new(),
            loading_templates: false,
            templates_modal: false,
            create_modal: false,
            create_local: false,
            create_step: 0,
            create_search: String::new(),
            create_avatar_tab: 0,
            create_cog: 11,
            create_icon: 0,
            create_color: 5,
            create_upload_path: None,
            create_upload_tex: None,
            create_error: String::new(),
            creating_cloud: false,
            create_name: String::new(),
            create_template_id: None,
            create_instructions: String::new(),
            new_avatars: Vec::new(),
            picture_open: false,
            settings_name_buf: String::new(),
            settings_name_synced_for: String::new(),
            settings_budget_buf: String::new(),
            settings_budget_synced_for: String::new(),
            selected_memory_path: String::new(),
            narrow_picker: false,
            local_hands_open: false,
            ensuring_session: None,
            pending_first_message: None,
            rx: None,
            tx: None,
            scroll_to_bottom: true,
            ready_session_to_open: None,
            cached_bot_id: String::new(),
            cached_messages: Vec::new(),
            last_saved_sig: (String::new(), 0, 0),
            bubbles: Vec::new(),
            live_reasoning_open: false,
            anim_bot_id: String::new(),
            anim_seen: 0,
            anim_start: HashMap::new(),
        }
    }
}

impl BotsPageState {
    pub fn forget_layout(&mut self) {
        self.bubbles.clear();
    }

    fn load_cached_chat(&mut self, id: &str) {
        self.bubbles.clear();
        if self.cached_bot_id != id {
            self.cached_bot_id = id.to_owned();
            self.cached_messages = bot_cache_path(id)
                .map(|p| cached_to_chat_items(load_cached_bot_messages_from(&p)))
                .unwrap_or_default();
        }
    }

    pub fn ensure_channel(&mut self) -> Sender<BotAsyncResult> {
        if self.tx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.tx = Some(tx);
            self.rx = Some(rx);
        }
        self.tx.as_ref().expect("channel initialized").clone()
    }

    fn spawn<F>(&mut self, ctx: &Context, f: F)
    where
        F: FnOnce() -> BotAsyncResult + Send + 'static,
    {
        let tx = self.ensure_channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    pub fn request_avatar(&mut self, ctx: &Context, url: &str) {
        if url.is_empty() || self.avatars.contains_key(url) {
            return;
        }
        self.avatars.insert(url.to_string(), AvatarState::Loading);
        let url_owned = url.to_string();
        self.spawn(ctx, move || BotAsyncResult::Avatar {
            url: url_owned.clone(),
            bytes: cloud::curl_bytes(&url_owned),
        });
    }

    pub fn request_detail(&mut self, ctx: &Context, bot: &cloud::Bot) {
        if self.loading_detail.contains(&bot.id) {
            return;
        }
        self.detail_errors.remove(&bot.id);
        self.loading_detail.insert(bot.id.clone());
        let id = bot.id.clone();
        let org = bot.org_id.clone();
        let board = bot.inbox_board_id.clone();
        self.spawn(ctx, move || BotAsyncResult::Detail {
            bot_id: id.clone(),
            result: cloud::fetch_bot_detail(&id, &org, &board),
        });
    }

    pub fn request_templates(&mut self, ctx: &Context, org_id: String) {
        if self.loading_templates {
            return;
        }
        self.loading_templates = true;
        self.spawn(ctx, move || BotAsyncResult::Templates(cloud::fetch_bot_templates(&org_id)));
    }

    /// Kind, shape and color of the picture selected in the picker.
    fn avatar_choice(&self) -> (u8, usize, usize) {
        match self.create_avatar_tab {
            1 => (1, self.create_icon, self.create_color),
            2 if self.create_upload_path.is_some() => (2, 0, 0),
            _ => (0, self.create_cog, self.create_color),
        }
    }

    /// Work that turns the selected picture into a PNG and, for a cog, its name.
    fn avatar_file(&self) -> impl FnOnce() -> Result<(Vec<u8>, Option<String>), String> + Send + 'static {
        let (kind, shape, color) = self.avatar_choice();
        let path = self.create_upload_path.clone();
        move || {
            let png = match kind {
                0 => cogs::cog_png(shape, color),
                1 => cogs::icon_png(BOT_ICON_CHOICES[shape % BOT_ICON_CHOICES.len()], color),
                _ => path.and_then(|path| square_png(&path)),
            };
            let key = (kind == 0).then(|| cogs::avatar_key(shape, color));
            Ok((png.ok_or("Could not read this picture")?, key))
        }
    }

    pub fn create_cloud(&mut self, ctx: &Context, org_id: String, name: String, template_id: Option<String>) {
        self.creating_cloud = true;
        self.create_error.clear();
        let file = self.avatar_file();
        self.spawn(ctx, move || {
            // The picture goes first: without it Devin would assign one of its own.
            let result = file().and_then(|(png, key)| {
                let url = cloud::upload_bot_avatar(&org_id, &png, key.as_deref())
                    .map_err(|e| format!("The picture could not be uploaded. {e}"))?;
                cloud::create_cloud_bot(&org_id, &name, template_id.as_deref(), &url)
            });
            BotAsyncResult::CreatedBot(result)
        });
    }

    fn save_cloud_avatar(&mut self, ctx: &Context, bot: &cloud::Bot) {
        let file = self.avatar_file();
        let choice = self.avatar_choice();
        let (id, org) = (bot.id.clone(), bot.org_id.clone());
        self.spawn(ctx, move || BotAsyncResult::Picture {
            choice,
            result: file().and_then(|(png, key)| {
                let url = cloud::upload_bot_avatar(&org, &png, key.as_deref())?;
                cloud::patch_bot(&id, &org, serde_json::json!({ "avatar_url": url }))?;
                Ok((id, url))
            }),
        });
    }

    /// Keep an uploaded picture for a local bot next to its messages.
    fn save_local_avatar(&mut self, ctx: &Context, bot_id: &str) {
        let choice = self.avatar_choice();
        self.new_avatars.push((bot_id.to_owned(), choice));
        self.avatars.remove(&format!("local:{bot_id}"));
        if choice.0 == 2 {
            let file = self.avatar_file();
            let id = bot_id.to_owned();
            self.avatars.insert(format!("local:{id}"), AvatarState::Loading);
            self.spawn(ctx, move || BotAsyncResult::Avatar {
                bytes: file().and_then(|(png, _)| {
                    let path = local_avatar_path(&id).ok_or("No data folder")?;
                    if let Some(dir) = path.parent() {
                        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                    }
                    fs::write(path, &png).map_err(|e| e.to_string())?;
                    Ok(png)
                }),
                url: format!("local:{id}"),
            });
        }
    }

    fn request_local_avatar(&mut self, ctx: &Context, bot_id: &str) {
        let key = format!("local:{bot_id}");
        if self.avatars.contains_key(&key) {
            return;
        }
        self.avatars.insert(key.clone(), AvatarState::Loading);
        let path = local_avatar_path(bot_id);
        self.spawn(ctx, move || BotAsyncResult::Avatar {
            url: key,
            bytes: path
                .ok_or("No data folder".to_owned())
                .and_then(|path| fs::read(path).map_err(|e| e.to_string())),
        });
    }

    pub fn ensure_session(&mut self, ctx: &Context, bot: &cloud::Bot, first_message: Option<String>) {
        if self.ensuring_session.as_deref() == Some(bot.id.as_str()) {
            return;
        }
        self.ensuring_session = Some(bot.id.clone());
        let id = bot.id.clone();
        let org = bot.org_id.clone();
        self.spawn(ctx, move || BotAsyncResult::EnsuredSession {
            bot_id: id.clone(),
            result: cloud::ensure_bot_session(&id, &org, first_message.as_deref()),
        });
    }

    pub fn mutate<F>(&mut self, ctx: &Context, bot_id: String, refresh_detail: bool, refresh_snapshot: bool, f: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        self.spawn(ctx, move || BotAsyncResult::Mutation {
            bot_id,
            notice: f(),
            refresh_detail,
            refresh_snapshot,
        });
    }

    pub fn poll(&mut self, ctx: &Context, cloud: &mut cloud::CloudState, notice: &mut String) -> Option<String> {
        let mut created = None;
        let mut events = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                BotAsyncResult::Avatar { url, bytes } => {
                    self.avatars.insert(url.clone(), match bytes {
                        Ok(bytes) => match image::load_from_memory(&bytes) {
                            Ok(img) => {
                                let rgba = img.to_rgba8();
                                let (w, h) = rgba.dimensions();
                                let color = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                                AvatarState::Ready(ctx.load_texture(format!("bot_avatar_{url}"), color, TextureOptions::LINEAR))
                            }
                            Err(_) => AvatarState::Failed,
                        },
                        Err(_) => AvatarState::Failed,
                    });
                }
                BotAsyncResult::Detail { bot_id, result } => {
                    self.loading_detail.remove(&bot_id);
                    match result {
                        Ok(detail) => {
                            self.detail_errors.remove(&bot_id);
                            if !detail.devin_id.is_empty()
                                && let Some(bot) = cloud.snap.bots.iter_mut().find(|b| b.id == bot_id)
                                && bot.devin_id.is_empty()
                            {
                                bot.devin_id = detail.devin_id.clone();
                            }
                            if matches!(&self.active, Some(ActiveBot::Cloud(id)) if id == &bot_id) {
                                if self.settings_name_synced_for != bot_id {
                                    self.settings_name_buf = detail.name.clone();
                                    self.settings_name_synced_for = bot_id.clone();
                                }
                                if self.settings_budget_synced_for != bot_id {
                                    self.settings_budget_buf = detail
                                        .budget
                                        .as_ref()
                                        .and_then(|b| b.effective_acu_limit.or(b.acu_limit))
                                        .map(|v| format!("{v:.2}"))
                                        .unwrap_or_default();
                                    self.settings_budget_synced_for = bot_id.clone();
                                }
                                if self.selected_memory_path.is_empty()
                                    && let Some(first) = detail.memory_files.first()
                                {
                                    self.selected_memory_path = first.path.clone();
                                }
                            }
                            self.details.insert(bot_id, detail);
                        }
                        Err(e) => {
                            self.detail_errors.insert(bot_id, e.clone());
                            *notice = format!("Could not load bot details: {e}");
                        }
                    }
                }
                BotAsyncResult::Picture { choice, result } => match result {
                    Ok((id, url)) => {
                        self.new_avatars.push((url.clone(), choice));
                        if let Some(bot) = cloud.snap.bots.iter_mut().find(|bot| bot.id == id) {
                            bot.avatar_url = url;
                        }
                        *notice = "Bot picture updated".into();
                        cloud.refresh(ctx.clone());
                    }
                    Err(e) => *notice = format!("Could not update the bot picture: {e}"),
                },
                BotAsyncResult::Templates(result) => {
                    self.loading_templates = false;
                    match result {
                        Ok(templates) => self.templates = templates,
                        Err(e) => *notice = format!("Could not load bot templates: {e}"),
                    }
                }
                BotAsyncResult::CreatedBot(result) => match result {
                    Ok(bot) => {
                        self.creating_cloud = false;
                        self.create_error.clear();
                        self.create_modal = false;
                        self.create_step = 0;
                        if !bot.avatar_url.is_empty() {
                            self.new_avatars.push((bot.avatar_url.clone(), self.avatar_choice()));
                        }
                        self.create_name.clear();
                        self.create_instructions.clear();
                        self.create_search.clear();
                        self.create_upload_path = None;
                        self.create_upload_tex = None;
                        self.create_template_id = None;
                        created = Some(bot.id.clone());
                        cloud.snap.bots.retain(|existing| existing.id != bot.id);
                        cloud.snap.bots.push(bot);
                        cloud.refresh(ctx.clone());
                    }
                    Err(e) => {
                        self.creating_cloud = false;
                        self.create_error = format!("Could not create bot: {e}");
                        *notice = self.create_error.clone();
                    }
                },
                BotAsyncResult::EnsuredSession { bot_id, result } => {
                    self.ensuring_session = None;
                    match result {
                        Ok(devin_id) => {
                            if let Some(bot) = cloud.snap.bots.iter_mut().find(|b| b.id == bot_id) {
                                bot.devin_id = devin_id.clone();
                            }
                            self.ready_session_to_open = Some((bot_id, devin_id));
                        }
                        Err(e) => {
                            *notice = format!("Could not start bot session: {e}");
                        }
                    }
                }
                BotAsyncResult::Mutation { bot_id, notice: result, refresh_detail, refresh_snapshot } => {
                    match result {
                        Ok(msg) if !msg.is_empty() => *notice = msg,
                        Ok(_) => {}
                        Err(e) => *notice = e,
                    }
                    if refresh_snapshot {
                        cloud.refresh(ctx.clone());
                    }
                    if refresh_detail && let Some(bot) = cloud.snap.bots.iter().find(|b| b.id == bot_id).cloned() {
                        self.request_detail(ctx, &bot);
                    }
                }
            }
        }
        created
    }
}

/// Flattens markdown enough for one clean sidebar preview line.
pub fn strip_markdown_preview(input: &str) -> String {
    let mut s = input.replace('\r', " ");
    s = s.replace('\n', " ");
    for sep in ["**", "__", "```", "`"] {
        s = s.replace(sep, "");
    }
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        if let Some(close_rel) = rest[at..].find("](") {
            let close = at + close_rel;
            out.push_str(&rest[at + 1..close]);
            if let Some(end_rel) = rest[close + 2..].find(')') {
                rest = &rest[close + 2 + end_rel + 1..];
                continue;
            }
        }
        out.push('[');
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn split_inbox_tickets(board: &cloud::BotInboxBoard) -> (Vec<cloud::BotInboxTicket>, Vec<cloud::BotInboxTicket>, Vec<cloud::BotInboxTicket>) {
    let mut needs = Vec::new();
    let mut snoozed = Vec::new();
    let mut done = Vec::new();
    for ticket in &board.tickets {
        match ticket.status_category.as_str() {
            "backlog" => snoozed.push(ticket.clone()),
            "completed" | "canceled" => done.push(ticket.clone()),
            _ => needs.push(ticket.clone()),
        }
    }
    (needs, snoozed, done)
}

fn format_chat_timestamp(iso: &str) -> String {
    use chrono::{Datelike, Local, Timelike};
    let Some(dt) = cloud::parse_time(iso) else {
        return String::new();
    };
    let local = dt.with_timezone(&Local);
    let today = Local::now().date_naive();
    let date = local.date_naive();
    let day_label = if date == today {
        "Today".to_string()
    } else if Some(date) == today.pred_opt() {
        "Yesterday".to_string()
    } else {
        format!("{} {}", local.format("%b"), local.day())
    };
    let (pm, hour12) = local.hour12();
    format!("{day_label} {hour12}:{:02} {}", local.minute(), if pm { "PM" } else { "AM" })
}

fn match_needs_you_ticket<'a>(
    body: &str,
    needs: &'a [cloud::BotInboxTicket],
) -> Option<&'a cloud::BotInboxTicket> {
    let body_lower = body.to_lowercase();
    let body_words: HashSet<&str> = body_lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    needs.iter().find(|ticket| {
        let title_lower = ticket.title.trim().to_lowercase();
        if title_lower.chars().count() < 6 {
            return false;
        }
        if body_lower.contains(&title_lower) {
            return true;
        }
        let words: Vec<&str> = title_lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        if words.len() < 3 {
            return false;
        }
        let hits = words.iter().filter(|w| body_words.contains(**w)).count();
        hits >= 3 && hits * 5 >= words.len() * 3
    })
}

fn group_bot_sessions(
    sessions: &[cloud::CloudSession],
    linked: &[String],
) -> (Vec<(String, Vec<cloud::CloudSession>)>, Vec<cloud::CloudSession>) {
    let mut groups: Vec<(String, Vec<cloud::CloudSession>)> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut done = Vec::new();
    for session in sessions {
        if session.done {
            done.push(session.clone());
            continue;
        }
        let key = if session.space.trim().is_empty() {
            "Active".to_string()
        } else {
            session.space.trim().to_string()
        };
        let idx = *positions.entry(key.clone()).or_insert_with(|| {
            let next = groups.len();
            groups.push((key, Vec::new()));
            next
        });
        groups[idx].1.push(session.clone());
    }
    for (_, rows) in &mut groups {
        rows.sort_by_key(|s| !linked.contains(&s.id));
    }
    (groups, done)
}

fn bot_mode_summary(modes: &cloud::BotModes) -> String {
    let orch_raw = modes.orchestrator_devin_mode.as_deref().unwrap_or("normal");
    let orch = cloud::format_devin_mode(orch_raw);
    let default = cloud::format_devin_mode(&modes.default_devin_mode);
    if default.is_empty() || default.eq_ignore_ascii_case(&orch) {
        orch
    } else {
        format!("{orch} / {default}")
    }
}

fn paint_grid_icon(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let gap = size * 0.16;
    let cell = (size - gap) * 0.5;
    let start = c - Vec2::splat(size * 0.5);
    for row in 0..2 {
        for col in 0..2 {
            let pos = start + vec2(col as f32 * (cell + gap), row as f32 * (cell + gap));
            p.rect_stroke(
                Rect::from_min_size(pos, Vec2::splat(cell)),
                1.4,
                Stroke::new(1.2, color),
                StrokeKind::Inside,
            );
        }
    }
}

fn paint_star_icon(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.;
        let rad = if i % 2 == 0 { r } else { r * 0.44 };
        pts.push(c + vec2(angle.cos() * rad, angle.sin() * rad));
    }
    p.add(Shape::closed_line(pts, Stroke::new(1.2, color)));
}

fn paint_signal_bars(p: &Painter, c: Pos2, filled: usize, color: Color32, dim: Color32) {
    let heights = [4.0_f32, 7.2, 10.5];
    let bottom = c.y + 5.2;
    for (i, h) in heights.iter().enumerate() {
        let x = c.x - 4. + i as f32 * 4.;
        let ink = if i < filled { color } else { dim };
        p.line_segment([pos2(x, bottom), pos2(x, bottom - h)], Stroke::new(1.6, ink));
    }
}

fn orchestrator_row(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    chevron: bool,
    draw_icon: impl FnOnce(&Painter, Pos2, Color32),
) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    let fill = if selected {
        theme::tint(14)
    } else {
        motion::hover_fill(ui.ctx(), &resp, 14)
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(r, 7, fill);
    }
    let icon_color = if selected { theme::fg() } else { theme::sub() };
    draw_icon(ui.painter(), pos2(r.left() + 14., r.center().y), icon_color);
    text_fit(
        ui,
        pos2(r.left() + 29., r.center().y - 7.5),
        label,
        12.5,
        if selected { theme::fg() } else { theme::fg2() },
        r.width() - 56.,
    );
    if selected {
        snapicon::paint(ui.painter(), pos2(r.right() - 14., r.center().y), Icon::Check, 12., theme::fg2(), 0.);
    } else if chevron {
        art::chevron(ui.painter(), pos2(r.right() - 12., r.center().y), vec2(1., 0.), theme::sub());
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn bot_accent(bot: Option<&cloud::Bot>) -> Color32 {
    bot.and_then(|b| cloud::extract_bot_accent_rgb(&b.avatar_url))
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or_else(theme::primary)
}

fn icon_button(ui: &mut Ui, r: Rect, icon: Icon, tip: &str, salt: &str) -> Response {
    let resp = hit(ui, r, salt).on_hover_text(tip);
    art::icon_resp(ui, r.center(), icon, 12.5, theme::fg2(), &resp);
    resp
}

fn paint_monogram(ui: &Ui, center: Pos2, radius: f32, name: &str, color: Color32) {
    ui.painter().circle_filled(center, radius, color.gamma_multiply(if theme::is_light() { 0.18 } else { 0.34 }));
    ui.painter().circle_stroke(center, radius, Stroke::new(1., color.gamma_multiply(0.55)));
    let initial = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('B').to_uppercase().to_string();
    ui.painter().text(center, Align2::CENTER_CENTER, initial, semi(radius * 0.9), color);
}

fn paint_avatar(
    ui: &Ui,
    state: Option<&AvatarState>,
    center: Pos2,
    radius: f32,
    name: &str,
    accent: Color32,
) {
    let r = Rect::from_center_size(center, vec2(radius * 2., radius * 2.));
    if let Some(AvatarState::Ready(texture)) = state {
        // Render transparent bot avatars unclipped so custom silhouettes (e.g. diamonds) keep their shape.
        ui.painter().image(
            texture.id(),
            r,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        paint_monogram(ui, center, radius, name, accent);
    }
}

const BOT_ICON_CHOICES: [Icon; 24] = [
    Icon::Bot, Icon::Zap, Icon::Code, Icon::Terminal, Icon::ShieldCheck, Icon::Globe,
    Icon::Wrench, Icon::Monitor, Icon::Cloud, Icon::GitPr, Icon::BookOpen, Icon::MessageCircle,
    Icon::Clock, Icon::Calendar, Icon::Folder, Icon::FileText, Icon::Users, Icon::User,
    Icon::Eye, Icon::Search, Icon::Link, Icon::Repeat, Icon::CircleCheck, Icon::Home,
];

fn cog_caption(cog: usize, tab: u8) -> &'static str {
    if tab == 2 {
        return "Looking unique!";
    }
    match cog % 6 {
        0 => "Looking sharp!",
        1 => "Ready to roll!",
        2 => "Built for speed!",
        3 => "Good vibes!",
        4 => "Clean and crisp!",
        _ => "Looking sleek!",
    }
}

/// A picture cropped to a square of at most 512 pixels.
fn square_png(path: &Path) -> Option<Vec<u8>> {
    let image = image::load_from_memory(&fs::read(path).ok()?).ok()?;
    let side = image.width().min(image.height());
    let (x, y) = ((image.width() - side) / 2, (image.height() - side) / 2);
    let mut image = image.crop_imm(x, y, side, side);
    if side > 512 {
        image = image.resize_exact(512, 512, image::imageops::FilterType::Triangle);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn template_tagline(tpl: &cloud::BotTemplate) -> String {
    match tpl.template_id.as_str() {
        "lead-software-factory" => "Pull requests you merge".into(),
        "lead-product-engineer" => "Builds features and fixes bugs".into(),
        "lead-security-bot" => String::new(),
        "lead-anomaly-watcher" => "Flags unusual product data".into(),
        "lead-code-reaper" => "Removes dead code".into(),
        "lead-workflow-importer" => "Takes over an existing agent".into(),
        "lead-chief-of-staff" => "Updates and follow-ups".into(),
        _ => tpl
            .description
            .split('.')
            .next()
            .map(|s| short(s.trim(), 34))
            .unwrap_or_default(),
    }
}

fn paint_template_icon(p: &Painter, center: Pos2, size: f32, slug: &str) {
    let (bg, icon) = match slug {
        "software-factory" => (Color32::from_rgb(0x2d, 0x9c, 0xdb), Icon::Monitor),
        "product-engineer" => (Color32::from_rgb(0x6e, 0x7b, 0xf2), Icon::Code),
        "security-engineer" => (Color32::from_rgb(0xf2, 0x6b, 0x1d), Icon::ShieldCheck),
        "anomaly-watcher" => (Color32::from_rgb(0xd9, 0x77, 0x36), Icon::Zap),
        "code-reaper" => (Color32::from_rgb(0xc4, 0x45, 0x9d), Icon::Trash),
        "workflow-importer" => (Color32::from_rgb(0x52, 0x82, 0xf5), Icon::Repeat),
        "chief-of-staff" => (Color32::from_rgb(0x6b, 0x72, 0x80), Icon::Users),
        "devindash" => (Color32::from_rgb(0xea, 0x43, 0x35), Icon::Zap),
        _ => (Color32::from_rgb(0x4c, 0x8d, 0xf6), Icon::Bot),
    };
    let box_r = Rect::from_center_size(center, Vec2::splat(size));
    p.rect_filled(box_r, size * 0.24, bg.gamma_multiply(0.24));
    p.rect_stroke(
        box_r,
        size * 0.24,
        Stroke::new(1., bg.gamma_multiply(0.7)),
        StrokeKind::Inside,
    );
    snapicon::paint(p, center, icon, size * 0.56, bg, 0.);
}

fn paint_custom_bot_cluster(ui: &Ui, center: Pos2, scale: f32) {
    for (x, y, size, cog, color) in [
        (-80., -46., 76., 7, 9),
        (74., -46., 80., 12, 6),
        (-78., 30., 84., 13, 2),
        (84., 26., 80., 5, 0),
        (-2., 6., 118., 11, 5),
    ] {
        let at = center + vec2(x, y) * scale;
        let seed = format!("cluster{cog}");
        cogs::paint(ui, at, size * scale, cog, color, Mood::Idle, &seed);
    }
}

/// An icon avatar on its tinted disc. The icon plays its motion when hovered.
fn paint_icon_avatar(ui: &Ui, center: Pos2, radius: f32, icon: usize, color: usize, seed: &str) {
    let ink = cogs::COLORS[color % cogs::COLORS.len()];
    let bounds = Rect::from_center_size(center, Vec2::splat(radius * 2.));
    let id = Id::unique(("icon_avatar", seed, radius.to_bits()));
    let phase = snapicon::hover_phase(ui.ctx(), id, ui.rect_contains_pointer(bounds), false, 0.6);
    let radius = radius * (1. + 0.06 * (phase * std::f32::consts::PI).sin());
    ui.painter().circle_filled(center, radius, ink.gamma_multiply(0.22));
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(1.2, ink.gamma_multiply(0.65)));
    let icon = BOT_ICON_CHOICES[icon % BOT_ICON_CHOICES.len()];
    snapicon::paint(ui.painter(), center, icon, radius * 1.05, ink, phase);
}

/// The face of a bot. Cogs and icons are drawn live; anything else shows its picture.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_bot_avatar(
    ui: &Ui,
    avatars: &HashMap<String, AvatarState>,
    picked: &HashMap<String, (u8, usize, usize)>,
    bot_id: &str,
    avatar_url: &str,
    center: Pos2,
    radius: f32,
    name: &str,
    accent: Color32,
    mood: Mood,
) {
    let choice = cogs::from_url(avatar_url)
        .map(|(cog, color)| (0, cog, color))
        .or_else(|| picked.get(if avatar_url.is_empty() { bot_id } else { avatar_url }).copied());
    match choice {
        Some((0, cog, color)) => {
            cogs::paint(ui, center, radius * 2.15, cog, color, mood, bot_id);
        }
        Some((1, icon, color)) => paint_icon_avatar(ui, center, radius, icon, color, bot_id),
        _ => {
            let ready = |key: &str| avatars.get(key).filter(|s| matches!(s, AvatarState::Ready(_)));
            let state = ready(avatar_url).or_else(|| ready(&format!("local:{bot_id}")));
            paint_avatar(ui, state, center, radius, name, accent);
        }
    }
}

/// Where the picture of a local bot is kept.
fn local_avatar_path(bot_id: &str) -> Option<PathBuf> {
    Some(bot_cache_path(bot_id)?.with_extension("png"))
}

impl App {
    pub fn active_cloud_bot_id(&self) -> Option<&str> {
        match &self.bots_page.active {
            Some(ActiveBot::Cloud(id)) => Some(id),
            _ => None,
        }
    }

    fn active_cloud_bot(&self) -> Option<cloud::Bot> {
        let id = self.active_cloud_bot_id()?;
        self.cloud.snap.bots.iter().find(|b| b.id == id).cloned()
    }

    fn active_local_bot(&self) -> Option<LocalBot> {
        match &self.bots_page.active {
            Some(ActiveBot::Local(id)) => self.prefs.bots.iter().find(|b| &b.id == id).cloned(),
            _ => None,
        }
    }

    pub fn poll_bots_page(&mut self) {
        let ctx = self.ctx.clone();
        if let Some(id) = self.bots_page.poll(&ctx, &mut self.cloud, &mut self.notice)
            && self.view == View::Bots
        {
            self.select_cloud_bot(&id);
        }
        if !self.bots_page.new_avatars.is_empty() {
            let picked = std::mem::take(&mut self.bots_page.new_avatars);
            self.prefs.bot_avatars.extend(picked);
            self.save_prefs();
        }
        if self.view == View::Bots && self.chat.connected && !self.chat.items.is_empty() {
            let matched_bot = match &self.bots_page.active {
                Some(ActiveBot::Cloud(id)) => self
                    .cloud
                    .snap
                    .bots
                    .iter()
                    .find(|b| &b.id == id && !b.devin_id.is_empty() && self.chat.id.as_deref() == Some(b.devin_id.as_str()))
                    .map(|b| b.id.clone()),
                Some(ActiveBot::Local(id)) if self.chat.id.as_deref() == Some(id.as_str()) => {
                    Some(id.clone())
                }
                None => None,
                _ => None,
            };
            if let Some(bot_id) = matched_bot {
                let last_len = self
                    .chat
                    .items
                    .last()
                    .map(|it| match it {
                        ChatItem::User(s) | ChatItem::Assistant(s) | ChatItem::Notice(s) => s.len(),
                        ChatItem::Image(picture) => picture.revision(),
                        ChatItem::Thought { text, .. } => text.len(),
                        ChatItem::Tool(t) => t.output.len() + t.title.len(),
                    })
                    .unwrap_or(0);
                let sig = (bot_id.clone(), self.chat.items.len(), last_len);
                if sig != self.bots_page.last_saved_sig {
                    self.bots_page.last_saved_sig = sig;
                    if let Some(path) = bot_cache_path(&bot_id) {
                        save_cached_bot_messages_to(&path, &self.chat.items);
                    }
                    self.bots_page.cached_bot_id = bot_id;
                    self.bots_page.cached_messages = self.chat.items.clone();
                }
            }
        }
        if self.bots_page.ensuring_session.is_none() {
            self.finish_bot_start();
        }
        // A detail or snapshot refresh can discover an existing session while
        // the user is typing, including while another bot is starting.
        if self.view == View::Bots
            && self.selected.is_none()
            && let Some(id) = &self.chat.draft_bot
            && self.bots_page.ensuring_session.as_ref() != Some(id)
            && let Some(bot) = self.active_cloud_bot()
            && bot.id == *id
            && !bot.devin_id.is_empty()
        {
            self.open_bot_session(bot);
        }
    }

    fn finish_bot_start(&mut self) {
        let ready = self.bots_page.ready_session_to_open.take();
        let Some((bot_id, message, files)) = self.bots_page.pending_first_message.take() else {
            return;
        };
        if self.view != View::Bots
            || self.active_cloud_bot_id() != Some(&bot_id)
            || self.chat.draft_bot.as_ref() != Some(&bot_id)
        {
            self.recover_bot_draft(bot_id, message, files);
            return;
        }
        let Some((_, devin_id)) = ready.filter(|(id, _)| id == &bot_id) else {
            self.restore_prompt(message, files);
            return;
        };
        let Some(bot) = self.active_cloud_bot() else {
            self.restore_prompt(message, files);
            return;
        };
        self.selected = Some(Selection::Cloud(devin_id.clone()));
        self.connect_cloud_session_in_org(
            Some(bot.org_id.clone()),
            Some(devin_id),
            bot.name,
            message,
            files,
        );
    }

    pub fn open_bots_page(&mut self) {
        self.goto_view(View::Bots);
        self.resume_bot();
    }

    pub(super) fn resume_bot(&mut self) {
        if let Some(bot) = self.active_cloud_bot() {
            self.select_cloud_bot(&bot.id);
            return;
        }
        if let Some(bot) = self.active_local_bot() {
            self.select_local_bot(bot);
            return;
        }
        self.bots_page.active = None;
        if let Some(id) = self
            .cloud
            .snap
            .bots
            .iter()
            .find(|b| !b.archived && !b.hidden)
            .map(|bot| bot.id.clone())
        {
            self.select_cloud_bot(&id);
        } else if let Some(bot) = self
            .prefs
            .bots
            .iter()
            .find(|b| !b.archived && b.folder.is_dir())
            .cloned()
        {
            self.select_local_bot(bot);
        }
    }

    pub fn open_cloud_bot_page(&mut self, id: &str) {
        self.goto_view(View::Bots);
        self.select_cloud_bot(id);
    }

    pub fn select_cloud_bot(&mut self, id: &str) {
        self.bots_page.narrow_picker = false;
        let Some(bot) = self.cloud.snap.bots.iter().find(|b| b.id == id).cloned() else {
            self.notice = "That cloud bot is not loaded yet.".into();
            return;
        };
        self.bots_page.active = Some(ActiveBot::Cloud(bot.id.clone()));
        self.bots_page.load_cached_chat(id);
        self.bots_page.selected_memory_path.clear();
        self.bots_page.settings_name_synced_for.clear();
        self.bots_page.settings_budget_synced_for.clear();
        self.bots_page.request_detail(&self.ctx.clone(), &bot);
        if !bot.avatar_url.is_empty() {
            self.bots_page.request_avatar(&self.ctx.clone(), &bot.avatar_url);
        }
        if bot.is_unread && !bot.chat_id.is_empty() {
            let chat_id = bot.chat_id.clone();
            let org = bot.org_id.clone();
            self.bots_page.mutate(&self.ctx.clone(), bot.id.clone(), false, true, move || {
                cloud::mark_bot_chat_read(&chat_id, &org).map(|_| String::new())
            });
        }
        if bot.devin_id.is_empty() {
            if self.chat.draft_bot.as_deref() == Some(id) {
                self.selected = None;
                return;
            }
            if let Some(index) = self
                .background
                .iter()
                .position(|tab| tab.chat.draft_bot.as_deref() == Some(id))
            {
                self.selected = None;
                self.activate_tab_in(index, true);
            } else {
                self.park_chat();
                self.selected = None;
                self.chat = agent::Chat::draft(bot.name);
                self.chat.draft_bot = Some(bot.id);
            }
            return;
        }
        self.open_bot_session(bot);
    }

    fn open_bot_session(&mut self, bot: cloud::Bot) {
        let sel = Selection::Cloud(bot.devin_id.clone());
        if !self.resume_tab_in(&sel, true) {
            self.selected = Some(sel);
            self.connect_cloud_session_in_org(
                Some(bot.org_id),
                Some(bot.devin_id),
                bot.name,
                String::new(),
                Vec::new(),
            );
        }
        self.restore_bot_draft(&bot.id);
    }

    pub fn select_local_bot(&mut self, bot: LocalBot) {
        self.bots_page.narrow_picker = false;
        let id = bot.id.clone();
        self.open_bot_in_view(bot, true);
        if self.selected == Some(Selection::Aicore(id.clone())) {
            self.bots_page.load_cached_chat(&id);
            self.bots_page.settings_name_synced_for.clear();
            self.bots_page.settings_budget_synced_for.clear();
            self.bots_page.active = Some(ActiveBot::Local(id));
        }
    }

    fn send_bot_prompt(&mut self) {
        let text = self.draft.trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            return;
        }
        if self.bots_page.ensuring_session.is_some() {
            self.notice = "Waiting for the bot session to start.".into();
            return;
        }
        let target = match self.bots_page.active.clone() {
            Some(ActiveBot::Cloud(_)) => {
                let Some(bot) = self.active_cloud_bot() else {
                    self.notice = "Cloud bot is not loaded.".into();
                    return;
                };
                if bot.devin_id.is_empty() {
                    if self.chat.draft_bot.as_ref() != Some(&bot.id) {
                        self.notice = "Reopen the bot before sending.".into();
                        return;
                    }
                    self.bots_page.pending_first_message = Some((
                        bot.id.clone(),
                        std::mem::take(&mut self.draft),
                        std::mem::take(&mut self.attachments),
                    ));
                    self.bots_page.ensure_session(&self.ctx, &bot, None);
                    self.notice = format!("Starting {}...", bot.name);
                    return;
                }
                Selection::Cloud(bot.devin_id)
            }
            Some(ActiveBot::Local(id)) => Selection::Aicore(id),
            None => {
                self.notice = "Choose a bot first.".into();
                return;
            }
        };
        if self.selected.as_ref() != Some(&target) || self.transport.is_none() {
            self.notice = "Reopen the bot to reconnect before sending.".into();
            return;
        }
        if self.chat.connected
            && !self.chat.supports_images
            && crate::attachments::has_image(&self.attachments)
        {
            self.notice = "This agent cannot accept images.".into();
            return;
        }
        self.bots_page.scroll_to_bottom = true;
        self.draft.clear();
        let files = std::mem::take(&mut self.attachments);
        self.send_chat_prompt(text, files);
    }

    fn ticket_action(&mut self, bot_id: String, board_id: String, ticket_id: String, action: &'static str, label: &'static str) {
        let org = self
            .cloud
            .snap
            .bots
            .iter()
            .find(|b| b.id == bot_id)
            .map(|b| b.org_id.clone())
            .unwrap_or_else(|| self.cloud.snap.billing.org_id.clone());
        self.bots_page.mutate(&self.ctx.clone(), bot_id, true, true, move || {
            let body = (action == "inbox-snooze-until").then(|| {
                serde_json::json!({
                    "until": (chrono::Utc::now() + chrono::Duration::hours(24)).to_rfc3339()
                })
            });
            cloud::inbox_ticket_action(&org, &board_id, &ticket_id, action, body).map(|_| label.to_string())
        });
    }
}

impl App {
    fn open_create_bot_wizard(&mut self) {
        self.bots_page.create_modal = true;
        self.bots_page.create_step = 0;
        self.bots_page.create_error.clear();
        self.bots_page.creating_cloud = false;
        if self.bots_page.templates.is_empty()
            && let Some(org_id) = self.active_cloud_org()
        {
            self.bots_page.request_templates(&self.ctx.clone(), org_id);
        }
    }

    pub fn bots_screen(&mut self, ui: &mut Ui, area: Rect) {
        if self.bots_page.active.is_none()
            && self
                .cloud
                .snap
                .bots
                .iter()
                .any(|b| !b.archived && !b.hidden)
        {
            self.resume_bot();
        }
        ui.painter().rect_filled(area, 0, theme::bg());
        let mut left = area;
        let drawer_t = motion::reveal(
            ui.ctx(),
            Id::unique("bots_settings_drawer"),
            self.bots_page.settings_open,
        );
        let drawer_w = 320. * drawer_t;
        if self.bots_page.settings_open && area.width() - 320. < 300. {
            self.bot_settings_drawer(ui, area);
            self.bot_modals(ui, area);
            return;
        }
        let side_t = motion::reveal(
            ui.ctx(),
            Id::unique("bots_sidebar_open"),
            self.bots_page.sidebar_open,
        );
        let target_side_w = if theme::desktop() {
            (area.width() - drawer_w - 320.).clamp(0., 256.)
        } else {
            236.
        };
        let side_w = if area.width() - drawer_w >= 520. {
            target_side_w * side_t
        } else {
            0.
        };
        if area.width() < 520. && (self.bots_page.narrow_picker || self.bots_page.active.is_none())
        {
            self.bots_sidebar(ui, area, true);
            self.bot_modals(ui, area);
            return;
        }
        if side_w > 1. {
            left.max.x = area.left() + side_w;
            let full_left = Rect::from_min_max(
                pos2(area.left() + side_w - target_side_w, area.top()),
                pos2(left.max.x, area.max.y),
            );
            let mut side_ui = ui.new_child(UiBuilder::new().id_salt("bots_side_anim").max_rect(full_left));
            side_ui.set_clip_rect(left);
            side_ui.multiply_opacity(side_t);
            self.bots_sidebar(&mut side_ui, full_left, false);
        }
        let mut center = Rect::from_min_max(pos2(area.left() + side_w, area.top()), area.max);
        if drawer_w > 1. {
            center.max.x -= drawer_w;
            let drawer = Rect::from_min_max(pos2(center.right(), area.top()), pos2(center.right() + 320., area.max.y));
            let mut dr_ui = ui.new_child(UiBuilder::new().id_salt("bots_drawer_anim").max_rect(drawer));
            dr_ui.set_clip_rect(Rect::from_min_max(pos2(center.right(), area.top()), area.max));
            dr_ui.multiply_opacity(drawer_t);
            self.bot_settings_drawer(&mut dr_ui, drawer);
        }
        if self.bots_page.active.is_none() {
            self.bots_page.sidebar_open = true;
            if self.loading_bots() {
                art::devin_logo_sized(ui.painter(), center.center(), 44., theme::desktop_card());
                self.bot_loading_preview(ui, center);
            } else {
                ui.painter().text(center.center(), Align2::CENTER_CENTER,
                    "Select or create a bot", semi(14.), theme::sub());
            }
        } else {
            self.bot_chat_area(ui, center, area.width() < 520.);
        }
        self.bot_modals(ui, area);
    }

    fn loading_bots(&self) -> bool {
        theme::desktop()
            && self.cloud.loading
            && self.cloud.snap.bots.is_empty()
            && self.prefs.bots.is_empty()
    }

    fn bot_loading_preview(&self, ui: &Ui, area: Rect) {
        if area.height() < 320. {
            return;
        }
        let p = ui.painter();
        let fill = theme::desktop_card();
        let avatar = Rect::from_center_size(area.center_top() + vec2(0., 39.), Vec2::splat(60.));
        p.rect_filled(avatar, 14, fill);
        p.rect_filled(
            Rect::from_center_size(avatar.center_bottom() + vec2(0., 22.), vec2(98., 32.)),
            16,
            fill,
        );

        // Reserve the composer without binding the previous session's draft to an unknown bot.
        let width = (area.width() - 20.).min(712.);
        let layout = Composer::session(width, true);
        let height = layout.height(ui, width, "", false, 0.);
        let field = Rect::from_center_size(
            area.center_bottom() - vec2(0., 9. + height / 2.),
            vec2(width, height),
        );
        p.rect_filled(field, layout.radius, fill);
        p.rect_stroke(
            field,
            layout.radius,
            Stroke::new(1., theme::border()),
            StrokeKind::Inside,
        );
        p.rect_filled(
            rect(field.min + vec2(18., 20.), 172_f32.min(width - 36.), 12.),
            5,
            theme::tint(16),
        );
        let y = layout.toolbar_top(field) + 14.;
        for x in [
            field.left() + 27.,
            field.left() + 55.,
            field.right() - 82.,
            field.right() - 54.,
        ] {
            p.circle_filled(pos2(x, y), 7., theme::tint(16));
        }
        p.circle_filled(pos2(field.right() - 27., y), 14., theme::tint(46));
    }

    fn bots_sidebar(&mut self, ui: &mut Ui, r: Rect, narrow: bool) {
        ui.painter().rect_filled(r, 0, theme::bg());
        ui.painter().line_segment(
            [r.right_top(), r.right_bottom()],
            Stroke::new(1., theme::border_subtle()),
        );
        let mut side = child(ui, r, "bots_sidebar");
        let ui = &mut side;
        let header = rect(
            r.min + vec2(12., 3.),
            r.width() - 24.,
            36.,
        );
        if narrow && self.bots_page.active.is_some() {
            let back = rect(header.min, 62., header.height());
            if ui.place(back, Button::new("Back")).clicked() {
                self.bots_page.narrow_picker = false;
            }
        } else {
            ui.painter().text(
                pos2(header.left() + 3., header.center().y),
                Align2::LEFT_CENTER,
                "Bots",
                semi(14.),
                theme::fg(),
            );
        }
        let mut x = header.right() - 10.;
        let more_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        let more = icon_button(ui, more_r, Icon::More, "More", "bots_more");
        x -= 29.;
        let gallery_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        let gallery = hit(ui, gallery_r, "bots_templates").on_hover_text("All bots & templates");
        if gallery.hovered() {
            ui.painter().rect_filled(gallery_r, 6, theme::tint(14));
        }
        paint_grid_icon(
            ui.painter(),
            gallery_r.center(),
            11.5,
            if gallery.hovered() { theme::fg() } else { theme::fg2() },
        );
        if gallery.clicked() {
            self.open_create_bot_wizard();
        }
        x -= 29.;
        let new_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        if icon_button(ui, new_r, Icon::Plus, "New bot", "bots_new").clicked() {
            self.open_create_bot_wizard();
        }
        let mut refresh = false;
        let mut toggle_settings = false;
        let mut manage_local = false;
        motion::menu_stay_open(&more, 190., |ui| {
            if ui.button("Refresh bots").clicked() {
                refresh = true;
                ui.close();
            }
            if ui.button("Bot settings").clicked() {
                toggle_settings = true;
                ui.close();
            }
            ui.checkbox(&mut self.bots_page.show_archived, "Show archived bots");
            if ui.button("Manage local bots").clicked() {
                manage_local = true;
                ui.close();
            }
        });
        if refresh {
            self.cloud.refresh(self.ctx.clone());
        }
        if toggle_settings {
            self.bots_page.settings_open = !self.bots_page.settings_open;
        }
        if manage_local {
            self.open_settings(account::SettingsTab::Bots);
        }

        let body_r = Rect::from_min_max(
            pos2(r.left(), r.top() + 43.),
            pos2(r.right(), r.bottom() - 8.),
        );
        let mut body_ui = child(ui, body_r, "bots_sidebar_body");
        body_ui.spacing_mut().scroll.bar_outer_margin = 1.;
        scroll_column(&mut body_ui, ScrollArea::vertical(), body_r.width() - 16., |ui| {
            if self.loading_bots() {
                let fill = theme::desktop_card();
                ui.spacing_mut().item_spacing.y = 6.;
                ui.add_space(2.);
                for _ in 0..3 {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                    ui.painter().circle_filled(row.left_center() + vec2(28., 0.), 18., fill);
                    let width = (row.width() - 68.).clamp(0., 164.);
                    for (dy, fraction) in [(-14., 0.66), (4., 1.)] {
                        ui.painter().rect_filled(rect(row.left_center() + vec2(58., dy), width * fraction, 12.), 4, fill);
                    }
                }
                if self.cloud.snap.sessions.is_empty() {
                    ui.add_space(6.);
                    ui.separator();
                    ui.add_space(7.);
                    let (panel, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 190.), Sense::hover());
                    let start = panel.min + vec2(10., 0.);
                    ui.painter().text(start, Align2::LEFT_TOP, "Sessions", semi(13.), theme::fg());
                    ui.painter().rect_filled(rect(start + vec2(0., 36.), 112., 16.), 4, fill);
                    let width = (panel.width() - 42.).clamp(0., 188.);
                    for index in 0..3 {
                        let row = start + vec2(0., 64. + index as f32 * 45.);
                        ui.painter().rect_filled(rect(row, 16., 18.), 5, fill);
                        ui.painter().rect_filled(rect(row + vec2(24., 0.), width, 16.), 5, fill);
                        ui.painter().rect_filled(rect(row + vec2(24., 22.), width.min(80.), 12.), 4, fill);
                    }
                    return;
                }
            }
            let mut open_session = None;
            let mut select_cloud: Option<String> = None;
            let mut select_local: Option<LocalBot> = None;

            let (dm_r, dm_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
            let dm_dir = chat::chevron_dir(ui, &dm_resp, self.bots_page.dm_expanded);
            if dm_resp.hovered() || !self.bots_page.dm_expanded {
                art::chevron(ui.painter(), pos2(dm_r.left() + 10., dm_r.center().y), dm_dir, theme::sub());
            }
            ui.painter().text(pos2(dm_r.left() + (if dm_resp.hovered() || !self.bots_page.dm_expanded { 22. } else { 8. }), dm_r.center().y), Align2::LEFT_CENTER, "Your bots", semi(12.), theme::sub());
            if dm_resp.clicked() {
                self.bots_page.dm_expanded = !self.bots_page.dm_expanded;
            }
            let dm_t = motion::reveal(ui.ctx(), Id::unique("bots_dm_list"), self.bots_page.dm_expanded);
            if dm_t > 0.01 {
                ui.scope(|ui| {
                    ui.multiply_opacity(dm_t);
                let bots = self.cloud.snap.bots.clone();
                let show_archived = self.bots_page.show_archived;
                for bot in bots.iter().filter(|b| b.archived == show_archived && !b.hidden) {
                    if !bot.avatar_url.is_empty() {
                        self.bots_page.request_avatar(&self.ctx.clone(), &bot.avatar_url);
                    }
                    let active = matches!(&self.bots_page.active, Some(ActiveBot::Cloud(id)) if id == &bot.id);
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
                    selection_fill(ui, row, &resp, active);
                    let accent = bot_accent(Some(bot));
                    paint_bot_avatar(
                        ui,
                        &self.bots_page.avatars,
                        &self.prefs.bot_avatars,
                        &bot.id,
                        &bot.avatar_url,
                        row.left_center() + vec2(26., 0.),
                        16.,
                        &bot.name,
                        accent,
                        Mood::Idle,
                    );
                    let preview = strip_markdown_preview(&bot.latest_message);
                    let name_y = if preview.is_empty() { row.center().y - 8. } else { row.top() + 8. };
                    text_fit_font(
                        ui,
                        pos2(row.left() + 50., name_y),
                        &bot.name,
                        semi(13.),
                        theme::fg(),
                        row.width() - 72.,
                    );
                    if !preview.is_empty() {
                        text_fit(
                            ui,
                            pos2(row.left() + 50., row.top() + 26.),
                            &preview,
                            11.5,
                            theme::sub(),
                            row.width() - 68.,
                        );
                    }
                    if bot.is_unread {
                        ui.painter().circle_filled(pos2(row.right() - 14., row.center().y), 3.5, accent);
                    }
                    let resp = if preview.is_empty() { resp } else { resp.on_hover_text(preview) };
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && self.bots_page.dm_expanded {
                        select_cloud = Some(bot.id.clone());
                    }
                    ui.add_space(2.);
                }
                if !self.prefs.bots.is_empty() {
                    ui.add_space(4.);
                    ui.label(RichText::new("Local bots").size(11.5).color(theme::sub()));
                    for bot in &self.prefs.bots {
                        if self.prefs.bot_avatars.get(&bot.id).is_some_and(|a| a.0 == 2) {
                            self.bots_page.request_local_avatar(&self.ctx, &bot.id);
                        }
                    }
                    for bot in self.prefs.bots.clone().into_iter().filter(|b| b.archived == self.bots_page.show_archived) {
                        let active = matches!(&self.bots_page.active, Some(ActiveBot::Local(id)) if id == &bot.id);
                        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
                        ui.painter().rect_filled(row, 9, if active { theme::surface_alt() } else { theme::surface() });
                        ui.painter().rect_stroke(row, 9, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                        ui.painter().rect_filled(row, 9, motion::hover_fill(ui.ctx(), &resp, 8));
                        paint_bot_avatar(ui, &self.bots_page.avatars, &self.prefs.bot_avatars, &bot.id, "", pos2(row.left() + 21., row.center().y), 13., &bot.name, theme::primary(), Mood::Idle);
                        let plain = bot.instructions.trim().is_empty();
                        text_fit_font(ui, pos2(row.left() + 40., row.top() + if plain { 13. } else { 5. }), &bot.name, semi(12.5), theme::fg(), row.width() - 90.);
                        let lr = Rect::from_center_size(pos2(row.right() - 24., row.top() + if plain { 21. } else { 13. }), vec2(30., 14.));
                        ui.painter().rect_filled(lr, 7, theme::primary().gamma_multiply(0.16));
                        ui.painter().text(lr.center(), Align2::CENTER_CENTER, "Local", FontId::proportional(9.5), theme::primary());
                        text_fit(ui, pos2(row.left() + 40., row.top() + 23.), &bot.instructions, 11., theme::sub(), row.width() - 52.);
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && self.bots_page.dm_expanded {
                            select_local = Some(bot.clone());
                        }
                        ui.add_space(5.);
                    }
                }
                });
            }

            ui.add_space(14.);
            let mut ticket_action: Option<(String, String, String, &'static str, &'static str)> = None;
            let active_detail = self
                .active_cloud_bot()
                .and_then(|bot| self.bots_page.details.get(&bot.id).cloned());
            let (needs, snoozed, board_id_opt) = active_detail
                .as_ref()
                .and_then(|d| d.inbox.as_ref())
                .map(|board| {
                    let (n, s, _) = split_inbox_tickets(board);
                    (n, s, Some(board.board_id.clone()))
                })
                .unwrap_or_default();
            let needs_total = needs.len() + self.chat.permissions.len();
            let display_total = if board_id_opt.is_some() {
                needs_total
            } else {
                self.active_cloud_bot()
                    .map(|b| b.open_inbox_count as usize)
                    .unwrap_or(0)
                    + self.chat.permissions.len()
            };
            ui.horizontal(|ui| {
                ui.add_space(8.);
                ui.label(RichText::new("Needs you").font(semi(12.)).color(theme::fg2()));
                if display_total > 0 {
                    ui.label(RichText::new(display_total.to_string()).size(11.5).color(theme::sub()));
                }
            });
            ui.add_space(4.);
            if let Some(bot) = self.active_cloud_bot() {
                if let Some(board_id) = board_id_opt {
                    if needs.is_empty() && self.chat.permissions.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(8.);
                            ui.label(RichText::new("Nothing waiting on you").size(12.).color(theme::sub()));
                        });
                    }
                    if !self.chat.permissions.is_empty() {
                        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
                        snapicon::paint(ui.painter(), pos2(row.left() + 14., row.center().y), Icon::ShieldCheck, 12., theme::amber(), 0.);
                        text_fit(ui, pos2(row.left() + 28., row.center().y - 7.5), &format!("{} permission request", self.chat.permissions.len()), 12., theme::fg(), row.width() - 36.);
                    }
                    if !needs.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(8.);
                            ui.label(RichText::new("Decisions").size(11.5).color(theme::sub()));
                            ui.label(RichText::new(needs.len().to_string()).size(11.5).color(theme::sub()));
                        });
                        ui.add_space(2.);
                    }
                    for ticket in &needs {
                        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                        let hovered = ui.rect_contains_pointer(row);
                        if hovered {
                            ui.painter().rect_filled(row, 7, theme::tint(14));
                        }
                        snapicon::paint(
                            ui.painter(),
                            pos2(row.left() + 14., row.center().y),
                            Icon::ShieldCheck,
                            12.,
                            theme::fg2(),
                            0.,
                        );
                        let right_reserve = if hovered { 88. } else { 10. };
                        text_fit(
                            ui,
                            pos2(row.left() + 28., row.center().y - 7.5),
                            &ticket.title,
                            12.,
                            theme::fg(),
                            (row.width() - 28. - right_reserve).max(40.),
                        );
                        let mut clicked_action = false;
                        if hovered {
                            let snooze_r = rect(pos2(row.right() - 48., row.center().y - 10.), 44., 20.);
                            let done_r = rect(pos2(snooze_r.left() - 38., row.center().y - 10.), 35., 20.);
                            let done_id = format!("inbox_done_{}", ticket.ticket_id);
                            let snooze_id = format!("inbox_snooze_{}", ticket.ticket_id);
                            let done_resp = hit(ui, done_r, &done_id).on_hover_text("Mark done");
                            let snooze_resp = hit(ui, snooze_r, &snooze_id).on_hover_text("Snooze");
                            if done_resp.hovered() {
                                ui.painter().rect_filled(done_r, 5, theme::tint(22));
                            }
                            if snooze_resp.hovered() {
                                ui.painter().rect_filled(snooze_r, 5, theme::tint(22));
                            }
                            ui.painter().text(done_r.center(), Align2::CENTER_CENTER, "Done", FontId::proportional(10.5), theme::fg2());
                            ui.painter().text(snooze_r.center(), Align2::CENTER_CENTER, "Snooze", FontId::proportional(10.5), theme::sub());
                            if done_resp.clicked() {
                                ticket_action = Some((bot.id.clone(), board_id.clone(), ticket.ticket_id.clone(), "inbox-resolve", "Resolved inbox item"));
                                clicked_action = true;
                            } else if snooze_resp.clicked() {
                                ticket_action = Some((bot.id.clone(), board_id.clone(), ticket.ticket_id.clone(), "inbox-snooze-until", "Snoozed inbox item"));
                                clicked_action = true;
                            }
                        }
                        let resp = resp.on_hover_text(&ticket.title).on_hover_cursor(CursorIcon::PointingHand);
                        if !clicked_action && resp.clicked() && ticket.linked_devin_id.is_some() {
                            open_session = ticket.linked_devin_id.clone();
                        }
                        resp.context_menu(|ui| {
                            if ticket.linked_devin_id.is_some() && ui.button("Open session").clicked() {
                                open_session = ticket.linked_devin_id.clone();
                                ui.close();
                            }
                            if ui.button("Mark done").clicked() {
                                ticket_action = Some((bot.id.clone(), board_id.clone(), ticket.ticket_id.clone(), "inbox-resolve", "Resolved inbox item"));
                                ui.close();
                            }
                            if ui.button("Snooze").clicked() {
                                ticket_action = Some((bot.id.clone(), board_id.clone(), ticket.ticket_id.clone(), "inbox-snooze-until", "Snoozed inbox item"));
                                ui.close();
                            }
                        });
                        ui.add_space(2.);
                    }
                    if !snoozed.is_empty() {
                        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
                        ui.painter().rect_filled(row, 7, motion::hover_fill(ui.ctx(), &resp, 9));
                        let snoozed_dir = chat::chevron_dir(ui, &resp, self.bots_page.snoozed_expanded);
                        art::chevron(ui.painter(), pos2(row.left() + 8., row.center().y), snoozed_dir, theme::sub());
                        ui.painter().text(pos2(row.left() + 20., row.center().y), Align2::LEFT_CENTER, format!("Snoozed {}", snoozed.len()), FontId::proportional(12.), theme::fg2());
                        if resp.clicked() {
                            self.bots_page.snoozed_expanded = !self.bots_page.snoozed_expanded;
                        }
                        let snoozed_t = motion::reveal(ui.ctx(), Id::unique("bots_snoozed_list"), self.bots_page.snoozed_expanded);
                        if snoozed_t > 0.01 {
                            ui.scope(|ui| {
                                ui.multiply_opacity(snoozed_t);
                            for ticket in &snoozed {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(&ticket.title).size(11.5).color(theme::sub()));
                                    if ui.small_button("Unsnooze").clicked() {
                                        ticket_action = Some((bot.id.clone(), board_id.clone(), ticket.ticket_id.clone(), "inbox-restore", "Restored inbox item"));
                                    }
                                    if ui.small_button("Done").clicked() {
                                        ticket_action = Some((bot.id.clone(), board_id.clone(), ticket.ticket_id.clone(), "inbox-resolve", "Resolved inbox item"));
                                    }
                                    if ticket.linked_devin_id.is_some() && ui.small_button("Open").clicked() {
                                        open_session = ticket.linked_devin_id.clone();
                                    }
                                });
                            }
                            });
                        }
                    }
                } else if bot.open_inbox_count == 0 {
                    ui.horizontal(|ui| {
                        ui.add_space(8.);
                        ui.label(RichText::new("Nothing waiting on you").size(12.).color(theme::sub()));
                    });
                }
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(8.);
                    ui.label(RichText::new("Nothing waiting on you").size(12.).color(theme::sub()));
                });
            }

            ui.add_space(16.);
            ui.horizontal(|ui| {
                ui.add_space(8.);
                ui.label(RichText::new("Sessions").font(semi(12.)).color(theme::fg2()));
            });
            ui.add_space(4.);
            let mut linked = Vec::<String>::new();
            if let Some(bot) = self.active_cloud_bot()
                && let Some(detail) = self.bots_page.details.get(&bot.id)
                && let Some(board) = &detail.inbox
            {
                linked.extend(board.tickets.iter().filter_map(|t| t.linked_devin_id.clone()));
            }
            let (active_groups, done_sessions) = group_bot_sessions(&self.cloud.snap.sessions, &linked);
            let session_row = |ui: &mut Ui, title: &str, id: &str, open_session: &mut Option<String>| {
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
                ui.painter().rect_filled(row, 7, motion::hover_fill(ui.ctx(), &resp, 8));
                ui.painter().circle_filled(pos2(row.left() + 22., row.center().y), 2.2, theme::primary());
                text_fit(ui, pos2(row.left() + 31., row.center().y - 7.), title, 11.5, theme::fg2(), row.width() - 36.);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *open_session = Some(id.to_string());
                }
            };
            if active_groups.is_empty() && done_sessions.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(8.);
                    ui.label(RichText::new("Nothing in progress right now").size(12.).color(theme::sub()));
                });
            }
            for (group_name, rows) in &active_groups {
                let gid = Id::unique(("bot_session_group", group_name.as_str()));
                let mut expanded = ui.data(|d| d.get_temp::<bool>(gid).unwrap_or(false));
                let (gr, gresp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
                ui.painter().rect_filled(gr, 7, motion::hover_fill(ui.ctx(), &gresp, 8));
                snapicon::paint(ui.painter(), pos2(gr.left() + 13., gr.center().y), Icon::Cloud, 12.5, theme::sub(), 0.);
                let label_rect = ui.painter().text(
                    pos2(gr.left() + 27., gr.center().y),
                    Align2::LEFT_CENTER,
                    group_name,
                    FontId::proportional(12.),
                    theme::fg2(),
                );
                ui.painter().text(
                    pos2(label_rect.right() + 6., gr.center().y),
                    Align2::LEFT_CENTER,
                    rows.len().to_string(),
                    FontId::proportional(11.5),
                    theme::sub(),
                );
                let gclicked = gresp.on_hover_cursor(CursorIcon::PointingHand).clicked();
                if gclicked {
                    expanded = !expanded;
                    ui.data_mut(|d| d.insert_temp(gid, expanded));
                }
                let gt = motion::reveal(ui.ctx(), gid.with("anim"), expanded);
                if gt > 0.01 {
                    ui.scope(|ui| {
                        ui.multiply_opacity(gt);
                        for s in rows.iter().take(12) {
                            session_row(ui, &s.title, &s.id, &mut open_session);
                        }
                    });
                }
            }
            if !done_sessions.is_empty() {
            let (dr, dresp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
            ui.painter().rect_filled(dr, 7, motion::hover_fill(ui.ctx(), &dresp, 8));
            paint_star_icon(ui.painter(), pos2(dr.left() + 13., dr.center().y), 5.6, theme::sub());
            let done_rect = ui.painter().text(
                pos2(dr.left() + 27., dr.center().y),
                Align2::LEFT_CENTER,
                "Done",
                FontId::proportional(12.),
                theme::fg2(),
            );
            ui.painter().text(
                pos2(done_rect.right() + 6., dr.center().y),
                Align2::LEFT_CENTER,
                done_sessions.len().to_string(),
                FontId::proportional(11.5),
                theme::sub(),
            );
            if dresp.clicked() {
                self.bots_page.sessions_done_expanded = !self.bots_page.sessions_done_expanded;
            }
            let dt = motion::reveal(ui.ctx(), Id::unique("bots_done_sessions"), self.bots_page.sessions_done_expanded);
            if dt > 0.01 {
                ui.scope(|ui| {
                    ui.multiply_opacity(dt);
                    for s in done_sessions.iter().take(12) {
                        session_row(ui, &s.title, &s.id, &mut open_session);
                    }
                });
            }
            }

            if let Some(id) = select_cloud {
                self.select_cloud_bot(&id);
            }
            if let Some(bot) = select_local {
                self.select_local_bot(bot);
            }
            if let Some((bot_id, board_id, ticket_id, action, label)) = ticket_action {
                self.ticket_action(bot_id, board_id, ticket_id, action, label);
            }
            if let Some(id) = open_session {
                let title = self
                    .cloud
                    .snap
                    .sessions
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| id.clone());
                self.open_saved(Selection::Cloud(id), PathBuf::new(), title);
            }
        });
    }
}

impl App {
    fn active_cloud_org(&self) -> Option<String> {
        if let Some(bot) = self.active_cloud_bot()
            && !bot.org_id.is_empty()
        {
            return Some(bot.org_id.clone());
        }
        if !self.cloud.snap.billing.org_id.is_empty() {
            return Some(self.cloud.snap.billing.org_id.clone());
        }
        self.cloud.snap.bots.iter().find(|b| !b.org_id.is_empty()).map(|b| b.org_id.clone())
    }

    pub(super) fn active_bot_display(&self) -> (String, String, Color32, bool) {
        if let Some(bot) = self.active_cloud_bot() {
            let accent = bot_accent(Some(&bot));
            (bot.name.clone(), bot.avatar_url.clone(), accent, true)
        } else if let Some(bot) = self.active_local_bot() {
            (bot.name, String::new(), theme::primary(), false)
        } else {
            ("Bots".to_string(), String::new(), theme::primary(), true)
        }
    }

    fn bot_chat_area(&mut self, ui: &mut Ui, area: Rect, narrow: bool) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let (bot_name, avatar_url, accent, _is_cloud) = self.active_bot_display();
        if !avatar_url.is_empty() {
            self.bots_page.request_avatar(&self.ctx.clone(), &avatar_url);
        }

        let top = Rect::from_min_max(area.min, pos2(area.right(), area.top() + 40.));
        let column_width = 712.;
        let composer_w = (area.width() - 20.).min(column_width);
        let layout = Composer::session(composer_w, true);
        let bottom_inset = 9.;
        let composer_h = layout
            .height(
                ui,
                composer_w,
                &self.draft,
                !self.attachments.is_empty(),
                0.,
            )
            .min((area.height() - 160.).max(130.))
            + 8.
            + bottom_inset
            + if self.call.is_some() || self.want_call {
                40.
            } else {
                0.
            };
        let mut transcript_bottom = area.bottom() - composer_h;
        if !self.chat.queue.is_empty() {
            transcript_bottom -= 32.;
            let bar = rect(pos2(area.center().x - composer_w * 0.5, transcript_bottom), composer_w, 30.);
            self.queue_bar(&mut child(ui, bar, "bot_queue"));
        }
        let active_cloud = self.active_cloud_bot();
        let (open_needs, loaded_inbox) = active_cloud
            .as_ref()
            .and_then(|bot| self.bots_page.details.get(&bot.id))
            .and_then(|detail| detail.inbox.as_ref())
            .map(|board| (split_inbox_tickets(board).0, true))
            .unwrap_or_default();
        let needs_count = if loaded_inbox {
            open_needs.len()
        } else {
            active_cloud
                .as_ref()
                .map(|b| b.open_inbox_count as usize)
                .unwrap_or(0)
        } + self.chat.permissions.len();
        let chat_timestamp = active_cloud
            .as_ref()
            .map(|b| format_chat_timestamp(&b.latest_message_at))
            .unwrap_or_default();
        let compact_header = top.width() < 480.;
        let large_avatar = !compact_header && area.height() >= 460.;
        let header_bottom = area.top()
            + if large_avatar {
                if needs_count > 0 { 132. } else { 114. }
            } else {
                if needs_count > 0 { 104. } else { 90. }
            };
        let transcript_r = Rect::from_min_max(
            pos2(area.left(), header_bottom),
            pos2(area.right(), transcript_bottom - if self.chat.permissions.is_empty() { 0. } else { 68. }),
        );
        // A bot without a session starts one with the first message.
        let opening = self.transport.is_some() && !self.chat.connected;
        let about = self
            .active_cloud_bot()
            .map(|bot| bot.description)
            .or_else(|| self.active_local_bot().map(|bot| bot.instructions))
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| "Send a message to start".into());
        let col_w = composer_w;
        let mut transcript_ui = child(ui, transcript_r, "bot_transcript_col");
        let show_activity = self.bots_page.show_activity;
        let hide_thoughts = self.prefs.desktop.hide_thoughts;
        let active_tool_status = self.chat.items.iter().rev().find_map(|item| match item {
            ChatItem::Tool(tool)
                if tool.status != "completed"
                    && tool.status != "failed"
                    && !is_internal_bot_tool(&tool.title) =>
            {
                Some(tool.title.clone())
            }
            _ => None,
        });
        let live_thought: Option<String> = if self.chat.waiting && !hide_thoughts {
            self.chat
                .items
                .iter()
                .rev()
                .take_while(|item| !matches!(item, ChatItem::User(_) | ChatItem::Assistant(_)))
                .find_map(|item| match item {
                    ChatItem::Thought { text, .. } if !text.trim().is_empty() => Some(text.clone()),
                    _ => None,
                })
        } else {
            None
        };
        let active_id = match &self.bots_page.active {
            Some(ActiveBot::Cloud(id)) | Some(ActiveBot::Local(id)) => id.as_str(),
            None => "",
        };
        let active_id_owned = active_id.to_owned();
        let use_cache = !self.chat.connected
            && self.bots_page.cached_bot_id == active_id
            && !self.bots_page.cached_messages.is_empty();
        let wait_label = active_tool_status.or_else(|| {
            self.bots_page.active_cloud_bot_id()
                .and_then(|id| self.bots_page.details.get(id))
                .and_then(|d| d.working_summary.clone())
                .filter(|s| !is_internal_bot_tool(s))
        });
        let display_items = if use_cache {
            &mut self.bots_page.cached_messages
        } else {
            &mut self.chat.items
        };
        let now = ui.input(|i| i.time);
        if self.bots_page.anim_bot_id != active_id {
            self.bots_page.anim_bot_id = active_id.to_owned();
            self.bots_page.anim_seen = display_items.len();
            self.bots_page.anim_start.clear();
        } else if display_items.len() > self.bots_page.anim_seen {
            for idx in self.bots_page.anim_seen..display_items.len() {
                self.bots_page.anim_start.insert(idx, now);
            }
            self.bots_page.anim_seen = display_items.len();
        } else if display_items.len() < self.bots_page.anim_seen {
            self.bots_page.anim_seen = display_items.len();
            self.bots_page.anim_start.retain(|&idx, _| idx < self.bots_page.anim_seen);
        }
        let anim_start = &self.bots_page.anim_start;
        let avatars = &self.bots_page.avatars;
        let custom_avatars = &self.prefs.bot_avatars;
        let live_reasoning_open = &mut self.bots_page.live_reasoning_open;
        let bubbles = &mut self.bots_page.bubbles;
        bubbles.resize_with(display_items.len(), BubbleLayout::default);
        let layout_key = Id::unique((
            col_w.to_bits(),
            ui.ctx().pixels_per_point().to_bits(),
            true,
            &bot_name,
        ));
        let speakers: Vec<Option<u8>> = display_items
            .iter()
            .map(|item| match item {
                ChatItem::User(body)
                    if !body.trim().is_empty() && (show_activity || !is_internal_bot_prompt(body)) =>
                {
                    Some(1)
                }
                ChatItem::Assistant(body) if !body.trim().is_empty() => Some(2),
                _ => None,
            })
            .collect();
        let ts_anchor_idx = if chat_timestamp.is_empty() {
            None
        } else {
            speakers
                .iter()
                .rposition(|&s| s == Some(1))
                .or_else(|| speakers.iter().position(|s| s.is_some()))
        };
        let mut starter = None;
        let scroll = ScrollArea::vertical()
            .id_salt(("bot_messages", self.chat.tab_id, active_id))
            .stick_to_bottom(self.bots_page.scroll_to_bottom);
        scroll_column(
            &mut transcript_ui,
            scroll,
            col_w,
            |ui| {
                ui.add_space(8.);

                if display_items.is_empty() {
                    let center = pos2(transcript_r.center().x, transcript_r.center().y - 54.);
                    paint_bot_avatar(
                        ui,
                        avatars,
                        custom_avatars,
                        &active_id_owned,
                        &avatar_url,
                        center,
                        54.,
                        &bot_name,
                        accent,
                        if opening { Mood::Working } else { Mood::Idle },
                    );
                    let line = |y: f32, text: &str, font: FontId, ink: Color32| {
                        paint_label(
                            ui,
                            pos2(center.x, center.y + y),
                            text,
                            font,
                            ink,
                            col_w,
                            Align2::CENTER_CENTER,
                        );
                    };
                    line(86., &bot_name, semi(18.), theme::fg());
                    let about = if opening { "Opening the conversation" } else { about.as_str() };
                    line(110., about, FontId::proportional(13.), theme::sub());
                    if !opening {
                        const IDEAS: [&str; 3] = [
                            "What can you do for me?",
                            "Summarize what you are working on",
                            "Suggest a first task",
                        ];
                        let font = FontId::proportional(13.);
                        let widths = IDEAS.map(|idea| text_width(ui, idea, font.clone()) + 28.);
                        let total = widths.iter().sum::<f32>() + 16.;
                        let stacked = total > col_w;
                        let mut at = pos2(center.x - total * 0.5, center.y + 138.);
                        for (idea, width) in IDEAS.into_iter().zip(widths) {
                            if stacked {
                                at.x = center.x - width * 0.5;
                            }
                            let r = rect(at, width, 32.);
                            let resp = hit(ui, r, idea);
                            ui.painter().rect_stroke(
                                r,
                                8,
                                Stroke::new(1., theme::border()),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                idea,
                                font.clone(),
                                theme::fg2(),
                            );
                            if resp.clicked() {
                                starter = Some(idea);
                            }
                            if stacked {
                                at.y += 38.;
                            } else {
                                at.x += width + 8.;
                            }
                        }
                    }
                }

                let mut last_speaker: Option<u8> = None;
                let clip = ui.clip_rect().expand(100.);
                let mut budget = 24;
                for (idx, (item, bubble)) in display_items.iter_mut().zip(bubbles).enumerate() {
                    let next_speaker = speakers[idx + 1..].iter().copied().flatten().next();
                    let enter_t = anim_start
                        .get(&idx)
                        .map(|&started| motion::progress(ui.ctx(), now - started, 0.24))
                        .unwrap_or(1.);
                    let top = ui.next_widget_position().y;
                    let message = match &*item {
                        ChatItem::User(body) => Some((1, body)),
                        ChatItem::Assistant(body) => Some((2, body)),
                        _ => None,
                    };
                    let mut bytes = 0;
                    if let Some((speaker, body)) = message {
                        if body.trim().is_empty()
                            || (speaker == 1 && !show_activity && is_internal_bot_prompt(body))
                        {
                            continue;
                        }
                        if ts_anchor_idx == Some(idx) {
                            ui.add_space(6.);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(&chat_timestamp).size(11.5).color(theme::sub()));
                            });
                            ui.add_space(10.);
                        }
                        // Replay can replace cached Markdown with different text of the same length.
                        let key = layout_key.with((speaker, last_speaker, body));
                        if bubble.key != Some(key) {
                            *bubble = BubbleLayout {
                                key: Some(key),
                                ..Default::default()
                            };
                        }
                        bytes = body.len();
                        let height = bubble.size.estimated_height(bytes, col_w);
                        if (top > clip.bottom() || top + height < clip.top())
                            && bubble.size.skip_offscreen(ui, bytes, height, &mut budget)
                        {
                            // Match the horizontal container's ID so links and code
                            // scroll areas stay associated with the same message.
                            ui.skip_ahead_auto_ids(1);
                            last_speaker = Some(speaker);
                            continue;
                        }
                    }
                    match item {
                        ChatItem::User(body) => {
                            if last_speaker == Some(2) {
                                ui.add_space(8.);
                            }
                            if enter_t < 1. {
                                ui.add_space((1. - enter_t) * 8.);
                            }
                            let max_w = (col_w * 0.66).max(120.);
                            let content_w = bubble.width(ui, body, max_w);
                            let outer_w = content_w + 28.;
                            ui.scope(|ui| {
                                if enter_t < 1. {
                                    ui.multiply_opacity(enter_t);
                                }
                                ui.horizontal_top(|ui| {
                                let lead = (col_w - outer_w - 10.).max(0.);
                                ui.add_space(lead);
                                Frame::new()
                                    .fill(accent)
                                    .corner_radius(18)
                                    .inner_margin(Margin::symmetric(14, 9))
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(content_w);
                                            ui.set_max_width(content_w);
                                            chat_markdown::show(ui, body, Color32::WHITE);
                                        });
                                    });
                                });
                            });
                            ui.add_space(8.);
                            last_speaker = Some(1);
                        }
                        ChatItem::Assistant(body) => {
                            if last_speaker == Some(1) {
                                ui.add_space(6.);
                            }
                            if enter_t < 1. {
                                ui.add_space((1. - enter_t) * 8.);
                            }
                            let show_name = last_speaker != Some(2);
                            let show_avatar = next_speaker != Some(2);
                            let matched_ticket = match_needs_you_ticket(body, &open_needs);
                            let radius = CornerRadius {
                                nw: if last_speaker == Some(2) { 6 } else { 15 },
                                ne: 15,
                                sw: if next_speaker == Some(2) { 6 } else { 15 },
                                se: 15,
                            };
                            let row_left = ui.cursor().left();
                            let max_w = (col_w - 48.).min(col_w * 0.72).max(160.);
                            let content_w = bubble.width(ui, body, max_w);
                            let mut bubble_rect = Rect::NOTHING;
                            ui.scope(|ui| {
                                if enter_t < 1. {
                                    ui.multiply_opacity(enter_t);
                                }
                                ui.horizontal_top(|ui| {
                                    ui.add_space(34.);
                                    ui.vertical(|ui| {
                                        if show_name {
                                            ui.label(RichText::new(&bot_name).size(11.5).color(theme::sub()));
                                            ui.add_space(3.);
                                        }
                                        let resp = Frame::new()
                                            .fill(theme::surface())
                                            .stroke(Stroke::new(1., theme::border_subtle()))
                                            .corner_radius(radius)
                                            .inner_margin(Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.vertical(|ui| {
                                                    ui.set_width(content_w);
                                                    ui.set_max_width(content_w);
                                                    if matched_ticket.is_some() {
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 6.;
                                                            let (dot_r, _) = ui.allocate_exact_size(vec2(8., 14.), Sense::hover());
                                                            ui.painter().circle_filled(dot_r.center(), 3., theme::amber());
                                                            ui.label(RichText::new("Needs you").font(semi(11.5)).color(theme::fg2()));
                                                        });
                                                        ui.add_space(4.);
                                                    }
                                                    chat_markdown::show(ui, body, theme::fg());
                                                });
                                            });
                                        bubble_rect = resp.response.rect;
                                    });
                                });
                            });
                            if show_avatar && bubble_rect != Rect::NOTHING {
                                paint_bot_avatar(
                                    ui,
                                    avatars,
                                    custom_avatars,
                                    &active_id_owned,
                                    &avatar_url,
                                    pos2(row_left + 13., bubble_rect.bottom() - 13.),
                                    12.,
                                    &bot_name,
                                    accent,
                                    Mood::Idle,
                                );
                            }
                            ui.add_space(if next_speaker == Some(2) { 4. } else { 10. });
                            last_speaker = Some(2);
                        }
                        ChatItem::Thought { text, expanded } => {
                            if !show_activity || hide_thoughts || text.trim().is_empty() {
                                continue;
                            }
                            let label = if *expanded { "Hide reasoning" } else { "Reasoning" };
                            let (row, resp) = hover_row(ui, 26.);
                            let dir = chat::chevron_dir(ui, &resp, *expanded);
                            art::chevron(ui.painter(), pos2(row.left() + 40., row.center().y), dir, theme::sub());
                            text_fit(
                                ui,
                                pos2(row.left() + 52., row.center().y - 7.),
                                label,
                                11.5,
                                theme::sub(),
                                row.width() - 64.,
                            );
                            if resp.clicked() {
                                *expanded = !*expanded;
                            }
                            let reveal = ui.ctx().animate_bool_with_time(
                                resp.id.with("thought_open"),
                                *expanded,
                                0.16,
                            );
                            if reveal > 0.01 {
                                ui.horizontal(|ui| {
                                    ui.add_space(34.);
                                    ui.scope(|ui| {
                                        ui.multiply_opacity(reveal);
                                        let card = Frame::new()
                                            .fill(theme::surface_alt())
                                            .stroke(Stroke::new(1., theme::border_subtle()))
                                            .corner_radius(10)
                                            .inner_margin(Margin::symmetric(12, 8))
                                            .show(ui, |ui| {
                                                ui.set_max_width((col_w - 64.).max(160.));
                                                ui.add(
                                                    Label::new(
                                                        RichText::new(text.trim())
                                                            .size(12.)
                                                            .color(theme::fg2()),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                        let r = card.response.rect;
                                        ui.painter().line_segment(
                                            [pos2(r.left() + 1., r.top() + 8.), pos2(r.left() + 1., r.bottom() - 8.)],
                                            Stroke::new(2., accent.gamma_multiply(0.55)),
                                        );
                                    });
                                });
                                ui.add_space(4.);
                            }
                        }
                        ChatItem::Tool(tool) => {
                            if !show_activity || is_internal_bot_tool(&tool.title) {
                                continue;
                            }
                            let (row, resp) = hover_row(ui, 27.);
                            let color = match tool.status.as_str() {
                                "completed" => theme::green(),
                                "failed" => theme::red(),
                                _ => theme::amber(),
                            };
                            ui.painter().circle_filled(pos2(row.left() + 35., row.center().y), 3., color);
                            let status = tool.status.replace('_', " ");
                            let summary = if !status.is_empty() && !tool.title.to_ascii_lowercase().ends_with(&status.to_ascii_lowercase()) {
                                format!("{} · {}", tool.title, status)
                            } else {
                                tool.title.clone()
                            };
                            text_fit(ui, pos2(row.left() + 45., row.center().y - 7.), &summary, 11.5, theme::sub(), row.width() - 60.);
                            if resp.clicked() {
                                tool.expanded = !tool.expanded;
                            }
                            if tool.expanded {
                                Frame::new().fill(theme::surface_alt()).corner_radius(8).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                                    let text = if tool.output.is_empty() { &tool.input } else { &tool.output };
                                    ui.add(Label::new(RichText::new(short(text, 1800)).monospace().size(11.).color(theme::fg2())).wrap());
                                });
                            }
                        }
                        ChatItem::Image(picture) => {
                            pictures::show(ui, picture);
                            ui.add_space(8.);
                        }
                        ChatItem::Notice(body) => {
                            if body.trim().is_empty() || (!show_activity && is_internal_bot_notice(body)) {
                                continue;
                            }
                            ui.add_space(3.);
                            ui.horizontal(|ui| {
                                ui.add_space(34.);
                                let lower = body.to_ascii_lowercase();
                                let notice_icon = if lower.contains("call") || lower.contains("voice") { Icon::Phone } else { Icon::Sparkles };
                                let (icon_r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                                snapicon::paint(ui.painter(), icon_r.center(), notice_icon, 10.5, theme::sub(), 0.);
                                ui.label(RichText::new(strip_markdown_preview(body)).size(11.5).color(theme::sub()));
                            });
                            ui.add_space(4.);
                        }
                    }
                    if bytes > 0 {
                        bubble.size.measure(bytes, ui.next_widget_position().y - top);
                    }
                }

                let clock = Id::unique(("bot_turn", self.chat.tab_id));
                if !self.chat.waiting {
                    ui.data_mut(|d| d.insert_temp(clock, None::<f64>));
                }
                if self.chat.waiting {
                    let started = ui.data_mut(|d| {
                        *d.get_temp_mut_or_insert_with(clock, || None).get_or_insert(now)
                    });
                    let seed = self.chat.tab_id ^ (started as u64);
                    let thinking_label = thinking::label("Thinking", now - started, seed);
                    let row_left = ui.cursor().left();
                    let mut bubble_rect = Rect::NOTHING;
                    ui.horizontal_top(|ui| {
                        ui.add_space(34.);
                        let resp = Frame::new()
                            .fill(theme::surface())
                            .stroke(Stroke::new(1., theme::border_subtle()))
                            .corner_radius(16)
                            .inner_margin(Margin::symmetric(14, 9))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.;
                                        paint_typing_dots(ui, accent);
                                        if let Some(label) = &wait_label {
                                            ui.label(
                                                RichText::new(short(label, 56))
                                                    .size(12.)
                                                    .color(theme::fg2()),
                                            );
                                        } else if live_thought.is_some() {
                                            let toggle = ui
                                                .add(
                                                    Label::new(
                                                        RichText::new(if *live_reasoning_open {
                                                            format!("{thinking_label} ▾")
                                                        } else {
                                                            format!("{thinking_label} ▸")
                                                        })
                                                        .size(12.)
                                                        .color(theme::fg2()),
                                                    )
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .on_hover_text("Toggle live reasoning");
                                            if toggle.clicked() {
                                                *live_reasoning_open = !*live_reasoning_open;
                                            }
                                        }
                                    });
                                    if *live_reasoning_open
                                        && let Some(thought) = &live_thought
                                    {
                                        ui.add_space(6.);
                                        ui.set_max_width((col_w - 86.).max(160.));
                                        thinking::show(ui, thought, true);
                                    }
                                });
                            });
                        bubble_rect = resp.response.rect;
                    });
                    if bubble_rect != Rect::NOTHING {
                        let pulse = ((now * 3.2).sin() as f32 * 0.5 + 0.5).clamp(0., 1.);
                        let av_c = pos2(row_left + 13., bubble_rect.bottom() - 13.);
                        ui.painter().circle_stroke(
                            av_c,
                            13.5 + pulse * 2.2,
                            Stroke::new(1.4, accent.gamma_multiply(0.22 + 0.25 * (1. - pulse))),
                        );
                        paint_bot_avatar(
                            ui,
                            avatars,
                            custom_avatars,
                            &active_id_owned,
                            &avatar_url,
                            av_c,
                            12.,
                            &bot_name,
                            accent,
                            Mood::Idle,
                        );
                    }
                }
                ui.add_space(16.);
            },
        );

        if let Some(text) = starter {
            self.draft = text.into();
            self.focus_prompt = true;
        }

        // Floating top-center bot avatar badge with subtle fade scrim over scrolled messages.
        paint_top_fade(
            ui.painter(),
            rect(pos2(area.left(), header_bottom), area.width(), 8.),
            theme::bg(),
        );
        // Leave the four right-hand buttons clear when the bot list is open.
        let header_cx = if compact_header {
            (top.left() + 40. + top.right() - 136.) * 0.5
        } else {
            area.center().x
        };
        let radius = if large_avatar { 27. } else { 19. };
        let av_center = pos2(header_cx, area.top() + radius + 8.);
        paint_bot_avatar(
            ui,
            &self.bots_page.avatars,
            &self.prefs.bot_avatars,
            &active_id_owned,
            &avatar_url,
            av_center,
            radius,
            &bot_name,
            accent,
            Mood::Idle,
        );
        let font = if large_avatar {
            semi(13.5)
        } else {
            semi(11.5)
        };
        let needs_label = format!("{needs_count} needs you");
        let sub_font = FontId::proportional(11.);
        let sub_w = if needs_count > 0 {
            text_width(ui, &needs_label, sub_font.clone())
        } else {
            0.
        };
        let name_w = (text_width(ui, &bot_name, font.clone()).max(sub_w) + 28.).clamp(52., 190.);
        let height = if needs_count > 0 {
            if large_avatar { 44. } else { 36. }
        } else if large_avatar {
            30.
        } else {
            20.
        };
        let pill_r = if needs_count > 0 { 12. } else { height * 0.5 };
        let name_pill = Rect::from_center_size(
            pos2(header_cx, av_center.y + radius + height * 0.5 + 6.),
            vec2(name_w, height),
        );
        ui.painter()
            .rect_filled(name_pill, pill_r, theme::desktop_card());
        ui.painter().rect_stroke(
            name_pill,
            pill_r,
            Stroke::new(1., theme::border_subtle()),
            StrokeKind::Inside,
        );
        if needs_count > 0 {
            paint_label(
                ui,
                pos2(header_cx, name_pill.top() + height * 0.34),
                &bot_name,
                font,
                theme::fg(),
                name_w - 14.,
                Align2::CENTER_CENTER,
            );
            paint_label(
                ui,
                pos2(header_cx, name_pill.top() + height * 0.72),
                &needs_label,
                sub_font,
                theme::amber(),
                name_w - 14.,
                Align2::CENTER_CENTER,
            );
        } else {
            paint_label(
                ui,
                name_pill.center(),
                &bot_name,
                font,
                theme::fg(),
                name_w - 12.,
                Align2::CENTER_CENTER,
            );
        }
        let folder_name = self.folder.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.folder.display().to_string());
        let lh_label = "Local Hands";
        let lh_w = if compact_header {
            26.
        } else {
            text_width(ui, lh_label, FontId::proportional(12.5)) + 36.
        };
        let lh = rect(pos2(top.left() + 12., top.center().y - 13.), lh_w, 26.);
        let lhr = hit(ui, lh, "bot_local_hands")
            .on_hover_text(format!("Local Hands · {}", folder_name));
        if lhr.hovered() || self.bots_page.local_hands_open {
            ui.painter().rect_filled(lh, 7, theme::tint(14));
        }
        art::icon_resp(
            ui,
            pos2(lh.left() + 12., lh.center().y),
            Icon::Monitor,
            13.,
            theme::sub(),
            &lhr,
        );
        if !compact_header {
            centered_label(
                ui,
                pos2(lh.left() + 26., lh.center().y),
                lh_label,
                FontId::proportional(12.5),
                theme::fg2(),
                lh.width() - 30.,
            );
        }
        if lhr.clicked() {
            self.bots_page.local_hands_open = !self.bots_page.local_hands_open;
        }
        if self.bots_page.local_hands_open {
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.bots_page.local_hands_open = false;
            }
            let pop = Rect::from_min_size(pos2(lh.left(), lh.bottom() + 6.), vec2(330., 108.));
            let area_resp = Area::new(Id::unique("local_hands_pop")).order(Order::Foreground).fixed_pos(pop.min).show(ui.ctx(), |ui| {
                motion::popup_enter(ui, Id::unique("local_hands_anim"), 0.96, 6.);
                Frame::new().fill(theme::surface()).stroke(Stroke::new(1., theme::border())).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(pop.width() - 24.);
                    ui.label(RichText::new("Local Hands").font(semi(13.)).color(theme::fg()));
                    ui.label(RichText::new(self.folder.display().to_string()).size(11.5).color(theme::sub()));
                    ui.label(RichText::new(if self.hub.ready { "Hub connected" } else { "Hub not connected" }).size(11.5).color(if self.hub.ready { theme::green() } else { theme::amber() }));
                    if ui.small_button("Change workspace...").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.set_folder(path);
                        self.bots_page.local_hands_open = false;
                    }
                });
            });
            if ui.input(|i| i.pointer.primary_clicked())
                && !lhr.hovered()
                && !area_resp.response.contains_pointer()
            {
                self.bots_page.local_hands_open = false;
            }
        }

        let toolbar = rect(top.right_top() + vec2(-138., 2.), 130., 36.);
        ui.painter().rect_filled(toolbar, 10, theme::desktop_card());
        ui.painter().rect_stroke(
            toolbar,
            10,
            Stroke::new(1., theme::border_subtle()),
            StrokeKind::Inside,
        );
        let mut x = top.right() - 24.;
        let side_r = Rect::from_center_size(pos2(x, top.center().y), vec2(28., 28.));
        if icon_button(ui, side_r, Icon::PanelLeft, "Toggle bots sidebar", "bot_toggle_sidebar").clicked() {
            if narrow {
                self.bots_page.narrow_picker = true;
            } else {
                self.bots_page.sidebar_open = !self.bots_page.sidebar_open;
            }
        }
        x -= 32.;
        let more_r = Rect::from_center_size(pos2(x, top.center().y), vec2(28., 28.));
        let more = icon_button(ui, more_r, Icon::More, "More actions", "bot_more");
        x -= 32.;
        let members_r = Rect::from_center_size(pos2(x, top.center().y), vec2(28., 28.));
        let members_tip = self.active_cloud_bot().map(|b| format!("{} members", b.member_user_ids.len())).unwrap_or_else(|| "Members".to_string());
        let members = icon_button(ui, members_r, Icon::User, &members_tip, "bot_members");
        motion::menu(&members, 220., |ui| {
            if let Some(bot) = self.active_cloud_bot() {
                ui.label(&members_tip);
                if bot.member_user_ids.is_empty() {
                    ui.label(RichText::new("No members listed").size(11.5).color(theme::sub()));
                } else {
                    ScrollArea::vertical().max_height(210.).show(ui, |ui| {
                        for id in &bot.member_user_ids {
                            ui.label(id);
                        }
                    });
                }
            } else {
                ui.label("Local bot on this device");
            }
        });
        x -= 32.;
        let gear_r = Rect::from_center_size(pos2(x, top.center().y), vec2(28., 28.));
        if icon_button(ui, gear_r, Icon::Settings, "Bot settings", "bot_settings_toggle").clicked() {
            self.bots_page.settings_open = !self.bots_page.settings_open;
        }
        let mut refresh_detail = false;
        let mut mark_read = false;
        let mut archive: Option<bool> = None;
        motion::menu(&more, 180., |ui| {
            ui.checkbox(&mut self.bots_page.show_activity, "Show activity & thoughts");
            if let Some(bot) = self.active_cloud_bot() {
                ui.separator();
                if ui.button("Refresh detail").clicked() { refresh_detail = true; }
                if ui.button("Mark as read").clicked() { mark_read = true; }
                let label = if bot.archived { "Unarchive bot" } else { "Archive bot" };
                if ui.button(label).clicked() { archive = Some(!bot.archived); }
            }
        });
        if let Some(bot) = self.active_cloud_bot() {
            if refresh_detail {
                self.bots_page.request_detail(&self.ctx.clone(), &bot);
            }
            if mark_read && !bot.chat_id.is_empty() {
                let chat_id = bot.chat_id.clone();
                let org = bot.org_id.clone();
                self.bots_page.mutate(&self.ctx.clone(), bot.id.clone(), false, true, move || {
                    cloud::mark_bot_chat_read(&chat_id, &org).map(|_| "Marked as read".to_string())
                });
            }
            if let Some(next) = archive {
                let id = bot.id.clone();
                let org = bot.org_id.clone();
                self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, true, move || {
                    cloud::set_bot_archived(&id, &org, next).map(|_| if next { "Bot archived".into() } else { "Bot unarchived".into() })
                });
            }
        }

        if self.chat.permissions.first().is_some_and(requests::is_question) {
            let left = area.center().x - col_w * 0.5 + 12.;
            self.question_card(ui, left, col_w - 24., transcript_bottom - 10.);
        } else if !self.chat.permissions.is_empty() {
            let comp_top = transcript_bottom;
            let pr = rect(pos2(area.center().x - col_w * 0.5 + 12., comp_top - 68.), col_w - 24., 58.);
            let mut permission_ui = child(ui, pr, "bot_permission_card");
            permission_ui.multiply_opacity(motion::appear(ui.ctx(), Id::unique("bot_perm_anim"), motion::OPEN));
            Frame::new().fill(theme::surface_alt()).stroke(Stroke::new(1., theme::amber().gamma_multiply(0.45))).corner_radius(12).inner_margin(Margin::symmetric(12, 8)).show(&mut permission_ui, |ui| {
                ui.set_width(pr.width() - 24.);
                let req = self.chat.permissions.first().cloned().unwrap_or_default();
                let title = req["params"]["toolCall"]["title"].as_str().unwrap_or("Permission request");
                ui.label(RichText::new(format!("Permission · {}", title)).font(semi(12.5)).color(theme::fg()));
                let mut answer: Option<Option<String>> = None;
                ui.horizontal_wrapped(|ui| {
                    if let Some(options) = req["params"]["options"].as_array() {
                        for (i, opt) in options.iter().enumerate() {
                            let (Some(id), Some(name)) = (opt["optionId"].as_str(), opt["name"].as_str()) else { continue };
                            let b = if i == 0 { Button::new(RichText::new(name).color(theme::on_primary())).fill(theme::primary()) } else { Button::new(name) };
                            if ui.add(b).clicked() { answer = Some(Some(id.to_owned())); }
                        }
                    }
                    if ui.button("Deny").clicked() { answer = Some(None); }
                });
                if let Some(option) = answer {
                    let request = self.chat.answer(option.as_deref());
                    if let Some(t) = &self.transport { t.send(request); }
                }
            });
        }

        let mut y = area.bottom() - composer_h + 8.;
        if self.call.is_some() || self.want_call {
            let cr = rect(pos2(area.center().x - composer_w * 0.5, y), composer_w, 34.);
            let mut call_ui = child(ui, cr, "bot_voice_banner");
            call_ui.multiply_opacity(motion::appear(ui.ctx(), Id::unique("bot_call_anim"), motion::OPEN));
            Frame::new().fill(theme::surface()).stroke(Stroke::new(1., theme::border())).corner_radius(12).inner_margin(Margin::symmetric(10, 4)).show(&mut call_ui, |ui| {
                ui.set_width(cr.width() - 20.);
                ui.horizontal(|ui| {
                    let active = self.call.is_some();
                    ui.label(RichText::new(if active { "Voice call active" } else { "Starting voice call..." }).size(12.).color(theme::fg()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("End Call").clicked() { self.end_call(); }
                        if let Some(call) = &self.call {
                            if ui.small_button(if call.is_deafened() { "Undeafen" } else { "Deafen" }).clicked() {
                                call.deafened.store(!call.is_deafened(), std::sync::atomic::Ordering::Relaxed);
                            }
                            if ui.small_button(if call.is_muted() { "Unmute" } else { "Mute" }).clicked() {
                                call.set_muted(!call.is_muted());
                            }
                        }
                    });
                });
            });
            y += 40.;
        }

        let comp = rect(
            pos2(area.center().x - composer_w * 0.5, y),
            composer_w,
            area.bottom() - y - bottom_inset,
        );
        ui.painter()
            .rect_filled(comp, layout.radius, theme::desktop_card());
        ui.painter().rect_stroke(
            comp,
            layout.radius,
            Stroke::new(1., theme::border()),
            StrokeKind::Inside,
        );
        let padding = layout.inset + 4.;
        let mut text_top = comp.top() + padding + 1.;
        if !self.attachments.is_empty() {
            let row = rect(
                pos2(comp.left() + padding, text_top),
                comp.width() - padding * 2.,
                24.,
            );
            self.attachment_chips(&mut child(ui, row, "bot_attachment_chips"));
            text_top += 40.;
        }

        let input_rect = Rect::from_min_max(
            pos2(comp.left() + padding, text_top),
            pos2(comp.right() - padding, layout.toolbar_top(comp)),
        );
        let input_ui = child(ui, input_rect, "bot_prompt_input");
        let prompt_id = Id::unique(("bot_prompt_text", self.chat.tab_id));
        let focused = input_ui.ctx().memory(|m| m.has_focus(prompt_id));
        let focused = focused || self.native.focused(self.chat.tab_id);
        let enter_send = focused
            && !self.chat.waiting
            && !Popup::is_any_open(ui.ctx())
            && input_ui.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND, Key::Enter)
                    || i.consume_key(Modifiers::NONE, Key::Enter)
            });
        let hint = format!(
            "Tip: Search sessions and commands ( {} K )",
            platform::SHORTCUT.trim_end_matches('+')
        );
        let enter_send = {
            let enter = self.native_prompt(ui, input_rect, &hint, !self.chat.waiting, true);
            enter_send || (enter && !self.chat.waiting && !Popup::is_any_open(ui.ctx()))
        };
        composer_focus(ui, comp, layout.radius, prompt_id, focused);
        let controls_y = layout.toolbar_top(comp) + 14.;
        let attach_x = comp.left() + 27.;
        let attach_r = Rect::from_center_size(pos2(attach_x, controls_y), vec2(26., 26.));
        let attach = hit(ui, attach_r, "bot_attach").on_hover_text("Add files");
        art::icon_resp(ui, attach_r.center(), Icon::Plus, 14., theme::fg2(), &attach);
        if attach.clicked() {
            self.attach_file();
        }
        let slash_r = Rect::from_center_size(pos2(attach_x + 28., controls_y), vec2(26., 26.));
        let slash = hit(ui, slash_r, "bot_slash").on_hover_text("Quick commands");
        art::icon_resp(ui, slash_r.center(), Icon::SlashBox, 13.5, theme::fg2(), &slash);
        let mut insert_prompt: Option<&str> = None;
        motion::menu(&slash, 210., |ui| {
            for (label, text) in [
                ("Summarize active work", "Give me a quick status update on what you're working on."),
                ("Check inbox items", "Check my open inbox items and tell me what needs attention."),
                ("Review recent changes", "Review the latest changes in this repository."),
            ] {
                if ui.button(label).clicked() {
                    insert_prompt = Some(text);
                    ui.close();
                }
            }
        });
        if let Some(text) = insert_prompt {
            if !self.draft.is_empty() && !self.draft.ends_with(' ') {
                self.draft.push(' ');
            }
            self.draft.push_str(text);
        }

        let mut x = comp.right() - layout.inset - 14.;
        let send_r = Rect::from_center_size(pos2(x, controls_y), vec2(29., 29.));
        let can_send = !self.draft.trim().is_empty() || !self.attachments.is_empty();
        let sending = self.chat.waiting;
        let send_resp = hit(ui, send_r, "bot_send").on_hover_text(if sending { "Stop" } else { "Send" });
        let send_fill = if sending {
            theme::red().gamma_multiply(0.88)
        } else if can_send {
            theme::fg()
        } else if !theme::is_light() {
            Color32::from_gray(146)
        } else {
            theme::tint(34)
        };
        let send_ink = if sending {
            Color32::WHITE
        } else if can_send {
            theme::solid_bg()
        } else {
            theme::solid_bg().gamma_multiply(0.8)
        };
        ui.painter().circle_filled(send_r.center(), 13.5, send_fill);
        if sending {
            ui.painter().rect_filled(Rect::from_center_size(send_r.center(), vec2(8., 8.)), 1.5, send_ink);
        } else {
            art::arrow_up(ui.painter(), send_r.center(), send_ink);
        }
        let send_clicked = send_resp.clicked();
        if send_clicked {
            if sending {
                self.stop();
            } else if can_send {
                self.send_bot_prompt();
            }
        }
        if enter_send && can_send {
            self.send_bot_prompt();
        }
        x -= 32.;
        let voice_r = Rect::from_center_size(pos2(x, controls_y), vec2(26., 26.));
        let in_call = self.call.is_some() || self.want_call;
        let voice = hit(ui, voice_r, "bot_voice").on_hover_text(if in_call { "End voice call" } else { "Start voice call" });
        art::icon_resp(ui, voice_r.center(), Icon::Waveform, 13.5, if in_call { theme::primary() } else { theme::fg2() }, &voice);
        if voice.clicked() {
            if in_call {
                self.end_call();
            } else if self.chatting && self.transport.is_some() {
                self.start_call();
            } else {
                self.notice = "Start a bot session before calling.".into();
            }
        }
        x -= 28.;
        let mic_r = Rect::from_center_size(pos2(x, controls_y), vec2(26., 26.));
        let mic = hit(ui, mic_r, "bot_mic").on_hover_text("Dictate");
        art::icon_resp(ui, mic_r.center(), Icon::Mic, 13.5, theme::fg2(), &mic);
        if mic.clicked() {
            ui.ctx().memory_mut(|m| m.request_focus(prompt_id));
            if let Err(msg) = voice::start_dictation() {
                self.notice = msg.into();
            }
        }
        x -= 24.;

        if self.chat.is_aicore() {
            let slot = Rect::from_min_max(
                pos2((slash_r.right() + 6.).min(x), controls_y - 13.),
                pos2(x, controls_y + 13.),
            );
            self.session_mode_picker(ui, comp, Some(slot));
            return;
        }
        let modes = self
            .active_cloud_bot()
            .and_then(|bot| self.bots_page.details.get(&bot.id))
            .and_then(|d| d.modes.clone())
            .unwrap_or_default();
        let current_mode = &modes.default_devin_mode;
        let orch_mode = modes.orchestrator_devin_mode.as_deref().unwrap_or("normal");
        let mode_label = bot_mode_summary(&modes);
        let session_model_label = cloud::format_devin_mode(current_mode);
        let mode_font = FontId::proportional(13.);
        let mw = (text_width(ui, &mode_label, mode_font.clone()) + 18.)
            .min((x - slash_r.right() - 6.).max(0.));
        let mode_r = Rect::from_center_size(pos2(x - mw * 0.5, controls_y), vec2(mw, 26.));
        let mode_resp = hit(ui, mode_r, "bot_mode");
        if mode_resp.hovered() {
            ui.painter().rect_filled(mode_r, 8, theme::tint(14));
        }
        if mw > 16. {
            centered_label(
                ui,
                pos2(mode_r.left() + 8., mode_r.center().y),
                &mode_label,
                mode_font,
                theme::fg2(),
                mw - 14.,
            );
        }
        let mut next_mode: Option<String> = None;
        let mut next_orch: Option<String> = None;
        let mut open_harness = false;
        let preview_open_id = Id::unique("bot_orch_previews_open");
        let sessions_open_id = Id::unique("bot_orch_sessions_open");
        Popup::menu(&mode_resp)
            .width(238.)
            .align(RectAlign::BOTTOM_END)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                motion::popup_enter(ui, ui.scope_id().with("bot_mode_anim"), 0.95, 6.);
                ui.set_min_width(220.);
                let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                ui.painter().text(pos2(hr.left() + 8., hr.center().y), Align2::LEFT_CENTER, "Orchestrator", semi(12.), theme::sub());
                art::chevron(ui.painter(), pos2(hr.right() - 12., hr.center().y), vec2(0., 1.), theme::sub());
                ui.add_space(2.);
                let dim = theme::tint(60);
                for (id, label, icon_kind) in [
                    ("fusion", "Fusion", 0u8),
                    ("ultra", "Ultra", 1u8),
                    ("normal", "Normal", 2u8),
                ] {
                    if modes.unavailable_modes.iter().any(|v| v == id) {
                        continue;
                    }
                    let selected = orch_mode.eq_ignore_ascii_case(id);
                    let resp = orchestrator_row(ui, label, selected, false, |p, c, color| match icon_kind {
                        0 => snapicon::paint(p, c, Icon::Link, 12., color, 0.),
                        1 => paint_signal_bars(p, c, 3, color, dim),
                        _ => paint_signal_bars(p, c, 2, color, dim),
                    });
                    if resp.clicked() {
                        next_orch = Some(id.to_string());
                        ui.close();
                    }
                }
                let mut previews_open = ui.data(|d| d.get_temp::<bool>(preview_open_id).unwrap_or(false));
                let prev_resp = orchestrator_row(ui, "Previews", false, !previews_open, |p, c, color| {
                    snapicon::paint(p, c, Icon::More, 12.5, color, 0.);
                });
                let prev_clicked = prev_resp.clicked();
                if prev_clicked {
                    previews_open = !previews_open;
                    ui.data_mut(|d| d.insert_temp(preview_open_id, previews_open));
                }
                let prev_t = motion::reveal(ui.ctx(), preview_open_id.with("anim"), previews_open);
                if prev_t > 0.01 {
                    ui.scope(|ui| {
                        ui.multiply_opacity(prev_t);
                    for mode in ["fast", "max", "lite"] {
                        if modes.unavailable_modes.iter().any(|v| v == mode) {
                            continue;
                        }
                        let selected = orch_mode.eq_ignore_ascii_case(mode);
                        let label = format!("    {}", cloud::format_devin_mode(mode));
                        let row_resp = ui.selectable_label(selected, label);
                        if row_resp.clicked() {
                            next_orch = Some(mode.to_string());
                            ui.close();
                        }
                    }
                    });
                }
                ui.add_space(4.);
                ui.separator();
                ui.add_space(4.);
                let connect_resp = ui
                    .add(
                        Label::new(
                            RichText::new("Connect your own model to use your API plan.")
                                .size(11.5)
                                .color(theme::sub()),
                        )
                        .wrap()
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if connect_resp.clicked() {
                    open_harness = true;
                    ui.close();
                }
                ui.add_space(4.);
                ui.separator();
                ui.add_space(2.);
                let mut sessions_open = ui.data(|d| d.get_temp::<bool>(sessions_open_id).unwrap_or(false));
                let (sr, sresp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
                ui.painter().rect_filled(sr, 7, motion::hover_fill(ui.ctx(), &sresp, 14));
                ui.painter().text(pos2(sr.left() + 8., sr.center().y), Align2::LEFT_CENTER, "Sessions", FontId::proportional(12.), theme::sub());
                let right_text = format!("{session_model_label} ");
                let rt_rect = ui.painter().text(pos2(sr.right() - 18., sr.center().y), Align2::RIGHT_CENTER, &right_text, semi(12.), theme::fg());
                let _ = rt_rect;
                let sdir = chat::chevron_dir(ui, &sresp, sessions_open);
                art::chevron(ui.painter(), pos2(sr.right() - 10., sr.center().y), sdir, theme::sub());
                let sclicked = sresp.on_hover_cursor(CursorIcon::PointingHand).clicked();
                if sclicked {
                    sessions_open = !sessions_open;
                    ui.data_mut(|d| d.insert_temp(sessions_open_id, sessions_open));
                }
                let sess_t = motion::reveal(ui.ctx(), sessions_open_id.with("anim"), sessions_open);
                if sess_t > 0.01 {
                    ui.scope(|ui| {
                        ui.multiply_opacity(sess_t);
                    for mode in ["gpt-6-3-astra", "normal", "fast", "max", "lite"] {
                        if modes.unavailable_modes.iter().any(|value| value == mode) {
                            continue;
                        }
                        let label = cloud::format_devin_mode(mode);
                        let selected = current_mode == mode || (current_mode.is_empty() && mode == "normal");
                        let text = if selected { format!("✓ {label}") } else { format!("   {label}") };
                        if ui.selectable_label(selected, text).clicked() {
                            next_mode = Some(mode.to_string());
                            ui.close();
                        }
                    }
                    });
                }
            });
        if open_harness {
            self.open_settings(account::SettingsTab::Harness);
        }
        if let Some(orch) = next_orch
            && let Some(bot) = self.active_cloud_bot()
        {
            let id = bot.id.clone();
            let org = bot.org_id.clone();
            self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                cloud::set_bot_orchestrator_mode(&id, &org, Some(&orch)).map(|_| "Orchestrator mode updated".into())
            });
        }
        if let Some(mode) = next_mode
            && let Some(bot) = self.active_cloud_bot()
        {
            let id = bot.id.clone();
            let org = bot.org_id.clone();
            self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                cloud::set_bot_default_mode(&id, &org, &mode).map(|_| "Default mode updated".into())
            });
        }
    }
}

impl App {
    fn picture_setting(&mut self, ui: &mut Ui) {
        let (name, url, accent, _) = self.active_bot_display();
        let id = match &self.bots_page.active {
            Some(ActiveBot::Cloud(id) | ActiveBot::Local(id)) => id.clone(),
            None => return,
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::hover());
        paint_bot_avatar(
            ui,
            &self.bots_page.avatars,
            &self.prefs.bot_avatars,
            &id,
            &url,
            r.left_center() + vec2(30., 0.),
            26.,
            &name,
            accent,
            Mood::Idle,
        );
        let button = rect(r.left_center() + vec2(74., -14.), 118., 28.);
        let label = if self.bots_page.picture_open { "Cancel" } else { "Change picture" };
        if ui.place(button, Button::new(label)).clicked() {
            self.bots_page.picture_open = !self.bots_page.picture_open;
            let current = cogs::from_url(&url)
                .map(|(cog, color)| (0, cog, color))
                .or_else(|| self.prefs.bot_avatars.get(&id).copied())
                .or_else(|| self.prefs.bot_avatars.get(&url).copied());
            if let Some((kind, shape, color)) = current {
                self.bots_page.create_avatar_tab = kind;
                self.bots_page.create_color = color;
                if kind == 1 {
                    self.bots_page.create_icon = shape;
                } else {
                    self.bots_page.create_cog = shape;
                }
            }
        }
        if self.bots_page.picture_open {
            ui.add_space(6.);
            self.avatar_picker(ui);
            ui.add_space(8.);
            if ui.add(Button::new("Save picture").min_size(vec2(118., 30.))).clicked() {
                self.bots_page.picture_open = false;
                let ctx = self.ctx.clone();
                if let Some(bot) = self.active_cloud_bot() {
                    self.bots_page.save_cloud_avatar(&ctx, &bot);
                } else {
                    self.bots_page.save_local_avatar(&ctx, &id);
                }
            }
        }
        ui.add_space(12.);
    }

    fn bot_settings_drawer(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::chrome());
        ui.painter().line_segment([area.left_top(), area.left_bottom()], Stroke::new(1., theme::border_subtle()));
        let inner = area.shrink2(vec2(0., 16.));
        let mut su = child(ui, inner, "bot_settings_inner");
        scroll_column(&mut su, ScrollArea::vertical(), inner.width() - 36., |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Bot settings").font(semi(14.)).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        self.bots_page.settings_open = false;
                    }
                });
            });
            ui.add_space(10.);

            self.picture_setting(ui);
            if let Some(bot) = self.active_cloud_bot() {
                let detail = self.bots_page.details.get(&bot.id).cloned();
                ui.label(RichText::new("Name").size(11.5).color(theme::sub()));
                if self.bots_page.settings_name_synced_for != bot.id {
                    self.bots_page.settings_name_buf = bot.name.clone();
                    self.bots_page.settings_name_synced_for = bot.id.clone();
                }
                ui.add(TextEdit::singleline(&mut self.bots_page.settings_name_buf).desired_width(f32::INFINITY));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save name").clicked() {
                        let name = self.bots_page.settings_name_buf.trim().to_string();
                        if name.is_empty() {
                            self.notice = "Bot name cannot be empty.".into();
                        } else {
                            let id = bot.id.clone();
                            let org = bot.org_id.clone();
                            self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, true, move || {
                                cloud::patch_bot(&id, &org, serde_json::json!({ "name": name })).map(|_| "Bot name saved".into())
                            });
                        }
                    }
                    let archive_label = if bot.archived { "Unarchive" } else { "Archive" };
                    if ui.button(archive_label).clicked() {
                        let id = bot.id.clone();
                        let org = bot.org_id.clone();
                        let next = !bot.archived;
                        self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, true, move || {
                            cloud::set_bot_archived(&id, &org, next).map(|_| if next { "Bot archived".into() } else { "Bot unarchived".into() })
                        });
                    }
                });
                ui.add_space(14.);
                ui.separator();
                ui.add_space(10.);

                if let Some(detail) = detail.clone() {
                    ui.label(RichText::new("Modes").font(semi(12.5)).color(theme::fg()));
                    ui.label(RichText::new(format!("Default: {}", cloud::format_devin_mode(&detail.modes.clone().unwrap_or_default().default_devin_mode))).size(12.).color(theme::sub()));
                    ui.horizontal_wrapped(|ui| {
                        for mode in ["normal", "fast", "max", "lite"] {
                            if detail.modes.as_ref().is_some_and(|m| m.unavailable_modes.iter().any(|value| value == mode)) {
                                continue;
                            }
                            if ui.small_button(cloud::format_devin_mode(mode)).clicked() {
                                let id = bot.id.clone();
                                let org = bot.org_id.clone();
                                self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                                    cloud::set_bot_default_mode(&id, &org, mode).map(|_| "Default mode updated".into())
                                });
                            }
                        }
                    });
                    ui.add_space(4.);
                    let orch = detail.modes.as_ref().and_then(|m| m.orchestrator_devin_mode.clone()).unwrap_or_else(|| "inherit".into());
                    ui.label(RichText::new(format!("Orchestrator: {}", if orch.is_empty() { "inherit" } else { &orch })).size(12.).color(theme::sub()));
                    ui.horizontal_wrapped(|ui| {
                        for (label, mode) in [("Inherit", ""), ("Normal", "normal"), ("Fast", "fast"), ("Max", "max")] {
                            if ui.small_button(label).clicked() {
                                let id = bot.id.clone();
                                let org = bot.org_id.clone();
                                let mode = if mode.is_empty() { None } else { Some(mode) };
                                self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                                    cloud::set_bot_orchestrator_mode(&id, &org, mode).map(|_| "Orchestrator mode updated".into())
                                });
                            }
                        }
                    });
                    ui.add_space(14.);
                    ui.separator();
                    ui.add_space(10.);

                    ui.label(RichText::new("Budget").font(semi(12.5)).color(theme::fg()));
                    if let Some(budget) = detail.budget.clone() {
                        ui.label(RichText::new(format!("Used {:.2} ACU · projected {:.2}", budget.usage_acus, budget.projected_usage_acus)).size(12.).color(theme::fg2()));
                        ui.label(RichText::new(format!("Effective limit: {}", budget.effective_acu_limit.map(|v| format!("{v:.2} ACU")).unwrap_or_else(|| "none".into()))).size(11.5).color(theme::sub()));
                        if !budget.payer_name.is_empty() {
                            ui.label(RichText::new(format!("Payer: {}", budget.payer_name)).size(11.5).color(theme::sub()));
                        }
                        ui.label(RichText::new(format!("{} → {}", budget.window_start, budget.window_end)).size(10.5).color(theme::sub()));
                    }
                    if self.bots_page.settings_budget_synced_for != bot.id
                        && let Some(limit) = detail.budget.as_ref().and_then(|b| b.acu_limit)
                    {
                        self.bots_page.settings_budget_buf = format!("{limit:.2}");
                        self.bots_page.settings_budget_synced_for = bot.id.clone();
                    }
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut self.bots_page.settings_budget_buf).desired_width(86.).hint_text("ACU limit"));
                        if ui.button("Save").clicked() {
                            let raw = self.bots_page.settings_budget_buf.trim();
                            let parsed = if raw.is_empty() {
                                Ok(None)
                            } else {
                                raw.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.).map(Some).ok_or(())
                            };
                            match parsed {
                                Ok(limit) => {
                                    let id = bot.id.clone();
                                    let org = bot.org_id.clone();
                                    self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                                        cloud::set_bot_budget_limit(&id, &org, limit).map(|_| "Budget limit updated".into())
                                    });
                                }
                                Err(()) => self.notice = "Enter a valid non-negative ACU limit.".into(),
                            }
                        }
                        if ui.button("Clear").clicked() {
                            self.bots_page.settings_budget_buf.clear();
                            let id = bot.id.clone();
                            let org = bot.org_id.clone();
                            self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                                cloud::set_bot_budget_limit(&id, &org, None).map(|_| "Budget limit cleared".into())
                            });
                        }
                    });
                    ui.add_space(14.);
                    ui.separator();
                    ui.add_space(10.);

                    ui.label(RichText::new(format!("Memory files ({})", detail.memory_files.len())).font(semi(12.5)).color(theme::fg()));
                    if detail.memory_files.is_empty() {
                        ui.label(RichText::new("No memory files").size(12.).color(theme::sub()));
                    } else {
                        if self.bots_page.selected_memory_path.is_empty() {
                            self.bots_page.selected_memory_path = detail.memory_files[0].path.clone();
                        }
                        for file in &detail.memory_files {
                            let selected = self.bots_page.selected_memory_path == file.path;
                            let text = if selected { format!("• {}", file.path) } else { file.path.clone() };
                            if ui.add(Label::new(RichText::new(text).size(11.5).color(if selected { theme::primary() } else { theme::fg2() })).sense(Sense::click())).clicked() {
                                self.bots_page.selected_memory_path = file.path.clone();
                            }
                        }
                        if let Some(file) = detail.memory_files.iter().find(|f| f.path == self.bots_page.selected_memory_path) {
                            ui.add_space(5.);
                            Frame::new().fill(theme::surface_alt()).corner_radius(8).inner_margin(Margin::symmetric(9, 8)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ScrollArea::vertical().max_height(170.).show(ui, |ui| {
                                    let body = if file.is_binary { "[binary memory file]".to_string() } else { file.content.clone() };
                                    ui.add(Label::new(RichText::new(body).monospace().size(10.5).color(theme::fg2())).wrap());
                                });
                            });
                        }
                    }

                    if let Some(board) = detail.inbox.clone() {
                        ui.add_space(14.);
                        ui.separator();
                        ui.add_space(10.);
                        let (needs, snoozed, done) = split_inbox_tickets(&board);
                        ui.label(RichText::new("Inbox").font(semi(12.5)).color(theme::fg()));
                        ui.label(RichText::new(format!("{} need you · {} snoozed · {} done", needs.len(), snoozed.len(), done.len())).size(11.5).color(theme::sub()));
                        for ticket in needs.iter().take(5) {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(short(&ticket.title, 42)).size(11.5).color(theme::fg2()));
                                if ui.small_button("Done").clicked() {
                                    self.ticket_action(bot.id.clone(), board.board_id.clone(), ticket.ticket_id.clone(), "inbox-resolve", "Resolved inbox item");
                                }
                            });
                        }
                    }
                } else if self.bots_page.loading_detail.contains(&bot.id) {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Loading bot details...").size(12.).color(theme::sub()));
                    });
                } else {
                    if let Some(error) = self.bots_page.detail_errors.get(&bot.id).cloned() {
                        ui.label(RichText::new(short(&error, 140)).size(12.).color(theme::red()));
                    } else {
                        ui.label(RichText::new("Bot details are not loaded.").size(12.).color(theme::sub()));
                    }
                    if ui.button("Retry").clicked() {
                        self.bots_page.request_detail(&self.ctx, &bot);
                    }
                }
            } else if let Some(local) = self.active_local_bot() {
                ui.label(RichText::new("Local bot").font(semi(12.5)).color(theme::fg()));
                ui.label(RichText::new("Name").size(11.5).color(theme::sub()));
                if self.bots_page.settings_name_synced_for != local.id {
                    self.bots_page.settings_name_buf = local.name.clone();
                    self.bots_page.settings_name_synced_for = local.id.clone();
                }
                ui.add(TextEdit::singleline(&mut self.bots_page.settings_name_buf).desired_width(f32::INFINITY));
                ui.add_space(8.);
                ui.label(RichText::new("Workspace").size(11.5).color(theme::sub()));
                ui.label(RichText::new(local.folder.display().to_string()).size(11.).color(theme::fg2()));
                if ui.small_button("Change workspace...").clicked()
                    && let Some(path) = rfd::FileDialog::new().set_directory(&local.folder).pick_folder()
                {
                    if let Some(stored) = self.prefs.bots.iter_mut().find(|b| b.id == local.id) {
                        stored.folder = path;
                        let updated = stored.clone();
                        self.save_bot(updated);
                    }
                }
                ui.add_space(8.);
                ui.label(RichText::new("Instructions").size(11.5).color(theme::sub()));
                let mut instructions = self.prefs.bots.iter().find(|b| b.id == local.id).map(|b| b.instructions.clone()).unwrap_or_else(|| local.instructions.clone());
                if TextEdit::multiline(&mut instructions).desired_width(f32::INFINITY).desired_rows(6).show(ui).response.changed() {
                    if let Some(stored) = self.prefs.bots.iter_mut().find(|b| b.id == local.id) {
                        stored.instructions = instructions.clone();
                    }
                }
                ui.label(RichText::new("Memory").size(11.5).color(theme::sub()));
                let mut memory = self.prefs.bots.iter().find(|b| b.id == local.id).map(|b| b.memory.clone()).unwrap_or_else(|| local.memory.clone());
                if TextEdit::multiline(&mut memory).desired_width(f32::INFINITY).desired_rows(5).show(ui).response.changed() {
                    if let Some(stored) = self.prefs.bots.iter_mut().find(|b| b.id == local.id) {
                        stored.memory = memory.clone();
                    }
                }
                ui.label(RichText::new("Goals (one per line)").size(11.5).color(theme::sub()));
                let current = self.prefs.bots.iter().find(|b| b.id == local.id).cloned().unwrap_or(local.clone());
                let mut goals = current.goals.iter().map(|g| g.description.as_str()).collect::<Vec<_>>().join("\n");
                if TextEdit::multiline(&mut goals).desired_width(f32::INFINITY).desired_rows(4).show(ui).response.changed() {
                    if let Some(stored) = self.prefs.bots.iter_mut().find(|b| b.id == local.id) {
                        stored.goals = goals.lines().filter(|l| !l.trim().is_empty()).map(|description| bots::Goal { description: description.into(), done: false }).collect();
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save").clicked() {
                        if let Some(stored) = self.prefs.bots.iter().find(|b| b.id == local.id).cloned() {
                            let mut updated = stored;
                            updated.name = self.bots_page.settings_name_buf.clone();
                            self.save_bot(updated);
                        }
                    }
                    let archive_label = if local.archived { "Unarchive" } else { "Archive" };
                    if ui.button(archive_label).clicked() {
                        if let Some(stored) = self.prefs.bots.iter().find(|b| b.id == local.id).cloned() {
                            let mut updated = stored;
                            updated.archived = !updated.archived;
                            self.save_bot(updated);
                        }
                    }
                });
            } else {
                ui.label(RichText::new("Select a bot to edit its settings.").size(12.).color(theme::sub()));
            }
        });
    }
}

impl App {
    fn bot_modals(&mut self, ui: &mut Ui, _area: Rect) {
        if self.bots_page.templates_modal {
            self.bots_page.templates_modal = false;
            self.open_create_bot_wizard();
        }
        if self.bots_page.create_modal {
            self.create_bot_modal(ui);
        }
    }

    /// Cogs, icons or an uploaded picture, and a color.
    fn avatar_picker(&mut self, ui: &mut Ui) {
        let active_color = cogs::COLORS[self.bots_page.create_color % cogs::COLORS.len()];
            Frame::new()
                .fill(if theme::is_light() { theme::surface() } else { Color32::from_rgb(0x23, 0x23, 0x26) })
                .stroke(Stroke::new(1., theme::border_subtle()))
                .corner_radius(12)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        for (idx, tab_label) in [(0u8, "Cogs"), (1, "Icons"), (2, "Upload")] {
                            let active = self.bots_page.create_avatar_tab == idx;
                            let w = text_width(ui, tab_label, FontId::proportional(12.5)) + 18.;
                            let (tr, tresp) = ui.allocate_exact_size(vec2(w, 26.), Sense::click());
                            if active {
                                ui.painter().rect_filled(tr, 7, theme::tint(24));
                            } else {
                                ui.painter().rect_filled(tr, 7, motion::hover_fill(ui.ctx(), &tresp, 14));
                            }
                            ui.painter().text(tr.center(), Align2::CENTER_CENTER, tab_label, FontId::proportional(12.5), if active { theme::fg() } else { theme::sub() });
                            if tresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                self.bots_page.create_avatar_tab = idx;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (rr, _) = ui.allocate_exact_size(vec2(26., 26.), Sense::hover());
                            if icon_button(ui, rr, Icon::Refresh, "Randomize", "bot_avatar_rand").clicked() {
                                let seed = (ui.input(|i| i.time) * 1000.) as usize;
                                self.bots_page.create_cog = (self.bots_page.create_cog + 7 + (seed % 5)) % 24;
                                self.bots_page.create_icon = (self.bots_page.create_icon + 5 + (seed % 7)) % 24;
                                self.bots_page.create_color = (self.bots_page.create_color + 3 + (seed % 4)) % cogs::COLORS.len();
                            }
                        });
                    });
                    ui.add_space(10.);
                    let grid_w = ui.available_width();
                    match self.bots_page.create_avatar_tab {
                        2 => {
                            let (drop_r, _) = ui.allocate_exact_size(vec2(grid_w, 206.), Sense::hover());
                            let mut du = child(ui, drop_r, "bot_avatar_upload");
                            du.vertical_centered(|ui| {
                                ui.add_space(46.);
                                if let Some(tex) = &self.bots_page.create_upload_tex {
                                    ui.image((tex.id(), vec2(64., 64.)));
                                    ui.add_space(8.);
                                } else {
                                    ui.label(RichText::new("Upload a PNG or JPEG avatar").size(13.).color(theme::sub()));
                                    ui.add_space(10.);
                                }
                                if ui.button("Choose image…").clicked()
                                    && let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg"]).pick_file()
                                    && let Ok(bytes) = std::fs::read(&path)
                                    && let Ok(img) = image::load_from_memory(&bytes)
                                {
                                    let rgba = img.to_rgba8();
                                    let (w, h) = rgba.dimensions();
                                    let color = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                                    let tex = ui.ctx().load_texture("create_bot_upload", color, TextureOptions::LINEAR);
                                    self.bots_page.create_upload_path = Some(path);
                                    self.bots_page.create_upload_tex = Some(tex);
                                }
                            });
                        }
                        tab => {
                            let cols = 6;
                            let rows = 4;
                            let cell_w = (grid_w / cols as f32).floor();
                            let cell_h = 52.;
                            let (grid_r, _) = ui.allocate_exact_size(vec2(grid_w, rows as f32 * cell_h), Sense::hover());
                            for i in 0..24 {
                                let col = i % cols;
                                let row = i / cols;
                                let cell = rect(pos2(grid_r.left() + col as f32 * cell_w, grid_r.top() + row as f32 * cell_h), cell_w, cell_h).shrink(2.);
                                let selected = if tab == 1 { self.bots_page.create_icon == i } else { self.bots_page.create_cog == i };
                                let resp = ui.interact(cell, ui.scope_id().with(("bot_grid", tab, i)), Sense::click());
                                let hover = motion::hover(ui.ctx(), &resp);
                                if selected {
                                    ui.painter().rect_filled(cell, 10, theme::tint(24));
                                } else if hover > 0.01 {
                                    ui.painter().rect_filled(cell, 10, theme::tint((hover * 14.) as u8));
                                }
                                if tab == 1 {
                                    snapicon::paint_resp(ui, cell.center(), BOT_ICON_CHOICES[i], 22., if selected { active_color } else { theme::fg2() }, &resp);
                                } else {
                                    let mood = if hover > 0.5 { Mood::Happy } else { Mood::Idle };
                                cogs::paint(ui, cell.center(), cell.height() * 0.94, i, self.bots_page.create_color, mood, &format!("pick{i}"));
                                }
                                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    if tab == 1 {
                                        self.bots_page.create_icon = i;
                                    } else {
                                        self.bots_page.create_cog = i;
                                    }
                                }
                            }
                        }
                    }
                });
            ui.add_space(12.);
            let (sw_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
            let sw_step = sw_r.width() / cogs::COLORS.len() as f32;
            for (i, &c) in cogs::COLORS.iter().enumerate() {
                let sc = pos2(sw_r.left() + sw_step * (i as f32 + 0.5), sw_r.center().y);
                let hit_r = Rect::from_center_size(sc, Vec2::splat(26.));
                let resp = ui.interact(hit_r, ui.scope_id().with(("bot_swatch", i)), Sense::click());
                let hover = motion::hover(ui.ctx(), &resp);
                let selected = self.bots_page.create_color == i;
                ui.painter().circle_filled(sc, 9.5 + hover * 1.2, c);
                if selected {
                    ui.painter().circle_stroke(sc, 12.2, Stroke::new(1.8, Color32::WHITE.gamma_multiply(0.9)));
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.bots_page.create_color = i;
                }
            }
    }

    fn create_bot_modal(&mut self, ui: &mut Ui) {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.bots_page.create_modal = false;
            self.bots_page.create_error.clear();
            self.bots_page.creating_cloud = false;
            return;
        }
        if self.bots_page.templates.is_empty()
            && !self.bots_page.loading_templates
            && let Some(org_id) = self.active_cloud_org()
        {
            self.bots_page.request_templates(&self.ctx.clone(), org_id);
        }
        let screen = ui.ctx().content_rect();
        let total_w = (screen.width() - 48.).clamp(540., 760.);
        let total_h = (screen.height() - 64.).clamp(410., 496.);
        let left_w = (total_w * 0.44).clamp(220., 336.);
        let mut close = false;
        let mut create = false;
        let mut retry_templates = false;
        let modal_frame = Frame::new()
            .fill(if theme::is_light() { theme::bg() } else { Color32::from_rgb(0x1f, 0x1f, 0x21) })
            .stroke(Stroke::new(1., theme::border()))
            .corner_radius(18)
            .inner_margin(Margin::same(10));
        let modal_resp = Modal::new(Id::unique("create_bot_modal"))
            .frame(modal_frame)
            .backdrop_color(Color32::from_black_alpha(150))
            .show(ui.ctx(), |ui| {
                motion::modal(ui, Id::unique("create_bot_modal_anim"));
                let (full_r, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());
                let left_r = rect(full_r.min, left_w, total_h);
                let right_r = Rect::from_min_max(pos2(left_r.right() + 20., full_r.top()), full_r.max);

                let card_fill = if theme::is_light() {
                    theme::surface()
                } else {
                    Color32::from_rgb(0x28, 0x28, 0x2b)
                };
                ui.painter().rect_filled(left_r, 13, card_fill);
                ui.painter().rect_stroke(left_r, 13, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                for corner in [
                    pos2(left_r.left() + 18., left_r.top() + 18.),
                    pos2(left_r.right() - 18., left_r.top() + 18.),
                    pos2(left_r.left() + 18., left_r.bottom() - 18.),
                    pos2(left_r.right() - 18., left_r.bottom() - 18.),
                ] {
                    ui.painter().circle_filled(corner, 6., theme::tint(14));
                }

                let step = self.bots_page.create_step;
                let step_t = motion::appear(ui.ctx(), Id::unique(("create_bot_step_anim", step)), 0.2);
                let selected_tpl = self
                    .bots_page
                    .create_template_id
                    .as_deref()
                    .and_then(|id| self.bots_page.templates.iter().find(|t| t.template_id == id))
                    .cloned();

                let mut left_ui = child(ui, left_r.shrink(22.), "create_bot_left");
                left_ui.multiply_opacity(step_t);
                if step == 0 {
                    if let Some(tpl) = &selected_tpl {
                        let cx = left_r.center().x;
                        let icon_c = pos2(cx, left_r.center().y - 54.);
                        paint_template_icon(left_ui.painter(), icon_c, 74., &tpl.icon);
                        let mut text_ui = child(&mut left_ui, rect(pos2(left_r.left() + 26., icon_c.y + 52.), left_w - 52., 130.), "tpl_preview_copy");
                        text_ui.vertical_centered(|ui| {
                            ui.label(RichText::new(&tpl.name).font(semi(18.)).color(theme::fg()));
                            ui.add_space(6.);
                            ui.add(Label::new(RichText::new(&tpl.description).size(12.5).color(theme::sub())).wrap());
                        });
                    } else {
                        let cx = left_r.center().x;
                        let cy = left_r.center().y - 34.;
                        paint_custom_bot_cluster(&left_ui, pos2(cx, cy), (left_w / 320.).clamp(0.76, 1.0));
                        let mut text_ui = child(&mut left_ui, rect(pos2(left_r.left() + 28., cy + 78.), left_w - 56., 90.), "custom_preview_copy");
                        text_ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Your custom Bot").font(semi(18.)).color(theme::fg()));
                            ui.add_space(6.);
                            ui.add(Label::new(RichText::new("Create your own Bot and tell it the outcome you want").size(12.5).color(theme::sub())).wrap());
                        });
                    }
                } else {
                    let preview_key = Id::unique((
                        "bot_preview_pop",
                        self.bots_page.create_avatar_tab,
                        self.bots_page.create_cog,
                        self.bots_page.create_icon,
                        self.bots_page.create_color,
                    ));
                    let pop = motion::appear(ui.ctx(), preview_key, 0.16);
                    let av_c = pos2(left_r.center().x, left_r.center().y - 44.);
                    let av_sz = 114. * (0.9 + 0.1 * pop);
                    match self.bots_page.create_avatar_tab {
                        1 => paint_icon_avatar(
                            &left_ui,
                            av_c,
                            av_sz * 0.45,
                            self.bots_page.create_icon,
                            self.bots_page.create_color,
                            "preview",
                        ),
                        2 if self.bots_page.create_upload_tex.is_some() => {
                            if let Some(tex) = &self.bots_page.create_upload_tex {
                                let img_r = Rect::from_center_size(av_c, Vec2::splat(av_sz * 0.92));
                                left_ui.painter().image(tex.id(), img_r, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
                            }
                        }
                        _ => cogs::paint(
                            &left_ui,
                            av_c,
                            av_sz * 1.15,
                            self.bots_page.create_cog,
                            self.bots_page.create_color,
                            Mood::Idle,
                            "preview",
                        ),
                    }
                    let name_r = rect(pos2(left_r.left() + 34., av_c.y + 68.), left_w - 68., 34.);
                    left_ui.painter().rect_filled(name_r, 8, theme::tint(18));
                    let mut name_ui = child(&mut left_ui, name_r.shrink2(vec2(10., 4.)), "create_bot_name_wrap");
                    name_ui.add(
                        TextEdit::singleline(&mut self.bots_page.create_name)
                            .align(Align2::CENTER_CENTER)
                            .desired_width(f32::INFINITY)
                            .frame(Frame::NONE)
                            .font(semi(16.5))
                            .text_color(theme::fg())
                            .hint_text("Bot name"),
                    );
                    left_ui.painter().text(
                        pos2(left_r.center().x, name_r.bottom() + 18.),
                        Align2::CENTER_CENTER,
                        cog_caption(self.bots_page.create_cog, self.bots_page.create_avatar_tab),
                        FontId::proportional(12.5),
                        theme::sub(),
                    );
                    let mode_r = rect(pos2(left_r.center().x - 68., left_r.bottom() - 42.), 136., 24.);
                    let mut mode_ui = child(&mut left_ui, mode_r, "create_bot_target");
                    mode_ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        ui.selectable_value(&mut self.bots_page.create_local, false, RichText::new("Cloud").size(11.5));
                        ui.selectable_value(&mut self.bots_page.create_local, true, RichText::new("Local").size(11.5));
                    });
                }

                let mut right_ui = child(ui, right_r, "create_bot_right");
                right_ui.multiply_opacity(step_t);
                let close_r = Rect::from_center_size(pos2(right_r.right() - 14., right_r.top() + 14.), vec2(26., 26.));
                if icon_button(&mut right_ui, close_r, Icon::Close, "Close", "create_bot_close").clicked() {
                    close = true;
                }
                right_ui.add_space(28.);
                let pill_btn = |ui: &mut Ui, label: &str, primary: bool, enabled: bool| -> Response {
                    let font = semi(13.);
                    let w = (text_width(ui, label, font.clone()) + 30.).max(72.);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 34.), if enabled { Sense::click() } else { Sense::hover() });
                    let hover = motion::hover(ui.ctx(), &resp);
                    let fill = if primary {
                        if enabled {
                            Color32::from_rgb(0xf2, 0xf2, 0xf4).gamma_multiply(0.92 + 0.08 * hover)
                        } else {
                            theme::tint(24)
                        }
                    } else {
                        theme::tint(14 + (hover * 14.) as u8)
                    };
                    let ink = if primary {
                        if enabled { Color32::from_rgb(0x14, 0x14, 0x16) } else { theme::sub() }
                    } else {
                        theme::fg()
                    };
                    ui.painter().rect_filled(r, 17, fill);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, ink);
                    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
                };

                if step == 0 {
                    right_ui.label(RichText::new("What's your goal?").font(semi(20.)).color(theme::fg()));
                    right_ui.add_space(4.);
                    right_ui.add(
                        Label::new(
                            RichText::new("Give a Bot an outcome to own. It plans the work, starts sessions and keeps going until it's done")
                                .size(12.5)
                                .color(theme::sub()),
                        )
                        .wrap(),
                    );
                    right_ui.add_space(14.);
                    let list_h = (right_r.height() - 190.).max(180.);
                    Frame::new()
                        .fill(if theme::is_light() { theme::surface() } else { Color32::from_rgb(0x23, 0x23, 0x26) })
                        .stroke(Stroke::new(1., theme::border_subtle()))
                        .corner_radius(11)
                        .inner_margin(Margin::same(0))
                        .show(&mut right_ui, |ui| {
                            ui.set_width(ui.available_width());
                            let search_r = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover()).0;
                            snapicon::paint(ui.painter(), pos2(search_r.left() + 18., search_r.center().y), Icon::Search, 14., theme::sub(), 0.);
                            let mut su = child(ui, Rect::from_min_max(pos2(search_r.left() + 36., search_r.top() + 8.), pos2(search_r.right() - 12., search_r.bottom() - 8.)), "create_tpl_search");
                            su.add(
                                TextEdit::singleline(&mut self.bots_page.create_search)
                                    .desired_width(f32::INFINITY)
                                    .frame(Frame::NONE)
                                    .font(FontId::proportional(13.))
                                    .text_color(theme::fg())
                                    .hint_text("Search templates"),
                            );
                            ui.painter().hline(search_r.x_range(), search_r.bottom(), Stroke::new(1., theme::border_subtle()));
                            let query = self.bots_page.create_search.trim().to_ascii_lowercase();
                            ScrollArea::vertical().id_salt("create_bot_tpl_scroll").max_height(list_h).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.;
                                let show_scratch = query.is_empty()
                                    || "start from scratch a blank bot".contains(&query);
                                if show_scratch {
                                    let selected = self.bots_page.create_template_id.is_none();
                                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
                                    selection_fill(ui, row, &resp, selected);
                                    snapicon::paint(ui.painter(), pos2(row.left() + 20., row.center().y), Icon::Plus, 14., theme::fg2(), 0.);
                                    let nr = ui.painter().text(pos2(row.left() + 38., row.center().y), Align2::LEFT_CENTER, "Start from scratch", semi(13.), theme::fg());
                                    centered_label(ui, pos2(nr.right() + 8., row.center().y), "A blank Bot", FontId::proportional(12.5), theme::sub(), (row.right() - nr.right() - 18.).max(20.));
                                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        self.bots_page.create_template_id = None;
                                    }
                                    if resp.double_clicked() {
                                        self.bots_page.create_step = 1;
                                    }
                                }
                                let filtered: Vec<cloud::BotTemplate> = self
                                    .bots_page
                                    .templates
                                    .iter()
                                    .filter(|t| {
                                        query.is_empty()
                                            || t.name.to_ascii_lowercase().contains(&query)
                                            || t.description.to_ascii_lowercase().contains(&query)
                                    })
                                    .cloned()
                                    .collect();
                                if self.bots_page.loading_templates && filtered.is_empty() {
                                    ui.add_space(12.);
                                    ui.horizontal(|ui| {
                                        ui.add_space(14.);
                                        ui.add(Spinner::new().size(13.));
                                        ui.label(RichText::new("Loading templates…").size(12.5).color(theme::sub()));
                                    });
                                    ui.add_space(12.);
                                } else if filtered.is_empty() && !show_scratch {
                                    ui.add_space(14.);
                                    ui.horizontal(|ui| {
                                        ui.add_space(14.);
                                        ui.label(RichText::new("No matching templates").size(12.5).color(theme::sub()));
                                        if self.bots_page.templates.is_empty() && ui.small_button("Retry").clicked() {
                                            retry_templates = true;
                                        }
                                    });
                                    ui.add_space(14.);
                                }
                                for tpl in filtered {
                                    let selected = self.bots_page.create_template_id.as_deref() == Some(tpl.template_id.as_str());
                                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
                                    selection_fill(ui, row, &resp, selected);
                                    paint_template_icon(ui.painter(), pos2(row.left() + 20., row.center().y), 20., &tpl.icon);
                                    let nr = ui.painter().text(pos2(row.left() + 38., row.center().y), Align2::LEFT_CENTER, &tpl.name, semi(13.), theme::fg());
                                    let tag = template_tagline(&tpl);
                                    if !tag.is_empty() {
                                        let avail = (row.right() - nr.right() - 18.).max(0.);
                                        if avail > 30. {
                                            centered_label(ui, pos2(nr.right() + 8., row.center().y), &tag, FontId::proportional(12.5), theme::sub(), avail);
                                        }
                                    }
                                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        self.bots_page.create_template_id = Some(tpl.template_id.clone());
                                    }
                                    if resp.double_clicked() {
                                        self.bots_page.create_template_id = Some(tpl.template_id);
                                        self.bots_page.create_step = 1;
                                    }
                                }
                            });
                        });
                    let foot = rect(pos2(right_r.left(), right_r.bottom() - 42.), right_r.width() - 6., 34.);
                    let mut fu = child(&mut right_ui, foot, "create_step0_foot");
                    fu.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill_btn(ui, "Continue", true, true).clicked() {
                            if self.bots_page.create_name.trim().is_empty()
                                && let Some(tpl) = &selected_tpl
                            {
                                self.bots_page.create_name = tpl.name.clone();
                            }
                            self.bots_page.create_error.clear();
                            self.bots_page.create_step = 1;
                        }
                    });
                } else {
                    right_ui.label(RichText::new("Customize your Bot").font(semi(20.)).color(theme::fg()));
                    right_ui.add_space(4.);
                    right_ui.label(RichText::new("You can set this Bot's behavior after creating it").size(12.5).color(theme::sub()));
                    right_ui.add_space(14.);
                    self.avatar_picker(&mut right_ui);
                    if self.bots_page.create_local {
                        right_ui.add_space(8.);
                        right_ui.add(
                            TextEdit::singleline(&mut self.bots_page.create_instructions)
                                .desired_width(f32::INFINITY)
                                .hint_text("Local bot instructions"),
                        );
                    }
                    if !self.bots_page.create_error.is_empty() {
                        right_ui.add_space(4.);
                        right_ui.label(RichText::new(&self.bots_page.create_error).size(11.5).color(theme::red()));
                    }
                    let foot = rect(pos2(right_r.left(), right_r.bottom() - 42.), right_r.width() - 6., 34.);
                    let mut fu = child(&mut right_ui, foot, "create_step1_foot");
                    fu.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let busy = self.bots_page.creating_cloud;
                        let can_create = !busy && !self.bots_page.create_name.trim().is_empty();
                        let label = if busy { "Creating…" } else { "Create" };
                        if pill_btn(ui, label, true, can_create).clicked() {
                            create = true;
                        }
                        ui.add_space(8.);
                        if pill_btn(ui, "Back", false, !busy).clicked() {
                            self.bots_page.create_error.clear();
                            self.bots_page.create_step = 0;
                        }
                    });
                }
            });
        if modal_resp.should_close() && !self.bots_page.creating_cloud {
            close = true;
        }
        if retry_templates
            && let Some(org_id) = self.active_cloud_org()
        {
            self.bots_page.request_templates(&self.ctx.clone(), org_id);
        }
        if create {
            let name = self.bots_page.create_name.trim().to_string();
            let instructions = self.bots_page.create_instructions.trim().to_string();
            if name.is_empty() {
                self.bots_page.create_error = "Enter a bot name.".into();
            } else if self.bots_page.create_local {
                let bot = bots::LocalBot {
                    id: String::new(),
                    name,
                    folder: self.folder.clone(),
                    instructions,
                    memory: String::new(),
                    archived: false,
                    goals: Vec::new(),
                };
                self.save_bot_in_view(bot, true);
                if let Some(id) = self.prefs.bots.last().map(|bot| bot.id.clone()) {
                    self.bots_page.save_local_avatar(&self.ctx.clone(), &id);
                }
                self.bots_page.create_name.clear();
                self.bots_page.create_instructions.clear();
                self.bots_page.create_search.clear();
                self.bots_page.create_template_id = None;
                self.bots_page.create_step = 0;
                self.bots_page.create_error.clear();
                close = true;
            } else if let Some(org_id) = self.active_cloud_org() {
                let template_id = self.bots_page.create_template_id.clone();
                self.bots_page.create_cloud(&self.ctx.clone(), org_id, name, template_id);
            } else {
                self.bots_page.create_error = "No cloud organization is available for bot creation.".into();
            }
        }
        if close {
            self.bots_page.create_modal = false;
            self.bots_page.create_error.clear();
            self.bots_page.creating_cloud = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_markdown_preview_makes_one_clean_line() {
        let raw = "**Hello** [Devin](https://devin.ai)\n`code`   and more";
        assert_eq!(strip_markdown_preview(raw), "Hello Devin code and more");
    }

    #[test]
    fn split_inbox_tickets_groups_by_category() {
        let ticket = |id: &str, category: &str| cloud::BotInboxTicket {
            ticket_id: id.into(),
            title: id.into(),
            status_id: id.into(),
            status_label: category.into(),
            status_category: category.into(),
            priority: 0,
            created_at: String::new(),
            updated_at: String::new(),
            linked_devin_id: None,
            request_id: None,
        };
        let board = cloud::BotInboxBoard {
            board_id: "board".into(),
            org_id: "org".into(),
            tickets: vec![ticket("need", "todo"), ticket("snooze", "backlog"), ticket("done", "completed"), ticket("cancel", "canceled")],
        };
        let (needs, snoozed, done) = split_inbox_tickets(&board);
        assert_eq!(needs.len(), 1);
        assert_eq!(snoozed.len(), 1);
        assert_eq!(done.len(), 2);
    }

    #[test]
    fn ordered_list_bubbles_keep_numbers_and_inline_styles() {
        let ctx = Context::default();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            chat_markdown::show(ui, "12. *Next* item", Color32::BLACK);
        });
        output.textures_delta.clear();
        let labels: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect();
        assert_eq!(labels, ["12.", "Next item"]);
    }

    #[test]
    fn short_dm_bubbles_measure_compact_instead_of_full_width() {
        let ctx = Context::default();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            let short_w = chat_markdown::bubble_width(ui, "hi", 460.);
            let long_w = chat_markdown::bubble_width(
                ui,
                "can you find some songs that have the exact same heroic fantasy orchestral vibe from that soundtrack across multiple lines",
                460.,
            );
            assert!(short_w < 60., "expected compact bubble width, got {short_w}");
            assert!(
                long_w > 360. && long_w <= 460.,
                "expected wrapped width within (360, 460], got {long_w}"
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn filters_internal_onboarding_prompt_and_caches_clean_dm_messages() {
        let onboarding = "The user just opened their first conversation with you.\n\n<onboarding_welcome>\nHi, I'm Vera.\n</onboarding_welcome>";
        assert!(is_internal_bot_prompt(onboarding));
        assert!(!is_internal_bot_prompt("hi"));

        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bot-1.json");
        let items = vec![
            ChatItem::User(onboarding.into()),
            ChatItem::Assistant("Hi, I'm Vera.".into()),
            ChatItem::Thought {
                text: "internal".into(),
                expanded: false,
            },
            ChatItem::User("hi".into()),
            ChatItem::Assistant("Hey!".into()),
        ];
        save_cached_bot_messages_to(&path, &items);
        let loaded = cached_to_chat_items(load_cached_bot_messages_from(&path));
        assert_eq!(loaded.len(), 3);
        assert!(matches!(&loaded[0], ChatItem::Assistant(s) if s == "Hi, I'm Vera."));
        assert!(matches!(&loaded[1], ChatItem::User(s) if s == "hi"));
        assert!(matches!(&loaded[2], ChatItem::Assistant(s) if s == "Hey!"));
    }

    #[test]
    fn filters_internal_bot_tool_statuses() {
        assert!(is_internal_bot_tool("session analysis: started"));
        assert!(is_internal_bot_tool("Session Analysis: completed"));
        assert!(is_internal_bot_tool("ACU usage reset"));
        assert!(is_internal_bot_tool("Stopped working"));
        assert!(is_internal_bot_tool("MCP call devin_board_manage (devin_mcp)"));
        assert!(is_internal_bot_tool("Connecting to MCP server"));
        assert!(!is_internal_bot_tool("Reading src/main.rs"));
        assert!(!is_internal_bot_tool("Running cargo test"));
    }

    #[test]
    fn filters_internal_bot_notices_and_builds_taglines() {
        assert!(is_internal_bot_notice("Connected to MCP server devin"));
        assert!(is_internal_bot_notice("Reconnecting to Devin Cloud..."));
        assert!(is_internal_bot_notice("Invalid value 'standard' for config option 'speed'"));
        assert!(!is_internal_bot_notice("Error: request timed out"));
        let tpl = cloud::BotTemplate {
            template_id: "lead-code-reaper".into(),
            name: "Code Reaper".into(),
            description: "Finds dead code.".into(),
            tier: "builtin".into(),
            icon: "code-reaper".into(),
            avatar_url: String::new(),
        };
        assert_eq!(template_tagline(&tpl), "Removes dead code");
    }

    #[test]
    fn bot_mode_summary_joins_orchestrator_and_default_model() {
        let mut modes = cloud::BotModes {
            default_devin_mode: "gpt-6-3-astra".into(),
            orchestrator_devin_mode: Some("normal".into()),
            ..Default::default()
        };
        assert_eq!(bot_mode_summary(&modes), "Normal / GPT-6.3 Astra");
        modes.default_devin_mode = "normal".into();
        assert_eq!(bot_mode_summary(&modes), "Normal");
    }

    #[test]
    fn match_needs_you_ticket_detects_matching_message() {
        let ticket = cloud::BotInboxTicket {
            ticket_id: "t1".into(),
            title: "Tạo 4 khóa X API cho tôi".into(),
            ..Default::default()
        };
        let list = [ticket];
        assert!(match_needs_you_ticket("Bạn tạo 4 khóa X API ở https://developer.x.com nhé.", &list).is_some());
        assert!(match_needs_you_ticket("Hey again. Everything okay?", &list).is_none());
    }

    #[test]
    fn group_bot_sessions_groups_by_space_and_done() {
        let mk = |id: &str, space: &str, done: bool| cloud::CloudSession {
            pinned: false,
            id: id.into(),
            title: id.into(),
            updated_at: String::new(),
            done,
            acus: 0.,
            status: String::new(),
            pull_request: None,
            space: space.into(),
            unread: false,
        };
        let sessions = vec![
            mk("s1", "Oracle", false),
            mk("s2", "", false),
            mk("s3", "Oracle", true),
        ];
        let (groups, done) = group_bot_sessions(&sessions, &[]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "Oracle");
        assert_eq!(groups[0].1.len(), 1);
        assert_eq!(groups[1].0, "Active");
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].id, "s3");
    }

    #[test]
    fn format_chat_timestamp_handles_invalid_and_valid_iso() {
        assert_eq!(format_chat_timestamp(""), "");
        assert_eq!(format_chat_timestamp("not-a-date"), "");
        let formatted = format_chat_timestamp("2026-12-19T00:35:00Z");
        assert!(formatted.contains(':') && (formatted.ends_with("AM") || formatted.ends_with("PM")));
    }
}
