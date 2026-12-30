//! The Sessions page: cards or rows by day or by project. What needs the user always comes first.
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
            Self::Review => "Needs you",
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

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
enum Grouping {
    #[default]
    Day,
    Project,
}

impl Grouping {
    fn usual(&self) -> bool {
        *self == Self::Day
    }
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Board {
    list: bool,
    oldest_first: bool,
    hide_space: bool,
    #[serde(skip_serializing_if = "Grouping::usual")]
    grouping: Grouping,
    filters: [Option<String>; 4],
}

const EDGE: f32 = 24.;
const GAP: f32 = 12.;
const CARD: f32 = 126.;
/// The names of the filters behind the Filter button. The status has its own row.
const FACETS: [&str; 4] = ["Status", "Project", "Pull request", "Agent"];

impl Board {
    pub(super) fn clear_filters(&mut self) {
        self.filters = Default::default();
    }

    pub(super) fn has_filters(&self) -> bool {
        self.filters.iter().any(Option::is_some)
    }

    fn includes(&self, e: &Entry) -> bool {
        self.fits(e, 0)
    }

    /// Whether an entry passes the filters from `first` on.
    fn fits(&self, e: &Entry, first: usize) -> bool {
        let pairs = self.filters.iter().zip(e.facets()).skip(first);
        pairs.into_iter().all(|(filter, value)| filter.as_deref().is_none_or(|selected| selected == value))
    }

    /// Title, search and the buttons at the right. Returns where the next row starts.
    fn header(&mut self, ui: &mut Ui, area: Rect, all: &[Entry], search: &mut String, focus: &mut bool) -> f32 {
        let y = area.top() + 34.;
        let mut right = area.right() - EDGE;
        let mut slot = |width: f32| {
            let r = rect(pos2(right - width, y - 15.), width, 30.);
            right -= width + 8.;
            r
        };
        let more = slot(30.);
        let button = hit(ui, more, "session_display").on_hover_text("Display");
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Display"));
        art::icon_resp(ui, more.center(), Icon::Sliders, 15., theme::fg2(), &button);
        motion::menu_stay_open(&button, 190., |ui| {
            ui.selectable_value(&mut self.grouping, Grouping::Day, "Group by day");
            ui.selectable_value(&mut self.grouping, Grouping::Project, "Group by project");
            ui.separator();
            ui.checkbox(&mut self.oldest_first, "Oldest first");
            ui.checkbox(&mut self.hide_space, "Hide project names");
        });
        let views = [
            (false, Icon::PanelLeft, "", "Cards"),
            (true, Icon::FileText, "", "Rows"),
        ];
        if let Some(list) = icon_tabs(ui, slot(66.), Align::Max, &views, self.list, "session_layout") {
            self.list = list;
        }
        self.filter_button(ui, slot(92.), all);

        let title = centered_label(ui, pos2(area.left() + EDGE, y), "Sessions", semi(23.), theme::fg(), (right - area.left() - EDGE).clamp(1., 140.));
        let projects: BTreeSet<String> = all.iter().map(|e| e.space().to_lowercase()).filter(|name| !name.is_empty()).collect();
        let about = format!("{} in {}", count_label(all.len() as u64, "session", "sessions"), count_label(projects.len() as u64, "project", "projects"));
        let left = title.right() + 12.;
        let room = right - left;
        let about_w = text_width(ui, &about, FontId::proportional(12.5));
        let beside = room >= 190.;
        if room - about_w > 230. || (!beside && room > about_w) {
            centered_label(ui, pos2(left, y + 2.), &about, FontId::proportional(12.5), theme::sub(), about_w + 4.);
        }
        let (field, bottom) = if beside {
            let width = (room - about_w - 24.).clamp(180., 300.).min(room);
            (rect(pos2(right - width, y - 15.), width, 30.), y + 28.)
        } else {
            (rect(pos2(area.left() + EDGE, y + 26.), area.width() - 2. * EDGE, 30.), y + 68.)
        };
        let input = search_with_trailing_space(ui, field, search, "Search sessions", 6.);
        if std::mem::take(focus) {
            input.request_focus();
        }
        if (input.has_focus() || input.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
            search.clear();
        }
        bottom
    }

