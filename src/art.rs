use eframe::egui::*;

pub struct Horizon {
    grain: Option<(TextureHandle, [usize; 2])>,
    glass: TextureHandle,
    /// The whole window below the title bar. The wallpaper is laid out on this rect, so opening
    /// the sidebar or the terminal reveals or covers it without stretching it.
    pub canvas: Rect,
}

/// Stable per-pixel noise in 0..1 so the dither pattern does not shimmer when the texture is rebuilt.
fn hash(x: u32, y: u32, salt: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ salt.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.
}

/// Light from the horizon band at normalized position (x, y) of the main area, as RGB in 0..255.
/// The band runs from the upper left to the lower right: blue haze on top, a white and orange core
/// and a thin red rim on the lower edge.
fn band(x: f32, y: f32, blur: f32) -> [f32; 3] {
    let rim = 0.17 + 0.45 * x + 0.24 * x * x;
    let thickness = 1. - 0.35 * x;
    let d = (y - rim) / thickness;
    let glow = |center: f32, width: f32| (-((d - center) / (width + blur)).powi(2)).exp();
    let brightness = 1. - 0.25 * x;
    let layers = [
        (glow(-0.17, 0.12), [12., 30., 74.]),
        (glow(-0.1, 0.06), [36., 96., 200.]),
        (glow(-0.052, 0.026), [130., 165., 210.]),
        (glow(-0.028, 0.012), [240., 210., 165.]),
        (glow(-0.014, 0.009), [250., 128., 40.]),
        (glow(-0.002, 0.006), [222., 40., 22.]),
        (glow(0.02, 0.03), [55., 10., 6.]),
    ];
    let mut out = [0.; 3];
    for (weight, color) in layers {
        for channel in 0..3 {
            out[channel] += weight * color[channel] * brightness;
        }
    }
    out.map(|v| v.min(255.))
}

impl Horizon {
    pub fn new(ctx: &Context) -> Self {
        let (w, h) = (240usize, 160usize);
        let pixels = (0..w * h)
            .map(|i| {
                let [r, g, b] = band((i % w) as f32 / w as f32, (i / w) as f32 / h as f32, 0.035);
                Color32::from_rgb(
                    (20. + r * 0.17) as u8,
                    (20. + g * 0.17) as u8,
                    (22. + b * 0.17) as u8,
                )
            })
            .collect();
        let glass = ctx.load_texture("glass", ColorImage::new([w, h], pixels), TextureOptions::LINEAR);
        Self { grain: None, glass, canvas: Rect::NOTHING }
    }

    /// Paints the part of the dithered horizon that lies behind `area` and returns the painted rect.
    /// The texture covers the whole canvas at a third of its physical pixel size, so each dither dot
    /// is exactly 3x3 screen pixels and only a window resize rebuilds it.
    pub fn background(&mut self, ui: &Ui, area: Rect) -> Rect {
        let canvas = if self.canvas.is_positive() { self.canvas } else { area };
        let ppp = ui.ctx().pixels_per_point();
        let size = [
            ((canvas.width() * ppp) / 3.).ceil().max(1.) as usize,
            ((canvas.height() * ppp) / 3.).ceil().max(1.) as usize,
        ];
        if self.grain.as_ref().is_none_or(|(_, current)| *current != size) {
            let [w, h] = size;
            // 4x4 Bayer matrix for the ordered dither.
            const BAYER: [f32; 16] = [0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.];
            let pixels = (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as u32, (i / w) as u32);
                    let [r, g, b] = band(x as f32 / w as f32, y as f32 / h as f32, 0.);
                    let threshold = (BAYER[((y % 4) * 4 + x % 4) as usize] + 0.5) / 16.;
                    let flicker = 0.8 + 0.4 * hash(x, y, 1);
                    let channel = |light: f32, salt: u32| {
                        let level = light * flicker / 255. * 5.;
                        let quantized = (level + threshold - 0.5).round().clamp(0., 5.) / 5. * 255.;
                        let speck = hash(x, y, salt).powi(12) * 70.;
                        (7. + quantized * 0.94 + speck).min(255.) as u8
                    };
                    Color32::from_rgb(channel(r, 2), channel(g, 3), channel(b, 4))
                })
                .collect();
            let texture = ui.ctx().load_texture("horizon", ColorImage::new(size, pixels), TextureOptions::NEAREST);
            self.grain = Some((texture, size));
        }
        // Fill the full visible height even while a screen transition slides `area` down.
        let painted = Rect::from_x_y_ranges(area.x_range(), area.y_range().union(ui.clip_rect().y_range()))
            .intersect(canvas);
        if let Some((texture, _)) = &self.grain {
            ui.painter().image(texture.id(), painted, self.uv(painted), Color32::WHITE);
        }
        painted
    }

    /// Texture coordinates of `r` on the canvas, so every screen pixel always shows the same spot.
    fn uv(&self, r: Rect) -> Rect {
        let canvas = self.canvas;
        let at = |p: Pos2| ((p - canvas.min) / canvas.size()).to_pos2();
        Rect::from_min_max(at(r.min), at(r.max))
    }

    /// Frosted glass card: a blurred copy of the band behind it plus a hairline border.
    pub fn panel(&self, ui: &Ui, r: Rect, radius: u8) {
        let shape = epaint::RectShape::filled(r, radius, Color32::WHITE)
            .with_texture(self.glass.id(), self.uv(r));
        ui.painter().add(shape);
        ui.painter().rect_stroke(
            r,
            radius,
            Stroke::new(1., Color32::from_white_alpha(20)),
            StrokeKind::Inside,
        );
    }
}

