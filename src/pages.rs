//! Native Security, Review, Wiki, and Apps pages sharing the desktop card and animation language.
use super::*;
use account::DEVIN_WEB;
use snapicon::Icon;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct PagesState {
    pub review_repo: String,
    pub review_url: String,
    pub review_selected: Option<String>,
    pub review_hide_pane: bool,
    pub pull: pull_request::PullRequests,
    pub wiki_query: String,
    pub apps_query: String,
    pub apps_list_view: bool,
}

fn input_box(ui: &mut Ui, r: Rect, text: &mut String, hint: &str) {
    ui.painter().rect_filled(r, 7, theme::surface_alt());
    ui.painter()
        .rect_stroke(r, 7, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    let inner = r.shrink2(vec2(10., 4.));
    let mut field = child(ui, inner, hint);
    field.add(
        TextEdit::singleline(text)
            .frame(Frame::NONE)
            .hint_text(hint)
            .desired_width(inner.width()),
    );
}

pub(super) fn page_header(ui: &mut Ui, area: Rect, icon: Icon, title: &str, badge: Option<&str>, subtitle: &str) -> Rect {
    let bar = rect(area.min, area.width(), 74.);
    let ic_c = pos2(bar.left() + 40., bar.center().y);
    ui.painter().rect_filled(Rect::from_center_size(ic_c, Vec2::splat(40.)), 11, theme::primary().gamma_multiply(0.12));
    snapicon::paint(ui.painter(), ic_c, icon, 20., theme::primary(), 0.);
    let title_pos = pos2(bar.left() + 73., bar.center().y - if subtitle.is_empty() { 0. } else { 10. });
    ui.painter().text(title_pos, Align2::LEFT_CENTER, title, semi(22.), theme::fg());
    if let Some(b) = badge {
        let tw = text_width(ui, title, semi(22.));
        let bw = text_width(ui, b, semi(10.5)) + 14.;
        let br = rect(pos2(title_pos.x + tw + 10., title_pos.y - 9.), bw, 18.);
        ui.painter().rect_filled(br, 99, theme::green().gamma_multiply(0.18));
        ui.painter().text(br.center(), Align2::CENTER_CENTER, b, semi(10.5), theme::green());
    }
    text_fit(
        ui,
        pos2(title_pos.x, bar.top() + 42.),
        subtitle,
        12.5,
        theme::fg2(),
        (bar.width() - 350.).max(80.),
    );
    ui.painter().line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1., theme::border_subtle()),
    );
    bar
}

impl App {
    pub fn security_screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let hdr = page_header(
            ui,
            area,
            Icon::ShieldCheck,
            "Security",
            None,
            "Repository checks, local guardrails, and remediation workflows",
        );
        let mut run_review = false;
        let mut open_web = false;
        let mut open_custom = false;
        let web_r = rect(pos2(hdr.right() - 148., hdr.top() + 18.), 128., 28.);
        let rev_r = rect(pos2(web_r.left() - 182., hdr.top() + 18.), 172., 28.);
        if ui.place(web_r, Button::new("Open in web").wrap_mode(TextWrapMode::Extend).corner_radius(7)).clicked() {
            open_web = true;
        }
        if ui
            .place(
                rev_r,
                Button::new(RichText::new("Quick security review").color(theme::on_primary()))
                    .fill(theme::primary())
                    .wrap_mode(TextWrapMode::Extend)
                    .corner_radius(7),
            )
            .clicked()
        {
            run_review = true;
        }

