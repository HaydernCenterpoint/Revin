use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ConfigChoice {
    pub value: String,
    pub name: String,
    pub description: String,
    pub icon: String,
}

impl ConfigChoice {
    fn parse(item: &Value) -> Option<Self> {
        let value = item["value"].as_str()?;
        Some(Self {
            value: value.into(),
            name: item["name"].as_str().unwrap_or(value).into(),
            description: item["description"].as_str().unwrap_or_default().into(),
            icon: item["_meta"]["cognition.ai/icon"]
                .as_str()
                .unwrap_or_default()
                .into(),
        })
    }
}

#[derive(Default)]
pub struct Setting {
    pub current: String,
    pub choices: Vec<ConfigChoice>,
    pub groups: std::collections::HashMap<String, String>,
    pub(super) has_acp_choices: bool,
}

impl Setting {
    fn update(&mut self, option: &Value) {
        if let Some(value) = option["currentValue"].as_str() {
            self.current = value.into();
        }
        let Some(items) = option["options"].as_array() else {
            return;
        };
        // ACP allows both individual choices and named groups in the same list.
        let mut choices = Vec::new();
        let mut groups = std::collections::HashMap::new();
        for item in items {
            if let Some(options) = item["options"].as_array() {
                for choice in options.iter().filter_map(ConfigChoice::parse) {
                    if let Some(name) = item["name"].as_str().filter(|name| !name.is_empty()) {
                        groups.insert(choice.value.clone(), name.to_string());
                    }
                    choices.push(choice);
                }
            } else if let Some(choice) = ConfigChoice::parse(item) {
                choices.push(choice);
            }
        }
        if !choices.is_empty() {
            self.has_acp_choices = true;
            self.choices = choices;
            self.groups = groups;
        }
    }

    pub(super) fn offers(&self, value: &str) -> bool {
        self.choices.iter().any(|choice| choice.value == value)
    }

    pub(super) fn change(&self, desired: &str) -> Option<String> {
        (!desired.is_empty() && desired != self.current).then(|| desired.to_owned())
    }

    pub fn speed_change(&self, desired: &str) -> Option<String> {
        if desired.is_empty() || desired == self.current || self.choices.is_empty() {
            return None;
        }
        if self.offers(desired) {
            return self.change(desired);
        }
        match desired {
            "fast" if self.offers("ultrafast") => self.change("ultrafast"),
            "ultrafast" if self.offers("fast") => self.change("fast"),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct SessionConfig {
    pub platform: Setting,
    pub mode: Setting,
    pub model: Setting,
    pub thought: Setting,
    pub speed: Setting,
}

impl SessionConfig {
    pub(super) fn setting_mut(&mut self, id: &str) -> Option<&mut Setting> {
        match id {
            "platform" => Some(&mut self.platform),
            "mode" => Some(&mut self.mode),
            "model" => Some(&mut self.model),
            "thought_level" => Some(&mut self.thought),
            "speed" => Some(&mut self.speed),
            _ => None,
        }
    }

    pub(super) fn update(&mut self, options: &Value) {
        let Some(options) = options.as_array() else {
            return;
        };
        for id in ["mode", "model", "thought_level", "speed", "platform"] {
            if let Some(option) = options.iter().rev().find(|option| option["id"] == id || option["configId"] == id)
                && let Some(setting) = self.setting_mut(id)
            {
                setting.update(option);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_updates_keep_choices_and_flatten_mixed_groups() {
        let mut config = SessionConfig::default();
        config.update(&json!([{
            "id":"model", "currentValue":"first", "options":[
                {"value":"first"},
                {"name":"Previews", "options":[{"name":"invalid"}, {"value":"second", "name":"Second",
                    "description":"Grouped", "_meta":{"cognition.ai/icon":"star"}}]}
            ]
        }]));
        config.update(&json!([
            {"id":"model","currentValue":"second","options":[]},
            {"id":"speed","currentValue":"fast"},
            {"id":"unknown","currentValue":"ignored"}
        ]));
        assert_eq!(config.model.current, "second");
        assert_eq!(config.model.choices.len(), 2);
        assert_eq!(config.model.choices[0].name, "first");
        let grouped = &config.model.choices[1];
        assert_eq!(config.model.groups["second"], "Previews");
        assert!(!config.model.groups.contains_key("first"));
        assert_eq!(grouped.name, "Second");
        assert_eq!(grouped.description, "Grouped");
        assert_eq!(grouped.icon, "star");
        assert_eq!(config.speed.current, "fast");
        config.update(&json!([{"id":"model","options":[{"value":"second"}]}]));
        assert!(config.model.groups.is_empty());
    }

    #[test]
    fn speed_change_skips_unadvertised_values() {
        let mut config = SessionConfig::default();
        assert_eq!(config.speed.speed_change("standard"), None);
        config.update(&json!([{"id":"speed","currentValue":"fast"}]));
        assert_eq!(config.speed.speed_change("standard"), None);
        config.update(&json!([
            {"id":"speed","currentValue":"fast","options":[{"value":"normal"},{"value":"fast"}]}
        ]));
        assert_eq!(config.speed.speed_change("standard"), None);
        assert_eq!(config.speed.speed_change("normal").as_deref(), Some("normal"));
        assert_eq!(config.speed.speed_change("ultrafast"), None);
        assert_eq!(config.speed.speed_change("fast"), None);
    }
}
