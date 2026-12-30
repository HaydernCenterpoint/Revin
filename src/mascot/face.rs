//! The face of an otter in a circle. It blinks, looks around, talks, thinks and works.
use super::*;

/// What the owner of the face is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FaceMood {
    #[default]
    Calm,
    /// It just got something to do, or finished it.
    Happy,
    Think,
    Talk,
    Work,
    /// It waits for the user.
    Ask,
}

/// One held step. Two equal ones look the same.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Step {
    pub head: (f32, f32),
    pub turn: f32,
    pub eyes: Eyes,
    pub look: (f32, f32),
    pub mouth: usize,
    pub mood: FaceMood,
    /// Moves the paws, the lines in the glasses and the hat.
    pub beat: u64,
}

/// A number that looks random but is the same every time.
fn mix(n: u64) -> u64 {
    let n = (n ^ 0x9e37_79b9).wrapping_mul(0xff51_afd7_ed55_8ccd);
    n ^ (n >> 33)
}

fn step(mood: FaceMood, tick: u64, seed: u64) -> Step {
    let tick = tick + seed % 97;
    // A blink every few seconds, sometimes two.
    let (span, at) = (tick / 44, tick % 44);
    let start = 8 + mix(span ^ seed) % 26;
    let blink = (start..start + 2).contains(&at) || mix(span) % 3 == 0 && (start + 4..start + 6).contains(&at);
    let mut out = Step { head: (0., 0.), turn: 0., eyes: if blink { Eyes::Shut } else { Eyes::Open }, look: (0., 0.), mouth: 0, mood, beat: 0 };
    match mood {
        FaceMood::Calm => {
            // It looks somewhere else now and then, and mostly at the user.
            let glance = [(0., 0.), (0., 0.), (-1., 0.), (0., 0.), (1., 0.), (0., -1.)][(mix(tick / 30 + seed) % 6) as usize];
            out.look = glance;
            out.turn = glance.0 * 0.5;
        }
        FaceMood::Happy => {
            out.head.1 = [0., -1., -2., -1., 0., 1.][(tick % 6) as usize];
            out.eyes = Eyes::Joy;
            out.mouth = 1;
        }
        FaceMood::Think => {
            let side = if (tick / 26) % 2 == 0 { 1. } else { -1. };
            out.turn = side * 0.7;
            out.look = (side, -1.);
            out.head = (side, [0., 0., -1., -1.][(tick / 5 % 4) as usize]);
            out.mouth = 2;
        }
        FaceMood::Talk => {
            // Words of a few syllables with a short rest between them.
            let word = tick / 14;
            let long = 9 + mix(word ^ seed) % 4;
            if tick % 14 < long {
                out.mouth = [1, 4, 0, 5, 1, 2][(mix(tick / 2 ^ seed) % 6) as usize];
            }
            out.head.1 = [0., 0., 1., 0.][(tick / 3 % 4) as usize];
            out.turn = [0., 0.4, 0., -0.4][(word % 4) as usize];
        }
        FaceMood::Work => {
            // Its eyes follow the lines it writes.
            out.look = ([-1., -0.4, 0.2, 0.8][(tick / 3 % 4) as usize], 1.);
            out.head.1 = 1.;
            out.mouth = if tick / 40 % 3 == 0 { 2 } else { 0 };
            out.beat = tick / 2;
        }
        FaceMood::Ask => {
            out.head = ([0., 1., 0., -1.][(tick / 4 % 4) as usize], 0.);
            out.look = (0., -0.5);
            out.mouth = if tick / 12 % 2 == 0 { 4 } else { 0 };
            out.beat = tick / 6;
        }
    }
    out
}

/// Paints the face in a circle. Faces that rest only move under the pointer, for long lists.
pub fn face(ui: &Ui, outfit: usize, color: Color32, center: Pos2, radius: f32, mood: FaceMood, rests: bool) {
    face_zoomed(ui, outfit, color, center, radius, mood, rests, 1.);
}

