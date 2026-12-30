//! Signed-in account: the account menu, the sign-in screen and the Settings page
//! (account, organization, harness and about).
use super::*;
use agent::Auth;
use action_rows::{self, Mark};
use snapicon::Icon;
mod cloud_login;
pub(crate) use cloud_login::CloudLogin;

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
    pub(super) fn title(self) -> &'static str {
        settings_tabs(true)
            .into_iter()
            .find(|item| item.0 == self)
            .unwrap()
            .2
    }
}

type Tab = (SettingsTab, char, &'static str, &'static str);

fn settings_tabs(desktop: bool) -> [Tab; 16] {
    [
        (
            SettingsTab::Account,
            '\u{e77b}',
            if desktop { "Preferences" } else { "Account" },
            "Account, profile, theme, high contrast, error notifications, celebration effects, chat width, plan usage, connected services, and sign-in",
        ),
        (
            SettingsTab::Notifications,
            '\u{ea8f}',
            "Notifications",
            "Alerts when sessions finish, need approval, or error",
        ),
        (
            SettingsTab::Memory,
            '\u{e81c}',
            "Memory",
            "Remember, recall, search sessions, decisions, all agents, Claude Code, Codex, Grok",
        ),
        (
            SettingsTab::Appearance,
            '\u{e790}',
            "Appearance",
            "Fonts, code font, text size, scale, zoom, colors, accent, theme, corners, animation, motion, wallpaper, background, horizon, home layout, export, import",
        ),
        (
            SettingsTab::Desktop,
            '\u{e713}',
            if desktop { "App Settings" } else { "Desktop" },
            "Desktop, themes, background, interface scale, zoom, editor, wrapping, icon, extensions, agents, notifications, focus mode, game mode, do not disturb, quiet, sound, enter key, queue, reasoning, links, pull requests, text size, permissions, allow, deny, subagents, computer use, gitignore and instructions",
        ),
        (
            SettingsTab::Shortcuts,
            '\u{e756}',
            "Keyboard Shortcuts",
            "Keyboard commands for sessions and the editor",
        ),
        (
            SettingsTab::Connections,
            '\u{e71b}',
            "Connections",
            "MCP servers and external tool connections",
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
            SettingsTab::Automations,
            '\u{e895}',
            "Automations",
            "Scheduled tasks and automated session runs",
        ),
        (
            SettingsTab::Analytics,
            '\u{e787}',
            "My Analytics",
            "Activity, usage, and billing",
        ),
        (
            SettingsTab::Bots,
            '\u{e99a}',
            "Local bots",
            "Custom local agent personas and system prompts",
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
    Workspace,
    ManageUsage,
    SignIn,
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
pub(super) use settings_ui::section;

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
        // The CLI and PAT can belong to different people.
        let (name, email) = if self.cloud.snap.connected {
            (b.user_name.clone(), String::new())
        } else if let Some(info) = cli {
            (info.name.clone(), info.email.clone())
        } else {
            Default::default()
        };
        (
            if name.is_empty() {
                if self.guest() { "You".into() } else { "Devin user".into() }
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
        self.prefs.aicore_only = false;
        self.desktop = Default::default();
        self.bots_page = Default::default();
        self.prefs.desktop.board = Default::default();
        self.cloud_login = CloudLogin::logout(self.prefs.cloud.remember_login);
        self.prefs.cloud.remember_login = false;
        self.save_prefs();
        self.search.clear();
        self.focus_search = false;
        cloud::api::sign_out();
        self.cloud = Default::default();
        self.hub = Default::default();
        self.catalog = Default::default();
        self.signing_in = false;
        true
    }

    pub fn log_out(&mut self) {
        if self.reset_account_state() {
            if self.auth.is_ready() {
                self.auth = Auth::logout(self.ctx.clone());
            }
        }
    }

    pub fn switch_account(&mut self) {
        let cloud_only = cloud::api::configured() && !self.auth.is_ready();
        if self.reset_account_state() {
            if cloud_only {
                self.cloud_login.switch_to_cloud();
                return;
            }
            self.signing_in = true;
            self.auth = Auth::switch_account(self.ctx.clone());
        }
    }

    pub fn open_settings(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        self.desktop.settings_search.clear();
        self.goto_view(View::Settings);
    }

    /// The account menu behind the avatar.
    pub fn account_menu(&mut self, anchor: &Response) {
        let (name, email) = self.user_identity();
        let b = self.cloud.snap.billing.clone();
        let mut action = None;
        let guest = self.guest();
        let show_menu = |ui: &mut Ui| {
            use snapicon::Icon;
            ui.set_width(MENU_W);
            ui.spacing_mut().item_spacing.y = 2.;
            let width = ui.available_width();
            let (head, _) = ui.allocate_exact_size(vec2(width, 46.), Sense::hover());
            avatar(ui.painter(), head.left_center() + vec2(24., 0.), 16., &name);
            let at = head.left_center() + vec2(50., 0.);
            let room = width - 62.;
            let small = FontId::proportional(12.);
            centered_label(ui, at - vec2(0., 9.), &name, semi(14.), theme::fg(), room);
            let subtitle = match self.provider_workspace() {
                Some(provider) => provider,
                None if guest => "Not signed in to Devin",
                None if b.org_id.is_empty() => email.as_str(),
                None => b.org_id.as_str(),
            };
            centered_label(ui, at + vec2(0., 9.), subtitle, small, theme::sub(), room);
            ui.add_space(4.);
            let theme_name = self.prefs.theme.palette().name;
            for (icon, label, value, act) in [
                (Icon::Gauge, if guest { "Token usage" } else { "Manage usage" }, "", AccountAction::ManageUsage),
                (Icon::Users, "Organization", "", AccountAction::OrgSettings),
                (Icon::Settings, "Settings", "", AccountAction::DevinSettings),
                (Icon::Eye, "Theme", theme_name, AccountAction::Appearance),
            ] {
                if guest && label == "Organization" {
                    continue;
                }
                if menu_row(ui, icon, label, value) {
                    action = Some(act);
                }
            }
            ui.separator();
            if menu_row(ui, Icon::Repeat, "Choose workspace", "") {
                action = Some(AccountAction::Workspace);
            }
            if guest {
                if menu_row(ui, Icon::Users, "Sign in to Devin", "") {
                    action = Some(AccountAction::SignIn);
                }
                return;
            }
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
            Some(AccountAction::Workspace) => self.desktop.agent_store.chooser = true,
            Some(AccountAction::SignIn) => self.end_guest(),
            Some(AccountAction::ManageUsage) if guest => self.open_settings(SettingsTab::Analytics),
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
        let split = area.width() >= 860.;
        let cx = if split { area.left() + area.width() * 0.745 } else { area.center().x };
        let center = area.center().y - 26.;
        let width = (area.width() - 48.).clamp(200., 372.);
        let ink = theme::fg();
        if split {
            let pane = rect(area.min, area.width() * 0.48, area.height());
            p.rect_filled(pane, 0, theme::chrome());
            p.vline(pane.right(), pane.y_range(), Stroke::new(1., theme::border()));
            let start = pos2(pane.left() + pane.width() * 0.13, center - 134.);
            art::revin_logo_sized(&p, start + vec2(27., 0.), 54., theme::primary());
            p.text(start + vec2(70., 0.), Align2::LEFT_CENTER, "Revin", semi(38.), ink);
            p.text(start + vec2(0., 66.), Align2::LEFT_CENTER, "One workspace for your agents.", semi(20.), theme::fg2());
            art::switchyard(ui, rect(pos2(pane.left(), center + 6.), pane.width(), 218.), "welcome_tracks");
        } else {
            art::revin_logo_sized(&p, pos2(cx - width / 2. + 17., center - 185.), 34., theme::primary());
        }
        let store = &self.desktop.agent_store;
        let switching = store.chooser;
        let origin = pos2(cx - width / 2., center - 132.);
        let heading = if switching { "Choose a workspace" } else { "Welcome to Revin" };
        p.text(origin, Align2::LEFT_CENTER, heading, semi(26.), ink);
        p.text(origin + vec2(0., 32.), Align2::LEFT_CENTER, "Choose what runs your new chats.", FontId::proportional(14.), theme::fg2());
        let top = origin + vec2(0., 64.);
        if let Some(id) = store.wanted {
            let codex = id == "codex-acp";
            let ready = self.source_agent(id).is_ok();
            let label = if !ready { "Preparing your agent" } else if codex { "Continue in your browser" } else { "Connecting to Grok" };
            let detail = if ready { "Revin will open your workspace automatically." } else { "Installing the agent for this workspace." };
            let r = rect(top, width, 82.);
            p.rect_filled(r, 12, theme::surface());
            model_picker::paint_brand(ui, r.left_center() + vec2(28., 0.), 24., if codex { "chatgpt" } else { "grok" });
            centered_label(ui, r.left_center() + vec2(54., -10.), label, semi(14.), ink, width - 62.);
            centered_label(ui, r.left_center() + vec2(54., 12.), detail, FontId::proportional(12.), theme::fg2(), width - 62.);
            if action_rows::paint(ui, rect(top + vec2(0., 96.), width, 44.), "cancel_auth", Mark::Symbol(Icon::ArrowLeft), "Back to providers", "", false).clicked() {
                self.cancel_provider_login();
            }
            return;
        }
        if self.signing_in && matches!(self.auth, Auth::Checking(_)) {
            p.text(top, Align2::LEFT_TOP, "Finish signing in to Devin in your browser.", semi(14.), theme::fg2());
            return;
        }
        let missing = matches!(self.auth, Auth::Missing);
        let checking = matches!(self.auth, Auth::Checking(_));
        let devin = if missing { "Install Devin for local sessions" } else if checking { "Checking your account..." }
            else if self.auth.is_ready() { "Use your connected local account" } else { "Sign in with your Devin account" };
        let mut choice = None;
        for (i, (mark, name, detail)) in [
            (Mark::Brand("devin"), "Devin", devin),
            (Mark::Brand("chatgpt"), "ChatGPT", "Use your ChatGPT account through Codex"),
            (Mark::Symbol(Icon::Cloud), "Devin Cloud", "Run sessions in a cloud workspace"),
            (Mark::Brand("grok"), "Grok", "Use Grok Build and sign in on first chat"),
            (Mark::Symbol(Icon::Terminal), "Other agents or your own model", "Continue without signing in to Devin"),
        ].into_iter().enumerate() {
            let r = rect(top + vec2(0., i as f32 * 56.), width, 56.);
            if i == 0 {
                let all = rect(r.min, width, 280.);
                p.rect_filled(all, 12, theme::surface());
                p.rect_stroke(all, 12, Stroke::new(1., theme::border()), StrokeKind::Inside);
            } else {
                p.hline((r.left()+12.)..=(r.right()-12.), r.top(), Stroke::new(1., theme::border_subtle()));
            }
            if action_rows::paint(ui, r.shrink(2.), name, mark, name, detail, false).clicked() { choice = Some(i); }
        }
        let foot = rect(top + vec2(0., 288.), width, 44.);
        let link = if missing { "Check installation" } else { "Create a Devin account" };
        if hit(ui, rect(foot.min, 172., 44.), "signup").clicked() {
            if missing { self.auth = Auth::check(self.ctx.clone(), false); }
            else { cloud::open_url(&format!("{DEVIN_WEB}/signup")); }
        }
        p.text(foot.left_center() + vec2(6., 0.), Align2::LEFT_CENTER, link, semi(12.5), theme::primary());
        if switching {
            p.text(foot.right_center() - vec2(6., 0.), Align2::RIGHT_CENTER, "Cancel", semi(12.5), theme::fg2());
            if hit(ui, rect(foot.right_top() - vec2(76., 0.), 76., 44.), "cancel_switch").clicked() {
                self.desktop.agent_store.chooser = false;
                self.cancel_provider_login();
                return;
            }
        }
        let error = if !self.desktop.agent_store.login_error.is_empty() { Some(&self.desktop.agent_store.login_error) }
            else if let Auth::Failed(e) = &self.auth { Some(e) } else { None };
        if let Some(error) = error {
            let text = p.layout(error.clone(), FontId::proportional(12.5), theme::red(), width);
            p.galley(foot.left_bottom(), text, theme::red());
        }
        if choice.is_some() { self.desktop.agent_store.login_error.clear(); }
        match choice {
            Some(0) if missing => cloud::open_url(GET_DEVIN),
            Some(0) if self.auth.is_ready() => self.enter_workspace(SendTarget::Local, ""),
            Some(0) if !checking => { if !switching { self.prefs.choose_workspace = true; } self.login(); }
            Some(1) => self.start_with("codex-acp"),
            Some(2) => self.cloud_login.open(),
            Some(3) => self.start_with("grok-build"),
            Some(4) => self.continue_as_guest(),
            _ => {}
        }
    }

    pub fn settings_screen(&mut self, ui: &mut Ui, area: Rect) {
        let mut tabs = settings_tabs(true).to_vec();
        if self.guest() {
            tabs.retain(|(tab, ..)| !guest::devin_page(*tab));
            if guest::devin_page(self.settings_tab) {
                self.settings_tab = SettingsTab::Desktop;
            }
        }
        let narrow = area.width() < 700.;
        let nav_w = if narrow { 58. } else { 222. };
        let nav_r = Rect::from_min_max(area.min, pos2(area.left() + nav_w, area.max.y));
        let page_r = Rect::from_min_max(nav_r.right_top(), area.max);
        ui.painter().rect_filled(area, 0, theme::bg());
        ui.painter().rect_filled(nav_r, 0, theme::tint(4));
        ui.painter().vline(nav_r.right(), nav_r.y_range(), Stroke::new(1., theme::border_subtle()));
        self.settings_navigation(ui, nav_r, narrow, &tabs);

        let tab = self.settings_tab;
        let widest = if matches!(tab, SettingsTab::Analytics | SettingsTab::Harness) { 1044. } else { 800. };
        let width = (page_r.width() - if narrow { 32. } else { 72. }).clamp(1., widest);
        let left = page_r.center().x - width / 2.;
        let mark = rect(pos2(left, page_r.top() + 30.), 46., 46.);
        settings_ui::page_mark(ui, mark, tab, None);
        let button = match tab {
            SettingsTab::Shortcuts => "Reset all",
            SettingsTab::Connections if !guest::on() => "Access Mirroring",
            _ => "",
        };
        let button_w = if button.is_empty() { 0. } else { text_width(ui, button, FontId::proportional(13.)) + 28. };
        let organization = &self.cloud.snap.billing.org_name;
        let title = tabs.iter().find(|(other, ..)| *other == tab).map_or("", |(_, _, label, _)| *label);
        let title = if tab == SettingsTab::Organization && !organization.is_empty() { organization.as_str() } else { title };
        let room = width - 62. - button_w;
        centered_label(ui, pos2(mark.right() + 16., mark.top() + 12.), title, semi(24.), theme::fg(), room);
        let about = settings_ui::tagline(tab);
        centered_label(ui, pos2(mark.right() + 16., mark.top() + 36.), about, FontId::proportional(13.), theme::fg2(), room);
        if !button.is_empty() {
            let r = rect(pos2(left + width - button_w, mark.center().y - 15.), button_w, 30.);
            let mut actions = child(ui, r, "page_action");
            let ready = tab != SettingsTab::Shortcuts || !self.prefs.desktop.shortcuts.is_empty();
            if actions.add_enabled(ready, Button::new(RichText::new(button).size(13.)).min_size(r.size())).clicked() {
                if tab == SettingsTab::Shortcuts {
                    self.prefs.desktop.shortcuts.clear();
                    self.save_prefs();
                } else {
                    cloud::open_url(&format!("{DEVIN_WEB}/settings/access-mirroring"));
                }
            }
        }
        let mut top = mark.bottom() + 22.;
        if !settings_ui::parts(tab).is_empty() {
            settings_ui::part_tabs(ui, rect(pos2(left, top), width, 30.), tab);
            top += 46.;
        }
        let part = settings_ui::part(ui, tab);
        let t = motion::appear(ui.ctx(), Id::unique(("settings_tab", tab, part)), motion::OPEN);
        let mut body = child(
            ui,
            Rect::from_min_max(pos2(page_r.left(), top), page_r.max).translate(vec2(0., (1. - t) * 10.)),
            "settings_body",
        );
        body.multiply_opacity(t);
        body.spacing_mut().interact_size.y = 30.;
        settings_ui::show_part(ui, tab);
        let scroll = ScrollArea::vertical().id_salt((tab, part));
        scroll_column(
            &mut body,
            scroll,
            width,
            |ui| {
                match self.settings_tab {
                    SettingsTab::Account => self.settings_account(ui),
                    SettingsTab::Shortcuts => self.keyboard_shortcuts(ui),
                    SettingsTab::Analytics => {
                        self.settings_analytics(ui)
                    }
                    SettingsTab::Desktop => self.desktop_settings(ui),
                    SettingsTab::Memory => self.memory_settings(ui),
                    SettingsTab::Discord => section(ui, "On your profile", |ui| self.presence_settings(ui)),
                    SettingsTab::Phone => section(ui, "Devin on your phone", |ui| self.remote_settings(ui)),
                    SettingsTab::Appearance => self.appearance_settings(ui),
                    SettingsTab::Connections => {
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
                ui.add_space(20.);
            },
        );
        settings_ui::show_all(ui);
    }

    fn settings_navigation(
        &mut self,
        ui: &mut Ui,
        nav_r: Rect,
        narrow: bool,
        tabs: &[Tab],
    ) {
        let mut top = nav_r.top() + 14.;
        if !narrow {
            let (name, email) = self.user_identity();
            let card = rect(nav_r.min + vec2(12., 14.), nav_r.width() - 24., 54.);
            let resp = hit(ui, card, "settings_profile").on_hover_text("Preferences");
            ui.painter().rect_filled(card, 12, theme::tint(8));
            avatar(ui.painter(), card.left_center() + vec2(27., 0.), 16., &name);
            let at = card.left_center() + vec2(52., 0.);
            centered_label(ui, at - vec2(0., 9.), &name, semi(13.5), theme::fg(), card.width() - 60.);
            centered_label(ui, at + vec2(0., 9.), &email, FontId::proportional(11.5), theme::sub(), card.width() - 60.);
            if resp.clicked() {
                self.settings_tab = SettingsTab::Account;
            }
            let search = rect(pos2(card.left(), card.bottom() + 10.), card.width(), 32.);
            search_field(ui, search, &mut self.desktop.settings_search, "Search settings");
            top = search.bottom() + 8.;
        }
        let query = if narrow { String::new() } else { self.desktop.settings_search.trim().to_lowercase() };
        let list = Rect::from_min_max(pos2(nav_r.left(), top), nav_r.max - vec2(0., 8.));
        let mut nav = child(ui, list, "settings_navigation");
        nav.spacing_mut().scroll.bar_outer_margin = 1.;
        let mut selected_tab = None;
        let organization = self.cloud.snap.billing.org_name.clone();
        ScrollArea::vertical()
            .content_margin(Margin { left: 12, right: 12, ..Default::default() })
            .auto_shrink([false, false])
            .id_salt("settings_sections")
            .show(&mut nav, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let mut found = false;
                for &(tab, _, label, words) in tabs {
                    let named = tab == SettingsTab::Organization && !organization.is_empty();
                    let label = if named { organization.as_str() } else { label };
                    let fits = |text: &str| text.to_lowercase().contains(&query);
                    if !query.is_empty() && !fits(label) && !fits(words) {
                        continue;
                    }
                    let group = match tab {
                        SettingsTab::Account => "You",
                        SettingsTab::Appearance => "Revin",
                        SettingsTab::Connections => "Connected",
                        SettingsTab::Organization => "Devin Cloud",
                        SettingsTab::Analytics if guest::on() => "Under the hood",
                        SettingsTab::Bots if !guest::on() => "Under the hood",
                        _ => "",
                    };
                    if !group.is_empty() && query.is_empty() {
                        ui.add_space(if found { 8. } else { 0. });
                        if !narrow {
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                            centered_label(ui, r.left_center() + vec2(8., 0.), group, semi(11.5), theme::sub(), r.width());
                        }
                    }
                    found = true;
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let resp = if narrow { resp.on_hover_text(label) } else { resp };
                    let on = self.settings_tab == tab;
                    selection_fill(ui, r, &resp, on);
                    let center = if narrow { r.center() } else { r.left_center() + vec2(19., 0.) };
                    settings_ui::page_mark(ui, Rect::from_center_size(center, Vec2::splat(22.)), tab, Some(&resp));
                    if !narrow {
                        let font = if on { semi(13.) } else { FontId::proportional(13.) };
                        centered_label(ui, r.left_center() + vec2(40., 0.), label, font, if on { theme::primary() } else { theme::fg2() }, r.width() - 46.);
                    }
                    if resp.clicked() {
                        selected_tab = Some(tab);
                    }
                }
                if !found {
                    ui.label("No matching settings");
                }
            });
        if let Some(tab) = selected_tab {
            self.settings_tab = tab;
            self.goto_view(View::Settings);
        }
    }

    fn settings_analytics(&mut self, ui: &mut Ui) {
        if !self.guest() {
            section(ui, "Your Devin plan", |ui| {
                let slot = desktop::settings_row(ui, "Quota and billing", "Devin's own usage page, in the Browser tab", 100.);
                if ui.place(slot, Button::new(RichText::new("Open").size(13.))).clicked() {
                    self.browse(&format!("{DEVIN_WEB}/settings/usage"));
                }
            });
            ui.add_space(12.);
        }
        self.token_table(ui);
        self.local_usage(ui);
        ui.add_space(16.);
        let act_h = self.activity_card_height(ui.available_width());
        let (activity, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), act_h), Sense::hover());
        self.activity_card(ui, activity);
        if !self.guest() {
            ui.hyperlink_to("Open My Analytics", format!("{DEVIN_WEB}/settings/my-analytics"));
        }
    }

    fn settings_account(&mut self, ui: &mut Ui) {
        let (name, email) = self.user_identity();
        let b = self.cloud.snap.billing.clone();
        let profile_url = format!("{DEVIN_WEB}/settings/preferences");
        section(ui, "Profile", |ui| {
            let picture = desktop::settings_row(ui, "Picture", guest::word("Set your profile picture", "Drawn from your name"), 40.);
            avatar(ui.painter(), picture.center(), 16., &name);
            if !guest::on() && hit(ui, picture, "edit_profile_picture")
                .on_hover_text("Edit profile picture")
                .clicked()
            {
                cloud::open_url(&profile_url);
            }
            for (title, description, value) in [
                ("Name", "Your display name", &name),
                ("Email", "Your account email", &email),
                ("User ID", "Your unique user identifier for API usage", &b.user_id),
            ] {
                if value.is_empty() {
                    continue;
                }
                let value_area =
                    desktop::settings_row(ui, title, description, ui.available_width() * 0.52);
                let value_area = if title == "Name" && !guest::on() && value_area.width() >= 100. {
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
            if !guest::on() && ui.available_width() * 0.52 < 100. {
                ui.hyperlink_to("Edit profile", profile_url);
            }
        });
        let mut theme_id = self.prefs.theme;
        let mut contrast = self.prefs.desktop.high_contrast;
        let mut wide_chat = self.prefs.desktop.wide_chat;
        let mut changed = false;
        section(ui, "At a glance", |ui| {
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
            let r = desktop::settings_row(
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
                let slot = desktop::settings_row(ui, title, detail, 38.);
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
            let r = desktop::settings_row(ui, "Chat width", "Set the width of the conversation", width);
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

        let cli = match &self.auth {
            Auth::Ready(info) => {
                format!("{} · {}", info.email, if info.tier.is_empty() { &info.plan } else { &info.tier })
            }
            _ => "Not signed in".into(),
        };
        let cloud_on = cloud::api::configured();
        let cloud = if !cloud_on {
            "Not signed in".to_owned()
        } else if self.cloud.loading {
            "Connecting…".to_owned()
        } else if self.cloud.snap.connected {
            let parts = [b.user_name.as_str(), &b.org_name].into_iter().filter(|part| !part.is_empty());
            parts.collect::<Vec<_>>().join(" · ")
        } else {
            self.cloud.snap.error.clone()
        };
        let login = self.github.login.clone();
        let github = if login.is_empty() { "Not connected".to_owned() } else { format!("@{login}") };
        let mut open = None;
        let guest = self.guest();
        section(ui, "Connected accounts", |ui| {
            let rows = [
                ("Devin agent", &cli, self.auth.is_ready(), "Manage"),
                ("Devin Cloud", &cloud, self.cloud.snap.connected, if cloud_on { "Usage" } else { "Sign in" }),
                ("GitHub", &github, !login.is_empty(), if login.is_empty() { "Connect" } else { "Manage" }),
            ];
            for (i, (title, state, on, action)) in rows.into_iter().enumerate() {
                if guest && i < 2 {
                    continue;
                }
                let slot = desktop::settings_row(ui, title, state, 118.);
                let dot = pos2(slot.left() + 4., slot.center().y);
                ui.painter().circle_filled(dot, 4., if on { theme::green() } else { theme::sub() });
                let button = Rect::from_min_max(slot.min + vec2(18., 0.), slot.max);
                if ui.place(button, Button::new(RichText::new(action).size(13.))).clicked() {
                    open = Some(i);
                }
            }
        });
        match open {
            Some(0) => cloud::open_url(&format!("{DEVIN_WEB}/settings/general")),
            Some(1) if cloud_on => cloud::open_url(&format!("{DEVIN_WEB}/settings/usage")),
            Some(1) => self.cloud_login.open(),
            Some(_) => self.open_settings(SettingsTab::Connections),
            None => {}
        }

        let (mut switch, mut log_out, mut sign_in) = (false, false, false);
        section(ui, "Sign-in", |ui| {
            if guest {
                let slot = desktop::settings_row(ui, "Devin account", "Adds Devin's own agent, Devin Cloud and your phone", 100.);
                sign_in = ui.place(slot, Button::new(RichText::new("Sign in").size(13.))).clicked();
                return;
            }
            let slot = desktop::settings_row(ui, "Switch account", "Use another Devin account on this computer", 100.);
            switch = ui.place(slot, Button::new(RichText::new("Switch").size(13.))).clicked();
            let slot = desktop::settings_row(ui, "Sign out", "Your local sessions stay on this computer", 100.);
            let red = theme::red();
            let label = RichText::new("Log out").size(13.).color(red);
            let button = Button::new(label).fill(red.gamma_multiply(0.12));
            log_out = ui.place(slot, button.stroke(Stroke::new(1., red.gamma_multiply(0.35)))).clicked();
        });
        if sign_in {
            self.end_guest();
        } else if switch {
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
        if settings_ui::parts(SettingsTab::Harness)[settings_ui::part(ui, SettingsTab::Harness)].0 == "Task sheet" {
            self.task_sheet(ui);
            return;
        }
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
            let live = if self.hub.ready { theme::green() } else { theme::amber() };
            settings_ui::fact(ui, "Devin agent", "Agent Client Protocol", None);
            settings_ui::fact(ui, "Version", &version, None);
            settings_ui::fact(ui, "Status", &status, Some(live));
            settings_ui::fact(ui, "Binary", &agent::devin_binary().display().to_string(), None);
            settings_ui::fact(ui, "MCP servers", &self.hub.mcp_servers.len().to_string(), None);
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
            let slot = desktop::settings_row(ui, "Folder", &folder, 100.);
            change = ui.place(slot, Button::new(RichText::new("Change").size(13.))).clicked();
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
                self.notice = guest::word("Stop Devin before switching projects.", "Stop the agent before switching projects.").into();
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
            let current = (self.cloud_mode && !self.aicore_mode, self.aicore_mode);
            let places = [("Devin Local", (false, false)), ("Devin Cloud", (true, false)), ("aicore", (false, true))];
            let now = places.iter().find(|(_, value)| *value == current).map_or("Devin Local", |(name, _)| *name);
            let slot = desktop::settings_row(ui, "Run new sessions", "You can change it for each session on Home", 220.);
            let button = settings_ui::select(ui, slot, "run_in", Some(now), now);
            Popup::menu(&button).width(220.).show(|ui| {
                for (name, value) in places {
                    if settings_ui::menu_row(ui, Some(name), name, value == current) {
                        (self.cloud_mode, self.aicore_mode) = value;
                        self.prefs.run_with_aicore = self.aicore_mode;
                        changed = true;
                    }
                }
            });
            let name_of = |list: &[agent::ConfigChoice], value: &str| {
                let known = list.iter().find(|c| c.value == value).map(|c| c.name.clone());
                known.unwrap_or_else(|| if value.is_empty() { "Agent default".into() } else { value.to_owned() })
            };
            let slot = desktop::settings_row(ui, "Permission mode", "What the agent may do without asking", 220.);
            let button = settings_ui::select(ui, slot, "mode", None, &name_of(&modes, &self.prefs.mode));
            Popup::menu(&button).width(240.).show(|ui| {
                for mode in &modes {
                    if settings_ui::menu_row(ui, None, &mode.name, mode.value == self.prefs.mode) {
                        self.prefs.mode = mode.value.clone();
                        changed = true;
                    }
                }
            });
            let slot = desktop::settings_row(ui, "Model", "The model new sessions start with", 220.);
            let name = model_picker::clean_base_name(&name_of(models, &self.prefs.model));
            let logo = (!self.prefs.model.is_empty()).then_some(self.prefs.model.as_str());
            let button = settings_ui::select(ui, slot, "model", logo, &name);
            Popup::menu(&button).width(340.).show(|ui| {
                ScrollArea::vertical().max_height(420.).show(ui, |ui| {
                    if let Some(id) = model_picker::choices(ui, models, &self.prefs.model) {
                        self.prefs.model = id;
                        changed = true;
                        ui.close();
                    }
                });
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
            const WIDE: f32 = 320.;
            let wide = WIDE.min(ui.available_width() * 0.5);
            let slot = desktop::settings_row(ui, "API of the model", "Which protocol your provider speaks", 220.);
            let apis = [("anthropic", "Anthropic Messages", "anthropic"), ("openai", "OpenAI-compatible", "openai")];
            let api = if a.provider == "openai" { apis[1] } else { apis[0] };
            let button = settings_ui::select(ui, slot, "api", Some(api.2), api.1);
            Popup::menu(&button).width(220.).show(|ui| {
                for (id, name, logo) in apis {
                    if settings_ui::menu_row(ui, Some(logo), name, id == api.0) {
                        a.provider = id.to_owned();
                    }
                }
            });
            let field = |ui: &mut Ui, title: &str, about: &str, hint: &str, text: &mut String, width: f32| {
                let slot = desktop::settings_row(ui, title, about, width);
                let edit = TextEdit::singleline(text).id_salt(title).hint_text(hint);
                ui.place(slot, edit.desired_width(slot.width())).changed()
            };
            let resolved = a.provider_config().base_url;
            field(ui, "Base URL", "Leave it empty for the usual one", &resolved, &mut a.base_url, wide);
            let key = format!("The environment variable with your key. {}", a.key_status());
            field(ui, "Key variable", &key, "AICORE_API_KEY", &mut a.api_key_env, wide);
            let hint = aicore::provider::default_model(a.kind());
            field(ui, "Model", "The model to use", hint, &mut a.model, wide);
            if !self.model_probe.models.is_empty() {
                let slot = desktop::settings_row(ui, "Models it offers", "Updated every 30 minutes while active", wide);
                let shown = if a.model.is_empty() { hint } else { a.model.as_str() }.to_owned();
                let button = settings_ui::select(ui, slot, "offered", Some(&shown), &shown);
                Popup::menu(&button).width(340.).show(|ui| {
                    let models = &self.model_probe.models;
                    ScrollArea::vertical().max_height(320.).show_rows(ui, 34., models.len(), |ui, range| {
                        for m in &models[range] {
                            if model_picker::compact_row(ui, a.model == *m, m, m).clicked() {
                                a.model = m.clone();
                                ui.close();
                            }
                        }
                    });
                });
            }
            let mut extra = a.models.join(", ");
            if field(ui, "Other models", "Also in the picker, with commas between them", "model-a, model-b", &mut extra, wide) {
                a.models = extra.split(',').map(|m| m.trim().to_owned()).filter(|m| !m.is_empty()).collect();
            }
            let slot = desktop::settings_row(ui, "Permission mode", a.effective_mode().description(), 220.);
            let mode = a.effective_mode();
            let button = settings_ui::select(ui, slot, "aicore_mode", None, mode.label());
            Popup::menu(&button).width(220.).show(|ui| {
                for m in aicore::PermissionMode::ALL {
                    if settings_ui::menu_row(ui, None, m.label(), m.id() == mode.id()) {
                        a.mode = m.id().to_owned();
                    }
                }
            });
            app_settings::switch(ui, "MCP servers of Claude Desktop", "Load the servers from its configuration", &mut a.claude_desktop_mcp);
            field(ui, "MCP servers from a file", "A JSON file with an mcpServers object", "C:/servers.json", &mut a.mcp_config, wide);
            let slot = desktop::settings_row(ui, "Longest answer", "In tokens. Drag to change it", 112.);
            ui.place(slot, DragValue::new(&mut a.max_tokens).range(256..=128_000).speed(256));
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
        let guest = self.guest();
        section(ui, "Revin", |ui| {
            settings_ui::fact(ui, "Version", env!("CARGO_PKG_VERSION"), None);
            if !guest {
                settings_ui::fact(ui, "Devin agent", &agent::devin_binary().display().to_string(), None);
                settings_ui::fact(ui, "Devin desktop app", &desktop.display().to_string(), None);
            }
            settings_ui::fact(ui, "Data folder", &platform::app_dir().display().to_string(), None);
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if !guest && ui.button("Open Devin desktop app").clicked() {
                    self.notice = match platform::open_devin_desktop() {
                        Ok(_) => "Opening the Devin desktop app".into(),
                        Err(e) => format!("Could not open the Devin desktop app: {e}"),
                    };
                }
                if ui.button("Report a problem").clicked() {
                    report_problem();
                }
                if !guest && ui.button("Devin docs").clicked() {
                    cloud::open_url("https://docs.devin.ai");
                }
                if !guest && ui.button("Devin on the web").clicked() {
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
