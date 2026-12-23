use super::*;
use agent::{Auth, Backend, Chat, ChatItem};
use serde_json::json;

/// Cache row heights so offscreen messages can release their shaped glyphs.
#[derive(Default)]
pub struct TranscriptLayout {
    width: f32,
    pixels_per_point: f32,
    rows: Vec<RowSize>,
    /// Groups of tool calls the user opened or closed, by their first item.
    groups: std::collections::HashMap<usize, bool>,
}

#[derive(Default, Clone, Copy)]
pub(super) struct RowSize {
    bytes: usize,
    height: f32,
}

impl TranscriptLayout {
    fn prepare(&mut self, width: f32, pixels_per_point: f32, count: usize) {
        if self.width != width || self.pixels_per_point != pixels_per_point {
            // Measure again, but keep the old heights: they are close, and they mark rows that
            // have already made their entrance.
            for row in &mut self.rows {
                row.bytes = usize::MAX;
            }
            self.width = width;
            self.pixels_per_point = pixels_per_point;
        }
        self.rows.resize(count, RowSize::default());
    }
}

impl RowSize {
    pub(super) fn measure(&mut self, bytes: usize, height: f32) {
        *self = Self { bytes, height };
    }

    /// Reserve offscreen space without retaining the text layout. Measure
    /// new rows in batches so replaying a transcript doesn't shape it all at once.
    pub(super) fn skip_offscreen(
        &self,
        ui: &mut Ui,
        bytes: usize,
        height: f32,
        budget: &mut usize,
    ) -> bool {
        if self.is_measured(bytes) {
            ui.add_space(self.height);
            return true;
        }
        if *budget > 0 {
            *budget -= 1;
            if *budget == 0 {
                ui.ctx().request_repaint();
            }
            return false;
        }
        ui.add_space(height);
        true
    }

    fn is_measured(&self, bytes: usize) -> bool {
        self.height > 0. && self.bytes == bytes
    }

    pub(super) fn estimated_height(&self, bytes: usize, width: f32) -> f32 {
        if self.height > 0. {
            return self.height;
        }
        // Approximate wrapping until the first layout pass measures this row.
        60. + 18. * (bytes as f32 * 7. / width.max(1.)).floor()
    }
}

/// Chevron direction that turns smoothly from right (closed) to down (open).
pub(super) fn chevron_dir(ui: &Ui, resp: &Response, open: bool) -> Vec2 {
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("chevron"), open, 0.15);
    let angle = t * std::f32::consts::FRAC_PI_2;
    vec2(angle.cos(), angle.sin())
}

/// A short verb and what it acted on, such as "Ran" and "cargo test".
fn tool_summary(tool: &agent::ToolCallState) -> (&'static str, String) {
    let done = tool.status == "completed" || tool.status == "failed";
    let title = tool.title.trim();
    let subject = |verbs: &[&str]| {
        let rest = verbs
            .iter()
            .find_map(|verb| title.strip_prefix(verb))
            .unwrap_or(title);
        rest.trim().trim_matches('`').to_owned()
    };
    let file = || {
        tool.file.as_ref().map(|file| {
            let name = file.path.rsplit(['/', '\\']).next();
            name.unwrap_or(&file.path).to_owned()
        })
    };
    match tool.kind.as_str() {
        // Some shell calls are named after what they read.
        "execute" if title.starts_with("Read ") => ("Read", subject(&["Read "])),
        "execute" => (if done { "Ran" } else { "Running" }, subject(&["Run ", "Ran ", "Running "])),
        "read" => (
            if done { "Read" } else { "Reading" },
            file().unwrap_or_else(|| subject(&["Read "])),
        ),
        "edit" => (
            if done { "Edited" } else { "Editing" },
            file().unwrap_or_else(|| subject(&["Edit ", "Write "])),
        ),
        "search" if title.starts_with("Search") => (
            if done { "Searched" } else { "Searching" },
            subject(&["Search for ", "Searched for ", "Searching for ", "Search ", "Searched "]).replace('`', ""),
        ),
        "run_subagent" => ("Subagent", title.to_owned()),
        "fetch" if title.starts_with("http") => (if done { "Opened" } else { "Opening" }, title.to_owned()),
        _ => ("", title.to_owned()),
    }
}

/// Every tool call is one quiet line: icon, verb, subject. Only running and failed calls add a
/// status, and edits show their line counts.
/// `None` clears the composer again.
fn next_prompt(count: usize, current: Option<usize>, up: bool) -> Option<usize> {
    match (current, up) {
        (None, true) => count.checked_sub(1),
        (Some(i), true) => Some(i.saturating_sub(1)).filter(|i| *i < count),
        (Some(i), false) => Some(i + 1).filter(|i| *i < count),
        (None, false) => None,
    }
}

/// The last lines of a command that is still running.
fn live_output(ui: &mut Ui, output: &str) {
    let lines: Vec<&str> = output.lines().filter(|line| !line.trim().is_empty()).collect();
    Frame::new()
        .fill(theme::surface_alt())
        .stroke(Stroke::new(1., theme::border_subtle()))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.;
            let columns = (ui.available_width() / 7.4).max(20.) as usize;
            for line in &lines[lines.len().saturating_sub(10)..] {
                ui.label(
                    RichText::new(short(line, columns))
                        .monospace()
                        .size(12.)
                        .color(theme::fg2()),
                );
            }
        });
    ui.add_space(4.);
}

fn tool_header(ui: &mut Ui, tool: &agent::ToolCallState) -> Response {
    let (r, resp) = hover_row(ui, 28.);
    let running = tool.running();
    let failed = tool.status == "failed";
    let y = r.center().y;
    let ink = match (failed, running) {
        (true, _) => theme::red(),
        (_, true) => theme::primary(),
        _ => theme::sub(),
    };
    let center = pos2(r.left() + 14., y);
    toolicon::show(ui, center, 15., toolicon::Glyph::of(tool), ink, &resp, running);
    let mut end = r.right() - 10.;
    let has_details = !tool.input.is_empty() || !tool.output.is_empty();
    if has_details {
        let ink = theme::sub().gamma_multiply(0.35 + 0.65 * motion::hover(ui.ctx(), &resp));
        art::chevron(ui.painter(), pos2(end - 4., y), chevron_dir(ui, &resp, tool.expanded), ink);
        end -= 18.;
    }
    let code = |size| FontId::new(size, FontFamily::Name("code".into()));
    let mut note = |text: String, ink: Color32| {
        let shown = ui
            .painter()
            .text(pos2(end, y), Align2::RIGHT_CENTER, text, code(11.5), ink);
        end = shown.left() - 7.;
    };
    if failed {
        note("Failed".into(), theme::red());
    } else if let Some((added, removed)) = tool.file.as_ref().and_then(|file| file.counts) {
        note(format!("-{removed}"), theme::red());
        note(format!("+{added}"), theme::green());
    }
    let (verb, subject) = tool_summary(tool);
    let mut x = r.left() + 30.;
    if !verb.is_empty() {
        let font = FontId::proportional(13.);
        let right = if running {
            thinking::shimmer(ui, pos2(x, y), verb, font, ui.input(|i| i.time))
        } else {
            ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, verb, font, theme::sub()).right()
        };
        x = right + 6.;
    }
    let logo = pos2(x + 7., y);
    let has_logo = match (&tool.file, tool.kind.as_str()) {
        (Some(file), _) => {
            fileicon::paint_file(ui, logo, 14., &file.path);
            true
        }
        (None, "execute") if verb != "Read" => fileicon::paint_program(ui, logo, 14., &subject),
        _ => false,
    };
    if has_logo {
        x += 19.;
    }
    let font = if verb.is_empty() { FontId::proportional(13.) } else { code(12.) };
    centered_label(ui, pos2(x, y), &subject, font, theme::fg2(), (end - x).max(10.));
    resp.on_hover_text(tool.file.as_ref().map_or(&tool.title, |file| &file.path))
}

pub(super) fn diff_color(line: &str) -> Color32 {
    if line.starts_with('+') && !line.starts_with("+++") {
        theme::green()
    } else if line.starts_with('-') && !line.starts_with("---") {
        theme::red()
    } else {
        theme::fg2()
    }
}

impl App {
    pub fn login(&mut self) {
        if !matches!(self.auth, Auth::Checking(_)) {
            self.signing_in = true;
            self.auth = Auth::check(self.ctx.clone(), true);
        }
    }

    pub fn refresh_aicore_sessions(&mut self) {
        self.aicore_sessions = byom::saved_sessions();
    }

    /// Remember a mode picked in a composer, for the backend it applies to.
    pub fn remember_mode(&mut self, mode: String, target: SendTarget) {
        match target {
            SendTarget::Aicore => self.prefs.aicore.mode = mode,
            SendTarget::Cloud => self.prefs.cloud.mode = mode,
            SendTarget::Local => self.prefs.mode = mode,
        }
        self.save_prefs();
    }

    pub fn remember_model(&mut self, model: String, target: SendTarget) {
        if target == SendTarget::Aicore {
            self.prefs.aicore.model = model;
        } else if target == SendTarget::Cloud {
            self.prefs.cloud.model = model;
        } else {
            self.prefs.recent_models.retain(|m| m != &model);
            self.prefs.recent_models.insert(0, model.clone());
            self.prefs.recent_models.truncate(6);
            self.prefs.model = model;
        }
        self.save_prefs();
    }

