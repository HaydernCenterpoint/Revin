//! The card above the prompt when an agent asks before it does something.
use super::*;
use agent::ChatItem;
use serde_json::Value;
use snapicon::Icon;

/// What the agent lets the user answer.
#[derive(Debug, Default, PartialEq)]
struct Choices {
    /// Allows this one time.
    allow: Option<(String, String)>,
    reject: Option<String>,
    /// Everything that holds for longer, and the first of these that is remembered.
    lasting: Vec<(String, String)>,
    always: Option<String>,
}

impl Choices {
    fn of(options: &Value, edited: bool) -> Self {
        let mut out = Self::default();
        for option in options.as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (option["optionId"].as_str(), option["name"].as_str()) else {
                continue;
            };
            match option["kind"].as_str().unwrap_or_default() {
                "reject_once" if out.reject.is_none() => out.reject = Some(id.into()),
                "allow_once" if out.allow.is_none() => out.allow = Some((id.into(), plain(name))),
                // An edited command is approved once, never for good.
                _ if edited => {}
                kind => {
                    if kind == "allow_always" && out.always.is_none() {
                        out.always = Some(id.into());
                    }
                    out.lasting.push((id.into(), plain(name)));
                }
            }
        }
        // Some agents name no kinds. Their first choice is the main one.
        if out.allow.is_none() && out.reject.is_none() && !out.lasting.is_empty() {
            out.allow = Some(out.lasting.remove(0));
        }
        out
    }
}

/// The choice that allows or rejects this one time.
pub(super) fn simple_answer(options: &Value, yes: bool) -> Option<String> {
    let choices = Choices::of(options, false);
    if yes { choices.allow.map(|(id, _)| id) } else { choices.reject }
}

/// "Yes, allow `grep` commands" reads as "Allow grep commands" on a button.
fn plain(name: &str) -> String {
    let name = name.strip_prefix("Yes, ").unwrap_or(name).replace('`', "");
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn asks_for(kind: &str, command: bool) -> &'static str {
    match kind {
        _ if command => "wants to run a command",
        "execute" => "wants to run a command",
        "edit" | "move" => "wants to change a file",
        "delete" => "wants to delete a file",
        "read" => "wants to read a file",
        "fetch" => "wants to open a web page",
        _ => "needs your permission",
    }
}

/// A button whose shortcut stands next to its label. Returns its left edge and whether it was clicked.
fn action(ui: &mut Ui, right: f32, y: f32, label: &str, keys: &str, main: bool) -> (f32, bool) {
    let (font, small) = (if main { semi(13.) } else { FontId::proportional(13.) }, FontId::proportional(11.));
    let label_w = text_width(ui, label, font.clone());
    let keys_w = if keys.is_empty() { 0. } else { text_width(ui, keys, small.clone()) + 8. };
    let width = label_w + keys_w + 26.;
    let r = rect(pos2(right - width, y - 15.), width, 30.);
    let response = hit(ui, r, &format!("permission_{label}"));
    let hover = motion::hover(ui.ctx(), &response);
    let p = ui.painter();
    let ink = if main {
        p.rect_filled(r, 8, theme::primary().gamma_multiply(1. - 0.12 * hover));
        theme::on_primary()
    } else {
        p.rect_filled(r, 8, theme::tint(12).lerp_to_gamma(theme::tint(30), hover));
        p.rect_stroke(r, 8, Stroke::new(1., theme::border()), StrokeKind::Inside);
        theme::fg()
    };
    p.text(pos2(r.left() + 13., y), Align2::LEFT_CENTER, label, font, ink);
    if !keys.is_empty() {
        p.text(pos2(r.right() - 12., y), Align2::RIGHT_CENTER, keys, small, ink.gamma_multiply(0.65));
    }
    (r.left(), response.on_hover_cursor(CursorIcon::PointingHand).clicked())
}

