//! One pull request in Review: description, checks and the diff of each file.
use super::*;
use cloud::CloudPr;
use serde_json::Value;
use snapicon::Icon;
use std::{
    collections::HashSet,
    sync::mpsc::{self, Receiver},
};

/// Long diffs stay readable on GitHub; here each file shows at most this many lines.
const MAX_LINES: usize = 600;
const LINE: f32 = 18.;

#[derive(Debug, PartialEq)]
struct ChangedFile {
    path: String,
    status: String,
    added: u64,
    removed: u64,
    patch: Vec<String>,
}

#[derive(Debug, PartialEq)]
struct Check {
    name: String,
    /// `None` while the check is still running.
    passed: Option<bool>,
}

struct Detail {
    pr: CloudPr,
    body: String,
    branch: String,
    base: String,
    commits: u64,
    added: u64,
    removed: u64,
    files: Vec<ChangedFile>,
    checks: Vec<Check>,
}

#[derive(Default)]
pub struct PullRequests {
    url: String,
    detail: Option<Result<Detail, String>>,
    rx: Option<Receiver<Result<Detail, String>>>,
    open: HashSet<String>,
}

/// "owner/repo" and number from a github.com pull request URL.
pub fn parse_url(url: &str) -> Option<(String, u64)> {
    let path = url.trim().split_once("github.com/")?.1;
    let mut parts = path.split(['/', '?', '#']);
    let (owner, repo) = (parts.next()?, parts.next()?);
    let number = (parts.next()? == "pull").then(|| parts.next())??.parse().ok()?;
    let valid = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    (valid(owner) && valid(repo)).then(|| (format!("{owner}/{repo}"), number))
}

fn parse_files(v: &Value) -> Vec<ChangedFile> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(ChangedFile {
                path: f["filename"].as_str()?.to_owned(),
                status: f["status"].as_str().unwrap_or_default().to_owned(),
                added: f["additions"].as_u64().unwrap_or(0),
                removed: f["deletions"].as_u64().unwrap_or(0),
                patch: f["patch"]
                    .as_str()
                    .unwrap_or_default()
                    .lines()
                    .map(|line| line.replace('\t', "    "))
                    .collect(),
            })
        })
        .collect()
}

/// Failed checks first, then running ones. A rerun replaces the earlier result of the same name.
fn parse_checks(v: &Value) -> Vec<Check> {
    let mut seen = HashSet::new();
    let mut checks: Vec<Check> = v["check_runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = c["name"].as_str()?;
            seen.insert(name.to_owned()).then(|| Check {
                name: name.to_owned(),
                passed: c["conclusion"]
                    .as_str()
                    .map(|c| matches!(c, "success" | "neutral" | "skipped")),
            })
        })
        .collect();
    checks.sort_by_key(|c| match c.passed {
        Some(false) => 0,
        None => 1,
        Some(true) => 2,
    });
    checks
}

fn fetch(slug: &str, number: u64) -> Result<Detail, String> {
    let base = format!("/repos/{slug}/pulls/{number}");
    let api = github::Api::new()?;
    let v = api.get(&base)?;
    let pr = github::parse_pr(&v).ok_or("GitHub returned an unexpected pull request.")?;
    let files = parse_files(&api.get(&format!("{base}/files?per_page=100"))?);
    // Checks are optional: a token without that scope can still read the rest.
    let checks = v["head"]["sha"]
        .as_str()
        .and_then(|sha| api.get(&format!("/repos/{slug}/commits/{sha}/check-runs?per_page=100")).ok())
        .map(|v| parse_checks(&v))
        .unwrap_or_default();
    Ok(Detail {
        body: v["body"].as_str().unwrap_or_default().trim().to_owned(),
        branch: v["head"]["ref"].as_str().unwrap_or_default().to_owned(),
        base: v["base"]["ref"].as_str().unwrap_or_default().to_owned(),
        commits: v["commits"].as_u64().unwrap_or(0),
        added: v["additions"].as_u64().unwrap_or(0),
        removed: v["deletions"].as_u64().unwrap_or(0),
        pr,
        files,
        checks,
    })
}

