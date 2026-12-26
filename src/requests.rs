//! What an agent asks for: answers to its questions, and undoing its work back to a message.
use super::*;
use crate::agent::{Chat, ChatItem};
use serde_json::{Map, Value, json};

const OTHER: &str = "cognition.ai/otherOptionValue";

pub fn is_question(request: &Value) -> bool {
    matches!(
        request["method"].as_str(),
        Some("elicitation/create" | "_session/elicitation")
    )
}

/// A form the agent can be sent an answer to. Links and unknown modes are not.
pub fn is_form(request: &Value) -> bool {
    is_question(request) && request["params"]["requestedSchema"]["properties"].is_object()
}

/// One line for lists and alerts.
pub fn title(request: &Value) -> &str {
    let params = &request["params"];
    if is_question(request) {
        params["message"].as_str().unwrap_or("Question")
    } else {
        params["toolCall"]["title"].as_str().unwrap_or("Tool request")
    }
}

struct Choice {
    value: String,
    label: String,
    detail: String,
}

enum Input {
    Choice {
        options: Vec<Choice>,
        many: bool,
        picked: Vec<usize>,
        /// The user's own words, where the agent accepts them.
        other: Option<String>,
    },
    Text {
        value: String,
        number: bool,
    },
    Toggle(bool),
}

struct Field {
    key: String,
    title: String,
    detail: String,
    required: bool,
    input: Input,
}

pub struct Form {
    request: Value,
    message: String,
    fields: Vec<Field>,
    other_value: Option<String>,
    /// Devin Cloud names its questions q0, q1… and takes free text as the answer itself.
    cloud: bool,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn choices(schema: &Value) -> Option<Vec<Choice>> {
    let listed = ["oneOf", "anyOf"].iter().find_map(|key| schema[*key].as_array());
    if let Some(listed) = listed {
        return Some(
            listed
                .iter()
                .filter_map(|option| {
                    let value = option["const"].as_str()?.to_owned();
                    let label = option["title"].as_str().unwrap_or(&value).to_owned();
                    Some(Choice {
                        label,
                        detail: text(&option["description"]),
                        value,
                    })
                })
                .collect(),
        );
    }
    let values = schema["enum"].as_array()?;
    let names = schema["enumNames"].as_array();
    Some(
        values
            .iter()
            .enumerate()
            .filter_map(|(i, value)| {
                let value = value.as_str()?.to_owned();
                let label = names.and_then(|names| names.get(i)?.as_str()).unwrap_or(&value);
                Some(Choice {
                    label: label.to_owned(),
                    detail: String::new(),
                    value,
                })
            })
            .collect(),
    )
}

impl Form {
    pub fn new(request: &Value) -> Self {
        let params = &request["params"];
        let schema = &params["requestedSchema"];
        let meta = &params["_meta"];
        let properties = schema["properties"].as_object();
        let cloud = properties.is_some_and(|fields| fields.contains_key("q0"));
        let other_value = meta[OTHER].as_str().map(str::to_owned);
        let takes_other =
            cloud || other_value.is_some() || meta["cognition.ai/allowOther"] == true;
        let required: Vec<&str> = schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut fields: Vec<Field> = properties
            .into_iter()
            .flatten()
            .map(|(key, field)| {
                let many = field["type"] == "array";
                let default = &field["default"];
                let input = if let Some(mut options) =
                    choices(if many { &field["items"] } else { field })
                {
                    options.retain(|option| Some(&option.value) != other_value.as_ref());
                    let on = |value: &str| {
                        default == value
                            || default
                                .as_array()
                                .is_some_and(|all| all.iter().any(|item| item == value))
                    };
                    let picked = (0..options.len())
                        .filter(|i| on(&options[*i].value))
                        .collect();
                    Input::Choice {
                        options,
                        many,
                        picked,
                        other: takes_other.then(String::new),
                    }
                } else if field["type"] == "boolean" {
                    Input::Toggle(default == true)
                } else {
                    let value = match default {
                        Value::String(value) => value.clone(),
                        Value::Number(value) => value.to_string(),
                        _ => String::new(),
                    };
                    let number = matches!(field["type"].as_str(), Some("number" | "integer"));
                    Input::Text { value, number }
                };
                Field {
                    title: field["title"].as_str().unwrap_or_default().to_owned(),
                    detail: text(&field["description"]),
                    required: required.contains(&key.as_str()),
                    key: key.clone(),
                    input,
                }
            })
            .collect();
        // question_10 comes after question_9.
        fields.sort_by_key(|field| {
            let digits = field.key.trim_start_matches(|c: char| !c.is_ascii_digit());
            digits.parse::<u32>().unwrap_or(0)
        });
        Self {
            request: request["id"].clone(),
            message: text(&params["message"]),
            fields,
            other_value,
            cloud,
        }
    }

