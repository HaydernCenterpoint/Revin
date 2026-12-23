//! Signed-in account: the account menu, the sign-in screen and the Settings page
//! (account, organization, harness and about).
use super::*;
use agent::Auth;

pub const DEVIN_WEB: &str = "https://app.devin.ai";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum SettingsTab {
    #[default]
    Account,
    Appearance,
    Shortcuts,
    Analytics,
    Desktop,
    Memory,
    Discord,
    Phone,
    Connections,
    Notifications,
    Directory,
    Bots,
    Automations,
    Organization,
    Harness,
    About,
}

impl SettingsTab {
    fn navigation_icon(self, ui: &Ui, center: Pos2, glyph: char, response: &Response) {
        let color = if response.hovered() || response.has_focus() {
            theme::fg()
        } else {
            theme::fg2()
        };
        let stroke = Stroke::new(1., color);
        let p = ui.painter();
        match self {
            Self::Shortcuts => {
                let body = Rect::from_center_size(center + vec2(0., 1.), vec2(14., 9.));
                p.rect_stroke(body, 2, stroke, StrokeKind::Inside);
                p.line_segment([center - vec2(2., 4.), center - vec2(0., 6.)], stroke);
                p.hline((center.x - 3.)..=(center.x + 3.), center.y + 3., stroke);
                for x in [-4., -1.5, 1.5, 4.] {
                    p.circle_filled(center + vec2(x, -0.5), 0.75, color);
                }
            }
            Self::Memory => art::icon_resp(ui, center, snapicon::Icon::History, 14., theme::fg2(), response),
            Self::Discord => art::icon_resp(ui, center, snapicon::Icon::MessageCircle, 14., theme::fg2(), response),
            Self::Phone => art::icon_resp(ui, center, snapicon::Icon::Phone, 13.5, theme::fg2(), response),
            Self::Connections => {
                for x in [-3.5, 3.5] {
                    for y in [-3.5, 3.5] {
                        p.circle_stroke(center + vec2(x, y), 2.1, stroke);
                    }
                }
            }
            Self::Analytics => {
                let body = Rect::from_center_size(center - vec2(0., 1.), vec2(13., 10.));
                p.rect_stroke(body, 2, stroke, StrokeKind::Inside);
                for (x, height) in [(-3., 2.), (0., 5.), (3., 3.)] {
                    p.vline(
                        center.x + x,
                        (center.y + 2. - height)..=(center.y + 2.),
                        stroke,
                    );
                }
                p.vline(center.x, (center.y + 4.)..=(center.y + 6.), stroke);
            }
            _ => art::glyph_resp(ui, center, glyph, 13., color, response),
        }
    }

    pub(super) fn title(self) -> &'static str {
        settings_tabs(true)
            .into_iter()
            .find(|item| item.0 == self)
            .unwrap()
            .2
    }
}

fn settings_tabs(desktop: bool) -> [(SettingsTab, char, &'static str, &'static str); 16] {
    [
        (
            SettingsTab::Account,
            '\u{e77b}',
            if desktop { "Preferences" } else { "Account" },
            "Account, profile, theme, high contrast, error notifications, celebration effects, chat width, plan usage, connected services, and sign-in",
        ),
        (
            SettingsTab::Appearance,
            '\u{e790}',
            "Appearance",
            "Fonts, code font, text size, scale, zoom, colors, accent, theme, corners, animation, motion, wallpaper, background, horizon, home layout, export, import",
        ),
        (
            SettingsTab::Shortcuts,
            '\u{e756}',
            "Keyboard Shortcuts",
            "Keyboard commands for sessions and the editor",
        ),
        (
            SettingsTab::Notifications,
            '\u{ea8f}',
            "Notifications",
            "Alerts when sessions finish, need approval, or error",
        ),
        (
            SettingsTab::Connections,
            '\u{e71b}',
            "Connections",
            "MCP servers and external tool connections",
        ),
        (
            SettingsTab::Analytics,
            '\u{e787}',
            "My Analytics",
            "Activity, usage, and billing",
        ),
        (
            SettingsTab::Desktop,
            '\u{e713}',
            if desktop { "App Settings" } else { "Desktop" },
            "Desktop, themes, background, interface scale, zoom, editor, wrapping, icon, extensions, agents, notifications, sound, enter key, queue, reasoning, links, pull requests, text size, permissions, allow, deny, subagents, computer use, gitignore and instructions",
        ),
        (
            SettingsTab::Memory,
            '\u{e81c}',
            "Memory",
            "Remember, recall, search sessions, decisions, all agents, Claude Code, Codex, Grok",
        ),
        (
            SettingsTab::Discord,
            '\u{e8bd}',
            "Discord",
            "Rich presence, status, profile, activity, otter, button",
        ),
        (
            SettingsTab::Phone,
            '\u{e717}',
            "Phone",
            "Remote, mobile, Devin Cloud, connect, revin-remote",
        ),
        (
            SettingsTab::Organization,
            '\u{e902}',
            "Organization",
            "Active Devin organization and team settings",
        ),
        (
            SettingsTab::Directory,
            '\u{e774}',
            "Cloud settings",
            "Devin Cloud workspace defaults and links",
        ),
        (
            SettingsTab::Bots,
            '\u{e99a}',
            "Local bots",
            "Custom local agent personas and system prompts",
        ),
        (
            SettingsTab::Automations,
            '\u{e895}',
            "Automations",
            "Scheduled tasks and automated session runs",
        ),
        (
            SettingsTab::Harness,
            '\u{e943}',
            "Harness",
            "Built-in aicore model gateway and custom providers",
        ),
        (
            SettingsTab::About,
            '\u{e897}',
            "About",
            "Version, runtime paths, diagnostics, and credits",
        ),
    ]
}

enum AccountAction {
    ManageUsage,
    OrgSettings,
    DevinSettings,
    Appearance,
    SwitchAccount,
    LogOut,
}

/// Round avatar with the person's initials, colored from their name.
pub fn avatar(p: &Painter, center: Pos2, radius: f32, name: &str) {
    let initials: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let hue = name
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32))
        % 360;
    p.circle_filled(
        center,
        radius,
        Color32::from(ecolor::Hsva::new(hue as f32 / 360., 0.45, 0.6, 1.)),
    );
    let label = if initials.is_empty() {
        "?"
    } else {
        initials.as_str()
    };
    p.text(
        center,
        Align2::CENTER_CENTER,
        label,
        semi(radius * 0.8),
        Color32::WHITE,
    );
}

/// "$1,493.02".
fn dollars(amount: f64) -> String {
    let cents = (amount * 100.).round().max(0.) as u64;
    format!("${}.{:02}", group_digits(cents / 100), cents % 100)
}

/// Quota label and percent used: the weekly quota, or the daily one when there is no weekly limit.
fn quota_used(b: &cloud::CloudBilling) -> Option<(&'static str, i64)> {
    b.weekly_quota_pct
        .map(|left| ("Weekly quota", 100 - left))
        .or_else(|| b.daily_quota_pct.map(|left| ("Daily quota", 100 - left)))
}

/// "Resets in 4 days" from the weekly quota reset time.
fn resets_in(b: &cloud::CloudBilling) -> String {
    if b.weekly_reset_unix <= 0 {
        return b.reset_label.clone();
    }
    let days = (b.weekly_reset_unix - chrono::Utc::now().timestamp()).max(0) as f64 / 86_400.;
    match days.ceil() as i64 {
        0 => "Resets today".into(),
        1 => "Resets tomorrow".into(),
        n => format!("Resets in {n} days"),
    }
}

const MENU_W: f32 = 272.;

/// Menu line with an icon and an optional value on the right; returns true when clicked.
fn menu_row(ui: &mut Ui, icon: snapicon::Icon, label: &str, value: &str) -> bool {
    let (r, resp) = hover_row(ui, 32.);
    let at = r.left_center();
    art::icon_resp(ui, at + vec2(20., 0.), icon, 14., theme::fg2(), &resp);
    let p = ui.painter();
    let font = FontId::proportional(13.5);
    p.text(at + vec2(40., 0.), Align2::LEFT_CENTER, label, font, theme::fg());
    let font = FontId::proportional(12.);
    let at = r.right_center() - vec2(12., 0.);
    p.text(at, Align2::RIGHT_CENTER, value, font, theme::sub());
    resp.clicked()
}

/// Titled card used by every Settings tab.
pub(super) fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    section_with_frame(ui, title, card_frame(), add);
}

pub(super) fn section_with_frame(
    ui: &mut Ui,
    title: &str,
    mut frame: Frame,
    add: impl FnOnce(&mut Ui),
) {
    if theme::desktop() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
        ui.painter().text(
            r.left_center(),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(14.),
            theme::fg(),
        );
        ui.add_space(4.);
        frame = frame.fill(theme::desktop_card()).corner_radius(10);
    } else {
        ui.label(RichText::new(title).font(semi(14.)).color(theme::fg()));
        ui.add_space(6.);
    }
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(if theme::desktop() {
        36. - ui.spacing().item_spacing.y
    } else {
        18.
    });
}

