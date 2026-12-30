//! The settings of a leader: who it is, its models, what it may reach, its rules and Discord.
use super::*;
use crate::agent::ModelEntry;
use leaders_page::{load_avatar, option, paint_face, paint_moving, picture_id};
use mascot::FaceMood;
use sessions::leaders::{self, Leader};
use snapicon::Icon;

#[derive(Clone, Copy, Default, Hash, PartialEq)]
pub(crate) enum LeaderTab {
    #[default]
    Profile,
    Models,
    Access,
    Rules,
    Connections,
}

const TABS: [(LeaderTab, &str, Icon, &str); 5] = [
    (LeaderTab::Profile, "Profile", Icon::User, "Its name, its look and how it talks"),
    (LeaderTab::Models, "Models", Icon::Bot, "Choose a model and effort for each role"),
    (LeaderTab::Access, "Access", Icon::ShieldCheck, "The folders it may work in"),
    (LeaderTab::Rules, "Rules", Icon::FileText, "What it always has to follow"),
    (LeaderTab::Connections, "Connections", Icon::Link, "Give it work from other apps"),
];

/// Seconds since `value` was last something else, or was first seen.
pub(super) fn since<T: Clone + PartialEq + Send + Sync + 'static>(ctx: &Context, id: Id, value: T) -> f64 {
    let now = ctx.input(|input| input.time);
    let at = ctx.data_mut(|data| {
        let kept = data.get_temp_mut_or_insert_with(id, || (value.clone(), now));
        if kept.0 != value {
            *kept = (value, now);
        }
        kept.1
    });
    now - at
}

/// A size that springs past its goal and settles there.
fn pop(ctx: &Context, elapsed: f64) -> f32 {
    let t = elapsed as f32;
    if t > 0.7 || appearance::motion_scale() <= 0. {
        return 1.;
    }
    ctx.request_repaint();
    1. - 0.2 * (-7. * t).exp() * (17. * t).cos()
}

/// A part that comes in after the ones above it. It takes its full room from the start.
fn enter(ui: &mut Ui, id: Id, order: usize, add: impl FnOnce(&mut Ui)) {
    let t = motion::appear_after(ui.ctx(), id, order as f32 * 0.055, 0.32);
    ui.add_space(14. * (1. - t));
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        add(ui);
    });
    ui.add_space(14. * t);
}

fn group(ui: &mut Ui, order: usize, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("group", title));
    enter(ui, id, order, |ui| {
        ui.label(RichText::new(title).font(semi(15.)).color(theme::fg()));
        if !about.is_empty() {
            note(ui, about, theme::fg2());
        }
        ui.add_space(6.);
        add(ui);
    });
    ui.add_space(14.);
}

fn note(ui: &mut Ui, text: &str, ink: Color32) {
    ui.add(Label::new(RichText::new(text).size(12.5).color(ink)).wrap());
}

fn field_frame() -> Frame {
    Frame::new().fill(theme::surface()).stroke(Stroke::new(1., theme::border())).corner_radius(9).inner_margin(Margin::symmetric(12, 9))
}

fn line_field(text: &mut String, hint: &str) -> impl Widget {
    TextEdit::singleline(text).hint_text(hint).frame(field_frame()).desired_width(f32::INFINITY)
}

fn text_field(text: &mut String, hint: &str, rows: usize) -> impl Widget {
    TextEdit::multiline(text).hint_text(hint).frame(field_frame()).desired_width(f32::INFINITY).desired_rows(rows)
}

/// A few choices in one bar. The mark glides to the chosen one.
pub(super) fn segments(ui: &mut Ui, id: &str, labels: &[&str], now: Option<usize>) -> Option<usize> {
    let widest = labels.iter().map(|label| text_width(ui, label, semi(12.5))).fold(0., f32::max);
    let step = (widest + 26.).min((ui.available_width() - 6.) / labels.len().max(1) as f32);
    let (bar, _) = ui.allocate_exact_size(vec2(step * labels.len() as f32 + 6., 34.), Sense::hover());
    ui.painter().rect_filled(bar, 10, theme::tint(10));
    let cell = |at: f32| rect(pos2(bar.left() + 3. + at * step, bar.top() + 3.), step, 28.);
    if let Some(now) = now {
        let at = motion::slide(ui.ctx(), ui.scope_id().with((id, "mark")), now as f32);
        ui.painter().rect_filled(cell(at), 8, theme::primary());
    }
    let mut picked = None;
    for (i, label) in labels.iter().enumerate() {
        let r = cell(i as f32);
        let on = now == Some(i);
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, *label));
        if !on {
            ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &resp, 14));
        }
        focus_outline(ui.painter(), r, 8, &resp);
        let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on, 0.16);
        paint_label(ui, r.center(), label, semi(12.5), theme::fg2().lerp_to_gamma(theme::on_primary(), t), step - 8., Align2::CENTER_CENTER);
        if resp.clicked() && !on {
            picked = Some(i);
        }
    }
    picked
}

/// A name on the left, a bar of choices on the right, or below it when there is no room.
fn choice(ui: &mut Ui, title: &str, labels: &[&str], now: Option<usize>) -> Option<usize> {
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(190., 34.), Sense::hover());
        centered_label(ui, r.left_center(), title, FontId::proportional(13.), theme::fg(), r.width());
        segments(ui, title, labels, now)
    })
    .inner
}

