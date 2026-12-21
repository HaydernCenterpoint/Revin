//! Native Rust renderer and hover micro-interaction engine for SnapIcon (https://snapicon.dev)
//! 24x24 vector icons. Geometry lives in `snapicons_data.rs`.
use crate::snapicons_data::{IconDef, Motion, icon_def};
use crate::ui::*;

pub use crate::snapicons_data::Icon;

/// Maps the UI's legacy Segoe MDL2 / private-use icon codepoints to SnapIcon vector icons.
pub fn from_glyph(ch: char) -> Option<Icon> {
    Some(match ch {
        '\u{e70f}' => Icon::Edit,
        '\u{e710}' => Icon::Plus,
        '\u{e711}' | '\u{e8bb}' => Icon::Close,
        '\u{e712}' => Icon::More,
        '\u{e713}' => Icon::Settings,
        '\u{e718}' => Icon::Pin,
        '\u{e71b}' => Icon::Link,
        '\u{e720}' => Icon::Mic,
        '\u{e721}' => Icon::Search,
        '\u{e723}' => Icon::Paperclip,
        '\u{e72b}' => Icon::ArrowLeft,
        '\u{e72c}' => Icon::Refresh,
        '\u{e72d}' => Icon::Share,
        '\u{e73e}' => Icon::Check,
        '\u{e74d}' => Icon::Trash,
        '\u{e74f}' => Icon::VolumeOff,
        '\u{e753}' => Icon::Cloud,
        '\u{e756}' => Icon::Terminal,
        '\u{e767}' => Icon::Volume,
        '\u{e774}' => Icon::Globe,
        '\u{e778}' => Icon::Phone,
        '\u{e77b}' => Icon::User,
        '\u{e787}' => Icon::Calendar,
        '\u{e7a7}' => Icon::Undo,
        '\u{e7f4}' => Icon::Monitor,
        '\u{e80f}' => Icon::Home,
        '\u{e946}' => Icon::Sliders,
        '\u{e81c}' => Icon::History,
        '\u{e823}' => Icon::Clock,
        '\u{e895}' => Icon::Repeat,
        '\u{e897}' => Icon::HelpCircle,
        '\u{e8a1}' => Icon::Eye,
        '\u{e8a5}' => Icon::FileText,
        '\u{e8a7}' => Icon::ExternalLink,
        '\u{e8b7}' => Icon::Folder,
        '\u{e8bd}' => Icon::MessageCircle,
        '\u{e8c8}' => Icon::Copy,
        '\u{e8f1}' => Icon::BookOpen,
        '\u{e902}' => Icon::Users,
        '\u{e90f}' => Icon::Wrench,
        '\u{e921}' => Icon::Minus,
        '\u{e922}' => Icon::WinMax,
        '\u{e923}' => Icon::WinRestore,
        '\u{e930}' => Icon::CircleCheck,
        '\u{e943}' => Icon::Code,
        '\u{e945}' => Icon::Zap,
        '\u{e99a}' => Icon::Bot,
        '\u{ea18}' => Icon::ShieldCheck,
        '\u{ea8f}' => Icon::Bell,
        '\u{ebe8}' => Icon::Bug,
        '\u{ec54}' => Icon::MicOff,
        '\u{f8f0}' => Icon::GitBranch,
        _ => return None,
    })
}

/// Transform applied to one animated part of a 24x24 icon.
#[derive(Clone, Copy, Debug)]
struct PartTransform {
    dx: f32,
    dy: f32,
    rot_deg: f32,
    sx: f32,
    sy: f32,
    ox: f32,
    oy: f32,
}

impl Default for PartTransform {
    fn default() -> Self {
        Self {
            dx: 0.,
            dy: 0.,
            rot_deg: 0.,
            sx: 1.,
            sy: 1.,
            ox: 12.,
            oy: 12.,
        }
    }
}

impl PartTransform {
    fn apply(&self, pt: [f32; 2]) -> [f32; 2] {
        let mut x = (pt[0] - self.ox) * self.sx;
        let mut y = (pt[1] - self.oy) * self.sy;
        if self.rot_deg.abs() > 1e-4 {
            let rad = self.rot_deg.to_radians();
            let (s, c) = rad.sin_cos();
            let rx = x * c - y * s;
            let ry = x * s + y * c;
            x = rx;
            y = ry;
        }
        [x + self.ox + self.dx, y + self.oy + self.dy]
    }
}

/// Smoothly interpolates evenly spaced keyframes with cubic ease-in-out per segment.
fn sample(keys: &[f32], t: f32) -> f32 {
    if keys.is_empty() {
        return 0.;
    }
    if keys.len() == 1 || t <= 0. {
        return keys[0];
    }
    if t >= 1. {
        return keys[keys.len() - 1];
    }
    let segs = (keys.len() - 1) as f32;
    let scaled = t * segs;
    let i = (scaled.floor() as usize).min(keys.len() - 2);
    let u = scaled - i as f32;
    let e = u * u * (3. - 2. * u);
    keys[i] + (keys[i + 1] - keys[i]) * e
}

