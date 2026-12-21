//! Home as the control room for agents: what needs you, what is running, whether the next run is
//! ready, and starting points taken from the open project.
use super::*;
use agent::{Chat, ChatItem};
use model_picker::SendTarget;
use snapicon::Icon;
use tools_view::ToolsTab;

const ROW: f32 = 46.;
pub(super) const MAX_AGENTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    NeedsYou,
    Paused,
    Working,
}

impl State {
    fn color(self) -> Color32 {
        match self {
            Self::NeedsYou => theme::amber(),
            Self::Paused => theme::sub(),
            Self::Working => theme::primary(),
        }
    }
}

enum Target {
    Tab(u64),
    Session(Entry),
}

pub(super) struct AgentLine {
    state: State,
    title: String,
    step: String,
    status: String,
    target: Target,
}

/// What an open conversation is doing, or `None` when it is idle.
fn activity(chat: &Chat) -> Option<(State, String, String)> {
    if let Some(request) = chat.permissions.first() {
        let tool = request["params"]["toolCall"]["title"].as_str();
        return Some((
            State::NeedsYou,
            tool.unwrap_or("Tool request").to_owned(),
            "Needs approval".into(),
        ));
    }
    if chat.waiting {
        let done = chat.plan.iter().filter(|s| s.status == "completed").count();
        let current = chat.plan.iter().find(|s| s.status == "in_progress");
        let step = current.map(|s| s.content.clone()).or_else(|| {
            chat.items.iter().rev().find_map(|item| match item {
                ChatItem::Tool(tool) => Some(tool.title.clone()),
                _ => None,
            })
        });
        let status = if chat.plan.is_empty() {
            "Working".into()
        } else {
            format!("Step {} of {}", (done + 1).min(chat.plan.len()), chat.plan.len())
        };
        return Some((State::Working, step.unwrap_or_else(|| "Thinking".into()), status));
    }
    (!chat.queue.is_empty()).then(|| {
        let n = chat.queue.len();
        (
            State::Paused,
            format!("{n} queued {}", if n == 1 { "message" } else { "messages" }),
            "Paused".into(),
        )
    })
}

struct Starter {
    icon: Icon,
    label: String,
    action: StarterAction,
}

enum StarterAction {
    Prompt(String),
    Open(Entry),
}

/// Status reads quietly, problems ask for a fix, and actions look like buttons.
#[derive(Clone, Copy)]
enum Chip {
    Status,
    Problem,
    Action,
}

enum Check {
    Harness,
    Changes,
    Mcp,
}

impl App {
    pub(super) fn agent_lines(&self, entries: &[Entry]) -> Vec<AgentLine> {
        let open: Vec<&Chat> = std::iter::once(&self.chat)
            .filter(|_| self.chatting)
            .chain(self.background.iter().map(|tab| &tab.chat))
            .collect();
        let mut lines: Vec<AgentLine> = open
            .iter()
            .filter_map(|chat| {
                let (state, step, status) = activity(chat)?;
                Some(AgentLine {
                    state,
                    title: chat.title.clone(),
                    step,
                    status,
                    target: Target::Tab(chat.tab_id),
                })
            })
            .collect();
        for e in entries.iter().filter(|e| !e.done) {
            let Selection::Cloud(id) = &e.sel else { continue };
            if open.iter().any(|chat| chat.id.as_ref() == Some(id)) {
                continue;
            }
            let (state, status) = match e.status {
                board::Status::Review => (State::NeedsYou, "Needs review"),
                board::Status::Running => (State::Working, "Working"),
                _ => continue,
            };
            lines.push(AgentLine {
                state,
                title: e.title.clone(),
                step: format!("Devin Cloud · {}", e.when),
                status: status.into(),
                target: Target::Session(e.clone()),
            });
        }
        lines.sort_by_key(|line| line.state);
        lines
    }

