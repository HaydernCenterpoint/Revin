use crate::{
    snapicon::{self, Icon},
    theme::{self, ThemeId},
};
use eframe::egui::*;

pub struct Horizon {
    grain: Option<(TextureHandle, [usize; 2], ThemeId)>,
    glass: TextureHandle,
    glass_theme: ThemeId,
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

fn lerp_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
    )
}

/// Organic Polymet wave field returning (density 0..1, accent_mix 0..1) at normalized (nx, ny).
fn wave_field(nx: f32, ny: f32) -> (f32, f32) {
    let arch = 0.50 - 0.18 * (nx * std::f32::consts::PI * 1.12 - 0.30).sin() + 0.16 * (nx - 0.45);
    let ripple = 0.024 * (nx * 11.0 + ny * 4.0).sin();
    let d = ny - arch + ripple;
    let main = (-(d / 0.185).powi(2)).exp();
    let d_accent = d - 0.025 * (nx * 7.2 + 0.9).cos();
    let accent = (-(d_accent / 0.068).powi(2)).exp();
    let density = (main * 0.95 + accent * 0.35).clamp(0., 1.);
    let mix = (accent * 1.18).clamp(0., 1.);
    (density, mix)
}

fn build_glass(ctx: &Context, id: ThemeId) -> TextureHandle {
    let (w, h) = (240usize, 160usize);
    let p = id.palette();
    let pixels = if p.classic_horizon {
        (0..w * h)
            .map(|i| {
                let [r, g, b] = band((i % w) as f32 / w as f32, (i / w) as f32 / h as f32, 0.035);
                Color32::from_rgb(
                    (20. + r * 0.17) as u8,
                    (20. + g * 0.17) as u8,
                    (22. + b * 0.17) as u8,
                )
            })
            .collect()
    } else {
        (0..w * h)
            .map(|i| {
                let nx = (i % w) as f32 / w as f32;
                let ny = (i / w) as f32 / h as f32;
                let (density, mix) = wave_field(nx, ny);
                let wave_col = lerp_rgb(p.primary, p.accent, mix);
                let tint = density * if p.light { 0.09 } else { 0.16 };
                lerp_rgb(p.surface, wave_col, tint)
            })
            .collect()
    };
    ctx.load_texture("glass", ColorImage::new([w, h], pixels), TextureOptions::LINEAR)
}

fn paint_sparkle(pixels: &mut [Color32], w: usize, h: usize, cx: f32, cy: f32, r: f32, col: Color32, cross: bool) {
    let mut draw_dot = |dx: f32, dy: f32, rad: f32| {
        let x0 = ((cx + dx - rad - 1.).floor().max(0.)) as usize;
        let x1 = ((cx + dx + rad + 1.).ceil().min((w - 1) as f32)) as usize;
        let y0 = ((cy + dy - rad - 1.).floor().max(0.)) as usize;
        let y1 = ((cy + dy + rad + 1.).ceil().min((h - 1) as f32)) as usize;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let dist = ((px as f32 - (cx + dx)).powi(2) + (py as f32 - (cy + dy)).powi(2)).sqrt();
                let alpha = (rad + 0.5 - dist).clamp(0., 1.);
                if alpha > 0. {
                    let idx = py * w + px;
                    pixels[idx] = lerp_rgb(pixels[idx], col, alpha);
                }
            }
        }
    };
    draw_dot(0., 0., r);
    if cross {
        let off = r * 2.2 + 1.2;
        let sat = (r * 0.45).max(0.9);
        draw_dot(off, 0., sat);
        draw_dot(-off, 0., sat);
        draw_dot(0., off, sat);
        draw_dot(0., -off, sat);
    }
}

fn build_polymet_wallpaper(ctx: &Context, size: [usize; 2], id: ThemeId) -> TextureHandle {
    let [w, h] = size;
    let p = id.palette();
    let mut pixels = vec![p.bg; w * h];
    let cell = 6.0_f32;
    let cols = ((w as f32) / cell).ceil() as usize;
    let rows = ((h as f32) / cell).ceil() as usize;
    for row in 0..rows {
        let cy = (row as f32 + 0.5) * cell;
        let ny = cy / h as f32;
        for col in 0..cols {
            let cx = (col as f32 + 0.5) * cell;
            let nx = cx / w as f32;
            let (density, mix) = wave_field(nx, ny);
            if density < 0.06 {
                continue;
            }
            let rad = (density.powf(0.88) * 0.56 * cell).clamp(0.4, 0.55 * cell);
            let dot_col = lerp_rgb(p.primary, p.accent, mix);
            let x0 = ((cx - rad - 1.).floor().max(0.)) as usize;
            let x1 = ((cx + rad + 1.).ceil().min((w - 1) as f32)) as usize;
            let y0 = ((cy - rad - 1.).floor().max(0.)) as usize;
            let y1 = ((cy + rad + 1.).ceil().min((h - 1) as f32)) as usize;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let dist = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                    let alpha = (rad + 0.55 - dist).clamp(0., 1.);
                    if alpha > 0. {
                        let idx = py * w + px;
                        pixels[idx] = lerp_rgb(pixels[idx], dot_col, alpha);
                    }
                }
            }
        }
    }
    let star_col = if p.light { p.primary } else { p.accent };
    for (sx, sy, r, cross) in [
        (0.08, 0.14, 2.2, true),
        (0.24, 0.09, 1.8, false),
        (0.42, 0.16, 2.0, true),
        (0.71, 0.11, 2.3, true),
        (0.89, 0.18, 1.7, false),
        (0.14, 0.84, 1.8, false),
        (0.32, 0.90, 2.2, true),
        (0.64, 0.86, 2.1, true),
        (0.84, 0.82, 1.7, false),
        (0.93, 0.68, 2.0, true),
    ] {
        paint_sparkle(&mut pixels, w, h, sx * w as f32, sy * h as f32, r, star_col, cross);
    }
    ctx.load_texture("horizon", ColorImage::new(size, pixels), TextureOptions::LINEAR)
}