    pub fn is_for(&self, request: &Value) -> bool {
        self.request == request["id"]
    }

    /// The answers so far, and the user's own words by question.
    fn answers(&self) -> (Map<String, Value>, Map<String, Value>) {
        let (mut content, mut custom) = (Map::new(), Map::new());
        for field in &self.fields {
            let value = match &field.input {
                Input::Toggle(on) => json!(on),
                Input::Text { value, number } => {
                    let value = value.trim();
                    if value.is_empty() {
                        continue;
                    }
                    let parsed = number
                        .then(|| {
                            value
                                .parse::<i64>()
                                .map(|n| json!(n))
                                .or_else(|_| value.parse::<f64>().map(|n| json!(n)))
                                .ok()
                        })
                        .flatten();
                    match parsed {
                        Some(number) => number,
                        None if *number => continue,
                        None => json!(value),
                    }
                }
                Input::Choice {
                    options,
                    many,
                    picked,
                    other,
                } => {
                    let mut values: Vec<String> =
                        picked.iter().map(|i| options[*i].value.clone()).collect();
                    let own = other.as_deref().unwrap_or_default().trim();
                    if !own.is_empty() {
                        match &self.other_value {
                            Some(value) if !self.cloud => {
                                custom.insert(field.key.clone(), json!(own));
                                values.push(value.clone());
                            }
                            _ => values.push(own.to_owned()),
                        }
                    }
                    if values.is_empty() {
                        continue;
                    }
                    if *many {
                        json!(values)
                    } else {
                        json!(values.join(" "))
                    }
                }
            };
            content.insert(field.key.clone(), value);
        }
        (content, custom)
    }

    pub fn ready(&self) -> bool {
        let (content, _) = self.answers();
        !content.is_empty()
            && self
                .fields
                .iter()
                .all(|field| !field.required || content.contains_key(&field.key))
    }

    pub fn result(&self) -> Value {
        let (content, custom) = self.answers();
        if self.cloud && content.len() < self.fields.len() {
            return json!({
                "action": "decline",
                "_meta": { "cognition.ai/partialContent": content }
            });
        }
        let mut result = json!({ "action": "accept", "content": content });
        if !custom.is_empty() {
            result["_meta"] = json!({ "cognition.ai/customTextByKey": custom });
        }
        result
    }

