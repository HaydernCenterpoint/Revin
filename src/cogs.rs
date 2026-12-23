//! Devin's LED cogs: 24 casings in 12 colors, with eyes that blink, look around and follow the
//! pointer. The casing is an image and the eyes are drawn on top.
use super::*;
use crate::cogs_data::CASINGS;
use std::sync::{Arc, Mutex};

pub const COLORS: [Color32; 12] = [
    Color32::from_rgb(0xff, 0x58, 0x33),
    Color32::from_rgb(0xee, 0xcd, 0x44),
    Color32::from_rgb(0x50, 0xba, 0x67),
    Color32::from_rgb(0x23, 0x69, 0x59),
    Color32::from_rgb(0x5d, 0xc8, 0xde),
    Color32::from_rgb(0x0d, 0x6d, 0xff),
    Color32::from_rgb(0x8d, 0x8f, 0xe9),
    Color32::from_rgb(0xe1, 0x70, 0xdf),
    Color32::from_rgb(0xc4, 0x00, 0x75),
    Color32::from_rgb(0xaa, 0x54, 0x37),
    Color32::from_rgb(0xa1, 0xa0, 0x9e),
    Color32::from_rgb(0x4f, 0x4f, 0x4d),
];

/// One casing: its id in avatar file names, the corner of its glass as a share of the image, and
/// whether the glass is wide enough for two eyes.
pub struct Casing {
    pub id: &'static str,
    pub glass: [f32; 2],
    pub pair: bool,
    pub images: [&'static [u8]; 12],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mood {
    Idle,
    Happy,
    Working,
    NeedsYou,
}

// The glass is 128 units high and either 128 or 256 wide.
const UNIT: f32 = 0.332_03 / 128.;
const EYE: Vec2 = Vec2::new(82.3, 86.2);
const EYE_RADIUS: f32 = 31.8;
const PIXELS: u32 = 512;

/// Eye rectangles for an image of side 1.
fn eyes(casing: &Casing) -> impl Iterator<Item = Rect> {
    let xs: &[f32] = if casing.pair { &[42., 132.3] } else { &[22.85] };
    let [x, y] = casing.glass;
    xs.iter()
        .map(move |dx| Rect::from_min_size(pos2(x + dx * UNIT, y + 20.9 * UNIT), EYE * UNIT))
}

fn hex(color: usize) -> String {
    let c = COLORS[color % COLORS.len()];
    format!("{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The name Devin stores a cog under, so every client draws the same one.
pub fn avatar_key(cog: usize, color: usize) -> String {
    let id = CASINGS[cog % CASINGS.len()].id.replace('-', "");
    format!("led-{id}-hex2-{}", hex(color))
}

/// The cog and color behind an avatar URL, when it is one of these.
pub fn from_url(url: &str) -> Option<(usize, usize)> {
    let file = url.split(['?', '#']).next()?.rsplit('/').next()?;
    let name = file.strip_prefix("devin-avatar-led-")?.strip_suffix(".png")?;
    let (id, color) = name.split_once("-hex2-")?;
    let cog = CASINGS.iter().position(|c| c.id.replace('-', "") == id)?;
    // Shades from earlier versions of the palette.
    let color = match color {
        "e84a3c" => "ff5833",
        "8e1a50" => "c40075",
        "504f4e" => "4f4f4d",
        "efce45" => "eecd44",
        "8d8fea" => "8d8fe9",
        other => other,
    };
    Some((cog, (0..COLORS.len()).find(|&i| hex(i) == color)?))
}

fn decode(cog: usize, color: usize) -> Option<image::RgbaImage> {
    let bytes = CASINGS[cog % CASINGS.len()].images[color % COLORS.len()];
    Some(image::load_from_memory(bytes).ok()?.to_rgba8())
}

#[derive(Clone)]
enum Slot {
    Loading(Arc<Mutex<Option<ColorImage>>>),
    Ready(TextureHandle),
}

fn texture(ctx: &Context, cog: usize, color: usize) -> Option<TextureHandle> {
    let id = Id::unique(("cog_casing", cog, color));
    let slot = ctx.data(|d| d.get_temp::<Slot>(id)).unwrap_or_else(|| {
        let result = Arc::new(Mutex::new(None));
        let (out, ctx) = (result.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Some(mut image) = decode(cog, color) else {
                return;
            };
            // Shrink with premultiplied colors, or the edges pick up a dark fringe.
            for p in image.pixels_mut() {
                let a = p[3] as u16;
                for c in 0..3 {
                    p[c] = (p[c] as u16 * a / 255) as u8;
                }
            }
            let small = image::imageops::thumbnail(&image, PIXELS / 2, PIXELS / 2);
            let pixels = small
                .pixels()
                .map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]))
                .collect();
            let size = [small.width() as usize, small.height() as usize];
            *out.lock().unwrap() = Some(ColorImage::new(size, pixels));
            ctx.request_repaint();
        });
        Slot::Loading(result)
    });
    let slot = match slot {
        Slot::Loading(result) => match result.lock().unwrap().take() {
            Some(image) => Slot::Ready(ctx.load_texture("cog", image, TextureOptions::LINEAR)),
            None => Slot::Loading(result.clone()),
        },
        ready => ready,
    };
    let handle = match &slot {
        Slot::Ready(handle) => Some(handle.clone()),
        Slot::Loading(_) => None,
    };
    // Writing it back keeps a cog that is on screen from expiring.
    ctx.data_mut(|d| d.insert_temp(id, slot));
    handle
}

