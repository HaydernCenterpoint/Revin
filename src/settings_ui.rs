//! The parts every Settings page is made of, and the logos of other programs and languages.
use super::*;
use account::SettingsTab;
use snapicon::Icon;

/// One color program logos (Simple Icons, CC0), with the color of each brand.
macro_rules! apps {
    ($($name:literal $color:literal),* $(,)?) => {
        &[$(($name, $color, include_str!(concat!("../assets/apps/", $name, ".svg")))),*]
    };
}
const APPS: &[(&str, u32, &str)] = apps![
    "github" 0x181717, "discord" 0x5865F2, "modelcontextprotocol" 0x000000, "telegram" 0x26A5E4, "slack" 0x4A154B,
    "linear" 0x5E6AD2, "notion" 0x000000, "figma" 0xF24E1E, "sentry" 0x362D59, "stripe" 0x635BFF, "supabase" 0x3FCF8E,
    "docker" 0x2496ED, "postgresql" 0x4169E1, "blender" 0xE87D0D, "obsidian" 0x7C3AED, "jira" 0x0052CC,
    "gitlab" 0xFC6D26, "cloudflare" 0xF38020, "googledrive" 0x4285F4, "gmail" 0xEA4335, "googlecalendar" 0x4285F4,
    "googlechat" 0x34A853, "bitbucket" 0x0052CC, "perforce" 0x404040, "spotify" 0x1ED760, "unity" 0xFFFFFF,
    "unrealengine" 0x0E1128, "airtable" 0x18BFFF, "asana" 0xF06A6A, "trello" 0x0052CC, "mongodb" 0x47A248,
    "redis" 0xFF4438, "android" 0x3DDC84, "apple" 0x000000,
];

macro_rules! flags {
    ($($language:literal $file:literal),* $(,)?) => {
        &[$(($language, include_str!(concat!("../assets/apps/flags/", $file, ".svg")))),*]
    };
}
const FLAGS: &[(&str, &str)] = flags![
    "Vietnamese" "vn", "English" "gb", "Chinese" "cn", "Japanese" "jp", "Korean" "kr", "Spanish" "es", "French" "fr",
    "German" "de", "Portuguese" "pt", "Russian" "ru", "Indonesian" "id", "Thai" "th", "Hindi" "in", "Arabic" "sa",
];

/// Programs without a free logo, as two letters in their own color.
const LETTERS: &[(&str, &str, u32)] = &[
    ("after effects", "Ae", 0x9999FF), ("premiere", "Pr", 0x9999FF), ("photoshop", "Ps", 0x31A8FF),
    ("illustrator", "Ai", 0xFF9A00), ("powerpoint", "P", 0xD24726), ("excel", "X", 0x21A366), ("word", "W", 0x2B7CD3),
    ("teams", "T", 0x6264A7), ("gerrit", "G", 0x5C9E31), ("tripo", "Tr", 0xF5C518),
];

