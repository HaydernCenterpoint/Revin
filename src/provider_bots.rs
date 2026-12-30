//! Provider bots use the installed agent's login. A handoff is an editable child draft,
//! never a background send or a change to the default agent.
use super::*;
use action_rows::Mark;
use agent::ChatItem;
use serde::{Deserialize, Serialize};
use snapicon::Icon;
use std::collections::HashMap;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Profile {
    id: String,
    name: String,
    agent: String,
    instructions: String,
}

#[derive(Default)]
pub(crate) struct State {
    tabs: HashMap<String, u64>,
    dialog: Option<Dialog>,
}

struct Dialog {
    profile: Profile,
    parent: Option<u64>,
    folder: PathBuf,
    text: String,
    error: String,
}

fn agent_label(id: &str, name: &str) -> String {
    match id {
        "codex-acp" => "ChatGPT / Codex".into(),
        "grok-build" => "Grok / Grok Build".into(),
        _ => name.to_owned(),
    }
}

fn brief(items: &[ChatItem], draft: &str) -> String {
    let mut recent = items
        .iter()
        .rev()
        .filter_map(|item| match item {
            ChatItem::User(text) => Some(("User", text)),
            ChatItem::Assistant(text) => Some(("Assistant", text)),
            _ => None,
        })
        .take(6)
        .collect::<Vec<_>>();
    recent.reverse();
    let mut out = String::new();
    for (role, text) in recent {
        out.push_str(role);
        out.push_str(": ");
        let mut chars = text.chars();
        out.extend(chars.by_ref().take(3000));
        if chars.next().is_some() {
            out.push_str(" [truncated]");
        }
        out.push_str("\n\n");
    }
    if !draft.trim().is_empty() {
        out.push_str(draft);
    }
    out.trim().to_owned()
}

impl App {
    fn available_bots(&self) -> Vec<Profile> {
        let mut bots = self.prefs.provider_bots.clone();
        bots.extend(
            self.desktop
                .acp_agents
                .iter()
                .filter(|a| a.available && a.enabled)
                .map(|a| Profile {
                    id: format!("agent:{}", a.id),
                    name: agent_label(&a.id, &a.name),
                    agent: a.id.clone(),
                    instructions: String::new(),
                }),
        );
        let preferred = format!("agent:{}", self.prefs.selected_acp_agent);
        bots.sort_by_key(|bot| bot.id != preferred);
        bots
    }

    pub(crate) fn connect_bot_agent(&mut self) {
        self.desktop.agent_filter.clear();
        self.open_settings(account::SettingsTab::Desktop);
        settings_ui::open_part(&self.ctx, account::SettingsTab::Desktop, "Agents");
    }

    pub(crate) fn edit_provider_bot(&mut self, profile: Option<Profile>) {
        let profile = profile.unwrap_or_else(|| Profile {
            agent: self.source_agent(&self.prefs.selected_acp_agent).ok().or_else(|| self
                .desktop
                .acp_agents
                .iter()
                .find(|a| a.enabled && a.available))
                .map(|a| a.id.clone())
                .unwrap_or_default(),
            ..Default::default()
        });
        self.desktop.provider_bots.dialog = Some(Dialog {
            profile,
            parent: None,
            folder: self.folder.clone(),
            text: String::new(),
            error: String::new(),
        });
    }

    pub(crate) fn begin_bot_handoff(&mut self) {
        self.desktop.provider_bots.dialog = Some(Dialog {
            profile: Profile::default(),
            parent: Some(self.chat.tab_id),
            folder: self.folder.clone(),
            text: brief(&self.chat.items, &self.draft),
            error: String::new(),
        });
    }

    fn open_provider_chat(&mut self, bot: &Profile) {
        if let Some(&tab) = self.desktop.provider_bots.tabs.get(&bot.id)
            && (self.chat.tab_id == tab || self.background.iter().any(|t| t.chat.tab_id == tab))
        {
            self.jump_to_tab(tab);
        } else if let Err(error) = self.start_provider_bot(bot, &self.folder.clone(), None, "") {
            self.notice = error;
        }
    }

    pub(crate) fn provider_start(&mut self, ui: &mut Ui, start: Pos2, width: f32) {
        let r = rect(start + vec2(0., 48.), width, 56.);
        pill(ui, r);
        if self.provider_workspace().is_some() && let Some(bot) = self.available_bots().into_iter().next() {
            ui.painter().text(start, Align2::LEFT_TOP, "Start a chat", semi(21.), theme::fg());
            if action_rows::paint(ui, r, "default_bot", Mark::Agent(self, &bot.agent, &bot.name),
                &bot.name, "Open your default agent", false).clicked() {
                self.open_provider_chat(&bot);
            }
        } else {
            ui.painter().text(start, Align2::LEFT_TOP, "Choose a bot to chat", semi(21.), theme::fg());
            if action_rows::paint(ui, r, "start_bot", Mark::Symbol(Icon::Bot), "New provider bot", "Choose an agent and give it a role", false).clicked() {
                self.edit_provider_bot(None);
            }
        }
    }

