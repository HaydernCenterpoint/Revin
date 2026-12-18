//! Window chrome and expanded sidebar shared by the Agents views.
use super::*;
use account::SettingsTab;
use snapicon::Icon;

impl App {
    pub(super) fn desktop_shell(&self) -> bool {
        theme::desktop()
            && match self.view {
                View::Sessions => self.chatting,
                View::Board => self.needs_sidebar_overlay(),
                View::Split => self.chat.is_cloud() || self.needs_sidebar_overlay(),
                View::Editor => false,
                _ => true,
            }
    }

    pub(super) fn desktop_title(&mut self, ui: &mut Ui, bar: Rect, caption: f32) {
        let right = bar.right() - caption;
        ui.painter().rect_filled(
            rect(bar.min, right - bar.left(), bar.height()),
            0,
            theme::window_bar(),
        );
        let y = bar.center().y;
        let x = bar.left() + if cfg!(target_os = "macos") { 96. } else { 22. };
        let panel = rect(pos2(x - 12., y - 12.), 24., 24.);
        let toggle = hit(ui, panel, "desktop_panel").on_hover_text("Toggle sidebar");
        art::icon_resp(
            ui,
            panel.center(),
            Icon::PanelLeft,
            15.,
            theme::fg2(),
            &toggle,
        );
        if toggle.clicked() {
            self.toggle_sidebar();
        }
        self.history_buttons(ui, pos2(x + 43., y), "desktop_history");
        self.agents_switcher(ui, rect(pos2(x + 80., y - 13.), 71., 26.));

        let (icon, heading) = match self.view {
            View::Bots => (Icon::Bot, self.active_bot_display().0),
            View::Browser => (Icon::Globe, "Browser".into()),
            View::Settings => (Icon::Settings, self.settings_tab.title().into()),
            View::Tools => (Icon::Sliders, "Customize".into()),
            View::Board => (Icon::Search, "Sessions".into()),
            _ => (
                if self.chat.is_cloud() {
                    Icon::Cloud
                } else {
                    Icon::MessageCircle
                },
                self.chat_title(),
            ),
        };
        let mut end = right - 6.;
        if self.compact_chat(ui) {
            for (icon, label) in [
                (Icon::More, "Session actions"),
                (Icon::Share, "Share session"),
                (Icon::PanelLeft, "Toggle split"),
                (Icon::Folder, "Toggle file explorer"),
            ] {
                if icon == Icon::Folder && self.view != View::Split {
                    continue;
                }
                end -= 29.;
                let button =
                    hit(ui, rect(pos2(end, y - 13.), 26., 26.), label).on_hover_text(label);
                art::icon_resp(ui, button.rect.center(), icon, 15., theme::fg2(), &button);
                if icon == Icon::More {
                    self.chat_actions(ui, bar, Some(&button));
                } else if button.clicked() {
                    match icon {
                        Icon::Folder => self.editor.split_explorer = !self.editor.split_explorer,
                        Icon::Share => self.share_session(),
                        _ if self.view == View::Browser => self.desktop.browser.split = false,
                        _ => self.goto_view(if self.view == View::Split {
                            View::Sessions
                        } else {
                            View::Split
                        }),
                    }
                }
            }
        }
        let start = x + 162.;
        // Reserve the overflow button while more tabs might follow.
        let overflow_width = 30.;
        let reserve = if self.background.is_empty() {
            0.
        } else {
            overflow_width
        };
        let width = (end - start - 34. - reserve).min(160.);
        if width >= 56. {
            let tab = rect(pos2(start, y - 14.), width, 28.);
            ui.painter().rect_filled(tab, 6, theme::tint(15));
            let resp = hit(ui, tab, "desktop_tab").on_hover_text("Search");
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
                width - 32.,
            );
            if resp.clicked() {
                self.open_command_palette();
            }
        }
        let mut plus_x = if width >= 56. {
            start + width + 18.
        } else {
            start + 12.
        };
        let mut select = None;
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
            let bounds = rect(pos2(plus_x - 14., y - 14.), width, 28.);
            let response =
                hit(ui, bounds, &format!("window_tab_{index}")).on_hover_text(tab.title());
            selection_fill(ui, bounds, &response, false);
            centered_label(
                ui,
                bounds.left_center() + vec2(10., 0.),
                tab.title(),
                FontId::proportional(13.),
                theme::fg2(),
                width - 20.,
            );
            if response.clicked() {
                select = Some(index);
            }
            plus_x += width + 4.;
        }
        if let Some(index) = select {
            self.select_window_tab(index);
        }
        if plus_x + 12. <= end {
            let plus = hit(
                ui,
                rect(pos2(plus_x - 12., y - 12.), 24., 24.),
                "desktop_new",
            )
            .on_hover_text("New window tab");
            art::icon_resp(ui, plus.rect.center(), Icon::Plus, 14., theme::fg2(), &plus);
            if plus.clicked() {
                self.new_window_tab();
            }
        }
    }

    pub(super) fn agents_window(&self, width: f32) -> bool {
        matches!(self.view, View::Board | View::Sessions)
            || (self.view == View::Split && self.chatting && theme::desktop() && width >= 1040.)
    }

    pub(super) fn needs_sidebar_overlay(&self) -> bool {
        let width = self.ctx.content_rect().width();
        theme::desktop()
            && match self.view {
                View::Browser => width < 860.,
                View::Split => !self.agents_window(width),
                View::Board => width < 760.,
                View::Sessions => self.chatting && width < 760.,
                _ => false,
            }
    }

    pub(super) fn toggle_sidebar(&mut self) {
        if self.needs_sidebar_overlay() {
            self.desktop.sidebar_overlay = !self.desktop.sidebar_overlay;
            self.side_panel = rail::SidePanel::Sessions;
            return;
        }
        if theme::desktop() && self.view == View::Browser {
            self.desktop.browser_sidebar = !self.desktop.browser_sidebar;
            self.side_panel = rail::SidePanel::Sessions;
        } else if self.view == View::Bots {
            if self.ctx.content_rect().width() - rail::RAIL_W - 6. < 520. {
                self.bots_page.narrow_picker = !self.bots_page.narrow_picker;
            } else {
                self.bots_page.sidebar_open = !self.bots_page.sidebar_open;
            }
        } else if theme::desktop() && self.view == View::Settings {
            self.prefs.desktop.compact_settings = !self.prefs.desktop.compact_settings;
            self.save_prefs();
        } else if theme::desktop() && self.view == View::Tools {
            self.prefs.desktop.compact_tools = !self.prefs.desktop.compact_tools;
            self.save_prefs();
        } else if self.sidebar {
            self.sidebar = false;
        } else {
            self.sidebar = true;
            self.side_panel = rail::SidePanel::Sessions;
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
        self.goto_view(View::Editor);
    }

    pub(super) fn agents_switcher(&mut self, ui: &mut Ui, menu: Rect) {
        let anchor = hit(ui, menu, "agents_views");
        let width = if self.desktop_shell() { 172. } else { 140. };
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
            let labels = if self.desktop_shell() {
                ["Agents view", "IDE view"]
            } else {
                ["Agents", "Editor"]
            };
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

    pub(super) fn agents_title(&mut self, ui: &mut Ui, bar: Rect, caption: f32, chrome_w: f32) {
        let p = ui.painter().clone();
        p.rect_filled(
            rect(bar.min, bar.width() - caption, bar.height()),
            0,
            theme::chrome(),
        );
        let x = bar.left() + if cfg!(target_os = "macos") { 96. } else { 22. };
        let y = bar.center().y;
        let panel = Rect::from_center_size(pos2(x, y), vec2(24., 24.));
        let toggle = hit(ui, panel, "agents_panel").on_hover_text("Toggle sidebar");
        art::icon_resp(
            ui,
            panel.center(),
            Icon::PanelLeft,
            15.,
            theme::fg2(),
            &toggle,
        );
        if toggle.clicked() {
            self.toggle_sidebar();
        }
        let menu = rect(pos2(x + 13., y - 13.), 71., 26.);
        self.agents_switcher(ui, menu);
        let content_left = bar.left() + chrome_w;
        let vline_alpha = ((content_left - (menu.right() + 6.)) / 24.).clamp(0., 1.);
        if vline_alpha > 0. {
            p.vline(
                content_left,
                bar.y_range(),
                Stroke::new(1., theme::border().gamma_multiply(vline_alpha)),
            );
        }
        let left = content_left.max(menu.right() + 8.);
        let cy = bar.center().y;
        let right = bar.right() - caption;
        p.hline(
            content_left..=right,
            bar.bottom(),
            Stroke::new(1., theme::border()),
        );
        self.history_buttons(ui, pos2(left + 37., cy), "agents_history");
        let show_actions = self.view == View::Sessions && right - left >= 310.;
        let mut title_end = right - if show_actions { 150. } else { 60. };
        if self.compact_chat(ui) {
            if self.view == View::Split {
                title_end -= 30.;
                let files = hit(ui, rect(pos2(title_end, cy - 13.), 26., 26.), "split_files")
                    .on_hover_text("Toggle file explorer");
                art::icon_resp(
                    ui,
                    files.rect.center(),
                    Icon::Folder,
                    14.,
                    theme::fg2(),
                    &files,
                );
                if files.clicked() {
                    self.editor.split_explorer = !self.editor.split_explorer;
                }
            }
            title_end -= 30.;
            let button = hit(ui, rect(pos2(title_end, cy - 13.), 26., 26.), "chat_menu")
                .on_hover_text("Session actions");
            art::icon_resp(
                ui,
                button.rect.center(),
                Icon::More,
                14.,
                theme::fg2(),
                &button,
            );
            self.chat_actions(ui, bar, Some(&button));
        }
        let heading = if self.chatting && self.view != View::Board {
            self.chat_title()
        } else {
            "Sessions".to_owned()
        };
        let title = rect(
            pos2(left + 70., cy - 13.),
            (title_end - left - 70.).clamp(
                0.,
                text_width(ui, &heading, FontId::proportional(13.)) + 18.,
            ),
            26.,
        );
        if hit(ui, title, "open_board")
            .on_hover_text("All sessions")
            .clicked()
        {
            self.goto_view(View::Board);
        }
        centered_label(
            ui,
            title.left_center() + vec2(10., 1.),
            &heading,
            FontId::proportional(13.),
            theme::fg(),
            title.width() - 12.,
        );
        if show_actions {
            for (index, (name, icon)) in [
                ("Share session", Icon::Share),
                ("New session", Icon::Plus),
                ("Split editor", Icon::PanelLeft),
            ]
            .into_iter()
            .enumerate()
            {
                let c = pos2(right - 128. + index as f32 * 29., cy);
                let response =
                    hit(ui, Rect::from_center_size(c, vec2(26., 26.)), name).on_hover_text(name);
                art::icon_resp(ui, c, icon, 15., theme::fg2(), &response);
                if response.clicked() {
                    match icon {
                        Icon::Share => self.share_session(),
                        Icon::Plus => self.open_new(),
                        _ => self.goto_view(View::Split),
                    }
                }
            }
        }
        let avatar = rect(pos2(right - 52., cy - 12.), 44., 24.);
        p.rect_filled(avatar, 12, theme::tint(14));
        let account = hit(ui, avatar, "agents_account");
        let (name, _) = self.user_identity();
        account::avatar(&p, avatar.left_center() + vec2(13., 0.), 8., &name);
        art::chevron(
            &p,
            avatar.right_center() - vec2(12., 0.),
            Vec2::Y,
            theme::fg(),
        );
        self.account_menu(&account);
    }

    pub(super) fn agents_status(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, theme::chrome());
        p.hline(r.x_range(), r.top(), Stroke::new(1., theme::border()));
        let branch = &self.git.info.branch;
        let folder = self
            .folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let workspace = rect(
            r.min + vec2(8., 0.),
            (r.width() - 360.).clamp(44., 300.),
            24.,
        );
        let folder_btn = hit(ui, workspace, "status_workspace").on_hover_text("Open folder");
        art::branch_icon(&p, workspace.left_center() + vec2(12., 0.), theme::fg2());
        let label = if branch.is_empty() {
            folder.to_string()
        } else {
            format!("{branch}    {folder}")
        };
        centered_label(
            ui,
            workspace.left_center() + vec2(25., 0.),
            &label,
            FontId::proportional(12.),
            theme::fg2(),
            workspace.width() - 28.,
        );
        if folder_btn.clicked() {
            self.pick_folder();
        }
        if self.view == View::Editor {
            if let Some(details) = self.editor.file_status() {
                let font = FontId::proportional(12.);
                let width =
                    text_width(ui, &details, font.clone()).min(r.right() - workspace.right() - 44.);
                centered_label(
                    ui,
                    r.right_center() - vec2(width + 34., 0.),
                    &details,
                    font,
                    theme::fg2(),
                    width,
                );
            }
            let bell = hit(
                ui,
                rect(r.right_top() - vec2(28., 0.), 24., 24.),
                "editor_inbox",
            )
            .on_hover_text("Inbox");
            art::icon_resp(ui, bell.rect.center(), Icon::Bell, 14., theme::fg2(), &bell);
            if bell.clicked() {
                self.desktop.inbox = true;
            }
            return;
        }
        let status = if self.cloud.snap.connected {
            "Devin Cloud"
        } else if self.hub.ready {
            "Devin ACP"
        } else if self.prefs.aicore_only {
            "aicore"
        } else if self.hub.loading || self.cloud.loading {
            "Connecting…"
        } else {
            "Offline"
        };
        let info = rect(r.right_top() - vec2(318., 0.), 120., 24.);
        if self.view == View::Split
            && let Some(details) = self.editor.file_status()
        {
            let space = info.left() - workspace.right() - 20.;
            let font = FontId::proportional(12.);
            if text_width(ui, &details, font.clone()) <= space {
                p.text(
                    pos2(info.left() - 10., r.center().y),
                    Align2::RIGHT_CENTER,
                    details,
                    font,
                    theme::fg2(),
                );
            }
        }
        let account = hit(ui, info, "status_account")
            .on_hover_text(format!("{status} {}", self.hub.agent_version));
        p.text(
            info.right_center() - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            status,
            FontId::proportional(12.),
            theme::fg2(),
        );
        if account.clicked() {
            self.open_tools(tools_view::ToolsTab::Account);
        }
        let settings = rect(r.right_top() - vec2(196., 0.), 136., 24.);
        if hit(ui, settings, "status_settings").clicked() {
            self.open_settings(SettingsTab::Desktop);
        }
        p.text(
            settings.center(),
            Align2::CENTER_CENTER,
            "Devin Rust – Settings",
            FontId::proportional(12.),
            theme::fg2(),
        );
        for (index, (icon, label)) in [(Icon::Bell, "Inbox"), (Icon::PanelLeft, "Toggle sidebar")]
            .into_iter()
            .enumerate()
        {
            let c = pos2(r.right() - 44. + index as f32 * 26., r.center().y);
            let button =
                hit(ui, Rect::from_center_size(c, vec2(24., 24.)), label).on_hover_text(label);
            art::icon_resp(ui, c, icon, 14., theme::fg2(), &button);
            if index == 0 && self.desktop.alerts.iter().any(|a| !a.read) {
                p.circle_filled(c + vec2(6., -6.), 3., theme::primary());
            }
            if button.clicked() {
                if index == 0 {
                    self.desktop.inbox = true;
                } else {
                    self.toggle_sidebar();
                }
            }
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
            if self.desktop_shell() {
                (Icon::Inbox, "Inbox")
            } else {
                (Icon::Plus, "Start a new session")
            },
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
                if icon == Icon::Inbox {
                    self.desktop.inbox = true;
                } else if matches!(icon, Icon::Plus) {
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
