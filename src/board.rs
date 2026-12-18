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
    const ALL: [Self; 5] = [
        Self::Running,
        Self::Review,
        Self::Done,
        Self::Draft,
        Self::Recent,
    ];

    pub fn from_cloud(status: &str) -> Self {
        match status.to_ascii_lowercase().as_str() {
            "running" | "working" => Self::Running,
            "waiting_for_review" => Self::Review,
            "finished" | "done" => Self::Done,
            _ => Self::Recent,
        }
    }

    fn label(self) -> &'static str {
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
    fn space(&self) -> &str {
        if !self.space.is_empty() {
            return &self.space;
        }
        self.cwd
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    fn agent(&self) -> &'static str {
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
        let p = ui.painter().clone();
        let start = area.min + vec2(16., 10.);
        p.rect_filled(rect(start, 105., 28.), 8, theme::tint(16));
        for (list, label, offset, width) in [(false, "Board", 2., 57.), (true, "List", 59., 44.)] {
            let r = rect(start + vec2(offset, 2.), width, 24.);
            let selected = self.list == list;
            if selected {
                p.rect_filled(r, 5, theme::surface());
            }
            if hit(ui, r, label).clicked() {
                self.list = list;
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                semi(13.),
                if selected { theme::fg() } else { theme::fg2() },
            );
        }
        let display = rect(pos2(area.right() - 104., start.y), 88., 28.);
        let sort = dropdown(ui, display, "Display", false, false);
        motion::menu_stay_open(&sort, 185., |ui| {
            ui.checkbox(&mut self.oldest_first, "Oldest first");
            ui.checkbox(&mut self.hide_space, "Hide space names");
        });
        let available = display.left() - start.x - 121.;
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
        let compact = area.width() < 530.;
        if !compact {
            for (index, (label, width)) in labels.iter().enumerate() {
                let r = rect(pos2(x, y), *width, 28.);
                let filter = &mut self.filters[index];
                let button = dropdown(ui, r, label, true, filter.is_some());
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
        let clear = rect(pos2(area.right() - 108., y), 92., 28.);
        if hit(ui, clear, "clear_filters").clicked() {
            self.clear_filters();
        }
        ui.painter().text(
            clear.center(),
            Align2::CENTER_CENTER,
            "Clear filters",
            semi(13.),
            theme::fg2(),
        );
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
                self.filters[0] = Some(status.label().to_owned());
                self.list = true;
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
    let radius = if round { 14 } else { 6 };
    if selected || !round {
        p.rect_filled(r, radius, theme::tint(if selected { 24 } else { 12 }));
    }
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1., theme::border()),
        StrokeKind::Inside,
    );
    let button = hit(ui, r, label);
    let ink = if round && !selected {
        theme::fg2()
    } else {
        theme::fg()
    };
    p.text(
        r.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        label,
        semi(if round { 12. } else { 13. }),
        ink,
    );
    art::chevron(&p, r.right_center() - vec2(18., 0.), Vec2::Y, ink);
    button
}

