//! A small crew of pixel otters that runs and jumps along the top of the composer. Every frame is
//! drawn from shapes, so any act works in any outfit, and they react to what the agents do.
use super::*;
use serde::{Deserialize, Serialize};

mod snow;
mod tricks;

use tricks::Trick;

const W: usize = 64;
const H: usize = 64;
const MIDDLE: f32 = 32.;
/// The feet stand on this row.
const FLOOR: f32 = 62.;
/// Pixel art moves in held steps.
const FPS: f64 = 12.;

type Ink = [u8; 3];
const LINE: Ink = [40, 26, 22];
const FUR: Ink = [178, 134, 98];
const FUR_DARK: Ink = [142, 102, 72];
const FUR_LIGHT: Ink = [208, 168, 130];
const WHITE: Ink = [255, 252, 246];
const SHADE: Ink = [230, 214, 194];
const BLACK: Ink = [22, 22, 30];
const PINK: Ink = [238, 142, 142];
const BLUE: Ink = [52, 110, 236];
const BLUE_LIGHT: Ink = [122, 172, 255];
const NAVY: Ink = [34, 52, 104];
const RED: Ink = [214, 58, 56];
const RED_DARK: Ink = [158, 34, 42];
const GOLD: Ink = [255, 200, 66];
const ORANGE: Ink = [246, 140, 44];
const GREEN: Ink = [84, 140, 84];
const GREEN_DARK: Ink = [58, 104, 62];
const PURPLE: Ink = [112, 78, 190];
const PURPLE_DARK: Ink = [80, 52, 146];
const TAN: Ink = [196, 160, 110];
const TAN_DARK: Ink = [152, 118, 78];
const STEEL: Ink = [126, 134, 150];
const STEEL_LIGHT: Ink = [186, 194, 208];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outfit {
    Classic,
    Beanie,
    Coder,
    Bucket,
    Santa,
    Wizard,
    Chef,
    Detective,
    Hero,
    Ninja,
    Pirate,
    Builder,
    Astronaut,
    Royal,
    Party,
    Muffs,
    Parka,
    Skier,
    Elf,
    Reindeer,
    Snowman,
    Penguin,
    Trapper,
}

impl Outfit {
    pub const WINTER: [Self; 10] = [
        Self::Beanie,
        Self::Santa,
        Self::Muffs,
        Self::Parka,
        Self::Skier,
        Self::Elf,
        Self::Reindeer,
        Self::Snowman,
        Self::Penguin,
        Self::Trapper,
    ];

    pub const ALL: [Self; 23] = [
        Self::Classic,
        Self::Beanie,
        Self::Coder,
        Self::Bucket,
        Self::Santa,
        Self::Wizard,
        Self::Chef,
        Self::Detective,
        Self::Hero,
        Self::Ninja,
        Self::Pirate,
        Self::Builder,
        Self::Astronaut,
        Self::Royal,
        Self::Party,
        Self::Muffs,
        Self::Parka,
        Self::Skier,
        Self::Elf,
        Self::Reindeer,
        Self::Snowman,
        Self::Penguin,
        Self::Trapper,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Beanie => "Beanie",
            Self::Coder => "Coder",
            Self::Bucket => "Summer",
            Self::Santa => "Santa",
            Self::Wizard => "Wizard",
            Self::Chef => "Chef",
            Self::Detective => "Detective",
            Self::Hero => "Hero",
            Self::Ninja => "Ninja",
            Self::Pirate => "Pirate",
            Self::Builder => "Builder",
            Self::Astronaut => "Astronaut",
            Self::Royal => "Royal",
            Self::Party => "Party",
            Self::Muffs => "Earmuffs",
            Self::Parka => "Parka",
            Self::Skier => "Skier",
            Self::Elf => "Elf",
            Self::Reindeer => "Reindeer",
            Self::Snowman => "Snowman",
            Self::Penguin => "Penguin",
            Self::Trapper => "Trapper",
        }
    }

    /// The color of the clothes and of their shaded side. `None` is bare fur.
    fn cloth(self) -> Option<(Ink, Ink)> {
        Some(match self {
            Self::Classic | Self::Party => return None,
            Self::Beanie => (BLUE, NAVY),
            Self::Coder => ([70, 74, 92], [48, 50, 66]),
            Self::Bucket => (GREEN, GREEN_DARK),
            Self::Santa => (RED, RED_DARK),
            Self::Wizard => (PURPLE, PURPLE_DARK),
            Self::Chef => (WHITE, SHADE),
            Self::Detective => (TAN, TAN_DARK),
            Self::Hero => (BLUE, NAVY),
            Self::Ninja => ([52, 54, 70], [34, 36, 50]),
            Self::Pirate => (RED, RED_DARK),
            Self::Builder => (ORANGE, [204, 104, 24]),
            Self::Astronaut => ([240, 244, 250], STEEL_LIGHT),
            Self::Royal => ([150, 34, 58], [112, 20, 42]),
            Self::Muffs => ([240, 150, 182], [206, 108, 148]),
            Self::Parka => ([226, 178, 62], [180, 134, 38]),
            Self::Skier => ([44, 182, 190], [26, 132, 148]),
            Self::Elf => (GREEN, GREEN_DARK),
            Self::Reindeer => ([136, 90, 58], [104, 66, 42]),
            Self::Snowman => (WHITE, [206, 220, 238]),
            Self::Penguin => ([48, 58, 86], [30, 38, 62]),
            Self::Trapper => ([168, 58, 50], [124, 38, 36]),
        })
    }

    fn cape(self) -> Option<Ink> {
        match self {
            Self::Hero => Some(RED),
            Self::Royal => Some(PURPLE),
            Self::Wizard => Some(PURPLE_DARK),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Stand,
    Walk,
    Run,
    /// Runs and leaps.
    Leap,
    Wave,
    Type,
    Think,
    Ask,
    Cheer,
    Oops,
    Sleep,
    /// Hangs by the clothes from the pointer.
    Held,
    /// The same, swung around fast.
    Swung,
    Fall,
    Land,
    Dizzy,
    /// Throws a snowball.
    Throw,
    /// Was hit by one.
    Snowed,
    /// Rolls and pats snow for a snowman.
    Build,
    /// Slides on the belly.
    Slide,
    /// Catches a snowflake on the tongue.
    Catch,
    Trick(Trick),
    /// Comes out of the ground.
    Rise,
    /// Goes back into it.
    Dig,
}

/// What the agents are doing, as far as the crew cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Busy,
    /// Someone waits for the user.
    Ask,
    Oops,
}

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    Open,
    Shut,
    Joy,
    Worried,
    Dizzy,
}

struct Pose {
    body: f32,
    head: (f32, f32),
    /// -1 looks left, 1 looks right.
    turn: f32,
    tail: f32,
    arms: [(f32, f32); 2],
    feet: [(f32, f32); 2],
    eyes: Eyes,
    look: (f32, f32),
    /// 0 smiles, 1 is open, 2 is small, 3 is wavy.
    mouth: usize,
    cape: f32,
}

struct Canvas(Vec<Option<Ink>>);

impl Canvas {
    fn put(&mut self, x: f32, y: f32, ink: Ink) {
        let (x, y) = (x.floor(), y.floor());
        if x >= 0. && y >= 0. && x < W as f32 && y < H as f32 {
            self.0[y as usize * W + x as usize] = Some(ink);
        }
    }

    fn rows(&mut self, x: f32, y: f32, rows: &[&str], ink: impl Fn(char) -> Option<Ink>) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, mark) in row.chars().enumerate() {
                if let Some(ink) = ink(mark) {
                    self.put(x + dx as f32, y + dy as f32, ink);
                }
            }
        }
    }

    /// Fills a shape and draws a one-pixel outline around it.
    fn part(&mut self, inside: impl Fn(f32, f32) -> bool, paint: impl Fn(f32, f32) -> Ink) {
        for y in 0..H {
            for x in 0..W {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                if inside(cx, cy) {
                    self.0[y * W + x] = Some(paint(cx, cy));
                } else if [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)]
                    .iter()
                    .any(|(dx, dy)| inside(cx + dx, cy + dy))
                {
                    self.0[y * W + x] = Some(LINE);
                }
            }
        }
    }
}

fn ellipse(x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> bool {
    ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.
}

fn limb(x: f32, y: f32, a: (f32, f32), b: (f32, f32), r: f32) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = (dx * dx + dy * dy).max(0.01);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0., 1.);
    (x - a.0 - dx * t).hypot(y - a.1 - dy * t) <= r
}

/// Distance to the edge of a hexagon, negative inside.
fn hexagon(x: f32, y: f32, r: f32) -> f32 {
    let (x, y) = (x.abs(), y.abs());
    x.max(x * 0.5 + y * 0.866) - r
}

