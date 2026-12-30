//! The composer's + menu, like the Devin app's: attach files, or add workspace files, folders,
//! Git changes, MCP servers, skills, earlier conversations and terminal output as context.
use super::*;
use crate::attachments::Content;
use std::path::Path;
use tools_view::ToolsTab;

/// Attachments are text context, so each one stays under this size.
const MAX_ATTACHMENT: usize = 200_000;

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
    Directory,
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
        let mut pick = None;
        motion::menu(anchor, 230., |ui| {
            if menu_item(ui, '\u{e723}', "Attach files", false).clicked() {
                pick = Some(Pick::AttachFiles);
            }
            ui.separator();
            if menu_item(ui, '\u{e8a5}', "Files", false).clicked() {
                pick = Some(Pick::AttachFiles);
            }
            if menu_item(ui, '\u{e8b7}', "Directories", false).clicked() {
                pick = Some(Pick::Directory);
            }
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

    fn attach_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_directory(&self.folder)
            .pick_folder()
        else {
            return;
        };
        self.attach_directory(dir);
    }

    pub(super) fn attach_directory(&mut self, dir: PathBuf) {
        let label = dir
            .strip_prefix(&self.folder)
            .ok()
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| format!("{}/", rel.to_string_lossy().replace('\\', "/")))
            .unwrap_or_else(|| {
                let name = dir.file_name().unwrap_or_default().to_string_lossy();
                if name.is_empty() {
                    dir.display().to_string()
                } else {
                    format!("{name}/")
                }
            });
        let title = format!("Directory {label} in {}", dir.display());
        let content = Content::load(&self.ctx, move || {
            let listing = workspace_files(&dir);
            Ok(if listing.is_empty() {
                format!("{title}\n(empty)")
            } else {
                head(&format!("{title}\n{}", listing.join("\n")))
            })
        });
        self.attachments.push((label, content));
    }

    fn apply_pick(&mut self, pick: Pick) {
        match pick {
            Pick::AttachFiles => self.attach_file(),
            Pick::Directory => self.attach_folder(),
            Pick::WorkingChanges => {
                let folder = self.folder.clone();
                let content = Content::load(&self.ctx, move || {
                    git::run_cmd("git", &["diff", "HEAD"], &folder)
                        .filter(|diff| !diff.trim().is_empty())
                        .map(|diff| head(&diff))
                        .ok_or_else(|| "No uncommitted changes".into())
                });
                self.attachments.push(("git diff".into(), content));
            }
            Pick::Commit(hash, subject) => {
                let folder = self.folder.clone();
                let label = format!("commit {hash} {subject}");
                let content = Content::load(&self.ctx, move || {
                    git::run_cmd("git", &["show", "--stat", "--patch", &hash], &folder)
                        .map(|show| head(&show))
                        .ok_or_else(|| format!("Could not read commit {hash}"))
                });
                self.attachments.push((label, content));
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
                    "{}\nTitle: {}\nSession ID: {id}\nFolder: {}\nLast activity: {}\n{}",
                    guest::word("Earlier Devin session", "Earlier session"),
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