/// The UI's icons are Segoe MDL2 Assets codepoints. Windows draws them with that font; macOS and
/// Linux don't have it, so each one maps to a similar symbol from egui's bundled fonts.
pub fn icon(ch: char) -> char {
    if cfg!(windows) {
        return ch;
    }
    match ch {
        '\u{e70f}' => '✏',
        '\u{e710}' => '➕',
        '\u{e711}' | '\u{e8bb}' => '×',
        '\u{e712}' => '…',
        '\u{e713}' => '⚙',
        '\u{e720}' | '\u{ec54}' => '🎤',
        '\u{e721}' => '🔍',
        '\u{e72c}' => '⟳',
        '\u{e72d}' | '\u{e8a7}' => '↗',
        '\u{e73e}' => '✔',
        '\u{e74d}' => '🗑',
        '\u{e74f}' => '🔇',
        '\u{e753}' => '☁',
        '\u{e767}' => '🔊',
        '\u{e774}' => '🌐',
        '\u{e778}' => '📞',
        '\u{e77b}' => '👤',
        '\u{e787}' => '📅',
        '\u{e7a7}' => '⟲',
        '\u{e80f}' => '🏠',
        '\u{e81c}' | '\u{e823}' => '🕓',
        '\u{e895}' => '🔁',
        '\u{e897}' => '❓',
        '\u{e8a1}' => '👁',
        '\u{e8b7}' => '📁',
        '\u{e8bd}' => '💬',
        '\u{e8c8}' => '📋',
        '\u{e8f1}' => '📚',
        '\u{e902}' => '👥',
        '\u{e921}' => '—',
        '\u{e922}' | '\u{e923}' => '☐',
        '\u{e930}' => '☑',
        '\u{e943}' => '💻',
        '\u{e99a}' => '🤖',
        '\u{ea18}' => '🛡',
        '\u{ebe8}' => '🐛',
        other => other,
    }
}

pub fn glyph(p: &Painter, center: Pos2, ch: char, size: f32, color: Color32) {
    p.text(center, Align2::CENTER_CENTER, icon(ch), FontId::proportional(size), color);
}

pub fn panel_icon(p: &Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    let r = Rect::from_center_size(c, vec2(15., 12.));
    p.rect_stroke(r, 2.5, stroke, StrokeKind::Inside);
    p.line_segment([pos2(r.left() + 5., r.top() + 1.), pos2(r.left() + 5., r.bottom() - 1.)], stroke);
}

