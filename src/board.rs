//! Sessions board and list. Both views open the same saved entries as the sidebar.
use super::*;
use snapicon::Icon;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Running,
    Review,
    Done,
    Draft,
    Recent,
}

impl Status {
    pub(super) const ALL: [Self; 5] = [
        Self::Running,
        Self::Review,
        Self::Done,
        Self::Draft,
        Self::Recent,
    ];

    pub fn from_cloud(status: &str) -> Self {
        match status.to_ascii_lowercase().as_str() {
            "running" | "working" => Self::Running,
            "waiting_for_review" | "waiting_for_user" | "waiting_for_approval" => Self::Review,
            "finished" | "done" => Self::Done,
            _ => Self::Recent,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Review => "Waiting for review",
            Self::Done => "Done",
            Self::Draft => "Drafts",
            Self::Recent => "Recent",
        }
    }
}

impl Entry {
    pub(super) fn space(&self) -> &str {
        if !self.space.is_empty() {
            return &self.space;
        }
        if self.cwd == platform::no_project() {
            return "";
        }
        // The lead and workers of a swarm each have a folder. They belong together.
        let swarm = self.cwd.parent().and_then(|dir| dir.file_name());
        if swarm.is_some_and(|name| name.to_string_lossy().starts_with("swarm-")) {
            return "Swarm";
        }
        self.cwd
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    pub(super) fn agent(&self) -> &'static str {
        match self.sel {
            Selection::Remote(_) => "Devin Local",
            Selection::Cloud(_) => "Devin Cloud",
            Selection::Aicore(_) => "aicore",
            Selection::Draft(_) => "Draft",
        }
    }

    fn facets(&self) -> [&str; 4] {
        let space =
            self.cwd
                .to_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(if self.space.is_empty() {
                    "No space"
                } else {
                    &self.space
                });
        [
            self.status.label(),
            space,
            self.pull_request.as_deref().unwrap_or("Unknown"),
            self.agent(),
        ]
    }
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Board {
    list: bool,
    oldest_first: bool,
    hide_space: bool,
    filters: [Option<String>; 4],
}

impl Board {
    pub(super) fn isolate(&mut self, status: Status) {
        self.filters[0] = Some(status.label().to_owned());
        self.list = true;
    }

    pub(super) fn clear_filters(&mut self) {
        self.filters = Default::default();
    }

    pub(super) fn has_filters(&self) -> bool {
        self.filters.iter().any(Option::is_some)
    }

    fn includes(&self, e: &Entry) -> bool {
        self.filters
            .iter()
            .zip(e.facets())
            .all(|(filter, value)| filter.as_deref().is_none_or(|selected| selected == value))
    }

    fn toolbar(&mut self, ui: &mut Ui, area: Rect, search: &mut String, focus: &mut bool) -> f32 {
        let start = area.min + vec2(16., 10.);
        let views = [(false, Icon::PanelLeft, "Board", "Group sessions by status"),
            (true, Icon::FileText, "List", "Show sessions in a list")];
        let layout = rect(start, 156., 30.);
        if let Some(list) = icon_tabs(ui, layout, Align::Min, &views, self.list, "session_layout") {
            self.list = list;
        }
        let display = rect(pos2(area.right() - 104., start.y), 88., 28.);
        let sort = dropdown(ui, display, "Display", false, false);
        motion::menu_stay_open(&sort, 185., |ui| {
            ui.checkbox(&mut self.oldest_first, "Oldest first");
            ui.checkbox(&mut self.hide_space, "Hide space names");
        });
        let available = display.left() - layout.right() - 16.;
        let search_box = if available < 146. {
            rect(start + vec2(0., 38.), area.width() - 32., 28.)
        } else {
            let width = available.min(250.);
            rect(pos2(display.left() - 8. - width, start.y), width, 28.)
        };
        let input = search_with_trailing_space(ui, search_box, search, "Search sessions", 6.);
        if std::mem::take(focus) {
            input.request_focus();
        }
        if (input.has_focus() || input.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
            search.clear();
        }
        search_box.top() - start.y
    }

