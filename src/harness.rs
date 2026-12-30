//! Home as the control room for agents: where the next task runs, what needs you and what is
//! running.
use super::*;
use agent::{Chat, ChatItem};
use model_picker::SendTarget;
use snapicon::Icon;

const ROW: f32 = 46.;
const GROUP_ROW: f32 = 38.;

fn list_space(room: f32, groups: f32, history: f32) -> [f32; 2] {
    // Share overflow equally, but never reserve empty rows for a short list.
    let half = room / 2.;
    [groups.min(room - history.min(half)), history.min(room - groups.min(half))]
}

#[test]
fn team_dropdowns_fit_their_contents_before_splitting() {
    assert_eq!(list_space(600., 38., 0.), [38., 0.]);
    assert_eq!(list_space(600., 38., 900.), [38., 562.]);
    assert_eq!(list_space(600., 900., 900.), [300., 300.]);
    assert_eq!(list_space(600., 900., 0.), [600., 0.]);
}
/// Height of the strip under the Home composer that says where a task runs.
pub(super) const TRAY_H: f32 = 42.;
pub(super) const BOTS_H: f32 = 100.;
pub(super) const MAX_AGENTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    NeedsYou,
    Paused,
    Working,
}

impl State {
    fn color(self) -> Color32 {
        match self {
            Self::NeedsYou => theme::amber(),
            Self::Paused => theme::sub(),
            Self::Working => theme::primary(),
        }
    }
}

enum Target {
    Tab(u64),
    Session(Entry),
}

pub(super) struct AgentLine {
    state: State,
    title: String,
    step: String,
    status: String,
    target: Target,
}

/// What an open conversation is doing, or `None` when it is idle.
fn activity(chat: &Chat) -> Option<(State, String, String)> {
    if let Some(request) = chat.permissions.first() {
        let need = if requests::is_question(request) {
            "Has a question"
        } else {
            "Needs approval"
        };
        return Some((
            State::NeedsYou,
            requests::title(request).to_owned(),
            need.into(),
        ));
    }
    if chat.waiting {
        let done = chat.plan.iter().filter(|s| s.status == "completed").count();
        let current = chat.plan.iter().find(|s| s.status == "in_progress");
        let step = current.map(|s| s.content.clone()).or_else(|| {
            chat.items.iter().rev().find_map(|item| match item {
                ChatItem::Tool(tool) => Some(tool.title.clone()),
                _ => None,
            })
        });
        let status = if chat.plan.is_empty() {
            "Working".into()
        } else {
            format!("Step {} of {}", (done + 1).min(chat.plan.len()), chat.plan.len())
        };
        return Some((State::Working, step.unwrap_or_else(|| "Thinking".into()), status));
    }
    (!chat.queue.is_empty()).then(|| {
        let n = chat.queue.len();
        (
            State::Paused,
            format!("{n} queued {}", if n == 1 { "message" } else { "messages" }),
            "Paused".into(),
        )
    })
}

impl App {
    pub(super) fn agent_lines(&self, entries: &[Entry]) -> Vec<AgentLine> {
        let open: Vec<&Chat> = std::iter::once(&self.chat)
            .filter(|_| self.chatting)
            .chain(self.background.iter().map(|tab| &tab.chat))
            .collect();
        let mut lines: Vec<AgentLine> = open
            .iter()
            .filter_map(|chat| {
                let (state, step, status) = activity(chat)?;
                Some(AgentLine {
                    state,
                    title: chat.title.clone(),
                    step,
                    status,
                    target: Target::Tab(chat.tab_id),
                })
            })
            .collect();
        for e in entries.iter().filter(|e| !e.done) {
            let Selection::Cloud(id) = &e.sel else { continue };
            if open.iter().any(|chat| chat.id.as_ref() == Some(id)) {
                continue;
            }
            let (state, status) = match e.status {
                board::Status::Review => (State::NeedsYou, "Needs review"),
                board::Status::Running => (State::Working, "Working"),
                _ => continue,
            };
            lines.push(AgentLine {
                state,
                title: e.title.clone(),
                step: format!("Devin Cloud · {}", e.when),
                status: status.into(),
                target: Target::Session(e.clone()),
            });
        }
        lines.sort_by_key(|line| line.state);
        lines
    }

