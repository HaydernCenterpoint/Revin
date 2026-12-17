//! Model picker: groups raw ACP model variants by base model name and puts Thinking (effort),
//! Speed (Standard / Fast / Ultrafast) and variant toggles (Priority, 1M, Thinking) directly under
//! the selected model.
use super::*;
use agent::ConfigChoice;

// Dark icons from @lobehub/icons-static-png 2.13.0 (MIT, see assets/models/LICENSE).
#[derive(Clone, Copy)]
struct Logo {
    key: &'static str,
    bytes: &'static [u8],
}

macro_rules! logo {
    ($name:literal) => {
        Logo {
            key: $name,
            bytes: include_bytes!(concat!("../assets/models/", $name, ".png")),
        }
    };
}

impl Logo {
    fn paint(self, ui: &Ui, center: Pos2, size: f32) {
        let key = Id::unique(("model-logo", self.key));
        let texture = ui.ctx().data(|data| data.get_temp::<TextureHandle>(key));
        let texture = match texture {
            Some(texture) => texture,
            None => {
                let Ok(image) = image::load_from_memory(self.bytes) else {
                    return;
                };
                let size = [image.width() as usize, image.height() as usize];
                let pixels = ColorImage::from_rgba_unmultiplied(size, &image.to_rgba8());
                let texture = ui
                    .ctx()
                    .load_texture(self.key, pixels, TextureOptions::LINEAR);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(key, texture.clone()));
                texture
            }
        };
        ui.painter().image(
            texture.id(),
            Rect::from_center_size(center, Vec2::splat(size)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}

struct Brand {
    provider: &'static str,
    model: Logo,
}

fn identify(id: &str, name: &str, family: &str) -> Option<Brand> {
    for field in [id, name, family] {
        let lower = field.to_ascii_lowercase();
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            let (provider, model) = match token {
                "claude" | "anthropic" | "sonnet" | "opus" | "haiku" => ("Anthropic", logo!("claude")),
                "openai" | "gpt" | "chatgpt" | "codex" | "o1" | "o3" | "o4" => ("OpenAI", logo!("openai")),
                "gemini" | "gemma" | "google" => ("Google", logo!("gemini")),
                "grok" | "xai" => ("xAI", logo!("grok")),
                "meta" | "llama" => ("Meta", logo!("meta")),
                "mistral" | "mixtral" | "codestral" | "devstral" => ("Mistral AI", logo!("mistral")),
                "devin" | "swe" | "cognition" => ("Cognition", logo!("devin")),
                "deepseek" => ("DeepSeek", logo!("deepseek")),
                "kimi" | "moonshot" => ("Moonshot AI", logo!("kimi")),
                "glm" | "zhipu" => ("Z.ai", logo!("zhipu")),
                _ if token.starts_with("qwen") => ("Alibaba", logo!("qwen")),
                _ => continue,
            };
            return Some(Brand { provider, model });
        }
    }
    None
}

#[derive(Default)]
pub struct PickerState {
    pub query: String,
    was_open: bool,
}

#[derive(Default)]
pub struct PickerOutcome {
    pub model: Option<String>,
    pub thought: Option<String>,
    pub speed: Option<String>,
    pub manage: bool,
}

#[derive(Clone, Debug)]
pub struct ModelVariant {
    pub value: String,
    pub priority: bool,
    pub thinking: bool,
    pub long_ctx: bool,
}

#[derive(Clone, Debug)]
pub struct ModelGroup {
    pub base_name: String,
    pub variants: Vec<ModelVariant>,
}

impl ModelGroup {
    pub fn contains(&self, value: &str) -> bool {
        self.variants.iter().any(|v| v.value == value)
    }

    pub fn active_variant<'a>(&'a self, value: &str) -> &'a ModelVariant {
        self.variants
            .iter()
            .find(|v| v.value == value)
            .unwrap_or_else(|| self.default_variant())
    }

    pub fn default_variant(&self) -> &ModelVariant {
        self.variants
            .iter()
            .find(|v| !v.priority && !v.thinking && !v.long_ctx)
            .unwrap_or(&self.variants[0])
    }

    pub fn has_priority(&self) -> bool {
        self.variants.iter().any(|v| v.priority) && self.variants.iter().any(|v| !v.priority)
    }

    pub fn has_thinking_variant(&self) -> bool {
        self.variants.iter().any(|v| v.thinking) && self.variants.iter().any(|v| !v.thinking)
    }

    pub fn has_long_ctx(&self) -> bool {
        self.variants.iter().any(|v| v.long_ctx) && self.variants.iter().any(|v| !v.long_ctx)
    }

    /// Picks the variant matching the desired flags, preferring exact matches on all three.
    pub fn resolve(&self, priority: bool, thinking: bool, long_ctx: bool) -> String {
        self.variants
            .iter()
            .min_by_key(|v| {
                let d_prio = usize::from(v.priority != priority);
                let d_think = usize::from(v.thinking != thinking);
                let d_long = usize::from(v.long_ctx != long_ctx);
                d_prio + d_think + d_long
            })
            .map(|v| v.value.clone())
            .unwrap_or_default()
    }
}