pub(super) fn appearance_row(ui: &mut Ui, title: &str, detail: &str, width: f32) -> Rect {
    let available = (ui.available_width() - width - 16.).max(1.);
    let painter = ui.painter();
    let label = painter.layout(
        title.into(),
        FontId::proportional(14.),
        theme::fg(),
        available,
    );
    let hint = painter.layout(
        detail.into(),
        FontId::proportional(13.),
        theme::fg2(),
        available,
    );
    let height = label.size().y + 4. + hint.size().y;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height + 20.), Sense::hover());
    let top = row.left_top() + vec2(0., 10.);
    let subtitle = top + vec2(0., label.size().y + 4.);
    ui.painter().galley(top, label, theme::fg());
    ui.painter().galley(subtitle, hint, theme::fg2());
    rect(row.right_center() - vec2(width, 14.), width, 28.)
}

fn kv(ui: &mut Ui, key: &str, value: &str) {
    ui.label(RichText::new(key).color(theme::sub()));
    ui.add(Label::new(RichText::new(value).color(theme::fg())).wrap());
    ui.end_row();
}

pub const GET_DEVIN: &str = "https://devin.ai/download";
const NEW_ISSUE: &str = "https://github.com/HaydernCenterpoint/Revin/issues/new";

/// The report form, with only the version and the system filled in. Nothing is sent: the user
/// writes the rest in the browser and decides there.
fn report_address(version: &str, system: &str) -> String {
    let (version, system) = (ws::percent_encode(version), ws::percent_encode(system));
    format!("{NEW_ISSUE}?template=problem.yml&version={version}&system={system}")
}

pub fn report_problem() {
    std::thread::spawn(|| {
        cloud::open_url(&report_address(env!("CARGO_PKG_VERSION"), &platform::system()));
    });
}

#[test]
fn a_report_starts_with_the_version_and_system_only() {
    assert_eq!(
        report_address("0.2.6", "Windows 11 & more (x86_64)"),
        format!("{NEW_ISSUE}?template=problem.yml&version=0.2.6&system=Windows%2011%20%26%20more%20%28x86_64%29")
    );
    let system = platform::system();
    assert!(system.ends_with(&format!("({})", std::env::consts::ARCH)) && !system.contains('\n'), "{system}");
}

impl App {
    /// Name and email of whoever is signed in, from Devin Cloud or else the Devin CLI.
    pub fn user_identity(&self) -> (String, String) {
        let b = &self.cloud.snap.billing;
        let cli = match &self.auth {
            Auth::Ready(info) => Some(info),
            _ => None,
        };
        let pick = |cloud: &str, local: Option<&String>| {
            if cloud.is_empty() {
                local.cloned().unwrap_or_default()
            } else {
                cloud.to_string()
            }
        };
        let name = pick(&b.user_name, cli.map(|i| &i.name));
        let email = pick(&b.user_email, cli.map(|i| &i.email));
        (
            if name.is_empty() {
                "Devin user".into()
            } else {
                name
            },
            email,
        )
    }

    /// Forgets everything tied to the current account before signing out or switching.
    fn reset_account_state(&mut self) -> bool {
        if self.chat.waiting || self.background.iter().any(|t| t.chat.waiting) {
            self.notice = "Stop Devin before signing out.".into();
            return false;
        }
        if (self.bots_page.pending_first_message.is_some()
            || self.chat.has_unsent(&self.draft, &self.attachments)
            || self.background.iter().any(|t| t.has_unsent()))
            && rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Discard unsent messages?")
                .set_description("Signing out discards drafts, attachments and queued messages in all open tabs. Continue?")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() != rfd::MessageDialogResult::Yes
        {
            return false;
        }
        self.clear_chat();
        self.background.clear();
        self.desktop = Default::default();
        self.bots_page = Default::default();
        self.prefs.desktop.board = Default::default();
        self.save_prefs();
        self.search.clear();
        self.focus_search = false;
        self.cloud = Default::default();
        self.hub = Default::default();
        self.catalog = Default::default();
        self.signing_in = false;
        true
    }

    pub fn log_out(&mut self) {
        if self.reset_account_state() {
            self.auth = Auth::logout(self.ctx.clone());
        }
    }

    pub fn switch_account(&mut self) {
        if self.reset_account_state() {
            self.signing_in = true;
            self.auth = Auth::switch_account(self.ctx.clone());
        }
    }

    pub fn open_settings(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        self.desktop.settings_search.clear();
        self.goto_view(View::Settings);
    }

    /// The account menu behind the avatar, like the Devin app's: quota, balance, settings and sign-out.
    pub fn account_menu(&mut self, anchor: &Response) {
        let (name, email) = self.user_identity();
        let b = self.cloud.snap.billing.clone();
        let mut action = None;
        let show_menu = |ui: &mut Ui| {
            use snapicon::Icon;
            ui.set_width(MENU_W);
            ui.spacing_mut().item_spacing.y = 2.;
            let width = ui.available_width();
            let (head, _) = ui.allocate_exact_size(vec2(width, 46.), Sense::hover());
            avatar(ui.painter(), head.left_center() + vec2(24., 0.), 16., &name);
            let at = head.left_center() + vec2(50., 0.);
            let plan_w = if b.plan_name.is_empty() {
                0.
            } else {
                text_width(ui, &b.plan_name, semi(11.)).min(90.) + 16.
            };
            let room = width - 62. - plan_w;
            let small = FontId::proportional(12.);
            centered_label(ui, at - vec2(0., 9.), &name, semi(14.), theme::fg(), room);
            centered_label(ui, at + vec2(0., 9.), &email, small.clone(), theme::sub(), room);
            if plan_w > 0. {
                let badge = Rect::from_center_size(
                    head.right_center() - vec2(8. + plan_w * 0.5, 0.),
                    vec2(plan_w, 20.),
                );
                ui.painter().rect_filled(badge, 10, theme::tint(18));
                let at = badge.left_center() + vec2(8., 0.);
                centered_label(ui, at, &b.plan_name, semi(11.), theme::fg2(), plan_w - 14.);
            }

            let quota = quota_used(&b);
            let card_h = if quota.is_some() { 98. } else { 36. };
            let (card, _) = ui.allocate_exact_size(vec2(width, card_h), Sense::hover());
            let p = ui.painter().clone();
            p.rect_filled(card, 10, theme::tint(8));
            let (left, right) = (card.left() + 12., card.right() - 12.);
            let mut balance_y = card.center().y;
            if let Some((label, used)) = quota {
                let used = used.clamp(0, 100);
                let ink = match used {
                    100.. => theme::red(),
                    80.. => theme::amber(),
                    _ => theme::primary(),
                };
                let y = card.top() + 17.;
                let font = FontId::proportional(13.);
                p.text(pos2(left, y), Align2::LEFT_CENTER, label, font, theme::fg());
                let value = if used == 100 { "Used up".into() } else { format!("{used}%") };
                p.text(pos2(right, y), Align2::RIGHT_CENTER, value, semi(13.), ink);
                let track = rect(pos2(left, card.top() + 31.), right - left, 6.);
                p.rect_filled(track, 3, theme::tint(24));
                let fill = track.width()
                    * (used as f32 / 100.)
                    * motion::appear(ui.ctx(), Id::unique("quota_bar"), 0.5);
                p.rect_filled(rect(track.min, fill, 6.), 3, ink);
                let at = pos2(left, card.top() + 50.);
                p.text(at, Align2::LEFT_CENTER, resets_in(&b), small.clone(), theme::sub());
                let y = card.top() + 64.;
                p.line_segment(
                    [pos2(left, y), pos2(right, y)],
                    Stroke::new(1., theme::border_subtle()),
                );
                balance_y = card.top() + 81.;
            }
            let at = pos2(left, balance_y);
            p.text(at, Align2::LEFT_CENTER, "Extra usage balance", small, theme::fg2());
            let at = pos2(right, balance_y);
            let balance = dollars(b.overage_dollars);
            p.text(at, Align2::RIGHT_CENTER, balance, semi(13.), theme::fg());
            ui.add_space(4.);
            let theme_name = self.prefs.theme.palette().name;
            for (icon, label, value, act) in [
                (Icon::Gauge, "Manage usage", "", AccountAction::ManageUsage),
                (Icon::Users, "Organization", "", AccountAction::OrgSettings),
                (Icon::Settings, "Settings", "", AccountAction::DevinSettings),
                (Icon::Eye, "Theme", theme_name, AccountAction::Appearance),
            ] {
                if menu_row(ui, icon, label, value) {
                    action = Some(act);
                }
            }
            ui.separator();
            for (icon, label, act) in [
                (Icon::Repeat, "Switch account", AccountAction::SwitchAccount),
                (Icon::ArrowLeft, "Log out", AccountAction::LogOut),
            ] {
                if menu_row(ui, icon, label, "") {
                    action = Some(act);
                }
            }
        };
        if anchor.rect.center().x > anchor.ctx.content_rect().center().x {
            motion::menu_end(anchor, MENU_W, show_menu);
        } else {
            motion::menu(anchor, MENU_W, show_menu);
        }
        match action {
            Some(AccountAction::ManageUsage) => self.open_tools(tools_view::ToolsTab::Account),
            Some(AccountAction::OrgSettings) => self.open_settings(SettingsTab::Organization),
            Some(AccountAction::DevinSettings) => self.open_settings(SettingsTab::Account),
            Some(AccountAction::Appearance) => self.open_settings(SettingsTab::Appearance),
            Some(AccountAction::SwitchAccount) => self.switch_account(),
            Some(AccountAction::LogOut) => self.log_out(),
            None => {}
        }
    }

