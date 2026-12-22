//! The winter themes' own scene: a pixel landscape with mountains, pines, a lit cabin, falling snow
//! and snow that settles on the composer. The otters are drawn on the same kind of grid.
use super::*;

type Ink = [u8; 3];

/// Screen pixels per art pixel.
const DOT: f32 = 3.;
/// Snow falls in held steps, like the otters move.
const FPS: f64 = 12.;

fn noise(seed: u32, x: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ seed.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.
}

/// Smooth noise along a line.
fn hills(seed: u32, x: f32) -> f32 {
    let at = x.floor();
    let t = x - at;
    let t = t * t * (3. - 2. * t);
    noise(seed, at as i32) * (1. - t) + noise(seed, at as i32 + 1) * t
}

fn ridge(seed: u32, x: f32, wide: f32) -> f32 {
    hills(seed, x / wide) * 0.6 + hills(seed + 1, x / wide * 2.3) * 0.28 + hills(seed + 2, x / wide * 6.1) * 0.12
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

struct Colors {
    sky: &'static [Ink],
    far: [Ink; 3],
    near: [Ink; 3],
    pines: [[Ink; 3]; 2],
    ground: [Ink; 3],
    disc: [Ink; 2],
}

const NIGHT: Colors = Colors {
    sky: &[[10, 15, 32], [14, 22, 46], [20, 33, 64], [30, 50, 88], [46, 74, 116], [72, 104, 146]],
    far: [[54, 74, 114], [42, 60, 98], [150, 176, 212]],
    near: [[36, 52, 86], [28, 42, 72], [186, 206, 234]],
    pines: [
        [[24, 44, 66], [18, 34, 54], [120, 150, 190]],
        [[14, 30, 44], [10, 22, 34], [190, 212, 238]],
    ],
    ground: [[150, 174, 212], [118, 144, 188], [196, 214, 240]],
    disc: [[246, 240, 214], [220, 212, 184]],
};

const DAY: Colors = Colors {
    sky: &[[164, 200, 238], [184, 214, 243], [204, 226, 247], [222, 237, 250], [238, 246, 252]],
    far: [[176, 200, 226], [158, 186, 216], [246, 250, 254]],
    near: [[142, 172, 204], [122, 154, 190], [252, 254, 255]],
    pines: [
        [[112, 150, 158], [92, 130, 142], [236, 244, 250]],
        [[62, 108, 104], [46, 88, 88], [250, 253, 255]],
    ],
    ground: [[240, 246, 252], [218, 230, 243], [255, 255, 255]],
    disc: [[255, 246, 206], [255, 232, 160]],
};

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

    fn mountains(&mut self, seed: u32, base: f32, tall: f32, wide: f32, inks: [Ink; 3]) {
        for x in 0..self.w {
            let top = |x: f32| base - ridge(seed, x, wide).powf(1.4) * tall;
            let peak = top(x as f32);
            // Slopes that face away from the moon are darker.
            let shaded = top(x as f32 + 2.) > peak;
            let snow = tall * (0.12 + 0.16 * noise(seed + 9, x as i32 / 2));
            for y in peak.max(0.) as usize..self.h {
                let high = base - peak > tall * 0.34;
                let ink = if high && (y as f32) < peak + snow {
                    if shaded { mix(inks[2], inks[0], 0.35) } else { inks[2] }
                } else {
                    inks[usize::from(shaded)]
                };
                self.dots[y * self.w + x] = ink;
            }
        }
    }

    fn pine(&mut self, x: i32, foot: i32, tall: i32, inks: [Ink; 3]) {
        let tiers = (tall / 5).max(2);
        for row in 0..tall {
            let y = foot - tall + row;
            // Every tier starts narrow again.
            let tier = row * tiers / tall;
            let within = (row * tiers % tall) as f32 / tall as f32;
            let half = 0.6 + (tier as f32 + within * 1.5) / tiers as f32 * tall as f32 * 0.24;
            for dx in -(half as i32)..=half as i32 {
                let edge = dx.abs() >= half as i32;
                let snowy = within < 0.3 && dx <= (half * 0.5) as i32 && row > 0;
                let ink = if snowy || row == 0 {
                    inks[2]
                } else {
                    inks[usize::from(dx > 0 || edge)]
                };
                self.put(x + dx, y, ink);
            }
        }
        for y in foot..foot + 2 {
            self.put(x, y, [70, 50, 44]);
        }
    }

    fn cabin(&mut self, x: i32, foot: i32, night: bool) {
        let wall: [Ink; 2] = if night {
            [[92, 62, 50], [70, 46, 40]]
        } else {
            [[166, 116, 84], [138, 92, 68]]
        };
        for dy in 0..11 {
            for dx in 0..20 {
                self.put(x + dx, foot - dy, wall[usize::from(dy % 3 == 0)]);
            }
        }
        for row in 0..9 {
            for dx in -2 - 1 + row..23 - row {
                let ink = if row == 0 { [170, 190, 220] } else { [240, 246, 255] };
                self.put(x + dx, foot - 11 - row, ink);
            }
        }
        for dy in 0..6 {
            for dx in 0..3 {
                self.put(x + 14 + dx, foot - 16 - dy, [112, 74, 66]);
            }
        }
        for dx in -1..4 {
            self.put(x + 14 + dx, foot - 22, [240, 246, 255]);
        }
        let glow = if night { [255, 206, 104] } else { [255, 232, 176] };
        for (wx, wy) in [(3, 7), (13, 7)] {
            for dy in 0..4 {
                for dx in 0..4 {
                    let bar = dx == 2 || dy == 2;
                    self.put(x + wx + dx, foot - wy + dy, if bar { wall[1] } else { glow });
                }
            }
        }
        for dy in 0..7 {
            for dx in 0..4 {
                self.put(x + 8 + dx, foot - dy, [120, 44, 44]);
            }
        }
        // A wreath on the door.
        for (dx, dy) in [(9, 5), (10, 5), (9, 4), (10, 4)] {
            self.put(x + dx, foot - dy, [84, 150, 92]);
        }
        if night {
            // Light on the snow in front.
            for dx in -2..22 {
                if noise(3, dx) > 0.4 {
                    self.put(x + dx, foot + 1, [226, 196, 150]);
                }
            }
        }
    }
}