    fn filter_bar(&mut self, ui: &mut Ui, area: Rect, entries: &[Entry]) {
        let y = area.top() + 58.;
        let mut x = area.left() + 16.;
        let mut options: [BTreeSet<&str>; 4] = Default::default();
        for entry in entries {
            for (values, value) in options.iter_mut().zip(entry.facets()) {
                values.insert(value);
            }
        }
        let labels = [
            ("Status", 76.),
            ("Space", 77.),
            ("Pull request", 107.),
            ("Agent", 74.),
        ];
        let compact = area.width() < 540.;
        if !compact {
            let room = ((area.width() - 540.) / 4.).clamp(0., 80.);
            for (index, (label, width)) in labels.iter().enumerate() {
                let filter = &mut self.filters[index];
                let caption = filter.as_deref().map(|value| {
                    if index == 1 { value.rsplit(['/', '\\']).next().unwrap_or(value) } else { value }
                }).unwrap_or(label);
                let width = if filter.is_some() { *width + room } else { *width };
                let r = rect(pos2(x, y), width, 28.);
                let button = ui.push_id(("filter", index), |ui| dropdown(ui, r, caption, true, filter.is_some())).inner
                    .on_hover_text(format!("{label} · {caption}"));
                motion::menu(&button, 220., |ui| filter_menu(ui, filter, &options[index]));
                x += width + 8.;
            }
        }
        let extra = rect(pos2(x, y), 28., 28.);
        ui.painter().rect_stroke(
            extra,
            14,
            Stroke::new(1., theme::border()),
            StrokeKind::Inside,
        );
        let add = hit(ui, extra, "board_add_filter").on_hover_text("Add filter");
        art::icon_resp(ui, extra.center(), Icon::Plus, 18., theme::fg2(), &add);
        motion::menu(&add, 180., |ui| {
            for (index, (label, _)) in labels.iter().enumerate() {
                ui.menu_button(*label, |ui| {
                    filter_menu(ui, &mut self.filters[index], &options[index])
                });
            }
        });
        if self.has_filters() {
            let clear = rect(pos2(area.right() - 108., y), 92., 28.);
            let button = hit(ui, clear, "clear_filters");
            button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Clear filters"));
            if button.clicked() { self.clear_filters(); }
            ui.painter().text(clear.center(), Align2::CENTER_CENTER, "Clear filters", semi(13.), theme::fg());
        }
        ui.painter().hline(
            area.x_range(),
            area.top() + 95.,
            Stroke::new(1., theme::border()),
        );
    }

    fn column(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        status: Status,
        entries: &[Entry],
    ) -> Option<Entry> {
        let items = entries.iter().filter(|e| e.status == status);
        let count = items.clone().count();
        let y = area.top() + 14.;
        status_header(
            ui,
            pos2(area.left() + 17., y),
            area.width() - 17.,
            status,
            count,
        );
        let c = pos2(area.right() - 20., y);
        let menu = hit(
            ui,
            Rect::from_center_size(c, vec2(24., 24.)),
            status.label(),
        )
        .on_hover_text("Column options");
        art::icon_resp(ui, c, Icon::More, 15., theme::fg2(), &menu);
        motion::menu(&menu, 170., |ui| {
            if ui.button("Show only this status").clicked() {
                self.isolate(status);
            }
        });
        let body = Rect::from_min_max(area.min + vec2(0., 36.), area.max);
        let mut column = child(ui, body, status.label());
        column.spacing_mut().item_spacing.y = 8.;
        let mut open = None;
        ScrollArea::vertical()
            .id_salt(status.label())
            .show(&mut column, |ui| {
                for entry in items {
                    if session_card(ui, entry, self.hide_space) {
                        open = Some(entry.clone());
                    }
                }
            });
        open
    }
}

fn status_header(ui: &Ui, center: Pos2, width: f32, status: Status, count: usize) {
    let icon = if matches!(status, Status::Done | Status::Review) {
        Icon::Check
    } else {
        Icon::Sliders
    };
    let ink = if matches!(icon, Icon::Check) {
        theme::green()
    } else {
        theme::fg2()
    };
    let p = ui.painter();
    snapicon::paint(p, center, icon, 13., ink, 0.);
    let title = centered_label(
        ui,
        center + vec2(15., 0.),
        status.label(),
        semi(13.),
        theme::fg(),
        width - 62.,
    );
    p.text(
        title.right_center() + vec2(4., 0.),
        Align2::LEFT_CENTER,
        count,
        FontId::proportional(13.),
        theme::fg2(),
    );
}

fn filter_menu(ui: &mut Ui, selected: &mut Option<String>, options: &BTreeSet<&str>) {
    ui.selectable_value(selected, None, "All");
    ScrollArea::vertical().max_height(270.).show(ui, |ui| {
        for &option in options {
            if ui
                .selectable_label(selected.as_deref() == Some(option), option)
                .clicked()
            {
                *selected = Some(option.to_owned());
                ui.close();
            }
        }
    });
}

fn dropdown(ui: &mut Ui, r: Rect, label: &str, round: bool, selected: bool) -> Response {
    let p = ui.painter().clone();
    let radius = 7;
    if selected || !round {
        p.rect_filled(r, radius, if selected { theme::primary().gamma_multiply(0.17) } else { theme::tint(12) });
    }
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1., theme::border()),
        StrokeKind::Inside,
    );
    let button = hit(ui, r, label);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let ink = if round && !selected {
        theme::fg2()
    } else {
        theme::fg()
    };
    centered_label(ui, r.left_center() + vec2(10., 0.), label,
        semi(if round { 12. } else { 13. }), ink, r.width() - 32.);
    art::chevron(&p, r.right_center() - vec2(13., 0.), Vec2::Y, ink);
    button
}

