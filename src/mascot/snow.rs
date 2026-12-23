//! What the otters do in the snow: snowball fights, building snowmen, belly slides and catching
//! snowflakes.
use super::*;

/// Work that goes into a snowman, in ticks of one builder.
const BUILT: u32 = 110;
/// How long a finished one stands, and how long it melts.
const STANDS: u64 = 60 * FPS as u64;
const MELTS: u64 = 40;
/// Where builders stand, next to it.
const BESIDE: f32 = 23.;

/// Ticks one belly slide takes.
pub(super) const SLIDE: u64 = 22;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Snowman {
    pub x: f32,
    done: u32,
    /// Which hat and scarf it gets.
    style: u64,
    /// When it was finished.
    since: Option<u64>,
}

impl Snowman {
    /// What it looks like now. Equal keys give equal pictures.
    pub fn key(&self, tick: u64) -> (u32, u64, u64) {
        let melt = self.since.map_or(0, |since| (tick.saturating_sub(since)).saturating_sub(STANDS));
        (self.done / 3, self.style % 4, melt / 4)
    }

    /// Someone knocked it over, or the user clicked it.
    pub fn smash(&mut self) {
        self.done = self.done.min(BUILT / 2);
        self.since = None;
    }

    fn has_head(&self) -> bool {
        self.done * 4 >= BUILT * 3
    }
}

fn ready(actor: &Actor) -> bool {
    matches!(actor.act, Act::Stand | Act::Walk | Act::Run | Act::Wave)
        && actor.lift.is_none()
        && actor.errand.is_none()
}

/// One tick of play.
pub(super) fn play(
    crew: &mut [Actor],
    man: &mut Option<Snowman>,
    mood: Mood,
    tick: u64,
    width: f32,
    seed: &mut u64,
) {
    if matches!(mood, Mood::Ask | Mood::Oops) {
        crew.iter_mut().for_each(|actor| actor.errand = None);
        return;
    }
    build(crew, man, tick);
    if let Some(built) = man
        && built.since.is_some_and(|since| tick > since + STANDS + MELTS)
    {
        *man = None;
    }
    if crew.is_empty() || dice(seed) % 28 > 0 {
        return;
    }
    let i = dice(seed) as usize % crew.len();
    if !ready(&crew[i]) {
        return;
    }
    match dice(seed) % 100 {
        0..=44 => throw(crew, i, tick, seed),
        45..=64 => {
            // Room to slide, or it turns around first.
            let me = &mut crew[i];
            let room = if me.facing > 0. { width - me.x } else { me.x };
            if room < 110. {
                me.facing = -me.facing;
            }
            me.play(Act::Slide, tick, SLIDE);
        }
        65..=76 => crew[i].play(Act::Catch, tick, 40),
        _ => start_building(crew, man, width, seed),
    }
}

/// Throws at someone else, if there is anyone at a good distance.
fn throw(crew: &mut [Actor], i: usize, tick: u64, seed: &mut u64) {
    if crew.len() < 2 {
        return;
    }
    let j = (i + 1 + dice(seed) as usize % (crew.len() - 1)) % crew.len();
    let away = crew[j].x - crew[i].x;
    if (30. ..260.).contains(&away.abs()) {
        crew[i].facing = away.signum();
        crew[i].play(Act::Throw, tick, 14);
    }
}

/// Sends the two nearest otters to the snowman, one to each side.
fn start_building(crew: &mut [Actor], man: &mut Option<Snowman>, width: f32, seed: &mut u64) {
    let edge = BESIDE + 24.;
    if width < edge * 2.5 || man.is_some_and(|man| man.done >= BUILT) {
        return;
    }
    if crew.iter().any(|actor| actor.errand.is_some() || actor.act == Act::Build) {
        return;
    }
    let site = man.get_or_insert_with(|| Snowman {
        x: edge + (dice(seed) % 1000) as f32 / 1000. * (width - edge * 2.),
        done: 0,
        style: dice(seed),
        since: None,
    });
    let mut near: Vec<usize> = (0..crew.len()).filter(|i| ready(&crew[*i])).collect();
    near.sort_by(|a, b| {
        let far = |i: usize| (crew[i].x - site.x).abs();
        far(*a).total_cmp(&far(*b))
    });
    near.truncate(2);
    // They do not cross on the way.
    near.sort_by(|a, b| crew[*a].x.total_cmp(&crew[*b].x));
    for (place, i) in near.iter().enumerate() {
        let left = if near.len() == 2 { place == 0 } else { crew[*i].x < site.x };
        crew[*i].errand = Some(site.x + if left { -BESIDE } else { BESIDE });
    }
}

