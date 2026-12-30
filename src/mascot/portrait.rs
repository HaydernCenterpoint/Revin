//! The drawn portrait of an otter: smooth shapes at exactly the size they are shown in. Every place
//! is in units of the circle, which goes from -1 to 1 with y down.
use super::{Eyes, Outfit, face::{FaceMood, Step}};

type P = (f32, f32);
type Rgb = [f32; 3];

const LINE: Rgb = rgb(0x3a2219);
const FUR: Rgb = rgb(0xa9744c);
const FUR_LIGHT: Rgb = rgb(0xc99567);
const FUR_DARK: Rgb = rgb(0x7f5233);
const CREAM: Rgb = rgb(0xfff4e3);
const CREAM_DARK: Rgb = rgb(0xf0dabd);
const INK: Rgb = rgb(0x1f1512);
const PINK: Rgb = rgb(0xf29a97);
const WHITE: Rgb = rgb(0xffffff);
const SNOW: Rgb = rgb(0xe3ebf5);
const RED: Rgb = rgb(0xe0413f);
const RED_DARK: Rgb = rgb(0xa82531);
const BLUE: Rgb = rgb(0x3f7cf0);
const BLUE_DARK: Rgb = rgb(0x274fae);
const NAVY: Rgb = rgb(0x27324f);
const GOLD: Rgb = rgb(0xffc93f);
const GOLD_DARK: Rgb = rgb(0xdb962a);
const ORANGE: Rgb = rgb(0xf58a34);
const GREEN: Rgb = rgb(0x4fa565);
const GREEN_DARK: Rgb = rgb(0x2f7549);
const PURPLE: Rgb = rgb(0x8059d6);
const PURPLE_DARK: Rgb = rgb(0x553799);
const TAN: Rgb = rgb(0xcfa36c);
const TAN_DARK: Rgb = rgb(0x9a7142);
const STEEL: Rgb = rgb(0xb9c4d6);
const STEEL_DARK: Rgb = rgb(0x7c889f);
const COAL: Rgb = rgb(0x2b2d3a);

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16 & 255) as f32 / 255., (hex >> 8 & 255) as f32 / 255., (hex & 255) as f32 / 255.]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

// ---- distances to the edge of a shape, negative inside

fn ellipse(p: P, c: P, r: P) -> f32 {
    let (x, y) = (p.0 - c.0, p.1 - c.1);
    let near = (x / r.0).hypot(y / r.1);
    let slope = (x / (r.0 * r.0)).hypot(y / (r.1 * r.1));
    if slope < 1e-5 { -r.0.min(r.1) } else { near * (near - 1.) / slope }
}

fn line(p: P, a: P, b: P, r: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0., 1.);
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t) - r
}

fn path(p: P, points: &[P], r: f32) -> f32 {
    points.windows(2).map(|two| line(p, two[0], two[1], r)).fold(f32::MAX, f32::min)
}

fn polygon(p: P, points: &[P], round: f32) -> f32 {
    let (mut near, mut inside) = (f32::MAX, false);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        near = near.min(line(p, *a, b, 0.));
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    (if inside { -near } else { near }) - round
}

/// A curve through three points, for mouths, lids and brims.
fn bow(a: P, middle: P, b: P) -> [P; 9] {
    std::array::from_fn(|i| {
        let t = i as f32 / 8.;
        let (u, v) = ((1. - t) * (1. - t), t * t);
        let w = 2. * (1. - t) * t;
        let top = (2. * middle.0 - (a.0 + b.0) / 2., 2. * middle.1 - (a.1 + b.1) / 2.);
        (u * a.0 + w * top.0 + v * b.0, u * a.1 + w * top.1 + v * b.1)
    })
}

struct Sheet {
    side: usize,
    dots: Vec<Rgb>,
}

impl Sheet {
    /// Colors a shape, with a soft edge of one pixel. `reach` is a box around it.
    fn fill(&mut self, reach: (P, P), alpha: f32, shape: impl Fn(P) -> f32, paint: impl Fn(P) -> Rgb) {
        // Closer than the whole picture, so that the face fills the circle.
        let middle = self.side as f32 / 2.;
        let half = middle * ZOOM;
        let at = |v: f32| (v * half + middle).clamp(0., self.side as f32) as usize;
        let down = |v: f32| at(v - LIFT);
        let edge = 2. / half;
        let (left, right) = (at(reach.0.0 - edge), at(reach.1.0 + edge * 2.));
        let (top, bottom) = (down(reach.0.1 - edge), down(reach.1.1 + edge * 2.));
        for y in top..bottom {
            for x in left..right {
                let p = ((x as f32 + 0.5 - middle) / half, (y as f32 + 0.5 - middle) / half + LIFT);
                let cover = (0.5 - shape(p) * half).clamp(0., 1.) * alpha;
                if cover > 0. {
                    let dot = &mut self.dots[y * self.side + x];
                    *dot = mix(*dot, paint(p), cover);
                }
            }
        }
    }

