//! Colors for code in messages. A block that is still being written keeps what it has, and only new
//! lines are read.
use crate::{appearance, editor::code, theme, ui::*};
use std::{
    ops::Range,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{HighlightState, Theme},
    parsing::{ParseState, SyntaxReference},
};

static DAY: LazyLock<Theme> = LazyLock::new(|| code::palette(true));
static NIGHT: LazyLock<Theme> = LazyLock::new(|| code::palette(false));
/// Time for one block in one frame. The rest follows in the next ones.
const BUDGET: Duration = Duration::from_millis(3);
const LARGEST: usize = 256 * 1024;
const LONGEST_LINE: usize = 2000;

#[derive(Default)]
struct Block {
    language: String,
    light: bool,
    /// Whole lines that have their colors.
    done: String,
    state: Option<(HighlightState, ParseState)>,
    colors: Vec<(Range<usize>, Color32)>,
    drawn: Option<(u64, Arc<Galley>)>,
}

fn syntax(language: &str) -> Option<&'static SyntaxReference> {
    let word = language.split([',', ' ', '{', ':']).next()?.to_ascii_lowercase();
    let name = match word.as_str() {
        "" | "text" | "txt" | "plain" | "plaintext" | "output" | "console" => return None,
        "ts" | "tsx" | "typescript" | "jsx" | "mjs" | "cjs" | "node" => "js",
        "jsonc" | "json5" | "jsonl" => "json",
        "shell" | "zsh" | "sh" | "powershell" | "ps1" | "pwsh" | "shellscript" => "bash",
        "golang" => "go",
        "csharp" | "c#" => "cs",
        "vue" | "svelte" | "htm" => "html",
        "kotlin" | "kt" => "java",
        "patch" => "diff",
        "c++" | "cc" | "hpp" => "cpp",
        "scss" | "less" => "css",
        other => other,
    };
    code::SYNTAXES.find_syntax_by_token(name)
}

impl Block {
    fn color(&mut self, text: &str, language: &str, deadline: Instant) -> bool {
        let light = theme::is_light();
        if self.language != language || self.light != light || !text.starts_with(&self.done) {
            *self = Self { language: language.to_owned(), light, ..Default::default() };
        }
        let Some(syntax) = syntax(language).filter(|_| text.len() <= LARGEST) else { return true };
        let palette: &'static Theme = if light { &DAY } else { &NIGHT };
        // Without the line that is still being written.
        let from = self.done.len();
        self.colors.retain_mut(|(range, _)| {
            range.end = range.end.min(from);
            range.start < from
        });
        let mut at = from;
        for line in text[from..].split_inclusive('\n') {
            if Instant::now() > deadline {
                return false;
            }
            let whole = line.ends_with('\n');
            let mut lines = match self.state.clone() {
                Some((highlight, parse)) => HighlightLines::from_state(palette, highlight, parse),
                None => HighlightLines::new(syntax, palette),
            };
            if line.len() <= LONGEST_LINE
                && let Ok(tokens) = lines.highlight_line(line, &code::SYNTAXES)
            {
                let mut start = at;
                for (style, token) in tokens {
                    let color = style.foreground;
                    let color = Color32::from_rgb(color.r, color.g, color.b);
                    match self.colors.last_mut() {
                        Some(last) if last.1 == color && last.0.end == start => last.0.end += token.len(),
                        _ => self.colors.push((start..start + token.len(), color)),
                    }
                    start += token.len();
                }
            }
            at += line.len();
            if whole {
                self.state = Some(lines.state());
                self.done.push_str(line);
            }
        }
        true
    }

    fn job(&self, text: &str) -> text::LayoutJob {
        let format = TextFormat {
            font_id: FontId::monospace(appearance::code_text()),
            color: theme::fg(),
            line_height: Some((appearance::code_text() * 1.55).round()),
            ..Default::default()
        };
        let mut job = text::LayoutJob::default();
        let mut at = 0;
        // Black and white are the plain text of the palettes. The theme has its own.
        let plain = if self.light { Color32::BLACK } else { Color32::WHITE };
        for (range, color) in &self.colors {
            let range = range.start.max(at)..range.end.min(text.len());
            if range.is_empty() || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
                continue;
            }
            if range.start > at {
                job.append(&text[at..range.start], 0., format.clone());
            }
            let color = if *color == plain { format.color } else { *color };
            job.append(&text[range.clone()], 0., TextFormat { color, ..format.clone() });
            at = range.end;
        }
        if at < text.len() || text.is_empty() {
            job.append(&text[at..], 0., format);
        }
        job
    }
}

