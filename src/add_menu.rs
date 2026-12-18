//! The composer's + menu, like the Devin app's: attach files, or add workspace files, folders,
//! Git changes, MCP servers, skills, earlier conversations and terminal output as context.
use super::*;
use containers::menu::{MenuConfig, SubMenu};
use std::{path::Path, time::Instant};
use tools_view::ToolsTab;

/// Attachments are text context, so each one stays under this size.
const MAX_ATTACHMENT: usize = 200_000;
/// Rows shown in the Files and Directories lists.
const MAX_ROWS: usize = 60;

/// Workspace files and folders, refreshed when the folder changes or the list is a few seconds old.
#[derive(Default)]
pub struct ContextIndex {
    folder: PathBuf,
    built: Option<Instant>,
    files: Vec<String>,
    dirs: Vec<String>,
    pub query: String,
}

impl ContextIndex {
    fn refresh(&mut self, folder: &Path) {
        let fresh = self.built.is_some_and(|t| t.elapsed().as_secs() < 15);
        if fresh && self.folder == folder {
            return;
        }
        self.folder = folder.to_path_buf();
        self.built = Some(Instant::now());
        self.files = workspace_files(folder);
        self.dirs = self
            .files
            .iter()
            .filter_map(|f| f.rsplit_once('/').map(|(dir, _)| dir.to_owned()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
    }

    fn matching<'a>(&self, list: &'a [String]) -> Vec<&'a String> {
        let query = self.query.to_lowercase();
        list.iter()
            .filter(|path| path.to_lowercase().contains(&query))
            .take(MAX_ROWS)
            .collect()
    }
}

pub(super) fn workspace_files(folder: &Path) -> Vec<String> {
    // NUL delimiters prevent Git from quoting spaces, Unicode and control characters.
    git::run_cmd(
        "git",
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        folder,
    )
    .map(|out| out.split_terminator('\0').map(str::to_owned).collect())
    .unwrap_or_else(|| walk(folder))
}

/// Files under `root` outside Git: a few levels deep, skipping hidden and build folders.
fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut pending = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            if path.is_dir() {
                if depth < 4 {
                    pending.push((path, depth + 1));
                }
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
            if out.len() >= 5000 {
                return out;
            }
        }
    }
    out.sort();
    out
}

/// Keeps the end of long text (the newest terminal output) within the attachment limit.
fn tail(text: &str) -> String {
    let mut start = text.len().saturating_sub(MAX_ATTACHMENT);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_owned()
}

