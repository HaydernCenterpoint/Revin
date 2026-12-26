//! How an agent's reasoning is shown: titled steps on a rail, and a label that now and then jokes.
use super::*;

/// One step of reasoning. Models usually write a bold title and then a paragraph.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) struct Step<'a> {
    pub title: &'a str,
    pub body: &'a str,
}

/// The next bold title at or after `from`: a `**…**` that ends its line and starts a line or
/// follows the end of a sentence. Streamed steps often arrive glued to the previous one.
fn next_title(text: &str, from: usize) -> Option<(usize, usize)> {
    let mut at = from;
    while let Some(found) = text[at..].find("**") {
        let start = at + found;
        let line_end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let line = text[start..line_end].trim_end();
        let before = text[..start].trim_end_matches([' ', '\t']).chars().next_back();
        let opens = before.is_none_or(|c| c == '\n' || ".!?:)\"'".contains(c));
        let inner = line.strip_prefix("**").and_then(|s| s.strip_suffix("**"));
        if opens && inner.is_some_and(|s| !s.is_empty() && s.len() <= 120 && !s.contains("**")) {
            return Some((start, start + line.len()));
        }
        // Skip this pair of markers, which is ordinary emphasis.
        at = text[start + 2..line_end]
            .find("**")
            .map_or(line_end, |i| start + 2 + i + 2);
        if at >= text.len() {
            break;
        }
    }
    None
}

pub(super) fn steps(text: &str) -> Vec<Step<'_>> {
    fn push<'a>(out: &mut Vec<Step<'a>>, title: &'a str, body: &'a str) {
        let step = Step { title, body };
        // Some agents send the last step twice.
        if !(title.is_empty() && body.is_empty()) && out.last() != Some(&step) {
            out.push(step);
        }
    }
    let mut out = Vec::new();
    let Some(mut title) = next_title(text, 0) else {
        for body in text.split("\n\n").map(str::trim) {
            push(&mut out, "", body);
        }
        return out;
    };
    push(&mut out, "", text[..title.0].trim());
    loop {
        let next = next_title(text, title.1);
        let end = next.map_or(text.len(), |n| n.0);
        let name = text[title.0 + 2..title.1 - 2].trim();
        push(&mut out, name, text[title.1..end].trim());
        match next {
            Some(n) => title = n,
            None => return out,
        }
    }
}

/// One line that says what a step is about, without Markdown markers.
pub(super) fn summary(step: Step) -> String {
    let source = if step.title.is_empty() { step.body } else { step.title };
    source
        .lines()
        .next()
        .unwrap_or_default()
        .replace("**", "")
        .replace(['`', '*'], "")
}

const JOKES: [&str; 24] = [
    "Asking the rubber duck",
    "Blaming the cache",
    "Convincing the borrow checker",
    "Reading the docs, for once",
    "Counting semicolons",
    "Untangling spaghetti",
    "Pretending this was easy",
    "Negotiating with the compiler",
    "Looking busy",
    "Feeding the hamsters",
    "Warming up the GPU",
    "Looking for the missing bracket",
    "Naming things, the hard part",
    "Turning it off and on again",
    "Consulting a very old forum post",
    "Making tea",
    "Staring at the ceiling",
    "Googling it, discreetly",
    "Having a shower thought",
    "Petting the office cat",
    "Doing the math on a napkin",
    "Wondering who wrote this. It was me",
    "Moving fast, breaking nothing",
    "Summoning extra braincells",
];
const SLOT: f64 = 5.;

/// The label while an agent works. About one slot in three jokes; the rest stay plain.
pub(super) fn label(plain: &str, elapsed: f64, seed: u64) -> &str {
    let slot = (elapsed / SLOT).max(0.) as u64;
    // The first seconds are always plain, so short turns read normally.
    if slot == 0 {
        return plain;
    }
    let mut x = slot.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ seed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 32;
    if x % 3 == 0 { JOKES[(x / 3) as usize % JOKES.len()] } else { plain }
}

