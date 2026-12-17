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
    ui.label(RichText::new(label).font(semi(12.5)).color(FG2));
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
                ui.label(RichText::new(*key).size(12.5).color(SUB));
                ui.add(Label::new(RichText::new(value).size(13.).color(FG)).wrap());
                ui.end_row();
            }
        });
}

impl App {
    pub fn tools_screen(&mut self, ui: &mut Ui, area: Rect) {
        self.backdrop(ui, area);
        let col_w = (area.width() - 64.).clamp(420., 860.);
        let left = area.center().x - col_w / 2.;
        let top = area.top() + 22.;
        ui.painter().text(
            pos2(left, top + 14.),
            Align2::LEFT_CENTER,
            "Tools",
            semi(20.),
            FG,
        );

        let labels: Vec<String> = TABS
            .iter()
            .map(|tab| match tab {
                ToolsTab::Mcp => format!("MCP servers  {}", self.hub.mcp_servers.len()),
                ToolsTab::Models => format!("Models  {}", self.catalog.models.len()),
                ToolsTab::RulesSkills => {
                    format!("Rules & skills  {}", self.hub.rules.len() + self.hub.skills.len())
                }
                ToolsTab::Account => "Account & billing".to_string(),
            })
            .collect();
        let active = TABS.iter().position(|t| *t == self.tools_tab).unwrap_or(0);
        if let Some(i) = segmented(ui, pos2(left, top + 40.), &labels, active, "tools_tabs") {
            self.tools_tab = TABS[i];
        }

        let refresh_r = rect(pos2(left + col_w - 34., top), 34., 30.);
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
        art::glyph_resp(ui, refresh_r.center(), '\u{e72c}', 12.5, FG2, &refresh);

        // Switching tabs fades the new tab's content up into place.
        let tab_index = TABS.iter().position(|t| *t == self.tools_tab).unwrap_or(0);
        let t = motion::appear(ui.ctx(), ui.scope_id().with(("tools_tab", tab_index)), motion::OPEN);
        let body_r = Rect::from_min_max(pos2(left, top + 86.), pos2(left + col_w, area.bottom() - 16.));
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
            ui.label(RichText::new(&self.hub.last_error).color(RED));
        }
        if self.hub.mcp_servers.is_empty() {
            ui.label(
                RichText::new(if self.hub.loading {
                    "Loading MCP servers..."
                } else {
                    "No MCP servers configured"
                })
                .color(SUB),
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
                            Color32::from_gray(110)
                        } else {
                            match s.status.as_str() {
                                "connected" => GREEN,
                                "connecting" => AMBER,
                                "error" => RED,
                                _ => SUB,
                            }
                        };
                        let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4., color);
                        ui.label(RichText::new(&s.id).font(semi(14.)).color(FG));
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                s.transport,
                                if s.disabled { "disabled" } else { s.status.as_str() }
                            ))
                            .size(12.)
                            .color(SUB),
                        );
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
                        ui.label(RichText::new(&s.source_path).size(12.).color(SUB));
                    }
                    if !s.error.is_empty() {
                        ui.add(
                            Label::new(
                                RichText::new(&s.error)
                                    .size(12.)
                                    .color(Color32::from_rgb(255, 150, 140)),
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
        ui.label(RichText::new(info).size(12.).color(SUB));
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
            if !self.hub.acp_models.is_empty() {
                section_label(ui, "Live switching");
                for m in &self.hub.acp_models {
                    if !q.is_empty()
                        && !m.name.to_lowercase().contains(&q)
                        && !m.value.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let (r, resp) = hover_row(ui, 32.);
                    if self.prefs.model == m.value {
                        art::glyph(ui.painter(), pos2(r.left() + 12., r.center().y), '\u{e73e}', 11., BLUE);
                    }
                    text_fit(ui, pos2(r.left() + 28., r.top() + 7.), &m.name, 13.5, FG, r.width() - 200.);
                    ui.painter().text(
                        pos2(r.right() - 12., r.center().y),
                        Align2::RIGHT_CENTER,
                        &m.value,
                        FontId::proportional(11.5),
                        SUB,
                    );
                    if resp.clicked() {
                        chosen = Some(m.value.clone());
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
                    art::glyph(ui.painter(), pos2(r.left() + 12., r.center().y), '\u{e73e}', 11., BLUE);
                }
                let pricing_w = (r.width() * 0.45).min(320.);
                text_fit(ui, pos2(r.left() + 28., r.top() + 3.), &m.name, 13.5, FG, r.width() - pricing_w - 40.);
                text_fit(ui, pos2(r.left() + 28., r.top() + 21.), &m.family, 11.5, SUB, r.width() - pricing_w - 40.);
                text_fit(
                    ui,
                    pos2(r.right() - pricing_w - 8., r.top() + 12.),
                    &m.pricing,
                    11.5,
                    SUB,
                    pricing_w,
                );
                if resp.on_hover_text(&m.id).clicked() {
                    chosen = Some(m.id.clone());
                }
                shown += 1;
                if shown >= 200 {
                    ui.label(RichText::new("Showing the first 200 matches. Search to narrow the list.").color(SUB));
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
                    text_fit(ui, row_r.min + vec2(10., 3.), &r.name, 13.5, FG, row_r.width() - 20.);
                    text_fit(
                        ui,
                        row_r.min + vec2(10., 21.),
                        &format!("{} · {} · {}", r.provider, r.scope, r.trigger),
                        11.5,
                        SUB,
                        row_r.width() - 20.,
                    );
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
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            3.5,
                            if p.active { GREEN } else { Color32::from_gray(110) },
                        );
                        ui.label(RichText::new(&p.name).size(13.5).color(FG));
                        ui.label(RichText::new(format!("v{} · {}", p.version, p.state)).size(12.).color(SUB));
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
                        BLUE,
                        row_r.width() - 80.,
                    );
                    ui.painter().text(
                        pos2(row_r.right() - 10., row_r.top() + 11.),
                        Align2::RIGHT_CENTER,
                        &s.scope,
                        FontId::proportional(11.),
                        SUB,
                    );
                    text_fit(ui, row_r.min + vec2(10., 21.), &s.description, 11.5, SUB, row_r.width() - 20.);
                    if resp.on_hover_text(&s.description).clicked() && !s.path.is_empty() {
                        open_path = Some(PathBuf::from(&s.path));
                    }
                    shown += 1;
                    if shown >= 150 {
                        ui.label(RichText::new("Showing the first 150 skills. Search to narrow the list.").color(SUB));
                        break;
                    }
                }
            });
        });
        if let Some(path) = open_path {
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
                        ui.label(RichText::new("Syncing with Devin Cloud...").color(SUB));
                    });
                } else if !self.cloud.snap.connected && !self.cloud.snap.error.is_empty() {
                    ui.label(RichText::new(&self.cloud.snap.error).color(RED));
                } else {
                    let b = &self.cloud.snap.billing;
                    let percent = |v: Option<i64>| v.map(|v| format!("{v}% left")).unwrap_or_default();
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
                            if ui.button("Open usage in browser").clicked() {
                                cloud::open_url("https://app.devin.ai/settings/usage");
                            }
                            if ui.button("Refresh").clicked() {
                                self.auth = agent::Auth::check(self.ctx.clone(), false);
                                self.cloud.refresh(self.ctx.clone());
                            }
                            if ui.button("Sign out").clicked() {
                                self.auth = agent::Auth::logout(self.ctx.clone());
                                self.notice = "Signed out of Devin.".into();
                            }
                        });
                    }
                    agent::Auth::Checking(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Checking your Devin sign-in...").color(SUB));
                        });
                    }
                    agent::Auth::Offline => {
                        ui.label(RichText::new("You're not signed in to Devin.").color(SUB));
                        if ui.button("Sign in with Devin").clicked() {
                            self.login();
                        }
                    }
                    agent::Auth::Failed(err) => {
                        ui.label(RichText::new(err).color(RED));
                        if ui.button("Retry sign-in").clicked() {
                            self.login();
                        }
                    }
                }
            });
        });
    }
}

