//! Organization automations via the documented Devin v3 API.
use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver};

#[derive(Deserialize)]
struct Automation {
    automation_id: String,
    name: String,
    enabled: bool,
    triggers: Vec<Trigger>,
    next_run_at: Option<i64>,
}

#[derive(Deserialize)]
struct Trigger {
    event_type: String,
}

#[derive(Default, Deserialize)]
struct Page {
    items: Vec<Automation>,
    end_cursor: Option<String>,
    #[serde(default)]
    has_next_page: bool,
}

#[derive(Default)]
pub struct Automations {
    org: String,
    page: Page,
    pending: Option<Receiver<Result<Response, String>>>,
    status: String,
    name: String,
    prompt: String,
    rule: String,
    filter: String,
    as_creator: bool,
}

enum Request {
    List(Option<String>),
    Create(Value),
    Toggle(String, bool),
}

enum Response {
    Page(Page, bool),
    Saved(Automation, bool),
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn request(org: &str, action: Request) -> Result<Response, String> {
    if !valid_id(org) {
        return Err("Select a connected organization.".into());
    }
    let key =
        env::var("DEVIN_API_KEY").map_err(|_| "Set DEVIN_API_KEY before launching Devin Rust.")?;
    if key.is_empty() || key.chars().any(char::is_whitespace) {
        return Err("Invalid DEVIN_API_KEY format.".into());
    }
    let auth = format!("Bearer {key}");
    let url = format!("https://api.devin.ai/v3/organizations/{org}/automations");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json"),
    ];
    let call = |method: &str, path: &str, body: Option<&Value>| {
        cloud::curl_json(method, path, &headers, body).map_err(|e| {
            format!(
                "Automation request failed ({})",
                e.split(':').next().unwrap_or("network error")
            )
        })
    };
    match action {
        Request::List(cursor) => {
            let mut path = format!("{url}?first=50");
            if let Some(after) = &cursor {
                path.push_str(&format!("&after={}", ws::percent_encode(after)));
            }
            let page =
                serde_json::from_value(call("GET", &path, None)?).map_err(|e| e.to_string())?;
            Ok(Response::Page(page, cursor.is_some()))
        }
        Request::Toggle(id, enabled) => {
            if !valid_id(&id) {
                return Err("Invalid automation ID".into());
            }
            let result = call(
                "PATCH",
                &format!("{url}/{id}"),
                Some(&json!({"enabled":enabled})),
            )?;
            let updated = serde_json::from_value(result).map_err(|e| e.to_string())?;
            Ok(Response::Saved(updated, false))
        }
        Request::Create(body) => {
            let result = call("POST", &url, Some(&body))?;
            let created = serde_json::from_value(result).map_err(|e| e.to_string())?;
            Ok(Response::Saved(created, true))
        }
    }
}

impl Automations {
    fn create_body(&self) -> Value {
        let identity = if self.as_creator {
            "creator"
        } else {
            "organization"
        };
        json!({
            "name": self.name.trim(),
            "enabled": false,
            "run_as": {"type":identity},
            "triggers": [{
                "event_type":"schedule:recurring",
                "conditions":{"any":[{"all":[{"field":"rrule","operator":"recurrence","value":self.rule.trim()}]}]}
            }],
            "actions":[{"type":"start_session","prompt":self.prompt.trim()}]
        })
    }

