//! The winter themes' own scene: a village below the mountains, with a lit tree, skaters on a frozen
//! pond, a train and now and then a sleigh in the sky. Snow falls and settles on the composer. The
//! otters are drawn on the same kind of grid.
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

    /// A chain of peaks, each lit from the left, with a ragged cap of snow.
    fn mountains(&mut self, seed: u32, base: f32, tall: f32, gap: f32, inks: [Ink; 3], haze: Ink) {
        for i in -1..=(self.w as f32 / gap) as i32 + 1 {
            let peak = (i as f32 + 0.8 * noise(seed, i)) * gap;
            let high = tall * (0.5 + 0.5 * noise(seed + 1, i));
            let slopes = [1. + 0.5 * noise(seed + 2, i), 0.9 + 0.6 * noise(seed + 3, i)];
            let top = base - high;
            for y in top.max(0.) as i32..(base as i32 + 2).min(self.h as i32) {
                let down = y as f32 - top;
                let rough = |side: u32| (hills((seed + 10 + side).wrapping_add_signed(i * 7), y as f32 / 4.) - 0.5) * 5.;
                let from = peak - down * slopes[0] * 0.8 + rough(0);
                let to = peak + down * slopes[1] * 0.8 + rough(1);
                // The crest winds down between the light and the dark side.
                let crest = peak + (hills((seed + 30).wrapping_add_signed(i), y as f32 / 9.) - 0.45) * down * 0.6;
                for x in from as i32..=to as i32 {
                    let shaded = x as f32 > crest;
                    let ragged = hills(seed + 50, x as f32 / 3.) * 0.24 + hills(seed + 51, x as f32 / 11.) * 0.16;
                    let gully = hills(seed + 60, (x as f32 + if shaded { -down } else { down } * 0.6) / 5.) > 0.68;
                    let snow = down < high * (0.26 + ragged) || gully && down < high * (0.5 + ragged);
                    let ink = match (snow, shaded) {
                        (true, false) => inks[2],
                        (true, true) => mix(inks[2], inks[1], 0.5),
                        (false, false) => inks[0],
                        (false, true) => inks[1],
                    };
                    let mist = ((down / high - 0.55) * 1.5).max(0.);
                    let hazy = mist > dither(x.unsigned_abs() as usize, y as usize);
                    self.put(x, y, if hazy { mix(ink, haze, 0.55) } else { ink });
                }
            }
        }
    }

    fn block(&mut self, x: i32, y: i32, w: i32, h: i32, ink: Ink) {
        for dy in 0..h {
            for dx in 0..w {
                self.put(x + dx, y + dy, ink);
            }
        }
    }

    fn pine(&mut self, x: i32, foot: i32, tall: i32, inks: [Ink; 3]) {
        let tiers = (tall / 7).clamp(2, 6);
        for row in 0..tall {
            let y = foot - tall + row;
            // Every tier starts narrow again.
            let within = (row * tiers % tall) as f32 / tall as f32;
            let half = pine_half(row, tall);
            for dx in -(half as i32)..=half as i32 {
                let edge = dx.abs() >= half as i32;
                let ragged = 0.16 + 0.34 * noise(360 + tier_seed(x, foot), dx) - dx as f32 / half * 0.14;
                let snowy = within < ragged && row > 0;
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

    fn house(&mut self, house: &House, night: bool) {
        let House { x, foot, wide, tall, wall, church } = *house;
        let wall = if night { mix(wall, [30, 34, 70], 0.32) } else { wall };
        let dark = mix(wall, [20, 20, 40], 0.3);
        let (snow, shade) = if night { ([222, 232, 250], [160, 182, 220]) } else { ([255, 255, 255], [206, 222, 240]) };
        self.block(x, foot - tall, wide, tall + 2, wall);
        for y in (foot - tall..foot).step_by(3) {
            self.block(x, y, wide, 1, mix(wall, dark, 0.45));
        }
        self.block(x + wide - 2, foot - tall, 2, tall + 2, dark);
        let (cx, cy) = house.chimney();
        self.block(cx, cy, 3, 8, [122, 78, 70]);
        self.block(cx - 1, cy - 1, 5, 1, snow);
        let rows = wide / 2 + 1;
        for row in 0..rows {
            let y = foot - tall - row;
            self.block(x - 2 + row, y, (wide + 4 - row * 2).max(1), 1, if row == 0 { shade } else { snow });
            if row > 0 && row + 2 < rows {
                self.block(x + wide / 2 + 1, y, wide / 2 - row, 1, shade);
            }
        }
        if church {
            let tower = x + wide / 2 - 4;
            self.block(tower, foot - tall - 14, 8, 14 + tall, mix(wall, snow, 0.12));
            self.block(tower + 6, foot - tall - 14, 2, 14 + tall, dark);
            for row in 0..11 {
                self.block(tower - 1 + row / 2, foot - tall - 15 - row, 10 - row / 2 * 2, 1, if row % 4 == 3 { shade } else { snow });
            }
            self.block(tower + 3, foot - tall - 31, 1, 5, [240, 206, 110]);
            self.block(tower + 2, foot - tall - 29, 3, 1, [240, 206, 110]);
        }
        for (wx, wy) in house.windows() {
            self.block(wx - 1, wy - 1, 5, 6, dark);
            self.block(wx, wy, 3, 4, if night { [255, 204, 104] } else { [255, 236, 186] });
            self.block(wx + 1, wy, 1, 4, dark);
            self.block(wx - 1, wy + 5, 5, 1, snow);
        }
        let door = x + wide / 2 - 2;
        self.block(door, foot - 7, 4, 9, [126, 42, 46]);
        self.block(door + 1, foot - 6, 2, 2, [84, 160, 96]);
        if night {
            for dx in 0..wide + 6 {
                if noise(3, x + dx) > 0.35 {
                    self.put(x - 3 + dx, foot + 2 + dx % 2, [214, 188, 156]);
                }
            }
        }
    }

    fn drawing(&mut self, rows: &[&str], x: i32, y: i32) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, mark) in row.chars().enumerate() {
                if let Some(ink) = paint(mark) {
                    self.put(x + dx as i32, y + dy as i32, ink);
                }
            }
        }
    }
}

