//! Animated icons of tool calls. Uses the same Tonal renderer as controls.
//! An icon loops while its tool runs, plays once when it is done or hovered, and rests otherwise.
use super::*;
use snapicon::Icon;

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
            advance(play, now, running, resp.hovered() || resp.has_focus(), glyph.length())
        });
        let began = running || ctx.data(|d| {
            d.get_temp::<Play>(resp.id.with("tool_icon")).is_some_and(|play| play.began == now)
        });
        if began || seconds > 0. {
            ctx.request_repaint_after(std::time::Duration::from_millis(24));
        }
    }
    let icon = match glyph {
        Glyph::Terminal => Icon::Terminal,
        Glyph::File => Icon::FileText,
        Glyph::Pen => Icon::Edit,
        Glyph::Search => Icon::Search,
        Glyph::Earth => Icon::Globe,
        Glyph::Trash => Icon::Trash,
        Glyph::Wrench => Icon::Wrench,
        Glyph::Brain if running => Icon::Thinking,
        Glyph::Brain => Icon::Brain,
        Glyph::Branch => Icon::GitBranch,
    };
    snapicon::paint(ui.painter(), center, icon, size, ink, seconds / glyph.length());
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