    fn filter_button(&mut self, ui: &mut Ui, r: Rect, all: &[Entry]) {
        let active = self.filters.iter().skip(1).flatten().count();
        let label = if active == 0 { "Filter".to_owned() } else { format!("Filter · {active}") };
        let on = active > 0;
        let button = hit(ui, r, "session_filter");
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let line = if on { theme::primary() } else { theme::border() };
        ui.painter().rect_stroke(r, 8, Stroke::new(1., line), StrokeKind::Inside);
        let ink = if on { theme::fg() } else { theme::fg2() };
        centered_label(ui, r.left_center() + vec2(11., 0.), &label, semi(12.5), ink, r.width() - 30.);
        art::chevron(ui.painter(), r.right_center() - vec2(13., 0.), Vec2::Y, ink);
        let mut options: [BTreeSet<&str>; 4] = Default::default();
        for entry in all {
            for (values, value) in options.iter_mut().zip(entry.facets()) {
                values.insert(value);
            }
        }
        motion::menu(&button, 200., |ui| {
            for index in 1..FACETS.len() {
                let name = match &self.filters[index] {
                    Some(value) => format!("{}: {}", FACETS[index], value.rsplit(['/', '\\']).next().unwrap_or(value)),
                    None => FACETS[index].to_owned(),
                };
                ui.menu_button(name, |ui| filter_menu(ui, &mut self.filters[index], &options[index]));
            }
            if on {
                ui.separator();
                if ui.button("Clear filters").clicked() {
                    self.filters.iter_mut().skip(1).for_each(|filter| *filter = None);
                    ui.close();
                }
            }
        });
    }

    /// One chip for each status that has sessions.
    fn chips(&mut self, ui: &mut Ui, area: Rect, top: f32, all: &[Entry]) {
        let rows: Vec<&Entry> = all.iter().filter(|e| self.fits(e, 1)).collect();
        let mut x = area.left() + EDGE;
        let kinds = [Status::Review, Status::Running, Status::Recent, Status::Draft, Status::Done];
        for status in std::iter::once(None).chain(kinds.map(Some)) {
            let count = rows.iter().filter(|e| status.is_none_or(|status| e.status == status)).count();
            let on = self.filters[0].as_deref() == status.map(Status::label);
            if count == 0 && status.is_some() && !on {
                continue;
            }
            let name = status.map_or("All", Status::label);
            let font = if on { semi(12.5) } else { FontId::proportional(12.5) };
            let number = count.to_string();
            let name_w = text_width(ui, name, font.clone());
            let dot = if status.is_some() { 13. } else { 0. };
            let width = 24. + dot + name_w + 7. + text_width(ui, &number, FontId::proportional(12.));
            if x + width > area.right() - EDGE {
                break;
            }
            let r = rect(pos2(x, top), width, 28.);
            let resp = ui.interact(r, ui.scope_id().with(("status_chip", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}, {number}")));
            let p = ui.painter();
            p.rect_filled(r, 14, if on { theme::primary().gamma_multiply(0.2) } else { theme::tint(8) });
            p.rect_filled(r, 14, motion::hover_fill(ui.ctx(), &resp, 12));
            focus_outline(p, r, 14, &resp);
            if let Some(status) = status {
                p.circle_filled(r.left_center() + vec2(15., 0.), 3.5, status.color());
            }
            let ink = if on { theme::fg() } else { theme::fg2() };
            centered_label(ui, r.left_center() + vec2(12. + dot, 0.), name, font, ink, name_w + 4.);
            centered_label(ui, r.left_center() + vec2(19. + dot + name_w, 0.), &number, FontId::proportional(12.), theme::sub(), 40.);
            if resp.clicked() {
                self.filters[0] = status.filter(|_| !on).map(|status| status.label().to_owned());
            }
            x += width + 6.;
        }
    }
}

impl Status {
    fn color(self) -> Color32 {
        match self {
            Self::Running => theme::primary(),
            Self::Review => theme::amber(),
            Self::Done => theme::green(),
            Self::Draft => Color32::from_rgb(157, 113, 241),
            Self::Recent => theme::sub(),
        }
    }
}

/// What needs the user, what works and what is pinned.
const NOW: &str = "Now";

/// What a section is called, and its sessions.
struct Section<'a> {
    name: String,
    rows: Vec<&'a Entry>,
}

fn day_name(stamp: i64, today: chrono::NaiveDate) -> &'static str {
    let day = chrono::DateTime::from_timestamp(stamp, 0).map(|time| time.with_timezone(&Local).date_naive());
    match day.map(|day| (today - day).num_days()) {
        Some(..=0) => "Today",
        Some(1) => "Yesterday",
        Some(2..=6) => "This week",
        Some(7..=30) => "This month",
        _ => "Earlier",
    }
}

fn sections(entries: &[Entry], grouping: Grouping, today: chrono::NaiveDate) -> Vec<Section<'_>> {
    let mut out: Vec<Section> = Vec::new();
    for entry in entries {
        let name = match entry.status {
            Status::Review | Status::Running => NOW,
            _ if entry.pinned => NOW,
            Status::Draft => Status::Draft.label(),
            _ if grouping == Grouping::Day => day_name(entry.stamp, today),
            _ if entry.space().is_empty() => "No project",
            _ => entry.space(),
        };
        match out.iter_mut().find(|section| section.name.eq_ignore_ascii_case(name)) {
            Some(section) => section.rows.push(entry),
            None => out.push(Section { name: name.to_owned(), rows: vec![entry] }),
        }
    }
    // The others keep the order in which their first session came.
    out.sort_by_key(|section| section.name != NOW);
    if let Some(now) = out.first_mut().filter(|section| section.name == NOW) {
        now.rows.sort_by_key(|entry| match entry.status {
            Status::Review => 0,
            Status::Running => 1,
            _ => 2,
        });
    }
    out
}