impl App {
    pub(super) fn leader_form(&mut self, ui: &mut Ui, area: Rect) {
        let Some(mut form) = self.desktop.desks.form.take() else { return };
        let edit = !form.id.is_empty();
        let wide = area.width() >= 780. && area.height() >= 540.;
        let width = (area.width() - 48.).clamp(1., if wide { 980. } else { 700. });
        let left = area.center().x - width * 0.5;
        let tab = self.desktop.desks.form_tab;

        // Who it is and where to go, then the settings beside or below.
        let column = if wide {
            let stage = rect(pos2(left, area.top() + 24.), 236., 232.);
            ui.painter().vline(stage.right() + 19., (stage.top())..=(area.bottom() - 24.), Stroke::new(1., theme::border_subtle()));
            self.leader_stage(ui, &form, stage);
            self.leader_tabs_bar(ui, rect(pos2(left, stage.bottom() + 14.), 236., 220.), true);
            Rect::from_min_max(pos2(left + 276., area.top() + 24.), pos2(left + width, area.bottom()))
        } else {
            self.leader_face(ui, &form, pos2(left + 24., area.top() + 39.), 23., 1.);
            self.leader_tabs_bar(ui, rect(pos2(left, area.top() + 78.), width, 38.), false);
            Rect::from_min_max(pos2(left, area.top() + 22.), pos2(left + width, area.bottom()))
        };
        let head = rect(column.min, column.width(), 34.);
        let action = rect(head.right_top() - vec2(88., 0.), 88., 34.);
        let label = RichText::new(if edit { "Save" } else { "Create" }).font(semi(13.)).color(theme::on_primary());
        let cancel = ui.place(rect(action.min - vec2(80., 0.), 72., 34.), Button::new("Cancel").frame(false)).clicked();
        let save = ui.place(action, Button::new(label).fill(theme::primary()).corner_radius(9)).clicked();
        let (_, title, _, about) = TABS.into_iter().find(|known| known.0 == tab).unwrap_or(TABS[0]);
        let room = head.width() - 180.;
        let mut top = if wide {
            let t = motion::appear(ui.ctx(), Id::unique(("leader_title", tab)), 0.24);
            let at = head.left_center() + vec2(-8. * (1. - t), 0.);
            centered_label(ui, at - vec2(0., 9.), title, semi(23.), theme::fg().gamma_multiply(t), room);
            centered_label(ui, at + vec2(0., 13.), about, FontId::proportional(12.5), theme::fg2().gamma_multiply(t), room);
            head.bottom() + 18.
        } else {
            let name = if form.name.trim().is_empty() { "New leader" } else { form.name.trim() };
            centered_label(ui, head.left_center() + vec2(60., 0.), name, semi(17.), theme::fg(), room - 60.);
            area.top() + 124.
        };
        if !self.desktop.desks.error.is_empty() {
            let error = self.desktop.desks.error.clone();
            let elapsed = since(ui.ctx(), Id::unique("leader_error"), error.clone()) as f32;
            let shakes = elapsed < 0.6 && appearance::motion_scale() > 0.;
            let x = if shakes { (elapsed * 38.).sin() * 7. * (-6. * elapsed).exp() } else { 0. };
            if shakes {
                ui.ctx().request_repaint();
            }
            let r = rect(pos2(column.left() + x, top), column.width(), 34.);
            ui.painter().rect_filled(r, 9, theme::red().gamma_multiply(0.14));
            centered_label(ui, r.left_center() + vec2(12., 0.), &error, semi(12.5), theme::red(), r.width() - 24.);
            top += 42.;
        }
        let pane = Rect::from_min_max(pos2(column.left() - 16., top), pos2(column.right() + 16., area.bottom()));
        let mut body = child(ui, pane, "leader_form");
        let scroll = ScrollArea::vertical().id_salt(("leader_form", &form.id, tab));
        scroll_column(&mut body, scroll, column.width(), |ui| {
            ui.push_id((form.id.clone(), tab), |ui| {
                ui.add_space(6.);
                match tab {
                    LeaderTab::Profile => self.leader_profile(ui, &mut form),
                    LeaderTab::Models => self.leader_models(ui, &mut form),
                    LeaderTab::Access => leader_access(ui, &mut form),
                    LeaderTab::Rules => self.leader_rules(ui),
                    LeaderTab::Connections => self.leader_connections(ui, &form.id),
                }
                ui.add_space(20.);
            });
        });
        if cancel {
            self.desktop.desks.picture = None;
            self.desktop.discord.token.clear();
            return;
        }
        if save {
            match self.save_leader(form.clone()) {
                Ok(id) => return self.leader_saved(ui.ctx(), &id, form.picture, edit),
                Err(error) => self.desktop.desks.error = error,
            }
        }
        self.desktop.desks.form = Some(form);
    }

    fn leader_saved(&mut self, ctx: &Context, id: &str, picture: bool, edit: bool) {
        self.desktop.discord.token.clear();
        if let Some((bytes, avatar)) = self.desktop.desks.picture.take().filter(|_| picture) {
            if let Err(error) = leaders_page::keep_avatar(id, &bytes) {
                self.notice = format!("The picture could not be saved: {error}");
            }
            ctx.data_mut(|data| data.insert_temp(picture_id(id), avatar));
        }
        if !edit {
            self.open_leader(id, true);
        }
    }

    fn leader_face(&self, ui: &Ui, form: &Leader, center: Pos2, radius: f32, zoom: f32) {
        let typed = since(ui.ctx(), Id::unique("leader_typed"), (form.name.len(), form.persona.len(), form.about.len()));
        let changed = since(ui.ctx(), Id::unique("leader_look"), (form.outfit, form.color, form.picture));
        let mood = match (changed < 1.4, typed < 1.) {
            (true, _) => FaceMood::Happy,
            (_, true) => FaceMood::Talk,
            _ => FaceMood::Calm,
        };
        match &self.desktop.desks.picture {
            Some((_, avatar)) if form.picture => paint_moving(ui, avatar, center, radius * zoom),
            _ if form.picture => paint_face(ui, form, center, radius * zoom, FaceMood::Calm),
            _ => mascot::face_zoomed(ui, form.outfit, cogs::COLORS[form.color % cogs::COLORS.len()], center, radius, mood, false, zoom),
        }
    }

