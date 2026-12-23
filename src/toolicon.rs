//! Animated icons of tool calls. Shapes and motion follow lucide-animated.com.
//! An icon loops while its tool runs, plays once when it is done or hovered, and rests otherwise.
use super::*;
use toolicon_data::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    Terminal,
    File,
    Pen,
    Search,
    Earth,
    Trash,
    Wrench,
    Brain,
    Branch,
}

/// How a line looks at one moment. `from..to` is the part of it that is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    from: f32,
    to: f32,
    alpha: f32,
    shift: Vec2,
    degrees: f32,
    scale: f32,
    origin: Pos2,
}

const REST: Pose = Pose {
    from: 0.,
    to: 1.,
    alpha: 1.,
    shift: Vec2::ZERO,
    degrees: 0.,
    scale: 1.,
    origin: pos2(12., 12.),
};

/// Evenly spaced keyframes with an ease in and out between them.
fn keys(keys: &[f32], t: f32) -> f32 {
    let at = t.clamp(0., 1.) * (keys.len() - 1) as f32;
    let i = (at as usize).min(keys.len() - 2);
    let u = at - i as f32;
    keys[i] + (keys[i + 1] - keys[i]) * u * u * (3. - 2. * u)
}

/// Draws the line in from its end, like a `pathLength` of 0 to 1 with a `pathOffset` of 1 to 0.
fn drawn(t: f32) -> Pose {
    let t = keys(&[0., 1.], t);
    Pose { from: 1. - t, alpha: (t * 4.).min(1.), ..REST }
}

impl Glyph {
    pub fn of(tool: &agent::ToolCallState) -> Self {
        let words = tool.title.trim_start_matches(|c: char| !c.is_alphanumeric());
        match tool.kind.as_str() {
            "execute" => {
                let command = words.strip_prefix("Run ").or_else(|| words.strip_prefix("Ran "));
                let command = command.unwrap_or(words).trim_start_matches('`');
                if command == "git" || command.starts_with("git ") { Self::Branch } else { Self::Terminal }
            }
            "read" => Self::File,
            "edit" | "move" => Self::Pen,
            "delete" => Self::Trash,
            "search" => Self::Search,
            "fetch" => Self::Earth,
            "think" | "run_subagent" => Self::Brain,
            _ => Self::Wrench,
        }
    }

    fn lines(self) -> Lines {
        match self {
            Self::Terminal => TERMINAL,
            Self::File => FILE,
            Self::Pen => PEN,
            Self::Search => SEARCH,
            Self::Earth => EARTH,
            Self::Trash => TRASH,
            Self::Wrench => WRENCH,
            Self::Brain => BRAIN,
            Self::Branch => BRANCH,
        }
    }

    /// Seconds of one play.
    fn length(self) -> f32 {
        match self {
            Self::Terminal => 0.8,
            Self::File | Self::Brain => 1.4,
            Self::Pen => 0.6,
            Self::Search => 1.,
            Self::Earth => 1.2,
            Self::Trash => 0.6,
            Self::Wrench => 1.05,
            Self::Branch => 0.9,
        }
    }

    /// Where line `i` is, `s` seconds into a play.
    fn pose(self, i: usize, s: f32) -> Pose {
        let t = s / self.length();
        if !(0. ..1.).contains(&t) || s == 0. {
            return REST;
        }
        match self {
            Self::Terminal if i == 1 => Pose { alpha: (1. - 2. * t).abs(), ..REST },
            Self::Terminal => REST,
            Self::File => {
                let scale = keys(&[1., 1.05, 1.05, 1.05, 1.], t);
                let gone = match i {
                    0 | 1 => 0.,
                    _ => keys(&[0., 1., 0.], (s - [0.3, 0.5, 0.7][i - 2]) / 0.7),
                };
                Pose { to: 1. - gone, scale, ..REST }
            }
            Self::Pen if i == 0 => REST,
            Self::Pen => Pose {
                shift: vec2(keys(&[0., -1., 1.5, 0.], t), keys(&[0., 1.5, -1., 0.], t)),
                degrees: keys(&[0., -0.5, 0.5, 0.], t),
                ..REST
            },
            Self::Search => Pose {
                shift: vec2(keys(&[0., 0., -3., 0.], t), keys(&[0., -4., 0., 0.], t)),
                ..REST
            },
            Self::Earth if i == 3 => drawn((s - 0.1) / 0.3),
            Self::Earth => drawn((s - 0.5) / 0.7),
            Self::Trash => {
                let y = if i < 2 { -1.1 } else { 0.6 };
                Pose { shift: vec2(0., keys(&[0., y, y, 0.], t)), ..REST }
            }
            Self::Wrench => {
                // The turns are not evenly spaced: 0, 12, -14, 4 and 0 degrees.
                const TURNS: [(f32, f32); 5] = [(0., 0.), (0.42, 12.), (0.68, -14.), (0.88, 4.), (1., 0.)];
                let k = TURNS.windows(2).find(|k| t <= k[1].0).unwrap_or(&TURNS[3..]);
                let u = (t - k[0].0) / (k[1].0 - k[0].0);
                Pose { degrees: keys(&[k[0].1, k[1].1], u), origin: pos2(19.8, 4.), ..REST }
            }
            Self::Brain => {
                let (length, offset) = match i {
                    0 => (0.4, 0.25),
                    1 | 5 | 7 => (0.5, 0.25),
                    2 | 3 => (0.8, 0.07),
                    _ => (1., 0.),
                };
                let from = keys(&[0., offset, 0.], t);
                Pose { from, to: from + keys(&[1., length, 1.], t), scale: keys(&[1., 1.08, 1.], t), ..REST }
            }
            Self::Branch => drawn((s - [0., 0.2, 0.4, 0.2][i]) / 0.4),
        }
    }
}