    pub(crate) fn provider_bot_list(&mut self, ui: &mut Ui) {
        let bots = self.available_bots();
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        centered_label(
            ui,
            head.left_center() + vec2(8., 0.),
            "Provider bots",
            semi(12.),
            theme::sub(),
            head.width() - 40.,
        );
        let add = hit(
            ui,
            Rect::from_center_size(head.right_center() - vec2(14., 0.), Vec2::splat(26.)),
            "provider_add",
        )
        .on_hover_text("Create a provider bot");
        art::icon_resp(ui, add.rect.center(), Icon::Plus, 13., theme::fg2(), &add);
        if add.clicked() {
            self.edit_provider_bot(None);
        }
        for bot in bots {
            let custom = !bot.id.starts_with("agent:");
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
            let mut body = r;
            if custom {
                body.max.x -= 30.;
                let edit = hit(
                    ui,
                    Rect::from_center_size(r.right_center() - vec2(14., 0.), Vec2::splat(26.)),
                    &format!("edit_{}", bot.id),
                );
                art::icon_resp(ui, edit.rect.center(), Icon::Edit, 13., theme::sub(), &edit);
                if edit.clicked() {
                    self.edit_provider_bot(Some(bot.clone()));
                }
            }
            let agent = self.source_agent(&bot.agent).ok();
            let label = agent.map_or("Unavailable", |a| a.name.as_str());
            let default = !custom && self.third_party_agent() && bot.agent == self.prefs.selected_acp_agent;
            let detail = if custom { label } else if default { "Default agent" } else { "Open chat" };
            let resp = action_rows::paint(ui, body, &format!("bot_{}", bot.id), Mark::Agent(self, &bot.agent, label),
                &bot.name, detail, default);
            if resp.clicked() {
                self.open_provider_chat(&bot);
            }
        }
        for (id, name, filter) in [
            ("codex-acp", "ChatGPT / Codex", "Codex"),
            ("grok-build", "Grok", "Grok Build"),
        ] {
            if self.source_agent(id).is_ok() {
                continue;
            }
            let (r, resp) = hover_row(ui, 40.);
            self.paint_agent(ui, r.left_center() + vec2(24., 0.), 20., id, name);
            centered_label(
                ui,
                r.left_center() + vec2(46., 0.),
                name,
                semi(13.),
                theme::fg2(),
                r.width() - 84.,
            );
            art::icon_resp(
                ui,
                r.right_center() - vec2(16., 0.),
                Icon::Plus,
                14.,
                theme::sub(),
                &resp,
            );
            if resp.on_hover_text(format!("Connect {filter}")).clicked() {
                self.connect_bot_agent();
                self.desktop.agent_filter = filter.into();
            }
        }
        if action_rows::row(ui, "connect_agent", Mark::Symbol(Icon::Link), "Connect an agent", "", false).clicked() {
            self.connect_bot_agent();
        }
        ui.add_space(6.);
        ui.separator();
    }