fn section_head(ui: &mut Ui, section: &Section, top: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), top + 28.), Sense::hover());
    let y = r.bottom() - 16.;
    let ink = if section.name == NOW { theme::fg() } else { theme::fg2() };
    let name = centered_label(ui, pos2(r.left(), y), &section.name, semi(12.5), ink, r.width() - 60.);
    let count = section.rows.len().to_string();
    let count = centered_label(ui, pos2(name.right() + 7., y), &count, FontId::proportional(12.), theme::sub(), 40.);
    ui.painter().hline((count.right() + 12.)..=r.right(), y, Stroke::new(1., theme::border_subtle()));
}

/// Every project keeps its color.
pub(super) fn project_color(name: &str) -> Color32 {
    const INKS: [[u8; 3]; 8] = [
        [94, 140, 246], [232, 120, 88], [82, 178, 124], [196, 118, 226], [226, 168, 62], [70, 176, 196], [232, 104, 146],
        [138, 148, 168],
    ];
    if name.is_empty() {
        return theme::sub();
    }
    let hash = name.to_lowercase().bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    let [r, g, b] = INKS[(hash >> 16) as usize % INKS.len()];
    Color32::from_rgb(r, g, b)
}

/// The project as a tile with its first letter, or the kind of agent when there is no project.
fn project_tile(ui: &Ui, r: Rect, entry: &Entry) {
    let name = entry.space();
    let ink = project_color(name);
    ui.painter().rect_filled(r, 7, ink.gamma_multiply(if theme::is_light() { 0.16 } else { 0.22 }));
    match name.chars().find(|c| c.is_alphanumeric()) {
        Some(letter) => {
            let letter = letter.to_uppercase().to_string();
            ui.painter().text(r.center(), Align2::CENTER_CENTER, letter, semi(r.height() * 0.5), ink);
        }
        None => snapicon::paint(ui.painter(), r.center(), entry.source_icon(), r.height() * 0.52, ink, 0.),
    }
}

/// How a session stands, as one small mark.
fn state_mark(ui: &Ui, at: Pos2, entry: &Entry) {
    if entry.status == Status::Running {
        Spinner::new().size(12.).color(theme::primary()).paint_at(ui, Rect::from_center_size(at, Vec2::splat(12.)));
    } else if entry.status == Status::Review {
        ui.painter().circle_filled(at, 4., Status::Review.color());
    } else if entry.unread {
        ui.painter().circle_filled(at, 3.5, theme::accent());
    } else if entry.done || entry.status == Status::Done {
        snapicon::paint(ui.painter(), at, Icon::CircleCheck, 13., theme::green(), 0.);
    } else if entry.pinned {
        snapicon::paint(ui.painter(), at, Icon::Pin, 12., theme::sub(), 0.);
    }
}