impl Horizon {
    pub fn new(ctx: &Context) -> Self {
        let id = theme::current_id();
        let glass = build_glass(ctx, id);
        Self {
            grain: None,
            glass,
            glass_theme: id,
            canvas: Rect::NOTHING,
        }
    }

    pub fn sync_theme(&mut self, ctx: &Context, id: ThemeId) {
        if self.glass_theme != id {
            self.glass = build_glass(ctx, id);
            self.glass_theme = id;
            self.grain = None;
        }
    }

    /// Paints the part of the dithered horizon that lies behind `area` and returns the painted rect.
    /// The texture covers the whole canvas at a third of its physical pixel size, so each dither dot
    /// is exactly 3x3 screen pixels and only a window resize rebuilds it.
    pub fn background(&mut self, ui: &Ui, area: Rect) -> Rect {
        let id = theme::current_id();
        self.sync_theme(ui.ctx(), id);
        let canvas = if self.canvas.is_positive() { self.canvas } else { area };
        let ppp = ui.ctx().pixels_per_point();
        let div = if id.palette().classic_horizon { 3. } else { 2. };
        let size = [
            ((canvas.width() * ppp) / div).ceil().max(1.) as usize,
            ((canvas.height() * ppp) / div).ceil().max(1.) as usize,
        ];
        if self
            .grain
            .as_ref()
            .is_none_or(|(_, current, tid)| *current != size || *tid != id)
        {
            let texture = if id.palette().classic_horizon {
                let [w, h] = size;
                const BAYER: [f32; 16] = [
                    0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.,
                ];
                let pixels = (0..w * h)
                    .map(|i| {
                        let (x, y) = ((i % w) as u32, (i / w) as u32);
                        let [r, g, b] = band(x as f32 / w as f32, y as f32 / h as f32, 0.);
                        let threshold = (BAYER[((y % 4) * 4 + x % 4) as usize] + 0.5) / 16.;
                        let flicker = 0.8 + 0.4 * hash(x, y, 1);
                        let channel = |light: f32, salt: u32| {
                            let level = light * flicker / 255. * 5.;
                            let quantized =
                                (level + threshold - 0.5).round().clamp(0., 5.) / 5. * 255.;
                            let speck = hash(x, y, salt).powi(12) * 70.;
                            (7. + quantized * 0.94 + speck).min(255.) as u8
                        };
                        Color32::from_rgb(channel(r, 2), channel(g, 3), channel(b, 4))
                    })
                    .collect();
                ui.ctx()
                    .load_texture("horizon", ColorImage::new(size, pixels), TextureOptions::NEAREST)
            } else {
                build_polymet_wallpaper(ui.ctx(), size, id)
            };
            self.grain = Some((texture, size, id));
        }
        // Fill the full visible height even while a screen transition slides `area` down.
        let painted = Rect::from_x_y_ranges(area.x_range(), area.y_range().union(ui.clip_rect().y_range()))
            .intersect(canvas);
        if let Some((texture, _, _)) = &self.grain {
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
            Stroke::new(1., theme::border()),
            StrokeKind::Inside,
        );
    }
}

pub fn glyph(p: &Painter, center: Pos2, ch: char, size: f32, color: Color32) {
    if let Some(icon) = snapicon::from_glyph(ch) {
        snapicon::paint(p, center, icon, size, color, 0.);
    } else {
        p.text(center, Align2::CENTER_CENTER, ch, FontId::proportional(size), color);
    }
}

/// Animated SnapIcon version of glyph triggered when resp is hovered or clicked.
pub fn glyph_resp(ui: &Ui, center: Pos2, ch: char, size: f32, color: Color32, resp: &Response) {
    if let Some(icon) = snapicon::from_glyph(ch) {
        snapicon::paint_resp(ui, center, icon, size, color, resp);
    } else {
        glyph(ui.painter(), center, ch, size, color);
    }
}

/// Paints a named SnapIcon with its hover micro-interaction bound to resp.
pub fn icon_resp(ui: &Ui, center: Pos2, icon: Icon, size: f32, color: Color32, resp: &Response) {
    snapicon::paint_resp(ui, center, icon, size, color, resp);
}

pub fn panel_icon(p: &Painter, c: Pos2, color: Color32) {
    snapicon::paint(p, c, Icon::PanelLeft, 13.5, color, 0.);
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
    snapicon::paint(p, c, Icon::GitPr, 13., color, 0.);
}

pub fn branch_icon(p: &Painter, c: Pos2, color: Color32) {
    snapicon::paint(p, c, Icon::GitBranch, 13., color, 0.);
}

pub fn gauge_icon(p: &Painter, c: Pos2, color: Color32) {
    snapicon::paint(p, c, Icon::Gauge, 13., color, 0.);
}

pub fn arrow_up(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8, color);
    p.line_segment([c + vec2(0., 5.), c + vec2(0., -5.)], s);
    p.add(Shape::line(vec![c + vec2(-4., -1.), c + vec2(0., -5.), c + vec2(4., -1.)], s));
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

