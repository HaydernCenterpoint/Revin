//! The Leadership page: create leaders, give them a face and a character, and see what their teams do.
use super::*;
use sessions::leaders::{self, Leader, State, desk};
use mascot::FaceMood;
use snapicon::Icon;
use std::sync::Arc;

/// The frames of a picture, each with the second it ends at. A still one has one frame.
pub(super) type Avatar = Arc<Vec<(TextureHandle, f64)>>;
const LARGEST_GIF: usize = 24 * 1024 * 1024;

pub(super) fn picture_id(id: &str) -> Id {
    Id::unique(("leader_picture", id))
}

fn avatar_files(id: &str) -> [PathBuf; 2] {
    ["avatar.gif", "avatar.png"].map(|name| desk(id).join(name))
}

pub(super) fn has_avatar(id: &str) -> bool {
    !id.is_empty() && avatar_files(id).iter().any(|file| file.is_file())
}

pub(super) fn moves(bytes: &[u8]) -> bool {
    image::guess_format(bytes).is_ok_and(|format| format == image::ImageFormat::Gif)
}

/// Saves a picture in place of the last one.
pub(super) fn keep_avatar(id: &str, bytes: &[u8]) -> std::io::Result<()> {
    let [gif, png] = avatar_files(id);
    let (new, old) = if moves(bytes) { (gif, png) } else { (png, gif) };
    fs::write(new, bytes)?;
    if old.is_file() { fs::remove_file(old) } else { Ok(()) }
}

/// Removes a picture that came from a character. User pictures stay unless the user replaces them.
pub(super) fn clear_avatar(id: &str) -> std::io::Result<()> {
    for file in avatar_files(id) {
        match fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn cache_avatar(ctx: &Context, id: &str, avatar: &Avatar) {
    ctx.data_mut(|data| data.insert_temp(picture_id(id), avatar.clone()));
}

pub(super) fn forget_avatar(ctx: &Context, id: &str) {
    let empty: Avatar = Arc::new(Vec::new());
    ctx.data_mut(|data| data.insert_temp(picture_id(id), empty));
}

pub(super) fn saved_picture(id: &str) -> Option<Vec<u8>> {
    avatar_files(id).iter().find_map(|file| fs::read(file).ok())
}

fn picture(ctx: &Context, leader: &Leader) -> Option<Avatar> {
    let key = picture_id(&leader.id);
    if let Some(avatar) = ctx.data(|data| data.get_temp::<Avatar>(key)) {
        return (!avatar.is_empty()).then_some(avatar);
    }
    let avatar = saved_picture(&leader.id).and_then(|bytes| framed_avatar(ctx, &bytes, leader.crop)).unwrap_or_default();
    ctx.data_mut(|data| data.insert_temp(key, avatar.clone()));
    (!avatar.is_empty()).then_some(avatar)
}

pub(super) fn load_avatar(ctx: &Context, bytes: &[u8]) -> Option<Avatar> {
    framed_avatar(ctx, bytes, [0; 3])
}

fn round_frame(image: image::DynamicImage, side: u32, [zoom, x, y]: [i8; 3]) -> image::RgbaImage {
    let size = image.width().min(image.height());
    let span = (size * 4 / (4 + zoom.clamp(0, 8) as u32)).max(1);
    let offset = |length, shift: i8| (length - span) * (shift.clamp(-4, 4) + 4) as u32 / 8;
    let mut pixels = image.crop_imm(offset(image.width(), x), offset(image.height(), y), span, span)
        .resize_exact(side, side, image::imageops::FilterType::Triangle).into_rgba8();
    // Mask once per texture, including every GIF frame. Keep the original alpha at the edge.
    let radius = side as f32 / 2.;
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
        let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.);
        pixel[3] = (pixel[3] as f32 * coverage).round() as u8;
    }
    pixels
}