/// Strips effort/speed/context suffixes so only the clean base model name is shown.
pub fn clean_base_name(name: &str) -> String {
    let mut parts: Vec<&str> = name.split_whitespace().collect();
    while parts.len() > 1 {
        let last = parts.last().copied().unwrap_or("");
        let is_suffix = matches!(
            last.to_ascii_lowercase().as_str(),
            "low"
                | "medium"
                | "high"
                | "xhigh"
                | "max"
                | "priority"
                | "thinking"
                | "1m"
                | "fast"
                | "ultrafast"
                | "standard"
        );
        if is_suffix {
            parts.pop();
        } else {
            break;
        }
    }
    parts.join(" ")
}

fn parse_variant(choice: &ConfigChoice) -> (String, ModelVariant) {
    let lower_id = choice.value.to_ascii_lowercase();
    let lower_name = choice.name.to_ascii_lowercase();
    let priority = lower_id.ends_with("-priority")
        || lower_id.contains("-priority-")
        || lower_name.split_whitespace().any(|w| w == "priority");
    let thinking = lower_id.contains("-thinking")
        || lower_name.split_whitespace().any(|w| w == "thinking");
    let long_ctx = lower_id.ends_with("-1m")
        || lower_id.contains("-1m-")
        || lower_name.split_whitespace().any(|w| w == "1m");
    let base_name = if lower_id.starts_with("fusion-") {
        choice.name.clone()
    } else {
        clean_base_name(&choice.name)
    };
    (
        base_name,
        ModelVariant {
            value: choice.value.clone(),
            priority,
            thinking,
            long_ctx,
        },
    )
}

/// Groups raw ACP models by clean base name, hiding Fusion pairs unless searched or active.
pub fn group_models(models: &[ConfigChoice], current: &str, query: &str) -> Vec<ModelGroup> {
    let q = query.trim().to_ascii_lowercase();
    let show_fusion = q.contains("fusion") || current.starts_with("fusion-");
    let mut groups: Vec<ModelGroup> = Vec::new();
    for m in models {
        let is_fusion = m.value.starts_with("fusion-");
        if is_fusion && !show_fusion {
            continue;
        }
        let (base_name, variant) = parse_variant(m);
        if let Some(existing) = groups
            .iter_mut()
            .find(|g| g.base_name.eq_ignore_ascii_case(&base_name))
        {
            existing.variants.push(variant);
        } else {
            groups.push(ModelGroup {
                base_name,
                variants: vec![variant],
            });
        }
    }
    if q.is_empty() {
        return groups;
    }
    groups
        .into_iter()
        .filter(|g| {
            let brand_match = identify(&g.variants[0].value, &g.base_name, "")
                .is_some_and(|b| b.provider.to_ascii_lowercase().contains(&q));
            g.base_name.to_ascii_lowercase().contains(&q)
                || brand_match
                || g.variants
                    .iter()
                    .any(|v| v.value.to_ascii_lowercase().contains(&q))
        })
        .collect()
}

fn choice(value: &str, name: &str) -> ConfigChoice {
    ConfigChoice {
        value: value.into(),
        name: name.into(),
        description: String::new(),
    }
}