    fn show(&mut self, ui: &mut Ui) {
        let single = self.fields.len() == 1;
        for (index, field) in self.fields.iter_mut().enumerate() {
            if index > 0 {
                ui.add_space(12.);
            }
            // A single question is usually the message itself.
            let heading = if field.title.is_empty() && !single {
                &field.key
            } else {
                &field.title
            };
            for (text, font, ink) in [
                (heading, semi(12.5), theme::fg()),
                (&field.detail, FontId::proportional(12.5), theme::fg2()),
            ] {
                if !text.is_empty() && *text != self.message {
                    ui.add(Label::new(RichText::new(text).font(font).color(ink)).wrap());
                    ui.add_space(3.);
                }
            }
            match &mut field.input {
                Input::Toggle(on) => {
                    ui.checkbox(on, "Yes");
                }
                Input::Text { value, number } => {
                    let width = ui.available_width() - 4.;
                    let hint = if *number { "A number" } else { "Your answer" };
                    ui.add(
                        TextEdit::singleline(value)
                            .id_salt(("answer", index))
                            .hint_text(hint)
                            .desired_width(width),
                    );
                }
                Input::Choice {
                    options,
                    many,
                    picked,
                    other,
                } => {
                    for (i, option) in options.iter().enumerate() {
                        let on = picked.contains(&i);
                        if choice_row(ui, (index, i), option, on, *many) {
                            if *many {
                                if on {
                                    picked.retain(|p| *p != i);
                                } else {
                                    picked.push(i);
                                    picked.sort_unstable();
                                }
                            } else {
                                *picked = if on { vec![] } else { vec![i] };
                                if let Some(other) = other {
                                    other.clear();
                                }
                            }
                        }
                    }
                    if let Some(other) = other {
                        ui.add_space(3.);
                        let width = ui.available_width() - 4.;
                        ui.add(
                            TextEdit::singleline(other)
                                .id_salt(("other", index))
                                .hint_text("Something else…")
                                .desired_width(width),
                        );
                        if !*many && !other.trim().is_empty() {
                            picked.clear();
                        }
                    }
                }
            }
        }
    }
}

fn choice_row(ui: &mut Ui, id: (usize, usize), option: &Choice, on: bool, many: bool) -> bool {
    let height = if option.detail.is_empty() { 30. } else { 46. };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let resp = hit(ui, row, &format!("choice{}_{}", id.0, id.1));
    if on {
        ui.painter()
            .rect_filled(row, 6, theme::primary().gamma_multiply(0.16));
    }
    let mark = pos2(row.left() + 16., row.top() + 15.);
    let ink = if on { theme::primary() } else { theme::sub() };
    let shape = Rect::from_center_size(mark, Vec2::splat(13.));
    let round = if many { 3 } else { 7 };
    ui.painter()
        .rect_stroke(shape, round, Stroke::new(1.3, ink), StrokeKind::Inside);
    if on {
        ui.painter()
            .rect_filled(shape.shrink(3.5), round.min(4), ink);
    }
    let left = row.left() + 32.;
    let width = row.right() - left - 8.;
    text_fit(ui, pos2(left, row.top() + 6.), &option.label, 13., theme::fg(), width);
    if !option.detail.is_empty() {
        text_fit(ui, pos2(left, row.top() + 25.), &option.detail, 11.5, theme::sub(), width);
    }
    let clicked = resp.clicked();
    if text_width(ui, &option.detail, FontId::proportional(11.5)) > width {
        resp.on_hover_text(&option.detail);
    }
    clicked
}

/// Undoing the agent's work back to one of the user's messages.
pub struct Undo {
    /// Which message, counted from the latest one.
    from_end: usize,
    text: String,
    request: u64,
    stage: Stage,
    /// The user wants to write the message again.
    edit: bool,
}

enum Stage {
    Finding,
    Previewing(String),
    Ready { step: String, preview: Value },
    Working,
}

/// The session continues here after an undo.
pub struct Undone {
    session: String,
    text: String,
    kept: usize,
}

impl Undo {
    pub fn answers(&self, id: Option<u64>) -> bool {
        id == Some(self.request) && !matches!(self.stage, Stage::Ready { .. })
    }
}

impl Chat {
    pub fn start_undo(&mut self, item: usize, edit: bool) -> Option<Value> {
        let Some(ChatItem::User(body)) = self.items.get(item) else {
            return None;
        };
        let text = body.split("\n[Attached: ").next().unwrap_or_default();
        let text = text.trim().to_owned();
        let from_end = self.items[item + 1..]
            .iter()
            .filter(|item| matches!(item, ChatItem::User(_)))
            .count();
        let request = self.next_request();
        self.undo = Some(Undo {
            from_end,
            text,
            request,
            stage: Stage::Finding,
            edit,
        });
        Some(self.undo_call(request, "listSteps", json!({})))
    }

    fn undo_call(&self, id: u64, method: &str, mut params: Value) -> Value {
        params["sessionId"] = json!(self.id);
        json!({ "id": id, "method": format!("_cognition.ai/revert/{method}"), "params": params })
    }

    fn confirm_undo(&mut self, files: bool) -> Option<Value> {
        let request = self.next_request();
        let undo = self.undo.as_mut()?;
        let Stage::Ready { step, preview } = &undo.stage else {
            return None;
        };
        let conflicts = preview["conflicts"].as_array().is_some_and(|all| !all.is_empty());
        let params = json!({
            "stepId": step, "skipFileUndo": !files, "force": files && conflicts
        });
        undo.request = request;
        undo.stage = Stage::Working;
        Some(self.undo_call(request, "execute", params))
    }