impl App {
    /// Draws the card with its lower edge at `bottom`, so the transcript stays readable above it.
    /// Returns the height used.
    pub(super) fn inline_permission_card(&mut self, ui: &mut Ui, left: f32, col_w: f32, bottom: f32) -> f32 {
        let Some(request) = self.chat.permissions.first().cloned() else {
            return 0.;
        };
        let params = &request["params"];
        let tool = &params["toolCall"];
        let id = ui.scope_id().with(("permission", request["id"].to_string()));
        // Devin names the tool in the call before the request, not in the request itself.
        let known = self.chat.items.iter().rev().find_map(|item| match item {
            ChatItem::Tool(call) if tool["toolCallId"] == call.id.as_str() => Some(call),
            _ => None,
        });
        let kind = tool["kind"].as_str().or(known.map(|call| call.kind.as_str())).unwrap_or_default().to_owned();
        let title = tool["title"].as_str().or(known.map(|call| call.title.as_str())).unwrap_or("Tool request").to_owned();
        let input = match &tool["rawInput"] {
            Value::Null => known.map(|call| call.input.clone()).unwrap_or_default(),
            input => format!("{input:#}"),
        };
        let command = tool["_meta"]["cognition.ai/editableCommand"].as_str();
        let mut edited = command.map(|command| match self.chat.edited_command.take() {
            Some((other, text)) if other == request["id"] => text,
            _ => command.to_owned(),
        });
        let is_edited = |text: &Option<String>| {
            text.as_deref().is_some_and(|text| !text.trim().is_empty() && Some(text) != command)
        };
        let waiting = self.chat.permissions.len();
        let headline = format!("{} {}", self.chat.agent_name(), asks_for(&kind, command.is_some()));
        let place = if self.chat.is_cloud() { "Devin Cloud".into() } else { model_picker::folder_name(&self.folder) };
        let writing = !self.draft.is_empty() || !self.attachments.is_empty();

        // The card is as tall as what is in it. That is known after it was drawn once.
        let measured = ui.data(|data| data.get_temp::<f32>(id.with("height")));
        let t = if measured.is_some() { motion::appear(ui.ctx(), id, 0.18) } else { 0. };
        let height = measured.unwrap_or(150.);
        let card = rect(pos2(left, bottom - height + (1. - t) * 14.), col_w, height);
        let mut ui_card = ui.new_child(UiBuilder::new().id_salt(id).max_rect(Rect::from_min_size(card.min, vec2(col_w, 2000.))));
        ui_card.multiply_opacity(t);
        let ui = &mut ui_card;
        ui.painter().rect_filled(card, 14, theme::desktop_card());
        ui.painter().rect_stroke(card, 14, Stroke::new(1., theme::amber().gamma_multiply(0.5)), StrokeKind::Inside);

        let inner = card.shrink2(vec2(16., 0.));
        let y = card.top() + 25.;
        let badge = pos2(inner.left() + 11., y);
        ui.painter().circle_filled(badge, 12., theme::amber().gamma_multiply(0.16));
        snapicon::paint(ui.painter(), badge, Icon::ShieldCheck, 13., theme::amber(), 0.);
        let small = FontId::proportional(11.5);
        let place = if waiting > 1 { format!("1 of {waiting}  ·  {place}") } else { place };
        let place_w = text_width(ui, &place, small.clone()).min(inner.width() * 0.4);
        centered_label(ui, pos2(inner.right() - place_w, y), &place, small, theme::sub(), place_w + 1.);
        let room = inner.width() - place_w - 44.;
        centered_label(ui, pos2(inner.left() + 32., y), &headline, semi(13.5), theme::fg(), room);

        // What it is about: the command, ready to be edited, or the name and input of the tool.
        let body = Rect::from_min_size(pos2(inner.left(), card.top() + 46.), vec2(inner.width(), 1000.));
        let mut content = child(ui, body, "permission_body");
        content.spacing_mut().item_spacing.y = 6.;
        if let Some(text) = &mut edited {
            ScrollArea::vertical().id_salt((id, "command")).max_height(132.).show(&mut content, |ui| {
                let font = FontId::monospace(12.);
                let width = ui.available_width() - 4.;
                let rows = ui.painter().layout(text.clone(), font.clone(), theme::fg(), width - 28.).rows.len().max(1);
                ui.add(
                    TextEdit::multiline(text)
                        .id_salt(("command", id))
                        .font(font)
                        .desired_rows(rows)
                        .min_size(vec2(0., rows as f32 * 17.5 + 14.))
                        .desired_width(width),
                );
            });
        } else {
            content.add(Label::new(RichText::new(title.as_str()).size(13.).color(theme::fg2())).wrap());
            if !input.is_empty() {
                Frame::new()
                    .fill(theme::tint(10))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(11, 8))
                    .show(&mut content, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical().id_salt((id, "input")).max_height(104.).show(ui, |ui| {
                            let text = RichText::new(input.as_str()).monospace().size(11.5).color(theme::fg2());
                            ui.add(Label::new(text).wrap());
                        });
                    });
            }
        }
        let body_bottom = content.min_rect().bottom();

        let choices = Choices::of(&params["options"], is_edited(&edited));
        let y = body_bottom + 27.;
        let mut answer = None;
        let wide = inner.width() > 430.;
        let mut right = inner.right();
        if let Some((option, name)) = &choices.allow {
            let label = if is_edited(&edited) { "Run edited".to_owned() } else { short(name, 26) };
            let keys = if wide { format!("{}+Enter", requests::MOD) } else { String::new() };
            let (edge, clicked) = action(ui, right, y, &label, &keys, true);
            right = edge - 8.;
            if clicked {
                answer = Some(Some(option.clone()));
            }
        }
        let (edge, clicked) = action(ui, right, y, "Reject", if wide { "Esc" } else { "" }, false);
        if clicked {
            answer = Some(choices.reject.clone());
        }
        if !choices.lasting.is_empty() {
            let label = "Don't ask again";
            let font = FontId::proportional(13.);
            let width = (text_width(ui, label, font.clone()) + 30.).min(edge - inner.left() - 8.);
            let r = rect(pos2(inner.left() - 8., y - 15.), width, 30.);
            let more = hit(ui, r, "permission_more");
            ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &more, 18));
            let ink = if more.hovered() { theme::fg() } else { theme::fg2() };
            centered_label(ui, pos2(r.left() + 8., y), label, font, ink, width - 28.);
            art::chevron(ui.painter(), pos2(r.right() - 12., y), vec2(0., 1.), ink);
            motion::menu(&more, 380., |ui| {
                for (option, name) in &choices.lasting {
                    let bypass = name.to_lowercase().contains("bypass");
                    let icon = if bypass { Icon::ShieldOff } else { Icon::ShieldCheck };
                    let first = choices.always.as_ref() == Some(option);
                    let hint = if first { format!("{}+Shift+Enter", requests::MOD) } else { String::new() };
                    if bypass {
                        ui.separator();
                    }
                    if rail::popup_row(ui, icon, &short(name, if first { 38 } else { 56 }), &hint) {
                        answer = Some(Some(option.clone()));
                        ui.close();
                    }
                }
            });
        }

        // Typing a message must never approve something, nor may a key pressed just before the card
        // appeared.
        if answer.is_none() && !writing && t >= 1. {
            let pressed = |keys| ui.ctx().input_mut(|i| i.consume_key(keys, Key::Enter));
            if pressed(Modifiers::COMMAND | Modifiers::SHIFT) {
                answer = choices.always.clone().map(Some);
            } else if pressed(Modifiers::COMMAND) {
                answer = choices.allow.clone().map(|(option, _)| Some(option));
            }
        }
        if answer.is_none() && t >= 1. && !ui.ctx().wants_keyboard_input() {
            let pressed = |key| ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, key));
            if pressed(Key::Y) {
                answer = choices.allow.clone().map(|(option, _)| Some(option));
            } else if pressed(Key::Escape) {
                answer = Some(choices.reject.clone());
            }
        }

        let needed = y + 15. + 14. - card.top();
        if measured != Some(needed) {
            ui.data_mut(|data| data.insert_temp(id.with("height"), needed));
            ui.ctx().request_repaint();
        }
        self.chat.edited_command =
            is_edited(&edited).then(|| edited.map(|text| (request["id"].clone(), text))).flatten();
        if let Some(option) = answer {
            let reply = self.chat.answer(option.as_deref());
            if let Some(transport) = &self.transport {
                transport.send(reply);
            }
        }
        (height + 10.) * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn choices_are_sorted_by_how_long_they_hold() {
        let options = json!([
            {"optionId":"once","name":"Allow","kind":"allow_once"},
            {"optionId":"session","name":"Yes, allow `grep` commands (this session)","kind":"allow_session"},
            {"optionId":"always","name":"Yes, always allow `grep` commands","kind":"allow_always"},
            {"optionId":"no","name":"Reject","kind":"reject_once"}
        ]);
        let choices = Choices::of(&options, false);
        assert_eq!(choices.allow, Some(("once".into(), "Allow".into())));
        assert_eq!(choices.reject.as_deref(), Some("no"));
        assert_eq!(choices.always.as_deref(), Some("always"));
        assert_eq!(choices.lasting[0].1, "Allow grep commands (this session)");
        assert_eq!(choices.lasting.len(), 2);
        // What the user changed is approved once.
        let edited = Choices::of(&options, true);
        assert!(edited.lasting.is_empty() && edited.always.is_none() && edited.allow.is_some());
        let unnamed = Choices::of(&json!([{"optionId":"a","name":"go on"},{"optionId":"b","name":"always"}]), false);
        assert_eq!((unnamed.allow.unwrap().1.as_str(), unnamed.lasting.len()), ("Go on", 1));
    }
}
