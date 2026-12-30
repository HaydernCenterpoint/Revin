//! The library of characters for leaders. The same list is on the web page in `site`, where a button
//! opens Revin with `revin://character/<id>`. Only ids of this list are taken from a link.
use super::*;
use mascot::FaceMood;
use serde::Deserialize;
use sessions::leaders::Leader;
use std::io::Read;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex, RwLock};

#[derive(Clone, Deserialize, PartialEq)]
pub struct Character {
    pub id: String,
    pub name: String,
    /// The book, or "Revin" for our own.
    pub from: String,
    pub kind: String,
    pub short: String,
    /// What the leader is told about how it talks and works.
    pub persona: String,
    pub hello: String,
    pub outfit: String,
    pub color: usize,
}

pub const CATALOG_URL: &str = "https://revin-characters.pages.dev/catalog.json";
const CATALOG_LIMIT: u64 = 2 * 1024 * 1024;

static BUILTINS: LazyLock<Vec<Character>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../site/characters.json")).expect("the list of characters"));
static LIST: LazyLock<RwLock<&'static [Character]>> =
    LazyLock::new(|| RwLock::new(Box::leak(BUILTINS.clone().into_boxed_slice())));

fn all() -> &'static [Character] {
    LIST.read().map(|list| *list).unwrap_or_else(|_| BUILTINS.as_slice())
}

pub fn find(id: &str) -> Option<&'static Character> {
    all().iter().find(|character| character.id == id)
}

/// Every rule a character from the network has to keep. Bad entries are skipped.
fn complete(character: &Character) -> bool {
    let trimmed = [&character.name, &character.short, &character.from, &character.kind, &character.persona]
        .into_iter()
        .all(|text| text.trim() == text);
    trimmed
        && (3..=64).contains(&character.id.len())
        && character.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        && (2..=80).contains(&character.name.len())
        && (8..=120).contains(&character.short.len())
        && (2..=120).contains(&character.from.len())
        && (2..=40).contains(&character.kind.len())
        && mascot::Outfit::ALL.iter().any(|outfit| outfit.name() == character.outfit)
        && (200..1600).contains(&character.persona.len())
        && character.hello.contains("{me}")
        && character.color < cogs::COLORS.len()
}

/// Built-ins first, then network entries. A network id replaces the built-in with the same id.
fn merge(json: &str) -> Vec<Character> {
    let mut merged = BUILTINS.clone();
    let Ok(entries) = serde_json::from_str::<Vec<serde_json::Value>>(json) else { return merged };
    for entry in entries {
        let Ok(character) = serde_json::from_value::<Character>(entry) else { continue };
        if !complete(&character) {
            continue;
        }
        match merged.iter().position(|known| known.id == character.id) {
            Some(at) => merged[at] = character,
            None => merged.push(character),
        }
    }
    merged
}

fn install(characters: Vec<Character>) {
    if all() == characters.as_slice() {
        return;
    }
    let characters = Box::leak(characters.into_boxed_slice());
    if let Ok(mut list) = LIST.write() {
        *list = characters;
    }
}

#[derive(Clone, Copy, Default)]
struct CatalogStatus {
    loading: bool,
    failed: bool,
}

static STATUS: LazyLock<Mutex<CatalogStatus>> = LazyLock::new(|| Mutex::new(CatalogStatus::default()));

fn status() -> CatalogStatus {
    STATUS.lock().map(|status| *status).unwrap_or_default()
}

fn catalog() -> Result<Vec<u8>, String> {
    let mut child = platform::curl()
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", "20", "--max-filesize", "2097152", CATALOG_URL])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start curl: {e}"))?;
    let mut body = Vec::new();
    let mut too_large = false;
    if let Some(stdout) = child.stdout.take() {
        let mut limited = stdout.take(CATALOG_LIMIT + 1);
        limited.read_to_end(&mut body).map_err(|e| format!("Could not read curl: {e}"))?;
        too_large = body.len() as u64 > CATALOG_LIMIT;
        drop(limited);
    }
    let out = child.wait_with_output().map_err(|e| format!("Could not wait for curl: {e}"))?;
    if too_large {
        return Err("The character list is too large.".into());
    }
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(body)
}

