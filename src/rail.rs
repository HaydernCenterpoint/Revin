//! Left icon rail like the Devin app's: Home, Bots, Search, Review and More on top,
//! Help, Settings and the account avatar at the bottom. It also draws the Bots and Review panels.
use super::*;
use account::{DEVIN_WEB, SettingsTab};

pub const RAIL_W: f32 = 52.;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SidePanel {
    #[default]
    Sessions,
    Bots,
    Review,
}

impl App {
    /// One rail button with a fading highlight while hovered or active; returns its response.
    fn rail_button(
        &self,
        ui: &mut Ui,
        center: Pos2,
        icon: char,
        tip: &str,
        active: bool,
    ) -> Response {
        let r = Rect::from_center_size(center, vec2(36., 36.));
        let resp = ui
            .interact(r, ui.scope_id().with(("rail", tip)), Sense::click())
            .on_hover_text(tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        let on = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("active"), active, 0.15);
        let alpha = (on * 22.).max(motion::hover(ui.ctx(), &resp) * 14.);
        ui.painter()
            .rect_filled(r, 9, theme::tint(alpha as u8));
        art::glyph_resp(ui, center, icon, 14.5, theme::fg2().lerp_to_gamma(theme::fg(), on), &resp);
        resp
    }

    pub fn show_panel(&mut self, panel: SidePanel) {
        self.side_panel = panel;
        self.sidebar = true;
        if !matches!(self.view, View::Sessions | View::Tools) {
            self.goto_view(View::Sessions);
        }
    }

    pub fn rail(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, theme::chrome());
        ui.painter().line_segment(
            [r.right_top(), r.right_bottom()],
            Stroke::new(1., theme::border_subtle()),
        );
        let x = r.center().x;
        let home_view = self.view == View::Sessions && self.side_panel == SidePanel::Sessions;
        if self
            .rail_button(
                ui,
                pos2(x, r.top() + 26.),
                '\u{e80f}',
                "Home",
                home_view && !self.chatting,
            )
            .clicked()
        {
            self.open_new();
            self.show_panel(SidePanel::Sessions);
        }
        if self
            .rail_button(
                ui,
                pos2(x, r.top() + 66.),
                '\u{e99a}',
                "Bots",
                self.side_panel == SidePanel::Bots,
            )
            .clicked()
        {
            self.show_panel(SidePanel::Bots);
        }
        if self
            .rail_button(
                ui,
                pos2(x, r.top() + 106.),
                '\u{e721}',
                "Search sessions",
                false,
            )
            .clicked()
        {
            self.show_panel(SidePanel::Sessions);
            self.focus_search = true;
        }
        if self
            .rail_button(
                ui,
                pos2(x, r.top() + 146.),
                '\u{ea18}',
                "Review",
                self.side_panel == SidePanel::Review,
            )
            .clicked()
        {
            self.show_panel(SidePanel::Review);
        }
        let bell = pos2(x, r.top() + 186.);
        if self
            .rail_button(ui, bell, '\u{ea8f}', "Inbox", self.desktop.inbox)
            .clicked()
        {
            self.desktop.inbox = true;
        }
        if self.desktop.alerts.iter().any(|a| !a.read) {
            ui.painter().circle_filled(bell + vec2(7., -7.), 3., theme::primary());
        }
        if self
            .rail_button(
                ui,
                pos2(x, r.top() + 226.),
                '\u{e756}',
                &format!("Command palette ({}K)", platform::SHORTCUT),
                false,
            )
            .clicked()
        {
            self.desktop.query.clear();
            self.desktop.palette = true;
        }
        let more = self.rail_button(ui, pos2(x, r.top() + 266.), '\u{e712}', "More", false);
        let mut pick = None;
        motion::menu(&more, 220., |ui| {
            for (icon, label) in [
                ('\u{e8a1}', "Review"),
                ('\u{e895}', "Automations"),
                ('\u{e8f1}', "Wiki"),
                ('\u{e774}', "Apps"),
            ] {
                let (row_r, resp) = hover_row(ui, 30.);
                art::glyph_resp(
                    ui,
                    pos2(row_r.left() + 14., row_r.center().y),
                    icon,
                    12.5,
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
                }
            }
        });
        match pick {
            Some("Review") => self.show_panel(SidePanel::Review),
            Some("Automations") => self.open_settings(SettingsTab::Automations),
            Some(page) => self.browse(&format!("{DEVIN_WEB}/{}", page.to_lowercase())),
            None => {}
        }