fn mix(a: Ink, b: Ink, t: f32) -> Ink {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8)
}

/// The still part of the landscape, `w` by `h` art pixels.
pub fn scene([w, h]: [usize; 2], night: bool) -> ColorImage {
    let c = if night { &NIGHT } else { &DAY };
    let mut s = Scene { w, h, dots: vec![[0; 3]; w * h] };
    let (wf, hf) = (w as f32, h as f32);
    let horizon = hf * 0.74;
    for y in 0..h {
        for x in 0..w {
            s.dots[y * w + x] = step(c.sky, y as f32 / horizon, x, y);
        }
    }
    if night {
        for i in 0..(w * h / 900) as i32 {
            let (x, y) = (noise(21, i) * wf, noise(22, i).powf(1.6) * horizon * 0.9);
            let ink = if i % 7 == 0 { [255, 255, 255] } else { [132, 158, 204] };
            s.put(x as i32, y as i32, ink);
        }
        // Aurora: curtains that hang from a wandering line.
        for band in 0..2_u32 {
            let ink: [Ink; 2] = [[[64, 196, 160], [38, 118, 122]], [[128, 112, 214], [72, 72, 146]]][band as usize];
            for x in 0..w {
                let line = hf * (0.1 + 0.09 * band as f32) + (hills(40 + band, x as f32 / 46.) - 0.5) * hf * 0.2;
                let long = hf * (0.12 + 0.14 * hills(50 + band, x as f32 / 9.));
                let strength = hills(60 + band, x as f32 / 70.);
                for y in line.max(0.) as usize..((line + long).max(0.) as usize).min(h) {
                    let t = (y as f32 - line) / long;
                    let power = (1. - t) * (t * 9.).min(1.) * strength * 0.95;
                    if power > dither(x, y) {
                        s.dots[y * w + x] = ink[usize::from(t > 0.45)];
                    }
                }
            }
        }
    }
    let (mx, my, mr) = (wf * 0.86, hf * 0.15, (hf * 0.045).max(5.));
    for y in (my - mr) as i32..=(my + mr) as i32 {
        for x in (mx - mr) as i32..=(mx + mr) as i32 {
            let (dx, dy) = (x as f32 - mx, y as f32 - my);
            if dx.hypot(dy) <= mr {
                let crater = night && [(-0.3, -0.2, 0.25), (0.35, 0.3, 0.2), (0.1, -0.5, 0.15)]
                    .iter()
                    .any(|(cx, cy, r)| (dx / mr - cx).hypot(dy / mr - cy) < *r);
                s.put(x, y, c.disc[usize::from(crater)]);
            }
        }
    }
    s.mountains(100, horizon, hf * 0.42, 74., c.far);
    s.mountains(200, horizon + hf * 0.05, hf * 0.24, 48., c.near);

    // Two rows of pines, each on its own snow bank.
    for (row, inks) in c.pines.into_iter().enumerate() {
        let depth = row as f32;
        let bank = |x: f32| horizon + hf * (0.05 + 0.11 * depth) - ridge(300 + row as u32, x, 60.) * hf * 0.06;
        let gap = 7 + row as i32 * 6;
        for i in -1..=w as i32 / gap + 1 {
            let x = i * gap + (noise(310 + row as u32, i) * gap as f32) as i32;
            // Clearings leave room for the view.
            if hills(320 + row as u32, x as f32 / 40.) < 0.3 + 0.12 * depth {
                continue;
            }
            let tall = (hf * (0.05 + 0.055 * depth) * (0.7 + 0.8 * noise(330 + row as u32, i))) as i32;
            s.pine(x, bank(x as f32) as i32 + 2, tall.max(6), inks);
        }
        for x in 0..w {
            let top = bank(x as f32);
            for y in top.max(0.) as usize..h {
                let deep = (y as f32 - top) / (hf * 0.2);
                let crust = (y as f32) < top + 1.;
                let ink = if crust {
                    c.ground[2]
                } else if deep * 0.8 + noise(340, (x / 6 + y / 3 * 91) as i32) * 0.2 > dither(x, y) {
                    c.ground[1]
                } else {
                    c.ground[0]
                };
                // The far bank lies in the haze.
                s.dots[y * w + x] = if row == 0 { mix(ink, c.near[0], 0.3) } else { ink };
            }
        }
        if row == 0 {
            let x = (wf * 0.7) as i32;
            s.cabin(x, bank(x as f32 + 10.) as i32 + 3, night);
        }
    }
    let pixels = s.dots.iter().map(|[r, g, b]| Color32::from_rgb(*r, *g, *b)).collect();
    ColorImage::new([w, h], pixels)
}

