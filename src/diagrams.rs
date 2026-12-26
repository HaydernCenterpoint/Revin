//! Mermaid diagrams and SVG in messages, drawn on this computer without a browser.
use crate::theme;
use mermaid_rs_renderer::{RenderOptions, Theme, render_strict};
use resvg::{
    tiny_skia,
    usvg::{self, fontdb},
};
use std::sync::{Arc, LazyLock};

const LARGEST: usize = 512 * 1024;
/// Pixels for each point, so diagrams stay sharp on dense screens and in the viewer.
pub const SCALE: f32 = 2.;
const LONGEST_SIDE: f32 = 4096.;

static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    fonts.load_font_data(include_bytes!("../assets/Inter-Regular.ttf").to_vec());
    fonts.load_font_data(include_bytes!("../assets/Inter-Medium.ttf").to_vec());
    fonts.set_sans_serif_family("Inter");
    fonts.set_serif_family("Inter");
    Arc::new(fonts)
});

/// The ground of charts, diagrams and code: a little off the page, and always solid enough to read on.
pub fn ground() -> crate::ui::Color32 {
    theme::solid_bg().lerp_to_gamma(theme::fg(), if theme::is_light() { 0.03 } else { 0.05 })
}

/// The colors of a diagram, taken when it is first shown.
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Look {
    back: String,
    card: String,
    border: String,
    ink: String,
    line: String,
    series: Vec<String>,
}

impl Look {
    pub fn current() -> Self {
        let hex = |c: crate::ui::Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        // The same ground as the card around it, so the drawing has no box of its own.
        let back = ground();
        let mix = |amount| hex(back.lerp_to_gamma(theme::fg(), amount));
        Self {
            back: hex(back),
            card: mix(0.07),
            border: mix(0.32),
            ink: mix(0.92),
            line: mix(0.55),
            series: crate::charts::colors().map(hex).to_vec(),
        }
    }

    fn theme(&self) -> Theme {
        let mut theme = Theme::modern();
        let set = |slots: &mut [&mut String], color: &String| slots.iter_mut().for_each(|slot| **slot = color.clone());
        theme.font_family = "Inter".into();
        set(&mut [&mut theme.background, &mut theme.edge_label_background, &mut theme.pie_stroke_color, &mut theme.pie_outer_stroke_color], &self.back);
        set(&mut [
            &mut theme.primary_color, &mut theme.secondary_color, &mut theme.tertiary_color, &mut theme.cluster_background,
            &mut theme.sequence_actor_fill, &mut theme.sequence_note_fill, &mut theme.sequence_activation_fill,
        ], &self.card);
        set(&mut [
            &mut theme.primary_border_color, &mut theme.cluster_border, &mut theme.sequence_actor_border,
            &mut theme.sequence_note_border, &mut theme.sequence_activation_border, &mut theme.sequence_actor_line,
        ], &self.border);
        set(&mut [
            &mut theme.primary_text_color, &mut theme.text_color, &mut theme.pie_title_text_color, &mut theme.pie_legend_text_color,
        ], &self.ink);
        set(&mut [&mut theme.line_color], &self.line);
        theme.pie_section_text_color = "#ffffff".into();
        theme.pie_title_text_size = 17.;
        theme.pie_section_text_size = 14.;
        theme.pie_legend_text_size = 14.;
        for (i, color) in theme.pie_colors.iter_mut().enumerate() {
            *color = self.series[i % self.series.len()].clone();
        }
        theme.pie_opacity = 1.;
        theme
    }
}

pub fn is_diagram(language: &str) -> bool {
    matches!(language.to_ascii_lowercase().as_str(), "mermaid" | "mmd")
}

/// A PNG of the diagram. `None` when it cannot be read.
pub fn mermaid(source: &str, look: &Look) -> Option<Vec<u8>> {
    // The renderer leaves out branches of mind maps, and a wrong picture is worse than the text.
    let mind_map = source.lines().map(str::trim).any(|line| line == "mindmap");
    if source.len() > LARGEST / 8 || mind_map {
        return None;
    }
    let mut options = RenderOptions::modern();
    options.theme = look.theme();
    // A diagram the renderer cannot handle must not take a thread's panic message to the user.
    let image = std::panic::catch_unwind(|| render_strict(source, options)).ok()?.ok()?;
    svg(image.as_bytes())
}

