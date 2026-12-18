use super::{Request, api_json};
use eframe::egui::Context;
use serde_json::{Value, json};

const PLAN_PATH: &str = "/users/openai-token-sharing";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plan {
    NotConnected,
    Linked(bool),
    Ineligible,
    Error,
}

impl Plan {
    fn parse(data: &Value) -> Option<Self> {
        match data["status"].as_str()? {
            "not_connected" => Some(Self::NotConnected),
            "enabled" => Some(Self::Linked(true)),
            "disabled" => Some(Self::Linked(false)),
            "ineligible" => Some(Self::Ineligible),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

fn plan_update(enabled: bool, org: &str) -> Value {
    let mut body = json!({"enabled": enabled});
    if enabled && !org.is_empty() {
        body["org_id"] = json!(org);
    }
    body
}

#[derive(Default)]
pub struct Connections {
    plan: Request<Plan>,
    imessage: Request<bool>,
}

impl Connections {
    pub fn poll(&mut self, ctx: &Context, org: &str) {
        if matches!(self.plan, Request::Idle) {
            let org = org.to_owned();
            self.plan.start(ctx, move || {
                Plan::parse(&api_json("GET", PLAN_PATH, &org, None).ok()?)
            });
        }
        if !org.is_empty() && matches!(self.imessage, Request::Idle) {
            let org = org.to_owned();
            self.imessage.start(ctx, move || {
                let path = format!(
                    "/poke/linq-links?org_id={}",
                    crate::ws::percent_encode(&org)
                );
                let data = api_json("GET", &path, &org, None).ok()?;
                let links = data.as_array().or_else(|| data["links"].as_array())?;
                Some(!links.is_empty())
            });
        }
        self.plan.poll();
        self.imessage.poll();
    }

    pub fn refresh(&mut self) {
        if !matches!(self.plan, Request::Loading(_)) {
            self.plan = Request::Idle;
        }
        if !matches!(self.imessage, Request::Loading(_)) {
            self.imessage = Request::Idle;
        }
    }

    pub fn imessage(&self) -> &Request<bool> {
        &self.imessage
    }

    pub fn plan(&self) -> Option<Plan> {
        match self.plan {
            Request::Ready(plan) => Some(plan),
            Request::Unavailable => Some(Plan::Error),
            _ => None,
        }
    }

    pub fn pending(&self) -> bool {
        matches!(self.plan, Request::Loading(_))
    }

    pub fn toggle(&mut self, ctx: &Context, org: &str) {
        let Some(Plan::Linked(on)) = self.plan() else {
            return;
        };
        let org = org.to_owned();
        self.plan.start(ctx, move || {
            let body = plan_update(!on, &org);
            let response = api_json("PUT", PLAN_PATH, &org, Some(&body)).ok()?;
            Plan::parse(&response)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_account_can_have_plan_sharing_disabled() {
        assert_eq!(
            Plan::parse(&json!({"status":"disabled"})),
            Some(Plan::Linked(false))
        );
        assert_eq!(
            Plan::parse(&json!({"status":"enabled"})),
            Some(Plan::Linked(true))
        );
        assert_eq!(
            Plan::parse(&json!({"status":"not_connected"})),
            Some(Plan::NotConnected)
        );
        assert_eq!(Plan::parse(&json!({})), None);
        assert_eq!(
            plan_update(true, "org"),
            json!({"enabled":true,"org_id":"org"})
        );
        assert_eq!(plan_update(false, "org"), json!({"enabled":false}));
    }
}