fn session_card(ui: &mut Ui, e: &Entry, hide_space: bool) -> bool {
    let space = if hide_space { "" } else { e.space() };
    let height = if space.is_empty() { 64. } else { 82. };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if !ui.is_rect_visible(r) {
        return false;
    }
    let p = ui.painter();
    p.rect_filled(r.translate(vec2(0., 1.)), 8, Color32::from_black_alpha(9));
    p.rect_filled(r, 8, theme::surface());
    p.rect_filled(r, 8, motion::hover_fill(ui.ctx(), &response, 9));
    p.rect_stroke(r, 8, Stroke::new(1., theme::border()), StrokeKind::Inside);
    focus_outline(p, r, 8, &response);
    let mut top = r.min + vec2(12., 9.);
    if !space.is_empty() {
        text_fit(ui, top, space, 12., theme::fg2(), r.width() - 40.);
        top.y += 18.;
    }
    if e.unread {
        p.circle_filled(r.right_top() + vec2(-20., 19.), 3.5, theme::accent());
    }
    let mut title = text::LayoutJob::simple(
        e.title.clone(),
        semi(13.),
        theme::fg(),
        r.width() - if e.unread { 46. } else { 26. },
    );
    title.wrap.max_rows = 1;
    title.sections[0].format.line_height = Some(18.);
    p.galley(top, p.layout_job(title), theme::fg());
    let meta = r.left_bottom() + vec2(20., -19.);
    metadata(ui, e, meta, r.width() - 33., false);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{}\n{}", e.title, e.hint))
        .clicked()
}

impl App {
    pub(super) fn matching_sessions(&self) -> Vec<Entry> {
        let query = self.search.to_lowercase();
        let mut entries = self.entries();
        self.filter_sessions(&mut entries, &query);
        entries
    }

    fn filter_sessions(&self, entries: &mut Vec<Entry>, query: &str) {
        entries.retain(|entry| {
            self.prefs.desktop.board.includes(entry)
                && (query.is_empty()
                    || entry.title.to_lowercase().contains(query)
                    || entry.hint.to_lowercase().contains(query)
                    || entry.space().to_lowercase().contains(query)
                    || (self.selected.as_ref() == Some(&entry.sel)
                        && self.chat.matches_text(query)))
        });
        if self.prefs.desktop.board.oldest_first {
            entries.reverse();
        }
    }

    pub(super) fn open_session_layout(&mut self, list: bool) {
        if self.prefs.desktop.board.list != list {
            self.prefs.desktop.board.list = list;
            self.save_prefs();
        }
        self.goto_view(View::Board);
    }

    pub(super) fn session_board(&mut self, ui: &mut Ui, area: Rect) {
        let previous = self.prefs.desktop.board.clone();
        self.draw_sessions(ui, area);
        if self.prefs.desktop.board != previous {
            self.save_prefs();
        }
    }

    fn draw_sessions(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let mut entries = self.entries();
        let extra = self
            .prefs
            .desktop
            .board
            .toolbar(ui, area, &mut self.search, &mut self.focus_search);
        let area = Rect::from_min_max(area.min + vec2(0., extra), area.max);
        self.prefs.desktop.board.filter_bar(ui, area, &entries);
        let query = self.search.to_lowercase();
        self.filter_sessions(&mut entries, &query);
        let body = Rect::from_min_max(area.min + vec2(16., 112.), area.max - vec2(16., 8.));
        if !body.is_positive() {
            return;
        }
        let mut open = None;
        if entries.is_empty() {
            let label = if self.cloud.loading || self.hub.loading {
                "Loading sessions…"
            } else if !query.is_empty() || self.prefs.desktop.board.has_filters() {
                "No matching sessions"
            } else {
                "No saved sessions"
            };
            ui.painter().text(
                body.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.),
                theme::fg2(),
            );
        } else if self.prefs.desktop.board.list {
            let rows = Rect::from_min_max(area.min + vec2(0., 96.), area.max);
            let mut list = child(ui, rows, "board_list");
            list.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical().show(&mut list, |ui| {
                for status in Status::ALL {
                    let items = entries.iter().filter(|e| e.status == status);
                    let count = items.clone().count();
                    if count == 0 {
                        continue;
                    }
                    let (head, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
                    let fill = if theme::current_id() == theme::ThemeId::DesktopLight {
                        Color32::from_gray(244)
                    } else {
                        theme::tint(8)
                    };
                    ui.painter().rect_filled(head, 0, fill);
                    ui.painter().hline(
                        head.x_range(),
                        head.bottom(),
                        Stroke::new(1., theme::border_subtle()),
                    );
                    status_header(
                        ui,
                        head.left_center() + vec2(24., 0.),
                        head.width() - 24.,
                        status,
                        count,
                    );
                    for entry in items {
                        let active = self.selected.as_ref() == Some(&entry.sel);
                        if list_row(ui, entry, active, self.prefs.desktop.board.hide_space) {
                            open = Some(entry.clone());
                        }
                    }
                }
            });
        } else {
            let statuses: Vec<_> = Status::ALL
                .into_iter()
                .filter(|&s| entries.iter().any(|e| e.status == s))
                .collect();
            let counts: Vec<_> = statuses.iter().map(|s| entries.iter().filter(|e| e.status == *s).count()).collect();
            let widths = column_widths(body.width(), &counts);
            let content_width = widths.iter().sum::<f32>() + 16. * (widths.len() - 1) as f32;
            let mut board = child(ui, body, "columns");
            ScrollArea::horizontal().show(&mut board, |ui| {
                let (columns, _) = ui.allocate_exact_size(
                    vec2(content_width, (body.height() - 8.).max(1.)),
                    Sense::hover(),
                );
                let mut left = columns.left();
                for (status, width) in statuses.into_iter().zip(widths) {
                    let column = rect(
                        pos2(left, columns.top()),
                        width,
                        columns.height(),
                    );
                    left += width + 16.;
                    if let Some(entry) = self
                        .prefs
                        .desktop
                        .board
                        .column(ui, column, status, &entries)
                    {
                        open = Some(entry);
                    }
                }
            });
        }
        if let Some(entry) = open {
            self.open_entry(entry);
        }
    }
}