fn paint(mark: char) -> Option<Ink> {
    Some(match mark {
        'r' => [214, 58, 56],
        'R' => [158, 34, 42],
        'w' => [250, 252, 255],
        's' => [196, 212, 236],
        'k' => [34, 34, 46],
        'K' => [66, 68, 86],
        'b' => [150, 104, 70],
        'B' => [104, 70, 50],
        'y' => [255, 206, 98],
        'o' => [246, 140, 44],
        'g' => [84, 160, 96],
        'G' => [44, 104, 74],
        'c' => [92, 150, 220],
        'p' => [238, 190, 160],
        'v' => [150, 112, 210],
        _ => return None,
    })
}

const SNOWMAN: [&str; 14] = [
    "..kkkk...",
    "..kkkk...",
    ".rrrrrr..",
    "..wwws...",
    ".wkwkws..",
    ".wwowws..",
    "..rrrr...",
    ".wwrwws..",
    "bwwkwwsb.",
    ".wwwwws..",
    "wwwkwwws.",
    "wwwwwwws.",
    "wwwwwwss.",
    ".wwwwss..",
];
const DEER: [&str; 8] =
    ["......b.b.", "......bbb.", "......bbbr", "B.bbbbbb..", ".bbbbbb...", ".bbbbbb...", ".b.b.b.b..", "b..b.b..b."];