    pub fn toggle_pin_model(&mut self, base_name: String) {
        if let Some(i) = self
            .prefs
            .pinned_models
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&base_name))
        {
            self.prefs.pinned_models.remove(i);
        } else {
            self.prefs.pinned_models.push(base_name);
        }
        self.save_prefs();
    }

    /// Home offers the modes and models that Devin Cloud last advertised.
    fn learn_cloud_choices(&mut self) {
        let (mode, model) = (&self.chat.config.mode, &self.chat.config.model);
        let cloud = &mut self.prefs.cloud;
        if !self.chat.connected
            || !self.chat.is_cloud()
            || model.choices.is_empty()
            || (cloud.models == model.choices && cloud.modes == mode.choices)
        {
            return;
        }
        cloud.modes = mode.choices.clone();
        cloud.models = model.choices.clone();
        cloud.groups = model.groups.clone();
        self.save_prefs();
    }

    pub fn remember_thought(&mut self, thought: String) {
        self.prefs.thought_level = thought;
        self.save_prefs();
    }

    pub fn remember_speed(&mut self, speed: String) {
        self.prefs.speed = speed;
        self.save_prefs();
    }

    fn disconnect(&mut self, error: String) {
        self.transport = None;
        self.end_call();
        self.chat.connected = false;
        self.chat.waiting = false;
        self.chat.permissions.clear();
        self.chat.items.push(ChatItem::Notice(error));
        if self.view == View::Editor {
            self.goto_view(View::Sessions);
        }
    }

    pub fn poll_background(&mut self) {
        if self.auth.poll() {
            self.signing_in = false;
            match &self.auth {
                Auth::Ready(_) => {
                    self.notice.clear();
                    if !self.hub.ready && !self.hub.loading {
                        self.hub.start(self.ctx.clone(), &self.folder);
                    }
                    if self.catalog.models.is_empty() && !self.catalog.loading {
                        self.catalog.fetch(self.ctx.clone());
                    }
                    if !self.cloud.snap.connected && !self.cloud.loading {
                        self.cloud.refresh(self.ctx.clone());
                    }
                }
                // The sign-in screen shows failures and the signed-out state itself.
                _ => {}
            }
        }
        if let Some(toast) = self.hub.poll(&self.ctx) {
            self.notice = toast;
        }
        if let Some(ev) = self.cloud.poll() {
            match ev {
                cloud::CloudEvent::Archived(Ok(id)) => {
                    self.notice = format!("Archived Cloud session {id}");
                    self.close_selection(&Selection::Cloud(id));
                }
                cloud::CloudEvent::Archived(Err(e)) => {
                    self.notice = format!("Archive failed: {e}");
                }
                cloud::CloudEvent::Snapshot(s) if self.notice == "Switching organization..." => {
                    self.notice = if s.billing.org_id == self.cloud.org_pref {
                        format!("Connected to {}", s.billing.org_name)
                    } else {
                        "Could not switch organization.".into()
                    };
                }
                cloud::CloudEvent::Snapshot(_) => {}
            }
        }
        self.catalog.poll(&mut self.hub.config.model);
        self.model_probe.poll();
        self.git.poll();
        self.poll_attachments();
        self.editor.poll_diff();
        self.learn_cloud_choices();
        self.poll_agents();
        if let Some(e) = self.prefs_writer.error() {
            self.notice = format!("Could not save preferences: {e}");
        }
        if self.github.poll() && self.prefs.desktop.celebration_effects {
            self.desktop.merge_effect = Some(std::time::Instant::now());
        }
        self.github.poll_activity();
        // Load GitHub PRs once the local sessions (and their repos) are known, then every few minutes.
        if self.github.stale() && !self.hub.loading {
            self.refresh_github();
        }
        self.terminal.poll();
        self.poll_ide();

        self.poll_tabs();
        self.poll_swarm();
        self.poll_copies();
        self.poll_presence();
        self.poll_dictation();
        self.poll_media();
        self.poll_remote();
        self.poll_call();
        self.poll_bots_page();
    }

    /// Starts a requested call once the session is ready, and feeds local speech to Devin.
    fn poll_call(&mut self) {
        if !self.chatting {
            self.call = None;
            self.want_call = false;
        }
        if self.want_call && self.chat.connected && self.transport.is_some() {
            self.want_call = false;
            self.call = Some(match (self.chat.is_cloud(), self.chat.id.clone()) {
                (true, Some(id)) => {
                    let bot_org = if self.view == View::Bots {
                        self.bots_page.active_cloud_bot_id().and_then(|bot_id| {
                            self.cloud
                                .snap
                                .bots
                                .iter()
                                .find(|b| b.id == bot_id)
                                .map(|b| b.org_id.clone())
                        })
                    } else {
                        None
                    };
                    let org = bot_org
                        .filter(|o| !o.is_empty())
                        .unwrap_or_else(|| self.cloud.snap.billing.org_id.clone());
                    voice::Call::cloud(self.ctx.clone(), id, org)
                }
                _ => voice::Call::local(self.ctx.clone()),
            });
        }
        let Some(call) = &mut self.call else {
            return;
        };
        // Local calls ignore what the mic hears while Devin's reply is playing, so it never answers itself.
        let speaking = self.speaker.speaking();
        call.poll(speaking);
        if speaking && call.is_deafened() {
            self.speaker.stop();
        }
        if let Some(reason) = call.ended.take() {
            self.call = None;
            self.speaker.stop();
            if let Some(reason) = reason {
                self.chat.items.push(ChatItem::Notice(reason));
            }
        } else if !call.heard.is_empty() && self.chat.connected && !self.chat.waiting && !speaking {
            let request = self.chat.prompt(std::mem::take(&mut call.heard), &[]);
            if let Some(t) = &self.transport {
                t.send(request);
            }
        }
    }

    /// Sends a follow-up through the active ACP transport, queueing it while Devin is busy.
    pub fn send_chat_prompt(&mut self, text: String, mut files: Vec<crate::attachments::Attachment>) {
        if text.trim().is_empty() && files.is_empty() {
            return;
        }
        let Some(transport) = &self.transport else {
            self.restore_prompt(text, files);
            self.notice = "Reconnect before sending.".into();
            return;
        };
        // A file that is still loading must not freeze the window. The queue sends it when it is ready.
        let ready = crate::attachments::settle(&mut files);
        if !ready || !self.chat.connected || self.chat.waiting || !self.chat.permissions.is_empty() {
            self.chat.queue.push_back(sessions::FollowUp { text, files });
            return;
        }
        if !self.chat.supports_images && crate::attachments::has_image(&files) {
            self.restore_prompt(text, files);
            self.notice = "This agent cannot accept images.".into();
            return;
        }
        self.recalled = None;
        transport.send(self.chat.prompt(text, &files));
    }

    fn past_prompts(&self) -> Vec<String> {
        let own = self.chat.items.iter();
        let others = self.background.iter().filter(|_| !self.chatting).flat_map(|tab| tab.chat.items.iter());
        let mut prompts: Vec<String> = others
            .chain(own)
            .filter_map(|item| match item {
                ChatItem::User(text) => {
                    let text = text.split("\n[Attached: ").next().unwrap_or_default().trim();
                    (!text.is_empty()).then(|| text.to_owned())
                }
                _ => None,
            })
            .collect();
        prompts.dedup();
        prompts
    }

    /// Up and Down in the composer. An edited draft is never replaced.
    pub(super) fn recall_prompt(&mut self, up: bool) {
        if self.view == View::Bots || self.editor.picker_open() || Popup::is_any_open(&self.ctx) {
            return;
        }
        let current = self.recalled.take().filter(|(_, text)| *text == self.draft);
        if current.is_none() && (!up || !self.draft.is_empty()) {
            return;
        }
        if current.is_none() && self.chatting && let Some(next) = self.chat.queue.pop_back() {
            self.restore_prompt(next.text, next.files);
            self.focus_prompt = true;
            return;
        }
        let prompts = self.past_prompts();
        let (index, text) = match next_prompt(prompts.len(), current.map(|(i, _)| i), up) {
            Some(index) => (index, prompts[index].clone()),
            None => {
                self.draft.clear();
                self.focus_prompt = true;
                return;
            }
        };
        self.draft = text.clone();
        self.recalled = Some((index, text));
        self.focus_prompt = true;
    }

    pub fn stop(&mut self) {
        self.chat.pause_queue();
        if self.chat.stopped || !self.chat.connected {
            self.disconnect("Stopped by you.".into());
        } else if let Some(t) = &self.transport {
            self.chat.stopped = true;
            while !self.chat.permissions.is_empty() {
                t.send(self.chat.answer(None))
            }
            t.send(json!({ "method": "session/cancel", "params": { "sessionId": self.chat.id } }));
        }
    }

    pub(super) fn compact_chat(&self, ui: &Ui) -> bool {
        let width = ui.ctx().content_rect().width();
        let browser_chat = self.view == View::Browser && self.desktop.browser.split;
        self.chatting
            && width >= 840.
            && (self.view != View::Browser || browser_chat)
            && self.view != View::Board
            && theme::desktop()
    }

    pub(super) fn chat_title(&self) -> String {
        if self.chat.title.is_empty() {
            self.chat.id.clone().unwrap_or_else(|| "New session".into())
        } else {
            self.chat.title.clone()
        }
    }

    pub(super) fn chat_actions(&mut self, ui: &mut Ui, area: Rect, menu: Option<&Response>) -> f32 {
        let mut actions: Vec<(char, &str, u8)> = Vec::new();
        if self.chat.is_cloud() && !self.chat.web_url.is_empty() {
            actions.push(('\u{e8a7}', "Open in Devin web", 0));
        }
        if self.chat.id.is_some() && matches!(self.chat.backend, Backend::Local | Backend::Cloud) {
            actions.push(('\u{e70f}', "Rename", 1));
        }
        let selection = self.selected.clone().filter(|sel| !self.chat.waiting &&
            !matches!(sel, Selection::Aicore(id) if self.prefs.bots.iter().any(|b| b.id == *id)));
        if let Some(sel) = &selection {
            if !matches!(sel, Selection::Draft(_)) {
                actions.push((
                    '\u{e718}',
                    if self.is_pinned(sel) { "Unpin" } else { "Pin" },
                    8,
                ));
            }
            actions.push((
                if self.is_done(sel) {
                    '\u{e7a7}'
                } else {
                    '\u{e930}'
                },
                if self.is_done(sel) {
                    "Reopen"
                } else {
                    "Mark done"
                },
                2,
            ));
            actions.push((
                '\u{e74d}',
                if self.chat.is_cloud() {
                    "Archive"
                } else {
                    "Delete"
                },
                3,
            ));
        }
        if self.chat.id.is_some() || !self.chat.web_url.is_empty() {
            actions.push(('\u{e71b}', "Copy session link or ID", 9));
        }
        actions.push(('\u{e946}', "Properties", 10));
        actions.push((
            '\u{e8c8}',
            if self.view == View::Split {
                "Close editor"
            } else {
                "Split editor"
            },
            4,
        ));
        if self.chat.id.is_some() {
            actions.push(('\u{e8a7}', "New child session in this workspace", 5));
        }
        if self.chat.parent.is_some() {
            actions.push(('\u{e72b}', "Return to parent", 6));
            if !self.chat.waiting
                && self
                    .chat
                    .items
                    .iter()
                    .any(|x| matches!(x, ChatItem::Assistant(_)))
            {
                actions.push(('\u{e723}', "Attach latest reply to parent draft", 7));
            }
        }
        let mut clicked = None;
        let mut left = area.right();
        if let Some(anchor) = menu {
            motion::menu_end(anchor, 230., |ui| {
                for (_, tip, action) in actions {
                    if ui.button(tip).clicked() {
                        clicked = Some(action);
                    }
                }
            });
        } else {
            let pill_w = actions.len() as f32 * 30. + 4.;
            let actions_r = rect(
                pos2(area.right() - 20. - pill_w, area.top() + 14.),
                pill_w,
                30.,
            );
            pill(ui, actions_r);
            for (i, (icon, tip, action)) in actions.iter().enumerate() {
                let r = Rect::from_center_size(
                    pos2(
                        actions_r.left() + 17. + i as f32 * 30.,
                        actions_r.center().y,
                    ),
                    vec2(28., 26.),
                );
                let btn = hit(ui, r, &format!("chat_action_{action}")).on_hover_text(*tip);
                if btn.clicked() {
                    clicked = Some(*action);
                }
                art::glyph_resp(ui, r.center(), *icon, 12.5, theme::fg2(), &btn);
            }
            left = actions_r.left();
        }
        match clicked {
            Some(5) => self.start_child(),
            Some(6) => self.return_to_parent(false),
            Some(7) => self.return_to_parent(true),
            Some(0) => cloud::open_url(&self.chat.web_url),
            Some(1) => {
                self.rename_buf = self.chat_title();
                self.renaming = true;
            }
            Some(2) => {
                if let Some(sel) = selection.clone() {
                    self.toggle_done(sel);
                }
            }
            Some(3) => {
                if let Some(sel) = selection.clone() {
                    self.delete_session(sel);
                }
            }
            Some(8) => {
                if let Some(sel) = selection.clone() {
                    self.toggle_pin(sel);
                }
            }
            Some(9) => self.copy_session_ref(ui.ctx()),
            Some(10) => self.desktop.properties = !self.desktop.properties,
            Some(4) => {
                let next = if self.view == View::Split {
                    View::Sessions
                } else {
                    View::Split
                };
                self.goto_view(next);
            }
            _ => {}
        }

        left
    }

    fn session_toolbar(&mut self, ui: &mut Ui, area: Rect) -> f32 {
        use snapicon::Icon;
        let bar = rect(area.min, area.width(), 40.);
        let y = bar.center().y;
        let mut end = bar.right() - 6.;
        for (icon, label) in [
            (Icon::PanelLeft, "Toggle split"),
            (Icon::More, "Session actions"),
            (Icon::Sliders, "Properties"),
            (Icon::Folder, "Toggle file explorer"),
            (Icon::Share, "Share"),
        ] {
            if icon == Icon::Folder && self.view != View::Split {
                continue;
            }
            let show_label = icon == Icon::Share && bar.width() >= 400.;
            let width = if show_label { 66. } else { 28. };
            end -= width + 2.;
            let bounds = rect(pos2(end, y - 14.), width, 28.);
            let button = hit(ui, bounds, label).on_hover_text(label);
            selection_fill(ui, bounds, &button, false);
            art::icon_resp(
                ui,
                bounds.left_center() + vec2(14., 0.),
                icon,
                14.,
                theme::fg2(),
                &button,
            );
            if show_label {
                ui.painter().text(
                    pos2(end + 25., y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    theme::fg2(),
                );
            }
            if icon == Icon::More {
                self.chat_actions(ui, bar, Some(&button));
            } else if button.clicked() {
                match icon {
                    Icon::Folder => self.editor.split_explorer = !self.editor.split_explorer,
                    Icon::Share => self.share_session(),
                    Icon::Sliders => self.desktop.properties = !self.desktop.properties,
                    _ if self.view == View::Browser => self.desktop.browser.split = false,
                    _ => self.goto_view(if self.view == View::Split {
                        View::Sessions
                    } else {
                        View::Split
                    }),
                }
            }
        }
        let start = bar.left_center() + vec2(17., 0.);
        let icon = if self.chat.is_cloud() {
            Icon::Cloud
        } else {
            Icon::Terminal
        };
        snapicon::paint(ui.painter(), start, icon, 15., theme::fg2(), 0.);
        let title = self.chat_title();
        let label = centered_label(
            ui,
            start + vec2(13., 0.),
            &title,
            FontId::proportional(13.),
            theme::fg(),
            (end - start.x - 20.).max(0.),
        );
        if let Some(status) = &self.chat.reconnecting {
            text_fit(
                ui,
                pos2(label.right() + 12., y - 8.),
                status,
                12.,
                theme::amber(),
                (end - label.right() - 24.).max(0.),
            );
        }
        ui.interact(label, ui.scope_id().with("session_title"), Sense::hover())
            .on_hover_text(title);
        bar.bottom()
    }

    fn chat_header(&mut self, ui: &mut Ui, area: Rect) -> f32 {
        let p = ui.painter().clone();
        let rule_y = area.top() + 58.;
        let ch = theme::chrome();
        p.rect_filled(
            Rect::from_min_max(area.min, pos2(area.right(), rule_y)),
            0,
            Color32::from_rgba_unmultiplied(ch.r(), ch.g(), ch.b(), if theme::is_light() { 232 } else { 210 }),
        );
        let x = area.left() + 24.;
        let title_y = area.top() + 22.;
        let title_text = self.chat_title();
        let mut title_x = x;
        if self.chat.is_cloud() {
            art::glyph(&p, pos2(x + 7., title_y), '\u{e774}', 13., theme::primary());
            title_x += 20.;
        }

        let actions_left = if self.renaming {
            area.right()
        } else {
            self.chat_actions(ui, area, None)
        };
        let title_max = actions_left - 16. - title_x;
        if self.renaming {
            let edit_r = rect(pos2(title_x - 6., title_y - 14.), (title_max - 122.).clamp(60.,380.), 28.);
            pill(ui, edit_r);
            let resp = ui.place(
                edit_r.shrink2(vec2(10., 4.)),
                TextEdit::singleline(&mut self.rename_buf)
                    .frame(Frame::NONE)
                    .font(FontId::proportional(14.)),
            );
            let save_r = rect(pos2(edit_r.right() + 6., edit_r.top()), 52., 28.);
            let cancel_r = rect(pos2(save_r.right() + 4., edit_r.top()), 60., 28.);
            let save = ui.place(save_r, Button::new("Save")).clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            let cancel = ui.place(cancel_r, Button::new("Cancel")).clicked()
                || ui.input(|i| i.key_pressed(Key::Escape));
            if save {
                let new_title = self.rename_buf.trim().to_string();
                if !new_title.is_empty()
                    && let Some(sid) = &self.chat.id
                {
                    self.chat.title = new_title.clone();
                    if self.chat.is_cloud() {
                        if let Some(t) = &self.transport {
                            t.send(json!({
                                "id": 999,
                                "method": "_cognition.ai/session/rename",
                                "params": { "sessionId": sid, "title": new_title }
                            }));
                        }
                    } else {
                        self.hub.rename_session(sid, &new_title);
                    }
                }
                self.renaming = false;
            } else if cancel {
                self.renaming = false;
            }
        } else {
            let title_r = text_fit_font(
                ui,
                pos2(title_x, title_y - 11.),
                &title_text,
                semi(15.),
                theme::fg(),
                title_max,
            );
            ui.interact(title_r, ui.scope_id().with("chat_title"), Sense::hover())
                .on_hover_text(&title_text);
        }

        let (status, color) = if self.chat.is_cloud() {
            match (&self.chat.reconnecting, self.chat.connected) {
                (Some(rc), _) => (rc.clone(), theme::amber()),
                (None, true) => ("Devin Cloud · live".to_string(), theme::green()),
                (None, false) => ("Devin Cloud · connecting...".to_string(), theme::primary()),
            }
        } else {
            let place = if let Backend::Remote(remote) = &self.chat.backend {
                remote.display()
            } else if self.chat.is_aicore() {
                let model = if self.chat.config.model.current.is_empty() {
                    self.chat.desired_model.clone()
                } else {
                    self.chat.config.model.current.clone()
                };
                format!("aicore · {model} · {}", self.folder.display())
            } else {
                self.folder.display().to_string()
            };
            let color = if self.transport.is_none() {
                theme::sub()
            } else if self.chat.connected {
                theme::green()
            } else {
                theme::primary()
            };
            (place, color)
        };
        let status_y = title_y + 20.;
        p.circle_filled(pos2(x + 3., status_y), 3., color);
        text_fit(
            ui,
            pos2(x + 13., status_y - 8.),
            &status,
            12.,
            theme::sub(),
            title_max + title_x - x,
        );

        p.line_segment(
            [pos2(area.left(), rule_y), pos2(area.right(), rule_y)],
            Stroke::new(1., theme::border_subtle()),
        );
        rule_y
    }

    fn plan_card(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let s = theme::surface();
        p.rect_filled(
            r,
            12,
            Color32::from_rgba_unmultiplied(s.r(), s.g(), s.b(), if theme::is_light() { 244 } else { 228 }),
        );
        p.rect_stroke(
            r,
            12,
            Stroke::new(1., theme::border()),
            StrokeKind::Inside,
        );
        let done = self
            .chat
            .plan
            .iter()
            .filter(|s| s.status == "completed")
            .count();
        p.text(
            pos2(r.left() + 14., r.top() + 16.),
            Align2::LEFT_CENTER,
            "Plan",
            semi(13.),
            theme::fg(),
        );
        p.text(
            pos2(r.right() - 14., r.top() + 16.),
            Align2::RIGHT_CENTER,
            format!("{done}/{}", self.chat.plan.len()),
            semi(12.),
            theme::primary(),
        );
        if !self.chat.plan.is_empty() {
            let bar = rect(pos2(r.left() + 14., r.top() + 26.), r.width() - 28., 3.);
            p.rect_filled(bar, 1.5, theme::tint(if theme::is_light() { 20 } else { 16 }));
            let frac = done as f32 / self.chat.plan.len() as f32;
            if frac > 0. {
                p.rect_filled(rect(bar.min, bar.width() * frac, 3.), 1.5, theme::primary());
            }
        }
        let mut steps = child(
            ui,
            Rect::from_min_max(
                pos2(r.left() + 8., r.top() + 30.),
                pos2(r.right() - 8., r.bottom() - 6.),
            ),
            "chat_plan",
        );
        ScrollArea::vertical().show(&mut steps, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for step in &self.chat.plan {
                let (row_r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 21.), Sense::hover());
                let c = pos2(row_r.left() + 8., row_r.center().y);
                match step.status.as_str() {
                    "completed" => art::glyph(ui.painter(), c, '\u{e73e}', 10.5, theme::green()),
                    "in_progress" => {
                        ui.painter().circle_filled(c, 3.5, theme::primary());
                    }
                    _ => {
                        ui.painter().circle_stroke(c, 3.5, Stroke::new(1.2, theme::sub()));
                    }
                }
                text_fit(
                    ui,
                    pos2(row_r.left() + 22., row_r.top() + 2.),
                    &step.content,
                    13.,
                    if step.status == "completed" { theme::sub() } else { theme::fg() },
                    row_r.width() - 26.,
                );
            }
        });
    }
}