    /// The shape with a dark line around it.
    fn part(&mut self, reach: (P, P), shape: impl Fn(P) -> f32, paint: impl Fn(P) -> Rgb) {
        const WIDE: f32 = 0.028;
        let wider = ((reach.0.0 - WIDE, reach.0.1 - WIDE), (reach.1.0 + WIDE, reach.1.1 + WIDE));
        self.fill(wider, 1., |p| shape(p) - WIDE, |_| LINE);
        self.fill(reach, 1., &shape, paint);
    }

    fn oval(&mut self, c: P, r: P, light: Rgb, dark: Rgb) {
        self.part(around(c, r), |p| ellipse(p, c, r), |p| mix(light, dark, (p.1 - c.1) / r.1 * 0.6 + (p.0 - c.0) / r.0 * 0.35));
    }

    /// Soft fluff: round pieces with one line around all of them.
    fn fluff(&mut self, points: &[P], r: f32, light: Rgb, dark: Rgb) {
        let reach = bounds(points, r);
        let near = |p: P| points.iter().map(|c| (p.0 - c.0).hypot(p.1 - c.1) - r).fold(f32::MAX, f32::min);
        self.part(reach, near, |p| {
            // Every piece has its own small shade at the lower right.
            let c = points.iter().min_by(|a, b| (p.0 - a.0).hypot(p.1 - a.1).total_cmp(&(p.0 - b.0).hypot(p.1 - b.1))).copied().unwrap_or(p);
            mix(light, dark, ((p.0 - c.0) * 0.6 + (p.1 - c.1)) / r * 0.7 + 0.15)
        });
    }

    fn dot(&mut self, c: P, r: P, ink: Rgb, alpha: f32) {
        self.fill(around(c, r), alpha, |p| ellipse(p, c, r), |_| ink);
    }

    fn stroke(&mut self, points: &[P], r: f32, ink: Rgb) {
        self.fill(bounds(points, r), 1., |p| path(p, points, r), |_| ink);
    }

    fn block(&mut self, points: &[P], round: f32, light: Rgb, dark: Rgb) {
        let reach = bounds(points, round);
        let wide = reach.1.0 - reach.0.0;
        self.part(reach, |p| polygon(p, points, round), |p| mix(light, dark, ((p.0 - reach.0.0) / wide - 0.45) * 1.5));
    }
}

fn around(c: P, r: P) -> (P, P) {
    ((c.0 - r.0, c.1 - r.1), (c.0 + r.0, c.1 + r.1))
}

fn bounds(points: &[P], r: f32) -> (P, P) {
    points.iter().fold(((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)), |(low, high), p| {
        ((low.0.min(p.0 - r), low.1.min(p.1 - r)), (high.0.max(p.0 + r), high.1.max(p.1 + r)))
    })
}

/// Places of one face.
struct Head {
    /// The middle of the skull.
    c: P,
    /// The middle of the features, which turn more than the skull.
    f: P,
    beat: f32,
}

const ZOOM: f32 = 1.07;
/// What is above the middle of the circle, so that hats keep their place.
const LIFT: f32 = -0.03;
const SKULL: P = (0.66, 0.54);

pub(super) fn draw(outfit: Outfit, step: &Step, color: [u8; 3], side: usize) -> image::RgbaImage {
    let color = color.map(|v| v as f32 / 255.);
    let mut s = Sheet { side, dots: vec![[0.; 3]; side * side] };
    let all = ((-1., -1.), (1., 1.));
    // Light comes from the upper left.
    let (bright, deep) = (mix(color, WHITE, 0.3), mix(color, rgb(0x0c1020), 0.45));
    s.fill(all, 1., |_| -1., |p| mix(bright, deep, (p.0 * 0.35 + p.1 + 0.9) / 1.9));
    let c = (step.head.0 * 0.03 + step.turn * 0.02, 0.27 + step.head.1 * 0.032);
    let head = Head { c, f: (c.0 + step.turn * 0.09, c.1), beat: (step.beat % 2) as f32 };
    shoulders(&mut s, outfit, &head);
    behind(&mut s, outfit, &head);
    skull(&mut s, outfit, &head);
    features(&mut s, outfit, &head, step);
    hat(&mut s, outfit, &head);
    if step.mood == FaceMood::Work {
        desk(&mut s, outfit, step);
    }
    let half = side as f32 / 2.;
    image::RgbaImage::from_fn(side as u32, side as u32, |x, y| {
        let dot = s.dots[y as usize * side + x as usize].map(|v| (v * 255.).round() as u8);
        let away = (x as f32 + 0.5 - half).hypot(y as f32 + 0.5 - half);
        let alpha = ((half - away).clamp(0., 1.) * 255.) as u8;
        image::Rgba([dot[0], dot[1], dot[2], alpha])
    })
}

