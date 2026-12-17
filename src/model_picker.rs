//! Model IDs identify the model family. An API-compatible gateway may serve many families.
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
    company: Logo,
    model: Logo,
}

fn identify(id: &str, name: &str, family: &str) -> Option<Brand> {
    for field in [id, name, family] {
        let lower = field.to_ascii_lowercase();
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            let (provider, company, model) = match token {
                "claude" | "anthropic" | "sonnet" | "opus" | "haiku" => {
                    ("Anthropic", logo!("anthropic"), logo!("claude"))
                }
                "openai" | "gpt" | "chatgpt" | "codex" | "o1" | "o3" | "o4" => {
                    ("OpenAI", logo!("openai"), logo!("openai"))
                }
                "gemini" | "gemma" | "google" => ("Google", logo!("google"), logo!("gemini")),
                "grok" | "xai" => ("xAI", logo!("xai"), logo!("grok")),
                "meta" | "llama" => ("Meta", logo!("meta"), logo!("meta")),
                "mistral" | "mixtral" | "codestral" | "devstral" => {
                    ("Mistral AI", logo!("mistral"), logo!("mistral"))
                }
                "devin" | "swe" | "cognition" => ("Cognition", logo!("devin"), logo!("devin")),
                "deepseek" => ("DeepSeek", logo!("deepseek"), logo!("deepseek")),
                "kimi" | "moonshot" => ("Moonshot AI", logo!("moonshot"), logo!("kimi")),
                "glm" | "zhipu" => ("Z.ai", logo!("zai"), logo!("zhipu")),
                _ if token.starts_with("qwen") => ("Alibaba", logo!("alibaba"), logo!("qwen")),
                _ => continue,
            };
            return Some(Brand {
                provider,
                company,
                model,
            });
        }
    }
    None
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

pub fn row(
    ui: &mut Ui,
    selected: bool,
    id: &str,
    name: &str,
    family: &str,
    detail: &str,
    custom: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let brand = identify(id, name, family);
    let fallback = if custom {
        "Custom endpoint"
    } else {
        "Devin catalog"
    };
    let provider = brand.as_ref().map_or(fallback, |b| b.provider);
    response.widget_info(|| {
        WidgetInfo::selected(
            Role::Button,
            ui.is_enabled(),
            selected,
            format!("{name}, {provider}"),
        )
    });
    let focus = response.hovered() || response.has_focus();
    let fill = if selected {
        BLUE.gamma_multiply(0.18)
    } else if focus {
        Color32::from_white_alpha(16)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 8, fill);
    let center = pos2(rect.left() + 24., rect.center().y);
    let left = rect.left() + 48.;
    let mut subtitle_left = left;
    if let Some(brand) = brand {
        brand.model.paint(ui, center, 26.);
        if brand.company.key != brand.model.key {
            brand
                .company
                .paint(ui, pos2(left + 7., rect.top() + 38.), 14.);
            subtitle_left += 19.;
        }
    } else {
        art::glyph(ui.painter(), center, '\u{e99a}', 18., SUB);
    }
    let right = rect.right() - 28.;
    text_fit_font(
        ui,
        pos2(left, rect.top() + 6.),
        name,
        semi(14.),
        FG,
        right - left,
    );
    let context = if !detail.trim().is_empty() {
        detail
    } else if !family.is_empty() && family != name {
        family
    } else if id != name {
        id
    } else {
        ""
    };
    let subtitle = if context.is_empty() {
        provider.to_owned()
    } else {
        format!("{provider} · {context}")
    };
    text_fit(
        ui,
        pos2(subtitle_left, rect.top() + 30.),
        &subtitle,
        12.,
        FG2,
        right - subtitle_left,
    );
    if selected {
        art::glyph(
            ui.painter(),
            pos2(rect.right() - 15., center.y),
            '\u{e73e}',
            12.,
            BLUE,
        );
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{name}\n{subtitle}\n{id}"))
}

pub fn choices(
    ui: &mut Ui,
    models: &[ConfigChoice],
    current: &str,
    custom: bool,
) -> Option<String> {
    let mut picked = None;
    ScrollArea::vertical()
        .max_height(320.)
        .show_rows(ui, 54., models.len(), |ui, range| {
            for m in &models[range] {
                if row(
                    ui,
                    m.value == current,
                    &m.value,
                    &m.name,
                    "",
                    &m.description,
                    custom,
                )
                .clicked()
                {
                    picked = Some(m.value.clone());
                    ui.close();
                }
            }
        });
    picked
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
            for logo in [brand.company, brand.model] {
                assert_eq!(image::load_from_memory(logo.bytes).unwrap().width(), 72);
            }
        }
        assert!(identify("studio1", "metadata", "").is_none());
        assert_eq!(
            identify("custom", "Claude Opus", "").unwrap().provider,
            "Anthropic"
        );
    }
}
