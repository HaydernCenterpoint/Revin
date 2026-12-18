//! Native Devin Bots workspace: cloud bots, local aicore bots, inbox tickets and voice/chat composer.
use super::*;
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
        platform::data_dir()
            .join("DevinRust")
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
            ChatItem::Notice(t) if !t.trim().is_empty() => Some(CachedBotMessage {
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
    pub sessions_active_expanded: bool,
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
    pub create_name: String,
    pub create_template_id: Option<String>,
    pub create_instructions: String,
    pub settings_name_buf: String,
    pub settings_budget_buf: String,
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
            sessions_active_expanded: true,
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
            create_name: String::new(),
            create_template_id: None,
            create_instructions: String::new(),
            settings_name_buf: String::new(),
            settings_budget_buf: String::new(),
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

    pub fn create_cloud(&mut self, ctx: &Context, org_id: String, name: String, template_id: Option<String>) {
        self.spawn(ctx, move || {
            BotAsyncResult::CreatedBot(cloud::create_cloud_bot(&org_id, &name, template_id.as_deref()))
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
                                self.settings_name_buf = detail.name.clone();
                                self.settings_budget_buf = detail
                                    .budget
                                    .as_ref()
                                    .and_then(|b| b.effective_acu_limit.or(b.acu_limit))
                                    .map(|v| format!("{v:.2}"))
                                    .unwrap_or_default();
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
                BotAsyncResult::Templates(result) => {
                    self.loading_templates = false;
                    match result {
                        Ok(templates) => self.templates = templates,
                        Err(e) => *notice = format!("Could not load bot templates: {e}"),
                    }
                }
                BotAsyncResult::CreatedBot(result) => match result {
                    Ok(bot) => {
                        self.create_modal = false;
                        self.create_name.clear();
                        self.create_template_id = None;
                        created = Some(bot.id.clone());
                        cloud.snap.bots.retain(|existing| existing.id != bot.id);
                        cloud.snap.bots.push(bot);
                        cloud.refresh(ctx.clone());
                    }
                    Err(e) => *notice = format!("Could not create bot: {e}"),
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
                        Ok(msg) => *notice = msg,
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

fn bot_accent(bot: Option<&cloud::Bot>) -> Color32 {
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

pub(super) fn paint_avatar(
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
        self.bots_page.request_detail(&self.ctx.clone(), &bot);
        if !bot.avatar_url.is_empty() {
            self.bots_page.request_avatar(&self.ctx.clone(), &bot.avatar_url);
        }
        if bot.is_unread && !bot.chat_id.is_empty() {
            let chat_id = bot.chat_id.clone();
            let org = bot.org_id.clone();
            self.bots_page.mutate(&self.ctx.clone(), bot.id.clone(), false, true, move || {
                cloud::mark_bot_chat_read(&chat_id, &org).map(|_| "Marked bot chat as read".to_string())
            });
        }
        if bot.devin_id.is_empty() {
            if self.chat.draft_bot.as_deref() == Some(id) {
                return;
            }
            if let Some(index) = self
                .background
                .iter()
                .position(|tab| tab.chat.draft_bot.as_deref() == Some(id))
            {
                self.activate_tab_in(index, true);
            } else {
                self.park_chat();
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
        let drawer_w = if self.bots_page.settings_open {
            320.
        } else {
            0.
        };
        if self.bots_page.settings_open && area.width() - drawer_w < 300. {
            self.bot_settings_drawer(ui, area);
            self.bot_modals(ui, area);
            return;
        }
        let side_w = if self.bots_page.sidebar_open && area.width() - drawer_w >= 520. {
            if theme::desktop() {
                (area.width() - drawer_w - 320.).min(300.)
            } else {
                236.
            }
        } else {
            0.
        };
        if area.width() < 520. && (self.bots_page.narrow_picker || self.bots_page.active.is_none())
        {
            self.bots_sidebar(ui, area, true);
            self.bot_modals(ui, area);
            return;
        }
        if side_w > 0. {
            left.max.x = area.left() + side_w;
            self.bots_sidebar(ui, left, false);
        }
        let mut center = Rect::from_min_max(pos2(area.left() + side_w, area.top()), area.max);
        if self.bots_page.settings_open {
            center.max.x -= 320.;
            let drawer = Rect::from_min_max(pos2(center.right(), area.top()), area.max);
            self.bot_settings_drawer(ui, drawer);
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
        let desktop = theme::desktop();
        ui.painter().rect_filled(
            r,
            0,
            if desktop {
                theme::bg()
            } else {
                theme::chrome()
            },
        );
        ui.painter().line_segment(
            [r.right_top(), r.right_bottom()],
            Stroke::new(1., theme::border_subtle()),
        );
        let mut side = child(ui, r, "bots_sidebar");
        let ui = &mut side;
        let header = rect(
            r.min + vec2(12., if desktop { 3. } else { 8. }),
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
                semi(if desktop { 14. } else { 15. }),
                theme::fg(),
            );
        }
        let mut x = header.right() - if desktop { 10. } else { 15. };
        let more_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        let more = icon_button(ui, more_r, Icon::More, "More", "bots_more");
        x -= 29.;
        let sliders_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        if icon_button(ui, sliders_r, Icon::Sliders, "Bot settings", "bots_side_settings").clicked() {
            self.bots_page.settings_open = !self.bots_page.settings_open;
        }
        x -= 29.;
        let gallery_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        if icon_button(ui, gallery_r, Icon::Sparkles, "All bots & templates", "bots_templates").clicked() {
            self.bots_page.templates_modal = true;
            let org = self.cloud.snap.billing.org_id.clone();
            if self.bots_page.templates.is_empty() {
                self.bots_page.request_templates(&self.ctx.clone(), org);
            }
        }
        x -= 29.;
        let new_r = Rect::from_center_size(pos2(x, header.center().y), vec2(26., 26.));
        if icon_button(ui, new_r, Icon::Plus, "New bot", "bots_new").clicked() {
            self.bots_page.create_modal = true;
        }
        let mut refresh = false;
        let mut manage_local = false;
        motion::menu(&more, 190., |ui| {
            if ui.button("Refresh bots").clicked() {
                refresh = true;
            }
            if ui.checkbox(&mut self.bots_page.show_archived, "Show archived bots").changed() {}
            if ui.button("Manage local bots").clicked() {
                manage_local = true;
            }
        });
        if refresh {
            self.cloud.refresh(self.ctx.clone());
        }
        if manage_local {
            self.open_settings(account::SettingsTab::Bots);
        }

        let body_r = Rect::from_min_max(
            pos2(r.left(), r.top() + if desktop { 43. } else { 48. }),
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
            let heading = if desktop { "Your bots" } else { "Direct messages" };
            ui.painter().text(pos2(dm_r.left() + 8., dm_r.center().y), Align2::LEFT_CENTER, heading, FontId::proportional(12.), theme::sub());
            art::chevron(ui.painter(), pos2(dm_r.left() + if desktop { 75. } else { 118. }, dm_r.center().y), if self.bots_page.dm_expanded { vec2(0., 1.) } else { vec2(1., 0.) }, theme::sub());
            if dm_resp.clicked() {
                self.bots_page.dm_expanded = !self.bots_page.dm_expanded;
            }
            if self.bots_page.dm_expanded {
                let bots = self.cloud.snap.bots.clone();
                let show_archived = self.bots_page.show_archived;
                for bot in bots.iter().filter(|b| b.archived == show_archived && !b.hidden) {
                    if !bot.avatar_url.is_empty() {
                        self.bots_page.request_avatar(&self.ctx.clone(), &bot.avatar_url);
                    }
                    let active = matches!(&self.bots_page.active, Some(ActiveBot::Cloud(id)) if id == &bot.id);
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
                    if desktop {
                        selection_fill(ui, row, &resp, active);
                    } else {
                        let fill = if active { theme::surface_alt() } else { theme::surface() };
                        ui.painter().rect_filled(row, 9, fill);
                        ui.painter().rect_stroke(row, 9, Stroke::new(1., if active { theme::border() } else { theme::border_subtle() }), StrokeKind::Inside);
                        ui.painter().rect_filled(row, 9, motion::hover_fill(ui.ctx(), &resp, 8));
                    }
                    let accent = bot_accent(Some(bot));
                    let avatar_state = self.bots_page.avatars.get(&bot.avatar_url);
                    let radius = if desktop { 18. } else { 15. };
                    paint_avatar(ui, avatar_state, row.left_center() + vec2(radius + 10., 0.), radius, &bot.name, accent);
                    let name_w = row.width() - 92.;
                    let offset = if desktop { 54. } else { 46. };
                    text_fit_font(ui, pos2(row.left() + offset, row.top() + 9.), &bot.name, semi(13.), theme::fg(), name_w);
                    let preview = if bot.latest_message.is_empty() {
                        if bot.description.is_empty() { "Direct message".to_string() } else { bot.description.clone() }
                    } else {
                        strip_markdown_preview(&bot.latest_message)
                    };
                    if !desktop || !bot.latest_message.is_empty() {
                        text_fit(ui, pos2(row.left() + offset, row.top() + 28.), &preview, 11.5, theme::sub(), row.width() - offset - 12.);
                    }
                    if bot.is_unread {
                        ui.painter().circle_filled(pos2(row.right() - 13., row.top() + 13.), 4., accent);
                    } else if bot.open_inbox_count > 0 {
                        let br = Rect::from_center_size(pos2(row.right() - 17., row.top() + 13.), vec2(20., 15.));
                        ui.painter().rect_filled(br, 7, theme::amber().gamma_multiply(0.25));
                        ui.painter().text(br.center(), Align2::CENTER_CENTER, bot.open_inbox_count.to_string(), FontId::proportional(10.), theme::amber());
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        select_cloud = Some(bot.id.clone());
                    }
                    if !desktop { ui.add_space(5.); }
                }
                if !self.prefs.bots.is_empty() {
                    ui.add_space(4.);
                    ui.label(RichText::new("Local bots").size(11.5).color(theme::sub()));
                    for bot in self.prefs.bots.clone().into_iter().filter(|b| b.archived == self.bots_page.show_archived) {
                        let active = matches!(&self.bots_page.active, Some(ActiveBot::Local(id)) if id == &bot.id);
                        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
                        ui.painter().rect_filled(row, 9, if active { theme::surface_alt() } else { theme::surface() });
                        ui.painter().rect_stroke(row, 9, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                        ui.painter().rect_filled(row, 9, motion::hover_fill(ui.ctx(), &resp, 8));
                        paint_monogram(ui, pos2(row.left() + 21., row.center().y), 13., &bot.name, theme::primary());
                        text_fit_font(ui, pos2(row.left() + 40., row.top() + 5.), &bot.name, semi(12.5), theme::fg(), row.width() - 90.);
                        let lr = Rect::from_center_size(pos2(row.right() - 24., row.top() + 13.), vec2(30., 14.));
                        ui.painter().rect_filled(lr, 7, theme::primary().gamma_multiply(0.16));
                        ui.painter().text(lr.center(), Align2::CENTER_CENTER, "Local", FontId::proportional(9.5), theme::primary());
                        text_fit(ui, pos2(row.left() + 40., row.top() + 23.), &bot.instructions, 11., theme::sub(), row.width() - 52.);
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            select_local = Some(bot.clone());
                        }
                        ui.add_space(5.);
                    }
                }
            }

            ui.add_space(6.);
            ui.separator();
            ui.add_space(4.);
            ui.label(RichText::new("Needs you").font(semi(12.)).color(theme::sub()));
            let mut ticket_action: Option<(String, String, String, &'static str, &'static str)> = None;
            if let Some(bot) = self.active_cloud_bot() {
                if let Some(detail) = self.bots_page.details.get(&bot.id).cloned()
                    && let Some(board) = detail.inbox.clone()
                {
                    let (needs, snoozed, _) = split_inbox_tickets(&board);
                    if needs.is_empty() && self.chat.permissions.is_empty() {
                        ui.label(RichText::new("Nothing waiting on you").size(12.).color(theme::sub()));
                    }
                    if !self.chat.permissions.is_empty() {
                        Frame::new().fill(theme::amber().gamma_multiply(0.16)).corner_radius(8).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                            ui.label(RichText::new(format!("{} permission request", self.chat.permissions.len())).size(12.).color(theme::fg()));
                        });
                    }
                    for ticket in &needs {
                        Frame::new().fill(theme::surface()).stroke(Stroke::new(1., theme::border_subtle())).corner_radius(8).inner_margin(Margin::symmetric(9, 7)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.painter().circle_filled(ui.cursor().min + vec2(4., 8.), 3.5, theme::amber());
                                ui.add_space(10.);
                                ui.label(RichText::new(&ticket.title).size(12.).color(theme::fg()));
                            });
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button("Done").clicked() {
                                    ticket_action = Some((bot.id.clone(), board.board_id.clone(), ticket.ticket_id.clone(), "inbox-resolve", "Resolved inbox item"));
                                }
                                if ui.small_button("Snooze").clicked() {
                                    ticket_action = Some((bot.id.clone(), board.board_id.clone(), ticket.ticket_id.clone(), "inbox-snooze-until", "Snoozed inbox item"));
                                }
                                if ticket.linked_devin_id.is_some() && ui.small_button("Open").clicked() {
                                    open_session = ticket.linked_devin_id.clone();
                                }
                            });
                        });
                        ui.add_space(4.);
                    }
                    if !snoozed.is_empty() {
                        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
                        ui.painter().rect_filled(row, 7, motion::hover_fill(ui.ctx(), &resp, 9));
                        art::chevron(ui.painter(), pos2(row.left() + 8., row.center().y), if self.bots_page.snoozed_expanded { vec2(0., 1.) } else { vec2(1., 0.) }, theme::sub());
                        ui.painter().text(pos2(row.left() + 20., row.center().y), Align2::LEFT_CENTER, format!("Snoozed {}", snoozed.len()), FontId::proportional(12.), theme::fg2());
                        if resp.clicked() {
                            self.bots_page.snoozed_expanded = !self.bots_page.snoozed_expanded;
                        }
                        if self.bots_page.snoozed_expanded {
                            for ticket in &snoozed {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(&ticket.title).size(11.5).color(theme::sub()));
                                    if ui.small_button("Unsnooze").clicked() {
                                        ticket_action = Some((bot.id.clone(), board.board_id.clone(), ticket.ticket_id.clone(), "inbox-restore", "Restored inbox item"));
                                    }
                                    if ui.small_button("Done").clicked() {
                                        ticket_action = Some((bot.id.clone(), board.board_id.clone(), ticket.ticket_id.clone(), "inbox-resolve", "Resolved inbox item"));
                                    }
                                    if ticket.linked_devin_id.is_some() && ui.small_button("Open").clicked() {
                                        open_session = ticket.linked_devin_id.clone();
                                    }
                                });
                            }
                        }
                    }
                } else if bot.open_inbox_count == 0 {
                    ui.label(RichText::new("Nothing waiting on you").size(12.).color(theme::sub()));
                }
            } else {
                ui.label(RichText::new("Nothing waiting on you").size(12.).color(theme::sub()));
            }

            ui.add_space(8.);
            ui.separator();
            ui.add_space(4.);
            ui.label(RichText::new("Sessions").font(semi(12.)).color(theme::sub()));
            let mut linked = Vec::<String>::new();
            if let Some(bot) = self.active_cloud_bot()
                && let Some(detail) = self.bots_page.details.get(&bot.id)
                && let Some(board) = &detail.inbox
            {
                linked.extend(board.tickets.iter().filter_map(|t| t.linked_devin_id.clone()));
            }
            let mut active_sessions = Vec::new();
            let mut done_sessions = Vec::new();
            for s in &self.cloud.snap.sessions {
                if s.done {
                    done_sessions.push(s.clone());
                } else {
                    active_sessions.push(s.clone());
                }
            }
            active_sessions.sort_by_key(|s| !linked.contains(&s.id));
            let session_row = |ui: &mut Ui, title: &str, id: &str, open_session: &mut Option<String>| {
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::click());
                ui.painter().rect_filled(row, 7, motion::hover_fill(ui.ctx(), &resp, 8));
                ui.painter().circle_filled(pos2(row.left() + 8., row.center().y), 2.5, theme::primary());
                text_fit(ui, pos2(row.left() + 17., row.center().y - 7.), title, 11.5, theme::fg2(), row.width() - 24.);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *open_session = Some(id.to_string());
                }
            };
            let (ar, aresp) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::click());
            art::chevron(ui.painter(), pos2(ar.left() + 8., ar.center().y), if self.bots_page.sessions_active_expanded { vec2(0., 1.) } else { vec2(1., 0.) }, theme::sub());
            ui.painter().text(pos2(ar.left() + 18., ar.center().y), Align2::LEFT_CENTER, format!("Active {}", active_sessions.len()), FontId::proportional(12.), theme::fg2());
            if aresp.clicked() {
                self.bots_page.sessions_active_expanded = !self.bots_page.sessions_active_expanded;
            }
            if self.bots_page.sessions_active_expanded {
                for s in active_sessions.iter().take(12) {
                    session_row(ui, &s.title, &s.id, &mut open_session);
                }
            }
            let (dr, dresp) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::click());
            art::chevron(ui.painter(), pos2(dr.left() + 8., dr.center().y), if self.bots_page.sessions_done_expanded { vec2(0., 1.) } else { vec2(1., 0.) }, theme::sub());
            ui.painter().text(pos2(dr.left() + 18., dr.center().y), Align2::LEFT_CENTER, format!("Done {}", done_sessions.len()), FontId::proportional(12.), theme::fg2());
            if dresp.clicked() {
                self.bots_page.sessions_done_expanded = !self.bots_page.sessions_done_expanded;
            }
            if self.bots_page.sessions_done_expanded {
                for s in done_sessions.iter().take(12) {
                    session_row(ui, &s.title, &s.id, &mut open_session);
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
        let desktop = theme::desktop();
        let column_width = if desktop { 712. } else { 700. };
        let composer_w = (area.width() - 20.).min(column_width);
        let layout = Composer::session(composer_w, desktop);
        let bottom_inset = if desktop { 9. } else { 8. };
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
        let compact_header = top.width() < 480.;
        let large_avatar = desktop && !compact_header && area.height() >= 500.;
        let header_bottom = area.top() + if large_avatar { 126. } else { 90. };
        let transcript_r = Rect::from_min_max(
            pos2(area.left(), header_bottom),
            pos2(area.right(), transcript_bottom - if self.chat.permissions.is_empty() { 0. } else { 68. }),
        );
        let col_w = composer_w;
        let mut transcript_ui = child(ui, transcript_r, "bot_transcript_col");
        let avatar_state = self.bots_page.avatars.get(&avatar_url).cloned();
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
        let live_reasoning_open = &mut self.bots_page.live_reasoning_open;
        let bubbles = &mut self.bots_page.bubbles;
        bubbles.resize_with(display_items.len(), BubbleLayout::default);
        let layout_key = Id::unique((
            col_w.to_bits(),
            ui.ctx().pixels_per_point().to_bits(),
            desktop,
            &bot_name,
        ));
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
                    ui.vertical_centered(|ui| {
                        ui.add_space(46.);
                        let msg = if !self.chat.connected && self.chatting {
                            format!("Connecting to {bot_name}...")
                        } else {
                            format!("Start a conversation with {bot_name}")
                        };
                        ui.label(RichText::new(msg).size(13.).color(theme::sub()));
                    });
                }

                let mut last_speaker: Option<u8> = None;
                let clip = ui.clip_rect().expand(100.);
                let mut budget = 24;
                for (idx, (item, bubble)) in display_items.iter_mut().zip(bubbles).enumerate() {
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
                                            .corner_radius(16)
                                            .inner_margin(Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.vertical(|ui| {
                                                    ui.set_width(content_w);
                                                    ui.set_max_width(content_w);
                                                    chat_markdown::show(ui, body, theme::fg());
                                                });
                                            });
                                        bubble_rect = resp.response.rect;
                                    });
                                });
                            });
                            if bubble_rect != Rect::NOTHING {
                                paint_avatar(
                                    ui,
                                    avatar_state.as_ref(),
                                    pos2(row_left + 13., bubble_rect.bottom() - 13.),
                                    12.,
                                    &bot_name,
                                    accent,
                                );
                            }
                            ui.add_space(10.);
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
                        ChatItem::Notice(body) => {
                            if body.trim().is_empty() {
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

                if self.chat.waiting {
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
                                                            "Reasoning ▾"
                                                        } else {
                                                            "Thinking ▸"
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
                                        ui.add(
                                            Label::new(
                                                RichText::new(short(thought.trim(), 360))
                                                    .size(11.5)
                                                    .color(theme::sub()),
                                            )
                                            .wrap(),
                                        );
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
                        paint_avatar(
                            ui,
                            avatar_state.as_ref(),
                            av_c,
                            12.,
                            &bot_name,
                            accent,
                        );
                    }
                }
                ui.add_space(16.);
            },
        );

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
        let radius = if large_avatar { 30. } else { 19. };
        let av_center = pos2(header_cx, area.top() + radius + 9.);
        paint_avatar(
            ui,
            avatar_state.as_ref(),
            av_center,
            radius,
            &bot_name,
            accent,
        );
        let font = if large_avatar {
            FontId::proportional(14.)
        } else {
            semi(11.5)
        };
        let name_w = (text_width(ui, &bot_name, font.clone()) + 28.).clamp(40., 180.);
        let height = if large_avatar { 32. } else { 20. };
        let name_pill = Rect::from_center_size(
            pos2(header_cx, av_center.y + radius + height * 0.5 + 6.),
            vec2(name_w, height),
        );
        ui.painter()
            .rect_filled(name_pill, height * 0.5, theme::desktop_card());
        ui.painter().rect_stroke(
            name_pill,
            height * 0.5,
            Stroke::new(1., theme::border_subtle()),
            StrokeKind::Inside,
        );
        paint_label(
            ui,
            name_pill.center(),
            &bot_name,
            font,
            theme::fg(),
            name_w - 12.,
            Align2::CENTER_CENTER,
        );
        if use_cache && self.chatting {
            ui.painter().text(
                pos2(header_cx, name_pill.bottom() + 9.),
                Align2::CENTER_CENTER,
                "Syncing latest...",
                FontId::proportional(10.5),
                theme::sub(),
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
            let pop = Rect::from_min_size(pos2(lh.left(), lh.bottom() + 6.), vec2(330., 108.));
            Area::new(Id::unique("local_hands_pop")).order(Order::Foreground).fixed_pos(pop.min).show(ui.ctx(), |ui| {
                Frame::new().fill(theme::surface()).stroke(Stroke::new(1., theme::border())).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(pop.width() - 24.);
                    ui.label(RichText::new("Local Hands").font(semi(13.)).color(theme::fg()));
                    ui.label(RichText::new(self.folder.display().to_string()).size(11.5).color(theme::sub()));
                    ui.label(RichText::new(if self.hub.ready { "Hub connected" } else { "Hub not connected" }).size(11.5).color(if self.hub.ready { theme::green() } else { theme::amber() }));
                    if ui.small_button("Change workspace...").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.set_folder(path);
                    }
                });
            });
        }

        if desktop {
            let toolbar = rect(top.right_top() + vec2(-138., 2.), 130., 36.);
            ui.painter().rect_filled(toolbar, 10, theme::desktop_card());
        }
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
        let members = icon_button(ui, members_r, Icon::Users, &members_tip, "bot_members");
        motion::menu(&members, 220., |ui| {
            if let Some(bot) = self.active_cloud_bot() {
                ui.label(&members_tip);
                ScrollArea::vertical().max_height(210.).show(ui, |ui| {
                    for id in &bot.member_user_ids {
                        ui.label(id);
                    }
                });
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
            ui.separator();
            if ui.button("Refresh detail").clicked() { refresh_detail = true; }
            if ui.button("Mark as read").clicked() { mark_read = true; }
            if let Some(bot) = self.active_cloud_bot() {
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

        if !self.chat.permissions.is_empty() {
            let comp_top = transcript_bottom;
            let pr = rect(pos2(area.center().x - col_w * 0.5 + 12., comp_top - 68.), col_w - 24., 58.);
            let mut permission_ui = child(ui, pr, "bot_permission_card");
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
        let mut text_top = comp.top() + padding + if desktop { 1. } else { 0. };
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
        let mut input_ui = child(ui, input_rect, "bot_prompt_input");
        let prompt_id = Id::unique(("bot_prompt_text", self.chat.tab_id));
        let focused = input_ui.ctx().memory(|m| m.has_focus(prompt_id));
        let enter_send = focused && input_ui.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Enter)
        });
        let hint = if desktop {
            let shift = self.prefs.desktop.shifted_shortcuts.contains(Key::N.name());
            let shortcut = match (cfg!(target_os = "macos"), shift) {
                (true, false) => "⌘ N",
                (true, true) => "⇧ ⌘ N",
                (false, false) => "Ctrl+N",
                (false, true) => "Ctrl+Shift+N",
            };
            format!("Tip: Start a new session ({shortcut})")
        } else {
            format!("Ask {bot_name} to build features, fix bugs, or work on your code")
        };
        ScrollArea::vertical().show(&mut input_ui, |ui| {
            ui.add(
                TextEdit::multiline(&mut self.draft)
                    .id(prompt_id)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(14.))
                    .text_color(theme::fg())
                    .hint_text(RichText::new(hint).color(theme::sub())),
            );
        });
        let controls_y = layout.toolbar_top(comp) + 14.;
        let attach_x = comp.left() + if desktop { 27. } else { 24. };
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
        } else if desktop && !theme::is_light() {
            Color32::from_gray(146)
        } else {
            theme::tint(34)
        };
        let send_ink = if sending {
            Color32::WHITE
        } else if can_send {
            theme::bg()
        } else {
            theme::bg().gamma_multiply(0.8)
        };
        ui.painter().circle_filled(send_r.center(), 13.5, send_fill);
        if sending {
            ui.painter().rect_filled(Rect::from_center_size(send_r.center(), vec2(8., 8.)), 1.5, send_ink);
        } else {
            art::arrow_up(ui.painter(), send_r.center(), send_ink);
        }
        if send_resp.clicked() {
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
        let mode_label = cloud::format_devin_mode(current_mode);
        let mode_font = FontId::proportional(if desktop { 13. } else { 12. });
        let mw = (text_width(ui, &mode_label, mode_font.clone()) + 18.)
            .min((x - slash_r.right() - 6.).max(0.));
        let mode_r = Rect::from_center_size(pos2(x - mw * 0.5, controls_y), vec2(mw, 26.));
        let mode_resp = hit(ui, mode_r, "bot_mode");
        if mode_resp.hovered() {
            ui.painter().rect_filled(mode_r, 8, theme::tint(14));
        }
        centered_label(
            ui,
            pos2(mode_r.left() + 8., mode_r.center().y),
            &mode_label,
            mode_font,
            theme::fg2(),
            mw - 14.,
        );
        let mut next_mode: Option<String> = None;
        motion::menu(&mode_resp, 180., |ui| {
            for mode in ["normal", "fast", "max", "lite", "gpt-6-3-astra"] {
                if modes.unavailable_modes.iter().any(|value| value == mode) {
                    continue;
                }
                let label = cloud::format_devin_mode(mode);
                let selected = current_mode == mode || (current_mode.is_empty() && mode == "normal");
                let text = if selected { format!("✓ {}", label) } else { label };
                if ui.button(text).clicked() {
                    next_mode = Some(mode.to_string());
                }
            }
        });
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

            if let Some(bot) = self.active_cloud_bot() {
                let detail = self.bots_page.details.get(&bot.id).cloned();
                ui.label(RichText::new("Name").size(11.5).color(theme::sub()));
                if self.bots_page.settings_name_buf.is_empty() {
                    self.bots_page.settings_name_buf = bot.name.clone();
                }
                ui.add(TextEdit::singleline(&mut self.bots_page.settings_name_buf).desired_width(f32::INFINITY));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save name").clicked() {
                        let id = bot.id.clone();
                        let org = bot.org_id.clone();
                        let name = self.bots_page.settings_name_buf.clone();
                        self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, true, move || {
                            cloud::patch_bot(&id, &org, serde_json::json!({ "name": name })).map(|_| "Bot name saved".into())
                        });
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
                    if self.bots_page.settings_budget_buf.is_empty()
                        && let Some(limit) = detail.budget.as_ref().and_then(|b| b.acu_limit)
                    {
                        self.bots_page.settings_budget_buf = format!("{limit:.2}");
                    }
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut self.bots_page.settings_budget_buf).desired_width(86.).hint_text("ACU limit"));
                        if ui.button("Save").clicked() {
                            let parsed = self.bots_page.settings_budget_buf.trim().parse::<f64>().ok();
                            let id = bot.id.clone();
                            let org = bot.org_id.clone();
                            self.bots_page.mutate(&self.ctx.clone(), id.clone(), true, false, move || {
                                cloud::set_bot_budget_limit(&id, &org, parsed).map(|_| "Budget limit updated".into())
                            });
                        }
                        if ui.button("Clear").clicked() {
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
                if self.bots_page.settings_name_buf.is_empty() {
                    self.bots_page.settings_name_buf = local.name.clone();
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
        if self.bots_page.create_modal {
            self.create_bot_modal(ui);
        }
        if self.bots_page.templates_modal {
            self.templates_modal(ui);
        }
    }

    fn create_bot_modal(&mut self, ui: &mut Ui) {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.bots_page.create_modal = false;
            return;
        }
        let mut close = false;
        let mut create = false;
        Modal::new(Id::unique("create_bot_modal")).show(ui.ctx(), |ui| {
            ui.set_width(460.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Create bot").font(semi(16.)).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("×").clicked() { close = true; }
                });
            });
            ui.label(RichText::new("Give Devin a persistent teammate with its own inbox, memory, and sessions.").size(12.).color(theme::sub()));
            ui.add_space(12.);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.bots_page.create_local, false, "Cloud bot");
                ui.selectable_value(&mut self.bots_page.create_local, true, "Local bot");
            });
            ui.add_space(10.);
            ui.label(RichText::new("Name").size(11.5).color(theme::sub()));
            ui.add(TextEdit::singleline(&mut self.bots_page.create_name).desired_width(f32::INFINITY).hint_text("Vera, Ada, Release engineer..."));
            ui.add_space(8.);
            if !self.bots_page.create_local {
                if let Some(template_id) = self.bots_page.create_template_id.clone() {
                    let name = self.bots_page.templates.iter().find(|t| t.template_id == template_id).map(|t| t.name.clone()).unwrap_or_else(|| template_id.clone());
                    Frame::new().fill(theme::primary().gamma_multiply(0.14)).corner_radius(9).inner_margin(Margin::symmetric(9, 6)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Template: {name}")).size(12.).color(theme::primary()));
                            if ui.small_button("×").clicked() {
                                self.bots_page.create_template_id = None;
                            }
                        });
                    });
                }
                if ui.button("Browse templates").clicked() {
                    self.bots_page.templates_modal = true;
                    if let Some(org_id) = self.active_cloud_org() {
                        self.bots_page.request_templates(&self.ctx.clone(), org_id);
                    }
                }
            }
            ui.label(RichText::new("Instructions").size(11.5).color(theme::sub()));
            ui.add(TextEdit::multiline(&mut self.bots_page.create_instructions).desired_width(f32::INFINITY).desired_rows(5).hint_text("What should this bot own?"));
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() { close = true; }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled = !self.bots_page.create_name.trim().is_empty();
                    if ui.add_enabled(enabled, Button::new(RichText::new("Create bot").color(theme::on_primary())).fill(theme::primary())).clicked() {
                        create = true;
                        close = true;
                    }
                });
            });
        });
        if create {
            let name = self.bots_page.create_name.trim().to_string();
            let instructions = self.bots_page.create_instructions.trim().to_string();
            self.bots_page.create_name.clear();
            self.bots_page.create_instructions.clear();
            if self.bots_page.create_local {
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
            } else if let Some(org_id) = self.active_cloud_org() {
                let template_id = self.bots_page.create_template_id.clone();
                self.bots_page.create_template_id = None;
                self.bots_page.create_cloud(&self.ctx.clone(), org_id, name, template_id);
            } else {
                self.notice = "No cloud organization is available for bot creation.".into();
            }
        }
        if close {
            self.bots_page.create_modal = false;
        }
    }

    fn templates_modal(&mut self, ui: &mut Ui) {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.bots_page.templates_modal = false;
            return;
        }
        if self.bots_page.templates.is_empty() && !self.bots_page.loading_templates
            && let Some(org_id) = self.active_cloud_org()
        {
            self.bots_page.request_templates(&self.ctx.clone(), org_id);
        }
        let mut close = false;
        let mut selected: Option<String> = None;
        Modal::new(Id::unique("bot_templates_modal")).show(ui.ctx(), |ui| {
            ui.set_width(620.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Bot templates").font(semi(16.)).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("×").clicked() { close = true; }
                });
            });
            ui.label(RichText::new("Start from a proven role, then customize instructions and memory.").size(12.).color(theme::sub()));
            ui.add_space(10.);
            if self.bots_page.loading_templates && self.bots_page.templates.is_empty() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Loading templates...").color(theme::sub()));
                });
            } else if self.bots_page.templates.is_empty() {
                ui.label(RichText::new("No templates available.").color(theme::sub()));
            } else {
                ScrollArea::vertical().max_height(430.).show(ui, |ui| {
                    for template in self.bots_page.templates.clone() {
                        Frame::new().fill(theme::surface()).stroke(Stroke::new(1., theme::border_subtle())).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                paint_monogram(ui, ui.cursor().min + vec2(16., 16.), 16., &template.name, theme::primary());
                                ui.add_space(38.);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&template.name).font(semi(13.)).color(theme::fg()));
                                        if !template.tier.is_empty() {
                                            Frame::new().fill(theme::primary().gamma_multiply(0.14)).corner_radius(7).inner_margin(Margin::symmetric(7, 2)).show(ui, |ui| {
                                                ui.label(RichText::new(&template.tier).size(10.).color(theme::primary()));
                                            });
                                        }
                                    });
                                    ui.label(RichText::new(&template.description).size(12.).color(theme::sub()));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button("Use template").clicked() {
                                        selected = Some(template.template_id.clone());
                                        close = true;
                                    }
                                });
                            });
                        });
                        ui.add_space(7.);
                    }
                });
            }
        });
        if let Some(id) = selected {
            self.bots_page.create_template_id = Some(id);
            self.bots_page.create_modal = true;
        }
        if close {
            self.bots_page.templates_modal = false;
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
        assert!(!is_internal_bot_tool("Reading src/main.rs"));
        assert!(!is_internal_bot_tool("Running cargo test"));
    }
}