/// Like `face`, stretched to `zoom` for a moment. The drawing stays the same, so this costs nothing.
#[allow(clippy::too_many_arguments)]
pub fn face_zoomed(ui: &Ui, outfit: usize, color: Color32, center: Pos2, radius: f32, mood: FaceMood, rests: bool, zoom: f32) {
    let ctx = ui.ctx();
    let outfit = Outfit::ALL[outfit % Outfit::ALL.len()];
    let still = rests || appearance::motion_scale() <= 0.;
    let tick = (ctx.input(|input| input.time) * FPS) as u64;
    // Two otters next to each other do not blink together.
    let seed = mix(outfit as u64 + (center.y as u64 / 40) * 31);
    let now = if still { Step { eyes: Eyes::Open, ..step(mood, 0, 0) } } else { step(mood, tick, seed) };
    let bounds = Rect::from_center_size(center, Vec2::splat(radius * 2.));
    if !still && ui.is_rect_visible(bounds) {
        // Nothing is drawn again until the face changes.
        let wait = (1..60).find(|next| step(mood, tick + next, seed) != now).unwrap_or(60);
        let slow = if ctx.input(|input| input.focused) { 1. } else { 2. };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait as f64 * slow / FPS));
    }
    // Drawn in the size it has on the screen, so that every edge is sharp.
    let side = ((radius * 2. * ctx.pixels_per_point()).round() as usize).clamp(16, 320);
    let id = Id::unique(("mascot_face", outfit.name(), side, color.to_array(), if rests { (0, 0) } else { (center.x.to_bits(), center.y.to_bits()) }));
    type Slot = (TextureHandle, Step);
    let art = || {
        let image = portrait::draw(outfit, &now, [color.r(), color.g(), color.b()], side);
        ColorImage::from_rgba_unmultiplied([side, side], &image)
    };
    let mut slot = ctx.data(|data| data.get_temp::<Slot>(id)).unwrap_or_else(|| (ctx.load_texture("mascot_face", art(), TextureOptions::LINEAR), now));
    if slot.1 != now {
        slot.0.set(art(), TextureOptions::LINEAR);
        slot.1 = now;
    }
    let place = Rect::from_center_size(center, Vec2::splat(side as f32 / ctx.pixels_per_point() * zoom));
    ui.painter().image(slot.0.id(), place, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    let radius = radius * zoom;
    ui.painter().circle_stroke(center, radius - 0.4, Stroke::new((radius * 0.05).clamp(1., 2.2), color.lerp_to_gamma(Color32::WHITE, 0.25)));
    ctx.data_mut(|data| data.insert_temp(id, slot));
    if mood == FaceMood::Ask {
        let at = center + vec2(0.72, -0.72 - if now.beat % 2 == 0 { 0. } else { 0.08 }) * radius;
        let size = (radius * 0.36).max(5.5);
        ui.painter().circle_filled(at, size, theme::amber());
        ui.painter().text(at, Align2::CENTER_CENTER, "?", semi(size * 1.5), Color32::from_rgb(40, 26, 6));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_is_round_and_moves() {
        for outfit in Outfit::ALL {
            let art = portrait::draw(outfit, &step(FaceMood::Work, 3, 0), [63, 124, 240], 64);
            assert_eq!((art.get_pixel(0, 0)[3], art.get_pixel(63, 63)[3], art.get_pixel(32, 32)[3]), (0, 0, 255), "{}", outfit.name());
            assert_ne!(art, portrait::draw(outfit, &step(FaceMood::Calm, 0, 0), [63, 124, 240], 64));
        }
        let mouths = |mood| (0..60).map(|tick| step(mood, tick, 1).mouth).collect::<std::collections::HashSet<_>>().len();
        assert!(mouths(FaceMood::Talk) > 3);
        assert_eq!(mouths(FaceMood::Calm), 1);
        assert!((0..200).any(|tick| step(FaceMood::Calm, tick, 1).eyes == Eyes::Shut));
    }

    fn table(rows: &[(Outfit, [u8; 3])], looks: &[(FaceMood, u64)], side: usize) -> image::RgbaImage {
        let mut out = image::RgbaImage::new((side * looks.len()) as u32, (side * rows.len()) as u32);
        for (row, (outfit, color)) in rows.iter().enumerate() {
            for (column, (mood, tick)) in looks.iter().enumerate() {
                let art = portrait::draw(*outfit, &step(*mood, *tick, 0), *color, side);
                image::imageops::replace(&mut out, &art, (column * side) as i64, (row * side) as i64);
            }
        }
        out
    }

    /// Rows are outfits in the order of `Outfit::ALL`. Columns are rest, blink and five steps of talking.
    #[test]
    #[ignore = "writes the faces for the web page, which scripts/web_faces.py makes small"]
    fn web_faces() {
        let folder = std::path::PathBuf::from(std::env::var("SITE_OUT").unwrap());
        let people: serde_json::Value = serde_json::from_str(include_str!("../../site/characters.json")).unwrap();
        let rows: Vec<(Outfit, [u8; 3])> = people.as_array().unwrap().iter().map(|person| {
            let outfit = Outfit::ALL.into_iter().find(|outfit| person["outfit"] == outfit.name()).unwrap();
            let color = cogs::COLORS[person["color"].as_u64().unwrap() as usize];
            (outfit, [color.r(), color.g(), color.b()])
        }).collect();
        let blink = (0..60).find(|tick| step(FaceMood::Calm, *tick, 0).eyes == Eyes::Shut).unwrap();
        let mut looks = vec![(FaceMood::Calm, 0), (FaceMood::Calm, blink)];
        looks.extend([0, 2, 4, 6, 8].map(|tick| (FaceMood::Talk, tick)));
        table(&rows, &looks, 132).save(folder.join("otters.png")).unwrap();
    }

    #[test]
    #[ignore = "writes a picture of the faces"]
    fn face_sheet() {
        use FaceMood::*;
        let folder = std::path::PathBuf::from(std::env::var("FACE_OUT").unwrap());
        let colors = cogs::COLORS.map(|c| [c.r(), c.g(), c.b()]);
        let looks = [(Calm, 0), (Talk, 4), (Think, 3), (Work, 3), (Happy, 2)];
        let rows: Vec<_> = Outfit::ALL.into_iter().enumerate().map(|(i, outfit)| (outfit, colors[(i * 5 + 5) % 12])).collect();
        table(&rows[..12], &looks, 150).save(folder.join("faces1.png")).unwrap();
        table(&rows[12..], &looks, 150).save(folder.join("faces2.png")).unwrap();
        table(&rows[..12], &looks, 39).save(folder.join("small.png")).unwrap();
    }
}
