use super::*;
use chrono::{Datelike, Days, Local, Months, NaiveDate};
use std::collections::HashMap;

const GAP: f32 = 12.;

type CardFn = fn(&mut App, &mut Ui, Rect);

/// One line in the Pull requests card.
struct PrLine {
    title: String,
    sub: String,
    hover: String,
    color: Color32,
    status: Option<String>,
    url: Option<String>,
    diff: Option<String>,
}

impl App {
    pub fn home(&mut self, ui: &mut Ui, area: Rect) {
        self.art.background(ui, area);
        let grid_w = (area.width() - 64.).clamp(480., 900.);
        let comp_w = grid_w * 0.763;
        let comp_h = model_picker::extra_height(comp_w)
            + if self.attachments.is_empty() {
                120.
            } else {
                148.
            };
        let card_h = ((area.height() - comp_h - 96. - GAP - 64.) / 2.).clamp(150., 190.);
        let block_h = 38. + comp_h + 58. + card_h * 2. + GAP;
        let top_margin = ((area.height() - block_h) / 2.).max(20.);
        let mut dashboard = child(ui, area, "dashboard");
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut dashboard, |ui| {
                let (content, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), top_margin + block_h + 20.),
                    Sense::hover(),
                );
                let composer = rect(
                    pos2(
                        content.center().x - comp_w / 2.,
                        content.top() + top_margin + 38.,
                    ),
                    comp_w,
                    comp_h,
                );
                self.home_content(ui, content, composer, grid_w, card_h);
            });
    }

    fn home_content(&mut self, ui: &mut Ui, area: Rect, composer: Rect, grid_w: f32, card_h: f32) {
        // The logo and composer rise in first, then the cards follow one after another.
        let t = self.reveal(ui, 0.);
        let composer = composer.translate(vec2(0., (1. - t) * 16.));
        let mut top_ui = ui.new_child(UiBuilder::new().id_salt("home_composer").max_rect(area));
        top_ui.multiply_opacity(t);
        let p = top_ui.painter().clone();
        let logo_y = composer.top() - 20.;
        art::devin_logo(&p, pos2(composer.left() + 10., logo_y), FG);
        p.text(
            pos2(composer.left() + 25., logo_y),
            Align2::LEFT_CENTER,
            "Devin",
            semi(21.),
            FG,
        );
        self.composer(&mut top_ui, composer);
        if self.cloud_mode && !self.aicore_mode && self.cloud.snap.orgs.len() > 1 {
            let button = rect(
                pos2(composer.left(), composer.bottom() + 6.),
                composer.width(),
                28.,
            );
            let org = label_button(
                &mut top_ui,
                button,
                &self.cloud.snap.billing.org_name,
                "home_org",
            );
            let mut pick = None;
            motion::menu(&org, 250., |ui| {
                for item in &self.cloud.snap.orgs {
                    let current = item.org_id == self.cloud.snap.billing.org_id;
                    if ui.selectable_label(current, &item.name).clicked() && !current {
                        pick = Some(item.org_id.clone());
                    }
                }
            });
            if let Some(id) = pick {
                self.switch_org(id);
            }
        }

        let left = area.center().x - grid_w / 2.;
        let half = (grid_w - GAP) / 2.;
        let quarter = (grid_w - 2. * GAP) / 4.;
        let row1 = composer.bottom() + 58.;
        let row2 = row1 + card_h + GAP;
        let cards: [(CardFn, Rect); 5] = [
            (Self::activity_card, rect(pos2(left, row1), half, card_h)),
            (
                Self::recent_card,
                rect(pos2(left + half + GAP, row1), half, card_h),
            ),
            (Self::usage_card, rect(pos2(left, row2), quarter, card_h)),
            (
                Self::prs_card,
                rect(pos2(left + quarter + GAP, row2), quarter * 2., card_h),
            ),
            (
                Self::month_card,
                rect(pos2(left + quarter * 3. + GAP * 2., row2), quarter, card_h),
            ),
        ];
        for (i, (draw, r)) in cards.into_iter().enumerate() {
            let t = self.reveal(ui, 0.08 + i as f32 * 0.06);
            let r = r.translate(vec2(0., (1. - t) * 20.));
            let mut card_ui = ui.new_child(UiBuilder::new().id_salt(("home_card", i)).max_rect(r));
            card_ui.multiply_opacity(t);
            draw(self, &mut card_ui, r);
        }
    }

    /// Eased progress of something that starts animating `delay` seconds after the screen opened.
    fn reveal(&self, ui: &Ui, delay: f32) -> f32 {
        let now = ui.input(|i| i.time);
        motion::progress(ui.ctx(), now - self.screen_since - delay as f64, 0.45)
    }

    fn composer(&mut self, ui: &mut Ui, c: Rect) {
        self.art.panel(ui, c, 14);
        let p = ui.painter().clone();
        let mut text_top = c.top() + 14.;
        if !self.attachments.is_empty() {
            let mut chips = child(
                ui,
                rect(c.min + vec2(14., 10.), c.width() - 28., 24.),
                "composer_files",
            );
            let mut remove = None;
            chips.horizontal(|ui| {
                for (i, (name, _)) in self.attachments.iter().enumerate() {
                    if ui
                        .small_button(format!("{name}  {}", art::icon('\u{e711}')))
                        .on_hover_text("Remove attachment")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                }
            });
            if let Some(i) = remove {
                self.attachments.remove(i);
            }
            text_top += 28.;
        }

        let mut input = child(
            ui,
            Rect::from_min_max(
                pos2(c.left() + 18., text_top),
                pos2(
                    c.right() - 18.,
                    c.bottom() - 40. - model_picker::extra_height(c.width()),
                ),
            ),
            "prompt",
        );
        ScrollArea::vertical().show(&mut input, |ui| {
            let prompt = ui.add(
                TextEdit::multiline(&mut self.draft)
                    .id(Id::unique("home_prompt"))
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(14.5))
                    .text_color(FG)
                    .hint_text(
                        RichText::new(
                            "Ask Devin to build features, fix bugs, or work on your code",
                        )
                        .color(Color32::from_gray(200)),
                    ),
            );
            if self.focus_prompt {
                prompt.request_focus();
                self.focus_prompt = false;
            }
        });

        let y = c.bottom() - 22.;
        let add_r = Rect::from_center_size(pos2(c.left() + 26., y), vec2(26., 26.));
        if hit(ui, add_r, "composer_add")
            .on_hover_text("Attach a file")
            .clicked()
        {
            self.attach_file();
        }
        art::glyph(&p, add_r.center(), '\u{e710}', 13., FG2);

        let slash_r = Rect::from_center_size(pos2(c.left() + 54., y), vec2(26., 26.));
        let slash = hit(ui, slash_r, "composer_skills").on_hover_text("Skills");
        art::slash_box_icon(&p, slash_r.center(), FG2);
        let mut insert_skill = None;
        motion::menu(&slash, 280., |ui| {
            ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                if self.hub.skills.is_empty() {
                    ui.label(RichText::new("No skills found").color(SUB));
                }
                for skill in &self.hub.skills {
                    if ui
                        .button(format!("/{}", skill.name))
                        .on_hover_text(&skill.description)
                        .clicked()
                    {
                        insert_skill = Some(skill.name.clone());
                    }
                }
            });
        });
        if let Some(name) = insert_skill {
            self.draft = format!("/{name} {}", self.draft.trim_start());
        }

        let folder_r = Rect::from_center_size(pos2(c.left() + 82., y), vec2(26., 26.));
        let folder =
            hit(ui, folder_r, "composer_folder").on_hover_text(self.folder.display().to_string());
        art::branch_icon(&p, folder_r.center(), FG2);
        let mut folder_action = None;
        motion::menu(&folder, 260., |ui| {
            ui.label(
                RichText::new(self.folder.display().to_string())
                    .color(SUB)
                    .size(12.),
            );
            ui.separator();
            if ui.button("Choose folder...").clicked() {
                folder_action = Some(None);
            }
            if ui
                .button(if cfg!(windows) {
                    "Worktree, WSL or SSH..."
                } else {
                    "Worktree or SSH..."
                })
                .clicked()
            {
                self.desktop.workspaces.open = true;
            }
            if ui.button("Open in editor").clicked() {
                self.goto_view(View::Editor);
            }
            if !self.prefs.recent_folders.is_empty() {
                ui.separator();
            }
            for f in &self.prefs.recent_folders {
                let name = f
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if ui
                    .selectable_label(*f == self.folder, name)
                    .on_hover_text(f.display().to_string())
                    .clicked()
                {
                    folder_action = Some(Some(f.clone()));
                }
            }
        });
        match folder_action {
            Some(Some(dir)) => self.set_folder(dir),
            Some(None) => self.pick_folder(),
            None => {}
        }

        let mode_value = self.mode_for(self.aicore_mode);
        let mode_list = if self.aicore_mode {
            byom::AicorePrefs::mode_choices()
        } else {
            self.hub.modes.clone()
        };
        let mode_name = mode_list
            .iter()
            .find(|m| m.value == mode_value)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "Code".into());
        let mode_r = model_picker::mode_rect(c, 98., label_w(ui, &mode_name, 140.));
        let mode =
            label_button(ui, mode_r, &mode_name, "composer_mode").on_hover_text("Session mode");
        let mut next_mode = None;
        motion::menu(&mode, 240., |ui| {
            for m in &mode_list {
                if ui
                    .selectable_label(m.value == mode_value, &m.name)
                    .on_hover_text(&m.description)
                    .clicked()
                {
                    next_mode = Some(m.value.clone());
                }
            }
        });
        if let Some(m) = next_mode {
            self.remember_mode(m, self.aicore_mode);
        }

        // Split send button: arrow runs the prompt, chevron picks local / cloud / draft.
        let send = rect(pos2(c.right() - 16. - 56., y - 13.), 56., 26.);
        p.rect_filled(send, 13, Color32::from_gray(204));
        let send_main = rect(send.min, 32., 26.);
        let send_more = Rect::from_min_max(pos2(send.left() + 32., send.top()), send.max);
        let run_tip = if self.aicore_mode {
            "Run with aicore and your model"
        } else if self.cloud_mode {
            "Run in Devin Cloud"
        } else {
            "Run locally"
        };
        let run_tip = format!("{run_tip} ({}Enter)", platform::SHORTCUT);
        let main_resp = ui
            .interact(
                send_main,
                ui.scope_id().with("composer_send"),
                Sense::click(),
            )
            .on_hover_text(run_tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        let more_resp = ui
            .interact(
                send_more,
                ui.scope_id().with("composer_send_more"),
                Sense::click(),
            )
            .on_hover_text("Where to run")
            .on_hover_cursor(CursorIcon::PointingHand);
        let shade = |resp: &Response| {
            Color32::from_black_alpha((motion::hover(ui.ctx(), resp) * 28.) as u8)
        };
        p.rect_filled(
            send_main,
            CornerRadius {
                nw: 13,
                sw: 13,
                ne: 0,
                se: 0,
            },
            shade(&main_resp),
        );
        p.rect_filled(
            send_more,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 13,
                se: 13,
            },
            shade(&more_resp),
        );
        let ink = Color32::from_gray(28);
        art::arrow_up(&p, send_main.center() + vec2(1., 0.), ink);
        p.line_segment(
            [
                pos2(send.left() + 32., send.top() + 6.),
                pos2(send.left() + 32., send.bottom() - 6.),
            ],
            Stroke::new(1., Color32::from_gray(150)),
        );
        art::chevron(&p, send_more.center() + vec2(-1., 0.), vec2(0., 1.), ink);
        let mut save_draft = false;
        motion::menu(&more_resp, 200., |ui| {
            let mut target = None;
            if ui
                .selectable_label(!self.cloud_mode && !self.aicore_mode, "Run locally")
                .clicked()
            {
                target = Some((false, false));
            }
            if ui
                .selectable_label(self.cloud_mode && !self.aicore_mode, "Run in Devin Cloud")
                .clicked()
            {
                target = Some((true, false));
            }
            if ui
                .selectable_label(self.aicore_mode, "Run with aicore (your model)")
                .on_hover_text("Built-in agent core talking to your own model API. Configure it in Settings > Harness.")
                .clicked()
            {
                target = Some((false, true));
            }
            if let Some((cloud, aicore)) = target {
                self.cloud_mode = cloud;
                self.aicore_mode = aicore;
                self.prefs.run_in_cloud = cloud;
                self.prefs.run_with_aicore = aicore;
                self.save_prefs();
            }
            ui.separator();
            if ui.button("Save as draft").clicked() {
                save_draft = true;
            }
        });
        if save_draft {
            self.submit(false);
        } else if main_resp.clicked()
            || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
        {
            self.submit(true);
        }

        let model_value = self.model_for(self.aicore_mode);
        let model_name = if self.aicore_mode {
            model_value.clone()
        } else {
            self.hub
                .acp_models
                .iter()
                .find(|m| m.value == model_value)
                .map(|m| &m.name)
                .or_else(|| {
                    self.catalog
                        .models
                        .iter()
                        .find(|m| m.id == model_value)
                        .map(|m| &m.name)
                })
                .cloned()
                .unwrap_or_else(|| {
                    if model_value.is_empty() {
                        "Default model".into()
                    } else {
                        model_value.clone()
                    }
                })
        };
        let voice_left = self.voice_buttons(ui, send.left() - 6., y);
        let model_w = label_w(ui, &model_name, 168.) + 32.;
        let model_r = model_picker::model_rect(c, mode_r, voice_left, model_w);
        let model = model_picker::button(ui, model_r, "composer_model", &model_value, &model_name);
        let indicator = pos2(model_r.left() - 12., model_r.center().y);
        if self.aicore_mode {
            art::glyph(&p, indicator, '\u{e99a}', 12.5, PURPLE);
        } else if self.cloud_mode {
            art::glyph(&p, indicator, '\u{e774}', 12.5, BLUE);
        }
        let mut next_model = None;
        let mut all_models = false;
        let mut aicore_settings = false;
        motion::menu(&model, 390., |ui| {
            if self.aicore_mode {
                let models = self.prefs.aicore.model_choices();
                next_model = model_picker::choices(ui, &models, &model_value, true);
                ui.separator();
                if ui.button("aicore model settings...").clicked() {
                    aicore_settings = true;
                }
                return;
            }
            let live = &self.hub.acp_models;
            let extra: Vec<_> = self
                .catalog
                .models
                .iter()
                .filter(|m| !live.iter().any(|c| c.value == m.id))
                .take(30)
                .collect();
            ScrollArea::vertical().max_height(340.).show_rows(
                ui,
                54.,
                live.len() + extra.len(),
                |ui, range| {
                    for index in range {
                        let (id, name, family, detail) = if let Some(m) = live.get(index) {
                            (&m.value, &m.name, "", &m.description)
                        } else {
                            let m = extra[index - live.len()];
                            (&m.id, &m.name, m.family.as_str(), &m.pricing)
                        };
                        if model_picker::row(
                            ui,
                            *id == model_value,
                            id,
                            name,
                            family,
                            detail,
                            false,
                        )
                        .clicked()
                        {
                            next_model = Some(id.clone());
                            ui.close();
                        }
                    }
                },
            );
            ui.separator();
            if ui
                .button(format!("All models ({})...", self.catalog.models.len()))
                .clicked()
            {
                all_models = true;
            }
        });
        if let Some(m) = next_model {
            self.remember_model(m, self.aicore_mode);
        }
        if aicore_settings {
            self.open_settings(account::SettingsTab::Harness);
        }
        if all_models {
            self.open_tools(tools_view::ToolsTab::Models);
        }
    }

    /// Glass card with its title; the caller paints the 14px icon at the returned position.
    fn card(&self, ui: &Ui, r: Rect, label: &str) -> Pos2 {
        self.art.panel(ui, r, 10);
        ui.painter().text(
            pos2(r.left() + 34., r.top() + 19.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            FG2,
        );
        pos2(r.left() + 20., r.top() + 19.)
    }

    fn footer(&self, ui: &Ui, r: Rect, s: &str) {
        ui.painter().text(
            pos2(r.left() + 16., r.bottom() - 18.),
            Align2::LEFT_CENTER,
            s,
            FontId::proportional(11.5),
            SUB,
        );
    }

    /// Local Devin sessions per local calendar day they were started.
    fn local_session_days(&self) -> HashMap<NaiveDate, u64> {
        count_days(self.hub.sessions.iter().map(|s| s.created_at.as_str()))
    }

    /// GitHub PRs you authored, per local day they were opened and per day they were merged.
    fn github_pr_days(&self) -> (HashMap<NaiveDate, u64>, HashMap<NaiveDate, u64>) {
        let login = &self.github.login;
        let mine = || {
            self.github
                .prs
                .iter()
                .filter(|pr| !login.is_empty() && pr.author.eq_ignore_ascii_case(login))
        };
        (
            count_days(mine().map(|pr| pr.created_at.as_str())),
            count_days(mine().map(|pr| pr.merged_at.as_str())),
        )
    }

    /// Heatmap of Devin Cloud activity (/personal-analytics/activity) plus local sessions,
    /// colored the way the Devin Activity widget does.
    fn activity_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Activity");
        art::glyph(ui.painter(), icon, '\u{e787}', 12.5, FG2);
        let parse = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
        let cloud_activity = self.cloud.snap.activity.as_ref();
        let cloud_range = cloud_activity.and_then(|a| Some((parse(&a.start)?, parse(&a.end)?)));
        let local_days = self.local_session_days();
        let (opened_days, merged_days) = self.github_pr_days();
        if cloud_range.is_none() && local_days.is_empty() && opened_days.is_empty() {
            let message = if self.cloud.loading || self.hub.loading {
                "Loading activity..."
            } else {
                "No activity yet"
            };
            ui.painter().text(
                pos2(r.left() + 16., r.top() + 48.),
                Align2::LEFT_CENTER,
                message,
                FontId::proportional(13.),
                SUB,
            );
            return;
        }
        // Without cloud data, cover the same 26 weeks Devin asks for, starting on a Monday.
        let (start, end) = cloud_range.unwrap_or_else(|| {
            let today = Local::now().date_naive();
            let back = today - Days::new(25 * 7);
            (
                back - Days::new(back.weekday().num_days_from_monday() as u64),
                today,
            )
        });

        // Each day holds the merged counts and how many of its sessions were local.
        let mut days: HashMap<NaiveDate, (cloud::ActivityDay, u64)> = HashMap::new();
        for day in cloud_activity.into_iter().flat_map(|a| &a.days) {
            if let Some(date) = parse(&day.date) {
                days.entry(date).or_default().0 = day.clone();
            }
        }
        for (date, n) in &local_days {
            let (day, local) = days.entry(*date).or_default();
            day.sessions += n;
            *local += n;
        }
        for (date, n) in &opened_days {
            days.entry(*date).or_default().0.prs_opened += n;
        }
        for (date, n) in &merged_days {
            days.entry(*date).or_default().0.prs_merged += n;
        }
        let score = |d: &cloud::ActivityDay| d.sessions + d.prs_opened + d.prs_merged;
        let busiest = days
            .iter()
            .filter(|(date, _)| (start..=end).contains(*date))
            .map(|(_, (d, _))| score(d))
            .max()
            .unwrap_or(0);

        let day_count = (end - start).num_days().max(0) as usize + 1;
        let (cols, gap) = (day_count.div_ceil(7), 4.);
        let cell = ((r.width() - 32. - gap * (cols - 1) as f32) / cols as f32)
            .min((r.height() - 40. - 36. - gap * 6.) / 7.)
            .floor();
        let grid_w = cell * cols as f32 + gap * (cols - 1) as f32;
        let x0 = r.left() + (r.width() - grid_w) / 2.;
        let y0 = r.top() + 38.;
        let levels = [
            Color32::from_white_alpha(14),
            Color32::from_rgb(33, 52, 87),
            Color32::from_rgb(44, 77, 138),
            Color32::from_rgb(59, 106, 196),
            Color32::from_rgb(91, 142, 255),
        ];
        let mut totals = cloud::ActivityDay::default();
        for i in 0..day_count {
            let date = start + Days::new(i as u64);
            let entry = days.get(&date);
            let value = entry.map(|(d, _)| score(d)).unwrap_or(0);
            let level = if value == 0 || busiest == 0 {
                0
            } else {
                (1 + 3 * (value - 1) / busiest.saturating_sub(1).max(1)).min(4) as usize
            };
            let (col, row_i) = (i / 7, i % 7);
            // Columns light up left to right when the screen opens.
            let t = self.reveal(ui, 0.15 + col as f32 * 0.015);
            let cell_r = Rect::from_center_size(
                pos2(
                    x0 + col as f32 * (cell + gap) + cell / 2.,
                    y0 + row_i as f32 * (cell + gap) + cell / 2.,
                ),
                vec2(cell, cell) * (0.6 + 0.4 * t),
            );
            ui.painter()
                .rect_filled(cell_r, 2, levels[level].gamma_multiply(t));
            let label = date.format("%b %-d");
            let tip = match entry {
                Some((d, local)) if value > 0 => {
                    let local_note = if *local > 0 {
                        format!(" ({local} local)")
                    } else {
                        String::new()
                    };
                    format!(
                        "{label}: {}{local_note}, {}, {}, {}",
                        count_label(d.sessions, "session", "sessions"),
                        count_label(d.prs_opened, "PR opened", "PRs opened"),
                        count_label(d.prs_merged, "PR merged", "PRs merged"),
                        count_label(d.lines, "line changed", "lines changed")
                    )
                }
                _ => format!("{label}: No activity"),
            };
            if ui.rect_contains_pointer(cell_r) {
                ui.interact(cell_r, ui.scope_id().with(("heat", i)), Sense::hover())
                    .on_hover_text(tip);
            }
            if let Some((d, _)) = entry {
                totals.sessions += d.sessions;
                totals.prs_merged += d.prs_merged;
                totals.lines += d.lines;
            }
        }

        self.footer(
            ui,
            r,
            &format!(
                "{} · {} · {}",
                count_label(totals.sessions, "session", "sessions"),
                count_label(totals.prs_merged, "PR merged", "PRs merged"),
                count_label(totals.lines, "line", "lines")
            ),
        );
        let range = if start.year() == end.year() {
            format!("{} – {}", start.format("%b"), end.format("%b"))
        } else {
            format!("{} – {}", start.format("%b %Y"), end.format("%b %Y"))
        };
        ui.painter().text(
            pos2(r.right() - 16., r.bottom() - 18.),
            Align2::RIGHT_CENTER,
            range,
            FontId::proportional(11.5),
            SUB,
        );
    }

    fn recent_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Recent sessions");
        art::glyph(ui.painter(), icon, '\u{e81c}', 12.5, FG2);
        let entries = self.entries();
        let fits = ((r.height() - 34. - 22.) / 42.).floor().max(1.) as usize;
        let shown = fits.min(3);
        let mut list = child(
            ui,
            Rect::from_min_max(
                pos2(r.left() + 6., r.top() + 32.),
                pos2(r.right() - 6., r.bottom() - 24.),
            ),
            "recent_card",
        );
        let mut open = None;
        for e in entries.iter().take(shown) {
            let active = self.selected.as_ref() == Some(&e.sel);
            if row(&mut list, e, active, 42.) {
                open = Some(e.clone());
            }
        }
        if entries.is_empty() {
            list.label(
                RichText::new(if self.hub.loading || self.cloud.loading {
                    "Syncing sessions..."
                } else {
                    "No sessions yet"
                })
                .color(SUB),
            );
        }
        if entries.len() > shown {
            let more = format!("{} more", entries.len() - shown);
            let more_r = rect(
                pos2(r.left() + 10., r.bottom() - 28.),
                text_width(ui, &more, FontId::proportional(11.5)) + 12.,
                20.,
            );
            if hit(ui, more_r, "recent_more")
                .on_hover_text("Show all sessions")
                .clicked()
            {
                self.sidebar = true;
            }
            self.footer(ui, r, &more);
        }
        if let Some(e) = open {
            self.open_entry(e);
        }
    }

    /// This billing cycle's spend from /personal-analytics/usage-limit, like the Devin Usage widget.
    fn usage_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Usage");
        art::gauge_icon(ui.painter(), icon, FG2);
        let b = &self.cloud.snap.billing;
        // The number counts up as the card appears.
        let t = self.reveal(ui, 0.3);
        let amount = |v: f64| {
            let shown = v * t as f64;
            if b.cycle_in_dollars {
                format!("${shown:.2}")
            } else {
                format!("{shown:.2}")
            }
        };
        let (value, sub) = match b.cycle_used {
            None if self.cloud.loading => ("Syncing...".to_string(), "Devin Cloud".to_string()),
            None => ("No usage this cycle".to_string(), String::new()),
            Some(used) => {
                let value = match (b.cycle_limit, b.cycle_in_dollars) {
                    (Some(limit), true) => format!("{} of {}", amount(used), amount(limit)),
                    (Some(limit), false) => format!("{} of {} ACUs", amount(used), amount(limit)),
                    (None, true) => amount(used),
                    (None, false) => format!("{} ACUs", amount(used)),
                };
                let sub = if b.cycle_resets.is_empty() {
                    String::new()
                } else {
                    format!("Resets {}", b.cycle_resets)
                };
                (value, sub)
            }
        };
        let center_y = r.center().y + 6.;
        text_fit_font(
            ui,
            pos2(r.left() + 16., center_y - 15.),
            &value,
            FontId::proportional(21.),
            FG,
            r.width() - 28.,
        );
        if let (Some(used), Some(limit)) = (b.cycle_used, b.cycle_limit.filter(|l| *l > 0.)) {
            let track = rect(pos2(r.left() + 16., center_y + 14.), r.width() - 32., 4.);
            ui.painter()
                .rect_filled(track, 2, Color32::from_white_alpha(18));
            let fill = track.width() * (used / limit).clamp(0., 1.) as f32 * t;
            ui.painter().rect_filled(rect(track.min, fill, 4.), 2, BLUE);
        }
        text_fit(
            ui,
            pos2(r.left() + 16., center_y + 24.),
            &sub,
            12.,
            SUB,
            r.width() - 28.,
        );
        let detail = format!(
            "{} · daily quota {} · {} flex credits",
            if b.plan_name.is_empty() {
                "Devin"
            } else {
                &b.plan_name
            },
            b.daily_quota_pct
                .map(|v| format!("{v}% left"))
                .unwrap_or_else(|| "unknown".into()),
            b.available_flex_credits
        );
        if ui
            .interact(r, ui.scope_id().with("usage_card"), Sense::click())
            .on_hover_text(detail)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            self.open_tools(tools_view::ToolsTab::Account);
        }
    }

    fn pr_lines(&self) -> Vec<PrLine> {
        let state_color = |state: &str| match state {
            "MERGED" => PURPLE,
            "CLOSED" => RED,
            "DRAFT" => Color32::from_gray(140),
            _ => GREEN,
        };
        // Devin Cloud PRs and GitHub PRs (yours plus your local repos'), newest activity first.
        let mut seen = std::collections::HashSet::new();
        let mut prs: Vec<&cloud::CloudPr> = self
            .cloud
            .snap
            .prs
            .iter()
            .chain(&self.github.prs)
            .filter(|pr| seen.insert(pr.url.as_str()))
            .collect();
        prs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        if !prs.is_empty() {
            return prs
                .into_iter()
                .map(|pr| PrLine {
                    title: pr.title.clone(),
                    sub: format!(
                        "{} • {}",
                        cloud::format_relative_time(&pr.updated_at),
                        if pr.author.is_empty() {
                            &pr.repo
                        } else {
                            &pr.author
                        }
                    ),
                    hover: format!(
                        "{} #{} · {}\n{}",
                        pr.repo,
                        pr.number,
                        pr.state.to_lowercase(),
                        pr.title
                    ),
                    color: state_color(&pr.state),
                    status: None,
                    url: Some(pr.url.clone()).filter(|u| !u.is_empty()),
                    diff: None,
                })
                .collect();
        }
        self.git
            .info
            .changed
            .iter()
            .map(|f| PrLine {
                title: f.path.clone(),
                sub: format!("{} • uncommitted change", self.git.info.branch),
                hover: format!("Show diff for {}", f.path),
                color: match f.status.as_str() {
                    "M" => Color32::from_rgb(230, 180, 70),
                    "D" => RED,
                    _ => GREEN,
                },
                status: Some(f.status.clone()),
                url: None,
                diff: Some(f.path.clone()),
            })
            .collect()
    }

    fn prs_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Pull requests");
        art::pr_icon(ui.painter(), icon, FG2);
        let lines = self.pr_lines();
        let fits = ((r.height() - 34. - 22.) / 42.).floor().max(1.) as usize;
        let shown = fits.min(3);
        let mut open_url = None;
        let mut open_diff = None;
        for (i, line) in lines.iter().take(shown).enumerate() {
            let line_r = rect(
                pos2(r.left() + 8., r.top() + 32. + i as f32 * 42.),
                r.width() - 16.,
                41.,
            );
            let resp = ui
                .interact(line_r, ui.scope_id().with(("pr_line", i)), Sense::click())
                .on_hover_text(&line.hover)
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(line_r, 7, motion::hover_fill(ui.ctx(), &resp, 11));
            let icon_c = pos2(line_r.left() + 14., line_r.top() + 12.);
            match &line.status {
                Some(status) => {
                    ui.painter().text(
                        icon_c,
                        Align2::CENTER_CENTER,
                        status,
                        FontId::monospace(12.),
                        line.color,
                    );
                }
                None => art::pr_icon(ui.painter(), icon_c, line.color),
            }
            text_fit(
                ui,
                line_r.min + vec2(30., 3.),
                &line.title,
                13.5,
                FG,
                line_r.width() - 40.,
            );
            text_fit(
                ui,
                line_r.min + vec2(30., 22.),
                &line.sub,
                12.,
                SUB,
                line_r.width() - 40.,
            );
            if resp.clicked() {
                open_url = line.url.clone();
                open_diff = line.diff.clone();
            }
        }
        if lines.is_empty() {
            let message = if self.github.loading {
                "Loading pull requests..."
            } else if !self.github.error.is_empty() {
                &self.github.error
            } else {
                "No pull requests yet"
            };
            text_fit(
                ui,
                pos2(r.left() + 16., r.top() + 40.),
                message,
                13.,
                SUB,
                r.width() - 28.,
            );
        }
        if lines.len() > shown {
            self.footer(ui, r, &format!("{} more", lines.len() - shown));
        }
        if let Some(url) = open_url {
            cloud::open_url(&url);
        }
        if let Some(rel) = open_diff {
            self.editor.show_diff(&self.folder, &rel);
            self.goto_view(View::Editor);
        }
    }

    /// Sessions and merged PRs for the current billing cycle: Devin Cloud stats from
    /// /personal-analytics/pr-stats plus local sessions, with the change from the previous cycle.
    fn month_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "This month");
        art::glyph(ui.painter(), icon, '\u{e8bd}', 12.5, FG2);
        // Local sessions use Devin's billing cycle, or the calendar month when it is unknown.
        let (start, end) = self.cloud.snap.billing.cycle_window.unwrap_or_else(|| {
            let today = Local::now().date_naive();
            let first = today.with_day(1).unwrap_or(today);
            (first, first + Months::new(1))
        });
        let previous_start = start - (end - start);
        let local_days = self.local_session_days();
        let (_, merged_days) = self.github_pr_days();
        let between = |days: &HashMap<NaiveDate, u64>, from: NaiveDate, to: NaiveDate| -> i64 {
            days.iter()
                .filter(|(date, _)| (from..to).contains(*date))
                .map(|(_, n)| *n as i64)
                .sum()
        };
        let (local_now, local_before) = (
            between(&local_days, start, end),
            between(&local_days, previous_start, start),
        );
        let (github_now, github_before) = (
            between(&merged_days, start, end),
            between(&merged_days, previous_start, start),
        );

        let cycles = &self.cloud.snap.pr_cycles;
        let current = cycles.last();
        let previous = cycles.len().checked_sub(2).map(|i| &cycles[i]);
        if current.is_none() && local_now + local_before + github_now + github_before == 0 {
            let message = if self.cloud.loading {
                "Loading stats..."
            } else {
                "No stats for this month yet"
            };
            text_fit(
                ui,
                pos2(r.left() + 16., r.top() + 40.),
                message,
                13.,
                SUB,
                r.width() - 28.,
            );
            return;
        }
        let sessions = current.map_or(0, |c| c.sessions_created) + local_now;
        let sessions_before = previous.map_or(0, |p| p.sessions_created) + local_before;
        let merged = current.map_or(0, |c| c.merged) + github_now;
        let merged_before = previous.map_or(0, |p| p.merged) + github_before;
        let blocks = [
            ("Sessions", sessions, Some(sessions - sessions_before), BLUE),
            ("PRs merged", merged, Some(merged - merged_before), PURPLE),
        ];
        let t = self.reveal(ui, 0.35);
        let step = (r.height() - 38.) / 2.;
        for (i, (label, value, delta, color)) in blocks.into_iter().enumerate() {
            let top = r.top() + 38. + i as f32 * step;
            ui.painter().text(
                pos2(r.left() + 16., top + 6.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.),
                SUB,
            );
            let value_text = ((value as f32 * t).round() as i64).to_string();
            let value_pos = pos2(r.left() + 16., top + 28.);
            ui.painter().text(
                value_pos,
                Align2::LEFT_CENTER,
                &value_text,
                semi(20.),
                color,
            );
            if let Some(delta) = delta.filter(|d| *d != 0) {
                let offset = text_width(ui, &value_text, semi(20.)) + 7.;
                ui.painter().text(
                    value_pos + vec2(offset, 2.),
                    Align2::LEFT_CENTER,
                    if delta > 0 {
                        format!("+{delta}")
                    } else {
                        delta.to_string()
                    },
                    FontId::monospace(11.),
                    (if delta > 0 { GREEN } else { RED }).gamma_multiply(t),
                );
            }
        }
    }
}

/// Number of timestamps per local calendar day; empty or unparsable timestamps are skipped.
fn count_days<'a>(timestamps: impl Iterator<Item = &'a str>) -> HashMap<NaiveDate, u64> {
    let mut days = HashMap::new();
    for t in timestamps.filter_map(cloud::parse_time) {
        *days
            .entry(t.with_timezone(&Local).date_naive())
            .or_insert(0) += 1;
    }
    days
}