    /// The leader on a ground in its own color. It jumps when its look changes.
    fn leader_stage(&self, ui: &mut Ui, form: &Leader, r: Rect) {
        let ctx = ui.ctx().clone();
        let ink = cogs::COLORS[form.color % cogs::COLORS.len()];
        let ground = theme::desktop_card().lerp_to_gamma(ink, 0.12);
        let glide = |part: &str, to: u8| motion::slide(&ctx, Id::unique(("leader_ground", part)), f32::from(to)).round() as u8;
        let ground = Color32::from_rgb(glide("r", ground.r()), glide("g", ground.g()), glide("b", ground.b()));
        ui.painter().rect_filled(r, 16, ground);
        let elapsed = since(&ctx, Id::unique("leader_stage"), (form.outfit, form.color, form.picture));
        let center = pos2(r.center().x, r.top() + 94.);
        for (delay, reach) in [(0., 58.), (0.12, 40.)] {
            let t = motion::progress(&ctx, elapsed - delay, 0.75);
            if t > 0. && t < 1. {
                let ring = Stroke::new(2., ink.lerp_to_gamma(Color32::WHITE, 0.3).gamma_multiply((1. - t) * 0.6));
                ui.painter().with_clip_rect(r).circle_stroke(center, 66. + reach * t, ring);
            }
        }
        self.leader_face(ui, form, center, 66., pop(&ctx, elapsed));
        let name = if form.name.trim().is_empty() { "New leader" } else { form.name.trim() };
        let model = self.leader_model_label(form);
        let about = if form.about.trim().is_empty() { model } else { form.about.trim() };
        paint_label(ui, pos2(r.center().x, r.bottom() - 46.), name, semi(18.), theme::fg(), r.width() - 28., Align2::CENTER_CENTER);
        paint_label(ui, pos2(r.center().x, r.bottom() - 23.), about, FontId::proportional(12.5), theme::fg2(), r.width() - 28., Align2::CENTER_CENTER);
    }