/// Keep sparse groups readable and allocate surplus space by activity, with diminishing returns.
pub(super) fn column_widths(available: f32, counts: &[usize]) -> Vec<f32> {
    let weights: Vec<_> = counts.iter().map(|&n| (n as f32).sqrt().clamp(1., 4.)).collect();
    let total: f32 = weights.iter().sum();
    let spare = (available + 16. - counts.len() as f32 * 272.).max(0.);
    weights.into_iter().map(|w| 256. + spare * w / total).collect()
}

#[test]
fn board_uses_free_space_for_busy_groups() {
    let widths = column_widths(1584., &[1, 61]);
    assert!(widths[0] >= 256. && widths[1] > 2. * widths[0]);
    assert!((widths.iter().sum::<f32>() + 16. - 1584.).abs() < 0.01);
    assert_eq!(column_widths(360., &[1, 2]), vec![256., 256.]);
}

fn list_row(ui: &mut Ui, entry: &Entry, active: bool, hide_space: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    if !ui.is_rect_visible(r) {
        return false;
    }
    selection_fill(ui, r, &response, active);
    let p = ui.painter();
    p.hline(
        r.x_range(),
        r.bottom() - 1.,
        Stroke::new(1., theme::border_subtle()),
    );
    let start = r.left_center() + vec2(16., 0.);
    let meta = r.right_center() - vec2(141., 0.);
    let mut end = meta.x - 15.;
    if let Some(status) = entry.pr_badge() {
        snapicon::paint(
            p,
            meta - vec2(20., 0.),
            Icon::GitPr,
            11.,
            pr_color(status),
            0.,
        );
        end -= 20.;
    }
    let title = centered_label(
        ui,
        start,
        &entry.title,
        semi(13.),
        theme::fg(),
        end - start.x,
    );
    if !hide_space && end - title.right() > 52. {
        centered_label(
            ui,
            title.right_center() + vec2(6., 0.),
            entry.space(),
            FontId::proportional(12.),
            theme::fg2(),
            end - title.right() - 6.,
        );
    }
    snapicon::paint(p, meta, entry.source_icon(), 12., theme::fg2(), 0.);
    paint_label(
        ui,
        r.right_center() - vec2(38., 0.),
        &entry.detail(),
        FontId::proportional(12.),
        theme::fg2(),
        90.,
        Align2::RIGHT_CENTER,
    );
    if entry.unread {
        p.circle_filled(r.right_center() - vec2(24., 0.), 3.5, theme::accent());
    }
    response
        .on_hover_text(&entry.title)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

impl Entry {
    fn source_icon(&self) -> Icon {
        match self.sel {
            Selection::Cloud(_) => Icon::Cloud,
            Selection::Remote(_) => Icon::Terminal,
            Selection::Draft(_) => Icon::Edit,
            Selection::Aicore(_) => Icon::Bot,
        }
    }

    pub(super) fn pr_badge(&self) -> Option<&str> {
        self.pull_request
            .as_deref()
            .filter(|&status| status != "No PR" && self.status != Status::Running)
    }

    pub(super) fn detail(&self) -> String {
        let elapsed = chrono::Utc::now().timestamp().saturating_sub(self.stamp);
        match self.status {
            Status::Running => "Working...".into(),
            Status::Review if self.pull_request.as_deref() == Some("Open") => "PR is ready".into(),
            Status::Review => "In review".into(),
            _ if (60..3600).contains(&elapsed) => format!("{}m ago", elapsed / 60),
            _ if (3600..86400).contains(&elapsed) => format!("{}h ago", elapsed / 3600),
            _ => self.when.clone(),
        }
    }
}

fn metadata(ui: &Ui, entry: &Entry, at: Pos2, width: f32, sidebar: bool) {
    let ink = if sidebar && entry.status == Status::Review {
        theme::green()
    } else {
        theme::fg2()
    };
    let pr = entry.pr_badge();
    let width = width - if pr.is_some() { 26. } else { 0. };
    snapicon::paint(ui.painter(), at, entry.source_icon(), 12., theme::fg2(), 0.);
    let text = centered_label(
        ui,
        at + vec2(11., 0.),
        &entry.detail(),
        FontId::proportional(12.),
        ink,
        width - 12.,
    );
    if let Some(status) = pr {
        let center = text.right_center();
        ui.painter()
            .circle_filled(center + vec2(7., 0.), 1.7, theme::fg2());
        snapicon::paint(
            ui.painter(),
            center + vec2(19., 0.),
            Icon::GitPr,
            11.,
            pr_color(status),
            0.,
        );
    }
}

fn pr_color(status: &str) -> Color32 {
    match status {
        "Open" => theme::green(),
        "Merged" => Color32::from_rgb(157, 113, 241),
        "Closed" => theme::red(),
        _ => theme::fg2(),
    }
}

const SIDEBAR_PREVIEW_LIMIT: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SidebarAction {
    Open,
    TogglePin,
    ToggleDone,
    CopyLink,
    Properties,
    Delete,
    /// A new session in the project of this one.
    NewHere,
}

struct SidebarGroup<'a> {
    icon: Icon,
    name: &'a str,
    rows: Vec<&'a Entry>,
}

