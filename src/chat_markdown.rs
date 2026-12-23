//! GitHub-flavored Markdown shared by the transcript and bot conversations.
use super::*;
use markdown::{
    ParseOptions,
    mdast::{AlignKind, Node, Table},
};
use std::{ops::Range, sync::Arc};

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

pub(super) fn show(ui: &mut Ui, body: &str, color: Color32) {
    let doc = document(ui, body);
    let Some(Node::Root(root)) = doc.as_deref() else {
        ui.add(
            Label::new(RichText::new(body).color(color))
                .wrap()
                .selectable(true),
        );
        return;
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        blocks(ui, &root.children, &body_style(color));
    });
}

fn blocks(ui: &mut Ui, nodes: &[Node], style: &TextFormat) {
    for (block, node) in nodes.iter().enumerate() {
        if block > 0 {
            ui.add_space(5.);
        }
        match node {
            Node::Paragraph(p) => {
                if let [Node::Image(image)] = p.children.as_slice()
                    && let Some(picture) = ui.data_mut(|data| {
                        let key = Id::unique(("markdown_picture", &image.url));
                        data.get_temp_mut_or_insert_with(key, || {
                            pictures::Picture::from_url(&image.url).map(Arc::new)
                        })
                        .clone()
                    })
                {
                    pictures::show(ui, &picture);
                } else {
                    inline(ui, &p.children, style)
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
                inline(ui, &h.children, &heading);
            }
            Node::List(list) => {
                for (index, item) in list.children.iter().enumerate() {
                    let Node::ListItem(item) = item else { continue };
                    let marker = match (item.checked, list.start) {
                        (Some(true), _) => "[x]".to_owned(),
                        (Some(false), _) => "[ ]".to_owned(),
                        (_, Some(start)) => format!("{}.", start as usize + index),
                        _ => "•".to_owned(),
                    };
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        ui.label(
                            RichText::new(marker)
                                .color(style.color)
                                .font(style.font_id.clone())
                                .line_height(style.line_height),
                        );
                        ui.vertical(|ui| blocks(ui, &item.children, style));
                    });
                }
            }
            Node::Blockquote(q) => {
                let rect = Frame::new()
                    .inner_margin(Margin {
                        left: 12,
                        ..Default::default()
                    })
                    .show(ui, |ui| blocks(ui, &q.children, style))
                    .response
                    .rect;
                ui.painter().line_segment(
                    [rect.left_top(), rect.left_bottom()],
                    Stroke::new(3., theme::primary()),
                );
            }
            Node::Table(table) => show_table(ui, table, style),
            Node::Code(code) => code_block(ui, code),
            Node::ThematicBreak(_) => {
                ui.separator();
            }
            _ => inline(ui, std::slice::from_ref(node), style),
        }
    }
}

fn code_block(ui: &mut Ui, code: &markdown::mdast::Code) {
    Frame::new()
        .fill(theme::surface_alt())
        .stroke(Stroke::new(1., theme::border_subtle()))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(lang) = &code.lang {
                    fileicon::show_language(ui, lang, 14.);
                }
                ui.label(
                    RichText::new(code.lang.as_deref().unwrap_or("code"))
                        .size(11.5)
                        .color(theme::sub()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(code.value.clone());
                    }
                });
            });
            ui.add(
                Label::new(
                    RichText::new(&code.value)
                        .monospace()
                        .size(appearance::code_text())
                        .color(theme::fg()),
                )
                .wrap()
                .selectable(true),
            );
        });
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

fn inline(ui: &mut Ui, nodes: &[Node], style: &TextFormat) {
    let mut paragraph = Paragraph::default();
    for node in nodes {
        paragraph.append(node, style.clone());
    }
    if paragraph.job.is_empty() {
        return;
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
                    inline(ui, &cell.children, style);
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
                theme::tint(19)
            } else {
                Color32::TRANSPARENT
            };
            let rect = Frame::new()
                .fill(fill)
                .inner_margin(Margin::symmetric(0, 5))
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
            ui.painter().hline(
                rect.x_range(),
                rect.bottom(),
                Stroke::new(1., theme::border()),
            );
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
