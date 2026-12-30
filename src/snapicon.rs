//! Tonal 24px Collection. Keep the glyph adapter for older controls.
use crate::tonal_data::layers;
use crate::ui::*;
use std::fmt::Write;

pub use crate::tonal_data::Icon;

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

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn beat(t: f32, start: f32, peak: f32, end: f32) -> f32 {
    ease((t - start) / (peak - start)) * (1. - ease((t - peak) / (end - peak)))
}

// Layer indices follow the supplied SVG, including its secondary fill group.
fn layer(icon: Icon, i: usize, part: &str, t: f32, out: &mut String) {
    use Icon::*;
    let swell = beat(t, 0., 0.42, 1.);
    let later = beat(t, 0.24, 0.59, 1.);
    let mut transform = String::new();
    let mut opacity = 1.;
    let mut draw = 1.;
    let shift = |x: f32, y: f32| format!("translate({x} {y})");
    let scale = |x: f32, y: f32, sx: f32, sy: f32| {
        format!("translate({x} {y}) scale({sx} {sy}) translate({} {})", -x, -y)
    };
    let stagger = |index: usize| {
        let start = index as f32 * 0.09;
        beat(t, start, start + 0.21, start + 0.55)
    };
    match icon {
        Bot if i == 3 || i == 4 => {
            let blink = beat(t, 0.42, 0.51, 0.62);
            let gaze = -1.35 * beat(t, 0., 0.22, 0.5) + 1.3 * beat(t, 0.48, 0.72, 1.);
            transform = shift(gaze, 0.) + &scale(12., 8.25, 1. + blink, 1. - 0.89 * blink);
        }
        Bot if i == 1 => transform = scale(12., 4., 1., 1. + 0.63 * later),
        MessageCircle if i == 2 => return,
        More => return,
        Clock if i == 2 => transform = format!("rotate({} 12 12)", 360. * ease(t)),
        History if i == 1 => transform = format!("rotate({} 12 12)", -360. * ease(t)),
        Settings if i == 1 => transform = scale(12., 12., 1. + 0.35 * later, 1. + 0.35 * later),
        Settings => transform = format!("rotate({} 12 12)", 48. * swell - 6. * later),
        Gauge if i == 4 => transform = format!("rotate({} 12 14)", -35. * stagger(0) + 60. * later),
        Bell if i == 3 => transform = shift(2.1 * (stagger(1) - stagger(4)), 0.),
        Bell | Ring => transform = scale(12., 18., 1. + 0.09 * stagger(0), 1. - 0.16 * stagger(0)),
        Trash if i == 2 => transform = format!("translate(0 {}) rotate({} 4 5)", -1.4 * swell, -9. * swell),
        Trash if i >= 3 => transform = scale(12., 16., 1., 1. - 0.85 * later),
        Terminal if i == 1 => transform = shift(-1.7 * swell, 0.),
        Terminal if i == 2 => {
            transform = shift(2.7 * later, 0.);
            opacity = 1. - 0.94 * stagger(0);
        }
        Search if i == 1 => transform = shift(1.4 * later, 1.4 * later),
        Search => transform = scale(11., 11., 1. + 0.17 * swell, 1. + 0.17 * swell),
        FileText if (1..=3).contains(&i) => {
            let k = 1. - 0.95 * stagger(3 - i);
            transform = scale(8., 12., k, 1.);
        }
        Waveform => {
            let k = 1. - 0.7 * beat(t, 0., 0.33, 1.);
            let pulse = (t * 10. + i as f32).sin() * swell;
            transform = scale(12., 12., 1., (k + 0.42 * pulse).clamp(0.18, 1.1));
        }
        Volume if i >= 2 => opacity = 1. - 0.95 * stagger((i - 2) * 2),
        Mic if i <= 1 => transform = shift(0., -1.7 * swell),
        Eye if i == 3 => transform = shift(-2.4 * stagger(0) + 2.4 * stagger(4), 0.),
        Eye => transform = scale(12., 14., 1., 1. - 0.8 * beat(t, 0.31, 0.43, 0.55)),
        Code => transform = shift(if i == 0 { 2. * swell } else { -2. * swell }, 0.),
        Plus if i == 0 => transform = scale(12., 12., 1., 1. - 0.92 * stagger(0)),
        Plus => transform = scale(12., 12., 1. + 0.35 * later, 1.),
        Copy | WinRestore => {
            let d = if i == 1 { 2.1 * later } else { -1.65 * swell };
            transform = shift(d, d);
        }
        Link | Languages => transform = shift(if i == 1 { -1.9 * swell } else { 1.9 * later }, 0.),
        Send if i == 0 => transform = scale(12., 6., 1., 1. - 0.64 * swell),
        Send => transform = shift(0., 2. * stagger(0) - 3. * later),
        ExternalLink | Share if i == if icon == Share { 2 } else { 0 } => transform = shift(2. * swell, -2. * swell),
        ArrowLeft if i == 0 => transform = scale(5.5, 12., 1. - 0.64 * later, 1.),
        ArrowLeft => transform = shift(-3. * swell, 0.),
        Sliders => {
            let (x, k) = match i {
                0 | 1 | 3 => (10., 4. * stagger(0)),
                2 | 5 | 6 => (16., -6. * stagger(2)),
                _ => (12., 3. * stagger(4)),
            };
            transform = match i {
                2..=4 => shift(k, 0.),
                0 | 6 | 8 => scale(4., 12., 1. + k / (x - 4.), 1.),
                _ => scale(20., 12., 1. - k / (20. - x), 1.),
            };
        }
        PanelLeft | PanelRight | PanelBottom if i >= 2 => {
            transform = match icon {
                PanelLeft => shift(-3. * swell, 0.),
                PanelRight => shift(3. * swell, 0.),
                _ => shift(0., 3. * swell),
            };
            if i == 3 { opacity = 1. - swell; }
        }
        Sparkles | Grid | Bug | Users | Brain if i > 0 => {
            let pulse = stagger((i - 1) % 5);
            transform = shift(0., -1.85 * pulse);
            opacity = 1. - 0.62 * pulse;
        }
        Edit if i != 3 => transform = shift(3. * swell, -2. * stagger(0)),
        Edit => transform = scale(22., 22., 1. - 0.87 * later, 1.),
        Signpost | GitBranch | GitPr if i > 0 => opacity = 1. - 0.57 * stagger(i % 5),
        Folder | FolderOpen if i != 1 => transform = scale(12., 20., 1., 1. - 0.38 * swell),
        FolderOpen => {}
        User if i == 2 => transform = shift(0., 2. * stagger(0) - 1.3 * later),
        Calendar if i == 4 => transform = shift(0., 2. * later),
        WinMax => transform = scale(12., 12., 1. - 0.32 * swell, 1. - 0.32 * later),
        Minus => transform = scale(12., 12., 1. - 0.65 * swell, 1.),
        Home | Bot | MessageCircle | Signpost | GitPr | GitBranch | Clock | History
        | Terminal | Calendar | FileText | Gauge | User | Volume | Mic | PanelLeft
        | PanelRight | PanelBottom | Folder | ExternalLink | Share => {}
        // Trace the detail paths in order. Leave the tonal base in place as a guide.
        _ if !part.starts_with("<g") => {
            let delay = (i % 4) as f32 * 0.07;
            draw = 1. - 0.92 * beat(t, delay, delay + 0.23, delay + 0.75);
        }
        _ => {}
    }
    if draw < 1. {
        let _ = write!(out, "<g opacity='0.52'>{part}</g><g stroke-dasharray='{} 160'>", 96. * draw.powi(2));
    } else {
        let _ = write!(out, "<g transform='{transform}' opacity='{opacity}'>");
    }
    out.push_str(part);
    out.push_str("</g>");
}