fn group_sidebar_entries(entries: &[Entry]) -> Vec<SidebarGroup<'_>> {
    let mut folders: Vec<(&str, Vec<&Entry>)> = Vec::new();
    let mut folder_pos: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut pinned = Vec::new();
    let mut recent = Vec::new();
    let mut done = Vec::new();
    for entry in entries {
        let project = entry.space();
        if entry.pinned {
            pinned.push(entry);
        } else if !project.is_empty() {
            let key = project.to_ascii_lowercase();
            let idx = *folder_pos.entry(key).or_insert_with(|| {
                let i = folders.len();
                folders.push((project, Vec::new()));
                i
            });
            folders[idx].1.push(entry);
        } else if entry.done {
            done.push(entry);
        } else {
            recent.push(entry);
        }
    }
    let mut groups = Vec::new();
    if !pinned.is_empty() {
        groups.push(SidebarGroup {
            icon: Icon::Pin,
            name: "Pinned",
            rows: pinned,
        });
    }
    for (name, rows) in folders {
        groups.push(SidebarGroup {
            icon: Icon::Folder,
            name,
            rows,
        });
    }
    if !recent.is_empty() {
        groups.push(SidebarGroup {
            icon: Icon::Clock,
            name: "Recent",
            rows: recent,
        });
    }
    if !done.is_empty() {
        groups.push(SidebarGroup {
            icon: Icon::CircleCheck,
            name: "Done",
            rows: done,
        });
    }
    groups
}