    /// Shown whenever no Devin account is signed in.
    pub fn login_screen(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(area, 0, theme::bg());
        let cx = area.center().x;
        let center = area.center().y;
        let width = (area.width() - 48.).clamp(200., 350.);
        let card = Rect::from_center_size(area.center(), vec2(width, 348.));
        let logo = pos2(cx, center - 141.);
        let ink = theme::fg();
        art::revin_logo_sized(&p, logo, 54., ink);
        p.text(pos2(cx, center - 77.), Align2::CENTER_CENTER, "Welcome to Revin", semi(17.), ink);
        let missing = matches!(self.auth, Auth::Missing);
        let about = if missing { "First, get Devin on this computer" } else { "Sign in or create an account" };
        p.text(pos2(cx, center - 55.), Align2::CENTER_CENTER, about, FontId::proportional(14.), theme::fg2());

        let checking = matches!(self.auth, Auth::Checking(_));
        let labels = if missing { ["Get Devin", "I have it now"] } else { ["Sign up", "Log in"] };
        for (label, dy, primary) in [(labels[0], -7., true), (labels[1], 41., false)] {
            let r = Rect::from_center_size(pos2(cx, center + dy), vec2(width, 40.));
            let fill = if theme::is_light() { Color32::BLACK } else { Color32::WHITE };
            if primary {
                p.rect_filled(r, 6, fill);
            } else {
                p.rect_stroke(r, 6, Stroke::new(1., theme::border()), StrokeKind::Inside);
            }
            let response = hit(ui, r, label);
            let color = if primary { theme::solid_bg() } else { ink };
            p.text(r.center(), Align2::CENTER_CENTER, label, semi(13.), color);
            if response.clicked() && !checking {
                match (primary, missing) {
                    (true, true) => cloud::open_url(GET_DEVIN),
                    (true, false) => cloud::open_url(&format!("{DEVIN_WEB}/signup")),
                    (false, true) => self.auth = Auth::check(self.ctx.clone(), false),
                    (false, false) => self.login(),
                }
            }
        }

        // Use the app without a Devin account: the built-in aicore agent and your own model API.
        let line = center + 80.;
        let or_w = 14.;
        for (from, to) in [(cx - width / 2., cx - or_w), (cx + or_w, cx + width / 2.)] {
            p.hline(from..=to, line, Stroke::new(1., theme::border_subtle()));
        }
        p.text(pos2(cx, line), Align2::CENTER_CENTER, "or", FontId::proportional(12.), theme::sub());
        let own = "Use your own model";
        let own_r = Rect::from_center_size(pos2(cx, center + 119.), vec2(width, 40.));
        p.rect_stroke(own_r, 6, Stroke::new(1., theme::border()), StrokeKind::Inside);
        if hit(ui, own_r, "login_aicore")
            .on_hover_text("Chat and code with any Anthropic or OpenAI-compatible API, no Devin account needed")
            .clicked()
        {
            self.prefs.aicore_only = true;
            self.prefs.run_with_aicore = true;
            self.aicore_mode = true;
            self.save_prefs();
            self.open_settings(SettingsTab::Harness);
        }
        p.text(
            own_r.center(),
            Align2::CENTER_CENTER,
            own,
            semi(13.),
            ink,
        );
        p.text(
            pos2(cx, own_r.bottom() + 14.),
            Align2::CENTER_CENTER,
            "No Devin account needed. Works with Anthropic and OpenAI-compatible APIs.",
            FontId::proportional(11.),
            theme::sub(),
        );

        let status_y = center + 178.;
        match &self.auth {
            Auth::Checking(_) => {
                let message = if self.signing_in {
                    "Finish signing in in your browser..."
                } else {
                    "Checking your Devin account..."
                };
                let w = text_width(ui, message, FontId::proportional(12.5)) + 22.;
                let spin = Rect::from_center_size(pos2(cx - w / 2. + 7., status_y), vec2(14., 14.));
                ui.put(spin, Spinner::new().size(14.).color(theme::sub()));
                p.text(
                    pos2(cx - w / 2. + 22., status_y),
                    Align2::LEFT_CENTER,
                    message,
                    FontId::proportional(12.5),
                    theme::sub(),
                );
            }
            Auth::Failed(e) => {
                let font = FontId::proportional(12.5);
                let text = p.layout(e.clone(), font, theme::red(), card.width() - 64.);
                p.galley(pos2(cx - text.size().x / 2., status_y - 8.), text, theme::red());
            }
            _ => {}
        }
        if area.height() > 430. {
            p.text(pos2(cx, area.bottom() - 62.), Align2::CENTER_CENTER, "Revin",
                semi(15.), theme::fg2());
        }
    }

