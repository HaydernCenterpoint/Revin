//! The composer's / menu and inline slash suggestions, like the Devin app's "Commands and skills".
use super::*;
use agent::SlashCommand;

/// Cap rendered rows so hundreds of installed skills stay responsive before filtering.
const MAX_SKILL_ROWS: usize = 60;

#[derive(Default)]
pub struct SlashState {
    pub query: String,
    pub selected: usize,
    was_open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlashAction {
    AttachRule,
    /// Insert `/{name} ` into the prompt (at start for commands, or replacing a typed `/...`).
    Insert,
    /// Switch the composer mode to Ask without leaving text behind.
    SwitchToAsk,
}

#[derive(Clone, Debug)]
pub struct SlashEntry {
    pub name: String,
    pub title: String,
    pub detail: String,
    pub description: String,
    pub hint: String,
    pub source_path: String,
    pub aliases: Vec<String>,
    pub icon: String,
    pub is_skill: bool,
    pub action: SlashAction,
}

/// Built-in Devin CLI commands that work on a fresh local prompt before a session reports its list.
const LOCAL_STARTER_COMMANDS: &[(&str, &str, &str, &str, &[&str])] = &[
    ("ask", "Switch to Ask mode (read-only)", "[question]", "message-circle", &[]),
    ("plan", "Switch to Plan mode, or plan with a prompt", "[prompt]", "file-text", &[]),
    ("code", "Switch to Code mode, or run a prompt in it", "[prompt]", "code", &["normal"]),
    ("smart", "Switch to Smart mode, or run a prompt under it", "[prompt]", "sparkles", &[]),
    ("bypass", "Switch to Bypass Permissions mode, or run a prompt under it", "[prompt]", "shield-off", &["bypass-permissions"]),
    ("fast", "Switch to the fastest model available to you, or run a prompt with it", "[prompt]", "zap", &[]),
    ("goal", "Set a goal the agent keeps working on until it is done", "[<objective>|resume|clear]", "target", &[]),
    ("cloud-setup", "Plan this project's Devin Cloud setup", "[plugins|secrets|memory|blueprint|connections]", "cloud-cog", &[]),
    ("mcp", "List configured MCP servers and their status", "", "plug", &[]),
    ("workspace", "List workspace directories", "", "folder-open", &["workspaces"]),
    ("status", "Check authentication status", "", "user-check", &[]),
    ("help", "Show available commands", "", "help-circle", &[]),
];

/// Parses a client-handled slash command at the start of a chat message.
#[derive(Debug, PartialEq, Eq)]
pub enum ClientSlash<'a> {
    SideChat(&'a str),
    Queue(&'a str),
    Swarm(&'a str),
}

pub fn parse_client_slash(text: &str) -> Option<ClientSlash<'_>> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let (cmd, tail) = match rest.find(char::is_whitespace) {
        Some(i) => (&rest[..i], rest[i..].trim()),
        None => (rest, ""),
    };
    if cmd.eq_ignore_ascii_case("btw")
        || cmd.eq_ignore_ascii_case("sidechat")
        || cmd.eq_ignore_ascii_case("side")
    {
        Some(ClientSlash::SideChat(tail))
    } else if cmd.eq_ignore_ascii_case("queue") {
        Some(ClientSlash::Queue(tail))
    } else if cmd.eq_ignore_ascii_case("swarm") {
        Some(ClientSlash::Swarm(tail))
    } else {
        None
    }
}

/// Returns `(typed_after_slash, at_start_of_prompt)` when the draft ends with a `/...` token.
pub fn draft_slash_token(draft: &str) -> Option<(&str, bool)> {
    if draft.is_empty() || draft.ends_with(char::is_whitespace) {
        return None;
    }
    let last_start = draft
        .rfind(char::is_whitespace)
        .map(|i| i + draft[i..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(0);
    let typed = draft[last_start..].strip_prefix('/')?;
    let at_start = draft[..last_start].trim().is_empty();
    Some((typed, at_start))
}

pub fn rule_token(draft: &str) -> Option<&str> {
    let last = draft.rsplit(char::is_whitespace).next()?;
    last.strip_prefix('@')
}

fn first_line(s: &str) -> &str {
    s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim()
}

fn skill_title_and_detail(cmd: &SlashCommand) -> (String, String) {
    let display = if cmd.display_name.is_empty() {
        &cmd.name
    } else {
        &cmd.display_name
    };
    let ns = cmd.namespace.trim();
    if ns.is_empty() {
        return (display.to_string(), first_line(&cmd.description).to_string());
    }
    if ns.contains('/') || ns.contains('\\') {
        let short_ns = ns
            .rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or(ns);
        return (display.to_string(), short_ns.to_string());
    }
    let stripped = cmd.name.strip_prefix(&format!("{ns}:"));
    if stripped.is_some_and(|rest| rest != display) {
        (display.to_string(), ns.to_string())
    } else {
        (format!("{ns}:{display}"), first_line(&cmd.description).to_string())
    }
}

fn from_acp(cmd: &SlashCommand) -> SlashEntry {
    let (title, detail) = if cmd.is_skill {
        skill_title_and_detail(cmd)
    } else {
        let detail = if !cmd.hint.is_empty() && cmd.description.is_empty() {
            cmd.hint.clone()
        } else {
            first_line(&cmd.description).to_string()
        };
        (cmd.name.clone(), detail)
    };
    SlashEntry {
        name: cmd.name.clone(),
        title,
        detail,
        description: cmd.description.clone(),
        hint: cmd.hint.clone(),
        source_path: cmd.source_path.clone(),
        aliases: cmd.aliases.clone(),
        icon: cmd.icon.clone(),
        is_skill: cmd.is_skill,
        action: SlashAction::Insert,
    }
}

fn match_rank(entry: &SlashEntry, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let name = entry.name.to_lowercase();
    let title = entry.title.to_lowercase();
    if name == query || title == query {
        return Some(0);
    }
    if name.starts_with(query) || title.starts_with(query) {
        return Some(1);
    }
    if entry.aliases.iter().any(|a| a.to_lowercase().starts_with(query)) {
        return Some(2);
    }
    if name.contains(query)
        || title.contains(query)
        || entry.aliases.iter().any(|a| a.to_lowercase().contains(query))
    {
        return Some(3);
    }
    if entry.description.to_lowercase().contains(query) {
        return Some(4);
    }
    None
}

fn paint_entry_icon(ui: &Ui, center: Pos2, entry: &SlashEntry, color: Color32, resp: &Response) {
    if entry.is_skill {
        art::glyph_resp(ui, center, '\u{e945}', 13.5, color, resp);
        return;
    }
    let glyph = match entry.icon.as_str() {
        "message-circle" => Some('\u{e8bd}'),
        "file-text" => Some('\u{e8a5}'),
        "code" => Some('\u{e943}'),
        "sparkles" | "zap" => Some('\u{e945}'),
        "shield-off" => Some('\u{ea18}'),
        "folder-open" => Some('\u{e8b7}'),
        "history" => Some('\u{e81c}'),
        "pencil" => Some('\u{e70f}'),
        "share-2" => Some('\u{e72d}'),
        "cloud-upload" | "cloud-cog" => Some('\u{e753}'),
        "plug" => Some('\u{e90f}'),
        "bug" => Some('\u{ebe8}'),
        "help-circle" => Some('\u{e897}'),
        "log-in" | "log-out" | "user-check" | "credit-card" => Some('\u{e77b}'),
        "pie-chart" | "bar-chart-2" => Some('\u{e8a1}'),
        "queue" => Some('\u{e710}'),
        _ => None,
    };
    if let Some(ch) = glyph {
        art::glyph_resp(ui, center, ch, 13.5, color, resp);
    } else {
        art::icon_resp(ui, center, snapicon::Icon::SlashBox, 13., color, resp);
    }
}

/// Inserts a picked command or skill into `draft`, replacing any matching `/...` token.
pub fn insert_into_draft(draft: &str, name: &str, is_skill: bool) -> String {
    let token = format!("/{name} ");
    if is_skill {
        if let Some((typed, _)) = draft_slash_token(draft) {
            let start = draft.len() - typed.len() - 1;
            let mut out = draft.to_owned();
            out.replace_range(start.., &token);
            return out;
        }
        let trimmed = draft.trim_end();
        if trimmed.is_empty() {
            return token;
        }
        return format!("{trimmed} {token}");
    }
    let trimmed = draft.trim_start();
    if let Some(rest) = trimmed.strip_prefix('/') {
        let after = match rest.find(char::is_whitespace) {
            Some(i) => rest[i..].trim_start(),
            None => "",
        };
        return if after.is_empty() {
            token
        } else {
            format!("{token}{after}")
        };
    }
    if trimmed.is_empty() {
        token
    } else {
        format!("{token}{trimmed}")
    }
}

fn filter_entries(mut entries: Vec<SlashEntry>, raw_query: &str) -> Vec<SlashEntry> {
    let query = raw_query.trim().trim_start_matches('/').to_lowercase();
    if query.is_empty() {
        return entries;
    }
    let mut ranked: Vec<(u8, usize, SlashEntry)> = entries
        .drain(..)
        .enumerate()
        .filter_map(|(i, e)| match_rank(&e, &query).map(|rank| (rank, i, e)))
        .collect();
    ranked.sort_by_key(|(rank, i, _)| (*rank, *i));
    ranked.into_iter().map(|(_, _, e)| e).collect()
}

impl App {
    /// Commands and skills available in the current composer, separated into commands and skills.
    pub fn slash_lists(&self, include_commands: bool, query: &str) -> (Vec<SlashEntry>, Vec<SlashEntry>, usize) {
        let mut commands = Vec::new();
        let mut skills = Vec::new();

        if include_commands {
            if !self.cloud_mode && !self.guest() {
                let about = "Split a goal between free SWE models that work side by side";
                commands.push(SlashEntry {
                    name: "swarm".into(),
                    title: "swarm".into(),
                    detail: about.into(),
                    description: about.into(),
                    hint: "<goal>".into(),
                    source_path: String::new(),
                    aliases: Vec::new(),
                    icon: "users".into(),
                    is_skill: false,
                    action: SlashAction::Insert,
                });
            }
            if self.chatting && self.leader_at(&self.folder).is_some() {
                let about = "Set a goal that this leader works toward and reports on";
                commands.push(SlashEntry {
                    name: "goal".into(),
                    title: "goal".into(),
                    detail: about.into(),
                    description: about.into(),
                    hint: "<goal>".into(),
                    source_path: String::new(),
                    aliases: Vec::new(),
                    icon: "check".into(),
                    is_skill: false,
                    action: SlashAction::Insert,
                });
            }
            if self.chatting {
                if self.chat.id.is_some() {
                    commands.push(SlashEntry {
                        name: "btw".into(),
                        title: "btw".into(),
                        detail: "Ask in a side chat".into(),
                        description: "Ask in a side chat".into(),
                        hint: "[question]".into(),
                        source_path: String::new(),
                        aliases: vec!["sidechat".into(), "side".into()],
                        icon: "message-circle".into(),
                        is_skill: false,
                        action: SlashAction::Insert,
                    });
                }
                if self.chat.waiting && !self.chat.stopped {
                    commands.push(SlashEntry {
                        name: "queue".into(),
                        title: "queue".into(),
                        detail: "Add to queue".into(),
                        description: "Add to queue".into(),
                        hint: "[message]".into(),
                        source_path: String::new(),
                        aliases: Vec::new(),
                        icon: "queue".into(),
                        is_skill: false,
                        action: SlashAction::Insert,
                    });
                }
                for cmd in &self.chat.commands {
                    if !cmd.is_skill {
                        commands.push(from_acp(cmd));
                    }
                }
            } else if !self.aicore_mode {
                if self.cloud_mode {
                    commands.push(SlashEntry {
                        name: "ask".into(),
                        title: "ask".into(),
                        detail: "Switch to Ask mode".into(),
                        description: "Switch to Ask mode".into(),
                        hint: String::new(),
                        source_path: String::new(),
                        aliases: Vec::new(),
                        icon: "message-circle".into(),
                        is_skill: false,
                        action: SlashAction::SwitchToAsk,
                    });
                } else if !self.hub.commands.is_empty() {
                    for cmd in &self.hub.commands {
                        commands.push(from_acp(cmd));
                    }
                } else {
                    // These are commands of the Devin CLI. Other agents report their own.
                    let starters = if self.guest() { &[] } else { LOCAL_STARTER_COMMANDS };
                    for &(name, desc, hint, icon, aliases) in starters {
                        commands.push(SlashEntry {
                            name: name.into(),
                            title: name.into(),
                            detail: desc.into(),
                            description: desc.into(),
                            hint: hint.into(),
                            source_path: String::new(),
                            aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
                            icon: icon.into(),
                            is_skill: false,
                            action: SlashAction::Insert,
                        });
                    }
                }
            }
        }

        let chat_skills: Vec<&SlashCommand> = if self.chatting {
            self.chat.commands.iter().filter(|c| c.is_skill).collect()
        } else {
            Vec::new()
        };
        if !chat_skills.is_empty() {
            for cmd in chat_skills {
                skills.push(from_acp(cmd));
            }
        } else {
            for skill in &self.hub.skills {
                let title = if skill.display_name.is_empty() {
                    skill.name.clone()
                } else {
                    skill.display_name.clone()
                };
                let detail = {
                    let line = first_line(&skill.description);
                    if line.is_empty() {
                        skill.scope.clone()
                    } else {
                        line.to_string()
                    }
                };
                skills.push(SlashEntry {
                    name: skill.name.clone(),
                    title,
                    detail,
                    description: skill.description.clone(),
                    hint: String::new(),
                    source_path: skill.path.clone(),
                    aliases: Vec::new(),
                    icon: "zap".into(),
                    is_skill: true,
                    action: SlashAction::Insert,
                });
            }
        }

        let commands = filter_entries(commands, query);
        let skills = filter_entries(skills, query);
        let total_skills = skills.len();
        (commands, skills, total_skills)
    }

    /// The / button's "Commands and skills" menu, shared by the home and chat composers.
    pub fn slash_menu(&mut self, anchor: &Response) {
        let mut pick: Option<SlashEntry> = None;
        let mut close_to_prompt = false;
        let shown = motion::menu_stay_open(anchor, 320., |ui| {
            let just_opened = !self.slash.was_open;
            if just_opened {
                self.slash.query.clear();
                self.slash.selected = 0;
                self.slash.was_open = true;
            }

            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
            let search = search_field(ui, r, &mut self.slash.query, "Search commands and skills");
            if just_opened {
                search.request_focus();
            }
            if search.changed() {
                self.slash.selected = 0;
            }
            ui.add_space(2.);

            let (commands, mut skills, total_skills) = self.slash_lists(true, &self.slash.query);
            skills.truncate(MAX_SKILL_ROWS);
            let total_rows = commands.len() + skills.len();
            if total_rows == 0 {
                self.slash.selected = 0;
            } else if self.slash.selected >= total_rows {
                self.slash.selected = total_rows - 1;
            }

            let mut scroll_to_selected = false;
            if total_rows > 0 {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                    self.slash.selected = (self.slash.selected + 1) % total_rows;
                    scroll_to_selected = true;
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                    self.slash.selected = (self.slash.selected + total_rows - 1) % total_rows;
                    scroll_to_selected = true;
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                    let chosen = if self.slash.selected < commands.len() {
                        commands[self.slash.selected].clone()
                    } else {
                        skills[self.slash.selected - commands.len()].clone()
                    };
                    pick = Some(chosen);
                }
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                close_to_prompt = true;
            }

            let pointer_moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
            ScrollArea::vertical()
                .min_scrolled_height(340.)
                .max_height(340.)
                .id_salt("slash_menu_scroll")
                .show(ui, |ui| {
                    if total_rows == 0 {
                        let empty = if self.slash.query.trim().is_empty() {
                            "No commands or skills available"
                        } else {
                            "No matches found"
                        };
                        ui.add_space(6.);
                        ui.label(RichText::new(empty).color(theme::sub()).size(13.));
                        return;
                    }
                    let mut idx = 0usize;
                    if !commands.is_empty() {
                        section_heading(ui, "Commands");
                        for entry in &commands {
                            let is_sel = idx == self.slash.selected;
                            let (clicked, hovered) =
                                slash_row(ui, entry, is_sel, scroll_to_selected && is_sel);
                            if hovered && pointer_moved {
                                self.slash.selected = idx;
                            }
                            if clicked {
                                pick = Some(entry.clone());
                            }
                            idx += 1;
                        }
                    }
                    if !commands.is_empty() && !skills.is_empty() {
                        ui.add_space(3.);
                        ui.separator();
                        ui.add_space(2.);
                    }
                    if !skills.is_empty() {
                        section_heading(ui, "Skills");
                        for entry in &skills {
                            let is_sel = idx == self.slash.selected;
                            let (clicked, hovered) =
                                slash_row(ui, entry, is_sel, scroll_to_selected && is_sel);
                            if hovered && pointer_moved {
                                self.slash.selected = idx;
                            }
                            if clicked {
                                pick = Some(entry.clone());
                            }
                            idx += 1;
                        }
                        if total_skills > skills.len() {
                            ui.add_space(4.);
                            ui.label(
                                RichText::new(format!(
                                    "Type to search all {total_skills} skills"
                                ))
                                .color(theme::sub())
                                .size(11.5),
                            );
                        }
                    }
                });

            if pick.is_some() || close_to_prompt {
                ui.close();
            }
        });

        if shown.is_none() {
            self.slash.was_open = false;
        }
        if let Some(entry) = pick {
            self.slash.was_open = false;
            self.apply_slash(entry);
        } else if close_to_prompt {
            self.slash.was_open = false;
            self.focus_prompt = true;
        }
    }

    /// Inline suggestion strip when typing `/...` in either the home or chat prompt.
    pub fn slash_suggestions(&mut self, ui: &mut Ui, composer: Rect, downward: bool) {
        let items: Vec<SlashEntry> = if let Some(typed) = rule_token(&self.draft) {
            let query = typed.to_lowercase();
            self.hub
                .rules
                .iter()
                .filter(|rule| !rule.path.is_empty() && rule.name.to_lowercase().contains(&query))
                .take(6)
                .map(|rule| SlashEntry {
                    name: rule.name.clone(),
                    title: rule.name.clone(),
                    detail: rule.scope.clone(),
                    description: rule.path.clone(),
                    hint: "Attach rule".into(),
                    source_path: rule.path.clone(),
                    aliases: Vec::new(),
                    icon: String::new(),
                    is_skill: false,
                    action: SlashAction::AttachRule,
                })
                .collect()
        } else if let Some((typed, at_start)) = draft_slash_token(&self.draft) {
            let (commands, skills, _) = self.slash_lists(at_start, typed);
            commands.into_iter().chain(skills).take(6).collect()
        } else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let mut pick: Option<SlashEntry> = None;
        if downward {
            let pos = pos2(composer.left(), composer.bottom() + 6.);
            Area::new(Id::unique("home_slash_bar"))
                .order(Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(theme::surface())
                        .stroke(Stroke::new(1., theme::tint(24)))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_max_width(composer.width());
                            pick = suggestion_buttons(ui, &items);
                        });
                });
        } else {
            let bar = rect(pos2(composer.left(), composer.top() - 40.), composer.width(), 34.);
            self.art.panel(ui, bar, 10);
            let mut suggestions = child(ui, bar.shrink2(vec2(8., 5.)), "slash_cmds");
            pick = suggestion_buttons(&mut suggestions, &items);
        }
        if let Some(entry) = pick {
            self.apply_slash(entry);
        }
    }

    pub fn apply_slash(&mut self, entry: SlashEntry) {
        match entry.action {
            SlashAction::AttachRule => {
                let before = self.attachments.len();
                self.attach_path(&PathBuf::from(entry.source_path), entry.name);
                if self.attachments.len() > before
                    && let Some(token) = rule_token(&self.draft)
                {
                    self.draft.truncate(self.draft.len() - token.len() - 1);
                }
                self.focus_prompt = true;
            }
            SlashAction::SwitchToAsk => {
                self.remember_mode("ask".into(), self.send_target());
                if let Some((typed, true)) = draft_slash_token(&self.draft) {
                    let start = self.draft.len() - typed.len() - 1;
                    self.draft.truncate(start);
                }
                self.notice = "Switched to Ask mode".into();
                self.focus_prompt = true;
            }
            SlashAction::Insert => {
                self.draft = insert_into_draft(&self.draft, &entry.name, entry.is_skill);
                self.focus_prompt = true;
            }
        }
    }
}