/// What is worn below the chin.
fn shoulders(s: &mut Sheet, outfit: Outfit, h: &Head) {
    let (light, dark) = match outfit {
        Outfit::Santa | Outfit::Royal | Outfit::Snowman => (RED, RED_DARK),
        Outfit::Hero | Outfit::Beanie => (BLUE, BLUE_DARK),
        Outfit::Wizard | Outfit::Party => (PURPLE, PURPLE_DARK),
        Outfit::Chef | Outfit::Astronaut => (WHITE, STEEL),
        Outfit::Detective | Outfit::Trapper => (TAN, TAN_DARK),
        Outfit::Ninja | Outfit::Pirate => (rgb(0x454a63), COAL),
        Outfit::Builder | Outfit::Skier => (ORANGE, rgb(0xb9581c)),
        Outfit::Coder => (rgb(0x59627c), NAVY),
        Outfit::Elf | Outfit::Bucket => (GREEN, GREEN_DARK),
        Outfit::Parka => (GOLD, GOLD_DARK),
        Outfit::Muffs => (PINK, rgb(0xc46676)),
        Outfit::Penguin => (rgb(0x4c5d8c), NAVY),
        Outfit::Classic | Outfit::Reindeer => (FUR, FUR_DARK),
    };
    s.oval((h.c.0 * 0.4, 1.12), (0.66, 0.44), light, dark);
    match outfit {
        Outfit::Detective | Outfit::Pirate | Outfit::Coder => {
            s.block(&[(-0.22, 0.76), (0., 0.98), (-0.12, 1.1), (-0.36, 0.84)], 0.02, WHITE, SNOW);
            s.block(&[(0.22, 0.76), (0., 0.98), (0.12, 1.1), (0.36, 0.84)], 0.02, WHITE, SNOW);
        }
        Outfit::Royal | Outfit::Santa => {
            let points: Vec<P> = (-5..=5).map(|i| i as f32 * 0.11).map(|x| (x, 0.86 - x * x * 0.35)).collect();
            s.fluff(&points, 0.095, WHITE, SNOW);
        }
        _ => {}
    }
}

/// Parts of a hat that are behind the head, and the ears.
fn behind(s: &mut Sheet, outfit: Outfit, h: &Head) {
    let (x, y) = h.c;
    match outfit {
        Outfit::Parka => {
            s.oval((x, y - 0.03), (0.86, 0.79), GOLD, GOLD_DARK);
            let points: Vec<P> = (0..24).map(|i| i as f32 / 24. * std::f32::consts::TAU).map(|turn| (x + turn.cos() * 0.7, y - 0.02 + turn.sin() * 0.61)).collect();
            s.fluff(&points, 0.125, WHITE, CREAM_DARK);
        }
        Outfit::Reindeer => {
            for side in [-1., 1.] {
                let at = |dx: f32, dy: f32| (x + side * dx, y + dy);
                let horns = [vec![at(0.24, -0.4), at(0.33, -0.75), at(0.43, -1.02)], vec![at(0.32, -0.7), at(0.56, -0.86)], vec![at(0.3, -0.6), at(0.13, -0.8)]];
                horns.iter().for_each(|horn| s.stroke(horn, 0.085, LINE));
                horns.iter().for_each(|horn| s.stroke(horn, 0.057, TAN));
            }
        }
        Outfit::Astronaut => s.oval((x, y - 0.06), (0.88, 0.8), WHITE, STEEL),
        _ => {}
    }
    if matches!(outfit, Outfit::Parka | Outfit::Astronaut | Outfit::Penguin) {
        return;
    }
    for side in [-1., 1.] {
        // The ear on the far side moves in.
        let ear = (x + side * 0.55 - (h.f.0 - x) * 0.6, y - 0.29);
        s.oval(ear, (0.17, 0.165), FUR_LIGHT, FUR_DARK);
        s.dot((ear.0, ear.1 + 0.015), (0.09, 0.085), PINK, 0.85);
    }
}

fn skull(s: &mut Sheet, outfit: Outfit, h: &Head) {
    let (x, y) = h.c;
    let penguin = outfit == Outfit::Penguin;
    if penguin {
        s.oval((x, y - 0.05), (0.76, 0.66), rgb(0x55669a), NAVY);
    }
    // Two ovals make round cheeks.
    let shape = |p: P| ellipse(p, (x, y - 0.04), (SKULL.0 * 0.93, SKULL.1)).min(ellipse(p, (x, y + 0.12), (SKULL.0, SKULL.1 * 0.76)));
    s.part(around((x, y), (SKULL.0 + 0.01, SKULL.1 + 0.05)), shape, |p| {
        let shade = (p.1 - y) * 0.5 + (p.0 - x) * 0.55;
        if shade < 0. { mix(FUR, FUR_LIGHT, -shade * 1.7) } else { mix(FUR, FUR_DARK, shade * 1.25) }
    });
    // The light part of the face: two cheeks and the chin.
    let (fx, fy) = h.f;
    let light = |p: P| {
        let cheeks = ellipse(p, (fx - 0.24, fy + 0.2), (0.34, 0.28)).min(ellipse(p, (fx + 0.24, fy + 0.2), (0.34, 0.28)));
        cheeks.min(ellipse(p, (fx, fy + 0.31), (0.33, 0.24))).max(shape(p) + 0.03)
    };
    let reach = around((fx, fy + 0.22), (0.62, 0.38));
    s.fill(reach, 0.45, |p| light(p) - 0.035, |_| FUR_LIGHT);
    s.fill(reach, 1., light, |p| mix(CREAM, CREAM_DARK, (p.1 - fy - 0.2) * 1.4 + (p.0 - fx) * 0.7));
}