impl PullRequests {
    /// Load `url` once. Choosing another pull request drops the earlier request.
    pub fn select(&mut self, ctx: &Context, url: &str) {
        if self.url == url {
            return;
        }
        self.url = url.to_owned();
        self.detail = None;
        self.open.clear();
        let Some((slug, number)) = parse_url(url) else {
            self.rx = None;
            self.detail = Some(Err("This is not a GitHub pull request link.".into()));
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fetch(&slug, number));
            ctx.request_repaint();
        });
    }

    pub fn reload(&mut self) {
        self.url.clear();
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.rx
            && let Ok(result) = rx.try_recv()
        {
            if let Ok(detail) = &result
                && detail.files.len() <= 3
            {
                self.open.extend(detail.files.iter().map(|f| f.path.clone()));
            }
            self.detail = Some(result);
            self.rx = None;
        }
    }

    /// The pull request behind a pasted link that is not in the list.
    pub fn loaded(&mut self) -> Option<CloudPr> {
        self.poll();
        match &self.detail {
            Some(Ok(detail)) => Some(detail.pr.clone()),
            _ => None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.poll();
        let detail = match &self.detail {
            None => {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(18.).color(theme::primary()));
                    ui.label(RichText::new("Loading changes").size(13.).color(theme::sub()));
                });
                return;
            }
            Some(Err(error)) => {
                ui.label(RichText::new(error).size(13.).color(theme::amber()));
                return;
            }
            Some(Ok(detail)) => detail,
        };
        ui.horizontal_wrapped(|ui| {
            let text = |s: String| RichText::new(s).size(12.5).color(theme::fg2());
            ui.label(text(format!("{} into {}", detail.branch, detail.base)));
            ui.label(text(format!("{} commits", detail.commits)));
            ui.label(text(format!("{} files", detail.files.len())));
            ui.label(RichText::new(format!("+{}", detail.added)).size(12.5).color(theme::green()));
            ui.label(RichText::new(format!("-{}", detail.removed)).size(12.5).color(theme::red()));
        });
        if !detail.body.is_empty() {
            heading(ui, "Description");
            chat_markdown::show(ui, &detail.body, theme::fg());
        }
        if !detail.checks.is_empty() {
            let failed = detail.checks.iter().filter(|c| c.passed == Some(false)).count();
            let running = detail.checks.iter().filter(|c| c.passed.is_none()).count();
            heading(
                ui,
                &if failed > 0 {
                    format!("Checks · {failed} failed")
                } else if running > 0 {
                    format!("Checks · {running} running")
                } else {
                    format!("Checks · {} passed", detail.checks.len())
                },
            );
            for check in detail.checks.iter().take(12) {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                let (icon, ink, word) = match check.passed {
                    Some(true) => (Icon::Check, theme::green(), "Passed"),
                    Some(false) => (Icon::Close, theme::red(), "Failed"),
                    None => (Icon::Clock, theme::amber(), "Running"),
                };
                snapicon::paint(ui.painter(), pos2(r.left() + 8., r.center().y), icon, 12., ink, 0.);
                centered_label(
                    ui,
                    pos2(r.left() + 24., r.center().y),
                    &check.name,
                    FontId::proportional(13.),
                    theme::fg(),
                    r.width() - 100.,
                );
                ui.painter().text(
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    word,
                    FontId::proportional(12.),
                    ink,
                );
            }
        }
        heading(ui, "Files");
        for file in &detail.files {
            if file_row(ui, file, self.open.contains(&file.path)) && !self.open.remove(&file.path) {
                self.open.insert(file.path.clone());
            }
            if self.open.contains(&file.path) {
                diff(ui, file);
            }
            ui.add_space(4.);
        }
        ui.add_space(24.);
    }
}

fn heading(ui: &mut Ui, label: &str) {
    ui.add_space(18.);
    ui.label(RichText::new(label).font(semi(13.)).color(theme::fg()));
    ui.add_space(4.);
}

fn code() -> FontId {
    FontId::new(12., FontFamily::Name("code".into()))
}

