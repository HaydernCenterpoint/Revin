//! Tool calls in a row, shown as one group: a line that says what was done, and the calls below it.
use super::*;
use agent::ChatItem;
use std::collections::BTreeSet;
use toolicon::Glyph;

/// How many of the newest rows stay visible while an agent works.
const LIVE_ROWS: usize = 4;
pub(super) const INDENT: f32 = 22.;

/// Items `start..end` are tool calls and the thoughts between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    pub start: usize,
    pub end: usize,
    /// The agent is still adding to it.
    pub live: bool,
}

/// Groups of at least two calls. A single call needs no summary.
pub(super) fn runs(items: &[ChatItem], working: bool) -> Vec<Run> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < items.len() {
        let inside = |item: &ChatItem| matches!(item, ChatItem::Tool(_) | ChatItem::Thought { .. });
        let long = items[start..].iter().take_while(|item| inside(item)).count();
        let end = start + long;
        let calls = items[start..end].iter().filter(|item| matches!(item, ChatItem::Tool(_)));
        if calls.count() >= 2 {
            out.push(Run { start, end, live: working && end == items.len() });
        }
        start = end + 1;
    }
    out
}

impl Run {
    /// Whether everything shows without the user asking. An opened call keeps its group open.
    pub fn opens_itself(&self, items: &[ChatItem]) -> bool {
        items[self.start..self.end].iter().any(|item| match item {
            ChatItem::Tool(tool) => tool.expanded,
            ChatItem::Thought { expanded, .. } => *expanded,
            _ => false,
        })
    }

