//! Pull and merge requests that came up in a session, one click away in its toolbar.
use super::*;
use agent::ChatItem;
use cloud::CloudPr;
use snapicon::Icon;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver},
};

const MOST: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub url: String,
    pub repo: String,
    pub number: u64,
    /// GitLab calls them merge requests and writes `!12`.
    pub merge: bool,
}

#[derive(Default)]
pub struct Links {
    /// The session and how much of it was looked through.
    seen: (u64, usize, bool),
    list: Vec<Link>,
    /// Titles and states of the ones that are not in the user's own list.
    known: HashMap<String, CloudPr>,
    asked: HashSet<String>,
    work: Vec<Receiver<CloudPr>>,
}

/// The request at the start of `text`, which begins with `https://`.
fn parse(text: &str) -> Option<Link> {
    let end = text.find(|c: char| c.is_whitespace() || "\"'<>()[]{}`|\\,;*".contains(c)).unwrap_or(text.len());
    let address = text[..end].strip_prefix("https://")?;
    let (host, path) = address.split_once('/')?;
    let marks = [("/-/merge_requests/", true), ("/pull/", false), ("/pull-requests/", false)];
    let (repo, rest, merge) = marks.iter().find_map(|(mark, merge)| {
        let (repo, rest) = path.split_once(mark)?;
        Some((repo, rest, *merge))
    })?;
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let number = rest[..digits].parse().ok().filter(|number| *number > 0)?;
    let safe = |text: &str| text.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_./:".contains(&c));
    if !host.contains('.') || !repo.contains('/') || !safe(host) || !safe(repo) {
        return None;
    }
    let used = address.len() - rest.len() + digits;
    Some(Link { url: format!("https://{}", &address[..used]), repo: repo.to_owned(), number, merge })
}

/// The latest ones first, each once.
fn find(items: &[ChatItem]) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    for item in items.iter().rev() {
        let text = match item {
            ChatItem::User(text) | ChatItem::Assistant(text) => text,
            // Web pages and searches are full of requests that have nothing to do with the session.
            ChatItem::Tool(tool) if tool.kind == "execute" => &tool.output,
            _ => continue,
        };
        for (at, _) in text.rmatch_indices("https://") {
            if let Some(link) = parse(&text[at..])
                && !out.iter().any(|old| old.url.eq_ignore_ascii_case(&link.url))
            {
                out.push(link);
                if out.len() == MOST {
                    return out;
                }
            }
        }
    }
    out
}

impl App {
    fn session_links(&mut self) -> bool {
        let seen = (self.chat.tab_id, self.chat.items.len(), self.chat.waiting);
        let links = &mut self.desktop.links;
        if links.seen != seen {
            links.seen = seen;
            links.list = find(&self.chat.items);
        }
        let known = &mut links.known;
        links.work.retain(|work| match work.try_recv() {
            Ok(pr) => {
                known.insert(pr.url.to_lowercase(), pr);
                false
            }
            Err(error) => error == mpsc::TryRecvError::Empty,
        });
        !links.list.is_empty()
    }