    fn leader_tabs_bar(&mut self, ui: &mut Ui, r: Rect, tall: bool) {
        let count = TABS.len() as f32;
        let cell = |at: f32| {
            if tall { rect(r.min + vec2(0., at * 42.), r.width(), 38.) } else { rect(r.min + vec2(at * r.width() / count, 0.), r.width() / count, r.height()) }
        };
        let open = TABS.iter().position(|known| known.0 == self.desktop.desks.form_tab).unwrap_or(0);
        let mark = cell(motion::slide(ui.ctx(), Id::unique("leader_tab_mark"), open as f32));
        ui.painter().rect_filled(mark, 10, theme::tint(18));
        let bar = if tall { rect(mark.left_top() + vec2(0., 11.), 3., 16.) } else { rect(pos2(mark.center().x - 12., mark.bottom() - 3.), 24., 3.) };
        ui.painter().rect_filled(bar, 2, theme::primary());
        for (i, (tab, label, icon, _)) in TABS.into_iter().enumerate() {
            let r = cell(i as f32);
            let on = i == open;
            let resp = ui.interact(r, ui.scope_id().with(("leader_tab", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            focus_outline(ui.painter(), r, 10, &resp);
            let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on || resp.hovered(), 0.14);
            let ink = theme::fg2().lerp_to_gamma(theme::fg(), t);
            let size = if tall { 14. } else { 12. };
            let font = if on { semi(size) } else { FontId::proportional(size) };
            if tall {
                art::icon_resp(ui, r.left_center() + vec2(24. + t * 2., 0.), icon, 15., if on { theme::primary() } else { ink }, &resp);
                centered_label(ui, r.left_center() + vec2(44. + t * 2., 0.), label, font, ink, r.width() - 52.);
            } else {
                let label = if label == "Connections" { "Connect" } else { label };
                paint_label(ui, r.center(), label, font, ink, r.width() - 6., Align2::CENTER_CENTER);
            }
            if resp.clicked() {
                self.desktop.desks.form_tab = tab;
            }
        }
    }

    fn leader_profile(&mut self, ui: &mut Ui, form: &mut Leader) {
        group(ui, 0, "Name", "", |ui| {
            let name = TextEdit::singleline(&mut form.name).hint_text("Leader name").font(semi(16.)).frame(field_frame());
            ui.add(name.desired_width(f32::INFINITY));
        });
        group(ui, 1, "Look", "", |ui| self.face_picker(ui, form));
        group(ui, 2, "Character", "How it talks. It also learns from working with you.", |ui| {
            self.character_row(ui, form);
            ui.add(text_field(&mut form.persona, "Write any character: who it is, how it speaks, what it likes", 4));
        });
        group(ui, 3, "Good at", "Other leaders see this when they need help.", |ui| {
            ui.add(line_field(&mut form.about, "For example, storefront design"));
        });
    }

    fn leader_rules(&mut self, ui: &mut Ui) {
        let fields = [
            ("For the leader", "Rules you give it in the chat also appear here.", "Ask before starting more than two tasks."),
            ("For its team", "Every member gets these with its work.", "Write a test for every fix."),
        ];
        for (i, (rules, (title, about, hint))) in self.desktop.desks.rules.iter_mut().zip(fields).enumerate() {
            group(ui, i, title, about, |ui| {
                ui.add(text_field(rules, hint, 6));
            });
        }
    }

    // ---- models

    fn leader_models(&self, ui: &mut Ui, form: &mut Leader) {
        let models = &self.catalog.models;
        if models.is_empty() && form.source.is_empty() {
            let text = if self.catalog.loading { "Loading the models…" } else { "Select a connected agent or sign in to Devin for its models." };
            note(ui, text, theme::amber());
            ui.add_space(12.);
        }
        let find = |id: &str| models.iter().find(|entry| entry.id == id);
        group(ui, 0, "Leader source & model", "", |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
            let source = rect(row.min, (row.width() * 0.38).min(205.), 42.);
            let name = if form.source.is_empty() { "Devin" } else { self.leader_model_label(form) };
            let select = hit(ui, source, "leader_source").on_hover_text("Select the account used by this leader");
            select.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            ui.painter().rect_filled(source, 8, theme::tint(10));
            ui.painter().rect_filled(source, 8, motion::hover_fill(ui.ctx(), &select, 15));
            focus_outline(ui.painter(), source, 8, &select);
            centered_label(ui, source.left_center() + vec2(12., 0.), name, semi(13.), theme::fg(), source.width() - 40.);
            art::chevron(ui.painter(), source.right_center() - vec2(16., 0.), Vec2::Y, theme::fg2());
            motion::menu(&select, 246., |ui| {
                if ui.selectable_label(form.source.is_empty(), "Devin Local").clicked() {
                    form.source.clear();
                    ui.close();
                }
                for agent in self.desktop.acp_agents.iter().filter(|a| a.enabled && a.available) {
                    if ui.selectable_label(form.source == agent.id, &agent.name).clicked() {
                        form.source.clone_from(&agent.id);
                        ui.close();
                    }
                }
            });
            let slot = Rect::from_min_max(source.right_top() + vec2(8., 0.), row.max);
            if form.source.is_empty() {
                if let Some(entry) = model_select(ui, slot, "main", models, &form.model, &[]) {
                    form.model.clone_from(&entry.id);
                }
            } else {
                let ready = self.source_agent(&form.source).is_ok();
                centered_label(ui, slot.left_center() + vec2(6., 0.), if ready { "Agent default · options depend on CLI" } else { "Unavailable · enable this agent" }, semi(13.), if ready { theme::fg2() } else { theme::amber() }, slot.width() - 8.);
            }
            note(ui, "External agents use their CLI sign-in or API billing. Verify the account there. Switching starts a new chat.", theme::sub());
        });
        let free: Vec<String> = leaders::free(models).iter().map(|entry| entry.id.clone()).collect();
        let mut team = if form.paid { form.team.clone() } else { free.clone() };
        let before = team.clone();
        group(ui, 1, "Helper sources", "", |ui| {
            let mut devin = !form.external_only;
            app_settings::switch(ui, "Devin helpers", "Turn off to use only the external agents selected below.", &mut devin);
            form.external_only = !devin;
            if !devin { return; }
            team_rows(ui, models, &mut team);
            ui.horizontal_wrapped(|ui| {
                let add = model_action(ui, "+ Add helper", true);
                if let Some(entry) = model_menu(&add, models, "", &team) {
                    team.push(entry.id.clone());
                }
                if form.paid && team != free && !free.is_empty() && model_action(ui, "Free presets", false).clicked() {
                    form.paid = false;
                    team.clone_from(&before);
                }
            });
        });
        if team != before {
            (form.paid, form.team) = (true, team.clone());
        }
        let costs = !form.external_only && form.paid && team.iter().filter_map(|id| find(id)).any(|entry| !entry.is_free);
        let others: Vec<_> = self.desktop.acp_agents.iter().filter(|agent| agent.available).collect();
        group(ui, 2, "External helpers", "Enable Codex, Claude Code or Gemini in App settings > Agents. Each uses its own quota.", |ui| {
                let missing: Vec<_> = form.helpers.iter().filter(|id| self.source_agent(id).is_err()).cloned().collect();
                for id in missing {
                    if ui.button(format!("{id} unavailable - remove")).clicked() {
                        form.helpers.retain(|other| other != &id);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    for agent in others {
                        let on = form.helpers.contains(&agent.id);
                        let width = (text_width(ui, &agent.name, semi(12.5)) + 48.).min(210.);
                        let (r, _) = ui.allocate_exact_size(vec2(width, 33.), Sense::hover());
                        let resp = hit(ui, r, &format!("agent {}", agent.id)).on_hover_text(format!("{} · Your own account", agent.name));
                        let ink = if on { theme::primary() } else { theme::fg2() };
                        ui.painter().rect_filled(r, 8, if on { ink.gamma_multiply(0.14) } else { theme::tint(9) });
                        ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &resp, 14));
                        self.paint_agent(ui, r.left_center() + vec2(17., 0.), 16., &agent.id, &agent.name);
                        centered_label(ui, r.left_center() + vec2(32., 0.), &agent.name, semi(12.5), ink, width - 42.);
                        if resp.clicked() {
                            if on { form.helpers.retain(|other| *other != agent.id) } else { form.helpers.push(agent.id.clone()) }
                        }
                    }
                });
                if form.external_only {
                    if let Some(id) = form.helpers.first() {
                        let name = self.source_agent(id).map_or(id.as_str(), |a| a.name.as_str());
                        note(ui, &format!("Default: {name}. The first selected agent handles unassigned tasks."), theme::fg2());
                    } else {
                        note(ui, "Select at least one external helper.", theme::amber());
                    }
                }
            });
        group(ui, 3, "Limits", "", |ui| {
            let counts = ["1", "2", "3", "4", "5", "6"];
            if let Some(i) = choice(ui, "Helpers at the same time", &counts, Some(form.parallel.clamp(1, 6) - 1)) {
                form.parallel = i + 1;
            }
            if costs {
                const BUDGETS: [f64; 5] = [2., 5., 20., 50., 0.];
                let labels = ["$2", "$5", "$20", "$50", "No limit"];
                if let Some(i) = choice(ui, "Budget of the helpers", &labels, BUDGETS.iter().position(|budget| *budget == form.budget)) {
                    form.budget = BUDGETS[i];
                }
                note(ui, "Estimated Devin helper costs only. Excludes the leader, external agents and Cloud.", theme::sub());
            }
            app_settings::switch(ui, "Separate Git worktrees", "Use a clean checkout of HEAD per local task. Review and integrate changes manually.", &mut form.isolate_jobs);
            if form.isolate_jobs {
                app_settings::switch(ui, "Run Rust tests in worktrees", "Trusted projects only. Executes build scripts and tests with your account, offline.", &mut form.rust_checks);
            } else {
                form.rust_checks = false;
            }
            app_settings::switch(ui, "Review every task", "Also hold read-only reports for approval in Harness > Task sheet.", &mut form.review_all);
            app_settings::switch(ui, "Disable automatic retries", "Otherwise retry transient errors at most twice per job.", &mut form.no_retries);
            let mut cloud_on = form.cloud;
            let signed_in = cloud::api::configured();
            let about = if signed_in { "Long work can run there and hand in a pull request. It uses your Devin plan" } else { "Sign in to Devin Cloud first" };
            app_settings::switch(ui, "Work in Devin Cloud", about, &mut cloud_on);
            form.cloud = cloud_on && signed_in;
            if form.cloud {
                const UNITS: [u32; 4] = [2, 5, 10, 20];
                if let Some(i) = choice(ui, "Compute units per task", &["2", "5", "10", "20"], UNITS.iter().position(|units| *units == form.cloud_limit)) {
                    form.cloud_limit = UNITS[i];
                }
            }
        });
    }

    // ---- the look

    fn pick_avatar(&mut self, ctx: &Context, form: &mut Leader) {
        let Some(path) = rfd::FileDialog::new().add_filter("Pictures and GIFs", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]).pick_file() else { return };
        // A GIF stays as it is, so that it keeps moving.
        let bytes = fs::read(&path).ok().filter(|bytes| leaders_page::moves(bytes)).or_else(|| bots_page::square_png(&path));
        match bytes.and_then(|bytes| Some((load_avatar(ctx, &bytes)?, bytes))) {
            Some((avatar, bytes)) => {
                self.desktop.desks.picture = Some((bytes, avatar));
                form.picture = true;
                form.picture_character.clear();
                form.crop = [0; 3];
            }
            None => self.notice = "This picture could not be read, or the GIF is larger than 24 MB.".into(),
        }
    }

    /// An otter in some outfit, any picture, or a GIF that moves.
    fn face_picker(&mut self, ui: &mut Ui, form: &mut Leader) {
        let kept = self.desktop.desks.picture.is_some() || leaders_page::has_avatar(&form.id);
        match segments(ui, "look", &["Otter", "Picture or GIF"], Some(usize::from(form.picture))) {
            Some(0) => form.picture = false,
            Some(_) if kept => form.picture = true,
            Some(_) => self.pick_avatar(ui.ctx(), form),
            None => {}
        }
        ui.add_space(8.);
        if form.picture {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(76.), Sense::hover());
                self.leader_face(ui, form, r.center(), 34., 1.);
                ui.vertical(|ui| {
                    ui.add_space(8.);
                    note(ui, "Adjust framing", theme::fg2());
                    if ui.button("Change picture…").clicked() {
                        self.pick_avatar(ui.ctx(), form);
                    }
                });
            });
            let mut crop = form.crop;
            ui.horizontal_wrapped(|ui| {
                for (label, axis, step) in [("Zoom -", 0, -1), ("Zoom +", 0, 1), ("Left", 1, -1), ("Right", 1, 1), ("Up", 2, -1), ("Down", 2, 1)] {
                    let next = crop[axis] + step;
                    let enabled = if axis == 0 { (0..=8).contains(&next) } else { crop[0] > 0 && (-4..=4).contains(&next) };
                    if ui.add_enabled(enabled, Button::new(label)).clicked() {
                        crop[axis] = next;
                    }
                }
                if ui.button("Reset").clicked() {
                    crop = [0; 3];
                }
            });
            if crop != form.crop {
                let draft = &mut self.desktop.desks.picture;
                if let Some((bytes, avatar)) = draft {
                    if let Some(next) = leaders_page::framed_avatar(ui.ctx(), bytes, crop) {
                        *avatar = next;
                        form.crop = crop;
                    }
                } else if let Some(bytes) = leaders_page::saved_picture(&form.id)
                    && let Some(next) = leaders_page::framed_avatar(ui.ctx(), &bytes, crop)
                {
                    *draft = Some((bytes, next));
                    form.crop = crop;
                }
            }
            return;
        }
        let color = cogs::COLORS[form.color % cogs::COLORS.len()];
        let ids = ui.scope_id();
        let (mut origin, mut chosen) = (Pos2::ZERO, Pos2::ZERO);
        desktop::tile_grid(ui, mascot::Outfit::ALL.len(), 60., 62., |ui, i, r| {
            if i == 0 {
                origin = r.min;
            }
            let on = form.outfit == i;
            if on {
                chosen = r.center();
            }
            let name = mascot::Outfit::ALL[i].name();
            let hold = Rect::from_center_size(r.center(), Vec2::splat(58.));
            let resp = ui.interact(hold, ids.with(("face", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            focus_outline(ui.painter(), hold, 29, &resp);
            let t = motion::appear_after(ui.ctx(), ids.with(("face_in", i)), 0.06 + i as f32 * 0.014, 0.3);
            let zoom = (0.7 + 0.3 * t) * (1. + 0.12 * motion::hover(ui.ctx(), &resp));
            let shown = ui.opacity();
            ui.multiply_opacity(t);
            let mood = if resp.hovered() { FaceMood::Happy } else { FaceMood::Calm };
            mascot::face_zoomed(ui, i, color, r.center(), 24., mood, !on && !resp.hovered(), zoom);
            ui.set_opacity(shown);
            if resp.clicked() {
                form.outfit = i;
            }
        });
        // It glides to the chosen one, and stays with the page when that scrolls.
        let to = chosen - origin;
        let glide = |part: &str, to: f32| motion::slide(ui.ctx(), ids.with(("ring", part)), to);
        let ring = origin + vec2(glide("x", to.x), glide("y", to.y));
        ui.painter().circle_stroke(ring, 28.5, Stroke::new(2.2, theme::primary()));
        ui.add_space(10.);
        let step = (ui.available_width() / cogs::COLORS.len() as f32).min(34.);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let at = |i: f32| row.left_center() + vec2(step * (i + 0.5), 0.);
        for (i, ink) in cogs::COLORS.iter().enumerate() {
            let resp = ui.interact(Rect::from_center_size(at(i as f32), vec2(step, 32.)), ids.with(("face_color", i)), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            focus_outline(ui.painter(), resp.rect, 8, &resp);
            ui.painter().circle_filled(at(i as f32), 8.5 + 2. * motion::hover(ui.ctx(), &resp), *ink);
            if resp.clicked() {
                form.color = i;
            }
        }
        let on = motion::slide(ui.ctx(), ids.with("color_ring"), (form.color % cogs::COLORS.len()) as f32);
        ui.painter().circle_stroke(at(on), 12.5, Stroke::new(2., theme::fg()));
    }

    // ---- Discord

    fn leader_connections(&mut self, ui: &mut Ui, id: &str) {
        let Some(link) = self.prefs.leaders.iter().find(|leader| leader.id == id).map(|leader| leader.discord.clone()) else {
            return note(ui, "Create the leader first. Then open its settings again to connect it to Discord.", theme::fg2());
        };
        let status = self.discord_status(id);
        if link.linked() { self.discord_linked(ui, id, &link, &status) } else { self.discord_setup(ui, id, &status) }
        if !status.error.is_empty() {
            note(ui, &status.error, theme::amber());
        }
    }

    fn discord_setup(&mut self, ui: &mut Ui, id: &str, status: &sessions::discord::Status) {
        group(ui, 0, "Discord", "Write to your leader in Discord. It works on this computer with its team and answers you there.", |_| {});
        step(ui, 1, "Make a bot", "Create an application on Discord's developer page. Open Bot, press Reset Token and copy the token.", |ui| {
            if ui.button("Open the developer page").clicked() {
                cloud::open_url("https://discord.com/developers/applications");
            }
        });
        step(ui, 2, "Paste its token", "It is kept in the keychain of this computer. The leader never sees it.", |ui| {
            let field = TextEdit::password(&mut self.desktop.discord.token).hint_text("Bot token").frame(field_frame());
            let field = ui.add(field.desired_width(f32::INFINITY));
            ui.add_space(4.);
            if status.checking {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(16.));
                    ui.label(RichText::new("Asking Discord…").size(12.5).color(theme::fg2()));
                });
            } else {
                let connect = Button::new(RichText::new("Connect").color(theme::on_primary())).fill(theme::primary());
                let enter = field.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                if ui.add(connect).clicked() || enter {
                    self.discord_connect(id);
                }
            }
        });
    }

    fn discord_linked(&mut self, ui: &mut Ui, id: &str, link: &sessions::discord::Link, status: &sessions::discord::Status) {
        group(ui, 0, "Discord", "Changes here are saved right away.", |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
            ui.painter().rect_filled(r, 12, theme::tint(8));
            let dot = r.left_center() + vec2(24., 0.);
            let ink = if status.online { theme::green() } else if link.on { theme::amber() } else { theme::sub() };
            let elapsed = since(ui.ctx(), ui.scope_id().with("online"), status.online);
            let t = motion::progress(ui.ctx(), elapsed, 0.9);
            if status.online && t < 1. {
                ui.painter().circle_stroke(dot, 5. + 14. * t, Stroke::new(2., ink.gamma_multiply(1. - t)));
            }
            ui.painter().circle_filled(dot, 5., ink);
            let about = match (link.on, status.online, &status.servers[..]) {
                (false, ..) => "Turned off".to_owned(),
                (_, false, _) => "Connecting…".to_owned(),
                (_, _, []) => "Connected, but in no server yet".to_owned(),
                (_, _, servers) => format!("Connected in {}", servers.join(", ")),
            };
            let left = r.left_center() + vec2(44., 0.);
            centered_label(ui, left - vec2(0., 9.), &link.name, semi(14.), theme::fg(), r.width() - 250.);
            centered_label(ui, left + vec2(0., 10.), &about, FontId::proportional(12.5), theme::fg2(), r.width() - 250.);
            let gone = rect(r.right_center() - vec2(104., 15.), 92., 30.);
            if ui.place(gone, Button::new("Disconnect")).clicked() {
                self.discord_unlink(id);
            }
            let turn = rect(gone.min - vec2(86., 0.), 80., 30.);
            if ui.place(turn, Button::new(if link.on { "Turn off" } else { "Turn on" })).clicked() {
                self.discord_change(id, |link| link.on ^= true);
            }
        });
        if !link.on {
            return;
        }
        group(ui, 1, "Servers", "Add the bot where you want to talk to it. A direct message works too once you share a server.", |ui| {
            if ui.button("Add to a server").clicked() {
                cloud::open_url(&link.invite());
            }
        });
        group(ui, 2, "Who can give it work", "Only these people. What they ask for is done on this computer, so link only people you trust.", |ui| {
            for (person, name) in &link.people {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
                ui.painter().rect_filled(r, 9, theme::tint(8));
                centered_label(ui, r.left_center() + vec2(14., 0.), name, semi(13.), theme::fg(), r.width() - 60.);
                let gone = Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(26.));
                let resp = hit(ui, gone, &format!("unlink {person}")).on_hover_text(format!("Remove {name}"));
                art::icon_resp(ui, gone.center(), Icon::Close, 10., theme::fg2(), &resp);
                if resp.clicked() {
                    self.discord_change(id, |link| link.people.retain(|(other, _)| other != person));
                }
            }
            let Some(code) = &status.code else {
                let label = if link.people.is_empty() { "Link my Discord account" } else { "Link another person" };
                if status.online && ui.button(label).clicked() {
                    self.discord_code(id);
                }
                return;
            };
            let key = ui.scope_id().with(("code", code));
            enter(ui, key, 0, |ui| {
                note(ui, &format!("Send this code to {} in a direct message, or mention it in a server: @{} {code}", link.name, link.name), theme::fg2());
                let (r, resp) = ui.allocate_exact_size(vec2(214., 54.), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy");
                ui.painter().rect_filled(r, 12, theme::primary().gamma_multiply(0.16));
                for (i, digit) in code.chars().enumerate() {
                    let t = motion::appear_after(ui.ctx(), key.with(i), i as f32 * 0.05, 0.3);
                    let at = pos2(r.left() + 30. + i as f32 * 29. + if i > 2 { 10. } else { 0. }, r.center().y + (1. - t) * 12.);
                    ui.painter().text(at, Align2::CENTER_CENTER, digit, semi(26.), theme::fg().gamma_multiply(t));
                }
                if resp.clicked() {
                    ui.ctx().copy_text(code.clone());
                    self.notice = "Code copied".into();
                }
            });
        });
        group(ui, 3, "What it can do there", "", |ui| {
            let mut manage = link.manage;
            let about = "Create and change channels, delete messages, set roles. It asks you in Discord before it deletes a channel or acts on a member";
            if app_settings::switch(ui, "Manage the server", about, &mut manage) {
                self.discord_change(id, |link| link.manage = manage);
            }
            if link.manage {
                note(ui, "Add the bot to the server again after you turn this on, so that Discord gives it these rights.", theme::sub());
            }
            note(ui, "It answers while Revin is open on this computer.", theme::sub());
        });
    }
}

