use super::*;
pub(crate) mod code;
mod completion;
mod inline;
mod quick_open;
mod search;
pub use inline::InlineEdit;
use search::FolderSearch;
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::mpsc::{self, Receiver},
    thread,
};

struct Tab {
    path: PathBuf,
    original: String,
    content: String,
    jump_line: Option<usize>,
    cursor: (usize, usize),
    compare: bool,
}

impl Tab {
    fn read(path: PathBuf) -> io::Result<Self> {
        let meta = fs::metadata(&path)?;
        if !meta.is_file() || meta.len() > 2_000_000 {
            return Err(io::Error::other("Open a text file under 2 MB."));
        }
        let content = fs::read_to_string(&path)?;
        if content.contains('\0') {
            return Err(io::Error::other("Binary files are not supported."));
        }
        Ok(Self {
            path,
            original: content.clone(),
            content,
            jump_line: None,
            cursor: (1, 1),
            compare: false,
        })
    }
    fn dirty(&self) -> bool {
        self.original != self.content
    }
    fn save(&mut self) -> io::Result<()> {
        if fs::read_to_string(&self.path)? != self.original {
            return Err(io::Error::other(
                "File changed on disk. Copy your edits before closing this tab and reopening.",
            ));
        }
        fs::write(&self.path, &self.content)?;
        self.original.clone_from(&self.content);
        self.compare = false;
        Ok(())
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash, Debug)]
pub enum SidebarMode {
    #[default]
    Files,
    Search,
    Git,
}

mod terminal;
pub use terminal::TerminalPane;

#[derive(Default)]
pub struct Editor {
    quick_open: Option<quick_open::QuickOpen>,
    code: code::CodeView,
    completion: Option<completion::Suggestion>,
    find: FindBar,
    pub split_explorer: bool,
    tabs: Vec<Tab>,
    active: usize,
    tree: HashMap<PathBuf, Vec<(PathBuf, bool)>>,
    exit: bool,
    pub mode: SidebarMode,
    file_filter: String,
    show_file_filter: bool,
    root_collapsed: bool,
    search_query: String,
    search: FolderSearch,
    /// A picture or video that was opened. It goes to the Browser tab.
    pub(crate) media: Option<PathBuf>,
    pub diff_view: Option<(String, String)>,
    diff_rx: Option<std::sync::mpsc::Receiver<String>>,
}

#[derive(Default)]
struct FindBar {
    open: bool,
    replace: bool,
    needle: String,
    replacement: String,
    index: usize,
}

impl FindBar {
    fn show(&mut self, ui: &mut Ui, content: &mut String) -> Option<text::CCursorRange> {
        let find = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F));
        let replace = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::H));
        if find || replace {
            self.open = true;
            self.replace = replace;
            self.index = 0;
        }
        if !self.open {
            return None;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.open = false;
            return None;
        }
        let mut jump = find || replace;
        let mut change = false;
        let mut all = false;
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.needle)
                    .desired_width(150.)
                    .hint_text("Find"),
            );
            if find || replace {
                field.request_focus();
            }
            if field.changed() {
                self.index = 0;
                jump = true;
            }
            let count = if self.needle.is_empty() {
                0
            } else {
                content.matches(&self.needle).count()
            };
            self.index = self.index.min(count.saturating_sub(1));
            ui.label(format!(
                "{} / {count}",
                if count == 0 { 0 } else { self.index + 1 }
            ));
            if count > 0 {
                if ui.small_button("Prev").clicked() {
                    self.index = (self.index + count - 1) % count;
                    jump = true;
                }
                if ui.small_button("Next").clicked()
                    || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    self.index = (self.index + 1) % count;
                    jump = true;
                    field.request_focus();
                }
            }
            ui.toggle_value(&mut self.replace, "Replace");
            if ui.small_button("Close").clicked() {
                self.open = false;
            }
        });
        if self.replace {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.replacement)
                        .desired_width(150.)
                        .hint_text("Replace with"),
                );
                change = ui.button("Replace one").clicked();
                all = ui.button("Replace all").clicked();
            });
        }
        if self.needle.is_empty() {
            return None;
        }
        if all {
            *content = content.replace(&self.needle, &self.replacement);
            self.index = 0;
            return None;
        }
        if !change && !jump {
            return None;
        }
        let (start, _) = content.match_indices(&self.needle).nth(self.index)?;
        let first = content[..start].chars().count();
        let len = if change {
            content.replace_range(start..start + self.needle.len(), &self.replacement);
            self.replacement.chars().count()
        } else {
            self.needle.chars().count()
        };
        Some(text::CCursorRange::two(
            text::CCursor::new(first),
            text::CCursor::new(first + len),
        ))
    }
}

fn line_cursor(content: &str, line: usize) -> text::CCursorRange {
    let offset: usize = content
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(|row| row.chars().count())
        .sum();
    text::CCursorRange::one(text::CCursor::new(offset))
}

impl Editor {
    pub(super) fn file_status(&self) -> Option<String> {
        if self.diff_view.is_some() {
            return Some("Git diff".into());
        }
        let tab = self.tabs.get(self.active)?;
        let (line, column) = tab.cursor;
        let language = self.code.language(tab);
        let eol = if tab
            .content
            .split_once('\n')
            .is_some_and(|(first, _)| first.ends_with('\r'))
        {
            "CRLF"
        } else {
            "LF"
        };
        let position = if tab.compare {
            "Comparing unsaved changes".to_owned()
        } else {
            format!("Ln {line}, Col {column}")
        };
        Some(format!(
            "{position}     Tab Size: 4     UTF-8     {eol}     {language}"
        ))
    }

    pub fn reset_search(&mut self) {
        self.quick_open = None;
        self.root_collapsed = false;
        self.search = FolderSearch::default();
    }

    pub fn has_unsaved(&self) -> bool {
        self.tabs.iter().any(|tab| tab.dirty())
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.diff_view.is_none()
    }

    pub fn refresh(&mut self) {
        self.tree.clear();
        for tab in &mut self.tabs {
            if !tab.dirty()
                && let Ok(updated) = Tab::read(tab.path.clone())
            {
                *tab = updated;
            }
        }
    }

    pub fn open(&mut self, path: PathBuf) -> io::Result<()> {
        if media::is_media(&path) {
            self.media = Some(path);
            return Ok(());
        }
        if let Some(i) = self.tabs.iter().position(|tab| tab.path == path) {
            self.active = i
        } else {
            self.tabs.push(Tab::read(path)?);
            self.active = self.tabs.len() - 1
        }
        self.diff_view = None;
        Ok(())
    }

    pub fn open_location(&mut self, path: PathBuf, line: usize) -> io::Result<()> {
        self.open(path)?;
        if self.media.is_none() && let Some(tab) = self.tabs.get_mut(self.active) {
            tab.jump_line = Some(line);
        }
        Ok(())
    }