fn file_row(ui: &mut Ui, file: &ChangedFile, open: bool) -> bool {
    let (r, resp) = hover_row(ui, 32.);
    ui.painter()
        .rect_stroke(r, 8, Stroke::new(1., theme::border_subtle()), StrokeKind::Inside);
    let y = r.center().y;
    let dir = chat::chevron_dir(ui, &resp, open);
    art::chevron(ui.painter(), pos2(r.left() + 14., y), dir, theme::sub());
    let mut end = r.right() - 12.;
    for (text, ink) in [
        (format!("-{}", file.removed), theme::red()),
        (format!("+{}", file.added), theme::green()),
    ] {
        let shown = ui.painter().text(pos2(end, y), Align2::RIGHT_CENTER, text, code(), ink);
        end = shown.left() - 8.;
    }
    let label = match file.status.as_str() {
        "added" | "removed" | "renamed" => format!("{} ({})", file.path, file.status),
        _ => file.path.clone(),
    };
    fileicon::paint_file(ui, pos2(r.left() + 34., y), 15., &file.path);
    centered_label(ui, pos2(r.left() + 48., y), &label, code(), theme::fg(), end - r.left() - 60.);
    resp.on_hover_text(&file.path).clicked()
}

fn diff(ui: &mut Ui, file: &ChangedFile) {
    if file.patch.is_empty() {
        ui.label(
            RichText::new("No text diff for this file.")
                .size(12.5)
                .color(theme::sub()),
        );
        return;
    }
    let shown = file.patch.len().min(MAX_LINES);
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), shown as f32 * LINE + 8.),
        Sense::hover(),
    );
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 8, theme::surface_alt().gamma_multiply(0.6));
    let clip = ui.clip_rect();
    let first = ((clip.top() - r.top()) / LINE).floor().max(0.) as usize;
    let last = (((clip.bottom() - r.top()) / LINE).ceil().max(0.) as usize).min(shown);
    for (i, line) in file.patch.iter().enumerate().take(last).skip(first) {
        let row = rect(pos2(r.left(), r.top() + 4. + i as f32 * LINE), r.width(), LINE);
        let ink = match line.as_bytes().first() {
            Some(b'+') => {
                p.rect_filled(row, 0, theme::green().gamma_multiply(0.13));
                theme::fg()
            }
            Some(b'-') => {
                p.rect_filled(row, 0, theme::red().gamma_multiply(0.13));
                theme::fg2()
            }
            Some(b'@') => theme::primary(),
            _ => theme::fg2(),
        };
        p.text(
            pos2(row.left() + 10., row.center().y),
            Align2::LEFT_CENTER,
            line,
            code(),
            ink,
        );
    }
    if file.patch.len() > shown {
        ui.label(
            RichText::new(format!("{} more lines on GitHub", file.patch.len() - shown))
                .size(12.)
                .color(theme::sub()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_github_pull_request_links_are_accepted() {
        let expected = Some(("org/my.repo".to_owned(), 12));
        assert_eq!(parse_url("https://github.com/org/my.repo/pull/12"), expected);
        assert_eq!(parse_url(" https://github.com/org/my.repo/pull/12/files?w=1 "), expected);
        assert_eq!(parse_url("https://github.com/org/repo/issues/12"), None);
        assert_eq!(parse_url("https://github.com/org/re po/pull/1"), None);
        assert_eq!(parse_url("https://example.com/org/repo/pull/12"), None);
    }

    #[test]
    fn checks_put_failures_first_and_keep_the_latest_run() {
        let checks = parse_checks(&json!({"check_runs": [
            {"name": "lint", "conclusion": "success"},
            {"name": "build", "conclusion": null},
            {"name": "test", "conclusion": "failure"},
            {"name": "test", "conclusion": "success"},
        ]}));
        let names: Vec<_> = checks.iter().map(|c| (c.name.as_str(), c.passed)).collect();
        assert_eq!(names, [("test", Some(false)), ("build", None), ("lint", Some(true))]);
    }

    #[test]
    fn binary_files_have_no_patch() {
        let files = parse_files(&json!([
            {"filename": "a.rs", "status": "modified", "additions": 1, "deletions": 1, "patch": "@@ -1 +1 @@\n-\ta\n+b"},
            {"filename": "a.png", "status": "added"}
        ]));
        assert_eq!(files[0].patch, ["@@ -1 +1 @@", "-    a", "+b"]);
        assert!(files[1].patch.is_empty());
    }
}
