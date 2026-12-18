use super::*;
use similar::{ChangeTag, TextDiff};
use std::{sync::LazyLock, time::Duration};
use syntect::{
    easy::HighlightLines,
    highlighting::{Color, StyleModifier, Theme, ThemeItem},
    parsing::SyntaxSet,
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);

fn palette(light: bool) -> Theme {
    let mut theme = Theme::default();
    theme.settings.foreground = Some(if light { Color::BLACK } else { Color::WHITE });
    for (scope, day, night) in [
        ("comment", 0x008000, 0x81ab69),
        (
            "keyword, storage, constant.language, variable.language",
            0x0000ff,
            0x569cd6,
        ),
        ("keyword.operator", 0x191919, 0xd4d4d4),
        (
            "keyword.control.python, keyword.control.import.python, keyword.control.flow.python",
            0xaf00db,
            0xc586c0,
        ),
        ("string", 0xa31515, 0xce9178),
        ("comment.block.documentation.python", 0xa31515, 0xce9178),
        ("constant.numeric", 0x098658, 0xb5cea8),
        (
            "entity.name.function, support.function, variable.function",
            0x795e26,
            0xdcdcaa,
        ),
        ("entity.name.type, support.type", 0x267f99, 0x4ec9b0),
    ] {
        let [_, r, g, b] = u32::to_be_bytes(if light { day } else { night });
        theme.scopes.push(ThemeItem {
            scope: scope.parse().expect("valid syntax scope"),
            style: StyleModifier {
                foreground: Some(Color { r, g, b, a: 255 }),
                ..Default::default()
            },
        });
    }
    theme
}

#[derive(Default)]
pub(super) struct CodeView {
    ready: Option<Snapshot>,
    pending: Option<Receiver<Snapshot>>,
    language: Option<(PathBuf, String)>,
}

struct Snapshot {
    path: PathBuf,
    original: String,
    light: bool,
    language: String,
    job: text::LayoutJob,
    changes: Vec<LineChange>,
    preview: Option<Comparison>,
}

struct Comparison {
    buffer: String,
    tags: Vec<ChangeTag>,
    hunks: Vec<Hunk>,
}

#[derive(Debug)]
pub(super) struct Hunk {
    start_row: usize,
    old: std::ops::Range<usize>,
    new: std::ops::Range<usize>,
}

impl Hunk {
    pub(super) fn revert(&self, tab: &mut Tab) {
        tab.content
            .replace_range(self.new.clone(), &tab.original[self.old.clone()]);
    }
}

#[derive(Default)]
struct Preview {
    text: String,
    tags: Vec<ChangeTag>,
    hunks: Vec<Hunk>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct LineChange {
    added: bool,
    removed_before: usize,
}

fn changes(original: &str, content: &str, mut preview: Option<&mut Preview>) -> Vec<LineChange> {
    if original == content {
        return Vec::new();
    }
    let old: Vec<_> = original.split_inclusive('\n').collect();
    let new: Vec<_> = content.split_inclusive('\n').collect();
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(50))
        .diff_slices(&old, &new);
    let mut lines = vec![LineChange::default(); content.matches('\n').count() + 1];
    let mut next = 0;
    let (mut old_byte, mut new_byte) = (0, 0);
    for change in diff.iter_all_changes() {
        if let Some(view) = preview.as_deref_mut() {
            // Track byte offsets in the actual buffers, before adding display-only newlines.
            let tag = change.tag();
            if tag != ChangeTag::Equal && view.tags.last().is_none_or(|t| *t == ChangeTag::Equal) {
                view.hunks.push(Hunk {
                    start_row: view.tags.len(),
                    old: old_byte..old_byte,
                    new: new_byte..new_byte,
                });
            }
            if tag != ChangeTag::Insert {
                old_byte += change.value().len();
            }
            if tag != ChangeTag::Delete {
                new_byte += change.value().len();
            }
            if tag != ChangeTag::Equal
                && let Some(hunk) = view.hunks.last_mut()
            {
                hunk.old.end = old_byte;
                hunk.new.end = new_byte;
            }
            // A replaced final line can lack its own newline. Keep the two versions separate.
            if !view.text.is_empty() && !view.text.ends_with('\n') {
                view.text.push('\n');
            }
            view.text.push_str(change.value());
            view.tags.push(change.tag());
        }
        match change.tag() {
            ChangeTag::Delete => {
                let index = next.min(lines.len() - 1);
                lines[index].removed_before += 1;
            }
            ChangeTag::Insert => {
                lines[next].added = true;
                next += 1;
            }
            ChangeTag::Equal => next += 1,
        }
    }
    lines
}

