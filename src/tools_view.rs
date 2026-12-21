use super::*;
use ToolsTab::*;
use snapicon::Icon;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum ToolsTab {
    #[default]
    Mcp,
    Models,
    RulesSkills,
    Account,
    Plugins,
    Skills,
    Rules,
}

impl ToolsTab {
    pub(super) fn for_theme(self) -> Self {
        match (theme::desktop(), self) {
            (true, RulesSkills) => Rules,
            (false, Plugins | Skills | Rules) => RulesSkills,
            _ => self,
        }
    }
}

const CUSTOMIZE: &[(ToolsTab, Icon, &str, &str)] = &[
    (Plugins, Icon::Folder, "Plugins", "plugins"),
    (Skills, Icon::Zap, "Skills", "skills"),
    (Mcp, Icon::Wrench, "MCPs", "mcps"),
    (Rules, Icon::FileText, "Rules", "rules"),
    (Models, Icon::Sparkles, "Models", ""),
    (Account, Icon::Gauge, "Account & billing", ""),
];

pub(super) const HOSTED: &[(Icon, &str, &str)] = &[
    (Icon::Code, "Hooks", "/customize?tab=hooks"),
    (Icon::Users, "Subagents", "/customize?tab=subagents"),
    (Icon::BookOpen, "Memory", "/customize?tab=memory"),
    (Icon::Cloud, "Cloud Setup", "/customize?tab=cloud-setup"),
];