fn pose(act: Act, frame: u64, facing: f32, look: (f32, f32), sway: f32) -> Pose {
    // Held steps: `every` frames per value.
    let step = |every: u64, values: &[f32]| values[(frame / every) as usize % values.len()];
    let blink = matches!(frame % 53, 0 | 1) || matches!(frame % 139, 6 | 7);
    let breath = step(7, &[0., 0., 1., 1.]);
    let mut pose = Pose {
        body: 0.,
        head: (0., breath),
        turn: 0.,
        tail: step(3, &[0., 1., 2., 3., 2., 1., 0., 0., 0., 0.]),
        arms: [(-10., 51.), (10., 51.)],
        feet: [(-5.5, 60.), (5.5, 60.)],
        eyes: if blink { Eyes::Shut } else { Eyes::Open },
        look,
        mouth: 0,
        cape: step(4, &[0., 1.]),
    };
    // Legs and arms of a step, for the front and the back side.
    let gait = |every: u64, stride: f32, lift: f32| {
        let phase = step(every, &[0., 1., 2., 3.]);
        let foot = |p: f32| match p as i32 % 4 {
            0 => (stride, 60.),
            1 => (0., 60.),
            2 => (-stride, 60.),
            _ => (0., 60. - lift),
        };
        (foot(phase), foot(phase + 2.), phase)
    };
    match act {
        Act::Stand => {}
        Act::Walk => {
            let (a, b, phase) = gait(2, 4., 2.);
            pose.turn = facing;
            pose.feet = [(a.0 * facing - 2., a.1), (b.0 * facing + 2., b.1)];
            pose.body = if phase as i32 % 2 == 1 { -1. } else { 0. };
            pose.head = (facing, 0.);
            pose.arms = [(-7. - a.0 * facing, 50.), (7. - b.0 * facing, 50.)];
        }
        Act::Run => {
            let (a, b, phase) = gait(1, 7., 4.);
            pose.turn = facing;
            pose.feet = [(a.0 * facing - 1., a.1), (b.0 * facing + 1., b.1)];
            pose.body = if phase as i32 % 2 == 1 { -2. } else { 0. };
            pose.head = (3. * facing, if phase as i32 % 2 == 1 { 0. } else { 1. });
            pose.arms = [(-6. - a.0 * facing, 47.), (6. - b.0 * facing, 47.)];
            pose.mouth = 1;
            pose.tail = 5. + step(1, &[0., 1., 2., 1.]);
            pose.cape = 5. + step(1, &[0., 2., 1., 3.]);
        }
        Act::Leap => {
            pose.turn = facing;
            pose.feet = [(8. * facing, 57.), (-8. * facing, 59.)];
            pose.head = (3. * facing, 0.);
            pose.arms = [(-12., 38.), (12., 38.)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
            pose.tail = 6. + step(2, &[0., 1., 2.]);
            pose.cape = 8. + step(1, &[0., 1., 2.]);
        }
        Act::Wave => {
            pose.arms[1] = (step(2, &[19., 22., 19., 16.]), step(2, &[31., 32., 31., 31.]));
            pose.eyes = if frame % 20 < 14 { Eyes::Joy } else { Eyes::Open };
            pose.mouth = 1;
        }
        Act::Type => {
            pose.head = (0., step(4, &[1., 1., 2., 1.]));
            pose.arms = [
                (-5., step(1, &[53., 52., 53., 54.])),
                (5., step(1, &[52., 53., 54., 53.])),
            ];
            pose.look = (step(7, &[-1., 0., 1., 0.]), 1.);
        }
        Act::Think => {
            pose.head = (step(14, &[0., 1.]), breath);
            pose.arms[1] = (6., 44. + breath);
            pose.look = (step(20, &[1., -1.]), -1.);
            pose.mouth = 2;
        }
        Act::Ask => {
            pose.body = step(3, &[0., -2., 0., 0., 0.]);
            pose.arms[1] = (19. + step(2, &[0., 1.]), 30.);
            pose.mouth = 1;
        }
        Act::Cheer => {
            let jump = step(1, &[0., 0., -2., -4., -5., -4., -2., 0.]);
            pose.body = jump;
            pose.head = (0., if jump == 0. { 1. } else { 0. });
            let up = if jump < 0. { 31. } else { 37. };
            pose.arms = [(-20., up), (20., up)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
            pose.tail = step(1, &[0., 2., 4., 2.]);
            pose.cape = -jump;
        }
        Act::Oops => {
            pose.head = (step(2, &[0., -1., 0., 1., 0., 0., 0., 0.]), 1.);
            pose.arms = [(-13., 36.), (13., 36.)];
            pose.eyes = Eyes::Worried;
            pose.mouth = 3;
            pose.tail = 0.;
        }
        Act::Sleep => {
            pose.body = 1.;
            pose.head = (0., step(14, &[2., 2., 3., 3.]));
            pose.eyes = Eyes::Shut;
            pose.mouth = 2;
            pose.tail = 0.;
        }
        Act::Held | Act::Swung => {
            // Loose limbs trail behind the swing, and the feet paddle.
            let kick = step(if act == Act::Swung { 1 } else { 3 }, &[0., 2., 0., -2.]);
            pose.turn = facing;
            pose.head = (2. * facing, 1.);
            pose.arms = [(-7. + sway, 53.), (7. + sway, 53.)];
            pose.feet = [(-3. + sway * 1.4 + kick, 60.), (4. + sway * 1.4 - kick, 60.)];
            pose.tail = 1. + sway.abs();
            pose.cape = 2. + sway.abs() * 2.;
            pose.mouth = 2;
            if act == Act::Swung {
                pose.eyes = Eyes::Worried;
                pose.mouth = 1;
                pose.arms = [(-16., 44. + kick), (16., 44. - kick)];
            }
        }
        Act::Fall => {
            let flap = step(1, &[0., -4., 0., 4.]);
            pose.arms = [(-18., 34. + flap), (18., 34. - flap)];
            pose.feet = [(-6. + flap * 0.5, 59.), (6. + flap * 0.5, 59.)];
            pose.eyes = Eyes::Worried;
            pose.mouth = 1;
            pose.tail = 7.;
            pose.cape = 8.;
        }
        Act::Land => {
            let down = [5., 6., 4., 2., 1., 0.][(frame as usize).min(5)];
            pose.body = down * 0.6;
            pose.head = (0., down * 0.7);
            pose.feet = [(-7. - down * 0.5, 60.), (7. + down * 0.5, 60.)];
            pose.arms = [(-15., 50.), (15., 50.)];
            pose.eyes = Eyes::Shut;
            pose.mouth = 3;
        }
        Act::Throw => {
            // Winds up behind the head, then lets go on frame 6.
            let hand = match frame {
                0..=5 => (-facing * 15., 33. - (frame as f32).min(3.)),
                6 | 7 => (facing * 19., 36.),
                _ => (facing * 16., 47.),
            };
            let near = usize::from(facing > 0.);
            pose.turn = facing;
            pose.arms[near] = hand;
            pose.head = (if frame < 6 { -facing } else { facing * 2. }, 0.);
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        Act::Build => {
            let push = step(2, &[0., 2., 3., 1.]);
            pose.turn = facing;
            pose.head = (facing * (1. + push * 0.5), 1. + push * 0.4);
            pose.arms = [
                (facing * (11. + push), 47. - push),
                (facing * (13. - push), 51. + push * 0.5),
            ];
            pose.look = (facing, 1.);
            pose.tail = push;
        }
        Act::Slide => {
            // Drawn upright here and laid down afterwards. The tail hides between the feet.
            pose.arms = [(-9., 34.), (9., 34.)];
            pose.feet = [(-4., 60.), (4., 60.)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
            pose.cape = 6.;
        }
        Act::Catch => {
            let caught = frame >= 24;
            pose.head = (0., -1.);
            pose.look = (0., -1.);
            pose.mouth = if frame < 26 { 1 } else { 0 };
            pose.arms = if caught { [(-15., 40.), (15., 40.)] } else { [(-13., 48.), (13., 48.)] };
            if caught {
                pose.eyes = Eyes::Joy;
            }
        }
        Act::Snowed => {
            pose.head = (step(1, &[-2., 2., -1., 1., 0., 0., 0., 0.]), 1.);
            pose.arms = [(-15., 47.), (15., 47.)];
            pose.eyes = if frame < 12 { Eyes::Shut } else { Eyes::Open };
            pose.mouth = if frame < 12 { 3 } else { 1 };
        }
        Act::Trick(trick) => tricks::pose(trick, frame, facing, &mut pose),
        Act::Rise | Act::Dig => {
            // Digs with both paws, then pulls itself up.
            let dig = step(2, &[0., 4.]);
            pose.arms = [(-14., 40. + dig), (14., 44. - dig)];
            if act == Act::Rise && frame > 14 {
                pose.eyes = Eyes::Joy;
            }
            pose.mouth = 1;
        }
        Act::Dizzy => {
            let wobble = step(2, &[-2., -1., 0., 1., 2., 1., 0., -1.]);
            pose.head = (wobble, breath);
            pose.arms = [(-12., 49. + wobble * 0.5), (12., 49. - wobble * 0.5)];
            pose.eyes = Eyes::Dizzy;
            pose.mouth = 3;
        }
    }
    pose
}

/// Where a hand grabs the clothes, behind the neck.
fn scruff(facing: f32) -> (f32, f32) {
    (MIDDLE - facing * 16., 36.)
}

fn draw(outfit: Outfit, act: Act, frame: u64, facing: f32, look: (f32, f32)) -> Canvas {
    draw_swaying(outfit, act, frame, facing, look, 0.)
}

fn draw_swaying(
    outfit: Outfit,
    act: Act,
    frame: u64,
    facing: f32,
    look: (f32, f32),
    sway: f32,
) -> Canvas {
    if act == Act::Slide {
        let standing = draw_upright(outfit, act, frame, facing, look, sway);
        return snow::lay_down(&standing, facing, frame);
    }
    let art = draw_upright(outfit, act, frame, facing, look, sway);
    match act {
        Act::Trick(trick) => tricks::tumble(trick, art, frame, facing),
        Act::Rise => {
            // The hill stays a moment longer than the otter needs it.
            let deep = 46. - (frame as f32 - 8.).max(0.) * 4.;
            tricks::buried(&art, deep.max(if frame + 2 < RISE { 3. } else { 0. }), frame)
        }
        Act::Dig => tricks::buried(&art, 3. + (frame as f32 - 6.).max(0.) * 4., frame),
        _ => art,
    }
}

fn draw_upright(
    outfit: Outfit,
    act: Act,
    frame: u64,
    facing: f32,
    look: (f32, f32),
    sway: f32,
) -> Canvas {
    let pose = pose(act, frame, facing, look, sway);
    let mut c = Canvas(vec![None; W * H]);
    let b = pose.body;
    let turn = pose.turn;
    let (bx, by) = (MIDDLE, 49. + b);
    let (hx, hy) = (MIDDLE + pose.head.0, 31. + b + pose.head.1);
    // The tail is behind the way it runs.
    let back = if turn > 0. { -1. } else { 1. };

    if let Some(ink) = outfit.cape() {
        let sway = pose.cape;
        let shape = |x: f32, y: f32| {
            let down = ((y - 41. - b) / 17.).clamp(0., 1.);
            let shift = back * sway * down * if turn == 0. { 0. } else { 1.4 };
            let half = 8.5 + 4. * down + if turn == 0. { sway * 0.4 * down } else { 0. };
            (41. + b..58. + b - sway * 0.4).contains(&y) && (x - bx - shift).abs() < half
        };
        c.part(shape, |x, _| if (x as i32) % 5 == 0 { ink.map(|v| v / 4 * 3) } else { ink });
    }

    let tip = (bx + back * (22. + pose.tail * 0.3), 48. + b - pose.tail);
    let knee = (bx + back * 18., 57. + b - pose.tail * 0.5);
    if act != Act::Slide {
        c.part(
            |x, y| limb(x, y, (bx + back * 6., 56. + b), knee, 3.) || limb(x, y, knee, tip, 2.4),
            |_, y| if y < tip.1 + 1. { FUR_DARK } else { FUR },
        );
    }

    // The leg on the far side, the body, then the near leg.
    let legs = |c: &mut Canvas, i: usize| {
        let (x, y) = pose.feet[i];
        let hip = (bx + if i == 0 { -4. } else { 4. }, 57.5 + b);
        let foot = (bx + x, y.min(60.));
        let toe = foot.0 + turn * 1.5;
        c.part(
            |px, py| limb(px, py, hip, foot, 2.3) || ellipse(px, py, toe, foot.1, 4.2, 2.1),
            |_, py| if py > foot.1 - 0.6 { FUR_DARK } else { FUR },
        );
    };
    legs(&mut c, 0);
    let cloth = outfit.cloth();
    c.part(
        |x, y| ellipse(x, y, bx, by, 10.5, 10.5),
        |x, y| {
            let shaded = x > bx + 6.;
            if let Some((light, dark)) = cloth
                && y < by + 6.5
            {
                return if shaded { dark } else { light };
            }
            if ellipse(x, y, bx + turn * 3., by + 1., 6.8, 8.5) {
                if x > bx + 4. { SHADE } else { WHITE }
            } else if shaded {
                FUR_DARK
            } else {
                FUR
            }
        },
    );
    legs(&mut c, 1);
    clothes(&mut c, outfit, bx + turn * 3., by);

    let sleeve = cloth.map_or((FUR, FUR_DARK), |(light, dark)| match outfit {
        // A vest leaves the arms free.
        Outfit::Builder => (FUR, FUR_DARK),
        _ => (light, dark),
    });
    let arm = |c: &mut Canvas, i: usize| {
        let side = if i == 0 { -1. } else { 1. };
        let shoulder = (bx + side * 8., 44.5 + b);
        let hand = (bx + pose.arms[i].0, pose.arms[i].1 + b);
        let glove = match outfit {
            Outfit::Santa | Outfit::Muffs => WHITE,
            Outfit::Astronaut => STEEL,
            Outfit::Beanie | Outfit::Snowman | Outfit::Elf => RED,
            Outfit::Parka | Outfit::Trapper => [92, 66, 48],
            Outfit::Skier | Outfit::Penguin => ORANGE,
            _ => FUR_DARK,
        };
        c.part(
            |x, y| limb(x, y, shoulder, hand, 2.2),
            |x, y| {
                if (x - hand.0).hypot(y - hand.1) < 2.5 {
                    glove
                } else if side > 0. {
                    sleeve.1
                } else {
                    sleeve.0
                }
            },
        );
    };
    let front = |i: usize| pose.arms[i].1 < 41. || (act == Act::Think && i == 1);
    for i in [0, 1] {
        if !front(i) {
            arm(&mut c, i);
        }
    }

    for side in [-1., 1.] {
        // The ear on the far side moves in.
        let (ex, ey) = (hx + side * 14.5 - turn * 2., hy - 6.5);
        c.part(
            |x, y| ellipse(x, y, ex, ey, 3.6, 3.6),
            |x, y| if ellipse(x, y, ex, ey + 0.5, 1.8, 1.8) { PINK } else { FUR },
        );
    }

    // The face turns with the features, not with the skull.
    let fx = hx + turn * 3.5;
    c.part(
        |x, y| ellipse(x, y, hx, hy, 16.4, 12.4),
        |x, y| {
            let (dx, dy) = (x - fx, y - hy);
            let cheek = (dx.abs() - 6.).powi(2) / 74. + (dy - 5.5).powi(2) / 44.;
            if cheek < 1. {
                if x - hx > 10.5 || dy > 10. { SHADE } else { WHITE }
            } else if cheek < 1.3 {
                FUR_LIGHT
            } else if x - hx > 12.5 {
                FUR_DARK
            } else if dy < -9.5 {
                FUR_LIGHT
            } else {
                FUR
            }
        },
    );
    for side in [-1., 1.] {
        for (x, y) in [(14., 4.), (15., 4.), (16., 3.), (17., 3.), (18., 3.), (14., 7.), (15., 7.), (16., 8.), (17., 8.)] {
            c.put(fx + side * x - if side < 0. { 1. } else { 0. }, hy + y, LINE);
        }
    }
    if outfit == Outfit::Ninja {
        // The cloth covers the face below the eyes.
        for y in 0..H {
            for x in 0..W {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                if ellipse(cx, cy, hx, hy, 16.4, 12.4) && (cy > hy + 4. || cy < hy - 7.5) {
                    c.0[y * W + x] = Some(if cx - hx > 9. { [34, 36, 50] } else { [52, 54, 70] });
                }
            }
        }
    }

    for side in [-1., 1.] {
        let (gx, gy) = (fx + side * 7.5, hy - 1.5);
        let patch = outfit == Outfit::Pirate && side > 0.;
        for y in 0..H {
            for x in 0..W {
                let edge = hexagon(x as f32 + 0.5 - gx, y as f32 + 0.5 - gy, 6.6);
                let at = y * W + x;
                if c.0[at].is_none() {
                    continue;
                }
                if (edge <= 0. && edge > -1.15) || (patch && edge <= 0.) {
                    c.0[at] = Some(BLACK);
                } else if edge <= -1.15
                    && let Some(ink) = c.0[at]
                {
                    c.0[at] = Some(ink.map(|v| v + ((255 - v) as f32 * 0.28) as u8));
                }
            }
        }
        if !patch {
            eye(&mut c, &pose, side, gx, gy);
        }
        if matches!(act, Act::Cheer | Act::Wave) && outfit != Outfit::Ninja {
            let blush = fx + side * 11.5 - 1.;
            c.put(blush, hy + 6., PINK);
            c.put(blush + 1., hy + 6., PINK);
        }
    }
    for x in [-1., 0.] {
        c.put(fx + x, hy - 2., BLACK);
    }

    if outfit != Outfit::Ninja {
        c.rows(fx - 3., hy + 2., &[".oo##.", "######", ".####.", "..##.."], |m| match m {
            '#' => Some(BLACK),
            'o' => Some([120, 120, 138]),
            _ => None,
        });
        let mouth: &[&str] = [
            &["#...##...#", ".###..###."][..],
            &["#...##...#", ".########.", "..#pppp#..", "...####..."],
            &["....##....", "...#..#..."],
            &["....##....", ".##.##.##.", "#..#..#..#"],
        ][pose.mouth];
        c.rows(fx - 5., hy + 6., mouth, |m| match m {
            '#' => Some(LINE),
            'p' => Some(PINK),
            _ => None,
        });
    }

    hat(&mut c, outfit, hx, hy, fx, frame);
    for i in [0, 1] {
        if front(i) {
            arm(&mut c, i);
        }
    }
    if matches!(act, Act::Held | Act::Swung) {
        // The clothes stretch up to the hand that holds them.
        let (px, py) = scruff(facing);
        let root = (bx - facing * 5., 43. + b);
        let (light, dark) = cloth.unwrap_or((FUR, FUR_DARK));
        c.part(
            |x, y| {
                let (dx, dy) = (px - root.0, py - root.1);
                let t = ((x - root.0) * dx + (y - root.1) * dy) / (dx * dx + dy * dy);
                let away = (x - root.0 - dx * t).hypot(y - root.1 - dy * t);
                (0. ..1.).contains(&t) && away < 4.6 - 3.4 * t
            },
            |x, y| if (x + y) as i32 % 4 == 0 { dark } else { light },
        );
    }
    if act == Act::Throw && frame < 6 {
        let hand = pose.arms[usize::from(facing > 0.)];
        c.part(|x, y| ellipse(x, y, bx + hand.0, hand.1 + b - 2., 2.6, 2.6), |_, _| WHITE);
    }
    extras(&mut c, act, frame);
    if let Act::Trick(trick) = act {
        tricks::props(&mut c, trick, frame, facing, &pose);
    }
    c
}

fn eye(c: &mut Canvas, pose: &Pose, side: f32, gx: f32, gy: f32) {
    let dark = |m: char| (m == '#').then_some(BLACK);
    match pose.eyes {
        Eyes::Open => {
            let (x, y) = (gx + pose.look.0 * 1.4 - 1.5, gy + pose.look.1 * 1.2 - 1.5);
            c.rows(x, y, &["o##", "###", "###", ".#."], |m| match m {
                '#' => Some(BLACK),
                'o' => Some([255; 3]),
                _ => None,
            });
        }
        Eyes::Shut => c.rows(gx - 1.5, gy, &["#..#", ".##."], dark),
        Eyes::Joy => c.rows(gx - 1.5, gy - 1., &[".##.", "#..#"], dark),
        Eyes::Dizzy => c.rows(gx - 2., gy - 2., &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"], dark),
        Eyes::Worried => {
            let rows: &[&str] = if side < 0. {
                &["...#", ".##.", ".##."]
            } else {
                &["#...", ".##.", ".##."]
            };
            c.rows(gx - 1.5, gy - 2., rows, dark);
        }
    }
}

fn scarf(c: &mut Canvas, x: f32, y: f32, light: Ink, dark: Ink) {
    let knit = |m: char| match m {
        '#' => Some(light),
        '=' => Some(dark),
        _ => None,
    };
    c.rows(x - 8., y - 8., &["###=###=###=###=", "###=###=###=###=", ".==============."], knit);
    c.rows(x + 3., y - 5., &["####", "####", "====", "####", "####", "#.#."], knit);
}

/// What is worn on the chest.
fn clothes(c: &mut Canvas, outfit: Outfit, x: f32, y: f32) {
    let on = |ink: Ink| move |m: char| (m == '#').then_some(ink);
    match outfit {
        Outfit::Classic | Outfit::Ninja => {}
        Outfit::Beanie => {
            for (dy, ink) in [(-7., RED), (-6., RED), (-5., RED_DARK)] {
                c.rows(x - 8., y + dy, &["################"], on(ink));
            }
            c.rows(x + 3., y - 4., &["###", "###", "###", "###", "#.#"], on(RED));
        }
        Outfit::Coder => {
            c.rows(x - 5., y - 1., &["..#....#..", ".#......#.", "#...##...#", ".#......#.", "..#....#.."], on(BLUE_LIGHT));
            c.rows(x - 3., y - 6., &["#....#", "#....#", "#....#"], on(WHITE));
        }
        Outfit::Bucket => {
            c.rows(x - 6., y - 3., &["#...#...#", ".#.#.#.#.", "..#...#..", "#...#...#"], on([240, 226, 150]));
        }
        Outfit::Santa => {
            c.rows(x - 1., y - 7., &["###"; 9], on(WHITE));
            c.rows(x - 9., y + 2., &["###################"; 2], on(BLACK));
            c.rows(x - 2., y + 1., &["#####", "#...#", "#...#", "#####"], on(GOLD));
        }
        Outfit::Wizard => {
            for (dx, dy) in [(-5., -3.), (3., 1.), (-3., 4.), (4., -5.)] {
                c.rows(x + dx, y + dy, &[".#.", "###", ".#."], on(GOLD));
            }
        }
        Outfit::Chef => {
            for dy in [-5., -1., 3.] {
                c.rows(x - 3., y + dy, &["##..##"], on(STEEL));
            }
            c.rows(x - 5., y - 8., &["##########", "..######.."], on(RED));
        }
        Outfit::Detective => {
            c.rows(x - 6., y - 8., &["##........##", ".##......##.", "..##....##..", "...##..##..."], on(TAN_DARK));
            c.rows(x - 9., y + 2., &["###################"], on([92, 66, 44]));
        }
        Outfit::Hero => {
            c.rows(x - 5., y - 4., &["##########", "#########.", ".########.", "..######..", "...####...", "....##...."], on(GOLD));
            c.rows(x - 2., y - 3., &["###.", "#..#", "###.", "#..#"], on(RED));
        }
        Outfit::Pirate => {
            for dy in [-6., -2., 2.] {
                c.rows(x - 9., y + dy, &["###################"; 2], on(WHITE));
            }
        }
        Outfit::Builder => {
            for dx in [-7., 5.] {
                c.rows(x + dx, y - 7., &["##"; 13], on([236, 244, 120]));
            }
            c.rows(x - 9., y, &["###################"; 2], on([236, 244, 120]));
        }
        Outfit::Astronaut => {
            c.rows(x - 5., y - 3., &["##########"; 6], on(STEEL));
            c.rows(x - 4., y - 2., &["##"; 2], on(RED));
            c.rows(x - 1., y - 2., &["##"; 2], on(GOLD));
            c.rows(x + 2., y - 2., &["##"; 2], on(BLUE));
            c.rows(x - 4., y + 1., &["########"], on(STEEL_LIGHT));
        }
        Outfit::Royal => {
            c.rows(x - 1., y - 7., &["###"; 12], on(WHITE));
            for dy in [-6., -2., 2.] {
                c.put(x, y + dy, BLACK);
            }
        }
        Outfit::Muffs => scarf(c, x, y, BLUE_LIGHT, BLUE),
        Outfit::Snowman => {
            for dy in [-2., 2.] {
                c.rows(x - 1., y + dy, &["##"; 2], on(BLACK));
            }
            scarf(c, x, y, RED, RED_DARK);
        }
        Outfit::Parka => {
            c.rows(x - 1., y - 7., &["##"; 13], on([140, 100, 26]));
            for dx in [-7., 4.] {
                c.rows(x + dx, y + 1., &["####", "#..#"], on([140, 100, 26]));
            }
        }
        Outfit::Skier => {
            c.rows(x - 9., y - 3., &["###################"; 2], on(WHITE));
            c.rows(x - 9., y - 1., &["###################"], on(ORANGE));
        }
        Outfit::Elf => {
            c.rows(x - 8., y - 8., &["################", "##.###.###.###.#", "#...#...#...#..."], on(RED));
            c.rows(x - 9., y + 2., &["###################"; 2], on(BLACK));
            c.rows(x - 1., y + 2., &["###"; 2], on(GOLD));
        }
        Outfit::Reindeer => {
            c.rows(x - 7., y - 7., &["###############"; 2], on(RED));
            c.rows(x - 1., y - 6., &[".#.", "###", "###", "#.#"], on(GOLD));
        }
        Outfit::Penguin => {
            c.part(|px, py| ellipse(px, py, x, y + 1.5, 6.6, 8.), |px, _| if px > x + 3. { SHADE } else { WHITE });
        }
        Outfit::Trapper => {
            for dy in [-6., -2., 2.] {
                c.rows(x - 8., y + dy, &["#.#.#.#.#.#.#.#."], on([48, 26, 26]));
            }
            for dx in [-6., -1., 4.] {
                c.rows(x + dx, y - 6., &["#", ".", "#", ".", "#", ".", "#", ".", "#"], on([48, 26, 26]));
            }
        }
        Outfit::Party => {
            c.rows(x - 5., y - 7., &["##......##", "####..####", "####..####", "##......##"], on(RED));
            c.rows(x - 1., y - 6., &["##"; 2], on(RED_DARK));
        }
    }
}

fn hat(c: &mut Canvas, outfit: Outfit, x: f32, y: f32, face: f32, frame: u64) {
    let on = |ink: Ink| move |m: char| (m == '#').then_some(ink);
    // The top of the skull.
    let top = y - 12.;
    let shade = |light: Ink, dark: Ink| move |px: f32, _: f32| if px > x + 5. { dark } else { light };
    match outfit {
        Outfit::Classic => {
            for (dx, dy) in [(-8., 1.), (-3., 0.), (2., 0.), (7., 1.)] {
                c.put(x + dx, top + dy - 1., LINE);
                c.put(x + dx + 1., top + dy - 2., LINE);
            }
        }
        Outfit::Beanie => {
            c.part(
                |px, py| ellipse(px, py, x, top + 4., 13., 10.) && py < top + 3.,
                |px, _| if (px as i32) % 3 == 0 { NAVY } else { BLUE },
            );
            c.part(
                |px, py| (px - x).abs() < 14. && (top + 1. ..top + 5.).contains(&py),
                |px, _| if (px as i32) % 3 == 0 { BLUE } else { BLUE_LIGHT },
            );
            c.part(|px, py| ellipse(px, py, x, top - 7.5, 3.2, 3.2), |_, _| WHITE);
        }
        Outfit::Coder => {
            c.part(
                |px, py| {
                    let r = ((px - x) / 17.).powi(2) + ((py - y) / 15.).powi(2);
                    (0.86..1.12).contains(&r) && py < y - 3.
                },
                |_, py| if py < top { [255, 172, 90] } else { ORANGE },
            );
            for side in [-1., 1.] {
                let ex = x + side * 16.;
                c.part(|px, py| (px - ex).abs() < 3. && (py - y).abs() < 5., |px, _| {
                    if px > ex { [204, 104, 24] } else { ORANGE }
                });
            }
        }
        Outfit::Bucket => {
            c.part(|px, py| {
                let half = 9. + (py - top + 6.) * 0.35;
                (top - 6. ..top + 2.).contains(&py) && (px - x).abs() < half
            }, shade(GREEN, GREEN_DARK));
            c.part(|px, py| {
                let half = 13. + (py - top) * 0.9;
                (top + 1. ..top + 5.).contains(&py) && (px - x).abs() < half
            }, shade([106, 164, 104], GREEN));
        }
        Outfit::Santa => {
            let sway = [0., 1.][(frame / 6) as usize % 2];
            c.part(
                |px, py| {
                    let up = (top + 2. - py) / 13.;
                    let bend = up.max(0.).powi(2) * (9. + sway);
                    (0. ..1.).contains(&up) && (px - x - bend).abs() < 12. * (1. - up * 0.8)
                },
                shade(RED, RED_DARK),
            );
            c.part(|px, py| ellipse(px, py, x + 10. + sway, top - 10., 2.8, 2.8), |_, _| WHITE);
            c.part(|px, py| (px - x).abs() < 14.5 && (top + 1. ..top + 5.).contains(&py), |_, _| WHITE);
        }
        Outfit::Wizard => {
            c.part(
                |px, py| {
                    let up = (top + 2. - py) / 18.;
                    (0. ..1.).contains(&up) && (px - x - up * up * 3.).abs() < 10.5 * (1. - up * 0.92)
                },
                shade(PURPLE, PURPLE_DARK),
            );
            c.part(|px, py| ellipse(px, py, x, top + 2.5, 18., 2.4), shade(PURPLE, PURPLE_DARK));
            let twinkle = if (frame / 4) % 3 == 0 { WHITE } else { GOLD };
            c.rows(x - 4., top - 5., &[".#.", "###", ".#."], on(twinkle));
            c.rows(x + 1., top - 10., &["#"], on(GOLD));
        }
        Outfit::Chef => {
            c.part(
                |px, py| {
                    [(-7., -5.), (0., -8.), (7., -5.)]
                        .iter()
                        .any(|(dx, dy)| ellipse(px, py, x + dx, top + dy, 6., 5.5))
                },
                shade(WHITE, SHADE),
            );
            c.part(
                |px, py| (px - x).abs() < 10. && (top - 3. ..top + 3.).contains(&py),
                |px, _| if (px as i32) % 4 == 0 { SHADE } else { WHITE },
            );
        }
        Outfit::Detective => {
            c.part(
                |px, py| ellipse(px, py, x, top + 3., 13., 9.5) && py < top + 3.,
                |px, py| if (px as i32 + py as i32) % 4 == 0 { TAN_DARK } else { TAN },
            );
            c.part(|px, py| ellipse(px, py, x, top + 3., 17.5, 2.2), |_, _| TAN_DARK);
            c.rows(x - 2., top - 7., &["####"], on(TAN_DARK));
        }
        Outfit::Hero => {
            // A mask behind the glasses.
            for px in 0..W {
                for py in 0..H {
                    let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let on_face = ellipse(cx, cy, x, y, 16.4, 12.4);
                    let lens = [-7.5, 7.5].iter().any(|dx| hexagon(cx - face - dx, cy - y + 1.5, 6.6) <= 0.);
                    if on_face && !lens && (y - 7. ..y + 1.).contains(&cy) {
                        c.0[py * W + px] = Some(RED);
                    }
                }
            }
            c.rows(x - 2., top - 3., &["..##", ".##.", "###."], on(LINE));
        }
        Outfit::Ninja => {
            c.rows(x - 14., y - 9., &["############################"; 3], on(RED));
            c.rows(x - 4., y - 9., &["########", "#......#", "########"], on(STEEL_LIGHT));
            let flap = [0., 1., 2., 1.][(frame / 2) as usize % 4];
            let side = if face > x { -1. } else { 1. };
            for (i, dx) in [16., 18., 20., 22.].into_iter().enumerate() {
                let wave = if i % 2 == 0 { flap } else { 2. - flap };
                c.rows(x + side * dx - 1., y - 9. + wave, &["##", "##"], on(RED));
            }
        }
        Outfit::Pirate => {
            c.part(
                |px, py| {
                    let dx = (px - x).abs();
                    let up = 9. - dx * 0.55 + if dx > 11. { (dx - 11.) * 1.1 } else { 0. };
                    dx < 17. && py < top + 4. && py > top + 2. - up
                },
                |_, py| if py > top + 2. { GOLD } else { [40, 40, 54] },
            );
            c.rows(x - 3., top - 5., &[".####.", "#.##.#", "######", ".#..#."], on(WHITE));
        }
        Outfit::Builder => {
            c.part(
                |px, py| ellipse(px, py, x, top + 4., 13.5, 11.) && py < top + 3.,
                |px, _| if (px - x).abs() < 2. { [255, 232, 150] } else if px > x + 7. { [224, 164, 40] } else { GOLD },
            );
            c.part(|px, py| (px - x).abs() < 16. && (top + 2. ..top + 4.5).contains(&py), |_, _| GOLD);
        }
        Outfit::Astronaut => {
            // A glass bowl: only its rim and a glint, so the face stays clear.
            for py in 0..H {
                for px in 0..W {
                    let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let r = ((cx - x) / 21.).powi(2) + ((cy - y + 1.) / 17.5).powi(2);
                    if (0.87..1.).contains(&r) {
                        c.0[py * W + px] = Some(if cx < x { [226, 240, 255] } else { [168, 196, 226] });
                    } else if (1. ..1.1).contains(&r) {
                        c.0[py * W + px] = Some(LINE);
                    }
                }
            }
            c.rows(x - 14., y - 11., &["..##", ".##.", "##..", "#..."], on(WHITE));
        }
        Outfit::Royal => {
            c.part(
                |px, py| {
                    let dx = (px - x).abs();
                    let spike = ((px - x).rem_euclid(7.) - 3.5).abs() * 1.7;
                    dx < 10.5 && py < top + 3. && py > top - 8. + spike
                },
                |px, py| if py > top + 0.5 || px > x + 6. { [226, 160, 40] } else { GOLD },
            );
            for (dx, ink) in [(-7., RED), (0., BLUE), (6., GREEN)] {
                c.rows(x + dx - 1., top, &["##", "##"], on(ink));
            }
        }
        Outfit::Muffs => {
            c.part(
                |px, py| {
                    let r = ((px - x) / 17.).powi(2) + ((py - y) / 14.5).powi(2);
                    (0.9..1.08).contains(&r) && py < y - 3.
                },
                |_, _| WHITE,
            );
            for side in [-1., 1.] {
                let ex = x + side * 16.;
                c.part(|px, py| ellipse(px, py, ex, y - 1., 4.4, 5.4), |px, py| {
                    if (px as i32 * 3 + py as i32 * 5) % 7 == 0 { WHITE } else { [240, 150, 182] }
                });
            }
        }
        Outfit::Parka => {
            // The hood is a ring of fluff around the face.
            for py in 0..H {
                for px in 0..W {
                    let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let wool = ((px * 7 + py * 11) % 5) as f32 * 0.02;
                    let r = ((cx - x) / 16.4).powi(2) + ((cy - y) / 12.4).powi(2) + wool;
                    let ink = if (0.82..1.2).contains(&r) {
                        if (px + py) % 4 == 0 { SHADE } else { WHITE }
                    } else if (1.2..1.62).contains(&r) {
                        if cx > x + 7. { [180, 134, 38] } else { [226, 178, 62] }
                    } else if (1.62..1.76).contains(&r) {
                        LINE
                    } else {
                        continue;
                    };
                    c.0[py * W + px] = Some(ink);
                }
            }
        }
        Outfit::Skier => {
            c.part(
                |px, py| ellipse(px, py, x, top + 4., 14., 10.5) && py < top + 3.,
                |px, _| if (px - x).abs() < 3. { ORANGE } else if px > x + 7. { [26, 132, 148] } else { [44, 182, 190] },
            );
            c.part(
                |px, py| (px - face).abs() < 10. && (top - 1.5..top + 4.).contains(&py),
                |px, py| if px + py * 1.5 < face + top * 1.5 { [255, 214, 130] } else { [236, 110, 90] },
            );
            c.rows(face - 7., top, &[".##", "##."], on(WHITE));
        }
        Outfit::Elf => {
            for side in [-1., 1.] {
                c.part(
                    |px, py| {
                        let out = (px - x) * side - 13.;
                        (0. ..8.).contains(&out) && (py - y + 4. + out * 0.55).abs() < 3.4 - out * 0.42
                    },
                    |_, _| FUR_LIGHT,
                );
            }
            let sway = [0., 1., 0., -1.][(frame / 5) as usize % 4];
            c.part(
                |px, py| {
                    let up = (top + 2. - py) / 13.;
                    let bend = up.max(0.).powi(2) * -(10. + sway);
                    (0. ..1.).contains(&up) && (px - x - bend).abs() < 11.5 * (1. - up * 0.82)
                },
                shade(GREEN, GREEN_DARK),
            );
            c.part(|px, py| ellipse(px, py, x - 11. - sway, top - 9.5, 2.2, 2.2), |_, _| GOLD);
            c.part(
                |px, py| (px - x).abs() < 13.5 && (top + 1. ..top + 4.).contains(&py),
                |px, _| if (px as i32) % 4 < 2 { RED } else { WHITE },
            );
        }
        Outfit::Reindeer => {
            for side in [-1., 1.] {
                let at = |dx: f32, dy: f32| (x + side * dx, top + dy);
                let horn = |px: f32, py: f32| {
                    limb(px, py, at(6., 2.), at(9., -9.), 1.2)
                        || limb(px, py, at(7.5, -3.), at(13., -6.), 1.)
                        || limb(px, py, at(8.5, -7.), at(4.5, -10.), 1.)
                };
                c.part(horn, |_, _| TAN_DARK);
            }
            let shine = if (frame / 5) % 2 == 0 { [255, 120, 110] } else { [255, 206, 190] };
            c.part(|px, py| ellipse(px, py, face, y + 4., 3.6, 2.8), |_, _| RED);
            c.rows(face - 2., y + 2.5, &["##"], on(shine));
        }
        Outfit::Snowman => {
            c.part(
                |px, py| (px - x).abs() < 9. && (top - 10. ..top + 2.).contains(&py),
                |px, py| if py > top - 1.5 { RED } else if px > x + 5. { [30, 30, 42] } else { [52, 52, 68] },
            );
            c.part(|px, py| (px - x).abs() < 14. && (top + 1.5..top + 4.).contains(&py), |_, _| [52, 52, 68]);
            c.rows(x + 3., top - 3., &["#.#", ".#.", "###"], on(GREEN));
            // The carrot points where it goes.
            let way = if face < x { -1. } else { 1. };
            c.part(
                |px, py| {
                    let out = (px - face) * way + 1.;
                    (0. ..10.).contains(&out) && (py - y - 3.6).abs() < 2.4 - out * 0.22
                },
                |px, _| if (px as i32) % 3 == 0 { [214, 104, 24] } else { ORANGE },
            );
        }
        Outfit::Penguin => {
            for py in 0..H {
                for px in 0..W {
                    let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let head = ellipse(cx, cy, x, y, 17.4, 13.4);
                    let ear = [-1., 1.].iter().any(|s| ellipse(cx, cy, x + s * 14.5, y - 6.5, 4.8, 4.8));
                    let open = ellipse(cx, cy, face, y + 2., 14.6, 9.4);
                    if head && !open {
                        c.0[py * W + px] = Some(if cx > x + 9. { [30, 38, 62] } else { [48, 58, 86] });
                    } else if ear && !open {
                        c.0[py * W + px] = None;
                    }
                }
            }
            c.part(|px, py| (px - face).abs() < 4.5 - (py - top - 2.) * 0.9 && (top + 1. ..top + 6.).contains(&py), |_, py| {
                if py < top + 3. { GOLD } else { ORANGE }
            });
            for dx in [-8., 6.] {
                c.rows(face + dx, top + 1., &["##", "##"], on(WHITE));
                c.put(face + dx + 0.5, top + 2., BLACK);
            }
        }
        Outfit::Trapper => {
            let fur = |px: f32, py: f32| if (px as i32 * 5 + py as i32 * 3) % 6 == 0 { SHADE } else { [236, 220, 196] };
            for side in [-1., 1.] {
                c.part(|px, py| limb(px, py, (x + side * 15., y - 7.), (x + side * 15.5, y + 6.), 3.4), fur);
            }
            c.part(|px, py| ellipse(px, py, x, top + 3., 13., 9.) && py < top + 2., shade([136, 92, 62], [104, 68, 46]));
            c.part(|px, py| (px - x).abs() < 15. && (top - 3. ..top + 4.).contains(&py), fur);
            c.rows(x - 2., top - 1., &[".##.", "####", ".##."], on(RED));
        }
        Outfit::Party => {
            c.part(
                |px, py| {
                    let up = (top + 3. - py) / 16.;
                    (0. ..1.).contains(&up) && (px - x - 2.).abs() < 8. * (1. - up * 0.95)
                },
                |px, py| [PINK, WHITE, BLUE_LIGHT][((px + py) / 3.) as usize % 3],
            );
            let fluff = if (frame / 3) % 2 == 0 { GOLD } else { ORANGE };
            c.rows(x, top - 15., &[".##.", "####", "####", ".##."], on(fluff));
        }
    }
}

/// Things around the otter: a laptop, thoughts, sparks.
fn extras(c: &mut Canvas, act: Act, frame: u64) {
    let on = |ink: Ink| move |m: char| (m == '#').then_some(ink);
    match act {
        Act::Type => {
            c.part(
                |x, y| (22. ..42.).contains(&x) && (53. ..61.).contains(&y),
                |x, y| if y < 54. || x < 23. { STEEL_LIGHT } else { STEEL },
            );
            let lit = if (frame / 3) % 2 == 0 { BLUE_LIGHT } else { WHITE };
            c.rows(30., 55., &["..##", "##..", "##..", "..##"], on(lit));
            for x in 19..45 {
                c.put(x as f32, 61., LINE);
            }
            for i in 0..3_u64 {
                let age = (frame + i * 5) % 15;
                if age < 9 {
                    let x = [14., 47., 51.][i as usize];
                    c.rows(x, 50. - age as f32, &["##"], on(if i == 1 { GOLD } else { BLUE_LIGHT }));
                }
            }
        }
        Act::Think => {
            let count = (frame / 4) % 5;
            for i in 0..count.min(3) {
                let (x, y) = [(50., 23.), (53., 18.), (57., 11.)][i as usize];
                let r = [1.2, 1.9, 3.2][i as usize];
                c.part(|px, py| ellipse(px, py, x, y, r, r), |_, _| WHITE);
            }
            if count > 2 {
                c.rows(55., 10., &["#.#.#"], on(BLUE));
            }
        }
        Act::Ask => {
            c.part(|x, y| (50. ..58.).contains(&x) && (6. ..17.).contains(&y), |_, _| GOLD);
            c.rows(53., 8., &["##", "##", "##", "##", "..", "##"], on(LINE));
        }
        Act::Cheer => {
            for i in 0..5_u64 {
                let age = (frame + i * 3) % 12;
                let (x, y) = [(5., 22.), (57., 20.), (9., 11.), (53., 10.), (59., 36.)][i as usize];
                let ink = [GOLD, BLUE_LIGHT, PINK, GOLD, ORANGE][i as usize];
                match age {
                    0 | 1 => c.put(x + 1., y + 1., ink),
                    2..=4 => c.rows(x, y, &[".#.", "###", ".#."], on(ink)),
                    5 => c.rows(x, y, &["#.#", "...", "#.#"], on(ink)),
                    _ => {}
                }
            }
        }
        Act::Oops => {
            let y = 22. + ((frame / 2) % 6) as f32;
            c.rows(51., y, &[".#.", "###", "###", ".#."], on(BLUE_LIGHT));
        }
        Act::Sleep => {
            for i in 0..3_u64 {
                let age = (frame / 2 + i * 5) % 15;
                let (x, y) = (48. + (age / 2) as f32, 22. - age as f32 * 1.2);
                let rows: &[&str] = if age > 7 {
                    &["####", "..#.", ".#..", "####"]
                } else {
                    &["###", ".#.", "###"]
                };
                if age < 13 {
                    c.rows(x, y, rows, on(BLUE_LIGHT));
                }
            }
        }
        Act::Dizzy => {
            for i in 0..3 {
                let turn = (frame as f32 / 12. + i as f32 / 3.) * std::f32::consts::TAU;
                let (x, y) = (MIDDLE + turn.cos() * 17., 15. + turn.sin() * 4.);
                c.rows(x - 1., y - 1., &[".#.", "###", ".#."], on([GOLD, WHITE, ORANGE][i]));
            }
        }
        Act::Catch => snow::flake(c, frame),
        Act::Snowed => {
            // Snow on the head slides off and falls.
            for i in 0..14 {
                let side = i as f32 - 6.5;
                let drop = (frame as f32 - 3. - (i % 4) as f32).max(0.) * 2.4;
                if drop < 44. {
                    let y = 19. + side.abs() * 0.5 + drop;
                    c.rows(MIDDLE + side * 2., y, &["##", "##"], on(if i % 3 == 0 { [206, 224, 246] } else { WHITE }));
                }
            }
        }
        Act::Land if frame < 5 => {
            for side in [-1., 1.] {
                let x = MIDDLE + side * (13. + frame as f32 * 2.5);
                c.rows(x - 1., 59. - (frame / 2) as f32, &["##", "##"], on(SHADE));
            }
        }
        _ => {}
    }
}

/// Side of the picture of an otter that can hang at any angle around its scruff.
const SPAN: usize = 116;

/// Turns the drawing around the scruff, which ends up in the middle.
fn hang(canvas: &Canvas, facing: f32, angle: f32) -> ColorImage {
    let (px, py) = scruff(facing);
    let (sin, cos) = angle.sin_cos();
    let half = SPAN as f32 / 2.;
    let mut pixels = vec![Color32::TRANSPARENT; SPAN * SPAN];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (u, v) = ((i % SPAN) as f32 + 0.5 - half, (i / SPAN) as f32 + 0.5 - half);
        let (x, y) = (px + u * cos - v * sin, py + u * sin + v * cos);
        if x >= 0. && y >= 0. && x < W as f32 && y < H as f32
            && let Some([r, g, b]) = canvas.0[y as usize * W + x as usize]
        {
            *pixel = Color32::from_rgb(r, g, b);
        }
    }
    ColorImage::new([SPAN, SPAN], pixels)
}

fn image(canvas: &Canvas) -> ColorImage {
    let pixels = canvas.0.iter().map(|ink| {
        ink.map_or(Color32::TRANSPARENT, |[r, g, b]| Color32::from_rgb(r, g, b))
    });
    ColorImage::new([W, H], pixels.collect())
}

/// Who comes out, from Settings > Appearance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crew {
    pub on: bool,
    pub count: f32,
    pub outfits: Vec<Outfit>,
    /// Winter clothes and snowballs from December to February and in the winter themes.
    pub season: bool,
}

impl Crew {
    fn winter(&self) -> bool {
        self.season && (theme::winter() || winter::season())
    }

    fn wearing(&self) -> &[Outfit] {
        if self.winter() { &Outfit::WINTER } else { &self.outfits }
    }
}

impl Default for Crew {
    fn default() -> Self {
        Self {
            on: true,
            count: 3.,
            outfits: Outfit::ALL.to_vec(),
            season: true,
        }
    }
}

const LEAP: u64 = 9;
/// Ticks it takes to come out of the ground, and to be gone again.
const RISE: u64 = 26;
const DIG: u64 = 20;

/// An otter that is off the ground because of the user.
#[derive(Clone, Copy, Debug)]
struct Lift {
    held: bool,
    /// Swing around the hand in radians, positive when the feet go right, and its speed.
    angle: f32,
    spin: f32,
    /// Art pixels per second.
    speed: Vec2,
    /// Feet above the ground, in art pixels.
    height: f32,
    /// How much it was shaken. Enough makes it dizzy.
    shaken: f32,
}

impl Lift {
    /// How it hangs when nothing moves: the body sinks below the hand.
    fn rest(facing: f32) -> f32 {
        -0.35 * facing
    }

    /// A pendulum. A hand that speeds up leaves the feet behind.
    fn swing(&mut self, facing: f32, push: f32, seconds: f32) {
        self.spin = (self.spin - push * 0.028).clamp(-15., 15.);
        let steps = (seconds / 0.008).ceil().clamp(1., 12.);
        let dt = seconds.min(0.096) / steps;
        for _ in 0..steps as usize {
            let pull = -70. * (self.angle - Self::rest(facing)).sin() - 1.9 * self.spin;
            self.spin += pull * dt;
            self.angle = (self.angle + self.spin * dt).clamp(-2.4, 2.4);
        }
        self.shaken = (self.shaken + self.spin.abs() * seconds - 1.6 * seconds).max(0.);
    }

    /// Falls until the ground. Returns whether it landed.
    fn fall(&mut self, seconds: f32) -> bool {
        self.speed.y += 900. * seconds;
        self.height -= self.speed.y * seconds;
        self.angle *= (1. - 7. * seconds).max(0.);
        self.height <= 0. && self.speed.y > 0.
    }
}

#[derive(Clone)]
struct Actor {
    outfit: Outfit,
    x: f32,
    facing: f32,
    act: Act,
    since: u64,
    until: u64,
    lift: Option<Lift>,
    /// Where it is going to build a snowman.
    errand: Option<f32>,
    /// The subagent it stands for.
    helper: Option<Helper>,
    leaving: bool,
}

/// A subagent at work. Each one is an otter that comes out of the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Helper {
    pub id: String,
    pub name: String,
}

/// The most helpers that come out at once.
const HELPERS: usize = 7;

/// Lets new helpers out of the ground and sends finished ones back.
fn staff(
    crew: &mut Vec<Actor>,
    helpers: &[Helper],
    outfits: &[Outfit],
    room: usize,
    tick: u64,
    width: f32,
    seed: &mut u64,
) {
    let stands_for = |actor: &Actor, id: &str| actor.helper.as_ref().is_some_and(|helper| helper.id == id);
    for actor in crew.iter_mut().filter(|actor| actor.helper.is_some() && !actor.leaving) {
        if !helpers.iter().any(|helper| stands_for(actor, &helper.id)) {
            actor.leaving = true;
            actor.errand = None;
            if actor.lift.is_none() {
                actor.play(Act::Cheer, tick, 30);
            }
        }
    }
    crew.retain(|actor| !(actor.leaving && actor.act == Act::Dig && tick >= actor.until));
    for helper in helpers {
        if crew.len() >= room.min(HELPERS + 1) {
            break;
        }
        if crew.iter().any(|actor| stands_for(actor, &helper.id)) {
            continue;
        }
        // The emptiest place, and clothes nobody else wears.
        let gap = |x: f32| crew.iter().map(|actor| (actor.x - x).abs()).fold(f32::MAX, f32::min);
        let spots = (1..12).map(|i| width * i as f32 / 12.);
        let x = spots.max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(width / 2.);
        let start = dice(seed) as usize;
        let mut choice = (0..outfits.len()).map(|i| outfits[(start + i) % outfits.len()]);
        let fresh = choice.find(|outfit| crew.iter().all(|actor| actor.outfit != *outfit));
        crew.push(Actor {
            outfit: fresh.unwrap_or(outfits[start % outfits.len()]),
            x: x.clamp(24., (width - 24.).max(24.)),
            facing: if dice(seed) % 2 == 0 { 1. } else { -1. },
            act: Act::Rise,
            since: tick,
            until: tick + RISE,
            lift: None,
            errand: None,
            helper: Some(helper.clone()),
            leaving: false,
        });
    }
}

impl Actor {
    /// How far off the ground a leap is.
    fn air(&self, tick: u64) -> f32 {
        if self.act != Act::Leap {
            return 0.;
        }
        let p = (tick.saturating_sub(self.since) as f32 / LEAP as f32).min(1.);
        (18. * 4. * p * (1. - p)).round()
    }

    fn play(&mut self, act: Act, tick: u64, ticks: u64) {
        (self.act, self.since, self.until) = (act, tick, tick + ticks);
    }
}

/// A snowball in the air, in art pixels along and above the ground.
#[derive(Clone, Copy, Debug)]
struct Ball {
    at: Vec2,
    speed: Vec2,
    from: usize,
    /// Ticks since it burst.
    burst: Option<u64>,
}

/// Lets go of thrown snowballs, moves them and finds out whom they hit.
fn snowballs(crew: &mut [Actor], balls: &mut Vec<Ball>, tick: u64) {
    for (i, me) in crew.iter().enumerate() {
        if me.act == Act::Throw && tick == me.since + 6 && me.lift.is_none() {
            let ahead = |x: f32| (x - me.x) * me.facing;
            let near = crew.iter().map(|other| ahead(other.x)).filter(|d| *d > 16.);
            let far = near.fold(260_f32, f32::min);
            // Just enough speed to come down on the nearest one.
            let time = 12_f32;
            balls.push(Ball {
                at: vec2(me.x + me.facing * 19., 27.),
                speed: vec2(me.facing * (far - 19.) / time, 0.55 * time / 2.),
                from: i,
                burst: None,
            });
        }
    }
    for ball in balls.iter_mut() {
        if let Some(age) = &mut ball.burst {
            *age += 1;
            continue;
        }
        ball.at += ball.speed;
        ball.speed.y -= 0.55;
        let hit = crew.iter_mut().enumerate().find(|(i, other)| {
            *i != ball.from
                && other.lift.is_none()
                && (other.x - ball.at.x).abs() < ball.speed.x.abs().max(9.) * 0.6
                && (0. ..46.).contains(&(ball.at.y - other.air(tick)))
        });
        if let Some((_, other)) = hit {
            other.play(Act::Snowed, tick, 26);
            ball.burst = Some(0);
        } else if ball.at.y <= 0. {
            ball.at.y = 0.;
            ball.burst = Some(0);
        }
    }
    balls.retain(|ball| ball.burst.is_none_or(|age| age < 5));
}

/// A small generator, so the crew does not need a crate for its whims.
fn dice(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed >> 20
}

fn next_act(mood: Mood, first: bool, roll: u64) -> (Act, u64) {
    let length = 14 + roll / 100 % 30;
    let playful = match mood {
        Mood::Calm => 45,
        Mood::Busy if !first => 25,
        _ => 0,
    };
    if roll / 5_000 % 100 < playful {
        let trick = tricks::pick(mood, roll / 500_000);
        return (Act::Trick(trick), trick.ticks());
    }
    match (mood, roll % 100) {
        (Mood::Ask, _) => (Act::Ask, 24),
        (Mood::Oops, _) => (Act::Oops, 24),
        (Mood::Busy, _) if first => (Act::Type, 60),
        (Mood::Busy, 0..=44) => (Act::Run, length),
        (Mood::Busy, 45..=69) => (Act::Leap, LEAP),
        (Mood::Busy, 70..=84) => (Act::Think, 40),
        (_, 0..=29) => (Act::Walk, length + 14),
        (_, 30..=54) => (Act::Run, length),
        (_, 55..=71) => (Act::Leap, LEAP),
        (_, 72..=81) => (Act::Wave, 26),
        _ => (Act::Stand, length + 20),
    }
}

/// Moves everyone by one tick. `width` is the length of the ground in art pixels.
fn advance(crew: &mut [Actor], mood: Mood, tick: u64, width: f32, seed: &mut u64) {
    const EDGE: f32 = 20.;
    for i in 0..crew.len() {
        let others: Vec<(f32, Act)> = crew
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, other)| (other.x, other.act))
            .collect();
        let me = &mut crew[i];
        if me.lift.is_some() {
            continue;
        }
        if tick >= me.until && me.leaving {
            if me.act != Act::Dig {
                me.play(Act::Dig, tick, DIG);
            }
            continue;
        }
        if tick >= me.until {
            // Landing from a leap keeps the run going.
            if me.act == Act::Leap && dice(seed) % 3 > 0 {
                me.play(Act::Run, tick, 12);
            } else {
                let roll = dice(seed);
                // Helpers sit at a laptop more often than not.
                let first = i == 0 || me.helper.is_some() && roll / 11 % 5 < 3;
                let (act, ticks) = next_act(mood, first, roll);
                me.play(act, tick, ticks);
                if roll / 7 % 3 == 0 {
                    me.facing = -me.facing;
                }
            }
        }
        let speed = match me.act {
            Act::Walk => 1.,
            Act::Run => 3.,
            Act::Leap => 4.,
            // Fast at first, then it runs out.
            Act::Slide => (6. - (tick.saturating_sub(me.since)) as f32 * 0.27).max(0.).round(),
            Act::Trick(trick) => trick.speed(tick.saturating_sub(me.since)),
            _ => 0.,
        };
        me.x += speed * me.facing;
        if me.x < EDGE || me.x > width - EDGE {
            me.x = me.x.clamp(EDGE, (width - EDGE).max(EDGE));
            me.facing = -me.facing;
        }
        // Someone in the way is a reason to jump.
        let blocked = others.iter().any(|(x, act)| {
            let ahead = (x - me.x) * me.facing;
            (14. ..26.).contains(&ahead) && !matches!(act, Act::Run | Act::Leap)
        });
        if me.act == Act::Run && blocked {
            me.play(Act::Leap, tick, LEAP);
        }
    }
}