        let body = Rect::from_min_max(pos2(area.left(), hdr.bottom()), area.max);
        let mut scroll = child(ui, body, "security_body");
        ScrollArea::vertical().show(&mut scroll, |ui| {
            let pad = if body.width() < 640. { 20. } else { 32. };
            let col_w = (body.width() - pad * 2.).clamp(280., 960.);
            let left = body.center().x - col_w * 0.5;
            let top = body.top() + 22.;

            let active_mcps = self.hub.mcp_servers.iter().filter(|m| !m.disabled).count();
            let disabled_mcps = self.hub.mcp_servers.len().saturating_sub(active_mcps);
            let changed = self.git.info.changed.len();
            let mode = self.mode_for(self.send_target());
            let api_key_set = cloud::api::configured();

            let stats = [
                ("Permission mode", if mode.is_empty() { "default".into() } else { mode }, Icon::ShieldCheck, theme::primary()),
                ("Active MCP servers", format!("{active_mcps} active · {disabled_mcps} off"), Icon::Wrench, if active_mcps > 0 { theme::green() } else { theme::sub() }),
                ("Loaded plugins", self.hub.plugins.len().to_string(), Icon::Sliders, theme::fg2()),
                ("Local git changes", format!("{changed} files"), Icon::GitBranch, if changed > 0 { theme::amber() } else { theme::green() }),
            ];
            let cols = if col_w >= 720. { 4 } else if col_w >= 460. { 2 } else { 1 };
            let gap = 12.;
            let card_w = (col_w - gap * (cols - 1) as f32) / cols as f32;
            let rows_used = (stats.len() + cols - 1) / cols;
            for (i, (label, val, icon, col)) in stats.into_iter().enumerate() {
                let r = rect(
                    pos2(left + (i % cols) as f32 * (card_w + gap), top + (i / cols) as f32 * 84.),
                    card_w,
                    72.,
                );
                motion::card_enter(ui, Id::unique(("sec_stat", i)), i as f32 * 0.04, r, |ui, r| {
                    ui.painter().rect_filled(r, 12, theme::desktop_card());
                    ui.painter().rect_stroke(r, 12, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                    snapicon::paint(ui.painter(), pos2(r.left() + 20., r.top() + 24.), icon, 14., col, 0.);
                    text_fit(ui, pos2(r.left() + 36., r.top() + 16.), label, 12., theme::fg2(), r.width() - 48.);
                    text_fit_font(ui, pos2(r.left() + 16., r.top() + 40.), &val, semi(15.), theme::fg(), r.width() - 32.);
                });
            }

            let info_top = top + rows_used as f32 * 84. + 18.;
            let items = [
                (
                    Icon::Search,
                    "Every finding in one place",
                    "Run local code reviews in this workspace or view cloud findings from connected scanners on app.devin.ai.",
                    "Start review",
                    0u8,
                ),
                (
                    Icon::Sliders,
                    "Manage MCP servers, hooks, and rules",
                    "Review enabled MCP servers, local plugins, and workspace rules before granting shell or network access.",
                    "Open Customizations",
                    1u8,
                ),
                (
                    Icon::Globe,
                    "Cloud Security & Remediation",
                    if api_key_set {
                        "Open Security on the web for org-wide scans and threat triage."
                    } else {
                        "Org-wide repository scanning, false-positive triage, and Security Bot setup are hosted on app.devin.ai."
                    },
                    "Open Security setup",
                    2u8,
                ),
            ];
            let mut clicked_action = None;
            for (i, (icon, heading, desc, cta, code)) in items.into_iter().enumerate() {
                let r = rect(pos2(left, info_top + i as f32 * 96.), col_w, 84.);
                motion::card_enter(ui, Id::unique(("sec_card", i)), 0.12 + i as f32 * 0.04, r, |ui, r| {
                    ui.painter().rect_filled(r, 12, theme::desktop_card());
                    ui.painter().rect_stroke(r, 12, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                    let ic = pos2(r.left() + 28., r.center().y);
                    ui.painter().circle_filled(ic, 17., theme::primary().gamma_multiply(0.14));
                    snapicon::paint(ui.painter(), ic, icon, 15., theme::primary(), 0.);
                    let text_w = (r.width() - 252.).max(120.);
                    text_fit_font(ui, pos2(r.left() + 58., r.top() + 20.), heading, semi(14.), theme::fg(), text_w);
                    text_fit(ui, pos2(r.left() + 58., r.top() + 43.), desc, 12., theme::fg2(), text_w);
                    let btn_r = rect(pos2(r.right() - 184., r.center().y - 14.), 168., 28.);
                    if ui.place(btn_r, Button::new(cta).wrap_mode(TextWrapMode::Extend).corner_radius(7)).clicked() {
                        clicked_action = Some(code);
                    }
                });
            }
            ui.allocate_exact_size(vec2(col_w, info_top + 3. * 96. + 24. - body.top()), Sense::hover());
            match clicked_action {
                Some(0) => run_review = true,
                Some(1) => open_custom = true,
                Some(2) => open_web = true,
                _ => {}
            }
        });
        if open_web {
            self.browse(&format!("{DEVIN_WEB}/settings/security"));
        }
        if open_custom {
            self.open_tools(tools_view::ToolsTab::Mcp);
        }
        if run_review {
            let prompt = "Perform a read-only security audit of this repository. Highlight vulnerabilities, hardcoded secrets, unsafe shell/path handling, and auth issues with exact file paths.".to_string();
            if let Err(e) = self.start_analysis(analysis::Profile::Review, prompt) {
                self.notice = e;
            }
        }
    }

    pub fn review_screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let hdr = page_header(
            ui,
            area,
            Icon::GitPr,
            "Review",
            None,
            guest::word("Pull requests from GitHub and Devin Cloud", "Pull requests from GitHub"),
        );

        let mut all_prs: Vec<cloud::CloudPr> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for pr in self.cloud.snap.prs.iter().chain(self.github.prs.iter()) {
            let key = if !pr.url.is_empty() {
                pr.url.clone()
            } else {
                format!("{}#{}", pr.repo, pr.number)
            };
            if seen.insert(key) {
                all_prs.push(pr.clone());
            }
        }
        all_prs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        let mut repos: Vec<String> = all_prs
            .iter()
            .map(|p| p.repo.clone())
            .filter(|r| !r.is_empty())
            .collect();
        repos.sort();
        repos.dedup();

        let mut x = hdr.right() - 20.;
        let hide_r = rect(pos2(x - 30., hdr.top() + 18.), 30., 28.);
        let hide_btn = hit(ui, hide_r, "rev_hide_pane").on_hover_text(if self.desktop.pages.review_hide_pane {
            "Show reading pane"
        } else {
            "Hide reading pane"
        });
        art::icon_resp(ui, hide_r.center(), Icon::PanelLeft, 14., theme::fg2(), &hide_btn);
        if hide_btn.clicked() {
            self.desktop.pages.review_hide_pane = !self.desktop.pages.review_hide_pane;
        }
        x = hide_r.left() - 6.;
        let ref_r = rect(pos2(x - 30., hdr.top() + 18.), 30., 28.);
        let ref_btn = hit(ui, ref_r, "rev_refresh").on_hover_text("Refresh pull requests");
        art::icon_resp(ui, ref_r.center(), Icon::Refresh, 13.5, theme::fg2(), &ref_btn);
        if ref_btn.clicked() {
            self.github.refresh(self.ctx.clone(), vec![self.folder.clone()]);
            self.cloud.refresh(self.ctx.clone());
            self.desktop.pages.pull.reload();
        }
        x = ref_r.left() - 8.;
        if hdr.width() > 640. {
            let go_r = rect(pos2(x - 62., hdr.top() + 18.), 62., 28.);
            let url_r = rect(pos2(go_r.left() - 220., hdr.top() + 18.), 212., 28.);
            let go = ui.place(go_r, Button::new("Open").wrap_mode(TextWrapMode::Extend).corner_radius(7)).clicked();
            input_box(ui, url_r, &mut self.desktop.pages.review_url, "Paste PR URL...");
            if go && !self.desktop.pages.review_url.trim().is_empty() {
                self.desktop.pages.review_hide_pane = false;
                self.desktop.pages.review_selected =
                    Some(std::mem::take(&mut self.desktop.pages.review_url).trim().to_owned());
            }
            x = url_r.left() - 8.;
        }
        if hdr.width() > 480. && !repos.is_empty() {
            let current = if self.desktop.pages.review_repo.is_empty() {
                "All repositories".to_string()
            } else {
                self.desktop.pages.review_repo.clone()
            };
            let repo_r = rect(pos2(x - 172., hdr.top() + 18.), 164., 28.);
            let repo_btn = ui
                .interact(repo_r, ui.scope_id().with("rev_repo_filter"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(repo_r, 7, theme::surface_alt());
            ui.painter().rect_filled(repo_r, 7, motion::hover_fill(ui.ctx(), &repo_btn, 12));
            ui.painter().rect_stroke(repo_r, 7, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
            centered_label(ui, pos2(repo_r.left() + 10., repo_r.center().y), &current, FontId::proportional(12.5), theme::fg(), repo_r.width() - 28.);
            art::chevron(ui.painter(), pos2(repo_r.right() - 12., repo_r.center().y), vec2(0., 1.), theme::sub());
            motion::menu_end(&repo_btn, 220., |ui| {
                if ui.selectable_label(self.desktop.pages.review_repo.is_empty(), "All repositories").clicked() {
                    self.desktop.pages.review_repo.clear();
                    ui.close();
                }
                for repo in &repos {
                    if ui.selectable_label(self.desktop.pages.review_repo == *repo, repo).clicked() {
                        self.desktop.pages.review_repo = repo.clone();
                        ui.close();
                    }
                }
            });
        }

        let filtered: Vec<cloud::CloudPr> = all_prs
            .into_iter()
            .filter(|pr| {
                self.desktop.pages.review_repo.is_empty() || pr.repo == self.desktop.pages.review_repo
            })
            .collect();
        let body = Rect::from_min_max(pos2(area.left(), hdr.bottom()), area.max);
        let split = !self.desktop.pages.review_hide_pane && body.width() >= 680.;
        let list_w = if split { (body.width() * 0.44).clamp(280., 460.) } else { body.width() };
        let list_r = rect(body.min, list_w, body.height());
        let mut start_pr_review = None;
        let mut list_ui = child(ui, list_r, "review_list");
        ScrollArea::vertical().show(&mut list_ui, |ui| {
            ui.add_space(6.);
            if filtered.is_empty() {
                ui.add_space(32.);
                ui.vertical_centered(|ui| {
                    let msg = if self.github.loading || self.cloud.loading {
                        "Loading pull requests..."
                    } else {
                        "No pull requests found"
                    };
                    ui.label(RichText::new(msg).size(13.).color(theme::sub()));
                });
            }
            for pr in &filtered {
                let key = if !pr.url.is_empty() { pr.url.clone() } else { format!("{}#{}", pr.repo, pr.number) };
                let selected = self.desktop.pages.review_selected.as_deref() == Some(key.as_str());
                let (row_r, resp) = ui.allocate_exact_size(vec2((ui.available_width() - 22.).max(100.), 58.), Sense::click());
                let row_r = row_r.translate(vec2(6., 0.));
                selection_fill(ui, row_r, &resp, selected);
                let st_col = match pr.state.as_str() {
                    "MERGED" => theme::accent(),
                    "OPEN" => theme::green(),
                    "DRAFT" => theme::sub(),
                    _ => theme::red(),
                };
                snapicon::paint(ui.painter(), pos2(row_r.left() + 14., row_r.top() + 18.), Icon::GitPr, 13.5, st_col, 0.);
                let title = format!("{}  #{}", pr.title, pr.number);
                centered_label(ui, pos2(row_r.left() + 30., row_r.top() + 18.), &title, if selected { semi(13.) } else { FontId::proportional(13.) }, theme::fg(), (row_r.width() - 42.).max(60.));
                let when = cloud::format_relative_time(&pr.updated_at);
                let meta = format!("{} · {} · {when}", pr.repo, pr.author);
                centered_label(ui, pos2(row_r.left() + 30., row_r.top() + 38.), &meta, FontId::proportional(11.5), theme::sub(), (row_r.width() - 96.).max(40.));
                let bw = text_width(ui, &pr.state, semi(10.)) + 12.;
                let br = rect(pos2(row_r.right() - bw - 8., row_r.top() + 30.), bw, 16.);
                ui.painter().rect_filled(br, 99, st_col.gamma_multiply(0.18));
                ui.painter().text(br.center(), Align2::CENTER_CENTER, &pr.state, semi(10.), st_col);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    if split {
                        self.desktop.pages.review_selected = Some(key);
                    } else if !pr.url.is_empty() {
                        cloud::open_url(&pr.url);
                    }
                }
                ui.add_space(3.);
            }
        });
        if split {
            ui.painter().line_segment([list_r.right_top(), list_r.right_bottom()], Stroke::new(1., theme::border_subtle()));
            let pane = Rect::from_min_max(pos2(list_r.right() + 1., body.top()), body.max);
            let selected = self.desktop.pages.review_selected.clone().filter(|url| !url.is_empty());
            if let Some(url) = &selected {
                self.desktop.pages.pull.select(&self.ctx, url);
            }
            let listed = filtered.iter().find(|pr| selected.as_ref() == Some(&pr.url)).cloned();
            // A pasted link shows its title once it has loaded.
            let active_pr = listed.or_else(|| self.desktop.pages.pull.loaded().filter(|_| selected.is_some()));
            let mut detail_ui = child(ui, pane, "review_detail");
            let scroll = ScrollArea::vertical().id_salt(("review_scroll", &selected)).auto_shrink([false, false]);
            scroll_column(&mut detail_ui, scroll, (pane.width() - 48.).min(860.), |pane_ui| {
            pane_ui.add_space(24.);
            if let Some(pr) = &active_pr {
                let st_col = match pr.state.as_str() {
                    "MERGED" => theme::accent(),
                    "OPEN" => theme::green(),
                    "DRAFT" => theme::sub(),
                    _ => theme::red(),
                };
                pane_ui.label(RichText::new(&pr.state).font(semi(11.)).color(st_col));
                pane_ui.add_space(4.);
                pane_ui.label(RichText::new(format!("{}  #{}", pr.title, pr.number)).font(semi(19.)).color(theme::fg()));
                pane_ui.add_space(6.);
                pane_ui.label(
                    RichText::new(format!(
                        "{} · authored by {} · updated {}",
                        pr.repo,
                        pr.author,
                        cloud::format_relative_time(&pr.updated_at)
                    ))
                    .size(12.5)
                    .color(theme::fg2()),
                );
                pane_ui.add_space(16.);
                pane_ui.horizontal_wrapped(|ui| {
                    if !pr.url.is_empty() && ui.add(Button::new(RichText::new("Open on GitHub").color(theme::on_primary())).fill(theme::primary()).corner_radius(7)).clicked() {
                        cloud::open_url(&pr.url);
                    }
                    if !pr.url.is_empty() && ui.add(Button::new(guest::word("Start Devin review", "Start review")).corner_radius(7)).clicked() {
                        start_pr_review = Some(pr.clone());
                    }
                    if !pr.url.is_empty() && ui.add(Button::new("Copy link").corner_radius(7)).clicked() {
                        ui.ctx().copy_text(pr.url.clone());
                        self.notice = "Copied pull request link".into();
                    }
                });
                pane_ui.add_space(14.);
                self.desktop.pages.pull.show(pane_ui);
            } else if selected.is_some() {
                self.desktop.pages.pull.show(pane_ui);
            } else {
                pane_ui.add_space((pane.height() * 0.25).max(20.));
                pane_ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No pull request selected").font(semi(15.)).color(theme::fg()));
                    ui.add_space(4.);
                    ui.label(RichText::new("Select one from the list, or paste a link, to read its changes.").size(12.5).color(theme::sub()));
                });
            }
            });
        }
        if let Some(pr) = start_pr_review {
            let prompt = format!("Review pull request #{} ({}) in {}: {}", pr.number, pr.title, pr.repo, pr.url);
            self.start_session(format!("Review PR #{}", pr.number), Some(prompt));
            self.goto_view(View::Sessions);
        }
    }