pub(super) fn framed_avatar(ctx: &Context, bytes: &[u8], crop: [i8; 3]) -> Option<Avatar> {
    let frames = if moves(bytes) { gif_frames(bytes)? } else { vec![(pictures::decode(bytes).ok()?, 0.)] };
    let side = if frames.len() > 1 { 160 } else { 320 };
    let texture = |(image, end): (image::DynamicImage, f64)| {
        let image = round_frame(image, side, crop);
        let image = ColorImage::from_rgba_unmultiplied([side as usize; 2], &image);
        (ctx.load_texture("leader_picture", image, TextureOptions::LINEAR), end)
    };
    Some(Arc::new(frames.into_iter().map(texture).collect()))
}

/// A long GIF is shown with fewer frames in the same time.
fn gif_frames(bytes: &[u8]) -> Option<Vec<(image::DynamicImage, f64)>> {
    use image::AnimationDecoder;
    const MOST: usize = 120;
    if bytes.len() > LARGEST_GIF {
        return None;
    }
    let mut decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(2048), Some(2048));
    image::ImageDecoder::set_limits(&mut decoder, limits).ok()?;
    let (mut out, mut end, mut every): (Vec<(image::DynamicImage, f64)>, f64, usize) = (Vec::new(), 0., 1);
    for (i, frame) in decoder.into_frames().take(2_000).enumerate() {
        // A damaged end still leaves the frames before it.
        let Ok(frame) = frame else { break };
        let (top, bottom) = frame.delay().numer_denom_ms();
        let delay = f64::from(top) / f64::from(bottom.max(1)) / 1000.;
        end += if delay < 0.02 { 0.1 } else { delay };
        if i % every == 0 {
            out.push((image::DynamicImage::ImageRgba8(frame.into_buffer()).resize_to_fill(160, 160, image::imageops::FilterType::Triangle), end));
        } else if let Some(last) = out.last_mut() {
            last.1 = end;
        }
        if out.len() == MOST {
            let ends: Vec<f64> = out.iter().map(|frame| frame.1).collect();
            let mut at = 0;
            out.retain(|_| { at += 1; at % 2 == 1 });
            for (i, frame) in out.iter_mut().enumerate() {
                frame.1 = ends[(i * 2 + 1).min(ends.len() - 1)];
            }
            every *= 2;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The frame to show at a time, and how long it stays.
fn frame_at(ends: &[f64], time: f64) -> (usize, f64) {
    let Some(length) = ends.last().copied().filter(|length| ends.len() > 1 && *length > 0.) else { return (0, f64::INFINITY) };
    let time = time.rem_euclid(length);
    let at = ends.iter().position(|end| time < *end).unwrap_or(0);
    (at, ends[at] - time)
}

/// Paints a picture in a circle. A GIF rests while the window is not in use.
pub(super) fn paint_moving(ui: &Ui, avatar: &Avatar, center: Pos2, radius: f32) {
    let ends: Vec<f64> = avatar.iter().map(|frame| frame.1).collect();
    let (time, focused) = ui.input(|input| (input.time, input.focused));
    let (at, left) = if appearance::motion_scale() > 0. { frame_at(&ends, time) } else { (0, f64::INFINITY) };
    if left.is_finite() && focused && ui.is_rect_visible(Rect::from_center_size(center, Vec2::splat(radius * 2.))) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.04)));
    }
    if let Some((texture, _)) = avatar.get(at) {
        paint_round(ui, texture, center, radius);
    }
}

