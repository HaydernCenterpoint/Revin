use super::*;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum ToolsTab {
    #[default]
    Mcp,
    Models,
    RulesSkills,
    Account,
}

const TABS: [ToolsTab; 4] = [
    ToolsTab::Mcp,
    ToolsTab::Models,
    ToolsTab::RulesSkills,
    ToolsTab::Account,
];

fn section_label(ui: &mut Ui, label: &str) {
    ui.add_space(4.);
    ui.label(RichText::new(label).font(semi(12.5)).color(theme::fg2()));
    ui.add_space(2.);
}

fn key_values(ui: &mut Ui, salt: &str, rows: &[(&str, String)]) {
    Grid::new(salt)
        .num_columns(2)
        .spacing(vec2(18., 7.))
        .show(ui, |ui| {
            for (key, value) in rows {
                if value.trim().is_empty() {
                    continue;
                }
                ui.label(RichText::new(*key).size(12.5).color(theme::sub()));
                ui.add(Label::new(RichText::new(value).size(13.).color(theme::fg())).wrap());
                ui.end_row();
            }
        });
}

impl App {
    pub fn tools_screen(&mut self, ui: &mut Ui, area: Rect) {
        let desktop = theme::desktop();
        if desktop {
            ui.painter().rect_filled(area, 0, theme::bg());
        } else {
            self.backdrop(ui, area);
        }
        let col_w = if desktop {
            area.width().min(700.)
        } else {
            (area.width() - 48.).min(1020.)
        };
        let margin = if desktop { 0. } else { 18. };
        let shell = Rect::from_min_max(
            pos2(area.center().x - col_w / 2., area.top() + margin),
            pos2(area.center().x + col_w / 2., area.bottom() - margin),
        );
        let hdr_h = if desktop { 122. } else { 98. };
        let hdr_r = rect(shell.min, shell.width(), hdr_h);
        let p = ui.painter().clone();
        if !desktop {
            let bg = theme::bg();
            let ch = theme::chrome();
            p.rect_filled(
                shell,
                14,
                Color32::from_rgba_unmultiplied(
                    bg.r(),
                    bg.g(),
                    bg.b(),
                    if theme::is_light() { 236 } else { 228 },
                ),
            );
            p.rect_filled(
                hdr_r,
                CornerRadius {
                    nw: 14,
                    ne: 14,
                    sw: 0,
                    se: 0,
                },
                Color32::from_rgba_unmultiplied(
                    ch.r(),
                    ch.g(),
                    ch.b(),
                    if theme::is_light() { 244 } else { 240 },
                ),
            );
            p.rect_stroke(
                shell,
                14,
                Stroke::new(1., theme::border()),
                StrokeKind::Inside,
            );
        }
        p.line_segment(
            [pos2(hdr_r.left(), hdr_r.bottom()), pos2(hdr_r.right(), hdr_r.bottom())],
            Stroke::new(1., theme::border_subtle()),
        );
        let padding = if shell.width() < 420. {
            12.
        } else if desktop {
            30.
        } else {
            24.
        };
        let left = shell.left() + padding;
        let top = shell.top() + hdr_h - 82.;
        snapicon::paint(&p, pos2(left + 9., top + 13.), snapicon::Icon::Wrench, 15., theme::primary(), 0.);
        p.text(
            pos2(left + 26., top + 13.),
            Align2::LEFT_CENTER,
            "Tools & billing",
            semi(18.),
            theme::fg(),
        );
        centered_label(
            ui,
            pos2(left, top + 34.),
            "MCP servers, model catalog, rules, skills, and Devin Cloud usage",
            FontId::proportional(13.),
            theme::sub(),
            shell.width() - padding * 2. - 44.,
        );

        let compact = shell.width() < 580.;
        let labels: Vec<String> = TABS
            .iter()
            .map(|tab| match tab {
                ToolsTab::Mcp if compact => "MCP".into(),
                ToolsTab::RulesSkills if compact => "Rules & skills".into(),
                ToolsTab::Account if compact => "Billing".into(),
                ToolsTab::Mcp => format!("MCP servers  {}", self.hub.mcp_servers.len()),
                ToolsTab::Models => format!("Models  {}", self.catalog.models.len()),
                ToolsTab::RulesSkills => {
                    format!("Rules & skills  {}", self.hub.rules.len() + self.hub.skills.len())
                }
                ToolsTab::Account => "Account & billing".to_string(),
            })
            .collect();
        let active = TABS.iter().position(|t| *t == self.tools_tab).unwrap_or(0);
        if shell.width() < 420. {
            let tabs = rect(pos2(left, top + 48.), shell.width() - padding * 2., 30.);
            let mut tabs_ui = child(ui, tabs, "tools_tabs");
            ComboBox::from_id_salt("section")
                .width(tabs.width())
                .selected_text(&labels[active])
                .show_ui(&mut tabs_ui, |ui| {
                    for (tab, label) in TABS.into_iter().zip(&labels) {
                        ui.selectable_value(&mut self.tools_tab, tab, label);
                    }
                });
        } else if let Some(i) = segmented(ui, pos2(left, top + 48.), &labels, active, "tools_tabs")
        {
            self.tools_tab = TABS[i];
        }

        let refresh_r = rect(pos2(shell.right() - padding - 34., top + 2.), 34., 30.);
        pill(ui, refresh_r);
        let refresh = hit(ui, refresh_r.shrink(2.), "tools_refresh")
            .on_hover_text("Refresh MCP servers, models, skills and billing");
        if refresh.clicked() {
            let folder = self.folder.clone();
            if self.hub.ready {
                self.hub.refresh_all(&folder);
            } else {
                self.hub.start(self.ctx.clone(), &folder);
            }
            self.catalog.fetch(self.ctx.clone());
            self.cloud.refresh(self.ctx.clone());
            self.auth = agent::Auth::check(self.ctx.clone(), false);
        }
        art::glyph_resp(ui, refresh_r.center(), '\u{e72c}', 12.5, theme::fg2(), &refresh);

        // Switching tabs fades the new tab's content up into place.
        let tab_index = TABS.iter().position(|t| *t == self.tools_tab).unwrap_or(0);
        let t = motion::appear(ui.ctx(), ui.scope_id().with(("tools_tab", tab_index)), motion::OPEN);
        let body_r = Rect::from_min_max(
            pos2(left, hdr_r.bottom() + 14.),
            pos2(shell.right() - padding, shell.bottom() - 16.),
        );
        let mut body = child(ui, body_r.translate(vec2(0., (1. - t) * 10.)), "tools_body");
        body.multiply_opacity(t);
        match self.tools_tab {
            ToolsTab::Mcp => self.tools_mcp(&mut body),
            ToolsTab::Models => self.tools_models(&mut body),
            ToolsTab::RulesSkills => self.tools_rules_skills(&mut body),
            ToolsTab::Account => self.tools_account(&mut body),
        }
    }