const SLEIGH: [&str; 11] = [
    "......rr........",
    ".....rrrw.......",
    ".....ppw........",
    "....rwwwr.......",
    ".bb.rrkrr.......",
    "bbbbrrrrr.....y.",
    "bbbyrrrrr....rr.",
    ".rrrrrrrrrrrrrr.",
    ".RrrrrrrrrrrrR..",
    "..y...y...y..y..",
    "yyyyyyyyyyyyyy..",
];
const ENGINE: [&str; 11] = [
    "..............kk..",
    "rrrrrr........kk..",
    ".kyyk....k....kk..",
    ".kyyk...kkk...kk..",
    ".kyykRRRRRRRRRRRR.",
    ".kkkkrrrrrrrrrrrry",
    ".kkkkrrrrrrrrrrrr.",
    ".kkkkRRRRRRRRRRRR.",
    "kkkkkkkkkkkkkkkkkk",
    ".kKk.kKk.kKk.kKk..",
    ".kkk.kkk.kkk.kkk..",
];
const CAR: [&str; 11] = [
    "................",
    "................",
    "wwwwwwwwwwwwwww.",
    ".GGGGGGGGGGGGG..",
    ".gyygyygyygyyg..",
    ".gyygyygyygyyg..",
    ".ggggggggggggg..",
    ".GGGGGGGGGGGGG..",
    "kkkkkkkkkkkkkkkk",
    "..kKk.....kKk...",
    "..kkk.....kkk...",
];
const SKATERS: [[&str; 9]; 2] = [
    ["..rr..", ".rrrr.", "..pp..", ".cccc.", "p.cc.p", "..cc..", "..kk..", ".k..k.", ".w..w."],
    ["..yy..", ".yyyy.", "..pp..", ".vvvv.", "p.vv.p", "..vv..", ".kkk..", "k...k.", "w...w."],
];
const LAMPS: [Ink; 5] = [[255, 90, 80], [255, 210, 90], [96, 210, 255], [140, 230, 120], [240, 140, 240]];

#[derive(Clone, Copy)]
struct House {
    x: i32,
    foot: i32,
    wide: i32,
    tall: i32,
    wall: Ink,
    church: bool,
}

impl House {
    fn chimney(&self) -> (i32, i32) {
        (self.x + self.wide * 3 / 4, self.foot - self.tall - self.wide / 2 - 1)
    }

    fn windows(&self) -> Vec<(i32, i32)> {
        let mut all = vec![(self.x + 3, self.foot - 7), (self.x + self.wide - 7, self.foot - 7)];
        if self.tall > 15 {
            all.extend([(self.x + 3, self.foot - 15), (self.x + self.wide - 7, self.foot - 15)]);
        }
        all
    }
}

/// Where everything stands, for the still picture and for what moves on it.
struct Place {
    houses: Vec<House>,
    tree: (i32, i32, i32),
    /// Center and half of the width and height.
    pond: [f32; 4],
    rails: i32,
}

impl Place {
    fn new(w: f32, h: f32) -> Self {
        let mut houses = Vec::new();
        for (at, wide, tall, wall, church) in [
            (0.46, 22, 12, [176, 92, 72], false),
            (0.53, 20, 18, [212, 172, 104], false),
            (0.60, 24, 14, [98, 132, 168], true),
            (0.745, 24, 18, [186, 84, 78], false),
            (0.81, 20, 12, [120, 150, 112], false),
            (0.87, 22, 17, [204, 142, 92], false),
        ] {
            let x = (w * at) as i32;
            // Narrow windows have no room for the whole village.
            if houses.last().is_none_or(|last: &House| x > last.x + last.wide + 5) {
                houses.push(House { x, foot: Self::bank(h, w * at + wide as f32 / 2.) as i32 + 4, wide, tall, wall, church });
            }
        }
        let tree = w * 0.695;
        let pond = [w * 0.37, h * 0.925, (w * 0.085).max(24.), (h * 0.024).max(5.)];
        Self {
            houses,
            tree: (tree as i32, Self::bank(h, tree) as i32 + 6, (h * 0.145) as i32),
            pond,
            rails: (h * 0.785) as i32,
        }
    }

    /// The snow the village stands on.
    fn bank(h: f32, x: f32) -> f32 {
        h * 0.865 - ridge(301, x, 90.) * h * 0.035
    }

    fn lamps(&self) -> Vec<(i32, i32)> {
        let (x, foot, tall) = self.tree;
        let mut all = Vec::new();
        for row in (5..tall - 2).step_by(3) {
            let half = pine_half(row, tall) * 0.85;
            let count = (half / 2.6) as i32 + 1;
            for i in 0..count {
                let side = if count == 1 { 0. } else { i as f32 / (count - 1) as f32 * 2. - 1. };
                all.push((x + (side * half) as i32, foot - tall + row + (side * side * 1.6) as i32));
            }
        }
        all
    }