/// Pin and Done, in place of the mark while the pointer is there.
fn quick_actions(ui: &mut Ui, right: Pos2, entry: &Entry, id: Id) -> Option<SidebarAction> {
    let mut picked = None;
    let done = if entry.done { "Reopen" } else { "Mark done" };
    let pin = if entry.pinned { "Unpin" } else { "Pin" };
    let mut center = right;
    for (icon, tip, on, action) in [
        (Icon::CircleCheck, done, entry.done, SidebarAction::ToggleDone),
        (Icon::Pin, pin, entry.pinned, SidebarAction::TogglePin),
    ] {
        if action == SidebarAction::TogglePin && matches!(entry.sel, Selection::Draft(_)) {
            continue;
        }
        let r = Rect::from_center_size(center, Vec2::splat(24.));
        let resp = ui.interact(r, id.with(tip), Sense::click()).on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(r, 6, motion::hover_fill(ui.ctx(), &resp, 20));
        art::icon_resp(ui, center, icon, 13., if on { theme::primary() } else { theme::fg2() }, &resp);
        if resp.clicked() {
            picked = Some(action);
        }
        center.x -= 25.;
    }
    picked
}

fn session_card(ui: &mut Ui, r: Rect, e: &Entry, active: bool, hide_space: bool) -> Option<SidebarAction> {
    if !ui.is_rect_visible(r) {
        return None;
    }
    let id = ui.scope_id().with(("session_card", &e.hint, &e.title, e.stamp, e.sel.clone()));
    let response = ui.interact(r, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &e.title));
    let over = ui.rect_contains_pointer(r);
    let lift = ui.ctx().animate_bool_with_time(id.with("lift"), over, 0.14);
    let faded = e.done && !over;
    let p = ui.painter().clone();
    let card = r.translate(vec2(0., -1.5 * lift));
    p.rect_filled(card.translate(vec2(0., 1. + 3. * lift)), 12, Color32::from_black_alpha((10. + 26. * lift) as u8));
    p.rect_filled(card, 12, theme::surface());
    p.rect_filled(card, 12, theme::tint(10).gamma_multiply(lift));
    let edge = match e.status {
        _ if active => theme::primary(),
        Status::Review => Status::Review.color().gamma_multiply(0.7),
        Status::Running => theme::primary().gamma_multiply(0.55),
        _ => theme::border(),
    };
    p.rect_stroke(card, 12, Stroke::new(1., edge), StrokeKind::Inside);
    focus_outline(&p, card, 12, &response);

    let tile = rect(card.min + vec2(14., 13.), 26., 26.);
    project_tile(ui, tile, e);
    let place = match e.space() {
        name if hide_space || name.is_empty() => e.agent(),
        name => name,
    };
    centered_label(ui, pos2(tile.right() + 9., tile.center().y), place, FontId::proportional(12.), theme::fg2(), card.width() - 112.);
    let corner = pos2(card.right() - 22., tile.center().y);
    let mut action = None;
    if over {
        action = quick_actions(ui, corner, e, id);
    } else {
        state_mark(ui, corner, e);
    }
    let ink = if faded { theme::fg2() } else { theme::fg() };
    let mut title = text::LayoutJob::simple(e.title.clone(), semi(13.5), ink, card.width() - 28.);
    title.wrap.max_rows = 2;
    title.sections[0].format.line_height = Some(19.);
    p.galley(pos2(card.left() + 14., tile.bottom() + 9.), p.layout_job(title), ink);
    let y = card.bottom() - 17.;
    snapicon::paint(&p, pos2(card.left() + 20., y), e.source_icon(), 12., theme::sub(), 0.);
    let when = centered_label(ui, pos2(card.left() + 32., y), &e.detail(), FontId::proportional(12.), theme::sub(), card.width() - 110.);
    if let Some(status) = e.pr_badge() {
        snapicon::paint(&p, pos2(when.right() + 15., y), Icon::GitPr, 11.5, pr_color(status), 0.);
        centered_label(ui, pos2(when.right() + 25., y), status, FontId::proportional(12.), pr_color(status), 60.);
    }
    finish_row(response, e, action)
}

