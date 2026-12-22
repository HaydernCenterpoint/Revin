//! The capability menu of cloud bots. Devin's server says which modes and models exist, what they
//! are called and which efforts they have, so the menu always matches the Devin app.
use super::*;
use serde_json::Value;
use snapicon::Icon;

#[derive(Clone, Debug, PartialEq)]
enum Attr {
    Switch(bool),
    Choice(String),
}

#[derive(Clone, Debug, Default)]
struct Mode {
    id: String,
    label: String,
    /// What turning a switch on means, for example its price.
    about_switch: String,
    attrs: Vec<(String, Attr)>,
}

impl Mode {
    fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    /// The same mode apart from `name`.
    fn differs_only_in(&self, other: &Self, name: &str) -> bool {
        let keys = self.attrs.iter().chain(&other.attrs).map(|(key, _)| key);
        keys.filter(|key| *key != name).all(|key| self.attr(key) == other.attr(key))
    }

    fn effort(&self) -> Option<&str> {
        self.attrs.iter().find_map(|(_, value)| match value {
            Attr::Choice(text) => Some(text.as_str()),
            Attr::Switch(_) => None,
        })
    }
}

#[derive(Clone, Debug, Default)]
struct Family {
    name: String,
    icon: String,
    about: String,
    default: String,
    modes: Vec<Mode>,
}

#[derive(Clone, Debug, Default)]
struct Section {
    name: String,
    families: Vec<Family>,
}

/// Everything the server offers.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    sections: Vec<Section>,
    /// Modes that cannot hold a conversation.
    not_for_chat: Vec<String>,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

