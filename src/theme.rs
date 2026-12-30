//! Color themes for Revin. Provides lock-free active palette lookups, workspace Visuals setup, and
//! RSCode workbench color synchronization.
use crate::ui::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    DesktopLight,
    DesktopDark,
    FlexokiLight,
    TokyoNight,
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
    Transparent,
    LiquidGlass,
    #[serde(alias = "winter_night")]
    NewYear,
    #[serde(alias = "snow_day")]
    NewYearDawn,
}

impl ThemeId {
    pub const ALL: [ThemeId; 19] = [
        ThemeId::DesktopLight,
        ThemeId::DesktopDark,
        ThemeId::NewYear,
        ThemeId::NewYearDawn,
        ThemeId::Transparent,
        ThemeId::LiquidGlass,
        ThemeId::FlexokiLight,
        ThemeId::TokyoNight,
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

    pub fn index(self) -> usize {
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
            ThemeId::FlexokiLight => 13,
            ThemeId::TokyoNight => 14,
            ThemeId::Transparent => 15,
            ThemeId::LiquidGlass => 16,
            ThemeId::NewYear => 17,
            ThemeId::NewYearDawn => 18,
        }
    }

    /// Colors of this theme, with the user's changes when it is the one in use.
    pub fn palette(self) -> &'static Palette {
        if self == current_id() { current() } else { &PALETTES[self.index()] }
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

pub const PALETTES: [Palette; ThemeId::ALL.len()] = [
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
    Palette {
        chrome: rgb(19, 20, 23),
        ..make(
        ThemeId::Ember,
        "Ember",
        "Graphite and apricot",
        false,
        false,
        rgb(25, 26, 29),
        rgb(35, 37, 41),
        rgb(244, 162, 97),
        rgb(244, 162, 97),
        rgb(31, 23, 17),
        rgb(244, 244, 245),
        )
    },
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
        chrome: rgb(237, 241, 241),
        surface_alt: rgb(241, 244, 244),
        fg2: rgb(72, 82, 83),
        ..make(
            ThemeId::DesktopLight,
            "Desktop Light",
            "Porcelain and eucalyptus",
            true,
            false,
            rgb(246, 248, 248),
            rgb(255, 255, 255),
            rgb(23, 109, 91),
            rgb(23, 109, 91),
            rgb(255, 255, 255),
            rgb(25, 25, 25),
        )
    },
    Palette {
        chrome: rgb(17, 21, 23),
        fg2: rgb(188, 198, 199),
        ..make(
            ThemeId::DesktopDark,
            "Desktop Dark",
            "Slate and eucalyptus",
            false,
            false,
            rgb(23, 27, 29),
            rgb(33, 39, 42),
            rgb(120, 204, 180),
            rgb(120, 204, 180),
            rgb(15, 31, 27),
            rgb(236, 241, 241),
        )
    },
    // Adapted from longbridge/gpui-kit @ 813b630, themes/{flexoki,tokyonight}.json.
    // Keep the imported colors in the native palette so the IDE and workspace share them.
    Palette {
        chrome: rgb(242, 240, 229),
        surface_alt: rgb(242, 240, 229),
        ..make(
            ThemeId::FlexokiLight,
            "Flexoki Light",
            "GPUI Kit · kepano",
            true,
            false,
            rgb(255, 252, 240),
            rgb(255, 252, 240),
            // The primary also paints small text. Deepen the cyan against paper.
            mix(rgb(58, 169, 159), rgb(16, 15, 15), 35),
            rgb(58, 169, 159),
            rgb(250, 250, 250),
            rgb(16, 15, 15),
        )
    },
    Palette {
        chrome: rgb(22, 23, 32),
        surface_alt: rgb(45, 51, 73),
        green: rgb(158, 206, 106),
        red: rgb(247, 118, 142),
        amber: rgb(224, 175, 104),
        // The original muted ink is intended for editor gutters, not body copy.
        sub: mix(rgb(192, 202, 245), rgb(26, 27, 38), 21),
        ..make(
            ThemeId::TokyoNight,
            "Tokyo Night",
            "GPUI Kit · Folke Lemaitre",
            false,
            false,
            rgb(26, 27, 38),
            rgb(41, 46, 66),
            rgb(122, 162, 247),
            rgb(125, 207, 255),
            rgb(26, 27, 38),
            rgb(192, 202, 245),
        )
    },
    Palette {
        chrome: rgb(20, 21, 24),
        surface_alt: rgb(40, 42, 47),
        fg2: rgb(190, 193, 200),
        sub: rgb(168, 172, 181),
        ..make(
            ThemeId::Transparent,
            "Transparent",
            "Your desktop shows through",
            false,
            false,
            rgb(17, 18, 21),
            rgb(30, 32, 36),
            rgb(110, 165, 255),
            rgb(150, 190, 255),
            rgb(14, 18, 26),
            rgb(242, 243, 246),
        )
    },
    Palette {
        chrome: rgb(26, 30, 42),
        surface_alt: rgb(48, 54, 72),
        fg2: rgb(200, 206, 220),
        sub: rgb(176, 184, 202),
        ..make(
            ThemeId::LiquidGlass,
            "Liquid Glass",
            "Blurred desktop, lit glass",
            false,
            false,
            rgb(22, 26, 38),
            rgb(36, 41, 57),
            rgb(122, 176, 255),
            rgb(186, 156, 255),
            rgb(12, 18, 32),
            rgb(246, 248, 255),
        )
    },
    Palette {
        chrome: rgb(16, 21, 34),
        surface_alt: rgb(40, 47, 67),
        fg2: rgb(213, 218, 232),
        sub: rgb(166, 175, 199),
        ..make(
            ThemeId::NewYear,
            "New Year",
            "Gold fireworks over a midnight harbor",
            false,
            false,
            rgb(18, 24, 41),
            rgb(28, 34, 52),
            rgb(245, 201, 126),
            rgb(235, 175, 100),
            rgb(28, 23, 18),
            rgb(251, 248, 240),
        )
    },
    Palette {
        chrome: rgb(246, 238, 226),
        surface_alt: rgb(250, 242, 230),
        fg2: rgb(82, 66, 58),
        sub: rgb(106, 89, 79),
        ..make(
            ThemeId::NewYearDawn,
            "New Year Dawn",
            "Champagne skies and copper lights",
            true,
            false,
            rgb(253, 246, 234),
            rgb(255, 253, 248),
            rgb(149, 65, 31),
            rgb(170, 78, 37),
            rgb(255, 255, 255),
            rgb(46, 35, 30),
        )
    },
];