    pub fn settings_screen(&mut self, ui: &mut Ui, area: Rect) {
        let desktop = theme::desktop();
        if !desktop {
            self.backdrop(ui, area);
        }
        let tabs = settings_tabs(desktop);
        let col_w = (area.width() - 48.).min(1040.);
        let shell = if desktop {
            area
        } else {
            Rect::from_min_max(
                pos2(area.center().x - col_w / 2., area.top() + 18.),
                pos2(area.center().x + col_w / 2., area.bottom() - 18.),
            )
        };
        let narrow = shell.width() < 700.;
        let nav_w = if narrow {
            52.
        } else if desktop {
            240.
        } else {
            200.
        };
        let nav_r = Rect::from_min_max(shell.min, pos2(shell.left() + nav_w, shell.max.y));
        let mut main_r = Rect::from_min_max(pos2(nav_r.right(), shell.top()), shell.max);
        if desktop {
            let max_width = if self.settings_tab == SettingsTab::Analytics {
                1044.
            } else if self.settings_tab == SettingsTab::Desktop {
                700.
            } else {
                760.
            };
            main_r = main_r.shrink2(vec2(((main_r.width() - max_width) * 0.5).max(0.), 0.));
        }

        // Elevated frosted two-pane Settings window shell.
        let p = ui.painter().clone();
        let bg = theme::bg();
        let main_fill = Color32::from_rgba_unmultiplied(
            bg.r(),
            bg.g(),
            bg.b(),
            if theme::is_light() { 236 } else { 228 },
        );
        let ch = theme::chrome();
        let nav_fill = Color32::from_rgba_unmultiplied(
            ch.r(),
            ch.g(),
            ch.b(),
            if theme::is_light() { 244 } else { 240 },
        );
        if desktop {
            p.rect_filled(shell, 0, bg);
            p.rect_filled(nav_r, 0, bg);
        } else {
            p.rect_filled(shell, 14, main_fill);
            p.rect_filled(
                nav_r,
                CornerRadius {
                    nw: 14,
                    sw: 14,
                    ne: 0,
                    se: 0,
                },
                nav_fill,
            );
            p.rect_stroke(
                shell,
                14,
                Stroke::new(1., theme::border()),
                StrokeKind::Inside,
            );
        }
        p.line_segment(
            [pos2(nav_r.right(), shell.top()), pos2(nav_r.right(), shell.bottom())],
            Stroke::new(1., theme::border_subtle()),
        );
        let search_visible = desktop && !narrow;
        let nav_top = if search_visible {
            p.text(
                nav_r.min + vec2(15., 21.),
                Align2::LEFT_CENTER,
                "Settings",
                semi(14.),
                theme::fg(),
            );
            let search = rect(nav_r.min + vec2(8., 51.), nav_w - 16., 28.);
            let response = search_with_trailing_space(
                ui,
                search,
                &mut self.desktop.settings_search,
                "Search settings...",
                60.,
            );
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                response.request_focus();
            }
            if (response.has_focus() || response.lost_focus())
                && ui.input(|i| i.key_pressed(Key::Escape))
            {
                self.desktop.settings_search.clear();
            }
            let keys = if cfg!(target_os = "macos") {
                ["⌘", "F"]
            } else {
                ["Ctrl", "F"]
            };
            model_picker::paint_keycaps(
                ui,
                search.right() - 6.,
                search.center().y,
                &keys,
                theme::fg2(),
            );
            nav_r.top() + 95.
        } else if narrow {
            nav_r.top() + 10.
        } else {
            p.text(
                nav_r.min + vec2(18., 26.),
                Align2::LEFT_CENTER,
                "Settings",
                semi(18.),
                theme::fg(),
            );
            let theme_sub = format!("{} theme", self.prefs.theme.palette().name);
            p.text(
                nav_r.min + vec2(18., 45.),
                Align2::LEFT_CENTER,
                theme_sub,
                FontId::proportional(11.5),
                theme::sub(),
            );
            nav_r.top() + 66.
        };
        let query = if search_visible {
            self.desktop.settings_search.trim().to_lowercase()
        } else {
            String::new()
        };
        let inset = if search_visible { 9 } else { 8 };
        let list = Rect::from_min_max(
            pos2(nav_r.left(), nav_top),
            nav_r.max - vec2(0., 8.),
        );
        let mut nav = child(ui, list, "settings_navigation");
        nav.spacing_mut().scroll.bar_outer_margin = 1.;
        ScrollArea::vertical()
            .content_margin(Margin {
                left: inset,
                right: 8,
                ..Default::default()
            })
            .auto_shrink([false, false])
            .id_salt("settings_sections")
            .show(&mut nav, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let mut found = false;
                let mut selected_tab = None;
                for (tab, icon, label, description) in tabs {
                    let organization = &self.cloud.snap.billing.org_name;
                    let label = if tab == SettingsTab::Organization && !organization.is_empty() {
                        organization.as_str()
                    } else {
                        label
                    };
                    if !query.is_empty()
                        && !label.to_lowercase().contains(&query)
                        && !description.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    if search_visible && query.is_empty() {
                        let group = match tab {
                            SettingsTab::Account => Some("Personal"),
                            SettingsTab::Organization => Some("Organization"),
                            SettingsTab::Bots => Some("Revin"),
                            _ => None,
                        };
                        if let Some(group) = group {
                            if found {
                                ui.add_space(10.);
                            }
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 30.),
                                Sense::hover(),
                            );
                            ui.painter().text(
                                r.left_center() + vec2(10., 0.),
                                Align2::LEFT_CENTER,
                                group,
                                FontId::proportional(12.),
                                theme::fg2(),
                            );
                        }
                    }
                    found = true;
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let resp = if narrow {
                        resp.on_hover_text(label)
                    } else {
                        resp
                    };
                    if resp.clicked() {
                        selected_tab = Some(tab);
                    }
                    let selected = self.settings_tab == tab;
                    if selected || resp.hovered() {
                        ui.painter()
                            .rect_filled(r, 6, theme::tint(if selected { 14 } else { 9 }));
                    }
                    focus_outline(ui.painter(), r, 6, &resp);
                    let center = if narrow {
                        r.center()
                    } else {
                        r.left_center() + vec2(18., 0.)
                    };
                    if desktop && (narrow || tab != SettingsTab::Organization) {
                        tab.navigation_icon(ui, center, icon, &resp);
                    } else if tab == SettingsTab::Analytics {
                        art::icon_resp(ui, center, snapicon::Icon::Gauge, 14., theme::fg2(), &resp);
                    } else if narrow || tab != SettingsTab::Organization {
                        art::glyph_resp(ui, center, icon, 14., theme::fg2(), &resp);
                    }
                    if !narrow {
                        let x = if tab == SettingsTab::Organization {
                            10.
                        } else {
                            34.
                        };
                        centered_label(
                            ui,
                            r.left_center() + vec2(x, 0.),
                            label,
                            FontId::proportional(if desktop { 13. } else { 14. }),
                            theme::fg(),
                            r.width() - x - 6.,
                        );
                    }
                }
                if let Some(tab) = selected_tab {
                    self.settings_tab = tab;
                    self.goto_view(View::Settings);
                }
                if !found {
                    ui.label("No matching settings");
                }
            });
        if self.settings_tab == SettingsTab::Analytics && self.cloud.snap.connected {
            self.cloud
                .quota
                .poll(ui.ctx(), &self.cloud.snap.billing.org_id);
        }
        let (_, active_icon, active_title, active_desc) = tabs
            .iter()
            .find(|(tab, ..)| *tab == self.settings_tab)
            .copied()
            .unwrap_or(tabs[0]);
        let padding = if desktop { 30. } else { 24. };
        let subtitle = match self.settings_tab {
            SettingsTab::Account => "Manage your personal preferences",
            SettingsTab::Shortcuts => {
                "View and customize keyboard shortcuts. Changes are not synced across devices."
            }
            SettingsTab::Notifications => {
                "Choose which notifications reach your inbox, and which are also pushed to your devices."
            }
            SettingsTab::Connections => {
                "Connect your personal accounts to use integrations and MCPs established by your team members."
            }
            _ => "",
        };
        let subtitle_width = (main_r.width() - 2. * padding).max(1.);
        let mirroring =
            desktop && self.settings_tab == SettingsTab::Connections && subtitle_width >= 430.;
        let subtitle_text = p.layout(
            subtitle.to_owned(),
            FontId::proportional(13.),
            theme::fg2(),
            if mirroring {
                subtitle_width - 146.
            } else {
                subtitle_width
            },
        );
        let extra_lines = (subtitle_text.size().y - 18.).max(0.);
        let top = match self.settings_tab {
            _ if !desktop => 16.,
            SettingsTab::Shortcuts | SettingsTab::Notifications => 107. + extra_lines,
            SettingsTab::Connections => 111. + extra_lines,
            SettingsTab::Account => 103. + extra_lines,
            SettingsTab::Analytics => 95.,
            _ => 72.,
        };
        let hdr_r = rect(main_r.min, main_r.width(), top + 48.);
        if desktop {
            let bar = rect(nav_r.right_top(), shell.right() - nav_r.right(), 40.);
            p.line_segment(
                [bar.left_bottom(), bar.right_bottom()],
                Stroke::new(1., theme::border_subtle()),
            );
            p.text(
                bar.left_center() + vec2(16., 0.),
                Align2::LEFT_CENTER,
                "Settings",
                FontId::proportional(13.),
                theme::fg(),
            );
            p.text(
                bar.left_center() + vec2(79., 0.),
                Align2::LEFT_CENTER,
                "/",
                FontId::proportional(13.),
                theme::fg2(),
            );
            centered_label(
                ui,
                bar.left_center() + vec2(96., 0.),
                active_title,
                FontId::proportional(13.),
                theme::fg(),
                bar.width() - 110.,
            );
            if !subtitle.is_empty() {
                p.galley(hdr_r.min + vec2(padding, 116.), subtitle_text, theme::fg2());
            }
            if mirroring {
                let action = rect(
                    pos2(hdr_r.right() - padding - 141., hdr_r.top() + 88.),
                    141.,
                    28.,
                );
                if ui.place(action, Button::new("Access Mirroring")).clicked() {
                    cloud::open_url(&format!("{DEVIN_WEB}/settings/access-mirroring"));
                }
            }
            if self.settings_tab == SettingsTab::Shortcuts {
                let reset = rect(
                    pos2(hdr_r.right() - padding - 66., hdr_r.top() + 88.),
                    66.,
                    24.,
                );
                let mut actions = child(ui, reset, "reset_shortcuts");
                actions.spacing_mut().button_padding = vec2(4., 2.);
                let button =
                    Button::new(RichText::new("Reset all").size(12.)).min_size(reset.size());
                if actions
                    .add_enabled(!self.prefs.desktop.shortcuts.is_empty(), button)
                    .clicked()
                {
                    self.prefs.desktop.shortcuts.clear();
                    self.save_prefs();
                }
            }
            let title_width = if self.settings_tab == SettingsTab::Shortcuts {
                subtitle_width - 74.
            } else {
                subtitle_width
            };
            let title_y = if self.settings_tab == SettingsTab::Desktop {
                91.
            } else {
                99.
            };
            centered_label(
                ui,
                hdr_r.min + vec2(padding, title_y),
                active_title,
                semi(17.),
                theme::fg(),
                title_width,
            );
            if self.settings_tab == SettingsTab::Analytics && title_width >= 460. {
                let actions = rect(hdr_r.right_top() + vec2(-padding - 315., 89.), 315., 32.);
                self.cycle_picker(&mut child(ui, actions, "cycle_picker"));
            }
        } else {
            art::glyph(
                &p,
                pos2(hdr_r.left() + padding + 8., hdr_r.top() + top + 10.),
                active_icon,
                15.,
                theme::primary(),
            );
            p.text(
                pos2(hdr_r.left() + padding + 24., hdr_r.top() + top + 10.),
                Align2::LEFT_CENTER,
                active_title,
                semi(17.),
                theme::fg(),
            );
            centered_label(
                ui,
                pos2(hdr_r.left() + padding, hdr_r.top() + top + 31.),
                active_desc,
                FontId::proportional(13.),
                theme::sub(),
                hdr_r.width() - 2. * padding,
            );
            p.line_segment(
                [
                    pos2(hdr_r.left(), hdr_r.bottom()),
                    pos2(hdr_r.right(), hdr_r.bottom()),
                ],
                Stroke::new(1., theme::border_subtle()),
            );
        }

        let t = motion::appear(
            ui.ctx(),
            Id::unique(("settings_tab", self.settings_tab)),
            motion::OPEN,
        );
        let body_r = Rect::from_min_max(
            pos2(main_r.left() + padding, hdr_r.bottom() + 14.),
            pos2(main_r.right() - padding, main_r.bottom() - 16.),
        );
        let mut body = child(
            ui,
            Rect::from_x_y_ranges(nav_r.right()..=shell.right(), body_r.y_range())
                .translate(vec2(0., (1. - t) * 10.)),
            "settings_body",
        );
        body.multiply_opacity(t);
        if desktop {
            body.spacing_mut().interact_size.y = 28.;
        }
        let scroll = ScrollArea::vertical().id_salt(self.settings_tab);
        scroll_column(
            &mut body,
            scroll,
            body_r.width(),
            |ui| {
                match self.settings_tab {
                    SettingsTab::Account => self.settings_account(ui),
                    SettingsTab::Shortcuts => self.keyboard_shortcuts(ui),
                    SettingsTab::Analytics => {
                        self.settings_analytics(ui, !desktop || subtitle_width < 460.)
                    }
                    SettingsTab::Desktop => self.desktop_settings(ui),
                    SettingsTab::Memory => self.memory_settings(ui),
                    SettingsTab::Discord => section(ui, "On your profile", |ui| self.presence_settings(ui)),
                    SettingsTab::Phone => section(ui, "Devin on your phone", |ui| self.remote_settings(ui)),
                    SettingsTab::Appearance => self.appearance_settings(ui),
                    SettingsTab::Connections => {
                        if desktop && !mirroring && ui.button("Access Mirroring").clicked() {
                            cloud::open_url(&format!("{DEVIN_WEB}/settings/access-mirroring"));
                        }
                        self.connections(ui);
                    }
                    SettingsTab::Notifications => self.notifications(ui),
                    SettingsTab::Directory => self.cloud_directory(ui, false),
                    SettingsTab::Bots => self.local_bots(ui),
                    SettingsTab::Automations => self
                        .desktop
                        .automations
                        .show(ui, &self.cloud.snap.billing.org_id),
                    SettingsTab::Organization => self.settings_organization(ui),
                    SettingsTab::Harness => self.settings_harness(ui),
                    SettingsTab::About => self.settings_about(ui),
                }
            },
        );
    }

    fn cycle_picker(&mut self, ui: &mut Ui) {
        let history = &mut self.cloud.quota;
        if history.selected().is_some() || history.show_previous {
            let has_previous = history.has_previous();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let previous = &mut history.show_previous;
                ComboBox::from_id_salt("billing_cycle")
                    .width(132.)
                    .selected_text(if *previous {
                        "Previous cycle"
                    } else {
                        "Current cycle"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(previous, false, "Current cycle");
                        ui.add_enabled_ui(has_previous, |ui| {
                            ui.selectable_value(previous, true, "Previous cycle");
                        });
                    });
                if let Some(cycle) = history.selected() {
                    let range = format!(
                        "{} - {}",
                        cycle.first.format("%-m/%-d/%Y"),
                        cycle.last.format("%-m/%-d/%Y")
                    );
                    ui.label(RichText::new(range).size(13.).color(theme::fg2()));
                }
            });
        } else if let Some((first, end)) = self.cloud.snap.billing.cycle_window
            && let Some(last) = end.pred_opt()
        {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let range = format!(
                    "{} - {}    Current cycle",
                    first.format("%-m/%-d/%Y"),
                    last.format("%-m/%-d/%Y")
                );
                ui.label(RichText::new(range).size(13.).color(theme::fg2()));
            });
        }
    }

    fn billing_chart(&self, ui: &mut Ui, quota: bool) {
        let billing = &self.cloud.snap.billing;
        let cycle = self.cloud.quota.selected();
        let mut points = Vec::new();
        if let Some(cycle) = cycle {
            let series = if quota { &cycle.weekly } else { &cycle.spend };
            points.extend(series.iter().map(|&(date, n)| (date, Some(n))));
        } else if let Some((first, end)) = billing.cycle_window {
            let days = (end - first).num_days();
            if !(1..=366).contains(&days) {
                return;
            }
            for date in first.iter_days().take(days as usize) {
                let value = self.cloud.daily_usage.get(&date).and_then(|sample| {
                    if quota {
                        sample.quota_used.map(|n| n as f64)
                    } else {
                        sample.cycle_used
                    }
                });
                points.push((date, value));
            }
        } else {
            return;
        }
        let ceiling = if quota {
            100.
        } else {
            let peak = points.iter().filter_map(|(_, n)| *n).fold(0., f64::max);
            (peak / 4.).ceil().max(1.) * 4.
        };
        let format_amount = |value: f64| {
            if quota {
                format!("{value:.0}%")
            } else if cycle.is_some() || billing.cycle_in_dollars {
                dollars(value)
            } else {
                format!("{value:.2}")
            }
        };
        let (area, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 288.), Sense::hover());
        let axis_width = text_width(ui, &format_amount(ceiling), FontId::proportional(11.)) + 12.;
        let plot = Rect::from_min_max(area.min + vec2(axis_width, 28.), area.max - vec2(12., 54.));
        let p = ui.painter();
        for i in 1..=4 {
            let y = plot.bottom() - plot.height() * i as f32 / 4.;
            let grid = if quota && i == 4 {
                theme::sub()
            } else {
                theme::tint(18)
            };
            p.extend(Shape::dashed_line(
                &[pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1., grid),
                4.,
                4.,
            ));
            p.text(
                pos2(plot.left() - 8., y),
                Align2::RIGHT_CENTER,
                format_amount(ceiling * i as f64 / 4.),
                FontId::proportional(11.),
                theme::fg2(),
            );
        }
        p.hline(
            plot.x_range(),
            plot.bottom(),
            Stroke::new(1., theme::border()),
        );
        if points.is_empty() {
            let message = if quota {
                "No weekly usage"
            } else {
                "No on-demand usage"
            };
            p.text(
                plot.center(),
                Align2::CENTER_CENTER,
                message,
                FontId::proportional(14.),
                theme::fg2(),
            );
            return;
        }
        let slot = plot.width() / points.len() as f32;
        let ticks = (plot.width() / 56.).floor().clamp(1., 6.) as usize;
        let step = if cycle.is_none()
            && quota
            && billing.weekly_quota_pct.is_some()
            && points.len() <= ticks * 7
        {
            7
        } else {
            points.len().div_ceil(ticks)
        };
        for (index, (date, value)) in points.iter().enumerate() {
            let x = plot.left() + (index as f32 + 0.5) * slot;
            if index % step == 0 {
                let label = p.layout_no_wrap(
                    date.format("%m/%d").to_string(),
                    FontId::proportional(11.),
                    theme::fg2(),
                );
                let origin = pos2(x - label.size().x * 0.5, plot.bottom() + 18.);
                p.add(
                    epaint::TextShape::new(origin, label, theme::fg2())
                        .with_angle_and_anchor(-std::f32::consts::FRAC_PI_4, Align2::CENTER_CENTER),
                );
            }
            let Some(value) = *value else { continue };
            let height = plot.height() * (value / ceiling).clamp(0., 1.) as f32;
            let y = plot.bottom() - height;
            if cycle.is_none() {
                p.circle_filled(pos2(x, y), 4., theme::primary());
            } else if height > 0. {
                let width = slot * 0.8;
                p.rect_filled(
                    rect(pos2(x - width * 0.5, y), width, height),
                    2,
                    theme::primary(),
                );
            }
            if response
                .hover_pos()
                .is_some_and(|pos| plot.contains(pos) && (pos.x - x).abs() < slot * 0.5)
            {
                let amount = if quota {
                    format!("{value:.1}%")
                } else {
                    format_amount(value)
                };
                response.clone().on_hover_text(format!("{date} · {amount}"));
            }
        }
    }

    fn settings_analytics(&mut self, ui: &mut Ui, inline_picker: bool) {
        if inline_picker {
            ui.allocate_ui(vec2(ui.available_width(), 32.), |ui| self.cycle_picker(ui));
        }
        let billing = &self.cloud.snap.billing;
        if self.cloud.quota.failed() {
            ui.horizontal_wrapped(|ui| {
                ui.label(if self.cloud.quota.show_previous {
                    "Could not load the previous cycle."
                } else {
                    "Could not load the current cycle history."
                });
                if ui.button("Retry").clicked() {
                    self.cloud.quota.retry();
                    ui.ctx().request_repaint();
                }
            });
        } else if self.cloud.quota.loading() {
            ui.spinner();
        }
        let cycle = self.cloud.quota.selected();
        let has_history = cycle.is_some();
        let mut metrics = Vec::new();
        if let Some(cycle) = cycle {
            metrics.push((
                "Weekly quota used".to_owned(),
                "Your usage of your weekly quota included as part of your seat",
                "Weekly average utilization",
                cycle
                    .average
                    .map_or_else(|| "—".to_owned(), |n| format!("{n:.1}%")),
                true,
            ));
            metrics.push((
                "On-demand spend".to_owned(),
                "Your own on-demand spend across Devin Cloud, Desktop, and CLI.",
                "Cycle total",
                dollars(cycle.total),
                false,
            ));
        } else if self.cloud.quota.show_previous {
            if !self.cloud.quota.failed() {
                ui.spinner();
            }
        } else {
            if let Some((label, used)) = quota_used(billing) {
                metrics.push((
                    format!("{label} used"),
                    if billing.weekly_quota_pct.is_some() {
                        "Your usage of your weekly quota included as part of your seat"
                    } else {
                        "Your usage of your daily quota included as part of your seat"
                    },
                    "Current utilization",
                    format!("{used}%"),
                    true,
                ));
            }
            if let Some(used) = billing.cycle_used {
                let (title, total) = if billing.cycle_in_dollars {
                    ("On-demand spend", dollars(used))
                } else {
                    ("Current cycle", format!("{used:.2} ACUs"))
                };
                metrics.push((
                    title.to_owned(),
                    if billing.cycle_in_dollars {
                        "Your own on-demand spend across Devin Cloud, Desktop, and CLI."
                    } else {
                        "Usage across Devin Cloud, Desktop, and CLI"
                    },
                    "Cycle total",
                    total,
                    false,
                ));
            }
        }
        let columns = if ui.available_width() < 600. { 1 } else { 2 };
        for row in metrics.chunks(columns) {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 20.;
                ui.columns(row.len(), |cols| {
                    for (col, (title, detail, label, number, quota)) in cols.iter_mut().zip(row) {
                        card_frame()
                            .inner_margin(Margin::symmetric(15, 24))
                            .fill(theme::desktop_card())
                            .show(col, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(title).font(semi(16.)));
                                ui.add_space(2.);
                                ui.label(RichText::new(*detail).color(theme::fg2()));
                                ui.add_space(10.);
                                ui.label(RichText::new(*label).size(12.).color(theme::fg2()));
                                ui.label(RichText::new(number).size(16.));
                                self.billing_chart(ui, *quota);
                            });
                    }
                });
            });
            ui.add_space(16.);
        }
        if !metrics.is_empty() && !has_history && billing.cycle_window.is_some() {
            ui.label(
                RichText::new("Daily observations since opening Revin")
                    .size(12.)
                    .color(theme::fg2()),
            );
        }
        if has_history {
            ui.add_space(13.);
        }
        self.token_table(ui);
        self.local_usage(ui);
        ui.add_space(16.);
        let act_h = self.activity_card_height(ui.available_width());
        let (activity, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), act_h), Sense::hover());
        self.activity_card(ui, activity);
        if !self.cloud.quota.show_previous && self.cloud.snap.billing.cycle_used.is_some() {
            ui.add_space(12.);
            let (usage, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), self.usage_height(8)), Sense::hover());
            self.usage_card(ui, usage);
        }
        ui.hyperlink_to(
            "Open My Analytics",
            format!("{DEVIN_WEB}/settings/my-analytics"),
        );
    }

    fn settings_account(&mut self, ui: &mut Ui) {
        let (name, email) = self.user_identity();
        let b = self.cloud.snap.billing.clone();
        let plan = if b.plan_name.is_empty() {
            "Devin".to_string()
        } else {
            format!("{} plan", b.plan_name)
        };
        let profile_url = format!("{DEVIN_WEB}/settings/preferences");
        let profile_frame = card_frame().inner_margin(Margin::symmetric(18, 11));
        section_with_frame(ui, "Profile", profile_frame, |ui| {
            if theme::desktop() {
                ui.spacing_mut().item_spacing.y = 12.;
            }
            let picture = desktop::settings_row(ui, "Picture", "Set your profile picture", 40.);
            avatar(ui.painter(), picture.center(), 16., &name);
            if hit(ui, picture, "edit_profile_picture")
                .on_hover_text("Edit profile picture")
                .clicked()
            {
                cloud::open_url(&profile_url);
            }
            let identifier = if b.user_id.is_empty() {
                ("Account ID", "Your account identifier", &b.account_id)
            } else {
                (
                    "User ID",
                    "Your unique user identifier for API usage",
                    &b.user_id,
                )
            };
            for (title, description, value) in [
                ("Name", "Your display name", &name),
                ("Email", "Your account email", &email),
                identifier,
            ] {
                if value.is_empty() {
                    continue;
                }
                let value_area =
                    desktop::settings_row(ui, title, description, ui.available_width() * 0.52);
                let value_area = if title == "Name" && value_area.width() >= 100. {
                    let size = text_width(ui, value, FontId::proportional(13.)) + 42.;
                    let edit = rect(value_area.right_top() - vec2(28., 0.), 28., 28.);
                    let button = rect(
                        value_area.right_top() - vec2(size.min(value_area.width()), 0.),
                        size.min(value_area.width()),
                        28.,
                    );
                    let pencil = hit(ui, edit, "edit_name").on_hover_text("Edit profile");
                    ui.painter().rect_filled(button, 5, theme::tint(14));
                    ui.painter().rect_stroke(
                        button,
                        5,
                        Stroke::new(1., theme::border()),
                        StrokeKind::Inside,
                    );
                    art::icon_resp(
                        ui,
                        edit.center(),
                        snapicon::Icon::Edit,
                        14.,
                        theme::fg2(),
                        &pencil,
                    );
                    if pencil.clicked() {
                        cloud::open_url(&profile_url);
                    }
                    Rect::from_min_max(button.min + vec2(8., 0.), edit.left_bottom())
                } else {
                    value_area
                };
                let response =
                    hit(ui, value_area, title).on_hover_text(format!("{value} · Click to copy"));
                let font = FontId::proportional(13.);
                let width = text_width(ui, value, font.clone()).min(value_area.width());
                centered_label(
                    ui,
                    value_area.right_center() - vec2(width, 0.),
                    value,
                    font,
                    theme::fg(),
                    width,
                );
                if response.clicked() {
                    ui.ctx().copy_text(value.clone());
                }
            }
            if ui.available_width() * 0.52 < 100. {
                ui.hyperlink_to("Edit profile", profile_url);
            }
        });
        let mut theme_id = self.prefs.theme;
        let mut contrast = self.prefs.desktop.high_contrast;
        let mut wide_chat = self.prefs.desktop.wide_chat;
        let mut changed = false;
        if theme::desktop() {
            ui.add_space(-4.);
        }
        let appearance = card_frame().inner_margin(Margin::symmetric(18, 11));
        section_with_frame(ui, "Appearance", appearance, |ui| {
            ui.spacing_mut().item_spacing.y = 8.;
            let width = 180_f32.min(ui.available_width() * 0.45);
            let r = desktop::settings_row(ui, "Theme", "Select your preferred color theme", width);
            let mut picker = child(ui, r, "appearance");
            ComboBox::from_id_salt("theme")
                .width(r.width())
                .selected_text(theme_id.palette().name.trim_start_matches("Desktop "))
                .show_ui(&mut picker, |ui| {
                    for id in theme::ThemeId::ALL {
                        ui.selectable_value(
                            &mut theme_id,
                            id,
                            id.palette().name.trim_start_matches("Desktop "),
                        );
                    }
                });
            let r = appearance_row(
                ui,
                "High contrast mode",
                "Increase color contrast across the app, or follow your operating system setting.",
                width,
            );
            let mut picker = child(ui, r, "contrast");
            ComboBox::from_id_salt("contrast")
                .width(width)
                .selected_text(match contrast {
                    None => "System",
                    Some(false) => "Off",
                    Some(true) => "On",
                })
                .show_ui(&mut picker, |ui| {
                    ui.selectable_value(&mut contrast, None, "System");
                    ui.selectable_value(&mut contrast, Some(false), "Off");
                    ui.selectable_value(&mut contrast, Some(true), "On");
                });

            for (title, detail, tip, enabled) in [
                (
                    "Keep error notifications until dismissed",
                    "Session errors stay on screen until you close them",
                    "Otherwise session errors close after 10 seconds.",
                    &mut self.prefs.desktop.keep_errors,
                ),
                (
                    "Celebration effects",
                    "Plays confetti when one of your pull requests merges",
                    "Show confetti when a GitHub refresh detects a merge.",
                    &mut self.prefs.desktop.celebration_effects,
                ),
            ] {
                let slot = appearance_row(ui, title, detail, 38.);
                let bounds = Rect::from_center_size(slot.center(), vec2(38., 21.));
                let mut toggle = child(ui, bounds, title);
                if model_picker::toggle_switch(&mut toggle, title, *enabled)
                    .on_hover_text(tip)
                    .clicked()
                {
                    *enabled = !*enabled;
                    changed = true;
                }
            }
            let r = appearance_row(ui, "Chat width", "Set the width of the conversation", width);
            let mut picker = child(ui, r, "chat_width");
            ComboBox::from_id_salt("chat_width")
                .width(width)
                .selected_text(if wide_chat { "Full width" } else { "Default" })
                .show_ui(&mut picker, |ui| {
                    ui.selectable_value(&mut wide_chat, false, "Default");
                    ui.selectable_value(&mut wide_chat, true, "Full width");
                });
        });
        changed |= self.prefs.desktop.wide_chat != wide_chat;
        self.prefs.desktop.wide_chat = wide_chat;
        if theme_id != self.prefs.theme || contrast != self.prefs.desktop.high_contrast {
            self.prefs.desktop.high_contrast = contrast;
            theme::set_high_contrast(contrast.unwrap_or_else(platform::high_contrast));
            self.set_theme(theme_id);
        } else if changed {
            self.save_prefs();
        }

        let mut manage_usage = false;
        section(ui, "Plan and usage", |ui| {
            Grid::new("account_usage")
                .num_columns(2)
                .spacing([28., 8.])
                .show(ui, |ui| {
                    kv(ui, "Plan", &plan);
                    if let Some((label, used)) = quota_used(&b) {
                        kv(ui, label, &format!("{used}% used · {}", resets_in(&b)));
                    }
                    kv(ui, "Extra usage balance", &dollars(b.overage_dollars));
                    if let Some(used) = b.cycle_used {
                        let spent = if b.cycle_in_dollars {
                            dollars(used)
                        } else {
                            format!("{used:.2} ACUs")
                        };
                        kv(
                            ui,
                            "This billing cycle",
                            &format!("{spent} · Resets {}", b.cycle_resets),
                        );
                    }
                });
            ui.add_space(10.);
            manage_usage = ui
                .add(
                    Button::new(RichText::new("Manage usage").color(theme::on_primary()))
                        .fill(theme::primary())
                        .corner_radius(7),
                )
                .clicked();
        });
        if manage_usage {
            self.open_tools(tools_view::ToolsTab::Account);
        }

        let cli = match &self.auth {
            Auth::Ready(info) => format!(
                "{} · {}",
                info.email,
                if info.tier.is_empty() {
                    &info.plan
                } else {
                    &info.tier
                }
            ),
            _ => "Not signed in".into(),
        };
        let github = if self.github.login.is_empty() {
            "Not connected. Connect it under Connections.".to_string()
        } else {
            format!("@{}", self.github.login)
        };
        let org = if b.org_name.is_empty() {
            "Not connected".to_string()
        } else {
            b.org_name.clone()
        };
        section(ui, "Connected accounts", |ui| {
            Grid::new("account_links")
                .num_columns(2)
                .spacing([28., 10.])
                .show(ui, |ui| {
                    for (label, val, ok) in [
                        ("Devin agent", &cli, self.auth.is_ready()),
                        ("Devin Cloud", &org, !b.org_name.is_empty()),
                        ("GitHub", &github, !self.github.login.is_empty()),
                    ] {
                        ui.horizontal(|ui| {
                            let (dr, _) = ui.allocate_exact_size(vec2(10., 14.), Sense::hover());
                            ui.painter().circle_filled(
                                dr.center(),
                                3.5,
                                if ok { theme::green() } else { theme::sub() },
                            );
                            ui.label(RichText::new(label).color(theme::sub()));
                        });
                        ui.add(Label::new(RichText::new(val).color(theme::fg())).wrap());
                        ui.end_row();
                    }
                });
        });

        let (mut switch, mut log_out) = (false, false);
        section(ui, "Sign-in", |ui| {
            ui.label(
                RichText::new("Switch to another Devin account or sign out of this one.")
                    .color(theme::sub()),
            );
            ui.add_space(8.);
            ui.horizontal(|ui| {
                switch = ui.button("Switch account").clicked();
                if ui.button("Manage account on devin.ai").clicked() {
                    cloud::open_url(&format!("{DEVIN_WEB}/settings/general"));
                }
                log_out = ui
                    .add(
                        Button::new(RichText::new("Log out").color(theme::red()))
                            .fill(theme::red().gamma_multiply(0.12))
                            .stroke(Stroke::new(1., theme::red().gamma_multiply(0.35)))
                            .corner_radius(7),
                    )
                    .clicked();
            });
        });
        if switch {
            self.switch_account();
        } else if log_out {
            self.log_out();
        }
    }

    pub fn switch_org(&mut self, org_id: String) {
        if self.chat.is_cloud()
            && (self.chat.waiting || self.chat.has_unsent(&self.draft, &self.attachments))
            || self.background.iter().any(|t| t.cloud_in_use())
            || self.bots_page.pending_first_message.is_some()
        {
            self.notice =
                "Finish cloud turns and clear unsent cloud messages before switching.".into();
            return;
        }
        if self.chat.is_cloud() {
            self.clear_chat();
        }
        self.background.retain(|t| !t.chat.is_cloud());
        self.desktop.automations = Default::default();
        self.desktop.cloud_platform = Default::default();
        self.bots_page = Default::default();
        self.prefs.desktop.board.clear_filters();
        self.prefs.org_id = org_id.clone();
        self.save_prefs();
        self.cloud.org_pref = org_id;
        self.cloud.quota = Default::default();
        self.cloud.connections = Default::default();
        self.cloud.notifications = Default::default();
        self.cloud.snap = Default::default();
        self.cloud.refresh(self.ctx.clone());
        self.notice = "Switching organization...".into();
    }

    fn settings_organization(&mut self, ui: &mut Ui) {
        let snap = &self.cloud.snap;
        let current = snap.billing.org_id.clone();
        let orgs = snap.orgs.clone();
        let members = snap.members.clone();
        let mut pick = None;
        section(ui, "Organizations", |ui| {
            if orgs.is_empty() {
                ui.label(RichText::new("Not connected to Devin Cloud.").color(theme::sub()));
            }
            for org in &orgs {
                let (r, resp) = hover_row(ui, 42.);
                let selected = org.org_id == current;
                let dot = pos2(r.left() + 16., r.center().y);
                ui.painter().circle_stroke(
                    dot,
                    6.,
                    Stroke::new(1.4, if selected { theme::primary() } else { theme::sub() }),
                );
                if selected {
                    ui.painter().circle_filled(dot, 3.5, theme::primary());
                }
                text_fit(
                    ui,
                    pos2(r.left() + 34., r.top() + 5.),
                    &org.name,
                    13.5,
                    theme::fg(),
                    r.width() - 44.,
                );
                let detail = format!(
                    "{}{}",
                    count_label(org.member_count, "member", "members"),
                    if org.is_primary { " · primary" } else { "" }
                );
                text_fit(
                    ui,
                    pos2(r.left() + 34., r.top() + 23.),
                    &detail,
                    12.,
                    theme::sub(),
                    r.width() - 44.,
                );
                if resp.clicked() && !selected {
                    pick = Some(org.org_id.clone());
                }
            }
        });
        if let Some(org_id) = pick {
            self.switch_org(org_id);
            return;
        }

        section(ui, &format!("Members ({})", members.len()), |ui| {
            if members.is_empty() {
                ui.label(RichText::new("No members loaded yet.").color(theme::sub()));
            }
            for member in &members {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
                avatar(
                    ui.painter(),
                    pos2(r.left() + 16., r.center().y),
                    13.,
                    &member.name,
                );
                let role = [member.roles.join(", "), member.seat_type.replace('_', " ")]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let role_w = text_width(ui, &role, FontId::proportional(12.)).min(220.);
                text_fit(
                    ui,
                    pos2(r.left() + 38., r.top() + 5.),
                    &member.name,
                    13.5,
                    theme::fg(),
                    r.width() - role_w - 60.,
                );
                text_fit(
                    ui,
                    pos2(r.left() + 38., r.top() + 23.),
                    &member.email,
                    12.,
                    theme::sub(),
                    r.width() - role_w - 60.,
                );
                text_fit(
                    ui,
                    pos2(r.right() - role_w - 4., r.center().y - 8.),
                    &role,
                    12.,
                    theme::fg2(),
                    role_w + 2.,
                );
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if ui.button("Invite members").clicked() {
                    cloud::open_url(&format!("{DEVIN_WEB}/settings/members"));
                }
                if ui.button("Organization settings on devin.ai").clicked() {
                    cloud::open_url(&format!("{DEVIN_WEB}/settings/organizations"));
                }
            });
        });
    }

    fn settings_harness(&mut self, ui: &mut Ui) {
        let status = if self.hub.ready {
            "Connected".to_string()
        } else if !self.hub.last_error.is_empty() {
            self.hub.last_error.clone()
        } else {
            "Starting...".to_string()
        };
        let version = if self.hub.agent_version.is_empty() {
            "unknown".to_string()
        } else {
            self.hub.agent_version.clone()
        };
        let mut restart = false;
        section(ui, "Devin agent", |ui| {
            Grid::new("harness_agent")
                .num_columns(2)
                .spacing([28., 8.])
                .show(ui, |ui| {
                    kv(ui, "Agent", "Devin (Agent Client Protocol)");
                    kv(ui, "Version", &version);
                    kv(ui, "Status", &status);
                    kv(ui, "Binary", &agent::devin_binary().display().to_string());
                    kv(ui, "MCP servers", &self.hub.mcp_servers.len().to_string());
                });
            ui.add_space(8.);
            restart = ui.button("Restart agent").clicked();
        });
        if restart {
            if self.chat.waiting {
                self.notice = "Stop Devin before restarting the agent.".into();
            } else {
                self.hub.start(self.ctx.clone(), &self.folder);
            }
        }

        self.settings_aicore(ui);

        let folder = self.folder.display().to_string();
        let recent: Vec<PathBuf> = self
            .prefs
            .recent_folders
            .iter()
            .filter(|f| **f != self.folder)
            .cloned()
            .collect();
        let (mut change, mut open_recent) = (false, None);
        section(ui, "Workspace", |ui| {
            ui.label(RichText::new(&folder).color(theme::fg()));
            ui.add_space(6.);
            change = ui.button("Change folder...").clicked();
            if !recent.is_empty() {
                ui.add_space(8.);
                ui.label(RichText::new("Recent folders").color(theme::sub()));
                for dir in &recent {
                    let (r, resp) = hover_row(ui, 28.);
                    art::glyph(
                        ui.painter(),
                        pos2(r.left() + 14., r.center().y),
                        '\u{e8b7}',
                        12.,
                        theme::fg2(),
                    );
                    text_fit(
                        ui,
                        pos2(r.left() + 30., r.top() + 6.),
                        &dir.display().to_string(),
                        13.,
                        theme::fg2(),
                        r.width() - 40.,
                    );
                    if resp.clicked() {
                        open_recent = Some(dir.clone());
                    }
                }
            }
        });
        if change {
            self.pick_folder();
        } else if let Some(dir) = open_recent {
            if self.chat.waiting {
                self.notice = "Stop Devin before switching projects.".into();
            } else {
                if self.chatting {
                    self.open_new();
                }
                self.set_folder(dir);
            }
        }

        let modes = self.hub.config.mode.choices.clone();
        let models = &self.hub.config.model.choices;
        let mut changed = false;
        section(ui, "Defaults for new sessions", |ui| {
            Grid::new("harness_defaults")
                .num_columns(2)
                .spacing([28., 10.])
                .show(ui, |ui| {
                    ui.label(RichText::new("Run new sessions").color(theme::sub()));
                    ui.horizontal(|ui| {
                        let current = (self.cloud_mode && !self.aicore_mode, self.aicore_mode);
                        let mut pick = current;
                        for (label, value) in [
                            ("Locally", (false, false)),
                            ("In Devin Cloud", (true, false)),
                            ("With aicore", (false, true)),
                        ] {
                            if ui.selectable_label(current == value, label).clicked() {
                                pick = value;
                            }
                        }
                        if pick != current {
                            (self.cloud_mode, self.aicore_mode) = pick;
                            self.prefs.run_with_aicore = self.aicore_mode;
                            changed = true;
                        }
                    });
                    ui.end_row();
                    let name_of = |list: &[agent::ConfigChoice], value: &str| {
                        list.iter()
                            .find(|c| c.value == value)
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| {
                                if value.is_empty() {
                                    "Agent default".into()
                                } else {
                                    value.to_string()
                                }
                            })
                    };
                    ui.label(RichText::new("Mode").color(theme::sub()));
                    ComboBox::from_id_salt("default_mode")
                        .selected_text(name_of(&modes, &self.prefs.mode))
                        .width(240.)
                        .show_ui(ui, |ui| {
                            for m in &modes {
                                changed |= ui
                                    .selectable_value(
                                        &mut self.prefs.mode,
                                        m.value.clone(),
                                        &m.name,
                                    )
                                    .changed();
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("Model").color(theme::sub()));
                    ComboBox::from_id_salt("default_model")
                        .selected_text(model_picker::clean_base_name(&name_of(
                            models,
                            &self.prefs.model,
                        )))
                        .width(240.)
                        .show_ui(ui, |ui| {
                            ui.set_min_width(340.);
                            if let Some(id) = model_picker::choices(ui, models, &self.prefs.model)
                            {
                                self.prefs.model = id;
                                changed = true;
                            }
                        });
                    ui.end_row();
                });
        });
        if changed {
            self.prefs.run_in_cloud = self.cloud_mode;
            self.save_prefs();
        }

        let mut open = None;
        section(ui, "Tools", |ui| {
            ui.horizontal(|ui| {
                for (label, tab) in [
                    ("MCP servers", tools_view::ToolsTab::Mcp),
                    ("Models", tools_view::ToolsTab::Models),
                    ("Rules & skills", tools_view::ToolsTab::RulesSkills),
                ] {
                    if ui.button(label).clicked() {
                        open = Some(tab);
                    }
                }
            });
        });
        if let Some(tab) = open {
            self.open_tools(tab);
        }
    }

    /// Provider, endpoint, model and tools for the built-in aicore agent.
    fn settings_aicore(&mut self, ui: &mut Ui) {
        let before = self.prefs.aicore.clone();
        let mut test = false;
        section(ui, "aicore · your own model", |ui| {
            ui.label(
                RichText::new(
                    "aicore is the built-in agent core: it streams from any Anthropic or OpenAI-compatible API, \
                     runs workspace tools with your approval and loads MCP servers. Keys are read from environment \
                     variables only and never saved.",
                )
                .size(12.5)
                .color(theme::sub()),
            );
            ui.add_space(8.);
            let a = &mut self.prefs.aicore;
            Grid::new("aicore_grid")
                .num_columns(2)
                .spacing([28., 10.])
                .show(ui, |ui| {
                    ui.label(RichText::new("API").color(theme::sub()));
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut a.provider,
                            "anthropic".to_string(),
                            "Anthropic Messages",
                        );
                        ui.selectable_value(
                            &mut a.provider,
                            "openai".to_string(),
                            "OpenAI-compatible",
                        );
                    });
                    ui.end_row();

                    let resolved = a.provider_config().base_url;
                    ui.label(RichText::new("Base URL").color(theme::sub()));
                    ui.add(
                        TextEdit::singleline(&mut a.base_url)
                            .desired_width(320.)
                            .hint_text(&resolved),
                    );
                    ui.end_row();

                    ui.label(RichText::new("API key variable").color(theme::sub()));
                    ui.vertical(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut a.api_key_env)
                                .desired_width(320.)
                                .hint_text(
                                    "default: AICORE_API_KEY, then the provider's usual one",
                                ),
                        );
                        ui.label(
                            RichText::new(format!("Key: {}", a.key_status()))
                                .size(12.)
                                .color(theme::sub()),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Model").color(theme::sub()));
                    ui.horizontal(|ui| {
                        let hint = aicore::provider::default_model(a.kind());
                        ui.add(
                            TextEdit::singleline(&mut a.model)
                                .desired_width(240.)
                                .hint_text(hint),
                        );
                        if !self.model_probe.models.is_empty() {
                            ComboBox::from_id_salt("aicore_model_pick")
                                .selected_text("Pick")
                                .width(70.)
                                .show_ui(ui, |ui| {
                                    ui.set_min_width(340.);
                                    let models = &self.model_probe.models;
                                    ScrollArea::vertical().max_height(320.).show_rows(
                                        ui,
                                        34.,
                                        models.len(),
                                        |ui, range| {
                                            for m in &models[range] {
                                                if model_picker::compact_row(ui, a.model == *m, m, m)
                                                    .clicked()
                                                {
                                                    a.model = m.clone();
                                                    ui.close();
                                                }
                                            }
                                        },
                                    );
                                });
                        }
                    });
                    ui.end_row();

                    ui.label(RichText::new("Also in picker").color(theme::sub()));
                    let mut extra = a.models.join(", ");
                    if ui
                        .add(
                            TextEdit::singleline(&mut extra)
                                .desired_width(320.)
                                .hint_text("comma-separated model ids"),
                        )
                        .changed()
                    {
                        a.models = extra
                            .split(',')
                            .map(|m| m.trim().to_string())
                            .filter(|m| !m.is_empty())
                            .collect();
                    }
                    ui.end_row();

                    ui.label(RichText::new("Mode").color(theme::sub()));
                    ComboBox::from_id_salt("aicore_mode")
                        .selected_text(a.effective_mode().label())
                        .width(240.)
                        .show_ui(ui, |ui| {
                            for m in aicore::PermissionMode::ALL {
                                ui.selectable_value(&mut a.mode, m.id().to_string(), m.label())
                                    .on_hover_text(m.description());
                            }
                        });
                    ui.end_row();

                    ui.label(RichText::new("MCP servers").color(theme::sub()));
                    ui.vertical(|ui| {
                        ui.checkbox(
                            &mut a.claude_desktop_mcp,
                            "Load servers from Claude Desktop's config",
                        );
                        ui.add(
                            TextEdit::singleline(&mut a.mcp_config)
                                .desired_width(320.)
                                .hint_text("or a JSON file with an mcpServers object"),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Max output tokens").color(theme::sub()));
                    ui.add(
                        DragValue::new(&mut a.max_tokens)
                            .range(256..=128_000)
                            .speed(256),
                    );
                    ui.end_row();
                });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                test = ui
                    .add_enabled(!self.model_probe.busy(), Button::new("Test connection"))
                    .clicked();
                if self.model_probe.busy() {
                    ui.spinner();
                }
                if !self.model_probe.status.is_empty() {
                    let failed = self.model_probe.status.starts_with("Failed");
                    ui.label(
                        RichText::new(&self.model_probe.status)
                            .size(12.5)
                            .color(if failed { theme::red() } else { theme::sub() }),
                    );
                }
            });
        });
        if test {
            let prefs = self.prefs.aicore.clone();
            self.model_probe.start(self.ctx.clone(), &prefs);
        }
        if self.prefs.aicore != before {
            self.save_prefs();
        }
    }

    fn settings_about(&mut self, ui: &mut Ui) {
        let desktop = platform::devin_desktop_app();
        section(ui, "Revin", |ui| {
            Grid::new("about_paths")
                .num_columns(2)
                .spacing([28., 8.])
                .show(ui, |ui| {
                    kv(ui, "Version", env!("CARGO_PKG_VERSION"));
                    kv(
                        ui,
                        "Devin agent",
                        &agent::devin_binary().display().to_string(),
                    );
                    kv(ui, "Devin desktop app", &desktop.display().to_string());
                    kv(
                        ui,
                        "Data folder",
                        &platform::app_dir().display().to_string(),
                    );
                });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if ui.button("Open Devin desktop app").clicked() {
                    self.notice = match platform::open_devin_desktop() {
                        Ok(_) => "Opening the Devin desktop app".into(),
                        Err(e) => format!("Could not open the Devin desktop app: {e}"),
                    };
                }
                if ui.button("Report a problem").clicked() {
                    report_problem();
                }
                if ui.button("Devin docs").clicked() {
                    cloud::open_url("https://docs.devin.ai");
                }
                if ui.button("Devin on the web").clicked() {
                    cloud::open_url(DEVIN_WEB);
                }
            });
        });
        section(ui, "Updates", |ui| self.update_settings(ui));
        section(ui, "Credits", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Developed by");
                ui.hyperlink_to("HaydernCenterpoint", "https://github.com/HaydernCenterpoint");
                ui.label("and");
                ui.hyperlink_to("cmdr-chara", "https://github.com/cmdr-chara");
            });
            ui.label(
                RichText::new(
                    "Revin is an unofficial desktop client for Devin. The project is not affiliated with Cognition.",
                )
                .color(theme::sub()),
            );
            ui.collapsing("GPUI Kit theme credits and license", |ui| {
                ui.label("Flexoki Light by kepano and Tokyo Night by Folke Lemaitre, adapted for Revin.");
                ui.hyperlink_to("GPUI Kit themes", "https://github.com/longbridge/gpui-kit/tree/813b630/themes");
                ui.label(include_str!("../assets/GPUI-KIT-LICENSE"));
            });
        });
    }
}
