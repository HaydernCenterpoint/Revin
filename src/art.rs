use crate::{
    snapicon::{self, Icon},
    theme::{self, ThemeId},
};
use eframe::egui::*;

struct DotWave {
    canvas: Rect,
    painted: Rect,
    time: f32,
    shape: Shape,
}

pub struct Horizon {
    grain: Option<(TextureHandle, [usize; 2], ThemeId)>,
    wave: Option<DotWave>,
    animation_time: f32,
    glass: TextureHandle,
    glass_theme: ThemeId,
    /// The whole window below the title bar. The wallpaper is laid out on this rect, so opening
    /// the sidebar or the terminal reveals or covers it without stretching it.
    pub canvas: Rect,
    pub animated: bool,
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

/// Per-theme custom Polymet wave field returning (density 0..1, accent_mix 0..1) at normalized
/// (nx, ny) and animation time `t` in seconds.
pub fn theme_wave(id: ThemeId, nx: f32, ny: f32, t: f32) -> (f32, f32) {
    let (center, main_w, accent_off, accent_w, pulse) = match id {
        ThemeId::Tide => {
            // Rolling Cognition ocean tide swell.
            let c = 0.54 - 0.17 * (nx * 3.55 - 0.15 - t * 0.44).sin()
                + 0.13 * (nx - 0.45)
                + 0.024 * (nx * 9.0 + t * 0.85).cos();
            let ao = 0.028 * (nx * 6.5 - t * 1.15).sin();
            let p = 0.92 + 0.08 * (nx * 5.0 - t * 1.35).sin();
            (c, 0.175, ao, 0.068, p)
        }
        ThemeId::Ember => {
            // Rising diagonal solar-ember ribbon with thermal shimmer.
            let c = 0.72 - 0.46 * nx + 0.032 * (nx * 6.2 - t * 0.75).sin()
                + 0.015 * (nx * 13.0 + t * 1.4).cos();
            let ao = 0.018 * (nx * 8.0 - t * 1.3).cos();
            let p = 0.93 + 0.07 * (nx * 7.0 - t * 1.8).sin();
            (c, 0.165, ao, 0.056, p)
        }
        ThemeId::Moss => {
            // Organic forest V-valley wave swaying gently.
            let c = 0.37 + 0.25 * (nx * std::f32::consts::PI).sin()
                + 0.028 * (nx * 7.2 + t * 0.55).cos();
            let ao = 0.024 * (nx * 5.5 - t * 0.8).sin();
            let p = 0.94 + 0.06 * (nx * 4.5 + t * 0.95).sin();
            (c, 0.168, ao, 0.062, p)
        }
        ThemeId::Clay => {
            // Sculptural terracotta desert arch.
            let c = 0.62 - 0.22 * (nx * 3.2 - 0.15).sin()
                + 0.022 * (nx * 5.2 - t * 0.36).sin();
            let ao = -0.026 + 0.02 * (nx * 6.0 + t * 0.55).cos();
            let p = 0.95 + 0.05 * (nx * 4.0 - t * 0.75).sin();
            (c, 0.172, ao, 0.060, p)
        }
        ThemeId::Dusk => {
            // Pulsing diagonal synth-wave ribbon.
            let c = 0.36 + 0.26 * nx
                + 0.036 * (nx * 8.2 - t * 1.05).sin()
                + 0.016 * (nx * 14.0 + t * 1.65).cos();
            let ao = 0.022 * (nx * 9.5 - t * 1.45).sin();
            let p = 0.90 + 0.10 * (nx * 6.5 - t * 2.1).sin();
            (c, 0.178, ao, 0.064, p)
        }
        ThemeId::Fern => {
            // Calm rising botanical swell.
            let c = 0.66 - 0.28 * nx + 0.038 * (nx * 5.0 - t * 0.44).sin();
            let ao = 0.02 * (nx * 6.4 + t * 0.7).sin();
            let p = 0.94 + 0.06 * (nx * 4.2 - t * 0.85).cos();
            (c, 0.175, ao, 0.068, p)
        }
        ThemeId::Cherry => {
            // Kinetic peaked chevron crest.
            let peak = 1.0 - (nx * 2.1 - 0.92).abs().min(1.0);
            let c = 0.58 - 0.22 * peak + 0.026 * (nx * 9.2 - t * 1.25).sin();
            let ao = 0.024 * (nx * 7.8 + t * 1.5).cos();
            let p = 0.90 + 0.10 * (nx * 8.0 - t * 2.2).sin();
            (c, 0.170, ao, 0.060, p)
        }
        ThemeId::Saffron => {
            // Golden silk V-ribbon with inner cobalt stream.
            let c = 0.41 + 0.19 * (nx * 3.1 + 0.2).sin()
                + 0.026 * (nx * 7.0 - t * 0.65).sin();
            let ao = 0.018 * (nx * 8.5 + t * 1.05).sin();
            let p = 0.94 + 0.06 * (nx * 5.5 - t * 1.1).sin();
            (c, 0.172, ao, 0.064, p)
        }
        ThemeId::Abyss => {
            // Bioluminescent deep-sea arch current.
            let c = 0.58 - 0.22 * (nx * 3.4 - 0.20 - t * 0.34).sin()
                + 0.026 * (nx * 8.0 + t * 0.78).cos();
            let ao = 0.026 * (nx * 6.8 - t * 1.05).sin();
            let p = 0.91 + 0.09 * (nx * 5.8 - t * 1.45).sin();
            (c, 0.175, ao, 0.065, p)
        }
        ThemeId::Bloom => {
            // Floating petal S-ribbon.
            let c = 0.48 + 0.15 * (nx * 4.4 - 0.60 - t * 0.52).sin()
                + 0.022 * (nx * 8.5 + t * 0.85).cos();
            let ao = 0.024 * (nx * 6.2 - t * 0.95).cos();
            let p = 0.93 + 0.07 * (nx * 5.0 - t * 1.2).sin();
            (c, 0.175, ao, 0.066, p)
        }
        ThemeId::DevinDark => {
            let c = 0.50 - 0.18 * (nx * std::f32::consts::PI * 1.12 - 0.30).sin();
            (c, 0.18, 0.0, 0.065, 1.0)
        }
    };
    let d = ny - center;
    let main = (-(d / main_w).powi(2)).exp();
    let accent = (-((d - accent_off) / accent_w).powi(2)).exp();
    let density = ((main * 0.96 + accent * 0.34) * pulse).clamp(0., 1.);
    let mix = (accent * 1.2).clamp(0., 1.);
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
                let (density, mix) = theme_wave(id, nx, ny, 0.);
                let wave_col = lerp_rgb(p.primary, p.accent, mix);
                let tint = density * if p.light { 0.09 } else { 0.16 };
                lerp_rgb(p.surface, wave_col, tint)
            })
            .collect()
    };
    ctx.load_texture("glass", ColorImage::new([w, h], pixels), TextureOptions::LINEAR)
}