fn features(s: &mut Sheet, outfit: Outfit, h: &Head, step: &Step) {
    let (fx, fy) = h.f;
    let masked = outfit == Outfit::Ninja;
    if outfit == Outfit::Hero {
        let mask = |p: P| ellipse(p, (fx - 0.26, fy - 0.07), (0.31, 0.2)).min(ellipse(p, (fx + 0.26, fy - 0.07), (0.31, 0.2))).min(line(p, (fx - 0.2, fy - 0.05), (fx + 0.2, fy - 0.05), 0.09));
        let head = h.c;
        s.fill(around((fx, fy - 0.07), (0.64, 0.24)), 1., |p| mask(p).max(ellipse(p, (head.0, head.1 - 0.02), (SKULL.0 * 0.96, SKULL.1))), |p| mix(RED, RED_DARK, (p.0 - fx) + 0.2));
    }
    // Eyes.
    for side in [-1., 1.] {
        let e = (fx + side * 0.255, fy - 0.05);
        if outfit == Outfit::Pirate && side > 0. {
            s.stroke(&[(fx - 0.52, fy - 0.36), (fx + 0.6, fy + 0.02)], 0.028, COAL);
            s.oval(e, (0.19, 0.2), rgb(0x44485c), COAL);
            continue;
        }
        let brow = match (step.mood, step.eyes) {
            (FaceMood::Think | FaceMood::Ask, _) => (-0.05, -0.02),
            (FaceMood::Work, _) => (0.03, 0.03),
            (_, Eyes::Joy) => (-0.05, 0.),
            _ => (0., 0.),
        };
        let by = e.1 - 0.255 + if side < 0. { brow.0 } else { brow.1 };
        s.stroke(&bow((e.0 - 0.075, by + 0.015), (e.0, by - 0.025), (e.0 + 0.075, by + 0.015)), 0.02, FUR_DARK);
        eye(s, e, side, step);
        // The glasses: a light lens and a thin round frame.
        s.dot(e, (0.185, 0.185), WHITE, 0.1);
        let ring = |p: P| ((p.0 - e.0).hypot(p.1 - e.1) - 0.19).abs() - 0.02;
        s.fill(around(e, (0.215, 0.215)), 1., ring, |_| INK);
        s.stroke(&bow((e.0 - 0.13, e.1 - 0.03), (e.0 - 0.1, e.1 - 0.1), (e.0 - 0.03, e.1 - 0.135)), 0.011, WHITE);
        let arm = (h.c.0 + side * 0.6, fy - 0.1);
        s.stroke(&[(e.0 + side * 0.2, e.1 - 0.03), arm], 0.017, INK);
        if step.mood == FaceMood::Work {
            for (i, wide) in [0.09, 0.06].into_iter().enumerate() {
                let (ly, long) = (e.1 + 0.07 + i as f32 * 0.045, wide + 0.03 * ((h.beat + i as f32) % 2.));
                s.fill(around((e.0, ly), (0.14, 0.02)), 0.85, |p| line(p, (e.0 - 0.09, ly), (e.0 - 0.09 + long, ly), 0.013), |_| rgb(0x8fc7ff));
            }
        }
    }
    s.stroke(&bow((fx - 0.075, fy - 0.05), (fx, fy - 0.085), (fx + 0.075, fy - 0.05)), 0.02, INK);
    if masked {
        let (x, y) = h.c;
        let cloth = |p: P| ellipse(p, (x, y + 0.12), (SKULL.0, SKULL.1 * 0.76)).max(-(p.1 - (fy + 0.15 + (p.0 - fx).powi(2) * 0.12)));
        s.part(around((x, y + 0.3), (SKULL.0, 0.3)), cloth, |p| mix(rgb(0x4a4f69), COAL, (p.0 - x) + 0.4));
        let open = [0., 0.05, 0.01, 0., 0.05, 0.03][step.mouth.min(5)];
        for (dy, wide) in [(0.27, 0.2), (0.36 + open, 0.15)] {
            s.stroke(&bow((fx - wide, fy + dy - 0.02), (fx, fy + dy + 0.02), (fx + wide, fy + dy - 0.02)), 0.012, COAL);
        }
        return;
    }
    for side in [-1., 1.] {
        s.dot((fx + side * 0.43, fy + 0.2), (0.095, 0.06), PINK, if step.eyes == Eyes::Joy { 0.75 } else { 0.4 });
        for (dy, end) in [(0.0, -0.035), (0.06, 0.03), (0.12, 0.1)] {
            let from = (fx + side * 0.36, fy + 0.2 + dy * 0.6);
            s.stroke(&[from, (from.0 + side * 0.32, from.1 + end)], 0.007, mix(FUR_DARK, LINE, 0.4));
        }
        for (dx, dy) in [(0.17, 0.215), (0.23, 0.25), (0.2, 0.175)] {
            s.dot((fx + side * dx, fy + dy), (0.011, 0.011), TAN_DARK, 0.7);
        }
    }
    mouth(s, (fx, fy + 0.26), step.mouth);
    match outfit {
        Outfit::Reindeer => {
            s.oval((fx, fy + 0.13), (0.135, 0.12), rgb(0xff5a4f), RED_DARK);
            s.dot((fx - 0.045, fy + 0.085), (0.035, 0.026), WHITE, 0.9);
        }
        Outfit::Snowman => {
            s.block(&[(fx - 0.04, fy + 0.08), (fx + 0.34, fy + 0.19), (fx - 0.03, fy + 0.18)], 0.028, ORANGE, rgb(0xcc5f1c));
        }
        _ => {
            let nose = |p: P| ellipse(p, (fx, fy + 0.125), (0.105, 0.062)).min(ellipse(p, (fx, fy + 0.155), (0.06, 0.055)));
            s.fill(around((fx, fy + 0.14), (0.11, 0.08)), 1., nose, |p| mix(rgb(0x4b3530), INK, (p.1 - fy - 0.07) * 9.));
            s.dot((fx - 0.032, fy + 0.095), (0.034, 0.016), WHITE, 0.75);
        }
    }
}

