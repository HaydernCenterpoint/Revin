//! Devin's plugin marketplace, and installing, updating and removing plugins and MCP servers.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use snapicon::Icon;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
};

const REPO: &str = "CognitionAI/devin-marketplace";
pub const PAGE: &str = "https://github.com/CognitionAI/devin-marketplace";
const ARCHIVE: &str =
    "https://codeload.github.com/CognitionAI/devin-marketplace/tar.gz/refs/heads/main";
const FRESH: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
const LOGO: u32 = 72;

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Listing {
    /// The folder in the marketplace repository.
    pub id: String,
    pub name: String,
    pub short: String,
    pub description: String,
    pub homepage: String,
    pub keywords: Vec<String>,
    /// MCP servers it adds, with the address or the program each one runs.
    pub servers: Vec<(String, String)>,
    pub skills: usize,
    pub hooks: bool,
    logo: String,
}

impl Listing {
    fn source(&self) -> String {
        format!("{REPO}#plugins/{}", self.id)
    }

    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [&self.name, &self.short, &self.description]
                .iter()
                .any(|text| text.to_lowercase().contains(query))
            || self.keywords.iter().any(|word| word.to_lowercase() == query)
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

/// Paths in the archive look like `devin-marketplace-main/plugins/notion/logo.svg`.
fn parts(path: &str) -> Option<(&str, &str)> {
    let (_, rest) = path.split_once("/plugins/")?;
    let (id, file) = rest.split_once('/')?;
    let safe = !id.is_empty()
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !id.starts_with('.');
    (safe && !file.is_empty()).then_some((id, file))
}

fn listing(id: &str, manifest: &Value, files: &[&str]) -> Listing {
    let servers = manifest["mcpServers"].as_object().into_iter().flatten();
    let servers = servers.map(|(name, server)| {
        let runs = match server["url"].as_str() {
            Some(url) => url.to_owned(),
            None => {
                let args = server["args"].as_array().into_iter().flatten();
                let words = std::iter::once(&server["command"]).chain(args);
                words.map(text).collect::<Vec<_>>().join(" ")
            }
        };
        (name.clone(), runs)
    });
    let name = text(&manifest["displayName"]);
    let description = text(&manifest["description"]);
    let short = text(&manifest["shortDescription"]);
    let logo = files.iter().find(|file| file.starts_with("logo."));
    Listing {
        id: id.to_owned(),
        name: if name.is_empty() { id.to_owned() } else { name },
        short: if short.is_empty() { description.clone() } else { short },
        description,
        homepage: text(&manifest["homepage"]),
        keywords: manifest["keywords"].as_array().into_iter().flatten().map(text).collect(),
        servers: servers.collect(),
        skills: files.iter().filter(|file| file.ends_with("SKILL.md")).count(),
        hooks: !manifest["hooks"].is_null() || files.iter().any(|file| file.starts_with("hooks/")),
        logo: logo.map(|file| format!("{id}.{}", file.trim_start_matches("logo."))).unwrap_or_default(),
    }
}

fn tar() -> Command {
    let mut cmd = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        Command::new(PathBuf::from(system).join("System32").join("tar.exe"))
    } else {
        Command::new("tar")
    };
    platform::background(&mut cmd).stdin(Stdio::null());
    cmd
}

fn run(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let error = String::from_utf8_lossy(&out.stderr);
        Err(error.lines().last().unwrap_or("The download failed").to_owned())
    }
}