    fn tools_mcp(&mut self, ui: &mut Ui) {
        if !self.hub.ready && !self.hub.last_error.is_empty() {
            ui.label(RichText::new(&self.hub.last_error).color(theme::red()));
        }
        if self.hub.mcp_servers.is_empty() {
            ui.label(
                RichText::new(if self.hub.loading {
                    "Loading MCP servers..."
                } else {
                    "No MCP servers configured"
                })
                .color(theme::sub()),
            );
            return;
        }
        let mut toggle: Option<(String, bool)> = None;
        let mut open_path: Option<PathBuf> = None;
        ScrollArea::vertical().id_salt("mcp_list").show(ui, |ui| {
            for s in &self.hub.mcp_servers {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let color = if s.disabled {
                            theme::sub().gamma_multiply(0.6)
                        } else {
                            match s.status.as_str() {
                                "connected" => theme::green(),
                                "connecting" => theme::amber(),
                                "error" => theme::red(),
                                _ => theme::sub(),
                            }
                        };
                        let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4., color);
                        ui.label(RichText::new(&s.id).font(semi(14.)).color(theme::fg()));
                        let badge = if s.disabled { "disabled" } else { s.status.as_str() };
                        Frame::new()
                            .fill(color.gamma_multiply(if theme::is_light() { 0.14 } else { 0.22 }))
                            .corner_radius(99)
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(format!("{} · {badge}", s.transport)).size(11.5).color(color));
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(if s.disabled { "Enable" } else { "Disable" }).clicked() {
                                toggle = Some((s.id.clone(), s.disabled));
                            }
                            if !s.source_path.is_empty() && ui.button("Open config").clicked() {
                                open_path = Some(PathBuf::from(&s.source_path));
                            }
                        });
                    });
                    if !s.source_path.is_empty() {
                        ui.label(RichText::new(&s.source_path).size(12.).color(theme::sub()));
                    }
                    if !s.error.is_empty() {
                        ui.add(
                            Label::new(
                                RichText::new(&s.error)
                                    .size(12.)
                                    .color(theme::red()),
                            )
                            .wrap(),
                        );
                    }
                });
                ui.add_space(8.);
            }
        });
        if let Some((id, enable)) = toggle {
            self.notice = format!("{} MCP server {id}...", if enable { "Enabling" } else { "Disabling" });
            self.hub.toggle_mcp(self.ctx.clone(), id, enable);
        }
        if let Some(path) = open_path {
            self.open_file_in_editor(path);
        }
    }

    fn tools_models(&mut self, ui: &mut Ui) {
        let (search_r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(360.), 30.), Sense::hover());
        search_field(ui, search_r, &mut self.model_filter, "Search models");
        let b = &self.cloud.snap.billing;
        let active = if self.prefs.model.is_empty() {
            "account default".to_string()
        } else {
            self.prefs.model.clone()
        };
        let mut info = format!("Default for new sessions: {active}");
        if b.total_client_models > 0 {
            info.push_str(&format!(
                " · your {} plan enables {} of {} models for live switching",
                if b.plan_name.is_empty() { "current" } else { &b.plan_name },
                b.enabled_models_count,
                b.total_client_models
            ));
        }
        ui.add_space(4.);
        ui.label(RichText::new(info).size(12.).color(theme::sub()));
        ui.add_space(6.);

        let q = self.model_filter.to_lowercase();
        let mut chosen = None;
        let mut reset = false;
        ScrollArea::vertical().id_salt("models_list").show(ui, |ui| {
            if !self.prefs.model.is_empty() {
                if ui.button("Use account default").clicked() {
                    reset = true;
                }
                ui.add_space(6.);
            }
            if !self.hub.config.model.choices.is_empty() {
                section_label(ui, "Models");
                let groups = model_picker::group_models(&self.hub.config.model.choices, &self.prefs.model, &q);
                for group in &groups {
                    let selected = group.contains(&self.prefs.model);
                    if model_picker::compact_row(
                        ui,
                        selected,
                        &group.variants[0].value,
                        &group.base_name,
                    )
                    .clicked()
                    {
                        chosen = Some(group.default_variant().value.clone());
                    }
                }
                ui.add_space(10.);
            }
            section_label(
                ui,
                if self.catalog.loading {
                    "Account catalog (loading...)"
                } else {
                    "Account catalog"
                },
            );
            let mut shown = 0;
            for m in &self.catalog.models {
                if !q.is_empty()
                    && !m.name.to_lowercase().contains(&q)
                    && !m.id.to_lowercase().contains(&q)
                    && !m.family.to_lowercase().contains(&q)
                {
                    continue;
                }
                let (r, resp) = hover_row(ui, 38.);
                if self.prefs.model == m.id {
                    art::glyph(ui.painter(), pos2(r.left() + 12., r.center().y), '\u{e73e}', 11., theme::primary());
                }
                let pricing_w = (r.width() * 0.45).min(320.);
                text_fit(ui, pos2(r.left() + 28., r.top() + 3.), &m.name, 13.5, theme::fg(), r.width() - pricing_w - 40.);
                text_fit(ui, pos2(r.left() + 28., r.top() + 21.), &m.family, 11.5, theme::sub(), r.width() - pricing_w - 40.);
                text_fit(
                    ui,
                    pos2(r.right() - pricing_w - 8., r.top() + 12.),
                    &m.pricing,
                    11.5,
                    theme::sub(),
                    pricing_w,
                );
                if resp.on_hover_text(&m.id).clicked() {
                    chosen = Some(m.id.clone());
                }
                shown += 1;
                if shown >= 200 {
                    ui.label(RichText::new("Showing the first 200 matches. Search to narrow the list.").color(theme::sub()));
                    break;
                }
            }
        });
        if reset {
            self.prefs.model.clear();
            self.save_prefs();
        }
        if let Some(model_id) = chosen {
            self.prefs.model = model_id.clone();
            self.save_prefs();
            if self.chatting
                && self.chat.connected
                && let Some(req) = self.chat.set_config("model", &model_id)
                && let Some(t) = &self.transport
            {
                t.send(req);
            }
            self.notice = format!("Default model set to {model_id}");
        }
    }

    fn tools_rules_skills(&mut self, ui: &mut Ui) {
        let (search_r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(360.), 30.), Sense::hover());
        search_field(ui, search_r, &mut self.skill_filter, "Search rules, plugins and skills");
        ui.add_space(10.);
        let q = self.skill_filter.to_lowercase();
        let mut rule = None;
        let mut skill = None;
        let mut open_path: Option<PathBuf> = None;
        ScrollArea::vertical().id_salt("rules_skills").show(ui, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_label(ui, &format!("Rules  {}", self.hub.rules.len()));
                for r in &self.hub.rules {
                    if !q.is_empty() && !r.name.to_lowercase().contains(&q) {
                        continue;
                    }
                    let (row_r, resp) = hover_row(ui, 38.);
                    text_fit(ui, row_r.min + vec2(10., 3.), &r.name, 13.5, theme::fg(), row_r.width() - 20.);
                    text_fit(
                        ui,
                        row_r.min + vec2(10., 21.),
                        &format!("{} · {} · {}", r.provider, r.scope, r.trigger),
                        11.5,
                        theme::sub(),
                        row_r.width() - 20.,
                    );
                    resp.context_menu(|ui| {
                        if ui.button("Attach rule to draft").clicked() {
                            rule = Some((PathBuf::from(&r.path), r.name.clone()));
                            ui.close();
                        }
                    });
                    if resp.on_hover_text(&r.path).clicked() && !r.path.is_empty() {
                        open_path = Some(PathBuf::from(&r.path));
                    }
                }
            });
            ui.add_space(10.);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_label(ui, &format!("Plugins  {}", self.hub.plugins.len()));
                for p in &self.hub.plugins {
                    if !p.name.to_lowercase().contains(&q) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            3.5,
                            if p.active { theme::green() } else { theme::sub().gamma_multiply(0.6) },
                        );
                        ui.label(RichText::new(&p.name).size(13.5).color(theme::fg()));
                        ui.label(RichText::new(format!("v{} · {}", p.version, p.state)).size(12.).color(theme::sub()));
                    });
                }
            });
            ui.add_space(10.);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_label(ui, &format!("Skills  {}", self.hub.skills.len()));
                let mut shown = 0;
                for s in &self.hub.skills {
                    if !q.is_empty()
                        && !s.name.to_lowercase().contains(&q)
                        && !s.description.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let (row_r, resp) = hover_row(ui, 38.);
                    text_fit(
                        ui,
                        row_r.min + vec2(10., 3.),
                        &format!("/{}", s.name),
                        13.5,
                        theme::primary(),
                        row_r.width() - 80.,
                    );
                    ui.painter().text(
                        pos2(row_r.right() - 10., row_r.top() + 11.),
                        Align2::RIGHT_CENTER,
                        &s.scope,
                        FontId::proportional(11.),
                        theme::sub(),
                    );
                    text_fit(ui, row_r.min + vec2(10., 21.), &s.description, 11.5, theme::sub(), row_r.width() - 20.);
                    resp.context_menu(|ui| {
                        if ui.button("Use skill in draft").clicked() {
                            skill = Some(s.name.clone());
                            ui.close();
                        }
                    });
                    if resp.on_hover_text(&s.description).clicked() && !s.path.is_empty() {
                        open_path = Some(PathBuf::from(&s.path));
                    }
                    shown += 1;
                    if shown >= 150 {
                        ui.label(RichText::new("Showing the first 150 skills. Search to narrow the list.").color(theme::sub()));
                        break;
                    }
                }
            });
        });
        if let Some((path, name)) = rule {
            let before = self.attachments.len();
            self.attach_path(&path, name);
            if self.attachments.len() > before {
                self.goto_view(View::Sessions);
                self.focus_prompt = true;
            }
        } else if let Some(name) = skill {
            self.draft = slash_menu::insert_into_draft(&self.draft, &name, true);
            self.goto_view(View::Sessions);
            self.focus_prompt = true;
        } else if let Some(path) = open_path {
            self.open_file_in_editor(path);
        }
    }

    fn tools_account(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("account_billing").show(ui, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_label(ui, "Devin Cloud billing");
                if self.cloud.loading && !self.cloud.snap.connected {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Syncing with Devin Cloud...").color(theme::sub()));
                    });
                } else if !self.cloud.snap.connected && !self.cloud.snap.error.is_empty() {
                    ui.label(RichText::new(&self.cloud.snap.error).color(theme::red()));
                } else {
                    let b = &self.cloud.snap.billing;
                    let percent = |v: Option<i64>| v.map(|v| format!("{v}% left")).unwrap_or_default();
                    if let Some(rem) = b.daily_quota_pct.or(b.weekly_quota_pct) {
                        let used = (100 - rem).clamp(0, 100);
                        let q_label = if b.daily_quota_pct.is_some() { "Daily quota" } else { "Weekly quota" };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(q_label).size(12.5).color(theme::sub()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(format!("{used}% used")).font(semi(12.5)).color(theme::fg()));
                            });
                        });
                        let (bar_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
                        ui.painter().rect_filled(bar_r, 3, theme::tint(if theme::is_light() { 22 } else { 18 }));
                        let fill_w = bar_r.width() * (used as f32 / 100.);
                        if fill_w > 0. {
                            ui.painter().rect_filled(rect(bar_r.min, fill_w, 6.), 3, theme::primary());
                        }
                        ui.add_space(10.);
                    }
                    key_values(
                        ui,
                        "billing_grid",
                        &[
                            ("Organization", b.org_name.clone()),
                            ("Plan", b.plan_name.clone()),
                            (
                                "Subscription",
                                format!("{} {}", b.subscription_slug, b.subscription_status)
                                    .trim()
                                    .to_string(),
                            ),
                            ("Daily quota", percent(b.daily_quota_pct)),
                            ("Weekly quota", percent(b.weekly_quota_pct)),
                            ("Quota reset", b.reset_label.clone()),
                            ("Flex credits", b.available_flex_credits.to_string()),
                            ("Overage balance", format!("${:.2}", b.overage_dollars)),
                            ("Credit balance", format!("{:.2} ACUs", b.credit_balance)),
                            (
                                "Usage, last 6 months",
                                format!("{:.2} ACUs · ${:.2}", b.total_acus, b.total_dollars),
                            ),
                            (
                                "Models",
                                format!("{} enabled of {}", b.enabled_models_count, b.total_client_models),
                            ),
                        ],
                    );
                }
            });
            ui.add_space(10.);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_label(ui, "Account");
                match &self.auth {
                    agent::Auth::Ready(info) => {
                        key_values(
                            ui,
                            "identity_grid",
                            &[
                                ("Name", info.name.clone()),
                                ("Email", info.email.clone()),
                                ("Tier", info.tier.clone()),
                                ("Team", info.team_membership.clone()),
                                ("Allowed models", info.allowed_models.clone()),
                                ("API server", info.api_server.clone()),
                                ("Devin web", info.devin_webapp.clone()),
                                ("Agent binary", info.binary_source.clone()),
                                ("Agent version", self.hub.agent_version.clone()),
                            ],
                        );
                        ui.add_space(10.);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("Open usage in browser").color(theme::on_primary()))
                                        .fill(theme::primary())
                                        .corner_radius(7),
                                )
                                .clicked()
                            {
                                cloud::open_url("https://app.devin.ai/settings/usage");
                            }
                            if ui.button("Refresh").clicked() {
                                self.auth = agent::Auth::check(self.ctx.clone(), false);
                                self.cloud.refresh(self.ctx.clone());
                            }
                            if ui
                                .add(
                                    Button::new(RichText::new("Sign out").color(theme::red()))
                                        .fill(theme::red().gamma_multiply(0.12))
                                        .stroke(Stroke::new(1., theme::red().gamma_multiply(0.35)))
                                        .corner_radius(7),
                                )
                                .clicked()
                            {
                                self.auth = agent::Auth::logout(self.ctx.clone());
                                self.notice = "Signed out of Devin.".into();
                            }
                        });
                    }
                    agent::Auth::Checking(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Checking your Devin sign-in...").color(theme::sub()));
                        });
                    }
                    agent::Auth::Offline => {
                        ui.label(RichText::new("You're not signed in to Devin.").color(theme::sub()));
                        if ui.button("Sign in with Devin").clicked() {
                            self.login();
                        }
                    }
                    agent::Auth::Failed(err) => {
                        ui.label(RichText::new(err).color(theme::red()));
                        if ui.button("Retry sign-in").clicked() {
                            self.login();
                        }
                    }
                }
            });
        });
    }
}
