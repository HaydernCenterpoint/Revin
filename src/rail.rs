//! Left icon rail like the Devin app's: Home, Bots, Search, Review and More on top,
//! Help, Settings and the account avatar at the bottom. It also draws the Bots and Review panels.
use super::*;
use account::SettingsTab;

pub const RAIL_W: f32 = 52.;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SidePanel {
    #[default]
    Sessions,
    Bots,
    Review,
}

impl App {
    // Keep room for sessions on Board and Split while the rail expands.
    fn compact_navigation(&self) -> bool {
        theme::desktop() && matches!(self.view, View::Board | View::Split) && !self.desktop_shell()
    }

    /// One unified sidebar item: icon stays anchored at x = RAIL_W / 2 while the pill and label expand smoothly.
    fn sidebar_item(
        &self,
        ui: &mut Ui,
        r: Rect,
        row_y: f32,
        icon: snapicon::Icon,
        label: &str,
        active: bool,
        expand_t: f32,
    ) -> Response {
        let row_w = (r.width() - 16.).max(36.);
        let height = if self.compact_navigation() {
            24.
        } else if self.desktop_shell() {
            36.
        } else {
            32.
        };
        let row = rect(pos2(r.left() + 8., row_y - height * 0.5), row_w, height);
        let mut resp = ui
            .interact(row, ui.scope_id().with(("rail", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if expand_t < 0.5 {
            resp = resp.on_hover_text(label);
        }
        resp.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, label));
        selection_fill(ui, row, &resp, active);
        if active {
            let marker = Rect::from_center_size(row.left_center() + vec2(2., 0.), vec2(3., 16.));
            ui.painter().rect_filled(marker, 2, theme::primary());
        }
        let ink = if active { theme::primary() } else { theme::sub() };
        let icon_c = pos2(r.left() + RAIL_W * 0.5, row_y);
        art::icon_resp(ui, icon_c, icon, 15.5, ink, &resp);
        let label_alpha = ((expand_t - 0.15) / 0.85).clamp(0., 1.);
        if label_alpha > 0.01 && row.width() > 54. {
            ui.painter().text(
                pos2(r.left() + 46., row_y),
                Align2::LEFT_CENTER,
                label,
                if active { semi(13.) } else { FontId::proportional(13.) },
                theme::fg().gamma_multiply(label_alpha),
            );
        }
        resp
    }

    pub fn show_panel(&mut self, panel: SidePanel) {
        self.side_panel = panel;
        self.sidebar = true;
        if !matches!(
            self.view,
            View::Sessions | View::Tools | View::Settings | View::Browser
        ) || theme::desktop()
        {
            self.goto_view(View::Sessions);
        }
        self.desktop.sidebar_overlay = self.needs_sidebar_overlay();
    }

    pub fn rail(&mut self, ui: &mut Ui, r: Rect) {
        self.unified_sidebar(ui, r, 0.);
    }

    /// Shared sidebar rendered at both 52 px (icon-only) and 300 px (icons + labels + sessions list).
    pub fn unified_sidebar(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) {
        // Only force space for the list on session views. At high zoom the
        // Home footer should come directly after navigation.
        let min_height = if self.compact_navigation() && r.width() >= 180. {
            510.
        } else if self.desktop_shell() {
            // Six rows above the divider and four controls in the footer.
            234. + 158.
        } else {
            374.
        };
        if r.height() < min_height {
            let mut rail = child(ui, r, "short_rail");
            ScrollArea::vertical()
                .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut rail, |ui| {
                    let (content, _) =
                        ui.allocate_exact_size(vec2(r.width(), min_height), Sense::hover());
                    self.sidebar_content(ui, content, expand_t);
                });
        } else {
            self.sidebar_content(ui, r, expand_t);
        }
    }

    fn sidebar_content(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) {
        let expand_t = expand_t.clamp(0., 1.);
        let desktop = self.desktop_shell();
        let background = if desktop {
            theme::window_bar()
        } else {
            theme::chrome()
        };
        ui.painter().rect_filled(r, 0, background);
        ui.painter().line_segment(
            [r.right_top(), r.right_bottom()],
            Stroke::new(1., theme::border_subtle()),
        );
        let nav_bottom = self.rail_navigation(ui, r, expand_t);
        self.sidebar_footer(ui, r, expand_t, nav_bottom, background);
    }