fn download(dir: &Path) -> Result<Vec<Listing>, String> {
    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    let archive = work.path().join("m.tar.gz");
    let mut curl = platform::curl();
    curl.args(["-fsSL", "--proto", "=https", "--max-time", "120", "-o"]);
    run(curl.arg(&archive).arg(ARCHIVE).stdin(Stdio::null()))?;
    let names = run(tar().arg("-tf").arg(&archive))?;
    let names = String::from_utf8_lossy(&names).into_owned();
    let mut plugins: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (id, file) in names.lines().filter_map(parts) {
        plugins.entry(id).or_default().push(file);
    }
    // Only the manifests and logos are unpacked, not thousands of skill files.
    let mut unpack = tar();
    unpack.arg("-xf").arg(&archive).arg("-C").arg(work.path());
    let wanted = ["*/plugins/*/.devin-plugin/plugin.json", "*/plugins/*/logo.*"];
    if cfg!(target_os = "linux") {
        unpack.arg("--wildcards").args(wanted);
    } else {
        unpack.args(wanted.iter().flat_map(|pattern| ["--include", pattern]));
    }
    run(&mut unpack)?;
    let root = fs::read_dir(work.path())
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .ok_or("The marketplace download is empty.")?
        .join("plugins");
    let logos = dir.join("logos");
    fs::create_dir_all(&logos).map_err(|e| e.to_string())?;
    let mut list = Vec::new();
    for (id, files) in &plugins {
        let folder = root.join(id);
        let manifest = fs::read_to_string(folder.join(".devin-plugin").join("plugin.json"));
        let Some(manifest) = manifest.ok().and_then(|raw| serde_json::from_str(&raw).ok()) else {
            continue;
        };
        let item = listing(id, &manifest, files);
        if let Some((_, end)) = item.logo.rsplit_once('.') {
            let _ = fs::copy(folder.join(format!("logo.{end}")), logos.join(&item.logo));
        }
        list.push(item);
    }
    if list.is_empty() {
        return Err("The marketplace returned no plugins.".into());
    }
    list.sort_by_key(|item| item.name.to_lowercase());
    let body = serde_json::to_vec(&list).map_err(|e| e.to_string())?;
    fs::write(dir.join("catalog.json"), body).map_err(|e| e.to_string())?;
    Ok(list)
}

/// The catalog, from disk when it is less than a day old.
fn load(dir: &Path, force: bool) -> Result<Vec<Listing>, String> {
    let file = dir.join("catalog.json");
    let saved = || -> Option<Vec<Listing>> {
        serde_json::from_slice(&fs::read(&file).ok()?).ok()
    };
    let fresh = fs::metadata(&file)
        .and_then(|meta| meta.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < FRESH));
    if fresh
        && !force
        && let Some(list) = saved()
    {
        return Ok(list);
    }
    download(dir).or_else(|error| saved().ok_or(error))
}

fn logo(path: &Path) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg};
    let side = LOGO as usize;
    if path.extension().is_some_and(|end| end == "svg") {
        let svg = fs::read_to_string(path).ok()?;
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
        let mut pixmap = tiny_skia::Pixmap::new(LOGO, LOGO)?;
        let size = tree.size();
        let scale = LOGO as f32 / size.width().max(size.height());
        let shift = |length: f32| (LOGO as f32 - length * scale) * 0.5;
        let place = tiny_skia::Transform::from_scale(scale, scale)
            .post_translate(shift(size.width()), shift(size.height()));
        resvg::render(&tree, place, &mut pixmap.as_mut());
        return Some(ColorImage::from_rgba_premultiplied([side, side], pixmap.data()));
    }
    let picture = pictures::decode(&fs::read(path).ok()?).ok()?;
    let picture = picture.thumbnail(LOGO, LOGO).into_rgba8();
    let size = [picture.width() as usize, picture.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &picture))
}

/// Splits a command line the way people type it. Quotes keep words together.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut open) = (Vec::new(), String::new(), None, false);
    for c in line.chars() {
        match quote {
            Some(mark) if c == mark => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, open) = (Some(c), true),
            None if c.is_whitespace() => {
                if open || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                open = false;
            }
            None => word.push(c),
        }
    }
    if open || !word.is_empty() {
        out.push(word);
    }
    out
}

#[derive(Default)]
struct NewServer {
    open: bool,
    name: String,
    address: String,
    everywhere: bool,
}