fn build(crew: &mut [Actor], man: &mut Option<Snowman>, tick: u64) {
    for actor in crew.iter_mut() {
        let Some(target) = actor.errand else { continue };
        if actor.lift.is_some() || matches!(actor.act, Act::Snowed | Act::Dizzy) || man.is_none() {
            actor.errand = None;
            continue;
        }
        let away = target - actor.x;
        if away.abs() <= 4. {
            actor.x = target;
            actor.errand = None;
            actor.facing = if man.is_some_and(|man| man.x > target) { 1. } else { -1. };
            actor.play(Act::Build, tick, u64::from(BUILT) + 20);
        } else {
            actor.facing = away.signum();
            // Up close it walks, so it does not run past.
            let act = if away.abs() > 12. { Act::Run } else { Act::Walk };
            if actor.act != act && actor.act != Act::Leap {
                actor.play(act, tick, 400);
            }
        }
    }
    let Some(man) = man else { return };
    if man.since.is_some() {
        return;
    }
    let hands = crew.iter().filter(|actor| actor.act == Act::Build).count() as u32;
    man.done += hands;
    if man.done >= BUILT {
        man.done = BUILT;
        man.since = Some(tick);
        for (i, actor) in crew.iter_mut().enumerate() {
            if actor.act == Act::Build {
                actor.play(Act::Cheer, tick, 30 + i as u64 * 3);
            }
        }
    }
}

/// Snowballs that meet the snowman. Some take its head off, and then it gets repaired.
pub(super) fn hit_snowman(man: &mut Option<Snowman>, balls: &mut [Ball]) {
    let Some(man) = man else { return };
    for ball in balls.iter_mut().filter(|ball| ball.burst.is_none()) {
        let close = (man.x - ball.at.x).abs() < ball.speed.x.abs().max(6.) * 0.5;
        if man.has_head() && close && (24. ..40.).contains(&ball.at.y) {
            ball.burst = Some(0);
            man.smash();
        }
    }
}

/// The snowman after some work, standing on the same row as the otters.
pub(super) fn draw_snowman((done, style, melt): (u32, u64, u64)) -> Canvas {
    let mut c = Canvas(vec![None; W * H]);
    let part = |from: f32, to: f32| ((done as f32 * 3. / BUILT as f32 - from) / (to - from)).clamp(0., 1.);
    let snow = |cx: f32| move |x: f32, y: f32| {
        if x > cx + 3.5 {
            [196, 214, 238]
        } else if (x as i32 * 3 + y as i32 * 7) % 23 == 0 {
            [222, 233, 247]
        } else {
            WHITE
        }
    };
    let x = MIDDLE;
    let (low, mid, top) = (9.5 * part(0., 0.32), 7.2 * part(0.32, 0.58), 5.8 * part(0.58, 0.75));
    let low_y = FLOOR - low * 0.9;
    let mid_y = low_y - low * 0.75 - mid * 0.7;
    let top_y = mid_y - mid * 0.7 - top * 0.75;
    let dressed = part(0.75, 1.);
    if dressed > 0.6 {
        for side in [-1., 1.] {
            let hand = (x + side * 17., mid_y - 6.);
            c.part(
                |px, py| {
                    limb(px, py, (x + side * 6., mid_y), hand, 0.6)
                        || limb(px, py, (x + side * 13., mid_y - 4.), (x + side * 14., mid_y - 9.), 0.5)
                },
                |_, _| [116, 78, 52],
            );
        }
    }
    for (radius, cy) in [(low, low_y), (mid, mid_y), (top, top_y)] {
        if radius > 1. {
            c.part(|px, py| ellipse(px, py, x, cy, radius, radius * 0.95), snow(x));
        }
    }
    let on = |ink: Ink| move |m: char| (m == '#').then_some(ink);
    if dressed > 0.15 {
        c.rows(x - 3., top_y - 2., &["#....#", "#....#"], on(BLACK));
        c.rows(x - 1., top_y, &["####.", "#####"], on(ORANGE));
        for dy in [-2., 2.] {
            c.rows(x - 1., mid_y + dy, &["##", "##"], on(BLACK));
        }
    }
    let (light, dark) = [(RED, RED_DARK), (GREEN, GREEN_DARK), (BLUE, NAVY), (PURPLE, PURPLE_DARK)][style as usize % 4];
    if dressed > 0.4 {
        let wool = |m: char| match m {
            '#' => Some(light),
            '=' => Some(dark),
            _ => None,
        };
        c.rows(x - 6., top_y + 5., &["##=##=##=##=", ".==========."], wool);
        c.rows(x + 2., top_y + 7., &["###", "===", "###", "#.#"], wool);
    }
    if dressed > 0.85 {
        let brim = top_y - 4.;
        if style % 2 == 0 {
            c.part(|px, py| (px - x).abs() < 4.5 && (brim - 7. ..brim).contains(&py), |_, py| {
                if py > brim - 2.5 { light } else { [52, 52, 68] }
            });
            c.part(|px, py| (px - x).abs() < 7.5 && (brim..brim + 1.5).contains(&py), |_, _| [52, 52, 68]);
        } else {
            c.part(|px, py| ellipse(px, py, x, brim + 1., 6., 6.) && py < brim + 1.5, |px, _| {
                if (px as i32) % 3 == 0 { dark } else { light }
            });
            c.part(|px, py| ellipse(px, py, x, brim - 6., 1.9, 1.9), |_, _| WHITE);
        }
    }
    if melt == 0 {
        return c;
    }
    // It sinks, and spreads a little.
    let left = (1. - melt as f32 * 4. / MELTS as f32).max(0.06);
    let wide = 1. + (1. - left) * 0.5;
    let mut puddle = Canvas(vec![None; W * H]);
    for (i, dot) in puddle.0.iter_mut().enumerate() {
        let (px, py) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5);
        let from = (MIDDLE + (px - MIDDLE) / wide, FLOOR - (FLOOR - py) / left);
        if py < FLOOR && from.1 >= 0. && (0. ..W as f32).contains(&from.0) {
            *dot = c.0[from.1 as usize * W + from.0 as usize];
        }
    }
    puddle
}