#[derive(Clone)]
struct Stage {
    crew: Vec<Actor>,
    looks: Vec<(TextureHandle, Look)>,
    wanted: Crew,
    tick: u64,
    seed: u64,
    balls: Vec<Ball>,
    man: Option<snow::Snowman>,
    man_look: Option<(TextureHandle, (u32, u64, u64))>,
    snowy: bool,
    mood: Mood,
    active: f64,
    pointer: Option<Pos2>,
    slept: bool,
}

/// Everything a picture depends on.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    outfit: Outfit,
    act: Act,
    frame: u64,
    facing: f32,
    eyes: (i32, i32),
    /// Swing in steps of 6 degrees, and how far the limbs trail. `None` on the ground.
    tilt: Option<(i32, i32)>,
}

const TILT: f32 = std::f32::consts::PI / 30.;

impl Look {
    fn new(actor: &Actor, clock: u64, eyes: (i32, i32)) -> Self {
        Self {
            outfit: actor.outfit,
            act: actor.act,
            frame: clock.saturating_sub(actor.since),
            facing: actor.facing,
            eyes,
            tilt: actor.lift.map(|lift| {
                let trail = (-lift.spin * 0.4).round().clamp(-4., 4.);
                ((lift.angle / TILT).round() as i32, trail as i32)
            }),
        }
    }

