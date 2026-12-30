//! Title bar shared by every screen except the editor.
use super::*;
use snapicon::Icon;

/// Where the title bar tabs sit. A tab keeps its place when another one comes to the front. New tabs
/// open at the end; when one closes, the rest slide together.
#[derive(Default)]
pub(super) struct TabStrip {
    order: Vec<u64>,
    active: u64,
    born: Vec<u64>,
    since: f64,
    from: std::collections::HashMap<u64, f32>,
    shown: std::collections::HashMap<u64, f32>,
    /// Tabs that can be dragged. Pressing one must not move the window.
    pub(super) grips: Vec<Rect>,
}

impl TabStrip {
    const SECONDS: f32 = 0.24;

    fn update(&mut self, active: u64, background: &[u64], now: f64) {
        let open = |id: &u64| *id == active || background.contains(id);
        let before = self.order.clone();
        // Starting a session on Home replaces that tab's content, not its place.
        if !self.order.contains(&active)
            && !background.contains(&self.active)
            && let Some(slot) = self.order.iter_mut().find(|id| **id == self.active)
        {
            if let Some(x) = self.shown.remove(slot) {
                self.shown.insert(active, x);
            }
            *slot = active;
        }
        self.order.retain(open);
        let mut added = Vec::new();
        for &id in background.iter().chain([&active]) {
            if !self.order.contains(&id) {
                self.order.push(id);
                added.push(id);
            }
        }
        self.active = active;
        if before.is_empty() || (added.is_empty() && before.len() == self.order.len()) {
            return;
        }
        self.since = now;
        self.born = added;
        self.from.clone_from(&self.shown);
        self.shown.retain(|id, _| *id == 0 || open(id));
    }

    /// Where to draw a tab whose resting place is `x`, and how far it has opened.
    fn place(&mut self, id: u64, x: f32, t: f32) -> (f32, f32) {
        if self.born.contains(&id) {
            self.shown.insert(id, x);
            return (x, t);
        }
        let from = self.from.get(&id).copied().unwrap_or(x);
        let x = from + (x - from) * t;
        self.shown.insert(id, x);
        (x, 1.)
    }

    pub(super) fn neighbour(&self, id: u64, forward: bool, wrap: bool) -> Option<u64> {
        let count = self.order.len();
        let at = self.order.iter().position(|other| *other == id)?;
        let next = match (forward, at) {
            (true, _) if at + 1 < count => at + 1,
            (false, 1..) => at - 1,
            _ if !wrap || count < 2 => return None,
            (true, _) => 0,
            (false, _) => count - 1,
        };
        Some(self.order[next])
    }

    /// Lets a dragged tab trade places with the one under the pointer.
    fn drag_over(&mut self, id: u64, other: u64, now: f64) {
        let at = |id| self.order.iter().position(|tab| *tab == id);
        if let (Some(from), Some(to)) = (at(id), at(other)) {
            let tab = self.order.remove(from);
            self.order.insert(to, tab);
            self.since = now;
            self.born.clear();
            self.from.clone_from(&self.shown);
        }
    }

    fn after(&self, id: u64) -> Vec<u64> {
        self.order.iter().copied().skip_while(|tab| *tab != id).skip(1).collect()
    }