fn step(ui: &mut Ui, number: usize, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("step", number));
    enter(ui, id, number, |ui| {
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(32., 26.), Sense::hover());
            ui.painter().circle_filled(r.left_center() + vec2(13., 0.), 13., theme::primary().gamma_multiply(0.18));
            ui.painter().text(r.left_center() + vec2(13., 0.), Align2::CENTER_CENTER, number, semi(12.5), theme::primary());
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.add_space(3.);
                ui.label(RichText::new(title).font(semi(14.)).color(theme::fg()));
                note(ui, about, theme::fg2());
                ui.add_space(4.);
                add(ui);
            });
        });
    });
    ui.add_space(10.);
}

fn leader_access(ui: &mut Ui, form: &mut Leader) {
    group(ui, 0, "Where it may work", "", |ui| {
        desktop::tile_grid(ui, 2, 280., 58., |ui, i, r| {
            let (title, about, icon) = [
                ("Project only", "Projects it creates or that you add", Icon::Folder),
                ("Overpower", "Every folder on this computer, never asks", Icon::Zap),
            ][i];
            let ink = if i == 1 { theme::amber() } else { theme::primary() };
            if option(ui, r, title, title, about, form.overpower == (i == 1), |ui, at| snapicon::paint(ui.painter(), at, icon, 17., ink, 0.)) {
                form.overpower = i == 1;
            }
        });
        if form.overpower {
            let key = ui.scope_id().with("warning");
            enter(ui, key, 0, |ui| {
                Frame::new().fill(theme::amber().gamma_multiply(0.12)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    note(ui, "The leader and its team change files and run commands anywhere without asking you. A wrong command can destroy files for good. Keep backups.", theme::amber());
                });
            });
        }
    });
    group(ui, 1, "New projects", "", |ui| {
        let slot = desktop::settings_row(ui, "Folder for new projects", &form.root.display().to_string(), 90.);
        if ui.place(slot, Button::new(RichText::new("Change").size(13.))).clicked()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            form.root = folder;
        }
    });
}