    fn picture(self) -> ColorImage {
        let eyes = (self.eyes.0 as f32, self.eyes.1 as f32);
        let sway = self.tilt.map_or(0., |(_, sway)| sway as f32);
        let art = draw_swaying(self.outfit, self.act, self.frame, self.facing, eyes, sway);
        match self.tilt {
            Some((tilt, _)) => hang(&art, self.facing, tilt as f32 * TILT),
            None => image(&art),
        }
    }
}

const NAP: f64 = 75.;

/// One art pixel, in points, so that it covers whole screen pixels.
fn unit(ctx: &Context) -> f32 {
    let scale = ctx.pixels_per_point();
    (scale * 0.85).round().max(1.) / scale
}

/// Lets the crew loose on the line from `left` to `right` at height `y`.
/// With `helpers` it is the main agent alone, plus one otter for each of them.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    left: f32,
    right: f32,
    y: f32,
    mood: Mood,
    wanted: &Crew,
    helpers: Option<&[Helper]>,
) {
    let ctx = ui.ctx().clone();
    let unit = unit(&ctx);
    let scale = ctx.pixels_per_point();
    let width = (right - left) / unit;
    let room = (width / 60.) as usize;
    let count = if helpers.is_some() { 1 } else { wanted.count.round() as usize };
    let count = count.min(wanted.wearing().len()).min(room);
    if !wanted.on || count == 0 {
        return;
    }
    let key = Id::unique(("mascots", id));
    let (now, pointer, touched) = ui.input(|i| {
        (i.time, i.pointer.pos, i.pointer.pressed || !i.events.is_empty())
    });
    let (seconds, down) = ui.input(|i| (i.stable_dt.clamp(0.001, 0.1), i.pointer.down));
    let still = appearance::motion_scale() <= 0.;
    let clock = (now * FPS) as u64;
    let mut stage = ctx.data(|d| d.get_temp::<Option<Stage>>(key)).flatten();
    if stage.as_ref().is_none_or(|stage| stage.wanted != *wanted
            || stage.crew.iter().filter(|actor| actor.helper.is_none()).count() != count
            || stage.snowy != wanted.winter()) {
        let mut seed = chrono::Utc::now().timestamp_millis() as u64 | 1;
        let start = dice(&mut seed) as usize;
        let crew: Vec<Actor> = (0..count)
            .map(|i| Actor {
                outfit: wanted.wearing()[(start + i * 3) % wanted.wearing().len()],
                x: width * (i as f32 + 0.5) / count as f32,
                facing: if dice(&mut seed) % 2 == 0 { 1. } else { -1. },
                act: Act::Wave,
                since: clock,
                until: clock + 14 + i as u64 * 9,
                lift: None,
                errand: None,
                helper: None,
                leaving: false,
            })
            .collect();
        let looks = crew.iter().map(|actor| {
            let look = Look::new(actor, clock, (0, 0));
            (ctx.load_texture("mascot", look.picture(), TextureOptions::NEAREST), look)
        });
        stage = Some(Stage {
            looks: looks.collect(),
            crew,
            wanted: wanted.clone(),
            tick: clock,
            seed,
            balls: Vec::new(),
            man: None,
            man_look: None,
            snowy: wanted.winter(),
            mood,
            active: now,
            pointer,
            slept: false,
        });
    }
    let Some(mut stage) = stage else { return };
    if let Some(helpers) = helpers {
        staff(&mut stage.crew, helpers, wanted.wearing(), room, clock, width, &mut stage.seed);
        // Pictures belong to places. The drawing below refreshes those of everyone who moved up.
        stage.looks.truncate(stage.crew.len());
        for actor in &stage.crew[stage.looks.len()..] {
            let look = Look::new(actor, clock, (0, 0));
            stage.looks.push((ctx.load_texture("mascot", look.picture(), TextureOptions::NEAREST), look));
        }
    }
    let moved = match (pointer, stage.pointer) {
        (Some(now), Some(before)) => (now - before) / unit / seconds,
        _ => Vec2::ZERO,
    };
    if touched || pointer != stage.pointer || mood != Mood::Calm {
        stage.active = now;
        stage.pointer = pointer;
    }
    if stage.mood != mood {
        // Finished work is worth a party. Other news is acted on at once.
        let done = stage.mood == Mood::Busy && mood == Mood::Calm;
        for (i, actor) in stage.crew.iter_mut().enumerate() {
            if actor.lift.is_some() || actor.leaving || actor.act == Act::Rise {
                continue;
            }
            if done {
                actor.play(Act::Cheer, clock, 32 + i as u64 * 4);
            } else {
                actor.until = clock;
            }
        }
        stage.mood = mood;
    }
    let sleepy = mood == Mood::Calm && now - stage.active > NAP;
    if sleepy != stage.slept {
        stage.slept = sleepy;
        for actor in stage.crew.iter_mut().filter(|actor| actor.lift.is_none() && !actor.leaving) {
            let act = if sleepy { Act::Sleep } else { Act::Stand };
            actor.play(act, clock, if sleepy { u64::MAX / 2 } else { 8 });
        }
    }
    if still {
        stage.tick = clock;
    }
    // After a pause the crew carries on from where it was.
    if clock > stage.tick + 24 {
        let gap = clock - stage.tick;
        for actor in &mut stage.crew {
            actor.since += gap;
            actor.until = actor.until.saturating_add(gap);
        }
        stage.tick = clock;
    }
    while stage.tick < clock {
        stage.tick += 1;
        advance(&mut stage.crew, mood, stage.tick, width, &mut stage.seed);
        tricks::together(&mut stage.crew, mood, stage.tick, &mut stage.seed);
        if stage.snowy {
            snow::play(&mut stage.crew, &mut stage.man, mood, stage.tick, width, &mut stage.seed);
        }
        snowballs(&mut stage.crew, &mut stage.balls, stage.tick);
        snow::hit_snowman(&mut stage.man, &mut stage.balls);
    }

    let snap = |v: f32| (v * scale).round() / scale;
    let size = vec2(W as f32, H as f32) * unit;
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let mut lifted = false;
    if let Some(man) = &mut stage.man {
        let foot = pos2(left + man.x * unit, y);
        let corner = foot - vec2(MIDDLE, FLOOR - 1.) * unit;
        let r = Rect::from_min_size(pos2(snap(corner.x), snap(corner.y)), size);
        let target = Rect::from_center_size(foot - vec2(0., 20. * unit), vec2(18., 40.) * unit);
        let resp = ui.interact(target, key.with("snowman"), Sense::click());
        if resp.clicked() {
            man.smash();
        }
        resp.on_hover_cursor(CursorIcon::PointingHand);
        let look = man.key(clock);
        if stage.man_look.as_ref().is_none_or(|(_, shown)| *shown != look) {
            let picture = image(&snow::draw_snowman(look));
            match &mut stage.man_look {
                Some((texture, shown)) => {
                    texture.set(picture, TextureOptions::NEAREST);
                    *shown = look;
                }
                empty => *empty = Some((ctx.load_texture("snowman", picture, TextureOptions::NEAREST), look)),
            }
        }
        if let Some((texture, _)) = &stage.man_look {
            ui.painter().image(texture.id(), r, uv, Color32::WHITE);
        }
    }
    for i in 0..stage.crew.len() {
        let actor = &mut stage.crew[i];
        // From the middle of the feet to the hand, when it hangs straight.
        let (sx, sy) = scruff(actor.facing);
        let hold = vec2(sx - MIDDLE, sy - (FLOOR - 1.)) * unit;
        let air = actor.lift.map_or_else(|| actor.air(clock), |lift| lift.height);
        let foot = pos2(left + actor.x * unit, y - air * unit);
        let target = Rect::from_center_size(foot - vec2(0., 25. * unit), size * vec2(0.55, 0.78));
        let resp = ui.interact(target, key.with(i), Sense::click_and_drag());
        let held = actor.lift.is_some_and(|lift| lift.held);
        if !held && resp.drag_started_by(PointerButton::Primary) {
            let height = air.max(0.);
            actor.lift = Some(Lift {
                held: true,
                angle: actor.lift.map_or(0., |lift| lift.angle),
                spin: 0.,
                speed: Vec2::ZERO,
                height,
                shaken: 0.,
            });
            actor.play(Act::Held, clock, 0);
        } else if resp.clicked() && actor.lift.is_none() && !actor.leaving {
            // A click asks for a trick.
            stage.active = now;
            let trick = tricks::pick(Mood::Calm, dice(&mut stage.seed));
            actor.play(Act::Trick(trick), clock, trick.ticks());
        }
        let facing = actor.facing;
        let mut next = None;
        if let Some(lift) = &mut actor.lift {
            stage.active = now;
            lifted = true;
            if lift.held && down && let Some(hand) = pointer {
                lift.swing(facing, moved.x - lift.speed.x, seconds);
                lift.speed = lift.speed * 0.4 + moved * 0.6;
                let foot = hand - hold;
                actor.x = (foot.x - left) / unit;
                lift.height = (y - foot.y) / unit;
                let act = if lift.spin.abs() > 5.5 { Act::Swung } else { Act::Held };
                next = (actor.act != act).then_some((act, u64::MAX / 2));
            } else if lift.held {
                lift.held = false;
                lift.height = lift.height.max(0.);
                lift.speed = lift.speed.clamp(Vec2::splat(-420.), Vec2::splat(420.));
                next = Some((Act::Fall, u64::MAX / 2));
            } else {
                actor.x += lift.speed.x * seconds;
                if actor.x < 20. || actor.x > width - 20. {
                    // Bounces off the ends of the composer.
                    actor.x = actor.x.clamp(20., (width - 20.).max(20.));
                    lift.speed.x *= -0.5;
                }
                if lift.fall(seconds) {
                    let dizzy = lift.shaken > 9.;
                    actor.lift = None;
                    next = Some(if dizzy { (Act::Dizzy, 40) } else { (Act::Land, 7) });
                }
            }
        }
        if let Some((act, ticks)) = next {
            actor.play(act, clock, ticks);
        }

        let actor = &stage.crew[i];
        let air = actor.lift.map_or_else(|| actor.air(clock), |lift| lift.height);
        let foot = pos2(left + actor.x * unit, y - air * unit);
        let r = if actor.lift.is_some() {
            Rect::from_center_size(foot + hold, Vec2::splat(SPAN as f32 * unit))
        } else {
            Rect::from_min_size(foot - vec2(MIDDLE, FLOOR - 1.) * unit, size)
        };
        let r = Rect::from_min_size(pos2(snap(r.min.x), snap(r.min.y)), r.size());
        let eyes = pointer.filter(|_| actor.lift.is_none()).map_or((0, 0), |p| {
            let d = p - r.center();
            let far = d.length().max(1.);
            let reach = (far / 60.).min(1.);
            ((d.x / far * reach).round() as i32, (d.y / far * reach).round() as i32)
        });
        let look = Look::new(actor, clock, eyes);
        let (texture, shown) = &mut stage.looks[i];
        if *shown != look {
            texture.set(look.picture(), TextureOptions::NEAREST);
            *shown = look;
        }
        if actor.lift.is_some() {
            // In the hand it passes over everything else.
            ctx.layer_painter(LayerId::new(Order::Foreground, key.with("lifted")))
                .image(texture.id(), r, uv, Color32::WHITE);
        } else {
            ui.painter().image(texture.id(), r, uv, Color32::WHITE);
            resp.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(match (&actor.helper, helpers) {
                    (Some(helper), _) => format!("Subagent: {}", helper.name),
                    (None, Some(_)) => "Main agent. Click for a trick, drag to pick up".into(),
                    (None, None) => format!("{}. Click for a trick, drag to pick up", actor.outfit.name()),
                });
        }
    }
    for ball in &stage.balls {
        let center = pos2(left + ball.at.x * unit, y - (ball.at.y + 2.) * unit);
        let dots: &[(f32, f32)] = match ball.burst {
            None => &[(0., 0.), (-1., 0.), (1., 0.), (0., -1.), (0., 1.), (-1., -1.), (1., 1.), (1., -1.), (-1., 1.)],
            Some(_) => &[(-3., -1.), (3., -2.), (0., -4.), (-2., -3.), (2., 0.), (4., 1.), (-4., 1.)],
        };
        let spread = 1. + ball.burst.unwrap_or(0) as f32 * 0.7;
        for back in [true, false] {
            for (dx, dy) in dots {
                let at = center + vec2(*dx, *dy) * spread * unit;
                let side = if back { 3. } else { 1. };
                let r = Rect::from_center_size(pos2(snap(at.x), snap(at.y)), Vec2::splat(side * unit));
                let ink = if back { Color32::from_rgb(120, 150, 192) } else { Color32::WHITE };
                ui.painter().rect_filled(r, 0, ink);
            }
        }
    }
    if lifted {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(key, Some(stage)));
    if !still {
        // Sleeping otters let the app rest too.
        // Behind another window, half as many steps are enough.
        let behind = !ctx.input(|input| input.focused);
        let wait = if sleepy { 0.6 } else if behind { 2. / FPS } else { 1. / FPS };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        crate::horizon::carry(!sleepy);
    }
}

