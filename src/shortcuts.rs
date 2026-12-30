//! Keyboard shortcuts and the keys the user picked for them. A picked key is turned back into the
//! default one before anything else sees it, so every shortcut can be changed in one place.
use super::*;
use std::collections::BTreeMap;

pub type Overrides = BTreeMap<String, String>;

pub struct Shortcut {
    pub id: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    /// The first one is what handlers listen for. The rest are alternatives.
    pub defaults: &'static [&'static str],
}

macro_rules! shortcuts {
    ($($group:literal { $($id:literal $label:literal $($key:literal)+;)+ })+) => {
        &[$($(Shortcut { id: $id, group: $group, label: $label, defaults: &[$($key),+] },)+)+]
    };
}

/// `Mod` is Cmd on macOS and Ctrl elsewhere.
pub const ALL: &[Shortcut] = shortcuts! {
    "General" {
        "palette" "Command palette" "Mod+K";
        "settings" "App Settings" "Mod+Comma";
        "shortcuts" "Keyboard shortcuts" "Shift+Questionmark" "Shift+Slash";
        "sidebar" "Toggle sidebar" "Mod+B";
        "ide" "Switch Agents / IDE" "Mod+E";
        "terminal" "Toggle terminal" "Mod+J" "Mod+Backtick";
        "back" "Back" "Mod+OpenBracket" "Mod+ArrowLeft";
        "forward" "Forward" "Mod+CloseBracket" "Mod+ArrowRight";
    }
    "Sessions" {
        "new" "New session" "Mod+N";
        "search" "Search sessions" "Mod+Shift+A";
        "previous" "Previous session" "Alt+ArrowUp" "Alt+K";
        "next" "Next session" "Alt+ArrowDown" "Alt+J";
        "target" "Toggle Cloud / Local" "Mod+Quote";
        "stop" "Stop Devin" "Mod+Shift+Backspace";
        "done" "Mark session done" "Mod+Shift+E";
        "copy_link" "Copy session link" "Mod+Shift+L";
        "quote" "Quote selection" "Mod+L";
    }
    "Tabs" {
        "tab_new" "New tab" "Mod+T";
        "tab_close" "Close tab" "Mod+W";
        "tab_reopen" "Reopen closed tab" "Mod+Shift+T";
        "tab_next" "Next tab" "Ctrl+Tab" "Mod+Shift+CloseBracket";
        "tab_previous" "Previous tab" "Ctrl+Shift+Tab" "Mod+Shift+OpenBracket";
    }
    "Editor" {
        "save" "Save file" "Mod+S";
        "find" "Find" "Mod+F";
        "replace" "Replace" "Mod+H";
        "file" "Go to file" "Mod+P";
        "line" "Go to line" "Mod+G";
        "edit" "Edit selected code" "Mod+I";
    }
};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Combo {
    command: bool,
    /// The Control key on macOS. Elsewhere Control is `command`.
    control: bool,
    shift: bool,
    alt: bool,
    key: Key,
}

const MAC: bool = cfg!(target_os = "macos");

impl Combo {
    fn parse(text: &str) -> Option<Self> {
        let (modifiers, key) = text.rsplit_once('+').unwrap_or(("", text));
        let has = |name| modifiers.split('+').any(|part| part == name);
        Some(Self {
            command: has("Mod") || (!MAC && has("Ctrl")),
            control: MAC && has("Ctrl"),
            shift: has("Shift"),
            alt: has("Alt"),
            key: Key::from_name(key)?,
        })
    }

    fn from_event(key: Key, m: Modifiers) -> Self {
        Self {
            command: m.command,
            control: MAC && m.ctrl,
            shift: m.shift,
            alt: m.alt,
            key,
        }
    }

    fn modifiers(self) -> Modifiers {
        Modifiers {
            ctrl: self.control || (self.command && !MAC),
            mac_cmd: self.command && MAC,
            command: self.command,
            alt: self.alt,
            shift: self.shift,
        }
    }