fn sidebar_row(ui: &mut Ui, entry: &Entry, active: bool) -> Option<SidebarAction> {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::click());
    if !ui.is_rect_visible(r) {
        return None;
    }
    let row_hovered = response.hovered() || ui.rect_contains_pointer(r);
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("row_actions"), row_hovered, 0.14);
    let is_draft = matches!(entry.sel, Selection::Draft(_));
    selection_fill(ui, r, &response, active);
    let pr = entry.pr_badge();
    let has_status = entry.status == Status::Running
        || entry.unread
        || pr.is_some()
        || entry.status == Status::Review
        || entry.done
        || entry.status == Status::Draft;
    let action_slots = if is_draft { 1. } else { 2. };
    let right_pad = (if has_status { 26_f32 } else { 10_f32 }).max(hover_t * (action_slots * 22. + 8.));
    let text_x = r.min.x + 32.;
    let width = (r.right() - text_x - right_pad).max(10.);
    let color = if active || row_hovered {
        theme::fg()
    } else if entry.done {
        theme::sub()
    } else {
        theme::fg2().lerp_to_gamma(theme::fg(), 0.55)
    };
    centered_label(
        ui,
        pos2(text_x, r.center().y),
        &entry.title,
        FontId::proportional(13.),
        color,
        width,
    );
    if hover_t < 0.8 {
        let indicator = pos2(r.right() - 14., r.center().y);
        if entry.status == Status::Running {
            Spinner::new()
                .size(12.)
                .color(theme::fg2())
                .paint_at(ui, Rect::from_center_size(indicator, vec2(12., 12.)));
        } else if entry.unread {
            ui.painter().circle_filled(indicator, 3.2, theme::accent());
        } else if let Some(status) = pr {
            snapicon::paint(ui.painter(), indicator, Icon::GitPr, 12., pr_color(status), 0.);
        } else if entry.status == Status::Review {
            ui.painter().circle_filled(indicator, 2.8, theme::green());
        } else if entry.done {
            snapicon::paint(
                ui.painter(),
                indicator,
                Icon::CircleCheck,
                11.5,
                theme::sub(),
                0.,
            );
        } else if entry.status == Status::Draft {
            snapicon::paint(ui.painter(), indicator, Icon::Edit, 11., theme::sub(), 0.);
        }
    }
    let mut action = None;
    if hover_t > 0.05 {
        let mut bx = r.right() - 4. - 20.;
        let done_r = Rect::from_min_size(pos2(bx, r.center().y - 10.), vec2(20., 20.));
        let done_tip = if entry.done { "Reopen" } else { "Mark done" };
        let done_btn = ui
            .interact(done_r, response.id.with("done"), Sense::click())
            .on_hover_text(done_tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(done_r, 5, motion::hover_fill(ui.ctx(), &done_btn, 18));
        snapicon::paint(
            ui.painter(),
            done_r.center(),
            Icon::CircleCheck,
            12.,
            (if entry.done { theme::green() } else { theme::fg2() }).gamma_multiply(hover_t),
            0.,
        );
        if done_btn.clicked() {
            action = Some(SidebarAction::ToggleDone);
        }
        if !is_draft {
            bx -= 22.;
            let pin_r = Rect::from_min_size(pos2(bx, r.center().y - 10.), vec2(20., 20.));
            let pin_tip = if entry.pinned { "Unpin" } else { "Pin" };
            let pin_btn = ui
                .interact(pin_r, response.id.with("pin"), Sense::click())
                .on_hover_text(pin_tip)
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(pin_r, 5, motion::hover_fill(ui.ctx(), &pin_btn, 18));
            snapicon::paint(
                ui.painter(),
                pin_r.center(),
                Icon::Pin,
                11.5,
                (if entry.pinned { theme::primary() } else { theme::fg2() })
                    .gamma_multiply(hover_t),
                0.,
            );
            if pin_btn.clicked() {
                action = Some(SidebarAction::TogglePin);
            }
        }
    }
    let detail = entry.detail();
    let tip = if entry.hint.is_empty() {
        format!("{}\n{} · {}", entry.title, entry.agent(), detail)
    } else {
        format!(
            "{}\n{} · {}\n{}",
            entry.title,
            entry.agent(),
            detail,
            entry.hint
        )
    };
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    response.context_menu(|ui| {
        if ui.button("Open").clicked() {
            action = Some(SidebarAction::Open);
            ui.close();
        }
        if !is_draft {
            let pin_label = if entry.pinned { "Unpin" } else { "Pin" };
            if ui.button(pin_label).clicked() {
                action = Some(SidebarAction::TogglePin);
                ui.close();
            }
        }
        let done_label = if entry.done { "Reopen" } else { "Mark done" };
        if ui.button(done_label).clicked() {
            action = Some(SidebarAction::ToggleDone);
            ui.close();
        }
        if !is_draft {
            let copy_label = if matches!(entry.sel, Selection::Cloud(_)) {
                "Copy session link"
            } else {
                "Copy session ID"
            };
            if ui.button(copy_label).clicked() {
                action = Some(SidebarAction::CopyLink);
                ui.close();
            }
        }
        if ui.button("Properties").clicked() {
            action = Some(SidebarAction::Properties);
            ui.close();
        }
        ui.separator();
        let del_label = if matches!(entry.sel, Selection::Cloud(_)) {
            "Archive"
        } else {
            "Delete"
        };
        if ui.button(del_label).clicked() {
            action = Some(SidebarAction::Delete);
            ui.close();
        }
    });
    if action.is_none() && response.clicked() {
        action = Some(SidebarAction::Open);
    }
    action
}

