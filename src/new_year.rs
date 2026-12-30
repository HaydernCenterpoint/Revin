//! Pixel-art waterfront. Cache the city; only the fireworks move.
use super::*;
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use std::time::Duration;

type Ink = [u8; 3];

/// Screen pixels per art pixel.
const DOT: f32 = 3.;
fn noise(seed: u32, x: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ seed.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.
}

/// Ordered dither, so gradients stay made of a few colors.
fn dither(x: usize, y: usize) -> f32 {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.
}

fn step(ramp: &[Ink], t: f32, x: usize, y: usize) -> Ink {
    let at = t.clamp(0., 0.999) * (ramp.len() - 1) as f32;
    let next = at.fract() > dither(x, y);
    ramp[at as usize + usize::from(next)]
}

struct Scene {
    w: usize,
    h: usize,
    dots: Vec<Ink>,
}

impl Scene {
    fn put(&mut self, x: i32, y: i32, ink: Ink) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.dots[y as usize * self.w + x as usize] = ink;
        }
    }

    fn overlook(&mut self, night: bool) {
        let w = self.w as i32;
        let h = self.h as i32;
        let cx = w - (w / 5).clamp(18, 39);
        let foot = h - (h / 15).clamp(7, 22);
        let earth = if night { [10, 16, 28] } else { [76, 63, 66] };
        let grass = if night { [35, 46, 61] } else { [131, 100, 85] };
        for x in 0..w {
            let dx = (x - cx) as f32;
            let top = foot + (dx * dx / 220. + dx.sin() * 0.6) as i32;
            for y in top..h {
                self.put(x, y, if y == top && noise(37, x) > 0.3 { grass } else { earth });
            }
            if top < h && dx.abs() > 16. {
                let blade = (noise(501, x) * 5.) as i32;
                for i in 0..blade { self.put(x + i / 2, top - i, earth); }
                if blade == 4 && noise(42, x) > 0.75 { self.put(x + 2, top - 4, [228, 169, 94]); }
            }
        }
        // Back view: a cropped jacket and scarf, long hair, then the bench slats in front.
        const COUPLE: &[&str] = &[
            "       gg g                     ",
            "     gg####g                    ",
            "    g#######g      gggg         ",
            "    #########    ggRRRRgg       ",
            "    #########   gRRRRRRRRg      ",
            "    t#######t   RRRRRRRRRR      ",
            "     #######    RRRRRRRRRR      ",
            "     rsssssr    RRRRRRRRRR      ",
            "   grrrrrrrrrg gRRRRRRRRRRg     ",
            "  gbbbbbbbbbbbgoRRRRRRRRRRoog   ",
            "  bbbbbbbbbbbbboRRRRRRRRRRooo   ",
            "  bbBbbbbbbbbBboRrRRRRRrRRooo   ",
            "  bbBbbbbbbbbBboooRRRrRoooooo   ",
            "  BBBBBBBBBBBBBoooooooooooooo   ",
            " gggggggggggggggggggggggggggggg ",
            " wwwwwwwwwwwwwwwwwwwwwwwwwwwwww ",
            " w#wwwwwwwwwwwwwwwwwwwwwwwwww#w ",
            "  #BBBBBBBBBBBBBooooooooooooo#  ",
            " wwwwwwwwwwwwwwwwwwwwwwwwwwwwww ",
            " w#wwwwwwwwwwwwwwwwwwwwwwwwww#w ",
            "  #BBBBBBBBBBBBBooooooooooooo#  ",
            "################################",
            "  ##  ###  ###    ###  ###  ##  ",
            "  ##  ###  ###    ###  ###  ##  ",
            "  ## ####  ####  ####  #### ##  ",
            "  ##                        ##  ",
        ];
        for (row, line) in COUPLE.iter().enumerate() {
            for (col, pixel) in line.bytes().enumerate() {
                let ink = match pixel {
                    b'g' => [255, 212, 137], b't' => [215, 145, 106],
                    b'r' => [193, 75, 49], b's' => [247, 146, 81],
                    b'b' => [47, 73, 99], b'B' => [26, 40, 63],
                    b'o' => [183, 109, 59], b'R' => [60, 33, 39],
                    b'w' => [111, 70, 52], b'#' => [16, 18, 29],
                    _ => continue,
                };
                self.put(cx + col as i32 - 16, foot - COUPLE.len() as i32 + row as i32 + 1, ink);
            }
        }
    }
}