    pub(super) fn agents_height(lines: &[AgentLine]) -> f32 {
        if lines.is_empty() {
            0.
        } else {
            50. + ROW * lines.len().min(MAX_AGENTS) as f32
        }
    }

    pub(super) fn agents_card(&mut self, ui: &mut Ui, r: Rect, lines: Vec<AgentLine>) {
        let icon = self.card(ui, r, "Agents");
        snapicon::paint(ui.painter(), icon, Icon::Bot, 14., theme::fg2(), 0.);
        let needs = lines.iter().filter(|l| l.state == State::NeedsYou).count();
        let summary = if needs > 0 {
            format!("{needs} waiting for you")
        } else {
            format!("{} active", lines.len())
        };
        ui.painter().text(
            pos2(r.right() - 16., r.top() + 21.),
            Align2::RIGHT_CENTER,
            summary,
            FontId::proportional(12.),
            if needs > 0 { theme::amber() } else { theme::sub() },
        );
        let mut open = None;
        for (i, line) in lines.into_iter().take(MAX_AGENTS).enumerate() {
            let row = rect(
                pos2(r.left() + 6., r.top() + 42. + ROW * i as f32),
                r.width() - 12.,
                ROW,
            );
            let resp = hit(ui, row, &format!("agent_{i}"))
                .on_hover_text(format!("{}\n{}", line.title, line.step));
            resp.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("{}, {}", line.title, line.status))
            });
            let color = line.state.color();
            let dot = pos2(row.left() + 16., row.center().y);
            if line.state == State::Working {
                let t = ui.input(|i| i.time) as f32;
                let pulse = 0.5 + 0.5 * (t * 3.).sin();
                ui.painter()
                    .circle_filled(dot, 4. + 3. * pulse, color.gamma_multiply(0.28 * (1. - pulse) + 0.08));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
            ui.painter().circle_filled(dot, 3.5, color);
            let status_w = text_width(ui, &line.status, semi(12.));
            ui.painter().text(
                pos2(row.right() - 10., row.center().y),
                Align2::RIGHT_CENTER,
                &line.status,
                semi(12.),
                if line.state == State::NeedsYou { color } else { theme::sub() },
            );
            let left = row.left() + 34.;
            let width = (row.right() - left - status_w - 26.).max(20.);
            centered_label(
                ui,
                pos2(left, row.center().y - 9.),
                &line.title,
                FontId::proportional(13.5),
                theme::fg(),
                width,
            );
            centered_label(
                ui,
                pos2(left, row.center().y + 9.),
                &line.step,
                FontId::proportional(12.),
                theme::sub(),
                width,
            );
            if resp.clicked() {
                open = Some(line.target);
            }
        }
        match open {
            Some(Target::Tab(id)) => self.jump_to_tab(id),
            Some(Target::Session(entry)) => self.open_entry(entry),
            None => {}
        }
    }

    pub(super) fn task_starters(&mut self, ui: &mut Ui, origin: Pos2) {
        let mut x = origin.x;
        for (icon, label, prompt) in [
            (Icon::BookOpen, "Explain project", "Explain this project's structure, entry points and how to run it locally."),
            (Icon::GitBranch, "Review changes", "Review the current changes for regressions and missing tests. Cite the relevant files."),
            (Icon::Bug, "Find a bug", "Help me diagnose this issue. Here is what I expected and what happened instead: "),
        ] {
            let width = text_width(ui, label, semi(13.)) + 46.;
            let r = rect(pos2(x, origin.y), width, 44.);
            let resp = hit(ui, r, label).on_hover_text(prompt);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            let chip = r.shrink2(vec2(0., 5.));
            ui.painter().rect_filled(chip, 9, theme::tint(7));
            ui.painter().rect_filled(chip, 9, motion::hover_fill(ui.ctx(), &resp, 16));
            focus_outline(ui.painter(), chip, 9, &resp);
            art::icon_resp(ui, r.left_center() + vec2(17., 0.), icon, 15., theme::primary(), &resp);
            ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, label, semi(13.), theme::fg2());
            if resp.clicked() {
                if !self.draft.is_empty() && !self.draft.ends_with('\n') { self.draft.push('\n'); }
                self.draft.push_str(prompt);
                self.focus_prompt = true;
                ui.ctx().request_repaint();
            }
            x += width + 8.;
        }
    }

    pub(super) fn team_list_heights(&self, ui: &Ui, room: f32, people: usize, sessions: usize) -> [f32; 2] {
        let [groups, history] = self.desktop.team_lists;
        let wanted = list_space(
            room.max(184.),
            if groups && people > 0 { self.prefs.groups.len() as f32 * GROUP_ROW } else { 0. },
            if history { sessions.max(1) as f32 * ROW } else { 0. },
        );
        std::array::from_fn(|i| ui.ctx().animate_value_with_time(Id::unique(("team_height", i)), wanted[i], motion::OPEN))
    }

    pub(super) fn workspace_dock(&mut self, ui: &mut Ui, area: Rect, people: usize, side: bool, heights: [f32; 2]) {
        let p = ui.painter().clone();
        if !side {
            p.hline(area.x_range(), area.top(), Stroke::new(1., theme::border()));
        }
        let mut y = area.top() + 20.;
        let title = if self.guest() { "Workspace" } else { "Your team" };
        p.text(pos2(area.left() + 10., y), Align2::LEFT_CENTER, title, semi(15.), theme::fg());
        if !self.guest() {
            let more = rect(pos2(area.right() - 72., y - 15.), 72., 30.);
            let resp = hit(ui, more, "manage_team");
            p.rect_filled(more, 7, motion::hover_fill(ui.ctx(), &resp, 14));
            p.text(more.center(), Align2::CENTER_CENTER, "Manage", semi(12.), theme::primary());
            if resp.clicked() { self.goto_view(View::Leaders); }
        }
        y += 20.;
        let mut open = None;
        for (i, leader) in self.prefs.leaders.iter().take(people).enumerate() {
            let t = motion::appear_after(ui.ctx(), Id::unique(("dock", &leader.id)), i as f32 * 0.04, 0.24);
            let row = rect(pos2(area.left(), y), area.width(), 50.);
            let resp = hit(ui, row, &format!("dock_{}", leader.id)).on_hover_text(format!("Chat with {}", leader.name));
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &leader.name));
            p.rect_filled(row, 10, motion::hover_fill(ui.ctx(), &resp, 14));
            focus_outline(&p, row, 10, &resp);
            let at = row.left_center() + vec2(27., 0.);
            leaders_page::paint_face(ui, leader, at, 17. + motion::hover(ui.ctx(), &resp), self.leader_mood(&leader.id));
            let text = at + vec2(28. + 6. * (1. - t), 0.);
            let model = self.leader_model_label(leader);
            centered_label(ui, text - vec2(0., 9.), &leader.name, semi(14.), theme::fg().gamma_multiply(t), row.width() - 68.);
            centered_label(ui, text + vec2(0., 10.), model, FontId::proportional(12.), theme::sub().gamma_multiply(t), row.width() - 68.);
            if resp.clicked() { open = Some(leader.id.clone()); }
            y += 52.;
        }
        if let Some(id) = open { self.open_leader(&id, false); }
        y += 9.;
        p.hline(area.x_range(), y, Stroke::new(1., theme::border_subtle()));
        let first = if self.guest() { (Icon::Code, "Open editor") }
            else if people == 0 { (Icon::Plus, "Create a leader") }
            else { (Icon::Users, "Group chats") };
        let mut expanded = self.desktop.team_lists;
        if people == 0 { expanded[0] = false; }
        for (i, (icon, label)) in [first, (Icon::History, "History sessions")].into_iter().enumerate() {
            let row = rect(pos2(area.left(), y + 4.), area.width(), 44.);
            let has_action = i == 1 || people > 0;
            let mut toggle = row;
            if has_action {
                toggle.max.x -= 32.;
                let action = Rect::from_center_size(row.right_center() - vec2(15., 0.), Vec2::splat(28.));
                let (glyph, hint) = if i == 0 { (Icon::Plus, "New group chat") } else { (Icon::ExternalLink, "Open sessions board") };
                let button = hit(ui, action, hint).on_hover_text(hint);
                button.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
                art::icon_resp(ui, action.center(), glyph, if i == 0 { 16. } else { 13. }, theme::fg2(), &button);
                if button.clicked() {
                    if i == 0 { self.new_group(); } else { self.goto_view(View::Board); }
                }
            }
            let resp = hit(ui, toggle, label);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            art::icon_resp(ui, row.left_center() + vec2(18., 0.), icon, 16., theme::fg2(), &resp);
            centered_label(ui, row.left_center() + vec2(36., 0.), label, semi(13.), theme::fg(), toggle.width() - 60.);
            let turn = ui.ctx().animate_bool_with_time(resp.id.with("turn"), expanded[i], motion::OPEN);
            let angle = turn * std::f32::consts::FRAC_PI_2;
            art::chevron(&p, toggle.right_center() - vec2(12., 0.), vec2(angle.cos(), angle.sin()), theme::sub());
            if resp.clicked() {
                if i == 0 && self.guest() {
                    self.toggle_editor();
                } else if i == 0 && people == 0 {
                    self.new_leader();
                    self.goto_view(View::Leaders);
                } else if i == 0 && self.prefs.groups.is_empty() {
                    self.new_group();
                } else {
                    self.desktop.team_lists[i] = !expanded[i];
                    ui.ctx().request_repaint();
                }
            }
            y += 44.;
            let list_h = heights[i];
            if list_h >= 1. {
                let bounds = rect(row.left_bottom(), row.width(), list_h);
                self.team_list(ui, bounds, i == 0);
                y += list_h;
                if i == 0 { p.hline(area.x_range(), bounds.bottom(), Stroke::new(1., theme::border_subtle())); }
            }
        }
    }

    fn team_list(&mut self, ui: &mut Ui, bounds: Rect, groups: bool) {
        let key = if groups { "dock_groups" } else { "dock_sessions" };
        let mut list = child(ui, bounds, key);
        list.shrink_clip_rect(bounds);
        list.spacing_mut().item_spacing.y = 0.;
        let scroll = ScrollArea::vertical().id_salt(key).auto_shrink([false, false]);
        if groups {
            let mut open = None;
            scroll.show_rows(&mut list, GROUP_ROW, self.prefs.groups.len(), |ui, visible| {
                for index in visible {
                    let group = &self.prefs.groups[index];
                    let (r, response) = hover_row(ui, GROUP_ROW);
                    let at = r.left_center();
                    for (i, leader) in self.prefs.leaders.iter().filter(|l| group.members.contains(&l.id)).take(2).enumerate() {
                        leaders_page::paint_face(ui, leader, at + vec2(16. + i as f32 * 10., 0.), 10., self.group_mood(&group.id, &leader.id));
                    }
                    centered_label(ui, at + vec2(44., 0.), &group.name, FontId::proportional(13.), theme::fg2(), r.width() - 52.);
                    if response.on_hover_text(&group.name).clicked() { open = Some(group.id.clone()); }
                }
            });
            if let Some(id) = open { self.open_group(&id); }
        } else {
            let entries = self.entries();
            let mut open = None;
            if entries.is_empty() {
                centered_label(&list, bounds.left_center() + vec2(36., 0.), "No sessions yet", FontId::proportional(12.), theme::sub(), bounds.width() - 44.);
                return;
            }
            scroll.show_rows(&mut list, ROW, entries.len(), |ui, visible| {
                for index in visible {
                    let entry = &entries[index];
                    if row(ui, entry, self.selected.as_ref() == Some(&entry.sel), ROW) {
                        open = Some(entry.clone());
                    }
                }
            });
            if let Some(entry) = open { self.open_entry(entry); }
        }
    }

    pub(super) fn home_header(&mut self, ui: &mut Ui, composer: Rect) {
        let wide = composer.width() >= 476.;
        let y = composer.top() - if wide { 44. } else { 35. };
        let title = if matches!(self.selected, Some(Selection::Draft(_))) {
            "Draft"
        } else {
            "New session"
        };
        let room = composer.width() - if self.guest() { 0. } else { 152. };
        if let Some(provider) = self.provider_workspace().filter(|_| title == "New session" && room >= 160.) {
            let size = if wide { 27. } else { 20. };
            self.paint_agent(ui, pos2(composer.left() + size / 2., y), size, &self.prefs.selected_acp_agent, provider);
            let title = if self.prefs.selected_acp_agent == "codex-acp" { "ChatGPT" } else { provider };
            centered_label(ui, pos2(composer.left() + size + 10., y), title, semi(if wide { 22. } else { 17. }), theme::fg(), (room - size - 10.).min(175.));
        } else if room >= 116. {
            centered_label(ui, pos2(composer.left(), y), title, semi(if wide { 29. } else { 18. }), theme::fg(), room);
        } else {
            art::revin_logo_sized(ui.painter(), pos2(composer.left() + 12., y), 23., theme::primary());
        }
        if wide {
            if composer.width() >= 580. && !self.prefs.desktop.look.mascots.on {
                art::switchyard(ui, rect(pos2(composer.left() + 216., y - 20.), composer.width() - 398., 40.), "task_tracks");
            }
            let project = model_picker::folder_name(&self.folder);
            let caption = if self.cloud_mode && !self.aicore_mode { "Devin Cloud" } else { &project };
            centered_label(ui, pos2(composer.left(), y + 25.), caption, FontId::monospace(12.), theme::sub(), room.min(206.));
        }
        if !self.guest() {
            self.target_switch(ui, pos2(composer.right(), y));
        }
    }

    /// Cloud or Local. The thumb glides and the rest of the composer follows on the same frame.
    fn target_switch(&mut self, ui: &mut Ui, right: Pos2) {
        const LABELS: [(&str, &str); 2] = [
            ("Cloud", "Run on a Devin Cloud machine (Ctrl+')"),
            ("Local", "Run on this computer (Ctrl+')"),
        ];
        let active = usize::from(self.send_target() != SendTarget::Cloud);
        let widths = LABELS.map(|(label, _)| text_width(ui, label, semi(13.)) + 28.);
        let track = rect(
            right - vec2(widths[0] + widths[1] + 6., 16.),
            widths[0] + widths[1] + 6.,
            32.,
        );
        let id = ui.scope_id().with("target_switch");
        let p = ui.painter().clone();
        p.rect_filled(track, 16, theme::surface());
        p.rect_stroke(track, 16, Stroke::new(1., theme::border()), StrokeKind::Inside);
        let from = if active == 0 { 0. } else { widths[0] };
        let x = motion::slide(ui.ctx(), id.with("x"), from);
        let w = motion::slide(ui.ctx(), id.with("w"), widths[active]);
        // The thumb stretches while it travels, then settles.
        let travel = (1. - (x / widths[0] * 2. - 1.).abs()).clamp(0., 1.);
        let thumb = rect(
            track.min + vec2(3. + x - travel * 4., 3. + travel * 1.5),
            w + travel * 8.,
            26. - travel * 3.,
        );
        art::raised(&p, thumb, 13);
        let mut next = None;
        for (i, (label, tip)) in LABELS.into_iter().enumerate() {
            let r = rect(
                track.min + vec2(3. + if i == 0 { 0. } else { widths[0] }, 3.),
                widths[i],
                26.,
            );
            let resp = ui
                .interact(r, id.with(i), Sense::click())
                .on_hover_text(tip)
                .on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == active, label));
            focus_outline(&p, r, 13, &resp);
            let near = 1. - ((r.center().x - thumb.center().x).abs() / widths[0]).clamp(0., 1.);
            let near = near.max(motion::hover(ui.ctx(), &resp) * 0.6);
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                semi(13.),
                theme::sub().lerp_to_gamma(theme::fg(), near),
            );
            if resp.clicked() && i == 0 && !cloud::api::configured() {
                self.cloud_login.open();
            } else if resp.clicked() && i != active {
                next = Some(i);
            }
        }
        match next {
            Some(0) => self.set_send_target(SendTarget::Cloud),
            Some(_) => {
                let local = self.desktop.local_target.unwrap_or(SendTarget::Local);
                self.set_send_target(local);
            }
            None => {}
        }
    }

    /// The shell around the Home composer. Local shows the workspace, folder and agent; Cloud shows
    /// the machine and organization.
    pub(super) fn composer_tray(&mut self, ui: &mut Ui, composer: Rect) {
        let outer = Rect::from_min_max(
            composer.min - vec2(6., 6.),
            composer.max + vec2(6., TRAY_H),
        );
        let radius = Composer::new(composer.width(), true).radius + 6;
        art::shell(ui.painter(), outer, radius);
        let cloud = self.cloud_mode && !self.aicore_mode;
        let t = motion::appear(ui.ctx(), Id::unique(("home_tray", cloud)), 0.2);
        let mut tray = ui.new_child(UiBuilder::new().id_salt("home_tray").max_rect(outer));
        tray.multiply_opacity(t);
        let ui = &mut tray;
        let y = composer.bottom() + TRAY_H * 0.5 - 1.;
        let mut x = composer.left() + 6. + (1. - t) * if cloud { -10. } else { 10. };
        let end = composer.right() - 6.;
        if cloud {
            self.cloud_tray(ui, &mut x, end, y);
        } else {
            self.local_tray(ui, &mut x, end, y);
        }
    }

    fn cloud_tray(&mut self, ui: &mut Ui, x: &mut f32, end: f32, y: f32) {
        if !cloud::api::configured() {
            if tray_button(ui, x, end, y, Icon::Users, "Sign in to Cloud", false, "Sign in with a personal access token")
                .is_some_and(|button| button.clicked())
            {
                self.cloud_login.open();
            }
            return;
        }
        use agent::CloudPlatform as P;
        let platform = self.desktop.cloud_platform;
        let label = if platform == P::Automatic { "Automatic machine" } else { platform.label() };
        let Some(machine) = tray_button(ui, x, end, y, Icon::Monitor, label, true, "Cloud machine") else {
            return;
        };
        let mut settings = false;
        motion::menu(&machine, 210., |ui| {
            for choice in [P::Automatic, P::Ubuntu, P::MacOs, P::Windows] {
                if menu_row(ui, Icon::Monitor, choice.label(), choice == platform) {
                    self.desktop.cloud_platform = choice;
                    ui.close();
                }
            }
            ui.separator();
            if menu_row(ui, Icon::Settings, "Cloud settings…", false) {
                settings = true;
                ui.close();
            }
        });
        if settings {
            self.open_settings(account::SettingsTab::Directory);
        }
        let org = self.cloud.snap.billing.org_name.clone();
        let several = self.cloud.snap.orgs.len() > 1;
        if org.is_empty() {
            return;
        }
        let Some(button) = tray_button(ui, x, end, y, Icon::Users, &org, several, "Organization") else {
            return;
        };
        if !several {
            return;
        }
        let mut pick = None;
        motion::menu(&button, 250., |ui| {
            for item in &self.cloud.snap.orgs {
                let current = item.org_id == self.cloud.snap.billing.org_id;
                if menu_row(ui, Icon::Users, &item.name, current) && !current {
                    pick = Some(item.org_id.clone());
                    ui.close();
                }
            }
        });
        if let Some(id) = pick {
            self.switch_org(id);
        }
    }

    fn local_tray(&mut self, ui: &mut Ui, x: &mut f32, end: f32, y: f32) {
        let Some(place) = tray_button(ui, x, end, y, Icon::Computer, "Local", true, "Where the agent works") else {
            return;
        };
        motion::menu(&place, 236., |ui| {
            if menu_row(ui, Icon::Monitor, "This computer", true) {
                ui.close();
            }
            let remote = if cfg!(windows) { "Worktree, WSL or SSH…" } else { "Worktree or SSH…" };
            if menu_row(ui, Icon::GitBranch, remote, false) {
                self.desktop.workspaces.open = true;
                ui.close();
            }
        });
        let folder = self.folder.clone();
        let tip = if self.git.info.branch.is_empty() {
            folder.display().to_string()
        } else {
            format!("{} · {}", folder.display(), self.git.info.branch)
        };
        let more = self.linked_folders();
        let name = folders::label(&folder, more.len());
        let tip = more.iter().fold(tip, |tip, dir| format!("{tip}\n+ {}", dir.display()));
        if let Some(button) = tray_button(ui, x, end, y, Icon::Folder, &name, false, &tip) {
            let action = model_picker::show_folder_menu(&button, &folder, &more, &self.prefs.recent_folders);
            self.apply_folder_action(action);
        }
        let aicore = self.aicore_mode;
        let picked = self.prefs.selected_acp_agent.clone();
        let agents: Vec<(String, String)> = self
            .desktop
            .acp_agents
            .iter()
            .filter(|a| a.available)
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect();
        let current = if aicore {
            "aicore"
        } else {
            agents
                .iter()
                .find(|(id, _)| *id == picked)
                .map_or(if picked.is_empty() { "Devin Local" } else { "Agent unavailable" }, |(_, name)| name)
        };
        if !agents.is_empty() {
            self.load_agent_icons();
        }
        let own_model = self.prefs.aicore.model.clone();
        let logo_at = pos2(*x + 15., y);
        let Some(button) = tray_button(ui, x, end, y, None, current, true, "Agent") else {
            return;
        };
        let paint = |ui: &Ui, at: Pos2, id: &str, name: &str| match id {
            "aicore" if !model_picker::paint_known_brand(ui, at, 14., &own_model) => {
                snapicon::paint(ui.painter(), at, Icon::Wrench, 13.5, theme::fg2(), 0.);
            }
            "aicore" => {}
            _ => self.paint_agent(ui, at, 14., id, name),
        };
        let shown = if aicore { "aicore" } else { &picked };
        paint(ui, logo_at, shown, current);
        let mut choice = None;
        let guest = self.guest();
        let mut add = false;
        motion::menu(&button, 236., |ui| {
            let devin = !aicore && picked.is_empty();
            let row = |ui: &mut Ui, id: &str, name: &str, on: bool| {
                let at = pos2(ui.max_rect().left() + 15., ui.cursor().top() + 15.);
                let clicked = menu_row(ui, None, name, on);
                paint(ui, at, id, name);
                clicked
            };
            if !guest && row(ui, "devin", "Devin Local", devin) {
                choice = Some((SendTarget::Local, String::new()));
                ui.close();
            }
            for (id, name) in &agents {
                if row(ui, id, name, !aicore && *id == picked) {
                    choice = Some((SendTarget::Local, id.clone()));
                    ui.close();
                }
            }
            if row(ui, "aicore", "aicore · your own model", aicore) {
                choice = Some((SendTarget::Aicore, picked.clone()));
                ui.close();
            }
            ui.separator();
            if menu_row(ui, Icon::Plus, "Add an agent…", false) {
                add = true;
                ui.close();
            }
        });
        if add {
            settings_ui::open_part(ui.ctx(), account::SettingsTab::Desktop, "Agents");
            self.open_settings(account::SettingsTab::Desktop);
        }
        if aicore && self.prefs.aicore.needs_key()
            && tray_button(ui, x, end, y, Icon::ShieldOff, "Add an API key", false, "aicore has no API key")
                .is_some_and(|r| r.clicked())
        {
            self.open_settings(account::SettingsTab::Harness);
        }
        if let Some((target, agent)) = choice {
            self.prefs.selected_acp_agent = agent;
            self.set_send_target(target);
        }
    }

    pub(super) fn home_bots(&mut self, ui: &mut Ui, area: Rect, bots: &[cloud::Bot]) {
        let icon = self.card(ui, area, "Your bots");
        snapicon::paint(ui.painter(), icon, Icon::Bot, 14., theme::fg2(), 0.);
        let all = rect(pos2(area.right() - 78., area.top() + 8.), 68., 26.);
        if hit(ui, all, "home_bots_all").clicked() {
            self.open_bots_page();
        }
        ui.painter().text(
            all.center(),
            Align2::CENTER_CENTER,
            "View all",
            FontId::proportional(12.5),
            theme::fg2(),
        );
        let width = (area.width() - 12.) / bots.len() as f32;
        let mut open = None;
        for (i, bot) in bots.iter().enumerate() {
            if !bot.avatar_url.is_empty() && !self.bots_page.avatars.contains_key(&bot.avatar_url) {
                self.bots_page.request_avatar(&self.ctx, &bot.avatar_url);
            }
            let r = rect(
                pos2(area.left() + 6. + i as f32 * width, area.top() + 42.),
                width,
                50.,
            );
            let resp = hit(ui, r, &format!("home_bot_{}", bot.id)).on_hover_text(if bot.description.is_empty() {
                &bot.name
            } else {
                &bot.description
            });
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &bot.name));
            bots_page::paint_bot_avatar(
                ui,
                &self.bots_page.avatars,
                &self.prefs.bot_avatars,
                &bot.id,
                &bot.avatar_url,
                pos2(r.left() + 24., r.center().y),
                16.,
                &bot.name,
                bots_page::bot_accent(Some(bot)),
                if bot.has_unseen_asks {
                    cogs::Mood::NeedsYou
                } else if resp.hovered() {
                    cogs::Mood::Happy
                } else {
                    cogs::Mood::Idle
                },
            );
            let badge = bot.is_unread || bot.has_unseen_asks;
            let left = r.left() + 48.;
            let room = (r.right() - left - if badge { 24. } else { 10. }).max(10.);
            centered_label(ui, pos2(left, r.center().y - 8.), &bot.name, semi(13.), theme::fg(), room);
            let sub = if bot.has_unseen_asks {
                "Needs your review"
            } else if !bot.latest_message.trim().is_empty() {
                bot.latest_message.trim()
            } else if !bot.description.trim().is_empty() {
                bot.description.trim()
            } else {
                "Open chat"
            };
            centered_label(ui, pos2(left, r.center().y + 9.), sub, FontId::proportional(12.), theme::sub(), room);
            if badge {
                let ink = if bot.has_unseen_asks { theme::amber() } else { theme::primary() };
                ui.painter().circle_filled(pos2(r.right() - 14., r.center().y), 3.5, ink);
            }
            if resp.clicked() {
                open = Some(bot.id.clone());
            }
        }
        if let Some(id) = open {
            self.open_cloud_bot_page(&id);
        }
    }
}