impl NewServer {
    fn command(&self) -> Result<Vec<String>, String> {
        let (name, address) = (self.name.trim(), self.address.trim());
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        if name.is_empty() || !name.chars().all(plain) || name.starts_with('-') {
            return Err("Name the server with letters, numbers, dashes or underscores.".into());
        }
        let scope = if self.everywhere { "user" } else { "local" };
        let mut args: Vec<String> = ["mcp", "add", "--scope", scope].map(str::to_owned).into();
        let web = address.starts_with("https://") || address.starts_with("http://");
        if web && !address.contains(char::is_whitespace) {
            args.extend(["--url".into(), address.to_owned(), name.to_owned()]);
        } else {
            let program = words(address);
            if program.is_empty() {
                return Err("Enter the server's address or the command that starts it.".into());
            }
            args.extend([name.to_owned(), "--".into()]);
            args.extend(program);
        }
        Ok(args)
    }
}

enum Event {
    Listed(Result<Vec<Listing>, String>),
    Logo(String, ColorImage),
    Done(String, Result<String, String>),
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Active,
    Inactive,
}

enum Detail {
    Store(Listing),
    Installed(String),
}

pub struct Plugins {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    list: Vec<Listing>,
    logos: HashMap<String, TextureHandle>,
    started: bool,
    loading: bool,
    error: String,
    /// What the Devin CLI is doing now, by plugin or server name.
    busy: Option<String>,
    filter: Filter,
    keyword: String,
    detail: Option<Detail>,
    new_server: NewServer,
}

impl Default for Plugins {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            list: Vec::new(),
            logos: HashMap::new(),
            started: false,
            loading: false,
            error: String::new(),
            busy: None,
            filter: Filter::All,
            keyword: String::new(),
            detail: None,
            new_server: NewServer::default(),
        }
    }
}

impl Plugins {
    /// The name and logo of an installed plugin, as the marketplace shows them.
    pub(super) fn look(&self, plugin: &agent::hub::PluginItem) -> (String, Option<&TextureHandle>) {
        let listed = self.list.iter().find(|item| item.id == plugin.name);
        (listed.map_or_else(|| plugin.title(), |item| item.name.clone()), self.logos.get(&plugin.name))
    }
}

/// Logos are drawn for light backgrounds.
pub(super) fn paint_logo(ui: &Ui, logo: &TextureHandle, tile: Rect, corner: u8) {
    ui.painter().rect_filled(tile, corner, Color32::WHITE);
    let size = logo.resolution_vec2();
    let place = Rect::from_center_size(tile.center(), size * (tile.width() * 0.78 / size.max_elem()));
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    ui.painter().image(logo.id(), place, uv, Color32::WHITE);
}

/// A quiet dropdown below the search. Returns the entry that was picked.
fn filter_menu(ui: &mut Ui, icon: Icon, shown: &str, entries: &[(String, bool)]) -> Option<usize> {
    let font = FontId::proportional(12.5);
    let width = text_width(ui, shown, font.clone()) + 50.;
    let (r, _) = ui.allocate_exact_size(vec2(width, 28.), Sense::hover());
    let resp = hit(ui, r, &format!("plugin_filter_{icon:?}"));
    ui.painter().rect_filled(r, 7, motion::hover_fill(ui.ctx(), &resp, 16));
    let y = r.center().y;
    art::icon_resp(ui, pos2(r.left() + 14., y), icon, 12.5, theme::fg2(), &resp);
    centered_label(ui, pos2(r.left() + 26., y), shown, font, theme::fg(), width);
    art::chevron(ui.painter(), pos2(r.right() - 11., y), vec2(0., 1.), theme::fg2());
    let mut picked = None;
    motion::menu(&resp, 220., |ui| {
        ScrollArea::vertical().max_height(320.).show(ui, |ui| {
            for (i, (name, on)) in entries.iter().enumerate() {
                if ui.selectable_label(*on, name).clicked() {
                    picked = Some(i);
                    ui.close();
                }
            }
        });
    });
    picked
}