pub fn scene([w, h]: [usize; 2], night: bool) -> ColorImage {
    let sky = if night {
        [[13, 20, 38], [21, 29, 49], [31, 40, 62], [50, 53, 74], [90, 68, 75]]
    } else {
        [
            [255, 251, 242],
            [255, 245, 226],
            [252, 235, 213],
            [249, 222, 196],
            [241, 196, 158],
        ]
    };
    let buildings = if night {
        [[60, 57, 75], [36, 39, 58], [16, 23, 40]]
    } else {
        [[235, 194, 162], [214, 171, 143], [170, 131, 113]]
    };
    let light = if night { [239, 185, 108] } else { [255, 245, 210] };
    let dim = if night { [134, 104, 86] } else { [249, 210, 164] };
    let mut s = Scene {
        w,
        h,
        dots: vec![[0; 3]; w * h],
    };
    let shore = (h as f32 * 0.91) as i32;
    for y in 0..shore {
        for x in 0..w {
            let t = (y as f32 / shore as f32).powf(1.7);
            let color = if noise(y as u32, x as i32) > 0.997 && night {
                [108, 105, 112]
            } else {
                step(&sky, t, x, y as usize)
            };
            s.put(x as i32, y, color);
        }
    }
    for (layer, &wall) in buildings.iter().enumerate() {
        let seed = 31 + layer as u32 * 23;
        let mut x = -3;
        while x < w as i32 {
            let width = 5 + (noise(seed, x) * 12.) as i32;
            let tall = noise(seed + 1, x).powi(2);
            let height = h as f32 * (0.045 + tall * 0.15) * (1. - layer as f32 * 0.24);
            let roof = shore - height as i32;
            for y in roof..shore {
                let inset = if tall > 0.6 && y < roof + 4 { 2 } else { 0 };
                for dx in inset..width - inset {
                    let window = dx > 0 && dx % 3 == 1 && (y - roof) % 4 == 2;
                    let shine = noise(seed + y as u32, x + dx);
                    let color = if !window || shine < 0.56 {
                        wall
                    } else if shine < 0.91 {
                        dim
                    } else {
                        light
                    };
                    s.put(x + dx, y, color);
                }
            }
            if tall > 0.7 {
                for y in roof - 5..roof {
                    s.put(x + width / 2, y, wall);
                }
                s.put(x + width / 2, roof - 6, light);
            }
            x += width + 1;
        }
    }
    // Reflections sample the last few lit floors with a horizontal ripple.
    for y in shore..h as i32 {
        let distance = y - shore;
        for x in 0..w as i32 {
            let shift = (noise(y as u32, x / 6) * 9.) as i32 - 4;
            let source = (x + shift).clamp(0, w as i32 - 1);
            let above = (shore - 1 - distance).max(0) as usize;
            let reflected = s.dots[above * w + source as usize];
            let color = if distance == 0 && x % 5 == 0 {
                light
            } else if noise(71, y * 127 + x / 3) < 0.36 {
                buildings[1]
            } else if reflected == light {
                dim
            } else {
                reflected
            };
            s.put(x, y, color);
        }
    }
    s.overlook(night);
    ColorImage::new(
        [w, h],
        s.dots.into_iter().map(|[r, g, b]| Color32::from_rgb(r, g, b)).collect(),
    )
}

pub fn fireworks(p: &Painter, canvas: Rect, painted: Rect, time: f32, night: bool) {
    let p = p.with_clip_rect(painted);
    let color = if night {
        Color32::from_rgb(255, 201, 121)
    } else {
        Color32::from_rgb(179, 82, 36)
    };
    let unit = canvas.height().min(canvas.width());
    let right = canvas.width().max(320.);
    for (index, (x, y, radius, phase)) in [
        (1. - 145. / right, 0.694, 0.098, 0.33),
        (1. - 58. / right, 0.654, 0.056, 0.54),
        (1. - 101. / right, 0.715, 0.068, 0.91),
    ]
    .into_iter()
    .enumerate()
    {
        let t = (time / 5.4 + phase).fract();
        if t > 0.8 {
            continue;
        }
        let center = canvas.min + canvas.size() * vec2(x, y);
        if t < 0.18 {
            let remaining = 1. - t / 0.18;
            let launch = center + vec2(15. * remaining, (canvas.height() * (0.81 - y)) * remaining.powf(1.4));
            for tail in 0..6 {
                let at = launch + vec2(0.6, 3.) * tail as f32;
                p.rect_filled(Rect::from_center_size(at, Vec2::splat(2.)), 0, color.gamma_multiply(1. - tail as f32 / 6.));
            }
            continue;
        }
        let t = (t - 0.18) / 0.62;
        let fade = (1. - t * t).max(0.);
        for spoke in 0..32 {
            let angle = spoke as f32 * std::f32::consts::TAU / 32. + index as f32;
            let direction = vec2(angle.cos(), angle.sin());
            let reach = unit.min(900.) * radius * (0.68 + 0.32 * noise(index as u32, spoke));
            for trail in 0..6 {
                let age = (t - trail as f32 * 0.018).max(0.);
                let offset = direction * (reach * (1. - (1. - age).powi(4)));
                let at = center + offset + vec2(0., age * age * reach * 0.7);
                let alpha = fade * (1. - 0.16 * trail as f32);
                let spark = if night && trail == 0 { Color32::from_rgb(255, 237, 193) } else { color };
                p.rect_filled(
                    Rect::from_center_size(at, Vec2::splat(if trail == 0 { 2.5 } else { 1.5 })),
                    0,
                    spark.gamma_multiply(alpha),
                );
            }
        }
    }
}