    fn start(&mut self, ctx: Context, action: Request) {
        if self.pending.is_some() {
            return;
        }
        let org = self.org.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status.clear();
        std::thread::spawn(move || {
            let _ = tx.send(request(&org, action));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        let response = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Request interrupted. Refresh to check its status.".into()),
        };
        self.pending = None;
        match response {
            Err(message) => self.status = message,
            Ok(Response::Page(mut page, append)) => {
                if append {
                    self.page.items.append(&mut page.items);
                    self.page.end_cursor = page.end_cursor;
                    self.page.has_next_page = page.has_next_page;
                } else {
                    self.page = page;
                }
                self.status = format!("{} loaded", self.page.items.len());
            }
            Ok(Response::Saved(item, created)) => {
                self.status = format!(
                    "{} · {}",
                    item.name,
                    if item.enabled { "Enabled" } else { "Paused" }
                );
                self.page
                    .items
                    .retain(|old| old.automation_id != item.automation_id);
                self.page.items.insert(0, item);
                if created {
                    self.name.clear();
                    self.prompt.clear();
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, org: &str) {
        if self.org != org {
            *self = Self {
                org: org.into(),
                rule: "FREQ=WEEKLY;BYDAY=MO;BYHOUR=9;BYMINUTE=0".into(),
                ..Self::default()
            };
        }
        self.poll();
        ui.heading("Automations");
        ui.hyperlink_to(
            "Manage triggers and runs in browser",
            "https://app.devin.ai/automations",
        );
        if org.is_empty() {
            ui.label("Connect a Devin organization in Settings to load automations.");
            return;
        }
        if env::var_os("DEVIN_API_KEY").is_none() {
            ui.label("Set DEVIN_API_KEY in the environment before launch to use the organization’s v3 API.");
            ui.hyperlink_to(
                "API access",
                "https://docs.devin.ai/api-reference/v3/overview",
            );
            return;
        }
        ui.small(format!("Organization · {org}"));
        if self.pending.is_some() {
            ui.spinner();
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        let mut action = None;
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Refresh").clicked() {
                    action = Some(Request::List(None));
                }
                let (r, _) = ui.allocate_exact_size(vec2(240., 30.), Sense::hover());
                search_field(ui, r, &mut self.filter, "Search loaded automations");
            });
            ui.collapsing("Create recurring automation", |ui| {
                ui.add(TextEdit::singleline(&mut self.name).hint_text("Name"));
                ui.label("iCalendar recurrence rule");
                ui.text_edit_singleline(&mut self.rule);
                ui.add(
                    TextEdit::multiline(&mut self.prompt)
                        .desired_width(f32::INFINITY)
                        .hint_text("Session prompt"),
                );
                ui.horizontal(|ui| {
                    ui.label("Run as");
                    ui.selectable_value(&mut self.as_creator, false, "Organization");
                    ui.selectable_value(&mut self.as_creator, true, "Creator");
                });
                let valid = !self.name.trim().is_empty()
                    && !self.prompt.trim().is_empty()
                    && self.rule.trim().starts_with("FREQ=");
                if ui
                    .add_enabled(valid, Button::new("Create paused"))
                    .clicked()
                {
                    action = Some(Request::Create(self.create_body()));
                }
            });
            let query = self.filter.to_lowercase();
            for item in &self.page.items {
                if !item.name.to_lowercase().contains(&query) {
                    continue;
                }
                ui.push_id(&item.automation_id, |ui| {
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.name);
                            if ui
                                .button(if item.enabled { "Pause" } else { "Enable" })
                                .clicked()
                            {
                                action = Some(Request::Toggle(
                                    item.automation_id.clone(),
                                    !item.enabled,
                                ));
                            }
                        });
                        ui.small(
                            item.triggers
                                .iter()
                                .map(|t| t.event_type.as_str())
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                        if let Some(next) = item
                            .next_run_at
                            .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
                        {
                            ui.label(format!(
                                "Next run · {}",
                                next.with_timezone(&Local).format("%c")
                            ));
                        }
                    })
                });
            }
            if self.page.has_next_page
                && let Some(cursor) = &self.page.end_cursor
                && ui.button("Load more").clicked()
            {
                action = Some(Request::List(Some(cursor.clone())));
            }
        });
        if let Some(action) = action {
            self.start(ui.ctx().clone(), action);
        }
    }
}

#[test]
fn creates_paused_schedule_and_reads_last_page() {
    let form = Automations {
        name: " Weekly updates ".into(),
        rule: "FREQ=WEEKLY;BYDAY=MO".into(),
        prompt: "Report changes".into(),
        ..Default::default()
    };
    let body = form.create_body();
    assert_eq!(body["run_as"]["type"], "organization");
    assert_eq!(body["enabled"], false);
    assert_eq!(
        body["triggers"][0]["conditions"]["any"][0]["all"][0]["value"],
        form.rule
    );
    let page: Page = serde_json::from_value(json!({"items":[{
        "automation_id":"auto-1","name":"Weekly updates","enabled":false,"triggers":body["triggers"]
    }]}))
    .unwrap();
    assert!(!page.has_next_page);
    assert_eq!(page.items[0].triggers[0].event_type, "schedule:recurring");
}