/// An otter for a still picture: 0 is calm, 1 works, 2 has a question.
fn still(mood: usize) -> Canvas {
    match mood {
        1 => draw(Outfit::Coder, Act::Type, 6, 1., (0., 0.)),
        2 => draw(Outfit::Detective, Act::Ask, 4, 1., (0., 0.)),
        _ => draw(Outfit::Beanie, Act::Wave, 4, 1., (0., 0.)),
    }
}

/// The top of an otter as a square.
fn head(art: &Canvas, side: usize) -> image::RgbaImage {
    let solid = |x: usize, y: usize| art.0[y * W + x].is_some();
    let rows: Vec<usize> = (0..H).filter(|y| (0..W).filter(|x| solid(*x, *y)).count() > 8).collect();
    let top = rows.first().copied().unwrap_or(0).min(H - side);
    let columns: Vec<usize> = (0..W).filter(|x| (top..top + side / 2).any(|y| solid(*x, y))).collect();
    let middle = (columns.first().copied().unwrap_or(0) + columns.last().copied().unwrap_or(W)) / 2;
    let left = middle.saturating_sub(side / 2).min(W - side);
    image::RgbaImage::from_fn(side as u32, side as u32, |x, y| {
        match art.0[(top + y as usize) * W + left + x as usize] {
            Some([r, g, b]) => image::Rgba([r, g, b, 255]),
            None => image::Rgba([0; 4]),
        }
    })
}