    /// Lights on a line from roof to roof.
    fn garland(&self) -> Vec<(i32, i32)> {
        let mut all = Vec::new();
        for pair in self.houses.windows(2) {
            let from = (pair[0].x + pair[0].wide + 1, pair[0].foot - pair[0].tall);
            let to = (pair[1].x - 1, pair[1].foot - pair[1].tall);
            let long = to.0 - from.0;
            if !(6..60).contains(&long) {
                continue;
            }
            for dx in (0..=long).step_by(3) {
                let t = dx as f32 / long as f32;
                let sag = 4. * t * (1. - t) * (3. + long as f32 * 0.08);
                all.push((from.0 + dx, (from.1 as f32 + (to.1 - from.1) as f32 * t + sag) as i32));
            }
        }
        all
    }
}

/// Every tree has its own snow.
fn tier_seed(x: i32, foot: i32) -> u32 {
    (x * 31 + foot).unsigned_abs() % 97
}

fn pine_half(row: i32, tall: i32) -> f32 {
    let tiers = (tall / 7).clamp(2, 6);
    let within = (row * tiers % tall) as f32 / tall as f32;
    0.6 + ((row * tiers / tall) as f32 + within * 1.5) / tiers as f32 * tall as f32 * 0.24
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
    let haze = c.sky[c.sky.len() - 1];
    s.mountains(100, horizon + hf * 0.05, hf * 0.4, 62., c.far, haze);
    s.mountains(200, horizon + hf * 0.07, hf * 0.22, 40., c.near, mix(haze, c.near[0], 0.4));
    let place = Place::new(wf, hf);
    let ground = |s: &mut Scene, x: usize, top: f32, far: f32| {
        for y in top.max(0.) as usize..h {
            let deep = (y as f32 - top) / (hf * 0.16);
            let ink = if (y as f32) < top + 1. {
                c.ground[2]
            } else if deep * 0.8 + noise(340, (x / 6 + y / 3 * 91) as i32) * 0.2 > dither(x, y) {
                c.ground[1]
            } else {
                c.ground[0]
            };
            s.dots[y * w + x] = mix(ink, c.near[0], far);
        }
    };
    let forest = |s: &mut Scene, seed: u32, gap: i32, tall: f32, inks: [Ink; 3], foot: &dyn Fn(f32) -> f32, free: &dyn Fn(f32) -> bool| {
        for i in -1..=w as i32 / gap + 1 {
            let x = i * gap + (noise(seed, i) * gap as f32) as i32;
            if free(x as f32) {
                let tall = (tall * (0.65 + 0.7 * noise(seed + 1, i))) as i32;
                s.pine(x, foot(x as f32) as i32, tall.max(6), inks);
            }
        }
    };

    // A wood in the haze, and the railway in front of it.
    let rails = place.rails as f32;
    forest(&mut s, 310, 6, hf * 0.05, c.pines[0], &|x| rails - 1. - ridge(311, x, 40.) * hf * 0.015, &|x| {
        hills(312, x / 30.) > 0.25
    });
    for x in 0..w {
        ground(&mut s, x, rails, 0.32);
        s.put(x as i32, place.rails, mix([92, 84, 96], c.near[0], 0.2));
        if x % 4 < 2 {
            s.put(x as i32, place.rails + 1, mix([110, 84, 72], c.near[0], 0.3));
        }
    }

    // The village.
    let bank = |x: f32| Place::bank(hf, x);
    let built = |x: f32| {
        let near = place.houses.iter().any(|house| (house.x as f32 - 5. ..(house.x + house.wide) as f32 + 5.).contains(&x));
        near || (x - place.tree.0 as f32).abs() < 22.
    };
    forest(&mut s, 320, 9, hf * 0.085, c.pines[1], &|x| bank(x) + 2., &|x| !built(x) && hills(321, x / 34.) > 0.36);
    for x in 0..w {
        ground(&mut s, x, bank(x as f32), 0.1);
    }
    for house in &place.houses {
        s.house(house, night);
    }
    let (tx, foot, tall) = place.tree;
    s.pine(tx, foot, tall, [[34, 98, 74], [22, 70, 58], c.pines[1][2]]);
    s.block(tx - 1, foot, 3, 3, [96, 64, 50]);
    for (x, y) in place.garland() {
        s.put(x, y - 1, mix([60, 56, 70], c.near[0], 0.2));
    }

    // The frozen pond, with the sky in it.
    let [px, py, rx, ry] = place.pond;
    for y in (py - ry - 2.) as i32..=(py + ry + 2.) as i32 {
        for x in (px - rx - 3.) as i32..=(px + rx + 3.) as i32 {
            let edge = ((x as f32 - px) / rx).hypot((y as f32 - py) / ry) + (hills(350, x as f32 / 5.) - 0.5) * 0.14;
            if edge < 1. {
                let shine = (x + y * 3).rem_euclid(23) < 3 && noise(351, y) > 0.35;
                let ice = if night { [[74, 112, 168], [104, 146, 200]] } else { [[170, 208, 238], [214, 234, 250]] };
                s.put(x, y, if shine { mix(ice[1], [255; 3], 0.5) } else { ice[usize::from((edge * 0.9) > dither(x.unsigned_abs() as usize, y.unsigned_abs() as usize))] });
            } else if edge < 1.12 {
                s.put(x, y, c.ground[2]);
            }
        }
    }

    // Up close: a fence, a snowman and tall pines at the sides.
    let front = |x: f32| hf * 0.968 - ridge(302, x, 70.) * hf * 0.03;
    for x in 0..w {
        ground(&mut s, x, front(x as f32), 0.);
    }
    for i in 0..(w as i32 / 9) {
        let x = i * 9;
        if (wf * 0.52..wf * 0.79).contains(&(x as f32)) {
            let y = front(x as f32) as i32;
            s.block(x, y - 8, 2, 9, [112, 78, 60]);
            s.block(x, y - 9, 2, 1, [246, 250, 255]);
            for dx in 0..9 {
                let y = front((x + dx) as f32) as i32;
                s.put(x + dx, y - 6, [134, 94, 72]);
                s.put(x + dx, y - 3, [112, 78, 60]);
            }
        }
    }
    let man = wf * 0.485;
    s.drawing(&SNOWMAN, man as i32, front(man) as i32 - 12);
    let sides = |x: f32| (wf * 0.2..wf * 0.275).contains(&x) || x > wf * 0.89 || x < wf * 0.05;
    forest(&mut s, 330, 15, hf * 0.17, c.pines[1], &|x| front(x) + 3., &sides);
    for x in 0..w {
        let low = hf * 0.993 - ridge(303, x as f32, 50.) * hf * 0.012;
        ground(&mut s, x, low, 0.);
    }
    let pixels = s.dots.iter().map(|[r, g, b]| Color32::from_rgb(*r, *g, *b)).collect();
    ColorImage::new([w, h], pixels)
}