    fn store(self) -> String {
        let mut out = String::new();
        for (on, name) in [
            (self.command, "Mod+"),
            (self.control, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ] {
            if on {
                out.push_str(name);
            }
        }
        out + self.key.name()
    }

    fn show(self) -> String {
        let symbol = match self.key {
            Key::Comma => ",",
            Key::Quote => "'",
            Key::Slash => "/",
            Key::Questionmark => "?",
            Key::Backtick => "`",
            Key::OpenBracket => "[",
            Key::CloseBracket => "]",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            key => key.name(),
        };
        let text = self.store();
        let modifiers = &text[..text.len() - self.key.name().len()];
        format!("{}{symbol}", modifiers.replace("Mod+", platform::SHORTCUT))
    }

    /// Why this cannot be a shortcut.
    fn problem(self) -> Option<&'static str> {
        let function = self.key.name().len() > 1
            && self.key.name().starts_with('F')
            && self.key.name()[1..].parse::<u8>().is_ok();
        let editing = self.command
            && !self.shift
            && !self.alt
            && matches!(self.key, Key::A | Key::C | Key::V | Key::X | Key::Y | Key::Z);
        if editing {
            Some("That key is used for editing text.")
        } else if !(self.command || self.control || self.alt || function) {
            Some("Include Ctrl or Alt, or use a function key.")
        } else if self.key == Key::Enter {
            Some("Enter sends messages. Change that in App Settings.")
        } else {
            None
        }
    }
}

impl Shortcut {
    /// The keys in use now. Empty when the shortcut is off.
    fn combos(&self, overrides: &Overrides) -> Vec<Combo> {
        match overrides.get(self.id) {
            Some(picked) => Combo::parse(picked).into_iter().collect(),
            None => self.defaults.iter().filter_map(|k| Combo::parse(k)).collect(),
        }
    }
}

/// Turn picked keys into the default ones, and drop defaults that were replaced.
pub fn remap(events: &mut Vec<Event>, overrides: &Overrides) {
    if overrides.is_empty() {
        return;
    }
    events.retain_mut(|event| {
        let Event::Key { key, modifiers, .. } = event else {
            return true;
        };
        let combo = Combo::from_event(*key, *modifiers);
        let changed = || ALL.iter().filter(|s| overrides.contains_key(s.id));
        if let Some(shortcut) = changed().find(|s| s.combos(overrides).contains(&combo))
            && let Some(target) = Combo::parse(shortcut.defaults[0])
        {
            *key = target.key;
            *modifiers = target.modifiers();
            return true;
        }
        !changed().any(|s| s.defaults.iter().any(|k| Combo::parse(k) == Some(combo)))
    });
}

/// Give a shortcut new keys. Returns the shortcut that had them before, which is now off.
fn assign(overrides: &mut Overrides, id: &str, combo: Combo) -> Option<&'static str> {
    let taken = ALL
        .iter()
        .find(|s| s.id != id && s.combos(overrides).contains(&combo));
    if let Some(other) = taken {
        overrides.insert(other.id.into(), String::new());
    }
    let own = ALL.iter().find(|s| s.id == id);
    if own.is_some_and(|s| Combo::parse(s.defaults[0]) == Some(combo)) {
        overrides.remove(id);
    } else {
        overrides.insert(id.into(), combo.store());
    }
    taken.map(|s| s.label)
}

/// Label for a menu item that lists its default as `Ctrl+N`.
pub fn shown(default: &str, overrides: &Overrides) -> String {
    let default_keys = default.replace("+,", "+Comma");
    // On a Mac most of them are Cmd, but a few really are Ctrl.
    let find = |keys: &str| {
        let combo = Combo::parse(keys);
        ALL.iter().find(|s| s.defaults.iter().any(|k| Combo::parse(k) == combo))
    };
    find(&default_keys)
        .or_else(|| find(&default_keys.replace("Ctrl+", "Mod+")))
        .filter(|s| overrides.contains_key(s.id))
        .map(|s| s.combos(overrides).first().map(|c| c.show()).unwrap_or_default())
        .unwrap_or_else(|| default.replace("Ctrl+", platform::SHORTCUT))
}

/// Older versions could only add Shift to a few shortcuts.
pub fn migrate(shifted: &mut std::collections::BTreeSet<String>, overrides: &mut Overrides) {
    for name in std::mem::take(shifted) {
        let default = format!("Mod+{name}");
        if let Some(s) = ALL.iter().find(|s| s.defaults.contains(&default.as_str())) {
            overrides.insert(s.id.into(), format!("Mod+Shift+{name}"));
        }
    }
}

