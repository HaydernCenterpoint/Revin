//! Local bots use the existing aicore transcript and permission engine.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalBot {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    pub instructions: String,
    pub memory: String,
    pub archived: bool,
    pub goals: Vec<Goal>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Goal {
    pub description: String,
    pub done: bool,
}

impl LocalBot {
    pub fn system(&self) -> String {
        let goals = self
            .goals
            .iter()
            .filter(|g| !g.done)
            .map(|g| g.description.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "You are {}.\n{}\nSaved memory:\n{}\nActive goals:\n{}",
            self.name, self.instructions, self.memory, goals
        )
    }
}

impl App {
    pub fn local_bots(&mut self, ui: &mut Ui) {
        let mut open = None;
        account::section(ui, "Your bots", |ui| {
            let about = "Bots send prompts and saved memory to your aicore provider. Settings and transcripts stay on this computer.";
            ui.add_space(6.);
            ui.add(Label::new(RichText::new(about).size(12.5).color(theme::fg2())).wrap());
            ui.horizontal(|ui| {
                if ui.button("+ New bot").clicked() {
                    self.desktop.bot = LocalBot {
                        folder: self.folder.clone(),
                        ..Default::default()
                    };
                }
                ui.checkbox(&mut self.desktop.archived, "Show archived");
                if ui.button("Open bots").clicked() {
                    self.open_bots_page();
                }
            });
            for bot in &self.prefs.bots {
                if bot.archived != self.desktop.archived {
                    continue;
                }
                ui.push_id(&bot.id, |ui| {
                    let slot = desktop::settings_row(ui, &format!("{} ", bot.name), &short(&bot.instructions, 90), 168.);
                    let half = (slot.width() - 8.) / 2.;
                    let first = rect(slot.min, half, slot.height());
                    let second = first.translate(vec2(half + 8., 0.));
                    let labels = if bot.archived { ["Restore", "History"] } else { ["Chat", "Edit"] };
                    if ui.place(first, Button::new(RichText::new(labels[0]).size(13.))).clicked() {
                        open = Some((bot.clone(), bot.archived));
                    }
                    if ui.place(second, Button::new(RichText::new(labels[1]).size(13.))).clicked() {
                        self.desktop.bot = bot.clone();
                    }
                });
            }
        });
        if let Some((mut bot, restore)) = open {
            if restore {
                bot.archived = false;
                self.save_bot(bot);
                self.desktop.archived = false;
            } else {
                self.open_bot(bot);
            }
            return;
        }
        let bot = &mut self.desktop.bot;
        if bot.archived {
            ui.heading(&bot.name);
            if let Ok(history) = aicore::store::load(&bot.id) {
                for message in history.messages {
                    ui.strong(format!("{:?}", message.role));
                    ui.add(Label::new(message.text()).wrap());
                }
            } else {
                ui.label("No saved transcript available.");
            }
            return;
        }
        if bot.folder.as_os_str().is_empty() {
            bot.folder = self.folder.clone();
        }
        let mut save = false;
        account::section(
            ui,
            if bot.id.is_empty() {
                "Create a bot"
            } else {
                "Edit bot"
            },
            |ui| {
                ui.add(TextEdit::singleline(&mut bot.name).hint_text("Name"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Workspace").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        bot.folder = path;
                    }
                    ui.label(bot.folder.display().to_string());
                });
                ui.label("Instructions");
                ui.add(
                    TextEdit::multiline(&mut bot.instructions)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3),
                );
                ui.label("Memory");
                ui.add(
                    TextEdit::multiline(&mut bot.memory)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2),
                );
                ui.label("Goals");
                let mut remove = None;
                for (i, goal) in bot.goals.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut goal.done, "");
                            ui.text_edit_singleline(&mut goal.description);
                            if ui.small_button("Remove").clicked() {
                                remove = Some(i);
                            }
                        })
                    });
                }
                if let Some(i) = remove {
                    bot.goals.remove(i);
                }
                if ui.button("+ Add goal").clicked() {
                    bot.goals.push(Goal::default());
                }
                ui.separator();
                let valid = !bot.name.trim().is_empty()
                    && !bot.instructions.trim().is_empty()
                    && bot.folder.is_dir();
                ui.horizontal(|ui| {
                    save = ui.add_enabled(valid, Button::new("Save bot")).clicked();
                    if !bot.id.is_empty() && ui.button("Archive").clicked() {
                        bot.archived = true;
                        save = true;
                    }
                });
            },
        );
        if save {
            let edited = bot.clone();
            bot.archived = false;
            self.save_bot(edited);
        }
    }

    pub(crate) fn save_bot(&mut self, bot: LocalBot) {
        self.save_bot_in_view(bot, false);
    }

    pub(crate) fn save_bot_in_view(&mut self, mut bot: LocalBot, keep_view: bool) {
        let create = bot.id.is_empty();
        if create {
            bot.id = aicore::store::new_id();
        }
        let sel = Selection::Aicore(bot.id.clone());
        if self.tab_busy(&sel) || self.has_draft(&sel) {
            self.notice = "Finish turns and clear unsent messages before editing this bot.".into();
            return;
        }
        let mut prefs = self.prefs.clone();
        if let Some(old) = prefs.bots.iter_mut().find(|b| b.id == bot.id) {
            *old = bot.clone();
        } else {
            prefs.bots.push(bot.clone());
        }
        self.prefs_writer.flush();
        if let Err(e) = store::save_prefs(&self.prefs_path, &prefs, self.prefs_read_only) {
            self.notice = e.to_string();
            return;
        }
        self.close_selection(&sel);
        self.prefs = prefs;
        self.desktop.bot = LocalBot::default();
        self.notice = format!("Saved {}", bot.name);
        if create {
            if keep_view {
                self.select_local_bot(bot);
            } else {
                self.open_bot(bot);
            }
        }
    }

    pub fn open_bot(&mut self, bot: LocalBot) {
        self.open_bot_in_view(bot, false);
    }

    pub fn open_bot_in_view(&mut self, bot: LocalBot, keep_view: bool) {
        if bot.archived {
            return;
        }
        if !bot.folder.is_dir() {
            self.notice = "Choose an available workspace in Local bots.".into();
            return;
        }
        let path = aicore::store::sessions_dir().join(format!("{}.json", bot.id));
        if !path.exists() {
            let now = aicore::store::now_secs();
            let transcript = aicore::store::Transcript {
                id: bot.id.clone(),
                created: now,
                updated: now,
                provider: self.prefs.aicore.provider.clone(),
                model: self.prefs.aicore.effective_model(),
                workspace: bot.folder.display().to_string(),
                usage: Default::default(),
                messages: Vec::new(),
            };
            if let Err(e) = aicore::store::save(&transcript) {
                self.notice = e.to_string();
                return;
            }
        }
        self.open_saved_in_view(Selection::Aicore(bot.id), bot.folder, bot.name, keep_view);
    }
}