        if self
            .rail_button(
                ui,
                pos2(x, r.bottom() - 108.),
                '\u{e897}',
                "Devin docs",
                false,
            )
            .clicked()
        {
            cloud::open_url("https://docs.devin.ai");
        }
        let in_settings = self.view == View::Settings;
        if self
            .rail_button(
                ui,
                pos2(x, r.bottom() - 68.),
                '\u{e713}',
                "Settings",
                in_settings,
            )
            .clicked()
        {
            self.open_settings(SettingsTab::Account);
        }
        let (name, _) = self.user_identity();
        let avatar_c = pos2(x, r.bottom() - 26.);
        let resp = ui
            .interact(
                Rect::from_center_size(avatar_c, vec2(34., 34.)),
                ui.scope_id().with("rail_avatar"),
                Sense::click(),
            )
            .on_hover_text(&name)
            .on_hover_cursor(CursorIcon::PointingHand);
        let grow = motion::hover(ui.ctx(), &resp);
        account::avatar(ui.painter(), avatar_c, 14. + grow * 1.5, &name);
        let online = self.cloud.snap.connected || self.hub.ready;
        let dot = avatar_c + vec2(10., 10.);
        ui.painter().circle_filled(dot, 4.5, theme::chrome());
        ui.painter()
            .circle_filled(dot, 3., if online { theme::green() } else { theme::sub() });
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
        if hit(ui, hide_r, "panel_hide")
            .on_hover_text("Hide sidebar")
            .clicked()
        {
            self.sidebar = false;
        }
        art::panel_icon(ui.painter(), hide_r.center(), theme::fg2());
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
        ui.add_space(10.);
        ui.label(RichText::new(label).font(semi(13.5)).color(theme::fg()));
        ui.add_space(2.);
    }

    /// The organization's Devin bots, what needs you, and your Devin Cloud sessions.
    fn bots_panel(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, theme::chrome());
        let head_y = self.panel_header(ui, r, "Bots");
        let new_r = Rect::from_center_size(pos2(r.right() - 42., head_y), vec2(24., 22.));
        if hit(ui, new_r, "bots_new")
            .on_hover_text("Create a bot on devin.ai")
            .clicked()
        {
            self.browse(&format!("{DEVIN_WEB}/bots"));
        }
        art::glyph(ui.painter(), new_r.center(), '\u{e710}', 12., theme::fg2());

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
                pos2(r.left() + 10., r.top() + 40.),
                pos2(r.right() - 10., r.bottom() - 10.),
            ),
            "bots_list",
        );
        let mut open = None;
        ScrollArea::vertical().show(&mut list, |ui| {
            ui.set_width(ui.available_width());
            Self::panel_section(ui, "Local bots");
            if ui.button("Create or manage bots").clicked() {
                self.open_settings(SettingsTab::Bots);
            }
            for bot in self.prefs.bots.clone().into_iter().filter(|b| !b.archived) {
                if ui
                    .button(&bot.name)
                    .on_hover_text(&bot.instructions)
                    .clicked()
                {
                    self.open_bot(bot);
                }
            }
            Self::panel_section(ui, "Cloud bots");
            if ui.link("Bots and Outcomes").clicked() {
                self.browse(&format!("{DEVIN_WEB}/bots"));
            }
            if bots.is_empty() {
                ui.label(
                    RichText::new(if self.cloud.loading {
                        "Loading bots..."
                    } else {
                        "No bots in this organization yet."
                    })
                    .color(theme::sub()),
                );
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
                let (row_r, resp) = hover_row(ui, 48.);
                account::avatar(
                    ui.painter(),
                    pos2(row_r.left() + 18., row_r.center().y),
                    13.,
                    &bot.name,
                );
                text_fit(
                    ui,
                    pos2(row_r.left() + 40., row_r.top() + 6.),
                    &bot.name,
                    13.5,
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
                if resp.clicked() {
                    self.browse(&format!("{DEVIN_WEB}/bots/{}", bot.id));
                }
                ui.set_opacity(opacity);
            }

            Self::panel_section(ui, "Needs you");
            if needs_you {
                let (row_r, resp) = hover_row(ui, 30.);
                ui.painter()
                    .circle_filled(pos2(row_r.left() + 10., row_r.center().y), 3.5, theme::amber());
                text_fit(
                    ui,
                    pos2(row_r.left() + 22., row_r.top() + 7.),
                    &format!("{} needs permission", self.chat.title),
                    13.,
                    theme::fg(),
                    row_r.width() - 30.,
                );
                if resp.clicked() {
                    self.goto_view(View::Sessions);
                }
            } else {
                ui.label(RichText::new("Nothing waiting on you").color(theme::sub()));
            }

            Self::panel_section(ui, "Sessions");
            if cloud_sessions.is_empty() {
                ui.label(RichText::new("No Devin Cloud sessions").color(theme::sub()));
            }
            for session in &cloud_sessions {
                let (row_r, resp) = hover_row(ui, 40.);
                art::glyph(
                    ui.painter(),
                    pos2(row_r.left() + 12., row_r.top() + 12.),
                    '\u{e753}',
                    11.,
                    theme::sub(),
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
        self.panel_header(ui, r, "Review");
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
                pos2(r.left() + 10., r.top() + 40.),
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
                Self::panel_section(ui, &format!("{title} ({})", prs.len()));
                if prs.is_empty() {
                    ui.label(
                        RichText::new(if self.github.loading {
                            "Loading..."
                        } else {
                            "None"
                        })
                        .color(theme::sub()),
                    );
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
                    let (row_r, resp) = hover_row(ui, 42.);
                    let color = match pr.state.as_str() {
                        "MERGED" => theme::accent(),
                        "DRAFT" => Color32::from_gray(140),
                        _ => theme::green(),
                    };
                    art::pr_icon(
                        ui.painter(),
                        pos2(row_r.left() + 12., row_r.top() + 13.),
                        color,
                    );
                    text_fit(
                        ui,
                        pos2(row_r.left() + 26., row_r.top() + 4.),
                        &pr.title,
                        13.,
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
                        pos2(row_r.left() + 26., row_r.top() + 22.),
                        &sub,
                        11.5,
                        theme::sub(),
                        row_r.width() - 34.,
                    );
                    if resp.on_hover_text(&pr.title).clicked() {
                        cloud::open_url(&pr.url);
                    }
                    ui.set_opacity(opacity);
                }
            }
        });
    }
}
