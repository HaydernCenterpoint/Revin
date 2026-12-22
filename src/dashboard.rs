use super::*;
use appearance::HomeBlock;
use chrono::{Datelike, Days, Local, Months, NaiveDate, Weekday};
use std::collections::{HashMap, HashSet};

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
    month: Rect,
    usage: Rect,
}

impl HomeGrid {
    fn new(
        available: f32,
        recent: f32,
        changes: f32,
        month: f32,
        usage: f32,
    ) -> Self {
        let margin = if available < 544. { 20. } else { 32. };
        let width = (available - 2. * margin).clamp(0., 700.);
        let split = width >= 620. && recent + changes > 0. && month + usage > 0.;
        let work_w = if split { (width - GAP) * 0.55 } else { width };
        let mut work = pos2(0., 0.);
        let recent = Self::section(&mut work, work_w, recent);
        let changes = Self::section(&mut work, work_w, changes);
        let mut stats = if split { pos2(work_w + GAP, 0.) } else { work };
        let stats_w = width - stats.x;
        let month = Self::section(&mut stats, stats_w, month);
        let usage = Self::section(&mut stats, stats_w, usage);
        Self {
            width,
            height: (work.y.max(stats.y) - GAP).max(0.),
            recent,
            changes,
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
        let mut entries = self.entries();
        let agents = self.agent_lines(&entries);
        if agents.len() <= harness::MAX_AGENTS {
            // The Agents card already lists these.
            entries.retain(|e| !matches!(e.status, board::Status::Running | board::Status::Review));
        }
        let agents_h = Self::agents_height(&agents);
        let agents_block = if agents_h > 0. { agents_h + 16. } else { 0. };
        let lines = self.pr_lines();
        let syncing = self.hub.loading || self.cloud.loading;
        let has_activity = self.cloud.snap.activity.is_some()
            || !self.hub.sessions.is_empty()
            || self.github.activity.is_some()
            || self.github.activity_loading
            || !self.github.activity_error.is_empty()
            || self.prefs.desktop.activity_source == desktop::ActivitySource::Github
            || !self.github.login.is_empty()
                && self
                    .github
                    .prs
                    .iter()
                    .any(|pr| pr.author.eq_ignore_ascii_case(&self.github.login));
        self.desktop.tokens.refresh(ui.ctx());
        let has_usage = self.cloud.snap.billing.cycle_used.is_some()
            || self.cloud.loading
            || !self.desktop.tokens.is_empty();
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
            if has_activity || !self.cloud.snap.pr_cycles.is_empty() {
                98.
            } else {
                0.
            },
            if has_usage { self.usage_height() } else { 0. },
        );
        let look = self.prefs.desktop.look.clone();
        let activity_h = if (has_activity || syncing) && look.shows(HomeBlock::Activity) {
            self.activity_card_height(grid.width)
        } else {
            0.
        };
        let activity_block = if activity_h > 0. {
            activity_h + 16.
        } else {
            0.
        };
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
        let home_bots: Vec<cloud::Bot> = self
            .cloud
            .snap
            .bots
            .iter()
            .filter(|b| !b.archived && !b.hidden)
            .take(((grid.width + 12.) / 168.).floor().clamp(1., 3.) as usize)
            .cloned()
            .collect();
        let home_bots = if look.shows(HomeBlock::Bots) { home_bots } else { Vec::new() };
        let bots_extra = if home_bots.is_empty() { 0. } else { harness::BOTS_H + 16. };
        let block_h = activity_block
            + 52.
            + comp_h
            + harness::TRAY_H
            + 22.
            + agents_block
            + bots_extra
            + if look.shows(HomeBlock::Cards) { grid.height } else { 0. };
        let prompt_h = 52. + comp_h + harness::TRAY_H + 22. + agents_block;
        let cards_h = if grid.height > 0. { grid.height + 16. } else { 0. };
        let block_top = look.stack(|block| match block {
            HomeBlock::Activity => activity_block,
            HomeBlock::Prompt => prompt_h,
            HomeBlock::Bots => bots_extra,
            HomeBlock::Cards if look.shows(block) => cards_h,
            HomeBlock::Cards => 0.,
        });
        let top_margin = if activity_h > 0. {
            ((area.height() - block_h) * 0.35).clamp(16., 40.)
        } else {
            ((area.height() - comp_h) * 0.5 - 52.)
                .min(area.height() - block_h - 20.)
                .max(16.)
        };
        let mut dashboard = child(ui, area, "dashboard");
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut dashboard, |ui| {
                let (content, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), top_margin + block_h + 36.),
                    Sense::hover(),
                );
                let col_left = content.center().x - grid.width / 2.;
                let composer = rect(
                    pos2(
                        col_left,
                        content.top() + top_margin + block_top(HomeBlock::Prompt) + 52.,
                    ),
                    grid.width,
                    comp_h,
                );
                self.home_header(ui, composer);
                self.composer_tray(ui, composer);
                self.composer(ui, composer);
                if theme::winter() {
                    winter::settle(ui, composer, 14.);
                }
                // Between the title and the Cloud and Local switch.
                let crew = &self.prefs.desktop.look.mascots;
                let mood = if self.background.iter().any(|tab| tab.chat.waiting) {
                    mascot::Mood::Busy
                } else {
                    mascot::Mood::Calm
                };
                let (left, right) = (composer.left() + 110., composer.right() - 140.);
                mascot::show(ui, "home", left, right, composer.top(), mood, crew);
                let agents_top = composer.bottom() + harness::TRAY_H + 22.;
                if agents_h > 0. {
                    let r = rect(pos2(col_left, agents_top), grid.width, agents_h);
                    self.agents_card(ui, r, agents);
                }
                let top = |block| content.top() + top_margin + block_top(block);
                let activity_top = top(HomeBlock::Activity);
                if activity_h > 0. {
                    let activity = rect(pos2(col_left, activity_top), grid.width, activity_h);
                    self.activity_card(ui, activity);
                }
                let bots_top = top(HomeBlock::Bots);
                if !home_bots.is_empty() {
                    let r = rect(pos2(col_left, bots_top), grid.width, harness::BOTS_H);
                    motion::card_enter(ui, Id::unique("home_bots_enter"), 0.03, r, |ui, r| {
                        self.home_bots(ui, r, &home_bots);
                    });
                }
                if !look.shows(HomeBlock::Cards) {
                    return;
                }
                let grid_top = top(HomeBlock::Cards);
                let offset = vec2(col_left, grid_top);
                if grid.recent.is_positive() {
                    let r = grid.recent.translate(offset);
                    motion::card_enter(ui, Id::unique("home_recent_enter"), 0.06, r, |ui, r| {
                        self.recent_card(ui, r, &entries);
                    });
                }
                if grid.changes.is_positive() {
                    let r = grid.changes.translate(offset);
                    motion::card_enter(ui, Id::unique("home_prs_enter"), 0.09, r, |ui, r| {
                        self.prs_card(ui, r, &lines);
                    });
                }
                if grid.month.is_positive() {
                    let r = grid.month.translate(offset);
                    motion::card_enter(ui, Id::unique("home_month_enter"), 0.12, r, |ui, r| {
                        self.month_card(ui, r);
                    });
                }
                if grid.usage.is_positive() {
                    let r = grid.usage.translate(offset);
                    motion::card_enter(ui, Id::unique("home_usage_enter"), 0.15, r, |ui, r| {
                        self.usage_card(ui, r);
                    });
                }
            });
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
        let enter_send = self.prompt_field(ui, c, true, 0., radius, false);
        let y = model_picker::toolbar_y(c);

        let target = self.send_target();
        let mode_value = self.mode_for(target);
        let mode_list = match target {
            SendTarget::Aicore => byom::AicorePrefs::mode_choices(),
            SendTarget::Cloud => self.prefs.cloud.modes.clone(),
            SendTarget::Local => self.hub.config.mode.choices.clone(),
        };
        let active_mode = mode_list
            .iter()
            .find(|m| m.value == mode_value)
            .cloned()
            .or_else(|| (target == SendTarget::Cloud).then(|| mode_list.first().cloned()).flatten())
            .unwrap_or_else(|| {
                let (name, icon) = if target == SendTarget::Cloud {
                    ("Agent", "bot")
                } else {
                    ("Code", "code")
                };
                agent::ConfigChoice {
                    value: mode_value.clone(),
                    name: name.into(),
                    description: String::new(),
                    icon: icon.into(),
                }
            });
        let mode_r = model_picker::mode_rect(
            c,
            70.,
            model_picker::mode_button_width(ui, &active_mode.name),
        );
        // Other agents have their own modes and models, which appear once a session is open.
        let own_choices = self.third_party_agent();
        let mut next_mode = if own_choices {
            None
        } else {
            let mode = model_picker::mode_button(ui, mode_r, "composer_mode", &active_mode);
            model_picker::show_mode_menu(&mode, &mode_list, &mode_value)
        };
        if next_mode.is_none()
            && !own_choices
            && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab))
        {
            next_mode = model_picker::cycle_mode(&mode_list, &mode_value);
        }
        if let Some(m) = next_mode {
            self.remember_mode(m, target);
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
        let run_tip = format!("{run_tip} (Enter)");
        let ready = !self.draft.trim().is_empty() || !self.attachments.is_empty();
        let (main_resp, more_resp) =
            model_picker::send_split_button(ui, send, "composer_send", false, ready, &run_tip);
        let clicked = main_resp.clicked();
        let send_action = model_picker::show_home_send_menu(
            &more_resp,
            !self.draft.trim().is_empty() || !self.attachments.is_empty(),
            !self.attachments.is_empty(),
        );
        let bg_shortcut = ui.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter)
        });
        let run_shortcut = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        match send_action {
            Some(model_picker::HomeSendAction::StartBackground) => self.submit_background(),
            Some(model_picker::HomeSendAction::SaveDraft) => self.submit(false),
            None => {
                if bg_shortcut {
                    self.submit_background();
                } else if clicked || run_shortcut || enter_send {
                    self.submit(true);
                }
            }
        }

        let model_value = self.model_for(target);
        // Effort and speed are part of a cloud model's name.
        let cloud = target == SendTarget::Cloud;
        let thought_value = if cloud { String::new() } else { self.thought_for() };
        let speed_value = if cloud { String::new() } else { self.speed_for() };
        let voice_left = self.voice_buttons(ui, send.left() - 6., y);
        if own_choices {
            return;
        }
        let aicore_models = if self.aicore_mode {
            self.prefs.aicore.model_choices()
        } else {
            Vec::new()
        };
        let active_models: &[agent::ConfigChoice] = if self.aicore_mode {
            &aicore_models
        } else if cloud {
            // Devin lists these only in new Cloud sessions. The CLI knows the same models.
            if self.prefs.cloud.models.is_empty() {
                &self.hub.config.model.choices
            } else {
                &self.prefs.cloud.models
            }
        } else {
            &self.hub.config.model.choices
        };
        let model_name = if cloud && model_value.is_empty() {
            "Automatic".to_owned()
        } else {
            model_picker::button_label(
                active_models,
                &model_value,
                &thought_value,
                &speed_value,
                self.aicore_mode,
            )
        };
        let model_w = label_w(ui, &model_name, 200.) + 32.;
        let model_r = model_picker::model_rect(c, mode_r, voice_left, model_w);
        let model = model_picker::button(ui, model_r, "composer_model", &model_value, &model_name);
        let outcome = model_picker::show_menu(
            &model,
            &mut self.model_picker_state,
            active_models,
            cloud.then_some(if self.prefs.cloud.models.is_empty() {
                &self.hub.config.model.groups
            } else {
                &self.prefs.cloud.groups
            }),
            &self.catalog.models,
            &self.prefs.pinned_models,
            &self.prefs.recent_models,
            &model_value,
            &self.hub.config.model.current,
            if cloud { &[] } else { &self.hub.config.thought.choices },
            &thought_value,
            if cloud { &[] } else { &self.hub.config.speed.choices },
            &speed_value,
            self.aicore_mode,
        );
        if let Some(m) = outcome.model {
            self.remember_model(m, target);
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
    pub(super) fn card(&self, ui: &Ui, r: Rect, label: &str) -> Pos2 {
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

    pub(super) fn activity_card_height(&self, width: f32) -> f32 {
        let wide = width >= 480.;
        let base = if wide { 232. } else { 176. };
        let panel = if !self.desktop.activity_panel || self.github.login.is_empty() {
            0.
        } else if wide {
            78.
        } else {
            90.
        };
        base + panel
    }

    /// Structured PR events per local day for Devin-mode hover details.
    fn pr_events_by_day(
        &self,
        login_filter: Option<&str>,
    ) -> HashMap<NaiveDate, Vec<github::GithubEventItem>> {
        let mut map: HashMap<NaiveDate, Vec<github::GithubEventItem>> = HashMap::new();
        let mut seen = HashSet::new();
        let all = self
            .cloud
            .snap
            .prs
            .iter()
            .map(|pr| (pr, false))
            .chain(self.github.prs.iter().map(|pr| (pr, true)));
        for (pr, filter_author) in all {
            if !pr.url.is_empty() && !seen.insert(pr.url.as_str()) {
                continue;
            }
            if filter_author
                && let Some(login) = login_filter
                && !login.is_empty()
                && !pr.author.eq_ignore_ascii_case(login)
            {
                continue;
            }
            let repo = pr.repo.rsplit('/').next().unwrap_or(&pr.repo).to_owned();
            let title = format!("#{} {}", pr.number, pr.title);
            if let Some(dt) = cloud::parse_time(&pr.created_at) {
                let local = dt.with_timezone(&Local);
                let list = map.entry(local.date_naive()).or_default();
                let item = github::GithubEventItem {
                    kind: "OPENED".to_owned(),
                    repo: repo.clone(),
                    title: title.clone(),
                    time: local.format("%-I:%M %p").to_string(),
                    ..Default::default()
                };
                if !list
                    .iter()
                    .any(|e| e.kind == item.kind && e.repo == item.repo && e.title == item.title)
                {
                    list.push(item);
                }
            }
            if let Some(dt) = cloud::parse_time(&pr.merged_at) {
                let local = dt.with_timezone(&Local);
                let list = map.entry(local.date_naive()).or_default();
                let item = github::GithubEventItem {
                    kind: "MERGED".to_owned(),
                    repo,
                    title,
                    time: local.format("%-I:%M %p").to_string(),
                    ..Default::default()
                };
                if !list
                    .iter()
                    .any(|e| e.kind == item.kind && e.repo == item.repo && e.title == item.title)
                {
                    list.push(item);
                }
            }
        }
        map
    }

    /// Local CLI sessions grouped by start day with their local start time.
    fn local_session_items_by_day(&self) -> HashMap<NaiveDate, Vec<(String, String)>> {
        let mut map: HashMap<NaiveDate, Vec<(String, String)>> = HashMap::new();
        for s in &self.hub.sessions {
            if let Some(dt) = cloud::parse_time(&s.created_at) {
                let local = dt.with_timezone(&Local);
                map.entry(local.date_naive())
                    .or_default()
                    .push((local.format("%-I:%M %p").to_string(), s.title.clone()));
            }
        }
        map
    }

    /// Interactive Activity heatmap supporting Devin activity and per-day GitHub contributions.
    pub(super) fn activity_card(&mut self, ui: &mut Ui, r: Rect) {
        use desktop::ActivitySource;
        let icon = self.card(ui, r, "Activity");
        art::glyph(ui.painter(), icon, '\u{e787}', 12.5, theme::fg2());
        let wide = r.width() >= 480.;
        let source = self.prefs.desktop.activity_source;

        // Header controls: source toggle (Devin | GitHub) and loader/account panel trigger.
        let github_connected = !self.github.login.is_empty();
        if !github_connected {
            self.desktop.activity_panel = false;
        }
        let seg_w = 114.;
        let github_label = format!("@{}", self.github.login);
        let panel_btn_w = if !github_connected {
            0.
        } else if wide {
            let max_w = (r.width() - 14. - seg_w - 8. - 110.).max(64.);
            (text_width(ui, &github_label, FontId::proportional(11.5)) + 36.).min(max_w)
        } else {
            28.
        };
        let panel_btn_r = rect(
            pos2(r.right() - 14. - panel_btn_w, r.top() + 9.),
            panel_btn_w,
            24.,
        );
        let seg_right = if github_connected {
            panel_btn_r.left() - 8.
        } else {
            r.right() - 14.
        };
        let seg_r = rect(pos2(seg_right - seg_w, r.top() + 9.), seg_w, 24.);

        // Segmented source pill: Devin | GitHub.
        ui.painter().rect_filled(seg_r, 7, theme::surface_alt());
        ui.painter().rect_stroke(
            seg_r,
            7,
            Stroke::new(1., theme::border_subtle()),
            StrokeKind::Inside,
        );
        let mut next_source = None;
        let segments = [
            (
                ActivitySource::Devin,
                "Devin",
                "act_src_devin",
                2.,
                52.,
                "Show Devin sessions, PRs, and local activity",
            ),
            (
                ActivitySource::Github,
                "GitHub",
                "act_src_github",
                54.,
                58.,
                "Show your daily GitHub contributions, commits, and PRs",
            ),
        ]
        .map(|(choice, label, salt, x_off, w, tip)| {
            let btn_r = rect(pos2(seg_r.left() + x_off, seg_r.top() + 2.), w, 20.);
            let resp = ui
                .interact(btn_r, ui.scope_id().with(salt), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip);
            if resp.clicked() && source != choice {
                next_source = Some(choice);
            }
            (choice, label, btn_r, resp)
        });
        if let Some(choice) = next_source {
            self.prefs.desktop.activity_source = choice;
            self.save_prefs();
            if choice == ActivitySource::Github
                && self.github.activity.is_none()
                && !self.github.activity_loading
            {
                self.refresh_github_activity();
            }
            ui.ctx().request_repaint();
        }
        let source = self.prefs.desktop.activity_source;
        let slide_t = ui.ctx().animate_bool_with_time_and_easing(
            ui.scope_id().with("act_src_slide"),
            source == ActivitySource::Github,
            0.22,
            emath::easing::cubic_out,
        );
        for (choice, _, btn_r, resp) in &segments {
            if *choice != source {
                ui.painter()
                    .rect_filled(*btn_r, 5, motion::hover_fill(ui.ctx(), resp, 10));
            }
        }
        let pill_r = rect(
            pos2(seg_r.left() + 2. + 52. * slide_t, seg_r.top() + 2.),
            52. + 6. * slide_t,
            20.,
        );
        ui.painter().rect_filled(pill_r, 5, theme::surface());
        ui.painter().rect_stroke(
            pill_r,
            5,
            Stroke::new(1., theme::border_subtle()),
            StrokeKind::Inside,
        );
        for (choice, label, btn_r, resp) in &segments {
            let active = *choice == source;
            let active_t = if *choice == ActivitySource::Github {
                slide_t
            } else {
                1. - slide_t
            };
            ui.painter().text(
                btn_r.center(),
                Align2::CENTER_CENTER,
                *label,
                if active {
                    semi(11.5)
                } else {
                    FontId::proportional(11.5)
                },
                theme::fg2().lerp_to_gamma(theme::fg(), active_t),
            );
            focus_outline(ui.painter(), *btn_r, 5, resp);
        }

        // Loader / GitHub switcher panel toggle button (shown only when logged into GitHub).
        if github_connected {
            let panel_resp = hit(ui, panel_btn_r, "act_panel_btn")
                .on_hover_text("Open GitHub activity loader and account switcher");
            let panel_fill = if self.desktop.activity_panel {
                theme::primary().gamma_multiply(if theme::is_light() { 0.14 } else { 0.22 })
            } else if panel_resp.hovered() {
                theme::tint(14)
            } else {
                theme::surface_alt()
            };
            ui.painter().rect_filled(panel_btn_r, 7, panel_fill);
            ui.painter().rect_stroke(
                panel_btn_r,
                7,
                Stroke::new(
                    1.,
                    if self.desktop.activity_panel {
                        theme::primary().gamma_multiply(0.45)
                    } else {
                        theme::border_subtle()
                    },
                ),
                StrokeKind::Inside,
            );
            let icon_x = panel_btn_r.left() + if wide { 14. } else { panel_btn_w * 0.5 };
            if self.github.activity_loading {
                let spin_r = Rect::from_center_size(pos2(icon_x, panel_btn_r.center().y), vec2(12., 12.));
                let mut sp = child(ui, spin_r, "act_hdr_spin");
                sp.add(Spinner::new().size(11.));
            } else {
                art::icon_resp(
                    ui,
                    pos2(icon_x, panel_btn_r.center().y),
                    snapicon::Icon::Sliders,
                    12.,
                    if self.desktop.activity_panel {
                        theme::primary()
                    } else {
                        theme::fg2()
                    },
                    &panel_resp,
                );
            }
            if wide {
                centered_label(
                    ui,
                    pos2(panel_btn_r.left() + 24., panel_btn_r.center().y),
                    &github_label,
                    FontId::proportional(11.5),
                    if self.desktop.activity_panel {
                        theme::primary()
                    } else {
                        theme::fg2()
                    },
                    (panel_btn_w - 32.).max(10.),
                );
            }
            if panel_resp.clicked() {
                self.desktop.activity_panel = !self.desktop.activity_panel;
                if self.desktop.activity_panel {
                    self.desktop.github_user_draft =
                        self.prefs.desktop.github_activity_user.clone();
                }
            }
        }

        // Inline loader & GitHub account switcher panel.
        let mut grid_top = r.top() + 42.;
        if self.desktop.activity_panel {
            let panel_h = if wide { 68. } else { 80. };
            let panel_r = rect(pos2(r.left() + 14., r.top() + 40.), r.width() - 28., panel_h);
            ui.painter().rect_filled(panel_r, 8, theme::surface_alt());
            ui.painter().rect_stroke(
                panel_r,
                8,
                Stroke::new(1., theme::border_subtle()),
                StrokeKind::Inside,
            );
            let mut panel = child(ui, panel_r.shrink2(vec2(10., 6.)), "activity_loader_panel");
            panel.spacing_mut().item_spacing = vec2(6., 5.);
            let mut trigger_load: Option<String> = None;
            let mut trigger_refresh = false;
            panel.horizontal(|ui| {
                if self.github.activity_loading {
                    ui.add(Spinner::new().size(12.));
                    let who = if !self.github.activity_target.is_empty() {
                        format!("@{}", self.github.activity_target)
                    } else if !self.github.login.is_empty() {
                        format!("@{}", self.github.login)
                    } else {
                        "your account".to_owned()
                    };
                    ui.label(
                        RichText::new(format!("Loading GitHub daily activity for {who}…"))
                            .size(12.)
                            .color(theme::fg2()),
                    );
                } else if !self.github.activity_error.is_empty() {
                    let (dot, _) = ui.allocate_exact_size(vec2(8., 14.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, theme::amber());
                    ui.add(
                        Label::new(
                            RichText::new(short(&self.github.activity_error, 64))
                                .size(12.)
                                .color(theme::amber()),
                        )
                        .truncate(),
                    );
                    if ui.small_button("Retry").clicked() {
                        trigger_refresh = true;
                    }
                } else if let Some(act) = &self.github.activity {
                    let (dot, _) = ui.allocate_exact_size(vec2(8., 14.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, theme::green());
                    ui.label(
                        RichText::new(format!("GitHub @{}", act.login))
                            .font(semi(12.))
                            .color(theme::fg()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "· {} · {}",
                            count_label(act.total_contributions, "contribution", "contributions"),
                            count_label(act.total_commits, "commit", "commits"),
                        ))
                        .size(11.5)
                        .color(theme::sub()),
                    );
                } else {
                    ui.label(
                        RichText::new("Load your GitHub account or enter any GitHub username")
                            .size(12.)
                            .color(theme::sub()),
                    );
                }
            });
            panel.horizontal(|ui| {
                let reserve = if self.prefs.desktop.github_activity_user.is_empty() {
                    130.
                } else {
                    196.
                };
                let input_w = (ui.available_width() - reserve).max(110.);
                let resp = ui.add(
                    TextEdit::singleline(&mut self.desktop.github_user_draft)
                        .desired_width(input_w)
                        .hint_text("GitHub username (blank = your own)"),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.small_button("Load").clicked() || enter {
                    trigger_load = Some(self.desktop.github_user_draft.clone());
                }
                if !self.prefs.desktop.github_activity_user.is_empty()
                    && ui.small_button("My GitHub").clicked()
                {
                    self.desktop.github_user_draft.clear();
                    trigger_load = Some(String::new());
                }
                if ui.small_button("Refresh").clicked() {
                    trigger_refresh = true;
                }
            });
            if let Some(raw) = trigger_load {
                let cleaned = raw.trim().trim_start_matches('@').trim().to_owned();
                self.prefs.desktop.github_activity_user = cleaned;
                self.prefs.desktop.activity_source = ActivitySource::Github;
                self.save_prefs();
                self.refresh_github_activity();
            } else if trigger_refresh {
                self.refresh_github_activity();
                if self.prefs.desktop.activity_source == ActivitySource::Devin {
                    self.cloud.refresh(self.ctx.clone());
                }
            }
            grid_top = panel_r.bottom() + 8.;
        }

        let source = self.prefs.desktop.activity_source;
        let parse = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
        let grid_bottom = r.bottom() - 32.;

        enum DayDetail {
            Devin {
                day: cloud::ActivityDay,
                local: u64,
                events: Vec<github::GithubEventItem>,
                sessions: Vec<(String, String)>,
            },
            Github(github::GithubDayActivity),
        }

        let (start, end, day_levels, day_details, levels, footer_text, range_prefix): (
            NaiveDate,
            NaiveDate,
            HashMap<NaiveDate, usize>,
            HashMap<NaiveDate, DayDetail>,
            [Color32; 5],
            String,
            Option<String>,
        ) = if source == ActivitySource::Github {
            let gh_levels = if theme::is_light() {
                [
                    theme::tint(22),
                    Color32::from_rgb(155, 233, 168),
                    Color32::from_rgb(64, 196, 99),
                    Color32::from_rgb(48, 161, 78),
                    Color32::from_rgb(33, 110, 57),
                ]
            } else {
                [
                    theme::tint(14),
                    Color32::from_rgb(14, 68, 41),
                    Color32::from_rgb(0, 109, 50),
                    Color32::from_rgb(38, 166, 65),
                    Color32::from_rgb(57, 211, 83),
                ]
            };
            let Some(gh) = self.github.activity.clone() else {
                if !self.github.activity_loading && self.github.activity_error.is_empty() {
                    self.refresh_github_activity();
                }
                let mid_r = Rect::from_min_max(
                    pos2(r.left() + 16., grid_top),
                    pos2(r.right() - 16., grid_bottom),
                );
                let mut mid = child(ui, mid_r, "gh_act_state");
                mid.multiply_opacity(motion::appear(
                    ui.ctx(),
                    ui.scope_id().with("gh_act_state_in"),
                    0.22,
                ));
                mid.vertical_centered(|ui| {
                    ui.add_space(((mid_r.height() - 48.) * 0.45).max(8.));
                    if self.github.activity_loading {
                        ui.add(Spinner::new().size(20.));
                        ui.add_space(6.);
                        ui.label(
                            RichText::new("Loading your GitHub activity…")
                                .size(13.)
                                .color(theme::sub()),
                        );
                    } else if !self.github.activity_error.is_empty() {
                        ui.label(
                            RichText::new(&self.github.activity_error)
                                .size(12.5)
                                .color(theme::amber()),
                        );
                        ui.add_space(6.);
                        if ui.button("Retry GitHub load").clicked() {
                            self.refresh_github_activity();
                        }
                    }
                });
                return;
            };
            let today = Local::now().date_naive();
            let start = parse(&gh.start).unwrap_or(today - Days::new(182));
            let end = parse(&gh.end).unwrap_or(today);
            let mut merged_days = gh.days.clone();
            if !self.github.login.is_empty() && gh.login.eq_ignore_ascii_case(&self.github.login) {
                for pr in &self.github.prs {
                    if !pr.author.eq_ignore_ascii_case(&gh.login) {
                        continue;
                    }
                    let repo = pr.repo.rsplit('/').next().unwrap_or(&pr.repo);
                    let tag = format!("#{} {} — {}", pr.number, repo, pr.title);
                    if let Some(dt) = cloud::parse_time(&pr.created_at) {
                        let local = dt.with_timezone(&Local);
                        let d = local.date_naive();
                        if (start..=end).contains(&d) {
                            let entry = merged_days.entry(d).or_default();
                            let note = format!("Opened {tag}");
                            if !entry.pr_notes.contains(&note) {
                                entry.prs_opened += 1;
                                entry.pr_notes.push(note);
                            }
                            let ev = github::GithubEventItem {
                                kind: "OPENED".to_owned(),
                                repo: repo.to_owned(),
                                title: format!("#{} {}", pr.number, pr.title),
                                time: local.format("%-I:%M %p").to_string(),
                                ..Default::default()
                            };
                            if !entry.events.iter().any(|e| {
                                e.kind == ev.kind && e.repo == ev.repo && e.title == ev.title
                            }) {
                                entry.events.push(ev);
                            }
                        }
                    }
                    if let Some(dt) = cloud::parse_time(&pr.merged_at) {
                        let local = dt.with_timezone(&Local);
                        let d = local.date_naive();
                        if (start..=end).contains(&d) {
                            let entry = merged_days.entry(d).or_default();
                            let note = format!("Merged {tag}");
                            if !entry.pr_notes.contains(&note) {
                                entry.prs_merged += 1;
                                entry.pr_notes.push(note);
                            }
                            let ev = github::GithubEventItem {
                                kind: "MERGED".to_owned(),
                                repo: repo.to_owned(),
                                title: format!("#{} {}", pr.number, pr.title),
                                time: local.format("%-I:%M %p").to_string(),
                                ..Default::default()
                            };
                            if !entry.events.iter().any(|e| {
                                e.kind == ev.kind && e.repo == ev.repo && e.title == ev.title
                            }) {
                                entry.events.push(ev);
                            }
                        }
                    }
                }
            }
            let mut lvl_map = HashMap::new();
            let mut det_map = HashMap::new();
            let mut total_merged = 0u64;
            for (date, day) in merged_days {
                if (start..=end).contains(&date) {
                    total_merged += day.prs_merged;
                }
                lvl_map.insert(date, (day.level as usize).min(4));
                det_map.insert(date, DayDetail::Github(day));
            }
            let mut footer = format!(
                "{} · {} · {} · {}",
                count_label(gh.total_contributions, "contribution", "contributions"),
                count_label(gh.total_commits, "commit", "commits"),
                count_label(gh.total_prs_opened, "PR", "PRs"),
                count_label(total_merged.max(gh.total_prs_merged), "PR merged", "PRs merged"),
            );
            if gh.total_reviews > 0 {
                footer.push_str(&format!(
                    " · {}",
                    count_label(gh.total_reviews, "review", "reviews")
                ));
            }
            if gh.total_issues > 0 {
                footer.push_str(&format!(
                    " · {}",
                    count_label(gh.total_issues, "issue", "issues")
                ));
            }
            if gh.total_repos_created > 0 {
                footer.push_str(&format!(
                    " · {}",
                    count_label(gh.total_repos_created, "repo", "repos")
                ));
            }
            (
                start,
                end,
                lvl_map,
                det_map,
                gh_levels,
                footer,
                (!gh.login.is_empty()).then(|| format!("@{}", gh.login)),
            )
        } else {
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
                    pos2(r.left() + 16., grid_top + 18.),
                    Align2::LEFT_CENTER,
                    message,
                    FontId::proportional(13.),
                    theme::sub().gamma_multiply(motion::appear(
                        ui.ctx(),
                        ui.scope_id().with("devin_act_empty_in"),
                        0.22,
                    )),
                );
                return;
            }
            let (start, end) = cloud_range.unwrap_or_else(|| {
                let today = Local::now().date_naive();
                let back = today - Days::new(25 * 7);
                (
                    back - Days::new(back.weekday().num_days_from_monday() as u64),
                    today,
                )
            });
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
            let pr_events = self.pr_events_by_day(
                (!self.github.login.is_empty()).then_some(self.github.login.as_str()),
            );
            let local_sessions = self.local_session_items_by_day();
            let score = |d: &cloud::ActivityDay| d.sessions + d.prs_opened + d.prs_merged;
            let busiest = days
                .iter()
                .filter(|(date, _)| (start..=end).contains(*date))
                .map(|(_, (d, _))| score(d))
                .max()
                .unwrap_or(0);
            let devin_levels = [
                theme::tint(if theme::is_light() { 22 } else { 14 }),
                theme::accent().lerp_to_gamma(theme::surface(), 0.55),
                theme::accent(),
                theme::accent().lerp_to_gamma(theme::primary(), 0.55),
                theme::primary(),
            ];
            let mut lvl_map = HashMap::new();
            let mut det_map = HashMap::new();
            let mut totals = cloud::ActivityDay::default();
            for (date, (d, local)) in days {
                let value = score(&d);
                let level = if value == 0 || busiest == 0 {
                    0
                } else {
                    (1 + 3 * (value - 1) / busiest.saturating_sub(1).max(1)).min(4) as usize
                };
                if (start..=end).contains(&date) {
                    totals.sessions += d.sessions;
                    totals.prs_opened += d.prs_opened;
                    totals.prs_merged += d.prs_merged;
                    totals.lines += d.lines;
                }
                lvl_map.insert(date, level);
                det_map.insert(
                    date,
                    DayDetail::Devin {
                        day: d,
                        local,
                        events: pr_events.get(&date).cloned().unwrap_or_default(),
                        sessions: local_sessions.get(&date).cloned().unwrap_or_default(),
                    },
                );
            }
            let footer = format!(
                "{} · {} · {} · {}",
                count_label(totals.sessions, "session", "sessions"),
                count_label(totals.prs_opened, "PR opened", "PRs opened"),
                count_label(totals.prs_merged, "PR merged", "PRs merged"),
                count_label(totals.lines, "line", "lines"),
            );
            (start, end, lvl_map, det_map, devin_levels, footer, None)
        };

        let range = if start.year() == end.year() {
            format!("{} – {}", start.format("%b"), end.format("%b"))
        } else {
            format!("{} – {}", start.format("%b %Y"), end.format("%b %Y"))
        };
        let subtitle = match range_prefix {
            Some(who) => format!("{who} · {range}"),
            None => range,
        };
        let sub_left = r.left() + 104.;
        let sub_avail = seg_r.left() - sub_left - 8.;
        let grid_id = ui.scope_id().with(("act_grid", source as u8));
        let switch_t = motion::appear(ui.ctx(), grid_id, 0.24);
        let switch_dir = if source == ActivitySource::Github {
            1.
        } else {
            -1.
        };
        if sub_avail >= 52. {
            centered_label(
                ui,
                pos2(sub_left + (1. - switch_t) * 6. * switch_dir, r.top() + 21.),
                &subtitle,
                FontId::proportional(11.5),
                theme::sub().gamma_multiply(switch_t),
                sub_avail,
            );
        }

        let day_count = (end - start).num_days().max(0) as usize + 1;
        let cols = day_count.div_ceil(7);
        let show_labels = wide && (grid_bottom - grid_top) >= 112.;
        let month_h = if show_labels { 16. } else { 0. };
        let day_label_w = if show_labels { 28. } else { 0. };
        let avail_w = (r.width() - 32. - day_label_w).max(60.);
        let avail_h = (grid_bottom - grid_top - month_h).max(42.);
        let gap = if wide {
            4.
        } else {
            (avail_w / cols as f32 * 0.28).min(4.)
        };
        let cell = ((avail_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32)
            .min((avail_h - gap * 6.) / 7.)
            .floor()
            .max(4.);
        let rounding = if cell >= 12. { 3.5 } else { 2. };
        let grid_w = cell * cols as f32 + gap * (cols.saturating_sub(1)) as f32;
        let grid_h = 7. * cell + 6. * gap;
        let total_w = day_label_w + grid_w;
        let block_left = r.left() + (r.width() - total_w) / 2.;
        let x0 = block_left + day_label_w;
        let y0 = grid_top + month_h + ((avail_h - grid_h) * 0.5).max(0.);

        if show_labels {
            for row_i in 0..7usize {
                let wd = (start + Days::new(row_i as u64)).weekday();
                let label = match wd {
                    Weekday::Mon => Some("Mon"),
                    Weekday::Wed => Some("Wed"),
                    Weekday::Fri => Some("Fri"),
                    _ => None,
                };
                if let Some(text) = label {
                    ui.painter().text(
                        pos2(x0 - 6., y0 + row_i as f32 * (cell + gap) + cell / 2.),
                        Align2::RIGHT_CENTER,
                        text,
                        FontId::proportional(10.5),
                        theme::sub(),
                    );
                }
            }
            let mut last_month = None;
            let mut last_label_x = f32::NEG_INFINITY;
            for col in 0..cols {
                let date = start + Days::new((col * 7) as u64);
                let m = (date.year(), date.month());
                let x = x0 + col as f32 * (cell + gap);
                if last_month != Some(m) && x - last_label_x >= 30. {
                    ui.painter().text(
                        pos2(x, y0 - 8.),
                        Align2::LEFT_CENTER,
                        date.format("%b").to_string(),
                        FontId::proportional(10.5),
                        theme::sub(),
                    );
                    last_label_x = x;
                    last_month = Some(m);
                }
            }
        }

        let col_t: Vec<f32> = (0..cols)
            .map(|col| {
                let wave = if source == ActivitySource::Github {
                    col
                } else {
                    cols.saturating_sub(1 + col)
                };
                motion::appear_after(ui.ctx(), grid_id.with(wave), wave as f32 * 0.008, 0.24)
            })
            .collect();
        let mut hovered_cell = None;
        for i in 0..day_count {
            let date = start + Days::new(i as u64);
            let level = day_levels.get(&date).copied().unwrap_or(0);
            let (col, row_i) = (i / 7, i % 7);
            // Columns light up on screen open and ripple across on source toggle.
            let t = self.reveal(ui, 0.15 + col as f32 * 0.015) * col_t[col];
            let center = pos2(
                x0 + col as f32 * (cell + gap) + cell / 2.,
                y0 + row_i as f32 * (cell + gap) + cell / 2.,
            );
            let cell_r = Rect::from_center_size(center, vec2(cell, cell) * (0.6 + 0.4 * t));
            ui.painter()
                .rect_filled(cell_r, rounding, levels[level].gamma_multiply(t));
            let hit_r = Rect::from_center_size(center, vec2(cell, cell)).expand(gap * 0.45);
            if ui.rect_contains_pointer(hit_r) {
                hovered_cell = Some((i, date, cell_r, hit_r));
            }
        }
        let popup_open = Popup::is_any_open(ui.ctx()) || ui.input(|i| i.pointer.dragging);
        if let Some((i, date, cell_r, hit_r)) = hovered_cell
            && !popup_open
        {
            ui.painter().rect_stroke(
                cell_r.expand(0.5),
                rounding,
                Stroke::new(1.5, theme::fg()),
                StrokeKind::Outside,
            );
            let detail = day_details.get(&date);
            let date_title = date.format("%a, %b %-d, %Y").to_string();
            let resp = ui.interact(
                hit_r,
                ui.scope_id().with(("heat", source as u8, i)),
                Sense::hover(),
            );
            // Show immediately without waiting for Tooltip::for_enabled prev_pass hover state.
            let tip_w = (ui.ctx().content_rect().width() - 24.).clamp(240., 430.);
            let local_repo = git::remote_repo_name(&self.git.info.remote).map(str::to_owned);
            let day_commits = self.git.info.commits_by_day.get(&date);
            Popup::from_response(&resp)
                .kind(PopupKind::Tooltip)
                .gap(6.)
                .width(tip_w)
                .sense(Sense::hover())
                .show(|ui| {
                    let content_w = (tip_w - 20.).max(200.);
                    ui.set_max_width(content_w);
                    ui.spacing_mut().item_spacing = vec2(6., 5.);
                    let day_level = day_levels.get(&date).copied().unwrap_or(0);
                    let section_head = |ui: &mut Ui, label: &str| {
                        ui.add_space(3.);
                        ui.label(RichText::new(label).font(semi(10.)).color(theme::sub()));
                    };
                    let pill = |ui: &mut Ui, text: &str, color: Color32| {
                        Frame::new()
                            .fill(color.gamma_multiply(if theme::is_light() { 0.14 } else { 0.20 }))
                            .stroke(Stroke::new(1., color.gamma_multiply(0.35)))
                            .corner_radius(4)
                            .inner_margin(Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(RichText::new(text).font(semi(9.5)).color(color));
                            });
                    };
                    let metric = |ui: &mut Ui, value: String, label: &str, accent: Color32| {
                        Frame::new()
                            .fill(theme::surface_alt())
                            .stroke(Stroke::new(1., theme::border_subtle()))
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.;
                                ui.label(RichText::new(value).font(semi(13.)).color(accent));
                                ui.label(RichText::new(label).size(10.).color(theme::sub()));
                            });
                    };
                    let render_events = |ui: &mut Ui, events: &[github::GithubEventItem]| {
                        for ev in events.iter().take(8) {
                            let badge_color = match ev.kind.as_str() {
                                "MERGED" => Color32::from_rgb(163, 113, 247),
                                "OPENED" => theme::green(),
                                "APPROVED" => theme::green(),
                                "CHANGES" => theme::amber(),
                                "REVIEW" => theme::accent(),
                                "ISSUE" => Color32::from_rgb(88, 166, 255),
                                "REPO" => Color32::from_rgb(56, 189, 248),
                                _ => theme::sub(),
                            };
                            ui.horizontal(|ui| {
                                pill(ui, &ev.kind, badge_color);
                                if !ev.repo.is_empty() {
                                    ui.label(
                                        RichText::new(&ev.repo)
                                            .font(semi(11.))
                                            .color(theme::fg()),
                                    );
                                }
                                if !ev.time.is_empty() {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(&ev.time)
                                                .size(10.5)
                                                .color(theme::sub()),
                                        );
                                    });
                                }
                            });
                            ui.add(
                                Label::new(
                                    RichText::new(&ev.title).size(11.5).color(theme::fg2()),
                                )
                                .wrap(),
                            );
                            if ev.additions > 0 || ev.deletions > 0 || ev.changed_files > 0 {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("+{}", ev.additions))
                                            .font(FontId::monospace(10.5))
                                            .color(theme::green()),
                                    );
                                    ui.label(
                                        RichText::new(format!("-{}", ev.deletions))
                                            .font(FontId::monospace(10.5))
                                            .color(theme::red()),
                                    );
                                    if ev.changed_files > 0 {
                                        ui.label(
                                            RichText::new(format!(
                                                "· {}",
                                                count_label(ev.changed_files, "file", "files")
                                            ))
                                            .size(10.5)
                                            .color(theme::sub()),
                                        );
                                    }
                                });
                            }
                        }
                        if events.len() > 8 {
                            ui.label(
                                RichText::new(format!("+{} more events", events.len() - 8))
                                    .size(10.5)
                                    .color(theme::sub()),
                            );
                        }
                    };
                    let render_commits = |ui: &mut Ui, repo: &str, commits: &[git::DayCommit]| {
                        section_head(
                            ui,
                            &format!(
                                "LOCAL COMMITS · {} ({})",
                                repo.to_uppercase(),
                                commits.len()
                            ),
                        );
                        for c in commits.iter().take(6) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&c.hash)
                                        .font(FontId::monospace(10.5))
                                        .color(theme::accent()),
                                );
                                ui.label(RichText::new(&c.time).size(10.5).color(theme::sub()));
                                ui.add(
                                    Label::new(
                                        RichText::new(&c.subject).size(11.5).color(theme::fg2()),
                                    )
                                    .truncate(),
                                );
                            });
                        }
                        if commits.len() > 6 {
                            ui.label(
                                RichText::new(format!(
                                    "+{} more commits in local repo",
                                    commits.len() - 6
                                ))
                                .size(10.5)
                                .color(theme::sub()),
                            );
                        }
                    };
                    match detail {
                        Some(DayDetail::Github(g))
                            if g.contributions > 0
                                || g.commits > 0
                                || g.prs_opened > 0
                                || g.prs_merged > 0
                                || g.reviews > 0
                                || g.issues > 0
                                || g.repos_created > 0
                                || !g.commit_repos.is_empty()
                                || !g.events.is_empty() =>
                        {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&date_title).font(semi(13.)).color(theme::fg()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let tag = if day_level >= 4 {
                                        format!(
                                            "{} · Peak",
                                            count_label(g.contributions, "contrib", "contribs")
                                        )
                                    } else {
                                        count_label(
                                            g.contributions,
                                            "contribution",
                                            "contributions",
                                        )
                                    };
                                    pill(ui, &tag, levels[4]);
                                });
                            });
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6., 6.);
                                metric(ui, g.commits.to_string(), "Commits", levels[4]);
                                if g.prs_opened > 0 {
                                    metric(
                                        ui,
                                        g.prs_opened.to_string(),
                                        "PR opened",
                                        theme::green(),
                                    );
                                }
                                if g.prs_merged > 0 {
                                    metric(
                                        ui,
                                        g.prs_merged.to_string(),
                                        "PR merged",
                                        Color32::from_rgb(163, 113, 247),
                                    );
                                }
                                if g.reviews > 0 {
                                    metric(ui, g.reviews.to_string(), "Reviews", theme::accent());
                                }
                                if g.issues > 0 {
                                    metric(
                                        ui,
                                        g.issues.to_string(),
                                        "Issues",
                                        Color32::from_rgb(88, 166, 255),
                                    );
                                }
                                if g.repos_created > 0 {
                                    metric(
                                        ui,
                                        g.repos_created.to_string(),
                                        "New repos",
                                        Color32::from_rgb(56, 189, 248),
                                    );
                                }
                            });
                            if !g.repo_details.is_empty() {
                                section_head(ui, "REPOSITORIES");
                                let max_c = g
                                    .repo_details
                                    .iter()
                                    .map(|r| r.commits)
                                    .max()
                                    .unwrap_or(1)
                                    .max(1);
                                let total_c: u64 = g.repo_details.iter().map(|r| r.commits).sum();
                                for rd in g.repo_details.iter().take(6) {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&rd.name)
                                                .font(semi(11.5))
                                                .color(theme::fg()),
                                        );
                                        if !rd.language.is_empty() {
                                            pill(ui, &rd.language, theme::sub());
                                        }
                                        if rd.private {
                                            pill(ui, "Private", theme::amber());
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let share =
                                                    if g.repo_details.len() > 1 && total_c > 0 {
                                                        format!(
                                                            " ({:.0}%)",
                                                            rd.commits as f32 * 100.
                                                                / total_c as f32
                                                        )
                                                    } else {
                                                        String::new()
                                                    };
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}{share}",
                                                        count_label(
                                                            rd.commits,
                                                            "commit",
                                                            "commits"
                                                        )
                                                    ))
                                                    .size(11.)
                                                    .color(theme::fg2()),
                                                );
                                            },
                                        );
                                    });
                                    let (bar_r, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 4.),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(bar_r, 2, theme::tint(18));
                                    let frac = (rd.commits as f32 / max_c as f32).clamp(0.06, 1.);
                                    ui.painter().rect_filled(
                                        rect(bar_r.min, bar_r.width() * frac, bar_r.height()),
                                        2,
                                        levels[4],
                                    );
                                }
                                if g.repo_details.len() > 6 {
                                    ui.label(
                                        RichText::new(format!(
                                            "+{} more repositories",
                                            g.repo_details.len() - 6
                                        ))
                                        .size(10.5)
                                        .color(theme::sub()),
                                    );
                                }
                            }
                            if !g.events.is_empty() {
                                section_head(ui, "PULL REQUESTS & ACTIVITY");
                                render_events(ui, &g.events);
                            }
                            if let Some(repo) = local_repo.as_deref()
                                && let Some(commits) = day_commits
                                && !commits.is_empty()
                                && (g
                                    .commit_repos
                                    .iter()
                                    .any(|(n, _)| n.eq_ignore_ascii_case(repo))
                                    || g.events.iter().any(|e| e.repo.eq_ignore_ascii_case(repo)))
                            {
                                render_commits(ui, repo, commits);
                            }
                        }
                        Some(DayDetail::Devin {
                            day: d,
                            local,
                            events,
                            sessions,
                        }) if d.sessions + d.prs_opened + d.prs_merged + d.lines > 0
                            || !events.is_empty()
                            || !sessions.is_empty() =>
                        {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&date_title).font(semi(13.)).color(theme::fg()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let tag = if day_level >= 4 {
                                        format!(
                                            "{} · Peak",
                                            count_label(d.sessions, "session", "sessions")
                                        )
                                    } else {
                                        count_label(d.sessions, "session", "sessions")
                                    };
                                    pill(ui, &tag, theme::primary());
                                });
                            });
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6., 6.);
                                let sess_label = if *local > 0 {
                                    format!("Sessions ({local} local)")
                                } else {
                                    "Sessions".to_owned()
                                };
                                metric(
                                    ui,
                                    d.sessions.to_string(),
                                    &sess_label,
                                    theme::primary(),
                                );
                                if d.prs_opened > 0 {
                                    metric(
                                        ui,
                                        d.prs_opened.to_string(),
                                        "PR opened",
                                        theme::green(),
                                    );
                                }
                                if d.prs_merged > 0 {
                                    metric(
                                        ui,
                                        d.prs_merged.to_string(),
                                        "PR merged",
                                        Color32::from_rgb(163, 113, 247),
                                    );
                                }
                                if d.lines > 0 {
                                    metric(
                                        ui,
                                        d.lines.to_string(),
                                        "Lines changed",
                                        theme::accent(),
                                    );
                                }
                            });
                            if !events.is_empty() {
                                section_head(ui, "PULL REQUESTS");
                                render_events(ui, events);
                            }
                            if !sessions.is_empty() {
                                section_head(ui, &format!("LOCAL SESSIONS ({})", sessions.len()));
                                for (time, title) in sessions.iter().take(6) {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(time).size(10.5).color(theme::sub()),
                                        );
                                        ui.add(
                                            Label::new(
                                                RichText::new(title).size(11.5).color(theme::fg2()),
                                            )
                                            .truncate(),
                                        );
                                    });
                                }
                                if sessions.len() > 6 {
                                    ui.label(
                                        RichText::new(format!(
                                            "+{} more local sessions",
                                            sessions.len() - 6
                                        ))
                                        .size(10.5)
                                        .color(theme::sub()),
                                    );
                                }
                            }
                            if let Some(repo) = local_repo.as_deref()
                                && let Some(commits) = day_commits
                                && !commits.is_empty()
                            {
                                render_commits(ui, repo, commits);
                            }
                        }
                        _ => {
                            ui.label(
                                RichText::new(&date_title).font(semi(13.)).color(theme::fg()),
                            );
                            ui.label(
                                RichText::new(if source == ActivitySource::Github {
                                    "No GitHub activity recorded on this day."
                                } else {
                                    "No Devin activity recorded on this day."
                                })
                                .size(11.5)
                                .color(theme::sub()),
                            );
                        }
                    }
                });
        }

        let legend_w = if wide { 126. } else { 0. };
        text_fit(
            ui,
            pos2(r.left() + 16., r.bottom() - 25.),
            &footer_text,
            12.,
            theme::sub().gamma_multiply(switch_t),
            (r.width() - 32. - legend_w).max(60.),
        );
        if wide {
            let ly = r.bottom() - 18.;
            let mut lx = r.right() - 16.;
            ui.painter().text(
                pos2(lx, ly),
                Align2::RIGHT_CENTER,
                "More",
                FontId::proportional(10.5),
                theme::sub(),
            );
            lx -= 32.;
            for &color in levels.iter().rev() {
                let sq = Rect::from_center_size(pos2(lx - 5., ly), vec2(10., 10.));
                ui.painter().rect_filled(sq, 2, color.gamma_multiply(switch_t));
                lx -= 13.;
            }
            ui.painter().text(
                pos2(lx - 2., ly),
                Align2::RIGHT_CENTER,
                "Less",
                FontId::proportional(10.5),
                theme::sub(),
            );
        }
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
                self.sidebar = true;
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

    /// The billing cycle, or the calendar month when it is unknown.
    fn this_month(&self) -> std::ops::Range<NaiveDate> {
        let (start, end) = self.cloud.snap.billing.cycle_window.unwrap_or_else(|| {
            let today = Local::now().date_naive();
            let first = today.with_day(1).unwrap_or(today);
            (first, first + Months::new(1))
        });
        start..end
    }

    fn model_name(&self, id: &str) -> String {
        let known = self.catalog.models.iter().find(|model| model.id == id);
        known.map_or_else(|| tokens::plain_name(id), |model| model.name.clone())
    }

    /// The model without its effort, so that "High" and "Low" share a row.
    fn model_family(&self, id: &str) -> String {
        if let Some(model) = self.catalog.models.iter().find(|model| model.id == id) {
            return model.family.clone();
        }
        let name = tokens::plain_name(id);
        let efforts = [" Low", " Medium", " High", " XHigh", " Max"];
        let short = efforts.iter().find_map(|effort| name.strip_suffix(effort));
        short.unwrap_or(&name).to_owned()
    }

    /// Money, balance and quotas: a label, a value and how much is used, from 0 to 1.
    fn usage_lines(&self) -> Vec<(String, String, Option<f32>)> {
        let b = &self.cloud.snap.billing;
        let mut lines = Vec::new();
        if let Some(used) = b.cycle_used {
            let amount = |v: f64| {
                if b.cycle_in_dollars { format!("${v:.2}") } else { format!("{v:.2} ACUs") }
            };
            let value = match b.cycle_limit {
                Some(limit) => format!("{} of {}", amount(used), amount(limit)),
                None => amount(used),
            };
            let label = if b.cycle_resets.is_empty() {
                "Spent this cycle".to_owned()
            } else {
                format!("Spent, resets {}", b.cycle_resets)
            };
            let share = b.cycle_limit.filter(|limit| *limit > 0.);
            lines.push((label, value, share.map(|limit| (used / limit) as f32)));
        }
        if b.cycle_used.is_some() || !b.plan_name.is_empty() {
            let mut credit = vec![format!("${:.2}", b.overage_dollars)];
            if b.available_flex_credits > 0 {
                credit.push(format!("{} flex", b.available_flex_credits));
            }
            if b.credit_balance > 0. {
                credit.push(format!("{:.2} ACUs", b.credit_balance));
            }
            lines.push(("Credit left".into(), credit.join(" · "), None));
        }
        for (name, left) in [("Weekly quota", b.weekly_quota_pct), ("Daily quota", b.daily_quota_pct)] {
            if let Some(left) = left {
                let used = (100 - left).clamp(0, 100);
                lines.push((name.into(), format!("{left}% left"), Some(used as f32 / 100.)));
            }
        }
        lines
    }

    pub(super) fn usage_height(&self) -> f32 {
        let tokens = &self.desktop.tokens;
        let money: f32 = self
            .usage_lines()
            .iter()
            .map(|(_, _, share)| if share.is_some() { 32. } else { 22. })
            .sum();
        let models = tokens::ranked(&tokens.models(None), |id| self.model_family(id));
        let models = if models.is_empty() { 0. } else { 34. + models.len().min(5) as f32 * 30. };
        let empty = tokens.is_empty() && money == 0.;
        if empty { 80. } else { 104. + money + models + 10. }
    }

    /// Tokens by month and overall, spend, credit, quotas and the models that used most.
    pub(super) fn usage_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "Usage");
        art::gauge_icon(ui.painter(), icon, theme::fg2());
        let t = self.reveal(ui, 0.3);
        let (left, right) = (r.left() + 16., r.right() - 16.);
        let width = right - left;
        let lines = self.usage_lines();
        let tokens = &self.desktop.tokens;
        if lines.is_empty() && tokens.is_empty() {
            let note = if self.cloud.loading || tokens.loading() {
                "Syncing..."
            } else {
                "No usage yet"
            };
            text_fit(ui, pos2(left, r.top() + 42.), note, 13., theme::sub(), width);
            return;
        }
        // The rest of the card opens the details.
        let rest = Rect::from_min_max(pos2(r.left(), r.top() + 100.), r.max);
        let open = ui
            .interact(rest, ui.scope_id().with("usage_card"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked();

        let month = tokens.models(Some(self.this_month()));
        let all = tokens.models(None);
        let switch = ui.scope_id().with("usage_all_time");
        let mut overall = ui.data(|data| data.get_temp::<bool>(switch).unwrap_or(false));
        for (i, (label, models)) in [("Tokens this month", &month), ("Tokens overall", &all)]
            .into_iter()
            .enumerate()
        {
            let half = width / 2.;
            let slot = rect(pos2(left + half * i as f32, r.top() + 38.), half - 4., 58.);
            let sum = tokens::sum(models);
            let picked = overall == (i == 1);
            let resp = hit(ui, slot, label).on_hover_text(format!(
                "{} new input, {} output, {} read from cache, in {} replies.\nCounts Devin sessions on this computer{}.",
                tokens::short_number(sum.input),
                tokens::short_number(sum.output),
                tokens::short_number(sum.cached),
                sum.replies,
                tokens
                    .since()
                    .filter(|_| i == 1)
                    .map(|day| format!(" since {}", day.format("%b %-d, %Y")))
                    .unwrap_or_default(),
            ));
            if resp.clicked() {
                overall = i == 1;
                ui.data_mut(|data| data.insert_temp(switch, overall));
            }
            text_fit(ui, slot.min, label, 12., theme::sub(), slot.width());
            let shown = if tokens.loading() {
                "…".to_owned()
            } else {
                tokens::short_number((sum.total() as f64 * t as f64) as u64)
            };
            let ink = if picked { theme::primary() } else { theme::fg() };
            text_fit_font(ui, slot.min + vec2(0., 16.), &shown, semi(20.), ink, slot.width());
            let fresh = format!("{} without cache", tokens::short_number(sum.input + sum.output));
            text_fit(ui, slot.min + vec2(0., 41.), &fresh, 11., theme::sub(), slot.width());
        }

        let mut y = r.top() + 104.;
        let row = |ui: &mut Ui, y: f32, name: &str, value: &str, bar: Option<(f32, Color32)>| {
            let font = FontId::proportional(12.5);
            let room = text_width(ui, value, font.clone());
            text_fit(ui, pos2(left, y), name, 12.5, theme::fg2(), width - room - 10.);
            ui.painter()
                .text(pos2(right, y), Align2::RIGHT_TOP, value, font, theme::fg());
            if let Some((share, ink)) = bar {
                let track = rect(pos2(left, y + 19.), width, 4.);
                ui.painter().rect_filled(track, 2, theme::tint(18));
                let fill = width * share.clamp(0., 1.) * t;
                ui.painter().rect_filled(rect(track.min, fill, 4.), 2, ink);
            }
        };
        for (name, value, share) in &lines {
            let bar = share.map(|share| {
                let ink = match share {
                    0.9.. => theme::red(),
                    0.7.. => theme::amber(),
                    _ => theme::green(),
                };
                (share, ink)
            });
            row(ui, y, name, value, bar);
            y += if share.is_some() { 32. } else { 22. };
        }
        let models = if overall { &all } else { &month };
        let models = tokens::ranked(models, |id| self.model_family(id));
        if !all.is_empty() {
            ui.painter()
                .hline(left..=right, y + 4., Stroke::new(1., theme::border_subtle()));
            let title = if overall { "Top models overall" } else { "Top models this month" };
            text_fit(ui, pos2(left, y + 12.), title, 12., theme::sub(), width);
            y += 34.;
        }
        let most = models.first().map_or(1, |(_, count)| count.total().max(1));
        for (name, count) in models.iter().take(5) {
            let share = count.total() as f32 / most as f32;
            let value = tokens::short_number(count.total());
            row(ui, y, name, &value, Some((share, theme::primary())));
            y += 30.;
        }
        if open {
            self.open_settings(account::SettingsTab::Analytics);
        }
    }

    /// Every model with its tokens, on the analytics page.
    pub(super) fn token_table(&mut self, ui: &mut Ui) {
        self.desktop.tokens.refresh(ui.ctx());
        ui.label(RichText::new("Tokens by model").font(semi(15.)));
        let tokens = &self.desktop.tokens;
        let since = tokens.since().map(|day| format!(" since {}", day.format("%b %-d, %Y")));
        ui.label(
            RichText::new(format!(
                "Devin sessions on this computer{}. Cloud sessions and other agents are not included.",
                since.unwrap_or_default()
            ))
            .color(theme::fg2()),
        );
        ui.add_space(6.);
        let id = ui.scope_id().with("token_table_all");
        let mut overall = ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
        ui.horizontal(|ui| {
            for (value, label) in [(false, "This month"), (true, "Overall")] {
                if ui.selectable_label(overall == value, label).clicked() {
                    overall = value;
                    ui.data_mut(|data| data.insert_temp(id, value));
                }
            }
        });
        ui.add_space(6.);
        let models = tokens.models((!overall).then(|| self.this_month()));
        let rows = tokens::ranked(&models, |id| self.model_name(id));
        card_frame().inner_margin(16).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if rows.is_empty() {
                let note = if tokens.loading() {
                    "Counting tokens…"
                } else if tokens.failed {
                    "Devin's session history could not be read"
                } else {
                    "No tokens yet"
                };
                ui.label(RichText::new(note).color(theme::sub()));
                return;
            }
            let wide = ui.available_width() >= 520.;
            let line = |ui: &mut Ui, name: &str, cells: [String; 5], head: bool| {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                let step = 76.;
                let columns: &[usize] = if wide { &[0, 1, 2, 3, 4] } else { &[4] };
                let ink = if head { theme::sub() } else { theme::fg2() };
                for (place, column) in columns.iter().rev().enumerate() {
                    let ink = if *column == 4 && !head { theme::fg() } else { ink };
                    ui.painter().text(
                        pos2(row.right() - place as f32 * step, row.center().y),
                        Align2::RIGHT_CENTER,
                        &cells[*column],
                        FontId::proportional(12.5),
                        ink,
                    );
                }
                let room = row.width() - columns.len() as f32 * step;
                let ink = if head { theme::sub() } else { theme::fg() };
                centered_label(ui, row.left_center(), name, FontId::proportional(13.), ink, room);
            };
            let cells = |count: &tokens::Count| {
                [
                    count.replies.to_string(),
                    tokens::short_number(count.input),
                    tokens::short_number(count.output),
                    tokens::short_number(count.cached),
                    tokens::short_number(count.total()),
                ]
            };
            let heads = ["Replies", "New input", "Output", "Cached", "Total"].map(str::to_owned);
            line(ui, "Model", heads, true);
            for (name, count) in &rows {
                line(ui, name, cells(count), false);
            }
            ui.separator();
            line(ui, "All models", cells(&tokens::sum(&models)), false);
        });
        ui.add_space(16.);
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
            self.open_pull_request(&url);
        }
        if let Some(rel) = open_diff {
            self.editor.show_diff(&self.ctx, &self.folder, &rel);
            self.goto_view(View::Editor);
        }
    }

    /// Sessions and merged PRs for the current billing cycle: Devin Cloud stats from
    /// /personal-analytics/pr-stats plus local sessions, with the change from the previous cycle.
    fn month_card(&mut self, ui: &mut Ui, r: Rect) {
        let icon = self.card(ui, r, "This month");
        art::glyph(ui.painter(), icon, '\u{e8bd}', 12.5, theme::fg2());
        // Local sessions use Devin's billing cycle, or the calendar month when it is unknown.
        let std::ops::Range { start, end } = self.this_month();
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
        let grid = HomeGrid::new(available, 180., 92., 98., 112.);
        let sections = [
            grid.recent,
            grid.changes,
            grid.month,
            grid.usage,
        ];
        for (i, area) in sections.iter().enumerate() {
            assert!(area.left() >= 0. && area.right() <= grid.width);
            assert!(area.bottom() <= grid.height);
            assert!(sections[..i].iter().all(|other| !area.intersects(*other)));
        }
        assert_eq!(grid.recent.top() == grid.month.top(), available >= 684.);
        let single = HomeGrid::new(available, 92., 0., 0., 0.);
        assert_eq!(single.height, 92.);
        assert_eq!(single.recent.width(), single.width);
        assert_eq!(HomeGrid::new(available, 0., 0., 0., 0.).height, 0.);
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