    pub fn show_diff(&mut self, ctx: &Context, folder: &Path, rel: &str) {
        self.diff_view = Some((rel.to_string(), "Loading diff...".into()));
        self.mode = SidebarMode::Git;
        // Replacing the receiver drops the result of an earlier, slower diff.
        let (tx, rx) = std::sync::mpsc::channel();
        self.diff_rx = Some(rx);
        let (ctx, folder, rel) = (ctx.clone(), folder.to_path_buf(), rel.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(git::diff_file(&folder, &rel));
            ctx.request_repaint();
        });
    }

    pub fn poll_diff(&mut self) {
        if let Some(rx) = &self.diff_rx
            && let Ok(diff) = rx.try_recv()
        {
            self.diff_rx = None;
            if let Some((_, text)) = &mut self.diff_view {
                *text = diff;
            }
        }
    }

    pub fn guard_exit(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.exit
            && self.tabs.iter().any(Tab::dirty)
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if discard() {
                self.exit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn files(&mut self, ui: &mut Ui, dir: &Path, filter: &str) -> io::Result<()> {
        if !self.tree.contains_key(dir) {
            let mut entries = vec![];
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_file() || (kind.is_dir() && entry.file_name() != ".git") {
                    entries.push((entry.path(), kind.is_dir()));
                }
            }
            entries.sort_by_key(|(path, d)| (!*d, path.clone()));
            self.tree.insert(dir.into(), entries);
        }
        for i in 0..self.tree[dir].len() {
            let (path, folder) = &self.tree[dir][i];
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if *folder {
                let path = path.clone();
                let mut contents = |ui: &mut Ui| {
                    if let Err(e) = self.files(ui, &path, filter) {
                        ui.label(e.to_string());
                    }
                };
                if theme::desktop() {
                    folder_row(ui, &path, contents);
                } else {
                    CollapsingHeader::new(name).id_salt(&path).show(ui, |ui| contents(ui));
                }
            } else {
                if !filter.is_empty() && !name.to_lowercase().contains(filter) {
                    continue;
                }
                let active = self.diff_view.is_none()
                    && self.tabs.get(self.active).is_some_and(|t| t.path == *path);
                let response = if theme::desktop() {
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::click());
                    selection_fill(ui, row, &response, active);
                    fileicon::paint_file(ui, row.left_center() + vec2(24., 0.), 16., &name);
                    centered_label(
                        ui,
                        row.left_center() + vec2(37., 0.),
                        &name,
                        FontId::proportional(13.),
                        theme::fg(),
                        (row.width() - 42.).max(0.),
                    );
                    response.on_hover_text(path.display().to_string())
                } else {
                    ui.selectable_label(active, name.as_str())
                };
                if response.clicked() {
                    self.open(path.clone())?;
                }
            }
        }
        Ok(())
    }
}

/// A folder of the tree that opens in place.
fn folder_row(ui: &mut Ui, path: &Path, contents: impl FnOnce(&mut Ui)) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let id = Id::unique(("explorer_folder", path));
    let mut open = ui.data(|data| data.get_temp(id).unwrap_or(false));
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::click());
    selection_fill(ui, row, &response, false);
    if response.clicked() {
        open = !open;
    }
    // Written on every frame, so that it is not forgotten while the tree is in view.
    ui.data_mut(|data| data.insert_temp(id, open));
    let side = chat::chevron_dir(ui, &response, open);
    art::chevron(ui.painter(), row.left_center() + vec2(7., 0.), side, theme::sub());
    fileicon::paint_folder(ui, row.left_center() + vec2(24., 0.), 16., &name, open);
    let at = row.left_center() + vec2(37., 0.);
    centered_label(ui, at, &name, FontId::proportional(13.), theme::fg(), (row.width() - 42.).max(0.));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.as_ref()));
    if open {
        ui.indent(id, contents);
    }
}

fn discard() -> bool {
    rfd::MessageDialog::new()
        .set_title("Unsaved changes")
        .set_description("Discard unsaved changes?")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}

impl App {
    /// Shows a picture or video that was opened like any other file.
    pub(crate) fn poll_media(&mut self) {
        if let Some(path) = self.editor.media.take() {
            self.show_media(&path);
        }
    }

    /// A file that a link in an answer leads to. It is shown, never run.
    pub(crate) fn open_local(&mut self, path: PathBuf) {
        if path.is_dir() || !path.exists() {
            self.notice = format!("There is no file {}.", path.display());
        } else if media::is_media(&path) {
            self.show_media(&path);
        } else {
            self.open_file_in_editor(path);
        }
    }

    pub fn open_file_in_editor(&mut self, path: PathBuf) {
        if media::is_media(&path) {
            return self.show_media(&path);
        }
        self.ide.open_file(&path, None);
        match self.editor.open(path) {
            Ok(()) => self.goto_view(View::Editor),
            Err(e) => self.notice = e.to_string(),
        }
    }