fn part_transform(motion: Motion, part: u8, t: f32) -> PartTransform {
    let mut tf = PartTransform::default();
    if t <= 0. || t >= 1. || motion == Motion::None {
        return tf;
    }
    match motion {
        Motion::None => {}
        Motion::Bell => {
            // Exact SnapIcon bell-icon pendulum swing around (12, 3) + clapper wiggle.
            tf.ox = 12.;
            tf.oy = 3.;
            tf.rot_deg = sample(&[0., -18., 14., -10., 6., -2., 0.], t);
            if part == 1 {
                let tc = ((t - 0.07) / 0.93).clamp(0., 1.);
                tf.dx = sample(&[0., -2.5, 2.5, -1.8, 0.9, 0.], tc);
            }
        }
        Motion::Spin90 => {
            tf.rot_deg = sample(&[0., -15., 105., 90.], t);
            let s = sample(&[1., 0.94, 1.05, 1.], t);
            tf.sx = s;
            tf.sy = s;
        }
        Motion::Spin360 => {
            let e = 1. - (1. - t).powi(3);
            tf.rot_deg = 360. * e;
        }
        Motion::Rewind => {
            tf.rot_deg = sample(&[0., -34., 6., 0.], t);
        }
        Motion::Blink => {
            tf.sy = sample(&[1., 0.1, 1.14, 0.96, 1.], t);
            if part == 1 {
                let s = sample(&[1., 0.35, 1.18, 1.], t);
                tf.sx = s;
                tf.sy = s;
            }
        }
        Motion::Jolt => {
            tf.dx = sample(&[0., -1.2, 1.4, -0.9, 0.8, 0.], t);
            tf.dy = sample(&[0., -1.2, 2.2, -1., 0.4, 0.], t);
            let s = sample(&[1., 0.92, 1.12, 0.97, 1.], t);
            tf.sx = s;
            tf.sy = s;
        }
        Motion::LidLift => {
            if part == 1 {
                tf.ox = 16.;
                tf.oy = 6.;
                tf.dy = sample(&[0., -2.4, -1.6, 0.], t);
                tf.rot_deg = sample(&[0., -14., -10., 0.], t);
            } else {
                tf.rot_deg = sample(&[0., 3., -2.5, 1., 0.], t);
            }
        }
        Motion::SplitCards => {
            let d = sample(&[0., 1.8, -0.3, 0.], t);
            if part == 0 {
                tf.dx = d;
                tf.dy = -d;
            } else {
                tf.dx = -d * 0.7;
                tf.dy = d * 0.7;
            }
        }
        Motion::ExpandBrackets => match part {
            0 => tf.dx = sample(&[0., -2.2, 0.3, 0.], t),
            2 => tf.dx = sample(&[0., 2.2, -0.3, 0.], t),
            _ => tf.rot_deg = sample(&[0., 10., -4., 0.], t),
        },
        Motion::NudgeRight => {
            if part == 1 {
                tf.dx = sample(&[0., 2.4, -0.4, 0.], t);
            }
        }
        Motion::NudgeLeft => {
            if part == 0 {
                tf.dx = sample(&[0., -2.6, 0.5, 0.], t);
            } else {
                tf.dx = sample(&[0., -1.6, 0.3, 0.], t);
            }
        }
        Motion::LaunchUpRight => {
            if part == 1 {
                let d = sample(&[0., -1.2, 2.8, 1.8, 0.], t);
                tf.dx = d;
                tf.dy = -d;
            } else {
                let s = sample(&[1., 0.96, 1.03, 1.], t);
                tf.sx = s;
                tf.sy = s;
            }
        }
        Motion::GaugeSweep => {
            if part == 1 {
                tf.ox = 12.;
                tf.oy = 13.5;
                tf.rot_deg = sample(&[0., -36., 58., 42., 50., 0.], t);
            }
        }
        Motion::ClockSweep => {
            if part == 1 {
                let e = 1. - (1. - t).powi(3);
                tf.rot_deg = 360. * e;
            }
        }
        Motion::Tilt => {
            if part == 1 || part == 0 {
                tf.rot_deg = sample(&[0., -13., 10., -5., 2., 0.], t);
            }
        }
        Motion::Bounce => {
            tf.dy = sample(&[0., -2.2, 0.8, -0.5, 0.], t);
            let s = sample(&[1., 1.06, 0.96, 1.], t);
            tf.sx = s;
            tf.sy = s;
        }
        Motion::Float => {
            tf.dy = sample(&[0., 0.6, -2.2, 0.4, 0.], t);
        }
        Motion::Pulse => {
            let s = sample(&[1., 1.12, 0.95, 1.03, 1.], t);
            tf.sx = s;
            tf.sy = s;
        }
        Motion::Pop => {
            let s = sample(&[1., 0.86, 1.15, 0.97, 1.], t);
            tf.sx = s;
            tf.sy = s;
        }
        Motion::Wave => {
            tf.sy = sample(&[1., 1.38, 0.68, 1.2, 0.94, 1.], t);
        }
    }
    tf
}