/// The points between two shares of a line's length.
fn cut(line: &[Pos2], from: f32, to: f32) -> Vec<Pos2> {
    if from <= 0. && to >= 1. {
        return line.to_vec();
    }
    let total: f32 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
    let (from, to) = (from * total, to * total);
    let (mut out, mut done) = (Vec::new(), 0.);
    for p in line.windows(2) {
        let long = p[0].distance(p[1]);
        let (a, b) = ((from - done).max(0.), (to - done).min(long));
        if a < b {
            let at = |d: f32| p[0] + (p[1] - p[0]) * (d / long);
            if out.is_empty() {
                out.push(at(a));
            }
            out.push(at(b));
        }
        done += long;
    }
    out
}

fn paint(p: &Painter, center: Pos2, size: f32, glyph: Glyph, ink: Color32, seconds: f32) {
    let unit = size / 24.;
    for (i, line) in glyph.lines().iter().enumerate() {
        let pose = glyph.pose(i, seconds);
        let (sin, cos) = pose.degrees.to_radians().sin_cos();
        let place = |[x, y]: [f32; 2]| {
            let v = (pos2(x, y) - pose.origin) * pose.scale;
            let turned = vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
            center + (pose.origin + turned + pose.shift - pos2(12., 12.)) * unit
        };
        let points: Vec<Pos2> = line.iter().map(|point| place(*point)).collect();
        let points = cut(&points, pose.from, pose.to);
        if points.len() > 1 && pose.alpha > 0.01 {
            let stroke = Stroke::new((2. * unit).max(1.2), ink.gamma_multiply(pose.alpha));
            p.add(Shape::line(points, stroke));
        }
    }
}

/// When the current play began, and what the icon saw last.
#[derive(Clone, Copy)]
struct Play {
    began: f64,
    running: bool,
    hovered: bool,
}

/// A short rest between two plays of a running tool keeps it calm.
const PAUSE: f32 = 0.35;

/// Seconds into the current play, or 0 at rest.
fn advance(play: &mut Play, now: f64, running: bool, hovered: bool, length: f32) -> f32 {
    let over = (now - play.began) as f32 >= length;
    let starts = running && !play.running;
    let ends = !running && play.running;
    if starts || (ends || hovered && !play.hovered) && over {
        play.began = now;
    }
    *play = Play { began: play.began, running, hovered };
    let s = (now - play.began) as f32;
    if running {
        s % (length + PAUSE)
    } else if s < length {
        s
    } else {
        0.
    }
}

