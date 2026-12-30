//! The tray below the prompt of a chat: its folder, its worktree and the files that changed.
use super::*;
use crate::agent::{Chat, ChatItem};
use harness::tray_button;
use snapicon::Icon;
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
};

pub(super) const TRAY_H: f32 = 40.;
/// Agents often change many files in a row.
const LOOK_EVERY: f64 = 2.5;
const MOST_ROWS: usize = 300;

/// Git at work on a worktree. It gives the folder to open next.
pub struct Moving(Receiver<Result<Option<PathBuf>, String>>);

/// One file in the panel.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// As it is shown, from the top of the project.
    name: String,
    path: PathBuf,
    /// A letter as Git writes it, or nothing when only the chat knows the file.
    status: String,
    counts: Option<(usize, usize)>,
}

enum Act {
    Diff(String),
    Open(PathBuf),
    Folder(PathBuf),
    All,
    Refresh,
}

enum Tree {
    Open(PathBuf),
    New(String),
    Remove(PathBuf, String),
}

/// The files that the agent of this chat edited, the latest first.
fn edited(chat: &Chat, folder: &Path) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for item in &chat.items {
        let ChatItem::Tool(tool) = item else { continue };
        let Some(file) = tool.file.as_ref().filter(|file| file.counts.is_some() || matches!(tool.kind.as_str(), "edit" | "delete" | "move")) else { continue };
        if matches!(tool.status.as_str(), "failed" | "cancelled") {
            continue;
        }
        let path = folder.join(&file.path);
        let known = out.iter().position(|row| row.path == path).map(|at| out.remove(at));
        let sum = match (known.and_then(|row| row.counts), file.counts) {
            (Some(a), Some(b)) => Some((a.0 + b.0, a.1 + b.1)),
            (a, b) => a.or(b),
        };
        let name = path.strip_prefix(folder).unwrap_or(&path).display().to_string().replace('\\', "/");
        out.push(Row { name, path, status: String::new(), counts: sum });
    }
    out.reverse();
    out
}

fn total(rows: &[Row]) -> (usize, usize) {
    rows.iter().filter_map(|row| row.counts).fold((0, 0), |sum, counts| (sum.0 + counts.0, sum.1 + counts.1))
}

/// Rows in their folders, both in the order of their names.
fn by_folder(mut rows: Vec<Row>) -> Vec<(String, Vec<Row>)> {
    let place = |row: &Row| row.name.trim_end_matches('/').rsplit_once('/').map_or(String::new(), |(folder, _)| folder.to_owned());
    rows.sort_by_cached_key(|row| (place(row), row.name.to_lowercase()));
    let mut out: Vec<(String, Vec<Row>)> = Vec::new();
    for row in rows {
        let folder = place(&row);
        match out.last_mut() {
            Some((last, list)) if *last == folder => list.push(row),
            _ => out.push((folder, vec![row])),
        }
    }
    out
}

/// "+12 −4", from its right end. Returns where it starts.
fn paint_counts(ui: &Ui, right: Pos2, (added, removed): (usize, usize), size: f32) -> f32 {
    let mut x = right.x;
    for (text, ink) in [(format!("−{removed}"), theme::red()), (format!("+{added}"), theme::green())] {
        let r = ui.painter().text(pos2(x, right.y), Align2::RIGHT_CENTER, text, FontId::proportional(size), ink);
        x = r.left() - 6.;
    }
    x
}

