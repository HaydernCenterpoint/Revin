//! GitHub-flavored Markdown shared by the transcript and bot conversations.
use super::*;
use markdown::{
    ParseOptions,
    mdast::{AlignKind, Node, Table},
};
use std::{ops::Range, path::{Path, PathBuf}, sync::Arc};

fn document(ui: &Ui, body: &str) -> Option<Arc<Node>> {
    let key = Id::unique(("markdown", body));
    ui.data_mut(|data| data.get_temp_mut_or_insert_with(key, || {
        markdown::to_mdast(body, &ParseOptions::gfm()).ok().map(Arc::new)
    }).clone())
}

fn body_style(color: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::proportional(text_size()),
        color,
        line_height: Some((text_size() * 1.54).round()),
        ..Default::default()
    }
}

static TEXT_SIZE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(13);
static LINKS_IN_APP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn text_size() -> f32 {
    TEXT_SIZE.load(std::sync::atomic::Ordering::Relaxed) as f32
}

pub(super) fn set_text_size(size: f32) {
    let size = size.clamp(12., 18.) as u8;
    TEXT_SIZE.store(size, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn set_links_in_app(on: bool) {
    LINKS_IN_APP.store(on, std::sync::atomic::Ordering::Relaxed);
}

// Size short bot messages to their formatted text. Full blocks (tables, lists,
// code) need the available bubble width for their own column and margin layout.
pub(super) fn bubble_width(ui: &Ui, body: &str, max_width: f32) -> f32 {
    let doc = document(ui, body);
    let Some(Node::Root(root)) = doc.as_deref() else {
        return max_width;
    };
    let mut width = 14_f32;
    for node in &root.children {
        if !matches!(node, Node::Paragraph(_)) {
            return max_width;
        }
        let mut paragraph = Paragraph::default();
        paragraph.append(node, body_style(theme::fg()));
        paragraph.job.wrap.max_width = max_width;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(paragraph.job));
        width = width.max(galley.size().x + 4.);
    }
    width.min(max_width)
}

/// Where paths in messages start from: the project of the session that is drawn next.
pub(super) fn set_folder(ctx: &Context, folder: &Path) {
    ctx.data_mut(|data| data.insert_temp(folder_id(), folder.to_owned()));
}

fn folder_id() -> Id {
    Id::unique("markdown_folder")
}

pub(super) fn show(ui: &mut Ui, body: &str, color: Color32) {
    show_parts(ui, body, color, None);
}

/// Text that is still being written. The last `fade` characters are coming in.
pub(super) fn show_live(ui: &mut Ui, body: &str, color: Color32, fade: usize) {
    show_parts(ui, body, color, Some(fade));
}

fn show_parts(ui: &mut Ui, body: &str, color: Color32, live: Option<usize>) {
    /// Blocks this far outside the view are not drawn.
    const MARGIN: f32 = 500.;
    let parts = stream::segments(body);
    let count = parts.len();
    let gap = 3.;
    let view = ui.clip_rect().expand(MARGIN);
    let state = (ui.available_width().to_bits(), ui.pixels_per_point().to_bits(), text_size() as u32, appearance::revision());
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        for (i, part) in parts.into_iter().enumerate() {
            let last = i + 1 == count;
            let live = live.filter(|_| last);
            // Long replies: far blocks only keep their place.
            let known = Id::unique(("markdown_height", part, state));
            if live.is_none()
                && count > 6
                && let Some(height) = ui.data(|data| data.get_temp::<f32>(known))
            {
                ui.data_mut(|data| data.insert_temp(known, height));
                let top = ui.next_widget_position().y;
                if top > view.bottom() || top + height < view.top() {
                    ui.allocate_exact_size(vec2(1., height), Sense::hover());
                    continue;
                }
            }
            let top = ui.next_widget_position().y;
            let drawn = ui.push_id(("part", i), |ui| match live {
                Some(fade) => show_part(ui, &stream::mend(part), color, i == 0, fade, stream::in_fence(part)),
                None => show_part(ui, part, color, i == 0, 0, false),
            });
            if live.is_none() && count > 6 {
                let height = drawn.response.rect.bottom() - top;
                ui.data_mut(|data| data.insert_temp(known, height));
            }
        }
    });
}