/// Loads the published character list in the background. Cached entries are used first and stay
/// when the network is unreachable.
pub fn refresh(ctx: Context) {
    if cfg!(test) {
        return;
    }
    {
        let Ok(mut status) = STATUS.lock() else { return };
        if status.loading {
            return;
        }
        status.loading = true;
        status.failed = false;
    }
    std::thread::spawn(move || {
        let file = platform::app_dir().join("characters.json");
        if let Ok(cached) = fs::read_to_string(&file) {
            install(merge(&cached));
        }
        let result = catalog().and_then(|body| {
            let text = String::from_utf8(body).map_err(|e| e.to_string())?;
            if serde_json::from_str::<Vec<serde_json::Value>>(&text).is_err() {
                return Err("The character list is not a list.".into());
            }
            install(merge(&text));
            let _ = fs::create_dir_all(platform::app_dir()).and_then(|_| fs::write(&file, text));
            Ok(())
        });
        if let Ok(mut status) = STATUS.lock() {
            status.loading = false;
            status.failed = result.is_err();
        }
        ctx.request_repaint();
    });
}

/// A picture that came with a character. These stay outside the repository and are never published.
pub(crate) fn avatar_file(id: &str) -> PathBuf {
    platform::app_dir().join("avatars").join(format!("{id}.png"))
}

fn avatar_bytes(id: &str) -> Option<Vec<u8>> {
    fs::read(avatar_file(id)).ok()
}

/// Decodes a character picture when a visible part of the library asks for it.
fn avatar(ctx: &Context, id: &str) -> Option<leaders_page::Avatar> {
    let key = Id::unique(("character_avatar", id));
    let avatar: leaders_page::Avatar = ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(key, || {
            avatar_bytes(id).and_then(|bytes| leaders_page::load_avatar(ctx, &bytes)).unwrap_or_else(|| std::sync::Arc::new(Vec::new()))
        })
        .clone()
    });
    (!avatar.is_empty()).then_some(avatar)
}

fn paint_character(ui: &Ui, character: &Character, center: Pos2, radius: f32, mood: FaceMood, still: bool) {
    if let Some(picture) = avatar(ui.ctx(), &character.id) {
        leaders_page::paint_moving(ui, &picture, center, radius);
        let ink = cogs::COLORS[character.color % cogs::COLORS.len()];
        ui.painter().circle_stroke(center, radius, Stroke::new(1.2, ink.gamma_multiply(0.65)));
    } else {
        mascot::face(ui, character.outfit(), cogs::COLORS[character.color % cogs::COLORS.len()], center, radius, mood, still);
    }
}

/// Copies or removes character pictures after a leader is saved. A picture the user chose is never touched.
pub(crate) fn sync_picture(ctx: &Context, old: Option<&Leader>, leader: &Leader) {
    let before = old.map(|leader| leader.picture_character.as_str()).unwrap_or_default();
    let after = if leader.picture { leader.picture_character.as_str() } else { "" };
    if !before.is_empty() && before != after && leaders_page::clear_avatar(&leader.id).is_ok() {
        leaders_page::forget_avatar(ctx, &leader.id);
    }
    if after.is_empty() {
        return;
    }
    let Some(bytes) = avatar_bytes(after) else { return };
    if leaders_page::keep_avatar(&leader.id, &bytes).is_ok()
        && let Some(avatar) = leaders_page::framed_avatar(ctx, &bytes, leader.crop)
    {
        leaders_page::cache_avatar(ctx, &leader.id, &avatar);
    }
}

fn choose_picture(leader: &mut Leader, character: &str, character_picture: bool, user_picture: bool) {
    if user_picture {
        return;
    }
    leader.crop = [0; 3];
    if character_picture {
        leader.picture = true;
        leader.picture_character = character.to_owned();
    } else {
        leader.picture = false;
        leader.picture_character.clear();
    }
}

impl Character {
    pub fn outfit(&self) -> usize {
        mascot::Outfit::ALL.iter().position(|outfit| outfit.name() == self.outfit).unwrap_or(0)
    }