/// The code with its colors, wrapped to `width`. `fade` is for the characters that just arrived.
pub fn layout(ui: &Ui, id: Id, text: &str, language: &str, width: f32, fade: usize) -> Arc<Galley> {
    use std::hash::{Hash, Hasher};
    let block = ui.data_mut(|data| data.get_temp_mut_or_insert_with(id.with("code"), Arc::<Mutex<Block>>::default).clone());
    let mut block = block.lock().unwrap();
    let complete = block.color(text, language, Instant::now() + BUDGET);
    if !complete {
        ui.ctx().request_repaint();
    }
    let mut hasher = std::hash::DefaultHasher::new();
    (text, block.colors.len(), width.to_bits(), appearance::code_text().to_bits()).hash(&mut hasher);
    (theme::fg(), block.light, ui.pixels_per_point().to_bits(), appearance::revision(), fade).hash(&mut hasher);
    let key = hasher.finish();
    if let Some((old, galley)) = &block.drawn
        && *old == key
    {
        return galley.clone();
    }
    let mut job = block.job(text);
    if fade > 0 {
        job = fade_tail(job, fade);
    }
    job.wrap.max_width = width.max(1.);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    block.drawn = (fade == 0 && complete).then(|| (key, galley.clone()));
    galley
}

/// The last `count` characters come in from clear to solid.
pub fn fade_tail(job: text::LayoutJob, count: usize) -> text::LayoutJob {
    const MOST: usize = 60;
    let count = count.min(MOST);
    let total = job.text.chars().count();
    let first = total.saturating_sub(count);
    let mut out = text::LayoutJob { wrap: job.wrap.clone(), keep_trailing_whitespace: job.keep_trailing_whitespace, ..Default::default() };
    let mut index = 0;
    for section in &job.sections {
        let text = &job.text[section.byte_range.start.0..section.byte_range.end.0];
        let mut space = section.leading_space;
        let solid = first.saturating_sub(index);
        let split = text.char_indices().nth(solid).map_or(text.len(), |(at, _)| at);
        if split > 0 {
            out.append(&text[..split], space, section.format.clone());
            space = 0.;
            index += solid.min(text.chars().count());
        }
        for c in text[split..].chars() {
            let part = (total - index) as f32 / (count + 1) as f32;
            let mut format = section.format.clone();
            let clear = 0.12 + 0.88 * part.clamp(0., 1.);
            format.color = format.color.gamma_multiply(clear);
            format.background = format.background.gamma_multiply(clear);
            out.append(c.encode_utf8(&mut [0; 4]), space, format);
            space = 0.;
            index += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn streamed_code_gets_the_same_colors_as_finished_code() {
        let text = "/* a\n comment */\nfn main() {\n    let s = \"xin chào\"; // ok\n}\n";
        let mut whole = Block::default();
        assert!(whole.color(text, "rust", later()));
        let mut streamed = Block::default();
        for (end, _) in text.char_indices().skip(1).chain([(text.len(), ' ')]) {
            assert!(streamed.color(&text[..end], "rust", later()));
            assert_eq!(streamed.job(&text[..end]).text, text[..end]);
        }
        assert!(whole.colors.len() > 5);
        let spread = |block: &Block| -> Vec<Color32> {
            block.colors.iter().flat_map(|(range, color)| range.clone().map(|_| *color)).collect()
        };
        assert_eq!(spread(&whole), spread(&streamed));
        // Another text in the same place starts over.
        assert!(streamed.color("let x = 1;", "js", later()));
        assert_eq!(streamed.job("let x = 1;").text, "let x = 1;");
    }

    #[test]
    fn fading_changes_colors_only() {
        let mut job = text::LayoutJob::default();
        job.append("Chào ", 0., TextFormat { color: Color32::WHITE, ..Default::default() });
        job.append("bạn 🦦", 0., TextFormat { color: Color32::RED, ..Default::default() });
        let faded = fade_tail(job.clone(), 7);
        assert_eq!(faded.text, job.text);
        assert_eq!(faded.sections[0].format.color, Color32::WHITE);
        assert!(faded.sections.last().unwrap().format.color.a() < 80);
        assert_eq!(fade_tail(job, 500).text, faded.text);
    }
}