fn countdown<T: TimeZone>(now: DateTime<T>) -> Option<(i32, i64)> {
    if now.ordinal() == 1 && now.num_seconds_from_midnight() < 60 {
        return Some((now.year(), 0));
    }
    let year = now.year() + 1;
    // Resolve the target in the local zone, not today's fixed UTC offset (DST).
    let zone = now.timezone();
    let target = (0..=180).find_map(|m| zone.with_ymd_and_hms(year, 1, 1, m / 60, m % 60, 0).earliest())?;
    Some((year, target.timestamp() - now.timestamp()))
}

pub fn clock(ui: &Ui, at: Pos2) {
    let now = Local::now();
    clock_at(ui, at, now);
    ui.ctx().request_repaint_after(Duration::from_millis(1000 - now.timestamp_subsec_millis() as u64));
}

pub(crate) fn clock_at(ui: &Ui, at: Pos2, now: DateTime<Local>) {
    let Some((year, left)) = countdown(now) else { return };
    let (caption, digits) = if left == 0 {
        ("Happy New Year!".to_string(), year.to_string())
    } else {
        let days = if left >= 86400 { format!("{}d ", left / 86400) } else { String::new() };
        (format!("New Year {year}  ·  UTC{}", now.format("%:z")),
            format!("{days}{:02}:{:02}:{:02}", left / 3600 % 24, left / 60 % 60, left % 60))
    };
    let p = ui.painter();
    p.text(at, Align2::CENTER_CENTER, caption, semi(12.), theme::fg2());
    p.text(at + vec2(0., 25.), Align2::CENTER_CENTER, digits, FontId::monospace(19.), theme::primary());
}

/// Size of the scene for a window, in art pixels.
pub fn size(canvas: Rect, scale: f32) -> [usize; 2] {
    let side = |length: f32| ((length * scale / DOT).ceil() as usize).max(8);
    [side(canvas.width()), side(canvas.height())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midnight_is_local_and_rolls_forward_after_the_celebration() {
        let east = chrono::FixedOffset::east_opt(5 * 3600 + 45 * 60).unwrap();
        let midnight = east.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(countdown(midnight - chrono::Duration::milliseconds(1)), Some((2027, 1)));
        assert_eq!(countdown(midnight), Some((2027, 0)));
        assert_eq!(countdown(midnight.with_timezone(&chrono::Utc)), Some((2027, 20700)));
        assert_eq!(countdown(midnight + chrono::Duration::minutes(1)), Some((2028, 365 * 86400 - 60)));
    }

    #[test]
    fn the_scene_fits_every_window() {
        for size in [[8, 8], [40, 300], [500, 330]] {
            for night in [true, false] {
                let image = scene(size, night);
                assert_eq!(image.resolution(), size);
                assert!(image.pixels().iter().all(|p| p.a() == 255));
            }
        }
        // Night stays dark behind light text at the top, day stays light.
        let mean = |night| {
            let image = scene([300, 200], night);
            let top = &image.pixels()[..300 * 60];
            top.iter().map(|p| p.g() as f32).sum::<f32>() / top.len() as f32
        };
        assert!(mean(true) < 80. && mean(false) > 190., "{} {}", mean(true), mean(false));
    }

    #[test]
    #[ignore = "writes preview images"]
    fn preview() {
        let out = PathBuf::from(std::env::var_os("MASCOT_OUT").unwrap());
        for (name, night) in [("night", true), ("day", false)] {
            let scene = scene([500, 330], night);
            let mut image = image::RgbaImage::new(500, 330);
            for (i, pixel) in scene.pixels().iter().enumerate() {
                image.put_pixel((i % 500) as u32, (i / 500) as u32, image::Rgba(pixel.to_array()));
            }
            image.save(out.join(format!("{name}.png"))).unwrap();
        }
    }
}