/// `fade` characters at the end are new, and `open` says that the code at the end is not all here.
fn show_part(ui: &mut Ui, body: &str, color: Color32, first: bool, fade: usize, open: bool) {
    let doc = document(ui, body);
    let Some(Node::Root(root)) = doc.as_deref() else {
        ui.add(
            Label::new(RichText::new(body).color(color))
                .wrap()
                .selectable(true),
        );
        return;
    };
    if !first && let Some(node) = root.children.first() {
        ui.add_space(space_above(node));
    }
    blocks(ui, &root.children, &body_style(color), fade, open);
}

/// Headings belong to what follows them, and figures need air.
fn space_above(node: &Node) -> f32 {
    match node {
        Node::Heading(_) => 15.,
        Node::Code(_) | Node::Table(_) | Node::ThematicBreak(_) => 9.,
        _ => 7.,
    }
}

/// The pictures and clips in a paragraph that has nothing else.
fn only_media(ui: &Ui, nodes: &[Node]) -> Option<Vec<Media>> {
    let folder = ui.data(|data| data.get_temp::<PathBuf>(folder_id()));
    let folder = folder.as_deref();
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Text(text) if text.value.trim().is_empty() => {}
            Node::Break(_) => {}
            Node::Image(image) => match pictures::path_in(&image.url, folder).filter(|path| media::is_clip(path)) {
                Some(path) => out.push(Media::Clip(path, image.alt.clone())),
                None => {
                    let key = Id::unique(("markdown_picture", &image.url, folder));
                    let picture = ui.data_mut(|data| {
                        data.get_temp_mut_or_insert_with(key, || pictures::Picture::in_message(&image.url, folder).map(Arc::new)).clone()
                    });
                    out.push(Media::Picture(picture?, image.alt.clone()));
                }
            },
            // A link alone on its line to a clip on this computer.
            Node::Link(link) if nodes.len() == 1 => {
                let path = pictures::path_in(&link.url, folder).filter(|path| media::is_clip(path))?;
                out.push(Media::Clip(path, node.to_string()));
            }
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

enum Media {
    Picture(Arc<pictures::Picture>, String),
    Clip(PathBuf, String),
}

impl Media {
    fn show(&self, ui: &mut Ui) {
        match self {
            Self::Picture(picture, alt) => {
                pictures::show_within(ui, picture, vec2(560., 380.));
                if !alt.is_empty() {
                    ui.add_space(3.);
                    ui.add(Label::new(RichText::new(alt).size(12.).color(theme::sub())).wrap());
                }
            }
            Self::Clip(path, alt) => pictures::show_clip(ui, path, alt),
        }
    }
}

fn blocks(ui: &mut Ui, nodes: &[Node], style: &TextFormat, fade: usize, open: bool) {
    let count = nodes.len();
    for (block, node) in nodes.iter().enumerate() {
        let (fade, open) = if block + 1 == count { (fade, open) } else { (0, false) };
        if block > 0 {
            ui.add_space(space_above(node));
        }
        match node {
            Node::Paragraph(p) => {
                if let Some(all) = only_media(ui, &p.children) {
                    for media in all {
                        media.show(ui);
                        ui.add_space(4.);
                    }
                } else {
                    inline(ui, &p.children, style, fade)
                }
            }
            Node::Heading(h) => {
                let mut heading = style.clone();
                heading.font_id = semi(match h.depth {
                    1 => 19.,
                    2 => 17.,
                    _ => 15.,
                });
                heading.line_height = Some(heading.font_id.size + 6.);
                inline(ui, &h.children, &heading, fade);
            }
            Node::List(list) => {
                let items = list.children.len();
                let loose = list.spread;
                for (index, item) in list.children.iter().enumerate() {
                    let (fade, open) = if index + 1 == items { (fade, open) } else { (0, false) };
                    let Node::ListItem(item) = item else { continue };
                    if index > 0 {
                        ui.add_space(if loose { 6. } else { 2. });
                    }
                    let marker = match (item.checked, list.start) {
                        (Some(true), _) => "[x]".to_owned(),
                        (Some(false), _) => "[ ]".to_owned(),
                        (_, Some(start)) => format!("{}.", start as usize + index),
                        _ => "•".to_owned(),
                    };
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        ui.label(
                            RichText::new(marker)
                                .color(theme::sub())
                                .font(style.font_id.clone())
                                .line_height(style.line_height),
                        );
                        ui.vertical(|ui| blocks(ui, &item.children, style, fade, open));
                    });
                }
            }
            Node::Blockquote(q) => {
                let mut style = style.clone();
                style.color = style.color.gamma_multiply(0.78);
                let style = &style;
                let rect = Frame::new()
                    .inner_margin(Margin {
                        left: 14,
                        ..Default::default()
                    })
                    .show(ui, |ui| blocks(ui, &q.children, style, fade, open))
                    .response
                    .rect;
                ui.painter().line_segment(
                    [rect.left_top(), rect.left_bottom()],
                    Stroke::new(2., theme::border()),
                );
            }
            Node::Table(table) => show_table(ui, table, style),
            Node::Code(code) => code_block(ui, code, fade, open),
            Node::ThematicBreak(_) => {
                ui.separator();
            }
            _ => inline(ui, std::slice::from_ref(node), style, fade),
        }
    }
}