impl Catalog {
    pub fn parse(v: &Value) -> Self {
        let barred: Vec<&str> = v["bot_unavailable_server_only_versions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut out = Self::default();
        for section in v["picker_copy"]["sections"].as_array().into_iter().flatten() {
            let mut families = Vec::new();
            for family in section["families"].as_array().into_iter().flatten() {
                // Bots cannot run on the free slots of a person.
                if family["id"] == "free-for-teams" {
                    continue;
                }
                let name = family["short_name"].as_str().or_else(|| family["name"].as_str());
                let name = name.unwrap_or_default().to_owned();
                let mut modes = Vec::new();
                for option in family["options"].as_array().into_iter().flatten() {
                    let id = text(&option["mode"]);
                    if id.is_empty() {
                        continue;
                    }
                    if option["version"].as_str().is_some_and(|version| barred.contains(&version)) {
                        out.not_for_chat.push(id.clone());
                    }
                    let attrs = option["attrs"].as_object().into_iter().flatten();
                    let attrs = attrs.filter_map(|(key, value)| {
                        let value = match value {
                            Value::Bool(on) => Attr::Switch(*on),
                            Value::String(choice) => Attr::Choice(choice.clone()),
                            _ => return None,
                        };
                        Some((key.clone(), value))
                    });
                    let mut mode = Mode {
                        id,
                        label: text(&option["trigger_label"]),
                        about_switch: text(&option["toggle_description"]),
                        attrs: attrs.collect(),
                    };
                    if mode.label.is_empty() {
                        mode.label = option["label"].as_str().unwrap_or(&name).to_owned();
                        if let Some(effort) = mode.effort() {
                            mode.label = format!("{} {effort}", mode.label);
                        }
                        let fast = mode.attrs.iter().find(|(_, value)| *value == Attr::Switch(true));
                        if let Some((switch, _)) = fast {
                            mode.label = format!("{} {}", mode.label, switch.trim_end_matches(" mode"));
                        }
                    }
                    modes.push(mode);
                }
                families.push(Family {
                    name,
                    icon: text(&family["icon"]),
                    about: text(&family["card_description"]),
                    default: text(&family["default_mode"]),
                    modes,
                });
            }
            let name = section["short_name"].as_str().or_else(|| section["name"].as_str());
            out.sections.push(Section { name: name.unwrap_or_default().to_owned(), families });
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    fn mode(&self, id: &str) -> Option<&Mode> {
        let families = self.sections.iter().flat_map(|section| &section.families);
        families.flat_map(|family| &family.modes).find(|mode| mode.id == id)
    }

    pub fn label(&self, id: &str) -> String {
        self.mode(id).map_or_else(|| cloud::format_devin_mode(id), |mode| mode.label.clone())
    }

    /// "Normal", or "Normal / Fusion" when the sessions it starts use something else.
    pub fn summary(&self, modes: &cloud::BotModes) -> String {
        let (chat, work) = (modes.orchestrator(), modes.sessions());
        if chat == work {
            self.label(chat)
        } else {
            format!("{} / {}", self.label(chat), self.label(work))
        }
    }
}

/// Which of the two settings of a bot a list changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// Talks with the user, plans and hands out work.
    Orchestrator,
    /// The sessions it starts.
    Sessions,
}

impl Role {
    fn title(self) -> &'static str {
        match self {
            Self::Orchestrator => "Chat",
            Self::Sessions => "Sessions it starts",
        }
    }
}

fn paint_icon(ui: &Ui, icon: &str, center: Pos2, ink: Color32) {
    match icon {
        "tier-1" | "tier-2" | "tier-3" => {
            let filled = icon.as_bytes()[5] - b'0';
            for i in 0..3_u8 {
                let tall = 4. + i as f32 * 3.5;
                let x = center.x - 6. + i as f32 * 4.6;
                let bar = Rect::from_min_max(pos2(x, center.y + 5.5 - tall), pos2(x + 3., center.y + 5.5));
                let color = if i < filled { ink } else { theme::tint(60) };
                ui.painter().rect_filled(bar, 1, color);
            }
        }
        "fusion" => snapicon::paint(ui.painter(), center, Icon::Link, 13., ink, 0.),
        "gift" => snapicon::paint(ui.painter(), center, Icon::Sparkles, 13., ink, 0.),
        brand => model_picker::paint_brand(ui, center, 14., brand),
    }
}

/// The families one role can use, and what is chosen. Returns the picked mode, with `None` inside
/// for the default.
fn list(
    ui: &mut Ui,
    catalog: &Catalog,
    modes: &cloud::BotModes,
    role: Role,
) -> Option<Option<String>> {
    let (current, default) = match role {
        Role::Orchestrator => (modes.orchestrator(), &modes.unset_orchestrator),
        Role::Sessions => (modes.sessions(), &modes.unset_devin_mode),
    };
    let usable = |mode: &&Mode| {
        role == Role::Sessions
            || !modes.unavailable_modes.contains(&mode.id) && !catalog.not_for_chat.contains(&mode.id)
    };
    let mut picked = None;
    let mut chosen = None;
    let mut first_section = true;
    for section in &catalog.sections {
        let families = section.families.iter().filter_map(|family| {
            let modes: Vec<&Mode> = family.modes.iter().filter(&usable).collect();
            (!modes.is_empty()).then_some((family, modes))
        });
        let families: Vec<_> = families.collect();
        if families.is_empty() {
            continue;
        }
        if !std::mem::take(&mut first_section) {
            heading(ui, &section.name);
        }
        for (family, modes) in families {
            let now = modes.iter().copied().find(|mode| mode.id == current);
            let first = modes.iter().copied().find(|mode| mode.id == family.default).unwrap_or(modes[0]);
            let note = if modes.iter().any(|mode| mode.id == *default) { "Default" } else { "" };
            if row(ui, family, note, now.is_some()) && now.is_none() {
                picked = Some(first.id.clone());
            }
            if let Some(now) = now {
                chosen = Some((family, modes, now));
            }
        }
    }
    // Below the list, so that rows never move while the user picks.
    if let Some((family, modes, now)) = chosen {
        picked = details(ui, family, &modes, now).or(picked);
    }
    // Following the default keeps a bot up to date when Devin changes it.
    picked.map(|mode| (mode != *default).then_some(mode))
}

/// A quiet name on the line between two sections.
fn heading(ui: &mut Ui, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    let y = r.center().y + 1.;
    let mut left = r.left() + 10.;
    if !name.is_empty() {
        let at = pos2(left, y);
        let shown = centered_label(ui, at, name, FontId::proportional(11.), theme::sub(), r.width() - 40.);
        left = shown.right() + 9.;
    }
    ui.painter()
        .hline(left..=r.right() - 10., y, Stroke::new(1., theme::border_subtle()));
}

fn row(ui: &mut Ui, family: &Family, note: &str, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    let fill = if selected { theme::tint(18) } else { motion::hover_fill(ui.ctx(), &resp, 12) };
    ui.painter().rect_filled(r, 7, fill);
    let y = r.center().y;
    paint_icon(ui, &family.icon, pos2(r.left() + 17., y), theme::fg2());
    let font = if selected { semi(13.) } else { FontId::proportional(13.) };
    centered_label(ui, pos2(r.left() + 34., y), &family.name, font, theme::fg(), r.width() - 112.);
    if selected {
        let at = pos2(r.right() - 15., y);
        snapicon::paint(ui.painter(), at, Icon::Check, 12., theme::primary(), 0.);
    }
    if !note.is_empty() {
        let at = pos2(r.right() - if selected { 29. } else { 10. }, y);
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, note, FontId::proportional(11.), theme::sub());
    }
    resp.on_hover_text(&family.about).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Equal cells with a thumb behind the chosen one. Returns the cell that was clicked.
fn segments(ui: &mut Ui, id: &str, height: f32, count: usize, on: usize, draw: impl Fn(&Ui, usize, Rect)) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(r, 8, theme::tint(10));
    let width = (r.width() - 4.) / count as f32;
    let cell = |at: f32| rect(pos2(r.left() + 2. + width * at, r.top() + 2.), width, height - 4.);
    let slide = motion::slide(ui.ctx(), ui.scope_id().with((id, "thumb")), on as f32);
    let thumb = cell(slide);
    ui.painter().rect_filled(thumb, 6, if theme::is_light() { theme::bg() } else { theme::tint(26) });
    ui.painter()
        .rect_stroke(thumb, 6, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    let mut clicked = None;
    for i in 0..count {
        let resp = hit(ui, cell(i as f32), &format!("{id}{i}"));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && i != on {
            clicked = Some(i);
        }
        draw(ui, i, cell(i as f32));
    }
    clicked
}

/// What the chosen family is good for, with its effort and speed.
fn details(ui: &mut Ui, family: &Family, modes: &[&Mode], now: &Mode) -> Option<String> {
    let mut picked = None;
    ui.add_space(4.);
    let line = ui.available_rect_before_wrap();
    ui.painter()
        .hline(line.left()..=line.right(), line.top(), Stroke::new(1., theme::border_subtle()));
    Frame::new().inner_margin(Margin { left: 10, right: 10, top: 9, bottom: 4 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        for (name, value) in &now.attrs {
            let others: Vec<&Mode> =
                modes.iter().copied().filter(|mode| mode.differs_only_in(now, name)).collect();
            if others.len() < 2 {
                continue;
            }
            match value {
                Attr::Choice(_) => {
                    let on = others.iter().position(|mode| mode.id == now.id).unwrap_or(0);
                    let clicked = segments(ui, name, 26., others.len(), on, |ui, i, cell| {
                        let Some(Attr::Choice(choice)) = others[i].attr(name) else { return };
                        let choice = choice.replace("Extra high", "XHigh");
                        let ink = if i == on { theme::fg() } else { theme::sub() };
                        let font = FontId::proportional(11.5);
                        ui.painter().text(cell.center(), Align2::CENTER_CENTER, choice, font, ink);
                    });
                    if let Some(i) = clicked {
                        picked = Some(others[i].id.clone());
                    }
                    ui.add_space(6.);
                }
                Attr::Switch(on) => {
                    let Some(other) = others.iter().find(|mode| mode.id != now.id) else { continue };
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                    let label = name.trim_end_matches(" mode");
                    let font = FontId::proportional(12.5);
                    let shown = centered_label(ui, r.left_center(), label, font, theme::fg(), 120.);
                    let about = [&now.about_switch, &other.about_switch];
                    if let Some(about) = about.into_iter().find(|text| !text.is_empty()) {
                        let at = pos2(shown.right() + 7., r.center().y);
                        let font = FontId::proportional(11.);
                        centered_label(ui, at, about, font, theme::sub(), r.right() - at.x - 46.);
                    }
                    let place = Rect::from_center_size(r.right_center() - vec2(19., 0.), vec2(38., 21.));
                    let mut toggle = child(ui, place, name);
                    if model_picker::toggle_switch(&mut toggle, name, *on).clicked() {
                        picked = Some(other.id.clone());
                    }
                    ui.add_space(4.);
                }
            }
        }
        if !family.about.is_empty() {
            ui.add(Label::new(RichText::new(&family.about).size(11.5).color(theme::sub())).wrap());
        }
    });
    picked
}

/// A switch between both roles that shows what each one uses, and the list of the open role.
/// `Some` when the user picked something.
pub fn menu(
    ui: &mut Ui,
    catalog: &Catalog,
    modes: &cloud::BotModes,
    editable: bool,
) -> Option<(Role, Option<String>)> {
    if catalog.is_empty() {
        ui.label(RichText::new("Loading the modes from Devin…").size(12.5).color(theme::sub()));
        return None;
    }
    const ROLES: [Role; 2] = [Role::Orchestrator, Role::Sessions];
    let id = ui.scope_id().with("bot_role");
    let mut open = ui.data(|data| data.get_temp::<usize>(id).unwrap_or(0));
    ui.spacing_mut().item_spacing.y = 1.;
    let clicked = segments(ui, "role", 44., 2, open, |ui, i, cell| {
        let current = [modes.orchestrator(), modes.sessions()][i];
        let left = cell.left() + 10.;
        let room = cell.width() - 18.;
        let title = pos2(left, cell.center().y - 8.);
        centered_label(ui, title, ROLES[i].title(), FontId::proportional(11.), theme::sub(), room);
        let ink = if i == open { theme::fg() } else { theme::fg2() };
        let value = pos2(left, cell.center().y + 7.5);
        centered_label(ui, value, &catalog.label(current), semi(12.5), ink, room);
    });
    if let Some(i) = clicked {
        open = i;
        ui.data_mut(|data| data.insert_temp(id, i));
    }
    let role = ROLES[open];
    ui.add_space(5.);
    let mut picked = None;
    ui.push_id(role.title(), |ui| {
        ui.add_enabled_ui(editable, |ui| picked = list(ui, catalog, modes, role));
    });
    if !editable {
        let note = "Only people who can configure this bot can change these.";
        ui.add_space(4.);
        ui.add(Label::new(RichText::new(note).size(11.5).color(theme::sub())).wrap());
    }
    picked.filter(|_| editable).map(|mode| (role, mode))
}

impl App {
    /// Shows the choice at once, then saves it.
    pub(super) fn set_bot_mode(&mut self, bot: &cloud::Bot, role: Role, mode: Option<String>) {
        if let Some(modes) = self.bots_page.details.get_mut(&bot.id).and_then(|d| d.modes.as_mut()) {
            match role {
                Role::Orchestrator => modes.orchestrator_devin_mode.clone_from(&mode),
                Role::Sessions => modes.default_devin_mode = mode.clone().unwrap_or_default(),
            }
        }
        let (id, org) = (bot.id.clone(), bot.org_id.clone());
        self.bots_page.mutate(&self.ctx.clone(), bot.id.clone(), true, false, move || {
            match role {
                Role::Orchestrator => cloud::set_bot_orchestrator_mode(&id, &org, mode.as_deref()),
                Role::Sessions => cloud::set_bot_default_mode(&id, &org, mode.as_deref()),
            }
            .map(|()| String::new())
            .map_err(|error| format!("Could not change the mode: {error}"))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn catalog() -> Catalog {
        Catalog::parse(&json!({
            "bot_unavailable_server_only_versions": ["v-x"],
            "picker_copy": {"sections": [
                {"id": "capabilities", "families": [
                    {"id": "fusion", "name": "Fusion", "icon": "fusion", "options": [{"mode": "fusion", "attrs": {"Fast mode": false}}]},
                    {"id": "normal", "name": "Normal", "icon": "tier-2", "options": [
                        {"mode": "normal", "attrs": {"Fast mode": false}},
                        {"mode": "fast", "attrs": {"Fast mode": true}, "toggle_description": "2.5x faster"}]},
                    {"id": "free-for-teams", "name": "Free", "options": [{"mode": "free-for-teams"}]}]},
                {"id": "p", "name": "Research preview", "short_name": "Previews", "families": [
                    {"id": "s", "name": "SWE-2.1", "icon": "cognition", "default_mode": "s-medium", "options": [
                        {"mode": "s-low", "version": "v-x", "attrs": {"Reasoning effort": "Low", "Ultrafast": false}},
                        {"mode": "s-medium", "attrs": {"Reasoning effort": "Medium", "Ultrafast": false}},
                        {"mode": "s-fast-medium", "attrs": {"Reasoning effort": "Medium", "Ultrafast": true}}]}]}]}
        }))
    }

    #[test]
    fn the_menu_comes_from_the_server() {
        let catalog = catalog();
        assert_eq!(catalog.label("s-medium"), "SWE-2.1 Medium");
        assert_eq!(catalog.label("s-fast-medium"), "SWE-2.1 Medium Ultrafast");
        assert_eq!(catalog.label("fast"), "Normal Fast");
        assert!(catalog.mode("free-for-teams").is_none());
        assert_eq!(catalog.not_for_chat, ["s-low"]);
        let medium = catalog.mode("s-medium").unwrap();
        let fast = catalog.mode("s-fast-medium").unwrap();
        assert!(medium.differs_only_in(fast, "Ultrafast"));
        assert!(!catalog.mode("s-low").unwrap().differs_only_in(fast, "Ultrafast"));
    }

    #[test]
    fn the_pill_shows_both_roles_when_they_differ() {
        let catalog = catalog();
        let mut modes = cloud::parse_bot_modes(
            Some(&json!({"default_devin_mode": null, "unset_devin_mode": "fusion"})),
            Some(&json!({"orchestrator_devin_mode": null, "unset_devin_mode": "normal", "unavailable_devin_modes": ["lite"]})),
        );
        assert_eq!(catalog.summary(&modes), "Normal / Fusion");
        assert_eq!(modes.unavailable_modes, ["lite"]);
        modes.default_devin_mode = "normal".into();
        assert_eq!(catalog.summary(&modes), "Normal");
        modes.orchestrator_devin_mode = Some("fast".into());
        assert_eq!(catalog.summary(&modes), "Normal Fast / Normal");
    }

    /// Draws the menu into an SVG file. Set MODES_JSON to a saved answer of Devin's server.
    #[test]
    #[ignore = "writes preview images"]
    fn menu_preview() {
        let answer = std::env::var("MODES_JSON").ok().and_then(|path| fs::read_to_string(path).ok());
        let catalog = answer.map_or_else(catalog, |text| Catalog::parse(&serde_json::from_str(&text).unwrap()));
        let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
        let mut page = String::new();
        let themes = [theme::ThemeId::DesktopDark, theme::ThemeId::DesktopLight, theme::ThemeId::WinterNight];
        for (i, id) in themes.into_iter().enumerate() {
            theme::set(id);
            for (j, (chat, work, open)) in
                [("normal", "opus-5-6", 0_usize), ("normal", "swe21-high", 1)].into_iter().enumerate()
            {
                let modes = cloud::BotModes {
                    orchestrator_devin_mode: Some(chat.into()),
                    default_devin_mode: work.into(),
                    unset_orchestrator: "normal".into(),
                    unset_devin_mode: "fusion".into(),
                    unavailable_modes: vec!["lite".into()],
                };
                let ctx = Context::default();
                ctx.set_fonts(crate::font_definitions());
                let size = rect(Pos2::ZERO, 300., 520.);
                let mut shapes = Vec::new();
                for k in 0..6 {
                    let input = RawInput { time: Some(k as f64), screen_rect: Some(size), ..Default::default() };
                    let mut scene = ctx.run_ui(input, |ui| {
                        let mut ui = child(ui, size.shrink(8.), "menu");
                        let id = ui.scope_id().with("bot_role");
                        ui.data_mut(|data| data.insert_temp(id, open));
                        menu(&mut ui, &catalog, &modes, true);
                    });
                    scene.textures_delta.clear();
                    shapes = std::mem::take(&mut scene.shapes);
                }
                let fill = chat::turns::hex(theme::surface());
                page += &format!("<g transform='translate({} 0)'><rect width='300' height='520' fill='{fill}'/>", (i * 2 + j) * 310);
                shapes.iter().for_each(|clipped| chat::turns::svg(&clipped.shape, &mut page));
                page += "</g>";
            }
        }
        let page = format!("<svg xmlns='http://www.w3.org/2000/svg' width='1860' height='520'>{page}</svg>");
        fs::write(folder.join("menu.svg"), page).unwrap();
    }

    #[test]
    #[ignore = "asks Devin's server"]
    fn live_modes() {
        let catalog = cloud::fetch_bot_modes("").unwrap();
        assert_eq!(catalog.label("fusion"), "Fusion");
        assert!(catalog.sections.len() >= 2);
    }
}