/// Resolves the Thinking (thought_level) and Speed choices for a selected model.
/// Uses the live ACP config options when available for that model, or model-matched defaults on home.
pub fn model_controls(
    model_id: &str,
    live_model: &str,
    live_thoughts: &[ConfigChoice],
    live_speeds: &[ConfigChoice],
) -> (Vec<ConfigChoice>, Vec<ConfigChoice>) {
    let lower = model_id.to_ascii_lowercase();
    if lower == "adaptive" || lower.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if !live_thoughts.is_empty() && model_id == live_model {
        return (live_thoughts.to_vec(), live_speeds.to_vec());
    }
    let is_swe2 =
        lower.starts_with("swe-2") && !lower.starts_with("swe-2-1") && !lower.contains("flash");
    let is_swe21 = lower.starts_with("swe-2-1") || lower.starts_with("swe-2-flash");
    let thoughts = if is_swe2 {
        vec![
            choice("medium", "Medium"),
            choice("high", "High"),
            choice("max", "Max"),
        ]
    } else if !live_thoughts.is_empty()
        && !is_swe21
        && !lower.contains("opus-5")
        && !lower.contains("gpt-6")
    {
        live_thoughts.to_vec()
    } else {
        vec![
            choice("low", "Low"),
            choice("medium", "Medium"),
            choice("high", "High"),
            choice("xhigh", "XHigh"),
            choice("max", "Max"),
        ]
    };
    let speeds = if is_swe2 || is_swe21 {
        vec![
            choice("standard", "Standard"),
            choice("ultrafast", "Ultrafast"),
        ]
    } else {
        vec![choice("standard", "Standard"), choice("fast", "Fast")]
    };
    (thoughts, speeds)
}

fn title_case_effort(v: &str) -> &str {
    match v {
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "XHigh",
        "max" => "Max",
        "ultrafast" => "Ultrafast",
        "fast" => "Fast",
        "standard" => "Standard",
        other => other,
    }
}

/// Concise label for the composer model pill: base model name plus active thinking/speed.
pub fn button_label(
    models: &[ConfigChoice],
    model_id: &str,
    thought: &str,
    speed: &str,
    custom: bool,
) -> String {
    let raw_name = models
        .iter()
        .find(|m| m.value == model_id)
        .map(|m| m.name.as_str())
        .unwrap_or(if model_id.is_empty() {
            "Default model"
        } else {
            model_id
        });
    if custom || model_id.is_empty() || model_id == "adaptive" || model_id.starts_with("fusion-") {
        return raw_name.to_string();
    }
    let base = clean_base_name(raw_name);
    let mut tags: Vec<&str> = Vec::new();
    if !thought.is_empty() {
        tags.push(title_case_effort(thought));
    }
    if !speed.is_empty() && speed != "standard" {
        tags.push(title_case_effort(speed));
    }
    if model_id.ends_with("-priority") {
        tags.push("Priority");
    }
    if model_id.ends_with("-1m") {
        tags.push("1M");
    }
    if tags.is_empty() {
        base
    } else {
        format!("{base} · {}", tags.join(" · "))
    }
}

/// Narrow composers give the two pickers their own row above the action buttons.
pub fn extra_height(width: f32) -> f32 {
    if width < 540. { 32. } else { 0. }
}

pub fn mode_rect(composer: Rect, left_offset: f32, width: f32) -> Rect {
    let extra = extra_height(composer.width());
    let left = composer.left() + if extra > 0. { 12. } else { left_offset };
    rect(
        pos2(left, composer.bottom() - 35. - extra),
        width.min(154.).min(composer.width() * 0.38),
        26.,
    )
}

pub fn model_rect(composer: Rect, mode: Rect, voice_left: f32, width: f32) -> Rect {
    let right = if extra_height(composer.width()) > 0. {
        composer.right() - 12.
    } else {
        voice_left - 6.
    };
    // Keep room for the cloud or aicore indicator between the two buttons.
    let width = width.min(right - mode.right() - 26.);
    rect(pos2(right - width, mode.top()), width, 26.)
}

pub fn button(ui: &mut Ui, rect: Rect, salt: &str, id: &str, name: &str) -> Response {
    let response = hit(ui, rect, salt);
    let brand = identify(id, name, "");
    let mut left = rect.left() + 6.;
    if let Some(brand) = &brand {
        brand.model.paint(ui, pos2(left + 8., rect.center().y), 16.);
        left += 22.;
    }
    text_fit(
        ui,
        pos2(left, rect.center().y - 9.),
        name,
        13.5,
        FG2,
        rect.right() - left - 18.,
    );
    art::chevron(
        ui.painter(),
        pos2(rect.right() - 9., rect.center().y),
        Vec2::DOWN,
        SUB,
    );
    response.on_hover_text(match brand {
        Some(brand) => format!("{} · {name}\n{id}", brand.provider),
        None => name.to_owned(),
    })
}