/// A quiet button in the composer tray. Advances `x`, or returns `None` when it does not fit.
#[allow(clippy::too_many_arguments)]
pub(super) fn tray_button(
    ui: &mut Ui,
    x: &mut f32,
    end: f32,
    y: f32,
    icon: impl Into<Option<Icon>>,
    label: &str,
    chevron: bool,
    tip: &str,
) -> Option<Response> {
    let label = short(label, 26);
    let extra = if chevron { 48. } else { 36. };
    let width = text_width(ui, &label, FontId::proportional(13.)) + extra;
    if *x + width > end {
        return None;
    }
    let r = rect(pos2(*x, y - 14.), width, 28.);
    *x += width + 4.;
    let resp = hit(ui, r, tip).on_hover_text(tip);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let ink = theme::sub().lerp_to_gamma(theme::fg(), motion::hover(ui.ctx(), &resp));
    if let Some(icon) = icon.into() {
        art::icon_resp(ui, pos2(r.left() + 15., y), icon, 14., ink, &resp);
    }
    ui.painter().text(
        pos2(r.left() + 28., y),
        Align2::LEFT_CENTER,
        &label,
        FontId::proportional(13.),
        ink,
    );
    if chevron {
        art::chevron(ui.painter(), pos2(r.right() - 11., y), Vec2::DOWN, ink);
    }
    Some(resp)
}