/// How far open the eyes are, where they look (-1 to 1), and seconds until this changes.
fn idle(t: f64) -> (f32, f32, f64) {
    const CYCLE: f64 = 4.8;
    let turn = (t / CYCLE).floor();
    let at = t - turn * CYCLE;
    // A cheap hash decides where each glance goes.
    let pick = ((turn * 12.989).sin() * 43_758.545).rem_euclid(1.);
    let side = [-1., 1., 0., 0.6, -0.6][(pick * 5.) as usize % 5];
    let ease = |x: f64| {
        let x = x.clamp(0., 1.) as f32;
        x * x * (3. - 2. * x)
    };
    let look = side * (ease((at - 1.8) / 0.18) - ease((at - 3.3) / 0.22));
    let blink = |start: f64| {
        let x = ((at - start) / 0.17) as f32;
        if (0. ..1.).contains(&x) { (x * std::f32::consts::PI).sin() } else { 0. }
    };
    let open = 1. - 0.9 * blink(0.6).max(blink(3.36));
    let busy = [(0.6, 0.77), (1.8, 1.98), (3.3, 3.53)];
    let wait = busy
        .iter()
        .find_map(|&(from, to)| (at < to).then_some((from - at).max(0.)))
        .unwrap_or(CYCLE + busy[0].0 - at);
    (open, look, wait)
}

