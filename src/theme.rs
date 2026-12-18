//! Color themes for Devin Rust. Provides lock-free active palette lookups, egui Visuals setup, and
//! RSCode workbench color synchronization.
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    DesktopLight,
    DesktopDark,
    Tide,
    Ember,
    Moss,
    Clay,
    Dusk,
    Fern,
    Cherry,
    Saffron,
    Abyss,
    Bloom,
    DevinDark,
}

impl ThemeId {
    pub const ALL: [ThemeId; 13] = [
        ThemeId::DesktopLight,
        ThemeId::DesktopDark,
        ThemeId::Tide,
        ThemeId::Ember,
        ThemeId::Moss,
        ThemeId::Clay,
        ThemeId::Dusk,
        ThemeId::Fern,
        ThemeId::Cherry,
        ThemeId::Saffron,
        ThemeId::Abyss,
        ThemeId::Bloom,
        ThemeId::DevinDark,
    ];

    fn index(self) -> usize {
        match self {
            ThemeId::Tide => 0,
            ThemeId::Ember => 1,
            ThemeId::Moss => 2,
            ThemeId::Clay => 3,
            ThemeId::Dusk => 4,
            ThemeId::Fern => 5,
            ThemeId::Cherry => 6,
            ThemeId::Saffron => 7,
            ThemeId::Abyss => 8,
            ThemeId::Bloom => 9,
            ThemeId::DevinDark => 10,
            ThemeId::DesktopLight => 11,
            ThemeId::DesktopDark => 12,
        }
    }