fn eye(s: &mut Sheet, e: P, side: f32, step: &Step) {
    let arc = |s: &mut Sheet, lift: f32| s.stroke(&bow((e.0 - 0.085, e.1 + 0.01), (e.0, e.1 + 0.01 + lift), (e.0 + 0.085, e.1 + 0.01)), 0.021, INK);
    match step.eyes {
        Eyes::Shut => arc(s, 0.05),
        Eyes::Joy => arc(s, -0.075),
        _ => {
            let c = (e.0 + step.look.0 * 0.045, e.1 + step.look.1 * 0.04);
            s.fill(around(c, (0.092, 0.118)), 1., |p| ellipse(p, c, (0.092, 0.118)), |p| mix(INK, rgb(0x6b4430), (p.1 - c.1 - 0.01) * 7.));
            s.dot((c.0 - 0.03, c.1 - 0.042), (0.034, 0.038), WHITE, 1.);
            s.dot((c.0 + 0.032, c.1 + 0.045), (0.016, 0.018), WHITE, 0.85);
            let _ = side;
        }
    }
}

fn mouth(s: &mut Sheet, m: P, shape: usize) {
    let (x, y) = m;
    let lips = |s: &mut Sheet, wide: f32, deep: f32| {
        s.stroke(&[(x, y - 0.07), (x, y - 0.005)], 0.014, LINE);
        for side in [-1., 1.] {
            s.stroke(&bow((x, y - 0.005), (x + side * wide * 0.55, y + deep), (x + side * wide, y - 0.02)), 0.017, LINE);
        }
    };
    let open = |s: &mut Sheet, wide: f32, tall: f32| {
        let c = (x, y + 0.005);
        let hole = |p: P| ellipse(p, c, (wide, tall)).max(c.1 - p.1);
        s.fill(around(c, (wide + 0.02, tall + 0.02)), 1., |p| hole(p) - 0.017, |_| LINE);
        s.fill(around(c, (wide, tall)), 1., hole, |_| rgb(0x7c2430));
        s.fill(around((x, y + tall), (wide * 0.7, tall * 0.55)), 1., |p| ellipse(p, (x, y + tall), (wide * 0.66, tall * 0.5)).max(hole(p)), |_| PINK);
    };
    match shape {
        1 => {
            open(s, 0.12, 0.14);
            lips(s, 0.17, 0.03);
        }
        2 => s.stroke(&bow((x - 0.05, y + 0.02), (x, y + 0.026), (x + 0.06, y + 0.014)), 0.017, LINE),
        4 => {
            s.dot((x, y + 0.05), (0.062, 0.075), LINE, 1.);
            s.dot((x, y + 0.055), (0.045, 0.057), rgb(0x7c2430), 1.);
        }
        5 => {
            open(s, 0.14, 0.075);
            lips(s, 0.18, 0.02);
        }
        _ => lips(s, 0.17, 0.05),
    }
}