pub(super) fn paint_face(ui: &Ui, leader: &Leader, center: Pos2, radius: f32, mood: FaceMood) {
    let shown = if leader.picture { picture(ui.ctx(), leader) } else { None };
    match shown {
        Some(texture) => {
            // A picture has no mouth, so it moves as a whole.
            let ink = cogs::COLORS[leader.color % cogs::COLORS.len()];
            let lively = !matches!(mood, FaceMood::Calm) && appearance::motion_scale() > 0.;
            let time = ui.input(|input| input.time) as f32;
            let beat = if lively { (time * if mood == FaceMood::Talk { 11. } else { 4. }).sin() } else { 0. };
            paint_moving(ui, &texture, center - vec2(0., beat * radius * 0.03), radius * (0.95 + beat * 0.03));
            ui.painter().circle_stroke(center, radius, Stroke::new(1.5, ink.gamma_multiply(if lively { 0.75 + beat * 0.25 } else { 0.7 })));
            if lively {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        None => mascot::face(ui, leader.outfit, cogs::COLORS[leader.color % cogs::COLORS.len()], center, radius, mood, false),
    }
}

fn paint_round(ui: &Ui, texture: &TextureHandle, center: Pos2, radius: f32) {
    let place = Rect::from_center_size(center, Vec2::splat(radius * 2.));
    ui.painter().circle_filled(center, radius, theme::tint(18));
    ui.painter().image(texture.id(), place, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    ui.painter().circle_stroke(center, radius, Stroke::new(1., theme::tint(52)));
}

/// A tile to choose from. `mark` paints at the left.
pub(super) fn option(ui: &mut Ui, r: Rect, id: &str, title: &str, about: &str, on: bool, mark: impl FnOnce(&Ui, Pos2)) -> bool {
    let resp = hit(ui, r, id).on_hover_cursor(CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on, 0.18);
    let over = motion::hover(ui.ctx(), &resp);
    ui.painter().rect_filled(r, 10, theme::tint(8));
    ui.painter().rect_filled(r, 10, theme::primary().gamma_multiply(0.15 * t));
    ui.painter().rect_filled(r, 10, motion::hover_fill(ui.ctx(), &resp, 12));
    ui.painter().rect_stroke(r, 10, Stroke::new(1.4, theme::primary().gamma_multiply(t)), StrokeKind::Inside);
    mark(ui, r.left_center() + vec2(24. + over * 2., 0.));
    if t > 0. {
        let at = r.right_center() - vec2(20., 0.);
        ui.painter().circle_filled(at, 9. * t, theme::primary());
        snapicon::paint(ui.painter(), at, Icon::Check, 10. * t, theme::on_primary(), 0.);
    }
    let left = r.left_center() + vec2(44. + over * 2., 0.);
    let room = r.width() - 54. - 26. * t;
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
        State::Paused | State::Review => theme::amber(),
        State::Starting | State::Working | State::Preparing | State::Checking => theme::primary(),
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
        let ready = parts::program().is_some();
        if ready && self.desktop.desks.form.is_some() {
            self.leader_form(ui, area);
            self.library_window(ui);
            return;
        }
        let about = if area.width() >= 590. { "Choose who plans and delegates your tasks" } else { "" };
        let bar = pages::page_header(ui, area, Icon::Users, "Leadership", None, about);
        let new = rect(pos2(bar.right() - 142., bar.top() + 22.), 120., 30.);
        let shelf = rect(pos2(new.left() - 118., new.top()), 110., 30.);
        if ready && area.width() >= 488. && ui.place(shelf, Button::new("Characters")).clicked() {
            self.desktop.library.open(None);
        }
        let create = Button::new(RichText::new("+ New leader").color(theme::on_primary())).fill(theme::primary());
        if ready && ui.place(new, create).clicked() {
            self.new_leader();
            return;
        }
        let mut body = child(ui, Rect::from_min_max(pos2(area.left(), bar.bottom() + 1.), area.max), "leaders_body");
        let width = (area.width() - 48.).clamp(1., 940.);
        let mut pick = None;
        scroll_column(&mut body, ScrollArea::vertical().id_salt("leaders"), width, |ui| {
            ui.add_space(18.);
            if ready && area.width() < 488. && ui.button("Characters").clicked() {
                self.desktop.library.open(None);
            }
            if !ready {
                note(ui, "Leaders need the memory program, which is not on this computer.", theme::fg2());
            } else if self.prefs.leaders.is_empty() {
                self.no_leaders(ui);
            } else {
                let count = self.prefs.leaders.len();
                let active: usize = self.prefs.leaders.iter().filter_map(|l| self.crew(&l.id)).map(|crew| crew.active()).sum();
                let (summary, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                let title = if count == 1 { "1 leader".to_owned() } else { format!("{count} leaders") };
                ui.painter().text(summary.left_center(), Align2::LEFT_CENTER, title, semi(16.), theme::fg());
                let live = if active == 0 { "No active tasks".to_owned() } else { format!("{active} active") };
                ui.painter().text(summary.right_center(), Align2::RIGHT_CENTER, live, FontId::proportional(13.), if active > 0 { theme::primary() } else { theme::sub() });
                for i in 0..count {
                    let t = motion::appear_after(ui.ctx(), Id::unique(("leader_card", i)), i.min(5) as f32 * 0.05, 0.28);
                    ui.add_space(14. * (1. - t));
                    let card = ui.scope(|ui| {
                        ui.multiply_opacity(t);
                        self.leader_card(ui, i, &mut pick);
                    });
                    let card = card.response.rect;
                    let near = ui.ctx().animate_bool_with_time(Id::unique(("leader_near", i)), ui.rect_contains_pointer(card), 0.14);
                    ui.painter().rect_stroke(card, 12, Stroke::new(1.2, theme::primary().gamma_multiply(0.55 * near)), StrokeKind::Inside);
                    ui.add_space(14. * t);
                }
            }
            ui.add_space(24.);
        });
        self.library_window(ui);
        match pick {
            Some(Pick::Chat(id)) => self.open_leader(&id, false),
            Some(Pick::Anew(id)) => self.open_leader(&id, true),
            Some(Pick::Edit(id)) => self.edit_leader(&id),
            Some(Pick::Delete(id)) => self.delete_leader(&id),
            Some(Pick::Stop(id)) => self.stop_team(&id),
            Some(Pick::AddProject(id)) => self.add_leader_project(&id),
            Some(Pick::Open(folder)) => {
                self.open_new();
                self.set_folder(folder);
                self.goto_view(View::Sessions);
            }
            Some(Pick::Job(leader, job)) => self.open_live_job(leader, job),
            Some(Pick::Unlearn(leader, id)) => self.unlearn(&leader, &id),
            None => {}
        }
    }

    /// Opens the settings of a leader: its face, character, model, reach and team.
    pub(super) fn edit_leader(&mut self, id: &str) {
        self.desktop.desks.form_tab = leader_form::LeaderTab::Profile;
        self.desktop.desks.form = self.prefs.leaders.iter().find(|leader| leader.id == id).cloned();
        self.desktop.desks.picture = None;
        self.desktop.desks.error.clear();
        self.desktop.desks.rules = ["RULES.md", "CREW.md"].map(|file| leader_desk::page(id, file));
        self.goto_view(View::Leaders);
    }

    pub(super) fn new_leader(&mut self) {
        self.desktop.desks.form_tab = leader_form::LeaderTab::Profile;
        let models = &self.catalog.models;
        let count = self.prefs.leaders.len();
        let source = self.desktop.acp_agents.iter().find(|a| {
            self.guest() && a.enabled && a.available && a.id == self.prefs.selected_acp_agent
        }).map(|a| a.id.clone()).unwrap_or_default();
        self.desktop.desks.form = Some(Leader {
            helpers: if source.is_empty() { Vec::new() } else { vec![source.clone()] },
            external_only: self.guest(),
            source,
            model: leaders::frontier(models).first().map(|entry| entry.id.clone()).unwrap_or_default(),
            team: leaders::usual_team(models),
            parallel: 3,
            budget: 5.,
            cloud_limit: 5,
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
                mascot::face(ui, outfit, cogs::COLORS[(i * 4 + 1) % cogs::COLORS.len()], at, if i == 1 { 42. } else { 34. }, [FaceMood::Work, FaceMood::Talk, FaceMood::Think][i], false);
            }
            ui.add_space(14.);
            ui.label(RichText::new("Create your first leader").font(semi(18.)).color(theme::fg()));
            ui.add_space(6.);
            for line in [
                "Choose a character and a model. Your leader plans the work and assigns it to a team.",
                "Leaders can also ask each other for help.",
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
        Frame::new().fill(theme::desktop_card()).stroke(Stroke::new(1., theme::border_subtle())).corner_radius(12).inner_margin(16).show(ui, |ui| {
            ui.push_id(&leader.id, |ui| {
                ui.set_width(ui.available_width());
                let compact = ui.available_width() < 500.;
                let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.), Sense::hover());
                paint_face(ui, leader, head.left_center() + vec2(28., 0.), 27., self.leader_mood(&leader.id));
                let model = self.leader_model_label(leader);
                let left = head.left_center() + vec2(68., 0.);
                let room = head.width() - 68. - if compact { 0. } else { 252. };
                centered_label(ui, left - vec2(0., 21.), &leader.name, semi(17.), theme::fg(), room);
                if !model.is_empty() {
                    model_picker::paint_brand(ui, left + vec2(7., 2.), 13., model);
                }
                let reach = if leader.overpower { "Overpower" } else { "Project only" };
                let team = match leader.team.len() {
                    _ if leader.external_only => format!("{} external helpers", leader.helpers.len()),
                    _ if !leader.helpers.is_empty() => format!("Devin + {} agents", leader.helpers.len()),
                    _ if !leader.paid => "Free helpers".to_owned(),
                    1 => "1 helper model".to_owned(),
                    count => format!("{count} helper models"),
                };
                let spent = crew.map(|crew| crew.spent()).filter(|spent| *spent > 0.);
                let spent = spent.map(|spent| format!(" · {}", leader_desk::money(spent))).unwrap_or_default();
                let line = format!("{reach} · {team}{spent}");
                let indent = if model.is_empty() { 0. } else { 20. };
                centered_label(ui, left + vec2(indent, 2.), if model.is_empty() { "Default model" } else { model }, FontId::proportional(13.), theme::fg2(), room - indent);
                centered_label(ui, left + vec2(0., 23.), &line, FontId::proportional(12.), theme::sub(), room);
                let actions = if compact {
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover()).0
                } else {
                    rect(head.right_center() - vec2(240., 16.), 240., 32.)
                };
                let mut controls = child(ui, actions, "actions");
                controls.horizontal(|ui| {
                    if ui.add(Button::new(RichText::new("Open chat").color(theme::primary())).fill(theme::primary().gamma_multiply(0.12))).clicked() {
                        *pick = Some(Pick::Chat(id()));
                    }
                    if ui.add(Button::new("Settings").frame(false)).clicked() {
                        *pick = Some(Pick::Edit(id()));
                    }
                    ui.menu_button("More", |ui| {
                        if crew.is_some() {
                            if ui.button("New conversation").on_hover_text("Keep projects, character and work history").clicked() {
                                *pick = Some(Pick::Anew(id()));
                                ui.close();
                            }
                            if ui.button("Add project…").clicked() {
                                *pick = Some(Pick::AddProject(id()));
                                ui.close();
                            }
                        }
                        if ui.button(RichText::new("Delete leader…").color(theme::red())).clicked() {
                            *pick = Some(Pick::Delete(id()));
                            ui.close();
                        }
                    });
                });
                if active > 0 {
                    ui.horizontal_wrapped(|ui| {
                        note(ui, &format!("{active} active"), theme::green());
                        if ui.button("Stop team").clicked() {
                            *pick = Some(Pick::Stop(id()));
                        }
                    });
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
        let label = format!("{}{time}", job.progress());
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_masks_corners_and_keeps_transparency_when_reframed() {
        let image = image::RgbaImage::from_fn(100, 100, |x, y| image::Rgba([x as u8, y as u8, 0, 128]));
        let frame = round_frame(image.into(), 50, [4, 4, -4]);
        for point in [(0, 0), (49, 0), (0, 49), (49, 49)] {
            assert_eq!(frame[point][3], 0);
        }
        assert_eq!(frame[(25, 25)].0, [75, 25, 0, 128]);
    }

    #[test]
    fn a_gif_moves_and_a_long_one_keeps_its_time() {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            for i in 0..130_u8 {
                let image = image::RgbaImage::from_pixel(8, 6, image::Rgba([i, 0, 0, 255]));
                encoder.encode_frame(image::Frame::from_parts(image, 0, 0, image::Delay::from_numer_denom_ms(50, 1))).unwrap();
            }
        }
        assert!(moves(&bytes));
        let frames = gif_frames(&bytes).unwrap();
        assert!(frames.len() < 120);
        assert!((frames.last().unwrap().1 - 6.5).abs() < 0.01);
        assert!(frames.windows(2).all(|pair| pair[0].1 < pair[1].1));
        assert_eq!((frame_at(&[0.1, 0.3], 0.15).0, frame_at(&[0.1, 0.3], 0.35).0, frame_at(&[0.], 9.).0), (1, 0, 0));
    }
}
