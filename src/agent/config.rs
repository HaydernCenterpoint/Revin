use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ConfigChoice {
    pub value: String,
    pub name: String,
    pub description: String,
    pub icon: String,
}

#[derive(Default, Clone, Debug)]
pub struct ParsedConfig {
    pub modes: Vec<ConfigChoice>,
    pub models: Vec<ConfigChoice>,
    pub thoughts: Vec<ConfigChoice>,
    pub speeds: Vec<ConfigChoice>,
    pub cur_mode: Option<String>,
    pub cur_model: Option<String>,
    pub cur_thought: Option<String>,
    pub cur_speed: Option<String>,
}

pub fn parse_config_options(options: &Value) -> ParsedConfig {
    let mut out = ParsedConfig::default();
    let Some(arr) = options.as_array() else {
        return out;
    };
    for opt in arr {
        let id = opt["id"].as_str().unwrap_or_default();
        let cur = opt["currentValue"].as_str().map(ToOwned::to_owned);
        let mut flat = Vec::new();
        if let Some(items) = opt["options"].as_array() {
            for item in items {
                if let Some(group_items) = item["options"].as_array() {
                    for g in group_items {
                        if let Some(v) = g["value"].as_str() {
                            flat.push(ConfigChoice {
                                value: v.to_string(),
                                name: g["name"].as_str().unwrap_or(v).to_string(),
                                description: g["description"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                                icon: g["_meta"]["cognition.ai/icon"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_string(),
                            });
                        }
                    }
                } else if let Some(v) = item["value"].as_str() {
                    flat.push(ConfigChoice {
                        value: v.to_string(),
                        name: item["name"].as_str().unwrap_or(v).to_string(),
                        description: item["description"].as_str().unwrap_or_default().to_string(),
                        icon: item["_meta"]["cognition.ai/icon"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    });
                }
            }
        }
        match id {
            "mode" => {
                out.modes = flat;
                out.cur_mode = cur;
            }
            "model" => {
                out.models = flat;
                out.cur_model = cur;
            }
            "thought_level" => {
                out.thoughts = flat;
                out.cur_thought = cur;
            }
            "speed" => {
                out.speeds = flat;
                out.cur_speed = cur;
            }
            _ => {}
        }
    }
    out
}