fn file_row(ui: &mut Ui, row: &Row, order: usize, act: &mut Option<Act>) {
    let key = ui.scope_id().with(("file", &row.path));
    let t = motion::appear_after(ui.ctx(), key, order.min(14) as f32 * 0.018, 0.22);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let shown = ui.opacity();
    ui.multiply_opacity(t);
    let resp = ui.interact(r, key, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let near = ui.rect_contains_pointer(r);
    ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &resp, 14));
    focus_outline(ui.painter(), r, 8, &resp);
    let left = r.left_center() + vec2(18. + (1. - t) * -8., 0.);
    let folder = row.name.ends_with('/');
    let name = row.name.trim_end_matches('/').rsplit('/').next().unwrap_or(&row.name);
    if folder { fileicon::paint_folder(ui, left, 16., name, false) } else { fileicon::paint_file(ui, left, 16., &row.name) }
    let mut end = r.right() - 10.;
    let (letter, ink, about) = match row.status.as_str() {
        "" => ("", theme::sub(), "Edited in this chat"),
        "??" | "A" | "AM" => ("New", theme::green(), "New file"),
        status if status.contains('D') => ("Deleted", theme::red(), "Deleted"),
        status if status.contains('U') || status == "AA" => ("Conflict", theme::amber(), "Has a merge conflict"),
        status if status.starts_with('R') => ("Renamed", theme::fg2(), "Renamed"),
        _ => ("", theme::sub(), "Changed"),
    };
    if near && !row.status.contains('D') {
        let open = Rect::from_center_size(pos2(end - 12., r.center().y), Vec2::splat(26.));
        let button = hit(ui, open, &format!("open {}", row.name)).on_hover_text("Open in the editor");
        art::icon_resp(ui, open.center(), Icon::ExternalLink, 12.5, theme::fg2(), &button);
        if button.clicked() {
            *act = Some(if folder { Act::Folder(row.path.clone()) } else { Act::Open(row.path.clone()) });
        }
        end = open.left() - 4.;
    }
    if let Some(counts) = row.counts {
        end = paint_counts(ui, pos2(end, r.center().y), counts, 12.) - 4.;
    }
    if !letter.is_empty() {
        let width = text_width(ui, letter, FontId::proportional(11.)) + 14.;
        let chip = rect(pos2(end - width, r.center().y - 9.), width, 18.);
        ui.painter().rect_filled(chip, 9, ink.gamma_multiply(0.14));
        ui.painter().text(chip.center(), Align2::CENTER_CENTER, letter, FontId::proportional(11.), ink);
        end = chip.left() - 6.;
    }
    centered_label(ui, left + vec2(16., 0.), name, FontId::proportional(13.), theme::fg(), end - left.x - 20.);
    ui.set_opacity(shown);
    let resp = resp.on_hover_text(format!("{}\n{about}", row.name));
    if resp.clicked() && act.is_none() {
        *act = Some(match (folder, row.status.is_empty()) {
            (true, _) => Act::Folder(row.path.clone()),
            (_, true) => Act::Open(row.path.clone()),
            _ => Act::Diff(row.name.clone()),
        });
    }
}

fn header(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    centered_label(ui, r.left_center() + vec2(8., 1.), text, FontId::proportional(11.5), theme::sub(), r.width() - 12.);
}

impl App {
    /// Starts at another place. A session cannot move, so an open one stays and a new one starts there.
    pub(super) fn work_in(&mut self, dir: PathBuf) {
        if self.chatting && dir != self.folder {
            self.open_new();
        }
        self.set_folder(dir);
    }

    /// Whether the chat works in files on this computer.
    pub(super) fn has_work_tray(&self) -> bool {
        folders::local(&self.chat)
    }

    /// Looks at the changes again after the agent did something.
    fn follow_changes(&mut self, ctx: &Context) {
        if self.git.folder != self.folder {
            return self.git.refresh(self.ctx.clone(), &self.folder);
        }
        let done = self.chat.items.iter().filter(|item| matches!(item, ChatItem::Tool(tool) if tool.status == "completed")).count();
        let now = ctx.input(|input| input.time);
        let id = Id::unique("work_looked");
        let new = (self.chat.tab_id, done);
        let (seen, at) = ctx.data(|data| data.get_temp::<((u64, usize), f64)>(id)).unwrap_or((new, now));
        if seen == new {
            return ctx.data_mut(|data| data.insert_temp(id, (seen, at)));
        }
        if now - at < LOOK_EVERY {
            return ctx.request_repaint_after(std::time::Duration::from_secs_f64(LOOK_EVERY));
        }
        ctx.data_mut(|data| data.insert_temp(id, (new, now)));
        self.git.refresh_changes(self.ctx.clone());
    }

    pub(super) fn work_tray(&mut self, ui: &mut Ui, composer: Rect) {
        self.follow_changes(ui.ctx());
        let outer = Rect::from_min_max(composer.min - vec2(6., 6.), composer.max + vec2(6., TRAY_H));
        let radius = Composer::new(composer.width(), false).radius + 6;
        art::shell(ui.painter(), outer, radius);
        let t = motion::appear(ui.ctx(), Id::unique(("work_tray", self.chat.tab_id)), 0.24);
        let mut tray = ui.new_child(UiBuilder::new().id_salt("work_tray").max_rect(outer));
        tray.multiply_opacity(t);
        let ui = &mut tray;
        let y = composer.bottom() + TRAY_H * 0.5 - 1.;
        let end = self.files_button(ui, pos2(composer.right() - 4., y), composer.width() > 460.);
        let mut x = composer.left() + 4. - (1. - t) * 10.;

        let more = self.more_folders();
        let tip = more.iter().fold(self.folder.display().to_string(), |tip, dir| format!("{tip}\n+ {}", dir.display()));
        if let Some(button) = tray_button(ui, &mut x, end, y, Icon::Folder, &folders::label(&self.folder, more.len()), true, &tip) {
            let action = model_picker::show_folder_menu(&button, &self.folder, &more, &self.prefs.recent_folders);
            self.apply_folder_action(action);
        }
        if self.git.info.is_repo && self.git.folder == self.folder {
            let busy = self.desktop.moving.is_some();
            let label = if busy { "Working…" } else { &self.git.info.branch };
            let label = label.to_owned();
            if let Some(button) = tray_button(ui, &mut x, end, y, Icon::GitBranch, &label, true, "Branch and worktrees") {
                self.tree_menu(&button);
            }
        }
    }