    /// The tabs that fit, always including the active one, and the ones left for the menu.
    fn split(&self, room: usize) -> (Vec<u64>, Vec<u64>) {
        let mut shown = self.order.clone();
        let mut hidden = shown.split_off(room.clamp(1, shown.len().max(1)).min(shown.len()));
        if let Some(at) = hidden.iter().position(|id| *id == self.active)
            && let Some(last) = shown.last_mut()
        {
            std::mem::swap(last, &mut hidden[at]);
        }
        (shown, hidden)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum TabAction {
    Beside,
    Alone,
    Rename,
    Close,
    CloseOthers,
    CloseRight,
    Reopen,
}

impl App {
    /// The shared title bar: sidebar controls over the sidebar, then history and the open sessions.
    pub(super) fn shared_title(&mut self, ui: &mut Ui, bar: Rect, caption: f32, sidebar_w: f32) {
        let p = ui.painter().clone();
        let y = bar.center().y;
        let x = bar.left() + if cfg!(target_os = "macos") { 96. } else { 26. };
        let panel = Rect::from_center_size(pos2(x, y), vec2(28., 26.));
        let toggle = hit(ui, panel, "sidebar_toggle").on_hover_text("Toggle sidebar");
        art::icon_resp(ui, panel.center(), Icon::PanelLeft, 15., theme::fg2(), &toggle);
        if toggle.clicked() {
            self.toggle_sidebar();
        }
        let menu = rect(pos2(panel.right() + 4., y - 13.), 71., 26.);
        self.agents_switcher(ui, menu);
        let content = bar.left() + sidebar_w;
        let left = content.max(menu.right() + 6.);
        if content > menu.right() {
            p.vline(content, bar.y_range(), Stroke::new(1., theme::border_subtle()));
            if content - menu.right() > 108. {
                art::revin_logo_sized(&p, pos2(content - 83., y), 19., theme::primary());
                p.text(pos2(content - 67., y), Align2::LEFT_CENTER, "Revin", semi(15.), theme::fg());
            }
        }
        self.history_buttons(ui, pos2(left + 34., y), "history");
        let mut end = bar.right() - caption - 6.;
        if self.view != View::Bots {
            let split = rect(pos2(end - 30., y - 13.), 28., 26.);
            end -= 38.;
            let open = self.view == View::Split;
            let resp = hit(ui, split, "title_split")
                .on_hover_text(if open { "Close split view" } else { "Open files beside the chat" });
            selection_fill(ui, split, &resp, open);
            art::icon_resp(ui, split.center(), Icon::PanelLeft, 14., theme::fg2(), &resp);
            if resp.clicked() {
                self.goto_view(if open { View::Sessions } else { View::Split });
            }
        }
        self.window_tabs(ui, left + 66., end, y);
    }

    /// The current screen as a tab, then the other open sessions and a button for a new one.
    fn window_tabs(&mut self, ui: &mut Ui, start: f32, end: f32, y: f32) {
        let (icon, heading) = match self.view {
            View::Bots => (Icon::Bot, self.active_bot_display().0),
            View::Leaders => (Icon::Signpost, "Leadership".into()),
            View::Groups => {
                let open = self.desktop.groups.open.as_ref();
                let group = self.prefs.groups.iter().find(|group| Some(&group.id) == open);
                (Icon::Users, group.map_or_else(|| "Group chats".into(), |group| group.name.clone()))
            }
            View::Browser => (Icon::Globe, "Browser".into()),
            View::Settings => (Icon::Settings, self.settings_tab.title().into()),
            View::Tools => (Icon::Sliders, "Customize".into()),
            View::Board => (Icon::MessageCircle, "Sessions".into()),
            View::Security => (Icon::ShieldCheck, "Security".into()),
            View::Review => (Icon::GitPr, "Review".into()),
            View::Wiki => (Icon::BookOpen, "Wikis".into()),
            View::Apps => (Icon::Globe, "Apps".into()),
            _ if !self.chatting && !self.draft.trim().is_empty() => {
                (Icon::Edit, short(self.draft.trim(), 40))
            }
            _ if !self.chatting => (Icon::Home, "New session".into()),
            _ => (
                if self.chat.is_cloud() {
                    Icon::Cloud
                } else {
                    Icon::MessageCircle
                },
                self.chat_title(),
            ),
        };
        if self.chat.tab_id == 0 {
            self.chat.tab_id = agent::Chat::next_tab_id();
        }
        let active_id = self.chat.tab_id;
        let rooms = self.group_tabs();
        let background: Vec<u64> = self.background.iter().map(|tab| tab.chat.tab_id).filter(|tab| !rooms.contains(tab)).collect();
        let now = ui.input(|i| i.time);
        let mut strip = std::mem::take(&mut self.desktop.tab_strip);
        strip.update(active_id, &background, now);
        let strip_t = motion::progress(ui.ctx(), now - strip.since, TabStrip::SECONDS);

        const GAP: f32 = 4.;
        const NARROW: f32 = 92.;
        let room = (end - start - 30.).max(56.);
        let count = strip.order.len() as f32;
        let width = (room / count - GAP).clamp(NARROW, 160.).min(room);
        let fits = |room: f32| ((room + GAP) / (width + GAP)).floor().max(1.) as usize;
        let (shown, hidden) = if fits(room) >= strip.order.len() {
            (strip.order.clone(), Vec::new())
        } else {
            strip.split(fits(room - 30.))
        };
        // An empty Home with no other tabs has nothing to close.
        let home = matches!(self.view, View::Sessions | View::Split) && !self.chatting;
        let mut select = None;
        let mut close = None;
        let mut action = None;
        let mut dragged = None;
        let mut slots = Vec::new();
        let mut x = start;
        for id in shown {
            let (left, open) = strip.place(id, x, strip_t);
            x += width + GAP;
            let bounds = rect(pos2(left, y - 14.), width, 28.);
            let ui = &mut opening_tab(ui, bounds, id, open);
            let active = id == active_id;
            let other = self.background.iter().find(|tab| tab.chat.tab_id == id);
            let title = other.map_or(heading.as_str(), |tab| tab.title());
            let resp = hit(ui, bounds, &format!("window_tab_{id}")).on_hover_text(title);
            slots.push((id, bounds));
            let drag = ui.interact(bounds, resp.id.with("drag"), Sense::click_and_drag());
            if drag.dragged() || drag.drag_stopped() {
                dragged = drag.interact_pointer_pos().or(ui.input(|i| i.pointer.pos)).map(|at| (id, at, drag.drag_stopped()));
            }
            resp.context_menu(|ui| {
                if let Some(picked) = self.tab_menu(ui, id, active, strip.order.len(), !strip.after(id).is_empty()) {
                    action = Some((id, picked));
                    ui.close();
                }
            });
            selection_fill(ui, bounds, &resp, active);
            if active {
                ui.painter().hline((bounds.left() + 9.)..=(bounds.right() - 9.), bounds.bottom() - 1., Stroke::new(2., theme::primary()));
            }
            if !active && self.beside(id) && self.beside(active_id) {
                // Tabs that share the screen carry the same mark.
                ui.painter().hline(
                    bounds.left() + 10.0..=bounds.right() - 10.,
                    bounds.bottom() - 1.,
                    Stroke::new(1.5, theme::primary().gamma_multiply(0.7)),
                );
            }
            let mut text_x = 11.;
            if active {
                text_x = 27.;
                let center = bounds.left_center() + vec2(14., 0.);
                if self.view == View::Bots && self.bots_page.active.is_some() {
                    let (_, url, accent, _) = self.active_bot_display();
                    let id = match &self.bots_page.active {
                        Some(bots_page::ActiveBot::Cloud(id) | bots_page::ActiveBot::Local(id)) => id,
                        None => "",
                    };
                    bots_page::paint_bot_avatar(
                        ui,
                        &self.bots_page.avatars,
                        &self.prefs.bot_avatars,
                        id,
                        &url,
                        center,
                        8.5,
                        &heading,
                        accent,
                        cogs::Mood::Idle,
                    );
                } else {
                    art::icon_resp(ui, center, icon, 14., theme::fg2(), &resp);
                }
            }
            let closable = !active || !home || !background.is_empty();
            centered_label(
                ui,
                bounds.left_center() + vec2(text_x, 0.),
                title,
                FontId::proportional(13.),
                if active { theme::fg() } else { theme::fg2() },
                width - text_x - if closable { 27. } else { 6. },
            );
            if closable && tab_close(ui, bounds, id, active, resp.hovered()) {
                close = Some(id);
            } else if resp.clicked() && !active {
                select = Some(id);
            }
        }
        if !hidden.is_empty() {
            let bounds = Rect::from_center_size(pos2(x + 12., y), vec2(24., 24.));
            let more = hit(ui, bounds, "hidden_tabs").on_hover_text("More tabs");
            art::icon_resp(ui, bounds.center(), Icon::More, 14., theme::fg2(), &more);
            motion::menu_end(&more, 210., |ui| {
                ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                    for id in &hidden {
                        let Some(tab) = self.background.iter().find(|t| t.chat.tab_id == *id) else {
                            continue;
                        };
                        if ui
                            .add(Button::new(tab.title()).truncate().frame(false))
                            .clicked()
                        {
                            select = Some(*id);
                        }
                    }
                });
            });
            x += 28.;
        }
        strip.grips = slots.iter().map(|(_, slot)| *slot).filter(|_| slots.len() > 1).collect();
        let mut beside = None;
        if let Some((id, at, dropped)) = dragged {
            let below = at.y > y + 46.;
            if below && id != active_id {
                beside = Some(id).filter(|_| dropped);
                let area = Rect::from_min_max(pos2(start, y + 24.), ui.ctx().content_rect().max);
                let half = Rect::from_min_max(pos2(area.center().x, area.top()), area.max).shrink(10.);
                let top = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("tab_drop")));
                top.rect_filled(half, 12, theme::primary().gamma_multiply(0.14));
                top.rect_stroke(half, 12, Stroke::new(1.5, theme::primary()), StrokeKind::Inside);
                let font = semi(14.);
                top.text(half.center(), Align2::CENTER_CENTER, "Open to the side", font, theme::fg());
            } else if !below
                && let Some((other, _)) = slots.iter().find(|(other, slot)| {
                    *other != id && (slot.center().x - at.x).abs() < slot.width() * 0.3
                })
                && strip_t >= 1.
            {
                strip.drag_over(id, *other, now);
            }
            ui.ctx().request_repaint();
        }
        let right = action.map(|(id, _)| strip.after(id)).unwrap_or_default();
        // Tab ids start at 1, so 0 is free for the button after the last tab.
        let (plus_x, _) = strip.place(0, x + 14., strip_t);
        self.desktop.tab_strip = strip;
        if close == Some(active_id) {
            self.close_window_tab();
        } else if let Some(index) = self.background_index(close) {
            self.close_background_tab(index);
        } else if let Some(index) = self.background_index(select) {
            self.select_window_tab(index);
        }
        if let Some(id) = beside {
            self.open_beside(id);
        }
        if let Some((id, picked)) = action {
            self.tab_action(id, picked, &right);
        }
        let bounds = Rect::from_center_size(pos2(plus_x, y), vec2(24., 24.));
        let plus = hit(ui, bounds, "desktop_new").on_hover_text("New session");
        art::icon_resp(ui, bounds.center(), Icon::Plus, 14., theme::fg2(), &plus);
        if plus.clicked() {
            self.new_window_tab();
        }
    }

    fn tab_menu(&self, ui: &mut Ui, id: u64, active: bool, count: usize, more: bool) -> Option<TabAction> {
        let session = self
            .background
            .iter()
            .find(|tab| tab.chat.tab_id == id)
            .map_or(self.chatting, |tab| tab.is_session());
        let mut picked = None;
        let mut item = |ui: &mut Ui, on: bool, label: &str, action: TabAction| {
            if ui.add_enabled(on, Button::new(label).frame(false)).clicked() {
                picked = Some(action);
            }
        };
        ui.set_min_width(190.);
        if self.beside(id) {
            item(ui, true, "Remove from side by side", TabAction::Alone);
        } else if !active {
            item(ui, session, "Open to the side", TabAction::Beside);
        }
        item(ui, session, "Rename", TabAction::Rename);
        ui.separator();
        item(ui, true, "Close", TabAction::Close);
        item(ui, count > 1, "Close others", TabAction::CloseOthers);
        item(ui, more, "Close to the right", TabAction::CloseRight);
        ui.separator();
        item(ui, self.desktop.closed_tab.is_some(), "Reopen closed tab", TabAction::Reopen);
        picked
    }

    fn tab_action(&mut self, id: u64, action: TabAction, right: &[u64]) {
        let front = |app: &mut Self| {
            if let Some(index) = app.background_index(Some(id)) {
                app.select_window_tab(index);
            }
        };
        match action {
            TabAction::Beside => self.open_beside(id),
            TabAction::Alone => self.desktop.panes.remove(id),
            TabAction::Rename => {
                front(self);
                self.renaming = true;
            }
            TabAction::Close if id == self.chat.tab_id => self.close_window_tab(),
            TabAction::Close => {
                if let Some(index) = self.background_index(Some(id)) {
                    self.close_background_tab(index);
                }
            }
            TabAction::CloseOthers | TabAction::CloseRight => {
                front(self);
                let all: Vec<u64> = self.background.iter().map(|tab| tab.chat.tab_id).collect();
                for other in all {
                    if (action == TabAction::CloseOthers || right.contains(&other))
                        && let Some(index) = self.background_index(Some(other))
                    {
                        // Tabs that still work or hold a draft stay, and the notice says why.
                        self.close_background_tab(index);
                    }
                }
            }
            TabAction::Reopen => self.reopen_window_tab(),
        }
    }

    /// Too narrow to keep the sidebar open next to the content.
    pub(super) fn narrow_window(&self) -> bool {
        self.ctx.content_rect().width() < 820.
    }

    pub(super) fn toggle_sidebar(&mut self) {
        if self.narrow_window() {
            self.desktop.sidebar_overlay = !self.desktop.sidebar_overlay;
        } else {
            self.sidebar = !self.sidebar;
        }
    }

    fn history_buttons(&mut self, ui: &mut Ui, center: Pos2, salt: &str) {
        for (forward, offset) in [(false, -14.5), (true, 14.5)] {
            let direction = if forward { 1. } else { -1. };
            let c = center + vec2(offset, 0.);
            let r = Rect::from_center_size(c, vec2(24., 24.));
            let enabled = self.history_target(forward).is_some();
            let ink = if enabled {
                theme::fg2()
            } else {
                theme::fg2().gamma_multiply(0.65)
            };
            if enabled {
                let label = if forward { "Forward" } else { "Back" };
                let response = hit(ui, r, &format!("{salt}_{label}")).on_hover_text(label);
                if response.clicked() {
                    self.navigate_history(forward);
                }
            }
            let tip = c + vec2(5. * direction, 0.);
            ui.painter()
                .line_segment([c - vec2(5. * direction, 0.), tip], Stroke::new(1., ink));
            art::chevron(
                ui.painter(),
                tip - vec2(direction * 2., 0.),
                vec2(direction, 0.),
                ink,
            );
        }
    }

    pub(super) fn toggle_editor(&mut self) {
        if self.view == View::Editor {
            let previous = self.nav_history[..self.nav_pos]
                .iter()
                .rev()
                .map(|page| page.view())
                .find(|v| {
                    matches!(
                        v,
                        View::Board | View::Sessions | View::Split | View::Browser | View::Bots
                    )
                })
                .unwrap_or(View::Sessions);
            self.goto_view(previous);
        } else {
            // Extensions need RSCode. Unsaved edits in the built-in editor stay in front.
            let engine = if self.editor.has_unsaved() {
                ide::IdeEngine::BuiltIn
            } else {
                ide::IdeEngine::RsCode
            };
            self.open_editor_mode(engine);
        }
    }

    pub(super) fn open_editor_mode(&mut self, engine: ide::IdeEngine) {
        let engine = if self.guest() { ide::IdeEngine::BuiltIn } else { engine };
        // The native editor shares tabs and unsaved buffers with Split.
        self.ide.engine = engine;
        self.ide.ai_open = engine == ide::IdeEngine::RsCode;
        if engine == ide::IdeEngine::BuiltIn && self.editor.is_empty() {
            self.sidebar = true;
        }
        self.goto_view(View::Editor);
    }

    pub(super) fn agents_switcher(&mut self, ui: &mut Ui, menu: Rect) {
        let anchor = hit(ui, menu, "agents_views");
        let width = 172.;
        let popup = Popup::menu(&anchor).gap(4.).width(width).frame(
            Frame::popup(ui.style())
                .inner_margin(4)
                .corner_radius(8)
                .fill(theme::surface())
                .shadow(epaint::Shadow {
                    offset: [0, 6],
                    blur: 20,
                    spread: 0,
                    color: Color32::from_black_alpha(if theme::is_light() { 24 } else { 110 }),
                })
                .stroke(Stroke::new(1., theme::border())),
        );
        let p = ui.painter();
        if popup.is_open() && !anchor.hovered() {
            p.rect_filled(menu, 6, theme::tint(16));
        }
        p.text(
            menu.left_center() + vec2(6., 0.),
            Align2::LEFT_CENTER,
            "Agents",
            FontId::proportional(13.),
            theme::fg2(),
        );
        art::chevron(
            p,
            menu.right_center() - vec2(13., 0.),
            Vec2::Y,
            theme::fg2(),
        );
        popup.show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 1.;
            let labels = ["Agents view", "IDE view"];
            for (label, selected) in [(labels[0], true), (labels[1], false)] {
                let (r, row) = hover_row(ui, 28.);
                ui.painter().text(
                    r.left_center() + vec2(8., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    theme::fg(),
                );
                if selected {
                    snapicon::paint_resp(
                        ui,
                        r.right_center() - vec2(16., 0.),
                        Icon::Check,
                        9.,
                        theme::fg(),
                        &row,
                    );
                } else if row.clicked() {
                    self.toggle_editor();
                }
                if row.clicked() {
                    ui.close();
                }
            }
        });
    }

    pub(super) fn editor_switcher(&mut self, ui: &mut Ui, origin: Pos2) {
        let track = rect(origin, 114., 24.);
        let agent = rect(origin + vec2(1., 1.), 54., 22.);
        let editor = rect(origin + vec2(57., 1.), 56., 22.);
        ui.painter().rect_filled(track, 7, theme::tint(15));
        let back = hit(ui, agent, "return_to_agents");
        let p = ui.painter();
        p.rect_filled(editor, 6, theme::surface());
        p.rect_stroke(
            editor,
            6,
            Stroke::new(1., theme::border()),
            StrokeKind::Inside,
        );
        p.text(
            agent.center(),
            Align2::CENTER_CENTER,
            "Agent",
            semi(12.),
            theme::fg2().lerp_to_gamma(theme::fg(), 0.28),
        );
        p.text(
            editor.center(),
            Align2::CENTER_CENTER,
            "Editor",
            semi(12.),
            theme::fg(),
        );
        if back.clicked() {
            self.toggle_editor();
        }
    }

    pub(super) fn sessions_header(&mut self, ui: &mut Ui, area: Rect) -> f32 {
        let p = ui.painter().clone();
        let y = area.top() + 20.;
        let title = rect(pos2(area.left() + 9., y - 15.), (area.width() - 134.).max(1.), 30.);
        if hit(ui, title, "all_sessions").clicked() {
            self.goto_view(View::Board);
        }
        p.text(
            title.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            "History",
            semi(12.5),
            theme::sub(),
        );
        for (index, (icon, label)) in [
            (Icon::Search, "Search sessions"),
            (Icon::Plus, "New session"),
            (Icon::Sliders, "Filter sessions"),
            (Icon::More, "More"),
        ]
        .into_iter()
        .enumerate()
        {
            let c = pos2(area.right() - 108. + 26. * index as f32, y);
            let button =
                hit(ui, Rect::from_center_size(c, vec2(24., 24.)), label).on_hover_text(label);
            art::icon_resp(ui, c, icon, 12., theme::fg2(), &button);
            if matches!(icon, Icon::More) {
                self.app_menu(&button);
            } else if button.clicked() {
                if matches!(icon, Icon::Plus) {
                    self.open_new();
                    self.goto_view(View::Sessions);
                } else {
                    self.focus_search = matches!(icon, Icon::Search);
                    self.goto_view(View::Board);
                }
            }
        }
        y + 18.
    }
}

