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
        account::section(ui, "Local bots · aicore", |ui| {
            ui.label("Bots send prompts and saved memory to your aicore provider. Settings and transcripts are saved in your local profile.");
            ui.horizontal(|ui| {
                if ui.button("+ New bot").clicked() {
                    self.desktop.bot = LocalBot {
                        folder: self.folder.clone(),
                        ..Default::default()
                    };
                }
                ui.checkbox(&mut self.desktop.archived, "Show archived");
                if ui.button("Cloud bots").clicked() {
                    self.open_bots_page();
                }
            });
            for bot in &self.prefs.bots {
                if bot.archived != self.desktop.archived {
                    continue;
                }
                ui.push_id(&bot.id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&bot.name);
                        if bot.archived {
                            if ui.button("Restore").clicked() {
                                open = Some((bot.clone(), true));
                            }
                            if ui.button("Read history").clicked() {
                                self.desktop.bot = bot.clone();
                            }
                        } else {
                            if ui.button("Chat").clicked() {
                                open = Some((bot.clone(), false));
                            }
                            if ui.button("Edit").clicked() {
                                self.desktop.bot = bot.clone();
                            }
                        }
                    })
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
        if let Err(e) = store::save_prefs(&self.prefs_path, &prefs) {
            self.notice = e.to_string();
            return;
        }
        self.close_selection(&sel);
        self.prefs = prefs;
        self.desktop.bot = LocalBot::default();
        self.notice = format!("Saved {}", bot.name);
        if create {
            self.open_bot_in_view(bot, keep_view);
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
        if keep_view {
            let sel = Selection::Aicore(bot.id.clone());
            if self.resume_tab_in(&sel, true) {
                return;
            }
            if bot.folder.is_dir() {
                self.set_folder(bot.folder.clone());
            }
            self.selected = Some(sel);
            self.connect_aicore_session(Some(bot.id), bot.name, String::new(), Vec::new());
        } else {
            self.open_aicore(bot.id, bot.folder, bot.name);
        }
    }
}