fn hat(s: &mut Sheet, outfit: Outfit, h: &Head) {
    let (x, y) = h.c;
    let at = |dx: f32, dy: f32| (x + dx, y + dy);
    // A band across the forehead that follows the round head.
    let band = |s: &mut Sheet, wide: f32, dy: f32, r: f32, light: Rgb, dark: Rgb| {
        let points = bow(at(-wide, dy), at(0., dy - 0.11), at(wide, dy));
        s.part(bounds(&points, r), |p| path(p, &points, r), |p| mix(light, dark, (p.0 - x) / wide * 0.6 + 0.2));
    };
    // The crown of a hat, down to a round lower edge.
    let dome = |s: &mut Sheet, wide: f32, tall: f32, light: Rgb, dark: Rgb, knit: f32| {
        let c = at(0., -0.3);
        let shape = move |p: P| ellipse(p, c, (wide, tall)).max(p.1 - (c.1 + 0.02));
        s.part(around(c, (wide, tall)), shape, |p| {
            let stripe = if knit > 0. { ((p.0 - c.0) * knit).sin() * 0.16 } else { 0. };
            mix(light, dark, (p.0 - c.0) / wide * 0.65 + 0.12 + stripe)
        });
    };
    match outfit {
        Outfit::Classic => {
            for (dx, lean) in [(-0.1, -0.1), (0., 0.02), (0.1, 0.13)] {
                s.stroke(&bow(at(dx * 0.5, -0.55), at(dx + lean * 0.3, -0.66), at(dx + lean, -0.72)), 0.034, LINE);
                s.stroke(&bow(at(dx * 0.5, -0.53), at(dx + lean * 0.3, -0.65), at(dx + lean, -0.71)), 0.014, FUR_LIGHT);
            }
        }
        Outfit::Beanie => {
            dome(s, 0.56, 0.5, BLUE, BLUE_DARK, 34.);
            band(s, 0.52, -0.3, 0.085, rgb(0x7fb0ff), BLUE);
            s.oval(at(0., -0.86), (0.14, 0.13), WHITE, SNOW);
        }
        Outfit::Coder => {
            let arc = bow(at(-0.63, -0.12), at(0., -0.68), at(0.63, -0.12));
            s.stroke(&arc, 0.075, LINE);
            s.stroke(&arc, 0.047, ORANGE);
            for side in [-1., 1.] {
                s.oval(at(side * 0.66, 0.02), (0.13, 0.2), ORANGE, rgb(0xb9581c));
                s.oval(at(side * 0.7, 0.02), (0.07, 0.13), rgb(0x565d75), COAL);
            }
        }
        Outfit::Bucket => {
            s.block(&[at(-0.4, -0.7), at(0.4, -0.7), at(0.5, -0.38), at(-0.5, -0.38)], 0.05, GREEN, GREEN_DARK);
            let brim = bow(at(-0.66, -0.24), at(0., -0.4), at(0.66, -0.24));
            s.part(bounds(&brim, 0.08), |p| path(p, &brim, 0.08), |p| mix(rgb(0x7cc88c), GREEN, p.0 - x + 0.5));
            for i in -2..=2 {
                s.dot(at(i as f32 * 0.17, -0.58 + (i as f32).powi(2) * 0.008), (0.035, 0.035), CREAM, 1.);
            }
        }
        Outfit::Santa => {
            let sway = h.beat * 0.02;
            s.block(&[at(-0.5, -0.33), at(-0.34, -0.7), at(0.02, -0.92), at(0.42, -0.84), at(0.66 + sway, -0.56), at(0.44, -0.6), at(0.5, -0.33)], 0.05, RED, RED_DARK);
            band(s, 0.52, -0.3, 0.095, WHITE, SNOW);
            s.oval(at(0.67 + sway, -0.48), (0.12, 0.12), WHITE, SNOW);
        }
        Outfit::Wizard => {
            s.block(&[at(-0.38, -0.36), at(-0.12, -0.86), at(0.16, -1.1), at(0.2, -0.84), at(0.4, -0.36)], 0.04, PURPLE, PURPLE_DARK);
            let brim = bow(at(-0.74, -0.24), at(0., -0.4), at(0.74, -0.24));
            s.part(bounds(&brim, 0.075), |p| path(p, &brim, 0.075), |p| mix(PURPLE, PURPLE_DARK, p.0 - x + 0.35));
            band(s, 0.37, -0.43, 0.035, GOLD, GOLD_DARK);
            star(s, at(-0.08, -0.65), 0.1 + h.beat * 0.012, GOLD);
            star(s, at(0.12, -0.82), 0.055, CREAM);
        }
        Outfit::Chef => {
            for (dx, dy, r) in [(-0.3, -0.7, 0.23), (0.3, -0.7, 0.23), (0., -0.8, 0.26)] {
                s.oval(at(dx, dy), (r, r * 0.93), WHITE, SNOW);
            }
            s.block(&[at(-0.4, -0.66), at(0.4, -0.66), at(0.45, -0.37), at(-0.45, -0.37)], 0.03, WHITE, SNOW);
            for dx in [-0.22, 0., 0.22] {
                s.stroke(&[at(dx * 0.9, -0.6), at(dx, -0.42)], 0.01, STEEL);
            }
        }
        Outfit::Detective => {
            dome(s, 0.55, 0.44, TAN, TAN_DARK, 0.);
            for i in -2..=2 {
                let dx = i as f32 * 0.2;
                s.stroke(&bow(at(dx * 0.5, -0.71 + dx * dx * 0.3), at(dx * 0.85, -0.52), at(dx, -0.36)), 0.012, TAN_DARK);
            }
            let brim = bow(at(-0.63, -0.21), at(0., -0.36), at(0.63, -0.21));
            s.part(bounds(&brim, 0.07), |p| path(p, &brim, 0.07), |p| mix(TAN, TAN_DARK, p.0 - x + 0.6));
            s.oval(at(0., -0.76), (0.06, 0.045), TAN_DARK, LINE);
        }
        Outfit::Hero => {
for (a, m, b) in [((-0.2, -0.46), (-0.02, -0.66), (0.2, -0.6)), ((-0.05, -0.49), (0.1, -0.6), (0.27, -0.49))] {
                let lock = bow(at(a.0, a.1), at(m.0, m.1), at(b.0, b.1));
                s.stroke(&lock, 0.07, LINE);
                s.stroke(&lock, 0.043, FUR_LIGHT);
            }
        }
        Outfit::Ninja => {
            let flap = h.beat * 0.03;
            s.block(&[at(0.58, -0.28), at(0.86, -0.42 + flap), at(0.9, -0.26 + flap), at(0.6, -0.17)], 0.02, RED, RED_DARK);
            dome(s, 0.6, 0.3, rgb(0x4a4f69), COAL, 0.);
            band(s, 0.61, -0.25, 0.085, RED, RED_DARK);
            s.block(&[at(-0.2, -0.42), at(0.2, -0.42), at(0.2, -0.28), at(-0.2, -0.28)], 0.02, SNOW, STEEL_DARK);
            star(s, at(0., -0.35), 0.055, COAL);
        }
        Outfit::Pirate => {
            s.block(&[at(-0.74, -0.3), at(-0.5, -0.62), at(-0.18, -0.86), at(0.18, -0.86), at(0.5, -0.62), at(0.74, -0.3), at(0., -0.44)], 0.06, rgb(0x4b4f66), rgb(0x23242f));
            let edge = bow(at(-0.72, -0.27), at(0., -0.4), at(0.72, -0.27));
            s.stroke(&edge, 0.036, GOLD);
            s.dot(at(0., -0.66), (0.1, 0.095), CREAM, 1.);
            s.dot(at(0., -0.575), (0.055, 0.04), CREAM, 1.);
            for side in [-1., 1.] {
                s.dot(at(side * 0.038, -0.655), (0.024, 0.028), COAL, 1.);
                s.stroke(&[at(side * 0.15, -0.73), at(side * 0.19, -0.77)], 0.02, CREAM);
            }
        }
        Outfit::Builder => {
            dome(s, 0.58, 0.46, GOLD, GOLD_DARK, 0.);
            s.block(&[at(-0.075, -0.8), at(0.075, -0.8), at(0.09, -0.4), at(-0.09, -0.4)], 0.02, rgb(0xffe08a), GOLD);
            let brim = bow(at(-0.68, -0.25), at(0., -0.39), at(0.68, -0.25));
            s.part(bounds(&brim, 0.06), |p| path(p, &brim, 0.06), |p| mix(GOLD, GOLD_DARK, p.0 - x + 0.4));
        }
        Outfit::Astronaut => {
            let c = at(0., 0.02);
            let glass = |p: P| (ellipse(p, c, (0.72, 0.62))).abs() - 0.045;
            s.part(around(c, (0.78, 0.68)), glass, |p| mix(WHITE, STEEL_DARK, (p.0 - x + p.1 - y) * 0.5 + 0.35));
            s.stroke(&bow(at(-0.56, -0.18), at(-0.42, -0.4), at(-0.18, -0.5)), 0.03, WHITE);
            s.stroke(&[at(0.42, -0.62), at(0.55, -0.92)], 0.028, STEEL_DARK);
            s.oval(at(0.57, -0.94), (0.065, 0.065), RED, RED_DARK);
        }
        Outfit::Royal => {
            let top = -0.86;
            s.block(&[at(-0.46, -0.36), at(-0.52, -0.74), at(-0.25, -0.57), at(0., top), at(0.25, -0.57), at(0.52, -0.74), at(0.46, -0.36), at(0., -0.43)], 0.025, GOLD, GOLD_DARK);
            for (dx, dy, ink) in [(-0.52, -0.77, RED), (0., -0.9, BLUE), (0.52, -0.77, RED)] {
                s.oval(at(dx, dy), (0.06, 0.06), ink, mix(ink, INK, 0.4));
            }
            for (dx, ink) in [(-0.27, BLUE), (0., RED), (0.27, GREEN)] {
                s.oval(at(dx, -0.48 + dx.abs() * 0.12), (0.055, 0.05), ink, mix(ink, INK, 0.3));
            }
        }
        Outfit::Party => {
            let points = [at(-0.34, -0.42), at(0.08, -1.08), at(0.36, -0.42)];
            s.part(bounds(&points, 0.03), |p| polygon(p, &points, 0.03), |p| {
                let stripe = ((p.0 * 0.6 + p.1) * 7.).rem_euclid(3.) as usize;
                [PINK, CREAM, rgb(0x7fb0ff)][stripe.min(2)]
            });
            band(s, 0.36, -0.38, 0.035, GOLD, GOLD_DARK);
            star(s, at(0.08, -1.05), 0.12, GOLD);
        }
        Outfit::Muffs => {
            let arc = bow(at(-0.63, -0.1), at(0., -0.66), at(0.63, -0.1));
            s.stroke(&arc, 0.058, LINE);
            s.stroke(&arc, 0.032, SNOW);
            for side in [-1., 1.] {
                s.oval(at(side * 0.66, 0.02), (0.17, 0.2), rgb(0xffb9cd), rgb(0xd96a8f));
                for (dx, dy) in [(-0.05, -0.07), (0.05, 0.02), (-0.04, 0.09)] {
                    s.dot(at(side * 0.66 + dx, 0.02 + dy), (0.03, 0.03), WHITE, 0.55);
                }
            }
        }
        Outfit::Parka => {
            let points: Vec<P> = (0..12).map(|i| std::f32::consts::PI * (1.04 + i as f32 / 11. * 0.92)).map(|turn| at(turn.cos() * 0.63, 0.03 + turn.sin() * 0.56)).collect();
            s.fluff(&points, 0.1, WHITE, CREAM_DARK);
        }
        Outfit::Skier => {
            dome(s, 0.56, 0.48, rgb(0x3fc4c7), rgb(0x1b7f92), 30.);
            band(s, 0.53, -0.29, 0.06, ORANGE, rgb(0xc9641f));
            let lens = |p: P| ellipse(p, at(0., -0.48), (0.38, 0.135));
            s.part(around(at(0., -0.48), (0.38, 0.135)), lens, |p| mix(rgb(0xffd98a), rgb(0xe35f7c), (p.1 - y + 0.6) * 4.));
            s.stroke(&[at(-0.22, -0.5), at(-0.12, -0.56)], 0.022, WHITE);
        }
        Outfit::Elf => {
            for side in [-1., 1.] {
                s.block(&[at(side * 0.58, -0.22), at(side * 0.92, -0.4), at(side * 0.64, -0.02)], 0.03, FUR_LIGHT, FUR);
            }
            let sway = h.beat * 0.02;
            s.block(&[at(0.5, -0.33), at(0.3, -0.72), at(-0.06, -0.93), at(-0.44, -0.86), at(-0.66 - sway, -0.6), at(-0.42, -0.62), at(-0.5, -0.33)], 0.05, GREEN, GREEN_DARK);
            band(s, 0.52, -0.3, 0.075, RED, RED_DARK);
            s.oval(at(-0.68 - sway, -0.53), (0.085, 0.085), GOLD, GOLD_DARK);
        }
        Outfit::Reindeer => {
            s.block(&[at(-0.09, -0.52), at(-0.04, -0.7), at(0.02, -0.56), at(0.1, -0.68), at(0.1, -0.5)], 0.02, FUR_LIGHT, FUR_DARK);
        }
        Outfit::Snowman => {
            s.block(&[at(-0.33, -0.94), at(0.33, -0.94), at(0.37, -0.42), at(-0.37, -0.42)], 0.03, rgb(0x4b4f66), rgb(0x23242f));
            s.block(&[at(-0.36, -0.58), at(0.36, -0.58), at(0.37, -0.45), at(-0.37, -0.45)], 0.02, RED, RED_DARK);
            let brim = bow(at(-0.6, -0.29), at(0., -0.4), at(0.6, -0.29));
            s.part(bounds(&brim, 0.055), |p| path(p, &brim, 0.055), |p| mix(rgb(0x4b4f66), rgb(0x23242f), p.0 - x + 0.5));
            for (dx, dy) in [(0.2, -0.62), (0.3, -0.68)] {
                s.oval(at(dx, dy), (0.075, 0.045), GREEN, GREEN_DARK);
            }
            s.oval(at(0.25, -0.58), (0.035, 0.035), RED, RED_DARK);
        }
        Outfit::Penguin => {
            s.block(&[at(-0.12, -0.5), at(0.12, -0.5), at(0., -0.33)], 0.035, GOLD, ORANGE);
            for side in [-1., 1.] {
                s.dot(at(side * 0.25, -0.53), (0.055, 0.06), WHITE, 1.);
                s.dot(at(side * 0.24, -0.525), (0.028, 0.032), INK, 1.);
            }
        }
        Outfit::Trapper => {
            for side in [-1., 1.] {
                s.oval(at(side * 0.63, -0.02), (0.15, 0.27), CREAM, TAN);
            }
            dome(s, 0.56, 0.46, rgb(0x9b6844), rgb(0x633f29), 0.);
            let points: Vec<P> = (-5..=5).map(|i| i as f32 * 0.11).map(|dx| at(dx, -0.41 + dx * dx * 0.42)).collect();
            s.fluff(&points, 0.115, CREAM, TAN);
            s.oval(at(0., -0.43), (0.06, 0.06), RED, RED_DARK);
        }
    }
}