/// Opens on a click, and has the same menu as the sidebar.
fn finish_row(response: Response, entry: &Entry, mut action: Option<SidebarAction>) -> Option<SidebarAction> {
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if entry.hint.is_empty() { entry.title.clone() } else { format!("{}\n{}", entry.title, entry.hint) });
    entry_menu(&response, entry, &mut action);
    if action.is_none() && response.clicked() {
        action = Some(SidebarAction::Open);
    }
    action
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

    pub(super) fn session_action(&mut self, entry: Entry, action: SidebarAction) {
        match action {
            SidebarAction::Open => self.open_entry(entry),
            SidebarAction::TogglePin => self.toggle_pin(entry.sel),
            SidebarAction::ToggleDone => self.toggle_done(entry.sel),
            SidebarAction::CopyLink => self.copy_entry_ref(&entry.sel),
            SidebarAction::Properties => {
                self.open_entry(entry);
                self.desktop.properties = true;
            }
            SidebarAction::Delete => self.delete_session(entry.sel),
            SidebarAction::NewHere => self.new_session_in(entry.cwd),
        }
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
        let all = self.entries();
        let board = &mut self.prefs.desktop.board;
        let top = board.header(ui, area, &all, &mut self.search, &mut self.focus_search);
        board.chips(ui, area, top, &all);
        let query = self.search.to_lowercase();
        let mut entries = all;
        self.filter_sessions(&mut entries, &query);
        let body = Rect::from_min_max(pos2(area.left() + EDGE, top + 42.), pos2(area.right() - EDGE + 10., area.bottom()));
        if !body.is_positive() {
            return;
        }
        if entries.is_empty() {
            let label = if self.cloud.loading || self.hub.loading {
                "Loading sessions…"
            } else if !query.is_empty() || self.prefs.desktop.board.has_filters() {
                "No matching sessions"
            } else {
                "No saved sessions"
            };
            let center = body.center();
            let width = body.width().min(290.);
            if body.height() > 170. {
                art::switchyard(ui, Rect::from_center_size(center - vec2(0., 56.), vec2(width, 52.)), "empty_sessions");
            }
            ui.painter().text(center, Align2::CENTER_CENTER, label, semi(17.), theme::fg());
            if !self.cloud.loading && !self.hub.loading && body.height() > 120. {
                let filtered = !query.is_empty() || self.prefs.desktop.board.has_filters();
                let button = Rect::from_center_size(center + vec2(0., 41.), vec2(152., 36.));
                if ui.place(button, Button::new(if filtered { "Clear filters" } else { "New session" })).clicked() {
                    if filtered {
                        self.search.clear();
                        self.prefs.desktop.board.clear_filters();
                    } else {
                        self.open_new();
                        self.goto_view(View::Sessions);
                    }
                }
            }
            return;
        }
        let picked = page(ui, body, &entries, &self.prefs.desktop.board, self.selected.as_ref());
        if let Some((entry, action)) = picked {
            self.session_action(entry, action);
        }
    }
}

fn page(ui: &mut Ui, body: Rect, entries: &[Entry], board: &Board, selected: Option<&Selection>) -> Option<(Entry, SidebarAction)> {
    let Board { list, hide_space, grouping, .. } = *board;
    let mut picked = None;
    let mut inner = child(ui, body, if list { "session_rows" } else { "session_cards" });
    inner.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::vertical().id_salt("sessions_page").show(&mut inner, |ui| {
        let width = body.width() - 10.;
        ui.set_width(width);
        for (index, section) in sections(entries, grouping, Local::now().date_naive()).iter().enumerate() {
            section_head(ui, section, if index == 0 { 0. } else { 14. });
            let columns = if list { 1 } else { grid_columns(width) };
            let cell = (width - GAP * (columns - 1) as f32) / columns as f32;
            let (height, gap) = if list { (40., 2.) } else { (CARD, GAP) };
            for row in section.rows.chunks(columns) {
                let (line, _) = ui.allocate_exact_size(vec2(width, height + gap), Sense::hover());
                for (at, entry) in row.iter().enumerate() {
                    let r = rect(line.min + vec2(at as f32 * (cell + GAP), 0.), cell, height);
                    let active = selected == Some(&entry.sel);
                    let action = if list {
                        list_row(ui, r, entry, active, hide_space)
                    } else {
                        session_card(ui, r, entry, active, hide_space)
                    };
                    if let Some(action) = action {
                        picked = Some(((*entry).clone(), action));
                    }
                }
            }
        }
        ui.add_space(16.);
    });
    picked
}

