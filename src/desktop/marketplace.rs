use super::*;
use std::{io, path::Path};

const SERVICE: &str = "extensions.gallery.serviceUrl";
const OPEN_VSX: &str = "https://open-vsx.org/vscode/gallery";

#[derive(Default)]
pub(super) struct Gallery {
    saved: Option<String>,
    draft: String,
    error: Option<String>,
}

fn service_url(value: &str) -> Option<&str> {
    let value = value.trim().trim_end_matches('/');
    let url = url::Url::parse(value).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let secure = value.starts_with("https://") || (local && value.starts_with("http://"));
    (secure
        && url.has_host()
        && !value.contains(['@', '\\', '?', '#'])
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && !value.contains(":///"))
    .then_some(value)
}

impl Gallery {
    fn load(&mut self, path: &Path) {
        match ide::read_settings(path) {
            Ok(settings) => {
                self.draft = settings
                    .get(SERVICE)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .into();
                self.saved = Some(self.draft.clone());
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Could not read Devin IDE settings. {e}")),
        }
    }

    fn save(&mut self, path: &Path) -> io::Result<()> {
        let mut settings = ide::read_settings(path)?;
        let current = settings
            .get(SERVICE)
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if self.saved.as_deref() != Some(current) {
            return Err(io::Error::other(
                "The gallery changed in Devin IDE. Reload to see the new URL.",
            ));
        }
        if self.draft.trim().is_empty() {
            settings.remove(SERVICE);
            self.draft.clear();
        } else {
            let value = service_url(&self.draft).ok_or_else(|| {
                io::Error::other("Enter an HTTPS gallery URL or use HTTP on localhost.")
            })?;
            settings.insert(SERVICE.into(), value.into());
            self.draft = value.to_owned();
        }
        store::save_json(path, &settings)?;
        self.saved = Some(self.draft.clone());
        Ok(())
    }
}

impl App {
    pub(super) fn marketplace_settings(&mut self, ui: &mut Ui) {
        let path = ide::rscode_base_dir().join("rscode-data/User/settings.json");
        let gallery = &mut self.desktop.gallery;
        if gallery.saved.is_none() && gallery.error.is_none() {
            gallery.load(&path);
        }
        let fill = theme::tint(12);
        ui.label("Marketplace extension gallery service URL");
        ui.label(
            RichText::new("Base URL for marketplace search results. Restart Devin IDE to use the new marketplace. Clear to restore the configured stores.")
                .size(13.)
                .color(theme::fg2()),
        );
        let input = ui.add_enabled(
            gallery.saved.is_some(),
            TextEdit::singleline(&mut gallery.draft)
                .desired_width(f32::INFINITY)
                .hint_text(OPEN_VSX)
                .background_color(fill)
                .margin(Margin::symmetric(10, 6)),
        );
        if input.changed() {
            gallery.error = None;
        }
        let changed = gallery.saved.as_ref().is_some_and(|s| s != &gallery.draft);
        let submit = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(12.);
        ui.label("Marketplace gallery item URL");
        let (browse, plugins) = ui
            .horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Derived from the service URL.")
                        .size(13.)
                        .color(theme::fg2()),
                );
                (
                    ui.link("Browse extensions").clicked(),
                    ui.link("Manage plugins").clicked(),
                )
            })
            .inner;
        let item = service_url(&gallery.draft)
            .and_then(|s| s.strip_suffix("/gallery"))
            .map(|base| format!("{base}/item"))
            .unwrap_or_default();
        let hint = if gallery.draft.is_empty() {
            "https://open-vsx.org/vscode/item"
        } else {
            "Unavailable for this gallery"
        };
        ui.add(
            TextEdit::singleline(&mut item.as_str())
                .desired_width(f32::INFINITY)
                .hint_text(hint)
                .background_color(fill)
                .margin(Margin::symmetric(10, 6)),
        );
        if changed || gallery.error.is_some() {
            ui.horizontal_wrapped(|ui| {
                if changed && (ui.button("Apply").clicked() || submit) {
                    gallery.error = gallery.save(&path).err().map(|e| e.to_string());
                }
                if ui.button("Reload").clicked() {
                    gallery.load(&path);
                }
            });
        }
        if let Some(error) = &gallery.error {
            ui.colored_label(theme::amber(), error);
        }
        if browse {
            self.open_editor_mode(ide::IdeEngine::RsCode);
            self.ide.open_extensions();
        } else if plugins {
            self.open_tools(ToolsTab::Plugins);
        }
    }
}

#[test]
fn gallery_override_preserves_other_settings_and_detects_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("User/settings.json");
    let mut gallery = Gallery::default();
    gallery.load(&path);
    for invalid in ["http://example.org", "https://", "https://user@example.org"] {
        gallery.draft = invalid.into();
        assert!(gallery.save(&path).is_err());
    }
    gallery.draft = "https://example.org/gallery/".into();
    gallery.save(&path).unwrap();
    ide::seed_rscode_settings(dir.path()).unwrap();
    let mut settings = ide::read_settings(&path).unwrap();
    assert_eq!(settings[SERVICE], "https://example.org/gallery");
    settings.insert(SERVICE.into(), OPEN_VSX.into());
    store::save_json(&path, &settings).unwrap();
    gallery.draft.clear();
    assert!(gallery.save(&path).is_err());
    gallery.load(&path);
    gallery.draft.clear();
    gallery.save(&path).unwrap();
    settings.remove(SERVICE);
    assert_eq!(ide::read_settings(&path).unwrap(), settings);

    let jsonc = "{\n // Managed by RSCode\n}";
    fs::write(&path, jsonc).unwrap();
    ide::seed_rscode_settings(dir.path()).unwrap();
    assert!(gallery.save(&path).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), jsonc);
}
