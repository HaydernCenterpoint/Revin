//! Games and hobbies of the otters. The ideas for many of them come from Clawd 400 by khiqwq
//! (github.com/khiqwq/clawd-400). Everything here is drawn anew for the otters.
use super::*;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Trick {
    Juggle,
    Guitar,
    Headphones,
    Bubbles,
    Fishing,
    Weights,
    JumpRope,
    Hula,
    Pizza,
    Boba,
    Popcorn,
    Yoyo,
    Kite,
    Read,
    Paint,
    Magic,
    Duck,
    Bug,
    Coffee,
    Pogo,
    Drums,
    Sweep,
    Rain,
    Butterfly,
    Balloon,
    Cartwheel,
    Headspin,
    Meditate,
    Sneeze,
    Plant,
    Skate,
    Unicycle,
    Banana,
    Gamepad,
    Rocket,
    Selfie,
    /// Everyone together.
    Dance,
    /// Two that meet.
    HighFive,
}

use Trick::*;

impl Trick {
    /// What one otter does alone.
    pub const ALONE: [Self; 36] = [
        Juggle, Guitar, Headphones, Bubbles, Fishing, Weights, JumpRope, Hula, Pizza, Boba, Popcorn, Yoyo, Kite,
        Read, Paint, Magic, Duck, Bug, Coffee, Pogo, Drums, Sweep, Rain, Butterfly, Balloon, Cartwheel, Headspin,
        Meditate, Sneeze, Plant, Skate, Unicycle, Banana, Gamepad, Rocket, Selfie,
    ];
    /// What passes for work.
    const WORK: [Self; 7] = [Read, Duck, Bug, Coffee, Sweep, Paint, Headphones];

    pub fn ticks(self) -> u64 {
        match self {
            Sneeze => 26,
            HighFive => 18,
            Banana => 34,
            Selfie => 36,
            Bug | Cartwheel => 40,
            Dance | Popcorn | Skate | Unicycle | Rocket | Balloon => 60,
            Fishing | Plant | Read | Paint | Guitar | Meditate => 96,
            _ => 72,
        }
    }

    /// Art pixels along the ground in one tick.
    pub fn speed(self, frame: u64) -> f32 {
        match self {
            Skate => 4.,
            Unicycle => 2.,
            Cartwheel => 3.,
            Banana if frame < 14 => (5. - frame as f32 * 0.35).max(0.).round(),
            _ => 0.,
        }
    }
}

pub(super) fn pick(mood: Mood, roll: u64) -> Trick {
    let from: &[Trick] = if mood == Mood::Busy { &Trick::WORK } else { &Trick::ALONE };
    from[roll as usize % from.len()]
}

fn free(actor: &Actor) -> bool {
    matches!(actor.act, Act::Stand | Act::Walk | Act::Run | Act::Wave)
        && actor.lift.is_none()
        && actor.errand.is_none()
        && !actor.leaving
}

/// Things they do with each other.
pub(super) fn together(crew: &mut [Actor], mood: Mood, tick: u64, seed: &mut u64) {
    if mood != Mood::Calm || crew.len() < 2 {
        return;
    }
    if dice(seed) % 60 == 0 && crew.iter().all(free) {
        crew.iter_mut().for_each(|actor| actor.play(Act::Trick(Dance), tick, Dance.ticks()));
        return;
    }
    for i in 0..crew.len() {
        for j in 0..crew.len() {
            let apart = crew[j].x - crew[i].x;
            if (28. ..37.).contains(&apart) && free(&crew[i]) && free(&crew[j]) && dice(seed) % 20 == 0 {
                (crew[i].facing, crew[j].facing) = (1., -1.);
                crew[i].play(Act::Trick(HighFive), tick, HighFive.ticks());
                crew[j].play(Act::Trick(HighFive), tick, HighFive.ticks());
            }
        }
    }
}

fn step(frame: u64, every: u64, values: &[f32]) -> f32 {
    values[(frame / every) as usize % values.len()]
}

fn wave(frame: u64, period: f32) -> f32 {
    (frame as f32 / period * TAU).sin()
}

/// The height of a hop: down on the ground at the ends of each period.
fn hop(frame: u64, period: u64, height: f32) -> f32 {
    let t = (frame % period) as f32 / period as f32;
    (height * 4. * t * (1. - t)).round()
}