    pub fn palette(self) -> &'static Palette {
        &PALETTES[self.index()]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub id: ThemeId,
    pub name: &'static str,
    pub tagline: &'static str,
    pub light: bool,
    pub classic_horizon: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub chrome: Color32,
    pub surface_alt: Color32,
    pub primary: Color32,
    pub accent: Color32,
    pub on_primary: Color32,
    pub fg: Color32,
    pub fg2: Color32,
    pub sub: Color32,
    pub green: Color32,
    pub red: Color32,
    pub amber: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn mix(a: Color32, b: Color32, t_pct: u16) -> Color32 {
    let inv = 100 - t_pct;
    Color32::from_rgb(
        ((a.r() as u16 * inv + b.r() as u16 * t_pct) / 100) as u8,
        ((a.g() as u16 * inv + b.g() as u16 * t_pct) / 100) as u8,
        ((a.b() as u16 * inv + b.b() as u16 * t_pct) / 100) as u8,
    )
}

const fn make(
    id: ThemeId,
    name: &'static str,
    tagline: &'static str,
    light: bool,
    classic_horizon: bool,
    bg: Color32,
    surface: Color32,
    primary: Color32,
    accent: Color32,
    on_primary: Color32,
    fg: Color32,
) -> Palette {
    let chrome = if light {
        mix(bg, fg, 4)
    } else if classic_horizon {
        rgb(25, 25, 25)
    } else {
        mix(bg, surface, 45)
    };
    let surface_alt = if light {
        mix(surface, bg, 55)
    } else {
        mix(surface, fg, 8)
    };
    let fg2 = mix(fg, bg, if light { 20 } else { 18 });
    let sub = mix(fg, bg, if light { 36 } else { 42 });
    let (green, red, amber) = if light {
        (rgb(18, 138, 68), rgb(208, 48, 52), rgb(188, 122, 12))
    } else {
        (rgb(63, 185, 80), rgb(240, 90, 80), rgb(230, 180, 70))
    };
    Palette {
        id,
        name,
        tagline,
        light,
        classic_horizon,
        bg,
        surface,
        chrome,
        surface_alt,
        primary,
        accent,
        on_primary,
        fg,
        fg2,
        sub,
        green,
        red,
        amber,
    }
}

pub const PALETTES: [Palette; 13] = [
    make(
        ThemeId::Tide,
        "Tide",
        "Cognition blue & teal",
        true,
        false,
        rgb(238, 245, 247),
        rgb(255, 255, 255),
        rgb(31, 91, 216),
        rgb(46, 196, 182),
        rgb(255, 255, 255),
        rgb(13, 27, 42),
    ),
    make(
        ThemeId::Ember,
        "Ember",
        "Dashboards & dev tools",
        false,
        false,
        rgb(20, 14, 11),
        rgb(34, 24, 19),
        rgb(255, 106, 26),
        rgb(255, 196, 107),
        rgb(20, 14, 11),
        rgb(251, 241, 232),
    ),
    make(
        ThemeId::Moss,
        "Moss",
        "Forest & lime glow",
        false,
        false,
        rgb(15, 21, 17),
        rgb(26, 35, 28),
        rgb(163, 227, 95),
        rgb(242, 211, 102),
        rgb(15, 21, 17),
        rgb(238, 244, 234),
    ),
    make(
        ThemeId::Clay,
        "Clay",
        "Warm editorial terracotta",
        true,
        false,
        rgb(247, 241, 232),
        rgb(255, 252, 247),
        rgb(194, 65, 12),
        rgb(47, 110, 94),
        rgb(255, 252, 247),
        rgb(30, 26, 22),
    ),
    make(
        ThemeId::Dusk,
        "Dusk",
        "Midnight violet & rose",
        false,
        false,
        rgb(22, 17, 42),
        rgb(35, 27, 63),
        rgb(146, 119, 255),
        rgb(255, 126, 184),
        rgb(22, 17, 42),
        rgb(244, 239, 255),
    ),
    make(
        ThemeId::Fern,
        "Fern",
        "Crisp botanical green",
        true,
        false,
        rgb(237, 246, 239),
        rgb(251, 254, 251),
        rgb(11, 122, 82),
        rgb(147, 233, 192),
        rgb(251, 254, 251),
        rgb(13, 31, 22),
    ),
    make(
        ThemeId::Cherry,
        "Cherry",
        "Deep crimson & blush",
        false,
        false,
        rgb(23, 11, 15),
        rgb(39, 20, 27),
        rgb(255, 51, 85),
        rgb(255, 179, 191),
        rgb(255, 240, 243),
        rgb(255, 240, 243),
    ),
    make(
        ThemeId::Saffron,
        "Saffron",
        "Warm gold & cobalt",
        true,
        false,
        rgb(255, 248, 229),
        rgb(255, 253, 247),
        rgb(236, 164, 0),
        rgb(43, 57, 144),
        rgb(34, 27, 14),
        rgb(34, 27, 14),
    ),
    make(
        ThemeId::Abyss,
        "Abyss",
        "Deep ocean cyan & coral",
        false,
        false,
        rgb(6, 17, 27),
        rgb(14, 29, 43),
        rgb(34, 199, 238),
        rgb(255, 138, 120),
        rgb(6, 17, 27),
        rgb(231, 247, 251),
    ),
    make(
        ThemeId::Bloom,
        "Bloom",
        "Soft magenta & citrus",
        true,
        false,
        rgb(255, 241, 246),
        rgb(255, 255, 255),
        rgb(217, 42, 117),
        rgb(255, 155, 66),
        rgb(255, 255, 255),
        rgb(43, 15, 30),
    ),
    make(
        ThemeId::DevinDark,
        "Devin Dark",
        "Classic horizon dark",
        false,
        true,
        rgb(18, 18, 18),
        rgb(30, 30, 33),
        rgb(88, 150, 255),
        rgb(166, 120, 245),
        rgb(18, 18, 18),
        rgb(236, 236, 236),
    ),
    Palette {
        chrome: rgb(248, 248, 248),
        surface_alt: rgb(245, 245, 245),
        fg2: rgb(125, 125, 125),
        ..make(
            ThemeId::DesktopLight,
            "Desktop Light",
            "Neutral light",
            true,
            false,
            rgb(252, 252, 252),
            rgb(255, 255, 255),
            rgb(31, 91, 216),
            rgb(40, 112, 245),
            rgb(255, 255, 255),
            rgb(25, 25, 25),
        )
    },
    Palette {
        chrome: rgb(25, 25, 25),
        fg2: rgb(142, 142, 142),
        ..make(
            ThemeId::DesktopDark,
            "Desktop Dark",
            "Neutral dark",
            false,
            false,
            rgb(20, 20, 20),
            rgb(31, 31, 31),
            rgb(88, 150, 255),
            rgb(127, 173, 255),
            rgb(20, 20, 20),
            rgb(232, 232, 232),
        )
    },
];

/// Keep one consistent UI layout across every theme palette.
pub fn desktop() -> bool {
    false
}

static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);

pub fn set_high_contrast(enabled: bool) {
    HIGH_CONTRAST.store(enabled, Ordering::Relaxed);
}

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Ordering::Relaxed)
}

static ACTIVE_IDX: AtomicU8 = AtomicU8::new(0);

pub fn set(id: ThemeId) {
    ACTIVE_IDX.store(id.index() as u8, Ordering::Relaxed);
}

pub fn current_id() -> ThemeId {
    let idx = (ACTIVE_IDX.load(Ordering::Relaxed) as usize).min(PALETTES.len() - 1);
    PALETTES[idx].id
}

pub fn current() -> &'static Palette {
    let idx = (ACTIVE_IDX.load(Ordering::Relaxed) as usize).min(PALETTES.len() - 1);
    &PALETTES[idx]
}

