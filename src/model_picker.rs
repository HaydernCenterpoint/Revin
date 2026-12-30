//! Model families and tuning for a single connected source at a time.
use super::*;
use agent::{ConfigChoice, ModelEntry};

// First-party site marks and provenance: assets/models/official/SOURCES.md.
#[derive(Clone, Copy)]
struct Logo {
    key: &'static str,
    bytes: &'static [u8],
}

macro_rules! logo {
    ($name:literal) => {
        Logo {
            key: $name,
            bytes: include_bytes!(concat!("../assets/models/official/", $name, ".png")),
        }
    };
}

impl Logo {
    fn paint(self, ui: &Ui, center: Pos2, size: f32) {
        let light = theme::is_light();
        let logo = if light { self } else { match self.key {
            "chatgpt" => logo!("chatgpt-dark"),
            "devin" => logo!("devin-dark"),
            "cohere" => logo!("cohere-dark"),
            _ => self,
        }};
        let key = Id::unique(("model-logo", self.key, light));
        let texture = ui.ctx().data(|data| data.get_temp::<TextureHandle>(key));
        let texture = match texture {
            Some(texture) => texture,
            None => {
                let Ok(image) = image::load_from_memory(logo.bytes) else {
                    return;
                };
                let size = [image.width() as usize, image.height() as usize];
                let image = image.to_rgba8();
                let pixels = ColorImage::from_rgba_unmultiplied(size, &image);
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

/// Paints the logo that goes with a name. Returns whether there is one.
pub fn paint_known_brand(ui: &Ui, center: Pos2, size: f32, name: &str) -> bool {
    let brand = identify(name, "", "");
    if let Some(brand) = &brand {
        brand.model.paint(ui, center, size);
    }
    brand.is_some()
}

/// The logo of a company or model family, by name.
pub fn paint_brand(ui: &Ui, center: Pos2, size: f32, name: &str) {
    match identify(name, "", "") {
        Some(brand) => brand.model.paint(ui, center, size),
        None => snapicon::paint(ui.painter(), center, snapicon::Icon::Sparkles, size - 1., theme::fg2(), 0.),
    }
}

pub(super) struct Brand {
    provider: &'static str,
    model: Logo,
}

fn identify(id: &str, name: &str, family: &str) -> Option<Brand> {
    for field in [id, name, family] {
        let lower = field.to_ascii_lowercase();
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            let (provider, model) = match token {
                "claude" | "anthropic" | "sonnet" | "opus" | "haiku" | "fable" => ("Anthropic", logo!("claude")),
                "openai" | "gpt" | "chatgpt" | "codex" | "o1" | "o3" | "o4" | "o3mini" => ("OpenAI", logo!("chatgpt")),
                "gemini" | "gemma" | "google" | "antigravity" => ("Google", logo!("gemini")),
                "grok" | "xai" => ("xAI", logo!("grok")),
                "meta" | "llama" | "muse" => ("Meta", logo!("meta")),
                "nvidia" | "nemotron" => ("NVIDIA", logo!("nvidia")),
                "amazon" | "ergo" | "nova" => ("Amazon", logo!("amazon")),
                "mistral" | "mixtral" | "codestral" | "devstral" => ("Mistral AI", logo!("mistral")),
                "devin" | "swe" | "cognition" | "fusion" | "adaptive" => ("Cognition", logo!("devin")),
                "deepseek" => ("DeepSeek", logo!("deepseek")),
                "kimi" | "moonshot" => ("Moonshot AI", logo!("kimi")),
                "glm" | "zhipu" | "zai" => ("Z.ai", logo!("zai")),
                "minimax" => ("MiniMax", logo!("minimax")),
                "perplexity" | "sonar" => ("Perplexity", logo!("perplexity")),
                "codebuddy" => ("Tencent", logo!("codebuddy")),
                "cohere" | "command" => ("Cohere", logo!("cohere")),
                "ollama" => ("Ollama", logo!("ollama")),
                "openrouter" => ("OpenRouter", logo!("openrouter")),
                "cursor" => ("Cursor", logo!("cursor")),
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
    pub free_only: bool,
    pub inspected: Option<String>,
    pub effort_open: bool,
    provider: Option<&'static str>,
    narrow_detail: bool,
    source: String,
    was_open: bool,
}

#[derive(Default)]
pub struct PickerOutcome {
    pub model: Option<String>,
    pub thought: Option<String>,
    pub speed: Option<String>,
    pub toggle_pin: Option<String>,
    pub manage: bool,
}

#[derive(Clone, Debug)]
pub struct ModelVariant {
    pub value: String,
    pub name: String,
    pub default_effort: String,
    pub fast: bool,
    pub priority: bool,
    pub thinking: bool,
    pub long_ctx: bool,
}

#[derive(Clone, Debug)]
pub struct ModelGroup {
    pub base_name: String,
    pub is_fusion: bool,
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
            .find(|v| !v.fast && !v.priority && !v.thinking && !v.long_ctx)
            .or_else(|| self.variants.iter().find(|v| !v.fast && !v.priority && !v.long_ctx))
            .unwrap_or(&self.variants[0])
    }

    pub fn has_priority(&self) -> bool {
        self.variants.iter().any(|v| v.priority) && self.variants.iter().any(|v| !v.priority)
    }

    pub fn has_fast(&self) -> bool {
        self.variants.iter().any(|v| v.fast) && self.variants.iter().any(|v| !v.fast)
    }

    /// The efforts that have a model of their own, from the lowest to the highest.
    pub fn efforts(&self) -> Vec<ConfigChoice> {
        const ORDER: [&str; 8] = ["", "none", "minimal", "low", "medium", "high", "xhigh", "max"];
        let mut all: Vec<ConfigChoice> = ORDER
            .into_iter()
            .filter(|effort| self.variants.iter().any(|v| v.default_effort == *effort))
            .map(|effort| choice(effort, if effort.is_empty() { "Default" } else { title_case_effort(effort) }))
            .collect();
        if all.len() < 2 {
            all.clear();
        }
        all
    }

    pub fn has_thinking_variant(&self) -> bool {
        self.variants.iter().any(|v| v.thinking) && self.variants.iter().any(|v| !v.thinking)
    }

    pub fn has_long_ctx(&self) -> bool {
        self.variants.iter().any(|v| v.long_ctx) && self.variants.iter().any(|v| !v.long_ctx)
    }

    /// The variant closest to `want`. Not every effort has every switch, so what was just picked
    /// comes first: the effort with `keep_effort`, otherwise the switches.
    pub fn resolve(&self, want: &ModelVariant, keep_effort: bool) -> String {
        self.variants
            .iter()
            .min_by_key(|v| {
                let switches = usize::from(v.fast != want.fast)
                    + usize::from(v.priority != want.priority)
                    + usize::from(v.thinking != want.thinking)
                    + usize::from(v.long_ctx != want.long_ctx);
                let effort = usize::from(!v.default_effort.eq_ignore_ascii_case(&want.default_effort));
                if keep_effort { (effort, switches) } else { (switches, effort) }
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
            "no" | "none"
                | "minimal"
                | "low"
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

fn infer_effort_from_id(id: &str, name: &str) -> String {
    for src in [id, name] {
        for tok in src
            .to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .rev()
        {
            match tok {
                "xhigh" => return "xhigh".into(),
                "max" => return "max".into(),
                "high" => return "high".into(),
                "medium" => return "medium".into(),
                "low" => return "low".into(),
                "minimal" => return "minimal".into(),
                "none" => return "none".into(),
                _ => {}
            }
        }
    }
    String::new()
}

fn parse_variant(choice: &ConfigChoice) -> (String, ModelVariant) {
    let lower_id = choice.value.to_ascii_lowercase();
    let lower_name = choice.name.to_ascii_lowercase();
    // Some models call their fast variant "-priority" in the ID, so the name decides.
    let fast = lower_id.ends_with("-fast")
        || lower_id.ends_with("-lightning")
        || lower_name.split_whitespace().any(|w| matches!(w, "fast" | "ultrafast"));
    let priority = !fast
        && (lower_id.ends_with("-priority")
            || lower_id.contains("-priority-")
            || lower_name.split_whitespace().any(|w| w == "priority"));
    let thinking = lower_id.contains("-thinking")
        || lower_name.split_whitespace().any(|w| w == "thinking");
    let long_ctx = lower_id.ends_with("-1m")
        || lower_id.contains("-1m-")
        || lower_name.split_whitespace().any(|w| w == "1m");
    let is_fusion = lower_id.starts_with("fusion-");
    let base_name = if is_fusion {
        "Fusion".into()
    } else {
        clean_base_name(&choice.name)
    };
    let default_effort = infer_effort_from_id(&choice.value, &choice.name);
    (
        base_name,
        ModelVariant {
            value: choice.value.clone(),
            name: choice.name.clone(),
            default_effort,
            fast,
            priority,
            thinking,
            long_ctx,
        },
    )
}

/// Groups raw ACP models by clean base name; all Fusion pairs collapse into a single "Fusion" group.
pub fn group_models(models: &[ConfigChoice], _current: &str, query: &str) -> Vec<ModelGroup> {
    let q = query.trim().to_ascii_lowercase();
    let mut groups: Vec<ModelGroup> = Vec::new();
    for m in models {
        let is_fusion = m.value.starts_with("fusion-");
        let (base_name, variant) = parse_variant(m);
        if let Some(existing) = groups
            .iter_mut()
            .find(|g| g.base_name.eq_ignore_ascii_case(&base_name))
        {
            existing.variants.push(variant);
        } else {
            groups.push(ModelGroup {
                base_name,
                is_fusion,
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
        icon: String::new(),
    }
}

/// The effort and speed settings of an agent that has them apart from the model. Without such
/// settings they are part of the model ID, and `ModelGroup` offers them.
pub fn model_controls(
    model_id: &str,
    live_model: &str,
    live_thoughts: &[ConfigChoice],
    live_speeds: &[ConfigChoice],
) -> (Vec<ConfigChoice>, Vec<ConfigChoice>) {
    let lower = model_id.to_ascii_lowercase();
    if live_thoughts.is_empty() || lower == "adaptive" || lower.is_empty() || lower.starts_with("fusion-") {
        return (Vec::new(), Vec::new());
    }
    if model_id == live_model {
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
    } else if !is_swe21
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
        "none" => "None",
        "minimal" => "Minimal",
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

/// Finds the best matching catalog pricing entry for a model group at a given effort and speed.
fn catalog_entry<'a>(
    catalog: &'a [ModelEntry],
    group: &ModelGroup,
    variant_id: &str,
    effort: &str,
    speed: &str,
) -> Option<&'a ModelEntry> {
    // Every Fusion pair has its own price.
    if group.is_fusion
        && let Some(pair) = catalog.iter().find(|e| e.id == variant_id)
    {
        return Some(pair);
    }
    let want_fast = !speed.is_empty() && speed != "standard";
    let fam: Vec<&ModelEntry> = catalog
        .iter()
        .filter(|e| e.family.eq_ignore_ascii_case(&group.base_name) || e.id == variant_id)
        .collect();
    if fam.is_empty() {
        return catalog.iter().find(|e| e.id == variant_id);
    }
    let is_fast_entry = |e: &ModelEntry| {
        let id = e.id.to_ascii_lowercase();
        id.ends_with("-fast")
            || id.ends_with("-lightning")
            || (id.ends_with("-priority") && !variant_id.ends_with("-priority"))
    };
    if want_fast {
        if let Some(hit) = fam
            .iter()
            .copied()
            .find(|e| is_fast_entry(e) && (effort.is_empty() || e.id.contains(effort)))
        {
            return Some(hit);
        }
        if let Some(hit) = fam.iter().copied().find(|e| is_fast_entry(e)) {
            return Some(hit);
        }
    }
    if let Some(exact) = fam.iter().copied().find(|e| e.id == variant_id) {
        return Some(exact);
    }
    fam.iter()
        .copied()
        .find(|e| !is_fast_entry(e) && (effort.is_empty() || e.id.contains(effort)))
        .or_else(|| fam.first().copied())
}

/// Smooth iOS-style pill toggle switch matching the Devin model detail card.
pub(super) fn toggle_switch(ui: &mut Ui, id_salt: &str, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(38., 21.), Sense::click());
    let t = ui.ctx().animate_bool_with_time(ui.scope_id().with(id_salt), on, 0.15);
    let track = theme::tint(30).lerp_to_gamma(theme::primary(), t);
    ui.painter().rect_filled(r, 10.5, track);
    let thumb_x = r.left() + 10.5 + t * (r.width() - 21.);
    ui.painter()
        .circle_filled(pos2(thumb_x, r.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn fast_label(variant: &ModelVariant) -> &'static str {
    if variant.name.to_ascii_lowercase().contains("ultrafast") { "Ultrafast" } else { "Fast" }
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
    if custom || model_id.is_empty() || model_id == "adaptive" {
        return raw_name.to_string();
    }
    if model_id.starts_with("fusion-") {
        return match fusion_names(model_id, raw_name) {
            Some([lead, _]) => format!("Fusion · {lead}"),
            None => "Fusion".into(),
        };
    }
    let base = clean_base_name(raw_name);
    let mut tags: Vec<&str> = Vec::new();
    let (_, variant) = parse_variant(&choice(model_id, raw_name));
    let named = raw_name != model_id;
    if !thought.is_empty() {
        tags.push(title_case_effort(thought));
    } else if named && !variant.default_effort.is_empty() {
        tags.push(title_case_effort(&variant.default_effort));
    }
    if speed.is_empty() && named && variant.fast {
        tags.push(fast_label(&variant));
    }
    if !speed.is_empty() && speed != "standard" {
        tags.push(title_case_effort(speed));
    }
    if variant.priority {
        tags.push("Priority");
    }
    if model_id.ends_with("-1m") {
        tags.push("1M");
    }
    if tags.is_empty() {
        base
    } else {
        format!("{base} {}", tags.join(" "))
    }
}

/// Narrow composers give the two pickers their own row above the action buttons.
pub fn extra_height(width: f32) -> f32 {
    if theme::desktop() {
        if width < 330. { 36. } else { 0. }
    } else if width < 540. {
        32.
    } else {
        0.
    }
}

pub fn toolbar_y(composer: Rect) -> f32 {
    if theme::desktop() {
        Composer::new(composer.width(), false)
            .send(composer)
            .center()
            .y
    } else {
        composer.bottom() - 22.
    }
}

pub fn mode_rect(composer: Rect, left_offset: f32, width: f32) -> Rect {
    let extra = extra_height(composer.width());
    let icons_only = theme::desktop() && extra == 0. && composer.width() < 600.;
    let left = composer.left()
        + if extra > 0. {
            12.
        } else if icons_only {
            65.
        } else {
            left_offset
        };
    rect(
        pos2(left, toolbar_y(composer) - 13. - extra),
        if icons_only {
            28.
        } else {
            width.min(176.).min(composer.width() * 0.38)
        },
        26.,
    )
}

fn effort_note(value: &str) -> &'static str {
    match value.to_ascii_lowercase().as_str() {
        "none" | "off" => "No extra thinking",
        "minimal" => "Barely thinks",
        "low" => "Quick answers",
        "medium" => "Everyday work",
        "high" => "Harder tasks",
        "xhigh" => "Complex problems",
        "max" => "Thinks the longest",
        _ => "",
    }
}

/// Reasoning levels, unfolding below their row. Returns the one that was picked.
fn effort_list(
    ui: &mut Ui,
    options: &[ConfigChoice],
    current: &str,
    open: bool,
) -> Option<String> {
    const ROW: f32 = 32.;
    const PAD: f32 = 4.;
    let t = motion::reveal(ui.ctx(), ui.scope_id().with("effort_list"), open);
    if t <= 0.01 {
        return None;
    }
    let full = options.len() as f32 * ROW + PAD * 2.;
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(width, (full + 4.) * t), Sense::hover());
    let shown = Rect::from_min_max(area.min + vec2(0., 4. * t), area.max);
    let mut list = child(ui, shown, "effort_rows");
    list.set_clip_rect(shown.intersect(ui.clip_rect()));
    list.multiply_opacity(t);
    let ui = &mut list;
    let card = rect(shown.min, width, full);
    ui.painter().rect_filled(card, 9, theme::tint(9));
    ui.painter()
        .rect_stroke(card, 9, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    let mut picked = None;
    for (i, option) in options.iter().enumerate() {
        let r = rect(
            card.min + vec2(PAD, PAD + i as f32 * ROW),
            width - PAD * 2.,
            ROW,
        );
        let on = option.value.eq_ignore_ascii_case(current);
        let resp = hit(ui, r, &format!("effort_{}", option.value));
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &option.name));
        let p = ui.painter();
        if on {
            p.rect_filled(r, 6, theme::primary().gamma_multiply(0.18));
        }
        // One bar per level, filled up to this one.
        let bars = options.len();
        let bar = (20. / bars as f32 - 1.5).max(1.5);
        for n in 0..bars {
            let height = 4. + 9. * (n + 1) as f32 / bars as f32;
            let at = pos2(r.left() + 10. + n as f32 * (bar + 1.5), r.center().y + 6.5 - height);
            let ink = match (n <= i, on) {
                (true, true) => theme::primary(),
                (true, false) => theme::fg2(),
                _ => theme::tint(34),
            };
            p.rect_filled(rect(at, bar, height), 1, ink);
        }
        let ink = if on || resp.hovered() { theme::fg() } else { theme::fg2() };
        let at = r.left_center() + vec2(42., 0.);
        let font = if on { semi(13.) } else { FontId::proportional(13.) };
        let name = centered_label(ui, at, &option.name, font, ink, 80.);
        let end = r.right() - 28.;
        let note = effort_note(&option.value);
        let font = FontId::proportional(11.5);
        if !note.is_empty() && name.right() + 10. + text_width(ui, note, font.clone()) <= end {
            let at = pos2(end, r.center().y);
            ui.painter().text(at, Align2::RIGHT_CENTER, note, font, theme::sub());
        }
        if on {
            let at = r.right_center() - vec2(14., 0.);
            snapicon::paint(ui.painter(), at, snapicon::Icon::Check, 10., theme::primary(), 0.);
        }
        if open && resp.clicked() {
            picked = Some(option.value.clone());
        }
    }
    picked
}

/// Maps an ACP mode option (its _meta icon or mode value) to its animated SnapIcon.
pub fn mode_icon(choice: &ConfigChoice) -> snapicon::Icon {
    match choice.icon.as_str() {
        "code" | "code-xml" => return snapicon::Icon::Code,
        "sparkles" => return snapicon::Icon::Sparkles,
        "message-circle" => return snapicon::Icon::MessageCircle,
        "file-text" | "file-pen" => return snapicon::Icon::FileText,
        "shield-off" | "shield-alert" => return snapicon::Icon::ShieldOff,
        "shield" => return snapicon::Icon::ShieldCheck,
        "bot" => return snapicon::Icon::Bot,
        "pencil" => return snapicon::Icon::Edit,
        _ => {}
    }
    match choice.value.as_str() {
        "accept-edits" | "code" | "normal" => snapicon::Icon::Code,
        "smart" => snapicon::Icon::Sparkles,
        "ask" | "read-only" => snapicon::Icon::MessageCircle,
        "plan" => snapicon::Icon::FileText,
        "bypass" => snapicon::Icon::ShieldOff,
        "auto" => snapicon::Icon::ShieldCheck,
        "autonomous" => snapicon::Icon::Bot,
        _ => snapicon::Icon::Code,
    }
}

/// Width needed for the mode button (leading SnapIcon + label + subtle padding).
pub fn mode_button_width(ui: &Ui, name: &str) -> f32 {
    text_width(ui, name, FontId::proportional(13.5)).min(150.) + 34.
}

/// Renders the mode trigger button next to the slash button with animated SnapIcon and mode name.
pub fn mode_button(ui: &mut Ui, r: Rect, salt: &str, choice: &ConfigChoice) -> Response {
    let tip = if choice.description.is_empty() {
        "Mode (Shift+Tab)".to_string()
    } else {
        format!("Mode (Shift+Tab)\n{}", choice.description)
    };
    let resp = hit(ui, r, salt).on_hover_text(format!("{} · {tip}", choice.name));
    let color = if resp.hovered() { theme::fg() } else { theme::fg2() };
    let icon = mode_icon(choice);
    snapicon::paint_resp(ui, pos2(r.left() + 14., r.center().y), icon, 13.5, color, &resp);
    if r.width() <= 32. {
        return resp;
    }
    centered_label(
        ui,
        pos2(r.left() + 28., r.center().y),
        &choice.name,
        FontId::proportional(13.5),
        color,
        r.width() - 32.,
    );
    resp
}

/// Mode dropdown matching the Devin app: leading icon, mode name, wrapped description, checkmark.
pub fn show_mode_menu(anchor: &Response, modes: &[ConfigChoice], current: &str) -> Option<String> {
    let mut picked = None;
    motion::menu(anchor, 296., |ui| {
        for m in modes {
            let active = m.value == current;
            let desc = m.description.trim();
            let text_w = (ui.available_width() - 62.).max(80.);
            let title_font = if active {
                semi(13.5)
            } else {
                FontId::proportional(13.5)
            };
            let title_g = ui.painter().layout(m.name.clone(), title_font, theme::fg(), text_w);
            let desc_g = (!desc.is_empty()).then(|| {
                ui.painter()
                    .layout(desc.to_owned(), FontId::proportional(12.), theme::sub(), text_w)
            });
            let row_h = 14. + title_g.size().y + desc_g.as_ref().map_or(0., |g| 2. + g.size().y);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h.max(34.)), Sense::click());
            let fill = if active {
                theme::tint(14)
            } else {
                motion::hover_fill(ui.ctx(), &resp, 14)
            };
            ui.painter().rect_filled(r, 7, fill);
            let icon_y = r.top() + 7. + title_g.size().y * 0.5;
            snapicon::paint_resp(
                ui,
                pos2(r.left() + 17., icon_y),
                mode_icon(m),
                13.5,
                if active || resp.hovered() { theme::fg() } else { theme::fg2() },
                &resp,
            );
            ui.painter().galley(pos2(r.left() + 34., r.top() + 7.), title_g, theme::fg());
            if let Some(dg) = desc_g {
                ui.painter()
                    .galley(pos2(r.left() + 34., r.top() + 7. + 19.), dg, theme::sub());
            }
            if active {
                art::glyph(
                    ui.painter(),
                    pos2(r.right() - 14., icon_y),
                    '\u{e73e}',
                    12.,
                    theme::fg(),
                );
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                picked = Some(m.value.clone());
                ui.close();
            }
        }
    });
    picked
}

/// Cycles to the next mode when the user presses Shift+Tab (matching Devin's SwitchToNextMode).
pub fn cycle_mode(modes: &[ConfigChoice], current: &str) -> Option<String> {
    if modes.len() < 2 {
        return None;
    }
    let idx = modes.iter().position(|m| m.value == current).unwrap_or(0);
    Some(modes[(idx + 1) % modes.len()].value.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderAction {
    Pick,
    Select(PathBuf),
    /// Work in this folder too.
    Add(PathBuf),
    Drop(PathBuf),
    PickMore,
    Workspaces,
    OpenEditor,
}

/// Abbreviates the user's home directory prefix to ~ for clean path display in the folder menu.
pub fn short_path(path: &std::path::Path) -> String {
    let s = path.display().to_string();
    let home = platform::home().display().to_string();
    if !home.is_empty() && s.starts_with(&home) {
        let tail = &s[home.len()..];
        if tail.is_empty() {
            return "~".into();
        }
        if tail.starts_with('/') || tail.starts_with('\\') {
            return format!("~{tail}");
        }
    }
    s
}

pub fn folder_name(path: &std::path::Path) -> String {
    if path == crate::platform::no_project() {
        return "No project".into();
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

fn folder_menu_row(
    ui: &mut Ui,
    path: &std::path::Path,
    active: bool,
) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let fill = if active {
        theme::tint(14)
    } else {
        motion::hover_fill(ui.ctx(), &resp, 14)
    };
    ui.painter().rect_filled(r, 7, fill);
    let icon_col = if active || resp.hovered() { theme::fg() } else { theme::fg2() };
    snapicon::paint_resp(
        ui,
        pos2(r.left() + 17., r.center().y),
        if path == crate::platform::no_project() { snapicon::Icon::MessageCircle } else { snapicon::Icon::Folder },
        13.5,
        icon_col,
        &resp,
    );
    let name = folder_name(path);
    let no_project = path == crate::platform::no_project();
    let short = if no_project { "Chat without a folder".to_owned() } else { short_path(path) };
    let right_pad = if active { 30. } else { 10. };
    let name_left = r.left() + 34.;
    let max_name = ((r.width() - right_pad - 34.) * 0.55).max(80.);
    let mut name_job = crate::ui::text::LayoutJob::single_section(
        name,
        TextFormat::simple(
            if active { semi(13.5) } else { FontId::proportional(13.5) },
            theme::fg(),
        ),
    );
    name_job.wrap = crate::ui::text::TextWrapping::truncate_at_width(max_name);
    let name_g = ui.painter().layout_job(name_job);
    let path_left = name_left + name_g.size().x + 8.;
    ui.painter().galley(
        pos2(name_left, r.center().y - name_g.size().y * 0.5),
        name_g,
        theme::fg(),
    );
    let path_w = r.right() - right_pad - path_left;
    if path_w >= 40. {
        let mut path_job = crate::ui::text::LayoutJob::single_section(
            short,
            TextFormat::simple(FontId::proportional(12.), theme::sub()),
        );
        path_job.wrap = crate::ui::text::TextWrapping::truncate_at_width(path_w);
        let path_g = ui.painter().layout_job(path_job);
        ui.painter().galley(
            pos2(path_left, r.center().y - path_g.size().y * 0.5),
            path_g,
            theme::sub(),
        );
    }
    if active {
        art::glyph(
            ui.painter(),
            pos2(r.right() - 14., r.center().y),
            '\u{e73e}',
            12.,
            theme::fg(),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(path.display().to_string())
}

fn folder_action_row(ui: &mut Ui, icon: snapicon::Icon, label: &str) -> Response {
    let (r, resp) = hover_row(ui, 30.);
    let col = if resp.hovered() { theme::fg() } else { theme::fg2() };
    snapicon::paint_resp(ui, pos2(r.left() + 17., r.center().y), icon, 13., col, &resp);
    ui.painter().text(
        pos2(r.left() + 34., r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        theme::fg(),
    );
    resp
}

/// A folder with a small button at its end. Returns the row and whether the button was pressed.
fn folder_row_with(ui: &mut Ui, path: &std::path::Path, icon: snapicon::Icon, tip: &str) -> (Response, bool) {
    let full = ui.available_width();
    let mut row = None;
    let mut pressed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        ui.scope(|ui| {
            ui.set_max_width(full - 34.);
            row = Some(folder_menu_row(ui, path, false));
        });
        let (r, _) = ui.allocate_exact_size(vec2(32., 34.), Sense::hover());
        let name = format!("{tip}: {}", folder_name(path));
        let button = hit(ui, r, &name).on_hover_text(tip);
        ui.painter().rect_filled(r, 7, motion::hover_fill(ui.ctx(), &button, 18));
        art::icon_resp(ui, r.center(), icon, 13., theme::fg2(), &button);
        pressed = button.clicked();
    });
    (row.unwrap(), pressed)
}

/// Folder dropdown: the working directory, the folders added to it, recent ones, and actions.
/// Adding and removing keeps it open.
pub fn show_folder_menu(
    anchor: &Response,
    current: &std::path::Path,
    more: &[PathBuf],
    recent: &[PathBuf],
) -> Option<FolderAction> {
    let mut action = None;
    motion::menu_stay_open(anchor, 380., |ui| {
        section_header(ui, "Working directory");
        let _ = folder_menu_row(ui, current, true);
        let no_project = crate::platform::no_project();
        if current != no_project && folder_menu_row(ui, &no_project, false).clicked() {
            action = Some(FolderAction::Select(no_project));
            ui.close();
        }
        if !more.is_empty() {
            section_header(ui, "Also working in");
            for dir in more {
                if folder_row_with(ui, dir, snapicon::Icon::Close, "Remove from the session").1 {
                    action = Some(FolderAction::Drop(dir.clone()));
                }
            }
        }

        let others: Vec<&PathBuf> = recent.iter().filter(|f| f.as_path() != current && !more.contains(f)).collect();
        if !others.is_empty() {
            ui.add_space(3.);
            ui.separator();
            section_header(ui, "Recent folders");
            for f in others {
                let (row, add) = folder_row_with(ui, f, snapicon::Icon::Plus, "Work in this folder too");
                if add {
                    action = Some(FolderAction::Add(f.clone()));
                } else if row.clicked() {
                    action = Some(FolderAction::Select(f.clone()));
                    ui.close();
                }
            }
        }

        ui.add_space(3.);
        ui.separator();
        ui.add_space(2.);
        if folder_action_row(ui, snapicon::Icon::Folder, "Choose folder...").clicked() {
            action = Some(FolderAction::Pick);
            ui.close();
        }
        if folder_action_row(ui, snapicon::Icon::Plus, "Add more folders...").clicked() {
            action = Some(FolderAction::PickMore);
            ui.close();
        }
        let ws_label = if cfg!(windows) {
            "Worktree, WSL or SSH..."
        } else {
            "Worktree or SSH..."
        };
        if folder_action_row(ui, snapicon::Icon::GitBranch, ws_label).clicked() {
            action = Some(FolderAction::Workspaces);
            ui.close();
        }
        if folder_action_row(ui, snapicon::Icon::Code, "Open in editor").clicked() {
            action = Some(FolderAction::OpenEditor);
            ui.close();
        }
    });
    action
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendTarget {
    Local,
    Cloud,
    Aicore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeSendAction {
    StartBackground,
    SaveDraft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatSendAction {
    SendNow,
    /// Reach the agent while it works.
    Steer,
    AutoSteer,
    Queue,
    SideChat,
    Stop,
    NewSession,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendShortcutKind {
    Send,
    Background,
    Stop,
}

/// Platform keycap labels matching Devin's send dropdown shortcut badges.
pub fn send_keys(kind: SendShortcutKind) -> &'static [&'static str] {
    #[cfg(target_os = "macos")]
    {
        match kind {
            SendShortcutKind::Send => &["⌘", "↵"],
            SendShortcutKind::Background => &["⌘", "⇧", "↵"],
            SendShortcutKind::Stop => &["⌘", "⇧", "⌫"],
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        match kind {
            SendShortcutKind::Send => &["Ctrl", "Enter"],
            SendShortcutKind::Background => &["Ctrl", "Shift", "Enter"],
            SendShortcutKind::Stop => &["Ctrl", "Shift", "Backspace"],
        }
    }
}

/// Split send pill: primary action on the left (arrow up or stop
/// square) and dropdown chevron ("More send options") on the right.
pub fn send_split_button(
    ui: &mut Ui,
    r: Rect,
    salt: &str,
    stop: bool,
    ready: bool,
    primary_tip: &str,
) -> (Response, Response) {
    let p = ui.painter().clone();
    let main_r = rect(r.min, if theme::desktop() { 29. } else { 32. }, r.height());
    let more_r = Rect::from_min_max(main_r.right_top(), r.max);
    let main_resp = ui
        .interact(main_r, ui.scope_id().with((salt, "main")), Sense::click())
        .on_hover_text(primary_tip)
        .on_hover_cursor(CursorIcon::PointingHand);
    let more_resp = ui
        .interact(more_r, ui.scope_id().with((salt, "more")), Sense::click())
        .on_hover_text("More send options")
        .on_hover_cursor(CursorIcon::PointingHand);

    let t = motion::reveal(ui.ctx(), main_resp.id.with("ready"), ready);
    let fill = theme::tint(30).lerp_to_gamma(theme::primary(), t);
    let ink = theme::sub().lerp_to_gamma(theme::on_primary(), t);
    let radius = (r.height() * 0.5) as u8;
    p.rect_filled(r, radius, fill);
    p.rect_filled(r, radius, motion::hover_fill(ui.ctx(), &main_resp, 26));
    p.vline(
        more_r.left(),
        r.shrink2(vec2(0., 8.)).y_range(),
        Stroke::new(1., ink.gamma_multiply(0.3)),
    );
    let center = main_r.center() + vec2(1.5, 0.);
    if stop {
        p.rect_filled(Rect::from_center_size(center, vec2(9., 9.)), 2, ink);
    } else {
        art::icon_resp(ui, center, snapicon::Icon::Send, 16., ink, &main_resp);
    }
    art::chevron(&p, more_r.center() - vec2(1.5, 0.), Vec2::DOWN, ink);
    for response in [&main_resp, &more_resp] {
        if response.has_focus() {
            p.rect_stroke(
                response.rect.shrink(2.),
                6,
                Stroke::new(1., ink),
                StrokeKind::Inside,
            );
        }
    }
    (main_resp, more_resp)
}

pub(super) fn paint_keycaps(ui: &Ui, right_x: f32, center_y: f32, keys: &[&str], fg: Color32) -> f32 {
    draw_keycaps(ui, right_x, center_y, keys, fg, false)
}

pub(super) fn paint_shortcut_caps(ui: &Ui, right_x: f32, center_y: f32, keys: &[&str]) -> f32 {
    draw_keycaps(ui, right_x, center_y, keys, theme::fg2(), theme::desktop())
}

fn draw_keycaps(
    ui: &Ui,
    right_x: f32,
    center_y: f32,
    keys: &[&str],
    fg: Color32,
    compact: bool,
) -> f32 {
    let (padding, size, gap) = if compact {
        (6., 16., 2.)
    } else {
        (10., 18., 3.)
    };
    let font = FontId::proportional(11.);
    let mut cursor = right_x;
    let mut total = 0.;
    for key in keys.iter().rev() {
        let galley = ui.painter().layout_no_wrap((*key).to_owned(), font.clone(), fg);
        let w = (galley.size().x + padding).max(size);
        let cap = rect(pos2(cursor - w, center_y - size * 0.5), w, size);
        ui.painter()
            .rect_filled(cap, 4, theme::tint(12));
        if !compact {
            ui.painter()
                .rect_stroke(cap, 4, Stroke::new(1., theme::tint(22)), StrokeKind::Inside);
        }
        ui.painter().galley(
            pos2(cap.center().x - galley.size().x * 0.5, cap.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
        cursor -= w + gap;
        total += w + gap;
    }
    total
}

fn send_menu_row(
    ui: &mut Ui,
    icon: snapicon::Icon,
    label: &str,
    keys: &[&str],
    checked: bool,
    enabled: bool,
    danger: bool,
    hover_tip: Option<&str>,
) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (r, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), sense);
    let fill = if checked {
        theme::tint(14)
    } else if enabled {
        if danger {
            theme::red().gamma_multiply(motion::hover(ui.ctx(), &resp) * 0.16)
        } else {
            motion::hover_fill(ui.ctx(), &resp, 14)
        }
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r, 7, fill);
    let text_col = if !enabled {
        theme::sub().gamma_multiply(0.55)
    } else if danger {
        theme::red()
    } else {
        theme::fg()
    };
    let icon_col = if !enabled {
        theme::sub().gamma_multiply(0.55)
    } else if danger {
        theme::red()
    } else if checked || resp.hovered() {
        theme::fg()
    } else {
        theme::fg2()
    };
    snapicon::paint_resp(ui, pos2(r.left() + 17., r.center().y), icon, 13., icon_col, &resp);
    let right_used = if checked {
        art::glyph(ui.painter(), pos2(r.right() - 14., r.center().y), '', 12., theme::fg());
        28.
    } else {
        let cap_col = if enabled { theme::sub() } else { theme::sub().gamma_multiply(0.55) };
        paint_keycaps(ui, r.right() - 8., r.center().y, keys, cap_col) + 12.
    };
    let label_w = (r.width() - 34. - right_used).max(60.);
    let font = if checked { semi(13.5) } else { FontId::proportional(13.5) };
    let mut job = crate::ui::text::LayoutJob::single_section(
        label.to_owned(),
        TextFormat::simple(font, text_col),
    );
    job.wrap = crate::ui::text::TextWrapping::truncate_at_width(label_w);
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(r.left() + 34., r.center().y - galley.size().y * 0.5), galley, text_col);
    if let Some(tip) = hover_tip {
        resp = resp.on_hover_text(tip);
    }
    if enabled {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

/// Right-aligned send dropdown for the home composer matching Devin's send options menu.
pub fn show_home_send_menu(
    anchor: &Response,
    has_draft: bool,
    has_files: bool,
) -> Option<HomeSendAction> {
    let mut action = None;
    let empty_tip = (!has_draft).then_some("Type a prompt first");
    motion::menu_end(anchor, 354., |ui| {
        if send_menu_row(
            ui,
            snapicon::Icon::ExternalLink,
            "Start session in background",
            send_keys(SendShortcutKind::Background),
            false,
            has_draft,
            false,
            empty_tip,
        ) {
            action = Some(HomeSendAction::StartBackground);
            ui.close();
        }
        if send_menu_row(
            ui,
            snapicon::Icon::FileText,
            if has_files {
                "Keep in open tabs until quit"
            } else {
                "Save as draft"
            },
            &[],
            false,
            has_draft,
            false,
            empty_tip,
        ) {
            action = Some(HomeSendAction::SaveDraft);
            ui.close();
        }
    });
    action
}

/// Right-aligned send dropdown for the chat composer matching Devin's follow-up / stop menu.
pub fn show_chat_send_menu(
    anchor: &Response,
    waiting: bool,
    stopped: bool,
    has_draft: bool,
    // `None` when the agent takes no messages while it works, else whether they go there by default.
    auto_steer: Option<bool>,
    enter_sends: bool,
    can_side_chat: bool,
) -> Option<ChatSendAction> {
    let mut action = None;
    let first: &[&str] = if enter_sends { &["Enter"] } else { send_keys(SendShortcutKind::Send) };
    let second: &[&str] = if enter_sends { send_keys(SendShortcutKind::Send) } else { &[] };
    let steers = auto_steer == Some(true);
    let empty_tip = (!has_draft).then_some("Type a message first");
    motion::menu_end(anchor, 294., |ui| {
        if waiting {
            if auto_steer.is_some()
                && !stopped
                && send_menu_row(
                    ui,
                    snapicon::Icon::Zap,
                    "Send now",
                    if steers { first } else { second },
                    false,
                    has_draft,
                    false,
                    Some(empty_tip.unwrap_or("The agent reads it at its next step and goes on")),
                )
            {
                action = Some(ChatSendAction::Steer);
                ui.close();
            }
            if !stopped
                && send_menu_row(
                    ui,
                    snapicon::Icon::Plus,
                    "Add to queue",
                    if steers { second } else { first },
                    false,
                    has_draft,
                    false,
                    empty_tip,
                )
            {
                action = Some(ChatSendAction::Queue);
                ui.close();
            }
            if can_side_chat
                && send_menu_row(
                    ui,
                    snapicon::Icon::MessageCircle,
                    "Ask in side chat",
                    &[],
                    false,
                    true,
                    false,
                    None,
                )
            {
                action = Some(ChatSendAction::SideChat);
                ui.close();
            }
            if let Some(on) = auto_steer
                && send_menu_row(
                    ui,
                    snapicon::Icon::Signpost,
                    "Auto-steer",
                    &[],
                    on,
                    true,
                    false,
                    Some("Messages reach the agent while it works, instead of waiting in the queue"),
                )
            {
                action = Some(ChatSendAction::AutoSteer);
            }
            ui.add_space(3.);
            ui.separator();
            ui.add_space(2.);
            let stop_label = if stopped { "Disconnect" } else { guest::word("Stop Devin", "Stop the agent") };
            if send_menu_row(
                ui,
                snapicon::Icon::Close,
                stop_label,
                send_keys(SendShortcutKind::Stop),
                false,
                true,
                true,
                None,
            ) {
                action = Some(ChatSendAction::Stop);
                ui.close();
            }
        } else {
            if send_menu_row(
                ui,
                snapicon::Icon::Zap,
                "Send now",
                send_keys(SendShortcutKind::Send),
                false,
                has_draft,
                false,
                empty_tip,
            ) {
                action = Some(ChatSendAction::SendNow);
                ui.close();
            }
            if can_side_chat
                && send_menu_row(
                    ui,
                    snapicon::Icon::MessageCircle,
                    "Ask in side chat",
                    &[],
                    false,
                    true,
                    false,
                    None,
                )
            {
                action = Some(ChatSendAction::SideChat);
                ui.close();
            }
            ui.add_space(3.);
            ui.separator();
            ui.add_space(2.);
            if send_menu_row(
                ui,
                snapicon::Icon::Plus,
                "New session",
                &[],
                false,
                true,
                false,
                None,
            ) {
                action = Some(ChatSendAction::NewSession);
                ui.close();
            }
        }
    });
    action
}

pub fn model_rect(composer: Rect, mode: Rect, voice_left: f32, width: f32) -> Rect {
    let right = if extra_height(composer.width()) > 0. {
        composer.right() - 12.
    } else {
        voice_left - 6.
    };
    // Reserve the folder button and the home backend indicator before clipping the model.
    let gap = if theme::desktop() && extra_height(composer.width()) == 0. && composer.width() >= 420. {
        58.
    } else {
        // The folder icon is 26 wide with 4 on each side.
        34.
    };
    let width = width.min((right - mode.right() - gap).max(0.));
    rect(pos2(right - width, mode.top()), width, 26.)
}

pub fn cloud_button(ui: &mut Ui, r: Rect, id: &str, name: &str) -> Response {
    let response = hit(ui, r, "chat_model").on_hover_text(name);
    let mut left = r.left() + 6.;
    if r.width() >= 26.
        && let Some(brand) = identify(id, name, "")
    {
        brand.model.paint(ui, pos2(left + 7., r.center().y), 14.);
        left += 19.;
    }
    centered_label(
        ui,
        pos2(left, r.center().y),
        name,
        FontId::proportional(13.),
        if response.hovered() {
            theme::fg()
        } else {
            theme::fg2()
        },
        (r.right() - left - 4.).max(0.),
    );
    response
}

pub fn button(ui: &mut Ui, rect: Rect, salt: &str, id: &str, name: &str) -> Response {
    let response = hit(ui, rect, salt);
    let brand = identify(id, name, "");
    let mut left = rect.left() + 6.;
    if id.eq_ignore_ascii_case("adaptive") {
        snapicon::paint(
            ui.painter(),
            pos2(left + 8., rect.center().y),
            snapicon::Icon::Signpost,
            13.5,
            theme::accent(),
            0.,
        );
        left += 22.;
    } else if let Some(brand) = &brand {
        brand.model.paint(ui, pos2(left + 8., rect.center().y), 16.);
        left += 22.;
    }
    let available = rect.right() - left - 18.;
    if available >= 28. {
        let label = if name == "Default model" && available < 90. {
            "Default"
        } else {
            name
        };
        centered_label(
            ui,
            pos2(left, rect.center().y),
            label,
            FontId::proportional(if available < 55. { 12. } else { 13.5 }),
            theme::fg2(),
            available,
        );
    }
    let chevron = if available < 28. && brand.is_none() && !id.eq_ignore_ascii_case("adaptive") {
        rect.center()
    } else {
        pos2(rect.right() - 9., rect.center().y)
    };
    art::chevron(ui.painter(), chevron, Vec2::DOWN, theme::sub());
    response.on_hover_text(match brand {
        Some(brand) => format!("{} · {name}\n{id}", brand.provider),
        None => name.to_owned(),
    })
}

/// Compact row used in Settings ComboBoxes and Tools > Models.
pub fn compact_row(ui: &mut Ui, selected: bool, id: &str, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let brand = identify(id, name, "");
    let fill = if selected {
        theme::primary().gamma_multiply(0.18)
    } else {
        motion::hover_fill(ui.ctx(), &resp, 14)
    };
    ui.painter().rect_filled(r, 7, fill);
    let center = pos2(r.left() + 18., r.center().y);
    if id.eq_ignore_ascii_case("adaptive") {
        snapicon::paint(ui.painter(), center, snapicon::Icon::Signpost, 14., theme::accent(), 0.);
    } else if let Some(brand) = &brand {
        brand.model.paint(ui, center, 19.);
    } else {
        art::glyph(ui.painter(), center, '\u{e99a}', 14., theme::sub());
    }
    let font = if selected {
        semi(13.5)
    } else {
        FontId::proportional(13.5)
    };
    let max_w = (r.width() - 62.).max(40.);
    let mut job = crate::ui::text::LayoutJob::single_section(
        name.to_owned(),
        TextFormat::simple(font, if selected { theme::fg() } else { theme::fg2() }),
    );
    job.wrap = crate::ui::text::TextWrapping::truncate_at_width(max_w);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(r.left() + 36., r.center().y - galley.size().y * 0.5),
        galley,
        theme::fg(),
    );
    if selected {
        art::glyph(
            ui.painter(),
            pos2(r.right() - 14., r.center().y),
            '\u{e73e}',
            12.,
            theme::primary(),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Compact grouped list for Settings ComboBoxes.
pub fn choices(ui: &mut Ui, models: &[ConfigChoice], current: &str) -> Option<String> {
    let groups = group_models(models, current, "");
    let mut picked = None;
    ScrollArea::vertical().max_height(320.).show(ui, |ui| {
        for group in &groups {
            if compact_row(
                ui,
                group.contains(current),
                &group.variants[0].value,
                &group.base_name,
            )
            .clicked()
            {
                picked = Some(group.default_variant().value.clone());
                ui.close();
            }
        }
    });
    picked
}

fn section_header(ui: &mut Ui, label: &str) {
    ui.add_space(4.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 8., r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        theme::sub(),
    );
}

fn maker(group: &ModelGroup) -> Option<Brand> {
    identify(&group.variants[0].value, &group.base_name, "")
}

fn maker_name(group: &ModelGroup) -> &'static str {
    maker(group).map_or("Other", |b| b.provider)
}

pub(super) fn entry_provider(entry: &ModelEntry) -> Option<Brand> {
    identify(&entry.id, &entry.name, &entry.family)
}

pub(super) fn provider_name(entry: &ModelEntry) -> &'static str {
    entry_provider(entry).map_or("Other", |b| b.provider)
}

pub(super) fn provider_bar(
    ui: &mut Ui,
    makers: impl Iterator<Item = Option<Brand>>,
    selected: &mut Option<&'static str>,
) {
    let mut brands = Vec::new();
    for brand in makers {
        let name = brand.as_ref().map_or("Other", |b| b.provider);
        if !brands.iter().any(|(n, _)| *n == name) {
            brands.push((name, brand));
        }
    }
    if selected.is_some_and(|s| !brands.iter().any(|(n, _)| *n == s)) {
        *selected = None;
    }
    if brands.len() < 2 {
        *selected = None;
        return;
    }
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    let page = ui.scope_id().with("provider_page");
    let mut start = ui.data(|d| d.get_temp::<usize>(page)).unwrap_or(0);
    let slots = ((bar.width() - 92.) / 34.).floor().max(1.) as usize;
    let paging = brands.len() > slots;
    start = start.min(brands.len().saturating_sub(slots));
    let all = rect(bar.min, 40., 34.);
    let reset = hit(ui, all, "all_providers");
    if reset.clicked() {
        *selected = None;
        start = 0;
    }
    if selected.is_none() {
        ui.painter().rect_filled(all, 7, theme::tint(15));
    }
    ui.painter()
        .text(all.center(), Align2::CENTER_CENTER, "All", semi(12.), theme::fg());
    if paging {
        for (next, x) in [(false, bar.left() + 42.), (true, bar.right() - 22.)] {
            let r = rect(pos2(x, bar.top()), 22., 34.);
            let resp = hit(ui, r, if next { "More providers" } else { "Previous providers" });
            if resp.clicked() {
                start = if next {
                    if start + slots >= brands.len() {
                        0
                    } else {
                        (start + slots).min(brands.len() - slots)
                    }
                } else if start == 0 {
                    brands.len() - slots
                } else {
                    start.saturating_sub(slots)
                };
            }
            art::chevron(
                ui.painter(),
                r.center(),
                if next { Vec2::X } else { -Vec2::X },
                theme::sub(),
            );
        }
    }
    ui.data_mut(|d| d.insert_temp(page, start));
    for (i, (name, brand)) in brands.iter().skip(start).take(slots).enumerate() {
        let r = rect(
            bar.min + vec2(if paging { 65. } else { 44. } + i as f32 * 34., 0.),
            33.,
            34.,
        );
        let resp = hit(ui, r, name).on_hover_text(*name);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, *name));
        if resp.clicked() {
            *selected = if *selected == Some(*name) { None } else { Some(*name) };
        }
        if *selected == Some(*name) {
            ui.painter().rect_filled(r, 7, theme::primary().gamma_multiply(0.15));
            ui.painter()
                .hline(r.shrink(6.).x_range(), r.bottom(), Stroke::new(2., theme::primary()));
        }
        if let Some(brand) = brand {
            let icon = match *name {
                "Anthropic" => logo!("anthropic"),
                "Google" => logo!("google"),
                "OpenAI" => logo!("openai"),
                _ => brand.model,
            };
            icon.paint(ui, r.center(), 19.);
        } else {
            snapicon::paint(ui.painter(), r.center(), snapicon::Icon::Bot, 16., theme::sub(), 0.);
        }
    }
}

fn model_row(
    ui: &mut Ui,
    group: &ModelGroup,
    current: bool,
    inspected: bool,
    effort: &str,
    cat: Option<&ModelEntry>,
) -> (Response, bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    let settings = Rect::from_center_size(r.right_center() - vec2(17., 0.), vec2(32., 40.));
    let resp = ui.interact(
        Rect::from_min_max(r.min, settings.left_bottom() + vec2(0., 4.)),
        ui.scope_id().with(("pick", &group.variants[0].value)),
        Sense::click(),
    );
    let tune = ui
        .interact(settings, resp.id.with("tune"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    tune.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Model settings"));
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &group.base_name));
    let p = ui.painter();
    let fill = if inspected {
        theme::tint(18)
    } else if current {
        theme::primary().gamma_multiply(0.09)
    } else {
        motion::hover_fill(ui.ctx(), &resp, 12)
    };
    p.rect_filled(r, 8, fill);
    focus_outline(p, r, 8, &resp);
    focus_outline(p, settings, 7, &tune);
    if current {
        p.rect_filled(rect(r.left_center() - vec2(0., 11.), 3., 22.), 2, theme::primary());
    }
    if let Some(brand) = maker(group) {
        brand.model.paint(ui, r.left_center() + vec2(21., 0.), 20.);
    } else {
        snapicon::paint(
            p,
            r.left_center() + vec2(21., 0.),
            snapicon::Icon::Bot,
            17.,
            theme::sub(),
            0.,
        );
    }
    let text = r.left_center() + vec2(41., 0.);
    let price = cat.map_or("", |entry| {
        if entry.is_free {
            "Free"
        } else {
            entry.output_label.as_str()
        }
    });
    let right = settings.left() - 4.;
    let max = right - text.x;
    centered_label(
        ui,
        text - vec2(0., 9.),
        &group.base_name,
        semi(13.5),
        theme::fg(),
        max - if current { 22. } else { 0. },
    );
    if current {
        snapicon::paint(
            p,
            pos2(right - 7., text.y - 9.),
            snapicon::Icon::Check,
            13.,
            theme::primary(),
            0.,
        );
    }
    let mut caption = maker_name(group).to_owned();
    if !effort.is_empty() && !group.is_fusion {
        caption.push_str(&format!("  /  {effort}"));
    }
    if cat.is_some_and(|e| e.is_new) {
        caption.push_str("  /  New");
    }
    let price_font = FontId::monospace(11.5);
    centered_label(
        ui,
        text + vec2(0., 10.),
        &caption,
        FontId::proportional(11.5),
        theme::sub(),
        max - text_width(ui, price, price_font.clone()) - 6.,
    );
    p.text(
        pos2(right, text.y + 10.),
        Align2::RIGHT_CENTER,
        price,
        price_font,
        if price == "Free" { theme::green() } else { theme::fg2() },
    );
    art::icon_resp(
        ui,
        settings.center(),
        snapicon::Icon::Sliders,
        14.,
        if inspected { theme::primary() } else { theme::sub() },
        &tune,
    );
    (resp.on_hover_cursor(CursorIcon::PointingHand), tune.clicked())
}

/// The ids of the main model and the sidekick of a Fusion pair.
fn fusion_ids(value: &str) -> Option<(&str, &str)> {
    value.strip_prefix("fusion-")?.split_once("-sidekick-")
}

/// Their names, from "Fusion (A + B)" or else from the ids.
fn fusion_names(value: &str, name: &str) -> Option<[String; 2]> {
    let (lead, sidekick) = fusion_ids(value)?;
    let inner = name.strip_prefix("Fusion (").and_then(|rest| rest.strip_suffix(')'));
    let clean = |name: &str| name.trim().replace(" Thinking", "");
    Some(match inner.and_then(|inner| inner.split_once(" + ")) {
        Some((a, b)) => [clean(a), clean(b)],
        None => [tokens::plain_name(lead), tokens::plain_name(sidekick)],
    })
}

/// The pair with this main model and sidekick, or the closest one that keeps `keep_lead`'s side.
fn fusion_pair<'a>(group: &'a ModelGroup, lead: &str, sidekick: &str, keep_lead: bool) -> Option<&'a str> {
    let pairs = || {
        group
            .variants
            .iter()
            .filter_map(|v| Some((v.value.as_str(), fusion_ids(&v.value)?)))
    };
    pairs()
        .find(|(_, pair)| *pair == (lead, sidekick))
        .or_else(|| pairs().find(|(_, pair)| if keep_lead { pair.0 == lead } else { pair.1 == sidekick }))
        .map(|(value, _)| value)
}

/// Picks the two models of a Fusion pair on their own. Returns the pair to switch to.
fn fusion_lists(ui: &mut Ui, group: &ModelGroup, model_id: &str, current: bool) -> Option<String> {
    let (lead, sidekick) = fusion_ids(model_id)?;
    let mut picked = None;
    for side in 0..2 {
        let (title, about) = [
            ("Main model", "Plans and decides"),
            ("Sidekick", "Does the routine work at a lower cost"),
        ][side];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.;
            ui.label(RichText::new(title).font(semi(12.5)).color(theme::fg()));
            ui.label(RichText::new(about).size(11.5).color(theme::sub()));
        });
        ui.add_space(3.);
        let mut rows: Vec<(&str, String)> = Vec::new();
        for v in &group.variants {
            let (Some(ids), Some(names)) = (fusion_ids(&v.value), fusion_names(&v.value, &v.name)) else {
                continue;
            };
            let id = [ids.0, ids.1][side];
            if !rows.iter().any(|(other, _)| *other == id) {
                let [a, b] = names;
                rows.push((id, if side == 0 { a } else { b }));
            }
        }
        let chosen = [lead, sidekick][side];
        ScrollArea::vertical()
            .max_height([142., 114.][side])
            .id_salt(("fusion", side))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for (id, name) in &rows {
                    let (r, resp) = hover_row(ui, 28.);
                    let on = *id == chosen;
                    if on {
                        ui.painter().rect_filled(r, 6, theme::primary().gamma_multiply(0.18));
                    }
                    paint_brand(ui, pos2(r.left() + 15., r.center().y), 14., id);
                    let ink = if on { theme::fg() } else { theme::fg2() };
                    let font = FontId::proportional(12.5);
                    centered_label(ui, pos2(r.left() + 29., r.center().y), name, font, ink, r.width() - 54.);
                    if on && current {
                        let at = pos2(r.right() - 14., r.center().y);
                        snapicon::paint(ui.painter(), at, snapicon::Icon::Check, 12., theme::primary(), 0.);
                    }
                    if resp.clicked() {
                        let (a, b) = if side == 0 { (*id, sidekick) } else { (lead, *id) };
                        picked = fusion_pair(group, a, b, side == 0).map(str::to_owned);
                    }
                }
            });
        ui.add_space(8.);
    }
    picked
}

fn card_style() -> Frame {
    Frame::new()
        .fill(theme::surface())
        .stroke(Stroke::new(1., theme::border()))
        .corner_radius(12)
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(120),
        })
}

#[allow(clippy::too_many_arguments)]
fn paint_detail_card(
    ui: &mut Ui,
    state: &mut PickerState,
    group: &ModelGroup,
    current_model: &str,
    live_model: &str,
    live_thoughts: &[ConfigChoice],
    current_thought: &str,
    live_speeds: &[ConfigChoice],
    current_speed: &str,
    pinned_models: &[String],
    catalog: &[ModelEntry],
    external: bool,
    out: &mut PickerOutcome,
) {
    let is_current_group = group.contains(current_model);
    let active_var = group.active_variant(current_model);
    let model_id = active_var.value.as_str();
    let (mut thoughts, speeds) = if external {
        if is_current_group {
            (live_thoughts.to_vec(), live_speeds.to_vec())
        } else {
            (Vec::new(), Vec::new())
        }
    } else {
        model_controls(model_id, live_model, live_thoughts, live_speeds)
    };
    let in_model = live_thoughts.is_empty() && !external;
    if in_model {
        thoughts = group.efforts();
    }

    let effective_thought = if is_current_group && !current_thought.is_empty() {
        current_thought
    } else if in_model || !active_var.default_effort.is_empty() {
        active_var.default_effort.as_str()
    } else {
        thoughts
            .iter()
            .find(|t| t.value == "medium" || t.value == "high")
            .or_else(|| thoughts.first())
            .map(|t| t.value.as_str())
            .unwrap_or("")
    };
    let effective_speed = if is_current_group && !current_speed.is_empty() {
        current_speed
    } else {
        "standard"
    };
    let fast_opt = speeds.iter().find(|s| s.value != "standard");
    let fast_on = fast_opt.is_some_and(|f| effective_speed.eq_ignore_ascii_case(&f.value));

    let cat = catalog_entry(catalog, group, model_id, effective_thought, effective_speed);
    let is_pinned = pinned_models.iter().any(|p| p.eq_ignore_ascii_case(&group.base_name));

    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::hover());
    if let Some(brand) = maker(group) {
        brand.model.paint(ui, head.left_center() + vec2(17., 0.), 30.);
    } else {
        paint_brand(ui, head.left_center() + vec2(17., 0.), 28., model_id);
    }
    let at = head.left_center() + vec2(44., 0.);
    centered_label(
        ui,
        at - vec2(0., 10.),
        &group.base_name,
        semi(16.),
        theme::fg(),
        head.width() - 74.,
    );
    let mut subtitle = maker_name(group).to_owned();
    if let Some(ctx) = cat.map(|c| c.context.as_str()).filter(|s| !s.is_empty()) {
        subtitle.push_str(&format!("  /  {ctx}"));
    }
    centered_label(
        ui,
        at + vec2(0., 11.),
        &subtitle,
        FontId::proportional(12.),
        theme::sub(),
        head.width() - 70.,
    );
    let head_r = head;
    let pin_r = Rect::from_center_size(pos2(head_r.right() - 10., head_r.center().y), vec2(24., 24.));
    let pin_resp = hit(ui, pin_r, "model_pin").on_hover_text(if is_pinned { "Unpin model" } else { "Pin model" });
    snapicon::paint_resp(
        ui,
        pin_r.center(),
        snapicon::Icon::Pin,
        13.,
        if is_pinned { theme::primary() } else { theme::sub() },
        &pin_resp,
    );
    if pin_resp.clicked() {
        out.toggle_pin = Some(group.base_name.clone());
    }

    ui.separator();
    ui.add_space(6.);
    if external && !is_current_group {
        ui.label(RichText::new("Select this model to load its agent settings.").color(theme::sub()));
    }
    // Controls section.
    if group.base_name.eq_ignore_ascii_case("adaptive") {
        ui.label(
            RichText::new("Automatically chooses the right model, effort, and speed for each prompt.")
                .size(12.5)
                .color(theme::sub()),
        );
    } else if group.is_fusion {
        if let Some(pair) = fusion_lists(ui, group, model_id, is_current_group) {
            out.model = Some(pair);
        }
    } else {
        let inline = (2..=4).contains(&thoughts.len())
            && thoughts
                .iter()
                .all(|t| text_width(ui, &t.name, semi(12.5)) + 14. < ui.available_width() / thoughts.len() as f32);
        let mut picked_effort = None;
        if inline {
            ui.label(RichText::new("Reasoning effort").font(semi(13.)));
            let labels: Vec<_> = thoughts.iter().map(|t| t.name.as_str()).collect();
            let active = thoughts
                .iter()
                .position(|t| t.value.eq_ignore_ascii_case(effective_thought));
            if let Some(i) = leader_form::segments(ui, "model_effort", &labels, active) {
                picked_effort = Some(thoughts[i].value.clone());
            }
        } else if !thoughts.is_empty() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
            ui.painter().rect_filled(r, 6, motion::hover_fill(ui.ctx(), &resp, 10));
            ui.painter().text(
                pos2(r.left() + 2., r.center().y),
                Align2::LEFT_CENTER,
                "Reasoning effort",
                FontId::proportional(13.5),
                theme::fg(),
            );
            let cur_label = thoughts
                .iter()
                .find(|t| t.value.eq_ignore_ascii_case(effective_thought))
                .map(|t| t.name.as_str())
                .unwrap_or_else(|| title_case_effort(effective_thought));
            ui.painter().text(
                pos2(r.right() - 18., r.center().y),
                Align2::RIGHT_CENTER,
                cur_label,
                FontId::proportional(13.),
                theme::fg2(),
            );
            art::chevron(
                ui.painter(),
                pos2(r.right() - 8., r.center().y),
                if state.effort_open { Vec2::UP } else { Vec2::DOWN },
                theme::sub(),
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                state.effort_open = !state.effort_open;
            }
            picked_effort = effort_list(ui, &thoughts, effective_thought, state.effort_open);
        }
        if let Some(value) = picked_effort {
            if in_model {
                let want = ModelVariant {
                    default_effort: value,
                    ..active_var.clone()
                };
                out.model = Some(group.resolve(&want, true));
            } else {
                if !is_current_group {
                    out.model = Some(model_id.to_string());
                }
                out.thought = Some(value);
            }
            state.effort_open = false;
        }

        // Row 2: Fast Mode / Ultrafast pill switch
        if let Some(fast) =
            fast_opt.filter(|_| !external || (speeds.len() == 2 && speeds.iter().any(|s| s.value == "standard")))
        {
            ui.add_space(4.);
            ui.horizontal(|ui| {
                let label = if external {
                    fast.name.as_str()
                } else if fast.value == "ultrafast" {
                    "Ultrafast"
                } else {
                    "Fast Mode"
                };
                ui.label(RichText::new(label).size(13.5).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, "fast_mode_toggle", fast_on).clicked() {
                        if !is_current_group {
                            out.model = Some(model_id.to_string());
                        }
                        out.speed = Some(if fast_on {
                            speeds
                                .iter()
                                .find(|s| s.value != fast.value)
                                .map(|s| s.value.clone())
                                .unwrap_or_default()
                        } else {
                            fast.value.clone()
                        });
                    }
                });
            });
        }

        if in_model && group.has_fast() {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                let label = match group.variants.iter().find(|v| v.fast).map(fast_label) {
                    Some("Ultrafast") => "Ultrafast",
                    _ => "Fast Mode",
                };
                ui.label(RichText::new(label).size(13.5).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, "fast_variant_toggle", active_var.fast).clicked() {
                        let fast = !active_var.fast;
                        let want = ModelVariant {
                            fast,
                            priority: false,
                            ..active_var.clone()
                        };
                        out.model = Some(group.resolve(&want, false));
                    }
                });
            });
        }
        if group.has_priority() {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Priority").size(13.5).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, "priority_toggle", active_var.priority).clicked() {
                        out.model = Some(group.resolve(
                            &ModelVariant {
                                priority: !active_var.priority,
                                fast: false,
                                ..active_var.clone()
                            },
                            false,
                        ));
                    }
                });
            });
        }
        if group.has_thinking_variant() {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Thinking").size(13.5).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, "thinking_toggle", active_var.thinking).clicked() {
                        out.model = Some(group.resolve(
                            &ModelVariant {
                                thinking: !active_var.thinking,
                                ..active_var.clone()
                            },
                            false,
                        ));
                    }
                });
            });
        }
        if group.has_long_ctx() {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("1M context").size(13.5).color(theme::fg()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, "long_ctx_toggle", active_var.long_ctx).clicked() {
                        out.model = Some(group.resolve(
                            &ModelVariant {
                                long_ctx: !active_var.long_ctx,
                                ..active_var.clone()
                            },
                            false,
                        ));
                    }
                });
            });
        }
    }

    ui.add_space(10.);
    ui.separator();
    ui.add_space(6.);
    if let Some(entry) = cat.filter(|e| e.is_free || !e.input_label.is_empty() || !e.output_label.is_empty()) {
        ui.label(
            RichText::new("Pricing per 1M tokens")
                .font(semi(13.))
                .color(theme::fg()),
        );
        if entry.is_free {
            ui.label(RichText::new("Free").color(theme::green()));
        } else {
            for (label, value) in [
                ("Input", &entry.input_label),
                ("Cached input", &entry.cached_label),
                ("Output", &entry.output_label),
            ] {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                ui.painter().text(
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    theme::fg2(),
                );
                ui.painter().text(
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    if value.is_empty() { "-" } else { value },
                    FontId::monospace(13.),
                    theme::fg(),
                );
            }
        }
    } else {
        ui.label(
            RichText::new(if external {
                "Pricing is managed by the connected account."
            } else {
                "No token rates published for this model."
            })
            .size(12.)
            .color(theme::sub()),
        );
    }
    ui.add_space(10.);
    if !is_current_group {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        if ui
            .place(
                r,
                Button::new(RichText::new("Use this model").color(theme::on_primary())).fill(theme::primary()),
            )
            .clicked()
        {
            out.model = Some(model_id.to_owned());
            ui.close();
        }
    } else {
        ui.label(RichText::new("Current model").color(theme::primary()).font(semi(13.)));
    }
}