/// Lays an otter on its belly: the drawing turned so the head goes first.
pub(super) fn lay_down(standing: &Canvas, facing: f32, frame: u64) -> Canvas {
    let mut c = Canvas(vec![None; W * H]);
    let hop = [3., 5., 3., 1., 0.][(frame as usize).min(4)];
    for (i, dot) in c.0.iter_mut().enumerate() {
        let (px, py) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5 + hop);
        // The middle of the body, 18 rows above the ground.
        let (along, up) = ((px - MIDDLE) * facing, FLOOR - 18. - py);
        let (x, y) = (MIDDLE - facing * up, 40. - along);
        if (0. ..W as f32).contains(&x) && (0. ..H as f32).contains(&y) {
            *dot = standing.0[y as usize * W + x as usize];
        }
    }
    // Snow sprays up in front and trails behind.
    let on = |m: char| (m == '#').then_some(WHITE);
    if frame > 2 && frame + 4 < SLIDE {
        for i in 0..5_u64 {
            let age = ((frame + i * 2) % 6) as f32;
            let x = MIDDLE + facing * (20. + age * 1.6 - i as f32);
            c.rows(x, FLOOR - 3. - age * (3. - i as f32 * 0.4), &["##", "##"], on);
            c.rows(MIDDLE - facing * (18. + age * 2.), FLOOR - 2. - (i % 2) as f32, &["#"], on);
        }
    }
    c
}