pub fn is_light() -> bool {
    current().light
}
pub fn bg() -> Color32 {
    current().bg
}
pub fn surface() -> Color32 {
    current().surface
}
pub fn window_bar() -> Color32 {
    if current_id() == ThemeId::DesktopDark {
        Color32::from_rgb(49, 50, 50)
    } else {
        chrome()
    }
}

pub fn desktop_card() -> Color32 {
    if current_id() == ThemeId::DesktopDark {
        Color32::from_gray(37)
    } else {
        surface()
    }
}

pub fn surface_alt() -> Color32 {
    current().surface_alt
}
pub fn chrome() -> Color32 {
    current().chrome
}
pub fn primary() -> Color32 {
    current().primary
}
pub fn accent() -> Color32 {
    current().accent
}
pub fn on_primary() -> Color32 {
    current().on_primary
}
pub fn fg() -> Color32 {
    if high_contrast() {
        return if is_light() {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
    }
    current().fg
}
pub fn fg2() -> Color32 {
    if high_contrast() {
        current().fg
    } else {
        current().fg2
    }
}
pub fn sub() -> Color32 {
    if high_contrast() {
        current().fg
    } else {
        current().sub
    }
}
pub fn green() -> Color32 {
    current().green
}
pub fn red() -> Color32 {
    current().red
}
pub fn amber() -> Color32 {
    current().amber
}

/// Adaptive subtle overlay tint (dark navy/ink mist on light themes, soft white mist on dark themes).
pub fn tint(alpha: u8) -> Color32 {
    let p = current();
    if p.light {
        Color32::from_rgba_unmultiplied(p.fg.r(), p.fg.g(), p.fg.b(), alpha)
    } else {
        Color32::from_white_alpha(alpha)
    }
}

pub fn border() -> Color32 {
    if high_contrast() {
        return tint(150);
    }
    if desktop() && is_light() {
        return Color32::from_black_alpha(20);
    }
    tint(if is_light() { 26 } else { 20 })
}

pub fn border_subtle() -> Color32 {
    if high_contrast() {
        return tint(110);
    }
    if desktop() {
        return if is_light() { Color32::from_black_alpha(15) } else { Color32::from_white_alpha(10) };
    }
    tint(if is_light() { 18 } else { 13 })
}

pub fn send_pill_bg() -> Color32 {
    let p = current();
    if p.classic_horizon {
        Color32::from_gray(204)
    } else {
        p.primary
    }
}

pub fn send_pill_ink() -> Color32 {
    let p = current();
    if p.classic_horizon {
        Color32::from_gray(28)
    } else {
        p.on_primary
    }
}

pub fn send_pill_divider() -> Color32 {
    let p = current();
    if p.classic_horizon {
        Color32::from_gray(150)
    } else {
        Color32::from_rgba_unmultiplied(p.on_primary.r(), p.on_primary.g(), p.on_primary.b(), 85)
    }
}

pub fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// Applies the active palette to egui Visuals so every widget, popup, slider, and TextEdit matches.
pub fn apply_visuals(ctx: &Context, id: ThemeId) {
    set(id);
    let p = id.palette();
    let mut visuals = if p.light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.window_fill = p.surface;
    visuals.panel_fill = p.chrome;
    visuals.extreme_bg_color = p.bg;
    visuals.faint_bg_color = p.surface_alt;
    visuals.window_stroke = Stroke::new(1., border());
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.hyperlink_color = p.primary;
    visuals.selection.bg_fill = p.primary.gamma_multiply(if p.light { 0.22 } else { 0.34 });
    visuals.selection.stroke = Stroke::new(1., p.primary);
    visuals.override_text_color = Some(fg());
    if desktop() {
        // egui resolves placeholder colors from the active style, even for RichText.
        visuals.weak_text_color = Some(tint(if high_contrast() { 210 } else { 102 }));
    }

    let inactive = p.surface_alt;
    let hovered = mix(p.surface_alt, p.fg, if p.light { 8 } else { 10 });
    let active = mix(p.surface_alt, p.primary, 18);
    let open = mix(p.surface_alt, p.fg, 6);
    for (widget, fill) in [
        (&mut visuals.widgets.inactive, inactive),
        (&mut visuals.widgets.hovered, hovered),
        (&mut visuals.widgets.active, active),
        (&mut visuals.widgets.open, open),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = if p.light {
            Stroke::new(1., border_subtle())
        } else {
            Stroke::NONE
        };
        widget.corner_radius = CornerRadius::same(7);
        widget.expansion = 0.;
    }
    visuals.widgets.inactive.fg_stroke = Stroke::new(1., p.fg2);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1., p.fg);
    visuals.widgets.active.fg_stroke = Stroke::new(1., p.fg);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1., p.fg2);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., border_subtle());
    visuals.widgets.noninteractive.bg_fill = p.surface;
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        let scroll = &mut style.spacing.scroll;
        scroll.floating_width = 5.;
        scroll.bar_width = 10.;
        scroll.bar_outer_margin = super::RESIZE_MARGIN;
        scroll.handle_min_length = 24.;
        scroll.dormant_handle_opacity = if high_contrast() { 0.7 } else { 0.36 };
        scroll.active_handle_opacity = if high_contrast() { 0.9 } else { 0.58 };
        scroll.interact_handle_opacity = if high_contrast() { 1. } else { 0.72 };
        scroll.active_background_opacity = 0.;
        scroll.interact_background_opacity = 0.;
    });
}

