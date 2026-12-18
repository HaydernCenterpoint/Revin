use super::{Request, api_json};
use eframe::egui::Context;
use serde::Deserialize;
use serde_json::json;

const PATH: &str = "/users/notification-preferences?locale=en";

#[derive(Deserialize)]
pub struct Preferences {
    pub groups: Vec<Group>,
    pub mobile_push_available: bool,
    pub desktop_push_available: bool,
    pub mobile_device_registered: bool,
}

#[derive(Deserialize)]
pub struct Group {
    pub group: String,
    pub name: String,
    pub description: String,
    pub locked: bool,
    pub types: Vec<Kind>,
}

#[derive(Deserialize)]
pub struct Kind {
    pub type_key: String,
    pub name: String,
    pub description: String,
    pub locked: bool,
    pub enabled: bool,
    pub desktop: bool,
    pub push: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    On,
    Off,
    Mixed,
}

pub fn channels(kinds: &[Kind]) -> [State; 3] {
    fn aggregate(mut values: impl Iterator<Item = bool>) -> State {
        let first = values.next().unwrap_or(false);
        if values.any(|value| value != first) {
            State::Mixed
        } else if first {
            State::On
        } else {
            State::Off
        }
    }
    let enabled = kinds.iter().filter(|kind| kind.enabled);
    [
        aggregate(kinds.iter().map(|kind| kind.enabled)),
        aggregate(enabled.clone().map(|kind| kind.push)),
        aggregate(enabled.map(|kind| kind.desktop)),
    ]
}

pub struct Change {
    pub scope: &'static str,
    pub key: String,
    pub channel: &'static str,
    pub enabled: bool,
}

#[derive(Default)]
pub struct Settings {
    pub current: Option<Preferences>,
    request: Request<Preferences>,
}

impl Settings {
    pub fn pending(&self) -> bool {
        matches!(self.request, Request::Loading(_))
    }

    pub fn failed(&self) -> bool {
        matches!(self.request, Request::Unavailable)
    }

    pub fn poll(&mut self, ctx: &Context, org: &str) {
        if self.current.is_none() && matches!(self.request, Request::Idle) {
            self.load(ctx, org, None);
        }
        self.request.poll();
        if matches!(self.request, Request::Ready(_))
            && let Request::Ready(prefs) = std::mem::take(&mut self.request)
        {
            self.current = Some(prefs);
        }
    }

    pub fn load(&mut self, ctx: &Context, org: &str, change: Option<Change>) {
        if self.pending() {
            return;
        }
        let org = org.to_owned();
        self.request.start(ctx, move || {
            let data = if let Some(change) = change {
                let body = json!({"changes": [{
                    "scope": change.scope, "key": change.key,
                    "channel": change.channel, "enabled": change.enabled,
                }]});
                api_json("PUT", PATH, &org, Some(&body))
            } else {
                api_json("GET", PATH, &org, None)
            };
            serde_json::from_value(data.ok()?).ok()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_delivery_uses_only_enabled_types() {
        let kind = |enabled, push| Kind {
            enabled,
            push,
            desktop: false,
            locked: false,
            name: String::new(),
            description: String::new(),
            type_key: String::new(),
        };
        let mut kinds = vec![kind(true, true), kind(false, false)];
        assert!(channels(&kinds) == [State::Mixed, State::On, State::Off]);
        kinds[1].enabled = true;
        assert!(channels(&kinds) == [State::On, State::Mixed, State::Off]);
    }
}
