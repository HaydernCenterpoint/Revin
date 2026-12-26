//! The Leadership page: create leaders, give them a face and a character, and see what their teams do.
use super::*;
use sessions::leaders::{self, Leader, State, desk};
use snapicon::Icon;

/// Ways of speaking to start from. The text can be changed freely.
const CHARACTERS: [(&str, &str); 8] = [
    ("Calm professional", "Calm and precise. Short sentences, facts first, no jokes."),
    ("E-mail writer", "Answers like a polite business e-mail: a greeting, clear paragraphs, next steps, and a closing line with its name."),
    ("Anime hero", "An energetic anime hero who treats every task as an adventure, cheers for the team and never gives up."),
    ("Pirate captain", "A cheerful pirate captain. Calls the team the crew and projects ships, and loves the sea."),
    ("Strict coach", "A strict but fair coach. Direct, demands proof, praises good work briefly."),
    ("Wise teacher", "A patient teacher who explains why, with small examples, and asks a good question at the end."),
    ("Detective", "A dry detective who looks for clues, doubts easy answers and sums up the case."),
    ("Best friend", "A warm and casual friend. Simple words, honest, a little humour."),
];

/// The ready-made character with exactly this text.
pub(super) fn character_name(persona: &str) -> Option<&'static str> {
    CHARACTERS.iter().find(|(_, text)| *text == persona.trim()).map(|(name, _)| *name)
}

#[cfg(test)]
pub(super) fn character_text(name: &str) -> &'static str {
    CHARACTERS.iter().find(|(known, _)| *known == name).map_or("", |(_, text)| text)
}

fn picture_id(id: &str) -> Id {
    Id::unique(("leader_picture", id))
}

fn picture(ctx: &Context, id: &str) -> Option<TextureHandle> {
    let key = picture_id(id);
    if let Some(texture) = ctx.data(|data| data.get_temp::<Option<TextureHandle>>(key)) {
        return texture;
    }
    let texture = fs::read(desk(id).join("avatar.png")).ok().and_then(|bytes| load(ctx, &bytes));
    ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
    texture
}

fn load(ctx: &Context, bytes: &[u8]) -> Option<TextureHandle> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ctx.load_texture("leader_picture", ColorImage::from_rgba_unmultiplied(size, &image), TextureOptions::LINEAR))
}

/// The face of a leader: its picture in a circle, or an otter's head on a color.
pub(super) fn paint_face(ui: &Ui, leader: &Leader, center: Pos2, radius: f32) {
    let shown = if leader.picture { picture(ui.ctx(), &leader.id) } else { None };
    match shown {
        Some(texture) => paint_round(ui, &texture, center, radius),
        None => mascot::face(ui, leader.outfit, cogs::COLORS[leader.color % cogs::COLORS.len()], center, radius),
    }
}