    fn rail_navigation(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) -> f32 {
        let desktop = self.desktop_shell();
        let x = r.left() + RAIL_W * 0.5;
        let (top, step, bottom) = if self.compact_navigation() {
            (20., 30., 18.)
        } else if desktop {
            (22., 38., 22.)
        } else {
            (24., 34., 22.)
        };
        let mut row_y = r.top() + top;
        {
            let alerts = self.desktop.alerts.iter().any(|a| !a.read) || (desktop && self.cloud.snap.bots.iter()
                .any(|b| !b.archived && !b.hidden && (b.is_unread || b.has_unseen_asks)));
            let active = if self.side_panel == SidePanel::Review && self.sidebar && self.view == View::Sessions {
                View::Review
            } else { self.view };
            let nav = rect(r.min, r.width()-1., top + step * if desktop {4.5} else {5.5});
            self.native.navigation(ui, nav, active, desktop, alerts);
        }
        let home_active = self.view == View::Sessions
            && self.side_panel == SidePanel::Sessions
            && (!self.chatting || desktop);
        if self
            .sidebar_item(
                ui,
                r,
                row_y,
                snapicon::Icon::Home,
                "Home",
                home_active,
                expand_t,
            )
            .clicked()
        {
            self.open_new();
            self.side_panel = SidePanel::Sessions;
            self.goto_view(View::Sessions);
        }
        row_y += step;
        if self
            .sidebar_item(
                ui,
                r,
                row_y,
                snapicon::Icon::Bot,
                "Bots",
                self.view == View::Bots,
                expand_t,
            )
            .clicked()
        {
            self.open_bots_page();
        }
        row_y += step;
        if self
            .sidebar_item(
                ui,
                r,
                row_y,
                snapicon::Icon::Search,
                if desktop { "Search" } else { "Sessions" },
                self.view == View::Board,
                expand_t,
            )
            .clicked()
        {
            if desktop {
                self.open_command_palette();
            } else {
                self.goto_view(View::Board);
                self.focus_search = true;
            }
        }
        row_y += step;
        if desktop {
            if self
                .sidebar_item(
                    ui,
                    r,
                    row_y,
                    snapicon::Icon::ShieldCheck,
                    "Security",
                    self.view == View::Security,
                    expand_t,
                )
                .clicked()
            {
                self.goto_view(View::Security);
            }
            row_y += step;
            let bell = pos2(x, row_y);
            if self
                .sidebar_item(
                    ui,
                    r,
                    row_y,
                    snapicon::Icon::Bell,
                    "Notifications",
                    self.desktop.inbox,
                    expand_t,
                )
                .clicked()
            {
                self.desktop.inbox = !self.desktop.inbox;
            }
            if self.desktop.alerts.iter().any(|a| !a.read)
                || self
                    .cloud
                    .snap
                    .bots
                    .iter()
                    .any(|b| !b.archived && !b.hidden && (b.is_unread || b.has_unseen_asks))
            {
                ui.painter()
                    .circle_filled(bell + vec2(7., -7.), 3., theme::primary());
            }
            row_y += step;
        } else {
            if self
                .sidebar_item(
                    ui,
                    r,
                    row_y,
                    snapicon::Icon::GitPr,
                    "Review",
                    self.sidebar && self.side_panel == SidePanel::Review,
                    expand_t,
                )
                .clicked()
            {
                self.show_panel(SidePanel::Review);
            }
            row_y += step;
            if self
                .sidebar_item(
                    ui,
                    r,
                    row_y,
                    snapicon::Icon::Clock,
                    "Automations",
                    self.view == View::Settings && self.settings_tab == SettingsTab::Automations,
                    expand_t,
                )
                .clicked()
            {
                self.open_settings(SettingsTab::Automations);
            }
            row_y += step;
            let bell = pos2(x, row_y);
            if self
                .sidebar_item(
                    ui,
                    r,
                    row_y,
                    snapicon::Icon::Bell,
                    "Inbox",
                    self.desktop.inbox,
                    expand_t,
                )
                .clicked()
            {
                self.desktop.inbox = true;
            }
            if self.desktop.alerts.iter().any(|a| !a.read) {
                ui.painter()
                    .circle_filled(bell + vec2(7., -7.), 3., theme::primary());
            }
            row_y += step;
        }
        let more = self.sidebar_item(
            ui,
            r,
            row_y,
            snapicon::Icon::More,
            "More",
            false,
            expand_t,
        );
        let mut pick = None;
        use snapicon::Icon;
        let items: &[_] = if desktop {
            &[
                (Icon::GitPr, "Review"),
                (Icon::Clock, "Automations"),
                (Icon::BookOpen, "Wiki"),
                (Icon::Globe, "Apps"),
            ]
        } else {
            &[
                (Icon::Terminal, "Command palette"),
                (Icon::ShieldCheck, "Security"),
                (Icon::BookOpen, "Wiki"),
                (Icon::Sliders, "Customize"),
                (Icon::Globe, "Apps"),
            ]
        };
        Popup::menu(&more)
            .align(if desktop {
                RectAlign::RIGHT_START
            } else {
                RectAlign::BOTTOM_START
            })
            .width(220.)
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(4)
                    .fill(theme::desktop_card()),
            )
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for &(icon, label) in items {
                    let (row_r, resp) = hover_row(ui, 30.);
                    art::icon_resp(
                        ui,
                        pos2(row_r.left() + 14., row_r.center().y),
                        icon,
                        13.,
                        theme::fg2(),
                        &resp,
                    );
                    ui.painter().text(
                        pos2(row_r.left() + 32., row_r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(13.5),
                        theme::fg(),
                    );
                    if resp.clicked() {
                        pick = Some(label);
                        ui.close();
                    }
                }
            });
        match pick {
            Some("Review") => self.goto_view(View::Review),
            Some("Automations") => self.open_settings(SettingsTab::Automations),
            Some("Command palette") => self.open_command_palette(),
            Some("Security") => self.goto_view(View::Security),
            Some("Wiki") => self.goto_view(View::Wiki),
            Some("Apps") => self.goto_view(View::Apps),
            Some("Customize") => self.open_tools(tools_view::ToolsTab::Plugins),
            Some(_) => {}
            None => {}
        }

        row_y + bottom
    }

    fn sidebar_footer(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        expand_t: f32,
        nav_bottom: f32,
        background: Color32,
    ) {
        use snapicon::Icon;
        let desktop = self.desktop_shell();
        let x = r.left() + RAIL_W * 0.5;
        let footer_top = r.bottom() - if desktop { 156. } else { 122. };
        let list_alpha = ((expand_t - 0.15) / 0.85).clamp(0., 1.);
        if list_alpha > 0.01 && r.width() > 90. && footer_top - nav_bottom > 44. {
            ui.painter().hline(
                (r.left() + 10.)..=(r.right() - 10.),
                nav_bottom,
                Stroke::new(1., theme::border_subtle().gamma_multiply(list_alpha)),
            );
            let mid_rect = Rect::from_min_max(
                pos2(r.left(), nav_bottom + 2.),
                pos2(r.right(), footer_top - 4.),
            );
            let mut mid = ui.new_child(UiBuilder::new().id_salt("sidebar_sessions").max_rect(mid_rect));
            mid.set_clip_rect(ui.clip_rect().intersect(mid_rect));
            mid.multiply_opacity(list_alpha);
            let list_top = self.sessions_header(&mut mid, mid_rect);
            self.session_list_ui(
                &mut mid,
                Rect::from_min_max(
                    pos2(mid_rect.left(), list_top),
                    mid_rect.max,
                ),
            );
        }

        ui.painter().hline(
            (r.left() + 10.)..=(r.right() - 10.),
            footer_top,
            Stroke::new(1., theme::border_subtle()),
        );
        let help = self.sidebar_item(
            ui,
            r,
            footer_top + if desktop { 23. } else { 24. },
            snapicon::Icon::HelpCircle,
            "Help",
            false,
            expand_t,
        );
        let mut help_pick = None;
        motion::menu(&help, 214., |ui| {
            for (icon, label, hint) in [
                (Icon::MessageCircle, "Contact support", ""),
                (Icon::BookOpen, "Documentation", ""),
                (Icon::Settings, "Keyboard shortcuts", "?"),
                (Icon::Clock, "Changelog", ""),
            ] {
                let (row_r, resp) = hover_row(ui, 30.);
                art::icon_resp(
                    ui,
                    pos2(row_r.left() + 14., row_r.center().y),
                    icon,
                    13.,
                    theme::fg2(),
                    &resp,
                );
                ui.painter().text(
                    pos2(row_r.left() + 32., row_r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.5),
                    theme::fg(),
                );
                if !hint.is_empty() {
                    ui.painter().text(
                        pos2(row_r.right() - 10., row_r.center().y),
                        Align2::RIGHT_CENTER,
                        hint,
                        FontId::proportional(12.),
                        theme::sub(),
                    );
                }
                if resp.clicked() {
                    help_pick = Some(label);
                    ui.close();
                }
            }
        });
        match help_pick {
            Some("Contact support") => cloud::open_url("https://docs.devin.ai/support"),
            Some("Documentation") => cloud::open_url("https://docs.devin.ai"),
            Some("Keyboard shortcuts") => self.open_settings(SettingsTab::Shortcuts),
            Some("Changelog") => cloud::open_url("https://docs.devin.ai/desktop/changelog"),
            _ => {}
        }
        if desktop
            && self
                .sidebar_item(
                    ui,
                    r,
                    r.bottom() - 95.,
                    Icon::Sliders,
                    "Customize",
                    self.view == View::Tools,
                    expand_t,
                )
                .clicked()
        {
            self.open_tools(tools_view::ToolsTab::Plugins);
        }
        let in_settings = self.view == View::Settings;
        if self
            .sidebar_item(
                ui,
                r,
                r.bottom() - if desktop { 57. } else { 64. },
                snapicon::Icon::Settings,
                "Settings",
                in_settings,
                expand_t,
            )
            .clicked()
        {
            self.open_settings(if theme::desktop() {
                SettingsTab::Desktop
            } else {
                SettingsTab::Account
            });
        }
        let (name, _) = self.user_identity();
        let avatar_y = r.bottom() - if desktop { 19. } else { 24. };
        let avatar_c = pos2(x, avatar_y);
        let av_row = rect(
            pos2(r.left() + 8., avatar_y - 18.),
            (r.width() - 16.).max(36.),
            36.,
        );
        let mut resp = ui
            .interact(av_row, ui.scope_id().with("rail_avatar"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if expand_t < 0.5 {
            resp = resp.on_hover_text(&name);
        }
        selection_fill(ui, av_row, &resp, false);
        let grow = motion::hover(ui.ctx(), &resp);
        account::avatar(ui.painter(), avatar_c, 13.5 + grow * 1.2, &name);
        let online = self.cloud.snap.connected || self.hub.ready;
        let dot = avatar_c + vec2(9.5, 9.5);
        ui.painter().circle_filled(dot, 4.5, background);
        ui.painter()
            .circle_filled(dot, 3., if online { theme::green() } else { theme::sub() });
        if list_alpha > 0.01 && av_row.width() > 64. {
            let status = if self.cloud.snap.connected {
                "Devin Cloud"
            } else if self.hub.ready {
                "Devin ACP"
            } else if self.prefs.aicore_only {
                "aicore"
            } else {
                "Offline"
            };
            text_fit_font(
                ui,
                pos2(r.left() + 46., avatar_y - 14.),
                &name,
                semi(12.5),
                theme::fg().gamma_multiply(list_alpha),
                (av_row.right() - r.left() - 54.).max(20.),
            );
            text_fit(
                ui,
                pos2(r.left() + 46., avatar_y + 1.),
                status,
                11.,
                theme::sub().gamma_multiply(list_alpha),
                (av_row.right() - r.left() - 54.).max(20.),
            );
        }
        self.account_menu(&resp);
    }

    /// Header shared by the side panels: title on the left and a hide button on the right.
    fn panel_header(&mut self, ui: &mut Ui, r: Rect, title: &str) -> f32 {
        let head_y = r.top() + 20.;
        ui.painter().text(
            pos2(r.left() + 16., head_y),
            Align2::LEFT_CENTER,
            title,
            semi(15.),
            theme::fg(),
        );
        let hide_r = Rect::from_center_size(pos2(r.right() - 16., head_y), vec2(24., 22.));
        let hide = hit(ui, hide_r, "panel_hide").on_hover_text("Hide sidebar");
        if hide.clicked() {
            self.desktop.sidebar_overlay = false;
            self.sidebar = false;
        }
        art::icon_resp(ui, hide_r.center(), snapicon::Icon::PanelLeft, 13.5, theme::fg2(), &hide);
        ui.painter().line_segment(
            [pos2(r.left() + 10., r.top() + 38.), pos2(r.right() - 10., r.top() + 38.)],
            Stroke::new(1., theme::border_subtle()),
        );
        head_y
    }

    pub fn side_panel_ui(&mut self, ui: &mut Ui, r: Rect) {
        match self.side_panel {
            SidePanel::Sessions => self.navigation(ui, r),
            SidePanel::Bots => self.bots_panel(ui, r),
            SidePanel::Review => self.review_panel(ui, r),
        }
    }

    fn panel_section(ui: &mut Ui, label: &str) {
        ui.add_space(12.);
        ui.label(RichText::new(label).font(semi(12.)).color(theme::sub()));
        ui.add_space(4.);
    }

    /// The organization's Devin bots, what needs you, and your Devin Cloud sessions.
    fn bots_panel(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, theme::chrome());
        let head_y = self.panel_header(ui, r, "Bots");
        let new_r = Rect::from_center_size(pos2(r.right() - 42., head_y), vec2(24., 22.));
        let new_btn = hit(ui, new_r, "bots_new").on_hover_text("Create or manage local bots");
        if new_btn.clicked() {
            self.open_settings(SettingsTab::Bots);
        }
        art::icon_resp(ui, new_r.center(), snapicon::Icon::Plus, 12.5, theme::fg2(), &new_btn);

        let bots = self.cloud.snap.bots.clone();
        let needs_you = !self.chat.permissions.is_empty();
        let cloud_sessions: Vec<_> = self
            .cloud
            .snap
            .sessions
            .iter()
            .filter(|s| !s.done)
            .take(12)
            .cloned()
            .collect();
        let mut list = child(
            ui,
            Rect::from_min_max(
                pos2(r.left() + 10., r.top() + 44.),
                pos2(r.right() - 10., r.bottom() - 10.),
            ),
            "bots_list",
        );
        let mut open = None;
        ScrollArea::vertical().show(&mut list, |ui| {
            ui.set_width(ui.available_width());
            Self::panel_section(ui, "Local bots");
            let (btn_r, btn_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
            ui.painter().rect_filled(btn_r, 8, theme::surface());
            ui.painter().rect_stroke(btn_r, 8, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
            ui.painter().rect_filled(btn_r, 8, motion::hover_fill(ui.ctx(), &btn_resp, 10));
            art::icon_resp(ui, pos2(btn_r.left() + 16., btn_r.center().y), snapicon::Icon::Plus, 12.5, theme::primary(), &btn_resp);
            ui.painter().text(
                pos2(btn_r.left() + 30., btn_r.center().y),
                Align2::LEFT_CENTER,
                "Manage local bots",
                semi(12.5),
                theme::fg(),
            );
            if btn_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.open_settings(SettingsTab::Bots);
            }
            ui.add_space(4.);
            for bot in self.prefs.bots.clone().into_iter().filter(|b| !b.archived) {
                let (br, bresp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                ui.painter().rect_filled(br, 9, theme::surface());
                ui.painter().rect_stroke(br, 9, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                ui.painter().rect_filled(br, 9, motion::hover_fill(ui.ctx(), &bresp, 10));
                account::avatar(ui.painter(), pos2(br.left() + 18., br.center().y), 12., &bot.name);
                text_fit_font(ui, pos2(br.left() + 36., br.top() + 6.), &bot.name, semi(13.), theme::fg(), br.width() - 44.);
                text_fit(ui, pos2(br.left() + 36., br.top() + 23.), &bot.instructions, 11.5, theme::sub(), br.width() - 44.);
                if bresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&bot.instructions).clicked() {
                    self.open_bot(bot);
                }
                ui.add_space(4.);
            }
            Self::panel_section(ui, "Cloud bots");
            if bots.is_empty() {
                let (er, eresp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
                ui.painter().rect_filled(er, 8, theme::surface());
                ui.painter().rect_stroke(er, 8, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                ui.painter().rect_filled(er, 8, motion::hover_fill(ui.ctx(), &eresp, 10));
                let label = if self.cloud.loading {
                        "Loading bots..."
                    } else {
                        "Open Bots"
                    };
                art::icon_resp(ui, pos2(er.left() + 16., er.center().y), snapicon::Icon::ExternalLink, 12., theme::primary(), &eresp);
                text_fit(ui, pos2(er.left() + 30., er.center().y - 7.5), label, 12.5, theme::fg2(), er.width() - 36.);
                if eresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.open_bots_page();
                }
            }
            for (i, bot) in bots.iter().enumerate() {
                let t = motion::appear_after(
                    ui.ctx(),
                    ui.scope_id().with(("bot", i)),
                    i as f32 * 0.04,
                    0.3,
                );
                let opacity = ui.opacity();
                ui.multiply_opacity(t);
                let (row_r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
                ui.painter().rect_filled(row_r, 9, theme::surface());
                ui.painter().rect_stroke(row_r, 9, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                ui.painter().rect_filled(row_r, 9, motion::hover_fill(ui.ctx(), &resp, 10));
                account::avatar(
                    ui.painter(),
                    pos2(row_r.left() + 18., row_r.center().y),
                    13.,
                    &bot.name,
                );
                text_fit_font(
                    ui,
                    pos2(row_r.left() + 40., row_r.top() + 6.),
                    &bot.name,
                    semi(13.),
                    theme::fg(),
                    row_r.width() - 48.,
                );
                text_fit(
                    ui,
                    pos2(row_r.left() + 40., row_r.top() + 25.),
                    &bot.description,
                    12.,
                    theme::sub(),
                    row_r.width() - 48.,
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.open_cloud_bot_page(&bot.id);
                }
                ui.add_space(4.);
                ui.set_opacity(opacity);
            }

            Self::panel_section(ui, "Needs you");
            if needs_you {
                let (row_r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
                ui.painter().rect_filled(row_r, 9, theme::amber().gamma_multiply(if theme::is_light() { 0.14 } else { 0.20 }));
                ui.painter().rect_stroke(row_r, 9, Stroke::new(1., theme::amber().gamma_multiply(0.45)), StrokeKind::Inside);
                ui.painter()
                    .circle_filled(pos2(row_r.left() + 13., row_r.center().y), 4., theme::amber());
                text_fit_font(
                    ui,
                    pos2(row_r.left() + 24., row_r.center().y - 8.),
                    &format!("{} needs permission", self.chat.title),
                    semi(12.5),
                    theme::fg(),
                    row_r.width() - 32.,
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.goto_view(View::Sessions);
                }
            } else {
                let (sr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                ui.painter().rect_filled(sr, 8, theme::surface());
                ui.painter().rect_stroke(sr, 8, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                snapicon::paint(ui.painter(), pos2(sr.left() + 15., sr.center().y), snapicon::Icon::CircleCheck, 12.5, theme::green(), 0.);
                ui.painter().text(
                    pos2(sr.left() + 28., sr.center().y),
                    Align2::LEFT_CENTER,
                    "Nothing waiting on you",
                    FontId::proportional(12.5),
                    theme::sub(),
                );
            }

            Self::panel_section(ui, "Sessions");
            if cloud_sessions.is_empty() {
                ui.label(RichText::new("No Devin Cloud sessions").size(12.5).color(theme::sub()));
            }
            for session in &cloud_sessions {
                let (row_r, resp) = hover_row(ui, 40.);
                art::icon_resp(
                    ui,
                    pos2(row_r.left() + 12., row_r.top() + 12.),
                    snapicon::Icon::Cloud,
                    12.,
                    theme::primary(),
                    &resp,
                );
                text_fit(
                    ui,
                    pos2(row_r.left() + 26., row_r.top() + 4.),
                    &session.title,
                    13.,
                    theme::fg(),
                    row_r.width() - 34.,
                );
                text_fit(
                    ui,
                    pos2(row_r.left() + 26., row_r.top() + 22.),
                    &cloud::format_relative_time(&session.updated_at),
                    11.5,
                    theme::sub(),
                    row_r.width() - 34.,
                );
                if resp.clicked() {
                    open = Some(session.clone());
                }
            }
        });
        if let Some(session) = open {
            self.open_saved(Selection::Cloud(session.id), PathBuf::new(), session.title);
        }
    }

    /// PRs that need attention: your open PRs first, then recently merged ones.
    fn review_panel(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, theme::chrome());
        let head_y = self.panel_header(ui, r, "Review");
        let ref_r = Rect::from_center_size(pos2(r.right() - 42., head_y), vec2(24., 22.));
        let ref_btn = hit(ui, ref_r, "review_refresh").on_hover_text("Refresh pull requests");
        art::icon_resp(ui, ref_r.center(), snapicon::Icon::Refresh, 12., theme::fg2(), &ref_btn);
        if ref_btn.clicked() {
            self.refresh_github();
            self.cloud.refresh(self.ctx.clone());
        }
        let login = self.github.login.clone();
        let mine: Vec<cloud::CloudPr> = self
            .github
            .prs
            .iter()
            .chain(&self.cloud.snap.prs)
            .filter(|pr| login.is_empty() || pr.author.eq_ignore_ascii_case(&login))
            .cloned()
            .collect();
        let open_prs: Vec<_> = mine
            .iter()
            .filter(|pr| matches!(pr.state.as_str(), "OPEN" | "DRAFT"))
            .take(20)
            .collect();
        let merged: Vec<_> = mine
            .iter()
            .filter(|pr| pr.state == "MERGED")
            .take(10)
            .collect();
        let mut list = child(
            ui,
            Rect::from_min_max(
                pos2(r.left() + 10., r.top() + 44.),
                pos2(r.right() - 10., r.bottom() - 10.),
            ),
            "review_list",
        );
        ScrollArea::vertical().show(&mut list, |ui| {
            ui.set_width(ui.available_width());
            if !self.github.error.is_empty() && mine.is_empty() {
                ui.add(Label::new(RichText::new(&self.github.error).color(theme::sub())).wrap());
            }
            for (title, prs) in [("Your open PRs", &open_prs), ("Recently merged", &merged)] {
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).font(semi(12.)).color(theme::sub()));
                    let badge_col = if title.contains("open") { theme::green() } else { theme::accent() };
                    Frame::new()
                        .fill(badge_col.gamma_multiply(if theme::is_light() { 0.14 } else { 0.22 }))
                        .corner_radius(99)
                        .inner_margin(Margin::symmetric(7, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(prs.len().to_string()).font(semi(11.)).color(badge_col));
                        });
                });
                ui.add_space(4.);
                if prs.is_empty() {
                    let (er, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
                    ui.painter().rect_filled(er, 8, theme::surface());
                    ui.painter().rect_stroke(er, 8, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                    let msg = if self.github.loading { "Loading pull requests..." } else { "None" };
                    ui.painter().text(pos2(er.left() + 12., er.center().y), Align2::LEFT_CENTER, msg, FontId::proportional(12.5), theme::sub());
                }
                for (i, pr) in prs.iter().enumerate() {
                    let t = motion::appear_after(
                        ui.ctx(),
                        ui.scope_id().with((title, i)),
                        i.min(12) as f32 * 0.03,
                        0.3,
                    );
                    let opacity = ui.opacity();
                    ui.multiply_opacity(t);
                    let (row_r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
                    ui.painter().rect_filled(row_r, 9, theme::surface());
                    ui.painter().rect_stroke(row_r, 9, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                    ui.painter().rect_filled(row_r, 9, motion::hover_fill(ui.ctx(), &resp, 10));
                    let color = match pr.state.as_str() {
                        "MERGED" => theme::accent(),
                        "DRAFT" => theme::sub(),
                        _ => theme::green(),
                    };
                    art::icon_resp(
                        ui,
                        pos2(row_r.left() + 14., row_r.top() + 15.),
                        snapicon::Icon::GitPr,
                        13.,
                        color,
                        &resp,
                    );
                    text_fit_font(
                        ui,
                        pos2(row_r.left() + 28., row_r.top() + 6.),
                        &pr.title,
                        semi(12.5),
                        theme::fg(),
                        row_r.width() - 34.,
                    );
                    let sub = format!(
                        "{} #{} • {}",
                        pr.repo,
                        pr.number,
                        cloud::format_relative_time(&pr.updated_at)
                    );
                    text_fit(
                        ui,
                        pos2(row_r.left() + 28., row_r.top() + 25.),
                        &sub,
                        11.5,
                        theme::sub(),
                        row_r.width() - 34.,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&pr.title).clicked() {
                        cloud::open_url(&pr.url);
                    }
                    ui.add_space(4.);
                    ui.set_opacity(opacity);
                }
            }
        });
    }
}