    pub fn wiki_screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let hdr = page_header(
            ui,
            area,
            Icon::BookOpen,
            "Wikis",
            None,
            "Browse repository documentation and ask Devin about your repos",
        );
        let web_r = rect(pos2(hdr.right() - 134., hdr.top() + 18.), 114., 28.);
        let search_r = rect(pos2(web_r.left() - 210., hdr.top() + 18.), 202., 28.);
        if ui.place(web_r, Button::new("Open in web").corner_radius(7)).clicked() {
            self.browse(&format!("{DEVIN_WEB}/wiki"));
        }
        input_box(ui, search_r, &mut self.desktop.pages.wiki_query, "Search wikis...");

        let mut repos: BTreeMap<String, usize> = BTreeMap::new();
        if let Some(slug) = github::repo_slug(&self.git.info.remote) {
            repos.entry(slug).or_insert(0);
        }
        for pr in self.github.prs.iter().chain(self.cloud.snap.prs.iter()) {
            if !pr.repo.is_empty() {
                *repos.entry(pr.repo.clone()).or_insert(0) += 1;
            }
        }
        let q = self.desktop.pages.wiki_query.trim().to_ascii_lowercase();
        let entries: Vec<(String, usize)> = repos
            .into_iter()
            .filter(|(name, _)| q.is_empty() || name.to_ascii_lowercase().contains(&q))
            .collect();