    fn explorer(&mut self, ui: &mut Ui, pane: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(pane, 0, theme::chrome());
        p.line_segment(
            [pane.right_top(), pane.right_bottom()],
            Stroke::new(1., theme::tint(10)),
        );
        // The split pane already exposes all three modes in its main tab strip.
        let top = if self.view == View::Split {
            8.
        } else {
            self.explorer_tabs(ui, pane);
            40.
        };
        let body = Rect::from_min_max(pane.min + vec2(8., top), pane.max - vec2(8., 8.));
        let id = ("explorer_body", self.editor.mode);
        let t = motion::appear(ui.ctx(), ui.scope_id().with(id), motion::OPEN);
        let mut body_ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(pane));
        body_ui.multiply_opacity(t);
        match self.editor.mode {
            SidebarMode::Files => self.explorer_files(&mut body_ui, body),
            SidebarMode::Search => self.explorer_search(&mut body_ui, body),
            SidebarMode::Git => self.explorer_git(&mut body_ui, body),
        }
    }

    pub(super) fn set_explorer_mode(&mut self, mode: SidebarMode) {
        self.editor.mode = mode;
        if mode == SidebarMode::Git {
            self.git.refresh(self.ctx.clone(), &self.folder);
        }
    }

    fn explorer_tabs(&mut self, ui: &mut Ui, pane: Rect) {
        use snapicon::Icon;
        let changed = self.git.info.changed.len();
        let git = if changed == 0 {
            "Git".into()
        } else {
            format!("Git  {changed}")
        };
        let tabs = [
            (SidebarMode::Files, Icon::FileText, "Files", "Files"),
            (
                SidebarMode::Search,
                Icon::Search,
                "Search",
                "Search in folder",
            ),
            (
                SidebarMode::Git,
                Icon::GitBranch,
                git.as_str(),
                git.as_str(),
            ),
        ];
        let bounds = rect(pane.min + vec2(8., 0.), pane.width() - 16., 36.);
        if let Some(mode) = icon_tabs(
            ui,
            bounds,
            Align::Min,
            &tabs,
            self.editor.mode,
            "explorer_tabs",
        ) {
            self.set_explorer_mode(mode);
        }
    }

    fn explorer_files(&mut self, ui: &mut Ui, body: Rect) {
        let name = self
            .folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let name_r = centered_label(
            ui,
            body.min
                + if theme::desktop() {
                    vec2(13., 15.)
                } else {
                    vec2(4., 13.)
                },
            if theme::desktop() { "Explorer" } else { &name },
            if theme::desktop() {
                FontId::proportional(13.)
            } else {
                semi(13.)
            },
            theme::fg(),
            body.width() - 95.,
        );
        ui.interact(
            name_r,
            ui.scope_id().with("explorer_folder"),
            Sense::hover(),
        )
        .on_hover_text(self.folder.display().to_string());
        let mut top = body.top() + 32.;
        let (new_file, refresh) = if theme::desktop() {
            let button = rect(pos2(body.right() - 24., body.top() + 3.), 24., 24.);
            let more = hit(ui, button, "explorer_more").on_hover_text("More actions");
            art::icon_resp(
                ui,
                button.center(),
                snapicon::Icon::More,
                14.,
                theme::fg2(),
                &more,
            );
            let mut new_file = false;
            let mut refresh = false;
            motion::menu(&more, 170., |ui| {
                ui.set_min_width(154.);
                new_file = ui.button("New file…").clicked();
                if ui.button("Go to File…").clicked() {
                    self.editor.open_picker(&self.folder, false);
                }
                if ui
                    .selectable_label(self.editor.show_file_filter, "Filter files")
                    .clicked()
                {
                    self.editor.show_file_filter = !self.editor.show_file_filter;
                    self.editor.file_filter.clear();
                    self.editor.root_collapsed = false;
                }
                refresh = ui.button("Refresh").clicked();
            });
            (new_file, refresh)
        } else {
            let new_r =
                Rect::from_center_size(pos2(body.right() - 40., body.top() + 13.), vec2(24., 22.));
            let new_btn = hit(ui, new_r, "explorer_new").on_hover_text("New file");
            art::glyph_resp(ui, new_r.center(), '\u{e710}', 11.5, theme::fg2(), &new_btn);
            let refresh_r = new_r.translate(vec2(26., 0.));
            let exp_ref = hit(ui, refresh_r, "explorer_refresh").on_hover_text("Refresh");
            art::glyph_resp(
                ui,
                refresh_r.center(),
                '\u{e72c}',
                11.5,
                theme::fg2(),
                &exp_ref,
            );
            (new_btn.clicked(), exp_ref.clicked())
        };
        if new_file
            && let Some(path) = rfd::FileDialog::new()
                .set_directory(&self.folder)
                .save_file()
        {
            match fs::File::create_new(&path).and_then(|_| self.editor.open(path)) {
                Ok(()) => self.editor.tree.clear(),
                Err(e) => self.notice = e.to_string(),
            }
        }
        if refresh {
            self.editor.tree.clear();
            self.git.refresh(self.ctx.clone(), &self.folder);
        }
        if theme::desktop() {
            let root = rect(pos2(body.left(), top + 1.), body.width(), 22.);
            if hit(ui, root, "explorer_root").clicked() {
                self.editor.root_collapsed = !self.editor.root_collapsed;
            }
            let direction = if self.editor.root_collapsed {
                Vec2::X
            } else {
                Vec2::Y
            };
            art::chevron(
                ui.painter(),
                root.left_center() + vec2(5., 0.),
                direction,
                theme::fg(),
            );
            centered_label(
                ui,
                root.left_center() + vec2(15., 0.),
                &name.to_uppercase(),
                semi(11.),
                theme::fg(),
                body.width() - 16.,
            );
            if self.editor.root_collapsed {
                return;
            }
            top = root.bottom();
        }
        if !theme::desktop() || self.editor.show_file_filter {
            let filter_r = rect(pos2(body.left(), top), body.width(), 28.);
            search_field(ui, filter_r, &mut self.editor.file_filter, "Filter files");
            top += 36.;
        }
        let filter = self.editor.file_filter.to_lowercase();
        let mut tree = child(
            ui,
            Rect::from_min_max(
                pos2(body.left() + if theme::desktop() { 17. } else { 0. }, top),
                body.max,
            ),
            "explorer_tree",
        );
        if theme::desktop() {
            tree.spacing_mut().item_spacing.y = 0.;
        }
        ScrollArea::vertical()
            .id_salt(&self.folder)
            .show(&mut tree, |ui| {
                if let Err(e) = self.editor.files(ui, &self.folder, &filter) {
                    self.notice = e.to_string();
                }
            });
    }

    fn explorer_search(&mut self, ui: &mut Ui, body: Rect) {
        let field_r = rect(body.min, body.width(), 28.);
        let resp = search_field(
            ui,
            field_r,
            &mut self.editor.search_query,
            "Search in folder",
        );
        let submitted = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let search = &mut self.editor.search;
        if resp.changed() {
            *search = FolderSearch::default();
        }
        if submitted {
            search.start(&self.folder, &self.editor.search_query, ui.ctx());
        }
        search.poll();
        ui.painter().text(
            pos2(body.left() + 4., field_r.bottom() + 14.),
            Align2::LEFT_CENTER,
            search.status(),
            FontId::proportional(11.5),
            theme::sub(),
        );
        let mut list = child(
            ui,
            Rect::from_min_max(pos2(body.left(), field_r.bottom() + 28.), body.max),
            "search_hits",
        );
        let mut open = None;
        ScrollArea::vertical().show(&mut list, |ui| {
            for found in search.hits() {
                let rel = found
                    .path
                    .strip_prefix(&self.folder)
                    .unwrap_or(&found.path)
                    .display()
                    .to_string();
                let (r, resp) = hover_row(ui, 38.);
                fileicon::paint_file(ui, r.min + vec2(15., 11.), 14., &rel);
                text_fit(
                    ui,
                    r.min + vec2(27., 3.),
                    &format!("{rel}:{}", found.line),
                    12.5,
                    theme::fg(),
                    r.width() - 33.,
                );
                text_fit_font(
                    ui,
                    r.min + vec2(8., 21.),
                    &found.preview,
                    FontId::monospace(11.),
                    theme::sub(),
                    r.width() - 14.,
                );
                if resp.clicked() {
                    open = Some((found.path.clone(), found.line));
                }
            }
        });
        if let Some((path, line)) = open
            && let Err(e) = self.editor.open_location(path, line)
        {
            self.notice = e.to_string();
        }
    }

    fn explorer_git(&mut self, ui: &mut Ui, body: Rect) {
        let p = ui.painter().clone();
        art::branch_icon(&p, pos2(body.left() + 10., body.top() + 13.), theme::fg2());
        let branch = if self.git.info.is_repo {
            self.git.info.branch.clone()
        } else {
            "Not a Git repository".into()
        };
        text_fit_font(
            ui,
            body.min + vec2(24., 4.),
            &branch,
            semi(13.),
            theme::fg(),
            body.width() - 56.,
        );
        let refresh_r =
            Rect::from_center_size(pos2(body.right() - 14., body.top() + 13.), vec2(24., 22.));
        let git_ref = hit(ui, refresh_r, "git_refresh").on_hover_text("Refresh");
        if git_ref.clicked() {
            self.git.refresh(self.ctx.clone(), &self.folder);
        }
        art::glyph_resp(ui, refresh_r.center(), '\u{e72c}', 11.5, theme::fg2(), &git_ref);

        let mut list = child(
            ui,
            Rect::from_min_max(body.min + vec2(0., 34.), body.max),
            "git_list",
        );
        let mut pick_diff = None;
        ScrollArea::vertical().show(&mut list, |ui| {
            ui.label(RichText::new("Changes").font(semi(12.)).color(theme::sub()));
            if self.git.info.changed.is_empty() {
                ui.label(RichText::new("Working tree clean").size(12.5).color(theme::sub()));
            }
            for f in &self.git.info.changed {
                let (r, resp) = hover_row(ui, 28.);
                let selected = self
                    .editor
                    .diff_view
                    .as_ref()
                    .is_some_and(|(path, _)| path == &f.path);
                if selected {
                    ui.painter()
                        .rect_filled(r, 7, theme::tint(16));
                }
                let color = match f.status.as_str() {
                    "M" => theme::amber(),
                    "A" | "??" => theme::green(),
                    "D" => theme::red(),
                    _ => theme::sub(),
                };
                ui.painter().text(
                    pos2(r.left() + 14., r.center().y),
                    Align2::CENTER_CENTER,
                    &f.status,
                    FontId::monospace(11.5),
                    color,
                );
                fileicon::paint_file(ui, r.left_center() + vec2(36., 0.), 15., &f.path);
                text_fit(
                    ui,
                    r.min + vec2(50., 6.),
                    &f.path,
                    12.5,
                    theme::fg(),
                    r.width() - 56.,
                );
                if resp.on_hover_text(&f.path).clicked() {
                    pick_diff = Some(f.path.clone());
                }
            }
            if !self.git.info.commits.is_empty() {
                ui.add_space(10.);
                ui.label(RichText::new("Recent commits").font(semi(12.)).color(theme::sub()));
                for commit in &self.git.info.commits {
                    let (r, resp) = hover_row(ui, 38.);
                    text_fit(
                        ui,
                        r.min + vec2(8., 3.),
                        &commit.subject,
                        12.5,
                        theme::fg(),
                        r.width() - 14.,
                    );
                    text_fit(
                        ui,
                        r.min + vec2(8., 21.),
                        &format!("{} · {}", commit.hash, commit.when),
                        11.,
                        theme::sub(),
                        r.width() - 14.,
                    );
                    resp.on_hover_text(&commit.subject);
                }
            }
        });
        if let Some(rel) = pick_diff {
            self.editor.show_diff(&self.ctx, &self.folder, &rel);
        }
    }

    pub fn workspace(&mut self, ui: &mut Ui, mut area: Rect) {
        let split = theme::desktop() && self.view == View::Split;
        let desktop_editor = theme::desktop() && self.view == View::Editor;
        let paper = if (split || desktop_editor) && theme::is_light() {
            theme::surface()
        } else {
            theme::bg()
        };
        ui.painter().rect_filled(area, 0, paper);
        let show_explorer = if split {
            !self.chatting || self.editor.split_explorer || self.editor.is_empty()
        } else {
            self.sidebar
        };
        if show_explorer && area.width() < 488. {
            if self.editor.tabs.is_empty() && self.editor.diff_view.is_none() {
                self.explorer(ui, area);
                return;
            }
            let explorer = rect(area.min, area.width(), area.height() * 0.4);
            self.explorer(&mut child(ui, explorer, "stacked_explorer"), explorer);
            area.min.y = explorer.bottom();
        } else if show_explorer {
            let most = (area.width() - 240.).min(560.);
            let mut width = self.prefs.desktop.explorer_width.unwrap_or(248.).clamp(180., most);
            let bounds = area;
            let drag = divider(ui, "explorer_divider", area.left() + width, area);
            if drag.dragged()
                && let Some(pointer) = drag.interact_pointer_pos()
            {
                width = (pointer.x - area.left()).clamp(180., most);
                self.prefs.desktop.explorer_width = Some(width);
            }
            if drag.double_clicked() {
                self.prefs.desktop.explorer_width = None;
            }
            if drag.drag_stopped() || drag.double_clicked() {
                self.save_prefs();
            }
            self.explorer(ui, rect(area.min, width, area.height()));
            area.min.x += width;
            paint_divider(ui, &drag, area.left(), bounds);
        }
        let p = ui.painter().clone();
        if self.editor.is_empty() {
            let c = area.center();
            snapicon::paint(
                &p,
                c - vec2(0., 56.),
                snapicon::Icon::FileText,
                28.,
                theme::sub(),
                0.,
            );
            p.text(
                c - vec2(0., 18.),
                Align2::CENTER_CENTER,
                "No file open",
                semi(18.),
                theme::fg(),
            );
            let folder_name = self
                .folder
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.is_empty())
                .unwrap_or("this folder");
            let hint = if show_explorer {
                format!("{folder_name} · Select a file in the sidebar or jump to one")
            } else {
                format!("{folder_name} · Show the file sidebar or jump to a file")
            };
            let mut job = text::LayoutJob::simple(
                hint,
                FontId::proportional(13.5),
                theme::sub(),
                (area.width() - 32.).max(1.),
            );
            job.halign = Align::Center;
            let galley = p.layout_job(job);
            let top = c + vec2(0., 2.);
            let actions_top = top.y + galley.size().y + 18.;
            p.galley(top, galley, theme::sub());
            let row_w = (if show_explorer { 308.0_f32 } else { 412.0_f32 })
                .min(area.width() - 32.)
                .max(120.);
            let actions_r = Rect::from_min_size(pos2(c.x - row_w * 0.5, actions_top), vec2(row_w, 80.));
            let mut actions = child(ui, actions_r, "editor_empty_actions");
            actions.vertical_centered(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    if !show_explorer && ui.add(Button::new("Show files").min_size(vec2(96., 30.))).clicked() {
                        self.sidebar = true;
                    }
                    let quick_tip = if cfg!(target_os = "macos") {
                        "Quick open (Cmd+P)"
                    } else {
                        "Quick open (Ctrl+P)"
                    };
                    if ui
                        .add(Button::new("Go to file").min_size(vec2(96., 30.)))
                        .on_hover_text(quick_tip)
                        .clicked()
                    {
                        self.editor.open_picker(&self.folder, false);
                    }
                    let term_tip = if cfg!(target_os = "macos") {
                        "Toggle terminal (Cmd+J)"
                    } else {
                        "Toggle terminal (Ctrl+J)"
                    };
                    if ui
                        .add(Button::new("Terminal").min_size(vec2(88., 30.)))
                        .on_hover_text(term_tip)
                        .clicked()
                    {
                        self.terminal.open = true;
                    }
                    if ui.add(Button::new("Open folder…").min_size(vec2(108., 30.))).clicked() {
                        self.pick_folder();
                    }
                });
            });
            return;
        }
        let compact_tabs = (split || desktop_editor)
            && self.editor.diff_view.is_none()
            && !self.editor.tabs.is_empty();
        let bar = rect(area.min, area.width(), if compact_tabs { 35. } else { 44. });
        let rule = Stroke::new(1., theme::tint(10));
        let (status, body_r) = if compact_tabs {
            p.rect_filled(bar, 0, theme::chrome());
            let path = rect(bar.left_bottom(), area.width(), 26.);
            p.line_segment([path.left_bottom(), path.right_bottom()], rule);
            let top = path.left_bottom() + vec2(0., if desktop_editor { 1. } else { 0. });
            let bottom = if desktop_editor && !split {
                area.max.y - 24.
            } else {
                area.max.y
            };
            let body = Rect::from_min_max(top, pos2(area.max.x, bottom.max(top.y)));
            (path, body)
        } else {
            let status = Rect::from_min_max(pos2(area.left(), area.bottom() - 28.), area.max);
            p.line_segment([status.left_top(), status.right_top()], rule);
            let body = Rect::from_min_max(
                pos2(area.left() + 8., bar.bottom() + 6.),
                pos2(area.right() - 8., status.top() - 4.),
            );
            (status, body)
        };
        p.line_segment([bar.left_bottom(), bar.right_bottom()], rule);

        if let Some((rel, diff_text)) = self.editor.diff_view.clone() {
            centered_label(
                ui,
                pos2(bar.left() + 16., bar.center().y),
                &rel,
                semi(13.5),
                theme::fg(),
                bar.width() - 260.,
            );
            let close_r = rect(pos2(bar.right() - 76., bar.top() + 8.), 66., 28.);
            let open_r = rect(pos2(close_r.left() - 118., bar.top() + 8.), 112., 28.);
            if ui.place(open_r, Button::new("Open in editor")).clicked() {
                let path = self.folder.join(&rel);
                if let Err(e) = self.editor.open(path) {
                    self.notice = e.to_string();
                }
            }
            if ui.place(close_r, Button::new("Close")).clicked() {
                self.editor.diff_view = None;
            }
            let mut body = child(ui, body_r, "diff_body");
            ScrollArea::both().id_salt(&rel).show(&mut body, |ui| {
                if theme::desktop() {
                    ui.spacing_mut().item_spacing.y = 0.;
                }
                for line in diff_text.lines() {
                    if theme::desktop() {
                        let size = self.prefs.desktop.editor_size;
                        let height = (size * 19. / 13.).round();
                        let color = if line.starts_with("@@") {
                            theme::primary()
                        } else {
                            theme::fg()
                        };
                        let text = RichText::new(line)
                            .font(code::font(size))
                            .color(color)
                            .line_height(Some(height));
                        let row = ui.add(Label::new(text).extend().selectable(true)).rect;
                        if line.starts_with(['+', '-'])
                            && !line.starts_with("+++ ")
                            && !line.starts_with("--- ")
                        {
                            let full =
                                Rect::from_x_y_ranges(ui.clip_rect().x_range(), row.y_range());
                            code::stripe(ui.painter(), full, line.starts_with('+'));
                        }
                        continue;
                    }
                    let color = if line.starts_with("@@") {
                        theme::primary()
                    } else if line.starts_with('+') && !line.starts_with("+++") {
                        Color32::from_rgb(100, 214, 140)
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        Color32::from_rgb(240, 120, 115)
                    } else {
                        theme::fg2()
                    };
                    ui.label(RichText::new(line).monospace().color(color));
                }
            });
            text_fit(
                ui,
                pos2(status.left() + 14., status.center().y - 8.),
                "Git diff",
                12.,
                theme::sub(),
                200.,
            );
            return;
        }

        let show_shortcut = !compact_tabs && bar.width() >= 390.;
        let save_width = if show_shortcut { 112. } else { 56. };
        let save_r = rect(
            pos2(bar.right() - save_width - 10., bar.center().y - 14.),
            save_width,
            28.,
        );
        let tab_height = if compact_tabs { bar.height() } else { 30. };
        let tab_start = if compact_tabs { bar.min } else { bar.min + vec2(8., 7.) };
        let mut strip = child(
            ui,
            Rect::from_min_max(
                tab_start,
                pos2(save_r.left() - 8., tab_start.y + tab_height),
            ),
            "tabs",
        );
        strip.spacing_mut().scroll.dormant_handle_opacity = 0.;
        let mut activate = None;
        let mut close = None;
        let strip_id = strip.scope_id().with("visible_tab");
        let current = (
            self.editor.active,
            self.editor.tabs.len(),
            strip.available_width().round() as i32,
        );
        let reveal_active = strip.data_mut(|data| {
            let previous = data.get_temp(strip_id);
            data.insert_temp(strip_id, current);
            previous != Some(current)
        });
        ScrollArea::horizontal().show(&mut strip, |ui| {
            ui.horizontal(|ui| {
                if compact_tabs {
                    ui.spacing_mut().item_spacing.x = 0.;
                }
                for (i, tab) in self.editor.tabs.iter().enumerate() {
                    let name = tab
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let icon_width = if compact_tabs { 22. } else { 0. };
                    let padding = if desktop_editor {
                        66.
                    } else if compact_tabs {
                        60.
                    } else {
                        46.
                    };
                    let w = text_width(ui, &name, FontId::proportional(13.)) + padding;
                    let (r, resp) = ui.allocate_exact_size(vec2(w, tab_height), Sense::click());
                    let active = i == self.editor.active;
                    if active && reveal_active {
                        resp.scroll_to_me(None);
                    }
                    if compact_tabs {
                        let p = ui.painter();
                        if active {
                            p.rect_filled(r, 0, paper);
                            p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1., theme::primary()));
                        } else if resp.hovered() {
                            p.rect_filled(r, 0, theme::tint(10));
                        }
                        p.vline(r.right(), r.y_range(), rule);
                        fileicon::paint_file(ui, r.left_center() + vec2(19., 0.), 16., &name);
                        focus_outline(p, r, 0, &resp);
                    } else {
                        selection_fill(ui, r, &resp, active);
                    }
                    ui.painter().text(
                        pos2(r.left() + 12. + icon_width, r.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        FontId::proportional(13.),
                        if active { theme::fg() } else { theme::fg2() },
                    );
                    let close_r =
                        Rect::from_center_size(pos2(r.right() - 15., r.center().y), vec2(20., 20.));
                    let close_resp = ui
                        .interact(
                            close_r,
                            ui.scope_id().with(("tab_close", i)),
                            Sense::click(),
                        )
                        .on_hover_text("Close");
                    if close_resp.hovered() {
                        ui.painter()
                            .rect_filled(close_r, 5, theme::tint(18));
                    }
                    if tab.dirty() && !close_resp.hovered() {
                        ui.painter()
                            .circle_filled(close_r.center(), 2.5, theme::fg());
                    } else if desktop_editor || active || resp.hovered() || close_resp.hovered() {
                        art::glyph(ui.painter(), close_r.center(), '\u{e711}', 8.5, theme::fg2());
                    }
                    if close_resp.clicked() {
                        close = Some(i);
                    } else if resp.on_hover_text(tab.path.display().to_string()).clicked() {
                        activate = Some(i);
                    }
                }
            });
        });
        if let Some(i) = activate {
            self.editor.active = i;
        }
        if let Some(i) = close
            && (!self.editor.tabs[i].dirty() || discard())
        {
            self.editor.tabs.remove(i);
            if self.editor.active >= i {
                self.editor.active = self.editor.active.saturating_sub(1);
            }
            return;
        }

        let save = if compact_tabs {
            let split_button = rect(save_r.min, 28., 28.);
            let split_response =
                hit(ui, split_button, "toggle_editor_split").on_hover_text(if split {
                    "Open editor"
                } else {
                    "Show agents side by side"
                });
            selection_fill(ui, split_button, &split_response, false);
            art::icon_resp(
                ui,
                split_button.center(),
                snapicon::Icon::PanelLeft,
                15.,
                theme::fg2(),
                &split_response,
            );
            if split_response.clicked() {
                if split {
                    self.open_editor_mode(ide::IdeEngine::BuiltIn);
                } else {
                    self.goto_view(View::Split);
                }
            }
            let more = rect(split_button.right_top(), 28., 28.);
            let actions = hit(ui, more, "editor_actions").on_hover_text("Editor actions");
            selection_fill(ui, more, &actions, false);
            art::icon_resp(
                ui,
                more.center(),
                snapicon::Icon::More,
                14.,
                theme::fg2(),
                &actions,
            );
            let mut save = false;
            motion::menu_end(&actions, 190., |ui| {
                if ui
                    .button(format!("Save    {}S", platform::SHORTCUT))
                    .clicked()
                {
                    save = true;
                    ui.close();
                }
                for (label, line) in [("Go to File…", false), ("Go to Line…", true)] {
                    if ui.button(label).clicked() {
                        self.editor.open_picker(&self.folder, line);
                        ui.close();
                    }
                }
                if ui
                    .selectable_label(self.terminal.open, "Terminal")
                    .clicked()
                {
                    self.toggle_terminal();
                    ui.close();
                }
            });
            save
        } else {
            pill(ui, save_r);
            let save_resp = ui
                .interact(save_r, ui.scope_id().with("editor_save"), Sense::click())
                .on_hover_text(format!("Save ({}S)", platform::SHORTCUT))
                .on_hover_cursor(CursorIcon::PointingHand);
            selection_fill(
                ui,
                save_r,
                &save_resp,
                self.editor.tabs[self.editor.active].dirty(),
            );
            p.text(
                pos2(save_r.left() + 12., save_r.center().y),
                Align2::LEFT_CENTER,
                "Save",
                FontId::proportional(13.),
                theme::fg(),
            );
            if show_shortcut {
                p.text(
                    pos2(save_r.right() - 10., save_r.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{}S", platform::SHORTCUT),
                    FontId::proportional(11.),
                    theme::sub(),
                );
            }
            save_resp.clicked()
        };
        let save = save || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));

        let tab = &mut self.editor.tabs[self.editor.active];
        let mut body = child(ui, body_r, "code");
        // Keep both axes clear of the last visible line and the text cursor.
        let bars = &mut body.spacing_mut().scroll;
        bars.floating_allocated_width = bars.bar_width + bars.bar_outer_margin;
        body.multiply_opacity(motion::appear(
            ui.ctx(),
            Id::unique(("code_tab", &tab.path)),
            motion::OPEN,
        ));
        let jump = tab.jump_line.take();
        let range = if self.editor.quick_open.is_some() {
            None
        } else {
            self.editor
                .find
                .show(&mut body, &mut tab.content)
                .or_else(|| jump.map(|line| line_cursor(&tab.content, line)))
        };
        let wrap = self.prefs.desktop.word_wrap;
        let font = FontId::monospace(self.prefs.desktop.editor_size);
        let desktop = theme::desktop();
        let mut accepted_language = None;
        let code = &mut self.editor.code;
        let can_compare = desktop && tab.dirty() && !self.editor.find.open && jump.is_none();
        if !can_compare
            || (self.editor.quick_open.is_none() && ui.input(|i| i.key_pressed(Key::Escape)))
        {
            tab.compare = false;
        }
        if can_compare {
            let toggle = rect(status.right_top() + vec2(-92., 1.), 88., 24.);
            let label = if tab.compare {
                "Back to edit"
            } else {
                "Compare"
            };
            if ui
                .place(
                    toggle,
                    Button::new(RichText::new(label).size(12.)).frame(false),
                )
                .on_hover_text("Compare with last saved version")
                .clicked()
            {
                tab.compare = !tab.compare;
            }
        }
        if desktop {
            code.prepare(ui.ctx(), tab, font.size);
        }
        let scroll = if wrap {
            ScrollArea::vertical()
        } else {
            ScrollArea::both()
        };
        let mut quote = None;
        let gutter_width = if desktop_editor && !tab.compare && font.size <= 14. {
            59.
        } else {
            70.
        };
        // Keep the scroll offset while the comparison is being built.
        if tab.compare && code.preview().is_none() {
            body.spinner();
        } else {
            scroll.id_salt(&tab.path).show(&mut body, |ui| {
                ui.horizontal_top(|ui| {
                    if desktop {
                        ui.add_space(gutter_width);
                    } else if !wrap {
                        let lines = (1..=tab.content.matches('\n').count() + 1)
                            .map(|n| format!("{n:>4}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.label(
                            RichText::new(lines)
                                .font(font.clone())
                                .color(Color32::from_gray(88)),
                        );
                        ui.add_space(6.);
                    }
                    let mut layouter = |ui: &Ui, text: &dyn TextBuffer, width: f32| {
                        let width = if wrap { width } else { f32::INFINITY };
                        code.layout(ui, text.as_str(), font.size, width)
                    };
                    let editor_id = ui.make_persistent_id((&tab.path, tab.compare));
                    let suggest = !tab.compare && range.is_none() && self.editor.quick_open.is_none();
                    let accepted = if suggest {
                        completion::accept(ui, editor_id, &mut self.editor.completion, &tab.content)
                    } else {
                        self.editor.completion = None;
                        false
                    };
                    let mut preview;
                    let buffer: &mut dyn TextBuffer =
                        if let Some(text) = code.preview().filter(|_| tab.compare) {
                            preview = text;
                            &mut preview
                        } else {
                            &mut tab.content
                        };
                    let bytes = buffer.as_str().len();
                    let mut editor = TextEdit::multiline(buffer)
                        .id(editor_id)
                        .code_editor()
                        .font(font.clone())
                        .frame(Frame::NONE)
                        .text_color(theme::fg())
                        .desired_rows(28)
                        .desired_width(f32::INFINITY);
                    if desktop {
                        editor = editor.layouter(&mut layouter);
                    }
                    let mut output = code::show_editor(ui, editor, bytes);
                    if accepted && output.response.changed() {
                        let language = code.language(tab);
                        let name = if language.is_empty() { "Other" } else { language };
                        accepted_language = Some(name.to_owned());
                    }
                    if desktop {
                        if let Some(hunk) = code.gutter(ui, &output, font.size, gutter_width) {
                            hunk.revert(tab);
                            ui.ctx().request_repaint();
                            return;
                        }
                        if tab.compare {
                            return;
                        }
                        if let Some(selection) = range.or(output.cursor_range) {
                            let cursor = output.galley.layout_from_cursor(selection.primary);
                            let rows = &output.galley.rows[..cursor.row];
                            let line = rows.iter().filter(|row| row.ends_with_newline).count() + 1;
                            let wrapped: usize = rows
                                .iter()
                                .rev()
                                .take_while(|row| !row.ends_with_newline)
                                .map(|row| row.glyphs.len())
                                .sum();
                            let position = (line, wrapped + cursor.column.0 + 1);
                            if tab.cursor != position || output.response.changed() {
                                tab.cursor = position;
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                    if suggest {
                        completion::show(ui, &output, &mut self.editor.completion, &tab.content, &font);
                    }
                    if let Some(range) = range {
                        if jump.is_some() {
                            output.response.request_focus();
                        }
                        let start = output.galley.pos_from_cursor(range.secondary);
                        let end = output.galley.pos_from_cursor(range.primary);
                        let rect = start.union(end).translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(rect, Some(Align::Center));
                        ui.painter().rect_filled(
                            rect,
                            2,
                            Color32::from_rgba_unmultiplied(100, 150, 240, 70),
                        );
                        output.state.cursor.set_char_range(Some(range));
                        output.state.store(ui.ctx(), output.response.id);
                    }
                    if output.response.has_focus()
                        && let Some(selection) = output.cursor_range
                        && !selection.is_empty()
                        && ui.memory(|m| m.top_modal_layer().is_none())
                    {
                        let edit = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::I));
                        if !edit && !ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L)) {
                            return;
                        }
                        let path = tab.path.strip_prefix(&self.folder).unwrap_or(&tab.path);
                        let file = crate::quotes::code_selection(path, &tab.content, selection);
                        if edit {
                            self.chat.inline_edit = Some(InlineEdit::new(tab, selection, file.0.clone()));
                            const REQUEST: &str = "Return only the replacement for the attached selection in one fenced code block. Leave files on disk untouched. Change requested: ";
                            if !self.draft.starts_with(REQUEST) {
                                self.draft.insert_str(0, REQUEST);
                            }
                        }
                        quote = Some((file, edit));
                    }
                });
            });
        }
        if let Some((file, edit)) = quote {
            self.attachments.push(file);
            self.focus_prompt = true;
            if edit {
                self.goto_view(View::Split);
            } else if self.view != View::Split {
                self.goto_view(View::Sessions);
            }
            ui.ctx().request_repaint();
            return;
        }
        let path = if compact_tabs { tab.path.strip_prefix(&self.folder).unwrap_or(&tab.path) } else { &tab.path };
        let path_text = path.display().to_string();
        let dirty = tab.dirty();
        let inset = if desktop_editor {
            fileicon::paint_file(ui, status.left_center() + vec2(28., 0.), 15., &path_text);
            40.
        } else {
            14.
        };
        text_fit(
            ui,
            pos2(status.left() + inset, status.center().y - 8.),
            &path_text,
            12.,
            theme::sub(),
            status.width()
                - (inset - 14.)
                - if can_compare {
                    110.
                } else if compact_tabs {
                    28.
                } else {
                    260.
                },
        );
        let mut x = status.right() - 14.;
        if !compact_tabs && !can_compare && self.git.info.is_repo {
            let branch_w = text_width(ui, &self.git.info.branch, FontId::proportional(12.));
            p.text(
                pos2(x, status.center().y),
                Align2::RIGHT_CENTER,
                &self.git.info.branch,
                FontId::proportional(12.),
                theme::sub(),
            );
            art::branch_icon(&p, pos2(x - branch_w - 12., status.center().y), theme::sub());
            x -= branch_w + 30.;
        }
        if !compact_tabs && !can_compare && dirty {
            p.text(
                pos2(x, status.center().y),
                Align2::RIGHT_CENTER,
                "Unsaved changes",
                FontId::proportional(12.),
                theme::amber(),
            );
        }

        if let Some(language) = accepted_language {
            let counts = &mut self.prefs.local_usage.today().languages;
            *counts.entry(language).or_default() += 1;
            self.save_prefs();
        }
        if desktop_editor
            && !split
            && let Some(summary) = self.editor.file_status()
        {
            let footer = Rect::from_min_max(pos2(area.left(), body_r.bottom()), area.max);
            p.rect_filled(footer, 0, theme::chrome());
            p.line_segment([footer.left_top(), footer.right_top()], rule);
            text_fit(
                ui,
                pos2(footer.left() + 14., footer.center().y - 7.),
                &summary,
                12.,
                theme::sub(),
                (footer.width() - 28.).max(40.),
            );
        }
        if save {
            let tab = &mut self.editor.tabs[self.editor.active];
            self.notice = match tab.save() {
                Ok(()) => {
                    self.git.refresh(self.ctx.clone(), &self.folder);
                    "Saved".into()
                }
                Err(e) => e.to_string(),
            }
        }
    }

    pub fn terminal_drawer(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(area, 0, theme::chrome());
        p.line_segment(
            [area.left_top(), area.right_top()],
            Stroke::new(1., theme::tint(14)),
        );
        let head_y = area.top() + 18.;
        p.text(
            pos2(area.left() + 16., head_y),
            Align2::LEFT_CENTER,
            "Terminal",
            semi(13.),
            theme::fg(),
        );
        let terminal_label_w = text_width(ui, "Terminal", semi(13.));
        text_fit(
            ui,
            pos2(area.left() + 28. + terminal_label_w, head_y - 8.),
            &self.folder.display().to_string(),
            12.,
            theme::sub(),
            area.width() - if self.terminal.active() { 344. } else { 210. },
        );

        let mut x = area.right() - 18.;
        let mut clicked = None;
        let open_tip = format!("Open {} in this folder", platform::TERMINAL_NAME);
        for (icon, tip, action) in [
            ('\u{e711}', "Close terminal", 0),
            ('\u{e74d}', "Clear output", 1),
            ('\u{e8a7}', open_tip.as_str(), 2),
        ] {
            if action == 0 && self.terminal_in_panel() {
                continue;
            }
            let r = Rect::from_center_size(pos2(x, head_y), vec2(26., 24.));
            let btn = hit(ui, r, &format!("term_action_{action}")).on_hover_text(tip);
            btn.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
            if btn.clicked() {
                clicked = Some(action);
            }
            art::glyph_resp(
                ui,
                r.center(),
                icon,
                if action == 0 { 10. } else { 12. },
                theme::fg2(),
                &btn,
            );
            x -= 30.;
        }
        if self.terminal.active() {
            let interrupt = rect(pos2(x - 64., head_y - 12.), 72., 24.);
            if ui
                .place(interrupt, Button::new("Interrupt"))
                .on_hover_text("Send Ctrl+C")
                .clicked()
            {
                self.terminal.interrupt();
            }
            let end = interrupt.translate(vec2(-78., 0.));
            if ui.place(end, Button::new("End shell")).clicked() {
                self.terminal = Default::default();
                self.terminal.open = !self.terminal_in_panel();
            }
        }
        match clicked {
            Some(0) => self.terminal.open = false,
            Some(1) => self.terminal.clear(),
            Some(2) => self.open_terminal(),
            _ => {}
        }

        let input_r = Rect::from_min_max(
            pos2(area.left() + 12., area.bottom() - 42.),
            pos2(area.right() - 12., area.bottom() - 10.),
        );
        let mut output = child(
            ui,
            Rect::from_min_max(
                pos2(area.left() + 16., area.top() + 36.),
                pos2(area.right() - 12., input_r.top() - 6.),
            ),
            "term_out",
        );
        ScrollArea::vertical()
            .stick_to_bottom(true)
            .show(&mut output, |ui| {
                ui.set_width(ui.available_width());
                let empty = self.terminal.output.is_empty();
                ui.add(
                    Label::new(
                        RichText::new(if empty {
                            "Enter a command to start a shell in this folder."
                        } else {
                            &self.terminal.output
                        })
                        .monospace()
                        .size(12.5)
                        .color(if empty { theme::sub() } else { theme::fg2() }),
                    )
                    .wrap()
                    .selectable(true),
                );
            });

        pill(ui, input_r);
        p.text(
            pos2(input_r.left() + 14., input_r.center().y),
            Align2::LEFT_CENTER,
            ">",
            FontId::monospace(13.),
            theme::primary(),
        );
        let resp = ui.place(
            Rect::from_min_max(
                pos2(input_r.left() + 30., input_r.top() + 5.),
                pos2(input_r.right() - 12., input_r.bottom() - 5.),
            ),
            TextEdit::singleline(&mut self.terminal.input)
                .id_salt(("terminal", self.chat.tab_id))
                .frame(Frame::NONE)
                .font(FontId::monospace(13.))
                .hint_text(RichText::new("Type a command and press Enter").color(theme::sub())),
        );
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.terminal.submit(self.ctx.clone(), &self.folder);
            resp.request_focus();
        }
    }
}