/// As many cards as fit without getting narrow, and never so many that they look lost.
fn grid_columns(width: f32) -> usize {
    (((width + GAP) / (260. + GAP)) as usize).clamp(1, 6)
}

fn list_row(ui: &mut Ui, r: Rect, entry: &Entry, active: bool, hide_space: bool) -> Option<SidebarAction> {
    if !ui.is_rect_visible(r) {
        return None;
    }
    let id = ui.scope_id().with(("session_row", &entry.hint, &entry.title, entry.stamp, entry.sel.clone()));
    let response = ui.interact(r, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &entry.title));
    selection_fill(ui, r, &response, active);
    let over = ui.rect_contains_pointer(r);
    let y = r.center().y;
    project_tile(ui, Rect::from_center_size(pos2(r.left() + 22., y), Vec2::splat(22.)), entry);
    let corner = pos2(r.right() - 20., y);
    let mut action = None;
    if over {
        action = quick_actions(ui, corner, entry, id);
    } else {
        state_mark(ui, corner, entry);
    }
    let small = FontId::proportional(12.);
    let mut right = r.right() - 60.;
    paint_label(ui, pos2(right, y), &entry.detail(), small.clone(), theme::sub(), 90., Align2::RIGHT_CENTER);
    right -= 104.;
    snapicon::paint(ui.painter(), pos2(right, y), entry.source_icon(), 12., theme::sub(), 0.);
    if let Some(status) = entry.pr_badge() {
        right -= 22.;
        snapicon::paint(ui.painter(), pos2(right, y), Icon::GitPr, 11.5, pr_color(status), 0.);
    }
    let start = r.left() + 44.;
    let ink = if entry.done && !over { theme::fg2() } else { theme::fg() };
    let title = centered_label(ui, pos2(start, y), &entry.title, semi(13.), ink, (right - start - 14.).max(10.));
    let left = right - title.right() - 24.;
    if !hide_space && left > 60. {
        centered_label(ui, pos2(title.right() + 10., y), entry.space(), small, theme::sub(), left);
    }
    finish_row(response, entry, action)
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
    entry_menu(&response, entry, &mut action);
    if action.is_none() && response.clicked() {
        action = Some(SidebarAction::Open);
    }
    action
}

