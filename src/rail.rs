//! The one sidebar every screen shares: navigation on top, sessions in the middle, help, settings and
//! the account at the bottom. It is either open or an icon rail, and never changes with the screen.
use super::*;
use account::SettingsTab;
use snapicon::Icon;

pub const RAIL_W: f32 = 52.;
const STEP: f32 = 34.;
const FOOTER_H: f32 = 122.;

impl App {
    /// The icon stays anchored at x = RAIL_W / 2 while the pill and label expand.
    fn sidebar_item(
        &self,
        ui: &mut Ui,
        r: Rect,
        row_y: f32,
        icon: Icon,
        label: &str,
        active: bool,
        expand_t: f32,
    ) -> Response {
        let row = rect(
            pos2(r.left() + 8., row_y - 16.),
            (r.width() - 16.).max(36.),
            32.,
        );
        let mut resp = ui
            .interact(row, ui.scope_id().with(("rail", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if expand_t < 0.5 {
            resp = resp.on_hover_text(label);
        }
        resp.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, label));
        selection_fill(ui, row, &resp, active);
        focus_outline(ui.painter(), row, 8, &resp);
        let ink = if active { theme::primary() } else { theme::fg2() };
        if active {
            ui.painter().rect_filled(rect(pos2(row.left(), row_y - 8.), 3., 16.), 2, ink);
        }
        art::icon_resp(ui, pos2(r.left() + RAIL_W * 0.5, row_y), icon, 17., ink, &resp);
        let label_alpha = ((expand_t - 0.15) / 0.85).clamp(0., 1.);
        if label_alpha > 0.01 && row.width() > 54. {
            ui.painter().text(
                pos2(r.left() + 46., row_y),
                Align2::LEFT_CENTER,
                label,
                if active { semi(14.) } else { FontId::proportional(14.) },
                ink.gamma_multiply(label_alpha),
            );
        }
        resp
    }

    /// Drawn at any width between the 52 px icon rail and the open sidebar.
    pub fn unified_sidebar(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) {
        ui.painter().rect_filled(r, 0, theme::chrome());
        ui.painter().line_segment(
            [r.right_top(), r.right_bottom()],
            Stroke::new(1., theme::border_subtle()),
        );
        let min_height = 82. + STEP * 8. + FOOTER_H;
        if r.height() >= min_height {
            self.sidebar_content(ui, r, expand_t);
            return;
        }
        let mut rail = child(ui, r, "short_rail");
        ScrollArea::vertical()
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut rail, |ui| {
                let (content, _) =
                    ui.allocate_exact_size(vec2(r.width(), min_height), Sense::hover());
                self.sidebar_content(ui, content, expand_t);
            });
    }

    fn sidebar_content(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) {
        let expand_t = expand_t.clamp(0., 1.);
        let nav_bottom = self.rail_navigation(ui, r, expand_t);
        let list_alpha = ((expand_t - 0.15) / 0.85).clamp(0., 1.);
        let list = Rect::from_min_max(
            pos2(r.left(), nav_bottom),
            pos2(r.right(), r.bottom() - FOOTER_H),
        );
        if list_alpha > 0.01 && r.width() > 90. && list.height() > 44. {
            ui.painter().hline(
                (r.left() + 16.)..=(r.right() - 16.),
                list.top(),
                Stroke::new(1., theme::border_subtle().gamma_multiply(list_alpha)),
            );
            let mut mid = ui.new_child(UiBuilder::new().id_salt("sidebar_sessions").max_rect(list));
            mid.set_clip_rect(ui.clip_rect().intersect(list));
            mid.multiply_opacity(list_alpha);
            let top = self.sessions_header(&mut mid, list);
            self.session_list_ui(&mut mid, Rect::from_min_max(pos2(list.left(), top), list.max));
        }
        self.sidebar_footer(ui, r, expand_t);
    }