/// `seed` keeps bots from blinking together.
pub fn paint(ui: &Ui, center: Pos2, size: f32, cog: usize, color: usize, mood: Mood, seed: &str) {
    let ctx = ui.ctx();
    let bounds = Rect::from_center_size(center, Vec2::splat(size));
    if !ui.is_rect_visible(bounds) {
        return;
    }
    let Some(texture) = texture(ctx, cog, color) else {
        return;
    };
    let time = ui.input(|i| i.time);
    let offset = seed.bytes().fold(7_u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let hovered = mood == Mood::Happy || ui.rect_contains_pointer(bounds);
    let id = Id::unique(("cog_hover", seed, size.to_bits(), cog));
    let near = ctx.animate_bool_with_time(id, hovered, 0.18);
    let bounce = if hovered {
        ctx.request_repaint();
        ((time * 7.).sin() as f32) * 0.018 * near
    } else {
        0.
    };
    let size = size * (1. + 0.07 * near);
    let bounds = Rect::from_center_size(center + vec2(0., bounce * size), Vec2::splat(size));
    ui.painter().image(
        texture.id(),
        bounds,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );

    let t = time + (offset % 4_800) as f64 / 1_000.;
    let (mut open, mut look, wait) = idle(t);
    let mut look_y = 0.;
    let mut rim = Color32::from_rgb(0x58, 0xf8, 0xff);
    let mut glow = 1.;
    let pointer = ctx.pointer_hover_pos().map(|p| p - center);
    if mood == Mood::Working {
        // Reading back and forth.
        let beat = (t / 0.62).rem_euclid(4.);
        look = [-0.9, 0., 0.9, 0.][beat as usize];
        let into = (beat.fract() / 0.3).min(1.) as f32;
        let from = [0., -0.9, 0., 0.9][beat as usize];
        look = from + (look - from) * into;
        glow = 0.75 + 0.25 * ((t * 4.).sin() as f32);
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    } else {
        if let Some(d) = pointer.filter(|d| d.length() < 320.) {
            look = (d.x / 70.).clamp(-1., 1.);
            look_y = (d.y / 70.).clamp(-1., 1.);
        }
        let next = if wait <= 0. { 0.033 } else { wait };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(next));
    }
    if mood == Mood::NeedsYou {
        rim = theme::amber();
        glow = 0.6 + 0.4 * ((t * 5.).sin() as f32).abs();
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    if hovered {
        open = open.min(1. - 0.42 * near);
    }
    let p = ui.painter();
    for eye in eyes(&CASINGS[cog % CASINGS.len()]) {
        let unit = UNIT * size;
        let middle = bounds.min
            + eye.center().to_vec2() * size
            + vec2(look * 15., look_y * 9. - near * 5.) * unit;
        let eye = Rect::from_center_size(middle, vec2(EYE.x, (EYE.y * open).max(9.)) * unit);
        let round = |grow: f32| {
            let r = eye.expand(grow * unit);
            (r, ((EYE_RADIUS + grow) * unit).min(r.height() * 0.5))
        };
        for (grow, alpha) in [(13., 0.12), (8., 0.2), (4., 0.5)] {
            let (r, radius) = round(grow);
            p.rect_filled(r, radius, rim.gamma_multiply(alpha * glow));
        }
        let (r, radius) = round(0.);
        p.rect_filled(r, radius, Color32::WHITE.lerp_to_gamma(rim, 0.08));
    }
}

/// Coverage of a pixel whose distance to the edge is `d` (negative inside).
fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0., 1.)
}

fn blend(p: &mut image::Rgba<u8>, color: [f32; 3], alpha: f32) {
    if alpha <= 0. {
        return;
    }
    let below = p[3] as f32 / 255.;
    let out = alpha + below * (1. - alpha);
    for c in 0..3 {
        let mixed = color[c] * alpha + p[c] as f32 * below * (1. - alpha);
        p[c] = (mixed / out).round() as u8;
    }
    p[3] = (out * 255.).round() as u8;
}

fn encode(image: image::RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The picture other apps show for this bot.
pub fn cog_png(cog: usize, color: usize) -> Option<Vec<u8>> {
    let mut image = decode(cog, color)?;
    let side = image.width() as f32;
    for eye in eyes(&CASINGS[cog % CASINGS.len()]) {
        let half = eye.size() * side * 0.5;
        let center = eye.center().to_vec2() * side;
        let radius = EYE_RADIUS * UNIT * side;
        for (x, y, p) in image.enumerate_pixels_mut() {
            let q = vec2(
                (x as f32 + 0.5 - center.x).abs() - half.x + radius,
                (y as f32 + 0.5 - center.y).abs() - half.y + radius,
            );
            let d = q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.) - radius;
            blend(p, [255.; 3], coverage(d));
        }
    }
    encode(image)
}