enum ResponseAction {
    Undo(usize),
    Branch(usize),
    /// A copy that ends before this message.
    Copy { before: usize, rewrite: bool, worktree: bool },
    Apply(String),
}

impl Chat {
    /// The messages alone, for a session that is shown but does not have the keyboard.
    pub(crate) fn watch(&mut self, ui: &mut Ui, r: Rect, width: f32, hide_thoughts: bool) {
        self.transcript(ui, r, width, hide_thoughts);
    }

    fn transcript(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        column_width: f32,
        hide_thoughts: bool,
    ) -> (Option<analysis::Location>, Option<ResponseAction>) {
        let mut selected = None;
        let mut action = None;
        let can_apply = !self.waiting && !self.stopped;
        let mut history = child(ui, r, "transcript");
        let speaker_name = self.agent_name().to_owned();
        let can_undo = self.supports_undo
            && self.connected
            && !self.waiting
            && self.id.is_some()
            && self.undo.is_none();
        // Only Devin can do this, and it can while it works.
        let can_copy = self.supports_undo
            && self.connected
            && matches!(self.backend, Backend::Local)
            && self.id.is_some()
            && self.copying.is_none();
        let prompt = |item: &ChatItem| matches!(item, ChatItem::User(_));
        let first_prompt = self.items.iter().position(prompt).unwrap_or(0);
        let last_prompt = self.items.iter().rposition(prompt).unwrap_or(0);
        let bubble_w = (column_width * 0.8).max(120.);
        let scroll = ScrollArea::vertical().id_salt(self.tab_id).stick_to_bottom(true);
        scroll_column(
            &mut history,
            scroll,
            column_width,
            |ui| {
                ui.add_space(8.);
                let layout = &mut self.transcript_layout;
                layout.prepare(
                    ui.available_width(),
                    ui.ctx().pixels_per_point(),
                    self.items.len(),
                );
                let clip = ui.clip_rect().expand(100.);
                // Spread replay and resize work across frames. Visible rows always render.
                let mut offscreen_budget = 24;
                let working = self.waiting && self.connected && !self.stopped;
                // A thought is over as soon as anything follows it.
                let live_thought_idx = self.items.len().checked_sub(1).filter(|last| {
                    working && matches!(self.items[*last], ChatItem::Thought { .. })
                });
                let runs = toolrun::runs(&self.items, working);
                let mut next_run = 0;
                let mut run: Option<(toolrun::Run, bool)> = None;
                let mut reply_starts = true;
                for i in 0..self.items.len() {
                    if run.is_some_and(|(run, _)| run.end == i) {
                        ui.add_space(8.);
                    }
                    if let Some(new) = runs.get(next_run).filter(|new| new.start == i) {
                        next_run += 1;
                        let opened = layout.groups.get(&i).copied();
                        let mut open = opened.unwrap_or_else(|| new.opens_itself(&self.items));
                        let top = ui.next_widget_position().y;
                        if top > clip.bottom() || top + 30. < clip.top() {
                            ui.add_space(30.);
                        } else {
                            let clicked = ui
                                .push_id(("tool_run", self.tab_id, i), |ui| {
                                    toolrun::header(ui, new, &self.items[new.start..new.end], open)
                                })
                                .inner;
                            if clicked {
                                open = !open;
                                layout.groups.insert(i, open);
                            }
                        }
                        run = Some((*new, open));
                    }
                    let grouped = run.filter(|(run, _)| i < run.end);
                    let item = &mut self.items[i];
                    let first = std::mem::replace(&mut reply_starts, matches!(item, ChatItem::User(_)));
                    if hide_thoughts && matches!(item, ChatItem::Thought { .. }) {
                        continue;
                    }
                    if grouped.is_some_and(|(run, open)| !run.shows(i, open)) {
                        continue;
                    }
                    // Text streams append to the current row. Expanded tools can replace
                    // their output, so always measure those even if the length matches.
                    let bytes = match item {
                        ChatItem::User(text)
                        | ChatItem::Assistant(text)
                        | ChatItem::Notice(text) => text.len(),
                        ChatItem::Thought { text, expanded } => {
                            text.len() + usize::from(*expanded)
                        }
                        ChatItem::Tool(tool) => {
                            tool.status.len() + tool.output.len() + usize::from(tool.expanded)
                        }
                        ChatItem::Image(picture) => picture.revision(),
                    };
                    let size = &mut layout.rows[i];
                    let expanded_row = matches!(item, ChatItem::Tool(tool) if tool.expanded || tool.streaming())
                        || matches!(item, ChatItem::Thought { expanded: true, .. });
                    let top = ui.next_widget_position().y;
                    let height = size.estimated_height(bytes, layout.width);
                    let offscreen = top > clip.bottom() || top + height < clip.top();
                    if offscreen
                        && !expanded_row
                        && size.skip_offscreen(ui, bytes, height, &mut offscreen_budget)
                    {
                        continue;
                    }
                    let list = &mut *ui;
                    let id = list.scope_id().with(("item", self.tab_id, i));
                    let mut slot = list.available_rect_before_wrap();
                    if grouped.is_some() {
                        slot.min.x += toolrun::INDENT;
                    }
                    let ui = &mut list.new_child(UiBuilder::new().id_salt(id).max_rect(slot));
                    let t = if offscreen || size.height > 0. {
                        1.
                    } else {
                        motion::appear(ui.ctx(), id, 0.3)
                    };
                    ui.add_space((1. - t) * 10.);
                    ui.multiply_opacity(t);
                    match item {
                        ChatItem::User(body) => {
                            let shown = sessions::swarm::readable_prompt(body);
                            let body = shown.as_ref().unwrap_or(body);
                            let fill = if theme::is_light() {
                                Color32::from_gray(238)
                            } else {
                                theme::surface_alt()
                            };
                            let text = RichText::new(body.as_str())
                                .size(chat_markdown::text_size() + 0.5)
                                .line_height(Some((chat_markdown::text_size() * 1.54).round()))
                                .color(theme::fg());
                            let font = FontId::proportional(chat_markdown::text_size() + 0.5);
                            let wrap = bubble_w - 28.;
                            let galley = ui.painter().layout(body.clone(), font, theme::fg(), wrap);
                            let width = (galley.size().x.ceil() + 2.).min(wrap);
                            let column = ui.available_rect_before_wrap();
                            let slot = Rect::from_min_max(
                                pos2(column.right() - width - 28., column.top()),
                                column.max,
                            );
                            let bubble = rect(slot.min, width + 28., galley.size().y + 18.);
                            let button = Rect::from_center_size(
                                pos2(bubble.left() - 20., bubble.center().y),
                                Vec2::splat(26.),
                            );
                            let copy = button.translate(vec2(if can_undo { -28. } else { 0. }, 0.));
                            let near = ui.input(|i| {
                                i.pointer.pos.is_some_and(|p| bubble.union(copy).contains(p))
                            });
                            if can_copy && near && i > first_prompt {
                                let resp = hit(ui, copy, "copy_to_here")
                                    .on_hover_text("Write this message again in a copy of the session");
                                let ink = theme::sub();
                                art::icon_resp(ui, copy.center(), snapicon::Icon::GitBranch, 13., ink, &resp);
                                if resp.clicked() {
                                    action = Some(ResponseAction::Copy { before: i, rewrite: true, worktree: false });
                                }
                            }
                            if can_undo && near {
                                let resp = hit(ui, button, "undo_to_here")
                                    .on_hover_text("Undo back to this message");
                                art::icon_resp(
                                    ui,
                                    button.center(),
                                    snapicon::Icon::Undo,
                                    13.,
                                    theme::sub(),
                                    &resp,
                                );
                                if resp.clicked() {
                                    action = Some(ResponseAction::Undo(i));
                                }
                            }
                            ui.scope_builder(UiBuilder::new().max_rect(slot), |ui| {
                                Frame::new()
                                    .fill(fill)
                                    .corner_radius(16)
                                    .inner_margin(Margin::symmetric(14, 9))
                                    .show(ui, |ui| {
                                        ui.set_width(width);
                                        ui.add(Label::new(text).wrap().selectable(true));
                                    });
                            });
                            ui.add_space(if theme::desktop() { 18. } else { 16. });
                        }
                        ChatItem::Assistant(body) => {
                            if first && speaker_name != "Devin" {
                                let (head, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 22.),
                                    Sense::hover(),
                                );
                                art::revin_logo_sized(
                                    ui.painter(),
                                    pos2(head.left() + 8., head.center().y),
                                    15.,
                                    theme::primary(),
                                );
                                ui.painter().text(
                                    pos2(head.left() + 26., head.center().y),
                                    Align2::LEFT_CENTER,
                                    speaker_name.as_str(),
                                    semi(14.),
                                    theme::fg(),
                                );
                                ui.add_space(2.);
                            }
                            let structured = match self.backend {
                                Backend::Analysis(profile) => {
                                    analysis::show(ui, profile, body, &mut selected)
                                }
                                _ => false,
                            };
                            if !structured {
                                let plan = sessions::swarm::readable_plan(body);
                                chat_markdown::show(ui, plan.as_deref().unwrap_or(body), theme::fg());
                            }
                            if can_apply
                                && let Some(edit) = &self.inline_edit
                                && let Some(code) = edit.replacement(i, body)
                                && ui
                                    .button("Apply to selection")
                                    .on_hover_text("Review the change in the editor before saving")
                                    .clicked()
                            {
                                action = Some(ResponseAction::Apply(code.to_owned()));
                            }
                            if ui.rect_contains_pointer(ui.min_rect())
                                || Popup::is_id_open(ui.ctx(), id.with("reply_menu"))
                            {
                                let button = Rect::from_min_size(
                                    ui.min_rect().right_bottom() - vec2(26., 22.),
                                    vec2(26., 22.),
                                );
                                let more = ui
                                    .place(button, Button::new("…"))
                                    .on_hover_text("Response actions");
                                Popup::menu(&more).id(id.with("reply_menu")).show(|ui| {
                                    if ui.button("Copy response").clicked() {
                                        ui.ctx().copy_text(body.clone());
                                        ui.close();
                                    }
                                    if can_copy && i < last_prompt {
                                        let copies = [
                                            ("Duplicate from here", "A copy with everything the agent knew after this turn. The original goes on"),
                                            ("Duplicate in a worktree", "The same, in its own folder made from the last commit, so both can edit files"),
                                        ];
                                        for (at, (label, about)) in copies.into_iter().enumerate() {
                                            if ui.button(label).on_hover_text(about).clicked() {
                                                action = Some(ResponseAction::Copy { before: i, rewrite: false, worktree: at == 1 });
                                                ui.close();
                                            }
                                        }
                                    }
                                    if ui.button("Branch into new draft")
                                        .on_hover_text("Attach the conversation up to this response")
                                        .clicked()
                                    {
                                        action = Some(ResponseAction::Branch(i));
                                        ui.close();
                                    }
                                });
                            }
                            ui.add_space(if theme::desktop() { 6. } else { 12. });
                        }
                        ChatItem::Thought { text, expanded } => {
                            let is_live = live_thought_idx == Some(i);
                            let steps = thinking::steps(text);
                            let (row_r, resp) = hover_row(ui, 26.);
                            let resp_id = resp.id;
                            let y = row_r.center().y;
                            let quiet = 0.35 + 0.65 * motion::hover(ui.ctx(), &resp);
                            art::chevron(
                                ui.painter(),
                                pos2(row_r.right() - 14., y),
                                chevron_dir(ui, &resp, *expanded),
                                theme::sub().gamma_multiply(quiet),
                            );
                            let ink = if is_live { theme::accent() } else { theme::sub() };
                            let mark = pos2(row_r.left() + 14., y);
                            toolicon::show(ui, mark, 15., toolicon::Glyph::Brain, ink, &resp, is_live);
                            let text_at = pos2(row_r.left() + 30., y);
                            let font = FontId::proportional(13.);
                            let label_right = if is_live {
                                // The turn row below counts the time and tells the jokes.
                                let time = ui.input(|i| i.time);
                                thinking::shimmer(ui, text_at, "Thinking", font, time)
                            } else {
                                ui.painter()
                                    .text(text_at, Align2::LEFT_CENTER, "Thought", font, theme::sub())
                                    .right()
                            };
                            let meta = if steps.len() > 1 {
                                count_label(steps.len() as u64, "step", "steps")
                            } else {
                                String::new()
                            };
                            let mut cursor_x = label_right + 8.;
                            if *expanded && !meta.is_empty() && row_r.right() - cursor_x > 90. {
                                let meta_r = ui.painter().text(
                                    pos2(cursor_x, row_r.center().y),
                                    Align2::LEFT_CENTER,
                                    &meta,
                                    FontId::proportional(11.),
                                    theme::sub(),
                                );
                                cursor_x = meta_r.right() + 10.;
                            }
                            if !*expanded {
                                // The newest step while it streams; afterwards, where it ended up.
                                let preview =
                                    steps.last().map(|s| thinking::summary(*s)).unwrap_or_default();
                                let avail = row_r.right() - cursor_x - 28.;
                                if avail > 40. && !preview.is_empty() {
                                    centered_label(
                                        ui,
                                        pos2(cursor_x, row_r.center().y),
                                        &preview,
                                        FontId::proportional(12.),
                                        theme::sub(),
                                        avail,
                                    );
                                }
                            }
                            if resp
                                .on_hover_text(if *expanded {
                                    "Hide reasoning path"
                                } else {
                                    "Show reasoning path"
                                })
                                .clicked()
                            {
                                *expanded = !*expanded;
                            }
                            if *expanded {
                                ui.multiply_opacity(motion::appear(
                                    ui.ctx(),
                                    resp_id.with("details"),
                                    motion::OPEN,
                                ));
                                thinking::show(ui, text, is_live);
                            }
                            ui.add_space(if *expanded { 6. } else { 1. });
                        }
                        ChatItem::Tool(tc) => {
                            let resp = tool_header(ui, tc);
                            if resp.clicked() {
                                tc.expanded = !tc.expanded;
                            }
                            if !tc.expanded && tc.streaming() {
                                live_output(ui, &tc.output);
                            }
                            if tc.expanded && (!tc.input.is_empty() || !tc.output.is_empty()) {
                                ui.multiply_opacity(motion::appear(
                                    ui.ctx(),
                                    resp.id.with("details"),
                                    motion::OPEN,
                                ));
                                toolrun::details(ui, tc);
                            }
                            ui.add_space(if tc.expanded { 8. } else { 1. });
                        }
                        ChatItem::Image(picture) => {
                            pictures::show(ui, picture);
                            ui.add_space(14.);
                        }
                        ChatItem::Notice(msg) => {
                            let err_col = theme::red();
                            Frame::new()
                                .fill(err_col.gamma_multiply(if theme::is_light() { 0.11 } else { 0.16 }))
                                .stroke(Stroke::new(
                                    1.,
                                    err_col.gamma_multiply(0.35),
                                ))
                                .corner_radius(8)
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(msg.as_str())
                                                .size(13.)
                                                .color(err_col),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(10.);
                        }
                    }
                    let height = ui.min_size().y;
                    if grouped.is_some() {
                        // The rail that ties the calls to their summary.
                        let x = slot.left() - toolrun::INDENT + 14.;
                        list.painter().vline(
                            x,
                            slot.top()..=slot.top() + height,
                            Stroke::new(1., theme::border()),
                        );
                    }
                    if t >= 1. {
                        size.measure(bytes, height);
                    }
                    list.add_space(height);
                }
                let clock = Id::unique(("turn_clock", self.tab_id));
                if self.waiting {
                    let now = ui.input(|i| i.time);
                    let started = ui.data(|d| d.get_temp::<Option<f64>>(clock)).flatten();
                    let started = started.unwrap_or(now);
                    // Written every frame, or it expires while a long turn is running.
                    ui.data_mut(|d| d.insert_temp(clock, Some(started)));
                    let mut busy = false;
                    let label = if !self.connected {
                        format!("Connecting to {speaker_name}")
                    } else if self.stopped {
                        "Stopping".into()
                    } else if !self.permissions.is_empty() {
                        if self.permissions.first().is_some_and(requests::is_question) {
                            "Waiting for your answer".into()
                        } else {
                            "Waiting for your approval".into()
                        }
                    } else {
                        busy = true;
                        let plain =
                            if live_thought_idx.is_some() { "Thinking" } else { "Working" };
                        let seed = self.tab_id ^ (started as u64);
                        thinking::label(plain, now - started, seed).to_owned()
                    };
                    ui.add_space(12.);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                    let y = r.center().y;
                    art::revin_loader_at(
                        ui.painter(),
                        pos2(r.left() + 14., y),
                        20.,
                        theme::primary(),
                        now,
                    );
                    let at = pos2(r.left() + 32., y);
                    let shown = if busy {
                        thinking::shimmer(ui, at, &label, semi(13.), now)
                    } else {
                        ui.painter()
                            .text(at, Align2::LEFT_CENTER, label, semi(13.), theme::fg2())
                            .right()
                    };
                    let seconds = (now - started) as u64;
                    if seconds >= 3 {
                        let elapsed = if seconds < 60 {
                            format!("{seconds}s")
                        } else {
                            format!("{}m {:02}s", seconds / 60, seconds % 60)
                        };
                        ui.painter().text(
                            pos2(shown + 8., y),
                            Align2::LEFT_CENTER,
                            elapsed,
                            FontId::proportional(12.),
                            theme::sub(),
                        );
                    }
                    ui.ctx().request_repaint();
                } else {
                    ui.data_mut(|d| d.insert_temp(clock, None::<f64>));
                }
                ui.add_space(12.);
            },
        );
        (selected, action)
    }
}