impl App {
    fn load_marketplace(&mut self, force: bool) {
        let store = &mut self.desktop.plugins;
        (store.started, store.loading) = (true, true);
        store.error.clear();
        let dir = platform::app_dir().join("marketplace");
        let (tx, ctx) = (store.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = fs::create_dir_all(&dir)
                .map_err(|e| e.to_string())
                .and_then(|()| load(&dir, force));
            let list = result.clone().unwrap_or_default();
            let _ = tx.send(Event::Listed(result));
            ctx.request_repaint();
            for item in list.iter().filter(|item| !item.logo.is_empty()) {
                if let Some(image) = logo(&dir.join("logos").join(&item.logo)) {
                    let _ = tx.send(Event::Logo(item.id.clone(), image));
                }
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn refresh_marketplace(&mut self) {
        if self.desktop.plugins.started && !self.desktop.plugins.loading {
            self.load_marketplace(true);
        }
    }

    /// Runs one Devin CLI command at a time and reports its last line.
    pub(super) fn devin_task(&mut self, name: &str, args: Vec<String>, done: String) {
        let store = &mut self.desktop.plugins;
        if store.busy.is_some() {
            self.notice = "Wait for the current change to finish.".into();
            return;
        }
        store.busy = Some(name.to_owned());
        let (tx, ctx, folder) = (store.tx.clone(), self.ctx.clone(), self.folder.clone());
        let name = name.to_owned();
        std::thread::spawn(move || {
            let mut cmd = agent::devin_cmd();
            let out = cmd.args(args).current_dir(folder).stdin(Stdio::null()).output();
            let result = match out {
                Ok(out) if out.status.success() => Ok(done),
                Ok(out) => {
                    let all = [out.stderr, out.stdout].concat();
                    let all = String::from_utf8_lossy(&all).into_owned();
                    let line = all.lines().map(str::trim).find(|line| !line.is_empty());
                    Err(line.unwrap_or("Devin could not do that.").to_owned())
                }
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(Event::Done(name, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_plugins(&mut self) {
        while let Ok(event) = self.desktop.plugins.rx.try_recv() {
            let store = &mut self.desktop.plugins;
            match event {
                Event::Listed(result) => {
                    store.loading = false;
                    match result {
                        Ok(list) => store.list = list,
                        Err(error) => store.error = error,
                    }
                }
                Event::Logo(id, image) => {
                    let logo = self.ctx.load_texture("plugin", image, TextureOptions::LINEAR);
                    store.logos.insert(id, logo);
                }
                Event::Done(name, result) => {
                    store.busy = None;
                    self.notice = match result {
                        Ok(done) => done,
                        Err(error) => format!("{name}: {error}"),
                    };
                    let folder = self.folder.clone();
                    self.hub.refresh_all(&folder);
                }
            }
        }
    }

    pub(super) fn plugins_page(&mut self, ui: &mut Ui, focus: bool) {
        if !self.desktop.plugins.started {
            self.load_marketplace(false);
        }
        let about = "Bundles of skills, rules, hooks, MCPs and subagents for Devin, on this computer and in the cloud";
        ui.add(Label::new(RichText::new(about).size(13.).color(theme::fg2())).wrap());
        ui.add_space(10.);
        let width = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(vec2(width, 32.), Sense::hover());
        let field = rect(bar.min, width.min(400.), 30.);
        let search = search_field(ui, field, &mut self.skill_filter, "Search plugins");
        if focus {
            search.request_focus();
        }
        let store = &mut self.desktop.plugins;
        let mut keywords: Vec<&String> = store.list.iter().flat_map(|p| &p.keywords).collect();
        keywords.sort();
        keywords.dedup();
        let mut keyword = store.keyword.clone();
        ui.add_space(2.);
        ui.horizontal(|ui| {
            let any = "All categories".to_owned();
            let mut entries = vec![(any.clone(), keyword.is_empty())];
            entries.extend(keywords.iter().map(|word| ((*word).clone(), keyword == **word)));
            let shown = if keyword.is_empty() { any } else { keyword.clone() };
            if let Some(i) = filter_menu(ui, Icon::Folder, &shown, &entries) {
                keyword = i.checked_sub(1).map(|i| keywords[i].clone()).unwrap_or_default();
            }
            let names = [
                (Filter::All, "All statuses"),
                (Filter::Active, "Active"),
                (Filter::Inactive, "Inactive"),
            ];
            let shown = names.iter().find(|(value, _)| *value == store.filter).unwrap().1;
            let entries = names.map(|(value, name)| (name.to_owned(), value == store.filter));
            if let Some(i) = filter_menu(ui, Icon::CircleCheck, shown, &entries) {
                store.filter = names[i].0;
            }
        });
        store.keyword = keyword.clone();
        ui.add_space(12.);
        let query = self.skill_filter.trim().to_lowercase();
        let store = &self.desktop.plugins;
        let installed: Vec<_> = self
            .hub
            .plugins
            .iter()
            .filter(|plugin| plugin.name.to_lowercase().contains(&query))
            .filter(|plugin| match store.filter {
                Filter::All => true,
                Filter::Active => plugin.active,
                Filter::Inactive => !plugin.active,
            })
            .collect();
        let has = |item: &Listing| self.hub.plugins.iter().any(|plugin| plugin.name == item.id);
        let offered: Vec<_> = store
            .list
            .iter()
            .filter(|item| item.matches(&query) && !has(item))
            .filter(|item| keyword.is_empty() || item.keywords.contains(&keyword))
            .collect();
        let mut open = None;
        let mut page = false;
        let mut retry = false;
        Self::tool_list(ui, "plugins", |ui| {
            let columns = if ui.available_width() >= 540. { 2 } else { 1 };
            ui.spacing_mut().item_spacing = vec2(24., 2.);
            if keyword.is_empty() {
                heading(ui, &format!("Installed  {}", installed.len()), None);
                if installed.is_empty() {
                    let note = if self.hub.loading {
                        "Loading your plugins…"
                    } else if !self.hub.ready && !self.hub.last_error.is_empty() {
                        &self.hub.last_error
                    } else if query.is_empty() {
                        "No plugins yet. Pick one below."
                    } else {
                        "No installed plugin matches"
                    };
                    ui.label(RichText::new(note).size(12.5).color(theme::sub()));
                }
                for row in installed.chunks(columns) {
                    ui.columns(columns, |panes| {
                        for (ui, plugin) in panes.iter_mut().zip(row) {
                            let busy = store.busy.as_ref() == Some(&plugin.name);
                            let (note, ink) = if busy {
                                ("Working…".to_owned(), theme::amber())
                            } else if plugin.active {
                                (plugin.origin().to_owned(), theme::green())
                            } else {
                                (plugin.state.replace('_', " "), theme::sub())
                            };
                            let logo = store.logos.get(&plugin.name);
                            if card(ui, &plugin.name, logo, &store.look(plugin).0, &note, ink) {
                                open = Some(Detail::Installed(plugin.name.clone()));
                            }
                        }
                    });
                }
                ui.add_space(20.);
            }
            if store.filter == Filter::All {
                page = heading(ui, "Marketplace", Some("View on GitHub  ↗"));
                if store.loading && store.list.is_empty() {
                    ui.label(RichText::new("Loading the marketplace…").size(12.5).color(theme::sub()));
                } else if !store.error.is_empty() {
                    ui.label(RichText::new(&store.error).size(12.5).color(theme::red()));
                    retry = ui.button("Try again").clicked();
                } else if offered.is_empty() {
                    ui.label(RichText::new("Nothing else matches").size(12.5).color(theme::sub()));
                }
                for row in offered.chunks(columns) {
                    ui.columns(columns, |panes| {
                        for (ui, item) in panes.iter_mut().zip(row) {
                            let busy = store.busy.as_ref() == Some(&item.name);
                            let note = if busy { "Installing…" } else { &item.short };
                            let ink = if busy { theme::amber() } else { theme::sub() };
                            let logo = store.logos.get(&item.id);
                            if card(ui, &item.id, logo, &item.name, note, ink) {
                                open = Some(Detail::Store((*item).clone()));
                            }
                        }
                    });
                }
            }
            ui.add_space(16.);
        });
        if page {
            self.browse(PAGE);
        }
        if retry {
            self.load_marketplace(true);
        }
        if open.is_some() {
            self.desktop.plugins.detail = open;
        }
    }

    pub(super) fn plugin_dialog(&mut self, ctx: &Context) {
        let Some(detail) = self.desktop.plugins.detail.take() else {
            return;
        };
        let mut task = None;
        let mut link = None;
        let mut close = false;
        let modal = Modal::new(Id::unique("plugin_dialog")).show(ctx, |ui| {
            ui.set_width(440.);
            match &detail {
                Detail::Store(item) => {
                    let logo = self.desktop.plugins.logos.get(&item.id);
                    card(ui, "title", logo, &item.name, &item.keywords.join(" · "), theme::sub());
                    ui.add_space(6.);
                    paragraph(ui, &item.description, theme::fg2());
                    ui.add_space(10.);
                    ui.label(RichText::new("What it adds").font(semi(12.5)));
                    for (name, runs) in &item.servers {
                        paragraph(ui, &format!("MCP server {name}: {runs}"), theme::fg2());
                    }
                    if item.skills > 0 {
                        let word = if item.skills == 1 { "skill" } else { "skills" };
                        paragraph(ui, &format!("{} {word}", item.skills), theme::fg2());
                    }
                    if item.hooks {
                        paragraph(ui, "Hooks, which run commands on this computer", theme::amber());
                    }
                    ui.add_space(8.);
                    paragraph(ui, &format!("From {}", item.source()), theme::sub());
                    paragraph(
                        ui,
                        "Plugins can run programs and read what you give Devin. Install the ones you trust.",
                        theme::sub(),
                    );
                    ui.add_space(12.);
                    ui.horizontal_wrapped(|ui| {
                        let label = RichText::new("Install for my account").color(theme::on_primary());
                        let install = Button::new(label).fill(theme::primary()).corner_radius(7);
                        let tip = "Also in Devin Cloud and on your other computers";
                        let account = ui.add(install).on_hover_text(tip).clicked();
                        if account || ui.button("This computer only").clicked() {
                            let mut args: Vec<String> =
                                ["plugins", "install", "--yes"].map(str::to_owned).into();
                            if !account {
                                args.push("--local".into());
                            }
                            args.push(item.source());
                            task = Some((item.name.clone(), args, format!("{} is installed", item.name)));
                        }
                        if !item.homepage.is_empty() && ui.button("Website").clicked() {
                            link = Some(item.homepage.clone());
                        }
                        close = ui.button("Cancel").clicked();
                    });
                }
                Detail::Installed(name) => {
                    let Some(plugin) = self.hub.plugins.iter().find(|p| p.name == *name) else {
                        close = true;
                        return;
                    };
                    let logo = self.desktop.plugins.logos.get(name);
                    card(ui, "title", logo, &plugin.title(), plugin.origin(), theme::sub());
                    ui.add_space(6.);
                    let mut facts = vec![format!("Status: {}", plugin.state.replace('_', " "))];
                    if !plugin.version.is_empty() {
                        facts.push(format!("Version {}", plugin.version));
                    }
                    if !plugin.source.is_empty() {
                        facts.push(format!("From {}", plugin.source));
                    }
                    if !plugin.contents.is_empty() {
                        facts.push(format!("Adds {}", plugin.contents));
                    }
                    for fact in facts {
                        paragraph(ui, &fact, theme::fg2());
                    }
                    if plugin.managed {
                        ui.add_space(6.);
                        let note = "Your organization manages this plugin, so it cannot be removed here.";
                        paragraph(ui, note, theme::sub());
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        if ui.button("Update").clicked() {
                            let args = ["plugins", "update", name].map(str::to_owned).into();
                            task = Some((name.clone(), args, format!("{name} is up to date")));
                        }
                        let remove = RichText::new("Remove").color(theme::red());
                        let tip = "Removes it from this computer, and from your account if it is there";
                        if !plugin.managed
                            && ui.add(Button::new(remove)).on_hover_text(tip).clicked()
                        {
                            let args = ["plugins", "remove", "--yes", name].map(str::to_owned).into();
                            task = Some((name.clone(), args, format!("{name} was removed")));
                        }
                        close = ui.button("Close").clicked();
                    });
                }
            }
        });
        if let Some(url) = link {
            self.browse(&url);
        } else if let Some((name, args, done)) = task {
            self.devin_task(&name, args, done);
        } else if !close && !modal.should_close() {
            self.desktop.plugins.detail = Some(detail);
        }
    }

    /// The form that adds an MCP server, above the list of servers.
    pub(super) fn add_server(&mut self, ui: &mut Ui) {
        let form = &mut self.desktop.plugins.new_server;
        if !form.open {
            if ui.button("Add a server").clicked() {
                form.open = true;
            }
            ui.add_space(10.);
            return;
        }
        let mut add = false;
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width() - 4.;
            ui.add(
                TextEdit::singleline(&mut form.name)
                    .id_salt("mcp_name")
                    .hint_text("Name, for example linear")
                    .desired_width(width.min(260.)),
            );
            ui.add_space(6.);
            ui.add(
                TextEdit::singleline(&mut form.address)
                    .id_salt("mcp_address")
                    .hint_text("https://… or a command such as npx -y some-server")
                    .desired_width(width),
            );
            ui.add_space(6.);
            ui.checkbox(&mut form.everywhere, "Use in every project");
            ui.add_space(6.);
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                if ui.button("Cancel").clicked() {
                    *form = NewServer::default();
                }
            });
        });
        ui.add_space(10.);
        if add {
            match form.command() {
                Ok(args) => {
                    let name = form.name.trim().to_owned();
                    *form = NewServer::default();
                    self.devin_task(&name, args, format!("{name} was added"));
                }
                Err(error) => self.notice = error,
            }
        }
    }

    pub(super) fn sign_in_server(&mut self, name: String) {
        let args = ["mcp", "login", &name].map(str::to_owned).into();
        self.notice = format!("Finish signing in to {name} in your browser.");
        self.devin_task(&name, args, format!("Signed in to {name}"));
    }

    pub(super) fn remove_server(&mut self, name: String, scope: &str) {
        let args = ["mcp", "remove", "--scope", scope, &name].map(str::to_owned).into();
        self.devin_task(&name, args, format!("{name} was removed"));
    }

    pub(super) fn hooks_page(&mut self, ui: &mut Ui) {
        let mut open = None;
        let about = "Commands that run when Devin starts a session, uses a tool or finishes. They come from hooks files and plugins.";
        paragraph(ui, about, theme::fg2());
        ui.add_space(12.);
        Self::tool_list(ui, "hooks", |ui| {
            if self.hub.hooks.is_empty() {
                paragraph(ui, "No hooks are set up for this project.", theme::sub());
            }
            for hook in &self.hub.hooks {
                if entry(ui, &hook.name, &hook.detail, &hook.path) {
                    open = Some(PathBuf::from(&hook.path));
                }
            }
        });
        if let Some(path) = open {
            self.open_file_in_editor(path);
        }
    }

    pub(super) fn subagents_page(&mut self, ui: &mut Ui) {
        let mut open = None;
        let about = "Helpers Devin can hand part of a task to. Add one as .devin/agents/<name>.md in the project.";
        paragraph(ui, about, theme::fg2());
        ui.add_space(12.);
        Self::tool_list(ui, "subagents", |ui| {
            if self.hub.subagents.is_empty() {
                paragraph(ui, "No custom subagents in this project.", theme::sub());
            }
            for agent in &self.hub.subagents {
                if entry(ui, &agent.name, &agent.detail, &agent.path) {
                    open = Some(PathBuf::from(&agent.path));
                }
            }
        });
        if let Some(path) = open {
            self.open_file_in_editor(path);
        }
    }
}

fn paragraph(ui: &mut Ui, text: &str, ink: Color32) {
    ui.add(Label::new(RichText::new(text).size(12.5).color(ink)).wrap());
}

fn heading(ui: &mut Ui, title: &str, link: Option<&str>) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    centered_label(ui, row.left_center(), title, semi(14.), theme::fg(), row.width());
    link.is_some_and(|link| {
        let r = rect(row.right_top() + vec2(-120., 3.), 120., 24.);
        let resp = hit(ui, r, "heading_link");
        let font = FontId::proportional(12.5);
        ui.painter()
            .text(r.center(), Align2::CENTER_CENTER, link, font, theme::primary());
        resp.clicked()
    })
}

fn card(
    ui: &mut Ui,
    id: &str,
    logo: Option<&TextureHandle>,
    title: &str,
    note: &str,
    ink: Color32,
) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
    let resp = hit(ui, row, &format!("plugin_{id}"));
    let tile = Rect::from_center_size(row.left_center() + vec2(24., 0.), Vec2::splat(36.));
    if let Some(logo) = logo {
        paint_logo(ui, logo, tile, 8);
    } else {
        ui.painter().rect_filled(tile, 8, theme::desktop_card());
        snapicon::paint(ui.painter(), tile.center(), Icon::Zap, 17., theme::fg2(), 0.);
    }
    let start = pos2(tile.right() + 10., row.center().y);
    let width = row.right() - start.x - 8.;
    centered_label(ui, start - vec2(0., 9.), title, semi(13.5), theme::fg(), width);
    let font = FontId::proportional(12.);
    centered_label(ui, start + vec2(0., 9.), note, font, ink, width);
    resp.clicked()
}

fn entry(ui: &mut Ui, name: &str, detail: &str, path: &str) -> bool {
    let mut open = false;
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).font(semi(13.5)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                open = !path.is_empty() && ui.small_button("Open file").clicked();
            });
        });
        for text in [detail, path] {
            if !text.is_empty() {
                paragraph(ui, text, theme::sub());
            }
        }
    });
    ui.add_space(8.);
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn listings_say_what_a_plugin_adds() {
        assert_eq!(parts("m-main/plugins/notion/logo.svg"), Some(("notion", "logo.svg")));
        assert_eq!(parts("m-main/plugins/../x"), None);
        assert_eq!(parts("m-main/README.md"), None);
        let manifest = json!({"displayName": "Notion", "description": "Long", "shortDescription": "Pages",
            "keywords": ["Productivity"], "mcpServers": {"notion": {"url": "https://mcp.notion.com"},
            "local": {"command": "npx", "args": ["-y", "x"]}}});
        let item = listing("notion", &manifest, &["logo.svg", "skills/a/SKILL.md", "hooks/h.json"]);
        assert_eq!((item.name.as_str(), item.short.as_str(), item.skills), ("Notion", "Pages", 1));
        assert!(item.hooks && item.matches("pages") && item.matches("productivity"));
        assert!(item.servers.contains(&("local".into(), "npx -y x".into())));
        assert_eq!(item.source(), "CognitionAI/devin-marketplace#plugins/notion");
        assert_eq!(item.logo, "notion.svg");
    }

    #[test]
    fn servers_are_added_by_address_or_command() {
        let server = |name: &str, address: &str| NewServer {
            name: name.into(),
            address: address.into(),
            everywhere: true,
            ..Default::default()
        };
        let web = server("linear", "https://mcp.linear.app/mcp").command().unwrap();
        assert_eq!(web.join(" "), "mcp add --scope user --url https://mcp.linear.app/mcp linear");
        let local = server("fs", r#"npx -y fs "C:\My Files""#).command().unwrap();
        assert_eq!(local[4..], ["fs", "--", "npx", "-y", "fs", r"C:\My Files"]);
        for (name, address) in [("--force", "npx a"), ("a b", "npx a"), ("ok", " ")] {
            assert!(server(name, address).command().is_err(), "{name}");
        }
    }

    #[test]
    #[ignore = "downloads the plugin marketplace"]
    fn live_marketplace_has_plugins_and_logos() {
        let dir = tempfile::tempdir().unwrap();
        let list = load(dir.path(), true).unwrap();
        assert!(list.len() > 100, "{}", list.len());
        let logos = list.iter().filter(|p| logo(&dir.path().join("logos").join(&p.logo)).is_some());
        let count = logos.count();
        assert!(count * 10 > list.len() * 9, "{count} of {}", list.len());
        assert_eq!(load(dir.path(), false).unwrap(), list);
    }
}
