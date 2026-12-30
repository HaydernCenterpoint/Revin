use crate::{
    horizon::{self, hash},
    motion,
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
        | ThemeId::NewYear | ThemeId::NewYearDawn => {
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
        if theme::new_year() {
            self.harbor(ui, painted, canvas);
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
                | ThemeId::Ember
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

    fn harbor(&mut self, ui: &Ui, painted: Rect, canvas: Rect) {
        if theme::high_contrast() {
            ui.painter().rect_filled(painted, 0, theme::bg());
            return;
        }
        let id = theme::current_id();
        let night = !theme::is_light();
        let scale = ui.ctx().pixels_per_point();
        let size = crate::new_year::size(canvas, scale);
        if self.grain.as_ref().is_none_or(|(_, current, tid, _)| *current != size || *tid != id) {
            let image = crate::new_year::scene(size, night);
            let texture = ui.ctx().load_texture("harbor", image, TextureOptions::NEAREST);
            self.grain = Some((texture, size, id, false));
        }
        if let Some((texture, ..)) = &self.grain {
            ui.painter().image(texture.id(), painted, self.uv(painted), Color32::WHITE);
        }
        let moving = self.animated && self.speed > 0. && crate::appearance::motion_scale() > 0.;
        if moving && ui.input(|i| i.focused) {
            self.animation_time += ui.input(|i| i.stable_dt.min(0.1)) * self.speed;
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(83));
        }
        crate::new_year::fireworks(ui.painter(), canvas, painted, if moving { self.animation_time } else { 0. }, night);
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

/// The mark: an R of blocks whose leg breaks off. Runs of blocks as x, y, width and height on a
/// grid of 5 by 7.
const LOGO_BODY: [[u8; 4]; 4] = [[0, 0, 1, 7], [1, 0, 3, 1], [4, 1, 1, 2], [1, 3, 3, 1]];
const LOGO_LEG: [[u8; 2]; 3] = [[2, 4], [3, 5], [4, 6]];
/// Every block in the order a pen would draw it.
const LOGO_STROKE: [[u8; 2]; 18] = [
    [0, 6], [0, 5], [0, 4], [0, 3], [0, 2], [0, 1], [0, 0], [1, 0], [2, 0], [3, 0], [4, 1], [4, 2], [3, 3], [2, 3],
    [1, 3], [2, 4], [3, 5], [4, 6],
];

/// The rust color of the leg, as bright as the rest of the mark allows.
fn logo_rust(color: Color32) -> Color32 {
    let rust = if theme::is_light() { Color32::from_rgb(217, 86, 31) } else { Color32::from_rgb(255, 122, 61) };
    rust.gamma_multiply(color.a() as f32 / 255.)
}

/// Where the blocks of a mark of this height go, on whole pixels so that they stay sharp.
fn logo_grid(p: &Painter, c: Pos2, size: f32) -> impl Fn(u8, u8, u8, u8) -> Rect {
    let scale = p.pixels_per_point();
    let block = (size * scale / 7.).round().max(1.);
    let left = (c.x * scale - block * 2.5).round();
    let top = (c.y * scale - block * 3.5).round();
    move |x, y, w, h| {
        let at = pos2(left + block * x as f32, top + block * y as f32) / scale;
        Rect::from_min_size(at, vec2(block * w as f32, block * h as f32) / scale)
    }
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

/// The Revin mark, centered on `c`.
pub fn revin_logo_sized(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let grid = logo_grid(p, c, size);
    for [x, y, w, h] in LOGO_BODY {
        p.rect_filled(grid(x, y, w, h), 0, color);
    }
    for [x, y] in LOGO_LEG {
        p.rect_filled(grid(x, y, 1, 1), 0, logo_rust(color));
    }
}

/// A single track fans out into parallel work and rejoins at review.
pub fn switchyard(ui: &Ui, area: Rect, salt: &str) {
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let at = |x: f32, y: f32| pos2(area.left() + x * area.width(), area.center().y + y * area.height());
    let size = (area.height() / 46.).clamp(1., 2.6);
    let t = motion::appear(ui.ctx(), ui.scope_id().with(salt), 0.52);
    for lane in -2..=2 {
        let y = lane as f32 * 0.185;
        let ink = if lane == 0 { theme::primary() } else { theme::primary().gamma_multiply(0.4) };
        let points = [at(0., 0.), at(0.14, 0.), at(0.35, y), at(0.67, y), at(0.86, 0.), at(1., 0.)];
        for pair in points.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let end = ((at(t, 0.).x - a.x) / (b.x - a.x)).clamp(0., 1.);
            if end > 0. {
                p.line_segment([a, a + (b - a) * end], Stroke::new(size, ink));
            }
        }
        let x = 0.5 + lane as f32 * 0.055;
        if t >= x {
            p.circle_filled(at(x, y), size * 3.1, theme::solid_bg());
            p.circle_stroke(at(x, y), size * 2.5, Stroke::new(size, ink));
        }
    }
}

/// The mark as a loader: a light runs along the letter and out through its leg.
pub fn revin_loader_at(p: &Painter, c: Pos2, size: f32, color: Color32, time: f64) {
    const LAP: f64 = 1.5;
    const TAIL: f32 = 9.;
    let blocks = LOGO_STROKE.len() as f32;
    let head = (time / LAP).fract() as f32 * (blocks + TAIL);
    let grid = logo_grid(p, c, size);
    for (i, [x, y]) in LOGO_STROKE.into_iter().enumerate() {
        let behind = head - i as f32;
        let light = if behind < 0. { 0. } else { (1. - behind / TAIL).max(0.) };
        let ink = if LOGO_LEG.contains(&[x, y]) { logo_rust(color) } else { color };
        p.rect_filled(grid(x, y, 1, 1), 0, ink.gamma_multiply(0.3 + 0.7 * light));
    }
}

pub fn revin_loader(ui: &mut Ui, size: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    revin_loader_at(ui.painter(), r.center(), size, color, ui.input(|i| i.time));
    ui.ctx().request_repaint();
}

/// Rasterizes the exact Devin mark on a white rounded squircle for the native window icon.
const ICON_TILE: [u8; 3] = [27, 30, 38];

pub fn window_icon() -> IconData {
    app_icon(64)
}

pub fn app_icon(size: usize) -> IconData {
    icon_on(size, ICON_TILE)
}

/// The icon on a tile of the user's color.
pub fn application_icon(tile: [u8; 3]) -> IconData {
    icon_on(64, tile)
}

/// The mark on a tile, with blocks on whole pixels at every size.
fn icon_on(size: usize, tile: [u8; 3]) -> IconData {
    const SAMPLES: usize = 4;
    let bright = tile.iter().zip([299, 587, 114]).map(|(part, weight)| u32::from(*part) * weight).sum::<u32>();
    let (letter, rust) = match bright > 150_000 {
        true => ([23, 24, 28], [217, 86, 31]),
        false => ([246, 242, 236], [255, 122, 61]),
    };
    let block = ((size as f32 * 0.1).round() as usize).max(1);
    let (left, top) = ((size - block * 5) / 2, (size - block * 7) / 2);
    let block_at = |x: usize, y: usize| {
        let (x, y) = (x.checked_sub(left)? / block, y.checked_sub(top)? / block);
        let place = [u8::try_from(x).ok()?, u8::try_from(y).ok()?];
        let leg = LOGO_LEG.contains(&place);
        LOGO_STROKE.contains(&place).then_some(if leg { rust } else { letter })
    };
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let inside = (0..SAMPLES * SAMPLES).filter(|i| {
                let at = |cell: usize, part: usize| cell as f32 + (part as f32 + 0.5) / SAMPLES as f32;
                inside_rounded_square(at(x, i % SAMPLES), at(y, i / SAMPLES), size as f32, size as f32 * 0.22)
            });
            let cover = inside.count() * 255 / (SAMPLES * SAMPLES);
            rgba.extend(block_at(x, y).unwrap_or(tile));
            rgba.push(cover as u8);
        }
    }
    IconData { rgba, width: size as u32, height: size as u32 }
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
    fn the_stroke_covers_the_whole_mark_once() {
        let mut runs: Vec<[u8; 2]> = LOGO_LEG.to_vec();
        for [x, y, w, h] in LOGO_BODY {
            runs.extend((x..x + w).flat_map(|x| (y..y + h).map(move |y| [x, y])));
        }
        let mut stroke = LOGO_STROKE.to_vec();
        runs.sort();
        stroke.sort();
        assert_eq!(runs, stroke);
        stroke.dedup();
        assert_eq!(stroke.len(), LOGO_STROKE.len());
    }

    #[test]
    fn the_icon_has_a_tile_the_letter_and_its_leg_at_every_size() {
        for size in [16, 24, 32, 64, 256] {
            let icon = app_icon(size);
            assert_eq!(icon.rgba.len(), size * size * 4);
            let count = |ink: [u8; 4]| icon.rgba.chunks_exact(4).filter(|pixel| **pixel == ink).count();
            assert_eq!(count([255, 122, 61, 255]) * 5, count([246, 242, 236, 255]), "{size}");
            assert!(count([27, 30, 38, 255]) > size * size / 2, "{size}");
            assert_eq!(icon.rgba[3], 0, "{size}");
        }
        // A light tile gets a dark letter.
        let light = application_icon([255, 255, 255]);
        assert!(light.rgba.chunks_exact(4).any(|pixel| pixel == [23, 24, 28, 255]));
    }

    /// `scripts/pack_icon.py` turns these into the files in `assets`.
    #[test]
    #[ignore = "writes the icon as pictures"]
    fn write_icon() {
        let folder = std::path::PathBuf::from(std::env::var_os("ICON_OUT").unwrap());
        for size in [16, 20, 24, 32, 40, 48, 64, 128, 256, 1024] {
            let icon = app_icon(size);
            let picture = image::RgbaImage::from_raw(icon.width, icon.height, icon.rgba.clone()).unwrap();
            picture.save(folder.join(format!("{size}.png"))).unwrap();
        }
    }
}