fn picture(ui: &Ui, center: Pos2, side: f32, name: &str, svg: &str) {
    let ctx = ui.ctx();
    let scale = ctx.pixels_per_point();
    let pixels = (side * scale).round().clamp(8., 128.) as u32;
    let id = Id::unique(("app_logo", name, pixels, theme::is_light()));
    let known = ctx.data(|data| data.get_temp::<TextureHandle>(id));
    let Some(texture) = known.or_else(|| {
        let image = fileicon::raster(svg, pixels)?;
        let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        Some(texture)
    }) else {
        return;
    };
    let side = pixels as f32 / scale;
    let corner = center - Vec2::splat(side * 0.5);
    let corner = pos2((corner.x * scale).round() / scale, (corner.y * scale).round() / scale);
    ui.painter().image(texture.id(), rect(corner, side, side), Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
}

fn color(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// A brand color that stays visible: near black and near white follow the text.
fn brand_ink(hex: u32) -> Color32 {
    let ink = color(hex);
    let light = (u32::from(ink.r()) * 3 + u32::from(ink.g()) * 6 + u32::from(ink.b())) / 10;
    match theme::is_light() {
        true if light > 215 => theme::fg(),
        false if light < 45 => theme::fg(),
        // Dark brand colors keep their hue but get lighter.
        false if light < 90 => ink.lerp_to_gamma(Color32::WHITE, 0.4),
        _ => ink,
    }
}

fn plain(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect()
}

fn app(name: &str) -> Option<&'static (&'static str, u32, &'static str)> {
    let words = plain(name);
    let joined: String = words.split_whitespace().collect();
    let short = [("mcp", "modelcontextprotocol"), ("postgres", "postgresql"), ("unreal", "unrealengine"), ("google productivity", "gmail")];
    let wanted = short.iter().find(|(word, _)| *word == words.trim() || words.split_whitespace().any(|w| w == *word)).map(|(_, app)| *app);
    APPS.iter().find(|(app, ..)| Some(*app) == wanted || joined == *app || words.split_whitespace().any(|word| word == *app || (app.len() > 5 && word.ends_with(app))))
}

/// Paints the logo of a program, company, agent or language. Returns whether there is one.
pub fn paint_logo(ui: &Ui, center: Pos2, side: f32, name: &str) -> bool {
    if let Some((_, svg)) = FLAGS.iter().find(|(language, _)| *language == name) {
        picture(ui, center, side, name, svg);
        return true;
    }
    if let Some((app, hex, svg)) = app(name) {
        // The files are black.
        let [r, g, b, _] = brand_ink(*hex).to_array();
        let svg = svg.replacen("<svg ", &format!("<svg fill=\"#{r:02x}{g:02x}{b:02x}\" "), 1);
        picture(ui, center, side, app, &svg);
        return true;
    }
    if name.to_lowercase().contains("revin") || plain(name).trim() == "aicore" {
        art::revin_logo_sized(ui.painter(), center, side, theme::fg());
        return true;
    }
    model_picker::paint_known_brand(ui, center, side, name)
}

/// Never leaves the place empty: a program without a logo gets letters in a color of its own.
pub fn paint_app(ui: &Ui, center: Pos2, side: f32, name: &str) {
    if paint_logo(ui, center, side, name) || fileicon::paint_program(ui, center, side, name) {
        return;
    }
    let words = plain(name);
    let (letters, ink) = match LETTERS.iter().find(|(app, ..)| words.contains(app)) {
        Some((_, letters, hex)) => ((*letters).to_owned(), brand_ink(*hex)),
        None => {
            let first = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?');
            (first.to_uppercase().to_string(), board::project_color(name))
        }
    };
    let r = Rect::from_center_size(center, Vec2::splat(side));
    ui.painter().rect_filled(r, side * 0.26, ink.gamma_multiply(0.24));
    ui.painter().text(center, Align2::CENTER_CENTER, letters, semi(side * 0.56), ink);
}

const BLUE: u32 = 0x5B8CFF;
const VIOLET: u32 = 0x9D71F1;
const GREEN: u32 = 0x3FB97A;
const ORANGE: u32 = 0xE8925A;
const PINK: u32 = 0xE0679A;
const YELLOW: u32 = 0xDDA83A;
const TEAL: u32 = 0x3BB3C4;
const RED: u32 = 0xE5645C;
const GRAY: u32 = 0x8B93A5;

/// The mark of a row, by words in its title. The first fitting line counts.
const MARKS: &[(&str, Icon, u32)] = &[
    ("your own picture", Icon::Monitor, PINK), ("write this", Icon::Copy, GREEN), ("connect without", Icon::Link, YELLOW),
    ("run new sessions", Icon::Terminal, BLUE), ("longest answer", Icon::FileText, TEAL), ("background speed", Icon::Gauge, YELLOW),
    ("picture", Icon::User, BLUE), ("email", Icon::MessageCircle, TEAL), ("user id", Icon::ShieldCheck, GRAY),
    ("display name", Icon::User, BLUE), ("contrast", Icon::Eye, GRAY), ("error", Icon::Bug, RED),
    ("celebration", Icon::Sparkles, PINK), ("chat width", Icon::PanelLeft, TEAL), ("code font", Icon::Code, GREEN),
    ("interface font", Icon::Languages, BLUE), ("code size", Icon::Code, GREEN), ("text size", Icon::Languages, VIOLET),
    ("scale", Icon::Monitor, TEAL), ("accent", Icon::Sparkles, PINK), ("color", Icon::Sparkles, PINK),
    ("theme", Icon::Sparkles, VIOLET), ("roundness", Icon::SlashBox, ORANGE), ("animation", Icon::Zap, YELLOW),
    ("otter", Icon::Bot, ORANGE), ("how many", Icon::Users, ORANGE), ("new year", Icon::Sparkles, TEAL),
    ("your own picture", Icon::Monitor, PINK), ("horizon", Icon::Globe, BLUE), ("moving", Icon::Waveform, TEAL),
    ("speed", Icon::Gauge, YELLOW), ("dimming", Icon::Eye, GRAY), ("activity", Icon::Gauge, GREEN),
    ("prompt", Icon::Edit, BLUE), ("your bots", Icon::Bot, VIOLET), ("sessions and usage", Icon::Inbox, TEAL),
    ("application icon", Icon::Home, BLUE), ("editor", Icon::Code, GREEN), ("keep running", Icon::Refresh, GREEN),
    ("sound", Icon::Volume, PINK), ("notification", Icon::Bell, YELLOW), ("send messages", Icon::ArrowLeft, BLUE),
    ("while devin works", Icon::Inbox, ORANGE), ("pull request", Icon::GitPr, VIOLET), ("computer use", Icon::Monitor, TEAL),
    ("mouse", Icon::Monitor, ORANGE), ("links", Icon::Link, BLUE), ("sleep", Icon::Clock, VIOLET),
    ("reasoning", Icon::Sparkles, GRAY), ("translate", Icon::Languages, PINK), ("subagent", Icon::Users, ORANGE),
    ("ignored", Icon::FileText, GRAY), ("configuration file", Icon::FileText, BLUE), ("allow", Icon::ShieldCheck, GREEN),
    ("deny", Icon::ShieldOff, RED), ("ask", Icon::HelpCircle, YELLOW), ("remember", Icon::History, VIOLET),
    ("first line", Icon::Edit, BLUE), ("second line", Icon::Edit, VIOLET), ("time", Icon::Clock, TEAL),
    ("button link", Icon::Link, BLUE), ("button", Icon::ExternalLink, GREEN), ("phone", Icon::Phone, GREEN),
    ("connect without", Icon::Link, YELLOW), ("my sessions", Icon::MessageCircle, BLUE), ("usage", Icon::Gauge, GREEN),
    ("requests", Icon::ShieldCheck, YELLOW), ("automation", Icon::Repeat, TEAL), ("security", Icon::ShieldCheck, RED),
    ("university", Icon::BookOpen, VIOLET), ("version", Icon::Pin, GRAY), ("status", Icon::Gauge, GREEN),
    ("binary", Icon::Terminal, GRAY), ("folder", Icon::Folder, YELLOW), ("workspace", Icon::Folder, YELLOW),
    ("run new sessions", Icon::Terminal, BLUE), ("permission mode", Icon::ShieldCheck, YELLOW), ("mode", Icon::Sliders, TEAL),
    ("model", Icon::Sparkles, VIOLET), ("key", Icon::ShieldCheck, YELLOW), ("url", Icon::Globe, BLUE),
    ("update", Icon::Refresh, GREEN), ("filters", Icon::Sliders, GRAY), ("sign out", Icon::User, RED),
    ("switch account", Icon::Users, BLUE), ("name", Icon::User, BLUE), ("tools", Icon::Wrench, GRAY),
    ("background", Icon::Monitor, TEAL), ("panel", Icon::PanelLeft, GRAY), ("text", Icon::Languages, VIOLET),
    ("preference", Icon::User, BLUE), ("keyboard shortcut", Icon::SlashBox, GRAY), ("lab", Icon::Sparkles, PINK),
    ("plugin", Icon::Wrench, ORANGE), ("customize", Icon::Sliders, TEAL), ("support", Icon::HelpCircle, GREEN),
    ("connection", Icon::Link, TEAL), ("analytic", Icon::Gauge, GREEN), ("session", Icon::MessageCircle, BLUE),
    ("general", Icon::Settings, GRAY), ("plan", Icon::Zap, YELLOW), ("invoice", Icon::FileText, GREEN),
    ("schedule", Icon::Calendar, BLUE), ("review", Icon::GitPr, VIOLET), ("deepwiki", Icon::BookOpen, TEAL),
    ("desktop", Icon::Monitor, BLUE), ("bot", Icon::Bot, VIOLET), ("learning", Icon::BookOpen, GREEN),
    ("devin", Icon::Terminal, BLUE), ("knowledge", Icon::BookOpen, YELLOW), ("playbook", Icon::FileText, ORANGE),
    ("secret", Icon::ShieldCheck, RED), ("environment", Icon::Terminal, GREEN), ("snapshot", Icon::History, TEAL),
    ("blueprint", Icon::FileText, BLUE), ("membership", Icon::Users, TEAL), ("member", Icon::Users, TEAL),
    ("group", Icon::Users, VIOLET), ("api", Icon::Code, GREEN), ("audit", Icon::Eye, GRAY), ("role", Icon::ShieldCheck, BLUE),
    ("organization", Icon::Users, BLUE), ("identity", Icon::User, VIOLET), ("sso", Icon::ShieldCheck, VIOLET),
];

fn mark(title: &str) -> (Icon, u32) {
    // Whole words only: "asking" is not "ask", and "model" is not "mode".
    let words = format!(" {} ", plain(title).split_whitespace().collect::<Vec<_>>().join(" "));
    let has = |word: &str| words.contains(&format!(" {word} ")) || words.contains(&format!(" {word}s "));
    MARKS.iter().find(|(word, ..)| has(word)).map_or((Icon::Sliders, GRAY), |(_, icon, hex)| (*icon, *hex))
}

/// Titles that name a program show its logo.
fn has_logo(title: &str) -> bool {
    const NAMED: [&str; 12] = [
        "GitHub", "ChatGPT", "Discord", "Claude Code", "Codex", "Devin agent", "Devin Cloud", "Devin CLI", "Devin desktop app",
        "MCP servers", "Anthropic", "OpenAI",
    ];
    NAMED.iter().any(|name| title.starts_with(name)) || title.starts_with("Show Revin on Discord")
}

fn tile(ui: &Ui, r: Rect, title: &str) {
    let radius = r.height() * 0.28;
    if has_logo(title) {
        ui.painter().rect_filled(r, radius, theme::tint(14));
        let name = if title.contains("Discord") { "discord" } else { title };
        paint_app(ui, r.center(), r.height() * 0.58, name);
        return;
    }
    let (icon, _) = mark(title);
    snapicon::paint(ui.painter(), r.center(), icon, r.height() * 0.54, theme::fg2(), 0.);
}

/// Only the icon of a mark, for small tiles.
pub fn small_mark(ui: &Ui, center: Pos2, title: &str) {
    let (icon, hex) = mark(title);
    snapicon::paint(ui.painter(), center, icon, 15., color(hex), 0.);
}

const TILE: f32 = 32.;

fn rows_id() -> Id {
    Id::unique("settings_rows")
}

/// A row with its mark, title and description. Returns the place for its control at the right.
pub fn row(ui: &mut Ui, title: &str, about: &str, width: f32) -> Rect {
    let full = ui.available_width();
    let marked = full >= 380.;
    let left = if marked { TILE + 14. } else { 0. };
    let room = (full - left - width - 16.).max(40.);
    let p = ui.painter().clone();
    let mut name = text::LayoutJob::simple(title.into(), FontId::proportional(14.), theme::fg(), room);
    name.wrap.max_rows = 1;
    let name = p.layout_job(name);
    let mut hint = text::LayoutJob::simple(about.into(), FontId::proportional(12.5), theme::fg2(), room);
    hint.wrap.max_rows = 3;
    let hint = p.layout_job(hint);
    let gap = if about.is_empty() { 0. } else { 3. + hint.size().y };
    let text_h = name.size().y + gap;
    let (r, _) = ui.allocate_exact_size(vec2(full, (text_h + 22.).max(56.)), Sense::hover());
    // Lines between rows, not above the first one.
    let index = ui.data_mut(|data| {
        let index = data.get_temp::<usize>(rows_id()).unwrap_or(0);
        data.insert_temp(rows_id(), index + 1);
        index
    });
    if index > 0 {
        p.hline((r.left() + left)..=r.right(), r.top(), Stroke::new(1., theme::border_subtle()));
    }
    if marked {
        tile(ui, Rect::from_center_size(pos2(r.left() + TILE * 0.5, r.center().y), Vec2::splat(TILE)), title);
    }
    let top = pos2(r.left() + left, r.center().y - text_h * 0.5);
    let under = top + vec2(0., name.size().y + 3.);
    p.galley(top, name, theme::fg());
    if !about.is_empty() {
        p.galley(under, hint, theme::fg2());
    }
    rect(r.right_center() - vec2(width, 15.), width, 30.)
}

/// A row that only tells something. A click copies it.
pub fn fact(ui: &mut Ui, title: &str, value: &str, dot: Option<Color32>) {
    let width = (ui.available_width() * 0.56).max(80.);
    let slot = row(ui, title, "", width);
    let font = FontId::proportional(13.);
    let shown = text_width(ui, value, font.clone()).min(slot.width() - 16.);
    let r = Rect::from_min_max(pos2(slot.right() - shown - 16., slot.top()), slot.max);
    let resp = hit(ui, r, &format!("fact_{title}")).on_hover_text(format!("{value}\nClick to copy"));
    centered_label(ui, pos2(r.left() + 8., r.center().y), value, font, theme::fg(), shown + 2.);
    if let Some(ink) = dot {
        ui.painter().circle_filled(pos2(r.left() - 4., r.center().y), 3.5, ink);
    }
    if resp.clicked() {
        ui.ctx().copy_text(value.to_owned());
    }
}

/// The current choice with its logo, and a menu below it.
pub fn select(ui: &mut Ui, r: Rect, salt: &str, logo: Option<&str>, label: &str) -> Response {
    let resp = ui.interact(r, ui.scope_id().with(("select", salt)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{salt}: {label}")));
    let p = ui.painter();
    p.rect_filled(r, 9, theme::tint(12));
    p.rect_filled(r, 9, motion::hover_fill(ui.ctx(), &resp, 12));
    p.rect_stroke(r, 9, Stroke::new(1., theme::border()), StrokeKind::Inside);
    focus_outline(p, r, 9, &resp);
    let mut left = r.left() + 12.;
    if let Some(logo) = logo {
        paint_app(ui, pos2(left + 7., r.center().y), 16., logo);
        left += 24.;
    }
    centered_label(ui, pos2(left, r.center().y), label, FontId::proportional(13.), theme::fg(), r.right() - left - 28.);
    art::chevron(ui.painter(), pos2(r.right() - 15., r.center().y), Vec2::Y, theme::sub());
    resp
}

/// One line of a menu with a logo and a check.
pub fn menu_row(ui: &mut Ui, logo: Option<&str>, label: &str, on: bool) -> bool {
    let (r, resp) = hover_row(ui, 32.);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let mut left = r.left() + 10.;
    if let Some(logo) = logo {
        paint_app(ui, pos2(left + 8., r.center().y), 17., logo);
        left += 28.;
    }
    centered_label(ui, pos2(left, r.center().y), label, FontId::proportional(13.), theme::fg(), r.right() - left - 28.);
    if on {
        art::icon_resp(ui, pos2(r.right() - 15., r.center().y), Icon::Check, 13., theme::primary(), &resp);
    }
    let clicked = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Parts of a long page, and the sections each one shows.
type Parts = &'static [(&'static str, &'static [&'static str])];

pub fn parts(tab: SettingsTab) -> Parts {
    match tab {
        SettingsTab::Desktop if guest::on() => &[
            ("General", &["General", "Tray", "Notifications", "Layout"]),
            ("Chat", &["Chat"]),
            ("Agents", &["Agents", "Instructions for new aicore connections"]),
        ],
        SettingsTab::Harness if guest::on() => &[
            ("Your own model", &["aicore · your own model"]),
            ("Workspace", &["Workspace"]),
            ("Task sheet", &["Task sheet"]),
        ],
        SettingsTab::Appearance => &[
            ("Theme", &["Theme", "Colors"]),
            ("Text", &["Fonts"]),
            ("Background", &["Background", "Shape and motion"]),
            ("Otters", &["Mascots"]),
            ("Home", &["Home"]),
            ("Share", &["Your look"]),
        ],
        SettingsTab::Desktop => &[
            ("General", &["General", "Tray", "Notifications", "Layout"]),
            ("Chat", &["Chat"]),
            ("Agents", &["Agents", "Instructions for new aicore connections"]),
            ("Permissions", &["Devin Local"]),
            ("Extensions", &["Extensions"]),
        ],
        SettingsTab::Harness => &[
            ("Defaults", &["Defaults for new sessions", "Workspace"]),
            ("Devin agent", &["Devin agent", "Tools"]),
            ("Your own model", &["aicore · your own model"]),
            ("Task sheet", &["Task sheet"]),
        ],
        _ => &[],
    }
}

/// Opens a page at one of its parts the next time it is shown.
pub fn open_part(ctx: &Context, tab: SettingsTab, name: &str) {
    let at = parts(tab).iter().position(|(part, _)| *part == name).unwrap_or(0);
    ctx.data_mut(|data| data.insert_temp(Id::unique(("settings_part", tab)), at));
}

fn shown_id() -> Id {
    Id::unique("settings_shown")
}

/// Which part of a page is open.
pub fn part(ui: &Ui, tab: SettingsTab) -> usize {
    let open = ui.data(|data| data.get_temp::<usize>(Id::unique(("settings_part", tab)))).unwrap_or(0);
    open.min(parts(tab).len().saturating_sub(1))
}

/// Tells `section` what to draw until the next page.
pub fn show_part(ui: &Ui, tab: SettingsTab) {
    let sections = parts(tab).get(part(ui, tab)).map(|(_, sections)| *sections).unwrap_or(&[]);
    ui.data_mut(|data| data.insert_temp(shown_id(), sections));
}

pub fn show_all(ui: &Ui) {
    let all: &'static [&'static str] = &[];
    ui.data_mut(|data| data.insert_temp(shown_id(), all));
}

