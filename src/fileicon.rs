//! File, folder and language logos from Material Icon Theme (MIT). The same pack becomes the icon
//! theme of the IDE view. `scripts/generate_fileicons.py` makes it.
use super::*;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Read},
    path::Path,
    sync::OnceLock,
};

const PACK: &[u8] = include_bytes!("../assets/file-icons.json.gz");
const LICENSE: &str = include_str!("../assets/MATERIAL-ICON-THEME-LICENSE");
/// The id of the icon theme in the IDE view.
pub const THEME: &str = "revin-material-icons";

type Names = HashMap<String, String>;

/// Which icon a name gets. Every key is in lower case.
struct Rules {
    files: Names,
    extensions: Names,
    languages: Names,
    folders: Names,
}

struct Icons {
    dark: Rules,
    /// Only what differs on a light background.
    light: Rules,
    svg: Names,
}

fn unpack() -> Value {
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(PACK)
        .read_to_end(&mut raw)
        .expect("the bundled icons are complete");
    serde_json::from_slice(&raw).expect("the bundled icons are valid")
}

fn icons() -> &'static Icons {
    static ICONS: OnceLock<Icons> = OnceLock::new();
    ICONS.get_or_init(|| {
        let pack = unpack();
        let names = |from: &Value, lower: bool| -> Names {
            let all = from.as_object().into_iter().flatten();
            all.filter_map(|(key, value)| {
                let key = if lower { key.to_lowercase() } else { key.clone() };
                Some((key, value.as_str()?.to_owned()))
            })
            .collect()
        };
        let rules = |from: &Value| Rules {
            files: names(&from["fileNames"], true),
            extensions: names(&from["fileExtensions"], true),
            languages: names(&from["languageIds"], true),
            folders: names(&from["folderNames"], true),
        };
        Icons {
            dark: rules(&pack["theme"]),
            light: rules(&pack["theme"]["light"]),
            svg: names(&pack["icons"], false),
        }
    })
}

/// The dark icon, or its light twin when the background is light and there is one.
fn pick(light: bool, find: impl Fn(&Rules) -> Option<&String>) -> Option<&'static str> {
    let icons = icons();
    let find = |rules: &'static Rules| find(rules).map(String::as_str);
    light.then(|| find(&icons.light)).flatten().or_else(|| find(&icons.dark))
}

fn file(path: &str, light: bool) -> &'static str {
    let path = path.replace('\\', "/").to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    // Some rules name the folder too, such as ".github/funding.yml".
    let with_folder = path.rmatch_indices('/').nth(1).map_or(path.as_str(), |(at, _)| &path[at + 1..]);
    pick(light, |rules| {
        // The longest ending wins: "a.test.ts" is a test before it is TypeScript.
        let endings = name.match_indices('.').map(|(at, _)| &name[at + 1..]);
        [with_folder, name]
            .into_iter()
            .find_map(|name| rules.files.get(name))
            .or_else(|| endings.clone().find_map(|ending| rules.extensions.get(ending)))
            .or_else(|| endings.clone().find_map(|ending| rules.languages.get(ending)))
    })
    .unwrap_or("file")
}

fn folder(name: &str, open: bool, light: bool) -> String {
    let name = name.to_lowercase();
    let found = pick(light, |rules| rules.folders.get(&name)).unwrap_or("folder");
    let opened = match found.strip_suffix("_light") {
        Some(base) => format!("{base}-open_light"),
        None => format!("{found}-open"),
    };
    if open && icons().svg.contains_key(&opened) { opened } else { found.to_owned() }
}

/// The logo of a language as people name it after ``` in Markdown.
fn language(name: &str, light: bool) -> Option<&'static str> {
    let name = name.split([',', ' ', '{', ':']).next().unwrap_or_default().to_lowercase();
    let name = match name.as_str() {
        "shell" | "console" | "terminal" | "shellsession" => "sh",
        "c#" => "csharp",
        "f#" => "fsharp",
        "golang" => "go",
        "kotlin" => "kt",
        "docker" => "dockerfile",
        "make" => "makefile",
        "text" | "plain" => "plaintext",
        name => name,
    };
    pick(light, |rules| rules.languages.get(name).or_else(|| rules.extensions.get(name)))
}