/// What a fenced block can be shown as besides its text.
#[derive(Clone)]
enum Figure {
    Chart(Arc<charts::Chart>),
    Drawing(Arc<pictures::Picture>, &'static str),
}

fn figure(ui: &Ui, language: &str, source: &str) -> Option<Figure> {
    let chart = charts::is_chart(language);
    let drawing = diagrams::is_diagram(language) || language.eq_ignore_ascii_case("svg");
    if !chart && !drawing {
        return None;
    }
    let key = Id::unique(("markdown_figure", language, source, theme::current_id(), theme::is_light(), appearance::revision()));
    let figure = ui.data_mut(|data| {
        data.get_temp_mut_or_insert_with(key, || {
            if chart {
                charts::parse(source).map(|chart| Figure::Chart(chart.into()))
            } else if diagrams::is_diagram(language) {
                Some(Figure::Drawing(pictures::Picture::mermaid(source).into(), "Diagram"))
            } else {
                Some(Figure::Drawing(pictures::Picture::svg(source).into(), "Drawing"))
            }
        })
        .clone()
    });
    // What cannot be drawn is still readable as text.
    figure.filter(|figure| !matches!(figure, Figure::Drawing(picture, _) if picture.failed()))
}

fn code_block(ui: &mut Ui, code: &markdown::mdast::Code, fade: usize, open: bool) {
    let language = code.lang.as_deref().unwrap_or_default();
    // Half a chart is no chart. It is drawn once its block is closed.
    let figure = if open { None } else { figure(ui, language, &code.value) };
    let id = ui.next_auto_id();
    let as_text = id.with("as_text");
    let mut source = figure.is_none() || ui.data(|data| data.get_temp(as_text)).unwrap_or(false);
    let drawn = figure.is_some() && !source;
    let card = Frame::new()
        .fill(diagrams::ground())
        .stroke(Stroke::new(1., theme::border_subtle()))
        .corner_radius(12)
        .inner_margin(if drawn { Margin::symmetric(18, 14) } else { Margin::symmetric(16, 11) })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Room for the buttons, which are drawn over the card.
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
            let at = head.left_center();
            let room = head.width() - 64.;
            match &figure {
                Some(Figure::Chart(chart)) => {
                    let title = if chart.title.is_empty() { "Chart" } else { &chart.title };
                    centered_label(ui, at, title, semi(14.5), theme::fg(), room);
                }
                Some(Figure::Drawing(_, name)) => {
                    centered_label(ui, at, name, FontId::proportional(12.), theme::sub(), room);
                }
                None => {
                    let icon = Rect::from_center_size(at + vec2(7., 0.), Vec2::splat(14.));
                    let mut left = 0.;
                    if !language.is_empty() {
                        let mut slot = ui.new_child(UiBuilder::new().id_salt("language").max_rect(icon));
                        fileicon::show_language(&mut slot, language, 14.);
                        left = if slot.min_size().x > 0. { 21. } else { 0. };
                    }
                    let name = if language.is_empty() { "code" } else { language };
                    centered_label(ui, at + vec2(left, 0.), name, FontId::proportional(12.), theme::sub(), room);
                }
            }
            ui.add_space(if drawn { 6. } else { 3. });
            match &figure {
                Some(Figure::Chart(chart)) if !source => chart.show(ui),
                Some(Figure::Drawing(picture, _)) if !source => {
                    let most = vec2(ui.available_width(), 520.);
                    pictures::show_plain(ui, picture, most);
                }
                _ => {
                    let galley = highlight::layout(ui, id, &code.value, language, ui.available_width(), fade);
                    ui.add(Label::new(galley).selectable(true));
                }
            }
        })
        .response
        .rect;
    // Quiet until the pointer is over the card.
    let near = ui.rect_contains_pointer(card);
    let shown = 0.4 + 0.6 * ui.ctx().animate_bool_with_time(id.with("near"), near, 0.14);
    let mut bar = ui.new_child(UiBuilder::new().id_salt(id.with("bar")).max_rect(card));
    bar.multiply_opacity(shown);
    let slot = |nth: f32| rect(pos2(card.right() - 38. - nth * 29., card.top() + 8.), 26., 26.);
    if chat::bubble_button(&mut bar, slot(0.), snapicon::Icon::Copy, "Copy", false).clicked() {
        ui.ctx().copy_text(code.value.clone());
    }
    if figure.is_some() {
        let (icon, tip) = if source { (snapicon::Icon::Eye, "Show the picture") } else { (snapicon::Icon::Code, "Show the data") };
        if chat::bubble_button(&mut bar, slot(1.), icon, tip, false).clicked() {
            source = !source;
        }
    }
    ui.add_space(4.);
    if figure.is_some() {
        ui.data_mut(|data| data.insert_temp(as_text, source));
    }
}