/// Shared two-pane model picker popup used by both the home and chat composers.
#[allow(clippy::too_many_arguments)]
pub fn show_menu(
    anchor: &Response,
    state: &mut PickerState,
    models: &[ConfigChoice],
    cloud_groups: Option<&std::collections::HashMap<String, String>>,
    catalog: &[ModelEntry],
    pinned_models: &[String],
    recent_models: &[String],
    current_model: &str,
    live_model: &str,
    live_thoughts: &[ConfigChoice],
    current_thought: &str,
    live_speeds: &[ConfigChoice],
    current_speed: &str,
    custom: bool,
    source: &str,
    external: bool,
) -> PickerOutcome {
    let mut out = PickerOutcome::default();
    // Values saved for an agent with these settings mean nothing to one without them.
    let current_thought = if live_thoughts.is_empty() { "" } else { current_thought };
    let current_speed = if live_speeds.is_empty() { "" } else { current_speed };
    let shown = motion::menu_frameless(anchor, |ui| {
        let just_opened = !state.was_open;
        if just_opened {
            state.query.clear();
            state.effort_open = false;
            state.was_open = true;
            state.inspected = None;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            ui.close();
            return;
        }

        if state.source != source {
            state.source = source.to_owned();
            state.free_only = false;
            state.provider = None;
            state.inspected = None;
        }
        if just_opened {
            state.narrow_detail = false;
        }
        let exact = custom || external;
        let catalog = if exact { &[][..] } else { catalog };
        let live_thoughts = if custom { &[][..] } else { live_thoughts };
        let live_speeds = if custom { &[][..] } else { live_speeds };
        let current_thought = if custom { "" } else { current_thought };
        let current_speed = if custom { "" } else { current_speed };
        let groups = if exact {
            models
                .iter()
                .map(|m| {
                    let mut variant = parse_variant(m).1;
                    variant.default_effort.clear();
                    ModelGroup {
                        base_name: if m.name.is_empty() {
                            m.value.clone()
                        } else {
                            m.name.clone()
                        },
                        is_fusion: false,
                        variants: vec![variant],
                    }
                })
                .collect::<Vec<_>>()
        } else {
            group_models(models, current_model, "")
        };
        let screen = ui.ctx().content_rect();
        let wide = screen.width() >= 768.;
        let width = (screen.width() - 22.).min(if wide { 684. } else { 378. });
        let height = (screen.height() - 36.).min(510.);
        let mut close = false;
        card_style().inner_margin(0).show(ui, |ui| {
            let (panel, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let split = panel.left() + 354.;
            let list = Rect::from_min_max(
                panel.min,
                pos2(if wide { split } else { panel.right() }, panel.bottom()),
            );
            let detail = Rect::from_min_max(pos2(if wide { split } else { panel.left() }, panel.top()), panel.max);
            if wide {
                ui.painter().rect_filled(detail.shrink(1.), 11, theme::tint(5));
                ui.painter()
                    .vline(split, panel.y_range(), Stroke::new(1., theme::border()));
            }
            let show_list = wide || !state.narrow_detail;
            let mut left = child(ui, list.shrink(10.), "model_browser");
            left.shrink_clip_rect(list);
            if show_list {
                let ui = &mut left;
                let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
                paint_brand(ui, top.left_center() + vec2(12., 0.), 18., source);
                centered_label(
                    ui,
                    top.left_center() + vec2(29., 0.),
                    source,
                    semi(14.),
                    theme::fg(),
                    top.width() - 124.,
                );
                if !exact && catalog.iter().any(|e| e.is_free) {
                    let r = Rect::from_center_size(top.right_center() - vec2(39., 0.), vec2(78., 26.));
                    let resp = hit(ui, r, "model_free_filter");
                    if resp.clicked() {
                        state.free_only = !state.free_only;
                    }
                    let ink = if state.free_only {
                        theme::primary()
                    } else {
                        theme::sub()
                    };
                    ui.painter().rect_filled(r, 7, ink.gamma_multiply(0.11));
                    ui.painter()
                        .text(r.center(), Align2::CENTER_CENTER, "Free only", semi(12.), ink);
                } else {
                    state.free_only = false;
                    if custom
                        && ui
                            .place(
                                Rect::from_center_size(top.right_center() - vec2(40., 0.), vec2(80., 26.)),
                                Button::new("Settings").frame(false),
                            )
                            .clicked()
                    {
                        out.manage = true;
                        close = true;
                    }
                }
                let (search, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
                let field = search_with_trailing_space(ui, search, &mut state.query, "Search models or providers", 8.);
                if just_opened {
                    field.request_focus();
                }
                provider_bar(ui, groups.iter().map(maker), &mut state.provider);
                let query = state.query.trim().to_ascii_lowercase();
                let quote = |g: &ModelGroup| {
                    let var = g.active_variant(current_model);
                    let active = g.contains(current_model);
                    catalog_entry(
                        catalog,
                        g,
                        &var.value,
                        if active && !current_thought.is_empty() {
                            current_thought
                        } else {
                            &var.default_effort
                        },
                        if active { current_speed } else { "standard" },
                    )
                };
                let mut visible: Vec<_> = groups
                    .iter()
                    .filter(|g| {
                        state.provider.is_none_or(|name| name == maker_name(g))
                            && (!state.free_only || quote(g).is_some_and(|entry| entry.is_free))
                            && (query.is_empty()
                                || maker_name(g).to_ascii_lowercase().contains(&query)
                                || g.base_name.to_ascii_lowercase().contains(&query)
                                || g.variants.iter().any(|v| v.value.to_ascii_lowercase().contains(&query)))
                    })
                    .collect();
                let rank = |g: &ModelGroup| {
                    if pinned_models.iter().any(|p| p.eq_ignore_ascii_case(&g.base_name)) {
                        0
                    } else if g.contains(current_model) {
                        1
                    } else if !exact && cloud_groups.is_none() {
                        recent_models
                            .iter()
                            .take(3)
                            .position(|id| g.contains(id))
                            .map_or(5, |n| n + 2)
                    } else {
                        5
                    }
                };
                visible.sort_by_key(|g| rank(g));
                let key = |g: &ModelGroup| g.variants[0].value.clone();
                let selected = visible
                    .iter()
                    .copied()
                    .find(|g| state.inspected.as_deref() == Some(&g.variants[0].value))
                    .or_else(|| visible.iter().copied().find(|g| g.contains(current_model)))
                    .or_else(|| visible.first().copied());
                if state.inspected != selected.map(key) {
                    state.effort_open = false;
                }
                state.inspected = selected.map(key);
                let (meta, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
                let title = format!("{}  ({})", state.provider.unwrap_or("All models"), visible.len());
                centered_label(
                    ui,
                    meta.left_center() + vec2(6., 0.),
                    &title,
                    semi(12.),
                    theme::fg2(),
                    meta.width() - 116.,
                );
                if !catalog.is_empty() {
                    ui.painter().text(
                        meta.right_center() - vec2(6., 0.),
                        Align2::RIGHT_CENTER,
                        "Output / 1M",
                        FontId::proportional(11.5),
                        theme::sub(),
                    );
                }
                let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                let inner = ui.available_rect_before_wrap();
                let mut rows = child(ui, inner, "model_rows");
                rows.shrink_clip_rect(inner);
                rows.spacing_mut().item_spacing.y = 2.;
                let mut scroll = ScrollArea::vertical()
                    .id_salt(("picker_rows", source, state.provider, state.free_only))
                    .auto_shrink([false, false]);
                if field.changed() || just_opened {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(&mut rows, |ui| {
                    if visible.is_empty() {
                        ui.add_space(12.);
                        ui.label(if models.is_empty() {
                            "Waiting for models from this source..."
                        } else {
                            "No matches. Try another name or clear filters."
                        });
                        if !models.is_empty() && ui.button("Clear filters").clicked() {
                            state.provider = None;
                            state.query.clear();
                            state.free_only = false;
                        }
                    }
                    let mut previous = "";
                    for g in visible {
                        let label = match rank(g) {
                            0 => "Pinned",
                            1..=4 => "Recent",
                            _ => cloud_groups
                                .and_then(|m| m.get(&g.variants[0].value))
                                .map_or("Models", String::as_str),
                        };
                        if label != previous {
                            if label != "Models" || !previous.is_empty() {
                                section_header(ui, label);
                            }
                            previous = label;
                        }
                        let var = g.active_variant(current_model);
                        let active = g.contains(current_model);
                        let inspected = state.inspected.as_deref() == Some(&g.variants[0].value);
                        let effort = if active && !current_thought.is_empty() {
                            current_thought
                        } else {
                            &var.default_effort
                        };
                        let (resp, tune) = model_row(ui, g, active, inspected, title_case_effort(effort), quote(g));
                        if tune || (wide && moved && resp.hovered()) {
                            if !inspected {
                                state.effort_open = false;
                            }
                            state.inspected = Some(key(g));
                            if tune {
                                state.narrow_detail = true;
                            }
                        }
                        if resp.clicked() {
                            out.model = Some(var.value.clone());
                            close = true;
                        }
                    }
                });
            }
            if wide || !show_list {
                let preview = groups
                    .iter()
                    .find(|g| state.inspected.as_deref() == Some(&g.variants[0].value));
                let mut side = child(ui, detail.shrink(14.), "tuning");
                side.shrink_clip_rect(detail);
                if !wide && side.button("Back to models").clicked() {
                    state.narrow_detail = false;
                }
                if let Some(group) = preview {
                    ScrollArea::vertical()
                        .id_salt(("settings", &group.variants[0].value))
                        .auto_shrink([false, false])
                        .show(&mut side, |ui| {
                            paint_detail_card(
                                ui,
                                state,
                                group,
                                current_model,
                                live_model,
                                live_thoughts,
                                current_thought,
                                live_speeds,
                                current_speed,
                                pinned_models,
                                catalog,
                                exact,
                                &mut out,
                            );
                        });
                } else {
                    side.label("Select a model to see its settings.");
                }
            }
        });
        if close {
            ui.close();
        }
    });
    if shown.is_none() {
        state.was_open = false;
        state.effort_open = false;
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
            ("minimax-m2", "MiniMax"),
            ("sonar-pro", "Perplexity"),
            ("cohere/command-r", "Cohere"),
            ("codebuddy-code", "Tencent"),
            ("ollama", "Ollama"),
            ("openrouter", "OpenRouter"),
            ("cursor", "Cursor"),
            ("adaptive", "Cognition"),
            ("muse-wonder", "Meta"),
            ("ergo-1-0", "Amazon"),
            ("nemotron-3-ultra", "NVIDIA"),
            ("fusion-gpt-5-claude", "Cognition"),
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
    fn fusion_pairs_split_into_two_named_models() {
        let mk = |a: &str, b: &str, name: &str| choice(&format!("fusion-{a}-sidekick-{b}"), name);
        let models = [
            mk("claude-opus-5-5-medium", "swe-2-medium", "Fusion (Claude Opus 5.5 Medium + SWE-2 Medium)"),
            mk("gpt-6-3-astra-high", "swe-2-1-medium", "Fusion (GPT-6.3 Astra High Thinking + SWE-2.1 Medium)"),
            mk("gpt-6-3-astra-high", "swe-2-medium", "Fusion (GPT-6.3 Astra High Thinking + SWE-2 Medium)"),
        ];
        let id = models[1].value.as_str();
        assert_eq!(fusion_ids(id), Some(("gpt-6-3-astra-high", "swe-2-1-medium")));
        assert_eq!(fusion_names(id, &models[1].name).unwrap(), ["GPT-6.3 Astra High", "SWE-2.1 Medium"]);
        assert_eq!(fusion_names(id, id).unwrap(), ["GPT-6.3 Astra High", "SWE-2.1 Medium"]);
        assert_eq!(button_label(&models, id, "", "", false), "Fusion · GPT-6.3 Astra High");
        let groups = group_models(&models, "", "");
        let pair = |a, b, keep| fusion_pair(&groups[0], a, b, keep);
        assert_eq!(pair("gpt-6-3-astra-high", "swe-2-medium", true), Some(models[2].value.as_str()));
        // Opus has no pair with SWE-2.1, so the side that was clicked wins.
        assert_eq!(pair("claude-opus-5-5-medium", "swe-2-1-medium", true), Some(models[0].value.as_str()));
        assert_eq!(pair("claude-opus-5-5-medium", "swe-2-1-medium", false), Some(id));
    }

    #[test]
    fn a_switch_keeps_the_effort() {
        let ids = [("medium", ""), ("low", ""), ("medium", "-priority"), ("low", "-priority")];
        let models = ids.map(|(effort, end)| choice(&format!("swe-2-1-{effort}{end}"), &format!("SWE-2.1 {effort}{}", end.replace('-', " "))));
        let groups = group_models(&models, "", "");
        assert_eq!(groups.len(), 1);
        for (effort, priority, id) in [
            ("low", true, "swe-2-1-low-priority"),
            ("Low", false, "swe-2-1-low"),
            ("medium", true, "swe-2-1-medium-priority"),
        ] {
            assert_eq!(groups[0].resolve(&want(effort, priority, false, false), false), id);
        }
        assert!(groups[0].resolve(&want("max", true, false, false), false).ends_with("-priority"));
    }

    fn want(effort: &str, priority: bool, thinking: bool, long_ctx: bool) -> ModelVariant {
        let (value, name) = (String::new(), String::new());
        ModelVariant { value, name, default_effort: effort.into(), fast: false, priority, thinking, long_ctx }
    }

    #[test]
    fn effort_and_speed_in_the_model_id_can_be_changed() {
        let models = [
            choice("claude-opus-5-5-medium", "Claude Opus 5.5 Medium"),
            choice("claude-opus-5-5-low", "Claude Opus 5.5 Low"),
            choice("claude-opus-5-5-max", "Claude Opus 5.5 Max"),
            choice("claude-opus-5-5-low-fast", "Claude Opus 5.5 Low Fast"),
            choice("gpt-6-sol-none", "GPT-6 Sol No Thinking"),
            choice("gpt-6-sol-high", "GPT-6 Sol High Thinking"),
            choice("gpt-6-sol-high-priority", "GPT-6 Sol High Thinking Fast"),
            choice("swe-2-1", "SWE-2.1"),
            choice("swe-2-1-low", "SWE-2.1 Low"),
            choice("swe-2-1-low-lightning", "SWE-2.1 Ultrafast Low"),
        ];
        let groups = group_models(&models, "", "");
        assert_eq!(groups.len(), 3);
        let efforts = |i: usize| groups[i].efforts().into_iter().map(|e| e.value).collect::<Vec<_>>();
        assert_eq!(efforts(0), ["low", "medium", "max"]);
        assert_eq!(efforts(1), ["none", "high"]);
        assert_eq!(efforts(2), ["", "low"]);

        let pick = |i: usize, from: &str, effort: &str| {
            let now = groups[i].active_variant(from).clone();
            groups[i].resolve(&ModelVariant { default_effort: effort.into(), ..now }, true)
        };
        assert_eq!(pick(0, "claude-opus-5-5-medium", "max"), "claude-opus-5-5-max");
        assert_eq!(pick(0, "claude-opus-5-5-low-fast", "max"), "claude-opus-5-5-max");
        assert_eq!(pick(1, "gpt-6-sol-high", "none"), "gpt-6-sol-none");
        let fast = |i: usize, from: &str| {
            let now = groups[i].active_variant(from).clone();
            groups[i].resolve(&ModelVariant { fast: !now.fast, ..now }, false)
        };
        assert_eq!(fast(1, "gpt-6-sol-high"), "gpt-6-sol-high-priority");
        assert_eq!(fast(1, "gpt-6-sol-high-priority"), "gpt-6-sol-high");
        assert_eq!(fast(2, "swe-2-1-low"), "swe-2-1-low-lightning");

        let label = |id| button_label(&models, id, "", "", false);
        assert_eq!(label("claude-opus-5-5-medium"), "Claude Opus 5.5 Medium");
        assert_eq!(label("gpt-6-sol-high-priority"), "GPT-6 Sol High Fast");
        assert_eq!(label("swe-2-1-low-lightning"), "SWE-2.1 Low Ultrafast");
        // No made-up settings for an agent that has none.
        assert_eq!(model_controls("claude-opus-5-5-medium", "", &[], &[]), (vec![], vec![]));
    }

    #[test]
    fn groups_variants_cleanly_and_collapses_fusion() {
        let mk = |v: &str, n: &str| ConfigChoice {
            value: v.into(),
            name: n.into(),
            description: String::new(),
            icon: String::new(),
        };
        let raw = vec![
            mk("adaptive", "Adaptive"),
            mk("swe-2-1-medium", "SWE-2.1 Medium"),
            mk("swe-2-1-priority", "SWE-2.1 Priority"),
            mk("swe-2-high", "SWE-2 High"),
            mk("swe-2-medium-priority", "SWE-2 Medium Priority"),
            mk("claude-opus-4-6", "Claude Opus 4.6"),
            mk("claude-opus-4-6-thinking", "Claude Opus 4.6 Thinking"),
            mk("claude-opus-4-6-1m", "Claude Opus 4.6 1M"),
            mk("claude-opus-4-6-thinking-1m", "Claude Opus 4.6 Thinking 1M"),
            mk("fusion-a", "Fusion (A)"),
            mk("fusion-b", "Fusion (B)"),
        ];
        let groups = group_models(&raw, "swe-2-high", "");
        let names: Vec<&str> = groups.iter().map(|g| g.base_name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Adaptive", "SWE-2.1", "SWE-2", "Claude Opus 4.6", "Fusion"]
        );
        assert_eq!(groups[4].variants.len(), 2);
        assert_eq!(groups[2].resolve(&want("medium", true, false, false), false), "swe-2-medium-priority");
        assert_eq!(
            groups[3].resolve(&want("", false, true, true), false),
            "claude-opus-4-6-thinking-1m"
        );
    }

    #[test]
    fn parses_catalog_pricing() {
        let raw = concat!(
            "Available models (3 families)\n",
            "SWE-2 (swe-2)\n",
            "  swe-2-high  SWE-2 High  [262K context, Free]\n",
            "GPT-6.3 Astra (gpt-6.3-astra)\n",
            "  gpt-6-3-astra-medium  GPT-6.3 Astra Medium Thinking  [1.05M context, $8 / 1M Input · $0.4 / 1M Cached input · $40 / 1M Output, new]\n",
            "  gpt-6-3-astra-medium-priority  GPT-6.3 Astra Medium Thinking Fast  [1.05M context, $16 / 1M Input · $0.8 / 1M Cached input · $80 / 1M Output, new]\n",
        );
        let entries = agent::parse_models_list(raw);
        assert_eq!(entries.len(), 3);
        assert!(entries[0].is_free && entries[0].context == "262K context");
        assert!(entries[1].is_new && entries[1].input_label == "$8" && entries[1].cached_label == "$0.4" && entries[1].output_label == "$40");
    }

    #[test]
    fn mode_icons_and_shift_tab_cycling_match_devin() {
        let mk = |v: &str, icon: &str| ConfigChoice {
            value: v.into(),
            name: v.into(),
            description: String::new(),
            icon: icon.into(),
        };
        let modes = vec![
            mk("accept-edits", "code"),
            mk("smart", "sparkles"),
            mk("ask", "message-circle"),
            mk("plan", "file-text"),
            mk("bypass", "shield-off"),
        ];
        assert_eq!(mode_icon(&modes[0]), snapicon::Icon::Code);
        assert_eq!(mode_icon(&modes[1]), snapicon::Icon::Sparkles);
        assert_eq!(mode_icon(&modes[2]), snapicon::Icon::MessageCircle);
        assert_eq!(mode_icon(&modes[3]), snapicon::Icon::FileText);
        assert_eq!(mode_icon(&modes[4]), snapicon::Icon::ShieldOff);
        assert_eq!(cycle_mode(&modes, "accept-edits").as_deref(), Some("smart"));
        assert_eq!(cycle_mode(&modes, "bypass").as_deref(), Some("accept-edits"));
    }

    #[test]
    fn mode_and_model_stay_in_the_composer_across_widths() {
        for width in [300., 366., 539., 540., 685., 780.] {
            let composer = rect(pos2(50., 80.), width, 120. + extra_height(width));
            let mode = mode_rect(composer, 70., 160.);
            let model = model_rect(composer, mode, composer.right() - 120., 150.);
            assert!(composer.contains_rect(mode) && composer.contains_rect(model));
        }
        let home_child = platform::home().join("projects").join("demo");
        let abbr = short_path(&home_child);
        assert!(abbr.starts_with('~'));
        assert_eq!(folder_name(&home_child), "demo");
    }

    #[test]
    fn send_shortcut_keycaps_are_non_empty_and_distinct() {
        assert_eq!(send_keys(SendShortcutKind::Send).len(), 2);
        assert_eq!(send_keys(SendShortcutKind::Background).len(), 3);
        assert_eq!(send_keys(SendShortcutKind::Stop).len(), 3);
        assert_ne!(send_keys(SendShortcutKind::Background), send_keys(SendShortcutKind::Stop));
    }
}