/// The head of an otter for the tray, 32 by 32: 0 is calm, 1 works, 2 has a question.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn badge(mood: usize, frame: usize) -> image::RgbaImage {
    const SIDE: usize = 32;
    let art = match mood {
        1 => draw(Outfit::Coder, Act::Type, 1 + frame as u64 % 2, 1., (0., 0.)),
        2 => draw(Outfit::Classic, Act::Stand, 4 + frame as u64, 1., (0., 0.)),
        _ => draw(Outfit::Beanie, Act::Stand, 5, 1., (0., 0.)),
    };
    let mut image = head(&art, SIDE);
    let mark = match mood {
        1 => Some([84, 160, 255]),
        2 if frame % 2 == 0 => Some([255, 176, 32]),
        2 => Some([255, 214, 120]),
        _ => None,
    };
    if let Some([r, g, b]) = mark {
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let away = (x as f32 - 25.5).hypot(y as f32 - 25.5);
            if away < 4.6 {
                *pixel = image::Rgba([r, g, b, 255]);
            } else if away < 6.2 {
                *pixel = image::Rgba([16, 18, 24, 255]);
            }
        }
    }
    image
}

/// The still as an image with square pixels, on Revin's blue.
pub fn portrait(mood: usize, scale: u32) -> image::RgbaImage {
    let art = still(mood);
    image::RgbaImage::from_fn(W as u32 * scale, H as u32 * scale, |x, y| {
        let ink = art.0[(y / scale) as usize * W + (x / scale) as usize];
        let [r, g, b] = ink.unwrap_or([74, 108, 214]);
        image::Rgba([r, g, b, 255])
    })
}

