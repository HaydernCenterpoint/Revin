//! Makes streamed text calm to read: words arrive at an even pace, and Markdown that is only half
//! written does not show its markers or jump between shapes.
use crate::ui::Context;
use std::borrow::Cow;

/// How much of the newest message is on screen. Agents send text in bursts; this spreads them out.
#[derive(Default)]
pub struct Reveal {
    item: Option<usize>,
    /// Bytes shown, and bytes that have finished fading in.
    shown: f64,
    settled: f64,
    at: f64,
    /// The last frame the messages were on screen.
    seen: f64,
}

impl Reveal {
    /// Call once a frame, before the messages. `last` is the last message if text is being written
    /// to it, and its length.
    pub fn follow(&mut self, now: f64, last: Option<(usize, usize)>) {
        // Not drawn for a while: the user was elsewhere, and what came in is not news to animate.
        let away = now - self.seen > 0.5;
        self.seen = now;
        match last {
            Some((item, len)) if self.item != Some(item) => {
                self.item = Some(item);
                self.shown = if away { len as f64 } else { 0. };
                self.settled = self.shown;
            }
            Some((_, len)) if away => {
                self.shown = len as f64;
                self.settled = self.shown;
            }
            None if away => self.item = None,
            _ => {}
        }
        if away {
            self.at = now;
        }
    }

    /// Bytes of message `item` to draw, and how many of the last ones are still fading in. `None`
    /// when all of it is there.
    pub fn cut(&mut self, ctx: &Context, now: f64, item: usize, text: &str, live: bool, motion: bool) -> Option<(usize, usize)> {
        if self.item != Some(item) {
            return None;
        }
        let len = text.len() as f64;
        let dt = (now - self.at).clamp(0., 0.05);
        self.at = now;
        // The further behind, the faster. Once the agent is done, the rest follows quickly.
        let left = (len - self.shown).max(0.);
        let speed = if live { 45. + left * 5. } else { 300. + left * 12. };
        self.shown = if motion { (self.shown + speed * dt).min(len) } else { len };
        self.settled = self.settled.min(self.shown);
        self.settled += (self.shown - self.settled) * (1. - (-dt * 8.).exp());
        if self.shown - self.settled < 0.7 || !motion {
            self.settled = self.shown;
        }
        if self.shown >= len && self.settled >= len {
            if !live {
                self.item = None;
                return None;
            }
        } else {
            ctx.request_repaint();
        }
        let mut end = self.shown as usize;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut old = (self.settled as usize).min(end);
        while !text.is_char_boundary(old) {
            old -= 1;
        }
        Some((end, text[old..end].chars().count()))
    }
}

/// The fence that a line opens: its character and length.
fn fence(line: &str) -> Option<(u8, usize)> {
    let line = line.trim_start();
    let mark = *line.as_bytes().first().filter(|c| matches!(c, b'`' | b'~'))?;
    let len = line.bytes().take_while(|c| *c == mark).count();
    (len >= 3 && !(mark == b'`' && line[len..].contains('`'))).then_some((mark, len))
}

fn closes(line: &str, (mark, len): (u8, usize)) -> bool {
    let line = line.trim();
    line.len() >= len && line.bytes().all(|c| c == mark)
}

/// Whether the text ends inside a fenced block.
pub fn in_fence(text: &str) -> bool {
    let mut open = None;
    for line in text.lines() {
        open = match open {
            Some(mark) if closes(line, mark) => None,
            None => fence(line),
            open => open,
        };
    }
    open.is_some()
}

fn list_item(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &line.as_bytes()[digits..];
    if digits > 0 {
        digits < 10 && matches!(rest.first(), Some(b'.' | b')'))
    } else {
        matches!(rest, [b'-' | b'+' | b'*', next, ..] if next.is_ascii_whitespace()) || matches!(rest, [b'-' | b'+' | b'*'])
    }
}

/// Splits Markdown between blocks that do not depend on each other, so that only the one being
/// written has to be read again. When in doubt, blocks stay together.
pub fn segments(text: &str) -> Vec<&str> {
    let tied = |line: &str| {
        let line = line.trim_start();
        line.starts_with('[') && line.contains("]:")
            || line.starts_with('<')
                && ["<!", "<?", "<pre", "<script", "<style", "<textarea"]
                    .iter()
                    .any(|tag| line.get(..tag.len()).is_some_and(|start| start.eq_ignore_ascii_case(tag)))
    };
    let mut out = Vec::new();
    let (mut start, mut at, mut blank, mut open) = (0, 0, false, None);
    for line in text.split_inclusive('\n') {
        let empty = line.trim().is_empty();
        match open {
            Some(mark) if closes(line, mark) => open = None,
            Some(_) => {}
            None => {
                if tied(line) {
                    // Link definitions and raw HTML reach across blank lines.
                    return vec![text];
                }
                if blank && !empty && !line.starts_with([' ', '\t']) && !list_item(line) && !text[start..at].trim().is_empty() {
                    out.push(&text[start..at]);
                    start = at;
                }
                open = fence(line);
            }
        }
        blank = empty && open.is_none();
        at += line.len();
    }
    out.push(&text[start..]);
    out
}