fn section_heading(ui: &mut Ui, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 8., r.center().y),
        Align2::LEFT_CENTER,
        title,
        semi(11.5),
        theme::sub(),
    );
}

fn paint_centered_fit(
    ui: &Ui,
    left_x: f32,
    center_y: f32,
    s: &str,
    size: f32,
    color: Color32,
    max_w: f32,
) -> Rect {
    let mut job = crate::ui::text::LayoutJob::single_section(
        s.lines().next().unwrap_or_default().to_owned(),
        TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap = crate::ui::text::TextWrapping::truncate_at_width(max_w.max(10.));
    let galley = ui.painter().layout_job(job);
    let pos = pos2(left_x, center_y - galley.size().y * 0.5);
    let painted = Rect::from_min_size(pos, galley.size());
    ui.painter().galley(pos, galley, color);
    painted
}

fn slash_row(
    ui: &mut Ui,
    entry: &SlashEntry,
    selected: bool,
    scroll_into_view: bool,
) -> (bool, bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    if scroll_into_view {
        resp.scroll_to_me(Some(Align::Center));
    }
    let fill = if selected {
        theme::tint(18)
    } else {
        motion::hover_fill(ui.ctx(), &resp, 13)
    };
    ui.painter().rect_filled(r, 6, fill);
    let icon_color = if selected || resp.hovered() { theme::fg() } else { theme::fg2() };
    paint_entry_icon(ui, pos2(r.left() + 16., r.center().y), entry, icon_color, &resp);

    let title = format!("/{}", entry.title);
    let max_title = (r.width() - 44.).max(40.);
    let title_r = paint_centered_fit(
        ui,
        r.left() + 30.,
        r.center().y,
        &title,
        13.5,
        theme::fg(),
        max_title,
    );
    let detail_x = title_r.right() + 8.;
    let detail_w = r.right() - 8. - detail_x;
    if detail_w >= 36. && !entry.detail.is_empty() {
        paint_centered_fit(
            ui,
            detail_x,
            r.center().y + 0.5,
            &entry.detail,
            12.,
            theme::sub(),
            detail_w,
        );
    }

    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let has_tip = !entry.description.is_empty() || !entry.hint.is_empty() || !entry.source_path.is_empty();
    let resp = if has_tip {
        resp.on_hover_ui(|ui| {
            ui.set_max_width(280.);
            let desc = if !entry.description.is_empty() && !entry.hint.is_empty() {
                format!("{} ({})", entry.description.trim(), entry.hint)
            } else if !entry.description.is_empty() {
                entry.description.trim().to_string()
            } else {
                entry.hint.clone()
            };
            if !desc.is_empty() {
                ui.label(RichText::new(desc).size(12.5).color(theme::fg()));
            }
            if !entry.source_path.is_empty() {
                ui.label(RichText::new(&entry.source_path).size(11.).color(theme::sub()));
            }
        })
    } else {
        resp
    };
    (resp.clicked(), resp.hovered())
}

fn suggestion_buttons(ui: &mut Ui, items: &[SlashEntry]) -> Option<SlashEntry> {
    let mut pick = None;
    ScrollArea::horizontal().scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| ui.horizontal(|ui| {
        for entry in items {
            let tip = if !entry.hint.is_empty() && !entry.description.is_empty() {
                format!("{} — {}", entry.hint, entry.description.trim())
            } else if !entry.description.is_empty() {
                entry.description.trim().to_string()
            } else {
                entry.hint.clone()
            };
            let prefix = if entry.action == SlashAction::AttachRule { '@' } else { '/' };
            let btn = ui.small_button(format!("{prefix}{}", entry.title));
            let btn = if tip.is_empty() {
                btn
            } else {
                btn.on_hover_text(tip)
            };
            if btn.clicked() {
                pick = Some(entry.clone());
            }
        }
    }));
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_client_slash_commands() {
        assert_eq!(parse_client_slash("/btw what is this?"), Some(ClientSlash::SideChat("what is this?")));
        assert_eq!(parse_client_slash("  /sidechat   check logs"), Some(ClientSlash::SideChat("check logs")));
        assert_eq!(parse_client_slash("/btw"), Some(ClientSlash::SideChat("")));
        assert_eq!(parse_client_slash("/swarm add dark mode"), Some(ClientSlash::Swarm("add dark mode")));
        assert_eq!(parse_client_slash("/queue run tests next"), Some(ClientSlash::Queue("run tests next")));
        assert_eq!(parse_client_slash("tell me /btw"), None);
        assert_eq!(parse_client_slash("/plan build x"), None);
    }

    #[test]
    fn detects_draft_slash_token_and_inserts_cleanly() {
        assert_eq!(rule_token("Città @ré"), Some("ré"));
        assert_eq!(rule_token("x@y"), None);
        assert_eq!(rule_token("a @rule "), None);
        assert_eq!(draft_slash_token("/pl"), Some(("pl", true)));
        assert_eq!(draft_slash_token("   /"), Some(("", true)));
        assert_eq!(draft_slash_token("fix this /co"), Some(("co", false)));
        assert_eq!(draft_slash_token("/plan "), None);

        assert_eq!(insert_into_draft("/pl", "plan", false), "/plan ");
        assert_eq!(insert_into_draft("/pl build it", "plan", false), "/plan build it");
        assert_eq!(insert_into_draft("fix bug", "plan", false), "/plan fix bug");
        assert_eq!(insert_into_draft("fix this /co", "commit", true), "fix this /commit ");
        assert_eq!(insert_into_draft("fix this", "commit", true), "fix this /commit ");
    }

    #[test]
    fn ranks_prefix_and_alias_matches_ahead_of_descriptions() {
        let mk = |name: &str, desc: &str, aliases: &[&str]| SlashEntry {
            name: name.into(),
            title: name.into(),
            detail: desc.into(),
            description: desc.into(),
            hint: String::new(),
            source_path: String::new(),
            aliases: aliases.iter().map(|s| (*s).into()).collect(),
            icon: String::new(),
            is_skill: false,
            action: SlashAction::Insert,
        };
        let list = vec![
            mk("compact", "Normal conversation compaction", &[]),
            mk("code", "Run in Code mode", &["normal"]),
            mk("normalize", "Normalize text", &[]),
        ];
        let out = filter_entries(list, "normal");
        let names: Vec<&str> = out.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["normalize", "code", "compact"]);
    }

    #[test]
    fn splits_acp_commands_and_skills_from_meta() {
        let raw = serde_json::json!([
            {
                "name": "code",
                "description": "Switch to Code mode",
                "input": { "hint": "[prompt]" },
                "_meta": {
                    "cognition.ai/category": "Session",
                    "cognition.ai/icon": "code",
                    "cognition.ai/aliases": ["normal"]
                }
            },
            {
                "name": "devin:commit",
                "description": "Stage and commit changes",
                "_meta": {
                    "cognition.ai/category": "Skills",
                    "cognition.ai/displayName": "commit",
                    "cognition.ai/namespace": "devin",
                    "cognition.ai/sourcePath": "/skills/commit/SKILL.md"
                }
            },
            { "name": "code", "description": "duplicate ignored" }
        ]);
        let parsed = agent::parse_available_commands(raw.as_array().unwrap());
        assert_eq!(parsed.len(), 2);
        assert!(!parsed[0].is_skill);
        assert_eq!(parsed[0].aliases, vec!["normal"]);
        assert!(parsed[1].is_skill);
        let entry = from_acp(&parsed[1]);
        assert_eq!(entry.title, "devin:commit");
        assert_eq!(entry.source_path, "/skills/commit/SKILL.md");
    }
}
