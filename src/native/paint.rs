//! GPUI paint pass for the chart, transcript, terminal and code layout.
use epaint::{
    ClippedShape, Color32, FontFamily, ImageData, Pos2, Rect, Shape, TextShape, TextureId,
    emath::TSTransform, vec2,
};
use gpui_kit::*;
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(super) struct Images(HashMap<TextureId, Arc<RenderImage>>);
impl Images {
    pub fn update(&mut self, mut delta: epaint::textures::TexturesDelta, window: &mut Window) {
        for (id, changes) in delta.set.drain() {
            let Some(change) = changes.last() else {
                continue;
            };
            let ImageData::Color(image) = &change.image;
            let [w, h] = image.resolution();
            let mut data = Vec::with_capacity(w * h * 4);
            for pixel in image.pixels() {
                let [r, g, b, a] = match pixel.to_array() {
                    opaque @ [_, _, _, 255] => opaque,
                    _ => pixel.to_srgba_unmultiplied(),
                };
                data.extend_from_slice(&[b, g, r, a]);
            }
            if let Some(buffer) = image::RgbaImage::from_raw(w as u32, h as u32, data) {
                let frame = image::Frame::new(buffer);
                let image = Arc::new(RenderImage::new(vec![frame]));
                if let Some(old) = self.0.insert(id, image) {
                    let _ = window.drop_image(old);
                }
            }
        }
        for id in delta.free.drain() {
            if let Some(old) = self.0.remove(&id) {
                let _ = window.drop_image(old);
            }
        }
    }
    pub fn layer(&self, shapes: Vec<ClippedShape>, zoom: f32) -> impl IntoElement {
        let images = self.0.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                for item in shapes {
                    let t = TSTransform::from_scaling(zoom) * item.transform_after_tessellation;
                    let clip = item.clip_rect;
                    if !clip.is_positive() {
                        continue;
                    }
                    let mask = ContentMask {
                        bounds: bounds(TSTransform::from_scaling(zoom) * clip),
                    };
                    window.with_content_mask(Some(mask), |window| {
                        let mut pass = Pass {
                            t,
                            images: &images,
                            window,
                            cx,
                        };
                        pass.draw(&item.shape, clip);
                    });
                }
            },
        )
        .absolute()
        .size_full()
    }
}
fn color(c: Color32) -> Hsla {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    rgba(u32::from_be_bytes([r, g, b, a])).into()
}
/// A premultiplied transparent color has lost its hue and reads as black. Take the other stop's hue,
/// or the fade passes through a dark band.
fn gradient_stops(top: Color32, bottom: Color32) -> [Hsla; 2] {
    let (a, b) = (color(top), color(bottom));
    match (top.a(), bottom.a()) {
        (_, 0) => [a, Hsla { a: 0., ..a }],
        (0, _) => [Hsla { a: 0., ..b }, b],
        _ => [a, b],
    }
}
fn pt(p: Pos2) -> Point<Pixels> {
    point(px(p.x), px(p.y))
}
fn bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(pt(r.min), size(px(r.width()), px(r.height())))
}
struct Pass<'a> {
    t: TSTransform,
    window: &'a mut Window,
    cx: &'a mut App,
    images: &'a HashMap<TextureId, Arc<RenderImage>>,
}
impl Pass<'_> {
    fn image(&mut self, id: TextureId, r: Rect, uv: Rect, corners: Corners<Pixels>) {
        let Some(image) = self.images.get(&id) else {
            return;
        };
        if !uv.is_positive() {
            return;
        }
        let size = r.size() / uv.size();
        let full = Rect::from_min_size(r.min - uv.min.to_vec2() * size, size);
        let _ = self.window.paint_image(
            bounds(self.t * r),
            bounds(self.t * full),
            corners,
            image.clone(),
            0,
            false,
        );
    }
    fn path(&mut self, points: &[Pos2], closed: bool, width: f32, c: Color32) {
        if points.len() < 2 || c.a() == 0 {
            return;
        }
        let mut b = if width > 0. {
            PathBuilder::stroke(px(width * self.t.scaling))
        } else {
            PathBuilder::fill()
        };
        b.move_to(pt(self.t * points[0]));
        for &p in &points[1..] {
            b.line_to(pt(self.t * p));
        }
        if closed {
            b.close();
        }
        if let Ok(path) = b.build() {
            self.window.paint_path(path, color(c));
        }
    }
    fn draw(&mut self, shape: &Shape, clip: Rect) {
        let scale = self.t.scaling;
        match shape {
            Shape::Rect(r) => {
                let rad = r.corner_radius;
                let corners = Corners {
                    top_left: px(rad.nw as f32 * scale),
                    top_right: px(rad.ne as f32 * scale),
                    bottom_left: px(rad.sw as f32 * scale),
                    bottom_right: px(rad.se as f32 * scale),
                };
                if let Some(brush) = &r.brush {
                    self.image(brush.fill_texture_id, r.rect, brush.uv, corners);
                } else {
                    let outer = if r.stroke_kind == epaint::StrokeKind::Outside {
                        r.rect.expand(r.stroke.width)
                    } else {
                        r.rect
                    };
                    self.window.paint_quad(quad(
                        bounds(self.t * outer),
                        corners,
                        color(r.fill),
                        px(r.stroke.width * scale),
                        color(r.stroke.color),
                        BorderStyle::Solid,
                    ));
                }
            }
            Shape::Circle(c) => {
                let radius = c.radius + c.stroke.width / 2.;
                let r = Rect::from_center_size(c.center, epaint::Vec2::splat(radius * 2.));
                self.window.paint_quad(quad(
                    bounds(self.t * r),
                    px(radius * scale),
                    color(c.fill),
                    px(c.stroke.width * scale),
                    color(c.stroke.color),
                    BorderStyle::Solid,
                ));
            }
            Shape::LineSegment { points, stroke } => {
                self.path(points, false, stroke.width, stroke.color)
            }
            Shape::Path(p) => {
                if p.fill.a() > 0 {
                    self.path(&p.points, true, 0., p.fill);
                }
                if p.stroke.width > 0.
                    && let epaint::ColorMode::Solid(c) = p.stroke.color
                {
                    self.path(&p.points, p.closed, p.stroke.width, c);
                }
            }
            Shape::Mesh(m) if m.texture_id != TextureId::default() => {
                let mut uv = Rect::NOTHING;
                for v in &m.vertices {
                    uv.extend_with(v.uv);
                }
                self.image(m.texture_id, m.calc_bounds(), uv, Corners::default());
            }
            Shape::Mesh(m) if m.indices == [0, 1, 2, 0, 2, 3] && m.vertices.len() == 4 => {
                let [top, bottom] = gradient_stops(m.vertices[0].color, m.vertices[2].color);
                self.window.paint_quad(fill(
                    bounds(self.t * m.calc_bounds()),
                    linear_gradient(
                        180.,
                        linear_color_stop(top, 0.),
                        linear_color_stop(bottom, 1.),
                    ),
                ));
            }
            Shape::Mesh(m) => {
                // The animated dot field is packed as a series of ten-sided fans. Each
                // disc can be drawn with one anti-aliased GPU quad.
                if m.vertices.len() % 11 == 0 && m.indices.len() == m.vertices.len() / 11 * 30 {
                    for disc in m.vertices.chunks_exact(11) {
                        let radius = disc[0].pos.distance(disc[1].pos);
                        let r =
                            Rect::from_center_size(disc[0].pos, epaint::Vec2::splat(radius * 2.));
                        if clip.intersects(r) {
                            self.window.paint_quad(
                                fill(bounds(self.t * r), color(disc[0].color))
                                    .corner_radii(px(radius * scale)),
                            );
                        }
                    }
                } else {
                    for tri in m.indices.chunks_exact(3) {
                        let a = &m.vertices[tri[0] as usize];
                        self.path(
                            &[
                                a.pos,
                                m.vertices[tri[1] as usize].pos,
                                m.vertices[tri[2] as usize].pos,
                            ],
                            true,
                            0.,
                            a.color,
                        );
                    }
                }
            }
            Shape::Text(text) => self.text(text, clip),
            Shape::Vec(items) => {
                for item in items {
                    self.draw(item, clip)
                }
            }
            _ => {}
        }
    }
    fn text(&mut self, text: &TextShape, clip: Rect) {
        let job = &text.galley.job;
        let mut offset = 0;
        let mut section = 0;
        let scale = self.t.scaling;
        let (text_family, code_family) = crate::appearance::families();
        let text_family = SharedString::from(text_family);
        let code_family = SharedString::from(code_family);
        for row in &text.galley.rows {
            let origin = text.pos + row.pos.to_vec2();
            if origin.y > clip.bottom() {
                break;
            }
            if origin.y + row.size.y < clip.top() {
                offset += row.glyphs.iter().map(|g| g.chr.len_utf8()).sum::<usize>()
                    + usize::from(row.ends_with_newline);
                continue;
            }
            let mut start = 0;
            while start < row.glyphs.len() {
                while section + 1 < job.sections.len()
                    && offset >= job.sections[section].byte_range.end.0
                {
                    section += 1;
                }
                let Some(span) = job.sections.get(section) else {
                    break;
                };
                let style = &span.format;
                let mut value = String::new();
                let first = &row.glyphs[start];
                let is_icon = |ch: char| ('\u{e000}'..='\u{f8ff}').contains(&ch);
                let icon_run = is_icon(first.chr);
                let mut next = start;
                while next < row.glyphs.len() {
                    let ch = row.glyphs[next].chr;
                    if next > start && is_icon(ch) != icon_run {
                        break;
                    }
                    value.push(if ch == '\n' || ch == '\r' { ' ' } else { ch });
                    offset += ch.len_utf8();
                    next += 1;
                    if offset >= span.byte_range.end.0 {
                        break;
                    }
                }
                start = next;
                let mut ink = text.override_text_color.unwrap_or(style.color);
                if ink == Color32::PLACEHOLDER {
                    ink = text.fallback_color;
                }
                let mut face = match &style.font_id.family {
                    FontFamily::Monospace => font(code_family.clone()),
                    FontFamily::Name(n) if n.as_ref() == "code" => font(code_family.clone()),
                    _ => font(text_family.clone()),
                };
                if icon_run {
                    face = font(if cfg!(windows) {
                        "Segoe MDL2 Assets"
                    } else {
                        "FluentSystemIcons-Regular"
                    });
                } else if matches!(&style.font_id.family,FontFamily::Name(n) if n.as_ref()=="semi")
                {
                    face.weight = FontWeight::SEMIBOLD;
                }
                let line_height = px(row.size.y * scale);
                let run = TextRun {
                    len: value.len(),
                    font: face,
                    color: color(ink.gamma_multiply(text.opacity_factor)),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = self.window.text_system().shape_line(
                    value.into(),
                    px(style.font_id.size * scale),
                    &[run],
                    None,
                );
                let pos = self.t * (origin + vec2(first.pos.x, 0.));
                let r = Bounds::new(pt(pos), size(line.width, line_height));
                if style.background.a() != 0 {
                    self.window.paint_quad(fill(r, color(style.background)));
                }
                let _ = line.paint(
                    pt(pos),
                    line_height,
                    TextAlign::Left,
                    None,
                    self.window,
                    self.cx,
                );
                for (s, y) in [(style.underline, 0.95), (style.strikethrough, 0.55)] {
                    if !s.is_empty() {
                        let y = pos.y + row.size.y * y * scale;
                        self.window.paint_quad(fill(
                            Bounds::new(
                                point(px(pos.x), px(y)),
                                size(line.width, px(s.width * scale)),
                            ),
                            color(s.color),
                        ));
                    }
                }
            }
            offset += usize::from(row.ends_with_newline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Color32, gradient_stops};

    #[test]
    fn fading_to_transparent_keeps_the_hue() {
        let gray = Color32::from_rgba_unmultiplied(20, 20, 20, 245);
        let [top, bottom] = gradient_stops(gray, Color32::TRANSPARENT);
        assert_eq!((bottom.h, bottom.s, bottom.l, bottom.a), (top.h, top.s, top.l, 0.));
        assert!(top.l > 0.);
    }
}
