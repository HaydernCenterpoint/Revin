use super::*;
use chrono::{Datelike, Days, Local, Months, NaiveDate};
use std::collections::HashMap;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct LocalUsage {
    days: std::collections::BTreeMap<String, DayCounts>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DayCounts {
    pub models: HashMap<String, u64>,
    pub languages: HashMap<String, u64>,
}

impl LocalUsage {
    pub fn today(&mut self) -> &mut DayCounts {
        let today = Local::now().date_naive();
        let start = (today - Days::new(29)).to_string();
        self.days.retain(|date, _| date >= &start);
        self.days.entry(today.to_string()).or_default()
    }

    fn totals(&self, start: NaiveDate) -> DayCounts {
        let mut counts = DayCounts::default();
        let end = start + Days::new(29);
        for (_, day) in self.days.range(start.to_string()..=end.to_string()) {
            for (name, n) in &day.models {
                *counts.models.entry(name.clone()).or_default() += n;
            }
            for (name, n) in &day.languages {
                *counts.languages.entry(name.clone()).or_default() += n;
            }
        }
        counts
    }
}

fn usage_breakdown(ui: &mut Ui, title: &str, counts: &HashMap<String, u64>, empty: &str) {
    ui.set_width(ui.available_width());
    ui.set_min_height(178.);
    ui.label(RichText::new(title).size(13.).color(theme::fg2()));
    let total: u64 = counts.values().sum();
    if total == 0 {
        ui.add_space(32.);
        ui.label(RichText::new(empty).color(theme::sub()));
        return;
    }
    let mut rows: Vec<_> = counts.iter().collect();
    rows.sort_by_key(|(name, n)| (std::cmp::Reverse(**n), *name));
    ScrollArea::vertical()
        .id_salt(title)
        .max_height(130.)
        .show(ui, |ui| {
            for (name, n) in rows {
                let (row, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                let label = n.to_string();
                let font = FontId::proportional(13.);
                let width = text_width(ui, &label, font.clone());
                text_fit(
                    ui,
                    row.min,
                    name,
                    13.,
                    theme::fg(),
                    row.width() - width - 8.,
                );
                ui.painter()
                    .text(row.right_top(), Align2::RIGHT_TOP, label, font, theme::fg());
                let mut bar = rect(row.min + vec2(0., 22.), row.width(), 5.);
                ui.painter().rect_filled(bar, 2, theme::border());
                let fraction = *n as f32 / total as f32;
                bar.set_width(bar.width() * fraction);
                ui.painter().rect_filled(bar, 2, theme::primary());
                response.on_hover_text(format!("{name} · {:.1}%", fraction * 100.));
            }
        });
}

const GAP: f32 = 16.;

/// Work and activity share a top edge. Empty sections take no space.
struct HomeGrid {
    width: f32,
    height: f32,
    recent: Rect,
    changes: Rect,
    activity: Rect,
    month: Rect,
    usage: Rect,
}

impl HomeGrid {
    fn new(
        available: f32,
        recent: f32,
        changes: f32,
        activity: f32,
        month: f32,
        usage: f32,
    ) -> Self {
        let margin = if available < 544. { 20. } else { 32. };
        let width = (available - 2. * margin).clamp(0., 700.);
        let split = width >= 620. && recent + changes > 0. && activity + month + usage > 0.;
        let work_w = if split { (width - GAP) * 0.55 } else { width };
        let mut work = pos2(0., 0.);
        let recent = Self::section(&mut work, work_w, recent);
        let changes = Self::section(&mut work, work_w, changes);
        let mut stats = if split { pos2(work_w + GAP, 0.) } else { work };
        let stats_w = width - stats.x;
        let activity = Self::section(&mut stats, stats_w, activity);
        let month = Self::section(&mut stats, stats_w, month);
        let usage = Self::section(&mut stats, stats_w, usage);
        Self {
            width,
            height: (work.y.max(stats.y) - GAP).max(0.),
            recent,
            changes,
            activity,
            month,
            usage,
        }
    }

    fn section(origin: &mut Pos2, width: f32, height: f32) -> Rect {
        let area = rect(*origin, width, height);
        if height > 0. {
            origin.y += height + GAP;
        }
        area
    }
}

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
        let entries = self.entries();
        let lines = self.pr_lines();
        let syncing = self.hub.loading || self.cloud.loading;
        let has_activity = self.cloud.snap.activity.is_some()
            || !self.hub.sessions.is_empty()
            || !self.github.login.is_empty()
                && self
                    .github
                    .prs
                    .iter()
                    .any(|pr| pr.author.eq_ignore_ascii_case(&self.github.login));
        let has_usage = self.cloud.snap.billing.cycle_used.is_some() || self.cloud.loading;
        let list_height = |len: usize, show_status: bool| {
            if len > 0 {
                48. + 44. * len.min(3) as f32
            } else if show_status {
                76.
            } else {
                0.
            }
        };
        let grid = HomeGrid::new(
            area.width(),
            list_height(entries.len(), syncing),
            list_height(
                lines.len(),
                self.github.loading || !self.github.error.is_empty(),
            ),
            if has_activity || syncing { 162. } else { 0. },
            if has_activity || !self.cloud.snap.pr_cycles.is_empty() {
                98.
            } else {
                0.
            },
            if has_usage { 112. } else { 0. },
        );
        let comp_h = model_picker::extra_height(grid.width)
            + if theme::desktop() {
                Composer::new(grid.width, true).height(
                    ui,
                    grid.width,
                    &self.draft,
                    !self.attachments.is_empty(),
                    0.,
                )
            } else if self.attachments.is_empty() {
                136.
            } else {
                164.
            };
        let org_picker = self.cloud_mode && !self.aicore_mode && self.cloud.snap.orgs.len() > 1;
        let actions_h = if org_picker { 36. } else { 0. };
        let block_h = 52. + comp_h + actions_h + 60. + grid.height;
        let top_margin = ((area.height() - comp_h) * 0.5 - 52.)
            .min(area.height() - block_h - 20.)
            .max(16.);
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
                        content.center().x - grid.width / 2.,
                        content.top() + top_margin + 52.,
                    ),
                    grid.width,
                    comp_h,
                );
                self.home_header(ui, composer);
                self.composer(ui, composer);
                if org_picker {
                    self.home_org(ui, composer);
                }
                self.home_actions(ui, composer.translate(vec2(0., actions_h)), has_usage);

                let offset = vec2(composer.left(), composer.bottom() + actions_h + 60.);
                if grid.recent.is_positive() {
                    self.recent_card(ui, grid.recent.translate(offset), &entries);
                }
                if grid.changes.is_positive() {
                    self.prs_card(ui, grid.changes.translate(offset), &lines);
                }
                if grid.activity.is_positive() {
                    self.activity_card(ui, grid.activity.translate(offset));
                }
                if grid.month.is_positive() {
                    self.month_card(ui, grid.month.translate(offset));
                }
                if grid.usage.is_positive() {
                    self.usage_card(ui, grid.usage.translate(offset));
                }
            });
    }

    fn home_header(&self, ui: &Ui, composer: Rect) {
        let y = composer.top() - 32.;
        let p = ui.painter();
        art::devin_logo_sized(p, pos2(composer.left() + 11., y), 22., theme::primary());
        let draft = matches!(self.selected, Some(Selection::Draft(_)));
        p.text(
            pos2(composer.left() + 30., y),
            Align2::LEFT_CENTER,
            if draft { "Draft" } else { "New session" },
            semi(20.),
            theme::fg(),
        );
        if composer.width() > 340. {
            p.text(
                pos2(composer.right() - 2., y),
                Align2::RIGHT_CENTER,
                format!("{}Enter to run", platform::SHORTCUT),
                FontId::proportional(13.),
                theme::sub(),
            );
        }
    }

    fn home_org(&mut self, ui: &mut Ui, composer: Rect) {
        let button = rect(
            pos2(composer.left(), composer.bottom() + 6.),
            composer.width(),
            28.,
        );
        let org = label_button(ui, button, &self.cloud.snap.billing.org_name, "home_org");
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

    fn home_actions(&mut self, ui: &mut Ui, composer: Rect, has_usage: bool) {
        let y = composer.bottom() + 24.;
        let mut x = composer.left();
        let mut action = |icon, label: &str, tip: &str| {
            let icons_only = composer.width() < 300.;
            let width = if icons_only {
                30.
            } else {
                text_width(ui, label, FontId::proportional(13.)) + 36.
            };
            let r = rect(pos2(x, y - 15.), width, 30.);
            x += width + 4.;
            let response = hit(ui, r, label).on_hover_text(tip);
            let color = if response.hovered() {
                theme::fg()
            } else {
                theme::fg2()
            };
            art::glyph_resp(ui, pos2(r.left() + 14., y), icon, 13., color, &response);
            if icons_only {
                return response.clicked();
            }
            ui.painter().text(
                pos2(r.left() + 28., y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.),
                color,
            );
            response.clicked()
        };
        if action('\u{e8b7}', "Open folder", "Change working folder") {
            self.pick_folder();
        }
        let tip = format!("Command palette ({}K)", platform::SHORTCUT);
        if action('\u{e756}', "Commands", &tip) {
            self.open_command_palette();
        }
        if !has_usage && action('\u{e77b}', "Usage", "View account usage") {
            self.open_tools(tools_view::ToolsTab::Account);
        }
    }

    /// Eased progress of something that starts animating `delay` seconds after the screen opened.
    fn reveal(&self, ui: &Ui, delay: f32) -> f32 {
        let now = ui.input(|i| i.time);
        motion::progress(ui.ctx(), now - self.screen_since - delay as f64, 0.45)
    }

    pub(crate) fn composer(&mut self, ui: &mut Ui, c: Rect) {
        self.composer_box(ui, c, false);
    }

    pub(crate) fn composer_box(&mut self, ui: &mut Ui, c: Rect, flat: bool) {
        let layout = Composer::new(c.width(), true);
        let radius = if theme::desktop() {
            layout.radius
        } else if flat {
            10
        } else {
            8
        };
        composer_frame(ui, c, radius);
        let p = ui.painter().clone();
        self.prompt_field(ui, c, true, 0., radius, false);
        let y = model_picker::toolbar_y(c);

        let mode_value = self.mode_for(self.aicore_mode);
        let mode_list = if self.aicore_mode {
            byom::AicorePrefs::mode_choices()
        } else {
            self.hub.config.mode.choices.clone()
        };
        let active_mode = mode_list
            .iter()
            .find(|m| m.value == mode_value)
            .cloned()
            .unwrap_or_else(|| agent::ConfigChoice {
                value: mode_value.clone(),
                name: "Code".into(),
                description: String::new(),
                icon: "code".into(),
            });
        let mode_r = model_picker::mode_rect(
            c,
            70.,
            model_picker::mode_button_width(ui, &active_mode.name),
        );
        let mode = model_picker::mode_button(ui, mode_r, "composer_mode", &active_mode);
        let mut next_mode = model_picker::show_mode_menu(&mode, &mode_list, &mode_value);
        if next_mode.is_none()
            && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab))
        {
            next_mode = model_picker::cycle_mode(&mode_list, &mode_value);
        }
        if let Some(m) = next_mode {
            self.remember_mode(m, self.aicore_mode);
        }

        // Split send button: arrow runs the prompt, chevron picks local / cloud / draft.
        let send = layout.send(c);
        let run_tip = if self.aicore_mode {
            "Run with aicore and your model"
        } else if self.cloud_mode {
            "Run in Devin Cloud"
        } else {
            "Run locally"
        };
        let run_tip = format!("{run_tip} ({}Enter)", platform::SHORTCUT);
        let (main_resp, more_resp) =
            model_picker::send_split_button(ui, send, "composer_send", false, &run_tip);
        let target = self.send_target();
        let send_action = model_picker::show_home_send_menu(
            &more_resp,
            !self.draft.trim().is_empty() || !self.attachments.is_empty(),
            !self.attachments.is_empty(),
            target,
            &mut self.desktop.cloud_platform,
        );
        let bg_shortcut = ui.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter)
        });
        let run_shortcut = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        match send_action {
            Some(model_picker::HomeSendAction::StartBackground) => self.submit_background(),
            Some(model_picker::HomeSendAction::SaveDraft) => self.submit(false),
            Some(model_picker::HomeSendAction::CloudSettings) => {
                self.open_settings(account::SettingsTab::Directory);
            }
            Some(model_picker::HomeSendAction::Target(next)) => {
                self.set_send_target(next);
            }
            None => {
                if bg_shortcut {
                    self.submit_background();
                } else if main_resp.clicked() || run_shortcut {
                    self.submit(true);
                }
            }
        }

        let model_value = self.model_for(self.aicore_mode);
        let thought_value = self.thought_for();
        let speed_value = self.speed_for();
        let voice_left = self.voice_buttons(ui, send.left() - 6., y);
        let aicore_models = if self.aicore_mode {
            self.prefs.aicore.model_choices()
        } else {
            Vec::new()
        };
        let active_models: &[agent::ConfigChoice] = if self.aicore_mode {
            &aicore_models
        } else {
            &self.hub.config.model.choices
        };
        let model_name = model_picker::button_label(
            active_models,
            &model_value,
            &thought_value,
            &speed_value,
            self.aicore_mode,
        );
        let model_w = label_w(ui, &model_name, 200.) + 32.;
        let model_r = model_picker::model_rect(c, mode_r, voice_left, model_w);
        let model = model_picker::button(ui, model_r, "composer_model", &model_value, &model_name);
        let indicator = pos2(model_r.left() - 12., model_r.center().y);
        if self.aicore_mode {
            art::glyph(&p, indicator, '\u{e99a}', 12.5, theme::accent());
        } else if self.cloud_mode {
            art::glyph(&p, indicator, '\u{e774}', 12.5, theme::primary());
        }

        let folder_action = if flat {
            None
        } else {
            let folder_limit = if model_picker::extra_height(c.width()) > 0. {
                voice_left
            } else {
                model_r.left() - if self.aicore_mode || self.cloud_mode { 22. } else { 4. }
            };
            let folder_w =
                model_picker::folder_button_width(ui, &model_picker::folder_name(&self.folder));
            let (folder_r, folder_icon_only) =
                model_picker::folder_rect(c, mode_r, folder_limit, folder_w);
            let folder = model_picker::folder_button(
                ui,
                folder_r,
                "composer_folder",
                &self.folder,
                &self.git.info.branch,
                folder_icon_only,
            );
            model_picker::show_folder_menu(&folder, &self.folder, &self.prefs.recent_folders)
        };
        let outcome = model_picker::show_menu(
            &model,
            &mut self.model_picker_state,
            active_models,
            (target == model_picker::SendTarget::Cloud).then_some(&self.hub.config.model.groups),
            &self.catalog.models,
            &self.prefs.pinned_models,
            &self.prefs.recent_models,
            &model_value,
            &self.hub.config.model.current,
            &self.hub.config.thought.choices,
            &thought_value,
            &self.hub.config.speed.choices,
            &speed_value,
            self.aicore_mode,
        );
        if let Some(m) = outcome.model {
            self.remember_model(m, self.aicore_mode);
        }
        if let Some(t) = outcome.thought {
            self.remember_thought(t);
        }
        if let Some(s) = outcome.speed {
            self.remember_speed(s);
        }
        if let Some(pin) = outcome.toggle_pin {
            self.toggle_pin_model(pin);
        }
        if outcome.manage && self.aicore_mode {
            self.open_settings(account::SettingsTab::Harness);
        } else if outcome.manage {
            self.open_tools(tools_view::ToolsTab::Models);
        }
        self.apply_folder_action(folder_action);
    }

    pub(super) fn apply_folder_action(
        &mut self,
        folder_action: Option<model_picker::FolderAction>,
    ) {
        match folder_action {
            Some(model_picker::FolderAction::Select(dir)) => self.set_folder(dir),
            Some(model_picker::FolderAction::Pick) => self.pick_folder(),
            Some(model_picker::FolderAction::Workspaces) => self.desktop.workspaces.open = true,
            Some(model_picker::FolderAction::OpenEditor) => self.goto_view(View::Editor),
            None => {}
        }
    }

    /// Draw a section and return the icon center aligned with its title.
    fn card(&self, ui: &Ui, r: Rect, label: &str) -> Pos2 {
        self.art.panel(ui, r, 12);
        ui.painter().text(
            pos2(r.left() + 40., r.top() + 21.),
            Align2::LEFT_CENTER,
            label,
            semi(15.),
            theme::fg(),
        );
        pos2(r.left() + 22., r.top() + 21.)
    }

    fn footer(&self, ui: &Ui, r: Rect, s: &str) {
        text_fit(
            ui,
            pos2(r.left() + 16., r.bottom() - 26.),
            s,
            12.,
            theme::sub(),
            r.width() - 32.,
        );
    }

    /// Local Devin sessions per local calendar day they were started.
    fn local_session_days(&self) -> HashMap<NaiveDate, u64> {
        count_days(self.hub.sessions.iter().map(|s| s.created_at.as_str()))
    }

    pub(super) fn local_usage(&self, ui: &mut Ui) {
        let start = Local::now().date_naive() - Days::new(29);
        let usage = self.prefs.local_usage.totals(start);
        ui.label(RichText::new("Local usage").font(semi(15.)));
        ui.label(
            RichText::new("Your activity on this device over the last 30 days").color(theme::fg2()),
        );
        ui.add_space(6.);
        let columns = if ui.available_width() >= 760. { 3 } else { 1 };
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(16., 12.);
            ui.columns(columns, |cols| {
                let frame = card_frame().inner_margin(16).fill(theme::desktop_card());
                frame.show(&mut cols[0], |ui| {
                    usage_breakdown(
                        ui,
                        "Local model usage",
                        &usage.models,
                        "No completed local turns",
                    );
                });
                frame.show(&mut cols[1 % columns], |ui| {
                    usage_breakdown(
                        ui,
                        "Tab acceptances by language",
                        &usage.languages,
                        "No accepted completions",
                    );
                });
                frame.show(&mut cols[2 % columns], |ui| self.session_chart(ui, start));
            });
        });
    }

    fn session_chart(&self, ui: &mut Ui, start: NaiveDate) {
        let days = self.local_session_days();
        let counts = (0..30)
            .map(|i| {
                let date = start + Days::new(i);
                (date, days.get(&date).copied().unwrap_or_default())
            })
            .collect::<Vec<_>>();
        let max = counts.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1);
        let total: u64 = counts.iter().map(|(_, n)| *n).sum();
        ui.set_width(ui.available_width());
        ui.set_min_height(178.);
        ui.label(
            RichText::new("Local sessions")
                .size(13.)
                .color(theme::fg2()),
        );
        ui.label(RichText::new(format!("{total} sessions")).size(17.));
        let (chart, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 110.), Sense::hover());
        let step = chart.width() / counts.len() as f32;
        for (i, (date, count)) in counts.iter().enumerate() {
            let left = chart.left() + i as f32 * step;
            let height = chart.height() * *count as f32 / max as f32;
            let bar = rect(
                pos2(left, chart.bottom() - height.max(1.)),
                (step - 3.).max(1.),
                height.max(1.),
            );
            let fill = if *count == 0 {
                theme::border()
            } else {
                theme::primary()
            };
            ui.painter().rect_filled(bar, 2, fill);
            if let Some(pos) = response.hover_pos()
                && (left..left + step).contains(&pos.x)
            {
                response
                    .clone()
                    .on_hover_text(format!("{date} · {count} sessions"));
            }
        }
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
    pub(super) fn activity_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Activity");
        art::glyph(ui.painter(), icon, '\u{e787}', 12.5, theme::fg2());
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
                theme::sub(),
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
        let cols = day_count.div_ceil(7);
        let gap = ((r.width() - 32.) / cols as f32 * 0.28).min(4.);
        let cell = ((r.width() - 32. - gap * (cols - 1) as f32) / cols as f32)
            .min((r.height() - 40. - 36. - gap * 6.) / 7.)
            .floor();
        let grid_w = cell * cols as f32 + gap * (cols - 1) as f32;
        let x0 = r.left() + (r.width() - grid_w) / 2.;
        let y0 = r.center().y - (7. * cell + 6. * gap) / 2. + 2.;
        let levels = [
            theme::tint(if theme::is_light() { 22 } else { 14 }),
            theme::accent().lerp_to_gamma(theme::surface(), 0.55),
            theme::accent(),
            theme::accent().lerp_to_gamma(theme::primary(), 0.55),
            theme::primary(),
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
            pos2(r.right() - 16., r.top() + 21.),
            Align2::RIGHT_CENTER,
            range,
            FontId::proportional(11.5),
            theme::sub(),
        );
    }

    fn recent_card(&mut self, ui: &mut Ui, r: Rect, entries: &[Entry]) {
        let icon = self.card(ui, r, "Recent sessions");
        art::glyph(ui.painter(), icon, '\u{e81c}', 12.5, theme::fg2());
        let shown = 3;
        let mut list = child(
            ui,
            Rect::from_min_max(r.min + vec2(6., 40.), r.max - vec2(6., 4.)),
            "recent_card",
        );
        list.spacing_mut().item_spacing.y = 0.;
        let mut open = None;
        for e in entries.iter().take(shown) {
            let active = self.selected.as_ref() == Some(&e.sel);
            if row(&mut list, e, active, 44.) {
                open = Some(e.clone());
            }
        }
        if entries.is_empty() {
            self.footer(ui, r, "Syncing sessions…");
        }
        if entries.len() > shown {
            let more = if r.width() < 280. {
                "All".into()
            } else {
                format!("View all ({})", entries.len())
            };
            let width = text_width(ui, &more, FontId::proportional(12.5)) + 16.;
            let more_r = rect(pos2(r.right() - width - 8., r.top() + 7.), width, 28.);
            if hit(ui, more_r, "recent_more").clicked() {
                self.search.clear();
                if self.prefs.desktop.board.has_filters() {
                    self.prefs.desktop.board.clear_filters();
                    self.save_prefs();
                }
                self.show_panel(rail::SidePanel::Sessions);
                self.goto_view(View::Board);
            }
            ui.painter().text(
                more_r.center(),
                Align2::CENTER_CENTER,
                more,
                FontId::proportional(12.5),
                theme::fg2(),
            );
        }
        if let Some(e) = open {
            self.open_entry(e);
        }
    }

    /// This billing cycle's spend from /personal-analytics/usage-limit, like the Devin Usage widget.
    pub(super) fn usage_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Usage");
        art::gauge_icon(ui.painter(), icon, theme::fg2());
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
        let center_y = r.center().y;
        text_fit_font(
            ui,
            pos2(r.left() + 16., center_y - 15.),
            &value,
            semi(18.),
            theme::fg(),
            r.width() - 28.,
        );
        if let (Some(used), Some(limit)) = (b.cycle_used, b.cycle_limit.filter(|l| *l > 0.)) {
            let track = rect(pos2(r.left() + 16., center_y + 14.), r.width() - 32., 4.);
            ui.painter()
                .rect_filled(track, 2, theme::tint(18));
            let fill = track.width() * (used / limit).clamp(0., 1.) as f32 * t;
            ui.painter().rect_filled(rect(track.min, fill, 4.), 2, theme::primary());
        }
        text_fit(
            ui,
            pos2(r.left() + 16., center_y + 24.),
            &sub,
            12.,
            theme::sub(),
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
            "MERGED" => theme::accent(),
            "CLOSED" => theme::red(),
            "DRAFT" => Color32::from_gray(140),
            _ => theme::green(),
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
                    "D" => theme::red(),
                    _ => theme::green(),
                },
                status: Some(f.status.clone()),
                url: None,
                diff: Some(f.path.clone()),
            })
            .collect()
    }

    fn prs_card(&mut self, ui: &mut Ui, r: Rect, lines: &[PrLine]) {
        let changes = lines.first().is_some_and(|line| line.diff.is_some());
        let title = if changes {
            "Local changes"
        } else {
            "Pull requests"
        };
        let icon = self.card(ui, r, title);
        if changes {
            art::branch_icon(ui.painter(), icon, theme::fg2());
        } else {
            art::pr_icon(ui.painter(), icon, theme::fg2());
        }
        let shown = 3;
        let mut open_url = None;
        let mut open_diff = None;
        for (i, line) in lines.iter().take(shown).enumerate() {
            let line_r = rect(
                pos2(r.left() + 8., r.top() + 40. + i as f32 * 44.),
                r.width() - 16.,
                41.,
            );
            let resp = ui
                .interact(line_r, ui.scope_id().with(("pr_line", i)), Sense::click())
                .on_hover_text(&line.hover)
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(line_r, 7, motion::hover_fill(ui.ctx(), &resp, 11));
            focus_outline(ui.painter(), line_r, 7, &resp);
            let icon_c = pos2(line_r.left() + 14., line_r.center().y - 9.);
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
            centered_label(
                ui,
                icon_c + vec2(16., 0.),
                &line.title,
                FontId::proportional(14.),
                theme::fg(),
                line_r.width() - 40.,
            );
            centered_label(
                ui,
                icon_c + vec2(16., 19.),
                &line.sub,
                FontId::proportional(12.),
                theme::sub(),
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
                theme::sub(),
                r.width() - 28.,
            );
        }
        if lines.len() > shown {
            ui.painter().text(
                pos2(r.right() - 16., r.top() + 21.),
                Align2::RIGHT_CENTER,
                format!("{} more", lines.len() - shown),
                FontId::proportional(12.),
                theme::sub(),
            );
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
        art::glyph(ui.painter(), icon, '\u{e8bd}', 12.5, theme::fg2());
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
                theme::sub(),
                r.width() - 28.,
            );
            return;
        }
        let sessions = current.map_or(0, |c| c.sessions_created) + local_now;
        let sessions_before = previous.map_or(0, |p| p.sessions_created) + local_before;
        let merged = current.map_or(0, |c| c.merged) + github_now;
        let merged_before = previous.map_or(0, |p| p.merged) + github_before;
        let blocks = [
            ("Sessions", sessions, Some(sessions - sessions_before), theme::primary()),
            ("PRs merged", merged, Some(merged - merged_before), theme::accent()),
        ];
        let t = self.reveal(ui, 0.35);
        let step = (r.width() - 32.) / 2.;
        for (i, (label, value, delta, color)) in blocks.into_iter().enumerate() {
            let top = r.top() + 42.;
            let left = r.left() + 16. + i as f32 * step;
            ui.painter().text(
                pos2(left, top + 6.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.),
                theme::sub(),
            );
            let value_text = ((value as f32 * t).round() as i64).to_string();
            let value_pos = pos2(left, top + 28.);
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
                    (if delta > 0 { theme::green() } else { theme::red() }).gamma_multiply(t),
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

#[test]
fn dashboard_sections_collapse_and_reflow_without_overlap() {
    for available in [435., 543., 544., 684., 900., 1400.] {
        let grid = HomeGrid::new(available, 180., 92., 162., 98., 112.);
        let sections = [
            grid.recent,
            grid.changes,
            grid.activity,
            grid.month,
            grid.usage,
        ];
        for (i, area) in sections.iter().enumerate() {
            assert!(area.left() >= 0. && area.right() <= grid.width);
            assert!(area.bottom() <= grid.height);
            assert!(sections[..i].iter().all(|other| !area.intersects(*other)));
        }
        assert_eq!(grid.recent.top() == grid.activity.top(), available >= 684.);
        let single = HomeGrid::new(available, 92., 0., 0., 0., 0.);
        assert_eq!(single.height, 92.);
        assert_eq!(single.recent.width(), single.width);
        assert_eq!(HomeGrid::new(available, 0., 0., 0., 0., 0.).height, 0.);
    }
}

#[test]
fn usage_is_limited_to_the_last_thirty_local_days() {
    let mut usage = LocalUsage::default();
    let start = NaiveDate::from_ymd_opt(2026, 11, 22).unwrap();
    for offset in [0, 1, 29, 30] {
        let day = usage
            .days
            .entry((start + Days::new(offset)).to_string())
            .or_default();
        day.models.insert("Example".into(), 2);
        day.languages.insert("Rust".into(), 3);
    }
    let saved = serde_json::to_vec(&usage).unwrap();
    let restored: LocalUsage = serde_json::from_slice(&saved).unwrap();
    let totals = restored.totals(start);
    assert_eq!(totals.models["Example"], 6);
    assert_eq!(totals.languages["Rust"], 9);
}
