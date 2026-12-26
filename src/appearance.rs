//! Settings > Appearance: fonts, sizes, colors, shapes, motion, background and the Home layout.
use super::*;
use account::section;
use desktop::settings_row;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

/// An installed font. The file is used to measure text, the family name to draw it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontChoice {
    pub family: String,
    regular: (PathBuf, u32),
    bold: (PathBuf, u32),
    #[serde(default)]
    mono: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub accent: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    pub panel: Option<[u8; 3]>,
    pub text: Option<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeBlock {
    Activity,
    Prompt,
    Bots,
    Cards,
}

const HOME: [HomeBlock; 4] = [
    HomeBlock::Activity,
    HomeBlock::Prompt,
    HomeBlock::Bots,
    HomeBlock::Cards,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub ui_font: Option<FontChoice>,
    pub code_font: Option<FontChoice>,
    pub code_text: f32,
    pub roundness: f32,
    /// How long animations take. 0 turns them off.
    pub motion: f32,
    pub background_speed: f32,
    /// How much the background is covered behind chats.
    pub chat_cover: f32,
    pub wallpaper: Option<PathBuf>,
    pub wallpaper_cover: f32,
    /// Changed colors by theme name.
    pub colors: BTreeMap<String, Colors>,
    pub mascots: mascot::Crew,
    home: Vec<HomeBlock>,
    hidden: Vec<HomeBlock>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            ui_font: None,
            code_font: None,
            code_text: 12.5,
            roundness: 1.,
            motion: 1.,
            background_speed: 1.,
            chat_cover: 0.8,
            wallpaper: None,
            wallpaper_cover: 0.35,
            colors: BTreeMap::new(),
            mascots: Default::default(),
            home: HOME.to_vec(),
            hidden: Vec::new(),
        }
    }
}

/// What the Export button writes.
#[derive(Serialize, Deserialize)]
struct Exported {
    theme: theme::ThemeId,
    look: Look,
    zoom: f32,
    chat_text: f32,
    editor_size: f32,
}

static REVISION: AtomicU64 = AtomicU64::new(0);
// f32 bits, all 1.0 at first.
static ROUNDNESS: AtomicU32 = AtomicU32::new(0x3f80_0000);
static MOTION: AtomicU32 = AtomicU32::new(0x3f80_0000);
static CODE_TEXT: AtomicU32 = AtomicU32::new(0x4148_0000);
static FAMILIES: RwLock<Option<(String, String)>> = RwLock::new(None);

fn read(value: &AtomicU32) -> f32 {
    f32::from_bits(value.load(Ordering::Relaxed))
}

/// Grows whenever the native text fields have to pick up new fonts or colors.
pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

pub fn motion_scale() -> f32 {
    read(&MOTION)
}

pub fn code_text() -> f32 {
    read(&CODE_TEXT)
}

/// Family names for interface text and code.
pub fn families() -> (String, String) {
    let set = FAMILIES.read().unwrap();
    set.clone().unwrap_or(("Inter".into(), "IBM Plex Mono".into()))
}

/// Pills and circles keep their shape; other corners follow the setting.
pub fn corners(r: Rect, radius: CornerRadius) -> CornerRadius {
    let scale = read(&ROUNDNESS);
    if scale == 1. {
        return radius;
    }
    let half = r.width().min(r.height()) * 0.5;
    let one = |v: u8| {
        if v as f32 >= half - 0.5 {
            v
        } else {
            (v as f32 * scale).round().min(half).min(255.) as u8
        }
    };
    CornerRadius {
        nw: one(radius.nw),
        ne: one(radius.ne),
        sw: one(radius.sw),
        se: one(radius.se),
    }
}