    pub(super) fn agents_height(lines: &[AgentLine]) -> f32 {
        if lines.is_empty() {
            0.
        } else {
            50. + ROW * lines.len().min(MAX_AGENTS) as f32
        }
    }

    pub(super) fn agents_card(&mut self, ui: &mut Ui, r: Rect, lines: Vec<AgentLine>) {
        let icon = self.card(ui, r, "Agents");
        snapicon::paint(ui.painter(), icon, Icon::Bot, 14., theme::fg2(), 0.);
        let needs = lines.iter().filter(|l| l.state == State::NeedsYou).count();
        let summary = if needs > 0 {
            format!("{needs} waiting for you")
        } else {
            format!("{} active", lines.len())
        };
        ui.painter().text(
            pos2(r.right() - 16., r.top() + 21.),
            Align2::RIGHT_CENTER,
            summary,
            FontId::proportional(12.),
            if needs > 0 { theme::amber() } else { theme::sub() },
        );
        let mut open = None;
        for (i, line) in lines.into_iter().take(MAX_AGENTS).enumerate() {
            let row = rect(
                pos2(r.left() + 6., r.top() + 42. + ROW * i as f32),
                r.width() - 12.,
                ROW,
            );
            let resp = hit(ui, row, &format!("agent_{i}"))
                .on_hover_text(format!("{}\n{}", line.title, line.step));
            resp.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("{}, {}", line.title, line.status))
            });
            let color = line.state.color();
            let dot = pos2(row.left() + 16., row.center().y);
            if line.state == State::Working {
                let t = ui.input(|i| i.time) as f32;
                let pulse = 0.5 + 0.5 * (t * 3.).sin();
                ui.painter()
                    .circle_filled(dot, 4. + 3. * pulse, color.gamma_multiply(0.28 * (1. - pulse) + 0.08));
                if ui.input(|i| i.focused) {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                }
            }
            ui.painter().circle_filled(dot, 3.5, color);
            let status_w = text_width(ui, &line.status, semi(12.));
            ui.painter().text(
                pos2(row.right() - 10., row.center().y),
                Align2::RIGHT_CENTER,
                &line.status,
                semi(12.),
                if line.state == State::NeedsYou { color } else { theme::sub() },
            );
            let left = row.left() + 34.;
            let width = (row.right() - left - status_w - 26.).max(20.);
            centered_label(
                ui,
                pos2(left, row.center().y - 9.),
                &line.title,
                FontId::proportional(13.5),
                theme::fg(),
                width,
            );
            centered_label(
                ui,
                pos2(left, row.center().y + 9.),
                &line.step,
                FontId::proportional(12.),
                theme::sub(),
                width,
            );
            if resp.clicked() {
                open = Some(line.target);
            }
        }
        match open {
            Some(Target::Tab(id)) => self.jump_to_tab(id),
            Some(Target::Session(entry)) => self.open_entry(entry),
            None => {}
        }
    }

    /// Agent, repository and tool status for the selected target. Problems are amber and lead to
    /// the screen that fixes them.
    pub(super) fn harness_status(&mut self, ui: &mut Ui, r: Rect) {
        let (label, tip, ok) = match self.send_target() {
            SendTarget::Aicore => {
                let model = self.prefs.aicore.effective_model();
                if model.is_empty() {
                    ("Choose a model".into(), "aicore has no model yet".into(), false)
                } else if self.prefs.aicore.needs_key() {
                    let tip = format!("API key: {}", self.prefs.aicore.key_status());
                    ("Add an API key".into(), tip, false)
                } else {
                    let tip = format!("aicore · {model}\nAPI key: {}", self.prefs.aicore.key_status());
                    ("aicore ready".to_owned(), tip, true)
                }
            }
            _ if !self.auth.is_ready() => (
                "Not signed in".into(),
                "Sign in with Devin, or choose aicore in the send menu".into(),
                false,
            ),
            SendTarget::Cloud => ("Devin Cloud".into(), "Runs on a Devin Cloud machine".into(), true),
            _ if self.hub.ready => (
                "Local agent ready".into(),
                format!("Devin CLI {}", self.hub.agent_version),
                true,
            ),
            _ if self.hub.last_error.is_empty() => {
                ("Connecting to agent…".into(), "Starting the Devin CLI".into(), true)
            }
            _ => ("Agent unavailable".into(), self.hub.last_error.clone(), false),
        };
        let mut checks = vec![(Icon::Bot, label, tip, ok, Check::Harness)];
        let info = &self.git.info;
        if info.is_repo {
            let n = info.changed.len();
            let label = if n == 0 {
                info.branch.clone()
            } else {
                format!("{} · {n} changed", short(&info.branch, 24))
            };
            let tip = if n == 0 { "Working tree clean" } else { "View changes" };
            checks.push((Icon::GitBranch, label, tip.into(), true, Check::Changes));
        }
        let servers: Vec<_> = self.hub.mcp_servers.iter().filter(|s| !s.disabled).collect();
        if !servers.is_empty() && self.send_target() == SendTarget::Local {
            let failed: Vec<&str> = servers
                .iter()
                .filter(|s| !s.error.is_empty())
                .map(|s| s.id.as_str())
                .collect();
            let (label, tip) = if failed.is_empty() {
                (format!("{} MCP", servers.len()), "MCP servers available to the agent".into())
            } else {
                (
                    format!("{} of {} MCP failed", failed.len(), servers.len()),
                    format!("Failed: {}", failed.join(", ")),
                )
            };
            checks.push((Icon::Wrench, label, tip, failed.is_empty(), Check::Mcp));
        }
        let mut x = r.left();
        let mut open = None;
        for (i, (icon, label, tip, ok, check)) in checks.into_iter().enumerate() {
            let width = text_width(ui, &label, FontId::proportional(12.5)) + 38.;
            if x + width > r.right() && i > 0 {
                break;
            }
            let chip = rect(pos2(x, r.top()), width.min(r.width()), r.height());
            x += width + 8.;
            if self.chip(ui, chip, &format!("harness_{i}"), icon, &label, &tip, if ok { Chip::Status } else { Chip::Problem }) {
                open = Some(check);
            }
        }
        match open {
            Some(Check::Harness) if self.send_target() != SendTarget::Aicore && !self.auth.is_ready() => {
                self.login()
            }
            Some(Check::Harness) => self.open_settings(account::SettingsTab::Harness),
            Some(Check::Changes) => {
                self.editor.mode = editor::SidebarMode::Git;
                self.goto_view(View::Editor);
            }
            Some(Check::Mcp) => self.open_tools(ToolsTab::Mcp),
            None => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn chip(&self, ui: &mut Ui, r: Rect, salt: &str, icon: Icon, label: &str, tip: &str, kind: Chip) -> bool {
        ui.painter().rect_filled(r, 8, theme::surface());
        let resp = hit(ui, r, salt).on_hover_text(tip);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let (ink, edge) = match kind {
            Chip::Status => (theme::sub(), Color32::TRANSPARENT),
            Chip::Problem => (theme::amber(), theme::amber().gamma_multiply(0.6)),
            Chip::Action => (theme::fg(), theme::border()),
        };
        ui.painter().rect_stroke(r, 8, Stroke::new(1., edge), StrokeKind::Inside);
        snapicon::paint(ui.painter(), pos2(r.left() + 15., r.center().y), icon, 12.5, ink, 0.);
        centered_label(
            ui,
            pos2(r.left() + 28., r.center().y),
            label,
            FontId::proportional(12.5),
            ink,
            r.width() - 36.,
        );
        resp.clicked()
    }

    /// Up to three starting points, most specific first. Prompts only fill the composer.
    fn starters(&self, entries: &[Entry]) -> Vec<Starter> {
        let prompt = |icon, label: String, text: String| Starter {
            icon,
            label,
            action: StarterAction::Prompt(text),
        };
        let info = &self.git.info;
        let cloud = self.send_target() == SendTarget::Cloud;
        let mut out = Vec::new();
        if let Some(e) = entries
            .iter()
            .filter(|e| !e.done && e.status == board::Status::Recent && e.cwd == self.folder)
            .max_by_key(|e| e.stamp)
        {
            out.push(Starter {
                icon: Icon::History,
                label: format!("Continue “{}”", short(&e.title, 28)),
                action: StarterAction::Open(e.clone()),
            });
        }
        // A cloud machine cannot see uncommitted work.
        if !cloud && !info.changed.is_empty() {
            let n = info.changed.len();
            out.push(prompt(
                Icon::Eye,
                format!("Review {n} uncommitted {}", if n == 1 { "change" } else { "changes" }),
                "Review my uncommitted changes. Look for bugs, missing tests and unsafe code, then list what you find by severity. Don't change files yet.".into(),
            ));
        }
        let repo = git::remote_repo_name(&info.remote).unwrap_or_default();
        if let Some(pr) = self
            .cloud
            .snap
            .prs
            .iter()
            .chain(&self.github.prs)
            .filter(|pr| pr.state == "OPEN" && !repo.is_empty() && pr.repo.rsplit('/').next() == Some(repo))
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
        {
            out.push(prompt(
                Icon::GitPr,
                format!("Get PR #{} ready", pr.number),
                format!("Get this pull request ready to merge: {}\nCheck failing CI and unresolved review comments, then fix what is needed.", pr.url),
            ));
        }
        if info.is_repo {
            out.push(prompt(
                Icon::Bug,
                "Fix failing tests".into(),
                "Run the test suite, find the root cause of any failures and fix them. If everything passes, tell me which risky code has no tests.".into(),
            ));
            out.push(prompt(
                Icon::BookOpen,
                "Explain this project".into(),
                "Explain how this project is structured: the main parts, how data flows between them, and how to build and test it.".into(),
            ));
        }
        out.truncate(3);
        out
    }

    pub(super) fn starter_chips(&mut self, ui: &mut Ui, r: Rect, entries: &[Entry]) {
        let mut x = r.left();
        let mut picked = None;
        for (i, starter) in self.starters(entries).into_iter().enumerate() {
            let width = text_width(ui, &starter.label, FontId::proportional(12.5)) + 38.;
            if x + width > r.right() {
                break;
            }
            let chip = rect(pos2(x, r.top()), width, r.height());
            x += width + 8.;
            let tip = match &starter.action {
                StarterAction::Prompt(text) => text.as_str(),
                StarterAction::Open(e) => e.title.as_str(),
            };
            if self.chip(ui, chip, &format!("starter_{i}"), starter.icon, &starter.label, tip, Chip::Action) {
                picked = Some(starter.action);
            }
        }
        match picked {
            Some(StarterAction::Prompt(text)) => {
                self.draft = text;
                self.focus_prompt = true;
            }
            Some(StarterAction::Open(entry)) => self.open_entry(entry),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn approval_outranks_work_and_idle_chats_are_hidden() {
        let mut chat = Chat::default();
        assert!(activity(&chat).is_none());
        chat.waiting = true;
        assert_eq!(activity(&chat).unwrap().1, "Thinking");
        chat.handle(json!({"method":"session/update","params":{"update":{
            "sessionUpdate":"plan","entries":[
                {"content":"Read","status":"completed"},
                {"content":"Fix","status":"in_progress"},
                {"content":"Test","status":"pending"}
        ]}}}), std::path::Path::new("."))
        .unwrap();
        assert_eq!(
            activity(&chat).unwrap(),
            (State::Working, "Fix".into(), "Step 2 of 3".into())
        );
        chat.permissions
            .push(json!({"params": {"toolCall": {"title": "cargo test"}}}));
        let (state, step, _) = activity(&chat).unwrap();
        assert_eq!((state, step.as_str()), (State::NeedsYou, "cargo test"));
        assert!(State::NeedsYou < State::Working);
    }
}
