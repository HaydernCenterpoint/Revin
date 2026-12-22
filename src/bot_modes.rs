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
            Self::Orchestrator => "Orchestrator",
            Self::Sessions => "Sessions",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Orchestrator => "Chats with you, plans and delegates",
            Self::Sessions => "Writes and tests code",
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

/// The modes of one role. Returns the picked mode, with `None` inside for the default.
fn list(
    ui: &mut Ui,
    catalog: &Catalog,
    modes: &cloud::BotModes,
    role: Role,
) -> Option<Option<String>> {
    let (stored, unset) = match role {
        Role::Orchestrator => (modes.orchestrator_devin_mode.as_deref(), &modes.unset_orchestrator),
        Role::Sessions => (Some(modes.default_devin_mode.as_str()), &modes.unset_devin_mode),
    };
    let stored = stored.filter(|mode| !mode.is_empty());
    let usable = |mode: &Mode| {
        role == Role::Sessions
            || !modes.unavailable_modes.contains(&mode.id) && !catalog.not_for_chat.contains(&mode.id)
    };
    let mut picked = None;
    let default = format!("Default ({})", catalog.label(unset));
    if row(ui, &default, None, stored.is_none(), |ui, center, ink| {
        snapicon::paint(ui.painter(), center, Icon::Refresh, 12., ink, 0.);
    }) {
        picked = Some(None);
    }
    for section in &catalog.sections {
        let families: Vec<_> = section
            .families
            .iter()
            .filter(|family| family.modes.iter().any(&usable))
            .collect();
        if families.is_empty() {
            continue;
        }
        if !section.name.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
            let at = pos2(r.left() + 8., r.center().y + 2.);
            centered_label(ui, at, &section.name, semi(11.5), theme::sub(), r.width() - 16.);
        }
        for family in families {
            let modes: Vec<&Mode> = family.modes.iter().filter(|mode| usable(mode)).collect();
            let now = modes.iter().copied().find(|mode| Some(mode.id.as_str()) == stored);
            let first = modes.iter().copied().find(|mode| mode.id == family.default).unwrap_or(modes[0]);
            let effort = now.unwrap_or(first).effort();
            let clicked = row(ui, &family.name, effort, now.is_some(), |ui, center, ink| {
                paint_icon(ui, &family.icon, center, ink);
            });
            if clicked && now.is_none() {
                picked = Some(Some(first.id.clone()));
            }
            if let Some(now) = now
                && let Some(id) = options(ui, family, &modes, now)
            {
                picked = Some(Some(id));
            }
        }
    }
    picked
}