    pub fn shows(&self, index: usize, open: bool) -> bool {
        open || self.live && index + LIVE_ROWS >= self.end
    }
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Summary {
    pub text: String,
    pub glyph: Option<Glyph>,
    pub failed: usize,
    pub added: usize,
    pub removed: usize,
}

/// "Edited 2 files, ran 5 commands, read 3 files".
pub(super) fn summarize(items: &[ChatItem]) -> Summary {
    let mut out = Summary::default();
    let (mut edited, mut read) = (BTreeSet::new(), BTreeSet::new());
    let [mut commands, mut searches, mut pages, mut agents, mut other] = [0; 5];
    for item in items {
        let ChatItem::Tool(tool) = item else { continue };
        out.failed += usize::from(tool.status == "failed");
        let name = tool.file.as_ref().map_or(tool.title.as_str(), |file| &file.path);
        match tool.kind.as_str() {
            "edit" | "delete" | "move" => {
                edited.insert(name);
                if let Some((added, removed)) = tool.file.as_ref().and_then(|file| file.counts) {
                    out.added += added;
                    out.removed += removed;
                }
            }
            "read" => {
                read.insert(name);
            }
            "execute" => commands += 1,
            "search" => searches += 1,
            "fetch" => pages += 1,
            "run_subagent" => agents += 1,
            _ => other += 1,
        }
    }
    let parts = [
        ("edited", edited.len(), "file", "files", Glyph::Pen),
        ("ran", commands, "command", "commands", Glyph::Terminal),
        ("read", read.len(), "file", "files", Glyph::File),
        ("searched", searches, "time", "times", Glyph::Search),
        ("opened", pages, "page", "pages", Glyph::Earth),
        ("started", agents, "subagent", "subagents", Glyph::Brain),
        ("used", other, "tool", "tools", Glyph::Wrench),
    ];
    let mut words = Vec::new();
    for (verb, count, one, many, glyph) in parts {
        if count > 0 {
            out.glyph = out.glyph.or(Some(glyph));
            words.push(format!("{verb} {}", count_label(count as u64, one, many)));
        }
    }
    out.text = words.join(", ");
    if let Some(first) = out.text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    out
}

/// The line above a group. Returns whether it was clicked.
pub(super) fn header(ui: &mut Ui, run: &Run, items: &[ChatItem], open: bool) -> bool {
    let summary = summarize(items);
    let (r, resp) = hover_row(ui, 30.);
    let y = r.center().y;
    let ink = if run.live { theme::primary() } else { theme::fg2() };
    let at = pos2(r.left() + 14., y);
    // The newest call says best what is going on.
    let newest = items.iter().rev().find_map(|item| match item {
        ChatItem::Tool(tool) if run.live => Some(Glyph::of(tool)),
        _ => None,
    });
    let glyph = newest.or(summary.glyph).unwrap_or(Glyph::Wrench);
    toolicon::show(ui, at, 16., glyph, ink, &resp, run.live);

    let chevron = theme::sub().gamma_multiply(0.45 + 0.55 * motion::hover(ui.ctx(), &resp));
    art::chevron(ui.painter(), pos2(r.right() - 14., y), chat::chevron_dir(ui, &resp, open), chevron);
    let mut end = r.right() - 28.;
    let mut note = |text: String, ink: Color32| {
        let font = FontId::proportional(12.);
        let shown = ui.painter().text(pos2(end, y), Align2::RIGHT_CENTER, text, font, ink);
        end = shown.left() - 7.;
    };
    if summary.failed > 0 {
        note(format!("{} failed", summary.failed), theme::red());
    }
    if summary.added + summary.removed > 0 {
        note(format!("-{}", summary.removed), theme::red());
        note(format!("+{}", summary.added), theme::green());
    }
    let left = pos2(r.left() + 30., y);
    centered_label(ui, left, &summary.text, semi(13.), theme::fg(), (end - left.x - 4.).max(20.));
    resp.on_hover_text(if open { "Hide the steps" } else { "Show every step" }).clicked()
}

/// The command of a call, or its input when that is not a plain command.
fn command(input: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(input).ok()?;
    let command = &value["command"];
    if let Some(text) = command.as_str() {
        return Some(text.to_owned());
    }
    let words: Vec<&str> = command.as_array()?.iter().filter_map(serde_json::Value::as_str).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// A diff says all about an edit, so its raw input would only repeat it.
fn is_diff(output: &str) -> bool {
    output.lines().take(200).any(|line| line.starts_with("@@") || line.starts_with("+++ "))
}

/// What a call was given and what came back.
pub(super) fn details(ui: &mut Ui, tool: &agent::ToolCallState) {
    const LINES: usize = 120;
    let code = |text: &str, ink: Color32| RichText::new(text).monospace().size(12.).color(ink);
    let diff = is_diff(&tool.output);
    Frame::new()
        .fill(theme::surface_alt())
        .stroke(Stroke::new(1., theme::border_subtle()))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            let given = match command(&tool.input) {
                Some(command) => Some(command),
                None if diff => None,
                None => Some(tool.input.clone()).filter(|input| !input.is_empty()),
            };
            if let Some(given) = &given {
                ui.add(Label::new(code(given, theme::fg())).wrap().selectable(true));
            }
            if tool.output.is_empty() {
                return;
            }
            if given.is_some() {
                ui.add_space(5.);
                let line = ui.available_rect_before_wrap();
                ui.painter()
                    .hline(line.left()..=line.right(), line.top(), Stroke::new(1., theme::border_subtle()));
                ui.add_space(7.);
            }
            // The end of a command's output is where the result is.
            let count = tool.output.lines().count();
            let from_end = tool.kind == "execute" || !tool.live.is_empty();
            let skip = if from_end { count.saturating_sub(LINES) } else { 0 };
            if skip > 0 {
                let hidden = count_label(skip as u64, "earlier line", "earlier lines");
                ui.label(RichText::new(hidden).size(11.5).color(theme::sub()));
            }
            for line in tool.output.lines().skip(skip).take(LINES) {
                let ink = if diff { chat::diff_color(line) } else { theme::fg2() };
                let changed = diff
                    && (line.starts_with('+') && !line.starts_with("+++")
                        || line.starts_with('-') && !line.starts_with("---"));
                if !changed {
                    ui.add(Label::new(code(line, ink)).wrap());
                    continue;
                }
                let font = FontId::new(12., FontFamily::Monospace);
                let galley = ui.painter().layout(line.to_owned(), font, ink, ui.available_width());
                let size = vec2(ui.available_width(), galley.size().y);
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let back = r.expand2(vec2(6., 1.));
                ui.painter().rect_filled(back, 2, ink.gamma_multiply(0.1));
                ui.painter().galley(r.min, galley, ink);
            }
            if !from_end && count > LINES {
                let hidden = count_label((count - LINES) as u64, "more line", "more lines");
                ui.label(RichText::new(hidden).size(11.5).color(theme::sub()));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(kind: &str, title: &str, status: &str) -> ChatItem {
        ChatItem::Tool(agent::ToolCallState {
            id: String::new(),
            title: title.into(),
            kind: kind.into(),
            status: status.into(),
            live: String::new(),
            input: String::new(),
            output: String::new(),
            expanded: false,
            file: None,
        })
    }

    fn thought() -> ChatItem {
        ChatItem::Thought { text: "Hm".into(), expanded: false }
    }

    #[test]
    fn calls_between_messages_form_groups() {
        let items = [
            ChatItem::User("go".into()),
            thought(),
            call("read", "a", "completed"),
            thought(),
            call("read", "b", "completed"),
            ChatItem::Assistant("found it".into()),
            call("execute", "c", "completed"),
            ChatItem::Assistant("now".into()),
            call("edit", "d", "completed"),
            call("execute", "e", "in_progress"),
        ];
        let run = |start, end, live| Run { start, end, live };
        assert_eq!(runs(&items, true), [run(1, 5, false), run(8, 10, true)]);
        assert_eq!(runs(&items, false)[1], run(8, 10, false));
        assert!(runs(&items[5..8], true).is_empty());
    }

    #[test]
    fn a_working_group_shows_its_newest_rows() {
        let run = Run { start: 10, end: 30, live: true };
        let shown: Vec<usize> = (10..30).filter(|i| run.shows(*i, false)).collect();
        assert_eq!(shown, [26, 27, 28, 29]);
        assert!((10..30).all(|i| run.shows(i, true)));
        let done = Run { live: false, ..run };
        assert!(!(10..30).any(|i| done.shows(i, false)));
    }

    #[test]
    fn the_summary_counts_files_once_and_names_failures() {
        let mut items = vec![
            call("read", "a.rs", "completed"),
            call("read", "a.rs", "completed"),
            thought(),
            call("execute", "cargo test", "failed"),
            call("execute", "cargo test", "completed"),
            call("edit", "b.rs", "completed"),
        ];
        if let ChatItem::Tool(tool) = &mut items[5] {
            tool.file = Some(agent::ToolFile { path: "b.rs".into(), counts: Some((7, 2)) });
        }
        let sum = summarize(&items);
        assert_eq!(sum.text, "Edited 1 file, ran 2 commands, read 1 file");
        assert_eq!((sum.failed, sum.added, sum.removed), (1, 7, 2));
        assert_eq!(sum.glyph, Some(Glyph::Pen));
    }

    #[test]
    fn commands_are_shown_without_json() {
        assert_eq!(command(r#"{"command":"ls -la","timeout":5}"#).as_deref(), Some("ls -la"));
        assert_eq!(command(r#"{"command":["git","status"]}"#).as_deref(), Some("git status"));
        assert_eq!(command(r#"{"path":"a"}"#), None);
        assert_eq!(command("plain"), None);
        assert!(is_diff("--- a\n+++ b\n@@ -1 +1 @@") && !is_diff("+1 passed"));
    }
}