impl App {
    fn stop_if_requested(&mut self, ui: &Ui, clicked: bool) {
        let shortcut =
            ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Backspace));
        if clicked || shortcut {
            self.stop();
        }
    }

    fn queue_space(&self) -> f32 {
        if self.chat.waiting
            && !self.chat.stopped
            && (!self.draft.is_empty() || !self.attachments.is_empty())
        {
            84.
        } else {
            0.
        }
    }

    pub(super) fn session_mode_picker(
        &mut self,
        ui: &mut Ui,
        c: Rect,
        mode_slot: Option<Rect>,
    ) -> Rect {
        if self.chat.is_third_party() && self.chat.config.mode.choices.is_empty() {
            let at = pos2(c.left() + 66., model_picker::toolbar_y(c) - 13.);
            return Rect::from_min_size(at, vec2(0., 26.));
        }
        let modes = if self.chat.is_aicore() && self.chat.config.mode.choices.is_empty() {
            byom::AicorePrefs::mode_choices()
        } else if self.chat.config.mode.choices.is_empty() {
            self.hub.config.mode.choices.clone()
        } else {
            self.chat.config.mode.choices.clone()
        };
        let cur_mode = if self.chat.config.mode.current.is_empty() {
            self.mode_for(self.chat.target())
        } else {
            self.chat.config.mode.current.clone()
        };
        let active_mode = modes
            .iter()
            .find(|m| m.value == cur_mode)
            .cloned()
            .unwrap_or_else(|| agent::ConfigChoice {
                value: cur_mode.clone(),
                name: cur_mode.clone(),
                description: String::new(),
                icon: String::new(),
            });
        let width = model_picker::mode_button_width(ui, &active_mode.name);
        let mode_r = if let Some(slot) = mode_slot {
            rect(slot.right_top() - vec2(width.min(slot.width()), 0.), width.min(slot.width()), slot.height())
        } else {
            model_picker::mode_rect(c, 70., width)
        };
        let mode = model_picker::mode_button(ui, mode_r, "chat_mode", &active_mode);
        let mut next_mode = model_picker::show_mode_menu(&mode, &modes, &cur_mode);
        if next_mode.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
            next_mode = model_picker::cycle_mode(&modes, &cur_mode);
        }
        if let Some(m) = next_mode {
            self.remember_mode(m.clone(), self.chat.target());
            if let Some(req) = self.chat.set_config("mode", &m)
                && let Some(t) = &self.transport
            {
                t.send(req);
            }
        }

        mode_r
    }

    fn chat_composer(&mut self, ui: &mut Ui, c: Rect, running_cloud: bool) {
        let layout = Composer::session(c.width(), running_cloud);
        let radius = if theme::desktop() {
            layout.radius
        } else if self.view == View::Editor {
            10
        } else {
            8
        };
        if running_cloud && !theme::is_light() {
            ui.painter().rect_filled(c, radius, Color32::from_gray(37));
            ui.painter().rect_stroke(
                c,
                radius,
                Stroke::new(1., theme::border()),
                StrokeKind::Inside,
            );
        } else if self.transport.is_some() {
            composer_frame(ui, c, radius);
        } else {
            self.art.panel(ui, c, radius);
        }
        let p = ui.painter().clone();
        if self.transport.is_none() {
            p.text(
                pos2(c.center().x, c.top() + 32.),
                Align2::CENTER_CENTER,
                "Session disconnected",
                FontId::proportional(13.5),
                theme::sub(),
            );
            let back_r =
                Rect::from_center_size(pos2(c.center().x - 62., c.top() + 70.), vec2(112., 30.));
            let again_r =
                Rect::from_center_size(pos2(c.center().x + 62., c.top() + 70.), vec2(112., 30.));
            if ui.place(back_r, Button::new("Back to home")).clicked() {
                self.park_chat();
            }
            if ui.place(again_r, Button::new("Reconnect")).clicked() {
                self.reconnect();
            }
            return;
        }

        let enter_send = self.prompt_field(ui, c, false, self.queue_space(), radius, running_cloud);
        let has_draft = !self.draft.trim().is_empty() || !self.attachments.is_empty();
        let mut send = layout.send(c);
        let y = send.center().y;
        let stop_only = running_cloud && !has_draft && !self.chat.stopped;
        if stop_only {
            send.min.x = send.right() - 28.;
        }
        let primary_tip = if self.chat.waiting {
            if self.chat.stopped {
                "Disconnect".to_string()
            } else {
                format!("Stop Devin ({}Shift+Backspace)", platform::SHORTCUT)
            }
        } else {
            "Send (Enter)".to_string()
        };
        let (send_resp, menu_action) = if stop_only {
            let resp = hit(ui, send, "chat_stop").on_hover_text(primary_tip);
            let fill = if theme::is_light() {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            p.circle_filled(send.center(), 14., fill);
            p.rect_filled(
                Rect::from_center_size(send.center(), Vec2::splat(14.)),
                2,
                theme::solid_bg(),
            );
            focus_outline(&p, send, 14, &resp);
            (resp, None)
        } else {
            let (main, more) = model_picker::send_split_button(
                ui,
                send,
                "chat_send",
                self.chat.waiting,
                self.chat.waiting || has_draft,
                &primary_tip,
            );
            let action = model_picker::show_chat_send_menu(
                &more,
                self.chat.waiting,
                self.chat.stopped,
                has_draft,
                self.chat.supports_steering.then_some(!self.prefs.desktop.queue),
                self.prefs.desktop.enter_sends,
                self.chat.id.is_some(),
            );
            (main, action)
        };
        let send_clicked = send_resp.clicked();
        let mut do_send = false;
        let mut do_queue = false;
        let mut do_steer = false;
        let mut do_side_chat = false;
        let mut do_stop = false;
        match menu_action {
            Some(model_picker::ChatSendAction::SendNow) => do_send = true,
            Some(model_picker::ChatSendAction::Queue) => do_queue = true,
            Some(model_picker::ChatSendAction::SideChat) => do_side_chat = true,
            Some(model_picker::ChatSendAction::Steer) => do_steer = true,
            Some(model_picker::ChatSendAction::AutoSteer) => {
                self.prefs.desktop.queue ^= true;
                self.save_prefs();
            }
            Some(model_picker::ChatSendAction::Stop) => do_stop = true,
            Some(model_picker::ChatSendAction::NewSession) => {
                self.open_new();
                self.goto_view(View::Sessions);
            }
            None => {}
        }
        let sending = send_clicked || do_send || do_queue || enter_send;
        if sending
            && let Some(slash_menu::ClientSlash::Swarm(goal)) =
                slash_menu::parse_client_slash(&self.draft)
        {
            let goal = goal.to_owned();
            self.draft.clear();
            self.start_swarm(goal);
        } else if self.chat.waiting {
            self.stop_if_requested(ui, send_clicked || do_stop);
            let shortcut = has_draft
                && !self.editor.picker_open()
                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
            if do_side_chat {
                let raw = std::mem::take(&mut self.draft);
                let rest = match slash_menu::parse_client_slash(&raw) {
                    Some(slash_menu::ClientSlash::SideChat(r)) => r.to_owned(),
                    _ => raw,
                };
                let atts = std::mem::take(&mut self.attachments);
                self.start_child_with(rest, atts);
            } else if shortcut
                && self.chat.id.is_some()
                && let Some(slash_menu::ClientSlash::SideChat(rest)) =
                    slash_menu::parse_client_slash(&self.draft)
            {
                let rest = rest.to_owned();
                self.draft.clear();
                let atts = std::mem::take(&mut self.attachments);
                self.start_child_with(rest, atts);
            } else if has_draft && !self.chat.stopped {
                let steerable = self.chat.supports_steering;
                let auto = steerable && !self.prefs.desktop.queue;
                let slot = rect(pos2(c.right() - 88., c.top() + 5.), 72., 23.);
                let button = ui.place(slot, Button::new(if auto { "Send now" } else { "Queue" })).clicked();
                // The other choice is on Ctrl+Enter, unless that is the only way to send.
                let other = shortcut && self.prefs.desktop.enter_sends && steerable;
                let main = button || enter_send || shortcut && !other;
                do_steer |= if auto { main } else { other };
                do_queue |= if auto { other } else { main };
                if do_steer || do_queue {
                    let raw = std::mem::take(&mut self.draft);
                    let text = match slash_menu::parse_client_slash(&raw) {
                        Some(slash_menu::ClientSlash::Queue(rest)) => {
                            do_steer = false;
                            rest.to_owned()
                        }
                        _ => raw,
                    };
                    if do_steer {
                        let files = std::mem::take(&mut self.attachments);
                        self.steer(text, files);
                    } else if !text.trim().is_empty() || !self.attachments.is_empty() {
                        self.chat.queue.push_back(sessions::FollowUp {
                            text,
                            files: std::mem::take(&mut self.attachments),
                        });
                    }
                }
            }
        } else {
            let clicked = send_clicked
                || do_send
                || enter_send
                || (!self.editor.picker_open()
                    && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)));
            if do_side_chat {
                let raw = std::mem::take(&mut self.draft);
                let rest = match slash_menu::parse_client_slash(&raw) {
                    Some(slash_menu::ClientSlash::SideChat(r)) => r.to_owned(),
                    _ => raw,
                };
                let atts = std::mem::take(&mut self.attachments);
                self.start_child_with(rest, atts);
            } else if clicked
                && has_draft
                && !self.chat.supports_images
                && crate::attachments::has_image(&self.attachments)
            {
                self.notice =
                    "This agent cannot accept images. Remove them or choose a different agent."
                        .into();
            } else if clicked && has_draft {
                let prompt = std::mem::take(&mut self.draft);
                let atts = std::mem::take(&mut self.attachments);
                match slash_menu::parse_client_slash(&prompt) {
                    Some(slash_menu::ClientSlash::SideChat(rest)) if self.chat.id.is_some() => {
                        self.start_child_with(rest.to_owned(), atts);
                    }
                    Some(slash_menu::ClientSlash::Queue(rest)) => {
                        self.send_chat_prompt(rest.to_owned(), atts);
                    }
                    _ => {
                        self.send_chat_prompt(prompt, atts);
                    }
                }
            }
        }

        let voice_left = if running_cloud && c.width() < 310. {
            send.left() - 4.
        } else {
            self.voice_buttons(ui, send.left() - if running_cloud { 5. } else { 6. }, y)
        };

        let mode_r = if !running_cloud {
            self.session_mode_picker(ui, c, None)
        } else if self.chat.config.mode.choices.len() > 1 {
            let slot = rect(pos2(c.left() + 72., y - 13.), 28., 26.);
            self.session_mode_picker(ui, c, Some(slot))
        } else {
            Rect::from_min_size(pos2(c.left() + 72., y), Vec2::ZERO)
        };
        // Devin's own models mean nothing to another agent.
        let no_models =
            self.chat.is_third_party() && self.chat.config.model.choices.is_empty();
        let model_options = if self.chat.config.model.choices.is_empty() && !self.chat.is_aicore() {
            &self.hub.config.model
        } else {
            &self.chat.config.model
        };
        let models = &model_options.choices;
        let cur_model = if self.chat.config.model.current.is_empty() {
            self.model_for(self.chat.target())
        } else {
            self.chat.config.model.current.clone()
        };
        let cur_thought = if self.chat.config.thought.current.is_empty() {
            self.thought_for()
        } else {
            self.chat.config.thought.current.clone()
        };
        let cur_speed = if self.chat.config.speed.current.is_empty() {
            self.speed_for()
        } else {
            self.chat.config.speed.current.clone()
        };
        let live_thoughts = if self.chat.config.thought.choices.is_empty() {
            &self.hub.config.thought.choices
        } else {
            &self.chat.config.thought.choices
        };
        let live_speeds = if self.chat.config.speed.choices.is_empty() {
            &self.hub.config.speed.choices
        } else {
            &self.chat.config.speed.choices
        };
        let model_name = model_picker::button_label(
            models,
            &cur_model,
            &cur_thought,
            &cur_speed,
            self.chat.is_aicore(),
        );
        let (model, folder_action) = if running_cloud {
            let width = (text_width(ui, &model_name, FontId::proportional(13.)) + 32.)
                .min((voice_left - mode_r.right() - 2.).max(0.));
            let r = rect(pos2(voice_left - width, y - 14.), width, 28.);
            (
                model_picker::cloud_button(ui, r, &cur_model, &model_name),
                None,
            )
        } else {
            let model_width = if no_models { 0. } else { label_w(ui, &model_name, 200.) + 32. };
            let model_r = model_picker::model_rect(c, mode_r, voice_left, model_width);
            let model = if no_models {
                ui.interact(model_r, ui.scope_id().with("no_model"), Sense::hover())
            } else {
                model_picker::button(ui, model_r, "chat_model", &cur_model, &model_name)
            };

            let usage_slot = if self.chat.usage.size > 0 { 26. } else { 0. };
            let folder_limit = if model_picker::extra_height(c.width()) > 0. {
                voice_left
            } else {
                model_r.left() - 4. - usage_slot
            };
            let folder_w =
                model_picker::folder_button_width(ui, &model_picker::folder_name(&self.folder));
            let (folder_r, folder_icon_only) =
                model_picker::folder_rect(c, mode_r, folder_limit, folder_w);
            let folder = model_picker::folder_button(
                ui,
                folder_r,
                "chat_folder",
                &self.folder,
                &self.git.info.branch,
                folder_icon_only,
            );
            let folder_action =
                model_picker::show_folder_menu(&folder, &self.folder, &self.prefs.recent_folders);
            (model, folder_action)
        };
        let outcome = model_picker::show_menu(
            &model,
            &mut self.model_picker_state,
            models,
            (theme::desktop() && self.chat.is_cloud()).then_some(&model_options.groups),
            &self.catalog.models,
            &self.prefs.pinned_models,
            &self.prefs.recent_models,
            &cur_model,
            &cur_model,
            live_thoughts,
            &cur_thought,
            live_speeds,
            &cur_speed,
            self.chat.is_aicore(),
        );
        let switching_model = outcome.model.is_some();
        if let Some(m) = outcome.model {
            self.remember_model(m.clone(), self.chat.target());
            if let Some(req) = self.chat.set_config("model", &m)
                && let Some(t) = &self.transport
            {
                t.send(req);
            }
        }
        if let Some(th) = outcome.thought {
            self.remember_thought(th.clone());
            if let Some(req) = self.chat.set_config("thought_level", &th)
                && let Some(t) = &self.transport
            {
                t.send(req);
            }
        }
        if let Some(sp) = outcome.speed {
            self.remember_speed(sp.clone());
            let target = if switching_model {
                Some(sp)
            } else {
                self.chat.config.speed.speed_change(&sp)
            };
            if let Some(target) = target
                && let Some(req) = self.chat.set_config("speed", &target)
                && let Some(t) = &self.transport
            {
                t.send(req);
            }
        }
        if let Some(pin) = outcome.toggle_pin {
            self.toggle_pin_model(pin);
        }
        if outcome.manage && self.chat.is_aicore() {
            self.open_settings(account::SettingsTab::Harness);
        } else if outcome.manage {
            self.open_tools(tools_view::ToolsTab::Models);
        }
        self.apply_folder_action(folder_action);

        let usage = &self.chat.usage;
        if usage.size > 0 {
            let pct = (usage.used as f64 / usage.size as f64 * 100.).min(100.);
            let usage_r = rect(
                pos2(model.rect.left() - 8. - 18., model.rect.center().y - 9.),
                18.,
                18.,
            );
            if usage_r.left() > mode_r.right() + if running_cloud { 8. } else { 34. } {
                let resp = ui.interact(usage_r, ui.scope_id().with("chat_usage"), Sense::hover());
                let hover_t = motion::hover(ui.ctx(), &resp);
                let center = usage_r.center();
                if hover_t > 0.01 {
                    p.circle_filled(center, 11., theme::tint((hover_t * 24.) as u8));
                }
                let radius = 7.;
                let stroke_w = 2. + hover_t * 0.4;
                let color = if pct >= 90. {
                    theme::red()
                } else if pct >= 70. {
                    theme::amber()
                } else {
                    theme::primary()
                };
                let track = theme::sub().gamma_multiply(if theme::is_light() { 0.45 } else { 0.60 });
                p.circle_stroke(center, radius, Stroke::new(stroke_w, track));
                let raw_frac = (pct / 100.).clamp(0., 1.) as f32;
                let frac = motion::slide(ui.ctx(), resp.id.with("usage_arc"), raw_frac).clamp(0., 1.);
                if frac > 0. {
                    let span = frac.max(0.08) * std::f32::consts::TAU;
                    let segs = ((span / std::f32::consts::TAU) * 32.).ceil().max(2.) as usize;
                    let start = -std::f32::consts::FRAC_PI_2;
                    let pts: Vec<Pos2> = (0..=segs)
                        .map(|i| {
                            let a = start + span * (i as f32 / segs as f32);
                            center + vec2(a.cos(), a.sin()) * radius
                        })
                        .collect();
                    p.add(Shape::line(pts, Stroke::new(stroke_w, color)));
                }
                if resp.hovered() && !Popup::is_any_open(ui.ctx()) {
                    let pct_text = if pct < 10. {
                        format!("{pct:.1}%")
                    } else {
                        format!("{pct:.0}%")
                    };
                    let remaining = usage.size.saturating_sub(usage.used);
                    let cached_text = if usage.cached_tokens > 0 && usage.input_tokens > 0 {
                        let cache_pct =
                            (usage.cached_tokens as f64 / usage.input_tokens as f64 * 100.)
                                .min(100.);
                        format!("{} ({cache_pct:.0}%)", format_commas(usage.cached_tokens))
                    } else {
                        format_commas(usage.cached_tokens)
                    };
                    let detail_row = |ui: &mut Ui, label: &str, value: String| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(label).size(11.5).color(theme::sub()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(value).font(semi(11.5)).color(theme::fg()));
                            });
                        });
                    };
                    Popup::from_response(&resp)
                        .kind(PopupKind::Tooltip)
                        .align(RectAlign::TOP_END)
                        .gap(8.)
                        .width(268.)
                        .sense(Sense::hover())
                        .show(|ui| {
                            ui.multiply_opacity(motion::appear(
                                ui.ctx(),
                                resp.id.with("usage_tip"),
                                0.12,
                            ));
                            ui.spacing_mut().item_spacing.y = 6.;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Context window")
                                        .font(semi(12.5))
                                        .color(theme::fg()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(&pct_text).font(semi(12.5)).color(color));
                                });
                            });
                            let (bar_r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 5.),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                bar_r,
                                3,
                                theme::sub().gamma_multiply(0.30),
                            );
                            if frac > 0. {
                                let fill_w = (bar_r.width() * frac).max(4.);
                                ui.painter().rect_filled(
                                    rect(bar_r.min, fill_w, bar_r.height()),
                                    3,
                                    color,
                                );
                            }
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {} tokens",
                                        format_commas(usage.used),
                                        format_commas(usage.size)
                                    ))
                                    .size(11.5)
                                    .color(theme::fg2()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{} left", format_commas(remaining)))
                                            .size(11.)
                                            .color(theme::sub()),
                                    );
                                });
                            });
                            Frame::new()
                                .fill(theme::surface_alt())
                                .stroke(Stroke::new(1., theme::border_subtle()))
                                .corner_radius(7)
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 4.;
                                    detail_row(ui, "Input", format_commas(usage.input_tokens));
                                    detail_row(ui, "Output", format_commas(usage.output_tokens));
                                    detail_row(ui, "Cached", cached_text);
                                    if usage.total_acus > 0. {
                                        detail_row(ui, "ACUs", format!("{:.2}", usage.total_acus));
                                    }
                                    if usage.total_credits > 0. {
                                        detail_row(
                                            ui,
                                            "Credits",
                                            format!("{:.2}", usage.total_credits),
                                        );
                                    }
                                });
                        });
                }
            }
        }
    }

    /// Non-blocking inline permission card anchored above the composer so the transcript stays scrollable.
    fn inline_permission_card(
        &mut self,
        ui: &mut Ui,
        left: f32,
        col_w: f32,
        bottom: f32,
    ) -> f32 {
        let Some(req) = self.chat.permissions.first().cloned() else {
            return 0.;
        };
        let params = &req["params"];
        let tool = &params["toolCall"];
        let req_id = ui.scope_id().with(("perm_inline", req["id"].to_string()));
        let details_id = req_id.with("details_open");
        let input = if tool["rawInput"].is_null() {
            self.chat.items.iter().rev().find_map(|item| match item {
                ChatItem::Tool(call) if tool["toolCallId"] == call.id.as_str() => Some(call.input.clone()),
                _ => None,
            })
        } else {
            Some(format!("{:#}", tool["rawInput"]))
        }
        .unwrap_or_default();
        let has_input = !input.is_empty();
        let show_details = has_input
            && ui.data(|d| d.get_temp::<bool>(details_id).unwrap_or(false));
        // Devin names the tool in the call before the request, not in the request itself.
        let known = self.chat.items.iter().rev().find_map(|item| match item {
            ChatItem::Tool(call) if tool["toolCallId"] == call.id.as_str() => {
                Some(call.title.clone())
            }
            _ => None,
        });
        let known_title = known.unwrap_or_default();
        let title = tool["title"].as_str().unwrap_or(if known_title.is_empty() {
            "Tool request"
        } else {
            &known_title
        });
        let title_rows = (text_width(ui, title, FontId::proportional(13.))
            / (col_w - 64.).max(80.))
        .ceil()
        .clamp(1., 2.);
        let command = tool["_meta"]["cognition.ai/editableCommand"].as_str();
        let card_h = 92.
            + title_rows * 17.
            + if show_details { 116. } else { 0. }
            + if command.is_some() { 62. } else { 0. };
        let t = motion::appear(ui.ctx(), req_id, 0.18);
        let shown_h = (card_h + 10.) * t;
        let card_r = rect(pos2(left, bottom - card_h + (1. - t) * 14.), col_w, card_h);
        let mut card_ui = ui.new_child(UiBuilder::new().id_salt(req_id).max_rect(card_r));
        card_ui.multiply_opacity(t);
        let mut answer = None;
        let mut toggle_details = false;
        let mut edited = command.map(|command| match self.chat.edited_command.take() {
            Some((id, text)) if id == req["id"] => text,
            _ => command.to_owned(),
        });
        let changed = |text: &Option<String>| {
            text.as_deref()
                .is_some_and(|text| !text.trim().is_empty() && Some(text) != command)
        };
        let writing = !self.draft.is_empty() || !self.attachments.is_empty();
        Frame::new()
            .fill(theme::desktop_card())
            .stroke(Stroke::new(1., theme::amber().gamma_multiply(0.55)))
            .corner_radius(12)
            .inner_margin(Margin::symmetric(14, 10))
            .show(&mut card_ui, |ui| {
                ui.set_width((col_w - 28.).max(100.));
                ui.horizontal(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                    snapicon::paint(
                        ui.painter(),
                        ic_r.center(),
                        snapicon::Icon::ShieldCheck,
                        14.,
                        theme::amber(),
                        0.,
                    );
                    ui.label(
                        RichText::new(format!("{} needs permission", self.chat.agent_name()))
                            .font(semi(13.))
                            .color(theme::fg()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if has_input {
                            let lbl = if show_details { "Hide details" } else { "Details" };
                            if ui.small_button(lbl).clicked() {
                                toggle_details = true;
                            }
                        }
                        let scope = if self.chat.is_cloud() {
                            "Devin Cloud".to_string()
                        } else {
                            model_picker::folder_name(&self.folder)
                        };
                        ui.label(RichText::new(scope).size(11.5).color(theme::sub()));
                    });
                });
                ui.add_space(3.);
                ui.add(
                    Label::new(RichText::new(title).size(13.).color(theme::fg2())).truncate(),
                );
                if let Some(text) = &mut edited {
                    ui.add_space(6.);
                    let width = ui.available_width() - 4.;
                    ui.add(
                        TextEdit::multiline(text)
                            .id_salt(("command", req_id))
                            .font(FontId::monospace(12.))
                            .desired_rows(2)
                            .desired_width(width),
                    );
                }
                let is_edited = changed(&edited);
                if show_details {
                    ui.add_space(6.);
                    Frame::new()
                        .fill(theme::surface_alt())
                        .stroke(Stroke::new(1., theme::border_subtle()))
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical().max_height(88.).show(ui, |ui| {
                                ui.label(
                                    RichText::new(input.as_str())
                                        .monospace()
                                        .size(11.5)
                                        .color(theme::fg2()),
                                );
                            });
                        });
                }
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    let mut first_id = None;
                    let mut reject = None;
                    let mut always = None;
                    let mut others = Vec::new();
                    if let Some(options) = params["options"].as_array() {
                        for (i, opt) in options.iter().enumerate() {
                            let (Some(id), Some(name)) =
                                (opt["optionId"].as_str(), opt["name"].as_str())
                            else {
                                continue;
                            };
                            // One Reject button: the agent's own, on Esc.
                            if opt["kind"] == "reject_once" {
                                reject = Some(id.to_owned());
                                continue;
                            }
                            // An edited command is approved once, never for good.
                            if is_edited && opt["kind"] != "allow_once" {
                                continue;
                            }
                            let i = if is_edited { 0 } else { i };
                            if i == 0 {
                                first_id = Some(id.to_owned());
                            }
                            let label = if is_edited {
                                format!("Run edited command  {}", requests::hint("Enter"))
                            } else if i == 0 {
                                format!("{name}  {}", requests::hint("Enter"))
                            } else if opt["kind"] == "allow_always" && always.is_none() {
                                always = Some(id.to_owned());
                                format!("{}  {}", short(name, 40), requests::hint("Shift+Enter"))
                            } else {
                                // Devin can offer seven scopes. The rest go in a menu.
                                others.push((id.to_owned(), name.to_owned()));
                                continue;
                            };
                            let button = if i == 0 {
                                Button::new(RichText::new(label).color(theme::on_primary()))
                                    .fill(theme::primary())
                                    .corner_radius(7)
                            } else {
                                Button::new(label).corner_radius(7)
                            };
                            if ui.add(button).on_hover_text(name).clicked() {
                                answer = Some(Some(id.to_owned()));
                            }
                        }
                    }
                    if !others.is_empty() {
                        let more = ui.add(Button::new("More…").corner_radius(7));
                        Popup::menu(&more).id(req_id.with("more")).show(|ui| {
                            for (id, name) in &others {
                                if ui.button(short(name, 90)).clicked() {
                                    answer = Some(Some(id.clone()));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if ui
                        .add(Button::new("Reject  [Esc]").corner_radius(7))
                        .clicked()
                    {
                        answer = Some(reject.clone());
                    }
                    // Typing a message must never approve something, nor may a key pressed
                    // just before the card appeared.
                    if answer.is_none() && !writing && t >= 1. {
                        let pressed = |keys| ui.ctx().input_mut(|i| i.consume_key(keys, Key::Enter));
                        if pressed(Modifiers::COMMAND | Modifiers::SHIFT) {
                            answer = always.map(Some);
                        } else if pressed(Modifiers::COMMAND) {
                            answer = first_id.clone().map(Some);
                        }
                    }
                    if answer.is_none() && t >= 1. && !ui.ctx().wants_keyboard_input() {
                        let approved = ui
                            .ctx()
                            .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Y));
                        let rejected = ui
                            .ctx()
                            .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                        if approved && let Some(id) = first_id {
                            answer = Some(Some(id));
                        } else if rejected {
                            answer = Some(reject);
                        }
                    }
                });
            });
        self.chat.edited_command = changed(&edited)
            .then(|| edited.map(|text| (req["id"].clone(), text)))
            .flatten();
        if toggle_details {
            ui.data_mut(|d| d.insert_temp(details_id, !show_details));
        }
        if let Some(option) = answer {
            let reply = self.chat.answer(option.as_deref());
            if let Some(t) = &self.transport {
                t.send(reply);
            }
        }
        shown_h
    }

    /// Ways to sign in to a third-party agent that asked for it. Returns the height used.
    fn sign_in_card(&mut self, ui: &mut Ui, left: f32, width: f32, bottom: f32) -> f32 {
        let Backend::Acp { name, cmd, args, env } = self.chat.backend.clone() else {
            return 0.;
        };
        let methods = self.chat.auth_methods.clone();
        let height = 74. + methods.len() as f32 * 40.;
        let r = rect(pos2(left, bottom - height), width, height);
        composer_frame(ui, r, 14);
        let mut card = child(ui, r.shrink2(vec2(16., 12.)), "sign_in_card");
        card.spacing_mut().item_spacing.y = 6.;
        card.label(
            RichText::new(format!("Sign in to {name}"))
                .font(semi(14.))
                .color(theme::fg()),
        );
        let mut request = None;
        for method in &methods {
            card.horizontal(|ui| {
                if ui.add(Button::new(&method.name).min_size(vec2(0., 30.))).clicked() {
                    request = Some(method.clone());
                }
                let note = if method.variables.is_empty() {
                    method.description.clone()
                } else {
                    format!("Uses {}", method.variables.join(", "))
                };
                ui.label(RichText::new(short(&note, 80)).size(12.).color(theme::sub()));
            });
        }
        let retry = card.button("I have signed in").clicked();
        let message = match request {
            Some(method) if method.terminal.is_some() => {
                let (extra, vars) = method.terminal.unwrap_or_default();
                let args: Vec<String> = args.iter().chain(&extra).cloned().collect();
                let env: Vec<(String, String)> = env.into_iter().chain(vars).collect();
                if let Err(e) = platform::run_in_terminal(&cmd, &args, &env, &self.folder) {
                    self.notice = format!("Could not open a terminal: {e}");
                }
                None
            }
            Some(method) => Some(self.chat.authenticate(&method.id)),
            None if retry => self.chat.retry_session(&self.folder),
            None => None,
        };
        if let (Some(message), Some(transport)) = (message, &self.transport) {
            transport.send(message);
        }
        height + 10.
    }

    pub fn conversation(&mut self, ui: &mut Ui, area: Rect) {
        self.mark_read();
        if theme::desktop() && theme::is_light() {
            ui.painter().rect_filled(area, 0, theme::surface());
        } else {
            self.backdrop(ui, area);
        }
        let max_width = if self.prefs.desktop.wide_chat {
            area.width().max(300.)
        } else if theme::desktop() {
            672.
        } else {
            780.
        };
        // Depends on the width alone, so the column glides while a pane opens beside it.
        let margin = ((area.width() - max_width) * 0.5).clamp(16., 28.);
        let col_w = (area.width() - 2. * margin)
            .clamp(300., max_width)
            .min(area.width() - 16.);
        let left = area.center().x - col_w / 2.;
        let compact = self.compact_chat(ui);
        let show_toolbar = area.width() >= 200.;
        let mut top = if (compact || show_toolbar)
            && !self.renaming
        {
            self.session_toolbar(ui, area) + 8.
        } else {
            self.chat_header(ui, area) + 14.
        };
        let has_plan = !self.chat.plan.is_empty();
        if !self.chat.plan.is_empty() {
            let plan_h = 36. + self.chat.plan.len().min(5) as f32 * 21.;
            let t = motion::appear(ui.ctx(), ui.scope_id().with("plan_card"), motion::OPEN);
            let mut plan_ui = ui.new_child(UiBuilder::new().id_salt("plan_card").max_rect(area));
            plan_ui.multiply_opacity(t);
            self.plan_card(
                &mut plan_ui,
                rect(pos2(left, top - (1. - t) * 10.), col_w, plan_h),
            );
            top += plan_h + 18.;
        }
        let swarm_h = self.swarm_height();
        if swarm_h > 0. {
            self.swarm_card(ui, rect(pos2(left, top), col_w, swarm_h));
            top += swarm_h + 18.;
        }
        let running_cloud = theme::desktop()
            && self.chat.is_cloud()
            && self.chat.waiting
            && self.transport.is_some();
        let width = if running_cloud {
            (area.width() - 28.).min(max_width)
        } else {
            col_w
        };
        let extra = if running_cloud {
            0.
        } else {
            model_picker::extra_height(width)
        };
        let comp_h = extra
            + if theme::desktop() && self.transport.is_some() {
                Composer::session(width, running_cloud)
                    .height(
                        ui,
                        width,
                        &self.draft,
                        !self.attachments.is_empty(),
                        self.queue_space(),
                    )
                    .min((area.height() - 110.).max(90.))
            } else if self.attachments.is_empty() {
                112.
            } else {
                140.
            };
        let composer = if running_cloud {
            rect(
                pos2(
                    area.center().x - width * 0.5 + 1.,
                    area.bottom() - 9. - comp_h,
                ),
                width,
                comp_h,
            )
        } else {
            rect(pos2(left, area.bottom() - 16. - comp_h), col_w, comp_h)
        };
        let mut transcript_bottom = composer.top()
            - if slash_menu::draft_slash_token(&self.draft).is_some()
                || slash_menu::rule_token(&self.draft).is_some()
            {
                48.
            } else {
                10.
            };
        if self.call.is_some() || self.want_call {
            // The call bar slides up out of the composer.
            let t = motion::appear(ui.ctx(), ui.scope_id().with("call_bar"), motion::OPEN);
            let bar = rect(
                pos2(left, transcript_bottom - 44. + (1. - t) * 24.),
                col_w,
                44.,
            );
            let mut bar_ui = ui.new_child(UiBuilder::new().id_salt("call_bar").max_rect(area));
            bar_ui.multiply_opacity(t);
            self.call_bar(&mut bar_ui, bar);
            transcript_bottom = transcript_bottom - (44. + 10.) * t;
        }
        if !self.chat.queue.is_empty() {
            transcript_bottom -= 32.;
            let mut bar = child(ui, rect(pos2(left, transcript_bottom), col_w, 30.), "queue");
            self.queue_bar(&mut bar);
        }
        if !self.chat.permissions.is_empty() {
            transcript_bottom -= if self.chat.permissions.first().is_some_and(requests::is_question) {
                self.question_card(ui, left, col_w, transcript_bottom)
            } else {
                self.inline_permission_card(ui, left, col_w, transcript_bottom)
            };
        }
        if self.chat.auth_needed {
            transcript_bottom -= self.sign_in_card(ui, left, col_w, transcript_bottom);
        }
        let crew = self.prefs.desktop.look.mascots.clone();
        // Cards above the composer take the ground away.
        let ground = transcript_bottom + 1.;
        let open_ground = crew.on && !running_cloud && transcript_bottom - top > 220.;
        if open_ground {
            transcript_bottom -= mascot::height(ui.ctx()) * 0.55;
        }
        let history = Rect::from_x_y_ranges(area.x_range(), top..=transcript_bottom);
        let messages = Rect::from_x_y_ranges(left..=left + col_w, history.y_range());
        self.quote_transcript(ui, messages);
        let (location, action) = self
            .chat
            .transcript(ui, history, col_w, self.prefs.desktop.hide_thoughts);
        if let Some(ResponseAction::Apply(ref code)) = action
            && let Some(edit) = &self.chat.inline_edit
        {
            match self.editor.apply_inline(edit, code) {
                Ok(()) => {
                    self.chat.inline_edit = None;
                    self.goto_view(View::Split);
                    self.notice = "Applied to the editor. Review before saving.".into();
                }
                Err(error) => self.notice = error.into(),
            }
            ui.ctx().request_repaint();
            return;
        }
        if let Some(ResponseAction::Undo(index)) = action {
            if let Some(call) = self.chat.start_undo(index)
                && let Some(t) = &self.transport
            {
                t.send(call);
            }
            ui.ctx().request_repaint();
            return;
        }
        if let Some(ResponseAction::Copy { before, rewrite, worktree }) = action {
            // After a reply, the copy ends where the next message begins.
            let next = self.chat.items[before..].iter().position(|item| matches!(item, ChatItem::User(_)));
            if worktree && !self.git.info.is_repo {
                self.notice = "This folder is not a Git repository, so it cannot have a worktree.".into();
            } else if let Some(next) = next
                && let Some(call) = self.chat.start_copy(before + next, rewrite, worktree)
                && let Some(transport) = &self.transport
            {
                transport.send(call);
            }
            ui.ctx().request_repaint();
            return;
        }
        if let Some(ResponseAction::Branch(index)) = action {
            let context =
                sessions::transcript_markdown(&self.chat.title, &self.chat.items[..=index], false);
            self.open_new();
            self.attachments
                .push(("conversation.md".into(), context.into()));
            self.focus_prompt = true;
            ui.ctx().request_repaint();
            return;
        }
        if let Some(location) = location {
            self.open_location(location);
        }
        if has_plan {
            // Soft edge so messages fade out below the plan card instead of being cut off.
            let fade = rect(history.min, col_w, 18.);
            if theme::glass().is_none() {
                let top = theme::bg().gamma_multiply(0.75);
                art::vertical_gradient(ui.painter(), fade, top, Color32::TRANSPARENT);
            }
        }
        self.chat_composer(ui, composer, running_cloud);
        if theme::winter() {
            winter::settle(ui, composer, 14.);
        }
        if open_ground {
            let mood = if !self.chat.permissions.is_empty() {
                mascot::Mood::Ask
            } else if self.chat.waiting || self.swarm_busy() {
                mascot::Mood::Busy
            } else if matches!(self.chat.items.last(), Some(ChatItem::Notice(text)) if text.starts_with("Error")) {
                mascot::Mood::Oops
            } else {
                mascot::Mood::Calm
            };
            let y = if ground < composer.top() - 24. { ground } else { composer.top() };
            let (left, right) = (composer.left() + 8., composer.right() - 8.);
            let mut helpers = self.chat.subagents.clone();
            helpers.extend(self.swarm_helpers());
            mascot::show(ui, ("chat", self.chat.tab_id), left, right, y, mood, &crew, Some(&helpers));
        }
    }

    /// Call controls like the Devin app's call pill: mute, Devin's audio, status, live waveform, hang up.
    fn call_bar(&mut self, ui: &mut Ui, r: Rect) {
        self.art.panel(ui, r, 22);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
        let p = ui.painter().clone();
        let y = r.center().y;

        let hang_r = Rect::from_center_size(pos2(r.right() - 24., y), vec2(30., 30.));
        let hang = hit(ui, hang_r, "call_hang_up").on_hover_text("End voice call");
        let red = Color32::from_rgb(204, 58, 58).lerp_to_gamma(
            Color32::from_rgb(232, 76, 76),
            motion::hover(ui.ctx(), &hang),
        );
        p.circle_filled(hang_r.center(), 15., red);
        art::glyph_resp(ui, hang_r.center(), '\u{e778}', 13., Color32::WHITE, &hang);
        if hang.clicked() {
            self.end_call();
            return;
        }

        let x = r.left() + 14.;
        let Some(call) = &mut self.call else {
            p.text(
                pos2(x + 4., y),
                Align2::LEFT_CENTER,
                "Connecting the session for your call...",
                FontId::proportional(13.),
                theme::fg2(),
            );
            return;
        };

        // Hold Space to talk while muted, unless a text field has focus.
        let space = ui.input(|i| i.key_down(Key::Space)) && !ui.ctx().wants_keyboard_input();
        if space != call.talking && (call.is_muted() || call.talking) {
            call.talking = space;
            call.set_muted(!space);
        }

        let muted = call.is_muted();
        let mute_r = Rect::from_center_size(pos2(x + 14., y), vec2(28., 28.));
        let mute_tip = if muted {
            "Unmute (or hold Space to talk)"
        } else {
            "Mute"
        };
        let mute_btn = hit(ui, mute_r, "call_mute").on_hover_text(mute_tip);
        if mute_btn.clicked() {
            call.set_muted(!muted);
        }
        if muted {
            p.circle_filled(mute_r.center(), 14., theme::tint(16));
        }
        art::glyph_resp(
            ui,
            mute_r.center(),
            if muted { '\u{ec54}' } else { '\u{e720}' },
            13.,
            if muted { theme::red() } else { theme::fg() },
            &mute_btn,
        );

        let deafened = call.is_deafened();
        let deaf_r = Rect::from_center_size(pos2(x + 46., y), vec2(28., 28.));
        let deaf_tip = if deafened {
            "Unmute Devin"
        } else {
            "Mute Devin"
        };
        let deaf_btn = hit(ui, deaf_r, "call_deafen").on_hover_text(deaf_tip);
        if deaf_btn.clicked() {
            voice::Call::toggle(&call.deafened);
        }
        if deafened {
            p.circle_filled(deaf_r.center(), 14., theme::tint(16));
        }
        art::glyph_resp(
            ui,
            deaf_r.center(),
            if deafened { '\u{e74f}' } else { '\u{e767}' },
            13.,
            if deafened { theme::red() } else { theme::fg() },
            &deaf_btn,
        );

        let listening = call.connected_at.is_some() && !muted;
        let (label, timer) = match call.connected_at {
            None => ("Calling...".to_string(), String::new()),
            Some(t) => {
                let secs = t.elapsed().as_secs();
                let label = if muted {
                    "Muted · hold Space to talk"
                } else {
                    "Listening"
                };
                (label.to_string(), format!("{}:{:02}", secs / 60, secs % 60))
            }
        };
        let status_x = x + 72.;
        p.circle_filled(
            pos2(status_x + 3., y - 7.),
            3.,
            if listening { theme::primary() } else { theme::sub() },
        );
        p.text(
            pos2(status_x + 12., y - 7.),
            Align2::LEFT_CENTER,
            &label,
            semi(12.5),
            theme::fg(),
        );
        let where_ = if call.kind == voice::CallKind::Cloud {
            "Devin Cloud"
        } else {
            "Windows speech"
        };
        let sub = if timer.is_empty() {
            where_.to_string()
        } else {
            format!("{timer} · {where_}")
        };
        p.text(
            pos2(status_x + 12., y + 8.),
            Align2::LEFT_CENTER,
            sub,
            FontId::proportional(11.5),
            theme::sub(),
        );

        // Live waveform from the mic level history, or a ringing pulse while connecting.
        let wave_x = status_x + 190.;
        let time = ui.input(|i| i.time) as f32;
        for (i, level) in call.levels.iter().enumerate() {
            let h = if call.connected_at.is_none() {
                3. + 7. * ((time * 5. - i as f32 * 0.45).sin() * 0.5 + 0.5)
            } else {
                3. + level * 22.
            };
            let bar = Rect::from_center_size(pos2(wave_x + i as f32 * 5., y), vec2(3., h.min(26.)));
            p.rect_filled(
                bar,
                1.5,
                if listening {
                    theme::primary()
                } else {
                    theme::sub().gamma_multiply(0.5)
                },
            );
        }

        let caption_x = wave_x + call.levels.len() as f32 * 5. + 12.;
        let caption_w = hang_r.left() - 12. - caption_x;
        if caption_w > 40. && !call.caption.is_empty() {
            text_fit(
                ui,
                pos2(caption_x, y - 8.),
                &call.caption,
                12.5,
                theme::fg2(),
                caption_w,
            );
        }
    }
}