    /// The reply to the undo request in flight.
    pub fn undo_reply(&mut self, msg: &Value) -> Vec<Value> {
        let next = self.next_request();
        let Some(mut undo) = self.undo.take() else {
            return vec![];
        };
        if msg.get("error").is_some() {
            let reason = msg["error"]["message"].as_str().unwrap_or("The agent refused");
            self.items
                .push(ChatItem::Notice(format!("Could not undo: {reason}")));
            return vec![];
        }
        let result = &msg["result"];
        match std::mem::replace(&mut undo.stage, Stage::Working) {
            Stage::Finding => {
                let steps = result["steps"].as_array().into_iter().flatten();
                let mut prompts = steps.filter(|step| step["kind"] == "prompt").rev();
                let Some(step) = prompts
                    .nth(undo.from_end)
                    .and_then(|step| step["stepId"].as_str())
                else {
                    self.items.push(ChatItem::Notice(
                        "This message can no longer be undone.".into(),
                    ));
                    return vec![];
                };
                let call = self.undo_call(next, "preview", json!({ "stepId": step }));
                undo.request = next;
                undo.stage = Stage::Previewing(step.to_owned());
                self.undo = Some(undo);
                vec![call]
            }
            Stage::Previewing(step) => {
                let changes = ["fileActions", "conflicts", "irreversibleWarnings"];
                let plain = changes.iter().all(|key| result[*key].as_array().is_none_or(Vec::is_empty));
                undo.stage = Stage::Ready {
                    step,
                    preview: result.clone(),
                };
                let ask = !(undo.edit && plain);
                self.undo = Some(undo);
                // With no file to decide about, an edit needs no question.
                if ask { vec![] } else { self.confirm_undo(false).into_iter().collect() }
            }
            Stage::Ready { .. } => vec![],
            Stage::Working => {
                let outcomes = result["outcomes"].as_array().into_iter().flatten();
                self.undone = result["forkedSessionId"].as_str().map(|session| Undone {
                    session: session.to_owned(),
                    text: undo.text,
                    kept: outcomes.filter(|file| file["status"] == "failed").count(),
                });
                vec![]
            }
        }
    }
}

pub(super) const MOD: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

pub fn hint(keys: &str) -> String {
    format!("[{MOD}+{keys}]")
}

impl App {
    /// The agent's question above the composer. Returns the height used.
    pub(super) fn question_card(
        &mut self,
        ui: &mut Ui,
        left: f32,
        width: f32,
        bottom: f32,
    ) -> f32 {
        let Some(request) = self.chat.permissions.first() else {
            return 0.;
        };
        if !self.chat.form.as_ref().is_some_and(|form| form.is_for(request)) {
            self.chat.form = Some(Form::new(request));
        }
        let id = ui.scope_id().with(("question", request["id"].to_string()));
        let name = self.chat.agent_name().to_owned();
        let height = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(180.);
        let t = motion::appear(ui.ctx(), id, 0.18);
        let slot = rect(pos2(left, bottom - height + (1. - t) * 14.), width, height);
        let mut card = ui.new_child(UiBuilder::new().id_salt(id).max_rect(slot));
        card.multiply_opacity(t);
        let writing = !self.draft.is_empty() || !self.attachments.is_empty();
        let Some(form) = &mut self.chat.form else {
            return 0.;
        };
        let mut reply = None;
        Frame::new()
            .fill(theme::desktop_card())
            .stroke(Stroke::new(1., theme::primary().gamma_multiply(0.55)))
            .corner_radius(12)
            .inner_margin(Margin::symmetric(14, 11))
            .show(&mut card, |ui| {
                ui.set_width((width - 28.).max(100.));
                ui.label(
                    RichText::new(format!("{name} has a question"))
                        .font(semi(13.))
                        .color(theme::fg()),
                );
                ui.add_space(4.);
                ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(300.)
                    .show(ui, |ui| {
                        if !form.message.is_empty() {
                            let message = RichText::new(&form.message).size(13.);
                            ui.add(Label::new(message.color(theme::fg2())).wrap());
                            ui.add_space(6.);
                        }
                        form.show(ui);
                    });
                ui.add_space(9.);
                let ready = form.ready();
                ui.horizontal(|ui| {
                    let label = RichText::new(format!("Send answer  {}", hint("Enter")));
                    let send = Button::new(label.color(theme::on_primary()))
                        .fill(theme::primary())
                        .corner_radius(7);
                    let keys = !writing
                        && ready
                        && t >= 1.
                        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                    if ui.add_enabled(ready, send).clicked() || keys {
                        reply = Some(form.result());
                    }
                    if ui.add(Button::new("Skip").corner_radius(7)).clicked() {
                        reply = Some(json!({ "action": "decline" }));
                    }
                });
            });
        let used = card.min_size().y;
        if (used - height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_repaint();
        }
        if let Some(result) = reply {
            let reply = self.chat.reply_question(result);
            if let Some(t) = &self.transport {
                t.send(reply);
            }
        }
        (height + 10.) * t
    }