    // ---- worktrees

    fn tree_menu(&mut self, button: &Response) {
        let info = &self.git.info;
        let key = Id::unique("new_worktree");
        let mut act = None;
        motion::menu_stay_open(button, 360., |ui| {
            header(ui, "Worktrees of this project");
            ScrollArea::vertical().id_salt("trees").max_height(240.).show(ui, |ui| {
                for (i, (path, branch)) in info.worktrees.iter().enumerate() {
                    let current = *path == info.root;
                    let (r, resp) = hover_row(ui, 42.);
                    if current {
                        ui.painter().rect_filled(r, 8, theme::tint(14));
                    }
                    let ink = if current { theme::primary() } else { theme::fg2() };
                    snapicon::paint_resp(ui, r.left_center() + vec2(18., 0.), Icon::GitBranch, 14., ink, &resp);
                    let room = r.width() - 80.;
                    let font = if current { semi(13.) } else { FontId::proportional(13.) };
                    centered_label(ui, r.left_center() + vec2(36., -8.), branch, font, theme::fg(), room);
                    let place = if i == 0 { "The project folder".to_owned() } else { model_picker::short_path(path) };
                    centered_label(ui, r.left_center() + vec2(36., 9.), &place, FontId::proportional(11.5), theme::sub(), room);
                    let side = Rect::from_center_size(r.right_center() - vec2(18., 0.), Vec2::splat(26.));
                    if current {
                        snapicon::paint(ui.painter(), side.center(), Icon::Check, 12.5, theme::primary(), 0.);
                    } else if i > 0 {
                        let gone = hit(ui, side, &format!("remove {branch}")).on_hover_text("Remove this worktree. Its branch stays");
                        art::icon_resp(ui, side.center(), Icon::Trash, 12.5, theme::sub(), &gone);
                        if gone.clicked() {
                            act = Some(Tree::Remove(path.clone(), branch.clone()));
                            ui.close();
                        }
                    }
                    if resp.on_hover_text(path.display().to_string()).clicked() && !current && act.is_none() {
                        act = Some(Tree::Open(path.clone()));
                        ui.close();
                    }
                }
            });
            ui.add_space(4.);
            ui.separator();
            header(ui, "New worktree from the last commit");
            let mut name = ui.data(|data| data.get_temp::<String>(key)).unwrap_or_default();
            ui.horizontal(|ui| {
                let width = ui.available_width() - 82.;
                let field = ui.add(TextEdit::singleline(&mut name).id_salt("tree_name").hint_text("Branch name, such as fix-login").desired_width(width));
                let enter = field.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                let make = Button::new(RichText::new("Create").color(theme::on_primary())).fill(theme::primary());
                if (ui.add(make).clicked() || enter) && !name.trim().is_empty() {
                    act = Some(Tree::New(name.trim().replace(' ', "-")));
                    name.clear();
                    ui.close();
                }
            });
            let note = "Agents in different worktrees do not get in each other's way. A new session starts there, and uncommitted changes stay here.";
            ui.add(Label::new(RichText::new(note).size(11.5).color(theme::sub())).wrap());
            ui.data_mut(|data| data.insert_temp(key, name));
        });
        match act {
            Some(Tree::Open(root)) => {
                let dir = self.same_place(&root);
                self.work_in(dir);
            }
            Some(_) if self.desktop.moving.is_some() => self.notice = "Git is still working on another worktree.".into(),
            Some(Tree::New(name)) => {
                let folder = self.folder.clone();
                self.move_with(move || duplicate::checkout(&folder, &name).map(Some));
            }
            Some(Tree::Remove(path, branch)) => self.remove_tree(path, &branch),
            None => {}
        }
    }