/// A PNG of an SVG. It can only use what is inside it: no files and no addresses.
pub fn svg(source: &[u8]) -> Option<Vec<u8>> {
    if source.len() > LARGEST * 8 {
        return None;
    }
    std::panic::catch_unwind(|| {
        let mut options = usvg::Options { fontdb: FONTS.clone(), font_family: "Inter".into(), ..Default::default() };
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        let tree = usvg::Tree::from_data(source, &options).ok()?;
        let size = tree.size();
        // What cannot be read comes back as a tiny empty square.
        if size.width() <= 16. && size.height() <= 16. {
            return None;
        }
        let scale = SCALE.min(LONGEST_SIDE / size.width().max(size.height()));
        let side = |length: f32| (length * scale).ceil().max(1.) as u32;
        let mut pixels = tiny_skia::Pixmap::new(side(size.width()), side(size.height()))?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixels.as_mut());
        pixels.encode_png().ok()
    })
    .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagrams_become_pictures_and_broken_ones_do_not() {
        let look = Look::current();
        for source in [
            "graph TD\n A[Bắt đầu] --> B{Đúng?}\n B -->|Có| C[Xong]",
            "sequenceDiagram\n A->>B: Xin chào",
            "pie\n \"a\" : 3\n \"b\" : 1",
        ] {
            let png = mermaid(source, &look).unwrap();
            let picture = crate::pictures::decode(&png).unwrap();
            assert!(picture.width() > 100 && picture.height() > 60, "{source}");
        }
        for source in ["", "hello", "mindmap\n root((a))\n  b\n  c", "graph TD\n A[abc --> "] {
            assert!(mermaid(source, &look).is_none(), "{source}");
        }
        assert!(svg(b"<svg").is_none());
    }

    /// `DIAGRAMS=folder` for the pictures.
    #[test]
    #[ignore = "writes preview images"]
    fn diagram_preview() {
        let folder = std::path::PathBuf::from(std::env::var_os("DIAGRAMS").unwrap());
        for (name, id) in [("dark", theme::ThemeId::DesktopDark), ("light", theme::ThemeId::DesktopLight)] {
            theme::set(id);
            for (kind, source) in [
                ("flow", "graph LR\n A[Người dùng] --> B{Cần công cụ?}\n B -->|Có| C[Chạy lệnh]\n B -->|Không| D[Trả lời]\n C --> D"),
                ("gantt", "gantt\n title Plan\n dateFormat YYYY-MM-DD\n section A\n Thiết kế :a1, 2026-01-01, 10d\n Code :after a1, 12d"),
                ("class", "classDiagram\n class Chat{\n +items\n +send()\n }\n Chat <|-- CloudChat"),
                ("state", "stateDiagram-v2\n [*] --> Chờ\n Chờ --> Chạy: gửi\n Chạy --> [*]"),
                ("seq", "sequenceDiagram\n A->>B: Xin chào\n Note over A,B: ghi chú\n B-->>A: ok"),
                ("er", "erDiagram\n USER ||--o{ SESSION : has"),
                ("xy", "xychart-beta\n title \"Doanh thu\"\n x-axis [T1, T2]\n y-axis \"Triệu\" 0 --> 100\n bar [20, 45]"),
            ] {
                match mermaid(source, &Look::current()) {
                    Some(png) => std::fs::write(folder.join(format!("{name}-{kind}.png")), png).unwrap(),
                    None => println!("no {kind}"),
                }
            }
        }
    }

    #[test]
    fn an_svg_cannot_read_files() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("red.png");
        image::RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255])).save(&file).unwrap();
        let source = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'><rect width='20' height='20' fill='#00f'/><image href='{}' width='20' height='20'/></svg>",
            file.display()
        );
        let picture = crate::pictures::decode(&svg(source.as_bytes()).unwrap()).unwrap().into_rgba8();
        assert_eq!(picture.get_pixel(20, 20).0, [0, 0, 255, 255]);
    }
}