/// Text with a soft light passing over it. Returns where it ends.
pub(super) fn shimmer(ui: &Ui, at: Pos2, text: &str, font: FontId, time: f64) -> f32 {
    let (dim, bright) = (theme::sub(), theme::fg());
    let count = text.chars().count().max(1) as f32;
    let light = ((time / 1.9).fract() as f32) * (count + 16.) - 8.;
    let mut job = epaint::text::LayoutJob::default();
    for (i, c) in text.chars().enumerate() {
        let near = (1. - (i as f32 - light).abs() / 6.).clamp(0., 1.);
        let color = dim.lerp_to_gamma(bright, 0.35 + 0.65 * near * near);
        let format = epaint::text::TextFormat {
            font_id: font.clone(),
            color,
            ..Default::default()
        };
        job.append(c.encode_utf8(&mut [0; 4]), 0., format);
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let size = galley.size();
    ui.painter().galley(at - vec2(0., size.y * 0.5), galley, bright);
    at.x + size.x
}

/// The steps on a rail. Titles stand out and the text below them stays quiet.
///
/// `fade` is set while the text is coming in, to the characters that are new.
pub(super) fn show(ui: &mut Ui, text: &str, live: bool, fade: Option<usize>) {
    const RAIL: f32 = 10.;
    let steps = steps(text);
    let count = steps.len();
    let time = ui.input(|i| i.time);
    ui.add_space(2.);
    for (i, step) in steps.into_iter().enumerate() {
        let active = live && i + 1 == count;
        let top = ui.cursor().top();
        let left = ui.cursor().left();
        ui.horizontal_top(|ui| {
            ui.add_space(RAIL * 2. + 6.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.;
                if !step.title.is_empty() {
                    ui.add(
                        Label::new(
                            RichText::new(step.title.replace(['`', '*'], ""))
                                .font(semi(13.))
                                .color(theme::fg()),
                        )
                        .wrap()
                        .selectable(true),
                    );
                }
                if !step.body.is_empty() {
                    match fade.filter(|_| i + 1 == count) {
                        Some(fade) => chat_markdown::show_live(ui, step.body, theme::fg2(), fade),
                        None => chat_markdown::show(ui, step.body, theme::fg2()),
                    }
                }
            });
        });
        let bottom = ui.cursor().top();
        let dot = pos2(left + RAIL, top + 10.);
        let p = ui.painter();
        if i + 1 < count {
            p.line_segment(
                [dot + vec2(0., 8.), pos2(dot.x, bottom + 10.)],
                Stroke::new(1.2, theme::border()),
            );
        }
        if active {
            let pulse = 0.5 + 0.5 * ((time * 4.).sin() as f32);
            p.circle_filled(dot, 5. + 2. * pulse, theme::accent().gamma_multiply(0.22));
            p.circle_filled(dot, 3.4, theme::accent());
        } else if step.title.is_empty() {
            p.circle_filled(dot, 2.2, theme::sub());
        } else {
            p.circle_stroke(dot, 3.4, Stroke::new(1.4, theme::accent().gamma_multiply(0.8)));
        }
        ui.add_space(11.);
    }
}

/// The end of a thought, a few lines high, while it is being written. It closes when the thought is
/// over.
pub(super) fn peek(ui: &mut Ui, id: Id, text: &str, live: bool, fade: usize) {
    const TALL: f32 = 66.;
    let open = ui.ctx().animate_bool_with_time(id.with("open"), live, 0.24);
    if open <= 0. {
        return;
    }
    let body = steps(text).last().map_or("", |step| step.body);
    // Only the last lines are in view, so only they are laid out.
    let mut from = body.len().saturating_sub(1200);
    while !body.is_char_boundary(from) {
        from += 1;
    }
    if from > 0 {
        from += body[from..].find('\n').map_or(0, |at| at + 1);
    }
    let known = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.);
    let tall = ui.ctx().animate_value_with_time(id.with("tall"), known.min(TALL), 0.16);
    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall * open), Sense::hover());
    let inner = slot.with_min_x(slot.left() + 30.);
    let top = inner.bottom() - ui.ctx().animate_value_with_time(id.with("top"), known, 0.16);
    let area = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width() - 8., 10_000.));
    let mut lines = ui.new_child(UiBuilder::new().id_salt(id).max_rect(area));
    lines.shrink_clip_rect(slot);
    lines.multiply_opacity(open * 0.85);
    chat_markdown::show_live(&mut lines, &body[from..], theme::sub(), fade);
    let height = if body.is_empty() { 0. } else { lines.min_size().y + 4. };
    ui.data_mut(|data| data.insert_temp(id, height));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_split_steps_even_when_glued_to_a_sentence() {
        let text = "**Defining Capabilities**\n\nI can *do* it.\n\n**Taking Ownership**\n\nFrom ticket to PR.**Clarifying**\n\nSame.\n\n**Clarifying**\n\nSame.";
        let got: Vec<_> = steps(text).iter().map(|s| (s.title, s.body)).collect();
        assert_eq!(
            got,
            [
                ("Defining Capabilities", "I can *do* it."),
                ("Taking Ownership", "From ticket to PR."),
                ("Clarifying", "Same."),
            ]
        );
        assert_eq!(summary(steps(text)[0]), "Defining Capabilities");
    }

    #[test]
    fn plain_text_and_unfinished_titles_are_kept() {
        let got = steps("First, look at **this file** and go.\n\nThen `run` it.");
        assert_eq!(got.len(), 2);
        assert_eq!(summary(got[0]), "First, look at this file and go.");
        assert_eq!(summary(got[1]), "Then run it.");
        assert_eq!(steps("**Half a tit")[0].body, "**Half a tit");
        assert_eq!(steps("Tiếng Việt.**Ý tưởng**\nđược")[1].title, "Ý tưởng");
        assert!(steps("  \n").is_empty());
    }

    #[test]
    fn jokes_are_occasional_and_steady_within_a_slot() {
        let jokes = (0..600)
            .filter(|&i| label("Thinking", i as f64 * SLOT, 7) != "Thinking")
            .count();
        assert!((120..280).contains(&jokes), "{jokes}");
        assert_eq!(label("Thinking", 4., 7), "Thinking");
        assert_eq!(label("Thinking", 11., 7), label("Thinking", 14.9, 7));
    }
}
