//! Complete unambiguous identifiers from the current file at the end of a line.
use super::*;

pub(super) struct Suggestion {
    editor: Id,
    cursor: usize,
    suffix: String,
}

fn suffix(content: &str, cursor: usize) -> Option<&str> {
    let byte = content
        .char_indices()
        .map(|(i, _)| i)
        .chain([content.len()])
        .nth(cursor)?;
    if !matches!(content[byte..].chars().next(), None | Some('\n' | '\r')) {
        return None;
    }
    let separator = |ch: char| !ch.is_alphanumeric() && ch != '_';
    let prefix = content[..byte].rsplit(separator).next()?;
    if prefix.chars().count() < 3 || prefix.starts_with(char::is_numeric) {
        return None;
    }
    let mut matches = content
        .split(separator)
        .filter_map(|word| word.strip_prefix(prefix))
        .filter(|tail| !tail.is_empty());
    let first = matches.next()?;
    (first.len() <= 96 && matches.all(|tail| tail == first)).then_some(first)
}

pub(super) fn accept(ui: &Ui, id: Id, pending: &mut Option<Suggestion>, content: &str) -> bool {
    let Some(hint) = pending else { return false };
    if hint.editor != id || !ui.memory(|m| m.has_focus(id)) {
        *pending = None;
        return false;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *pending = None;
        return false;
    }
    if !ui.input(|i| i.key_pressed(Key::Tab)) {
        return false;
    }
    let selection = TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
    if !selection.is_some_and(|r| r.is_empty() && r.primary.index.0 == hint.cursor)
        || suffix(content, hint.cursor) != Some(hint.suffix.as_str())
    {
        *pending = None;
        return false;
    }
    // Let TextEdit insert the suggestion so undo and cursor movement work as usual.
    ui.input_mut(|i| {
        for event in &mut i.events {
            match event {
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none() => {
                    *event = Event::Text(hint.suffix.clone());
                    return true;
                }
                Event::Text(_) | Event::Paste(_) | Event::Key { pressed: true, .. } => break,
                _ => {}
            }
        }
        false
    })
}

pub(super) fn show(
    ui: &Ui,
    output: &text_edit::TextEditOutput,
    pending: &mut Option<Suggestion>,
    content: &str,
    font: &FontId,
) {
    let response = &output.response;
    let Some(range) = output
        .cursor_range
        .filter(|r| r.is_empty() && response.has_focus())
    else {
        *pending = None;
        return;
    };
    let cursor = range.primary.index.0;
    if response.changed() {
        *pending = None;
        if content.len() <= 256_000
            && ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Text(_))))
            && let Some(tail) = suffix(content, cursor)
        {
            *pending = Some(Suggestion {
                editor: response.id,
                cursor,
                suffix: tail.to_owned(),
            });
        }
    }
    let Some(hint) = pending else { return };
    let caret = output
        .galley
        .pos_from_cursor(range.primary)
        .translate(output.galley_pos.to_vec2());
    if hint.cursor != cursor {
        *pending = None;
        return;
    }
    if !ui.clip_rect().contains(caret.center()) {
        // A large replacement can move the caret before ScrollArea catches up.
        if !response.changed() {
            *pending = None;
        }
        return;
    }
    ui.painter().text(
        caret.left_center(),
        Align2::LEFT_CENTER,
        &hint.suffix,
        font.clone(),
        theme::sub(),
    );
}

#[test]
fn completes_only_unique_identifiers_at_line_end() {
    let text = "città_totale città_totale\ncitt";
    assert_eq!(suffix(text, text.chars().count()), Some("à_totale"));
    assert_eq!(suffix("foo_bar foo_baz foo", 19), None);
    assert_eq!(suffix("foo_bar foo!", 11), None);
    assert_eq!(suffix("foo_bar fo", 10), None);
    assert_eq!(suffix("foo_bar foo\r\n", 11), Some("_bar"));
}