    fn dress(&self, leader: &mut Leader) {
        leader.character = self.id.clone();
        leader.persona = self.persona.clone();
        let user_picture = leader.picture_character.is_empty() && (leader.picture || leaders_page::has_avatar(&leader.id));
        if !leader.picture || !leader.picture_character.is_empty() {
            (leader.outfit, leader.color) = (self.outfit(), self.color);
        }
        choose_picture(leader, &self.id, avatar_file(&self.id).is_file(), user_picture);
        if leader.name.trim().is_empty() {
            leader.name = self.name.clone();
        }
    }
}

#[derive(Default)]
pub struct Library {
    open: bool,
    query: String,
    kind: String,
    shown: Option<String>,
    refresh: bool,
}

impl Library {
    pub fn open(&mut self, shown: Option<String>) {
        *self = Self { open: true, shown, refresh: true, ..Default::default() };
    }
}

// ---- links from the web page

/// The syntactically valid id a link asks for.
fn link_id(link: &str) -> Option<&str> {
    let id = link.trim().strip_prefix("revin://character/")?.trim_end_matches('/');
    ((3..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')).then_some(id)
}

/// The character a link asks for. Links never name anything outside the list.
fn from_link(link: &str) -> Option<&'static Character> {
    find(link_id(link)?)
}

fn wish() -> PathBuf {
    platform::app_dir().join("open-character")
}

/// Unknown link ids for which this process has already waited for one catalog fetch.
static LINK_FETCHES: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Keeps what a link asked for. Returns whether another Revin is open and shows it.
pub fn take_link() -> bool {
    let Some(id) = env::args().skip(1).find_map(|arg| link_id(&arg).map(str::to_owned)) else { return false };
    let _ = fs::create_dir_all(platform::app_dir());
    let _ = fs::write(wish(), id);
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(platform::app_dir().join("open.lock"));
    lock.is_ok_and(|file| file.try_lock().is_err())
}

/// Held as long as Revin is open.
pub fn stay_open() {
    static LOCK: LazyLock<Option<fs::File>> = LazyLock::new(|| {
        let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(platform::app_dir().join("open.lock")).ok()?;
        file.try_lock().is_ok().then_some(file)
    });
    LazyLock::force(&LOCK);
}

/// Lets the browser open Revin for `revin://` links.
#[cfg(windows)]
pub fn register(exe: &str) -> Vec<Vec<String>> {
    let root = r"HKCU\Software\Classes\revin";
    let add = |key: String, rest: &[&str]| {
        ["add".to_owned(), key].into_iter().chain(rest.iter().map(|part| (*part).to_owned())).chain(["/f".to_owned()]).collect::<Vec<_>>()
    };
    vec![
        add(root.into(), &["/ve", "/d", "URL:Revin"]),
        add(root.into(), &["/v", "URL Protocol", "/d", ""]),
        add(format!(r"{root}\shell\open\command"), &["/ve", "/d", &format!("\"{exe}\" \"%1\"")]),
    ]
}

impl App {
    /// Characters nobody has yet, to add with one click.
    pub(super) fn free_characters(&self) -> Vec<&'static Character> {
        const FIRST: [&str; 9] = [
            "sherlock-holmes", "merlin", "the-calm-professional", "captain-nemo", "hua-mulan", "the-best-friend",
            "long-john-silver", "king-arthur", "the-quiet-mage",
        ];
        let taken = |known: &Character| self.prefs.leaders.iter().any(|leader| leader.name.eq_ignore_ascii_case(&known.name));
        FIRST.iter().filter_map(|id| find(id)).filter(|known| !taken(known)).collect()
    }

    /// Makes a leader with this character and the usual settings. Returns its id.
    pub(super) fn leader_from(&mut self, character: &Character) -> Result<String, String> {
        let open = self.desktop.desks.form.take();
        self.new_leader();
        let mut leader = self.desktop.desks.form.take().unwrap_or_default();
        self.desktop.desks.form = open;
        character.dress(&mut leader);
        self.save_leader(leader)
    }

    /// Shows a character that was picked on the web page.
    pub(crate) fn poll_character_link(&mut self) {
        // A look at the disk every second is enough.
        let now = self.ctx.input(|input| input.time);
        let key = Id::unique("character_link");
        if self.ctx.data(|data| data.get_temp::<f64>(key)).is_some_and(|at| now - at < 1.) {
            return;
        }
        self.ctx.data_mut(|data| data.insert_temp(key, now));
        let Ok(id) = fs::read_to_string(wish()) else { return };
        if from_link(&format!("revin://character/{id}")).is_some() {
            let _ = fs::remove_file(wish());
            if let Ok(mut asked) = LINK_FETCHES.lock() {
                asked.retain(|asked| asked != &id);
            }
            if !self.guest() {
                self.goto_view(View::Leaders);
                self.desktop.library.open(Some(id));
                self.ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
            }
        } else {
            let first = LINK_FETCHES.lock().map(|mut asked| {
                if asked.contains(&id) {
                    false
                } else {
                    asked.push(id.clone());
                    true
                }
            }).unwrap_or(false);
            if first {
                refresh(self.ctx.clone());
            } else if !status().loading {
                let _ = fs::remove_file(wish());
                if let Ok(mut asked) = LINK_FETCHES.lock() {
                    asked.retain(|asked| asked != &id);
                }
            }
        }
    }

    /// The character in the form of a leader, with a way to the library.
    pub(super) fn character_row(&mut self, ui: &mut Ui, form: &mut Leader) {
        let known = find(&form.character).filter(|known| known.persona == form.persona.trim());
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
        ui.painter().rect_filled(row, 10, theme::tint(7));
        let left = match known {
            Some(known) => {
                paint_character(ui, known, row.left_center() + vec2(28., 0.), 19., FaceMood::Calm, false);
                56.
            }
            None => 14.,
        };
        let (title, about) = known.map_or(("Your own character", "Written below"), |known| (&known.name, &known.short));
        let title = if form.persona.trim().is_empty() { "No character yet" } else { title };
        let about = if form.persona.trim().is_empty() { "Pick one, or write your own below" } else { about };
        let room = row.width() - left - 150.;
        centered_label(ui, row.left_center() + vec2(left, -9.), title, semi(13.), theme::fg(), room);
        centered_label(ui, row.left_center() + vec2(left, 9.), about, FontId::proportional(12.), theme::sub(), room);
        let button = rect(pos2(row.right() - 134., row.center().y - 15.), 122., 30.);
        if ui.place(button, Button::new("Pick a character")).clicked() {
            self.desktop.library.open(None);
        }
        ui.add_space(6.);
    }

    pub(super) fn library_window(&mut self, ui: &mut Ui) {
        if !self.desktop.library.open {
            return;
        }
        let screen = ui.ctx().content_rect();
        let size = vec2((screen.width() - 60.).clamp(420., 860.), (screen.height() - 70.).clamp(320., 640.));
        let mut library = std::mem::take(&mut self.desktop.library);
        if library.refresh {
            library.refresh = false;
            refresh(ui.ctx().clone());
        }
        let mut picked: Option<(&'static Character, Option<String>)> = None;
        let modal = Modal::new(Id::unique("characters")).show(ui.ctx(), |ui| {
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            let head = rect(area.min, area.width(), 30.);
            centered_label(ui, head.left_center(), "Characters", semi(18.), theme::fg(), 200.);
            let field = rect(pos2(head.right() - 230., head.top()), 230., 30.);
            search_field(ui, field, &mut library.query, "Search characters");
            if area.width() >= 740. {
                let status = status();
                let text = if status.loading { "Loading new characters…" } else if status.failed { "New characters could not load; saved ones are shown." } else { "" };
                if !text.is_empty() {
                    centered_label(ui, head.left_center() + vec2(210., 0.), text, FontId::proportional(11.5), theme::sub(), area.width() - 460.);
                }
            }
            let narrow = area.width() < 760.;
            let bar_height = if narrow { 56. } else { 28. };
            let mut bar = child(ui, rect(pos2(area.left(), head.bottom() + 8.), area.width(), bar_height), "character_kinds");
            bar.horizontal_wrapped(|ui| {
                let mut kinds = vec!["All"];
                all().iter().for_each(|character| if !kinds.contains(&character.kind.as_str()) { kinds.push(&character.kind) });
                for kind in kinds {
                    let on = library.kind == kind || library.kind.is_empty() && kind == "All";
                    if ui.selectable_label(on, kind).clicked() {
                        library.kind = if kind == "All" { String::new() } else { kind.to_owned() };
                    }
                }
            });
            let query = library.query.to_lowercase();
            let list: Vec<&'static Character> = all()
                .iter()
                .filter(|character| library.kind.is_empty() || character.kind == library.kind)
                .filter(|character| query.is_empty() || [&character.name, &character.from, &character.short].iter().any(|text| text.to_lowercase().contains(&query)))
                .collect();
            let split = area.left() + area.width() * 0.56;
            let top = head.bottom() + 16. + bar_height;
            let mut left = child(ui, Rect::from_min_max(pos2(area.left(), top), pos2(split - 8., area.bottom())), "character_list");
            ScrollArea::vertical().id_salt("character_list").show(&mut left, |ui| {
                desktop::tile_grid(ui, list.len(), 210., 58., |ui, i, r| {
                    let character = list[i];
                    let on = library.shown.as_ref() == Some(&character.id);
                    let resp = hit(ui, r, &character.id).on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().rect_filled(r, 10, if on { theme::primary().gamma_multiply(0.16) } else { theme::tint(7) });
                    ui.painter().rect_filled(r, 10, motion::hover_fill(ui.ctx(), &resp, 12));
                    let lively = on || resp.contains_pointer();
                    let mood = if lively { FaceMood::Talk } else { FaceMood::Calm };
                    paint_character(ui, character, r.left_center() + vec2(29., 0.), 21., mood, !lively);
                    centered_label(ui, r.left_center() + vec2(58., -9.), &character.name, semi(13.), theme::fg(), r.width() - 66.);
                    centered_label(ui, r.left_center() + vec2(58., 9.), &character.short, FontId::proportional(11.5), theme::sub(), r.width() - 66.);
                    if resp.clicked() {
                        library.shown = Some(character.id.clone());
                    }
                });
            });
            let mut right = child(ui, Rect::from_min_max(pos2(split + 8., top), area.max), "character_details");
            let Some(character) = library.shown.as_deref().and_then(find).or(list.first().copied()) else {
                right.label(RichText::new("No character fits.").color(theme::sub()));
                return;
            };
            ScrollArea::vertical().id_salt(("character_details", &character.id)).show(&mut right, |ui| {
                let (face, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.), Sense::hover());
                paint_character(ui, character, face.left_center() + vec2(46., 0.), 42., FaceMood::Talk, false);
                let room = face.width() - 106.;
                centered_label(ui, face.left_center() + vec2(104., -10.), &character.name, semi(16.), theme::fg(), room);
                centered_label(ui, face.left_center() + vec2(104., 11.), &character.from, FontId::proportional(12.), theme::sub(), room);
                ui.add_space(6.);
                let hello = character.hello.replace("{me}", &character.name).replace("{you}", "friend").replace("{hello}", "Good morning").replace("{wish}", "");
                ui.add(Label::new(RichText::new(format!("“{}”", hello.trim())).size(13.5).color(theme::fg())).wrap());
                ui.add_space(8.);
                ui.add(Label::new(RichText::new(&character.persona).size(12.5).color(theme::fg2())).wrap());
                ui.add_space(12.);
                if self.desktop.desks.form.is_some() {
                    if ui.button("Use this character").clicked() {
                        picked = Some((character, None));
                    }
                } else {
                    if ui.button("New leader with this character").clicked() {
                        picked = Some((character, None));
                    }
                    for leader in &self.prefs.leaders {
                        if ui.button(format!("Give it to {}", leader.name)).clicked() {
                            picked = Some((character, Some(leader.id.clone())));
                        }
                    }
                }
            });
        });
        library.open = !modal.should_close();
        if let Some((character, leader)) = picked {
            library.open = false;
            match leader.and_then(|id| self.prefs.leaders.iter().find(|leader| leader.id == id).cloned()) {
                Some(mut leader) => {
                    character.dress(&mut leader);
                    self.desktop.desks.rules = ["RULES.md", "CREW.md"].map(|file| leader_desk::page(&leader.id, file));
                    let name = leader.name.clone();
                    self.notice = match self.save_leader(leader) {
                        Ok(_) => format!("{name} is now {}.", character.name),
                        Err(error) => error,
                    };
                }
                None => {
                    if self.desktop.desks.form.is_none() {
                        self.new_leader();
                    }
                    let ctx = self.ctx.clone();
                    let mut pending = None;
                    if let Some(form) = &mut self.desktop.desks.form {
                        character.dress(form);
                        if form.picture && form.picture_character == character.id {
                            pending = avatar_bytes(&character.id).and_then(|bytes| leaders_page::load_avatar(&ctx, &bytes).map(|avatar| (bytes, avatar)));
                        }
                    }
                    if let Some((bytes, avatar)) = pending {
                        self.desktop.desks.picture = Some((bytes, avatar));
                    }
                }
            }
        }
        self.desktop.library = library;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_is_complete() {
        assert!(all().len() >= 20);
        for (i, character) in all().iter().enumerate() {
            let id = &character.id;
            assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'), "{id}");
            assert!(all().iter().skip(i + 1).all(|other| other.id != *id), "{id} is there twice");
            assert!(mascot::Outfit::ALL.iter().any(|outfit| outfit.name() == character.outfit), "{id} wears {}", character.outfit);
            assert!((200..1600).contains(&character.persona.len()), "{id} has {} letters", character.persona.len());
            assert!(character.hello.contains("{me}") && !character.short.is_empty() && character.color < cogs::COLORS.len(), "{id}");
            assert_eq!(character.persona, character.persona.trim());
            assert!(complete(character), "{id}");
        }
    }

    #[test]
    fn merge_replaces_and_skips_bad_remote_entries() {
        let valid = serde_json::json!({
            "id": "test-remote",
            "name": "Test Remote",
            "from": "Tests",
            "kind": "Anime",
            "short": "Checks remote characters",
            "persona": "Test Remote from Tests: a careful checker of remote characters. Voice: Plain and exact, with short sentences. At work: validates every field, skips broken entries and never stops the library from opening. Habits: Keeps cached entries when the network fails and replaces old entries only when their ids match. These lines show the tone, so do not repeat them word for word.",
            "hello": "{hello}, {you}. {me} is ready to check the list.",
            "outfit": "Detective",
            "color": 1,
        });
        let mut replacement = valid.clone();
        replacement["id"] = serde_json::json!("sherlock-holmes");
        replacement["name"] = serde_json::json!("Remote Sherlock");
        let mut bad = valid.clone();
        bad["persona"] = serde_json::json!("too short");
        let mut unknown_outfit = valid.clone();
        unknown_outfit["id"] = serde_json::json!("test-unknown-outfit");
        unknown_outfit["outfit"] = serde_json::json!("No such outfit");
        let json = serde_json::json!([valid, replacement, bad, unknown_outfit, {"id": "missing-fields"}]).to_string();
        let merged = merge(&json);
        assert!(merged.iter().any(|c| c.id == "test-remote"));
        assert_eq!(merged.iter().find(|c| c.id == "sherlock-holmes").map(|c| c.name.as_str()), Some("Remote Sherlock"));
        assert!(!merged.iter().any(|c| c.id == "test-unknown-outfit"));
        assert_eq!(merged.iter().filter(|c| c.id == "test-remote").count(), 1);
        assert_eq!(merge("not json").len(), BUILTINS.len());
    }

    #[test]
    fn character_pictures_do_not_replace_user_pictures() {
        let mut user = Leader { picture: true, ..Default::default() };
        choose_picture(&mut user, "new-character", true, true);
        assert!(user.picture && user.picture_character.is_empty());

        let mut previous = Leader { picture: true, picture_character: "old-character".into(), ..Default::default() };
        choose_picture(&mut previous, "new-character", true, false);
        assert_eq!(previous.picture_character, "new-character");
        assert!(previous.picture);

        choose_picture(&mut previous, "plain-character", false, false);
        assert!(!previous.picture && previous.picture_character.is_empty());

        let mut plain = Leader::default();
        choose_picture(&mut plain, "new-character", true, false);
        assert!(plain.picture && plain.picture_character == "new-character");
    }

    #[test]
    fn links_only_name_a_known_character() {
        assert_eq!(from_link("revin://character/captain-nemo/").map(|c| c.name.as_str()), Some("Captain Nemo"));
        for bad in ["revin://character/", "revin://character/../x", "revin://run/captain-nemo", "captain-nemo", "https://x/captain-nemo"] {
            assert!(from_link(bad).is_none(), "{bad}");
        }
    }
}
