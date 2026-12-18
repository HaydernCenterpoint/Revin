//! Window chrome and expanded sidebar shared by the Agents views.
use super::*;
use account::{DEVIN_WEB, SettingsTab};
use snapicon::Icon;

impl App {
    pub(super) fn agents_window(&self, width: f32) -> bool {
        matches!(self.view, View::Board | View::Sessions)
            || (self.view == View::Split && self.chatting && theme::desktop() && width >= 1040.)
    }

    fn history_buttons(&mut self, ui: &mut Ui, center: Pos2, salt: &str) {
        for (forward, offset) in [(false, -14.5), (true, 14.5)] {
            let next = if forward {
                self.nav_pos.checked_add(1)
            } else {
                self.nav_pos.checked_sub(1)
            };
            let target = next.filter(|&index| index < self.nav_history.len());
            let direction = if forward { 1. } else { -1. };
            let c = center + vec2(offset, 0.);
            let r = Rect::from_center_size(c, vec2(24., 24.));
            let enabled = target.is_some();
            let ink = if enabled {
                theme::fg2()
            } else {
                theme::fg2().gamma_multiply(0.65)
            };
            if let Some(index) = target {
                let label = if forward { "Forward" } else { "Back" };
                let response = hit(ui, r, &format!("{salt}_{label}")).on_hover_text(label);
                if response.clicked() {
                    self.nav_pos = index;
                    self.restore_view();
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
                .copied()
                .find(|v| matches!(v, View::Board | View::Sessions | View::Split))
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
        let popup = Popup::menu(&anchor).gap(4.).width(140.).frame(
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
            ui.set_width(140.);
            ui.spacing_mut().item_spacing.y = 1.;
            for (label, selected) in [("Agents", true), ("Editor", false)] {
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

    pub(super) fn agents_title(&mut self, ui: &mut Ui, bar: Rect, caption: f32) {
        let p = ui.painter().clone();
        p.rect_filled(
            rect(bar.min, bar.width() - caption, bar.height()),
            0,
            theme::chrome(),
        );
        let expanded = self.sidebar && self.side_panel == rail::SidePanel::Sessions;
        let x = bar.left() + if cfg!(target_os = "macos") { 96. } else { 22. };
        let y = bar.top() + 16.;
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
            self.sidebar = !expanded;
            self.side_panel = rail::SidePanel::Sessions;
        }
        let menu = rect(pos2(x + 13., y - 13.), 71., 26.);
        self.agents_switcher(ui, menu);
        let left = bar.left()
            + if expanded {
                SIDEBAR_W
            } else {
                menu.right() - bar.left() + 8.
            };
        if expanded {
            self.history_buttons(ui, pos2(left - 41., y), "sidebar_history");
            p.vline(left, bar.y_range(), Stroke::new(1., theme::border()));
        }
        let cy = bar.center().y;
        let right = bar.right() - caption;
        p.hline(left..=right, bar.bottom(), Stroke::new(1., theme::border()));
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
                    self.sidebar = !self.sidebar;
                }
            }
        }
    }

    pub(super) fn session_navigation(&mut self, ui: &mut Ui, area: Rect) -> f32 {
        let p = ui.painter().clone();
        let compact = area.height() < 350.;
        let row_h = if compact { 24. } else { 31. };
        let mut top = area.top() + 8.;
        for (icon, label) in [
            (Icon::Plus, "New session"),
            (Icon::Clock, "Automations"),
            (Icon::ShieldCheck, "Security"),
            (Icon::GitPr, "Review"),
            (Icon::BookOpen, "Wiki"),
            (Icon::Sliders, "Customize"),
        ] {
            let mut row = rect(pos2(area.left() + 9., top), area.width() - 17., row_h);
            top += row_h;
            if matches!(icon, Icon::Plus) {
                if !self.chatting && self.selected.is_none() {
                    p.rect_filled(row, 6, theme::tint(16));
                }
                let bots = rect(row.right_top() - vec2(32., 0.), 32., row_h);
                row.max.x = bots.left();
                let open = hit(ui, bots, "Bots").on_hover_text("Bots");
                art::icon_resp(ui, bots.center(), Icon::Bot, 14., theme::fg2(), &open);
                if open.clicked() {
                    self.open_bots_page();
                }
            }
            let button = hit(ui, row, label);
            art::icon_resp(
                ui,
                row.left_center() + vec2(15., 0.),
                icon,
                12.,
                theme::fg2(),
                &button,
            );
            p.text(
                row.left_center() + vec2(32., 0.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.),
                theme::fg(),
            );
            if button.clicked() {
                match icon {
                    Icon::Plus => {
                        self.open_new();
                        self.goto_view(View::Sessions);
                    }
                    Icon::Clock => self.open_settings(SettingsTab::Automations),
                    Icon::ShieldCheck => self.browse(&format!("{DEVIN_WEB}/settings/security")),
                    Icon::GitPr => self.show_panel(rail::SidePanel::Review),
                    Icon::BookOpen => self.browse(&format!("{DEVIN_WEB}/wiki")),
                    _ => self.open_settings(SettingsTab::Desktop),
                }
            }
        }
        let y = top + 24.;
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
            (Icon::Plus, "Start a new session"),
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
        y + 16.
    }
}