    fn start_provider_bot(
        &mut self,
        bot: &Profile,
        folder: &std::path::Path,
        parent: Option<u64>,
        text: &str,
    ) -> Result<(), String> {
        let agent = self.source_agent(&bot.agent)?.clone();
        if !folder.is_dir() || self.leader_at(folder).is_some() {
            return Err("Choose a local project folder outside the leader's office.".into());
        }
        if parent.is_some_and(|id| !self.chatting || self.chat.tab_id != id) {
            return Err("The original chat changed. Start the handoff again.".into());
        }
        let tab = self.helper_session(folder, bot.name.clone(), agent, "", parent, None)?;
        if parent.is_none() {
            self.desktop.provider_bots.tabs.insert(bot.id.clone(), tab);
        }
        self.jump_to_tab(tab);
        self.draft = [bot.instructions.trim(), text.trim()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        self.focus_prompt = true;
        Ok(())
    }

    pub(crate) fn provider_bot_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.desktop.provider_bots.dialog.take() else {
            return;
        };
        let handoff = dialog.parent.is_some();
        let mut close = false;
        let mut connect = false;
        let mut accept = false;
        let modal = Modal::new(Id::unique("provider_bot_dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(230., 448.));
            let title = if handoff { "Hand off to bot" } else if dialog.profile.id.is_empty() { "New provider bot" } else { "Edit provider bot" };
            ui.label(RichText::new(title).font(semi(20.)));
            ui.label(RichText::new(if handoff { "Review the context before opening a separate chat." } else { "Your bot uses the selected agent's account and quota." }).size(13.).color(theme::fg2()));
            ui.add_space(8.);
            if !handoff {
                ui.label(RichText::new("Bot name").font(semi(13.)));
                ui.add(TextEdit::singleline(&mut dialog.profile.name).hint_text("e.g. Release reviewer").desired_width(f32::INFINITY));
                ui.add_space(6.);
            }
            let mut bots = self.available_bots();
            if !handoff { bots.retain(|b| b.id.starts_with("agent:")); }
            let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
            centered_label(ui, header.left_center(), if handoff { "Send to" } else { "Run with" }, semi(13.), theme::fg(), header.width() - 136.);
            let link = rect(header.right_top() - vec2(128., 0.), 128., 34.);
            let add = hit(ui, link, "add_provider");
            art::icon_resp(ui, link.left_center() + vec2(14., 0.), Icon::Plus, 14., theme::primary(), &add);
            centered_label(ui, link.left_center() + vec2(27., 0.), "Connect agent", semi(12.5), theme::primary(), 100.);
            connect = add.clicked();
            if bots.is_empty() { ui.label(RichText::new("Connect an agent to get started.").color(theme::sub())); }
            let max_h = (ctx.content_rect().height() - 410.).clamp(52., 154.);
            ScrollArea::vertical().id_salt(("bot_sources", handoff)).max_height(max_h).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for bot in bots {
                    let on = if handoff { dialog.profile.id == bot.id } else { dialog.profile.agent == bot.agent };
                    let name = self.source_agent(&bot.agent).map_or("Unavailable", |a| a.name.as_str());
                    let label = if bot.id.starts_with("agent:") { bot.name.clone() } else { format!("{} / {name}", bot.name) };
                    let resp = action_rows::row(ui, &bot.id, Mark::Agent(self, &bot.agent, name), &label, "", on);
                    if resp.clicked() {
                        if handoff { dialog.profile = bot; } else { dialog.profile.agent = bot.agent; }
                        dialog.error.clear();
                    }
                }
            });
            ui.add_space(8.);
            if handoff {
                ui.label(RichText::new("Recent messages and draft").font(semi(13.)));
                ui.label(RichText::new("Up to six messages. No files. Nothing is sent yet.").size(12.).color(theme::sub()));
                ui.add(TextEdit::multiline(&mut dialog.text).desired_rows(5).desired_width(f32::INFINITY).hint_text("What should this bot do?"));
                if action_rows::row(ui, "workspace", Mark::Symbol(Icon::Folder), &model_picker::short_path(&dialog.folder), "", false).clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder() { dialog.folder = path; }
            } else {
                ui.label(RichText::new("Opening instructions").font(semi(13.)));
                ui.add(TextEdit::multiline(&mut dialog.profile.instructions).desired_rows(4).desired_width(f32::INFINITY).hint_text("Added to the first draft in each new chat"));
            }
            if !dialog.error.is_empty() { ui.label(RichText::new(&dialog.error).color(theme::amber())); }
            ui.add_space(6.);
            ui.separator();
            let (footer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
            let label = if handoff { "Open draft" } else { "Save bot" };
            let confirm = rect(footer.right_top() - vec2(114., -5.), 114., 36.);
            let cancel = rect(confirm.min - vec2(88., 0.), 80., 36.);
            close = ui.place(cancel, Button::new("Cancel").frame(false)).clicked();
            accept = ui.place(confirm, Button::new(RichText::new(label).font(semi(13.)).color(theme::on_primary())).fill(theme::primary())).clicked();
        });
        if close || modal.should_close() {
            return;
        }
        if connect {
            self.connect_bot_agent();
            return;
        }
        if accept {
            let bot = &mut dialog.profile;
            bot.name = bot.name.trim().to_owned();
            if bot.agent.is_empty() {
                dialog.error = "Choose a connected agent first.".into();
            } else if handoff {
                match self.start_provider_bot(bot, &dialog.folder, dialog.parent, &dialog.text) {
                    Ok(()) => return,
                    Err(error) => dialog.error = error,
                }
            } else if bot.name.is_empty() {
                dialog.error = "Enter a bot name.".into();
            } else if let Err(error) = self.source_agent(&bot.agent) {
                dialog.error = error;
            } else {
                if let Some(old) = self.prefs.provider_bots.iter_mut().find(|b| b.id == bot.id) {
                    self.desktop.provider_bots.tabs.remove(&bot.id);
                    *old = bot.clone();
                } else {
                    bot.id = aicore::store::new_id();
                    self.prefs.provider_bots.push(bot.clone());
                }
                self.save_prefs();
                return;
            }
        }
        self.desktop.provider_bots.dialog = Some(dialog);
    }
}

#[test]
fn handoff_only_includes_recent_dialogue_and_draft() {
    let mut items: Vec<_> = (0..7).map(|i| ChatItem::User(format!("request {i}"))).collect();
    items.push(ChatItem::Notice("internal".into()));
    items.push(ChatItem::Assistant("done\nnext line".into()));
    let text = brief(&items, "next");
    assert!(text.starts_with("User: request 2") && text.ends_with("Assistant: done\nnext line\n\nnext"));
    assert!(!text.contains("internal"));
}
