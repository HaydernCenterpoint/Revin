use super::{ConfigChoice, config::Setting, devin_cmd};
use crate::ui::Context;
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub family: String,
    pub pricing: String,
    pub context: String,
    pub is_free: bool,
    pub is_new: bool,
    pub input_cost: Option<f64>,
    pub output_cost: Option<f64>,
    pub input_label: String,
    pub cached_label: String,
    pub output_label: String,
}

fn parse_price_segment(seg: &str, keyword: &str) -> Option<(f64, String)> {
    if !seg.contains(keyword) {
        return None;
    }
    let dollar = seg.find('$')?;
    let rest = &seg[dollar + 1..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let num_s = &rest[..end];
    let val = num_s.parse::<f64>().ok()?;
    let mut lbl = String::from("$");
    lbl.push_str(num_s);
    Some((val, lbl))
}

fn parse_pricing_meta(
    pricing: &str,
) -> (
    String,
    bool,
    bool,
    Option<f64>,
    Option<f64>,
    String,
    String,
    String,
) {
    let mut context = String::new();
    let mut is_free = false;
    let mut is_new = false;
    let mut input_cost = None;
    let mut output_cost = None;
    let mut input_label = String::new();
    let mut cached_label = String::new();
    let mut output_label = String::new();

    for comma_part in pricing.split(',') {
        let part = comma_part.trim();
        if part.ends_with("context") {
            context = part.to_string();
        } else if part.eq_ignore_ascii_case("free") {
            is_free = true;
        } else if part.eq_ignore_ascii_case("new") {
            is_new = true;
        } else {
            for seg in part.split('·') {
                let s = seg.trim();
                if s.contains("Sidekick") {
                    continue;
                }
                if let Some((_, lbl)) = parse_price_segment(s, "Cached input") {
                    cached_label = lbl;
                } else if let Some((v, lbl)) = parse_price_segment(s, "Input") {
                    input_cost = Some(v);
                    input_label = lbl;
                } else if let Some((v, lbl)) = parse_price_segment(s, "Output") {
                    output_cost = Some(v);
                    output_label = lbl;
                }
            }
        }
    }
    (
        context,
        is_free,
        is_new,
        input_cost,
        output_cost,
        input_label,
        cached_label,
        output_label,
    )
}

pub fn parse_models_list(raw: &str) -> Vec<ModelEntry> {
    let mut out = Vec::new();
    let mut family = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Available models")
            || trimmed.starts_with("Pass a family")
            || trimmed.starts_with("or switch models")
            || trimmed.starts_with("aliases:")
        {
            continue;
        }
        if !line.starts_with(' ') {
            family = trimmed
                .split(" (")
                .next()
                .unwrap_or(trimmed)
                .trim()
                .to_string();
            continue;
        }
        let Some((left, pricing_part)) = trimmed.split_once('[') else {
            continue;
        };
        let pricing = pricing_part.trim_end_matches(']').trim().to_string();
        let mut parts = left.split_whitespace();
        let Some(id) = parts.next() else {
            continue;
        };
        let rest = left[id.len()..].trim();
        let name = if rest.is_empty() { id } else { rest }.to_string();
        let (
            context,
            is_free,
            is_new,
            input_cost,
            output_cost,
            input_label,
            cached_label,
            output_label,
        ) = parse_pricing_meta(&pricing);
        out.push(ModelEntry {
            id: id.to_string(),
            name,
            family: family.clone(),
            pricing,
            context,
            is_free,
            is_new,
            input_cost,
            output_cost,
            input_label,
            cached_label,
            output_label,
        });
    }
    out
}

#[derive(Default)]
pub(crate) struct RefreshClock(Option<Instant>);

impl RefreshClock {
    pub fn finish(&mut self, success: bool) {
        self.0 = Some(Instant::now() + Duration::from_secs(if success { 1800 } else { 300 }));
    }

    pub fn due(&self, ctx: &Context) -> bool {
        let Some(at) = self.0 else { return true };
        let remaining = at.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            ctx.request_repaint_after(remaining);
        }
        remaining.is_zero()
    }
}

#[derive(Default)]
pub struct ModelCatalog {
    pub models: Vec<ModelEntry>,
    pub loading: bool,
    rx: Option<Receiver<Vec<ModelEntry>>>,
    clock: RefreshClock,
}

impl ModelCatalog {
    pub fn refresh_due(&self, ctx: &Context) -> bool {
        !self.loading && self.clock.due(ctx)
    }

    pub fn fetch(&mut self, ctx: Context) {
        if self.loading {
            return;
        }
        self.loading = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let models = devin_cmd()
                .args(["models", "list"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_models_list(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default();
            let _ = tx.send(models);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, model: &mut Setting) {
        let Some(rx) = &self.rx else { return };
        let models = match rx.try_recv() {
            Ok(models) => models,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
        };
        self.loading = false;
        self.rx = None;
        self.clock.finish(!models.is_empty());
        if !models.is_empty() {
            // Some lister versions return modes but omit model choices.
            // Prefer the grouped ACP options whenever they are available.
            if !model.has_acp_choices {
                model.choices = models
                    .iter()
                    .map(|entry| ConfigChoice {
                        value: entry.id.clone(),
                        name: entry.name.clone(),
                        description: entry.pricing.clone(),
                        icon: String::new(),
                    })
                    .collect();
            }
            self.models = models;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::config::SessionConfig;

    #[test]
    fn failed_refresh_keeps_models_and_backs_off() {
        let mut catalog = ModelCatalog::default();
        let mut setting = Setting::default();
        let ctx = Context::default();
        assert!(catalog.refresh_due(&ctx));
        for result in [parse_models_list("Family\n  chosen Model [free]"), vec![]] {
            let (tx, rx) = mpsc::channel();
            catalog.rx = Some(rx);
            tx.send(result).unwrap();
            catalog.poll(&mut setting);
            assert!(!catalog.refresh_due(&ctx));
            assert!(setting.offers("chosen"));
            assert_eq!(catalog.models[0].id, "chosen");
        }
        assert!(catalog.clock.0.unwrap() <= Instant::now() + Duration::from_secs(300));
        catalog.clock.0 = Some(Instant::now());
        assert!(catalog.refresh_due(&ctx));
    }

    #[test]
    fn catalog_refreshes_lister_choices_until_acp_supplies_them() {
        let mut config = SessionConfig::default();
        let mut catalog = ModelCatalog::default();
        let mut refresh = |config: &mut SessionConfig, id: &str| {
            let (tx, rx) = mpsc::channel();
            catalog.rx = Some(rx);
            tx.send(parse_models_list(&format!("Family\n  {id} Model [free]")))
                .unwrap();
            catalog.poll(&mut config.model);
        };
        refresh(&mut config, "initial");
        assert!(config.model.offers("initial"));
        refresh(&mut config, "updated");
        assert!(config.model.offers("updated"));
        assert!(!config.model.offers("initial"));
        config.update(&serde_json::json!([{
            "id": "model", "options": [{"value": "acp"}]
        }]));
        refresh(&mut config, "catalog");
        assert!(config.model.offers("acp"));
        assert!(!config.model.offers("catalog"));
    }
}
