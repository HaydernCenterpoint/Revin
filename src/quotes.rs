use super::*;

fn append_quote(draft: &mut String, text: &str) {
    if !draft.is_empty() && !draft.ends_with('\n') {
        draft.push('\n');
    }
    for line in text.lines() {
        draft.push_str("> ");
        draft.push_str(line);
        draft.push('\n');
    }
    draft.push('\n');
}

pub fn code_selection(
    path: &std::path::Path,
    body: &str,
    range: text::CCursorRange,
) -> crate::attachments::Attachment {
    let selection = range.slice_str(body);
    let start = range.as_sorted_char_range().start.0;
    let first = 1 + body.chars().take(start).filter(|c| *c == '\n').count();
    let last = first + selection.lines().count().saturating_sub(1);
    let label = format!("{}:{first}-{last}", path.display());
    (label, selection.into())
}

impl App {
    pub fn quote_transcript(&mut self, ui: &Ui, history: Rect) {
        if let Some(text) = selected_quote(ui, history, self.chat.tab_id) {
            append_quote(&mut self.draft, &text);
            self.focus_prompt = true;
        }
    }
}

fn selected_quote(ui: &Ui, history: Rect, tab_id: u64) -> Option<String> {
    let ctx = ui.ctx();
    let origin = Id::unique("transcript_selection");
    if ui.rect_contains_pointer(history) && ui.input(|i| i.pointer.primary_pressed()) {
        ctx.data_mut(|d| d.insert_temp(origin, tab_id));
    }
    if ctx.data(|d| d.get_temp::<u64>(origin)) == Some(tab_id)
        && ctx.has_selection()
        && ctx.memory(|m| m.top_modal_layer().is_none())
        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L))
    {
        return ctx.take_selection();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_a_label_and_pressing_command_l_quotes_only_the_originating_tab() {
        let ctx = Context::default();
        let mut rect = Rect::NOTHING;
        let mut frame = |events: Vec<Event>, tab_id: u64| {
            let mut quote = None;
            let mut output = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    quote = selected_quote(ui, ui.max_rect(), tab_id);
                    rect = ui.add(Label::new("Selected text").selectable(true)).rect;
                },
            );
            output.textures_delta.clear();
            (rect, quote)
        };
        let (label, _) = frame(vec![], 1);
        let start = label.left_center() + vec2(0.5, 0.);
        let end = label.right_center() - vec2(0.5, 0.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(start), button(start, true)], 1);
        frame(vec![Event::PointerMoved(end)], 1);
        frame(vec![button(end, false)], 1);
        frame(vec![], 1);
        let command = Event::Key {
            key: Key::L,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        assert!(frame(vec![command.clone()], 2).1.is_none());
        assert_eq!(frame(vec![command], 1).1.as_deref(), Some("Selected text"));
    }

    #[test]
    fn quote_preserves_draft_and_blank_lines() {
        let mut draft = "Existing draft".to_owned();
        append_quote(&mut draft, "One\n\nTwo");
        assert_eq!(draft, "Existing draft\n> One\n> \n> Two\n\n");
    }

    #[test]
    fn unicode_selection_with_reversed_endpoints_uses_one_based_lines() {
        let range = text::CCursorRange::two(text::CCursor::new(6), text::CCursor::new(2));
        let (name, body) = code_selection(std::path::Path::new("a.rs"), "è\nα\nβ\nγ", range);
        assert_eq!(name, "a.rs:2-3");
        assert!(matches!(body,crate::attachments::Content::Text(text) if text=="α\nβ\n"));
    }
}