/// Use the unified Desktop layout across every theme palette.
pub fn desktop() -> bool {
    true
}

static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);
/// 0: the theme decides, 1: always, 2: only the theme built around it.
static HORIZON: AtomicU8 = AtomicU8::new(0);

pub fn set_high_contrast(enabled: bool) {
    HIGH_CONTRAST.store(enabled, Ordering::Relaxed);
}

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Ordering::Relaxed)
}

pub fn set_horizon(choice: Option<bool>) {
    let mode = choice.map_or(0, |on| if on { 1 } else { 2 });
    HORIZON.store(mode, Ordering::Relaxed);
}

pub fn classic_horizon() -> bool {
    if WALLPAPER.load(Ordering::Relaxed) || new_year() {
        return false;
    }
    current().classic_horizon
        || match HORIZON.load(Ordering::Relaxed) {
            0 => false,
            mode => mode == 1 && glass().is_none(),
        }
}

pub fn new_year() -> bool {
    matches!(current_id(), ThemeId::NewYear | ThemeId::NewYearDawn)
}

static ACTIVE_IDX: AtomicU8 = AtomicU8::new(0);

pub fn set(id: ThemeId) {
    ACTIVE_IDX.store(id.index() as u8, Ordering::Relaxed);
}

pub fn current_id() -> ThemeId {
    let idx = (ACTIVE_IDX.load(Ordering::Relaxed) as usize).min(PALETTES.len() - 1);
    PALETTES[idx].id
}