/// Size of the scene for a window, in art pixels.
pub fn size(canvas: Rect, scale: f32) -> [usize; 2] {
    let side = |length: f32| ((length * scale / DOT).ceil() as usize).max(8);
    [side(canvas.width()), side(canvas.height())]
}

/// Everything that moves: lights, smoke, skaters, a train, a sleigh and the snow.
pub fn weather(p: &Painter, canvas: Rect, painted: Rect, scale: f32, time: f32, night: bool) {
    let dot = DOT / scale;
    let p = p.with_clip_rect(painted);
    let [w, h] = size(canvas, scale).map(|side| side as f32);
    let time = (time as f64 * FPS).floor() as f32 / FPS as f32;
    let area = |x: f32, y: f32, size: Vec2, ink: Color32| {
        let min = canvas.min + vec2(x.floor(), y.floor()) * dot;
        let r = Rect::from_min_size(min, size * dot);
        if r.intersects(painted) {
            p.rect_filled(r, 0, ink);
        }
    };
    let square = |x: f32, y: f32, dots: f32, ink: Color32| area(x, y, Vec2::splat(dots), ink);
    let solid = |[r, g, b]: Ink| Color32::from_rgb(r, g, b);
    let faint = |[r, g, b]: Ink, a: f32| Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0., 1.) * 255.) as u8);
    // One rectangle for each run of equal dots.
    let drawing = |rows: &[&str], x: f32, y: f32, flip: bool| {
        for (dy, row) in rows.iter().enumerate() {
            let marks: Vec<char> = if flip { row.chars().rev().collect() } else { row.chars().collect() };
            let mut from = 0;
            while from < marks.len() {
                let long = marks[from..].iter().take_while(|mark| **mark == marks[from]).count();
                if let Some(ink) = paint(marks[from]) {
                    area(x + from as f32, y + dy as f32, vec2(long as f32, 1.), solid(ink));
                }
                from += long;
            }
        }
    };
    let puffs = |x: f32, y: f32, seed: i32, wind: f32| {
        for i in 0..6 {
            let age = (time * 0.42 + i as f32 / 6. + noise(74, seed)).fract();
            let side = (age * 7. + i as f32 * 2. + seed as f32).sin() * 1.5 + age * wind;
            let ink = if night { [176, 190, 220] } else { [196, 208, 224] };
            square(x + side, y - age * 22., 1. + (age * 3.).floor(), faint(ink, (1. - age) * 0.55));
        }
    };
    let place = Place::new(w, h);
    if night {
        for i in 0..34 {
            let on = ((time * 1.1 + i as f32 * 1.7).sin() * 0.5 + 0.5).powi(2);
            let (x, y) = (noise(71, i) * w, noise(72, i) * h * 0.4);
            square(x, y, 1., Color32::from_white_alpha((on * 230.) as u8));
            // A few stars flare.
            if i % 6 == 0 && on > 0.8 {
                for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                    square(x + dx, y + dy, 1., Color32::from_white_alpha(110));
                }
            }
        }
        // Light wanders through the aurora.
        for i in 0..70 {
            let x = (noise(76, i) * w + time * 3.).rem_euclid(w);
            let band = i as u32 % 2;
            let line = h * (0.1 + 0.09 * band as f32) + (hills(40 + band, x / 46.) - 0.5) * h * 0.2;
            let on = (time * 0.8 + x / 22.).sin().max(0.);
            let ink = [[120, 246, 206], [176, 158, 250]][band as usize];
            area(x, line + 2. + noise(77, i) * h * 0.08, vec2(1., 4.), faint(ink, on * 0.5));
        }
        let shoot = time.rem_euclid(19.);
        if shoot < 0.9 {
            let (x, y) = (w * (0.35 + 0.4 * noise(78, (time / 19.) as i32)), h * 0.06);
            for i in 0..9 {
                let t = shoot * 90. - i as f32 * 2.;
                square(x + t, y + t * 0.42, 1., faint([255, 255, 255], (1. - i as f32 / 9.) * (1. - shoot)));
            }
        }
    } else {
        for i in 0..5 {
            let wide = 26. + noise(86, i) * 26.;
            let x = (noise(84, i) * (w + 80.) + time * (1.2 + noise(87, i))).rem_euclid(w + 80.) - 70.;
            let y = h * (0.05 + 0.24 * noise(85, i));
            for (dx, dy, part) in [(0.12, -3., 0.4), (0.3, -6., 0.34), (0., 0., 1.)] {
                area(x + wide * dx, y + dy, vec2((wide * part).round(), 4.), faint([255, 255, 255], 0.85));
            }
            area(x + 3., y + 4., vec2((wide - 6.).round(), 1.), faint([196, 216, 238], 0.8));
        }
    }

    // The sleigh comes by, with sparks behind it.
    let sleigh = (time + 26.).rem_euclid(52.);
    if sleigh < 17. {
        let x = -70. + sleigh / 17. * (w + 140.);
        let y = h * 0.13 + (sleigh * 0.9).sin() * h * 0.03;
        for i in 0..16 {
            let age = (time * 0.9 + i as f32 / 16.).fract();
            let ink = if i % 3 == 0 { [255, 255, 255] } else { [255, 214, 110] };
            square(x - age * 46., y + 10. + noise(88, i) * 6. + age * 9., 1., faint(ink, 1. - age));
        }
        drawing(&SLEIGH, x, y, false);
        area(x + 15., y + 5., vec2(29., 1.), solid([120, 84, 60]));
        for i in 0..3 {
            let hop = ((time * 7. + i as f32 * 1.6).sin() * 1.4).round();
            drawing(&DEER, x + 18. + i as f32 * 12., y - 1. + hop, false);
        }
    }

    // The train.
    let train = time.rem_euclid(44.);
    let long = 18. + 4. * 16.;
    let head = -10. + train * 26.;
    if head < w + long {
        let y = place.rails as f32 - 10.;
        for i in 0..4 {
            drawing(&CAR, head - 18. - 16. * (i + 1) as f32, y, false);
        }
        drawing(&ENGINE, head - 18., y, false);
        if night {
            for i in 0..14 {
                area(head + i as f32 * 2., y + 4. + i as f32 * 0.12, vec2(2., 2. + i as f32 * 0.22), faint([255, 230, 150], 0.3 * (1. - i as f32 / 14.)));
            }
        }
        for i in 0..10 {
            let age = (time * 0.8 + i as f32 / 10.).fract();
            let x = head - 3. - age * 34. + (age * 9. + i as f32).sin();
            square(x, y - 2. - age * 13., 2. + (age * 3.).floor(), faint([214, 222, 238], (1. - age) * 0.6));
        }
    }

    for (i, house) in place.houses.iter().enumerate() {
        let (x, y) = house.chimney();
        puffs(x as f32 + 1., y as f32 - 2., i as i32, 7.);
        for (k, (wx, wy)) in house.windows().into_iter().enumerate() {
            // A fire flickers inside, and now and then someone walks by.
            let seed = (i * 5 + k) as i32;
            let flicker = 0.12 + 0.12 * (time * 5. + seed as f32 * 2.3).sin() * (time * 2.1 + seed as f32).sin();
            if night {
                area(wx as f32, wy as f32, vec2(3., 4.), faint([255, 246, 200], flicker.max(0.)));
            }
            let walk = (time * 2.2 + noise(79, seed) * 60.).rem_euclid(60.);
            if walk < 3. {
                area(wx as f32 + walk.floor(), wy as f32 + 1., vec2(1., 3.), faint([70, 46, 50], 0.8));
            }
        }
    }

    for (i, (x, y)) in place.lamps().into_iter().chain(place.garland()).enumerate() {
        let ink = LAMPS[i * 3 % LAMPS.len()];
        let on = 0.5 + 0.5 * (time * 2.6 + i as f32 * 2.1).sin();
        if night && on > 0.55 {
            square(x as f32 - 1., y as f32 - 1., 3., faint(ink, 0.2 * on));
        }
        square(x as f32, y as f32, 1., solid(mix(mix(ink, [40, 40, 60], 0.45), mix(ink, [255; 3], 0.35), on)));
    }
    let (tx, foot, tall) = place.tree;
    let star = 0.6 + 0.4 * (time * 1.8).sin();
    let (sx, sy) = (tx as f32, (foot - tall) as f32 - 2.);
    if night {
        square(sx - 4., sy - 4., 9., faint([255, 220, 120], 0.12 * star));
        square(sx - 2., sy - 2., 5., faint([255, 220, 120], 0.22 * star));
    }
    area(sx - 2., sy, vec2(5., 1.), solid([255, 214, 96]));
    area(sx, sy - 2., vec2(1., 5.), solid([255, 214, 96]));
    square(sx - 1., sy - 1., 3., solid(mix([255, 214, 96], [255, 255, 240], star)));

    // Skaters go round the pond, the far side first.
    let [px, py, rx, ry] = place.pond;
    let mut skaters: Vec<(f32, f32, usize, bool)> = (0..3)
        .map(|i| {
            let turn = time * [0.55, 0.42, 0.7][i] + i as f32 * 2.2;
            let (sin, cos) = turn.sin_cos();
            (px + cos * rx * 0.74, py + sin * ry * 0.6, i, sin > 0.)
        })
        .collect();
    skaters.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (x, y, i, back) in skaters {
        let stride = usize::from((time * 2.4 + i as f32).sin() > 0.);
        let rows = &SKATERS[if i == 2 { 1 - stride } else { stride }];
        area(x - 3., y + 1., vec2(6., 1.), faint([20, 36, 70], 0.25));
        drawing(rows, x - 3., y - 8., back);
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