pub fn stamp(ui: &Ui, r: Rect, mood: usize) {
    let id = Id::unique(("mascot_stamp", mood));
    let ctx = ui.ctx();
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        ctx.load_texture("mascot_stamp", image(&still(mood)), TextureOptions::NEAREST)
    });
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    ui.painter().image(texture.id(), r.shrink(2.), uv, Color32::WHITE);
    ctx.data_mut(|d| d.insert_temp(id, texture));
}

/// An otter's head in an outfit on a colored disc.
pub fn face(ui: &Ui, outfit: usize, color: Color32, center: Pos2, radius: f32) {
    let outfit = Outfit::ALL[outfit % Outfit::ALL.len()];
    let id = Id::unique(("mascot_face", outfit.name()));
    let ctx = ui.ctx();
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let art = head(&draw(outfit, Act::Stand, 5, 1., (0., 0.)), 34);
        let size = [art.width() as usize, art.height() as usize];
        ctx.load_texture("mascot_face", ColorImage::from_rgba_unmultiplied(size, &art), TextureOptions::NEAREST)
    });
    ui.painter().circle_filled(center, radius, color.gamma_multiply(0.3));
    ui.painter().circle_stroke(center, radius, Stroke::new(1.2, color.gamma_multiply(0.7)));
    let place = Rect::from_center_size(center, Vec2::splat(radius * 1.62));
    ui.painter().image(texture.id(), place, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    ctx.data_mut(|d| d.insert_temp(id, texture));
}

/// How much room the crew needs above the ground, in points.
pub fn height(ctx: &Context) -> f32 {
    58. * unit(ctx)
}