/// Renders one compact model row showing only logo, clean model name, and checkmark when active.
pub fn compact_row(ui: &mut Ui, selected: bool, id: &str, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let brand = identify(id, name, "");
    let fill = if selected {
        BLUE.gamma_multiply(0.18)
    } else {
        motion::hover_fill(ui.ctx(), &resp, 14)
    };
    ui.painter().rect_filled(r, 7, fill);
    let center = pos2(r.left() + 18., r.center().y);
    if let Some(brand) = &brand {
        brand.model.paint(ui, center, 19.);
    } else {
        art::glyph(ui.painter(), center, '\u{e99a}', 14., SUB);
    }
    let font = if selected {
        semi(13.5)
    } else {
        FontId::proportional(13.5)
    };
    let max_w = (r.width() - 62.).max(40.);
    let mut job = eframe::egui::text::LayoutJob::single_section(
        name.to_owned(),
        TextFormat::simple(font, if selected { FG } else { FG2 }),
    );
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(max_w);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(r.left() + 36., r.center().y - galley.size().y * 0.5),
        galley,
        FG,
    );
    if selected {
        art::glyph(
            ui.painter(),
            pos2(r.right() - 14., r.center().y),
            '\u{e73e}',
            12.,
            BLUE,
        );
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if let Some(brand) = brand {
        resp.on_hover_text(format!("{} · {name}", brand.provider))
    } else {
        resp
    }
}

fn model_row(ui: &mut Ui, selected: bool, group: &ModelGroup) -> Response {
    compact_row(ui, selected, &group.variants[0].value, &group.base_name)
}

/// Compact grouped list for Settings ComboBoxes.
pub fn choices(ui: &mut Ui, models: &[ConfigChoice], current: &str) -> Option<String> {
    let groups = group_models(models, current, "");
    let mut picked = None;
    ScrollArea::vertical().max_height(320.).show(ui, |ui| {
        for group in &groups {
            if model_row(ui, group.contains(current), group).clicked() {
                picked = Some(group.default_variant().value.clone());
                ui.close();
            }
        }
    });
    picked
}

/// Compact pill button used inside the inline Thinking / Speed / Options tray under a model.
fn option_pill(ui: &mut Ui, label: &str, active: bool, icon: Option<char>) -> Response {
    let icon_w = if icon.is_some() { 14. } else { 0. };
    let text_w = text_width(ui, label, FontId::proportional(11.5));
    let w = (text_w + icon_w + 16.).max(42.);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 24.), Sense::click());
    let fill = if active {
        BLUE.gamma_multiply(0.28)
    } else {
        Color32::from_white_alpha(8).lerp_to_gamma(
            Color32::from_white_alpha(20),
            motion::hover(ui.ctx(), &resp),
        )
    };
    ui.painter().rect_filled(r, 6, fill);
    let stroke = if active {
        BLUE.gamma_multiply(0.75)
    } else {
        Color32::from_white_alpha(18)
    };
    ui.painter()
        .rect_stroke(r, 6, Stroke::new(1., stroke), StrokeKind::Inside);
    let color = if active { FG } else { FG2 };
    let mut x = r.left() + 8.;
    if let Some(ch) = icon {
        art::glyph(
            ui.painter(),
            pos2(x + 5., r.center().y),
            ch,
            10.5,
            if active { BLUE } else { FG2 },
        );
        x += 14.;
    }
    ui.painter().text(
        pos2(x + (r.right() - 8. - x) * 0.5, r.center().y),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        color,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Renders Thinking, Speed, and variant toggles directly underneath the selected model row.
fn model_settings_tray(
    ui: &mut Ui,
    group: &ModelGroup,
    current_model: &str,
    thoughts: &[ConfigChoice],
    current_thought: &str,
    speeds: &[ConfigChoice],
    current_speed: &str,
    out: &mut PickerOutcome,
) {
    let active = group.active_variant(current_model);
    let has_opts = group.has_priority() || group.has_thinking_variant() || group.has_long_ctx();
    let is_adaptive = current_model.eq_ignore_ascii_case("adaptive");
    if thoughts.is_empty() && speeds.is_empty() && !has_opts && !is_adaptive {
        return;
    }
    ui.add_space(2.);
    Frame::new()
        .fill(Color32::from_white_alpha(7))
        .stroke(Stroke::new(1., Color32::from_white_alpha(15)))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((ui.available_width()).max(120.));
            if is_adaptive {
                ui.label(
                    RichText::new("Automatically picks thinking effort and speed")
                        .size(11.5)
                        .color(SUB),
                );
                return;
            }
            if !thoughts.is_empty() {
                ui.label(RichText::new("Thinking").size(11.).color(SUB));
                ui.add_space(3.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 5.);
                    for opt in thoughts {
                        let is_on = current_thought.eq_ignore_ascii_case(&opt.value);
                        if option_pill(ui, &opt.name, is_on, None).clicked() && !is_on {
                            out.thought = Some(opt.value.clone());
                        }
                    }
                });
            }
            if !speeds.is_empty() {
                if !thoughts.is_empty() {
                    ui.add_space(6.);
                }
                ui.label(RichText::new("Speed").size(11.).color(SUB));
                ui.add_space(3.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 5.);
                    for opt in speeds {
                        let is_on = current_speed.eq_ignore_ascii_case(&opt.value)
                            || (current_speed.is_empty() && opt.value == "standard");
                        let icon = (opt.value != "standard").then_some('\u{e945}');
                        if option_pill(ui, &opt.name, is_on, icon).clicked() && !is_on {
                            out.speed = Some(opt.value.clone());
                        }
                    }
                });
            }
            if has_opts {
                if !thoughts.is_empty() || !speeds.is_empty() {
                    ui.add_space(6.);
                }
                ui.label(RichText::new("Options").size(11.).color(SUB));
                ui.add_space(3.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 5.);
                    if group.has_priority()
                        && option_pill(ui, "Priority", active.priority, Some('\u{e945}')).clicked()
                    {
                        out.model =
                            Some(group.resolve(!active.priority, active.thinking, active.long_ctx));
                    }
                    if group.has_thinking_variant()
                        && option_pill(ui, "Thinking", active.thinking, None).clicked()
                    {
                        out.model =
                            Some(group.resolve(active.priority, !active.thinking, active.long_ctx));
                    }
                    if group.has_long_ctx()
                        && option_pill(ui, "1M context", active.long_ctx, None).clicked()
                    {
                        out.model =
                            Some(group.resolve(active.priority, active.thinking, !active.long_ctx));
                    }
                });
            }
        });
    ui.add_space(4.);
}