/// Size of the scene for a window, in art pixels.
pub fn size(canvas: Rect, scale: f32) -> [usize; 2] {
    let side = |length: f32| ((length * scale / DOT).ceil() as usize).max(8);
    [side(canvas.width()), side(canvas.height())]
}

/// Twinkling stars, smoke and falling snow over the scene.
pub fn weather(p: &Painter, canvas: Rect, painted: Rect, scale: f32, time: f32, night: bool) {
    let dot = DOT / scale;
    let p = p.with_clip_rect(painted);
    let [w, h] = size(canvas, scale).map(|side| side as f32);
    let time = (time as f64 * FPS).floor() as f32 / FPS as f32;
    let square = |x: f32, y: f32, dots: f32, ink: Color32| {
        let min = canvas.min + vec2(x.floor(), y.floor()) * dot;
        let r = Rect::from_min_size(min, Vec2::splat(dot * dots));
        if r.intersects(painted) {
            p.rect_filled(r, 0, ink);
        }
    };
    if night {
        for i in 0..24 {
            let on = ((time * 1.1 + i as f32 * 1.7).sin() * 0.5 + 0.5).powi(2);
            let (x, y) = (noise(71, i) * w, noise(72, i) * h * 0.4);
            square(x, y, 1., Color32::from_white_alpha((on * 230.) as u8));
        }
    }
    let count = (w * h / 620.).clamp(40., 260.) as i32;
    for i in 0..count {
        let near = i % 3;
        let speed = [9., 15., 24.][near as usize];
        let sway = (time * (0.5 + noise(83, i)) + i as f32).sin() * [2., 3., 5.][near as usize];
        let x = (noise(81, i) * w + time * speed * 0.22 + sway).rem_euclid(w);
        let y = (noise(82, i) * h + time * speed).rem_euclid(h);
        let alpha = [110, 180, 235][near as usize];
        let ink = if night || i % 2 == 0 {
            Color32::from_white_alpha(alpha)
        } else {
            // White on a white sky needs a shadow.
            Color32::from_rgba_unmultiplied(168, 194, 224, alpha)
        };
        square(x, y, if near == 2 { 2. } else { 1. }, ink);
    }
}

/// Snow that settled on the upper edge of `r`.
pub fn settle(ui: &Ui, r: Rect, inset: f32) {
    let p = ui.painter();
    let scale = ui.ctx().pixels_per_point();
    let dot = (DOT - 1.) / scale;
    let night = !theme::is_light();
    let (white, shade) = if night {
        (Color32::from_rgb(232, 241, 255), Color32::from_rgb(168, 192, 226))
    } else {
        (Color32::from_rgb(218, 232, 247), Color32::from_rgb(168, 194, 224))
    };
    let count = ((r.width() - inset * 2.) / dot) as i32;
    let mut from = 0;
    let shape = |i: i32| {
        // It thins out to nothing at both ends.
        let end = (i.min(count - 1 - i) as f32 / 7.).min(1.);
        let up = ((1. + hills(91, i as f32 / 9.) * 2.6) * end).round();
        let down = ((hills(92, i as f32 / 4.) * 3.4 - 0.6).max(0.) * end).round();
        (up, down)
    };
    // One rectangle for each run of equal columns.
    while from < count {
        let (up, down) = shape(from);
        let mut to = from + 1;
        while to < count && shape(to) == (up, down) {
            to += 1;
        }
        let x = r.left() + inset + from as f32 * dot;
        let run = |top: f32, bottom: f32| {
            Rect::from_min_max(
                pos2(x, r.top() + top * dot),
                pos2(r.left() + inset + to as f32 * dot, r.top() + bottom * dot),
            )
        };
        if up + down > 0. {
            p.rect_filled(run(-up, down + 1.), 0, white);
            p.rect_filled(run(down + 1., down + 2.), 0, shade);
        }
        from = to;
    }
}

/// December to February.
pub fn season() -> bool {
    use chrono::Datelike;
    matches!(chrono::Local::now().month(), 12 | 1 | 2)
}

#[cfg(test)]
mod tests {
    use super::*;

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
