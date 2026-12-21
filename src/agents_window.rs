//! Title bar shared by every screen except the editor.
use super::*;
use snapicon::Icon;

/// Animates the title bar tabs. A new tab grows in and its neighbours make room; closing one lets
/// them slide back. Switching tabs only reorders them, so that happens at once.
#[derive(Default)]
pub(super) struct TabStrip {
    ids: Vec<u64>,
    born: Vec<u64>,
    since: f64,
    from: std::collections::HashMap<u64, f32>,
    shown: std::collections::HashMap<u64, f32>,
}

impl TabStrip {
    const SECONDS: f32 = 0.24;

    fn update(&mut self, ids: Vec<u64>, now: f64) {
        if self.ids == ids {
            return;
        }
        self.born.clear();
        self.from.clear();
        if !self.ids.is_empty() && self.ids.len() != ids.len() {
            self.since = now;
            self.from.clone_from(&self.shown);
            if ids.len() > self.ids.len() {
                self.born = ids.iter().copied().filter(|id| !self.ids.contains(id)).collect();
            }
        }
        self.shown.retain(|id, _| *id == 0 || ids.contains(id));
        self.ids = ids;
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
            View::Browser => (Icon::Globe, "Browser".into()),
            View::Settings => (Icon::Settings, self.settings_tab.title().into()),
            View::Tools => (Icon::Sliders, "Customize".into()),
            View::Board => (Icon::MessageCircle, "Sessions".into()),
            View::Security => (Icon::ShieldCheck, "Security".into()),
            View::Review => (Icon::GitPr, "Review".into()),
            View::Wiki => (Icon::BookOpen, "Wikis".into()),
            View::Apps => (Icon::Globe, "Apps".into()),
            _ if !self.chatting => (Icon::Home, "Home".into()),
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
        let ids = std::iter::once(active_id)
            .chain(self.background.iter().map(|tab| tab.chat.tab_id))
            .collect();
        let now = ui.input(|i| i.time);
        let mut strip = std::mem::take(&mut self.desktop.tab_strip);
        strip.update(ids, now);
        let strip_t = motion::progress(ui.ctx(), now - strip.since, TabStrip::SECONDS);
        // Reserve the overflow button while more tabs might follow.
        let overflow_width = 30.;
        let reserve = if self.background.is_empty() {
            0.
        } else {
            overflow_width
        };
        let width = (end - start - 34. - reserve).min(160.);
        // An empty Home with no other tabs has nothing to close.
        let home = matches!(self.view, View::Sessions | View::Split) && !self.chatting;
        let closable = width >= 92. && (!home || !self.background.is_empty());
        let mut close_active = false;
        if width >= 56. {
            let (x, open) = strip.place(active_id, start, strip_t);
            let tab = rect(pos2(x, y - 14.), width, 28.);
            let ui = &mut opening_tab(ui, tab, active_id, open);
            ui.painter().rect_filled(tab, 6, theme::tint(15));
            let resp = ui.interact(tab, ui.scope_id().with("desktop_tab"), Sense::hover()).on_hover_text(&heading);
            let center = tab.left_center() + vec2(14., 0.);
            if self.view == View::Bots && self.bots_page.active.is_some() {
                let (_, url, accent, _) = self.active_bot_display();
                bots_page::paint_avatar(
                    ui,
                    self.bots_page.avatars.get(&url),
                    center,
                    8.,
                    &heading,
                    accent,
                );
            } else {
                art::icon_resp(ui, center, icon, 14., theme::fg2(), &resp);
            }
            centered_label(
                ui,
                tab.left_center() + vec2(27., 0.),
                &heading,
                FontId::proportional(13.),
                theme::fg(),
                width - if closable { 54. } else { 32. },
            );
            close_active = closable && tab_close(ui, tab, "active", true);
        }
        let mut plus_x = if width >= 56. {
            start + width + 18.
        } else {
            start + 12.
        };
        let mut select = None;
        let mut close = None;
        for (index, tab) in self.background.iter().enumerate() {
            let reserve = if index + 1 == self.background.len() {
                0.
            } else {
                overflow_width
            };
            let width = (end - plus_x - 20. - reserve).min(160.);
            if width < 92. {
                if plus_x + 12. > end {
                    break;
                }
                let bounds = Rect::from_center_size(pos2(plus_x, y), vec2(24., 24.));
                let more = hit(ui, bounds, "hidden_tabs").on_hover_text("More tabs");
                art::icon_resp(ui, bounds.center(), Icon::More, 14., theme::fg2(), &more);
                motion::menu_end(&more, 210., |ui| {
                    ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                        for (i, hidden) in self.background.iter().enumerate().skip(index) {
                            if ui
                                .add(Button::new(hidden.title()).truncate().frame(false))
                                .clicked()
                            {
                                select = Some(i);
                            }
                        }
                    });
                });
                plus_x += overflow_width;
                break;
            }
            let (x, open) = strip.place(tab.chat.tab_id, plus_x - 14., strip_t);
            let bounds = rect(pos2(x, y - 14.), width, 28.);
            let ui = &mut opening_tab(ui, bounds, tab.chat.tab_id, open);
            let response =
                hit(ui, bounds, &format!("window_tab_{index}")).on_hover_text(tab.title());
            selection_fill(ui, bounds, &response, false);
            centered_label(
                ui,
                bounds.left_center() + vec2(10., 0.),
                tab.title(),
                FontId::proportional(13.),
                theme::fg2(),
                width - 36.,
            );
            if tab_close(ui, bounds, &index.to_string(), response.hovered()) {
                close = Some(index);
            } else if response.clicked() {
                select = Some(index);
            }
            plus_x += width + 4.;
        }
        // Tab ids start at 1, so 0 is free for the button after the last tab.
        let (plus_x, _) = strip.place(0, plus_x, strip_t);
        self.desktop.tab_strip = strip;
        if close_active {
            self.close_window_tab();
        } else if let Some(index) = close {
            self.close_background_tab(index);
        } else if let Some(index) = select {
            self.select_window_tab(index);
        }
        if plus_x + 12. <= end {
            let plus = hit(
                ui,
                rect(pos2(plus_x - 12., y - 12.), 24., 24.),
                "desktop_new",
            )
            .on_hover_text("New session");
            art::icon_resp(ui, plus.rect.center(), Icon::Plus, 14., theme::fg2(), &plus);
            if plus.clicked() {
                self.new_window_tab();
            }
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
            self.open_editor_mode(ide::IdeEngine::BuiltIn);
        }
    }

    pub(super) fn open_editor_mode(&mut self, engine: ide::IdeEngine) {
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
                    snapicon::paint(
                        ui.painter(),
                        r.right_center() - vec2(16., 0.),
                        Icon::Check,
                        9.,
                        theme::fg(),
                        0.,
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
        let title = rect(pos2(area.left() + 9., y - 15.), 150., 30.);
        if hit(ui, title, "all_sessions").clicked() {
            self.goto_view(View::Board);
        }
        p.text(
            title.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            "Sessions",
            semi(13.),
            theme::fg(),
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
fn tab_close(ui: &mut Ui, tab: Rect, salt: &str, strong: bool) -> bool {
    let r = Rect::from_center_size(tab.right_center() - vec2(14., 0.), Vec2::splat(20.));
    let resp = hit(ui, r, &format!("close_tab_{salt}")).on_hover_text(if salt == "active" { "Close tab (Ctrl+W)" } else { "Close tab" });
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close tab"));
    let ink = if resp.hovered() {
        theme::fg()
    } else if strong {
        theme::fg2()
    } else {
        theme::sub().gamma_multiply(0.6)
    };
    art::icon_resp(ui, r.center(), Icon::Close, 11., ink, &resp);
    resp.clicked()
}

#[test]
fn tabs_make_room_for_a_new_one_and_switch_at_once() {
    let mut strip = TabStrip::default();
    strip.update(vec![1], 0.);
    assert_eq!(strip.place(1, 10., 1.), (10., 1.));
    // Tab 2 opens in front and tab 1 moves over.
    strip.update(vec![2, 1], 5.);
    assert_eq!(strip.since, 5.);
    assert_eq!(strip.place(2, 10., 0.), (10., 0.));
    assert_eq!(strip.place(1, 110., 0.5), (60., 1.));
    assert_eq!(strip.place(1, 110., 1.), (110., 1.));
    // Switching reorders without motion.
    strip.update(vec![1, 2], 9.);
    assert_eq!(strip.place(1, 10., 0.), (10., 1.));
    strip.place(2, 110., 1.);
    // Closing tab 1 lets tab 2 slide back.
    strip.update(vec![2], 12.);
    assert_eq!(strip.place(2, 10., 0.), (110., 1.));
}