/// Finishes what is only half written at the end of `text`, or leaves it out until there is more.
pub fn mend(text: &str) -> Cow<'_, str> {
    let line_at = text.rfind('\n').map_or(0, |at| at + 1);
    let line = &text[line_at..];
    let bare = line.trim();
    if in_fence(text) {
        // The closing fence, not all of it yet.
        let partial = !bare.is_empty() && bare.len() < 3 && bare.bytes().all(|c| c == b'`' || c == b'~');
        return Cow::Borrowed(if partial { &text[..line_at] } else { text });
    }
    let block_at = text.rfind("\n\n").map_or(0, |at| at + 2);
    let block = &text[block_at..];
    if block.trim_start().starts_with('|') {
        // A table is one from its second line on.
        let mut lines = block.trim_start().lines();
        let cells = |line: Option<&str>| line.map_or(0, |line| line.matches('|').count());
        let (head, rule) = (cells(lines.next()), cells(lines.next()));
        if rule < head && lines.next().is_none() {
            return Cow::Borrowed(&text[..block_at]);
        }
        return Cow::Borrowed(text);
    }
    // A marker without content turns the line above into a heading, or shows as text for a moment.
    if !bare.is_empty() && bare.bytes().all(|c| b"-=#*+_>`~|".contains(&c)) && fence(bare).is_none() && bare != "---" {
        return Cow::Borrowed(&text[..line_at]);
    }
    match mend_line(line) {
        Some(line) => Cow::Owned(format!("{}{line}", &text[..line_at])),
        None => Cow::Borrowed(text),
    }
}