#[derive(Default)]
struct Paragraph<'a> {
    job: text::LayoutJob,
    // Galley glyphs count Unicode characters, not UTF-8 bytes.
    chars: usize,
    links: Vec<(Range<usize>, &'a str)>,
}

impl<'a> Paragraph<'a> {
    fn append(&mut self, node: &'a Node, mut format: TextFormat) {
        let dest = match node {
            Node::Link(link) => Some(link.url.as_str()),
            Node::Image(image) => Some(image.url.as_str()),
            _ => None,
        };
        let start = self.chars;
        let url = dest.filter(|s| s.starts_with("https://") || s.starts_with("http://"));
        if url.is_some() {
            if format.color != Color32::WHITE {
                format.color = if theme::is_light() {
                    Color32::from_rgb(26, 95, 183)
                } else {
                    Color32::from_rgb(118, 192, 255)
                };
            }
            format.underline = Stroke::new(1., format.color);
        }
        match node {
            Node::Strong(_) => format.font_id = semi(format.font_id.size),
            Node::Emphasis(_) => format.italics = true,
            Node::Delete(_) => format.strikethrough = Stroke::new(1., format.color),
            Node::InlineCode(_) => {
                format.font_id = FontId::monospace(appearance::code_text());
                format.background = theme::tint(18);
            }
            _ => {}
        }
        if let Some(children) = node.children() {
            for child in children {
                self.append(child, format.clone());
            }
        } else {
            let value = match node {
                Node::Break(_) => "\n".to_owned(),
                Node::Image(image) if image.alt.is_empty() => image.url.clone(),
                Node::Image(image) => image.alt.clone(),
                Node::ImageReference(image) => image.alt.clone(),
                _ => node.to_string(),
            };
            self.chars += value.chars().count();
            self.job.append(&value, 0., format);
        }
        if let Some(url) = url {
            self.links.push((start..self.chars, url));
        }
    }
}

fn inline(ui: &mut Ui, nodes: &[Node], style: &TextFormat, fade: usize) {
    let mut paragraph = Paragraph::default();
    for node in nodes {
        paragraph.append(node, style.clone());
    }
    if paragraph.job.is_empty() {
        return;
    }
    if fade > 0 {
        paragraph.job = highlight::fade_tail(paragraph.job, fade);
    }
    paragraph.job.wrap.max_width = ui.available_width().max(1.);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(paragraph.job));
    let response = ui.add(Label::new(galley.clone()).selectable(true));
    if paragraph.links.is_empty() {
        return;
    }
    let Some(pointer) = response.hover_pos() else {
        return;
    };
    let local = (pointer - response.rect.min).to_pos2();
    let Some(index) = character_at(&galley, local) else {
        return;
    };
    if let Some((_, url)) = paragraph
        .links
        .iter()
        .find(|(range, _)| range.contains(&index))
    {
        if response.clicked() {
            let web = url.starts_with("https://") || url.starts_with("http://");
            if let Some(path) = crate::pictures::local_path(url) {
                ui.ctx().data_mut(|d| d.insert_temp(Id::unique("local_link"), Some(path)));
                ui.ctx().request_repaint();
            } else if web && LINKS_IN_APP.load(std::sync::atomic::Ordering::Relaxed) {
                ui.ctx().memory_mut(|m| m.link = Some(url.to_string()));
                ui.ctx().request_repaint();
            } else {
                ui.ctx().open_url(OpenUrl::new_tab(*url));
            }
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(*url);
    }
}