fn color([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn luminance(c: Color32) -> f32 {
    (c.r() as f32 * 0.299 + c.g() as f32 * 0.587 + c.b() as f32 * 0.114) / 255.
}

/// A theme with some of its colors replaced. Shades in between follow the new ones.
fn customize(base: theme::Palette, set: Colors) -> theme::Palette {
    let mut p = base;
    let mix = |a: Color32, b: Color32, t: f32| a.lerp_to_gamma(b, t);
    if let Some(bg) = set.background {
        p.bg = color(bg);
        p.light = luminance(p.bg) > 0.55;
        p.classic_horizon = false;
        if set.text.is_none() && p.light != base.light {
            p.fg = if p.light { Color32::from_gray(24) } else { Color32::from_gray(232) };
        }
        p.chrome = mix(p.bg, p.fg, 0.035);
        p.surface = mix(p.bg, p.fg, 0.055);
    }
    if let Some(panel) = set.panel {
        p.surface = color(panel);
    }
    if let Some(text) = set.text {
        p.fg = color(text);
    }
    if set.background.is_some() || set.panel.is_some() {
        p.surface_alt = mix(p.surface, p.fg, 0.07);
    }
    if set.background.is_some() || set.text.is_some() {
        p.fg2 = mix(p.fg, p.bg, 0.19);
        p.sub = mix(p.fg, p.bg, 0.40);
    }
    if let Some(accent) = set.accent {
        p.primary = color(accent);
        p.accent = mix(p.primary, if p.light { Color32::BLACK } else { Color32::WHITE }, 0.16);
        p.on_primary = if luminance(p.primary) > 0.6 { Color32::from_gray(18) } else { Color32::WHITE };
    }
    p
}

impl Look {
    fn colors(&self, id: theme::ThemeId) -> Colors {
        let name = theme::PALETTES[id.index()].name;
        self.colors.get(name).copied().unwrap_or_default()
    }

    /// Make this look the one in use. Fonts are applied separately because loading them is slow.
    pub fn apply(&self, id: theme::ThemeId) {
        ROUNDNESS.store(self.roundness.clamp(0., 2.).to_bits(), Ordering::Relaxed);
        MOTION.store(self.motion.clamp(0., 3.).to_bits(), Ordering::Relaxed);
        CODE_TEXT.store(self.code_text.clamp(10., 20.).to_bits(), Ordering::Relaxed);
        let set = self.colors(id);
        let base = theme::PALETTES[id.index()];
        theme::set_custom((set != Colors::default()).then(|| customize(base, set)));
        theme::set_wallpaper(self.wallpaper.is_some());
        let name = |font: &Option<FontChoice>, other: &str| {
            font.as_ref().map_or(other.to_owned(), |f| f.family.clone())
        };
        *FAMILIES.write().unwrap() = Some((
            name(&self.ui_font, "Inter"),
            name(&self.code_font, "IBM Plex Mono"),
        ));
        REVISION.fetch_add(1, Ordering::Relaxed);
    }

    /// Home blocks from top to bottom. Blocks missing from older settings go last.
    fn order(&self) -> Vec<HomeBlock> {
        let mut out: Vec<HomeBlock> = Vec::new();
        for block in self.home.iter().chain(&HOME) {
            if !out.contains(block) {
                out.push(*block);
            }
        }
        out
    }

    pub fn shows(&self, block: HomeBlock) -> bool {
        block == HomeBlock::Prompt || !self.hidden.contains(&block)
    }

    /// Distance of each block from the top of Home, given their heights.
    pub fn stack(&self, height: impl Fn(HomeBlock) -> f32) -> impl Fn(HomeBlock) -> f32 {
        let mut top = 0.;
        let mut tops = Vec::new();
        for block in self.order() {
            tops.push((block, top));
            top += height(block);
        }
        move |block| tops.iter().find(|(b, _)| *b == block).map_or(0., |(_, y)| *y)
    }

    /// Put the chosen fonts first in the lists used for measuring.
    pub fn add_fonts(&self, fonts: &mut FontDefinitions) {
        let mut add = |face: &(PathBuf, u32), name: &str, families: &[FontFamily]| {
            let Ok(bytes) = fs::read(&face.0) else { return };
            let mut data = FontData::from_owned(bytes);
            data.index = face.1;
            fonts.font_data.insert(name.into(), data.into());
            for family in families {
                if let Some(list) = fonts.families.get_mut(family) {
                    list.insert(0, name.into());
                }
            }
        };
        if let Some(font) = &self.ui_font {
            add(&font.regular, "CustomUI", &[FontFamily::Proportional]);
            add(&font.bold, "CustomBold", &[FontFamily::Name("semi".into())]);
        }
        if let Some(font) = &self.code_font {
            let code = FontFamily::Name("code".into());
            add(&font.regular, "CustomCode", &[code, FontFamily::Monospace]);
        }
    }
}

/// Every installed text font, by name.
fn installed_fonts() -> Vec<FontChoice> {
    const SYMBOLS: [&str; 9] = [
        "assets", "icons", "webdings", "wingdings", "symbol", "marlett", "emoji", "mt extra",
        "bookshelf",
    ];
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    // The file and index of the best regular and medium faces, with how far off they are.
    type Best = (u16, PathBuf, u32);
    let mut found: BTreeMap<String, (Option<Best>, Option<Best>, bool)> = BTreeMap::new();
    for face in db.faces() {
        let path = match &face.source {
            fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => path.clone(),
            _ => continue,
        };
        let Some((family, _)) = face.families.first() else { continue };
        let lower = family.to_lowercase();
        if family.starts_with(['@', '.']) || SYMBOLS.iter().any(|s| lower.contains(s)) {
            continue;
        }
        let slant = if face.style == fontdb::Style::Normal { 0 } else { 2000 };
        let width = if face.stretch == fontdb::Stretch::Normal { 0 } else { 1000 };
        let entry = found.entry(family.clone()).or_default();
        entry.2 |= face.monospaced;
        for (slot, weight) in [(&mut entry.0, 400), (&mut entry.1, 550)] {
            let off = face.weight.0.abs_diff(weight) + slant + width;
            if slot.as_ref().is_none_or(|(best, ..)| off < *best) {
                *slot = Some((off, path.clone(), face.index));
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(family, (regular, bold, mono))| {
            let ((_, a, i), (_, b, j)) = (regular?, bold?);
            Some(FontChoice {
                family,
                regular: (a, i),
                bold: (b, j),
                mono,
            })
        })
        .collect()
}

type Shared<T> = Arc<Mutex<Option<T>>>;

/// What the Appearance page needs while it is open.
#[derive(Default)]
pub struct Page {
    fonts: Vec<FontChoice>,
    loading: Option<Shared<Vec<FontChoice>>>,
    query: String,
    hex: [String; 4],
    hue: f32,
}

/// The user's own background picture.
#[derive(Default)]
pub struct Wallpaper {
    path: PathBuf,
    loading: Option<Shared<Result<ColorImage, String>>>,
    texture: Option<TextureHandle>,
    pub cover: f32,
}

impl Wallpaper {
    fn load(&mut self, ctx: &Context, path: &Path) {
        self.path = path.to_owned();
        self.texture = None;
        let slot: Shared<Result<ColorImage, String>> = Default::default();
        self.loading = Some(slot.clone());
        let (path, ctx) = (path.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let image = fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| image::load_from_memory(&bytes).map_err(|e| e.to_string()))
                .map(|image| {
                    let image = if image.width().max(image.height()) > 2560 {
                        image.resize(2560, 2560, image::imageops::FilterType::Triangle)
                    } else {
                        image
                    };
                    let image = image.to_rgb8();
                    let size = [image.width() as usize, image.height() as usize];
                    let pixels = image.pixels().map(|p| color(p.0)).collect();
                    ColorImage::new(size, pixels)
                });
            *slot.lock().unwrap() = Some(image);
            ctx.request_repaint();
        });
    }

    /// Fill `painted` with the part of the picture that belongs there. The picture covers `canvas`.
    pub fn paint(&mut self, ui: &Ui, path: &Path, painted: Rect, canvas: Rect) {
        if self.path != path {
            self.load(ui.ctx(), path);
        }
        let done = self.loading.as_ref().and_then(|slot| slot.lock().unwrap().take());
        if let Some(result) = done {
            self.loading = None;
            self.texture = result
                .ok()
                .map(|image| ui.ctx().load_texture("wallpaper", image, TextureOptions::LINEAR));
        }
        let p = ui.painter();
        p.rect_filled(painted, 0, theme::solid_bg());
        let Some(texture) = &self.texture else { return };
        let size = texture.resolution_vec2();
        let scale = (canvas.width() / size.x).max(canvas.height() / size.y);
        let shown = Rect::from_center_size(canvas.center(), size * scale);
        let at = |q: Pos2| ((q - shown.min) / shown.size()).to_pos2();
        let uv = Rect::from_min_max(at(painted.min), at(painted.max));
        p.image(texture.id(), painted, uv, Color32::WHITE);
        let cover = theme::solid_bg().gamma_multiply(self.cover.clamp(0., 1.));
        p.rect_filled(painted, 0, cover);
    }
}

fn slider(ui: &mut Ui, title: &str, about: &str, value: &mut f32, range: (f32, f32), step: f64) -> bool {
    let slot = settings_row(ui, title, about, 230.);
    ui.place(slot, Slider::new(value, range.0..=range.1).step_by(step))
        .changed()
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let text = text.trim().trim_start_matches('#');
    if text.len() != 6 || !text.is_ascii() {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&text[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// Saturation and brightness on a plane, hue on a strip.
fn color_plane(ui: &mut Ui, hue: &mut f32, value: Color32) -> Option<Color32> {
    const COLS: usize = 22;
    const ROWS: usize = 13;
    let now = ecolor::HsvaGamma::from(value);
    // Gray has no hue of its own, so the strip keeps the last one.
    if now.s > 0.02 && now.v > 0.02 {
        *hue = now.h;
    }
    let width = ui.available_width();
    let mut picked = None;
    let (plane, resp) = ui.allocate_exact_size(vec2(width, 130.), Sense::click_and_drag());
    let cell = plane.size() / vec2(COLS as f32, ROWS as f32);
    for y in 0..ROWS {
        for x in 0..COLS {
            let at = plane.min + vec2(x as f32, y as f32) * cell;
            let (s, v) = (x as f32 / (COLS - 1) as f32, 1. - y as f32 / (ROWS - 1) as f32);
            let fill = Color32::from(ecolor::HsvaGamma { h: *hue, s, v, a: 1. });
            ui.painter().rect_filled(Rect::from_min_size(at, cell + Vec2::splat(0.6)), 0, fill);
        }
    }
    let dot = plane.min + vec2(now.s, 1. - now.v) * plane.size();
    ui.painter().circle_stroke(dot, 6., Stroke::new(2., Color32::WHITE));
    ui.painter().circle_stroke(dot, 7.5, Stroke::new(1., Color32::BLACK));
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let q = ((pos - plane.min) / plane.size()).clamp(Vec2::ZERO, Vec2::splat(1.));
        picked = Some(ecolor::HsvaGamma { h: *hue, s: q.x, v: 1. - q.y, a: 1. });
    }
    ui.add_space(6.);
    let (strip, resp) = ui.allocate_exact_size(vec2(width, 14.), Sense::click_and_drag());
    let step = strip.width() / 48.;
    for i in 0..48 {
        let r = rect(strip.min + vec2(i as f32 * step, 0.), step + 0.6, strip.height());
        let fill = Color32::from(ecolor::HsvaGamma { h: i as f32 / 47., s: 1., v: 1., a: 1. });
        ui.painter().rect_filled(r, 0, fill);
    }
    let x = strip.left() + *hue * strip.width();
    ui.painter().vline(x, strip.y_range(), Stroke::new(3., Color32::WHITE));
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *hue = ((pos.x - strip.left()) / strip.width()).clamp(0., 0.999);
        picked = Some(ecolor::HsvaGamma { h: *hue, s: now.s.max(0.25), v: now.v.max(0.35), a: 1. });
    }
    picked.map(Color32::from)
}

impl App {
    /// Fonts for measuring and drawing. Everything laid out before is measured again.
    fn apply_fonts(&mut self) {
        let mut fonts = font_definitions();
        self.prefs.desktop.look.add_fonts(&mut fonts);
        self.ctx.set_fonts(fonts);
        self.forget_layout();
    }

    fn forget_layout(&mut self) {
        self.chat.transcript_layout = Default::default();
        for tab in &mut self.background {
            tab.chat.transcript_layout = Default::default();
        }
        self.bots_page.forget_layout();
        self.ctx.request_repaint();
    }

    fn apply_look(&mut self) {
        self.prefs.desktop.look.apply(self.prefs.theme);
        self.ctx.request_repaint();
    }

    pub(super) fn appearance_settings(&mut self, ui: &mut Ui) {
        let before = self.prefs.desktop.look.clone();
        section(ui, "Fonts", |ui| self.font_settings(ui));
        section(ui, "Colors", |ui| self.color_settings(ui));
        section(ui, "Shape and motion", |ui| {
            let look = &mut self.prefs.desktop.look;
            slider(ui, "Corner roundness", "0 is square, 1 is the default", &mut look.roundness, (0., 2.), 0.1);
            slider(ui, "Animation length", "0 turns animations off", &mut look.motion, (0., 2.), 0.1);
        });
        section(ui, "Mascots", |ui| {
            let crew = &mut self.prefs.desktop.look.mascots;
            app_settings::switch(ui, "Otters on the composer", "They run, jump and react to your agents", &mut crew.on);
            if crew.on {
                slider(ui, "How many", "Narrow windows show fewer", &mut crew.count, (1., 6.), 1.);
                app_settings::switch(
                    ui,
                    "Dress for winter",
                    "Warm clothes and snowball fights from December to February and in the winter themes",
                    &mut crew.season,
                );
                ui.add_space(6.);
                mascot::wardrobe(ui, crew);
            }
        });
        section(ui, "Background", |ui| self.background_settings(ui));
        section(ui, "Home", |ui| self.home_settings(ui));
        self.theme_settings(ui);
        section(ui, "Your look", |ui| self.look_file(ui));
        let look = &self.prefs.desktop.look;
        if *look != before {
            let fonts = look.ui_font != before.ui_font || look.code_font != before.code_font;
            let code = look.code_text != before.code_text;
            self.apply_look();
            if fonts {
                self.apply_fonts();
                let code = self.prefs.desktop.look.code_font.as_ref();
                self.ide.sync_font(code.map(|f| f.family.as_str()));
            } else if code {
                self.forget_layout();
            }
            if before.colors != self.prefs.desktop.look.colors {
                self.ide.sync_theme(self.prefs.theme);
            }
            self.save_prefs();
        }
    }

    fn font_settings(&mut self, ui: &mut Ui) {
        let page = &mut self.desktop.appearance;
        if page.fonts.is_empty() && page.loading.is_none() {
            let slot: Shared<Vec<FontChoice>> = Default::default();
            page.loading = Some(slot.clone());
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                *slot.lock().unwrap() = Some(installed_fonts());
                ctx.request_repaint();
            });
        }
        let ready = page.loading.as_ref().and_then(|slot| slot.lock().unwrap().take());
        if let Some(fonts) = ready {
            page.fonts = fonts;
        }
        let look = &mut self.prefs.desktop.look;
        for (title, about, default, mono, choice) in [
            ("Interface font", "Menus, messages and titles", "Inter", false, &mut look.ui_font),
            ("Code font", guest::word("Code, diffs, the editor and Devin IDE", "Code, diffs and the editor"), "IBM Plex Mono", true, &mut look.code_font),
        ] {
            let slot = settings_row(ui, title, about, 230.);
            let label = choice.as_ref().map_or(default, |f| f.family.as_str());
            let button = settings_ui::select(ui, slot, title, None, label);
            if button.clicked() {
                page.query.clear();
            }
            let mut picked = None;
            motion::menu_stay_open(&button, 280., |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                search_field(ui, r, &mut page.query, "Search fonts");
                ui.add_space(4.);
                let query = page.query.trim().to_lowercase();
                ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                    if ui.selectable_label(choice.is_none(), format!("{default} (default)")).clicked() {
                        picked = Some(None);
                        ui.close();
                    }
                    if page.fonts.is_empty() {
                        ui.label("Loading fonts");
                    }
                    // Fixed-width fonts are what code needs, so only those are offered for it.
                    let list = page.fonts.iter().filter(|f| {
                        (!mono || f.mono) && f.family.to_lowercase().contains(&query)
                    });
                    for font in list {
                        let current = choice.as_ref().is_some_and(|c| c.family == font.family);
                        if ui.selectable_label(current, &font.family).clicked() {
                            picked = Some(Some(font.clone()));
                            ui.close();
                        }
                    }
                });
            });
            if let Some(font) = picked {
                *choice = font;
            }
        }
        slider(ui, "Code size", "Code blocks in chat", &mut look.code_text, (10., 20.), 0.5);
        let p = &mut self.prefs.desktop;
        let mut changed = false;
        if slider(ui, "Chat text size", "Messages in the conversation", &mut p.chat_text, (12., 18.), 1.) {
            chat_markdown::set_text_size(p.chat_text);
            changed = true;
        }
        changed |= slider(ui, "Editor text size", "The built-in editor", &mut p.editor_size, (10., 24.), 1.);
        if slider(ui, "Interface scale", "Everything at once", &mut p.zoom, (0.8, 1.65), 0.05) {
            ui.ctx().set_zoom_factor(p.zoom);
            changed = true;
        }
        if changed {
            self.save_prefs();
            self.forget_layout();
        }
        ui.add_space(8.);
        Frame::new()
            .fill(theme::tint(8))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("The quick brown fox jumps over the lazy dog 0123456789").size(chat_markdown::text_size()));
                ui.label(RichText::new("fn main() { let x = 0O1lI != \"=>\"; }").monospace().size(code_text()));
            });
    }

    fn color_settings(&mut self, ui: &mut Ui) {
        const ACCENTS: [[u8; 3]; 9] = [
            [88, 150, 255],
            [124, 108, 255],
            [196, 92, 240],
            [240, 92, 150],
            [240, 90, 80],
            [245, 150, 60],
            [230, 190, 70],
            [70, 190, 120],
            [60, 190, 200],
        ];
        let id = self.prefs.theme;
        let name = theme::PALETTES[id.index()].name;
        let mut set = self.prefs.desktop.look.colors(id);
        let p = *theme::current();
        ui.label(
            RichText::new(format!("These change the {name} theme. Each theme keeps its own."))
                .size(12.5)
                .color(theme::sub()),
        );
        ui.add_space(6.);
        ui.horizontal(|ui| {
            for accent in ACCENTS {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.), Sense::click());
                let grow = 10. + 1.5 * motion::hover(ui.ctx(), &resp);
                ui.painter().circle_filled(r.center(), grow, color(accent));
                if set.accent == Some(accent) {
                    ui.painter().circle_stroke(r.center(), 13., Stroke::new(2., theme::fg()));
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    set.accent = Some(accent);
                }
            }
        });
        let page = &mut self.desktop.appearance;
        for (i, (title, about, shown, value)) in [
            ("Accent", "Buttons, links and highlights", p.primary, &mut set.accent),
            ("Background", "Behind everything", p.bg, &mut set.background),
            ("Panels", "Cards, menus and the editor", p.surface, &mut set.panel),
            ("Text", "Titles and messages", p.fg, &mut set.text),
        ]
        .into_iter()
        .enumerate()
        {
            let slot = settings_row(ui, title, about, 190.);
            let swatch = rect(slot.min, 96., slot.height());
            let button = ui.place(swatch, Button::new(format!("     {}", theme::hex(shown))));
            ui.painter().circle_filled(swatch.left_center() + vec2(16., 0.), 6., shown);
            if button.clicked() {
                page.hex[i] = theme::hex(shown);
            }
            motion::menu_stay_open(&button, 250., |ui| {
                if let Some(c) = color_plane(ui, &mut page.hue, shown) {
                    *value = Some([c.r(), c.g(), c.b()]);
                    page.hex[i] = theme::hex(c);
                }
                ui.add_space(6.);
                let field = TextEdit::singleline(&mut page.hex[i])
                    .id(Id::unique(("color_hex", i)))
                    .hint_text("#5896FF")
                    .desired_width(f32::INFINITY);
                if ui.add(field).changed()
                    && let Some(c) = parse_hex(&page.hex[i])
                {
                    *value = Some(c);
                }
            });
            let reset = rect(slot.min + vec2(104., 0.), 86., slot.height());
            if value.is_some() && ui.place(reset, Button::new("Reset")).clicked() {
                *value = None;
            }
        }
        let colors = &mut self.prefs.desktop.look.colors;
        if set == Colors::default() {
            colors.remove(name);
        } else {
            colors.insert(name.into(), set);
        }
    }

    fn background_settings(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let p = &mut self.prefs.desktop;
        let own = p.look.wallpaper.clone();
        let detail = own.as_ref().and_then(|path| path.file_name()).map_or(
            "PNG, JPEG or WebP from this computer".into(),
            |name| name.to_string_lossy().into_owned(),
        );
        let slot = settings_row(ui, "Your own picture", &detail, 190.);
        let choose = rect(slot.min, 96., slot.height());
        if ui.place(choose, Button::new("Choose")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
        {
            p.look.wallpaper = Some(path);
        }
        let remove = rect(slot.min + vec2(104., 0.), 86., slot.height());
        if own.is_some() && ui.place(remove, Button::new("Remove")).clicked() {
            p.look.wallpaper = None;
        }
        if own.is_some() {
            slider(ui, "Picture dimming", "Makes text on top easier to read", &mut p.look.wallpaper_cover, (0., 0.95), 0.05);
        } else {
            let mut horizon = theme::classic_horizon();
            if app_settings::switch(ui, "Horizon", "The curved light over a dark sky", &mut horizon) {
                p.horizon = Some(horizon);
                theme::set_horizon(p.horizon);
                changed = true;
            }
            changed |= app_settings::switch(
                ui,
                "Moving background",
                "Uses a little more power",
                &mut p.animated_bg,
            );
            slider(ui, "Background speed", "1 is the default", &mut p.look.background_speed, (0.1, 4.), 0.1);
        }
        slider(ui, "Dimming behind chats", "0 shows the background fully", &mut p.look.chat_cover, (0., 1.), 0.05);
        if changed {
            self.save_prefs();
        }
    }

    fn home_settings(&mut self, ui: &mut Ui) {
        let look = &mut self.prefs.desktop.look;
        let order = look.order();
        let mut swap = None;
        for (i, block) in order.iter().enumerate() {
            let (title, about) = match block {
                HomeBlock::Activity => ("Activity", "Contributions over the last months"),
                HomeBlock::Prompt => ("Prompt", "Always shown"),
                HomeBlock::Bots => ("Your bots", "Quick links to your bots"),
                HomeBlock::Cards => ("Sessions and usage", "Recent sessions, pull requests, month and usage"),
            };
            let slot = settings_row(ui, title, about, 116.);
            for (n, (tip, up)) in [("Move up", true), ("Move down", false)].into_iter().enumerate() {
                let r = rect(slot.min + vec2(n as f32 * 32., 0.), 28., 28.);
                let possible = if up { i > 0 } else { i + 1 < order.len() };
                if !possible {
                    continue;
                }
                let resp = hit(ui, r, &format!("home_{n}_{title}")).on_hover_text(tip);
                let direction = if up { -Vec2::Y } else { Vec2::Y };
                art::chevron(ui.painter(), r.center(), direction, theme::fg2());
                if resp.clicked() {
                    swap = Some((i, if up { i - 1 } else { i + 1 }));
                }
            }
            if *block != HomeBlock::Prompt {
                let r = Rect::from_center_size(slot.right_center() - vec2(19., 0.), vec2(38., 21.));
                let mut toggle = child(ui, r, title);
                let shown = look.shows(*block);
                if model_picker::toggle_switch(&mut toggle, title, shown).clicked() {
                    if shown {
                        look.hidden.push(*block);
                    } else {
                        look.hidden.retain(|b| b != block);
                    }
                }
            }
        }
        if let Some((a, b)) = swap {
            look.home = order;
            look.home.swap(a, b);
        }
    }

    fn look_file(&mut self, ui: &mut Ui) {
        ui.label(
            RichText::new("Save this look to a file to share it or use it on another computer.")
                .size(12.5)
                .color(theme::sub()),
        );
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if ui.button("Export").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("revin-look.json")
                    .add_filter("Revin look", &["json"])
                    .save_file()
            {
                let p = &self.prefs.desktop;
                let out = Exported {
                    theme: self.prefs.theme,
                    look: p.look.clone(),
                    zoom: p.zoom,
                    chat_text: p.chat_text,
                    editor_size: p.editor_size,
                };
                let saved = serde_json::to_vec_pretty(&out)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| fs::write(path, bytes).map_err(|e| e.to_string()));
                self.notice = saved.map_or_else(|e| format!("Could not export: {e}"), |_| "Look exported".into());
            }
            if ui.button("Import").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Revin look", &["json"])
                    .pick_file()
            {
                let read = fs::read(path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| serde_json::from_slice::<Exported>(&b).map_err(|e| e.to_string()));
                match read {
                    Ok(new) => self.use_look(new),
                    Err(e) => self.notice = format!("Could not import this file: {e}"),
                }
            }
            if ui.button("Reset everything").clicked() {
                self.use_look(Exported {
                    theme: self.prefs.theme,
                    look: Look::default(),
                    zoom: 1.,
                    chat_text: 13.,
                    editor_size: 13.,
                });
            }
        });
    }

    fn use_look(&mut self, new: Exported) {
        let p = &mut self.prefs.desktop;
        p.look = new.look;
        p.zoom = new.zoom.clamp(0.8, 1.65);
        p.chat_text = new.chat_text.clamp(12., 18.);
        p.editor_size = new.editor_size.clamp(10., 24.);
        // Files from another computer can name fonts and pictures that are not here.
        for font in [&mut p.look.ui_font, &mut p.look.code_font] {
            if font.as_ref().is_some_and(|f| !f.regular.0.is_file()) {
                let family = font.take().map(|f| f.family);
                *font = self
                    .desktop
                    .appearance
                    .fonts
                    .iter()
                    .find(|f| Some(&f.family) == family.as_ref())
                    .cloned();
            }
        }
        if p.look.wallpaper.as_ref().is_some_and(|path| !path.is_file()) {
            p.look.wallpaper = None;
        }
        chat_markdown::set_text_size(p.chat_text);
        self.ctx.set_zoom_factor(p.zoom);
        self.set_theme(new.theme);
        self.apply_fonts();
        let code = self.prefs.desktop.look.code_font.as_ref();
        self.ide.sync_font(code.map(|f| f.family.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_blocks_follow_the_chosen_order() {
        let mut look = Look {
            home: vec![HomeBlock::Prompt, HomeBlock::Activity],
            ..Default::default()
        };
        look.hidden.push(HomeBlock::Prompt);
        assert!(look.shows(HomeBlock::Prompt));
        let top = look.stack(|b| if b == HomeBlock::Prompt { 200. } else { 100. });
        let at = [HomeBlock::Prompt, HomeBlock::Activity, HomeBlock::Bots, HomeBlock::Cards].map(top);
        assert_eq!(at, [0., 200., 300., 400.]);
    }

    #[test]
    fn colors_change_only_what_was_picked() {
        let base = theme::PALETTES[theme::ThemeId::DesktopDark.index()];
        let accent = customize(base, Colors { accent: Some([255, 230, 90]), ..Default::default() });
        assert_eq!((accent.bg, accent.fg, accent.surface), (base.bg, base.fg, base.surface));
        assert_eq!(accent.on_primary, Color32::from_gray(18));
        let light = customize(base, Colors { background: Some([250; 3]), ..Default::default() });
        assert!(light.light && luminance(light.fg) < 0.3 && luminance(light.sub) < 0.6);
        assert_eq!(parse_hex("#5896ff"), Some([88, 150, 255]));
        for bad in ["", "#fff", "zzzzzz", "ééé"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn older_settings_load_with_defaults() {
        let look: Look = serde_json::from_str("{}").unwrap();
        assert_eq!(look, Look::default());
    }

    #[test]
    fn installed_fonts_can_be_measured() {
        let fonts = installed_fonts();
        let Some(font) = fonts.iter().find(|f| f.mono) else { return };
        let look = Look {
            ui_font: Some(font.clone()),
            code_font: Some(font.clone()),
            ..Default::default()
        };
        let mut defs = font_definitions();
        look.add_fonts(&mut defs);
        assert_eq!(defs.families[&FontFamily::Proportional][0], "CustomUI");
        let ctx = Context::default();
        ctx.set_fonts(defs);
        let width = |s: &str| {
            let job = epaint::text::LayoutJob::simple(s.into(), FontId::proportional(14.), Color32::WHITE, 900.);
            ctx.fonts_mut(|f| f.layout_job(job)).size().x
        };
        assert!((width("iiii") - width("MMMM")).abs() < 0.5);
    }
}