impl Snapshot {
    fn build(
        path: PathBuf,
        original: String,
        content: String,
        light: bool,
        size: f32,
        compare: bool,
    ) -> Self {
        let mut preview = compare.then(Preview::default);
        let changes = changes(&original, &content, preview.as_mut());
        let source = preview
            .as_ref()
            .map_or(content.as_str(), |p| p.text.as_str());
        let set = &*SYNTAXES;
        let extension = path
            .extension()
            .or_else(|| path.file_name())
            .and_then(|s| s.to_str());
        let syntax = extension.and_then(|ext| set.find_syntax_by_extension(ext));
        let mut job = plain(source, size, light);
        // Bound parsing for generated and minified files. They remain fully editable.
        if let Some(syntax) = syntax
            && source.len() <= 256 * 1024
            && source.lines().all(|line| line.len() <= 4096)
        {
            let palette = palette(light);
            let mut parser = HighlightLines::new(syntax, &palette);
            let mut colored = text::LayoutJob {
                keep_trailing_whitespace: true,
                ..Default::default()
            };
            for line in source.split_inclusive('\n') {
                let Ok(tokens) = parser.highlight_line(line, set) else {
                    break;
                };
                for (style, token) in tokens {
                    let Color { r, g, b, .. } = style.foreground;
                    colored.append(
                        token,
                        0.,
                        TextFormat {
                            color: Color32::from_rgb(r, g, b),
                            ..job.sections[0].format.clone()
                        },
                    );
                }
            }
            if !source.is_empty() && colored.text == source {
                job = colored;
            }
        }
        Self {
            path,
            changes,
            preview: preview.map(|view| Comparison {
                buffer: content,
                tags: view.tags,
                hunks: view.hunks,
            }),
            original,
            light,
            language: syntax
                .unwrap_or_else(|| set.find_syntax_plain_text())
                .name
                .clone(),
            job,
        }
    }

    fn matches(&self, tab: &Tab, size: f32, light: bool) -> bool {
        self.path == tab.path
            && self.light == light
            && self.job.sections[0].format.font_id.size == size
            && self.preview.is_some() == tab.compare
            && self
                .preview
                .as_ref()
                .map_or(&self.job.text, |view| &view.buffer)
                == &tab.content
            && self.original == tab.original
    }
}

pub(super) fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("code".into()))
}

fn plain(content: &str, size: f32, light: bool) -> text::LayoutJob {
    let color = if light {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let mut job = text::LayoutJob::simple(content.into(), font(size), color, f32::INFINITY);
    job.keep_trailing_whitespace = true;
    job.sections[0].format.line_height = Some((size * 19. / 13.).round());
    job
}

impl CodeView {
    pub(super) fn prepare(&mut self, ctx: &Context, tab: &Tab, size: f32) {
        let light = theme::is_light();
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(snapshot) => {
                    self.language = Some((snapshot.path.clone(), snapshot.language.clone()));
                    self.ready = Some(snapshot);
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => self.ready = None,
            }
            self.pending = None;
        }
        if self
            .ready
            .as_ref()
            .is_some_and(|s| s.matches(tab, size, light))
        {
            return;
        }

        // One job in flight for the editor. On completion only the latest buffer is requested.
        self.ready = None;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let (path, original, content) =
            (tab.path.clone(), tab.original.clone(), tab.content.clone());
        let compare = tab.compare;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(Snapshot::build(
                path, original, content, light, size, compare,
            ));
            ctx.request_repaint();
        });
    }

    pub(super) fn language(&self, tab: &Tab) -> &str {
        self.language
            .as_ref()
            .filter(|(path, _)| path == &tab.path)
            .map_or("", |(_, name)| name.as_str())
    }

    pub(super) fn preview(&self) -> Option<&str> {
        let snapshot = self.ready.as_ref()?;
        snapshot
            .preview
            .as_ref()
            .map(|_| snapshot.job.text.as_str())
    }

    pub(super) fn layout(
        &self,
        ui: &Ui,
        content: &str,
        size: f32,
        width: f32,
    ) -> std::sync::Arc<Galley> {
        // TextEdit can call us again after accepting input in this same frame.
        let mut job = match &self.ready {
            Some(snapshot) if snapshot.job.text == content => snapshot.job.clone(),
            _ => plain(content, size, theme::is_light()),
        };
        job.wrap.max_width = width;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    pub(super) fn gutter(
        &self,
        ui: &Ui,
        output: &text_edit::TextEditOutput,
        size: f32,
        width: f32,
    ) -> Option<&Hunk> {
        let clip = ui.clip_rect();
        let origin = output.galley_pos;
        let painter = ui.painter();
        let numbers = font(size);
        let mut number = 1;
        let mut removed = 0;
        let mut first = true;
        let snapshot = self
            .ready
            .as_ref()
            .filter(|s| s.job.text == output.galley.text());
        let changes = snapshot.map_or(&[][..], |s| s.changes.as_slice());
        let preview = snapshot.and_then(|s| s.preview.as_ref());
        for row in &output.galley.rows {
            let rect = row.rect().translate(origin.to_vec2());
            if rect.top() > clip.bottom() {
                break;
            }
            let tag = preview
                .and_then(|p| p.tags.get(number - 1))
                .copied()
                .unwrap_or(ChangeTag::Equal);
            if rect.bottom() >= clip.top() {
                let line = Rect::from_x_y_ranges((origin.x - width)..=clip.right(), rect.y_range());
                if tag != ChangeTag::Equal {
                    let added = tag == ChangeTag::Insert;
                    stripe(painter, line, added);
                    if first {
                        if let Some(view) = preview
                            && let Ok(i) = view
                                .hunks
                                .binary_search_by_key(&(number - 1), |h| h.start_row)
                        {
                            let button = Rect::from_center_size(
                                pos2(origin.x - 48., rect.center().y),
                                vec2(38., rect.height()),
                            );
                            let resp = ui
                                .interact(button, ui.scope_id().with(("revert", i)), Sense::click())
                                .on_hover_text("Restore this block from the last save")
                                .on_hover_cursor(CursorIcon::PointingHand);
                            painter.text(button.center(), Align2::CENTER_CENTER, "Undo",
                                FontId::proportional(11.), theme::fg2());
                            if resp.clicked() {
                                return Some(&view.hunks[i]);
                            }
                        }
                        painter.text(
                            pos2(origin.x - 6., rect.center().y),
                            Align2::CENTER_CENTER,
                            if added { "+" } else { "-" },
                            numbers.clone(),
                            if added { theme::green() } else { theme::red() },
                        );
                    }
                } else if preview.is_none()
                    && let Some(change) = changes.get(number - 1)
                {
                    if change.added {
                        stripe(painter, line, true);
                    }
                    if first && change.removed_before > 0 {
                        let marker = Rect::from_min_size(line.min, vec2(14., 3.));
                        painter.rect_filled(marker, 0, theme::red());
                        ui.interact(
                            marker.expand(3.),
                            ui.scope_id().with(("removed", number)),
                            Sense::hover(),
                        )
                        .on_hover_text(format!("Removed lines: {}", change.removed_before));
                    }
                }
                if first && tag == ChangeTag::Equal {
                    painter.text(
                        pos2(
                            origin.x - if width < 70. { 26. } else { 20. },
                            rect.center().y,
                        ),
                        Align2::RIGHT_CENTER,
                        (number - removed).to_string(),
                        numbers.clone(),
                        if theme::is_light() {
                            Color32::from_gray(165)
                        } else {
                            theme::sub()
                        },
                    );
                }
            }
            first = row.ends_with_newline;
            if first {
                removed += usize::from(tag == ChangeTag::Delete);
                number += 1;
            }
        }
        None
    }
}