fn row(
    ui: &mut Ui,
    label: &str,
    note: Option<&str>,
    selected: bool,
    icon: impl FnOnce(&Ui, Pos2, Color32),
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    let fill = if selected { theme::tint(14) } else { motion::hover_fill(ui.ctx(), &resp, 14) };
    ui.painter().rect_filled(r, 7, fill);
    let ink = if selected { theme::fg() } else { theme::fg2() };
    icon(ui, pos2(r.left() + 16., r.center().y), ink);
    let at = pos2(r.left() + 32., r.center().y);
    let shown = centered_label(ui, at, label, FontId::proportional(13.), ink, r.width() - 60.);
    if let Some(note) = note {
        let at = pos2(shown.right() + 7., r.center().y);
        centered_label(ui, at, note, FontId::proportional(12.), theme::sub(), r.right() - at.x - 28.);
    }
    if selected {
        let at = pos2(r.right() - 14., r.center().y);
        snapicon::paint(ui.painter(), at, Icon::Check, 12., theme::primary(), 0.);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// What the selected family is, and its effort and speed.
fn options(ui: &mut Ui, family: &Family, modes: &[&Mode], now: &Mode) -> Option<String> {
    let mut picked = None;
    Frame::new().inner_margin(Margin { left: 32, right: 10, top: 2, bottom: 8 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !family.about.is_empty() {
            ui.add(Label::new(RichText::new(&family.about).size(11.5).color(theme::sub())).wrap());
        }
        for (name, value) in &now.attrs {
            let others: Vec<&Mode> =
                modes.iter().copied().filter(|mode| mode.differs_only_in(now, name)).collect();
            if others.len() < 2 {
                continue;
            }
            ui.add_space(6.);
            match value {
                Attr::Choice(_) => {
                    ui.label(RichText::new(name).size(11.5).color(theme::fg2()));
                    ui.add_space(3.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        for mode in others {
                            let Some(Attr::Choice(choice)) = mode.attr(name) else { continue };
                            let on = mode.id == now.id;
                            let ink = if on { theme::on_primary() } else { theme::fg2() };
                            let fill = if on { theme::primary() } else { theme::tint(16) };
                            let button = Button::new(RichText::new(choice).size(11.5).color(ink));
                            if ui.add(button.fill(fill).corner_radius(6)).clicked() && !on {
                                picked = Some(mode.id.clone());
                            }
                        }
                    });
                }
                Attr::Switch(on) => {
                    let Some(other) = others.iter().find(|mode| mode.id != now.id) else { continue };
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
                    let about = [&now.about_switch, &other.about_switch];
                    let about = about.into_iter().find(|text| !text.is_empty());
                    let up = if about.is_some() { 8. } else { 0. };
                    let font = FontId::proportional(12.5);
                    let room = r.width() - 46.;
                    centered_label(ui, r.left_center() - vec2(0., up), name, font, theme::fg2(), room);
                    if let Some(about) = about {
                        let font = FontId::proportional(11.);
                        centered_label(ui, r.left_center() + vec2(0., 8.), about, font, theme::sub(), room);
                    }
                    let place = Rect::from_center_size(r.right_center() - vec2(19., 0.), vec2(38., 21.));
                    let mut toggle = child(ui, place, name);
                    if model_picker::toggle_switch(&mut toggle, name, *on).clicked() {
                        picked = Some(other.id.clone());
                    }
                }
            }
        }
    });
    picked
}

/// Both roles, one of them open. `Some` when the user picked something.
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
    let id = ui.scope_id().with("bot_role");
    let open = ui.data(|data| data.get_temp::<Option<Role>>(id).unwrap_or(Some(Role::Orchestrator)));
    let mut picked = None;
    for role in [Role::Orchestrator, Role::Sessions] {
        let current = match role {
            Role::Orchestrator => modes.orchestrator(),
            Role::Sessions => modes.sessions(),
        };
        let shown = open == Some(role);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
        ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &resp, 12));
        let label = catalog.label(current);
        let font = semi(12.5);
        let room = text_width(ui, &label, font.clone());
        let middle = r.center().y;
        centered_label(ui, pos2(r.left() + 8., middle - 8.), role.title(), semi(13.), theme::fg(), r.width() - room - 44.);
        let about = FontId::proportional(11.);
        centered_label(ui, pos2(r.left() + 8., middle + 9.), role.about(), about, theme::sub(), r.width() - 36.);
        ui.painter()
            .text(pos2(r.right() - 24., middle - 8.), Align2::RIGHT_CENTER, &label, font, theme::primary());
        let point = if shown { vec2(0., 1.) } else { vec2(1., 0.) };
        art::chevron(ui.painter(), pos2(r.right() - 12., middle - 8.), point, theme::sub());
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            ui.data_mut(|data| data.insert_temp(id, (!shown).then_some(role)));
        }
        if shown {
            ui.push_id(role.title(), |ui| {
                ui.add_enabled_ui(editable, |ui| {
                    if let Some(mode) = list(ui, catalog, modes, role) {
                        picked = Some((role, mode));
                    }
                });
            });
        }
        if role == Role::Orchestrator {
            ui.separator();
        }
    }
    if !editable {
        let note = "Only people who can configure this bot can change these.";
        ui.add(Label::new(RichText::new(note).size(11.5).color(theme::sub())).wrap());
    }
    picked.filter(|_| editable)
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

    #[test]
    #[ignore = "asks Devin's server"]
    fn live_modes() {
        let catalog = cloud::fetch_bot_modes("").unwrap();
        assert_eq!(catalog.label("fusion"), "Fusion");
        assert!(catalog.sections.len() >= 2);
    }
}