/// A flake that sways down onto the tongue.
pub(super) fn flake(c: &mut Canvas, frame: u64) {
    if frame < 24 {
        let t = frame as f32 / 24.;
        let x = MIDDLE + (t * 9.).sin() * 7. * (1. - t);
        let shape: &[&str] = if (frame / 3) % 2 == 0 {
            &["#.#.#", ".###.", "#####", ".###.", "#.#.#"]
        } else {
            &["..#..", "#.#.#", ".###.", "#.#.#", "..#.."]
        };
        let y = t * 38. - 2.;
        c.rows(x - 2., y + 1., shape, |m| (m == '#').then_some([120, 160, 214]));
        c.rows(x - 2., y, shape, |m| (m == '#').then_some(WHITE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(x: f32) -> Actor {
        Actor {
            outfit: Outfit::Elf,
            x,
            facing: 1.,
            act: Act::Stand,
            since: 0,
            until: 1_000_000,
            lift: None,
            errand: None,
            helper: None,
            leaving: false,
        }
    }

    #[test]
    fn two_otters_build_a_snowman_that_melts_later() {
        let mut crew = [actor(40.), actor(300.), actor(380.)];
        let (mut man, mut seed) = (None, 9);
        start_building(&mut crew, &mut man, 420., &mut seed);
        let site = man.unwrap().x;
        assert_eq!(crew.iter().filter(|a| a.errand.is_some()).count(), 2);
        let mut finished = None;
        for tick in 1..600 {
            advance(&mut crew, Mood::Calm, tick, 420., &mut seed);
            build(&mut crew, &mut man, tick);
            if man.unwrap().since.is_some() {
                finished = Some(tick);
                break;
            }
        }
        let finished = finished.expect("it gets finished");
        let builders: Vec<_> = crew.iter().filter(|a| a.act == Act::Cheer).collect();
        assert!(!builders.is_empty());
        assert!(builders.iter().all(|a| (a.x - site).abs() == BESIDE && (site - a.x).signum() == a.facing));
        let standing = man.unwrap();
        assert_eq!(standing.key(finished + 5), standing.key(finished + STANDS));
        assert_ne!(standing.key(finished + 5), standing.key(finished + STANDS + 20));
        play(&mut crew, &mut man, Mood::Calm, finished + STANDS + MELTS + 1, 420., &mut seed);
        assert!(man.is_none_or(|new| new.done == 0));
    }

    #[test]
    fn a_snowball_can_take_its_head_off() {
        let done = Snowman { x: 100., done: BUILT, style: 1, since: Some(5) };
        let ball = |y| Ball { at: vec2(101., y), speed: vec2(9., 0.), from: 0, burst: None };
        let mut man = Some(done);
        hit_snowman(&mut man, &mut [ball(60.)]);
        assert_eq!(man, Some(done));
        let mut balls = [ball(30.)];
        hit_snowman(&mut man, &mut balls);
        assert!(balls[0].burst.is_some() && !man.unwrap().has_head() && man.unwrap().since.is_none());
    }

    #[test]
    fn everyone_plays_and_stays_on_the_ground() {
        let mut crew = [actor(60.), actor(160.), actor(260.), actor(340.)];
        let (mut man, mut balls, mut seed) = (None, Vec::new(), 77);
        let mut seen = Vec::new();
        for tick in 1..9000 {
            advance(&mut crew, Mood::Calm, tick, 400., &mut seed);
            play(&mut crew, &mut man, Mood::Calm, tick, 400., &mut seed);
            snowballs(&mut crew, &mut balls, tick);
            hit_snowman(&mut man, &mut balls);
            for me in &crew {
                assert!((19. ..=381.).contains(&me.x), "{} {:?}", me.x, me.act);
                if !seen.contains(&me.act) {
                    seen.push(me.act);
                }
            }
        }
        for act in [Act::Throw, Act::Snowed, Act::Slide, Act::Catch, Act::Build, Act::Cheer] {
            assert!(seen.contains(&act), "{act:?} never happens");
        }
    }

    #[test]
    #[ignore = "writes preview images"]
    fn preview() {
        let out = PathBuf::from(std::env::var_os("MASCOT_OUT").unwrap());
        let mut frames = Vec::new();
        let built = BUILT / 3;
        for done in [6, 14, 22, 28, 31, built] {
            frames.push(draw_snowman((done, 0, 0)));
        }
        frames.extend([(1, 0), (2, 0), (3, 0), (1, 4), (1, 8)].map(|(style, melt)| draw_snowman((built, style, melt))));
        frames.push(draw(Outfit::Elf, Act::Build, 2, 1., (0., 0.)));
        for (frame, facing) in [(0, 1.), (3, 1.), (8, 1.), (12, -1.)] {
            frames.push(draw(Outfit::Santa, Act::Slide, frame, facing, (0., 0.)));
        }
        for frame in [4, 14, 22, 30] {
            frames.push(draw(Outfit::Parka, Act::Catch, frame, 1., (0., 0.)));
        }
        for frame in [1, 4, 7, 9] {
            frames.push(draw(Outfit::Beanie, Act::Build, frame, -1., (0., 0.)));
        }
        let mut sheet = image::RgbaImage::new((W * 12) as u32, (H * 2) as u32);
        for (f, canvas) in frames.into_iter().enumerate() {
            for (i, ink) in canvas.0.into_iter().enumerate() {
                if let Some([r, g, b]) = ink {
                    let (x, y) = (f % 12 * W + i % W, f / 12 * H + i / W);
                    sheet.put_pixel(x as u32, y as u32, image::Rgba([r, g, b, 255]));
                }
            }
        }
        sheet.save(out.join("snow.png")).unwrap();
    }
}
