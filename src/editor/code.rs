use super::*;
use similar::{ChangeTag, TextDiff};
use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};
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
    job: Arc<text::LayoutJob>,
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
            job: Arc::new(job),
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

// Keep TextEdit's full source, selection and cursor offsets, but share the
// geometry of offscreen monospace lines instead of caching a mesh per line.
// Preserve tab stops, CRLF and non-ASCII glyphs. When wrapping is enabled
// also keep punctuation and spaces so that egui picks the same breakpoints.
fn layout_lines(ui: &Ui, job: Arc<text::LayoutJob>, width: f32) -> Arc<Galley> {
    let ppp = ui.pixels_per_point();
    let top = ui.next_widget_position().y;
    let clip = ui.clip_rect().expand(80.);
    let mut y = 0.;
    let mut offset = 0;
    let mut lines = Vec::new();
    let mut pattern = String::new();
    let mut patterns = HashMap::new();
    ui.fonts_mut(|fonts| {
        for line in job.text.split('\n') {
            let start = offset;
            let end = start + line.len();
            offset = end + 1;
            let mut shared = None;
            if !clip.y_range().contains(top + y) && line.len() <= 512 {
                pattern.clear();
                pattern.extend(line.chars().map(|c| match c {
                    ' '..='~' if width.is_infinite() => ' ',
                    'a'..='z' | 'A'..='Z' | '0'..='9' => 'x',
                    _ => c,
                }));
                let geometry = if let Some(geometry) = patterns.get(&pattern) {
                    Arc::clone(geometry)
                } else {
                    let mut row = text::LayoutJob::simple_format(
                        pattern.clone(),
                        job.sections[0].format.clone(),
                    );
                    row.keep_trailing_whitespace = true;
                    row.wrap.max_width = width;
                    let geometry = fonts.layout_job(row);
                    patterns.insert(pattern.clone(), Arc::clone(&geometry));
                    geometry
                };
                // A wrapped paragraph may start above the clip and still be visible.
                if top + y + geometry.size().y < clip.top() || top + y > clip.bottom() {
                    shared = Some(geometry);
                }
            }
            let galley = shared.unwrap_or_else(|| {
                let mut row = text::LayoutJob {
                    keep_trailing_whitespace: true,
                    ..Default::default()
                };
                row.wrap.max_width = width;
                let first = job
                    .sections
                    .partition_point(|s| s.byte_range.end.0 <= start);
                for section in &job.sections[first..] {
                    let range = &section.byte_range;
                    if range.start.0 >= end {
                        break;
                    }
                    let span = range.start.0.max(start)..range.end.0.min(end);
                    row.append(&job.text[span], 0., section.format.clone());
                }
                if row.sections.is_empty() {
                    row.append("", 0., job.sections[0].format.clone());
                }
                fonts.layout_job(row)
            });
            let last = galley.rows.last().unwrap();
            y = ((y + last.pos.y) * ppp).round() / ppp + last.size.y;
            lines.push(galley);
        }
    });
    Arc::new(Galley::concat(job, &lines, ppp))
}

const LARGE_FILE: usize = 16 * 1024;