/// The logo of the program that a shell command starts.
fn program(command: &str) -> Option<&'static str> {
    let words = command.split_whitespace();
    // Variables in front of a command are not the command.
    let first = words.map(|word| word.trim_matches(['"', '\'', ','])).find(|word| !word.contains('='))?;
    let first = first.rsplit(['/', '\\']).next()?.to_lowercase();
    let first = first.strip_suffix(".exe").or(first.strip_suffix(".cmd")).unwrap_or(&first);
    Some(match first {
        "cargo" | "rustc" | "rustup" | "rustfmt" => "rust",
        "npm" | "npx" => "npm",
        "node" => "nodejs",
        "python" | "python3" | "py" | "pip" | "pip3" | "pytest" => "python",
        "uv" | "uvx" => "uv",
        "docker" | "docker-compose" | "podman" => "docker",
        "go" | "gofmt" => "go",
        "bun" | "bunx" => "bun",
        "tsc" | "tsx" => "typescript",
        "make" => "makefile",
        "java" | "javac" => "java",
        "mvn" => "maven",
        "gradlew" => "gradle",
        "ruby" | "gem" | "bundle" => "ruby",
        "php" | "composer" => "php",
        "dotnet" => "csharp",
        "kubectl" | "helm" => "kubernetes",
        "pwsh" => "powershell",
        "yarn" | "pnpm" | "deno" | "gradle" | "cmake" | "powershell" | "terraform" | "vercel" | "vite" | "jest"
        | "eslint" | "prettier" => icons().svg.get_key_value(first)?.0,
        _ => return None,
    })
}

pub(crate) fn raster(svg: &str, side: u32) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(side, side)?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let shift = |length: f32| (side as f32 - length * scale) * 0.5;
    let place = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate(shift(size.width()), shift(size.height()));
    resvg::render(&tree, place, &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied([side as usize; 2], pixmap.data()))
}

/// Each icon is drawn once for its size and dropped when it was not shown for a while.
fn paint(ui: &Ui, center: Pos2, side: f32, name: &str) {
    let ctx = ui.ctx();
    let scale = ctx.pixels_per_point();
    let pixels = (side * scale).round().clamp(8., 128.) as u32;
    let id = Id::unique(("file_icon", name, pixels));
    let known = ctx.data(|data| data.get_temp::<TextureHandle>(id));
    let Some(texture) = known.or_else(|| {
        let image = raster(icons().svg.get(name)?, pixels)?;
        let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        Some(texture)
    }) else {
        return;
    };
    // On whole pixels, or small logos look soft.
    let side = pixels as f32 / scale;
    let corner = center - Vec2::splat(side * 0.5);
    let corner = pos2((corner.x * scale).round() / scale, (corner.y * scale).round() / scale);
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    ui.painter().image(texture.id(), rect(corner, side, side), whole, Color32::WHITE);
}

pub fn paint_file(ui: &Ui, center: Pos2, side: f32, path: &str) {
    let name = file(path, theme::is_light());
    if name == "file" {
        crate::snapicon::paint(ui.painter(), center, crate::snapicon::Icon::FileText, side, theme::fg2(), 0.);
    } else {
        paint(ui, center, side, name);
    }
}

pub fn paint_folder(ui: &Ui, center: Pos2, side: f32, name: &str, open: bool) {
    let name = folder(name, open, theme::is_light());
    if matches!(name.as_str(), "folder" | "folder-open") {
        use crate::snapicon::{self, Icon};
        snapicon::paint(ui.painter(), center, if open { Icon::FolderOpen } else { Icon::Folder }, side, theme::primary(), 0.);
    } else {
        paint(ui, center, side, &name);
    }
}

/// Takes room for a language's logo in a row. Nothing happens for an unknown one.
pub fn show_language(ui: &mut Ui, name: &str, side: f32) {
    if let Some(icon) = language(name, theme::is_light()) {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        paint(ui, r.center(), side, icon);
    }
}

pub fn show_file(ui: &mut Ui, path: &str, side: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    paint_file(ui, r.center(), side, path);
}

/// `false` when the program has no logo.
pub fn paint_program(ui: &Ui, center: Pos2, side: f32, command: &str) -> bool {
    let icon = program(command);
    if let Some(icon) = icon {
        paint(ui, center, side, icon);
    }
    icon.is_some()
}