pub(super) fn pose(trick: Trick, frame: u64, facing: f32, pose: &mut Pose) {
    let s = |every: u64, values: &[f32]| step(frame, every, values);
    let near = usize::from(facing > 0.);
    let far = 1 - near;
    match trick {
        Juggle => {
            pose.arms = [(-14., 45. + s(3, &[0., -3.])), (14., 45. + s(3, &[-3., 0.]))];
            pose.look = (s(3, &[-1., 0., 1., 0.]), -1.);
            pose.mouth = 1;
        }
        Guitar => {
            pose.arms = [(-4., 51. + s(1, &[0., 2., 3., 1.])), (15., 44. + s(6, &[0., 1., 2.]))];
            pose.head = (s(4, &[-1., 0., 1., 0.]), s(2, &[0., 1.]));
            pose.eyes = if frame % 40 < 26 { Eyes::Joy } else { Eyes::Open };
            pose.mouth = usize::from(frame % 24 < 12);
            pose.feet[1].1 -= s(2, &[0., 2.]);
        }
        Headphones => {
            pose.head = (s(3, &[-2., -1., 1., 2., 1., -1.]), s(3, &[0., 1.]));
            pose.eyes = Eyes::Shut;
            pose.feet[near].1 -= s(3, &[0., 2.]);
            pose.arms = [(-11., 49. + s(3, &[0., 1.])), (11., 49. + s(3, &[1., 0.]))];
        }
        Bubbles => {
            let blowing = frame % 24 < 12;
            pose.arms[near] = (facing * 17., 40.);
            pose.look = (facing, if blowing { 0. } else { -1. });
            pose.mouth = if blowing { 2 } else { 0 };
            pose.head = (facing, 0.);
        }
        Fishing => {
            let bite = (54..74).contains(&frame);
            let caught = frame >= 74;
            pose.arms = [(facing * 9., 49.), (facing * 13., if bite { 43. + s(1, &[0., 2.]) } else { 47. })];
            pose.look = (facing, if caught { -1. } else { 1. });
            pose.head = (if bite { -facing * 2. } else { facing }, 0.);
            if caught {
                pose.eyes = Eyes::Joy;
            }
            pose.mouth = if bite { 3 } else { usize::from(caught) };
        }
        Weights => {
            let y = s(3, &[47., 46., 40., 30., 22., 20., 20., 22., 30., 40.]);
            pose.arms = [(-15., y), (15., y)];
            pose.body = if y > 40. { 1. } else { 0. };
            pose.eyes = if y > 25. { Eyes::Shut } else { Eyes::Open };
            pose.mouth = if y > 25. { 3 } else { 1 };
        }
        JumpRope => {
            pose.body = -hop(frame, 8, 7.);
            let feet = 60. + pose.body;
            pose.feet = [(-4.5, feet), (4.5, feet)];
            pose.arms = [(-15., 48.), (15., 48.)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        Hula => {
            let sway = wave(frame, 10.) * 2.5;
            pose.head = (-sway.round(), 0.);
            pose.arms = [(-17., 40.), (17., 40.)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        Pizza | Boba | Coffee => {
            let sip = frame % 24 < 12;
            let y = if sip { 46. } else { 51. };
            pose.arms = [(-6., y), (6., y)];
            pose.eyes = if sip { Eyes::Shut } else { Eyes::Joy };
            pose.mouth = match trick {
                Pizza if sip => s(2, &[1., 2.]) as usize,
                _ if sip => 2,
                _ => 0,
            };
            pose.head = (0., if sip { 1. } else { 0. });
        }
        Popcorn => {
            let (tossed, flying) = (frame % 20 < 5, frame % 20 < 14);
            pose.arms = [(-7., 51.), if tossed { (14., 40.) } else { (7., 51.) }];
            pose.look = (0., if flying { -1. } else { 0. });
            pose.mouth = usize::from(frame % 20 < 15);
            pose.head = (0., if flying { -1. } else { 1. });
        }
        Yoyo => {
            pose.arms[near] = (facing * 17., 38. + s(3, &[0., 2., 1., 0.]));
            pose.look = (facing, 1.);
        }
        Kite => {
            pose.arms[near] = (facing * 14., 38. + s(5, &[0., 1., 2., 1.]));
            pose.look = (facing, -1.);
            pose.head = (facing, -1.);
            pose.mouth = 1;
        }
        Read => {
            pose.arms = [(-10., 50.), (10., 50.)];
            pose.look = (s(4, &[-1., 0., 1.]), 1.);
            pose.head = (0., 1.);
            if (64..74).contains(&frame) {
                pose.eyes = Eyes::Joy;
                pose.mouth = 1;
            }
        }
        Paint => {
            pose.arms[near] = (facing * 16., 42. + s(3, &[0., 3., 5., 2.]));
            pose.look = (facing, 0.);
            pose.mouth = if frame > 80 { 1 } else { 2 };
        }
        Magic => {
            let casting = frame % 36 < 16;
            let shown = frame % 36 > 18;
            pose.arms[near] = if casting { (facing * 15., 42.) } else { (facing * 12., 46.) };
            pose.arms[far] = (-facing * 13., if shown { 40. } else { 50. });
            pose.look = (facing, 1.);
            pose.head = (facing, 0.);
            pose.eyes = if shown { Eyes::Joy } else { Eyes::Open };
            pose.mouth = usize::from(shown);
        }
        Duck => {
            pose.arms[near] = (facing * (13. + s(3, &[0., 2.])), 44.);
            pose.look = (facing, 1.);
            pose.head = (facing * 2., s(3, &[0., 1.]));
            pose.mouth = s(2, &[1., 0., 1., 2.]) as usize;
        }
        Bug => {
            pose.look = (facing, 1.);
            if (14..24).contains(&frame) {
                let up = (18. - ((frame - 14) as f32 - 4.).abs() * 3.).clamp(0., 12.);
                pose.body = -up;
                pose.feet = [(-5., 60. - up), (5., 60. - up)];
                pose.arms = [(-16., 38.), (16., 38.)];
                pose.mouth = 1;
            } else if frame >= 24 {
                pose.eyes = Eyes::Joy;
                pose.mouth = 1;
                pose.arms = [(-15., 41.), (15., 41.)];
            } else {
                pose.eyes = Eyes::Worried;
            }
        }
        Pogo => {
            pose.body = -2. - hop(frame, 9, 11.);
            pose.feet = [(-3., 58. + pose.body), (3., 58. + pose.body)];
            pose.arms = [(-7., 47.), (7., 47.)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        Drums => {
            pose.arms = [(-12., s(2, &[41., 47.])), (12., s(2, &[47., 41.]))];
            pose.head = (s(4, &[-1., 1.]), s(2, &[0., 1.]));
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        Sweep => {
            let reach = s(3, &[0., 2., 4., 2.]);
            pose.arms = [(facing * (7. + reach), 45.), (facing * (9. + reach), 51.)];
            pose.look = (facing, 1.);
            pose.head = (facing, 0.);
        }
        Rain => {
            pose.arms[near] = (facing * 15., 42.);
            pose.look = (s(18, &[-1., 1.]), -1.);
            pose.feet[far].1 -= s(3, &[0., 3., 0., 0.]);
            pose.mouth = usize::from(frame % 36 < 18);
        }
        Butterfly => {
            let at = butterfly(frame);
            pose.look = (((at.0 - MIDDLE) / 12.).clamp(-1., 1.), ((at.1 - 28.) / 10.).clamp(-1., 1.));
            if frame > 48 {
                pose.mouth = 2;
            } else {
                pose.mouth = 1;
                pose.arms = [(-14., 42. + s(3, &[0., 2.])), (14., 42. + s(3, &[2., 0.]))];
            }
        }
        Balloon => {
            pose.look = (0., 0.);
            pose.arms = [(-4., 45.), (4., 45.)];
            pose.mouth = 2;
            pose.head = (0., s(4, &[0., 0., 1., 1.]));
            if frame >= 44 {
                pose.eyes = if frame < 50 { Eyes::Shut } else { Eyes::Worried };
                pose.arms = [(-15., 42.), (15., 42.)];
                pose.mouth = 1;
            }
        }
        Cartwheel | Headspin => {
            pose.arms = [(-16., 38.), (16., 38.)];
            pose.feet = [(-9., 60.), (9., 60.)];
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        Meditate => {
            pose.body = -5. + s(8, &[0., -1., -2., -1.]);
            pose.feet = [(3., 58. + pose.body), (-3., 58. + pose.body)];
            pose.arms = [(-12., 51.), (12., 51.)];
            pose.eyes = Eyes::Shut;
            pose.head = (0., 0.);
        }
        Sneeze => {
            if frame < 14 {
                pose.head = (0., -(frame as f32 / 5.).floor());
                pose.eyes = Eyes::Shut;
                pose.mouth = 1;
                pose.arms[near] = (facing * 6., 45.);
            } else {
                pose.head = (facing * 3., 3.);
                pose.eyes = if frame < 20 { Eyes::Shut } else { Eyes::Worried };
                pose.mouth = 3;
            }
        }
        Plant => {
            pose.arms[near] = (facing * 14., if frame < 60 { 45. } else { 41. });
            pose.look = (facing, 1.);
            if frame >= 72 {
                pose.eyes = Eyes::Joy;
                pose.mouth = 1;
            }
        }
        Skate => {
            let jump = if (24..36).contains(&frame) { hop(frame - 24, 12, 10.) } else { 0. };
            pose.turn = facing;
            pose.body = -4. - jump;
            pose.feet = [(-7., 55.5 - jump), (7., 55.5 - jump)];
            pose.arms = [(-15., 42.), (15., 42.)];
            if jump > 0. {
                pose.eyes = Eyes::Joy;
            }
            pose.mouth = 1;
            pose.cape = 7.;
            pose.tail = 6.;
        }
        Unicycle => {
            let a = frame as f32 / 8. * TAU;
            let lean = wave(frame, 9.);
            pose.body = -9.;
            pose.feet = [(a.cos() * 3., 55. + a.sin() * 2.), (-a.cos() * 3., 55. - a.sin() * 2.)];
            pose.arms = [(-18., 42. + lean * 3.), (18., 42. - lean * 3.)];
            pose.head = (lean.round(), 0.);
            pose.mouth = 1;
        }
        Banana => {
            let slipping = frame < 14;
            pose.arms = [(-17., 36. + s(1, &[0., 4.])), (17., 36. + s(1, &[4., 0.]))];
            pose.feet = [(-8., 59.), (8., 59.)];
            pose.eyes = if slipping { Eyes::Worried } else { Eyes::Dizzy };
            pose.mouth = if slipping { 1 } else { 3 };
        }
        Gamepad => {
            let won = frame > 56;
            pose.arms = [(-6., 50. + s(1, &[0., 1., 0.])), (6., 50. + s(1, &[1., 0., 0.]))];
            pose.look = (s(5, &[-1., 0., 1., 0.]), 1.);
            pose.head = (s(6, &[-1., 1., 0.]), 1.);
            pose.eyes = if won { Eyes::Joy } else { Eyes::Open };
            pose.mouth = if won { 1 } else { 2 };
        }
        Rocket => {
            let waiting = frame < 26;
            pose.look = (facing, if waiting { 1. } else { -1. });
            pose.arms[near] = if waiting { (facing * 13., 50.) } else { (facing * 17., 33.) };
            pose.mouth = 1;
            pose.eyes = if frame > 34 { Eyes::Joy } else { Eyes::Open };
        }
        Selfie => {
            pose.arms[near] = (facing * 20., 32.);
            pose.arms[far] = (-facing * 14., 36.);
            pose.head = (facing * 2., 0.);
            pose.look = (facing, -1.);
            pose.eyes = if frame > 12 { Eyes::Joy } else { Eyes::Open };
            pose.mouth = 1;
        }
        Dance => {
            let side = s(4, &[-1., 1.]);
            pose.body = s(2, &[0., -3.]);
            pose.head = (side * 2., 0.);
            pose.arms = if side > 0. { [(-14., 48.), (17., 31.)] } else { [(-17., 31.), (14., 48.)] };
            pose.feet[usize::from(side > 0.)].1 = 57.;
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
        HighFive => {
            pose.head = (facing, 0.);
            pose.arms[near] = if frame < 5 { (facing * 12., 40.) } else { (facing * 16., 32.) };
            pose.body = if (5..9).contains(&frame) { -2. } else { 0. };
            pose.eyes = Eyes::Joy;
            pose.mouth = 1;
        }
    }
}

fn butterfly(frame: u64) -> (f32, f32) {
    if frame > 48 {
        // It rests on the nose.
        return (MIDDLE, 31.);
    }
    let t = frame as f32 / 26. * TAU;
    let settle = (1. - (frame as f32 - 36.).max(0.) / 12.).max(0.);
    (MIDDLE + t.cos() * 24. * settle, 31. - (17. + (t * 2.).sin() * 7.) * settle)
}

/// Turns the whole drawing around a point, which ends up at `to`.
fn turned(art: &Canvas, angle: f32, center: (f32, f32), to: (f32, f32)) -> Canvas {
    let (sin, cos) = angle.sin_cos();
    let mut out = Canvas(vec![None; W * H]);
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = (x as f32 + 0.5 - to.0, y as f32 + 0.5 - to.1);
            let (u, v) = (center.0 + dx * cos + dy * sin, center.1 - dx * sin + dy * cos);
            if u >= 0. && v >= 0. && u < W as f32 && v < H as f32 {
                out.0[y * W + x] = art.0[v as usize * W + u as usize];
            }
        }
    }
    out
}

/// Tricks that turn the otter over.
pub(super) fn tumble(trick: Trick, art: Canvas, frame: u64, facing: f32) -> Canvas {
    match trick {
        Cartwheel => {
            let angle = (frame % 20) as f32 / 20. * TAU * facing;
            turned(&art, angle, (MIDDLE, 38.), (MIDDLE, 38.))
        }
        Headspin => {
            // On its head, seen from the front, the side and the back in turn.
            let from = turned(&art, PI, (MIDDLE, 40.), (MIDDLE, 40.));
            let squeeze = [1., 0.6, -0.6, -1., -0.6, 0.6][(frame / 2) as usize % 6];
            let mut out = Canvas(vec![None; W * H]);
            for y in 0..H {
                for x in 0..W {
                    let u = MIDDLE + (x as f32 + 0.5 - MIDDLE) / squeeze;
                    if (0. ..W as f32).contains(&u) {
                        out.0[y * W + x] = from.0[y * W + u as usize];
                    }
                }
            }
            out
        }
        Banana => {
            let fall = (frame as f32 / 8.).min(1.) * PI / 2.;
            let up = hop(frame.min(9), 9, 9.);
            let mut art = turned(&art, -fall * facing, (MIDDLE, 42.), (MIDDLE, 42. + fall * 5. - up));
            let peel = MIDDLE - facing * (4. + frame.min(14) as f32 * 1.4);
            art.rows(peel - 3., 57., &["..==..", ".####.", "##..##", "#.##.#"], |m| match m {
                '#' => Some(GOLD),
                '=' => Some(LINE),
                _ => None,
            });
            if frame > 12 {
                for (i, ink) in [GOLD, WHITE, ORANGE].into_iter().enumerate() {
                    let t = (frame as f32 / 12. + i as f32 / 3.) * TAU;
                    star(&mut art, MIDDLE - facing * 14. + t.cos() * 11., 34. + t.sin() * 3., ink);
                }
            }
            art
        }
        _ => art,
    }
}

/// Lets the otter come out of the ground. `depth` is how many rows of it are still below.
pub(super) fn buried(art: &Canvas, depth: f32, frame: u64) -> Canvas {
    const EARTH: [Ink; 3] = [[122, 82, 52], [94, 60, 38], [154, 108, 70]];
    let mut out = Canvas(vec![None; W * H]);
    let down = depth.max(0.) as usize;
    for y in down..FLOOR as usize {
        out.0[y * W..(y + 1) * W].copy_from_slice(&art.0[(y - down) * W..(y - down + 1) * W]);
    }
    // The hill grows with the work and sinks back when it is over.
    let hill = (depth / 8.).clamp(0., 1.) * 5.;
    if hill <= 0.5 {
        return out;
    }
    let shake = if frame % 4 < 2 { 0. } else { 1. };
    out.part(
        |x, y| y < FLOOR && ellipse(x, y, MIDDLE + shake, FLOOR, 21., hill),
        |x, y| EARTH[((x * 0.7) as usize + (y * 1.3) as usize) % 3],
    );
    for i in 0..8_u64 {
        let age = ((frame + i * 3) % 12) as f32;
        let side = if i % 2 == 0 { -1. } else { 1. };
        let x = MIDDLE + side * (7. + i as f32 + age * 1.4);
        let y = FLOOR - 4. - age * 3.4 + age * age * 0.32;
        if y < FLOOR - 1. {
            let clod: &[&str] = if i % 3 == 0 { &["##", "##"] } else { &["##"] };
            out.rows(x, y, clod, |m| (m == '#').then_some(EARTH[i as usize % 3]));
        }
    }
    out
}

fn star(c: &mut Canvas, x: f32, y: f32, ink: Ink) {
    c.rows(x - 1., y - 1., &[".#.", "###", ".#."], |m| (m == '#').then_some(ink));
}

fn note(c: &mut Canvas, frame: u64, x: f32, delay: u64, ink: Ink) {
    let age = (frame + delay) % 26;
    if age < 20 {
        let at = (x + wave(age, 10.) * 2., 20. - age as f32 * 0.9);
        c.rows(at.0, at.1, &["..##", "..#.", "..#.", "###.", "##.."], |m| (m == '#').then_some(ink));
    }
}

fn line(c: &mut Canvas, a: (f32, f32), b: (f32, f32), ink: Ink) {
    let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.);
    for i in 0..=steps as usize {
        let t = i as f32 / steps;
        c.put(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, ink);
    }
}

fn colors(mark: char) -> Option<Ink> {
    Some(match mark {
        '#' => LINE,
        'w' => WHITE,
        's' => STEEL,
        'l' => STEEL_LIGHT,
        'r' => RED,
        'y' => GOLD,
        'o' => ORANGE,
        'b' => BLUE,
        'c' => BLUE_LIGHT,
        'g' => GREEN,
        'G' => GREEN_DARK,
        'p' => PINK,
        'v' => PURPLE,
        't' => TAN,
        'T' => TAN_DARK,
        _ => return None,
    })
}

/// The things they play with, in front of them.
pub(super) fn props(c: &mut Canvas, trick: Trick, frame: u64, facing: f32, pose: &Pose) {
    let near = usize::from(facing > 0.);
    let hand = |i: usize| (MIDDLE + pose.arms[i].0, pose.arms[i].1 + pose.body);
    let side = |d: f32| MIDDLE + facing * d;
    let b = pose.body;
    let dark: Ink = [44, 46, 60];
    match trick {
        Juggle => {
            for (i, ink) in [RED, GOLD, BLUE_LIGHT].into_iter().enumerate() {
                let t = (frame as f32 / 20. + i as f32 / 3.).fract();
                let (x, y) = if t < 0.72 {
                    let p = t / 0.72;
                    (MIDDLE - 14. + 28. * p, 43. - 38. * 4. * p * (1. - p))
                } else {
                    (MIDDLE + 14. - 28. * (t - 0.72) / 0.28, 45.)
                };
                c.part(|px, py| ellipse(px, py, x, y, 2.6, 2.6), |_, _| ink);
            }
        }
        Guitar => {
            c.part(|x, y| limb(x, y, (31., 51.), (51., 42.), 1.3), |_, _| TAN_DARK);
            c.part(
                |x, y| ellipse(x, y, 26., 53., 5.6, 5.4) || ellipse(x, y, 32., 50.5, 4.2, 4.2),
                |x, _| if x < 27. { ORANGE } else { RED },
            );
            c.rows(27., 51., &["##", "##"], colors);
            line(c, (28., 51.), (50., 42.), WHITE);
            note(c, frame, 50., 0, BLUE_LIGHT);
            note(c, frame, 8., 13, GOLD);
        }
        Headphones => {
            let (hx, hy) = (MIDDLE + pose.head.0, 31. + pose.head.1 + b);
            c.part(
                |x, y| y < hy - 2. && (15.6..18.).contains(&(x - hx).hypot((y - hy) * 1.12)),
                |_, _| BLUE,
            );
            for (x, ink) in [(-16., BLUE), (16., NAVY)] {
                c.part(|px, py| ellipse(px, py, hx + x, hy, 3.2, 5.), |_, _| ink);
            }
            note(c, frame, 52., 0, GOLD);
            note(c, frame, 6., 13, PINK);
        }
        Bubbles => {
            let (x, y) = hand(near);
            let ring = (x + facing * 4., y - 6.);
            line(c, (x, y - 1.), ring, PURPLE);
            c.rows(ring.0 - 2., ring.1 - 3., &[".vv.", "v..v", "v..v", ".vv."], colors);
            for i in 0..4_u64 {
                let age = (frame + i * 12) % 48;
                let r = (age as f32 / 5.).min(2.2 + i as f32 * 0.7);
                let cx = ring.0 + facing * (3. + age as f32 * 0.12) + wave(age + i * 5, 16.) * 2.;
                let cy = ring.1 - age as f32 * 0.7;
                if r > 0.8 && cy > 3. {
                    for a in 0..32 {
                        let a = a as f32 / 32. * TAU;
                        c.put(cx + a.cos() * r, cy + a.sin() * r, BLUE_LIGHT);
                    }
                    c.put(cx - r * 0.4, cy - r * 0.5, WHITE);
                }
            }
        }
        Fishing => {
            let caught = frame >= 74;
            let bend = if (54..74).contains(&frame) { step(frame, 1, &[5., 8.]) } else { 0. };
            let (hx, hy) = hand(1);
            let tip = (side(27.), 22. + bend);
            line(c, (hx - facing * 6., hy + 5.), (hx, hy), TAN_DARK);
            line(c, (hx, hy), tip, TAN);
            c.part(
                |x, y| y < FLOOR && ellipse(x, y, side(25.), FLOOR, 6., 3.),
                |x, _| if (x as u64 + frame / 4) % 4 == 0 { WHITE } else { BLUE_LIGHT },
            );
            let float = if caught { 30. } else { 57. + step(frame, 5, &[0., 1.]) };
            line(c, tip, (tip.0, float), STEEL_LIGHT);
            if caught {
                let flap = step(frame, 2, &[0., 1.]);
                let tail = if flap > 0. { "o..o" } else { ".oo." };
                c.rows(tip.0 - 2., float, &[".oo.", "o#oo", "oooo", ".oo.", tail], colors);
                star(c, side(17.), 14. + flap, GOLD);
            } else {
                c.rows(tip.0 - 1., float - 1., &["rr", "ww"], colors);
                if bend > 0. {
                    c.rows(side(20.) - 1., 6., &["rr", "rr", "rr", "..", "rr"], colors);
                }
            }
        }
        Weights => {
            let y = hand(0).1;
            c.part(|x, py| (8. ..56.).contains(&x) && (py - y).abs() < 1.1, |_, _| STEEL_LIGHT);
            for (x, inner) in [(7., 11.), (57., 53.)] {
                c.part(|px, py| f32::abs(px - x) < 2.2 && (py - y).abs() < 6.5, |_, _| RED);
                c.part(|px, py| f32::abs(px - inner) < 1.2 && (py - y).abs() < 4.5, |_, _| STEEL);
            }
            if y < 25. {
                star(c, 20., 9., GOLD);
                star(c, 44., 9., GOLD);
            }
        }
        JumpRope => {
            // Under the feet at the top of the jump, over the head in between.
            let turn = (frame % 8) as f32 / 8. * TAU;
            let reach = -turn.cos();
            for i in 0..90 {
                let t = i as f32 / 89. * 2. - 1.;
                let bow = (1. - t * t).sqrt() * reach * if reach > 0. { 13. } else { 40. };
                let (x, y) = (MIDDLE + 15. * t * (1. + 0.3 * (1. - t * t)), 48. + bow);
                if turn.sin() < 0. || !(14. ..58.).contains(&y) {
                    c.put(x, y.min(61.), RED);
                }
            }
        }
        Hula => {
            let (cx, cy) = (MIDDLE + wave(frame, 10.) * 3., 50. + wave(frame + 2, 10.) * 1.5);
            for i in 0..120 {
                let a = i as f32 / 120. * TAU;
                // The far half goes behind the body.
                if a.sin() > -0.25 || a.cos().abs() > 0.72 {
                    let ink = if (i / 10) % 2 == 0 { PINK } else { GOLD };
                    let (x, y) = (cx + a.cos() * 18., cy + a.sin() * 4.);
                    c.put(x, y, ink);
                    c.put(x, y + 1., ink);
                }
            }
        }
        Pizza => {
            let y = hand(0).1 - 4.;
            // The point goes first. What is left shrinks towards the crust.
            let eaten = (frame / 18).min(3) as f32 * 2.4;
            c.part(
                |x, py| {
                    let down = py - y;
                    (eaten..11.).contains(&down) && (x - MIDDLE).abs() < 1. + down * 0.62
                },
                |x, py| {
                    if py - y > 8.6 {
                        TAN_DARK
                    } else if (x as i32 * 5 + (py - y) as i32 * 3) % 11 < 2 {
                        RED
                    } else {
                        GOLD
                    }
                },
            );
        }
        Boba => {
            let y = hand(0).1 - 3.;
            line(c, (MIDDLE + 1., y - 5.), (MIDDLE + 1., y + 3.), PINK);
            line(c, (MIDDLE + 2., y - 5.), (MIDDLE + 2., y + 3.), PINK);
            let level = y + 1. + (frame / 14) as f32;
            c.part(
                |x, py| (y..y + 11.).contains(&py) && (x - MIDDLE).abs() < 5. - (py - y) * 0.14,
                |_, py| if py < level { WHITE } else { TAN },
            );
            for i in 0..5 {
                c.put(MIDDLE - 3. + i as f32 * 1.5, y + 8. + (i % 2) as f32, BLACK);
            }
        }
        Coffee => {
            let y = hand(0).1 - 1.;
            c.part(
                |x, py| (y - 2. ..y + 6.).contains(&py) && (x - MIDDLE).abs() < 4.5,
                |_, py| if py < y { TAN_DARK } else { WHITE },
            );
            c.rows(MIDDLE - 1., y + 1.5, &["rr", "rr"], colors);
            for i in 0..2_u64 {
                let age = (frame + i * 9) % 18;
                let x = MIDDLE - 3. + i as f32 * 5. + step(age, 3, &[0., 1.]);
                c.rows(x, y - 4. - age as f32 * 0.5, &["l", "l"], colors);
            }
        }
        Popcorn => {
            c.part(
                |x, y| (47. ..58.).contains(&y) && (x - MIDDLE).abs() < 7.4 - (y - 47.) * 0.15,
                |x, _| if (x as i32 / 2) % 2 == 0 { RED } else { WHITE },
            );
            for (i, x) in [-6., -3., 0., 3., 5.].into_iter().enumerate() {
                c.rows(MIDDLE + x, 45. - (i % 2) as f32, &["yw", "ww"], colors);
            }
            let t = (frame % 20) as f32 / 14.;
            if t < 1. {
                c.rows(MIDDLE + 12. * (1. - t), 41. - 130. * t * (1. - t) - 3. * t, &["yw", "ww"], colors);
            }
        }
        Yoyo => {
            let (x, y) = hand(near);
            let y = y + 4. + hop(frame, 18, 16.);
            line(c, hand(near), (x, y), WHITE);
            c.part(|px, py| ellipse(px, py, x, y, 3., 3.), |px, _| if (px - x).abs() < 0.8 { WHITE } else { RED });
        }
        Kite => {
            let (kx, ky) = (side(21.) + wave(frame, 30.) * 3., 11. + wave(frame, 19.) * 3.);
            line(c, hand(near), (kx, ky + 5.), STEEL_LIGHT);
            c.part(
                |x, y| (x - kx).abs() / 5. + (y - ky).abs() / 6.5 < 1.,
                |x, y| if (x < kx) == (y < ky) { RED } else { GOLD },
            );
            for i in 0..3 {
                let t = i as f32 * 3.;
                let x = kx - facing * (2. + t) + wave(frame + i * 3, 10.);
                c.rows(x, ky + 8. + t * 0.8, &["cc"], colors);
            }
        }
        Read => {
            c.part(
                |x, y| (x - MIDDLE).abs() < 10. && (47. ..58.).contains(&y),
                |x, y| if (x - MIDDLE).abs() < 1. || y > 56.5 { RED_DARK } else { RED },
            );
            c.rows(MIDDLE - 7., 50., &["yyyy", "....", "yyy."], colors);
            if frame % 24 > 19 {
                // A page turns.
                let x = MIDDLE + 9. - (frame % 24 - 19) as f32 * 4.5;
                line(c, (MIDDLE, 46.), (x, 43.), WHITE);
                line(c, (MIDDLE, 47.), (x, 44.), WHITE);
            }
        }
        Paint => {
            let left = if facing > 0. { 50. } else { 1. };
            line(c, (left + 1., 61.), (left + 6., 30.), TAN_DARK);
            line(c, (left + 11., 61.), (left + 6., 30.), TAN_DARK);
            c.part(|x, y| (left..left + 13.).contains(&x) && (33. ..49.).contains(&y), |_, _| WHITE);
            // Sky, sun, hills, a meadow and flowers come one after the other.
            let layers: [(u64, f32, &[&str]); 5] = [
                (8, 34., &["ccccccccccc", "ccccccccccc", "ccccccccccc", "ccccccccccc"]),
                (24, 35., &[".......yy..", ".......yy.."]),
                (38, 38., &["ccggcccccgg", "cggggccgggg", "ggggggggggg", "ggggggggggg"]),
                (54, 42., &["GGGGGGGGGGG", "GGGGGGGGGGG", "GGGGGGGGGGG", "GGGGGGGGGGG", "GGGGGGGGGGG"]),
                (68, 42., &["..p........", ".pyp....r..", "..p....ryr.", "..g.....r.."]),
            ];
            for (when, y, rows) in layers {
                if frame >= when {
                    c.rows(left + 1., y, rows, colors);
                }
            }
            let (x, y) = hand(near);
            line(c, (x, y), (x + facing * 3., y - 3.), TAN);
        }
        Magic => {
            let t = frame % 36;
            // Upside down on the ground next to the otter.
            let x = side(23.);
            let up = if t < 16 { 0. } else { ((t - 16) as f32 * 2.).min(9.) - (t as f32 - 31.).max(0.) * 3. };
            if up >= 1. {
                let rows = [".w.w.", ".wpw.", ".www.", "w#w#w", "wwpww", ".www.", ".www.", ".www.", ".www."];
                c.rows(x - 2.5, 50. - up, &rows[..(up as usize).min(9)], colors);
            }
            c.part(
                |px, y| (50. ..61.).contains(&y) && (px - x).abs() < 5.5,
                |_, y| if y < 53. { RED } else { dark },
            );
            c.part(|px, y| (49. ..51.).contains(&y) && (px - x).abs() < 7.5, |_, _| dark);
            if t < 16 {
                let (hx, hy) = hand(near);
                let tip = (hx + facing * 7., hy + 3. - (t % 4) as f32);
                line(c, (hx, hy), tip, STEEL_LIGHT);
                star(c, tip.0, tip.1, GOLD);
                star(c, x + (t % 7) as f32 - 3., 47. - (t % 5) as f32, PINK);
            }
        }
        Duck => {
            let up = if frame % 24 < 8 { hop(frame, 8, 3.) } else { 0. };
            let rows: &[&str] = if facing > 0. {
                &["..yyy..", ".o#yyy.", "ooyyyy.", "..yyyyy", "yyyyyyy", ".yyyyy."]
            } else {
                &["..yyy..", ".yyy#o.", ".yyyyoo", "yyyyy..", "yyyyyyy", ".yyyyy."]
            };
            c.rows(side(25.) - 3.5, 56. - up, rows, colors);
            // It gets everything explained.
            if frame % 24 > 4 {
                let left = if facing > 0. { 49. } else { 2. };
                c.part(|x, y| (left..left + 13.).contains(&x) && (6. ..15.).contains(&y), |_, _| WHITE);
                let code: &[&str] = if frame / 24 % 2 == 0 {
                    &["bb.vvv.g", "........", ".rrr.bb."]
                } else {
                    &["vv.g.bbb", "........", ".gg.rrr."]
                };
                c.rows(left + 2., 9., code, colors);
            }
        }
        Bug => {
            if frame < 23 {
                let x = side(27. - frame as f32 * 1.1);
                let legs = if frame % 4 < 2 { "#.#.#" } else { ".#.#." };
                c.rows(x - 2., 57., &[".rrr.", "rr#rr", "rrrrr", legs], colors);
            } else {
                let spread = (frame - 23).min(3) as f32;
                c.rows(MIDDLE - 12. - spread, 60., &["g.gg", ".g.."], colors);
                c.rows(MIDDLE + 9. + spread, 60., &["gg.g", "..g."], colors);
                // A tick for the bug that is gone.
                c.rows(
                    side(22.) - 3.,
                    8.,
                    &["......g", ".....gg", "g...gg.", "gg.gg..", ".ggg...", "..g...."],
                    colors,
                );
            }
        }
        Pogo => {
            c.part(|x, y| (x - MIDDLE).abs() < 8. && (y - 47. - b).abs() < 1., |_, _| STEEL);
            c.part(|x, y| (x - MIDDLE).abs() < 1.1 && (47. + b..60. + b).contains(&y), |_, _| RED);
            c.part(|x, y| (x - MIDDLE).abs() < 6. && (y - 59. - b).abs() < 1., |_, _| STEEL);
            // The spring is as long as the way down to the ground, up to a point.
            for i in 0..3 {
                let y = 60.5 + b + i as f32 * 2.;
                if y < FLOOR {
                    c.rows(MIDDLE - 1. - (i % 2) as f32, y, &["lll"], colors);
                }
            }
        }
        Drums => {
            c.part(
                |x, y| (x - MIDDLE).abs() < 9. && (51. ..61.).contains(&y),
                |x, y| match () {
                    _ if !(52.5..59.5).contains(&y) => GOLD,
                    _ if x as i32 % 4 == 0 => RED_DARK,
                    _ => RED,
                },
            );
            c.part(|x, y| ellipse(x, y, MIDDLE, 51., 9., 1.8), |_, _| WHITE);
            for (i, into) in [(0, 7.), (1, -7.)] {
                let (x, y) = hand(i);
                line(c, (x, y), (x + into, y + 3.), TAN);
                line(c, (x, y - 1.), (x + into, y + 2.), TAN_DARK);
                if y > 45. {
                    c.rows(x + into - 1., 47., &["y.y"], colors);
                }
            }
            note(c, frame, if frame / 26 % 2 == 0 { 52. } else { 6. }, 0, ORANGE);
        }
        Sweep => {
            let (x, y) = hand(0);
            let top = (x - facing * 4., y - 12.);
            let foot = (x + facing * 7., 56.);
            line(c, top, foot, TAN_DARK);
            line(c, (top.0 + 1., top.1), (foot.0 + 1., foot.1), TAN);
            c.part(
                |px, py| (55. ..61.).contains(&py) && (px - foot.0).abs() < 2. + (py - 55.) * 0.5,
                |px, _| if px as i32 % 2 == 0 { GOLD } else { ORANGE },
            );
            for i in 0..3_u64 {
                let age = (frame + i * 4) % 12;
                let dust: &[&str] = if age < 6 { &["ll", "ll"] } else { &["l"] };
                let x = foot.0 + facing * (5. + age as f32 * 0.6);
                c.rows(x, 59. - age as f32 * 0.5, dust, colors);
            }
        }
        Rain => {
            let x = hand(near).0;
            let top = side(5.);
            line(c, (x, 45.), (x, 13.), STEEL);
            c.part(
                |px, py| py < 15. && ellipse(px, py, top, 15., 24., 12.),
                |px, _| if ((px - top + 48.) / 9.) as i32 % 2 == 0 { RED } else { WHITE },
            );
            for i in 0..14_u64 {
                let x = (i * 23 % 64) as f32;
                let y = ((frame * 4 + i * 17) % 66) as f32;
                if (x - top).abs() > 24. {
                    c.rows(x, y.min(59.), &["c", "c"], colors);
                }
            }
        }
        Butterfly => {
            let (x, y) = butterfly(frame);
            let open = if frame > 48 { frame % 12 < 9 } else { frame % 4 < 2 };
            let rows: &[&str] = if open {
                &["vv...vv", "vpv#vpv", ".vv#vv.", ".p.#.p."]
            } else {
                &["..v.v..", "..v#v..", "..p#p..", "...#..."]
            };
            c.rows(x - 3.5, y - 2., rows, colors);
        }
        Balloon if frame < 44 => {
            let r = 2. + (frame / 6) as f32 * 1.5;
            let y = 45. - r * 0.4;
            c.part(
                |px, py| ellipse(px, py, MIDDLE, y, r, r * 1.08),
                |px, py| {
                    let shine = ellipse(px, py, MIDDLE - r * 0.4, y - r * 0.45, r * 0.22 + 0.4, r * 0.3 + 0.4);
                    if shine { WHITE } else { RED }
                },
            );
        }
        Balloon if frame < 52 => {
            for i in 0..10 {
                let a = i as f32 / 10. * TAU;
                let far = 9. + (frame - 44) as f32 * 2.2;
                let scrap: &[&str] = if i % 2 == 0 { &["rr", "r."] } else { &["yy"] };
                c.rows(MIDDLE + a.cos() * far, 41. + a.sin() * far * 0.8, scrap, colors);
            }
        }
        Meditate => {
            for i in 0..60_u64 {
                let a = i as f32 / 60. * TAU;
                if (i / 4 + frame / 6) % 3 > 0 {
                    c.put(MIDDLE + a.cos() * 19., 60. + a.sin() * 1.9, PURPLE);
                }
            }
            for (i, x) in [7., 57., 12.].into_iter().enumerate() {
                let age = (frame + i as u64 * 11) % 33;
                star(c, x, 46. - age as f32, if age % 6 < 3 { GOLD } else { WHITE });
            }
        }
        Sneeze if (14..22).contains(&frame) => {
            let age = (frame - 14) as f32;
            for i in 0..7 {
                let spread = (i as f32 - 3.) * (0.5 + age * 0.3);
                c.rows(side(14. + age * 2. + (i % 3) as f32 * 3.), 41. + spread, &["cc"], colors);
            }
        }
        Plant => {
            let (x, y) = hand(near);
            let bed = side(26.);
            if frame < 60 {
                let left = if facing > 0. { x - 1. } else { x - 6. };
                let can = |px: f32, py: f32| (left..left + 7.).contains(&px) && (y - 3. ..y + 4.).contains(&py);
                c.part(can, |_, _| BLUE_LIGHT);
                line(c, (x + facing * 6., y), (x + facing * 10., y - 3.), BLUE);
                for i in 0..4_u64 {
                    let age = (frame * 2 + i * 4) % 12;
                    c.rows(bed - 3. + i as f32 * 2., y - 1. + age as f32, &["c"], colors);
                }
            }
            c.part(
                |px, py| (57. ..62.).contains(&py) && (px - bed).abs() < 4.5 - (py - 57.) * 0.3,
                |_, py| if py < 58.5 { ORANGE } else { RED_DARK },
            );
            let tall = (frame / 7).min(10) as f32;
            line(c, (bed, 57.), (bed, 57. - tall), GREEN);
            if tall > 4. {
                c.rows(bed - 3., 53., &["gg.", ".gg"], colors);
                c.rows(bed + 1., 51., &[".gg", "gg."], colors);
            }
            if tall >= 10. {
                c.rows(bed - 3., 42., &["..pp..", ".pppp.", "ppyypp", "ppyypp", ".pppp.", "..pp.."], colors);
            }
        }
        Skate => {
            let y = 62. + b;
            c.part(|x, py| (x - MIDDLE).abs() < 13. && (py - y + 0.5).abs() < 1.1, |_, _| PURPLE);
            for x in [-8., 8.] {
                c.rows(MIDDLE + x - 1.5, y + 1., &["wsw", ".w."], colors);
            }
            for i in 0..3 {
                let x = side(-20. - ((frame + i * 3) % 8) as f32);
                c.rows(x, 34. + i as f32 * 7., &["lll"], colors);
            }
        }
        Unicycle => {
            let hub = (MIDDLE, 55.5);
            let a = frame as f32 / 8. * TAU * facing;
            for i in 0..3 {
                let (sin, cos) = (a + i as f32 * TAU / 6.).sin_cos();
                line(c, (hub.0 - cos * 4.6, hub.1 - sin * 4.6), (hub.0 + cos * 4.6, hub.1 + sin * 4.6), STEEL_LIGHT);
            }
            for y in 48..FLOOR as usize {
                for x in 24..40 {
                    let far = (x as f32 + 0.5 - hub.0).hypot(y as f32 + 0.5 - hub.1);
                    if (4.6..6.6).contains(&far) {
                        c.0[y * W + x] = Some(LINE);
                    }
                }
            }
            c.rows(MIDDLE - 1., 54.5, &["rr", "rr"], colors);
        }
        Gamepad => {
            c.part(
                |x, y| {
                    let from = (x - MIDDLE).abs();
                    from < 8. && (47. ..53.).contains(&y) || ellipse(from, y, 7., 52., 3., 3.5)
                },
                |_, _| [62, 64, 82],
            );
            c.rows(MIDDLE - 7., 48., &[".w.", "www", ".w."], colors);
            for (x, y, ink) in [(4., 50., RED), (6., 48., GREEN), (6., 50., GOLD)] {
                c.put(MIDDLE + x, y, ink);
            }
            if frame > 56 {
                star(c, 10., 14. + (frame % 3) as f32, GOLD);
                star(c, 54., 12. + ((frame + 1) % 3) as f32, GOLD);
            }
        }
        Rocket => {
            let up = (frame as f32 - 26.).max(0.);
            let shake = if frame > 14 && up == 0. { step(frame, 1, &[0., 1.]) } else { 0. };
            let (x, y) = (side(26.), 50. - up * up * 0.14 + shake);
            if (17..50).contains(&frame) {
                for i in 0..6_u64 {
                    let age = ((frame + i * 2) % 12) as f32;
                    let r = 1. + age * 0.2;
                    let cx = x + (i as f32 - 2.5) * (1. + age * 0.3);
                    c.part(|px, py| py < FLOOR && ellipse(px, py, cx, 60. - age * 0.3, r, r), |_, _| SHADE);
                }
            }
            if y > -14. {
                let flame: &[&str] =
                    if frame % 2 == 0 { &["oyyyo", ".oyo.", "..o.."] } else { &["yoooy", ".yoy.", "..y.."] };
                if frame > 14 {
                    c.rows(x - 2.5, y + 10., flame, colors);
                }
                c.rows(
                    x - 3.5,
                    y,
                    &[
                        "...r...", "..rrr..", "..www..", ".wwbww.", ".wbcbw.", ".wwbww.", ".wwwww.", "rwwwwwr",
                        "rwwwwwr", "rr...rr",
                    ],
                    colors,
                );
            }
        }
        Selfie => {
            let (x, y) = hand(near);
            c.part(|px, py| (px - x).abs() < 3. && (y - 9. ..y + 1.).contains(&py), |_, _| dark);
            c.rows(x - 1., y - 7., &["cc", "cc"], colors);
            if (16..19).contains(&frame) {
                for i in 0..8 {
                    let (sin, cos) = (i as f32 / 8. * TAU).sin_cos();
                    let ray = |from: f32| (x + cos * from, y - 5. + sin * from * 1.4);
                    line(c, ray(5.), ray(8.), WHITE);
                }
            } else if frame > 20 {
                c.rows(side(-22.), 18. - (frame - 20) as f32 * 0.6, &["r.r", "rrr", ".r."], colors);
            }
        }
        Dance => {
            note(c, frame, 52., 0, BLUE_LIGHT);
            note(c, frame, 6., 13, PINK);
        }
        HighFive if (5..13).contains(&frame) => {
            // Each of the two draws its half of the clap.
            let far = (frame - 5) as f32 * 0.9 + 3.;
            for a in [-1.2_f32, -0.4, 0.4, 1.2] {
                star(c, side(17. - a.cos() * far * 0.5), 29. + a.sin() * far, GOLD);
            }
        }
        _ => {}
    }
}