/// Shared clean model picker popup used by both the home and chat composers.
pub fn show_menu(
    anchor: &Response,
    state: &mut PickerState,
    models: &[ConfigChoice],
    current_model: &str,
    live_model: &str,
    live_thoughts: &[ConfigChoice],
    current_thought: &str,
    live_speeds: &[ConfigChoice],
    current_speed: &str,
    custom: bool,
) -> PickerOutcome {
    let mut out = PickerOutcome::default();
    let shown = motion::menu_stay_open(anchor, 336., |ui| {
        let just_opened = !state.was_open;
        if just_opened {
            state.query.clear();
            state.was_open = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            ui.close();
            return;
        }

        // Top search bar to find any model quickly without scrolling.
        Frame::new()
            .fill(Color32::from_white_alpha(8))
            .stroke(Stroke::new(1., Color32::from_white_alpha(18)))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon_r, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
                    art::glyph(ui.painter(), icon_r.center(), '\u{e721}', 12., SUB);
                    let resp = ui.add(
                        TextEdit::singleline(&mut state.query)
                            .desired_width(f32::INFINITY)
                            .frame(Frame::NONE)
                            .font(FontId::proportional(13.))
                            .text_color(FG)
                            .hint_text(RichText::new("Search models").color(SUB)),
                    );
                    if just_opened {
                        resp.request_focus();
                    }
                });
            });
        ui.add_space(4.);

        let groups = group_models(models, current_model, &state.query);
        let (thoughts, speeds) = if custom {
            (Vec::new(), Vec::new())
        } else {
            model_controls(current_model, live_model, live_thoughts, live_speeds)
        };

        ScrollArea::vertical()
            .min_scrolled_height(320.)
            .max_height(360.)
            .id_salt("model_picker_scroll")
            .show(ui, |ui| {
                if groups.is_empty() {
                    let msg = if models.is_empty() {
                        "Loading models..."
                    } else {
                        "No matching models"
                    };
                    ui.add_space(8.);
                    ui.label(RichText::new(msg).color(SUB).size(13.));
                    return;
                }
                for group in &groups {
                    let is_selected = group.contains(current_model);
                    if model_row(ui, is_selected, group).clicked() && !is_selected {
                        out.model = Some(group.default_variant().value.clone());
                        if custom {
                            ui.close();
                        }
                    }
                    if is_selected && !custom {
                        model_settings_tray(
                            ui,
                            group,
                            current_model,
                            &thoughts,
                            current_thought,
                            &speeds,
                            current_speed,
                            &mut out,
                        );
                    }
                }
            });

        ui.add_space(2.);
        ui.separator();
        let footer = if custom {
            "aicore model settings..."
        } else {
            "Manage models..."
        };
        let (r, resp) = hover_row(ui, 28.);
        ui.painter().text(
            pos2(r.left() + 8., r.center().y),
            Align2::LEFT_CENTER,
            footer,
            FontId::proportional(12.5),
            SUB,
        );
        if resp.clicked() {
            out.manage = true;
            ui.close();
        }
    });
    if shown.is_none() {
        state.was_open = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_models_leave_the_mode_picker_clickable() {
        for width in [300., 366., 539., 540., 685.] {
            let composer = rect(pos2(50., 80.), width, 120. + extra_height(width));
            for (left, right) in [(98., 132.), (70., 110.)] {
                let mode = mode_rect(composer, left, 200.);
                let model = model_rect(composer, mode, composer.right() - right, 214.);
                assert!(model.left() >= mode.right() + 25.);
                assert!(model.width() >= 100.);
                assert!(composer.contains_rect(model));
            }
        }
    }

    #[test]
    fn recognizes_models_and_decodes_both_marks() {
        for (id, provider) in [
            ("anthropic/claude-sonnet-4", "Anthropic"),
            ("gpt-5", "OpenAI"),
            ("o4-mini", "OpenAI"),
            ("gemini-2.5-pro", "Google"),
            ("swe-2-flash", "Cognition"),
            ("grok-4", "xAI"),
            ("meta-llama/Llama-3", "Meta"),
            ("deepseek-v3", "DeepSeek"),
            ("qwen3-coder", "Alibaba"),
            ("kimi-k2", "Moonshot AI"),
            ("glm-5", "Z.ai"),
            ("codestral", "Mistral AI"),
        ] {
            let brand = identify(id, "", "").unwrap();
            assert_eq!(brand.provider, provider);
            assert_eq!(image::load_from_memory(brand.model.bytes).unwrap().width(), 72);
        }
        assert!(identify("studio1", "metadata", "").is_none());
        assert_eq!(
            identify("custom", "Claude Opus", "").unwrap().provider,
            "Anthropic"
        );
    }

    #[test]
    fn groups_variants_cleanly_and_hides_fusion_unless_searched() {
        let mk = |v: &str, n: &str| ConfigChoice {
            value: v.into(),
            name: n.into(),
            description: String::new(),
        };
        let raw = vec![
            mk("adaptive", "Adaptive"),
            mk("swe-2-1-medium", "SWE-2.1 Medium"),
            mk("swe-2-1-priority", "SWE-2.1 Priority"),
            mk("swe-2-high", "SWE-2 High"),
            mk("swe-2-medium-priority", "SWE-2 Medium Priority"),
            mk("swe-2-flash-medium", "SWE-2 Flash Medium"),
            mk("claude-opus-4-6", "Claude Opus 4.6"),
            mk("claude-opus-4-6-thinking", "Claude Opus 4.6 Thinking"),
            mk("claude-opus-4-6-1m", "Claude Opus 4.6 1M"),
            mk("claude-opus-4-6-thinking-1m", "Claude Opus 4.6 Thinking 1M"),
            mk(
                "fusion-claude-opus-5-5-medium-sidekick-swe-2-1-medium",
                "Fusion (Claude Opus 5.5 + SWE-2.1)",
            ),
        ];
        let groups = group_models(&raw, "swe-2-high", "");
        let names: Vec<&str> = groups.iter().map(|g| g.base_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Adaptive",
                "SWE-2.1",
                "SWE-2",
                "SWE-2 Flash",
                "Claude Opus 4.6"
            ]
        );
        let swe2 = &groups[2];
        assert!(swe2.has_priority());
        assert_eq!(swe2.resolve(true, false, false), "swe-2-medium-priority");
        assert_eq!(swe2.resolve(false, false, false), "swe-2-high");

        let opus = &groups[4];
        assert!(opus.has_thinking_variant() && opus.has_long_ctx());
        assert_eq!(
            opus.resolve(false, true, true),
            "claude-opus-4-6-thinking-1m"
        );

        let fusion = group_models(&raw, "swe-2-high", "fusion");
        assert_eq!(fusion.len(), 1);
    }
}