/// The plus of a project. It turns under the pointer, sinks in when pressed, and a click sends it
/// once around with a ring that spreads and fades.
fn new_session_mark(ui: &Ui, center: Pos2, plus: &Response, clicked: Id, row_hovered: bool) {
    let motion = crate::appearance::motion_scale();
    let hover = motion::hover(ui.ctx(), plus);
    let age = ui.data(|data| data.get_temp::<f64>(clicked)).map_or(1., |at| {
        if motion <= 0. { 1. } else { ((ui.input(|i| i.time) - at) as f32 / (0.55 * motion)).clamp(0., 1.) }
    });
    let spin = 1. - (1. - age).powi(3);
    let p = ui.painter();
    if hover > 0. {
        let tile = Rect::from_center_size(center, Vec2::splat(18. + 4. * hover));
        p.rect_filled(tile, 6, theme::tint(28).gamma_multiply(hover));
    }
    if age < 1. {
        let ring = Stroke::new(1.5, theme::accent().gamma_multiply(1. - age));
        p.circle_stroke(center, 6. + 11. * spin, ring);
        ui.ctx().request_repaint();
    }
    let ink = if plus.hovered() || age < 1. {
        theme::fg()
    } else if row_hovered {
        theme::fg2()
    } else {
        theme::sub()
    };
    let arm = 4.6 * (1. + 0.15 * hover) * if plus.hovered() && ui.input(|i| i.pointer.down) { 0.75 } else { 1. };
    let (sin, cos) = ((hover + spin * 2.) * std::f32::consts::FRAC_PI_2).sin_cos();
    for (x, y) in [(cos, sin), (-sin, cos)] {
        let tip = vec2(x, y) * arm;
        p.line_segment([center - tip, center + tip], Stroke::new(1.5, ink));
    }
}