fn star(s: &mut Sheet, c: P, r: f32, ink: Rgb) {
    let points: Vec<P> = (0..10)
        .map(|i| {
            let turn = i as f32 / 10. * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let far = if i % 2 == 0 { r } else { r * 0.45 };
            (c.0 + turn.cos() * far, c.1 + turn.sin() * far)
        })
        .collect();
    s.fill(bounds(&points, 0.012), 1., |p| polygon(p, &points, 0.008), |_| ink);
}

/// The back of a laptop with two typing paws.
fn desk(s: &mut Sheet, outfit: Outfit, step: &Step) {
    s.block(&[(-0.5, 0.75), (0.5, 0.75), (0.56, 1.1), (-0.56, 1.1)], 0.03, SNOW, STEEL_DARK);
    s.dot((0., 0.87), (0.05, 0.05), WHITE, 0.9);
    let glove = match outfit {
        Outfit::Santa | Outfit::Chef | Outfit::Astronaut => WHITE,
        Outfit::Ninja | Outfit::Pirate => rgb(0x454a63),
        _ => FUR,
    };
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        let up = if step.beat as usize % 2 == i { 0.06 } else { 0. };
        s.oval((side * 0.37, 0.77 - up), (0.13, 0.095), glove, mix(glove, LINE, 0.35));
    }
}