fn push_disc(mesh: &mut epaint::Mesh, center: Pos2, radius: f32, color: Color32, segs: usize) {
    if radius < 0.45 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    mesh.vertices.push(epaint::Vertex {
        pos: center,
        uv: epaint::WHITE_UV,
        color,
    });
    for i in 0..segs {
        let a = i as f32 * (std::f32::consts::TAU / segs as f32);
        mesh.vertices.push(epaint::Vertex {
            pos: pos2(center.x + radius * a.cos(), center.y + radius * a.sin()),
            uv: epaint::WHITE_UV,
            color,
        });
    }
    for i in 0..segs {
        let next = if i + 1 == segs { 1 } else { (i + 2) as u32 };
        mesh.indices.push(base);
        mesh.indices.push(base + 1 + i as u32);
        mesh.indices.push(base + next);
    }
}

/// Build one mesh for the Polymet halftone wave and drifting sparkles.
fn dot_wave(canvas: Rect, painted: Rect, id: ThemeId, time: f32) -> Shape {
    let p = id.palette();

    let cell = 13.0_f32;
    let cw = canvas.width().max(1.);
    let ch = canvas.height().max(1.);
    let col_start = (((painted.left() - canvas.left()) / cell).floor().max(0.)) as usize;
    let col_end = (((painted.right() - canvas.left()) / cell).ceil().max(0.)) as usize;
    let row_start = (((painted.top() - canvas.top()) / cell).floor().max(0.)) as usize;
    let row_end = (((painted.bottom() - canvas.top()) / cell).ceil().max(0.)) as usize;

    let mut mesh = epaint::Mesh::default();
    for row in row_start..=row_end {
        let cy = canvas.top() + (row as f32 + 0.5) * cell;
        let ny = (cy - canvas.top()) / ch;
        for col in col_start..=col_end {
            let cx = canvas.left() + (col as f32 + 0.5) * cell;
            let nx = (cx - canvas.left()) / cw;
            let (density, mix) = theme_wave(id, nx, ny, time);
            if density < 0.07 {
                continue;
            }
            let rad = (density.powf(0.88) * 0.54 * cell).clamp(0.6, 0.53 * cell);
            let dot_col = lerp_rgb(p.primary, p.accent, mix);
            push_disc(&mut mesh, pos2(cx, cy), rad, dot_col, 10);
        }
    }

    // Animated 4-dot geometric sparkles and drifting stars customized per theme.
    let star_col = if p.light { p.primary } else { p.accent };
    let drift_up = matches!(id, ThemeId::Ember | ThemeId::Moss | ThemeId::Cherry);
    for (i, &(sx, sy, base_r, cross)) in [
        (0.08, 0.14, 3.6, true),
        (0.24, 0.09, 2.8, false),
        (0.42, 0.16, 3.2, true),
        (0.58, 0.08, 2.5, false),
        (0.71, 0.12, 3.8, true),
        (0.89, 0.18, 2.7, false),
        (0.14, 0.84, 2.8, false),
        (0.32, 0.90, 3.6, true),
        (0.52, 0.88, 2.6, false),
        (0.68, 0.85, 3.5, true),
        (0.84, 0.82, 2.7, false),
        (0.93, 0.68, 3.4, true),
    ]
    .iter()
    .enumerate()
    {
        let phase = i as f32 * 1.17;
        let twinkle = 0.65 + 0.35 * (time * 1.9 + phase).sin();
        let dx = (time * 0.55 + phase).sin() * 7.0;
        let dy = if drift_up {
            -(((time * 10.0 + phase * 18.0) % 60.0) - 30.0) * 0.35
        } else {
            (time * 0.72 + phase * 1.3).cos() * 6.0
        };
        let c = pos2(canvas.left() + sx * cw + dx, canvas.top() + sy * ch + dy);
        if !painted.expand(24.).contains(c) {
            continue;
        }
        let col = if i % 3 == 0 {
            lerp_rgb(star_col, p.primary, 0.4)
        } else {
            star_col
        };
        let r = base_r * twinkle;
        push_disc(&mut mesh, c, r, col, 10);
        if cross {
            let off = r * 2.1 + 2.4;
            let sat = (r * 0.46).max(1.2);
            push_disc(&mut mesh, pos2(c.x + off, c.y), sat, col, 8);
            push_disc(&mut mesh, pos2(c.x - off, c.y), sat, col, 8);
            push_disc(&mut mesh, pos2(c.x, c.y + off), sat, col, 8);
            push_disc(&mut mesh, pos2(c.x, c.y - off), sat, col, 8);
        }
    }

    Shape::mesh(mesh)
}