pub(super) fn stripe(painter: &Painter, row: Rect, added: bool) {
    let color = match (theme::is_light(), added) {
        (true, true) => Color32::from_rgb(46, 160, 67),
        (true, false) => Color32::from_rgb(248, 81, 73),
        (false, true) => theme::green(),
        (false, false) => theme::red(),
    };
    painter.rect_filled(row, 0, color.gamma_multiply(0.13));
    painter.rect_filled(
        Rect::from_min_size(row.min, vec2(2., row.height())),
        0,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_preserves_unicode_whitespace_and_multiline_strings() {
        let source = "message = '''è\n🦀'''  \r\n# comment\nn = 123\n";
        for light in [true, false] {
            let snapshot = Snapshot::build(
                "test.py".into(),
                source.into(),
                source.into(),
                light,
                14.,
                false,
            );
            assert_eq!(snapshot.language, "Python");
            let job = snapshot.job;
            assert_eq!(job.text, source);
            let color = |token: &str| {
                let index = source.find(token).unwrap();
                job.sections
                    .iter()
                    .find(|s| s.byte_range.contains(&index.into()))
                    .unwrap()
                    .format
                    .color
            };
            assert_eq!(color("è"), color("🦀"));
            assert_ne!(color("comment"), color("123"));
            assert_ne!(color("123"), color("message"));
        }
    }

    #[test]
    fn hunks_revert_separately_without_changing_line_endings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.txt");
        fs::write(&path, "È\r\nstable\r\nlast").unwrap();
        let mut tab = Tab::read(path.clone()).unwrap();
        tab.content = "New\r\nstable\r\n".into();
        let mut view = Preview::default();
        changes(&tab.original, &tab.content, Some(&mut view));
        assert_eq!(view.hunks.len(), 2);
        view.hunks[1].revert(&mut tab);
        assert_eq!(tab.content, "New\r\nstable\r\nlast");
        view.hunks[0].revert(&mut tab);
        assert!(!tab.dirty());
        assert_eq!(fs::read_to_string(path).unwrap(), tab.original);
    }

    #[test]
    fn changes_track_current_lines_including_deletions_at_eof() {
        let lines = changes("old\nunchanged\nlast", "new\nunchanged\n", None);
        assert_eq!(
            lines[0],
            LineChange {
                added: true,
                removed_before: 1
            }
        );
        assert_eq!(lines[1], LineChange::default());
        assert_eq!(lines[2].removed_before, 1);
        assert_eq!(changes("a\nb", "a\nb", None), vec![]);
        assert_eq!(changes("x", "", None)[0].removed_before, 1);
        let mut preview = Preview::default();
        changes("old", "new", Some(&mut preview));
        assert_eq!(preview.text, "old\nnew");
        assert_eq!(preview.tags, [ChangeTag::Delete, ChangeTag::Insert]);
    }
}