    /// The folder of this session, in another worktree.
    fn same_place(&self, root: &Path) -> PathBuf {
        let inner = self.folder.strip_prefix(&self.git.info.root).map(|inner| root.join(inner)).ok();
        inner.filter(|dir| dir.is_dir()).unwrap_or_else(|| root.to_owned())
    }

    fn remove_tree(&mut self, path: PathBuf, branch: &str) {
        let used = self.background.iter().any(|tab| tab.works_in(&path));
        if used {
            self.notice = "A session still works in this worktree. Close it first.".into();
            return;
        }
        let sure = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("Remove this worktree?")
            .set_description(format!("{}\n\nThe folder is deleted, with files that Git ignores. The branch {branch} and its commits stay. Git refuses when there are changes that are not committed.", path.display()))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes;
        if sure {
            let root = self.git.info.root.clone();
            self.move_with(move || sessions::swarm::git(&root, &["worktree", "remove", &path.to_string_lossy()]).map(|_| None));
        }
    }

    fn move_with(&mut self, work: impl FnOnce() -> Result<Option<PathBuf>, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.desktop.moving = Some(Moving(rx));
    }

    pub(super) fn poll_moving(&mut self) {
        let Some(result) = self.desktop.moving.as_ref().and_then(|moving| moving.0.try_recv().ok()) else { return };
        self.desktop.moving = None;
        match result {
            Ok(Some(folder)) => self.work_in(folder),
            Ok(None) => self.git.refresh(self.ctx.clone(), &self.folder),
            Err(error) => self.notice = short(&error, 240),
        }
    }

    // ---- files

    fn project_rows(&self) -> Vec<Row> {
        let info = &self.git.info;
        let row = |file: &git::ChangedFile| Row { name: file.path.clone(), path: info.root.join(&file.path), status: file.status.clone(), counts: file.counts };
        if self.git.folder == self.folder { info.changed.iter().map(row).collect() } else { Vec::new() }
    }

    /// The button at the right end, with its panel. Returns where the room for others ends.
    fn files_button(&mut self, ui: &mut Ui, right: Pos2, wide: bool) -> f32 {
        let chat = edited(&self.chat, &self.folder);
        let project = self.project_rows();
        let repo = self.git.info.is_repo && self.git.folder == self.folder;
        let main = if repo { &project } else { &chat };
        let (count, sum) = (main.len(), total(main));
        let label = match count {
            0 => "No changes".to_owned(),
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        };
        let numbers = (wide && sum != (0, 0)).then(|| text_width(ui, &format!("+{}−{}", sum.0, sum.1), FontId::proportional(12.5)) + 16.).unwrap_or(0.);
        let width = text_width(ui, &label, FontId::proportional(13.)) + 40. + numbers;
        let r = rect(right - vec2(width, 14.), width, 28.);
        let resp = hit(ui, r, "work_files").on_hover_text("Files that changed");
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        // It lights up for a moment when the number changes.
        let elapsed = leader_form::since(ui.ctx(), Id::unique("work_count"), (self.chat.tab_id, count, sum));
        let glow = 1. - motion::progress(ui.ctx(), elapsed, 0.9);
        if count > 0 && glow > 0. {
            ui.painter().rect_filled(r, 7, theme::primary().gamma_multiply(0.22 * glow));
        }
        let ink = theme::sub().lerp_to_gamma(theme::fg(), motion::hover(ui.ctx(), &resp));
        snapicon::paint_resp(ui, pos2(r.left() + 15., r.center().y), Icon::FileText, 14., ink, &resp);
        centered_label(ui, pos2(r.left() + 28., r.center().y), &label, FontId::proportional(13.), ink, width);
        if numbers > 0. {
            paint_counts(ui, r.right_center() - vec2(10., 0.), sum, 12.5);
        }

        let mut act = None;
        motion::menu_end_stay_open(&resp, 440., |ui| self.files_panel(ui, chat, project, repo, &mut act));
        match act {
            Some(Act::Diff(rel)) => {
                let root = self.git.info.root.clone();
                self.editor.show_diff(&self.ctx, &root, &rel);
                self.show_changes();
            }
            Some(Act::All) => self.show_changes(),
            Some(Act::Open(path)) => self.open_file_in_editor(path),
            Some(Act::Folder(path)) => platform::open_folder(&path),
            Some(Act::Refresh) => self.git.refresh(self.ctx.clone(), &self.folder),
            None => {}
        }
        r.left() - 8.
    }