fn accents(icon: Icon, t: f32, out: &mut String) {
    use Icon::*;
    let rise = beat(t, 0., 0.36, 1.);
    let mut dot = |x: f32, y: f32, r: f32| {
        let _ = write!(out, "<circle cx='{x}' cy='{y}' r='{r}' fill='currentColor'/>");
    };
    match icon {
        Home => {
            let h = 8. * rise;
            let _ = write!(out, "<rect x='9' y='{}' width='6' height='{h}' rx='1.5' fill='currentColor'/>", 21. - h);
        }
        More | MessageCircle => {
            let (gap, y, radius) = if icon == More { (6., 12.5, 1.75) } else { (4., 11.5, 1.) };
            for i in 0..3 {
                let d = i as f32 * 0.16;
                let lift = beat(t, d, d + 0.19, d + 0.53);
                dot(12. + gap * (i as f32 - 1.), y - 3.6 * lift, radius + 0.5 * lift);
            }
        }
        Signpost => {
            let y = 5. + 7. * ease(t * 3.);
            let x = 7. * ease((t - 0.3) * 3.);
            let drop = 7. * ease((t - 0.61) * 3.3);
            for dx in [-x, x] { dot(12. + dx, y + drop, 1.85 * beat(t, 0., 0.22, 1.)); }
        }
        GitPr | GitBranch => {
            let (x, y) = if icon == GitPr {
                (18. - 6. * ease((t - 0.54) * 2.3), 18. - 12. * ease(t * 1.65))
            } else {
                (5. + 14. * ease(t * 1.7), 19. - 14. * ease((t - 0.42) * 1.72))
            };
            dot(x, y, 2. * rise);
        }
        Search => dot(7. + 8. * ease(t), 11. - 3. * rise, 2.1 * rise),
        Folder => {
            let y = 20. - 8. * rise;
            let _ = write!(out, "<path d='M3 20L5 {y}H22L20 20Z' stroke='currentColor' fill='currentColor' fill-opacity='.3' opacity='{rise}' stroke-linejoin='round' stroke-width='1.5'/>");
        }
        Bell | Ring | Mic => {
            let dist = 1.8 * ease(t);
            let _ = write!(out, "<path d='M{} 5q-3 4 0 8 M{} 5q3 4 0 8' stroke='currentColor' opacity='{rise}' stroke-width='1.6'/>", 4. - dist, 20. + dist);
        }
        Terminal => {
            for i in 0..3 {
                let d = i as f32 * 0.14;
                dot(8. + i as f32 * 3., 16., beat(t, d, d + 0.18, 1.));
            }
        }
        Thinking | Brain | Cloud | Computer | Monitor | Phone | Inbox => {
            let y = 6. + 11. * ease(t);
            let _ = write!(out, "<path d='M6 {y}h12' stroke='currentColor' opacity='{rise}' stroke-width='2'/>");
        }
        _ => {}
    }
}