pub(super) fn format_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_lines_name_the_verb_and_subject() {
        let tool = |kind: &str, title: &str, status: &str| agent::ToolCallState {
            id: String::new(),
            title: title.into(),
            kind: kind.into(),
            status: status.into(),
            live: String::new(),
            input: String::new(),
            output: String::new(),
            expanded: false,
            file: None,
        };
        let run = tool("execute", "Run `cargo test`", "in_progress");
        assert_eq!(tool_summary(&run), ("Running", "cargo test".into()));
        let lines = tool("execute", "Read lines 1-9 in a.rs", "completed");
        assert_eq!(tool_summary(&lines), ("Read", "lines 1-9 in a.rs".into()));
        let read = tool("read", "Read src/main.rs", "completed");
        assert_eq!(tool_summary(&read), ("Read", "src/main.rs".into()));
        let search = tool("search", "Search for `fn step` in src", "completed");
        assert_eq!(tool_summary(&search), ("Searched", "fn step in src".into()));
        let other = tool("other", "docs: search", "completed");
        assert_eq!(tool_summary(&other), ("", "docs: search".into()));
    }

    #[test]
    fn format_commas_groups_thousands() {
        assert_eq!(format_commas(0), "0");
        assert_eq!(format_commas(36), "36");
        assert_eq!(format_commas(999), "999");
        assert_eq!(format_commas(1_000), "1,000");
        assert_eq!(format_commas(89_683), "89,683");
        assert_eq!(format_commas(1_048_576), "1,048,576");
    }

    #[test]
    fn scrolling_up_detaches_from_the_end_without_moving_the_column() {
        let ctx = Context::default();
        let mut time = 0.;
        let mut frame = |events, height| {
            time += 0.1;
            let mut top = 0.;
            let input = RawInput {
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let mut pane = child(ui, rect(Pos2::ZERO, 900., 300.), "history");
                pane.spacing_mut().scroll.bar_outer_margin = RESIZE_MARGIN;
                let scroll = ScrollArea::vertical().stick_to_bottom(true);
                scroll_column(&mut pane, scroll, 400., |ui| {
                    assert_eq!(ui.available_width(), 400.);
                    assert_eq!(ui.cursor().left(), 250.);
                    top = ui.cursor().top();
                    ui.add_space(height);
                });
            });
            output.textures_delta.clear();
            top
        };
        frame(vec![], 1500.);
        let over = Event::PointerMoved(pos2(450., 150.));
        assert_eq!(frame(vec![over], 1500.), -1200.);
        frame(vec![Event::Scroll(vec2(0., 1200.))], 1500.);
        for _ in 0..60 {
            frame(vec![], 1500.);
        }
        assert_eq!(frame(vec![], 1800.), 0.);
    }

    #[test]
    fn arrows_walk_through_earlier_prompts() {
        assert_eq!(next_prompt(3, None, true), Some(2));
        assert_eq!(next_prompt(3, Some(0), true), Some(0));
        assert_eq!(next_prompt(3, Some(1), false), Some(2));
        assert_eq!(next_prompt(3, Some(2), false), None);
        assert_eq!(next_prompt(0, None, true), None);
    }

    #[test]
    fn live_output_and_images_take_room_in_the_transcript() {
        let ctx = Context::default();
        let mut chat = Chat::draft("Build".into());
        let tool = |live: &str, status: &str| agent::ToolCallState {
            id: "t".into(),
            title: "cargo build".into(),
            kind: "execute".into(),
            status: status.into(),
            input: String::new(),
            output: live.into(),
            live: live.into(),
            expanded: false,
            file: None,
        };
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(200, 100)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let data = crate::voice::b64_encode(&png.into_inner());
        chat.items.push(ChatItem::Tool(tool("one
two
three
", "in_progress")));
        chat.items.push(ChatItem::Image(pictures::Picture::data(data, false).into()));
        let mut time = 0.;
        let mut frame = |chat: &mut Chat| {
            time += 0.4;
            let input = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                chat.transcript(ui, rect(Pos2::ZERO, 720., 600.), 720., false);
            });
            output.textures_delta.clear();
        };
        for _ in 0..200 {
            frame(&mut chat);
            if matches!(&chat.items[1], ChatItem::Image(p) if p.revision() == 2) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        frame(&mut chat);
        frame(&mut chat);
        let running = chat.transcript_layout.rows[0].height;
        assert!(chat.transcript_layout.rows[1].height >= 100.);
        chat.items[0] = ChatItem::Tool(tool("one
two
three
", "completed"));
        frame(&mut chat);
        frame(&mut chat);
        assert!(chat.transcript_layout.rows[0].height + 40. < running);
    }

    #[test]
    fn long_replay_batches_layout_and_remeasures_on_resize_and_streaming() {
        let ctx = Context::default();
        let mut chat = Chat::draft("Replay".into());
        for i in 0..120 {
            chat.items
                .push(ChatItem::User(format!("Row {i} {}", "word ".repeat(40))));
        }
        let mut time = 0.;
        let mut frame = |chat: &mut Chat, width| {
            time += 0.1;
            let input = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                chat.transcript(ui, rect(Pos2::ZERO, width, 300.), width, false);
            });
            output.textures_delta.clear();
        };
        frame(&mut chat, 720.);
        let measured = |chat: &Chat| {
            chat.transcript_layout
                .rows
                .iter()
                .filter(|size| size.height > 0.)
                .count()
        };
        assert!((1..120).contains(&measured(&chat)));
        for _ in 0..12 {
            frame(&mut chat, 720.);
        }
        assert_eq!(measured(&chat), 120);
        let wide = chat.transcript_layout.rows[0].height;
        for _ in 0..12 {
            frame(&mut chat, 320.);
        }
        assert_eq!(measured(&chat), 120);
        let narrow = chat.transcript_layout.rows[0].height;
        assert!(narrow > wide);
        if let ChatItem::User(text) = &mut chat.items[0] {
            text.push_str(&"more ".repeat(80));
        }
        frame(&mut chat, 320.);
        assert!(chat.transcript_layout.rows[0].height > narrow);
    }
}

#[cfg(test)]
#[path = "chat_tests.rs"]
pub(crate) mod turns;