/// Keeps the start of long text (a diff or commit) within the attachment limit.
fn head(text: &str) -> String {
    let mut end = text.len().min(MAX_ATTACHMENT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

fn menu_item(ui: &mut Ui, icon: char, label: &str, has_sub: bool) -> Response {
    let (r, resp) = hover_row(ui, 30.);
    let color = if resp.hovered() { theme::fg() } else { theme::fg2() };
    art::glyph_resp(ui, pos2(r.left() + 16., r.center().y), icon, 13., color, &resp);
    ui.painter().text(
        pos2(r.left() + 34., r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        theme::fg(),
    );
    if has_sub {
        art::chevron(ui.painter(), pos2(r.right() - 12., r.center().y), vec2(1., 0.), theme::sub());
    }
    resp
}

/// What the user picked in the + menu. Applied after the menu closes.
enum Pick {
    AttachFiles,
    File(String),
    Directory(String),
    WorkingChanges,
    Commit(String, String),
    Mention(String),
    Skill(String),
    ManageMcp,
    Conversation(Entry),
    Terminal,
}

impl App {
    /// The + button's menu. `anchor` is the button's response.
    pub fn add_menu(&mut self, anchor: &Response) {
        // Lists keep the menu open while typing in their search box and close it on a pick.
        let searchable = || {
            MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        };
        let mut pick = None;
        motion::menu(anchor, 230., |ui| {
            if menu_item(ui, '\u{e723}', "Attach files", false).clicked() {
                pick = Some(Pick::AttachFiles);
            }
            ui.separator();
            let files_btn = menu_item(ui, '\u{e8a5}', "Files", true);
            SubMenu::new()
                .config(searchable())
                .show(ui, &files_btn, |ui| {
                    self.context.refresh(&self.folder);
                    let files = self.context.files.clone();
                    pick = pick
                        .take()
                        .or(self.path_list(ui, &files, '\u{e8a5}', Pick::File));
                });
            let dirs_btn = menu_item(ui, '\u{e8b7}', "Directories", true);
            SubMenu::new()
                .config(searchable())
                .show(ui, &dirs_btn, |ui| {
                    self.context.refresh(&self.folder);
                    let dirs = self.context.dirs.clone();
                    pick = pick
                        .take()
                        .or(self.path_list(ui, &dirs, '\u{e8b7}', Pick::Directory));
                });
            let git_btn = menu_item(ui, '\u{f8f0}', "Git", true);
            SubMenu::new().show(ui, &git_btn, |ui| {
                if !self.git.info.is_repo {
                    ui.label(RichText::new("Not a Git repository").color(theme::sub()));
                    return;
                }
                if ui.button("Working changes").clicked() {
                    pick = Some(Pick::WorkingChanges);
                }
                if !self.git.info.commits.is_empty() {
                    ui.separator();
                }
                ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                    for commit in self.git.info.commits.iter().take(20) {
                        let label = format!("{}  {}", commit.hash, commit.subject);
                        if ui
                            .add(Button::new(label).truncate())
                            .on_hover_text(&commit.when)
                            .clicked()
                        {
                            pick = Some(Pick::Commit(commit.hash.clone(), commit.subject.clone()));
                        }
                    }
                });
            });
            let mcp_btn = menu_item(ui, '\u{e90f}', "MCP servers", true);
            SubMenu::new().show(ui, &mcp_btn, |ui| {
                if self.hub.mcp_servers.is_empty() {
                    ui.label(RichText::new("No MCP servers").color(theme::sub()));
                }
                for server in &self.hub.mcp_servers {
                    if ui.button(&server.id).on_hover_text(&server.status).clicked() {
                        pick = Some(Pick::Mention(format!("Use the `{}` MCP server.", server.id)));
                    }
                }
                ui.separator();
                if ui.button("Manage MCP servers...").clicked() {
                    pick = Some(Pick::ManageMcp);
                }
            });
            let skills_btn = menu_item(ui, '\u{e8b7}', "Skills", true);
            SubMenu::new().show(ui, &skills_btn, |ui| {
                if self.hub.skills.is_empty() {
                    ui.label(RichText::new("No skills found").color(theme::sub()));
                }
                ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                    for skill in &self.hub.skills {
                        if ui
                            .button(format!("/{}", skill.name))
                            .on_hover_text(&skill.description)
                            .clicked()
                        {
                            pick = Some(Pick::Skill(skill.name.clone()));
                        }
                    }
                });
            });
            let conv_btn = menu_item(ui, '\u{e8bd}', "Conversations", true);
            SubMenu::new().show(ui, &conv_btn, |ui| {
                let earlier: Vec<Entry> = self
                    .entries()
                    .into_iter()
                    .filter(|e| !matches!(e.sel, Selection::Draft(_)))
                    .take(20)
                    .collect();
                if earlier.is_empty() {
                    ui.label(RichText::new("No conversations yet").color(theme::sub()));
                }
                ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                    for entry in earlier {
                        if ui
                            .add(Button::new(&entry.title).truncate())
                            .on_hover_text(&entry.when)
                            .clicked()
                        {
                            pick = Some(Pick::Conversation(entry));
                        }
                    }
                });
            });
            if menu_item(ui, '\u{e756}', "Terminal", false).clicked() {
                pick = Some(Pick::Terminal);
            }
            if pick.is_some() {
                ui.close();
            }
        });
        if let Some(pick) = pick {
            self.apply_pick(pick);
        }
    }

    /// Search box and matching paths for the Files and Directories submenus.
    fn path_list(
        &mut self,
        ui: &mut Ui,
        list: &[String],
        icon: char,
        make: fn(String) -> Pick,
    ) -> Option<Pick> {
        let width = 300.;
        ui.set_min_width(width);
        ui.set_max_width(width);
        let (r, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
        search_field(ui, r, &mut self.context.query, "Search").request_focus();
        ui.add_space(4.);
        let matches = self.context.matching(list);
        if matches.is_empty() {
            ui.add_space(4.);
            ui.label(RichText::new("No matches").size(12.5).color(theme::sub()));
            return None;
        }
        let mut picked = None;
        ScrollArea::vertical()
            .auto_shrink([false, true])
            .max_height(280.)
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 1.;
                for path in matches {
                    let (row_r, resp) = hover_row(ui, 28.);
                    let color = if resp.hovered() { theme::fg() } else { theme::fg2() };
                    art::glyph_resp(ui, pos2(row_r.left() + 14., row_r.center().y), icon, 12.5, color, &resp);
                    let (name, parent) = match path.rsplit_once('/') {
                        Some((dir, leaf)) => (leaf, Some(dir)),
                        None => (path.as_str(), None),
                    };
                    let name_font = FontId::proportional(13.);
                    let name_avail = (row_r.width() - 36.).max(40.);
                    let name_w = text_width(ui, name, name_font.clone()).min(name_avail);
                    centered_label(
                        ui,
                        pos2(row_r.left() + 30., row_r.center().y),
                        name,
                        name_font,
                        theme::fg(),
                        name_w,
                    );
                    if let Some(dir) = parent {
                        let dir_x = row_r.left() + 30. + name_w + 8.;
                        let dir_avail = row_r.right() - dir_x - 8.;
                        if dir_avail > 28. {
                            centered_label(
                                ui,
                                pos2(dir_x, row_r.center().y),
                                dir,
                                FontId::proportional(11.5),
                                theme::sub(),
                                dir_avail,
                            );
                        }
                    }
                    if resp.on_hover_text(path.as_str()).clicked() {
                        picked = Some(make(path.clone()));
                    }
                }
            });
        picked
    }

    fn apply_pick(&mut self, pick: Pick) {
        self.context.query.clear();
        match pick {
            Pick::AttachFiles => self.attach_file(),
            Pick::File(rel) => self.attach_path(&self.folder.join(&rel), rel),
            Pick::Directory(dir) => {
                let prefix = format!("{dir}/");
                let listing: Vec<&str> = self
                    .context
                    .files
                    .iter()
                    .filter(|f| f.starts_with(&prefix))
                    .map(String::as_str)
                    .collect();
                let body = format!(
                    "Directory {prefix} in {}:\n{}",
                    self.folder.display(),
                    listing.join("\n")
                );
                self.attachments.push((prefix, head(&body).into()));
            }
            Pick::WorkingChanges => {
                match git::run_cmd("git", &["diff", "HEAD"], &self.folder) {
                    Some(diff) if !diff.trim().is_empty() => {
                        self.attachments.push(("git diff".into(), head(&diff).into()))
                    }
                    _ => self.notice = "No uncommitted changes".into(),
                }
            }
            Pick::Commit(hash, subject) => {
                match git::run_cmd("git", &["show", "--stat", "--patch", &hash], &self.folder) {
                    Some(show) => self
                        .attachments
                        .push((format!("commit {hash} {subject}"), head(&show).into())),
                    None => self.notice = format!("Could not read commit {hash}"),
                }
            }
            Pick::Mention(text) => {
                if !self.draft.is_empty() && !self.draft.ends_with(char::is_whitespace) {
                    self.draft.push(' ');
                }
                self.draft.push_str(&text);
                self.focus_prompt = true;
            }
            Pick::Skill(name) => {
                self.draft = format!("/{name} {}", self.draft.trim_start());
                self.focus_prompt = true;
            }
            Pick::ManageMcp => self.open_tools(ToolsTab::Mcp),
            Pick::Conversation(entry) => {
                let id = match &entry.sel {
                    Selection::Remote(id) | Selection::Cloud(id) | Selection::Aicore(id) => id.clone(),
                    Selection::Draft(_) => String::new(),
                };
                let body = format!(
                    "Earlier Devin session\nTitle: {}\nSession ID: {id}\nFolder: {}\nLast activity: {}\n{}",
                    entry.title,
                    entry.cwd.display(),
                    entry.when,
                    entry.hint
                );
                self.attachments
                    .push((format!("conversation: {}", entry.title), body.into()));
            }
            Pick::Terminal => {
                if self.terminal.output.trim().is_empty() {
                    self.terminal.open = true;
                    self.notice = "Run a command in the terminal, then attach its output.".into();
                } else {
                    self.attachments
                        .push(("terminal output".into(), tail(&self.terminal.output).into()));
                }
            }
        }
    }
}

#[test]
fn clips_long_text_on_char_boundaries() {
    let text = "é".repeat(MAX_ATTACHMENT);
    assert!(head(&text).len() <= MAX_ATTACHMENT && tail(&text).len() <= MAX_ATTACHMENT);
    assert_eq!(head("short"), "short");
    assert_eq!(tail("short"), "short");
}