pub(crate) fn raster(icon: Icon, pixels: u32, ink: Color32, t: f32) -> Option<ColorImage> {
    let mut svg = String::from("<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' fill='none'>");
    let moving = t > 0. && t < 1.;
    for (i, part) in layers(icon).iter().enumerate() {
        if moving { layer(icon, i, part, t, &mut svg); } else { svg.push_str(part); }
    }
    if moving { accents(icon, t, &mut svg); }
    svg.push_str("</svg>");
    // Native GPUI does not multiply textured meshes by vertex tint.
    let mask = crate::fileicon::raster(&svg, pixels)?;
    let colors = mask.pixels().iter().map(|p| ink.gamma_multiply(p.a() as f32 / 255.)).collect();
    Some(ColorImage::new(mask.resolution(), colors))
}

pub fn paint(p: &Painter, center: Pos2, icon: Icon, size: f32, color: Color32, phase: f32) {
    if size <= 0. { return; }
    let ctx = p.context();
    let scale = p.pixels_per_point();
    let pixels = (size * 1.18 * scale).round().clamp(8., 192.) as u32;
    let side = pixels as f32 / scale;
    let origin = center - Vec2::splat(side * 0.5);
    let bounds = Rect::from_min_size(pos2((origin.x * scale).round(), (origin.y * scale).round()) / scale, Vec2::splat(side));
    let Some(ink) = p.visible_ink(bounds, color) else { return };
    let frame = if crate::appearance::motion_scale() > 0. && phase > 0. && phase < 1. {
        (phase * 30.).round() as u8 % 30
    } else { 0 };
    let key = Id::unique(("tonal", icon, pixels, ink, frame));
    let texture = ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(key, || {
            let image = raster(icon, pixels, ink, frame as f32 / 30.)?;
            Some(ctx.load_texture("tonal", image, TextureOptions::LINEAR))
        }).clone()
    });
    if let Some(texture) = texture {
        p.image(texture.id(), bounds, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    }
}

#[derive(Default)]
struct Play {
    inside: bool,
    start: Option<f64>,
    click: Option<f64>,
}

impl Play {
    fn sample(&mut self, now: f64, inside: bool, click: bool, duration: f32) -> Option<f32> {
        if click { self.click = Some(now); }
        if (click && self.start.is_none()) || inside && !self.inside {
            self.start = Some(now);
        }
        self.inside = inside;
        let phase = (now - self.start?) as f32 / duration;
        if duration <= 0. || phase >= 1. {
            self.start = None;
            return None;
        }
        Some(phase.max(0.))
    }
}