/// An icon on a tinted disc, matching how the app draws it.
pub fn icon_png(icon: snapicon::Icon, color: usize) -> Option<Vec<u8>> {
    let side = PIXELS as f32;
    let radius = side * 0.48;
    let c = COLORS[color % COLORS.len()];
    let ink = [c.r() as f32, c.g() as f32, c.b() as f32];
    let scale = radius * 1.05 * 1.18 / 24.;
    let place = |p: [f32; 2]| vec2(p[0] - 12., p[1] - 12.) * scale;
    let (lines, dots) = snapicon::geometry(icon);
    let segments: Vec<(Vec2, Vec2)> = lines
        .iter()
        .flat_map(|(points, closed)| {
            let end = if *closed { points.first() } else { None };
            let ends = points.iter().skip(1).chain(end);
            points.iter().zip(ends).map(|(a, b)| (place(*a), place(*b)))
        })
        .collect();
    let image = image::RgbaImage::from_fn(PIXELS, PIXELS, |x, y| {
        let at = vec2(x as f32 + 0.5, y as f32 + 0.5) - Vec2::splat(side * 0.5);
        let mut p = image::Rgba([0; 4]);
        let rim = at.length() - radius;
        // A dark disc keeps the icon legible on any background.
        blend(&mut p, ink.map(|v| 24. + v * 0.22), coverage(rim));
        blend(&mut p, ink, 0.65 * coverage((rim + 4.).abs() - 4.));
        let mut d = f32::MAX;
        for &(a, b) in &segments {
            let ab = b - a;
            let t = ((at - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0., 1.);
            d = d.min((at - a - ab * t).length());
        }
        let mut line = d - scale * 0.86;
        for &(pos, r) in &dots {
            line = line.min((at - place(pos)).length() - r * scale);
        }
        blend(&mut p, ink, coverage(line));
        p
    });
    encode(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_names_round_trip() {
        for cog in 0..CASINGS.len() {
            for color in 0..COLORS.len() {
                let url = format!("https://x/a/devin-avatar-{}.png?s=1", avatar_key(cog, color));
                assert_eq!(from_url(&url), Some((cog, color)), "{url}");
            }
        }
        let known = from_url("https://x/devin-avatar-led-d3r308-hex2-c40075.png").unwrap();
        assert_eq!(CASINGS[known.0].id, "d3-r3-08");
        assert_eq!(from_url("https://x/devin-avatar-icon-bug-rose.png"), None);
        assert_eq!(from_url("https://x/devin-avatar-led-d3r308-hex2-123456.png"), None);
    }

    #[test]
    fn every_casing_decodes_and_has_its_eyes_on_dark_glass() {
        for (i, casing) in CASINGS.iter().enumerate() {
            let image = decode(i, i % COLORS.len()).unwrap();
            assert_eq!(image.dimensions(), (PIXELS, PIXELS));
            for eye in eyes(casing) {
                let c = eye.center() * PIXELS as f32;
                let p = image.get_pixel(c.x as u32, c.y as u32);
                assert!(p[3] == 255 && p[0].max(p[1]).max(p[2]) < 40, "{} {p:?}", casing.id);
            }
        }
    }

    #[test]
    fn uploaded_pictures_show_the_eyes_and_the_icon() {
        let load = |png: Vec<u8>| image::load_from_memory(&png).unwrap().to_rgba8();
        let cog = load(cog_png(0, 5).unwrap());
        let c = eyes(&CASINGS[0]).next().unwrap().center() * PIXELS as f32;
        assert_eq!(cog.get_pixel(c.x as u32, c.y as u32).0, [255; 4]);
        let icon = load(icon_png(snapicon::Icon::Bot, 5).unwrap());
        assert_eq!(icon.get_pixel(0, 0)[3], 0);
        assert!(icon.pixels().filter(|p| p.0 == [0x0d, 0x6d, 0xff, 255]).count() > 500);
    }

    #[test]
    fn idle_eyes_blink_and_always_schedule_the_next_change() {
        let mut lowest = 1_f32;
        for i in 0..4_000 {
            let (open, look, wait) = idle(i as f64 * 0.01);
            assert!((0.05..=1.).contains(&open) && look.abs() <= 1.001);
            assert!((0. ..5.).contains(&wait));
            lowest = lowest.min(open);
        }
        assert!(lowest < 0.2);
    }
}