fn model_action(ui: &mut Ui, title: &str, accent: bool) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(text_width(ui, title, semi(12.5)) + 24., 30.), Sense::hover());
    let resp = hit(ui, r, title).on_hover_cursor(CursorIcon::PointingHand);
    let ink = if accent { theme::primary() } else { theme::fg2() };
    ui.painter().rect_filled(r, 8, if accent { ink.gamma_multiply(0.12) } else { theme::tint(8) });
    ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &resp, 14));
    paint_label(ui, r.center(), title, semi(12.5), ink, r.width(), Align2::CENTER_CENTER);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    resp
}

fn team_rows(ui: &mut Ui, models: &[ModelEntry], team: &mut Vec<String>) {
    let (mut gone, mut first) = (None, None);
    for i in 0..team.len() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
        let close = Rect::from_center_size(r.right_center() - vec2(14., 0.), Vec2::splat(26.));
        let resp = hit(ui, close, &format!("drop {i}")).on_hover_text("Remove helper");
        art::icon_resp(ui, close.center(), Icon::Close, 10., theme::fg2(), &resp);
        if resp.clicked() {
            gone = Some(i);
        }
        let priority = rect(pos2(close.left() - 75., r.center().y - 14.), 72., 28.);
        if i == 0 {
            paint_label(ui, priority.center(), "Default", semi(12.), theme::primary(), 72., Align2::CENTER_CENTER);
        } else if ui.place(priority, Button::new("Set first").frame(false)).clicked() {
            first = Some(i);
        }
        let slot = Rect::from_min_max(r.min, pos2(priority.left() - 4., r.bottom()));
        if let Some(entry) = model_select(ui, slot, &format!("helper {i}"), models, &team[i], team) {
            team[i].clone_from(&entry.id);
        }
    }
    if let Some(i) = first {
        let id = team.remove(i);
        team.insert(0, id);
    }
    if let Some(i) = gone {
        team.remove(i);
    }
}