/// The parts as tabs below the page title.
pub fn part_tabs(ui: &mut Ui, bar: Rect, tab: SettingsTab) {
    let open = part(ui, tab);
    let mut x = bar.left();
    let names = parts(tab);
    let full: f32 = names.iter().map(|(name, _)| text_width(ui, name, semi(12.5)) + 30.).sum();
    let squeeze = (bar.width() / full).min(1.);
    for (i, (name, _)) in names.iter().enumerate() {
        let width = (text_width(ui, name, semi(12.5)) + 24.) * squeeze;
        let r = rect(pos2(x, bar.top()), width, 30.);
        let resp = ui.interact(r, ui.scope_id().with(("settings_part", *name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, *name));
        let on = i == open;
        let fill = if on { theme::primary().gamma_multiply(0.2) } else { motion::hover_fill(ui.ctx(), &resp, 12) };
        ui.painter().rect_filled(r, 15, fill);
        focus_outline(ui.painter(), r, 15, &resp);
        let (font, ink) = if on { (semi(12.5), theme::fg()) } else { (FontId::proportional(12.5), theme::fg2()) };
        paint_label(ui, r.center(), name, font, ink, width - 8., Align2::CENTER_CENTER);
        if resp.clicked() {
            ui.data_mut(|data| data.insert_temp(Id::unique(("settings_part", tab)), i));
        }
        x += width + 6. * squeeze;
    }
}

/// A titled card. Its rows bring their own space. Nothing happens for a section of another part.
pub fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let shown = ui.data(|data| data.get_temp::<&'static [&'static str]>(shown_id())).unwrap_or(&[]);
    if !shown.is_empty() && !shown.contains(&title) {
        return;
    }
    ui.data_mut(|data| data.insert_temp(rows_id(), 0_usize));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    centered_label(ui, r.left_center() + vec2(2., 0.), title, semi(13.), theme::fg2(), r.width());
    ui.add_space(4.);
    let line = if theme::is_light() { theme::border() } else { theme::border_subtle() };
    Frame::new()
        .fill(theme::desktop_card())
        .stroke(Stroke::new(1., line))
        .corner_radius(14)
        .inner_margin(Margin::symmetric(18, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            add(ui);
        });
    ui.add_space(22.);
}

