use super::*;
use snapicon::Icon;

impl App {
    pub(crate) fn browser_start(&mut self, ui: &mut Ui, page: Rect) -> bool {
        let browser = &mut self.desktop.browser;
        if !theme::desktop() || !browser.show_start_page() {
            return false;
        }
        let mut panel = child(ui, page, "browser_start");
        let ui = &mut panel;
        ui.painter().rect_filled(page, 0, theme::bg());
        let tab = rect(
            page.min + vec2(8., 6.),
            (page.width() - 60.).clamp(30., 160.),
            28.,
        );
        ui.painter().rect_filled(tab, 6, theme::desktop_card());
        snapicon::paint(
            ui.painter(),
            tab.left_center() + vec2(14., 0.),
            Icon::Search,
            14.,
            theme::fg2(),
            0.,
        );
        centered_label(
            ui,
            tab.left_center() + vec2(27., 0.),
            "New tab",
            FontId::proportional(13.),
            theme::fg(),
            tab.width() - 30.,
        );
        if self.chatting {
            let button = rect(page.right_top() + vec2(-36., 6.), 28., 28.);
            let split = hit(ui, button, "browser_split").on_hover_text("Side by side");
            art::icon_resp(
                ui,
                button.center(),
                Icon::PanelLeft,
                15.,
                theme::fg2(),
                &split,
            );
            if split.clicked() {
                browser.split = !browser.split;
            }
        }
        let width = (page.width() - 32.).clamp(60., 320.);
        let start = page.top() + (page.height() * 0.215).max(46.);
        let body = Rect::from_min_max(
            pos2(page.center().x - width / 2., start),
            pos2(page.center().x + width / 2., page.bottom() - 8.),
        );
        let focus = hit(ui, tab, "browser_new_tab").clicked();
        let mut content = child(ui, body, "browser_resources");
        let mut target = None;
        ScrollArea::vertical().show(&mut content, |ui| {
            let (field, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
            ui.painter().rect_filled(field, 8, theme::desktop_card());
            snapicon::paint(
                ui.painter(),
                field.left_center() + vec2(18., 0.),
                Icon::Globe,
                16.,
                theme::fg2(),
                0.,
            );
            let go = rect(field.right_top() + vec2(-32., 4.), 28., 28.);
            let mut entry = field.shrink2(vec2(33., 0.));
            entry.max.x = entry.max.x.max(entry.min.x + 1.);
            let input = ui.place(
                entry,
                TextEdit::singleline(&mut browser.address)
                    .align(Align2::LEFT_CENTER)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(14.))
                    .hint_text("Enter a URL"),
            );
            if focus {
                input.request_focus();
            }
            let submit = hit(ui, go, "browser_go").on_hover_text("Go");
            art::chevron(ui.painter(), go.center(), Vec2::X, theme::fg2());
            if submit.clicked() || (input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                browser.go(ui.ctx());
            }
            if !browser.error.is_empty() {
                ui.colored_label(theme::amber(), &browser.error);
            }
            #[cfg(target_os = "linux")]
            if browser.valid_address() && ui.button("Attach URL to draft").clicked() {
                self.attachments
                    .push(("page-selection.txt".into(), browser.address.trim().into()));
                self.focus_prompt = true;
                target = Some((Icon::Paperclip, View::Sessions));
            }
            ui.add_space(14.);
            ui.spacing_mut().item_spacing.y = 2.;
            for (icon, name, view) in [
                (Icon::MessageCircle, "Sessions", View::Board),
                (Icon::GitBranch, "Changes", View::Editor),
                (Icon::Folder, "Files", View::Editor),
                (Icon::Terminal, "Terminal", View::Editor),
            ] {
                let (row, resp) = hover_row(ui, 28.);
                art::icon_resp(
                    ui,
                    row.left_center() + vec2(14., 0.),
                    icon,
                    15.,
                    theme::fg2(),
                    &resp,
                );
                centered_label(
                    ui,
                    row.left_center() + vec2(30., 0.),
                    name,
                    FontId::proportional(13.),
                    theme::fg(),
                    row.width() - 36.,
                );
                if resp.clicked() {
                    target = Some((icon, view));
                }
            }
            if self.chatting
                && !self.chat.web_url.is_empty()
                && ui.link("Open session in Devin").clicked()
            {
                browser.address.clone_from(&self.chat.web_url);
                browser.go(ui.ctx());
            }
        });
        if let Some((icon, view)) = target {
            if view == View::Editor {
                if icon == Icon::Terminal {
                    self.terminal.open = true;
                } else {
                    self.sidebar = true;
                    self.editor.mode = if icon == Icon::GitBranch {
                        editor::SidebarMode::Git
                    } else {
                        editor::SidebarMode::Files
                    };
                    if icon == Icon::GitBranch {
                        self.git.refresh(self.ctx.clone(), &self.folder);
                    }
                }
                self.open_editor_mode(ide::IdeEngine::BuiltIn);
            } else {
                self.goto_view(view);
            }
        }
        true
    }
}