impl Horizon {
    pub fn new(ctx: &Context) -> Self {
        let id = theme::current_id();
        let glass = build_glass(ctx, id);
        Self {
            grain: None,
            wave: None,
            animation_time: 0.,
            glass,
            glass_theme: id,
            canvas: Rect::NOTHING,
            animated: true,
        }
    }

    pub fn sync_theme(&mut self, ctx: &Context, id: ThemeId) {
        if self.glass_theme != id {
            self.glass = build_glass(ctx, id);
            self.glass_theme = id;
            self.grain = None;
            self.wave = None;
        }
    }

    /// Paints the part of the dithered horizon that lies behind `area` and returns the painted rect.
    /// The texture covers the whole canvas at a third of its physical pixel size, so each dither dot
    /// is exactly 3x3 screen pixels and only a window resize rebuilds it.
    pub fn background(&mut self, ui: &Ui, area: Rect) -> Rect {
        let id = theme::current_id();
        self.sync_theme(ui.ctx(), id);
        let canvas = if self.canvas.is_positive() { self.canvas } else { area };
        // Fill the full visible height even while a screen transition slides `area` down.
        let painted = Rect::from_x_y_ranges(area.x_range(), area.y_range().union(ui.clip_rect().y_range()))
            .intersect(canvas);
        if self.animated && ui.input(|i| i.focused) {
            self.animation_time += ui.input(|i| i.stable_dt.min(0.1));
            ui.ctx().request_repaint();
        }
        let time = if self.animated { self.animation_time } else { 0. };

        if !id.palette().classic_horizon {
            // Mesh shapes share their vertex buffers via Arc, including on unrelated UI repaints.
            if self.wave.as_ref().is_some_and(|wave| {
                wave.canvas != canvas || wave.painted != painted || wave.time != time
            }) {
                self.wave = None;
            }
            let wave = self.wave.get_or_insert_with(|| DotWave {
                canvas,
                painted,
                time,
                shape: dot_wave(canvas, painted, id, time),
            });
            let painter = ui.painter().with_clip_rect(painted);
            painter.rect_filled(painted, 0, id.palette().bg);
            painter.add(wave.shape.clone());
            return painted;
        }

        let ppp = ui.ctx().pixels_per_point();
        let size = [
            ((canvas.width() * ppp) / 3.).ceil().max(1.) as usize,
            ((canvas.height() * ppp) / 3.).ceil().max(1.) as usize,
        ];
        if self
            .grain
            .as_ref()
            .is_none_or(|(_, current, tid)| *current != size || *tid != id)
        {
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
            let texture = ui
                .ctx()
                .load_texture("horizon", ColorImage::new(size, pixels), TextureOptions::NEAREST);
            self.grain = Some((texture, size, id));
        }
        if let Some((texture, _, _)) = &self.grain {
            ui.painter().image(texture.id(), painted, self.uv(painted), Color32::WHITE);
        }
        // Gentle animated starlight shimmer on the classic Devin Dark Horizon.
        if self.animated {
            let p = ui.painter().with_clip_rect(painted);
            for i in 0..18 {
                let f = i as f32;
                let sx = hash(i as u32 + 11, 3, 7);
                let sy = hash(i as u32 + 29, 9, 13);
                let pos = pos2(canvas.left() + sx * canvas.width(), canvas.top() + sy * canvas.height());
                if !painted.contains(pos) {
                    continue;
                }
                let alpha = ((0.25 + 0.75 * ((time * 1.4 + f * 1.7).sin() * 0.5 + 0.5)) * 160.) as u8;
                p.circle_filled(pos, 1.35, Color32::from_white_alpha(alpha));
            }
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
        let p = theme::current();
        if p.classic_horizon {
            let shape = epaint::RectShape::filled(r, radius, Color32::WHITE)
                .with_texture(self.glass.id(), self.uv(r));
            ui.painter().add(shape);
        } else {
            let alpha = if p.light { 226 } else { 216 };
            let fill = Color32::from_rgba_unmultiplied(p.surface.r(), p.surface.g(), p.surface.b(), alpha);
            ui.painter().rect_filled(r, radius, fill);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_reuses_static_frames_and_pauses_when_unfocused() {
        let ctx = Context::default();
        let mut art = Horizon::new(&ctx);
        let mut frame = |animated, focused, width| {
            art.animated = animated;
            let area = Rect::from_min_size(Pos2::ZERO, vec2(width, 300.));
            let input = RawInput { focused, screen_rect: Some(area), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                art.background(ui, area);
            });
            output.textures_delta.clear();
            let Shape::Mesh(mesh) = &art.wave.as_ref().unwrap().shape else { panic!() };
            mesh.clone()
        };
        let first = frame(false, true, 400.);
        assert!(std::sync::Arc::ptr_eq(&first, &frame(false, true, 400.)));
        assert!(!std::sync::Arc::ptr_eq(&first, &frame(false, true, 500.)));
        let moving = frame(true, true, 500.);
        assert!(std::sync::Arc::ptr_eq(&moving, &frame(true, false, 500.)));
        assert!(!std::sync::Arc::ptr_eq(&moving, &frame(true, true, 500.)));
    }

    #[test]
    fn theme_waves_animate_over_time_and_differ_across_palettes() {
        let t0 = theme_wave(ThemeId::Tide, 0.45, 0.50, 0.0);
        let t1 = theme_wave(ThemeId::Tide, 0.45, 0.50, 2.2);
        assert_ne!(t0, t1);
        let ember = theme_wave(ThemeId::Ember, 0.25, 0.60, 0.0);
        let moss = theme_wave(ThemeId::Moss, 0.25, 0.60, 0.0);
        assert_ne!(ember, moss);
    }
}