static CUSTOM: std::sync::RwLock<Option<&'static Palette>> = std::sync::RwLock::new(None);
static WALLPAPER: AtomicBool = AtomicBool::new(false);

/// Replace the colors of the theme in use. A palette is about 80 bytes and changes only while
/// someone edits colors, so old ones are not freed.
pub fn set_custom(palette: Option<Palette>) {
    *CUSTOM.write().unwrap() = palette.map(|p| &*Box::leak(Box::new(p)));
}

pub fn set_wallpaper(on: bool) {
    WALLPAPER.store(on, Ordering::Relaxed);
}

pub fn current() -> &'static Palette {
    if let Some(p) = *CUSTOM.read().unwrap()
        && p.id == current_id()
    {
        return p;
    }
    let idx = (ACTIVE_IDX.load(Ordering::Relaxed) as usize).min(PALETTES.len() - 1);
    &PALETTES[idx]
}

/// Themes that let the desktop show through the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glass {
    Clear,
    Liquid,
}

pub fn glass_for(id: ThemeId) -> Option<Glass> {
    match id {
        ThemeId::Transparent => Some(Glass::Clear),
        ThemeId::LiquidGlass => Some(Glass::Liquid),
        _ => None,
    }
}

pub fn glass() -> Option<Glass> {
    if high_contrast() {
        return None;
    }
    glass_for(current_id())
}

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// The one layer under everything else. In glass themes it alone darkens the desktop, and the
/// regions above it only add a slight tint, so overlapping fills do not build up.
pub fn base() -> Color32 {
    match glass() {
        None => current().chrome,
        Some(Glass::Clear) => with_alpha(current().bg, 172),
        Some(Glass::Liquid) => with_alpha(current().bg, 118),
    }
}

/// Opaque background color, for ink on light fills and for drawing over other content.
pub fn solid_bg() -> Color32 {
    current().bg
}

pub fn is_light() -> bool {
    current().light
}
pub fn bg() -> Color32 {
    if glass().is_some() { Color32::TRANSPARENT } else { current().bg }
}
pub fn surface() -> Color32 {
    match glass() {
        None => current().surface,
        Some(Glass::Clear) => with_alpha(current().surface, 190),
        Some(Glass::Liquid) => with_alpha(current().surface, 150),
    }
}
pub fn desktop_card() -> Color32 {
    // Menus and dialogs have to stay readable over anything.
    if glass().is_some() {
        with_alpha(current().surface, 240)
    } else {
        surface()
    }
}

pub fn surface_alt() -> Color32 {
    if glass().is_some() {
        return Color32::from_white_alpha(18);
    }
    current().surface_alt
}
pub fn chrome() -> Color32 {
    if glass().is_some() {
        return Color32::from_black_alpha(46);
    }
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

pub fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// The workspace and GPUI Kit controls use the same active palette.
pub fn apply_visuals(ctx: &Context, id: ThemeId) {
    set(id);
    ctx.request_repaint();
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
    fn seasonal_preferences_keep_their_brightness() {
        for (old, new, light) in [("winter_night", "new_year", false), ("snow_day", "new_year_dawn", true)] {
            let id: ThemeId = serde_json::from_value(old.into()).unwrap();
            assert_eq!(id.palette().light, light);
            assert_eq!(serde_json::to_value(id).unwrap(), new);
            assert!(ThemeId::ALL.contains(&id));
        }
    }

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
        assert!(desktop());
        let (base_tide, custom_tide) = rscode_theme_settings(ThemeId::Tide);
        assert_eq!(base_tide, "Default Light Modern");
        assert_eq!(custom_tide["focusBorder"], "#1F5BD8");
        let (base_abyss, custom_abyss) = rscode_theme_settings(ThemeId::Abyss);
        assert_eq!(base_abyss, "Default Dark Modern");
        assert_eq!(custom_abyss["editor.background"], "#0E1D2B");
    }
}