impl App {
    pub(super) fn session_groups(
        &mut self,
        ui: &mut Ui,
        entries: &[Entry],
    ) -> Option<(Entry, SidebarAction)> {
        let searching = !self.search.trim().is_empty();
        let mut open = None;
        for group in group_sidebar_entries(entries) {
            let active_idx = group
                .rows
                .iter()
                .position(|entry| self.selected.as_ref() == Some(&entry.sel));
            let has_active = active_idx.is_some();
            let has_running = group.rows.iter().any(|entry| entry.status == Status::Running);
            let has_unread = group.rows.iter().any(|entry| entry.unread);
            let id = Id::unique((
                "session_group",
                group.icon == Icon::Folder,
                group.name.to_ascii_lowercase(),
            ));
            let (head, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
            let default_collapsed = group.icon != Icon::Pin && !has_active;
            let clicked = response.clicked();
            let collapsed = if searching {
                false
            } else {
                ui.data_mut(|data| {
                    let mut collapsed = data.get_temp::<bool>(id).unwrap_or(default_collapsed);
                    if clicked {
                        collapsed = !collapsed;
                        data.insert_temp(id, collapsed);
                    }
                    collapsed
                })
            };
            selection_fill(ui, head, &response, has_active && collapsed);
            let center = head.left_center() + vec2(15., 0.);
            let icon_color = if !collapsed || has_active || response.hovered() {
                theme::fg()
            } else {
                theme::fg2()
            };
            let chevron = chat::chevron_dir(ui, &response, !collapsed);
            if response.hovered() || response.has_focus() {
                art::chevron(ui.painter(), center, chevron, icon_color);
            } else {
                snapicon::paint(ui.painter(), center, group.icon, 14., icon_color, 0.);
            }
            let count_text = group.rows.len().to_string();
            let count_font = FontId::proportional(11.5);
            let count_w = text_width(ui, &count_text, count_font.clone());
            // The newest session with a folder says where the project is.
            let place = if group.icon == Icon::Folder && group.name != "Swarm" {
                group.rows.iter().find(|entry| !entry.cwd.as_os_str().is_empty())
            } else {
                None
            };
            let count_right = head.right() - if place.is_some() { 32. } else { 10. };
            if let Some(entry) = place {
                let center = pos2(head.right() - 15., head.center().y);
                let area = Rect::from_center_size(center, vec2(24., 24.));
                let plus = ui
                    .interact(area, id.with("new"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(format!("New session in {}", group.name));
                plus.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, format!("New session in {}", group.name))
                });
                if plus.clicked() {
                    let now = ui.input(|i| i.time);
                    ui.data_mut(|data| data.insert_temp(id.with("new_at"), now));
                    open = Some(((*entry).clone(), SidebarAction::NewHere));
                }
                new_session_mark(ui, center, &plus, id.with("new_at"), response.hovered());
            }
            ui.painter().text(
                pos2(count_right, head.center().y),
                Align2::RIGHT_CENTER,
                &count_text,
                count_font,
                theme::sub(),
            );
            let mut title_right = count_right - count_w - 8.;
            if collapsed && (has_running || has_unread) {
                let badge = pos2(title_right - 5., head.center().y);
                if has_running {
                    Spinner::new()
                        .size(10.)
                        .color(theme::fg2())
                        .paint_at(ui, Rect::from_center_size(badge, vec2(10., 10.)));
                } else {
                    ui.painter().circle_filled(badge, 3., theme::accent());
                }
                title_right -= 16.;
            }
            let title_x = head.left() + 32.;
            centered_label(
                ui,
                pos2(title_x, head.center().y),
                group.name,
                if !collapsed || has_active {
                    semi(13.)
                } else {
                    FontId::proportional(13.)
                },
                icon_color,
                (title_right - title_x).max(10.),
            );
            let session_label = if group.rows.len() == 1 {
                "1 session".to_owned()
            } else {
                format!("{} sessions", group.rows.len())
            };
            let _ = response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{}\n{session_label}", group.name));
            let open_t = ui.ctx().animate_bool_with_time_and_easing(
                id.with("open_anim"),
                !collapsed,
                motion::OPEN,
                crate::ui::emath::easing::cubic_out,
            );
            if open_t > 0.01 {
                let expand_id = id.with("show_all");
                let default_all = active_idx.is_some_and(|idx| idx >= SIDEBAR_PREVIEW_LIMIT);
                let show_all = searching
                    || ui.data(|data| data.get_temp::<bool>(expand_id).unwrap_or(default_all));
                let limit = if show_all {
                    group.rows.len()
                } else {
                    SIDEBAR_PREVIEW_LIMIT.min(group.rows.len())
                };
                let has_more = !searching && group.rows.len() > SIDEBAR_PREVIEW_LIMIT;
                let gap = ui.spacing().item_spacing.y;
                let rows_h = limit as f32 * 29.
                    + limit.saturating_sub(1) as f32 * gap
                    + if has_more { gap + 26. } else { 0. };
                let visible_h = if open_t >= 0.999 {
                    rows_h
                } else {
                    rows_h * open_t
                };
                let width = ui.available_width();
                let (slot, _) = ui.allocate_exact_size(vec2(width, visible_h), Sense::hover());
                let clip = ui.clip_rect().intersect(slot);
                let inner_rect = Rect::from_min_size(
                    pos2(slot.left(), slot.top() - (1. - open_t) * 6.),
                    vec2(width, rows_h),
                );
                let mut list_ui =
                    ui.new_child(UiBuilder::new().id_salt(id.with("rows")).max_rect(inner_rect));
                list_ui.set_clip_rect(clip);
                list_ui.multiply_opacity(open_t);
                for entry in &group.rows[..limit] {
                    if let Some(action) = sidebar_row(
                        &mut list_ui,
                        entry,
                        self.selected.as_ref() == Some(&entry.sel),
                    ) && !collapsed
                    {
                        open = Some(((*entry).clone(), action));
                    }
                }
                if has_more {
                    let (more_r, more_resp) =
                        list_ui.allocate_exact_size(vec2(list_ui.available_width(), 26.), Sense::click());
                    selection_fill(&list_ui, more_r, &more_resp, false);
                    let remaining = group.rows.len() - SIDEBAR_PREVIEW_LIMIT;
                    let label = if show_all { "Show less" } else { "Show more" };
                    let tip = if show_all {
                        "Show fewer sessions".to_owned()
                    } else {
                        format!("Show {remaining} more")
                    };
                    centered_label(
                        &list_ui,
                        pos2(more_r.min.x + 32., more_r.center().y),
                        label,
                        FontId::proportional(12.5),
                        if more_resp.hovered() {
                            theme::fg2()
                        } else {
                            theme::sub()
                        },
                        more_r.width() - 40.,
                    );
                    let more_clicked = more_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(tip)
                        .clicked();
                    if !collapsed && more_clicked
                    {
                        list_ui.data_mut(|data| data.insert_temp(expand_id, !show_all));
                    }
                }
            }
            ui.add_space(4.);
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, cwd: &str, space: &str, pinned: bool, done: bool) -> Entry {
        Entry {
            pinned,
            sel: Selection::Remote(id.into()),
            title: id.into(),
            when: String::new(),
            hint: String::new(),
            stamp: 0,
            cwd: PathBuf::from(cwd),
            done,
            status: if done { Status::Done } else { Status::Recent },
            pull_request: None,
            space: space.into(),
            unread: false,
        }
    }

    #[test]
    fn groups_sessions_by_project_and_keeps_done_inside_project() {
        let entries = vec![
            entry("a", "/work/Revin", "", false, false),
            entry("b", "/work/Project Startup", "", false, false),
            entry("c", "/work/revin", "", false, true),
            entry("d", "", "Project Startup", false, false),
            entry("e", "", "", false, false),
            entry("f", "", "", false, true),
            entry("g", "/work/Revin", "", true, false),
        ];
        let groups = group_sidebar_entries(&entries);
        let summary: Vec<(&str, Vec<&str>)> = groups
            .iter()
            .map(|g| (g.name, g.rows.iter().map(|e| e.title.as_str()).collect()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Pinned", vec!["g"]),
                ("Revin", vec!["a", "c"]),
                ("Project Startup", vec!["b", "d"]),
                ("Recent", vec!["e"]),
                ("Done", vec!["f"]),
            ]
        );
    }
}