/// egui's painter applies opacity by cloning every shared row to tint its
/// vertices. Fade large files at tessellation time instead.
pub(super) fn show_editor(
    ui: &mut Ui,
    editor: TextEdit<'_>,
    bytes: usize,
) -> text_edit::TextEditOutput {
    let opacity = ui.opacity();
    if bytes < LARGE_FILE || opacity == 1. || opacity == 0. {
        return editor.show(ui);
    }
    let layer = ui.layer_id();
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    ui.set_opacity(1.);
    let output = editor.show(ui);
    ui.set_opacity(opacity);
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in start.0..list.next_idx().0 {
            list.mutate_shape(layers::ShapeIdx(i), |entry| match &mut entry.shape {
                Shape::Text(text) => text.opacity_factor *= opacity,
                shape => epaint::shape_transform::adjust_colors(shape, move |color| {
                    if *color != Color32::PLACEHOLDER {
                        *color = color.gamma_multiply(opacity);
                    }
                }),
            });
        }
    });
    output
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
        let snapshot = self.ready.as_ref().filter(|s| s.job.text == content);
        if content.len() >= LARGE_FILE && !ui.ctx().has_accesskit_node(accesskit_root_id()) {
            let job = snapshot.map_or_else(
                || Arc::new(plain(content, size, theme::is_light())),
                |s| Arc::clone(&s.job),
            );
            return layout_lines(ui, job, width);
        }
        let mut job = snapshot.map_or_else(
            || plain(content, size, theme::is_light()),
            |s| (*s.job).clone(),
        );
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

    fn editor_context() -> Context {
        let context = Context::default();
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            "Plex".into(),
            FontData::from_static(include_bytes!("../../assets/IBMPlexMono-Regular.ttf")).into(),
        );
        fonts.families.insert(font(13.).family, vec!["Plex".into()]);
        context.set_fonts(fonts);
        context
    }

    #[test]
    fn scrolling_during_fade_paints_the_visible_source_and_shares_hidden_rows() {
        let context = editor_context();
        let mut source = "let answer = 42;\n".repeat(2500);
        let code = CodeView::default();
        let mut output = context.run_ui(RawInput::default(), |ui| {
            ui.set_opacity(0.5);
            ScrollArea::both()
                .max_height(320.)
                .vertical_scroll_offset(19000.)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.add_space(59.);
                        let bytes = source.len();
                        let mut layout = |ui: &Ui, buffer: &dyn TextBuffer, _: f32| {
                            code.layout(ui, buffer.as_str(), 13., f32::INFINITY)
                        };
                        let editor = TextEdit::multiline(&mut source)
                            .code_editor()
                            .frame(Frame::NONE)
                            .layouter(&mut layout);
                        let out = show_editor(ui, editor, bytes);
                        let mut visible = 0;
                        for (index, row) in out.galley.rows.iter().enumerate() {
                            if ui
                                .clip_rect()
                                .y_range()
                                .contains(out.galley_pos.y + row.pos.y)
                            {
                                assert!(index > 950);
                                assert_eq!(row.text(), "let answer = 42;");
                                visible += 1;
                            }
                        }
                        assert!(visible > 5);
                    });
                });
        });
        output.textures_delta.clear();
        let text = output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(text) if text.galley.text() == source => Some(text),
                _ => None,
            })
            .unwrap();
        assert_eq!(text.opacity_factor, 0.5);
        assert!(Arc::ptr_eq(
            &text.galley.rows[0].row,
            &text.galley.rows[1].row
        ));
    }

    #[test]
    fn offscreen_rows_keep_source_cursor_positions_and_visible_highlighting() {
        let context = editor_context();
        let source = "value = 12  # sample\n\treturn 'abc'\r\n\treturn 'città'\r\n".repeat(500);
        let snapshot = Snapshot::build(
            "test.py".into(),
            source.clone(),
            source.clone(),
            true,
            13.,
            false,
        );
        for scale in [1., 1.65] {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut output = context.run_ui(input, |ui| {
                for width in [f32::INFINITY, 115.] {
                    let mut job = (*snapshot.job).clone();
                    job.wrap.max_width = width;
                    let expected = ui.fonts_mut(|f| f.layout_job(job));
                    let top = ui.next_widget_position().y;
                    let clip = Rect::from_min_size(pos2(0., top + 9000.), vec2(700., 500.));
                    ui.set_clip_rect(clip);
                    let actual = layout_lines(ui, Arc::clone(&snapshot.job), width);
                    assert_eq!(actual.text(), source);
                    assert_eq!(actual.rows.len(), expected.rows.len());
                    assert_eq!(actual.size(), expected.size());
                    if width.is_infinite() {
                        assert!(Arc::ptr_eq(&actual.rows[0].row, &actual.rows[3].row));
                        assert!(actual.rows[0].visuals.mesh.vertices.is_empty());
                    }
                    for (row, reference) in actual.rows.iter().zip(&expected.rows) {
                        assert_eq!(row.rect(), reference.rect());
                        assert_eq!(row.ends_with_newline, reference.ends_with_newline);
                        assert_eq!(row.glyphs.len(), reference.glyphs.len());
                        for (glyph, original) in row.glyphs.iter().zip(&reference.glyphs) {
                            assert_eq!(glyph.pos.x, original.pos.x);
                        }
                        if clip.y_range().contains(top + row.pos.y) {
                            assert_eq!(row.text(), reference.text());
                            assert_eq!(row.visuals.mesh, reference.visuals.mesh);
                        }
                    }
                }
            });
            output.textures_delta.clear();
        }
    }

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