fn model_select<'a>(ui: &mut Ui, row: Rect, salt: &str, models: &'a [ModelEntry], current: &str, taken: &[String]) -> Option<&'a ModelEntry> {
    let entry = models.iter().find(|entry| entry.id == current);
    let name = entry.map_or(if current.is_empty() { "Choose a model" } else { current }, |m| m.name.as_str());
    let price = entry.map_or_else(String::new, leaders::price_label);
    let resp = hit(ui, row, salt).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let p = ui.painter();
    p.rect_filled(row, 9, theme::tint(10));
    p.rect_filled(row, 9, motion::hover_fill(ui.ctx(), &resp, 14));
    p.rect_stroke(row, 9, Stroke::new(1., theme::border()), StrokeKind::Inside);
    focus_outline(p, row, 9, &resp);
    model_picker::paint_brand(ui, row.left_center() + vec2(20., 0.), 17., name);
    art::chevron(p, row.right_center() - vec2(16., 0.), Vec2::Y, theme::sub());
    let mut room = row.width() - 68.;
    let font = FontId::proportional(11.5);
    let cost = text_width(ui, &price, font.clone()) + 12.;
    if room > cost + 166. {
        paint_label(ui, row.right_center() - vec2(34., 0.), &price, font, theme::sub(), cost, Align2::RIGHT_CENTER);
        room -= cost;
    }
    centered_label(ui, row.left_center() + vec2(38., 0.), name, semi(13.), theme::fg(), room.max(1.));
    model_menu(&resp.on_hover_text(format!("{name}  {price}")), models, current, taken)
}