/// A tab is revealed from its left edge while it opens.
fn opening_tab(ui: &mut Ui, tab: Rect, id: u64, open: f32) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().id_salt(("tab", id)).max_rect(tab));
    if open < 1. {
        let shown = rect(tab.min, tab.width() * open, tab.height());
        child.set_clip_rect(ui.clip_rect().intersect(shown));
        child.multiply_opacity(open);
    }
    child
}

/// The close button at the right end of a tab. It is dim until the tab is active or hovered.
fn tab_close(ui: &mut Ui, tab: Rect, id: u64, active: bool, hovered: bool) -> bool {
    let r = Rect::from_center_size(tab.right_center() - vec2(14., 0.), Vec2::splat(20.));
    let tip = if active { "Close tab (Ctrl+W)" } else { "Close tab" };
    let resp = hit(ui, r, &format!("close_tab_{id}")).on_hover_text(tip);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close tab"));
    let ink = if resp.hovered() {
        theme::fg()
    } else if active || hovered {
        theme::fg2()
    } else {
        theme::sub().gamma_multiply(0.6)
    };
    art::icon_resp(ui, r.center(), Icon::Close, 11., ink, &resp);
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::TabStrip;

    #[test]
    fn tabs_keep_their_places() {
        let mut strip = TabStrip::default();
        strip.update(1, &[], 0.);
        assert_eq!(strip.place(1, 10., 1.), (10., 1.));
        strip.update(2, &[1], 5.);
        assert_eq!((strip.order.as_slice(), strip.since), ([1, 2].as_slice(), 5.));
        assert_eq!(strip.place(2, 110., 0.), (110., 0.));
        strip.update(3, &[1, 2], 6.);
        // Bringing another tab forward changes nothing in the row.
        for (active, rest) in [(1, [2, 3]), (2, [3, 1]), (3, [1, 2])] {
            strip.update(active, &rest, 9.);
            assert_eq!((strip.order.as_slice(), strip.since), ([1, 2, 3].as_slice(), 6.));
        }
        // A session started on tab 3 gets a new id but stays where it was.
        strip.update(9, &[1, 2], 10.);
        assert_eq!((strip.order.as_slice(), strip.since), ([1, 2, 9].as_slice(), 6.));
        strip.place(2, 110., 1.);
        strip.update(9, &[2], 12.);
        assert_eq!(strip.order, [2, 9]);
        assert_eq!(strip.place(2, 10., 0.), (110., 1.));
    }

    #[test]
    fn a_dragged_tab_trades_places() {
        let mut strip = TabStrip::default();
        strip.update(1, &[2, 3, 4], 0.);
        assert_eq!(strip.order, [2, 3, 4, 1]);
        strip.drag_over(2, 4, 3.);
        assert_eq!((strip.order.as_slice(), strip.since), ([3, 4, 2, 1].as_slice(), 3.));
        strip.drag_over(1, 3, 4.);
        assert_eq!(strip.order, [1, 3, 4, 2]);
        strip.drag_over(1, 9, 5.);
        assert_eq!(strip.since, 4.);
        assert_eq!(strip.after(3), [4, 2]);
        // The order survives another tab coming to the front.
        strip.update(3, &[1, 2, 4], 6.);
        assert_eq!(strip.order, [1, 3, 4, 2]);
    }

    #[test]
    fn neighbours_wrap_and_the_active_tab_stays_visible() {
        let mut strip = TabStrip::default();
        strip.update(4, &[1, 2, 3], 0.);
        assert_eq!(strip.neighbour(4, true, true), Some(1));
        assert_eq!(strip.neighbour(4, true, false), None);
        assert_eq!(strip.neighbour(1, false, true), Some(4));
        assert_eq!(strip.split(2), (vec![1, 4], vec![3, 2]));
        assert_eq!(strip.split(9), (vec![1, 2, 3, 4], vec![]));
    }
}