// Resolve the actual glyph under the pointer, including after line wrapping.
// Nearest-cursor lookup would also activate a link in empty space past a row.
fn character_at(galley: &Galley, local: Pos2) -> Option<usize> {
    let mut offset = 0;
    for row in &galley.rows {
        if row.rect().contains(local) {
            let x = local.x - row.pos.x;
            return row
                .glyphs
                .iter()
                .position(|g| g.logical_rect().x_range().contains(x))
                .map(|column| offset + column);
        }
        offset += row.char_count_including_newline().0;
    }
    None
}

fn table_cell(
    ui: &mut Ui,
    width: f32,
    alignment: &AlignKind,
    cell: Option<&Node>,
    style: &TextFormat,
) {
    let align = match alignment {
        AlignKind::Right => Align::Max,
        AlignKind::Center => Align::Center,
        _ => Align::Min,
    };
    Frame::new()
        .inner_margin(Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(vec2(width - 16., 0.), Layout::top_down(align), |ui| {
                ui.set_width(width - 16.);
                if let Some(Node::TableCell(cell)) = cell {
                    inline(ui, &cell.children, style, 0);
                }
            });
        });
}

fn show_table(ui: &mut Ui, table: &Table, style: &TextFormat) {
    const MIN_COLUMN: f32 = 88.;
    let mut widths = vec![MIN_COLUMN; table.align.len()];
    for row in &table.children {
        for (width, cell) in widths.iter_mut().zip(row.children().into_iter().flatten()) {
            let chars = cell.to_string().chars().count().min(64);
            *width = width.max(chars as f32 * 7.5 + 18.);
        }
    }
    let available = ui.available_width();
    let minimum = MIN_COLUMN * widths.len() as f32;
    let extra = (available - minimum).max(0.);
    let requested = widths.iter().sum::<f32>() - minimum;
    let columns = widths.len() as f32;
    for width in &mut widths {
        *width = if requested > extra {
            MIN_COLUMN + (*width - MIN_COLUMN) * extra / requested
        } else {
            *width + (extra - requested) / columns
        };
    }
    let draw = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut cell_style = style.clone();
        for (index, row) in table.children.iter().enumerate() {
            let Some(cells) = row.children() else {
                continue;
            };
            cell_style.font_id = if index == 0 {
                semi(style.font_id.size)
            } else {
                style.font_id.clone()
            };
            let fill = if index == 0 {
                theme::tint(8)
            } else {
                Color32::TRANSPARENT
            };
            let rect = Frame::new()
                .fill(fill)
                .inner_margin(Margin::symmetric(0, 7))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for (column, width) in widths.iter().enumerate() {
                            table_cell(
                                ui,
                                *width,
                                &table.align[column],
                                cells.get(column),
                                &cell_style,
                            );
                        }
                    });
                })
                .response
                .rect;
            if index + 1 < table.children.len() {
                let ink = if index == 0 { theme::border() } else { theme::border_subtle() };
                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1., ink));
            }
        }
    };
    if minimum > available {
        ScrollArea::horizontal()
            .id_salt(ui.next_auto_id())
            .show(ui, draw);
    } else {
        ui.scope(draw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_styles_and_links_preserve_unicode_offsets() {
        let source = "È [**qui**](https://example.org/a(b)) e https://example.org/1 con *testo* e `**code**` [x](file:///private).";
        let doc = markdown::to_mdast(source, &ParseOptions::gfm()).unwrap();
        let mut p = Paragraph::default();
        p.append(&doc, TextFormat::default());
        assert_eq!(
            p.job.text,
            "È qui e https://example.org/1 con testo e **code** x."
        );
        assert_eq!(
            p.links,
            [
                (2..5, "https://example.org/a(b)"),
                (8..29, "https://example.org/1")
            ]
        );
        let format = |value: &str| {
            &p.job
                .sections
                .iter()
                .find(|s| &p.job.text[s.byte_range.start.0..s.byte_range.end.0] == value)
                .unwrap()
                .format
        };
        assert_eq!(format("qui").font_id.family, semi(14.).family);
        assert!(format("testo").italics);
        assert_eq!(format("**code**").font_id.family, FontFamily::Monospace);
    }

    fn context() -> Context {
        let ctx = Context::default();
        let mut fonts = FontDefinitions::default();
        fonts.families.insert(
            semi(14.).family,
            fonts.families[&FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        ctx
    }

    #[test]
    fn long_replies_keep_their_height_and_draw_only_what_is_near() {
        let ctx = context();
        let body: String = (0..200).map(|i| format!("Paragraph {i} with a few words.\n\n")).collect();
        let frame = |scroll: f32| {
            let mut height = 0.;
            let mut output = ctx.run_ui(RawInput::default(), |ui| {
                let area = rect(pos2(0., -scroll), 400., 600.);
                let mut ui = ui.new_child(UiBuilder::new().id_salt("list").max_rect(area));
                show(&mut ui, &body, Color32::BLACK);
                height = ui.min_size().y;
            });
            output.textures_delta.clear();
            (height, output.shapes.iter().filter(|s| matches!(s.shape, Shape::Text(_))).count())
        };
        let (height, all) = frame(0.);
        assert!(height > 4000. && all > 0);
        let (again, near) = frame(0.);
        assert!((again - height).abs() < 0.5, "{again} {height}");
        assert!(near < 80, "{near}");
        let far = frame(3000.).0;
        assert!((far - height).abs() < 0.5, "{far} {height}");
    }

    #[test]
    fn a_stream_is_drawn_at_every_length() {
        let ctx = Context::default();
        ctx.set_fonts(crate::font_definitions());
        let body = "## Kết quả\n\nĐã **xong** `a.rs`, xem [đây](https://a.b).\n\n1. một\n2. hai\n\n```rust\nfn a() -> u8 { 1 }\n```\n\n```chart\n{\"type\":\"bar\",\"data\":[1,2]}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n![x](out/a.mp4)\n";
        for (end, _) in body.char_indices().chain([(body.len(), ' ')]) {
            let mut output = ctx.run_ui(RawInput::default(), |ui| show_live(ui, &body[..end], Color32::BLACK, 9));
            output.textures_delta.clear();
        }
    }

    #[test]
    fn table_renders_aligned_cells_in_a_narrow_chat() {
        let ctx = context();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            ui.set_width(320.);
            show(ui, "| Commit | Contenuto |\n|---|---|\n| `65a4d12` | Link alle immagini di riferimento in `docs/native-ui.md` |\n| `a208d39` | Tre immagini |", Color32::BLACK);
        });
        output.textures_delta.clear();
        let cell = |name: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text().starts_with(name) => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(cell("Commit").pos.x, cell("65a4d12").pos.x);
        assert_eq!(cell("Contenuto").pos.x, cell("Tre immagini").pos.x);
        assert!(cell("Contenuto").pos.x > cell("Commit").pos.x);
        let wrapped = cell("Link alle");
        assert!(wrapped.galley.rows.len() > 1);
        assert!(wrapped.pos.y + wrapped.galley.size().y < cell("a208d39").pos.y);
    }

    #[test]
    fn clicking_wrapped_link_opens_only_its_destination() {
        let ctx = context();
        let frame = |events| {
            let mut output = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(130.);
                    show(
                        ui,
                        "Città [Apri una Pull Request](https://example.org/a?b=1&c=2)",
                        Color32::BLACK,
                    );
                },
            );
            output.textures_delta.clear();
            output
        };
        let output = frame(vec![]);
        let text = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "Città Apri una Pull Request" => Some(t),
                _ => None,
            })
            .unwrap();
        assert!(text.galley.rows.len() > 1);
        let click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let out = frame(vec![Event::PointerMoved(pos), button(true), button(false)]);
            out.commands.into_iter().find_map(|cmd| match cmd {
                ViewportCommand::Open(url) => Some(url),
                _ => None,
            })
        };
        assert_eq!(click(text.pos + vec2(3., 9.)), None);
        let last = text.galley.rows.last().unwrap();
        assert_eq!(
            click(text.pos + last.rect().center().to_vec2()).as_deref(),
            Some("https://example.org/a?b=1&c=2")
        );
    }
}