#[test]
fn jump_to_line_counts_characters_and_clamps_stale_hits() {
    let code = "àβ\r\nline\n";
    assert_eq!(line_cursor(code, 2).primary, text::CCursor::new(4));
    assert_eq!(line_cursor(code, 9).primary, text::CCursor::new(code.chars().count()));
}

#[test]
fn another_edit_is_not_overwritten() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("demo.rs");
    fs::write(&file, "before")?;
    let mut tab = Tab::read(file.clone())?;
    tab.content = "after".into();
    tab.save()?;
    assert_eq!(fs::read_to_string(&file)?, "after");
    fs::write(&file, "external")?;
    tab.content = "mine".into();
    assert!(tab.save().is_err());
    assert_eq!(fs::read_to_string(&file)?, "external");
    Ok(())
}

#[cfg(test)]
mod icon_preview {
    use super::*;
    use crate::chat::turns::{hex, svg};

    /// Draws the file tree and code blocks into SVG files.
    #[test]
    #[ignore = "writes preview images"]
    fn icon_preview() {
        let out = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
        let home = tempfile::tempdir().unwrap();
        for name in ["src/main.rs", ".github/a.yml", "assets/x", "docs/x", "node_modules/x", "tests/x", "other/x"] {
            let path = home.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        for name in "Cargo.toml app.py index.tsx style.css package.json Dockerfile README.md .gitignore LICENSE go.mod             logo.svg a.cs main.cpp Program.java x.lua data.sql run.ps1 index.html a.test.ts notes.txt scene.blend"
            .split_whitespace()
        {
            fs::write(home.path().join(name), "").unwrap();
        }
        let text = "```rust
fn main() {}
```
```python
print(1)
```
```tsx
<App/>
```
```bash
ls
```
```
plain
```";
        let mut page = String::new();
        for (at, id) in [theme::ThemeId::DesktopDark, theme::ThemeId::DesktopLight].into_iter().enumerate() {
            theme::set(id);
            let ctx = Context::default();
            ctx.set_fonts(crate::font_definitions());
            let mut editor = Editor::default();
            let area = rect(Pos2::ZERO, 700., 720.);
            let mut textures = HashMap::new();
            let mut shapes = Vec::new();
            ctx.data_mut(|data| data.insert_temp(Id::unique(("explorer_folder", home.path().join("src").as_path())), true));
            for k in 0..4 {
                let input = RawInput { time: Some(k as f64), screen_rect: Some(area), ..Default::default() };
                let mut scene = ctx.run_ui(input, |ui| {
                    let mut tree = child(ui, rect(pos2(10., 10.), 250., 700.), "tree");
                    tree.spacing_mut().item_spacing.y = 0.;
                    editor.files(&mut tree, home.path(), "").unwrap();
                    let mut chat = child(ui, rect(pos2(290., 10.), 390., 700.), "chat");
                    crate::chat_markdown::show(&mut chat, text, theme::fg());
                });
                for (id, delta) in scene.textures_delta.set.iter().flat_map(|(id, all)| all.iter().map(move |delta| (id, delta))) {
                    let epaint::ImageData::Color(image) = &delta.image;
                    let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                    let [w, h] = image.resolution().map(|side| side as u32);
                    let mut png = std::io::Cursor::new(Vec::new());
                    let picture = image::RgbaImage::from_raw(w, h, bytes).unwrap();
                    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
                    textures.insert(*id, crate::voice::b64_encode(png.get_ref()));
                }
                scene.textures_delta.clear();
                shapes = std::mem::take(&mut scene.shapes);
            }
            page += &format!("<g transform='translate({} 0)'><rect width='700' height='720' fill='{}'/>", at * 710, hex(theme::bg()));
            for clipped in &shapes {
                let texture = clipped.shape.texture_id();
                if let Some(png) = textures.get(&texture).filter(|_| texture != TextureId::default()) {
                    let r = clipped.shape.visual_bounding_rect();
                    page += &format!(
                        "<image x='{}' y='{}' width='{}' height='{}' href='data:image/png;base64,{png}'/>",
                        r.left(), r.top(), r.width(), r.height()
                    );
                } else {
                    svg(&clipped.shape, &mut page);
                }
            }
            page += "</g>";
        }
        let page = format!("<svg xmlns='http://www.w3.org/2000/svg' width='1410' height='720'>{page}</svg>");
        fs::write(out.join("icons.svg"), page).unwrap();
    }
}