    /// The button that lists the requests of this session. Nothing is drawn without any.
    /// Returns its left edge.
    pub(super) fn links_button(&mut self, ui: &mut Ui, right: f32, y: f32) -> f32 {
        if !self.session_links() {
            return right;
        }
        let list = self.desktop.links.list.clone();
        let count = list.len().to_string();
        let font = FontId::proportional(12.);
        let width = 34. + text_width(ui, &count, font.clone());
        let bounds = rect(pos2(right - width, y - 14.), width, 28.);
        let button = hit(ui, bounds, "session_links").on_hover_text("Pull requests in this session");
        selection_fill(ui, bounds, &button, false);
        art::icon_resp(ui, bounds.left_center() + vec2(14., 0.), Icon::GitPr, 14., theme::fg2(), &button);
        ui.painter().text(bounds.left_center() + vec2(26., 0.), Align2::LEFT_CENTER, count, font, theme::fg2());
        if button.clicked() {
            self.ask_about_links(&list);
        }
        let mut open = None;
        let mut all = false;
        motion::menu_end(&button, 330., |ui| {
            for link in &list {
                let pr = self.known_request(&link.url);
                let (row, resp) = hover_row(ui, 32.);
                let at = row.left_center();
                let number = format!("{}{}", if link.merge { '!' } else { '#' }, link.number);
                let shown = centered_label(ui, at + vec2(12., 0.), &number, semi(13.), theme::fg(), 70.);
                let title = pr.map(|pr| pr.title.as_str()).filter(|title| !title.is_empty()).unwrap_or(&link.repo);
                let from = pos2(shown.right() + 8., at.y);
                centered_label(ui, from, title, FontId::proportional(13.), theme::fg2(), row.right() - 34. - from.x);
                let ink = match pr.map(|pr| pr.state.as_str()) {
                    Some("MERGED") => theme::accent(),
                    Some("OPEN") => theme::green(),
                    Some("CLOSED") => theme::red(),
                    _ => theme::sub(),
                };
                snapicon::paint(ui.painter(), row.right_center() - vec2(18., 0.), Icon::GitPr, 13.5, ink, 0.);
                let state = pr.map(|pr| format!(" · {}", pr.state.to_lowercase())).unwrap_or_default();
                let label = format!("{number} {title}");
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                if resp.on_hover_text(format!("{}{state}", link.repo)).clicked() {
                    open = Some(link.url.clone());
                    ui.close();
                }
            }
            ui.separator();
            if rail::popup_row(ui, Icon::More, "All pull requests", "") {
                all = true;
                ui.close();
            }
        });
        if let Some(url) = open {
            self.open_pull_request(&url);
        } else if all {
            self.goto_view(View::Review);
        }
        bounds.left() - 2.
    }

    fn known_request(&self, url: &str) -> Option<&CloudPr> {
        let mut own = self.github.prs.iter().chain(&self.cloud.snap.prs);
        own.find(|pr| pr.url.eq_ignore_ascii_case(url)).or_else(|| self.desktop.links.known.get(&url.to_lowercase()))
    }

    /// GitHub knows the title and state of requests that are not the user's own.
    fn ask_about_links(&mut self, list: &[Link]) {
        if self.prefs.desktop.github_off {
            return;
        }
        for link in list {
            let Some((repo, number)) = pull_request::parse_url(&link.url) else { continue };
            if self.known_request(&link.url).is_some() || !self.desktop.links.asked.insert(link.url.clone()) {
                continue;
            }
            let (tx, rx) = mpsc::channel();
            self.desktop.links.work.push(rx);
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let answer = github::Api::new().and_then(|api| api.get(&format!("/repos/{repo}/pulls/{number}")));
                if let Some(pr) = answer.ok().as_ref().and_then(github::parse_pr) {
                    let _ = tx.send(pr);
                    ctx.request_repaint();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_requests_of_every_host_and_nothing_else() {
        let link = |text: &str| parse(text).map(|link| (link.url, link.number, link.merge));
        assert_eq!(link("https://github.com/o/r/pull/16/files).").unwrap(), ("https://github.com/o/r/pull/16".into(), 16, false));
        let lab = "https://gitlab.example.com/group/sub/app/-/merge_requests/89";
        assert_eq!(link(&format!("{lab}\n")).unwrap(), (lab.into(), 89, true));
        assert_eq!(link("https://bitbucket.org/o/r/pull-requests/3").unwrap().1, 3);
        for other in [
            "https://github.com/o/r/pull/new/branch",
            "https://github.com/o/r/pulls",
            "https://github.com/o/r/issues/4",
            "https://localhost/o/r/pull/4",
            "https://",
        ] {
            assert_eq!(link(other), None, "{other}");
        }
    }

    #[test]
    fn the_latest_request_comes_first_and_pages_are_left_out() {
        let tool = |kind: &str, output: &str| {
            ChatItem::Tool(agent::ToolCallState {
                id: String::new(),
                title: String::new(),
                kind: kind.into(),
                status: "completed".into(),
                input: String::new(),
                output: output.into(),
                live: String::new(),
                expanded: false,
                file: None,
            })
        };
        let items = [
            ChatItem::User("see https://github.com/o/r/pull/1 and https://github.com/o/r/pull/2".into()),
            tool("fetch", "https://github.com/x/y/pull/9"),
            tool("execute", "https://github.com/o/r/pull/3\n"),
            ChatItem::Assistant("Opened [#3](https://github.com/O/R/pull/3).".into()),
        ];
        assert_eq!(find(&items).iter().map(|link| link.number).collect::<Vec<_>>(), [3, 2, 1]);
    }
}