fn session_card(ui: &mut Ui, e: &Entry, hide_space: bool) -> bool {
    let space = if hide_space { "" } else { e.space() };
    let height = if matches!(e.status, Status::Running) {
        100.
    } else {
        102.
    };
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
    let mut top = r.min + vec2(13., 11.);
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
    title.wrap.max_rows = 2;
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
            let count = statuses.len() as f32;
            let width = ((body.width() + 16.) / count - 16.).max(195.);
            let mut board = child(ui, body, "columns");
            ScrollArea::horizontal().show(&mut board, |ui| {
                let (columns, _) = ui.allocate_exact_size(
                    vec2((width + 16.) * count - 16., (body.height() - 8.).max(1.)),
                    Sense::hover(),
                );
                for (index, status) in statuses.into_iter().enumerate() {
                    let column = rect(
                        columns.min + vec2(index as f32 * (width + 16.), 0.),
                        width,
                        columns.height(),
                    );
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

    fn pr_badge(&self) -> Option<&str> {
        self.pull_request
            .as_deref()
            .filter(|&status| status != "No PR" && self.status != Status::Running)
    }

    fn detail(&self) -> String {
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

fn sidebar_row(ui: &mut Ui, entry: &Entry, active: bool, indent: f32) -> bool {
    let height = if entry.pr_badge().is_some() { 46. } else { 44. };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if !ui.is_rect_visible(r) {
        return false;
    }
    selection_fill(ui, r, &response, active);
    let start = r.min + vec2(33. + indent, 13.);
    let width = r.right() - start.x - if entry.unread { 24. } else { 8. };
    ui.painter()
        .circle_filled(start - vec2(17., 0.), 1.5, theme::fg2());
    centered_label(
        ui,
        start,
        &entry.title,
        FontId::proportional(13.),
        theme::fg(),
        width,
    );
    if entry.unread {
        ui.painter()
            .circle_filled(pos2(r.right() - 11., start.y), 3., theme::accent());
    }
    metadata(ui, entry, start + vec2(6., height - 24.), width, true);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{}\n{}", entry.title, entry.hint))
        .clicked()
}

impl App {
    fn desktop_session_groups(&self, ui: &mut Ui, entries: &[Entry]) -> Option<Entry> {
        // Use the resolved order from matching_sessions within each group.
        let mut folders: Vec<(&str, Vec<&Entry>)> = Vec::new();
        let mut folder_pos: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        let mut pinned = Vec::new();
        let mut recent = Vec::new();
        let mut done = Vec::new();
        for entry in entries {
            let project = if !entry.space.is_empty() {
                Some(entry.space.as_str())
            } else {
                entry
                    .cwd
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| !n.is_empty())
            };
            if entry.pinned {
                pinned.push(entry);
            } else if entry.done {
                done.push(entry);
            } else if let Some(name) = project {
                let idx = *folder_pos.entry(name).or_insert_with(|| {
                    let i = folders.len();
                    folders.push((name, Vec::new()));
                    i
                });
                folders[idx].1.push(entry);
            } else {
                recent.push(entry);
            }
        }
        let folders = folders
            .into_iter()
            .map(|(name, rows)| (Icon::Folder, name, rows));
        let pinned = std::iter::once((Icon::Pin, "Pinned", pinned));
        let sections = [
            (Icon::Clock, "Recent", recent),
            (Icon::CircleCheck, "Done", done),
        ];
        let mut open = None;
        for (icon, name, rows) in pinned.chain(folders).chain(sections) {
            if rows.is_empty() {
                continue;
            }
            let id = ui
                .scope_id()
                .with(("session_group", icon == Icon::Folder, name));
            let (head, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
            let collapsed = ui.data_mut(|data| {
                let mut collapsed = data.get_temp::<bool>(id).unwrap_or(false);
                if response.clicked() {
                    collapsed = !collapsed;
                    data.insert_temp(id, collapsed);
                }
                collapsed
            });
            selection_fill(ui, head, &response, false);
            let center = head.left_center() + vec2(17., 0.);
            if response.hovered() || response.has_focus() {
                art::chevron(
                    ui.painter(),
                    center,
                    if collapsed { Vec2::X } else { Vec2::Y },
                    theme::fg2(),
                );
            } else {
                snapicon::paint(ui.painter(), center, icon, 13., theme::fg2(), 0.);
            }
            let title = centered_label(
                ui,
                center + vec2(13., 0.),
                name,
                FontId::proportional(13.),
                theme::fg2(),
                head.width() - 72.,
            );
            ui.painter().text(
                title.right_center() + vec2(6., 0.),
                Align2::LEFT_CENTER,
                rows.len(),
                FontId::proportional(12.),
                theme::sub(),
            );
            if !collapsed {
                let indent = if icon == Icon::Folder { 10. } else { 0. };
                for entry in rows {
                    if sidebar_row(ui, entry, self.selected.as_ref() == Some(&entry.sel), indent) {
                        open = Some(entry.clone());
                    }
                }
            }
        }
        open
    }

    pub(super) fn session_groups(&self, ui: &mut Ui, entries: &[Entry]) -> Option<Entry> {
        if self.desktop_shell() {
            return self.desktop_session_groups(ui, entries);
        }
        let mut open = None;
        let mut groups = std::collections::BTreeMap::new();
        for entry in entries {
            let group =
                entry
                    .pull_request
                    .as_deref()
                    .unwrap_or(if entry.done { "Done" } else { "Recent" });
            let order = ["Open", "No PR", "Merged", "Closed", "Recent", "Done"]
                .iter()
                .position(|&g| g == group);
            groups
                .entry((order, group))
                .or_insert_with(Vec::new)
                .push(entry);
        }
        for ((_, group), rows) in groups {
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
            snapicon::paint(
                ui.painter(),
                head.left_center() + vec2(16., 0.),
                Icon::GitPr,
                12.,
                pr_color(group),
                0.,
            );
            ui.painter().text(
                head.left_center() + vec2(33., 0.),
                Align2::LEFT_CENTER,
                group,
                FontId::proportional(12.),
                theme::fg2(),
            );
            let mut spaces = std::collections::BTreeMap::new();
            for entry in rows {
                spaces
                    .entry(entry.space.as_str())
                    .or_insert_with(Vec::new)
                    .push(entry);
            }
            for (space, items) in spaces {
                let nested = !space.is_empty() && items.len() > 1;
                if nested {
                    let (r, button) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                    let id = ui.scope_id().with(("collapsed", group, space));
                    let collapsed = ui.data_mut(|data| {
                        let state =
                            data.get_temp::<bool>(id).unwrap_or_default() ^ button.clicked();
                        data.insert_temp(id, state);
                        state
                    });
                    selection_fill(ui, r, &button, false);
                    let start = r.min + vec2(33., 13.);
                    art::chevron(
                        ui.painter(),
                        start - vec2(17., 0.),
                        if collapsed { Vec2::X } else { Vec2::Y },
                        theme::fg2(),
                    );
                    centered_label(
                        ui,
                        start,
                        space,
                        FontId::proportional(13.),
                        theme::fg(),
                        r.width() - 45.,
                    );
                    snapicon::paint(
                        ui.painter(),
                        start + vec2(6., 20.),
                        Icon::Folder,
                        11.,
                        theme::fg2(),
                        0.,
                    );
                    ui.painter().text(
                        start + vec2(16., 20.),
                        Align2::LEFT_CENTER,
                        format!("{} sessions", items.len()),
                        FontId::proportional(12.),
                        theme::fg2(),
                    );
                    if collapsed {
                        continue;
                    }
                }
                for entry in items {
                    let active = self.selected.as_ref() == Some(&entry.sel);
                    if sidebar_row(ui, entry, active, if nested { 24. } else { 0. }) {
                        open = Some(entry.clone());
                    }
                }
            }
            ui.add_space(8.);
        }
        open
    }
}