impl App {
    /// Runs before anything else reads the keyboard.
    pub(super) fn apply_shortcuts(&mut self, ctx: &Context) {
        let Some(id) = self.desktop.recording else {
            ctx.input_mut(|i| remap(&mut i.events, &self.prefs.desktop.shortcuts));
            return;
        };
        if self.view != View::Settings {
            self.desktop.recording = None;
            return;
        }
        let mut pressed = None;
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                if let Event::Key { key, modifiers, pressed: true, repeat: false, .. } = event {
                    pressed.get_or_insert(Combo::from_event(*key, *modifiers));
                }
                !matches!(event, Event::Key { .. } | Event::Text(_))
            });
        });
        let Some(combo) = pressed else { return };
        let overrides = &mut self.prefs.desktop.shortcuts;
        let plain = combo.modifiers() == Modifiers::NONE;
        if plain && combo.key == Key::Escape {
            self.desktop.recording = None;
            return;
        }
        if plain && matches!(combo.key, Key::Backspace | Key::Delete) {
            overrides.insert(id.into(), String::new());
        } else if let Some(problem) = combo.problem() {
            self.notice = problem.into();
            return;
        } else if let Some(other) = assign(overrides, id, combo) {
            self.notice = format!("{} was used by {other}, which is now off.", combo.show());
        }
        self.desktop.recording = None;
        self.save_prefs();
    }

    pub(super) fn keyboard_shortcuts(&mut self, ui: &mut Ui) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        let search = rect(bar.min, bar.width() - 146., 30.);
        search_field(ui, search, &mut self.desktop.shortcut_filter, "Search shortcuts");
        let labels = ["All".to_owned(), "Modified".to_owned()];
        let current = usize::from(self.desktop.modified_shortcuts);
        let at = pos2(bar.right() - 136., bar.top());
        if let Some(pick) = segmented(ui, at, &labels, current, "shortcut_filter") {
            self.desktop.modified_shortcuts = pick == 1;
        }
        ui.add_space(6.);
        ui.label(
            RichText::new("Click a shortcut, then press new keys. Esc cancels and Backspace turns it off.")
                .size(12.)
                .color(theme::sub()),
        );
        let query = self.desktop.shortcut_filter.trim().to_lowercase();
        let overrides = &self.prefs.desktop.shortcuts;
        let list: Vec<&Shortcut> = ALL
            .iter()
            .filter(|s| !(guest::on() && s.id == "target"))
            .filter(|s| {
                let keys = s.combos(overrides).into_iter().map(Combo::show);
                (!self.desktop.modified_shortcuts || overrides.contains_key(s.id))
                    && (s.label.to_lowercase().contains(&query)
                        || keys.into_iter().any(|k| k.to_lowercase().contains(&query)))
            })
            .collect();
        if list.is_empty() {
            ui.add_space(14.);
            ui.label("No matching shortcuts");
        }
        let mut record = self.desktop.recording;
        let mut reset = None;
        for group in list.chunk_by(|a, b| a.group == b.group) {
            ui.add_space(14.);
            ui.label(RichText::new(group[0].group).font(semi(12.)).color(theme::sub()));
            ui.add_space(4.);
            desktop::tile_grid(ui, group.len(), 300., 34., |ui, i, r| {
                let shortcut = group[i];
                let recording = self.desktop.recording == Some(shortcut.id);
                let modified = overrides.contains_key(shortcut.id);
                let resp = desktop::tile(ui, r, shortcut.id);
                let y = r.center().y;
                let mut right = r.right() - 10.;
                if recording {
                    ui.painter().rect_stroke(
                        r,
                        8,
                        Stroke::new(1.2, theme::primary()),
                        StrokeKind::Inside,
                    );
                    let font = FontId::proportional(12.);
                    right -= text_width(ui, "Press keys", font.clone());
                    let at = pos2(r.right() - 10., y);
                    let p = ui.painter();
                    p.text(at, Align2::RIGHT_CENTER, "Press keys", font, theme::primary());
                } else {
                    if modified {
                        let undo = Rect::from_center_size(pos2(right - 8., y), vec2(22., 22.));
                        let undo_resp = hit(ui, undo, &format!("reset_{}", shortcut.id))
                            .on_hover_text("Restore the default");
                        let ink = theme::fg2();
                        art::icon_resp(ui, undo.center(), snapicon::Icon::Undo, 12., ink, &undo_resp);
                        if undo_resp.clicked() {
                            reset = Some(shortcut.id);
                        }
                        right -= 26.;
                    }
                    let combos = shortcut.combos(overrides);
                    if let Some(combo) = combos.first() {
                        right -= desktop::paint_shortcut(ui, right, y, &combo.show());
                    } else {
                        let font = FontId::proportional(12.);
                        let at = pos2(right, y);
                        ui.painter().text(at, Align2::RIGHT_CENTER, "Off", font, theme::sub());
                        right -= 24.;
                    }
                    if combos.len() > 1 {
                        let others: Vec<_> = combos[1..].iter().map(|c| c.show()).collect();
                        resp.clone().on_hover_text(format!("Also {}", others.join(", ")));
                    }
                }
                centered_label(
                    ui,
                    r.left_center() + vec2(12., 0.),
                    if shortcut.id == "stop" { guest::word("Stop Devin", "Stop the agent") } else { shortcut.label },
                    FontId::proportional(13.),
                    theme::fg(),
                    right - r.left() - 20.,
                );
                if resp.clicked() && reset.is_none() {
                    record = (!recording).then_some(shortcut.id);
                }
            });
        }
        self.desktop.recording = record;
        if let Some(id) = reset {
            self.desktop.recording = None;
            let overrides = &mut self.prefs.desktop.shortcuts;
            overrides.remove(id);
            // A default can be in use by another shortcut now, so take it back.
            let own = ALL.iter().find(|s| s.id == id);
            if let Some(combo) = own.and_then(|s| Combo::parse(s.defaults[0])) {
                assign(overrides, id, combo);
            }
            self.save_prefs();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: &str) -> Event {
        let combo = Combo::parse(text).unwrap();
        Event::Key {
            key: combo.key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: combo.modifiers(),
        }
    }

    fn keys(overrides: &Overrides, text: &str) -> Vec<String> {
        let mut events = vec![press(text)];
        remap(&mut events, overrides);
        events
            .iter()
            .map(|e| match e {
                Event::Key { key, modifiers, .. } => Combo::from_event(*key, *modifiers).store(),
                _ => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn defaults_parse_and_do_not_collide() {
        let mut seen = Vec::new();
        for s in ALL {
            for key in s.defaults {
                let combo = Combo::parse(key).unwrap_or_else(|| panic!("{key}"));
                assert!(!seen.contains(&combo), "{key}");
                assert_eq!(Combo::parse(&combo.store()), Some(combo));
                seen.push(combo);
            }
        }
    }

    #[test]
    fn picked_keys_replace_defaults() {
        let mut o = Overrides::new();
        assert_eq!(keys(&o, "Mod+K"), ["Mod+K"]);
        let combo = Combo::parse("Mod+Shift+D").unwrap();
        assert_eq!(assign(&mut o, "palette", combo), None);
        assert_eq!(keys(&o, "Mod+Shift+D"), ["Mod+K"]);
        assert!(keys(&o, "Mod+K").is_empty());
        assert_eq!(keys(&o, "Mod+N"), ["Mod+N"]);
        assert_eq!(shown("Ctrl+K", &o), format!("{}Shift+D", platform::SHORTCUT));
    }

    #[test]
    fn taking_a_key_turns_the_other_shortcut_off() {
        let mut o = Overrides::new();
        let taken = assign(&mut o, "palette", Combo::parse("Mod+N").unwrap());
        assert_eq!(taken, Some("New session"));
        assert_eq!(keys(&o, "Mod+N"), ["Mod+K"]);
        assert_eq!(o["new"], "");
        assign(&mut o, "palette", Combo::parse("Mod+K").unwrap());
        assert!(!o.contains_key("palette"));
        for bad in ["Mod+C", "J", "Mod+Enter"] {
            assert!(Combo::parse(bad).unwrap().problem().is_some(), "{bad}");
        }
        assert!(Combo::parse("F5").unwrap().problem().is_none());
    }

    #[test]
    fn older_shift_choices_carry_over() {
        let mut o = Overrides::new();
        let mut old = ["N".to_owned(), "Comma".to_owned()].into();
        migrate(&mut old, &mut o);
        assert!(old.is_empty());
        assert_eq!((o["new"].as_str(), o["settings"].as_str()), ("Mod+Shift+N", "Mod+Shift+Comma"));
    }
}