    /// Shows the changes beside the chat.
    fn show_changes(&mut self) {
        self.right_tab = RightTab::Explorer(editor::SidebarMode::Git);
        self.editor.mode = editor::SidebarMode::Git;
        self.editor.split_explorer = true;
        if self.view != View::Editor {
            self.goto_view(View::Split);
        }
    }

    fn files_panel(&self, ui: &mut Ui, chat: Vec<Row>, project: Vec<Row>, repo: bool, act: &mut Option<Act>) {
        let key = Id::unique("work_scope");
        let mut own = !repo || ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        centered_label(ui, r.left_center() + vec2(8., 0.), "Working files", semi(14.5), theme::fg(), 200.);
        let shown = if own { &chat } else { &project };
        let mut end = r.right() - 8.;
        if repo {
            let again = Rect::from_center_size(pos2(end - 12., r.center().y), Vec2::splat(26.));
            let button = hit(ui, again, "refresh_files").on_hover_text("Look again");
            art::icon_resp(ui, again.center(), Icon::Refresh, 13., theme::fg2(), &button);
            if button.clicked() {
                *act = Some(Act::Refresh);
            }
            end = again.left() - 8.;
        }
        if total(shown) != (0, 0) {
            paint_counts(ui, pos2(end, r.center().y), total(shown), 13.);
        }
        if repo {
            let labels = [format!("Project {}", project.len()), format!("This chat {}", chat.len())];
            if let Some(i) = leader_form::segments(ui, "work_scope", &labels.each_ref().map(String::as_str), Some(usize::from(own))) {
                own = i == 1;
                ui.data_mut(|data| data.insert_temp(key, own));
            }
            ui.add_space(4.);
        }
        let rows = if own { chat } else { project };
        if rows.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.), Sense::hover());
            snapicon::paint(ui.painter(), r.center() - vec2(0., 16.), Icon::CircleCheck, 22., theme::sub(), 0.);
            let text = if own { "This chat has not changed a file yet" } else { "Everything is committed" };
            paint_label(ui, r.center() + vec2(0., 14.), text, FontId::proportional(13.), theme::fg2(), r.width(), Align2::CENTER_CENTER);
        }
        let hidden = rows.len().saturating_sub(MOST_ROWS);
        ScrollArea::vertical().id_salt(("work_files", own)).max_height(340.).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            ui.push_id(own, |ui| {
                let mut order = 0;
                for (folder, rows) in by_folder(rows.into_iter().take(MOST_ROWS).collect()) {
                    header(ui, if folder.is_empty() { "In the project folder" } else { &folder });
                    for row in &rows {
                        file_row(ui, row, order, act);
                        order += 1;
                    }
                }
                if hidden > 0 {
                    header(ui, &format!("{hidden} more"));
                }
            });
        });
        ui.add_space(4.);
        ui.separator();
        ui.horizontal(|ui| {
            if repo && ui.add(Button::new("Show beside the chat").frame(false)).clicked() {
                *act = Some(Act::All);
            }
            if ui.add(Button::new("Open the folder").frame(false)).clicked() {
                *act = Some(Act::Folder(self.folder.clone()));
            }
        });
        if act.as_ref().is_some_and(|act| !matches!(act, Act::Refresh)) {
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{ToolCallState, ToolFile};

    #[test]
    fn edits_of_one_file_are_counted_together() {
        let tool = |path: &str, kind: &str, status: &str, counts| {
            let file = Some(ToolFile { path: path.into(), counts });
            ChatItem::Tool(ToolCallState { kind: kind.into(), status: status.into(), file, ..Default::default() })
        };
        let mut chat = Chat::default();
        chat.items = vec![
            tool("src/a.rs", "edit", "completed", Some((3, 1))),
            tool("src/read.rs", "read", "completed", None),
            tool("b.md", "edit", "completed", Some((5, 0))),
            tool("bad.rs", "edit", "failed", Some((9, 9))),
            tool("src/a.rs", "edit", "completed", Some((2, 2))),
        ];
        let rows = edited(&chat, Path::new("project"));
        assert_eq!(rows.iter().map(|row| (row.name.as_str(), row.counts)).collect::<Vec<_>>(), [("src/a.rs", Some((5, 3))), ("b.md", Some((5, 0)))]);
        assert_eq!(total(&rows), (10, 3));
        let folders = by_folder(rows);
        assert_eq!(folders.iter().map(|(folder, rows)| (folder.as_str(), rows.len())).collect::<Vec<_>>(), [("", 1), ("src", 1)]);
    }
}