/// The outfits to pick from.
pub fn wardrobe(ui: &mut Ui, crew: &mut Crew) {
    let ctx = ui.ctx().clone();
    let art = vec2(W as f32, H as f32) * unit(&ctx);
    let tile = vec2(art.x.max(74.) + 8., art.y + 28.);
    let columns = ((ui.available_width() + 6.) / (tile.x + 6.)).max(1.) as usize;
    let now = ui.input(|i| i.time);
    for row in Outfit::ALL.chunks(columns) {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), tile.y), Sense::hover());
        for (i, outfit) in row.iter().enumerate() {
            let r = Rect::from_min_size(line.min + vec2(i as f32 * (tile.x + 6.), 0.), tile);
            let on = crew.outfits.contains(outfit);
            let resp = hit(ui, r, outfit.name());
            let ink = if on { theme::primary() } else { theme::border() };
            if on {
                ui.painter().rect_filled(r, 8, theme::primary().gamma_multiply(0.1));
            }
            ui.painter().rect_stroke(r, 8, Stroke::new(1., ink), StrokeKind::Inside);
            let hover = resp.contains_pointer();
            let frame = if hover { (now * FPS) as u64 % 48 } else { 3 };
            let act = if hover { Act::Wave } else { Act::Stand };
            let id = Id::unique(("wardrobe", outfit.name()));
            type Slot = (TextureHandle, (Act, u64));
            let mut slot = ctx.data(|d| d.get_temp::<Slot>(id)).unwrap_or_else(|| {
                let first = image(&draw(*outfit, act, frame, 1., (0., 0.)));
                (ctx.load_texture("outfit", first, TextureOptions::NEAREST), (act, frame))
            });
            if slot.1 != (act, frame) {
                slot.0.set(image(&draw(*outfit, act, frame, 1., (0., 0.))), TextureOptions::NEAREST);
                slot.1 = (act, frame);
            }
            let place = Rect::from_min_size(pos2(r.center().x - art.x / 2., r.top() + 4.), art);
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
            let tint = Color32::WHITE.gamma_multiply(if on || hover { 1. } else { 0.45 });
            ui.painter().image(slot.0.id(), place, uv, tint);
            let at = pos2(r.center().x, r.bottom() - 13.);
            let font = FontId::proportional(12.);
            let ink = if on { theme::fg() } else { theme::sub() };
            ui.painter().text(at, Align2::CENTER_CENTER, outfit.name(), font, ink);
            ctx.data_mut(|d| d.insert_temp(id, slot));
            if hover {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(1. / FPS));
            }
            if resp.clicked() {
                if on {
                    crew.outfits.retain(|worn| worn != outfit);
                } else {
                    crew.outfits.push(*outfit);
                }
            }
        }
        ui.add_space(6.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTS: [Act; 21] = [
        Act::Stand,
        Act::Walk,
        Act::Run,
        Act::Leap,
        Act::Wave,
        Act::Type,
        Act::Think,
        Act::Ask,
        Act::Cheer,
        Act::Oops,
        Act::Sleep,
        Act::Held,
        Act::Swung,
        Act::Fall,
        Act::Land,
        Act::Dizzy,
        Act::Throw,
        Act::Snowed,
        Act::Build,
        Act::Slide,
        Act::Catch,
    ];

    #[test]
    fn every_outfit_is_its_own_and_every_act_moves() {
        let looks: Vec<_> = Outfit::ALL
            .iter()
            .map(|outfit| draw(*outfit, Act::Stand, 3, 1., (0., 0.)).0)
            .collect();
        for (i, look) in looks.iter().enumerate() {
            assert!(looks[..i].iter().all(|other| other != look), "{:?}", Outfit::ALL[i]);
        }
        for act in ACTS {
            let frames: Vec<_> = (0..24).map(|f| draw(Outfit::Hero, act, f, 1., (0., 0.)).0).collect();
            assert!(frames.iter().any(|frame| *frame != frames[0]), "{act:?} stands still");
            for frame in frames {
                let filled = frame.iter().flatten().count();
                assert!((1000..3200).contains(&filled), "{act:?} {filled}");
            }
        }
        for trick in Trick::ALONE.into_iter().chain([Trick::Dance, Trick::HighFive]) {
            for facing in [-1., 1.] {
                let frame = |f| draw(Outfit::Hero, Act::Trick(trick), f, facing, (0., 0.)).0;
                let frames: Vec<_> = (0..trick.ticks()).step_by(7).map(frame).collect();
                assert!(frames.iter().any(|frame| *frame != frames[0]), "{trick:?} stands still");
                for frame in frames {
                    let filled = frame.iter().flatten().count();
                    assert!((700..3600).contains(&filled), "{trick:?} {filled}");
                }
            }
        }
        // It faces the way it runs.
        let run = |facing| draw(Outfit::Classic, Act::Run, 0, facing, (0., 0.)).0;
        assert_ne!(run(1.), run(-1.));
    }

    #[test]
    fn the_crew_stays_on_the_composer_and_jumps_over_each_other() {
        let actor = |x, act| Actor {
            outfit: Outfit::Classic,
            x,
            facing: 1.,
            act,
            since: 0,
            until: 1000,
            lift: None,
            errand: None,
            helper: None,
            leaving: false,
        };
        let mut seed = 7;
        let mut crew = [actor(60., Act::Run), actor(100., Act::Stand)];
        let mut leapt = false;
        for tick in 1..30 {
            advance(&mut crew, Mood::Calm, tick, 400., &mut seed);
            leapt |= crew[0].act == Act::Leap && crew[0].air(tick + 4) > 10.;
        }
        assert!(leapt);
        let mut crew = [actor(60., Act::Run), actor(200., Act::Walk), actor(300., Act::Stand)];
        let mut acts = Vec::new();
        for tick in 1000..6000 {
            advance(&mut crew, Mood::Calm, tick, 400., &mut seed);
            for me in &crew {
                assert!((20. ..=380.).contains(&me.x), "{}", me.x);
                if !acts.contains(&me.act) {
                    acts.push(me.act);
                }
            }
        }
        assert!(acts.len() >= 5, "{acts:?}");
        advance(&mut crew, Mood::Busy, 9000, 400., &mut seed);
        assert_eq!(crew[0].act, Act::Type);
    }

    #[test]
    fn a_helper_comes_out_of_the_ground_and_goes_back() {
        let helper = |id: &str| Helper { id: id.into(), name: id.into() };
        let both = [helper("a"), helper("b")];
        let mut seed = 9;
        let mut crew = Vec::new();
        staff(&mut crew, &both, &Outfit::ALL, 9, 0, 500., &mut seed);
        assert!(crew.len() == 2 && crew.iter().all(|actor| actor.act == Act::Rise));
        assert!((crew[0].x - crew[1].x).abs() > 100. && crew[0].outfit != crew[1].outfit);
        for tick in 1..200 {
            advance(&mut crew, Mood::Busy, tick, 500., &mut seed);
            let running = if tick < 60 { &both[..] } else { &both[1..] };
            staff(&mut crew, running, &Outfit::ALL, 9, tick, 500., &mut seed);
        }
        assert_eq!(crew.len(), 1);
        assert_eq!(crew[0].helper, Some(helper("b")));
        // No more come out than there is room for.
        let many: Vec<_> = (0..30).map(|i| helper(&i.to_string())).collect();
        staff(&mut crew, &many, &Outfit::ALL, 5, 200, 300., &mut seed);
        assert_eq!(crew.iter().filter(|actor| !actor.leaving).count(), 4);
        // Little of it shows at first, and all of it at the end.
        let shown = |act, frame| {
            let art = draw(Outfit::Classic, act, frame, 1., (0., 0.));
            art.0.iter().flatten().filter(|ink| **ink == FUR).count()
        };
        assert!(shown(Act::Rise, 2) < 30 && shown(Act::Rise, RISE) > 200 && shown(Act::Dig, DIG) < 30);
    }

    #[test]
    fn a_snowball_hits_the_one_it_was_thrown_at() {
        for (from, to) in [(60., 100.), (300., 120.), (60., 290.)] {
            let actor = |x: f32, act| Actor {
                outfit: Outfit::Elf,
                x,
                facing: if to > from { 1. } else { -1. },
                act,
                since: 0,
                until: 1000,
                lift: None,
                errand: None,
                helper: None,
                leaving: false,
            };
            let mut crew = [actor(from, Act::Throw), actor(to, Act::Stand)];
            let mut balls = Vec::new();
            for tick in 1..40 {
                snowballs(&mut crew, &mut balls, tick);
            }
            assert_eq!(crew[1].act, Act::Snowed, "{from} to {to}");
            assert!(balls.is_empty());
            assert_eq!(crew[0].act, Act::Throw);
        }
    }

    #[test]
    fn a_held_otter_swings_and_a_dropped_one_lands() {
        let mut lift = Lift {
            held: true,
            angle: 0.,
            spin: 0.,
            speed: Vec2::ZERO,
            height: 80.,
            shaken: 0.,
        };
        // A jerk to the right leaves the feet on the left.
        lift.swing(1., 300., 1. / 60.);
        assert!(lift.angle < 0. && lift.spin < -4., "{lift:?}");
        for _ in 0..400 {
            lift.swing(1., 0., 1. / 60.);
        }
        assert!((lift.angle - Lift::rest(1.)).abs() < 0.02 && lift.shaken == 0., "{lift:?}");
        for i in 0..180 {
            lift.swing(1., if i / 12 % 2 == 0 { 160. } else { -160. }, 1. / 60.);
        }
        assert!(lift.shaken > 9., "{lift:?}");
        let frames = (1..300).find(|_| lift.fall(1. / 60.));
        assert!(frames.is_some_and(|frames| (15..60).contains(&frames)), "{frames:?}");
        // The hand stays on the clothes at every angle.
        let art = draw(Outfit::Santa, Act::Held, 0, 1., (0., 0.));
        for angle in [-2., -0.35, 0., 1.2] {
            let turned = hang(&art, 1., angle);
            let middle = SPAN / 2;
            let near = (middle - 3..middle + 3)
                .flat_map(|y| (middle - 3..middle + 3).map(move |x| y * SPAN + x))
                .filter(|at| turned.pixels()[*at] != Color32::TRANSPARENT);
            assert!(near.count() > 4, "{angle}");
        }
    }

    /// `MASCOT_OUT=folder` writes a sheet of all outfits and strips of all acts.
    #[test]
    #[ignore = "writes preview images"]
    fn preview() {
        let out = PathBuf::from(std::env::var_os("MASCOT_OUT").unwrap());
        let strip = |name: &str, frames: Vec<Canvas>| {
            let mut strip = image::RgbaImage::new((W * frames.len()) as u32, H as u32);
            for (f, canvas) in frames.into_iter().enumerate() {
                for (i, ink) in canvas.0.into_iter().enumerate() {
                    if let Some([r, g, b]) = ink {
                        let (x, y) = (f * W + i % W, i / W);
                        strip.put_pixel(x as u32, y as u32, image::Rgba([r, g, b, 255]));
                    }
                }
            }
            strip.save(out.join(format!("{name}.png"))).unwrap();
        };
        for outfit in Outfit::ALL {
            let mut all = vec![draw(outfit, Act::Stand, 3, 1., (0., 0.))];
            all.extend((0..4).map(|f| draw(outfit, Act::Run, f, 1., (0., 0.))));
            all.push(draw(outfit, Act::Leap, 3, -1., (0., 0.)));
            all.extend((0..8).map(|f| draw(outfit, Act::Cheer, f, 1., (0., 0.))));
            strip(outfit.name(), all);
        }
        let mut sheet = image::RgbaImage::new((SPAN * 8) as u32, (SPAN * 2) as u32);
        for i in 0..16 {
            let outfit = Outfit::ALL[(i * 4 + 4) % 23];
            let act = if i % 8 > 4 { Act::Swung } else { Act::Held };
            let angle = [-0.35, -0.1, 0.4, -0.8, 0.2, 1.1, -1.4, 0.7][i % 8];
            let facing = if i < 8 { 1. } else { -1. };
            let art = draw_swaying(outfit, act, i as u64, facing, (0., 0.), -angle * 3.);
            for (at, pixel) in hang(&art, facing, angle * facing).pixels().iter().enumerate() {
                let (x, y) = (i % 8 * SPAN + at % SPAN, i / 8 * SPAN + at / SPAN);
                sheet.put_pixel(x as u32, y as u32, image::Rgba(pixel.to_array()));
            }
        }
        sheet.save(out.join("hanging.png")).unwrap();
        for (mood, frame) in (0..3).flat_map(|mood| (0..4).map(move |frame| (mood, frame))) {
            badge(mood, frame).save(out.join(format!("badge{mood}{frame}.png"))).unwrap();
        }
        for trick in Trick::ALONE.into_iter().chain([Trick::Dance, Trick::HighFive]) {
            let frame = |i: u64| draw(Outfit::Classic, Act::Trick(trick), i * trick.ticks() / 12 + i % 2, 1., (0., 0.));
            strip(&format!("trick {trick:?}"), (0..12).map(frame).collect());
        }
        let rise = |i: u64| draw(Outfit::Classic, Act::Rise, i * 2 + 2, 1., (0., 0.));
        strip("trick ground", (0..12).map(rise).collect());
        for act in ACTS {
            strip(&format!("{act:?}"), (0..16).map(|f| draw(Outfit::Classic, act, f, 1., (0., 0.))).collect());
        }
    }
}
