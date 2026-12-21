//! Local CLI profiles and the file locations returned by their analysis.
use super::*;
use serde::Deserialize;
use std::path::Path;

#[derive(Clone, Copy)]
pub enum Profile {
    Review,
    Codemap,
}

impl Profile {
    pub fn agent_type(self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Codemap => "codemap",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Review => "Quick Review",
            Self::Codemap => "Codemaps",
        }
    }

    pub fn prompt(self, subject: &str) -> String {
        let task = match self {
            Self::Review => {
                r#"Review the staged and unstaged changes in the current Git workspace. Inspect the diff and relevant code. Report actionable defects with their impact and suggested fix. If there are no changes or no issues, say so. Otherwise return <REVIEW>{"title":"Summary","traces":[{"title":"Severity","locations":[{"path":"relative file path","lineNumber":1,"title":"Finding","description":"Impact and suggested fix"}]}]}</REVIEW> using one-based lines."#
            }
            Self::Codemap => {
                r#"Trace the requested behavior through this workspace. Return a <CODEMAP> JSON object with title, description and traces. Give each trace a title, description and ordered locations with path, one-based lineNumber, title and description. End with </CODEMAP>."#
            }
        };
        format!("{task}\nDo not change files.\nFocus: {subject}")
    }
}

pub struct Request {
    pub profile: Profile,
    pub subject: String,
}