    fn rail_navigation(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) -> f32 {
        let automations =
            self.view == View::Settings && self.settings_tab == SettingsTab::Automations;
        let home = matches!(self.view, View::Sessions | View::Split) && !self.chatting;
        let items = [
            (Icon::Home, "Home", home),
            (Icon::Bot, "Bots", self.view == View::Bots),
            (Icon::Signpost, "Leadership", self.view == View::Leaders),
            (Icon::MessageCircle, "Sessions", self.view == View::Board),
            (Icon::GitPr, "Review", self.view == View::Review),
            (Icon::Clock, "Automations", automations),
            (Icon::Bell, "Inbox", self.desktop.inbox),
        ];
        let command = rect(r.min + vec2(8., 12.), r.width() - 16., 36.);
        let resp = hit(ui, command, "rail_commands").on_hover_text("Command palette (Ctrl+K)");
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Command palette"));
        let p = &ui.painter().clone();
        p.rect_filled(command, 9, theme::surface());
        p.rect_filled(command, 9, motion::hover_fill(ui.ctx(), &resp, 14));
        p.rect_stroke(command, 9, Stroke::new(1., theme::border()), StrokeKind::Inside);
        focus_outline(p, command, 9, &resp);
        art::icon_resp(ui, command.left_center() + vec2(18., 0.), Icon::Search, 16., theme::fg2(), &resp);
        if command.width() > 140. {
            centered_label(ui, command.left_center() + vec2(38., 0.), "Commands", semi(13.), theme::fg2(), command.width() - 92.);
            let key = rect(command.right_center() - vec2(53., 10.), 44., 20.);
            p.rect_filled(key, 5, theme::tint(12));
            p.text(key.center(), Align2::CENTER_CENTER, "Ctrl K", FontId::monospace(10.5), theme::sub());
        }
        if resp.clicked() { self.open_command_palette(); }
        let mut y = r.top() + 76.;
        let mut pick = None;
        let guest = self.guest();
        for (icon, label, active) in items {
            if label == "Review" {
                p.hline((r.left() + 16.)..=(r.right() - 16.), y - 16., Stroke::new(1., theme::border_subtle()));
                y += 12.;
            }
            if guest && label == "Automations" {
                continue;
            }
            if self.sidebar_item(ui, r, y, icon, label, active, expand_t).clicked() {
                pick = Some(label);
            }
            let unread = label == "Inbox"
                && (self.desktop.alerts.iter().any(|a| !a.read)
                    || self.cloud.snap.bots.iter().any(|b| {
                        !b.archived && !b.hidden && (b.is_unread || b.has_unseen_asks)
                    }));
            if unread {
                let bell = pos2(r.left() + RAIL_W * 0.5 + 7., y - 7.);
                ui.painter().circle_filled(bell, 3., theme::primary());
            }
            y += STEP;
        }
        let extra = matches!(self.view, View::Security | View::Wiki | View::Apps | View::Tools);
        let more = self.sidebar_item(ui, r, y, Icon::More, "More", extra, expand_t);
        motion::menu(&more, 220., |ui| {
            for (icon, label, hint) in [
                (Icon::Terminal, "Command palette", "Ctrl K"),
                (Icon::Ring, "Focus mode", if self.prefs.desktop.quiet_now { "On" } else { "" }),
                (import::ICON, "Import a session", ""),
                (Icon::Globe, "Browser", ""),
                (Icon::ShieldCheck, "Security", ""),
                (Icon::BookOpen, "Wiki", ""),
                (Icon::Sliders, "Customize", ""),
                (Icon::Sparkles, "Apps", ""),
            ] {
                if guest && matches!(label, "Security" | "Wiki" | "Customize" | "Apps") {
                    continue;
                }
                if popup_row(ui, icon, label, hint) {
                    pick = Some(label);
                    ui.close();
                }
            }
        });
        match pick {
            Some("Home") => {
                self.open_new();
                self.goto_view(View::Sessions);
            }
            Some("Bots") => self.open_bots_page(),
            Some("Leadership") => self.goto_view(View::Leaders),
            Some("Sessions") => self.goto_view(View::Board),
            Some("Review") => self.goto_view(View::Review),
            Some("Automations") => self.open_settings(SettingsTab::Automations),
            Some("Inbox") => self.desktop.inbox = !self.desktop.inbox,
            Some("Focus mode") => self.toggle_focus(),
            Some("Command palette") => self.open_command_palette(),
            Some("Import a session") => self.open_importer(),
            Some("Browser") => self.goto_view(View::Browser),
            Some("Security") => self.goto_view(View::Security),
            Some("Wiki") => self.goto_view(View::Wiki),
            Some("Apps") => self.goto_view(View::Apps),
            Some("Customize") => self.open_tools(tools_view::ToolsTab::Plugins),
            _ => {}
        }
        y + 28.
    }