pub fn show(ui: &Ui, center: Pos2, size: f32, glyph: Glyph, ink: Color32, resp: &Response, running: bool) {
    let mut seconds = 0.;
    if appearance::motion_scale() > 0. {
        let ctx = ui.ctx();
        let now = ui.input(|i| i.time);
        seconds = ctx.data_mut(|d| {
            let rest = Play { began: f64::MIN, running: false, hovered: false };
            let play = d.get_temp_mut_or_insert_with(resp.id.with("tool_icon"), || rest);
            advance(play, now, running, resp.hovered(), glyph.length())
        });
        let began = running || ctx.data(|d| {
            d.get_temp::<Play>(resp.id.with("tool_icon")).is_some_and(|play| play.began == now)
        });
        if began || seconds > 0. {
            ctx.request_repaint();
        }
    }
    paint(ui.painter(), center, size, glyph, ink, seconds);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Glyph; 9] = [
        Glyph::Terminal,
        Glyph::File,
        Glyph::Pen,
        Glyph::Search,
        Glyph::Earth,
        Glyph::Trash,
        Glyph::Wrench,
        Glyph::Brain,
        Glyph::Branch,
    ];

    #[test]
    fn icons_stay_in_their_box_and_end_at_rest() {
        for glyph in ALL {
            assert!(!glyph.lines().is_empty());
            for (i, line) in glyph.lines().iter().enumerate() {
                assert!(line.len() > 1, "{glyph:?} {i}");
                assert!(line.iter().flatten().all(|v| (0. ..=24.).contains(v)), "{glyph:?} {i}");
                assert_eq!(glyph.pose(i, 0.), REST);
                assert_eq!(glyph.pose(i, glyph.length()), REST);
                let mut last = glyph.pose(i, glyph.length() * 0.999);
                last.origin = REST.origin;
                assert!(last.shift.length() < 0.1 && last.degrees.abs() < 0.1 && last.alpha > 0.9, "{glyph:?} {i}");
                assert!(last.from < 0.05 && last.to > 0.95, "{glyph:?} {i} {last:?}");
            }
            let moves = (1..20).any(|k| {
                let s = glyph.length() * k as f32 / 20.;
                (0..glyph.lines().len()).any(|i| glyph.pose(i, s) != REST)
            });
            assert!(moves, "{glyph:?} never moves");
        }
    }

    #[test]
    fn an_icon_loops_while_running_and_plays_once_after() {
        let mut play = Play { began: f64::MIN, running: false, hovered: false };
        assert_eq!(advance(&mut play, 10., false, false, 1.), 0.);
        assert_eq!(advance(&mut play, 11., true, false, 1.), 0.);
        assert!((advance(&mut play, 11.5, true, false, 1.) - 0.5).abs() < 1e-4);
        assert!((advance(&mut play, 12.85, true, false, 1.) - 0.5).abs() < 1e-3);
        // It ends: one more play, then rest.
        assert_eq!(advance(&mut play, 13., false, false, 1.), 0.);
        assert!(advance(&mut play, 13.4, false, false, 1.) > 0.3);
        assert_eq!(advance(&mut play, 14.1, false, false, 1.), 0.);
        // Hovering plays once, however long the pointer stays.
        advance(&mut play, 20., false, true, 1.);
        assert!(advance(&mut play, 20.5, false, true, 1.) > 0.4);
        assert_eq!(advance(&mut play, 22., false, true, 1.), 0.);
    }

    #[test]
    fn lines_are_cut_by_length() {
        let line = [pos2(0., 0.), pos2(4., 0.), pos2(4., 4.)];
        assert_eq!(cut(&line, 0.25, 0.75), [pos2(2., 0.), pos2(4., 0.), pos2(4., 2.)]);
        assert_eq!(cut(&line, 0., 1.), line);
        assert!(cut(&line, 1., 1.).is_empty());
    }

    #[test]
    #[ignore = "writes a preview image"]
    fn preview() {
        use resvg::{tiny_skia, usvg};
        let mut svg = String::new();
        for (row, glyph) in ALL.into_iter().enumerate() {
            for column in 0..12 {
                let s = glyph.length() * column as f32 / 12.;
                for (i, line) in glyph.lines().iter().enumerate() {
                    let pose = glyph.pose(i, s);
                    let line: Vec<Pos2> = line.iter().map(|[x, y]| pos2(*x, *y)).collect();
                    let points = cut(&line, pose.from, pose.to);
                    let points: Vec<String> = points.iter().map(|p| format!("{},{}", p.x, p.y)).collect();
                    svg += &format!(
                        "<g transform='translate({} {}) translate({} {}) rotate({}) scale({}) translate({} {})'><polyline points='{}' opacity='{}'/></g>",
                        column * 30 + 3, row * 30 + 3,
                        pose.origin.x + pose.shift.x, pose.origin.y + pose.shift.y, pose.degrees, pose.scale,
                        -pose.origin.x, -pose.origin.y, points.join(" "), pose.alpha,
                    );
                }
            }
        }
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='1440' height='1080' viewBox='0 0 360 270'><rect width='360' height='270' fill='#141c33'/><g fill='none' stroke='#dbe6ff' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'>{svg}</g></svg>");
        let tree = usvg::Tree::from_str(&svg, &Default::default()).unwrap();
        let mut picture = tiny_skia::Pixmap::new(1440, 1080).unwrap();
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut picture.as_mut());
        picture.save_png(std::env::var("ICON_OUT").unwrap()).unwrap();
    }
}