/// Builds the RSCode User/settings.json color theme + workbench customizations for a given theme.
pub fn rscode_theme_settings(id: ThemeId) -> (&'static str, serde_json::Value) {
    let p = id.palette();
    let base = if p.light {
        "Default Light Modern"
    } else {
        "Default Dark Modern"
    };
    let tab_inactive = mix(p.chrome, p.bg, 35);
    let custom = serde_json::json!({
        "modernUI.shellBackground": hex(p.chrome),
        "titleBar.activeBackground": hex(p.chrome),
        "titleBar.inactiveBackground": hex(p.chrome),
        "modernActivityBar.background": hex(p.chrome),
        "modernActivityBar.inactiveBackground": hex(p.chrome),
        "editor.background": hex(p.surface),
        "editor.foreground": hex(p.fg),
        "sideBar.background": hex(p.bg),
        "sideBar.foreground": hex(p.fg2),
        "sideBar.border": hex(mix(p.bg, p.fg, 10)),
        "activityBar.background": hex(p.chrome),
        "activityBar.foreground": hex(p.fg),
        "activityBar.inactiveForeground": hex(p.sub),
        "activityBarBadge.background": hex(p.primary),
        "activityBarBadge.foreground": hex(p.on_primary),
        "statusBar.background": hex(p.chrome),
        "statusBar.foreground": hex(p.fg2),
        "statusBar.noFolderBackground": hex(p.chrome),
        "editorGroupHeader.tabsBackground": hex(p.bg),
        "tab.activeBackground": hex(p.surface),
        "tab.activeForeground": hex(p.fg),
        "tab.inactiveBackground": hex(tab_inactive),
        "tab.inactiveForeground": hex(p.sub),
        "panel.background": hex(p.bg),
        "panel.border": hex(mix(p.bg, p.fg, 10)),
        "focusBorder": hex(p.primary),
        "button.background": hex(p.primary),
        "button.foreground": hex(p.on_primary),
    });
    (base, custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_theme_secondary_text_meets_normal_text_contrast() {
        fn luminance(color: Color32) -> f32 {
            let linear = Rgba::from(color);
            0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
        }
        for palette in PALETTES.iter().filter(|p| p.light) {
            for background in [palette.bg, palette.surface, palette.surface_alt, palette.chrome] {
                let ratio = (luminance(background) + 0.05) / (luminance(palette.sub) + 0.05);
                assert!(ratio >= 4.5, "{} on {background:?}: {ratio}", palette.name);
            }
        }
    }

    #[test]
    fn fresh_profiles_use_desktop_and_tide_keeps_its_colors() {
        assert_eq!(ThemeId::default(), ThemeId::DesktopLight);
        let tide = ThemeId::Tide.palette();
        assert!(tide.light);
        assert_eq!(hex(tide.bg), "#EEF5F7");
        assert_eq!(hex(tide.surface), "#FFFFFF");
        assert_eq!(hex(tide.primary), "#1F5BD8");
        assert_eq!(hex(tide.accent), "#2EC4B6");
        assert_eq!(hex(tide.fg), "#0D1B2A");
    }

    #[test]
    fn all_themes_have_distinct_names_and_rscode_themes() {
        let mut names = std::collections::HashSet::new();
        for id in ThemeId::ALL {
            assert_eq!(id.palette().id, id);
            assert!(names.insert(id.palette().name));
        }
        assert_eq!(names.len(), PALETTES.len());
        assert!(!desktop());
        let (base_tide, custom_tide) = rscode_theme_settings(ThemeId::Tide);
        assert_eq!(base_tide, "Default Light Modern");
        assert_eq!(custom_tide["focusBorder"], "#1F5BD8");
        let (base_abyss, custom_abyss) = rscode_theme_settings(ThemeId::Abyss);
        assert_eq!(base_abyss, "Default Dark Modern");
        assert_eq!(custom_abyss["editor.background"], "#0E1D2B");
    }
}