        let body = Rect::from_min_max(pos2(area.left(), hdr.bottom()), area.max);
        let mut scroll = child(ui, body, "wiki_body");
        let mut ask_repo = None;
        ScrollArea::vertical().show(&mut scroll, |ui| {
            let pad = 28.;
            let col_w = (body.width() - pad * 2.).clamp(280., 1020.);
            let left = body.center().x - col_w * 0.5;
            let top = body.top() + 20.;
            if entries.is_empty() {
                ui.add_space(40.);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No matching repositories yet").font(semi(15.)).color(theme::fg()));
                    ui.add_space(4.);
                    ui.label(RichText::new("Open a GitHub repo folder or connect GitHub to populate Wikis.").size(12.5).color(theme::sub()));
                });
                return;
            }
            let cols = if col_w >= 820. { 3 } else if col_w >= 540. { 2 } else { 1 };
            let gap = 14.;
            let cw = (col_w - gap * (cols - 1) as f32) / cols as f32;
            let rows = (entries.len() + cols - 1) / cols;
            for (i, (slug, pr_count)) in entries.into_iter().enumerate() {
                let r = rect(
                    pos2(left + (i % cols) as f32 * (cw + gap), top + (i / cols) as f32 * 108.),
                    cw,
                    96.,
                );
                let (owner, name) = slug.split_once('/').unwrap_or(("", slug.as_str()));
                motion::card_enter(ui, Id::unique(("wiki_card", &slug)), (i.min(8)) as f32 * 0.03, r, |ui, r| {
                    let resp = ui.interact(r, ui.scope_id().with(("wiki_open", &slug)), Sense::hover());
                    ui.painter().rect_filled(r, 12, theme::desktop_card());
                    ui.painter().rect_filled(r, 12, motion::hover_fill(ui.ctx(), &resp, 8));
                    ui.painter().rect_stroke(r, 12, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                    snapicon::paint(ui.painter(), pos2(r.left() + 20., r.top() + 24.), Icon::BookOpen, 14., theme::primary(), 0.);
                    text_fit_font(ui, pos2(r.left() + 36., r.top() + 16.), name, semi(13.5), theme::fg(), r.width() - 52.);
                    let sub = if pr_count > 0 {
                        format!("{owner} · {pr_count} PRs")
                    } else {
                        owner.to_string()
                    };
                    text_fit(ui, pos2(r.left() + 36., r.top() + 36.), &sub, 11.5, theme::sub(), r.width() - 52.);
                    let open_r = rect(pos2(r.left() + 14., r.bottom() - 34.), 86., 24.);
                    let ask_r = rect(pos2(open_r.right() + 8., r.bottom() - 34.), 86., 24.);
                    if ui.place(open_r, Button::new(RichText::new("Open Wiki").size(11.5)).corner_radius(6)).clicked() {
                        cloud::open_url(&format!("https://deepwiki.com/{slug}"));
                    }
                    if ui.place(ask_r, Button::new(RichText::new("Ask Devin").size(11.5)).corner_radius(6)).clicked() {
                        ask_repo = Some(slug.clone());
                    }
                });
            }
            ui.allocate_exact_size(vec2(col_w, top + rows as f32 * 108. + 24. - body.top()), Sense::hover());
        });
        if let Some(slug) = ask_repo {
            let prompt = format!("Explain the architecture, key modules, and entry points of {slug}.");
            self.start_session(format!("Wiki: {slug}"), Some(prompt));
            self.goto_view(View::Sessions);
        }
    }

    pub fn apps_screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let hdr = page_header(
            ui,
            area,
            Icon::Globe,
            "Apps",
            Some("New"),
            "Use Devin to build and serve custom applications for your organization",
        );
        let mut create_prompt = None;
        let web_r = rect(pos2(hdr.right() - 122., hdr.top() + 18.), 102., 28.);
        let new_r = rect(pos2(web_r.left() - 114., hdr.top() + 18.), 106., 28.);
        if ui.place(web_r, Button::new("Open in web").corner_radius(7)).clicked() {
            self.browse(&format!("{DEVIN_WEB}/apps"));
        }
        if ui
            .place(
                new_r,
                Button::new(RichText::new("+ Create app").color(theme::on_primary()))
                    .fill(theme::primary())
                    .corner_radius(7),
            )
            .clicked()
        {
            create_prompt = Some("Create a new custom internal web application tailored to this repository.");
        }

        let body = Rect::from_min_max(pos2(area.left(), hdr.bottom()), area.max);
        let mut scroll = child(ui, body, "apps_body");
        ScrollArea::vertical().show(&mut scroll, |ui| {
            let pad = 28.;
            let col_w = (body.width() - pad * 2.).clamp(280., 960.);
            let left = body.center().x - col_w * 0.5;
            let top = body.top() + 20.;

            let search_r = rect(pos2(left, top), (col_w - 132.).max(140.), 30.);
            input_box(ui, search_r, &mut self.desktop.pages.apps_query, "Search apps...");
            let toggle_labels = vec!["Grid".to_string(), "List".to_string()];
            let active_view = usize::from(self.desktop.pages.apps_list_view);
            if let Some(pick) = segmented(ui, pos2(search_r.right() + 10., top), &toggle_labels, active_view, "apps_layout") {
                self.desktop.pages.apps_list_view = pick == 1;
            }

            let starters = [
                ("Analytics dashboard", "Visualize metrics, trends, and live API status in a clean web UI.", "Build a live analytics dashboard app connected to this project's data."),
                ("Internal admin tool", "Create a CRUD interface for managing records, settings, and workflows.", "Build an internal admin tool web app for this repository."),
                ("Status & docs portal", "Publish searchable release notes, service checks, and runbooks.", "Build a status and documentation portal app for this repository."),
            ];
            let q = self.desktop.pages.apps_query.trim().to_ascii_lowercase();
            let shown: Vec<_> = starters
                .into_iter()
                .filter(|(t, d, _)| {
                    q.is_empty()
                        || t.to_ascii_lowercase().contains(&q)
                        || d.to_ascii_lowercase().contains(&q)
                })
                .collect();
            let start_y = top + 66.;
            ui.painter().text(
                pos2(left, start_y - 10.),
                Align2::LEFT_CENTER,
                "Starter templates",
                semi(13.),
                theme::fg2(),
            );
            if self.desktop.pages.apps_list_view {
                for (i, (title, desc, prompt)) in shown.into_iter().enumerate() {
                    let r = rect(pos2(left, start_y + i as f32 * 68.), col_w, 58.);
                    motion::card_enter(ui, Id::unique(("app_row", i)), i as f32 * 0.04, r, |ui, r| {
                        let resp = ui.interact(r, ui.scope_id().with(("app_start", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        ui.painter().rect_filled(r, 10, theme::desktop_card());
                        ui.painter().rect_filled(r, 10, motion::hover_fill(ui.ctx(), &resp, 12));
                        ui.painter().rect_stroke(r, 10, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                        snapicon::paint(ui.painter(), pos2(r.left() + 22., r.center().y), Icon::Globe, 14., theme::primary(), 0.);
                        text_fit_font(ui, pos2(r.left() + 42., r.top() + 12.), title, semi(13.5), theme::fg(), r.width() - 160.);
                        text_fit(ui, pos2(r.left() + 42., r.top() + 32.), desc, 12., theme::fg2(), r.width() - 160.);
                        if resp.clicked() {
                            create_prompt = Some(prompt);
                        }
                    });
                }
            } else {
                let cols = if col_w >= 760. { 3 } else if col_w >= 500. { 2 } else { 1 };
                let gap = 14.;
                let cw = (col_w - gap * (cols - 1) as f32) / cols as f32;
                for (i, (title, desc, prompt)) in shown.into_iter().enumerate() {
                    let r = rect(
                        pos2(left + (i % cols) as f32 * (cw + gap), start_y + (i / cols) as f32 * 124.),
                        cw,
                        112.,
                    );
                    motion::card_enter(ui, Id::unique(("app_card", i)), i as f32 * 0.04, r, |ui, r| {
                        let resp = ui.interact(r, ui.scope_id().with(("app_card_btn", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        let lift = motion::hover(ui.ctx(), &resp) * 1.5;
                        let cr = r.translate(vec2(0., -lift));
                        ui.painter().rect_filled(cr, 12, theme::desktop_card());
                        ui.painter().rect_filled(cr, 12, motion::hover_fill(ui.ctx(), &resp, 10));
                        ui.painter().rect_stroke(cr, 12, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
                        snapicon::paint(ui.painter(), pos2(cr.left() + 20., cr.top() + 24.), Icon::Globe, 15., theme::primary(), 0.);
                        text_fit_font(ui, pos2(cr.left() + 16., cr.top() + 44.), title, semi(13.5), theme::fg(), cr.width() - 32.);
                        let mut desc_ui = child(ui, Rect::from_min_max(pos2(cr.left() + 16., cr.top() + 66.), pos2(cr.right() - 16., cr.bottom() - 10.)), "app_desc");
                        desc_ui.add(Label::new(RichText::new(desc).size(12.).color(theme::fg2())).wrap());
                        if resp.clicked() {
                            create_prompt = Some(prompt);
                        }
                    });
                }
            }
            ui.allocate_exact_size(vec2(col_w, start_y + 280. - body.top()), Sense::hover());
        });
        if let Some(prompt) = create_prompt {
            self.start_session("Create app".into(), Some(prompt.into()));
            self.goto_view(View::Sessions);
        }
    }
}