fn entry_menu(response: &Response, entry: &Entry, action: &mut Option<SidebarAction>) {
    let is_draft = matches!(entry.sel, Selection::Draft(_));
    response.context_menu(|ui| {
        if ui.button("Open").clicked() {
            *action = Some(SidebarAction::Open);
            ui.close();
        }
        if !is_draft {
            let pin_label = if entry.pinned { "Unpin" } else { "Pin" };
            if ui.button(pin_label).clicked() {
                *action = Some(SidebarAction::TogglePin);
                ui.close();
            }
        }
        let done_label = if entry.done { "Reopen" } else { "Mark done" };
        if ui.button(done_label).clicked() {
            *action = Some(SidebarAction::ToggleDone);
            ui.close();
        }
        if !is_draft {
            let copy_label = if matches!(entry.sel, Selection::Cloud(_)) {
                "Copy session link"
            } else {
                "Copy session ID"
            };
            if ui.button(copy_label).clicked() {
                *action = Some(SidebarAction::CopyLink);
                ui.close();
            }
        }
        if ui.button("Properties").clicked() {
            *action = Some(SidebarAction::Properties);
            ui.close();
        }
        ui.separator();
        let del_label = if matches!(entry.sel, Selection::Cloud(_)) {
            "Archive"
        } else {
            "Delete"
        };
        if ui.button(del_label).clicked() {
            *action = Some(SidebarAction::Delete);
            ui.close();
        }
    });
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
    fn what_needs_the_user_comes_before_the_days() {
        let now = Local::now();
        let ago = |days: i64| (now - chrono::Duration::days(days)).timestamp();
        let mut entries: Vec<Entry> = [0, 0, 1, 3, 90, 0, 40].iter().enumerate().map(|(i, days)| {
            Entry { stamp: ago(*days), ..entry(&i.to_string(), if i % 2 == 0 { "/w/a" } else { "/w/B" }, "", i == 6, false) }
        }).collect();
        entries[5].status = Status::Review;
        let names = |grouping| {
            let all = sections(&entries, grouping, now.date_naive());
            all.iter().map(|s| format!("{} {}", s.name, s.rows.len())).collect::<Vec<_>>()
        };
        assert_eq!(names(Grouping::Day), ["Now 2", "Today 2", "Yesterday 1", "This week 1", "Earlier 1"]);
        assert_eq!(names(Grouping::Project), ["Now 2", "a 3", "B 2"]);
    }

    /// Draws the page as cards and as rows into SVG files.
    #[test]
    #[ignore = "writes preview images"]
    fn board_preview() {
        let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
        let titles = ["Fix the checkout total when a coupon is removed twice in a row", "Add dark mode", "Review the parser", "Greeting",
            "Draw a login page", "Update the logo", "Run the tests again", "Explore the project structure", "Write release notes", "Clean up the cart"];
        let places = ["/w/Shop", "/w/Revin", "/w/Atlas", "", "/w/Shop", "/w/Revin", "/w/Notes", "/w/Atlas", "/w/Revin", "/w/Shop"];
        let entries: Vec<Entry> = titles.iter().zip(places).enumerate().map(|(i, (title, place))| {
            let mut e = entry(&i.to_string(), place, "", i == 4, i == 7);
            e.title = (*title).into();
            e.stamp = chrono::Utc::now().timestamp() - [600, 60, 1800, 7200, 9000, 20_000, 90_000, 100_000, 300_000, 9_000_000][i];
            e.when = "3 days ago".into();
            match i {
                0 => (e.status, e.pull_request) = (Status::Review, Some("Open".into())),
                1 => e.status = Status::Running,
                5 => (e.sel, e.pull_request) = (Selection::Cloud("c".into()), Some("Merged".into())),
                6 => e.unread = true,
                _ => {}
            }
            e
        }).collect();
        for (name, id, width, board) in [
            ("board_cards", theme::ThemeId::DesktopDark, 1160., Board::default()),
            ("board_light", theme::ThemeId::DesktopLight, 1160., Board { grouping: Grouping::Project, ..Default::default() }),
            ("board_rows", theme::ThemeId::DesktopDark, 1160., Board { list: true, filters: [None, Some("/w/Shop".into()), None, None], ..Default::default() }),
            ("board_narrow", theme::ThemeId::DesktopDark, 520., Board::default()),
        ] {
            theme::set(id);
            let ctx = Context::default();
            ctx.set_fonts(crate::font_definitions());
            let area = rect(Pos2::ZERO, width, 760.);
            let input = || RawInput { screen_rect: Some(area), events: vec![Event::PointerMoved(pos2(360., 330.))], ..Default::default() };
            let mut board = board;
            let mut draw = |ui: &mut Ui| {
                let top = board.header(ui, area, &entries, &mut String::new(), &mut false);
                board.chips(ui, area, top, &entries);
                let body = Rect::from_min_max(pos2(EDGE, top + 42.), pos2(width - EDGE + 10., 760.));
                page(ui, body, &entries, &board, Some(&entries[3].sel));
            };
            ctx.run_ui(input(), &mut draw).textures_delta.clear();
            let mut scene = ctx.run_ui(RawInput { time: Some(3.), ..input() }, &mut draw);
            scene.textures_delta.clear();
            let mut art = String::new();
            scene.shapes.iter().for_each(|clipped| chat::turns::svg(&clipped.shape, &mut art));
            let back = chat::turns::hex(theme::bg());
            let art = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='760'><rect width='{width}' height='760' fill='{back}'/>{art}</svg>");
            fs::write(folder.join(format!("{name}.svg")), art).unwrap();
        }
    }

    #[test]
    fn cards_use_the_width_there_is() {
        assert_eq!([200., 531., 532., 1100., 9000.].map(grid_columns), [1, 1, 2, 4, 6]);
        assert_eq!(project_color("Revin"), project_color("revin"));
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