impl App {
    pub fn analysis_dialog(&mut self, ctx: &Context) {
        let Some(request) = &mut self.desktop.analysis else {
            return;
        };
        let profile = request.profile;
        let mut run = false;
        let mut cancel = false;
        let dialog = Modal::new(Id::unique("local_analysis"))
            .frame(Frame::popup(&ctx.global_style()).inner_margin(18))
            .show(ctx, |ui| {
                motion::modal(ui, Id::unique("local_analysis_anim"));
                ui.set_width((ctx.content_rect().width() - 64.).clamp(240., 460.));
                ui.heading(profile.label());
                ui.add(Label::new(format!("Devin Local · {}", self.folder.display())).truncate())
                    .on_hover_text(self.folder.display().to_string());
                let hint = match profile {
                    Profile::Review => "Review staged and unstaged changes. Add an optional focus.",
                    Profile::Codemap => "What should the map trace through the code?",
                };
                ui.label(hint);
                let input = ui.add(
                    TextEdit::multiline(&mut request.subject)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                if ui.memory(|m| m.focused().is_none()) {
                    input.request_focus();
                }
                ui.horizontal(|ui| {
                    let enabled =
                        matches!(profile, Profile::Review) || !request.subject.trim().is_empty();
                    let label = match profile {
                        Profile::Review => "Review changes",
                        Profile::Codemap => "Generate map",
                    };
                    run = ui.add_enabled(enabled, Button::new(label)).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if run {
            let prompt = if request.subject.trim().is_empty() {
                "Review staged and unstaged changes.".to_owned()
            } else {
                request.subject.trim().to_owned()
            };
            match self.start_analysis(profile, prompt) {
                Ok(()) => self.desktop.analysis = None,
                Err(e) => self.notice = e,
            }
        } else if cancel || dialog.should_close() {
            self.desktop.analysis = None;
        }
    }

    pub fn open_location(&mut self, location: Location) {
        let result = location.workspace_path(&self.folder).and_then(|path| {
            self.editor
                .open_location(path, location.line_number)
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => self.goto_view(View::Split),
            Err(error) => self.notice = error,
        }
    }
}

#[derive(Deserialize)]
struct Report {
    title: String,
    #[serde(default)]
    description: String,
    traces: Vec<Trace>,
}

#[derive(Deserialize)]
struct Trace {
    title: String,
    #[serde(default)]
    description: String,
    locations: Vec<Location>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    title: String,
    path: PathBuf,
    line_number: usize,
    #[serde(default)]
    description: String,
}

impl Location {
    fn workspace_path(&self, folder: &Path) -> Result<PathBuf, String> {
        let root = folder.canonicalize().map_err(|e| e.to_string())?;
        let path = folder
            .join(&self.path)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !path.starts_with(root) || !path.is_file() {
            return Err("This reference is outside the workspace or is not a file.".into());
        }
        Ok(path)
    }
}

impl Report {
    fn parse(profile: Profile, body: &str) -> Option<Self> {
        let (open, close) = match profile {
            Profile::Review => ("<REVIEW>", "</REVIEW>"),
            Profile::Codemap => ("<CODEMAP>", "</CODEMAP>"),
        };
        let (_, rest) = body.split_once(open)?;
        let (json, _) = rest.split_once(close)?;
        let report: Self = serde_json::from_str(json).ok()?;
        if report.traces.is_empty()
            || report.traces.iter().any(|trace| {
                trace.locations.is_empty()
                    || trace
                        .locations
                        .iter()
                        .any(|loc| loc.line_number == 0 || loc.path.as_os_str().is_empty())
            })
        {
            return None;
        }
        Some(report)
    }
}

pub fn show(ui: &mut Ui, profile: Profile, body: &str, selected: &mut Option<Location>) -> bool {
    let Some(report) = Report::parse(profile, body) else {
        return false;
    };
    Frame::new()
        .fill(theme::surface())
        .stroke(Stroke::new(1., theme::border_subtle()))
        .corner_radius(12)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(report.title).font(semi(16.)));
            if !report.description.is_empty() {
                ui.label(report.description);
            }
            for trace in report.traces {
                ui.add_space(6.);
                ui.separator();
                ui.label(RichText::new(trace.title).font(semi(14.)));
                if !trace.description.is_empty() {
                    ui.label(trace.description);
                }
                for (i, location) in trace.locations.into_iter().enumerate() {
                    let title = match profile {
                        Profile::Review => location.title.clone(),
                        Profile::Codemap => format!("{}. {}", i + 1, location.title),
                    };
                    ui.label(RichText::new(title).font(semi(13.)));
                    let reference = format!("{}:{}", location.path.display(), location.line_number);
                    let clicked = ui
                        .link(reference)
                        .on_hover_text("Open in split editor")
                        .clicked();
                    if !location.description.is_empty() {
                        ui.label(&location.description);
                    }
                    if clicked {
                        *selected = Some(location);
                    }
                    ui.add_space(4.);
                }
            }
            ui.collapsing("Original response", |ui| {
                ui.label(body);
            });
        });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specialized_request_preserves_the_user_message_and_renders_streamed_results() {
        use crate::agent::{Backend, Chat, ChatItem};
        use serde_json::json;
        let mut chat = Chat::new(Backend::Analysis(Profile::Codemap), None, "Codemaps".into());
        chat.pending = "Startup".into();
        let folder = Path::new(".");
        let requests = chat
            .handle(json!({"id":2,"result":{"sessionId":"map"}}), folder)
            .unwrap();
        let query = requests[0]["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(query.contains("<CODEMAP>") && query.contains("Startup"));
        assert!(matches!(&chat.items[0],ChatItem::User(body) if body=="Startup"));
        for chunk in [
            "<CODEMAP>",
            r#"{"title":"Startup","traces":[{"title":"Boot","locations":[{"path":"main.rs","lineNumber":1,"title":"Start"}]}]}"#,
            "</CODEMAP>",
        ] {
            let update = json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":chunk}});
            chat.handle(
                json!({"method":"session/update","params":{"update":update}}),
                folder,
            )
            .unwrap();
        }
        let ChatItem::Assistant(body) = &chat.items[1] else {
            panic!("missing answer")
        };
        let report = Report::parse(Profile::Codemap, body).unwrap();
        assert_eq!(report.traces[0].locations[0].path, Path::new("main.rs"));
    }

    #[test]
    fn map_and_review_support_relative_and_absolute_locations_but_stay_in_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("workspace");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("lib.rs");
        fs::write(&path, "first\nsecond").unwrap();
        fs::write(dir.path().join("outside"), "outside").unwrap();
        let json = r#"{"title":"Map","traces":[{"title":"Trace","locations":[{"path":"lib.rs","lineNumber":2,"title":"Call"}]}]}"#;
        let map = Report::parse(
            Profile::Codemap,
            &format!("<PLAN>plan</PLAN><CODEMAP>{json}</CODEMAP>"),
        )
        .unwrap();
        let mut loc = map
            .traces
            .into_iter()
            .next()
            .unwrap()
            .locations
            .pop()
            .unwrap();
        assert_eq!(
            loc.workspace_path(&folder).unwrap(),
            path.canonicalize().unwrap()
        );
        loc.path = path;
        assert!(loc.workspace_path(&folder).is_ok());
        loc.path = "../outside".into();
        assert!(loc.workspace_path(&folder).is_err());
        assert!(Report::parse(Profile::Review, &format!("<REVIEW>{json}</REVIEW>")).is_some());
        assert!(Report::parse(Profile::Codemap, "<CODEMAP>{").is_none());
        assert!(Report::parse(Profile::Review, "No issues").is_none());
    }
}