/// Writes the icons as an extension for the IDE view. Returns its folder name and version.
pub fn write_extension(extensions: &Path) -> io::Result<(String, String)> {
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&(PACK, 3), &mut hash);
    let version = format!("1.0.{}", std::hash::Hasher::finish(&hash) % 1_000_000);
    let name = format!("revin.{THEME}-{version}");
    let folder = extensions.join(&name);
    let manifest = folder.join("package.json");
    // The manifest comes last, so it stands for a complete folder.
    if manifest.is_file() {
        return Ok((name, version));
    }
    let mut pack = unpack();
    let images = folder.join("icons");
    fs::create_dir_all(&images)?;
    let mut definitions = serde_json::Map::new();
    for (icon, svg) in pack["icons"].as_object().into_iter().flatten() {
        fs::write(images.join(format!("{icon}.svg")), svg.as_str().unwrap_or_default())?;
        definitions.insert(icon.clone(), json!({ "iconPath": format!("./icons/{icon}.svg") }));
    }
    pack["theme"]["iconDefinitions"] = Value::Object(definitions);
    // RSCode ignores whole names, but it takes ".npmrc" for a file that ends in "npmrc".
    let names = pack["theme"]["fileNames"].as_object().cloned().unwrap_or_default();
    if let Some(endings) = pack["theme"]["fileExtensions"].as_object_mut() {
        for (name, icon) in names {
            if let Some(ending) = name.strip_prefix('.').filter(|ending| !ending.contains('/')) {
                endings.insert(ending.to_lowercase(), icon);
            }
        }
    }
    fs::write(folder.join("icons.json"), pack["theme"].to_string())?;
    fs::write(folder.join("LICENSE"), LICENSE)?;
    let about = json!({
        "name": THEME,
        "displayName": "Material Icons for Revin",
        "description": "The icons of Material Icon Theme, by Material Extensions (MIT).",
        "publisher": "revin",
        "version": version,
        "engines": { "vscode": "^1.55.0" },
        "categories": ["Themes"],
        "contributes": {
            "iconThemes": [{ "id": THEME, "label": "Material Icons (Revin)", "path": "./icons.json" }]
        }
    });
    fs::write(manifest, about.to_string())?;
    Ok((name, version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_get_the_icon_of_the_theme() {
        for (path, icon) in [
            ("src/main.rs", "rust"),
            ("C:\\app\\Index.TSX", "react_ts"),
            ("a/b.test.ts", "test-ts"),
            ("package.json", "nodejs"),
            ("Dockerfile", "docker"),
            ("AGENTS.md", "agent"),
            ("notes.unknown", "file"),
            ("noending", "file"),
            ("", "file"),
        ] {
            assert_eq!(file(path, false), icon, "{path}");
        }
        assert_eq!(folder("src", false, false), "folder-src");
        assert_eq!(folder("SRC", true, false), "folder-src-open");
        assert_eq!(folder("whatever", true, false), "folder-open");
        for (name, icon) in [("Rust", "rust"), ("rust,no_run", "rust"), ("shell", "console"), ("c#", "csharp")] {
            assert_eq!(language(name, false), Some(icon), "{name}");
        }
        assert_eq!(language("", false), None);
        for (command, icon) in [
            ("cargo test", Some("rust")),
            ("NODE_ENV=x npm.cmd run build", Some("npm")),
            ("\"C:/Python/python.exe\" a.py", Some("python")),
            ("pnpm i", Some("pnpm")),
            ("cargo, npm", Some("rust")),
            ("ls -la", None),
            ("", None),
        ] {
            assert_eq!(program(command), icon, "{command}");
        }
    }

    #[test]
    fn every_name_leads_to_an_icon_that_draws() {
        let icons = icons();
        for rules in [&icons.dark, &icons.light] {
            for names in [&rules.files, &rules.extensions, &rules.languages, &rules.folders] {
                for icon in names.values() {
                    assert!(icons.svg.contains_key(icon), "{icon}");
                }
            }
        }
        for (name, svg) in &icons.svg {
            let image = raster(svg, 16).unwrap_or_else(|| panic!("{name}"));
            assert!(image.pixels().iter().any(|pixel| pixel.a() > 0), "{name}");
        }
        for name in ["rust", "npm", "nodejs", "python", "uv", "docker", "go", "bun", "typescript", "makefile", "java",
            "maven", "gradle", "ruby", "php", "csharp", "kubernetes", "powershell", "file", "folder"] {
            assert!(icons.svg.contains_key(name), "{name}");
        }
    }

    #[test]
    fn the_ide_gets_a_complete_icon_theme_once() {
        let home = tempfile::tempdir().unwrap();
        let (name, _) = write_extension(home.path()).unwrap();
        let folder = home.path().join(&name);
        let read = |name: &str| -> Value {
            serde_json::from_str(&fs::read_to_string(folder.join(name)).unwrap()).unwrap()
        };
        assert_eq!(read("package.json")["contributes"]["iconThemes"][0]["id"], THEME);
        let theme = read("icons.json");
        let all = theme["iconDefinitions"].as_object().unwrap();
        assert!(all.values().all(|icon| folder.join(icon["iconPath"].as_str().unwrap()).is_file()));
        assert_eq!(theme["fileExtensions"]["npmrc"], theme["fileNames"][".npmrc"]);
        assert!(all.contains_key(theme["fileExtensions"]["rs"].as_str().unwrap()));
        fs::remove_file(folder.join("icons/rust.svg")).unwrap();
        write_extension(home.path()).unwrap();
        assert!(!folder.join("icons/rust.svg").exists());
    }
}