fn model_menu<'a>(button: &Response, models: &'a [ModelEntry], current: &str, taken: &[String]) -> Option<&'a ModelEntry> {
    let width = (button.ctx.content_rect().width() - 36.).min(510.);
    let key = button.id.with("model_filter");
    let mut picked = None;
    motion::menu_stay_open(button, width, |ui| {
        let mut query = ui.data(|data| data.get_temp::<String>(key)).unwrap_or_default();
        if button.clicked() { query.clear(); }
        let search = ui.add(line_field(&mut query, "Search model, effort, speed or free"));
        if button.clicked() { search.request_focus(); }
        let brand_key = key.with("provider");
        let mut provider = ui.data(|d| d.get_temp::<Option<&'static str>>(brand_key)).flatten();
        if button.clicked() { provider = None; }
        let before = provider;
        model_picker::provider_bar(ui, models.iter().map(model_picker::entry_provider), &mut provider);
        ui.data_mut(|d| d.insert_temp(brand_key, provider));
        let lower = query.to_lowercase();
        let words: Vec<_> = lower.split_whitespace().collect();
        let mut list: Vec<_> = models.iter().filter(|entry| {
            if entry.id != current && taken.contains(&entry.id) { return false; }
            if provider.is_some_and(|name| model_picker::provider_name(entry) != name) { return false; }
            if words.is_empty() { return true; }
            let name = entry.name.to_lowercase();
            let maker = model_picker::provider_name(entry).to_lowercase();
            words.iter().all(|word| name.contains(word) || maker.contains(word) || entry.id.contains(word) || *word == "free" && entry.is_free)
        }).collect();
        // Keep the vast Fusion combination list from burying other families.
        list.sort_by_key(|entry| (entry.id != current, entry.family == "Fusion"));
        if list.is_empty() { note(ui, "No matching models", theme::sub()); }
        let height = (ui.ctx().content_rect().height() * 0.45).min(320.);
        let mut scroll = ScrollArea::vertical().id_salt(key).max_height(height);
        if search.changed() || button.clicked() || before != provider { scroll = scroll.vertical_scroll_offset(0.); }
        scroll.show_rows(ui, 44., list.len(), |ui, range| {
            for entry in &list[range] {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
                let mark = |ui: &Ui, at: Pos2| model_picker::paint_brand(ui, at, 17., &entry.family);
                if option(ui, r, &entry.id, &entry.name, &leaders::price_label(entry), entry.id == current, mark) {
                    picked = Some(*entry);
                    ui.close();
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(key, query));
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_starts_its_motion_again() {
        let ctx = Context::default();
        let at = |time: f64, value: u8| {
            let mut out = 0.;
            let mut scene = ctx.run_ui(RawInput { time: Some(time), ..Default::default() }, |ui| out = since(ui.ctx(), Id::unique("x"), value));
            scene.textures_delta.clear();
            out
        };
        assert_eq!((at(1., 1), at(3., 1), at(4., 2), at(4.5, 2)), (0., 2., 0., 0.5));
        assert_eq!(pop(&ctx, 2.), 1.);
    }
}