pub fn hover_phase(ctx: &Context, id: Id, hovered: bool, clicked: bool, duration: f32) -> f32 {
    interaction(ctx, id, hovered, clicked, duration).0
}

fn interaction(ctx: &Context, id: Id, hovered: bool, clicked: bool, duration: f32) -> (f32, Option<f32>) {
    let now = ctx.input(|i| i.time);
    let scale = crate::appearance::motion_scale();
    let (phase, click) = ctx.data_mut(|d| {
        let play = d.get_temp_mut_or_insert_with(id.with("tonal_play"), Play::default);
        let phase = play.sample(now, hovered, clicked, duration * scale);
        let kick = play.click.map(|start| (now - start) as f32 / (0.26 * scale))
            .filter(|t| (0. ..1.).contains(t));
        if kick.is_none() { play.click = None; }
        (phase, kick)
    });
    if phase.is_some() || click.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
    (phase.unwrap_or(0.), click)
}

pub fn paint_resp(ui: &Ui, center: Pos2, icon: Icon, size: f32, color: Color32, resp: &Response) {
    let duration = match icon {
        Icon::Bot | Icon::Signpost | Icon::Clock | Icon::MessageCircle => 0.68,
        Icon::Check | Icon::Plus | Icon::Minus | Icon::Close | Icon::Send => 0.36,
        _ => 0.52,
    };
    let (phase, click) = interaction(ui.ctx(), resp.id.with(icon), resp.hovered() || resp.has_focus(), resp.clicked(), duration);
    if let Some(t) = click {
        let radius = size * (0.18 + 0.52 * ease(t));
        ui.painter().with_clip_rect(resp.rect).circle_stroke(center, radius,
            Stroke::new(1.6 - t, color.gamma_multiply(0.72 * (1. - t))));
    }
    paint(ui.painter(), center, icon, size, color, phase);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tonal_frames_draw_and_return_to_the_supplied_rest_shape() {
        for &icon in crate::tonal_data::ALL {
            let render = |t| raster(icon, 22, Color32::WHITE, t).unwrap();
            let rest = render(0.);
            assert_eq!(rest.pixels(), render(1.).pixels(), "{icon:?}");
            let mut changed = false;
            for i in 1..30 {
                let image = render(i as f32 / 30.);
                assert!(image.pixels().iter().any(|c| c.a() > 40), "{icon:?} frame {i}");
                changed |= rest.pixels() != image.pixels();
            }
            assert!(changed, "{icon:?} never changes");
        }
    }

    #[test]
    fn hovering_plays_once_and_click_does_not_interrupt_a_gesture() {
        let mut play = Play::default();
        assert_eq!(play.sample(0., false, false, 1.), None);
        assert_eq!(play.sample(1., true, false, 1.), Some(0.));
        assert_eq!(play.sample(1.5, true, false, 1.), Some(0.5));
        assert_eq!(play.sample(1.6, true, true, 1.), Some(0.6));
        assert_eq!(play.click, Some(1.6));
        assert_eq!(play.sample(2.4, true, false, 1.), None);
        assert_eq!(play.sample(3., true, false, 1.), None);
        assert_eq!(play.sample(4., false, false, 1.), None);
        assert_eq!(play.sample(5., true, false, 0.), None);
    }

    #[test]
    #[ignore = "writes interaction filmstrip"]
    fn tonal_preview() {
        let folder = std::path::PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
        for frame in 0..30 {
            let mut sheet = image::RgbaImage::new(9 * 60, 9 * 60);
            for (i, icon) in crate::tonal_data::ALL.iter().enumerate() {
                let image = raster(*icon, 40, Color32::WHITE, frame as f32 / 30.).unwrap();
                for (j, c) in image.pixels().iter().enumerate() {
                    sheet.put_pixel((i % 9 * 60 + j % 40 + 10) as u32, (i / 9 * 60 + j / 40 + 10) as u32,
                        image::Rgba(c.to_srgba_unmultiplied()));
                }
            }
            sheet.save(folder.join(format!("tonal-{frame:02}.png"))).unwrap();
        }
    }

    #[test]
    fn legacy_codepoints_resolve_to_tonal_artwork() {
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
            assert!(raster(icon, 24, Color32::WHITE, 0.).is_some());
        }
    }
}