/// What a page is about, below its title.
pub fn tagline(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Account => "Who you are, how Revin looks at a glance, and your sign-in",
        SettingsTab::Appearance => "Colors, text, background and the otters",
        SettingsTab::Shortcuts => "Click a shortcut to change it. Changes stay on this computer",
        SettingsTab::Analytics => "Tokens, activity and usage",
        SettingsTab::Desktop => "How Revin behaves, its agents and what they may do",
        SettingsTab::Memory => "One memory that all your agents share",
        SettingsTab::Discord => "What your friends see while you work",
        SettingsTab::Phone => "Reach Revin from the Devin app on your phone",
        SettingsTab::Connections => "Accounts and tools that Revin works with",
        SettingsTab::Notifications => "What may interrupt you, and how",
        SettingsTab::Directory => "Pages of Devin Cloud. They open in Devin",
        SettingsTab::Bots => "Agents with their own job and memory, on your own model",
        SettingsTab::Automations => "Sessions that start by themselves",
        SettingsTab::Organization => "Your team in Devin Cloud",
        SettingsTab::Harness => "What runs your sessions",
        SettingsTab::About => "Version, updates and credits",
    }
}

/// The mark of a page, in the menu and at its top.
pub fn page_mark(ui: &Ui, r: Rect, tab: SettingsTab, response: Option<&Response>) {
    let (icon, hex) = match tab {
        SettingsTab::Account => (Icon::User, BLUE),
        SettingsTab::Appearance => (Icon::Sparkles, PINK),
        SettingsTab::Shortcuts => (Icon::SlashBox, GRAY),
        SettingsTab::Analytics => (Icon::Gauge, GREEN),
        SettingsTab::Desktop => (Icon::Settings, GRAY),
        SettingsTab::Memory => (Icon::History, VIOLET),
        SettingsTab::Discord => (Icon::MessageCircle, 0x5865F2),
        SettingsTab::Phone => (Icon::Phone, GREEN),
        SettingsTab::Connections => (Icon::Link, TEAL),
        SettingsTab::Notifications => (Icon::Bell, YELLOW),
        SettingsTab::Directory => (Icon::Cloud, BLUE),
        SettingsTab::Bots => (Icon::Bot, VIOLET),
        SettingsTab::Automations => (Icon::Repeat, ORANGE),
        SettingsTab::Organization => (Icon::Users, TEAL),
        SettingsTab::Harness => (Icon::Terminal, ORANGE),
        SettingsTab::About => (Icon::HelpCircle, GRAY),
    };
    if let Some(resp) = response {
        art::icon_resp(ui, r.center(), icon, 16., theme::fg2(), resp);
        return;
    }
    let ink = if tab == SettingsTab::Discord { color(hex) } else { theme::primary().gamma_multiply(0.13) };
    ui.painter().rect_filled(r, r.height() * 0.28, ink);
    if tab == SettingsTab::Discord {
        let (_, _, svg) = APPS[1];
        let svg = svg.replacen("<svg ", "<svg fill=\"#fff\" ", 1);
        picture(ui, r.center(), r.height() * 0.6, "discord_white", &svg);
    } else {
        snapicon::paint(ui.painter(), r.center(), icon, r.height() * 0.5, theme::primary(), 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_logo_can_be_drawn() {
        for (name, _, svg) in APPS {
            assert!(fileicon::raster(svg, 24).is_some(), "{name}");
        }
        for (name, svg) in FLAGS {
            assert!(fileicon::raster(svg, 24).is_some(), "{name}");
        }
        for language in translate::LANGUAGES {
            assert!(FLAGS.iter().any(|(name, _)| *name == language), "{language}");
        }
    }

    #[test]
    fn programs_are_found_by_the_names_people_give_them() {
        let found = |name: &str| app(name).map(|(app, ..)| *app);
        assert_eq!(found("Google Chat"), Some("googlechat"));
        assert_eq!(found("github-mcp"), Some("github"));
        assert_eq!(found("GitHub"), Some("github"));
        assert_eq!(found("mifblender"), Some("blender"));
        assert_eq!(found("rea"), None);
        assert_eq!(mark("Second line").1, VIOLET);
        assert_ne!(mark("Model").1, mark("Mode").1);
        assert_eq!(mark("Connect without asking here").1, YELLOW);
    }
}
