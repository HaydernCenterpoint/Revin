use crate::{
    horizon::{self, hash},
    snapicon::{self, Icon},
    theme::{self, ThemeId},
};
use crate::ui::*;

struct DotWave {
    canvas: Rect,
    painted: Rect,
    time: f32,
    shape: Shape,
}

pub struct Horizon {
    grain: Option<(TextureHandle, [usize; 2], ThemeId, bool)>,
    wave: Option<DotWave>,
    animation_time: f32,
    glass: TextureHandle,
    glass_theme: ThemeId,
    glass_horizon: bool,
    /// The whole window below the title bar. The wallpaper is laid out on this rect, so opening
    /// the sidebar or the terminal reveals or covers it without stretching it.
    pub canvas: Rect,
    pub animated: bool,
    pub speed: f32,
    /// A picture to show instead of the theme's background.
    pub picture: Option<std::path::PathBuf>,
    pub wallpaper: crate::appearance::Wallpaper,
    worker: Option<horizon::Worker>,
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
        ThemeId::DesktopLight | ThemeId::DesktopDark | ThemeId::FlexokiLight
        | ThemeId::TokyoNight | ThemeId::Tide | ThemeId::Transparent | ThemeId::LiquidGlass
        | ThemeId::WinterNight | ThemeId::SnowDay => {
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
    if theme::classic_horizon() {
        let image = horizon::Renderer::new([0, 0]).glass(0.);
        return ctx.load_texture("glass", image, TextureOptions::LINEAR);
    }
    let [w, h] = horizon::GLASS;
    let p = id.palette();
    let pixels = (0..w * h)
        .map(|i| {
            let nx = (i % w) as f32 / w as f32;
            let ny = (i / w) as f32 / h as f32;
            let (density, mix) = theme_wave(id, nx, ny, 0.);
            let wave_col = lerp_rgb(p.primary, p.accent, mix);
            let tint = density * if p.light { 0.09 } else { 0.16 };
            lerp_rgb(p.surface, wave_col, tint)
        })
        .collect();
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

/// Build the visible part of the halftone wave as one mesh.
fn dot_wave(canvas: Rect, painted: Rect, id: ThemeId, time: f32) -> Shape {
    let p = id.palette();

    let cell = 11.0_f32;
    let cw = canvas.width().max(1.);
    let ch = canvas.height().max(1.);
    let col_start = (((painted.left() - canvas.left()) / cell).floor().max(0.)) as usize;
    let col_end = (((painted.right() - canvas.left()) / cell).ceil().max(0.)) as usize;
    // Anchor the halftone at the lower edge, clear of the prompt and page title.
    let wave_top = canvas.top() + ch * 0.64;
    let row_start = ((painted.top().max(wave_top) - canvas.top()) / cell).floor() as usize;
    let row_end = (((painted.bottom() - canvas.top()) / cell).ceil().max(0.)) as usize;

    let mut mesh = epaint::Mesh::default();
    for row in row_start..=row_end {
        let cy = canvas.top() + (row as f32 + 0.5) * cell;
        let ny = (cy - wave_top) / (ch * 0.46);
        for col in col_start..=col_end {
            let cx = canvas.left() + (col as f32 + 0.5) * cell;
            let nx = (cx - canvas.left()) / cw;
            let (density, mix) = theme_wave(id, nx, ny, time);
            if density < 0.07 {
                continue;
            }
            let rad = (density.powf(0.88) * 0.38 * cell).max(0.6);
            let dot_col = lerp_rgb(p.primary, p.accent, mix).gamma_multiply(0.72);
            push_disc(&mut mesh, pos2(cx, cy), rad, dot_col, 10);
        }
    }

    Shape::mesh(mesh)
}

impl Horizon {
    pub fn new(ctx: &Context) -> Self {
        let id = theme::current_id();
        let horizon = theme::classic_horizon();
        let glass = build_glass(ctx, id);
        Self {
            grain: None,
            wave: None,
            animation_time: 0.,
            speed: 1.,
            picture: None,
            wallpaper: Default::default(),
            glass,
            glass_theme: id,
            glass_horizon: horizon,
            canvas: Rect::NOTHING,
            animated: true,
            worker: None,
        }
    }

    pub fn sync_theme(&mut self, ctx: &Context, id: ThemeId) {
        let horizon = theme::classic_horizon();
        if self.glass_theme != id || self.glass_horizon != horizon {
            self.glass = build_glass(ctx, id);
            self.glass_theme = id;
            self.glass_horizon = horizon;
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
        if let Some(path) = self.picture.clone() {
            self.wallpaper.paint(ui, &path, painted, canvas);
            return painted;
        }
        if theme::winter() {
            self.winter(ui, painted, canvas);
            return painted;
        }
        let horizon = theme::classic_horizon();
        if theme::glass() == Some(theme::Glass::Liquid) {
            self.lights(ui, painted);
            return painted;
        }
        if !horizon && matches!(
            id,
            ThemeId::DesktopLight
                | ThemeId::DesktopDark
                | ThemeId::FlexokiLight
                | ThemeId::TokyoNight
                | ThemeId::Transparent
                | ThemeId::LiquidGlass
        ) {
            ui.painter().rect_filled(painted, 0, theme::bg());
            return painted;
        }
        // A minimized window is never drawn, so this stops by itself there.
        let moving = self.animated;
        if moving {
            self.animation_time += ui.input(|i| i.stable_dt.min(0.1)) * self.speed;
            // The drift is slow, and every frame rebuilds the whole UI, so 30 fps is enough.
            // The horizon's worker wakes the window itself.
            if !horizon {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        let time = if self.animated { self.animation_time } else { 0. };

        if !horizon {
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
            .is_none_or(|(_, current, tid, gh)| *current != size || *tid != id || *gh != horizon)
        {
            let renderer = horizon::Renderer::new(size);
            self.glass.set(renderer.glass(time), TextureOptions::LINEAR);
            let texture = ui
                .ctx()
                .load_texture("horizon", renderer.grain(time), TextureOptions::NEAREST);
            self.grain = Some((texture, size, id, horizon));
        }
        if moving {
            let worker = self.worker.get_or_insert_with(|| horizon::Worker::new(ui.ctx()));
            if let Some(frame) = worker.take()
                && frame.size == size
                && let Some((texture, ..)) = &mut self.grain
            {
                texture.set(frame.grain, TextureOptions::NEAREST);
                self.glass.set(frame.glass, TextureOptions::LINEAR);
            }
            worker.request(size, time, ui.input(|i| i.focused));
        } else if !self.animated {
            self.worker = None;
        }
        if let Some((texture, _, _, _)) = &self.grain {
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

    fn winter(&mut self, ui: &Ui, painted: Rect, canvas: Rect) {
        let id = theme::current_id();
        let night = !theme::is_light();
        let scale = ui.ctx().pixels_per_point();
        let size = crate::winter::size(canvas, scale);
        if self.grain.as_ref().is_none_or(|(_, current, tid, _)| *current != size || *tid != id) {
            let image = crate::winter::scene(size, night);
            let texture = ui.ctx().load_texture("winter", image, TextureOptions::NEAREST);
            self.grain = Some((texture, size, id, false));
        }
        if self.animated {
            self.animation_time += ui.input(|i| i.stable_dt.min(0.1)) * self.speed;
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(83));
        }
        if let Some((texture, ..)) = &self.grain {
            ui.painter().image(texture.id(), painted, self.uv(painted), Color32::WHITE);
        }
        crate::winter::weather(ui.painter(), canvas, painted, scale, self.animation_time, night);
    }

    /// Drifting colored light behind Liquid Glass.
    fn lights(&mut self, ui: &Ui, painted: Rect) {
        let id = theme::current_id();
        let size = horizon::LIGHTS;
        if self.grain.as_ref().is_none_or(|(_, current, tid, _)| *current != size || *tid != id) {
            let image = horizon::lights(self.animation_time);
            let texture = ui.ctx().load_texture("lights", image, TextureOptions::LINEAR);
            self.grain = Some((texture, size, id, false));
        }
        if self.animated {
            self.animation_time += ui.input(|i| i.stable_dt.min(0.1)) * self.speed;
            let worker = self.worker.get_or_insert_with(|| horizon::Worker::new(ui.ctx()));
            if let Some(frame) = worker.take()
                && frame.size == size
                && let Some((texture, ..)) = &mut self.grain
            {
                texture.set(frame.grain, TextureOptions::LINEAR);
            }
            worker.request(size, self.animation_time, ui.input(|i| i.focused));
        }
        if let Some((texture, ..)) = &self.grain {
            ui.painter().image(texture.id(), painted, self.uv(painted), Color32::WHITE);
        }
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
        if let Some(glass) = theme::glass() {
            if glass == theme::Glass::Liquid
                && let Some((texture, ..)) = &self.grain
            {
                // A lens: the card shows the light behind it, magnified and shifted to its center.
                let lens = Rect::from_center_size(
                    r.center() + (self.canvas.center() - r.center()) * 0.12,
                    r.size() * 0.62,
                );
                ui.painter().add(
                    epaint::RectShape::filled(r, radius, Color32::WHITE)
                        .with_texture(texture.id(), self.uv(lens)),
                );
            }
            glass_plate(ui.painter(), r, radius);
            return;
        }
        if theme::classic_horizon() {
            let shape = epaint::RectShape::filled(r, radius, Color32::WHITE)
                .with_texture(self.glass.id(), self.uv(r));
            ui.painter().add(shape);
        } else {
            let alpha = if p.light { 250 } else { 246 };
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

/// A pane of glass: a clear body, a sheen from above, a bright upper rim, and a glint on the rim
/// that follows the pointer.
pub fn glass_plate(p: &Painter, r: Rect, radius: u8) {
    p.rect_filled(r, radius, theme::surface());
    if theme::glass() != Some(theme::Glass::Liquid) {
        p.rect_stroke(r, radius, Stroke::new(1., Color32::from_white_alpha(30)), StrokeKind::Inside);
        return;
    }
    let inset = radius as f32 * 0.55;
    let sheen = Rect::from_min_max(
        pos2(r.left() + inset, r.top() + 1.),
        pos2(r.right() - inset, r.top() + (r.height() * 0.5).min(64.)),
    );
    vertical_gradient(p, sheen, Color32::from_white_alpha(24), Color32::TRANSPARENT);
    let rim = |clip: Rect, width: f32, alpha: u8| {
        p.with_clip_rect(clip).rect_stroke(
            r,
            radius,
            Stroke::new(width, Color32::from_white_alpha(alpha)),
            StrokeKind::Inside,
        );
    };
    rim(r, 1., 34);
    let upper = |share: f32| Rect::from_min_max(r.min, pos2(r.right(), r.top() + r.height() * share));
    rim(upper(0.55), 1., 26);
    rim(upper(0.22), 1., 54);
    if let Some(pointer) = p.pointer_hover_pos()
        && r.expand(90.).contains(pointer)
    {
        for (reach, alpha) in [(240., 34), (150., 46), (80., 60)] {
            rim(Rect::from_center_size(pointer, Vec2::splat(reach)), 1.5, alpha);
        }
    }
}

/// Two-stop gradient from the top of `r` to its bottom.
pub fn vertical_gradient(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut mesh = epaint::Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

/// The moving part of a switch.
pub fn raised(p: &Painter, r: Rect, radius: u8) {
    if theme::glass().is_some() {
        p.rect_filled(r, radius, Color32::from_white_alpha(34));
        glass_plate(p, r, radius);
        return;
    }
    p.rect_filled(r.translate(vec2(0., 1.)), radius, Color32::from_black_alpha(if theme::is_light() { 18 } else { 60 }));
    p.rect_filled(r, radius, if theme::is_light() { theme::surface() } else { Color32::from_gray(58) });
    p.rect_stroke(r, radius, Stroke::new(1., theme::border()), StrokeKind::Inside);
}

/// The outer shell that holds the composer and its tray.
pub fn shell(p: &Painter, r: Rect, radius: u8) {
    if theme::glass().is_some() {
        glass_plate(p, r, radius);
        return;
    }
    let c = theme::surface_alt();
    let fill = if theme::is_light() {
        c
    } else {
        theme::solid_bg().lerp_to_gamma(theme::surface(), 0.55)
    };
    p.rect_filled(r, radius, fill.gamma_multiply(0.96));
    p.rect_stroke(r, radius, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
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

/// The Revin mark: three joined hexagons pointing left, normalized to [-0.5, 0.5].
const REVIN_LOGO_VERTS: &[[f32; 2]] = &[
    [0.02513, 0.0906], [0.04187, 0.09833], [0.05945, 0.103], [0.07747, 0.1045],
    [0.09551, 0.103], [0.1131, 0.09833], [0.1299, 0.0906], [0.2177, 0.04042],
    [0.2283, 0.03775], [0.238, 0.03777], [0.2516, 0.04228], [0.4196, 0.1389],
    [0.4338, 0.153], [0.439, 0.1723], [0.439, 0.365], [0.4338, 0.3844],
    [0.4196, 0.3985], [0.2524, 0.4948], [0.233, 0.5], [0.2137, 0.4948],
    [0.04643, 0.3985], [0.03511, 0.3885], [0.0302, 0.38], [0.02755, 0.3695],
    [0.0272, 0.2685], [0.02557, 0.2502], [0.02082, 0.2327], [0.01316, 0.2163],
    [0.002803, 0.2015], [-0.01003, 0.1887], [-0.02513, 0.1781], [-0.04187, 0.1704],
    [-0.05945, 0.1657], [-0.07747, 0.1642], [-0.09551, 0.1657], [-0.1131, 0.1704],
    [-0.1299, 0.1781], [-0.2177, 0.2283], [-0.2283, 0.231], [-0.2381, 0.2311],
    [-0.2517, 0.2267], [-0.4198, 0.1299], [-0.4339, 0.1158], [-0.4391, 0.09656],
    [-0.4391, -0.09615], [-0.434, -0.1155], [-0.4198, -0.1295], [-0.2525, -0.2259],
    [-0.238, -0.2307], [-0.2283, -0.2309], [-0.2178, -0.2282], [-0.1299, -0.1779],
    [-0.1132, -0.1702], [-0.0956, -0.1656], [-0.07759, -0.164], [-0.05958, -0.1656],
    [-0.04199, -0.1702], [-0.02526, -0.1779], [-0.0102, -0.1885], [0.002627, -0.2014],
    [0.01299, -0.2162], [0.02067, -0.2326], [0.02544, -0.2501], [0.02708, -0.2685],
    [0.02737, -0.3694], [0.03008, -0.3799], [0.03508, -0.3885], [0.04592, -0.3981],
    [0.2138, -0.4948], [0.2232, -0.4987], [0.2332, -0.5], [0.2431, -0.4987],
    [0.2525, -0.4948], [0.4198, -0.3985], [0.4339, -0.3844], [0.4391, -0.3651],
    [0.4391, -0.1724], [0.434, -0.1531], [0.4198, -0.139], [0.2525, -0.04265],
    [0.2382, -0.03785], [0.2284, -0.03786], [0.2181, -0.04061], [0.1302, -0.09083],
    [0.1135, -0.09857], [0.09593, -0.1032], [0.0779, -0.1048], [0.05987, -0.1032],
    [0.04227, -0.09857], [0.02552, -0.09083], [0.01046, -0.08026], [-0.00236, -0.06739],
    [-0.01272, -0.05258], [-0.0204, -0.03621], [-0.02517, -0.01866], [-0.02681, -0.0003069],
    [-0.02518, 0.01804], [-0.02043, 0.03556], [-0.01277, 0.05191], [-0.002414, 0.06671],
    [0.01042, 0.0796],
];

const REVIN_LOGO_TRIS: &[u32] = &[
    6, 7, 8, 6, 8, 9, 6, 9, 10, 5, 6, 10,
    5, 10, 11, 4, 5, 11, 3, 4, 11, 2, 3, 11,
    2, 11, 12, 2, 12, 13, 2, 13, 14, 1, 2, 14,
    0, 1, 14, 0, 14, 15, 0, 15, 16, 100, 0, 16,
    100, 16, 17, 100, 17, 18, 100, 18, 19, 100, 19, 20,
    20, 21, 22, 20, 22, 23, 20, 23, 24, 100, 20, 24,
    100, 24, 25, 100, 25, 26, 100, 26, 27, 100, 27, 28,
    100, 28, 29, 100, 29, 30, 100, 30, 31, 100, 31, 32,
    100, 32, 33, 100, 33, 34, 100, 34, 35, 100, 35, 36,
    100, 36, 37, 100, 37, 38, 100, 38, 39, 100, 39, 40,
    100, 40, 41, 100, 41, 42, 100, 42, 43, 100, 43, 44,
    100, 44, 45, 100, 45, 46, 46, 47, 48, 46, 48, 49,
    46, 49, 50, 46, 50, 51, 46, 51, 52, 46, 52, 53,
    46, 53, 54, 46, 54, 55, 63, 64, 65, 63, 65, 66,
    63, 66, 67, 62, 63, 67, 62, 67, 68, 61, 62, 68,
    60, 61, 68, 59, 60, 68, 59, 68, 69, 59, 69, 70,
    59, 70, 71, 59, 71, 72, 59, 72, 73, 58, 59, 73,
    57, 58, 73, 57, 73, 74, 56, 57, 74, 56, 74, 75,
    56, 75, 76, 55, 56, 76, 46, 55, 76, 46, 76, 77,
    46, 77, 78, 78, 79, 80, 78, 80, 81, 78, 81, 82,
    78, 82, 83, 78, 83, 84, 78, 84, 85, 78, 85, 86,
    46, 78, 86, 46, 86, 87, 46, 87, 88, 46, 88, 89,
    46, 89, 90, 46, 90, 91, 46, 91, 92, 46, 92, 93,
    46, 93, 94, 46, 94, 95, 46, 95, 96, 46, 96, 97,
    46, 97, 98, 46, 98, 99, 46, 99, 100,
];

fn point_in_triangle(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let sign = |p1: Pos2, p2: Pos2, p3: Pos2| {
        (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y)
    };
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    (d1 >= 0. && d2 >= 0. && d3 >= 0.) || (d1 <= 0. && d2 <= 0. && d3 <= 0.)
}

fn inside_rounded_square(x: f32, y: f32, size: f32, radius: f32) -> bool {
    if x < 0. || y < 0. || x >= size || y >= size {
        return false;
    }
    let cx = x.clamp(radius, size - radius);
    let cy = y.clamp(radius, size - radius);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= radius * radius
}

/// The official three-lobe hexagonal Devin brand mark, centered on `c`.
pub fn revin_logo_sized(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let outline = REVIN_LOGO_VERTS
        .iter()
        .map(|&[x, y]| c + vec2(x * size, y * size))
        .collect::<Vec<_>>();
    p.add(Shape::Path(epaint::PathShape {
        points: outline,
        closed: true,
        fill: color,
        stroke: epaint::PathStroke::NONE,
    }));
}

/// The official Devin brand mark at the size used by most in-app headers.
#[allow(dead_code)]
pub fn revin_logo(p: &Painter, c: Pos2, color: Color32) {
    revin_logo_sized(p, c, 17.5, color);
}

/// The Devin mark as a loader. It turns by one lobe per beat with a soft start and stop, breathes
/// slightly, and a light travels from lobe to lobe.
pub fn revin_loader_at(p: &Painter, c: Pos2, size: f32, color: Color32, time: f64) {
    const BEAT: f64 = 1.35;
    const LOBES: [[f32; 2]; 3] = [[0.233, 0.269], [-0.228, 0.], [0.233, -0.269]];
    let beats = time / BEAT;
    let x = beats.fract() as f32;
    // Quintic smoothstep: speed and acceleration are zero at both ends, so beats join smoothly.
    let eased = x * x * x * (x * (x * 6. - 15.) + 10.);
    let angle = ((beats.floor() % 3.) as f32 + eased) * std::f32::consts::TAU / 3.;
    let scale = size * (1. - 0.09 * (x * std::f32::consts::PI).sin().powi(2));
    let (sin, cos) = angle.sin_cos();
    let place = |[x, y]: [f32; 2]| c + vec2(x * cos - y * sin, x * sin + y * cos) * scale;
    let shape = |points: Vec<Pos2>, fill: Color32| {
        p.add(Shape::Path(epaint::PathShape {
            points,
            closed: true,
            fill,
            stroke: epaint::PathStroke::NONE,
        }));
    };
    shape(
        REVIN_LOGO_VERTS.iter().map(|&v| place(v)).collect(),
        color.gamma_multiply(0.42),
    );
    for (i, [cx, cy]) in LOBES.into_iter().enumerate() {
        let phase = (time / BEAT - i as f64 / 3.) as f32 * std::f32::consts::TAU;
        let glow = (0.5 + 0.5 * phase.cos()).powi(2);
        let lobe = REVIN_LOGO_VERTS
            .iter()
            .filter(|[x, y]| (x - cx).hypot(y - cy) < 0.262)
            .map(|&v| place(v))
            .collect();
        shape(lobe, color.gamma_multiply(glow * 0.9));
    }
}

pub fn revin_loader(ui: &mut Ui, size: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    revin_loader_at(ui.painter(), r.center(), size, color, ui.input(|i| i.time));
    ui.ctx().request_repaint();
}

/// Rasterizes the exact Devin mark on a white rounded squircle for the native window icon.
pub fn window_icon() -> IconData {
    application_icon([255, 255, 255])
}

pub fn application_icon(badge: [u8; 3]) -> IconData {
    const SIZE: usize = 64;
    const SS: usize = 4;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let is_light =
        badge[0] as u32 * 299 + badge[1] as u32 * 587 + badge[2] as u32 * 114 > 186_000;
    let logo = if is_light { [31u8, 91, 216] } else { [248u8, 250, 252] };
    let tris = REVIN_LOGO_TRIS
        .chunks_exact(3)
        .map(|tri| {
            [
                pos2(REVIN_LOGO_VERTS[tri[0] as usize][0], REVIN_LOGO_VERTS[tri[0] as usize][1]),
                pos2(REVIN_LOGO_VERTS[tri[1] as usize][0], REVIN_LOGO_VERTS[tri[1] as usize][1]),
                pos2(REVIN_LOGO_VERTS[tri[2] as usize][0], REVIN_LOGO_VERTS[tri[2] as usize][1]),
            ]
        })
        .collect::<Vec<_>>();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut badge_cov = 0usize;
            let mut logo_cov = 0usize;
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    if inside_rounded_square(px, py, SIZE as f32, 14.) {
                        badge_cov += 1;
                    }
                    let lp = pos2((px - 32.) / 40., (py - 32.) / 40.);
                    if tris.iter().any(|tri| point_in_triangle(lp, tri[0], tri[1], tri[2])) {
                        logo_cov += 1;
                    }
                }
            }
            let badge_a = badge_cov as f32 / (SS * SS) as f32;
            let logo_a = logo_cov as f32 / (SS * SS) as f32;
            let mut rgb = [0f32; 3];
            for ch in 0..3 {
                rgb[ch] = logo[ch] as f32 * logo_a + badge[ch] as f32 * (1. - logo_a);
            }
            let alpha = logo_a + badge_a * (1. - logo_a);
            let i = (y * SIZE + x) * 4;
            rgba[i] = rgb[0].round() as u8;
            rgba[i + 1] = rgb[1].round() as u8;
            rgba[i + 2] = rgb[2].round() as u8;
            rgba[i + 3] = (alpha * 255.).round() as u8;
        }
    }
    IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_reuses_static_frames_and_moves_in_an_inactive_window() {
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
        assert!(!std::sync::Arc::ptr_eq(&moving, &frame(true, false, 500.)));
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
        assert!(theme_wave(ThemeId::DesktopLight, 0.45, 0.50, 0.0).0 > 0.);
        assert!(theme_wave(ThemeId::DesktopDark, 0.45, 0.50, 0.0).0 > 0.);
    }

    #[test]
    fn revin_logo_mesh_indices_are_valid() {
        assert_eq!(REVIN_LOGO_TRIS.len() % 3, 0);
        assert!(REVIN_LOGO_TRIS.iter().all(|&i| (i as usize) < REVIN_LOGO_VERTS.len()));
    }

    #[test]
    fn window_icon_contains_badge_and_logo_pixels() {
        let icon = window_icon();
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        let has_white_badge = icon.rgba.chunks_exact(4).any(|px| px[3] > 240 && px[0] > 240 && px[1] > 240 && px[2] > 240);
        let has_blue_logo = icon.rgba.chunks_exact(4).any(|px| {
            px[3] > 240 && px[0] < 50 && px[1] > 70 && px[1] < 115 && px[2] > 200
        });
        assert!(has_white_badge);
        assert!(has_blue_logo);

        let dark = application_icon([15, 23, 42]);
        assert!(dark.rgba.chunks_exact(4).any(|px| px[3] > 240 && px[0] < 30 && px[1] < 40 && px[2] < 60));
        assert!(dark.rgba.chunks_exact(4).any(|px| px[3] > 240 && px[0] > 240 && px[1] > 240 && px[2] > 240));
    }
}