fn menu_row(ui: &mut Ui, icon: impl Into<Option<Icon>>, label: &str, selected: bool) -> bool {
    let (r, resp) = hover_row(ui, 30.);
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    if let Some(icon) = icon.into() {
        art::icon_resp(ui, pos2(r.left() + 15., r.center().y), icon, 13.5, theme::fg2(), &resp);
    }
    centered_label(
        ui,
        pos2(r.left() + 32., r.center().y),
        label,
        FontId::proportional(13.5),
        theme::fg(),
        r.width() - 60.,
    );
    if selected {
        art::icon_resp(ui, pos2(r.right() - 14., r.center().y), Icon::Check, 12., theme::fg(), &resp);
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn approval_outranks_work_and_idle_chats_are_hidden() {
        let mut chat = Chat::default();
        assert!(activity(&chat).is_none());
        chat.waiting = true;
        assert_eq!(activity(&chat).unwrap().1, "Thinking");
        chat.handle(json!({"method":"session/update","params":{"update":{
            "sessionUpdate":"plan","entries":[
                {"content":"Read","status":"completed"},
                {"content":"Fix","status":"in_progress"},
                {"content":"Test","status":"pending"}
        ]}}}), std::path::Path::new("."))
        .unwrap();
        assert_eq!(
            activity(&chat).unwrap(),
            (State::Working, "Fix".into(), "Step 2 of 3".into())
        );
        chat.permissions
            .push(json!({"params": {"toolCall": {"title": "cargo test"}}}));
        let (state, step, _) = activity(&chat).unwrap();
        assert_eq!((state, step.as_str()), (State::NeedsYou, "cargo test"));
        assert!(State::NeedsYou < State::Working);
    }
}
