use eframe::egui::*;

#[derive(Clone, Copy)]
pub enum Provider {
    Devin,
    Anthropic,
    OpenAi,
    Google,
    Xai,
    Meta,
    Mistral,
    Other,
}

impl Provider {
    pub fn detect(id: &str, name: &str, family: &str, aicore: bool) -> Self {
        let text = format!("{id} {name} {family}").to_ascii_lowercase();
        if text.contains("claude") || (aicore && text.contains("anthropic")) {
            Self::Anthropic
        } else if text.contains("gpt")
            || text.contains("openai")
            || text.contains("o1")
            || text.contains("o3")
        {
            Self::OpenAi
        } else if text.contains("gemini") || text.contains("google") {
            Self::Google
        } else if text.contains("grok") || text.contains("xai") || text.contains("x-ai") {
            Self::Xai
        } else if text.contains("llama") || text.contains("meta") {
            Self::Meta
        } else if text.contains("mistral") || text.contains("mixtral") || text.contains("codestral")
        {
            Self::Mistral
        } else if text.contains("devin") || text.contains("swe-") || !aicore {
            Self::Devin
        } else {
            Self::Other
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Devin => "Devin",
            Self::Anthropic => "Anthropic",
            Self::OpenAi => "OpenAI",
            Self::Google => "Google",
            Self::Xai => "xAI",
            Self::Meta => "Meta",
            Self::Mistral => "Mistral AI",
            Self::Other => "Custom provider",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Devin => Color32::from_rgb(105, 154, 255),
            Self::Anthropic => Color32::from_rgb(214, 159, 126),
            Self::OpenAi => Color32::from_rgb(91, 194, 162),
            Self::Google => Color32::from_rgb(102, 157, 246),
            Self::Xai => Color32::from_gray(225),
            Self::Meta => Color32::from_rgb(96, 154, 255),
            Self::Mistral => Color32::from_rgb(244, 145, 54),
            Self::Other => Color32::from_rgb(166, 120, 245),
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Self::Devin => "D",
            Self::Anthropic => "A",
            Self::OpenAi => "O",
            Self::Google => "G",
            Self::Xai => "x",
            Self::Meta => "M",
            Self::Mistral => "M",
            Self::Other => "AI",
        }
    }
}

pub fn paint_logo(painter: &Painter, center: Pos2, provider: Provider, radius: f32) {
    let color = provider.color();
    painter.circle_filled(center, radius, color.gamma_multiply(0.18));
    painter.circle_stroke(center, radius, Stroke::new(1., color.gamma_multiply(0.65)));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        provider.mark(),
        FontId::new(
            if provider.mark().len() > 1 {
                radius * 0.72
            } else {
                radius
            },
            FontFamily::Proportional,
        ),
        color,
    );
}

pub fn row(
    ui: &mut Ui,
    selected: bool,
    id: &str,
    name: &str,
    family: &str,
    detail: &str,
    aicore: bool,
) -> Response {
    let provider = Provider::detect(id, name, family, aicore);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
    let fill = if selected {
        provider.color().gamma_multiply(0.14)
    } else if response.hovered() {
        Color32::from_white_alpha(10)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect.shrink2(vec2(2., 1.)), 8, fill);
    if selected {
        ui.painter().rect_stroke(
            rect.shrink2(vec2(2., 1.)),
            8,
            Stroke::new(1., provider.color().gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
    }

    paint_logo(
        ui.painter(),
        pos2(rect.left() + 24., rect.center().y),
        provider,
        15.,
    );
    let text_left = rect.left() + 48.;
    ui.painter().text(
        pos2(text_left, rect.top() + 11.),
        Align2::LEFT_TOP,
        name,
        FontId::proportional(14.),
        Color32::from_gray(238),
    );
    let family = family.trim();
    let subtitle = if family.is_empty() || family.eq_ignore_ascii_case(name) {
        provider.name().to_string()
    } else {
        format!("{} · {}", provider.name(), family)
    };
    ui.painter().text(
        pos2(text_left, rect.top() + 32.),
        Align2::LEFT_TOP,
        subtitle,
        FontId::proportional(11.5),
        Color32::from_gray(145),
    );
    if !detail.is_empty() {
        ui.painter().text(
            pos2(rect.right() - 10., rect.center().y),
            Align2::RIGHT_CENTER,
            detail,
            FontId::proportional(10.5),
            Color32::from_gray(125),
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_common_model_providers() {
        assert!(matches!(
            Provider::detect("claude-sonnet-4", "", "", false),
            Provider::Anthropic
        ));
        assert!(matches!(
            Provider::detect("gpt-5", "", "", false),
            Provider::OpenAi
        ));
        assert!(matches!(
            Provider::detect("gemini-2.5-pro", "", "", false),
            Provider::Google
        ));
        assert!(matches!(
            Provider::detect("swe-2-flash", "", "", false),
            Provider::Devin
        ));
    }
}