fn paint_round(ui: &Ui, texture: &TextureHandle, center: Pos2, radius: f32) {
    let mut mesh = Mesh::with_texture(texture.id());
    const STEPS: u32 = 48;
    let point = |at: Vec2| epaint::Vertex { pos: center + at * radius, uv: pos2(0.5 + at.x * 0.5, 0.5 + at.y * 0.5), color: Color32::WHITE };
    mesh.vertices.push(point(Vec2::ZERO));
    for i in 0..=STEPS {
        let angle = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        mesh.vertices.push(point(vec2(angle.cos(), angle.sin())));
        if i > 0 {
            mesh.indices.extend([0, i, i + 1]);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// A tile to choose from. `mark` paints at the left.
fn option(ui: &mut Ui, r: Rect, id: &str, title: &str, about: &str, on: bool, mark: impl FnOnce(&Ui, Pos2)) -> bool {
    let resp = hit(ui, r, id).on_hover_cursor(CursorIcon::PointingHand);
    let fill = if on { theme::primary().gamma_multiply(0.14) } else { theme::tint(7) };
    ui.painter().rect_filled(r, 10, fill);
    ui.painter().rect_filled(r, 10, motion::hover_fill(ui.ctx(), &resp, 12));
    let line = if on { theme::primary() } else { theme::border_subtle() };
    ui.painter().rect_stroke(r, 10, Stroke::new(1., line), StrokeKind::Inside);
    mark(ui, r.left_center() + vec2(24., 0.));
    let left = r.left_center() + vec2(44., 0.);
    let room = r.width() - 54.;
    centered_label(ui, left - vec2(0., 9.), title, semi(13.), theme::fg(), room);
    centered_label(ui, left + vec2(0., 9.), about, FontId::proportional(11.5), theme::sub(), room);
    resp.clicked()
}

fn note(ui: &mut Ui, text: &str, ink: Color32) {
    ui.add(Label::new(RichText::new(text).size(12.5).color(ink)).wrap());
}

pub(super) fn state_ink(state: State) -> Color32 {
    match state {
        State::Done => theme::green(),
        State::Failed => theme::red(),
        State::Paused => theme::amber(),
        State::Starting | State::Working => theme::primary(),
        State::Waiting | State::Stopped => theme::sub(),
    }
}

enum Pick {
    Chat(String),
    Anew(String),
    Edit(String),
    Delete(String),
    Stop(String),
    AddProject(String),
    Open(PathBuf),
    Job(String, String),
    Unlearn(String, String),
}

impl App {
    pub(crate) fn leaders_screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        let about = "Strong agents that lead a team: they find or create projects and hand out the work";
        let bar = pages::page_header(ui, area, Icon::Signpost, "Leadership", None, about);
        let ready = parts::program().is_some();
        let new = rect(pos2(bar.right() - 142., bar.top() + 22.), 120., 30.);
        if ready && self.desktop.desks.form.is_none() && ui.place(new, Button::new("+ New leader")).clicked() {
            self.new_leader();
        }
        let mut body = child(ui, Rect::from_min_max(pos2(area.left(), bar.bottom() + 1.), area.max), "leaders_body");
        let width = (area.width() - 48.).clamp(1., 820.);
        let editing = self.desktop.desks.form.is_some();
        let mut pick = None;
        scroll_column(&mut body, ScrollArea::vertical().id_salt(("leaders", editing)), width, |ui| {
            ui.add_space(18.);
            if !ready {
                note(ui, "Leaders only work on Windows with an Intel or AMD processor for now.", theme::fg2());
            } else if editing {
                self.leader_form(ui);
            } else if self.prefs.leaders.is_empty() {
                self.no_leaders(ui);
            } else {
                for i in 0..self.prefs.leaders.len() {
                    self.leader_card(ui, i, &mut pick);
                    ui.add_space(16.);
                }
            }
            ui.add_space(24.);
        });
        match pick {
            Some(Pick::Chat(id)) => self.open_leader(&id, false),
            Some(Pick::Anew(id)) => self.open_leader(&id, true),
            Some(Pick::Edit(id)) => {
                self.desktop.desks.form = self.prefs.leaders.iter().find(|leader| leader.id == id).cloned();
                self.desktop.desks.picture = None;
                self.desktop.desks.error.clear();
                self.desktop.desks.rules = self.desktop.desks.form.as_ref().map(|leader| {
                    ["RULES.md", "CREW.md"].map(|file| leader_desk::page(&leader.id, file))
                }).unwrap_or_default();
            }
            Some(Pick::Delete(id)) => self.delete_leader(&id),
            Some(Pick::Stop(id)) => self.stop_team(&id),
            Some(Pick::AddProject(id)) => self.add_leader_project(&id),
            Some(Pick::Open(folder)) => {
                self.open_new();
                self.set_folder(folder);
                self.goto_view(View::Sessions);
            }
            Some(Pick::Job(leader, job)) => self.open_job(&leader, &job),
            Some(Pick::Unlearn(leader, id)) => self.unlearn(&leader, &id),
            None => {}
        }
    }

    fn new_leader(&mut self) {
        let models = &self.catalog.models;
        let count = self.prefs.leaders.len();
        self.desktop.desks.form = Some(Leader {
            model: leaders::frontier(models).first().map(|entry| entry.id.clone()).unwrap_or_default(),
            team: leaders::usual_team(models),
            parallel: 3,
            budget: 5.,
            root: platform::home().join("Revin Projects"),
            outfit: [13, 8, 5, 12, 10, 7][count % 6],
            color: (count * 5 + 5) % cogs::COLORS.len(),
            ..Default::default()
        });
        self.desktop.desks.picture = None;
        self.desktop.desks.error.clear();
        self.desktop.desks.rules = Default::default();
    }

    fn no_leaders(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(30.);
            let (r, _) = ui.allocate_exact_size(vec2(300., 96.), Sense::hover());
            for (i, outfit) in [8, 13, 5].into_iter().enumerate() {
                let at = r.center() + vec2((i as f32 - 1.) * 92., if i == 1 { -4. } else { 6. });
                mascot::face(ui, outfit, cogs::COLORS[(i * 4 + 1) % cogs::COLORS.len()], at, if i == 1 { 42. } else { 34. });
            }
            ui.add_space(14.);
            ui.label(RichText::new("Create your first leader").font(semi(18.)).color(theme::fg()));
            ui.add_space(6.);
            for line in [
                "It thinks on a frontier model, plans the work and gives it to a team on free or cheap models.",
                "You can have several, and they can ask each other.",
            ] {
                ui.label(RichText::new(line).size(12.5).color(theme::fg2()));
            }
            ui.add_space(14.);
            if ui.button("Create a leader").clicked() {
                self.new_leader();
            }
        });
    }

    fn leader_card(&self, ui: &mut Ui, i: usize, pick: &mut Option<Pick>) {
        let leader = &self.prefs.leaders[i];
        let id = || leader.id.clone();
        let crew = self.crew(&leader.id);
        let active = crew.map_or(0, |crew| crew.active());
        card_frame().inner_margin(16).show(ui, |ui| {
            ui.push_id(&leader.id, |ui| {
                ui.set_width(ui.available_width());
                let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
                paint_face(ui, leader, head.left_center() + vec2(28., 0.), 27.);
                let entry = self.catalog.models.iter().find(|entry| entry.id == leader.model);
                let model = entry.map_or(leader.model.as_str(), |entry| entry.name.as_str());
                let left = head.left_center() + vec2(68., 0.);
                let room = head.width() - 68. - 236.;
                centered_label(ui, left - vec2(0., 11.), &leader.name, semi(16.), theme::fg(), room);
                model_picker::paint_brand(ui, left + vec2(7., 11.), 13., model);
                let reach = if leader.overpower { "Overpower" } else { "Project only" };
                let team = if leader.paid { "cheap team" } else { "free team" };
                let spent = crew.map(|crew| crew.spent()).filter(|spent| *spent > 0.);
                let spent = spent.map(|spent| format!(" · {}", leader_desk::money(spent))).unwrap_or_default();
                let line = format!("{model} · {reach} · {team}{spent}");
                centered_label(ui, left + vec2(20., 11.), &line, FontId::proportional(12.5), theme::fg2(), room - 20.);
                let mut x = head.right();
                for (label, w, choice) in [("Delete", 66., Pick::Delete(id())), ("Edit", 54., Pick::Edit(id())), ("Chat", 90., Pick::Chat(id()))] {
                    let r = rect(pos2(x - w, head.center().y - 15.), w, 30.);
                    let button = if label == "Chat" {
                        Button::new(RichText::new("Chat").color(theme::on_primary())).fill(theme::primary())
                    } else {
                        Button::new(label)
                    };
                    if ui.place(r, button.corner_radius(8)).clicked() {
                        *pick = Some(choice);
                    }
                    x -= w + 7.;
                }
                if !leader.about.is_empty() {
                    ui.add_space(4.);
                    note(ui, &leader.about, theme::fg2());
                }
                let Some(crew) = crew else { return };
                if !crew.questions.is_empty() {
                    ui.add_space(6.);
                    let count = crew.questions.len();
                    note(ui, &format!("Needs you: {count} {}. Open its chat to answer.", if count == 1 { "question" } else { "questions" }), theme::amber());
                }
                for goal in crew.goals.iter().filter(|goal| goal.state != "dropped").rev().take(4) {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), leader_desk::GOAL_ROW), Sense::hover());
                    leader_desk::goal_row(ui, row, goal);
                }
                for project in &crew.projects {
                    ui.add_space(8.);
                    let (row, resp) = hover_row(ui, 30.);
                    art::icon_resp(ui, row.left_center() + vec2(15., 0.), Icon::Folder, 14., theme::fg2(), &resp);
                    let name = centered_label(ui, row.left_center() + vec2(32., 0.), &project.name, semi(13.), theme::fg(), row.width() * 0.4);
                    let path = model_picker::short_path(&project.path);
                    centered_label(ui, pos2(name.right() + 10., row.center().y), &path, FontId::proportional(12.), theme::sub(), row.right() - name.right() - 20.);
                    if resp.on_hover_text("Start your own session in this project").clicked() {
                        *pick = Some(Pick::Open(project.path.clone()));
                    }
                    for job in crew.jobs.iter().rev().filter(|job| job.project() == project.id).take(8) {
                        self.job_row(ui, leader, job, pick);
                    }
                }
                let questions: Vec<_> = crew.jobs.iter().rev().filter(|job| job.project().is_empty()).take(4).collect();
                if !questions.is_empty() {
                    ui.add_space(8.);
                    ui.label(RichText::new("Asked other leaders").font(semi(12.)).color(theme::sub()));
                    questions.into_iter().for_each(|job| self.job_row(ui, leader, job, pick));
                }
                if !crew.learned.is_empty() {
                    ui.add_space(8.);
                    ui.label(RichText::new("What it has learned").font(semi(12.)).color(theme::sub()));
                    for learned in crew.learned.iter().rev().take(6) {
                        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                        ui.painter().circle_filled(row.left_center() + vec2(15., 0.), 2.5, theme::accent());
                        centered_label(ui, row.left_center() + vec2(32., 0.), &learned.text, FontId::proportional(12.5), theme::fg2(), row.width() - 66.);
                        let gone = Rect::from_center_size(row.right_center() - vec2(14., 0.), Vec2::splat(22.));
                        let button = hit(ui, gone, &format!("forget {}", learned.id)).on_hover_text("Make it forget this");
                        art::icon_resp(ui, gone.center(), Icon::Close, 10., theme::sub(), &button);
                        if button.clicked() {
                            *pick = Some(Pick::Unlearn(id(), learned.id.clone()));
                        }
                    }
                }
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if ui.button("New conversation").on_hover_text("Its character, projects and work stay").clicked() {
                        *pick = Some(Pick::Anew(id()));
                    }
                    if ui.button("Add a project…").clicked() {
                        *pick = Some(Pick::AddProject(id()));
                    }
                    if active > 0 && ui.button("Stop the team").clicked() {
                        *pick = Some(Pick::Stop(id()));
                    }
                });
            });
        });
    }

    fn job_row(&self, ui: &mut Ui, leader: &Leader, job: &leaders::Job, pick: &mut Option<Pick>) {
        let (row, resp) = hover_row(ui, 30.);
        let state = job.state();
        let at = row.left_center() + vec2(42., 0.);
        // The line that ties the work to its project.
        let line = Stroke::new(1., theme::border());
        ui.painter().line_segment([pos2(row.left() + 15., row.top() - 2.), pos2(row.left() + 15., row.center().y)], line);
        ui.painter().line_segment([pos2(row.left() + 15., row.center().y), pos2(at.x - 9., row.center().y)], line);
        if matches!(state, State::Starting | State::Working) {
            ui.put(Rect::from_center_size(at, Vec2::splat(12.)), Spinner::new().size(12.).color(theme::primary()));
        } else {
            ui.painter().circle_filled(at, 4., state_ink(state));
        }
        let mut right = row.right() - 12.;
        let font = FontId::proportional(12.);
        let time = leaders::job_seconds(job).map(|s| format!(" · {}:{:02}", s / 60, s % 60)).unwrap_or_default();
        let label = format!("{}{time}", state.label());
        right = ui.painter().text(pos2(right, at.y), Align2::RIGHT_CENTER, label, font, state_ink(state)).left() - 14.;
        if !job.model().is_empty() {
            model_picker::paint_brand(ui, pos2(right - 7., at.y), 13., job.model());
            right -= 26.;
        }
        let title = centered_label(ui, at + vec2(14., 0.), job.title(), FontId::proportional(13.), theme::fg(), (right - at.x - 20.) * 0.62);
        if !job.note().is_empty() {
            centered_label(ui, pos2(title.right() + 10., at.y), job.note(), FontId::proportional(12.), theme::sub(), right - title.right() - 16.);
        }
        let tip = if job.note().is_empty() { job.model().to_owned() } else { format!("{}\n{}", job.model(), job.note()) };
        let resp = if tip.trim().is_empty() { resp } else { resp.on_hover_text(tip) };
        if resp.clicked() {
            *pick = Some(Pick::Job(leader.id.clone(), leaders::job_id(job).to_owned()));
        }
    }

    fn leader_form(&mut self, ui: &mut Ui) {
        let Some(mut form) = self.desktop.desks.form.take() else { return };
        let mut save = false;
        let mut cancel = false;
        let edit = !form.id.is_empty();
        account::section(ui, if edit { "Edit the leader" } else { "New leader" }, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.), Sense::hover());
            let face = r.left_center() + vec2(42., 0.);
            match (&self.desktop.desks.picture, form.picture) {
                (Some((_, texture)), true) => paint_round(ui, texture, face, 38.),
                _ => paint_face(ui, &form, face, 38.),
            }
            let mut side = child(ui, Rect::from_min_max(pos2(r.left() + 100., r.top() + 4.), r.max), "leader_name");
            side.label(RichText::new("Name").size(12.).color(theme::sub()));
            side.add(TextEdit::singleline(&mut form.name).hint_text("Such as Ada").desired_width(280.));
        });
        ui.add_space(14.);
        account::section(ui, "Face", |ui| self.face_picker(ui, &mut form));
        ui.add_space(14.);
        account::section(ui, "Character", |ui| {
            note(ui, "How it talks. It grows by itself too: what it learns while working with you is kept.", theme::sub());
            ui.add_space(4.);
            desktop::tile_grid(ui, CHARACTERS.len(), 150., 32., |ui, i, r| {
                let (name, text) = CHARACTERS[i];
                let on = form.persona == text;
                let resp = hit(ui, r, name).on_hover_text(text);
                ui.painter().rect_filled(r, 8, if on { theme::primary().gamma_multiply(0.18) } else { theme::tint(7) });
                ui.painter().rect_filled(r, 8, motion::hover_fill(ui.ctx(), &resp, 12));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, name, FontId::proportional(12.5), theme::fg());
                if resp.clicked() {
                    form.persona = text.to_owned();
                }
            });
            ui.add_space(4.);
            let hint = "Write any character: who it is, how it speaks, what it likes";
            ui.add(TextEdit::multiline(&mut form.persona).hint_text(hint).desired_width(f32::INFINITY).desired_rows(3));
            ui.add_space(6.);
            ui.label(RichText::new("What it is good at").size(12.).color(theme::sub()));
            ui.add(TextEdit::singleline(&mut form.about).hint_text("Such as: web shops and design. Other leaders see this").desired_width(f32::INFINITY));
        });
        ui.add_space(14.);
        account::section(ui, "Rules", |ui| {
            note(ui, "You can also just tell it, such as: from now on, never push without asking. It keeps the rule here.", theme::sub());
            ui.add_space(4.);
            let hints = ["For the leader. Such as: ask me before you start more than two pieces of work", "For its team. Such as: write a test for every fix"];
            for (rules, hint) in self.desktop.desks.rules.iter_mut().zip(hints) {
                ui.add(TextEdit::multiline(rules).hint_text(hint).desired_width(f32::INFINITY).desired_rows(3));
                ui.add_space(4.);
            }
        });
        ui.add_space(14.);
        account::section(ui, "Its own model", |ui| {
            note(ui, "Only the strongest models are listed. When another leader asks it something, it answers on its team's model to save tokens.", theme::sub());
            ui.add_space(6.);
            let list = leaders::frontier(&self.catalog.models);
            if list.is_empty() {
                note(ui, if self.catalog.loading { "Loading the models…" } else { "Sign in to Devin to see the models." }, theme::amber());
            }
            desktop::tile_grid(ui, list.len(), 220., 48., |ui, i, r| {
                let entry = list[i];
                let mark = |ui: &Ui, at: Pos2| model_picker::paint_brand(ui, at, 18., &entry.family);
                if option(ui, r, &format!("lead {}", entry.id), &entry.family, &leaders::price_label(entry), form.model == entry.id, mark) {
                    form.model = entry.id.clone();
                }
            });
        });
        ui.add_space(14.);
        account::section(ui, "What it may reach", |ui| {
            desktop::tile_grid(ui, 2, 300., 54., |ui, i, r| {
                let (title, about, icon) = [
                    ("Project only", "Projects it creates or that you add", Icon::Folder),
                    ("Overpower", "Every folder on this computer, never asks", Icon::Zap),
                ][i];
                let on = form.overpower == (i == 1);
                let ink = if i == 1 { theme::amber() } else { theme::primary() };
                if option(ui, r, title, title, about, on, |ui, at| snapicon::paint(ui.painter(), at, icon, 17., ink, 0.)) {
                    form.overpower = i == 1;
                }
            });
            if form.overpower {
                ui.add_space(6.);
                note(ui, "The leader and its team change files and run commands anywhere without asking you. A wrong command can destroy files for good. Keep backups.", theme::amber());
            }
            let slot = desktop::settings_row(ui, "New projects go to", &form.root.display().to_string(), 90.);
            if ui.place(slot, Button::new(RichText::new("Change").size(13.))).clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                form.root = folder;
            }
        });
        ui.add_space(14.);
        account::section(ui, "Its team", |ui| {
            desktop::tile_grid(ui, 2, 300., 54., |ui, i, r| {
                let (title, about, icon) = [
                    ("Free", "Devin's free SWE models", Icon::CircleCheck),
                    ("Cheap models", "Choose which ones below", Icon::Users),
                ][i];
                let on = form.paid == (i == 1);
                if option(ui, r, title, title, about, on, |ui, at| snapicon::paint(ui.painter(), at, icon, 17., theme::primary(), 0.)) {
                    form.paid = i == 1;
                }
            });
            if form.paid {
                ui.add_space(8.);
                note(ui, "Prices are for one million tokens and count towards your Devin plan. The first ticked model does the usual work, and the leader can choose another one.", theme::sub());
                ui.add_space(6.);
                let list = leaders::cheap(&self.catalog.models);
                desktop::tile_grid(ui, list.len(), 220., 48., |ui, i, r| {
                    let entry = list[i];
                    let on = form.team.contains(&entry.id);
                    let mark = |ui: &Ui, at: Pos2| model_picker::paint_brand(ui, at, 18., &entry.family);
                    if option(ui, r, &format!("team {}", entry.id), &entry.family, &leaders::price_label(entry), on, mark) {
                        if on {
                            form.team.retain(|id| *id != entry.id);
                        } else {
                            form.team.push(entry.id.clone());
                        }
                    }
                });
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Spending limit for the team").size(13.));
                    for (label, budget) in [("$2", 2.), ("$5", 5.), ("$20", 20.), ("$50", 50.), ("No limit", 0.)] {
                        if ui.selectable_label(form.budget == budget, label).clicked() {
                            form.budget = budget;
                        }
                    }
                });
                note(ui, "Estimated from the list prices and checked about every 20 seconds, so it can go over a little. The leader's own model is not counted.", theme::sub());
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Members at work at the same time").size(13.));
                for count in 1..=6 {
                    if ui.selectable_label(form.parallel == count, count.to_string()).clicked() {
                        form.parallel = count;
                    }
                }
            });
        });
        ui.add_space(14.);
        if !self.desktop.desks.error.is_empty() {
            note(ui, &self.desktop.desks.error, theme::red());
            ui.add_space(6.);
        }
        ui.horizontal(|ui| {
            let label = RichText::new(if edit { "Save" } else { "Create" }).color(theme::on_primary());
            save = ui.add(Button::new(label).fill(theme::primary()).min_size(vec2(110., 32.))).clicked();
            cancel = ui.button("Cancel").clicked();
        });
        if cancel {
            self.desktop.desks.picture = None;
            return;
        }
        if save {
            match self.save_leader(form.clone()) {
                Ok(id) => {
                    if let Some((bytes, _)) = self.desktop.desks.picture.take()
                        && form.picture
                        && let Err(error) = fs::write(desk(&id).join("avatar.png"), bytes)
                    {
                        self.notice = format!("The picture could not be saved: {error}");
                    }
                    let fresh = fs::read(desk(&id).join("avatar.png")).ok().and_then(|bytes| load(ui.ctx(), &bytes));
                    ui.data_mut(|data| data.insert_temp(picture_id(&id), fresh));
                    if !edit {
                        self.open_leader(&id, true);
                    }
                    return;
                }
                Err(error) => self.desktop.desks.error = error,
            }
        }
        self.desktop.desks.form = Some(form);
    }

    /// An otter in some outfit, or any picture.
    fn face_picker(&mut self, ui: &mut Ui, form: &mut Leader) {
        ui.horizontal(|ui| {
            if ui.selectable_label(!form.picture, "Otters").clicked() {
                form.picture = false;
            }
            if ui.selectable_label(form.picture, "Your own picture…").clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file()
            {
                let image = bots_page::square_png(&path).and_then(|bytes| Some((load(ui.ctx(), &bytes)?, bytes)));
                match image {
                    Some((texture, bytes)) => {
                        self.desktop.desks.picture = Some((bytes, texture));
                        form.picture = true;
                    }
                    None => self.notice = "This picture could not be read.".into(),
                }
            }
        });
        ui.add_space(6.);
        if form.picture {
            note(ui, "The middle of the picture is shown in a circle.", theme::sub());
            return;
        }
        let color = cogs::COLORS[form.color % cogs::COLORS.len()];
        desktop::tile_grid(ui, mascot::Outfit::ALL.len(), 62., 62., |ui, i, r| {
            let on = form.outfit == i;
            let name = mascot::Outfit::ALL[i].name();
            let resp = hit(ui, r, &format!("face {name}")).on_hover_text(name);
            if on {
                ui.painter().rect_filled(r, 10, theme::primary().gamma_multiply(0.16));
                ui.painter().rect_stroke(r, 10, Stroke::new(1., theme::primary()), StrokeKind::Inside);
            }
            ui.painter().rect_filled(r, 10, motion::hover_fill(ui.ctx(), &resp, 12));
            mascot::face(ui, i, color, r.center(), 25.);
            if resp.clicked() {
                form.outfit = i;
            }
        });
        ui.add_space(8.);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
        for (i, ink) in cogs::COLORS.iter().enumerate() {
            let at = row.left_center() + vec2(16. + i as f32 * 30., 0.);
            let resp = hit(ui, Rect::from_center_size(at, Vec2::splat(26.)), &format!("face_color{i}"));
            ui.painter().circle_filled(at, 9., *ink);
            if form.color == i {
                ui.painter().circle_stroke(at, 12., Stroke::new(1.8, theme::fg()));
            }
            if resp.clicked() {
                form.color = i;
            }
        }
    }
}