/// Starts a one-shot SnapIcon animation whenever `hovered` rises from false to true or `clicked` fires.
pub fn hover_phase(ctx: &Context, id: Id, hovered: bool, clicked: bool, duration: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let key = id.with("snap_anim");
    let started = ctx.data_mut(|d| {
        let (was_hovered, started) = d.get_temp_mut_or_insert_with(key, || (false, -10.0_f64));
        if (hovered && !*was_hovered) || clicked {
            *started = now;
        }
        *was_hovered = hovered;
        *started
    });
    let elapsed = (now - started) as f32;
    if elapsed >= 0. && elapsed < duration {
        ctx.request_repaint();
        (elapsed / duration).clamp(0., 1.)
    } else {
        0.
    }
}

/// Paints a 24x24 SnapIcon centered at `center` with visual footprint matching `size`.
pub fn paint(p: &Painter, center: Pos2, icon: Icon, size: f32, color: Color32, phase: f32) {
    let def: &IconDef = icon_def(icon);
    let box_size = size * 1.18;
    let scale = box_size / 24.;
    let origin = center - vec2(box_size * 0.5, box_size * 0.5);
    let stroke_w = (scale * 1.72).clamp(1.15, 2.0);
    let stroke = Stroke::new(stroke_w, color);

    for path in def.paths {
        let tf = part_transform(def.motion, path.part, phase);
        let pts: Vec<Pos2> = path
            .pts
            .iter()
            .map(|pt| {
                let q = tf.apply(*pt);
                origin + vec2(q[0] * scale, q[1] * scale)
            })
            .collect();
        if path.closed {
            p.add(Shape::closed_line(pts, stroke));
        } else {
            p.add(Shape::line(pts, stroke));
        }
    }
    for dot in def.dots {
        let tf = part_transform(def.motion, dot.part, phase);
        let q = tf.apply(dot.pos);
        p.circle_filled(
            origin + vec2(q[0] * scale, q[1] * scale),
            (dot.r * scale).max(1.0),
            color,
        );
    }
}

/// Lines (with whether they close) and dots of an icon at rest, on its 24 unit grid.
#[allow(clippy::type_complexity)]
pub fn geometry(icon: Icon) -> (Vec<(&'static [[f32; 2]], bool)>, Vec<([f32; 2], f32)>) {
    let def = icon_def(icon);
    (
        def.paths.iter().map(|p| (p.pts, p.closed)).collect(),
        def.dots.iter().map(|d| (d.pos, d.r)).collect(),
    )
}

/// Paints a SnapIcon that runs its signature hover animation whenever `resp` is hovered or clicked.
pub fn paint_resp(
    ui: &Ui,
    center: Pos2,
    icon: Icon,
    size: f32,
    color: Color32,
    resp: &Response,
) {
    let dur = match icon_def(icon).motion {
        Motion::Bell | Motion::Spin360 | Motion::ClockSweep => 0.65,
        _ => 0.52,
    };
    let phase = hover_phase(ui.ctx(), resp.id, resp.hovered(), resp.clicked(), dur);
    paint(ui.painter(), center, icon, size, color, phase);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_app_icon_codepoints_to_non_empty_snapicons() {
        let codes = [
            '\u{e70f}', '\u{e710}', '\u{e711}', '\u{e712}', '\u{e713}', '\u{e71b}',
            '\u{e720}', '\u{e721}', '\u{e723}', '\u{e72b}', '\u{e72c}', '\u{e72d}',
            '\u{e73e}', '\u{e74d}', '\u{e74f}', '\u{e753}', '\u{e756}', '\u{e767}',
            '\u{e774}', '\u{e778}', '\u{e77b}', '\u{e787}', '\u{e7a7}', '\u{e7f4}',
            '\u{e80f}', '\u{e81c}', '\u{e823}', '\u{e895}', '\u{e897}', '\u{e8a1}',
            '\u{e8a5}', '\u{e8a7}', '\u{e8b7}', '\u{e8bb}', '\u{e8bd}', '\u{e8c8}',
            '\u{e8f1}', '\u{e902}', '\u{e90f}', '\u{e921}', '\u{e922}', '\u{e923}',
            '\u{e930}', '\u{e943}', '\u{e945}', '\u{e99a}', '\u{ea18}', '\u{ea8f}',
            '\u{ebe8}', '\u{ec54}', '\u{f8f0}',
        ];
        for ch in codes {
            let icon = from_glyph(ch).unwrap_or_else(|| panic!("unmapped glyph U+{:04X}", ch as u32));
            let def = icon_def(icon);
            assert!(
                !def.paths.is_empty() || !def.dots.is_empty(),
                "empty geometry for {icon:?}"
            );
        }
    }

    #[test]
    fn bell_animation_swings_and_returns_to_rest() {
        let rest = part_transform(Motion::Bell, 0, 0.0);
        let mid = part_transform(Motion::Bell, 0, 0.17);
        let clapper = part_transform(Motion::Bell, 1, 0.25);
        let end = part_transform(Motion::Bell, 0, 1.0);
        assert_eq!(rest.rot_deg, 0.0);
        assert!(mid.rot_deg < -10.0);
        assert!(clapper.dx.abs() > 0.5);
        assert_eq!(end.rot_deg, 0.0);
    }
}