pub fn inbox_icon(p: &Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    let r = Rect::from_center_size(c, vec2(15., 12.));
    p.rect_stroke(r, 2.5, stroke, StrokeKind::Inside);
    p.add(Shape::line(
        vec![
            pos2(r.left() + 1., c.y + 1.),
            pos2(c.x - 3., c.y + 1.),
            pos2(c.x - 2., c.y + 3.),
            pos2(c.x + 2., c.y + 3.),
            pos2(c.x + 3., c.y + 1.),
            pos2(r.right() - 1., c.y + 1.),
        ],
        stroke,
    ));
}

/// Chevron pointing along dir (a unit vector).
pub fn chevron(p: &Painter, c: Pos2, dir: Vec2, color: Color32) {
    let perp = vec2(-dir.y, dir.x);
    p.add(Shape::line(
        vec![c - dir * 2. + perp * 4., c + dir * 2.2, c - dir * 2. - perp * 4.],
        Stroke::new(1.5, color),
    ));
}

pub fn pr_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.circle_stroke(c + vec2(-4., -5.), 1.8, s);
    p.circle_stroke(c + vec2(-4., 5.), 1.8, s);
    p.circle_stroke(c + vec2(4., 5.), 1.8, s);
    p.line_segment([c + vec2(-4., -3.2), c + vec2(-4., 3.2)], s);
    p.add(Shape::line(
        vec![c + vec2(4., 3.2), c + vec2(4., -2.), c + vec2(2., -4.5), c + vec2(-1., -4.5)],
        s,
    ));
    p.add(Shape::line(
        vec![c + vec2(0.8, -6.4), c + vec2(-1.1, -4.5), c + vec2(0.8, -2.6)],
        s,
    ));
}

pub fn branch_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.circle_stroke(c + vec2(-4., -5.), 1.8, s);
    p.circle_stroke(c + vec2(-4., 5.), 1.8, s);
    p.circle_stroke(c + vec2(4., -4.), 1.8, s);
    p.line_segment([c + vec2(-4., -3.2), c + vec2(-4., 3.2)], s);
    p.add(Shape::line(vec![c + vec2(4., -2.2), c + vec2(4., -0.5), c + vec2(-3., 3.)], s));
}

pub fn gauge_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.circle_stroke(c, 6., s);
    p.line_segment([c, c + vec2(3., -3.)], s);
    p.circle_filled(c, 1.2, color);
}

pub fn slash_box_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.rect_stroke(Rect::from_center_size(c, vec2(13., 13.)), 3., s, StrokeKind::Inside);
    p.line_segment([c + vec2(2.2, -3.5), c + vec2(-2.2, 3.5)], s);
}

pub fn arrow_up(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8, color);
    p.line_segment([c + vec2(0., 5.), c + vec2(0., -5.)], s);
    p.add(Shape::line(vec![c + vec2(-4., -1.), c + vec2(0., -5.), c + vec2(4., -1.)], s));
}

pub fn wave_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.5, color);
    for (i, height) in [4., 9., 12., 7., 4.].into_iter().enumerate() {
        let x = c.x - 6. + i as f32 * 3.;
        p.line_segment([pos2(x, c.y - height / 2.), pos2(x, c.y + height / 2.)], s);
    }
}

pub fn stop_icon(p: &Painter, c: Pos2, color: Color32) {
    p.rect_filled(Rect::from_center_size(c, vec2(9., 9.)), 2, color);
}

/// The three connected nodes of the Devin mark, centered on c.
pub fn devin_logo(p: &Painter, c: Pos2, color: Color32) {
    let a = c + vec2(-3.5, -5.);
    let b = c + vec2(-3.5, 5.);
    let d = c + vec2(5.5, 0.5);
    let s = Stroke::new(2.2, color);
    p.line_segment([a, d], s);
    p.line_segment([b, d], s);
    for (node, radius) in [(a, 4.3), (b, 3.6), (d, 4.)] {
        p.circle_filled(node, radius, color);
    }
}

pub fn status_mark(p: &Painter, base: Pos2, color: Color32) {
    p.line_segment([base, base + vec2(0., -16.)], Stroke::new(4., color));
    p.line_segment([base + vec2(0., -16.), base + vec2(-3.5, -12.5)], Stroke::new(3., color));
}