fn mend_line(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut open: Vec<(&str, usize)> = Vec::new();
    let mut link: Option<usize> = None;
    let mut i = 0;
    let run = |at: usize| bytes[at..].iter().take_while(|c| **c == bytes[at]).count();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => {
                let ticks = run(i);
                let mut at = i + ticks;
                let mut end = None;
                while at < bytes.len() {
                    if bytes[at] == b'`' {
                        let more = run(at);
                        if more == ticks {
                            end = Some(at + more);
                            break;
                        }
                        at += more;
                    } else {
                        at += 1;
                    }
                }
                let Some(end) = end else {
                    let body = line[i + ticks..].trim_end_matches('`');
                    let mut out = line[..i].to_owned();
                    if !body.trim().is_empty() {
                        out.push_str(&"`".repeat(ticks));
                        out.push_str(body);
                        out.push_str(&"`".repeat(ticks));
                    }
                    return Some(close(out, open));
                };
                i = end;
            }
            mark @ (b'*' | b'~') => {
                let count = run(i);
                let before = i.checked_sub(1).is_some_and(|at| !bytes[at].is_ascii_whitespace());
                let after = bytes.get(i + count).is_some_and(|c| !c.is_ascii_whitespace());
                let mut left = count;
                while left > 0 {
                    let kind = match (mark, left) {
                        (b'*', 1) => "*",
                        (b'*', _) => "**",
                        (_, 1) => break,
                        _ => "~~",
                    };
                    let at = i + count - left;
                    if before && open.last().is_some_and(|top| top.0 == kind) {
                        open.pop();
                    } else if before && i + count == bytes.len() && open.last().is_some_and(|top| top.0.starts_with(kind)) {
                        // Half of a closing marker.
                        return Some(close(line[..i].to_owned(), open));
                    } else if after || i + count == bytes.len() {
                        open.push((kind, at));
                    }
                    left -= kind.len();
                }
                i += count;
            }
            b'[' => {
                link = Some(i);
                i += 1;
            }
            b']' if link.is_some() => {
                let from = link.take().unwrap_or(i);
                match bytes.get(i + 1) {
                    Some(b'(') => match line[i..].find(')') {
                        Some(end) => i += end + 1,
                        None => return Some(half_link(line, from, &line[from + 1..i], open)),
                    },
                    // The address may be next. A task box is not a link.
                    None if i - from > 2 => return Some(half_link(line, from, &line[from + 1..i], open)),
                    _ => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    if let Some(from) = link {
        return Some(half_link(line, from, &line[from + 1..], open));
    }
    (!open.is_empty()).then(|| close(line.to_owned(), open))
}

/// The text of a link whose address is still coming. A picture waits until it is known.
fn half_link(line: &str, from: usize, text: &str, mut open: Vec<(&str, usize)>) -> String {
    let picture = line[..from].ends_with('!');
    let mut out = line[..from - usize::from(picture)].to_owned();
    if !picture {
        out.push_str(text);
        for mark in &mut open {
            if mark.1 > from {
                mark.1 -= 1;
            }
        }
    }
    open.retain(|mark| mark.1 < out.len());
    close(out, open)
}

fn close(mut out: String, open: Vec<(&str, usize)>) -> String {
    for (kind, at) in open.into_iter().rev() {
        let trimmed = out.trim_end().len();
        if trimmed <= at + kind.len() {
            out.truncate(at);
        } else {
            out.truncate(trimmed);
            out.push_str(kind);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use markdown::{ParseOptions, mdast::Node};

    const SAMPLE: &str = "# Title\n\nIntro with *style*.\nSame paragraph.\n\n- one\n\n- two\n\n  inside two\n\n1. first\n\n   ```rust\n   fn a() {}\n\n   fn b() {}\n   ```\n\n2. second\n\nAfter the list.\n\n```py\na = 1\n\n\nb = 2\n```\nText right below.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> quote\n\n> another\n\n    indented code\n\nĐoạn cuối 🦦 xong.";

    fn shape(nodes: &[Node], out: &mut String) {
        for node in nodes {
            let name = format!("{node:?}");
            out.push_str(name.split([' ', '(']).next().unwrap());
            match node.children() {
                Some(children) => {
                    out.push('(');
                    shape(children, out);
                    out.push(')');
                }
                None => out.push_str(&format!("[{}]", node.to_string())),
            }
        }
    }

    fn parse(text: &str) -> String {
        let mut out = String::new();
        shape(markdown::to_mdast(text, &ParseOptions::gfm()).unwrap().children().unwrap(), &mut out);
        out
    }

    #[test]
    fn blocks_read_the_same_on_their_own() {
        let parts = segments(SAMPLE);
        assert!(parts.len() >= 7, "{parts:#?}");
        assert_eq!(parts.concat(), SAMPLE);
        assert_eq!(parts.iter().map(|part| parse(part)).collect::<String>(), parse(SAMPLE));
        // At every moment of a stream, too.
        for (end, _) in SAMPLE.char_indices() {
            let text = &SAMPLE[..end];
            assert_eq!(segments(text).iter().map(|part| parse(part)).collect::<String>(), parse(text), "{text}");
        }
        let tied = "See [docs].\n\nMore.\n\n[docs]: https://example.org\n";
        assert_eq!(segments(tied), [tied]);
    }

    #[test]
    fn half_written_markdown_hides_its_markers() {
        for (text, shown) in [
            ("plain", "plain"),
            ("so **bold te", "so **bold te**"),
            ("so **bold text*", "so **bold text**"),
            ("so **", "so "),
            ("a *b", "a *b*"),
            ("run `cargo te", "run `cargo te`"),
            ("run `", "run "),
            ("**a `b", "**a `b`**"),
            ("see [the doc](https://exa", "see the doc"),
            ("see [the d", "see the d"),
            ("**see [the d", "**see the d**"),
            ("![chart](C:/a", ""),
            ("- [x] done", "- [x] done"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("title\n-", "title\n"),
            ("```rs\nlet a;\n``", "```rs\nlet a;\n"),
            ("```rs\nlet **a", "```rs\nlet **a"),
            ("hi\n\n| a | b |", "hi\n\n"),
            ("hi\n\n| a | b |\n|--", "hi\n\n"),
            ("| a | b |\n|---|---|\n| 1", "| a | b |\n|---|---|\n| 1"),
            ("**Đậm** và [liên kết](https://a.b) xong", "**Đậm** và [liên kết](https://a.b) xong"),
        ] {
            assert_eq!(mend(text), shown, "{text}");
        }
        for (end, _) in SAMPLE.char_indices() {
            mend(&SAMPLE[..end]);
        }
    }

    #[test]
    fn bursts_are_spread_out_and_nothing_is_lost() {
        let ctx = Context::default();
        let text = "Xin chào 🦦 ".repeat(40);
        let mut reveal = Reveal::default();
        let mut now = 10.;
        reveal.follow(now, None);
        now += 0.016;
        let (mut last, mut frames) = (0, 0);
        reveal.follow(now, Some((3, text.len())));
        while let Some((end, _)) = reveal.cut(&ctx, now, 3, &text, frames < 30, true) {
            assert!(text.is_char_boundary(end) && end >= last && end - last < text.len() / 4);
            last = end;
            frames += 1;
            now += 0.016;
            reveal.follow(now, Some((3, text.len())));
            if !reveal.item.is_some_and(|item| item == 3) || frames > 600 {
                break;
            }
        }
        assert!((20..300).contains(&frames), "{frames}");
        // Coming back to a session shows what was missed at once.
        let mut reveal = Reveal::default();
        reveal.follow(50., Some((0, text.len())));
        assert_eq!(reveal.cut(&ctx, 50., 0, &text, true, true), Some((text.len(), 0)));
        // Without animations everything is there right away.
        let mut reveal = Reveal { seen: 60., ..Default::default() };
        reveal.follow(60.01, Some((0, text.len())));
        assert_eq!(reveal.cut(&ctx, 60.01, 0, &text, true, false), Some((text.len(), 0)));
    }
}