fn navigation_item(ui: &mut Ui, compact: bool, icon: Icon, label: &str, active: bool) -> Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    selection_fill(ui, row, &response, active);
    art::icon_resp(
        ui,
        row.left_center() + vec2(17., 0.),
        icon,
        14.,
        theme::fg2(),
        &response,
    );
    if compact {
        return response.on_hover_text(label);
    }
    centered_label(
        ui,
        row.left_center() + vec2(34., 0.),
        label,
        FontId::proportional(14.),
        theme::fg(),
        row.width() - 40.,
    );
    response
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
        self.tools_tab = self.tools_tab.for_theme();
        if theme::desktop() {
            self.customize_screen(ui, area);
            return;
        }
        self.backdrop(ui, area);
        let col_w = (area.width() - 48.).min(1020.);
        let margin = 18.;
        let shell = Rect::from_min_max(
            pos2(area.center().x - col_w / 2., area.top() + margin),
            pos2(area.center().x + col_w / 2., area.bottom() - margin),
        );
        let hdr_h = 98.;
        let hdr_r = rect(shell.min, shell.width(), hdr_h);
        let p = ui.painter().clone();
        {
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
            [
                pos2(hdr_r.left(), hdr_r.bottom()),
                pos2(hdr_r.right(), hdr_r.bottom()),
            ],
            Stroke::new(1., theme::border_subtle()),
        );
        let padding = if shell.width() < 420. { 12. } else { 24. };
        let left = shell.left() + padding;
        let top = shell.top() + hdr_h - 82.;
        snapicon::paint(
            &p,
            pos2(left + 9., top + 13.),
            snapicon::Icon::Wrench,
            15.,
            theme::primary(),
            0.,
        );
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
                RulesSkills | Plugins | Skills | Rules if compact => "Rules & skills".into(),
                ToolsTab::Account if compact => "Billing".into(),
                ToolsTab::Mcp => format!("MCP servers  {}", self.hub.mcp_servers.len()),
                ToolsTab::Models => format!("Models  {}", self.catalog.models.len()),
                RulesSkills | Plugins | Skills | Rules => {
                    format!(
                        "Rules & skills  {}",
                        self.hub.rules.len() + self.hub.skills.len()
                    )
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
                        if ui.selectable_label(self.tools_tab == tab, label).clicked() {
                            self.open_tools(tab);
                        }
                    }
                });
        } else if let Some(i) = segmented(ui, pos2(left, top + 48.), &labels, active, "tools_tabs")
        {
            self.open_tools(TABS[i]);
        }

        let refresh_r = rect(pos2(shell.right() - padding - 34., top + 2.), 34., 30.);
        pill(ui, refresh_r);
        let refresh = hit(ui, refresh_r.shrink(2.), "tools_refresh")
            .on_hover_text("Refresh MCP servers, models, skills and billing");
        if refresh.clicked() {
            self.refresh_tools();
        }
        art::glyph_resp(
            ui,
            refresh_r.center(),
            '\u{e72c}',
            12.5,
            theme::fg2(),
            &refresh,
        );

        // Switching tabs fades the new tab's content up into place.
        let tab_index = TABS.iter().position(|t| *t == self.tools_tab).unwrap_or(0);
        let t = motion::appear(
            ui.ctx(),
            ui.scope_id().with(("tools_tab", tab_index)),
            motion::OPEN,
        );
        let body_r = Rect::from_min_max(
            pos2(left, hdr_r.bottom() + 14.),
            pos2(shell.right() - padding, shell.bottom() - 16.),
        );
        let mut body = child(ui, body_r.translate(vec2(0., (1. - t) * 10.)), "tools_body");
        body.multiply_opacity(t);
        self.tool_content(&mut body, false);
    }

    fn tool_content(&mut self, body: &mut Ui, focus_filter: bool) {
        match self.tools_tab {
            Mcp => self.tools_mcp(body),
            Models => self.tools_models(body),
            Plugins => self.installed_plugins(body, focus_filter),
            RulesSkills | Skills | Rules => self.tools_rules_skills(body),
            Account => self.tools_account(body),
        }
    }

    fn refresh_tools(&mut self) {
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

    fn customize_screen(&mut self, ui: &mut Ui, area: Rect) {
        let compact = area.width() < 700. || self.prefs.desktop.compact_tools;
        let side = rect(area.min, if compact { 52. } else { 300. }, area.height());
        let p = ui.painter().clone();
        p.vline(
            side.right(),
            side.y_range(),
            Stroke::new(1., theme::border_subtle()),
        );
        if !compact {
            p.text(
                side.min + vec2(15., 21.),
                Align2::LEFT_CENTER,
                "Customizations",
                semi(14.),
                theme::fg(),
            );
            let inbox = hit(
                ui,
                rect(side.right_top() + vec2(-36., 7.), 28., 28.),
                "customize_inbox",
            )
            .on_hover_text("Inbox");
            art::icon_resp(
                ui,
                inbox.rect.center(),
                Icon::Inbox,
                16.,
                theme::fg2(),
                &inbox,
            );
            if inbox.clicked() {
                self.desktop.inbox = true;
            }
        }
        let mut nav = child(
            ui,
            Rect::from_min_max(
                side.min + vec2(0., if compact { 8. } else { 45. }),
                side.max - vec2(0., 8.),
            ),
            "customize_sidebar",
        );
        nav.spacing_mut().scroll.bar_outer_margin = 1.;
        ScrollArea::vertical()
            .id_salt("customizations")
            .content_margin(Margin::symmetric(8, 0))
            .auto_shrink([false, false])
            .show(&mut nav, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let (primary, extra) = CUSTOMIZE.split_at(4);
                for &(tab, icon, name, _) in primary {
                    if navigation_item(ui, compact, icon, name, self.tools_tab == tab).clicked() {
                        self.open_tools(tab);
                    }
                    let hosted = match tab {
                        Mcp => &HOSTED[..1],
                        Rules => &HOSTED[1..],
                        _ => continue,
                    };
                    for &(icon, name, path) in hosted {
                        if navigation_item(ui, compact, icon, name, false)
                            .on_hover_text("Open in Devin Cloud")
                            .clicked()
                        {
                            self.browse(&format!("{}{path}", account::DEVIN_WEB));
                        }
                    }
                }
                if !compact {
                    ui.add_space(4.);
                    let (header, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                    centered_label(
                        ui,
                        header.left_center() + vec2(10., 0.),
                        &if self.hub.plugins.is_empty() {
                            "Installed".to_owned()
                        } else {
                            format!("Installed  {}", self.hub.plugins.len())
                        },
                        semi(13.),
                        theme::fg(),
                        header.width() - 42.,
                    );
                    let plus = Rect::from_center_size(
                        header.right_center() - vec2(16., 0.),
                        vec2(24., 24.),
                    );
                    let add = hit(ui, plus, "install_plugin")
                        .on_hover_text("Install plugins in Devin Cloud");
                    art::icon_resp(ui, plus.center(), Icon::Plus, 14., theme::fg2(), &add);
                    if add.clicked() {
                        self.browse(&format!(
                            "{}/customize?tab=plugins&scope=personal&browse=true",
                            account::DEVIN_WEB
                        ));
                    }
                    let mut selected = None;
                    for plugin in &self.hub.plugins {
                        let active = self.tools_tab == Plugins && self.skill_filter == plugin.name;
                        if navigation_item(ui, false, Icon::Folder, &plugin.name, active).clicked()
                        {
                            selected = Some(plugin.name.clone());
                        }
                    }
                    if let Some(name) = selected {
                        self.open_tools(Plugins);
                        self.skill_filter = name;
                    }
                }
                ui.separator();
                for &(tab, icon, name, _) in extra {
                    if navigation_item(ui, compact, icon, name, self.tools_tab == tab).clicked() {
                        self.open_tools(tab);
                    }
                }
            });
        let (_, _, name, slug) = CUSTOMIZE
            .iter()
            .find(|entry| entry.0 == self.tools_tab)
            .unwrap();
        let panel = Rect::from_min_max(side.right_top(), area.max);
        let width = (panel.width() - 32.).min(700.);
        let x = panel.center().x - width / 2.;
        let y = panel.top() + if panel.height() >= 560. { 123. } else { 30. };
        let plugins = self.tools_tab == Plugins;
        let mut focus_filter = false;
        if plugins {
            let org = &self.cloud.snap.billing.org_name;
            let prefix = if width >= 365. {
                "Install plugins for"
            } else {
                "Plugins"
            };
            let title =
                centered_label(ui, pos2(x, y), prefix, semi(17.), theme::fg(), width - 190.);
            let picker = rect(title.right_center() + vec2(4., -14.), 80., 28.);
            let scope =
                hit(ui, picker, "plugin_scope").on_hover_text("Choose where to install plugins");
            let color = if theme::is_light() {
                theme::primary()
            } else {
                Color32::from_rgb(70, 181, 255)
            };
            ui.painter().text(
                picker.left_center() + vec2(4., 0.),
                Align2::LEFT_CENTER,
                "Myself",
                semi(17.),
                color,
            );
            art::chevron(
                ui.painter(),
                picker.right_center() - vec2(10., 0.),
                Vec2::Y,
                color,
            );
            if !org.is_empty() && width > 440. {
                let start = picker.right_center() + vec2(7., 0.);
                centered_label(
                    ui,
                    start,
                    &format!("in {org}"),
                    FontId::proportional(17.),
                    theme::fg2(),
                    x + width - start.x - 100.,
                );
            }
            motion::menu(&scope, 195., |ui| {
                for (name, target) in [("Myself", "personal"), ("Organization", "organization")] {
                    if ui.button(name).clicked() {
                        self.browse(&format!(
                            "{}/customize?tab=plugins&scope={target}&browse=true",
                            account::DEVIN_WEB
                        ));
                        ui.close();
                    }
                }
            });
            let search = hit(
                ui,
                rect(pos2(x + width - 94., y - 14.), 28., 28.),
                "customize_search",
            )
            .on_hover_text("Search plugins");
            art::icon_resp(
                ui,
                search.rect.center(),
                Icon::Search,
                15.,
                theme::fg2(),
                &search,
            );
            focus_filter = search.clicked();
        } else {
            centered_label(ui, pos2(x, y), name, semi(17.), theme::fg(), width - 90.);
        }
        let refresh_x = x + width - if slug.is_empty() { 30. } else { 60. };
        let refresh = hit(
            ui,
            rect(pos2(refresh_x, y - 14.), 28., 28.),
            "customize_refresh",
        )
        .on_hover_text("Refresh");
        art::icon_resp(
            ui,
            refresh.rect.center(),
            Icon::Refresh,
            16.,
            theme::fg2(),
            &refresh,
        );
        if refresh.clicked() {
            self.refresh_tools();
        }
        if !slug.is_empty() {
            let manage = hit(
                ui,
                rect(pos2(x + width - 30., y - 14.), 28., 28.),
                "customize_manage",
            )
            .on_hover_text(format!("Manage {name} in Devin Cloud"));
            art::icon_resp(
                ui,
                manage.rect.center(),
                Icon::Plus,
                16.,
                theme::fg2(),
                &manage,
            );
            if manage.clicked() {
                let query = if plugins {
                    "plugins&scope=personal&browse=true"
                } else {
                    slug
                };
                self.browse(&format!("{}/customize?tab={query}", account::DEVIN_WEB));
            }
        }
        let bounds = Rect::from_min_max(
            pos2(x, y + if plugins { 23. } else { 30. }),
            pos2(x + width, panel.bottom() - 16.),
        );
        let mut body = child(ui, bounds, "customize_content");
        // Filters use the centered column. The list also scrolls in the side margins.
        let viewport = Rect::from_x_y_ranges(panel.x_range(), bounds.y_range());
        body.set_clip_rect(viewport.intersect(ui.clip_rect()));
        self.tool_content(&mut body, focus_filter);
    }

    fn tool_list(ui: &mut Ui, id: impl std::hash::Hash, contents: impl FnOnce(&mut Ui)) {
        let bounds = ui.available_rect_before_wrap();
        let pane = Rect::from_x_y_ranges(ui.clip_rect().x_range(), bounds.y_range());
        let mut list = child(ui, pane, "tool_list");
        let scroll = ScrollArea::vertical().id_salt(id);
        scroll_column(&mut list, scroll, bounds.width(), contents);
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
        Self::tool_list(ui, "mcp_list", |ui| {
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
        Self::tool_list(ui, "models_list", |ui| {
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

    fn installed_plugins(&mut self, ui: &mut Ui, focus_filter: bool) {
        ui.label(RichText::new("Bundles of skills, rules, hooks, MCPs, and subagents installed across cloud and local").size(13.).color(theme::fg2()));
        ui.add_space(18.);
        let search_id = ui.make_persistent_id("plugin_search");
        if focus_filter
            || !self.skill_filter.is_empty()
            || ui.data(|data| data.get_temp::<bool>(search_id).unwrap_or_default())
        {
            let (field, _) =
                ui.allocate_exact_size(vec2(ui.available_width().min(360.), 30.), Sense::hover());
            let search = search_field(ui, field, &mut self.skill_filter, "Search plugins");
            if focus_filter {
                search.request_focus();
            }
            let focused = search.has_focus() || focus_filter;
            ui.data_mut(|data| data.insert_temp(search_id, focused));
            ui.add_space(12.);
        }
        let filter = self.skill_filter.trim().to_lowercase();
        let plugins: Vec<_> = self
            .hub
            .plugins
            .iter()
            .filter(|plugin| plugin.name.to_lowercase().contains(&filter))
            .collect();
        Self::tool_list(
            ui,
            "installed_plugins",
            |ui| {
                let columns = if ui.available_width() >= 540. { 2 } else { 1 };
                ui.spacing_mut().item_spacing = vec2(28., 2.);
                if plugins.is_empty() {
                    if self.hub.loading {
                        let fill = theme::desktop_card();
                        let (heading, _) = ui.allocate_exact_size(vec2(96., 20.), Sense::hover());
                        ui.painter().rect_filled(heading, 6, fill);
                        ui.add_space(10.);
                        for _ in 0..2 {
                            ui.columns(columns, |panes| {
                                for pane in panes {
                                    let (row, _) = pane.allocate_exact_size(
                                        vec2(pane.available_width(), 52.),
                                        Sense::hover(),
                                    );
                                    let start = row.left_center() - vec2(0., 18.);
                                    pane.painter().rect_filled(rect(start, 36., 36.), 8, fill);
                                    for (dy, fraction) in [(3., 0.39), (23., 0.61)] {
                                        pane.painter().rect_filled(
                                            rect(
                                                start + vec2(46., dy),
                                                (row.width() - 46.).max(0.) * fraction,
                                                12.,
                                            ),
                                            4,
                                            fill,
                                        );
                                    }
                                }
                            });
                        }
                    } else if !self.hub.ready && !self.hub.last_error.is_empty() {
                        ui.colored_label(theme::red(), &self.hub.last_error);
                    } else if !filter.is_empty() {
                        ui.label("No matching plugins");
                    } else {
                        ui.label("No installed plugins found");
                    }
                }
                if !plugins.is_empty() {
                    ui.label(
                        RichText::new(format!("Installed  {}", plugins.len())).font(semi(14.)),
                    );
                    ui.add_space(10.);
                }
                for pair in plugins.chunks(columns) {
                    ui.columns(columns, |panes| {
                        for (pane, plugin) in panes.iter_mut().zip(pair) {
                            let (row, _) = pane.allocate_exact_size(
                                vec2(pane.available_width(), 52.),
                                Sense::hover(),
                            );
                            let tile = Rect::from_center_size(
                                row.left_center() + vec2(18., 0.),
                                vec2(36., 36.),
                            );
                            pane.painter().rect_filled(tile, 8, theme::desktop_card());
                            snapicon::paint(
                                pane.painter(),
                                tile.center(),
                                Icon::Folder,
                                18.,
                                theme::fg2(),
                                0.,
                            );
                            let start = row.left_center() + vec2(46., 0.);
                            let color = if plugin.active {
                                theme::green()
                            } else {
                                theme::sub()
                            };
                            pane.painter()
                                .circle_filled(start + vec2(4., 10.), 3.5, color);
                            centered_label(
                                pane,
                                start - vec2(0., 10.),
                                &plugin.name,
                                semi(14.),
                                theme::fg(),
                                row.width() - 56.,
                            );
                            let status = if plugin.version.is_empty() {
                                plugin.state.clone()
                            } else if plugin.state.is_empty() {
                                format!("v{}", plugin.version)
                            } else {
                                format!("v{} · {}", plugin.version, plugin.state)
                            };
                            centered_label(
                                pane,
                                start + vec2(15., 10.),
                                &status,
                                FontId::proportional(12.),
                                theme::fg2(),
                                row.width() - 70.,
                            );
                        }
                    });
                }
            },
        );
    }

    fn tools_rules_skills(&mut self, ui: &mut Ui) {
        let (search_r, _) =
            ui.allocate_exact_size(vec2(ui.available_width().min(360.), 30.), Sense::hover());
        let hint = match self.tools_tab {
            Rules => "Search rules",
            Skills => "Search skills",
            _ => "Search rules, plugins and skills",
        };
        search_field(ui, search_r, &mut self.skill_filter, hint);
        if !self.hub.ready && !self.hub.last_error.is_empty() {
            ui.label(RichText::new(&self.hub.last_error).color(theme::red()));
        }
        ui.add_space(10.);
        let q = self.skill_filter.to_lowercase();
        let mut rule = None;
        let mut skill = None;
        let mut open_path: Option<PathBuf> = None;
        Self::tool_list(
            ui,
            ("rules_skills", hint),
            |ui| {
                if matches!(self.tools_tab, RulesSkills | Rules) {
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section_label(ui, &format!("Rules  {}", self.hub.rules.len()));
                        for r in &self.hub.rules {
                            if !q.is_empty() && !r.name.to_lowercase().contains(&q) {
                                continue;
                            }
                            let (row_r, resp) = hover_row(ui, 38.);
                            text_fit(
                                ui,
                                row_r.min + vec2(10., 3.),
                                &r.name,
                                13.5,
                                theme::fg(),
                                row_r.width() - 20.,
                            );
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
                }
                if self.tools_tab == RulesSkills {
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section_label(ui, &format!("Plugins  {}", self.hub.plugins.len()));
                        for p in &self.hub.plugins {
                            if !p.name.to_lowercase().contains(&q) {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                                ui.painter().circle_filled(
                                    dot.center(),
                                    3.5,
                                    if p.active {
                                        theme::green()
                                    } else {
                                        theme::sub().gamma_multiply(0.6)
                                    },
                                );
                                ui.label(RichText::new(&p.name).size(13.5).color(theme::fg()));
                                ui.label(
                                    RichText::new(format!("v{} · {}", p.version, p.state))
                                        .size(12.)
                                        .color(theme::sub()),
                                );
                            });
                        }
                    });
                    ui.add_space(10.);
                }
                if matches!(self.tools_tab, RulesSkills | Skills) {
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
                            text_fit(
                                ui,
                                row_r.min + vec2(10., 21.),
                                &s.description,
                                11.5,
                                theme::sub(),
                                row_r.width() - 20.,
                            );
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
                                ui.label(
                                    RichText::new(
                                        "Showing the first 150 skills. Search to narrow the list.",
                                    )
                                    .color(theme::sub()),
                                );
                                break;
                            }
                        }
                    });
                }
            },
        );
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
        Self::tool_list(ui, "account_billing", |ui| {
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