    pub(super) fn undo_dialog(&mut self, ctx: &Context) {
        if let Some(done) = self.chat.undone.take() {
            self.chat.id = Some(done.session);
            self.selected = self.chat.selection();
            self.reconnect();
            if self.draft.is_empty() {
                self.draft = done.text;
            }
            self.focus_prompt = true;
            self.notice = match done.kept {
                0 => "Your message is back in the composer.".into(),
                n => format!("Undone, but {} could not be restored.", files(n)),
            };
            return;
        }
        let Some(Undo {
            stage: Stage::Ready { preview, .. },
            edit,
            ..
        }) = &self.chat.undo
        else {
            return;
        };
        let list = |key: &str| preview[key].as_array().cloned().unwrap_or_default();
        let (actions, conflicts) = (list("fileActions"), list("conflicts"));
        let warnings = list("irreversibleWarnings");
        let mut choice = None;
        let modal = Modal::new(Id::unique("undo_dialog")).show(ctx, |ui| {
            ui.set_width(430.);
            let title = if *edit { "Edit this message?" } else { "Undo back to this message?" };
            ui.label(RichText::new(title).font(semi(15.)));
            ui.add_space(4.);
            let note = "The message and everything after it leave the conversation.";
            ui.add(Label::new(RichText::new(note).color(theme::fg2())).wrap());
            ScrollArea::vertical()
                .id_salt("undo_files")
                .max_height(260.)
                .show(ui, |ui| {
                    let mut section = |title: &str, rows: Vec<(String, String)>, ink: Color32| {
                        if rows.is_empty() {
                            return;
                        }
                        ui.add_space(10.);
                        ui.label(RichText::new(title).font(semi(12.5)).color(ink));
                        for (what, name) in rows {
                            let line = RichText::new(format!("{what}{name}")).size(12.);
                            ui.add(Label::new(line.color(theme::fg2())).wrap());
                        }
                    };
                    let rows = actions.iter().map(|file| {
                        let what = match file["kind"]["type"].as_str() {
                            Some("delete") => "Delete ",
                            Some("recreate") => "Bring back ",
                            _ => "Restore ",
                        };
                        (what.to_owned(), text(&file["path"]))
                    });
                    section(&files(actions.len()), rows.collect(), theme::fg());
                    let rows = conflicts.iter().map(|file| (String::new(), text(&file["path"])));
                    let title = "Changed since, your edits would be lost";
                    section(title, rows.collect(), theme::amber());
                    let rows = warnings.iter().map(|w| (String::new(), text(&w["description"])));
                    section("Cannot be undone", rows.collect(), theme::amber());
                });
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if !actions.is_empty() || !conflicts.is_empty() {
                    let (label, fill) = if conflicts.is_empty() {
                        ("Undo chat and files", theme::primary())
                    } else {
                        ("Overwrite and undo", theme::red())
                    };
                    let label = RichText::new(label).color(theme::on_primary());
                    if ui.add(Button::new(label).fill(fill).corner_radius(7)).clicked() {
                        choice = Some(Some(true));
                    }
                }
                if ui.add(Button::new("Undo chat only").corner_radius(7)).clicked() {
                    choice = Some(Some(false));
                }
                if ui.add(Button::new("Cancel").corner_radius(7)).clicked() {
                    choice = Some(None);
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(None);
        }
        match choice {
            Some(Some(files)) => {
                if let Some(call) = self.chat.confirm_undo(files)
                    && let Some(t) = &self.transport
                {
                    t.send(call);
                }
            }
            Some(None) => self.chat.undo = None,
            None => {}
        }
    }
}

fn files(count: usize) -> String {
    format!("{count} {}", if count == 1 { "file" } else { "files" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Backend;

    fn ask(properties: Value, meta: Value) -> Value {
        json!({"id": 7, "method": "elicitation/create", "params": {
            "message": "Which one?", "_meta": meta,
            "requestedSchema": {"type": "object", "properties": properties, "required": ["answer"]}
        }})
    }

    #[test]
    fn a_question_is_answered_with_the_option_or_own_words() {
        let options = json!([{"const": "a", "title": "A", "description": "First"},
            {"const": "b", "title": "B"}, {"const": "__other__", "title": "Other"}]);
        let request = ask(
            json!({"answer": {"type": "string", "oneOf": options}}),
            json!({"cognition.ai/otherOptionValue": "__other__"}),
        );
        assert!(is_form(&request));
        assert_eq!(title(&request), "Which one?");
        let mut form = Form::new(&request);
        assert!(!form.ready());
        let Input::Choice { options, picked, .. } = &mut form.fields[0].input else {
            panic!()
        };
        assert_eq!(options.len(), 2);
        picked.push(1);
        assert_eq!(form.result(), json!({"action": "accept", "content": {"answer": "b"}}));
        let Input::Choice { picked, other: Some(own), .. } = &mut form.fields[0].input else {
            panic!()
        };
        picked.clear();
        own.push_str("neither ");
        assert_eq!(
            form.result(),
            json!({"action": "accept", "content": {"answer": "__other__"},
                "_meta": {"cognition.ai/customTextByKey": {"answer": "neither"}}})
        );
    }

    #[test]
    fn cloud_questions_left_open_are_sent_as_partial() {
        let one = json!({"type": "string", "enum": ["x", "y"]});
        let mut form = Form::new(&ask(json!({"q0": one, "q1": one}), json!({})));
        let Input::Choice { other: Some(own), .. } = &mut form.fields[0].input else { panic!() };
        own.push('z');
        assert_eq!(
            form.result(),
            json!({"action": "decline", "_meta": {"cognition.ai/partialContent": {"q0": "z"}}})
        );
    }

    #[test]
    fn an_edit_asks_only_when_files_would_change() {
        for (preview, asks) in [(json!({}), false), (json!({"fileActions": [{"path": "a.rs"}]}), true)] {
            let mut chat = Chat::new(crate::agent::Backend::Local, Some("s".into()), String::new());
            chat.items.push(ChatItem::User("one".into()));
            let list = chat.start_undo(0, true).unwrap();
            let steps = json!({"steps": [{"kind": "prompt", "stepId": "p"}]});
            let look = chat.undo_reply(&json!({"id": list["id"], "result": steps})).remove(0);
            assert_eq!(look["method"], "_cognition.ai/revert/preview");
            let next = chat.undo_reply(&json!({"id": look["id"], "result": preview}));
            assert_eq!(next.is_empty(), asks);
            if let Some(call) = next.first() {
                assert_eq!((&call["method"], &call["params"]["skipFileUndo"]), (&json!("_cognition.ai/revert/execute"), &json!(true)));
                chat.undo_reply(&json!({"id": call["id"], "result": {"forkedSessionId": "s2"}}));
                assert_eq!(chat.undone.take().map(|done| (done.session, done.text)), Some(("s2".into(), "one".into())));
            }
        }
    }

    #[test]
    fn undo_finds_the_message_previews_and_moves_to_the_new_session() {
        let mut chat = Chat::new(Backend::Local, Some("s".into()), String::new());
        for (user, reply) in [("one", "1"), ("two\n[Attached: a.png]", "2"), ("three", "3")] {
            chat.items.push(ChatItem::User(user.into()));
            chat.items.push(ChatItem::Assistant(reply.into()));
        }
        let folder = std::path::Path::new(".");
        let list = chat.start_undo(2, false).unwrap();
        assert_eq!(list["method"], "_cognition.ai/revert/listSteps");
        let steps = json!([{"kind": "prompt", "stepId": "p1"}, {"kind": "prompt", "stepId": "p2"},
            {"kind": "questionAnswer", "stepId": "q"}, {"kind": "prompt", "stepId": "p3"}]);
        let next = chat.handle(json!({"id": list["id"], "result": {"steps": steps}}), folder);
        let preview = next.unwrap().remove(0);
        assert_eq!(preview["params"], json!({"sessionId": "s", "stepId": "p2"}));
        let found = json!({"fileActions": [], "irreversibleWarnings": [],
            "conflicts": [{"path": "a"}]});
        chat.handle(json!({"id": preview["id"], "result": found}), folder).unwrap();
        let run = chat.confirm_undo(true).unwrap();
        assert_eq!(run["params"]["force"], true);
        assert_eq!(run["params"]["skipFileUndo"], false);
        let result = json!({"forkedSessionId": "s2", "outcomes": []});
        chat.handle(json!({"id": run["id"], "result": result}), folder).unwrap();
        let done = chat.undone.take().unwrap();
        assert_eq!((done.session.as_str(), done.text.as_str()), ("s2", "two"));
    }
}