    fn sidebar_footer(&mut self, ui: &mut Ui, r: Rect, expand_t: f32) {
        let top = r.bottom() - FOOTER_H;
        let list_alpha = ((expand_t - 0.15) / 0.85).clamp(0., 1.);
        ui.painter().hline(
            (r.left() + 16.)..=(r.right() - 16.),
            top,
            Stroke::new(1., theme::border_subtle()),
        );
        let help = self.sidebar_item(ui, r, top + 24., Icon::HelpCircle, "Help", false, expand_t);
        let mut help_pick = None;
        motion::menu(&help, 214., |ui| {
            for (icon, label, hint) in [
                (Icon::Bug, "Report a problem", ""),
                (Icon::Chat, "Devin support", ""),
                (Icon::BookOpen, "Devin documentation", ""),
                (Icon::Settings, "Keyboard shortcuts", "?"),
                (Icon::Clock, "What's new in Revin", ""),
            ] {
                if guest::on() && label.starts_with("Devin") {
                    continue;
                }
                if popup_row(ui, icon, label, hint) {
                    help_pick = Some(label);
                    ui.close();
                }
            }
        });
        match help_pick {
            Some("Report a problem") => account::report_problem(),
            Some("Devin support") => cloud::open_url("https://docs.devin.ai/support"),
            Some("Devin documentation") => cloud::open_url("https://docs.devin.ai"),
            Some("Keyboard shortcuts") => self.open_settings(SettingsTab::Shortcuts),
            Some("What's new in Revin") => cloud::open_url("https://github.com/HaydernCenterpoint/Revin/releases"),
            _ => {}
        }
        let in_settings =
            self.view == View::Settings && self.settings_tab != SettingsTab::Automations;
        if self
            .sidebar_item(ui, r, top + 58., Icon::Settings, "Settings", in_settings, expand_t)
            .clicked()
        {
            self.open_settings(SettingsTab::Desktop);
        }
        let (name, _) = self.user_identity();
        let avatar_c = pos2(r.left() + RAIL_W * 0.5, r.bottom() - 24.);
        let row = rect(
            pos2(r.left() + 8., avatar_c.y - 18.),
            (r.width() - 16.).max(36.),
            36.,
        );
        let mut resp = ui
            .interact(row, ui.scope_id().with("rail_avatar"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if expand_t < 0.5 {
            resp = resp.on_hover_text(&name);
        }
        selection_fill(ui, row, &resp, false);
        let grow = motion::hover(ui.ctx(), &resp);
        account::avatar(ui.painter(), avatar_c, 13.5 + grow * 1.2, &name);
        let online = self.cloud.snap.connected || self.hub.ready || self.guest();
        let dot = avatar_c + vec2(9.5, 9.5);
        ui.painter().circle_filled(dot, 4.5, theme::solid_bg());
        ui.painter()
            .circle_filled(dot, 3., if online { theme::green() } else { theme::sub() });
        if list_alpha > 0.01 && row.width() > 64. {
            let status = if let Some(provider) = self.provider_workspace() {
                provider
            } else if self.cloud.snap.connected {
                "Devin Cloud"
            } else if self.hub.ready {
                "Devin Local"
            } else if self.guest() {
                "No account"
            } else {
                "Offline"
            };
            let width = (row.right() - r.left() - 54.).max(20.);
            text_fit_font(
                ui,
                pos2(r.left() + 46., avatar_c.y - 15.),
                &name,
                semi(13.),
                theme::fg().gamma_multiply(list_alpha),
                width,
            );
            text_fit(
                ui,
                pos2(r.left() + 46., avatar_c.y + 1.),
                status,
                11.5,
                theme::sub().gamma_multiply(list_alpha),
                width,
            );
        }
        self.account_menu(&resp);
    }
}

pub(super) fn popup_row(ui: &mut Ui, icon: Icon, label: &str, hint: &str) -> bool {
    let (r, resp) = hover_row(ui, 30.);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    art::icon_resp(ui, pos2(r.left() + 15., r.center().y), icon, 13.5, theme::fg2(), &resp);
    ui.painter().text(
        pos2(r.left() + 32., r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        theme::fg(),
    );
    ui.painter().text(
        pos2(r.right() - 10., r.center().y),
        Align2::RIGHT_CENTER,
        hint,
        FontId::proportional(12.),
        theme::sub(),
    );
    resp.clicked()
}
