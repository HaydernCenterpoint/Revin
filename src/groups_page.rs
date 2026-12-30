//! The screen of a group chat, its settings, and the groups in the sidebar.
use super::*;
use mascot::FaceMood;
use sessions::groups::{Group, NOTE, Turn, USER, tagged};
use snapicon::Icon;

/// Devin's own connector for Gmail, Drive and Calendar.
const GOOGLE: (&str, &str) = ("google-productivity", "https://google-mcp.devin.ai/mcp");
const SHOWN: usize = 200;

enum Act {
    Edit(Group),
    Delete(String),
    Stop,
    GoOn,
    Send,
    Attach,
    Google,
    OpenTab(u64),
    Answer(u64, bool),
    Leader(String),
}

/// Tags stand out, also inside a sentence.
fn with_tags(text: &str, names: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    let mut words: Vec<&str> = names.iter().map(|(_, name)| name.as_str()).chain(["all", "everyone"]).collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.len()));
    let mut code = false;
    while let Some(at) = rest.find(['@', '`']) {
        out.push_str(&rest[..at]);
        let mark = &rest[at..at + 1];
        rest = &rest[at + 1..];
        code ^= mark == "`";
        let word = words.iter().find(|word| !code && mark == "@" && rest.get(..word.len()).is_some_and(|start| start.to_lowercase() == word.to_lowercase()));
        match word.filter(|word| !tagged(&format!("@{}", &rest[..word.len()]), names).is_empty()) {
            Some(word) => {
                out.push_str(&format!("**@{}**", &rest[..word.len()]));
                rest = &rest[word.len()..];
            }
            None => out.push_str(mark),
        }
    }
    out.push_str(rest);
    out
}

fn clock(at: i64) -> String {
    let Some(time) = chrono::DateTime::from_timestamp(at, 0) else { return String::new() };
    let time = time.with_timezone(&chrono::Local);
    let today = time.date_naive() == chrono::Local::now().date_naive();
    time.format(if today { "%H:%M" } else { "%d %b, %H:%M" }).to_string()
}

impl App {
    pub(crate) fn new_group(&mut self) {
        let members = self.prefs.leaders.iter().take(4).map(|leader| leader.id.clone()).collect();
        self.desktop.groups.form = Some(Group { members, limit: 12, ..Default::default() });
        self.desktop.groups.error.clear();
        self.goto_view(View::Groups);
    }

    /// Groups in the sidebar, below the leaders.
    pub(crate) fn group_list(&mut self, ui: &mut Ui) {
        if self.prefs.leaders.is_empty() || self.guest() || !self.search.trim().is_empty() {
            return;
        }
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
        centered_label(ui, header.left_center() + vec2(10., 0.), "Groups", semi(12.), theme::sub(), header.width() - 50.);
        let plus = Rect::from_center_size(header.right_center() - vec2(17., 0.), Vec2::splat(22.));
        let add = hit(ui, plus, "new_group").on_hover_text("New group chat");
        art::icon_resp(ui, plus.center(), Icon::Plus, 12., theme::fg2(), &add);
        let (mut open, mut settings) = (None, None);
        for group in &self.prefs.groups {
            let (row, resp) = hover_row(ui, 34.);
            if self.view == View::Groups && self.desktop.groups.open.as_ref() == Some(&group.id) {
                ui.painter().rect_filled(row, 7, theme::tint(18));
            }
            let members: Vec<_> = self.prefs.leaders.iter().filter(|leader| group.members.contains(&leader.id)).take(2).collect();
            for (i, leader) in members.iter().enumerate().rev() {
                let mood = self.group_mood(&group.id, &leader.id);
                leaders_page::paint_face(ui, leader, row.left_center() + vec2(15. + i as f32 * 9., 0.), 10., mood);
            }
            let room = self.desktop.groups.rooms.get(&group.id);
            let dots = leader_desk::more_dots(ui, row, &format!("group_settings {}", group.id), &resp);
            let mut end = row.right() - 34.;
            let fresh = room.map_or(0, |room| room.messages.len().saturating_sub(room.seen));
            if fresh > 0 {
                let badge = Rect::from_center_size(pos2(end - 9., row.center().y), vec2(20., 17.));
                ui.painter().rect_filled(badge, 8, theme::primary().gamma_multiply(0.22));
                ui.painter().text(badge.center(), Align2::CENTER_CENTER, fresh.min(99).to_string(), semi(11.), theme::primary());
                end = badge.left() - 6.;
            }
            centered_label(ui, row.left_center() + vec2(42., 0.), &group.name, semi(13.), theme::fg(), end - row.left() - 42.);
            if dots {
                settings = Some(group.clone());
            } else if resp.clicked() {
                open = Some(group.id.clone());
            }
        }
        ui.add_space(8.);
        if let Some(group) = settings {
            self.open_group(&group.id);
            self.desktop.groups.form = Some(group);
            self.desktop.groups.error.clear();
        } else if add.clicked() {
            self.new_group();
        } else if let Some(id) = open {
            self.desktop.groups.form = None;
            self.open_group(&id);
        }
    }

    pub(crate) fn groups_screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0, theme::bg());
        if self.desktop.groups.form.is_some() {
            return self.group_form(ui, area);
        }
        let open = self.desktop.groups.open.clone();
        let group = open.and_then(|id| self.prefs.groups.iter().find(|group| group.id == id).cloned());
        let Some(group) = group else { return self.no_group(ui, area) };
        self.group_room(ui, area, &group);
    }

    fn no_group(&mut self, ui: &mut Ui, area: Rect) {
        pages::page_header(ui, area, Icon::Users, "Group chats", None, "You and your leaders in one room");
        let mut body = child(ui, Rect::from_center_size(area.center(), vec2(area.width().min(460.), 170.)), "no_group");
        body.vertical_centered(|ui| {
            let ready = !self.prefs.leaders.is_empty();
            let text = if ready { "Put your leaders in a room, tag one with @, and let them share the work." } else { "Create a leader first. Then you can put several in one room." };
            ui.label(RichText::new(text).size(13.5).color(theme::fg2()));
            ui.add_space(14.);
            if ready && ui.button("New group chat").clicked() {
                self.new_group();
            } else if !ready && ui.button("Go to Leadership").clicked() {
                self.goto_view(View::Leaders);
            }
        });
    }

    fn group_room(&mut self, ui: &mut Ui, area: Rect, group: &Group) {
        let mut act = None;
        let names = self.group_names(group);
        self.desktop.groups.rooms.entry(group.id.clone()).or_default();
        let busy = self.desktop.groups.rooms[&group.id].busy();
        let paused = self.desktop.groups.rooms[&group.id].paused;

        // The head: faces, name, and buttons.
        let head = rect(area.min, area.width(), 58.);
        let mut x = head.left() + 30.;
        for leader in self.prefs.leaders.iter().filter(|leader| group.members.contains(&leader.id)).take(6) {
            let at = pos2(x, head.center().y);
            leaders_page::paint_face(ui, leader, at, 15., self.group_mood(&group.id, &leader.id));
            let resp = hit(ui, Rect::from_center_size(at, Vec2::splat(30.)), &format!("member {}", leader.id));
            if resp.on_hover_text(format!("{}: change its character, face or mode", leader.name)).clicked() {
                act = Some(Act::Leader(leader.id.clone()));
            }
            x += 25.;
        }
        let mut bar = child(ui, Rect::from_min_max(pos2(head.right() - 330., head.top() + 14.), pos2(head.right() - 16., head.bottom() - 14.)), "group_bar");
        bar.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button("More", |ui| {
                if ui.button("Settings").clicked() {
                    act = Some(Act::Edit(group.clone()));
                    ui.close();
                }
                if ui.button("Open the shared folder").clicked() {
                    platform::open_folder(&sessions::groups::dir(&group.id).join("room"));
                    ui.close();
                }
                if ui.button("Delete the group").clicked() {
                    act = Some(Act::Delete(group.id.clone()));
                    ui.close();
                }
            });
            if ui.button("Google").on_hover_text("Connect Gmail, Drive and Calendar for all your leaders").clicked() {
                act = Some(Act::Google);
            }
            if busy && ui.button("Stop").clicked() {
                act = Some(Act::Stop);
            }
        });
        centered_label(ui, pos2(x + 4., head.center().y), &group.name, semi(15.), theme::fg(), head.right() - 340. - x);
        ui.painter().hline(area.x_range(), head.bottom(), Stroke::new(1., theme::border_subtle()));

        // Everything above the prompt that waits for the user.
        let width = (area.width() - 32.).min(760.);
        let left = area.center().x - width / 2.;
        let asks: Vec<(String, u64, String, bool)> = {
            let room = &self.desktop.groups.rooms[&group.id];
            let mut asks = Vec::new();
            for (id, name) in &names {
                let Some(seat) = room.seats.get(id).filter(|seat| seat.turn == Turn::Speaking) else { continue };
                if let Some(request) = self.swarm_tab(seat.tab).and_then(|(chat, _)| chat.permissions.first()) {
                    asks.push((name.clone(), seat.tab, requests::title(request).to_owned(), !requests::is_question(request)));
                }
            }
            asks
        };
        let files = self.desktop.groups.rooms[&group.id].files.clone();
        let box_h = 112. + if files.is_empty() { 0. } else { 24. };
        let prompt = rect(pos2(left, area.bottom() - 16. - box_h), width, box_h);
        let mut floor = prompt.top() - 8.;
        for (i, (name, tab, wants, simple)) in asks.iter().enumerate() {
            let r = rect(pos2(left, floor - 40.), width, 36.);
            floor -= 42.;
            ui.painter().rect_filled(r, 10, theme::desktop_card());
            ui.painter().rect_stroke(r, 10, Stroke::new(1., theme::amber().gamma_multiply(0.7)), StrokeKind::Inside);
            let mut buttons = child(ui, Rect::from_min_max(pos2(r.right() - 210., r.top() + 5.), r.max - vec2(6., 5.)), &format!("ask{i}"));
            buttons.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if *simple {
                    if ui.button("Allow").clicked() {
                        act = Some(Act::Answer(*tab, true));
                    }
                    if ui.button("Reject").clicked() {
                        act = Some(Act::Answer(*tab, false));
                    }
                }
                if ui.button("Open").clicked() {
                    act = Some(Act::OpenTab(*tab));
                }
            });
            let who = centered_label(ui, r.left_center() + vec2(12., 0.), &format!("{name} asks"), semi(12.5), theme::amber(), 160.);
            centered_label(ui, pos2(who.right() + 9., r.center().y), wants, FontId::proportional(12.5), theme::fg(), r.right() - 220. - who.right());
        }
        if paused {
            let r = rect(pos2(left, floor - 36.), width, 32.);
            floor -= 38.;
            if ui.place(Rect::from_center_size(r.center(), vec2(170., 30.)), Button::new("Let them go on")).clicked() {
                act = Some(Act::GoOn);
            }
        }
        // Who is doing something now.
        let status: Vec<String> = names
            .iter()
            .filter_map(|(id, name)| {
                let seat = self.desktop.groups.rooms[&group.id].seats.get(id).filter(|seat| seat.turn != Turn::Listening)?;
                let doing = match self.group_mood(&group.id, id) {
                    FaceMood::Work => self.swarm_tab(seat.tab).map_or_else(|| "is working".into(), |(chat, _)| format!("is working: {}", short(&sessions::swarm::doing(chat), 48))),
                    FaceMood::Ask => "waits for you".into(),
                    FaceMood::Talk => "is typing…".into(),
                    _ if seat.turn == Turn::Coming => "is coming…".into(),
                    _ => "is thinking…".into(),
                };
                Some(format!("{name} {doing}"))
            })
            .collect();
        if !status.is_empty() {
            floor -= 20.;
            centered_label(ui, pos2(left + 4., floor + 9.), &status.join("  ·  "), FontId::proportional(12.), theme::sub(), width - 8.);
        }

        let view = Rect::from_min_max(pos2(area.left(), head.bottom() + 1.), pos2(area.right(), floor - 4.));
        self.group_messages(ui, view, left, width, group, &names, &mut act);
        self.group_prompt(ui, prompt, group, &names, &mut act);

        match act {
            Some(Act::Edit(group)) => {
                self.desktop.groups.form = Some(group);
                self.desktop.groups.error.clear();
            }
            Some(Act::Delete(id)) => self.delete_group(&id),
            Some(Act::Stop) => self.end_turns(&group.id),
            Some(Act::GoOn) => self.go_on_in_group(&group.id),
            Some(Act::Send) => self.say_in_group(&group.id),
            Some(Act::Attach) => {
                if let Some(picked) = rfd::FileDialog::new().pick_files()
                    && let Some(room) = self.desktop.groups.rooms.get_mut(&group.id)
                {
                    room.files.extend(picked);
                }
            }
            Some(Act::Google) => self.connect_google(),
            Some(Act::OpenTab(tab)) => {
                self.jump_to_tab(tab);
                self.goto_view(View::Sessions);
            }
            Some(Act::Answer(tab, yes)) => self.answer_member(tab, yes),
            Some(Act::Leader(id)) => self.edit_leader(&id),
            None => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn group_messages(&mut self, ui: &mut Ui, view: Rect, left: f32, width: f32, group: &Group, names: &[(String, String)], act: &mut Option<Act>) {
        let messages = self.desktop.groups.rooms[&group.id].messages.clone();
        let mut pane = child(ui, view, "group_messages");
        ScrollArea::vertical().id_salt(("group", &group.id)).auto_shrink([false, false]).stick_to_bottom(true).show(&mut pane, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_space(14.);
            if messages.is_empty() {
                let host = names.first().map_or("the first leader", |(_, name)| name);
                let tip = if group.everyone { "Everyone answers when you tag nobody.".to_owned() } else { format!("{host} answers when you tag nobody. Use @ to tag somebody, or @all for everyone.") };
                ui.vertical_centered(|ui| {
                    ui.add_space(40.);
                    ui.label(RichText::new(format!("Welcome to {}", group.name)).font(semi(17.)).color(theme::fg()));
                    ui.add_space(6.);
                    ui.label(RichText::new(tip).size(13.).color(theme::fg2()));
                });
            }
            let first = messages.len().saturating_sub(SHOWN);
            for (i, message) in messages.iter().enumerate().skip(first) {
                if message.from == NOTE {
                    ui.add_space(8.);
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
                    paint_label(ui, pos2(left + width / 2., row.center().y), &message.text, FontId::proportional(12.), theme::sub(), width, Align2::CENTER_CENTER);
                    ui.add_space(8.);
                    continue;
                }
                let mine = message.from == USER;
                let before = i.checked_sub(1).filter(|before| *before >= first).map(|before| &messages[before]);
                let joined = before.is_some_and(|before| before.from == message.from && message.at - before.at < 300);
                ui.add_space(if joined { 4. } else { 14. });
                let text = with_tags(&message.text, names);
                let top = ui.cursor().top();
                if mine {
                    let widest = width * 0.78;
                    let w = (bots_page_width(ui, &text, widest - 26.) + 26.).min(widest);
                    let r = Rect::from_min_size(pos2(left + width - w, top), vec2(w, 10.));
                    let fill = if theme::is_light() { Color32::from_gray(238) } else { theme::surface_alt() };
                    let shown = self.group_bubble(ui, r, i, Some(fill), &text, &message.files);
                    ui.allocate_rect(Rect::from_min_max(pos2(view.left(), top), pos2(view.right(), shown)), Sense::hover());
                } else {
                    let leader = self.prefs.leaders.iter().find(|leader| leader.id == message.from);
                    let mut y = top;
                    if !joined {
                        let last = messages.iter().rposition(|other| other.from == message.from) == Some(i);
                        let mood = if last { self.group_mood(&group.id, &message.from) } else { FaceMood::Calm };
                        let name = leader.map_or("A former member", |leader| leader.name.as_str());
                        if let Some(leader) = leader {
                            let at = pos2(left + 17., y + 17.);
                            leaders_page::paint_face(ui, leader, at, 17., mood);
                            if hit(ui, Rect::from_center_size(at, Vec2::splat(34.)), &format!("face{i}")).clicked() {
                                *act = Some(Act::Leader(leader.id.clone()));
                            }
                        }
                        let ink = leader.map_or(theme::fg2(), |leader| cogs::COLORS[leader.color % cogs::COLORS.len()].lerp_to_gamma(theme::fg(), 0.35));
                        let label = centered_label(ui, pos2(left + 46., y + 9.), name, semi(13.), ink, width - 160.);
                        centered_label(ui, pos2(label.right() + 8., y + 9.), &clock(message.at), FontId::proportional(11.), theme::sub(), 90.);
                        y += 22.;
                    }
                    let r = Rect::from_min_size(pos2(left + 46., y), vec2(width - 50., 10.));
                    let shown = self.group_bubble(ui, r, i, None, &text, &message.files);
                    let end = if joined { shown } else { shown.max(top + 36.) };
                    ui.allocate_rect(Rect::from_min_max(pos2(view.left(), top), pos2(view.right(), end)), Sense::hover());
                }
            }
            ui.add_space(12.);
        });
    }

    /// The text of a message with its files. Returns where it ends.
    fn group_bubble(&self, ui: &mut Ui, r: Rect, i: usize, fill: Option<Color32>, text: &str, files: &[String]) -> f32 {
        let mut body = child(ui, Rect::from_min_max(r.min, pos2(r.right(), r.top() + 100_000.)), &format!("message{i}"));
        let frame = fill.map_or(Frame::NONE, |fill| Frame::new().fill(fill).corner_radius(14).inner_margin(Margin::symmetric(13, 9)));
        frame
            .show(&mut body, |ui| {
                ui.set_width(ui.available_width());
                if !text.trim().is_empty() {
                    chat_markdown::show(ui, text, theme::fg());
                }
                for file in files {
                    let name = std::path::Path::new(file).file_name().unwrap_or_default().to_string_lossy().into_owned();
                    ui.horizontal(|ui| {
                        fileicon::show_file(ui, file, 15.);
                        if ui.link(RichText::new(name).size(12.5)).on_hover_text("Show the folder").clicked()
                            && let Some(folder) = std::path::Path::new(file).parent()
                        {
                            platform::open_folder(folder);
                        }
                    });
                }
            })
            .response
            .rect
            .bottom()
    }

    fn group_prompt(&mut self, ui: &mut Ui, r: Rect, group: &Group, names: &[(String, String)], act: &mut Option<Act>) {
        composer_frame(ui, r, 14);
        let room = self.desktop.groups.rooms.get_mut(&group.id).expect("the room is open");
        let field = Id::unique(("group_prompt", &group.id));
        let files_h = if room.files.is_empty() { 0. } else { 24. };
        let text_r = Rect::from_min_max(r.min + vec2(14., 10.), pos2(r.right() - 14., r.bottom() - 42. - files_h));
        let mut body = child(ui, text_r, "group_text");
        ScrollArea::vertical().id_salt("group_text").max_height(text_r.height()).show(&mut body, |ui| {
            let newline = KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter);
            let edit = TextEdit::multiline(&mut room.draft).id(field).frame(Frame::NONE).desired_rows(2).desired_width(text_r.width());
            ui.add(edit.hint_text(format!("Message {}. Use @ to tag somebody", group.name)).return_key(Some(newline)));
        });
        let focused = ui.memory(|memory| memory.has_focus(field));
        let enter = focused && ui.input(|input| input.key_pressed(Key::Enter) && !input.modifiers.shift);
        if files_h > 0. {
            let mut bar = child(ui, rect(pos2(r.left() + 14., r.bottom() - 40. - files_h), r.width() - 28., 22.), "group_files");
            let mut gone = None;
            bar.horizontal(|ui| {
                for (i, file) in room.files.iter().enumerate() {
                    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    if ui.small_button(format!("{} ×", short(&name, 26))).on_hover_text("Leave it out").clicked() {
                        gone = Some(i);
                    }
                }
            });
            if let Some(i) = gone {
                room.files.remove(i);
            }
        }
        // A click tags a member. While a name is typed, only names that fit are offered.
        let typed = room.draft.rsplit_once('@').map(|(_, rest)| rest.to_lowercase()).filter(|rest| rest.len() < 24 && !rest.contains('\n'));
        let fitting = |name: &str| typed.as_ref().is_none_or(|typed| name.to_lowercase().starts_with(typed.as_str()));
        let any = names.iter().any(|(_, name)| fitting(name)) || fitting("all");
        let mut bar = child(ui, rect(pos2(r.left() + 10., r.bottom() - 38.), r.width() - 60., 30.), "group_tags");
        let mut tag = None;
        bar.horizontal(|ui| {
            if ui.button("+").on_hover_text("Add files for everyone").clicked() {
                *act = Some(Act::Attach);
            }
            for name in names.iter().map(|(_, name)| name.as_str()).chain(["all"]).filter(|name| !any || fitting(name)) {
                if ui.small_button(format!("@{name}")).clicked() {
                    tag = Some(name.to_owned());
                }
            }
        });
        if let Some(name) = tag {
            if let Some(at) = room.draft.rfind('@').filter(|_| any && typed.is_some()) {
                room.draft.truncate(at);
            } else if !room.draft.is_empty() && !room.draft.ends_with(char::is_whitespace) {
                room.draft.push(' ');
            }
            room.draft.push_str(&format!("@{name} "));
            ui.ctx().memory_mut(|memory| memory.request_focus(field));
        }
        let ready = !room.draft.trim().is_empty() || !room.files.is_empty();
        let send_r = Rect::from_center_size(pos2(r.right() - 27., r.bottom() - 23.), Vec2::splat(30.));
        let send = hit(ui, send_r, "group_send").on_hover_text("Send (Enter)");
        ui.painter().circle_filled(send_r.center(), 15., if ready { theme::primary() } else { theme::tint(24) });
        let ink = if ready { theme::on_primary() } else { theme::sub() };
        let at = send_r.center();
        ui.painter().line_segment([at + vec2(0., 5.5), at - vec2(0., 5.5)], Stroke::new(1.8, ink));
        ui.painter().line_segment([at + vec2(-4.5, -1.), at - vec2(0., 5.5)], Stroke::new(1.8, ink));
        ui.painter().line_segment([at + vec2(4.5, -1.), at - vec2(0., 5.5)], Stroke::new(1.8, ink));
        if ready && (enter || send.clicked()) {
            *act = Some(Act::Send);
        }
    }

    pub(crate) fn connect_google(&mut self) {
        let (name, address) = GOOGLE;
        if self.hub.mcp_servers.iter().any(|server| server.id == name) {
            return self.sign_in_server(name.into());
        }
        let args = ["mcp", "add", "--scope", "user", name, "--url", address].map(str::to_owned).into();
        self.notice = "Adding Google. Click it once more to sign in.".into();
        self.devin_task(name, args, "Google was added. Click Google once more to sign in".into());
    }

    /// The name shown when the user gives none.
    fn group_title(&self, form: &Group) -> String {
        let names: Vec<String> = self.group_names(form).into_iter().map(|(_, name)| name).collect();
        match names.as_slice() {
            [] => "New group".into(),
            [one] => format!("You and {one}"),
            [one, two] => format!("{one} and {two}"),
            [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
        }
    }

    fn group_form(&mut self, ui: &mut Ui, area: Rect) {
        let Some(mut form) = self.desktop.groups.form.take() else { return };
        let edit = !form.id.is_empty();
        let title = self.group_title(&form);
        let foot = Rect::from_min_max(pos2(area.left(), area.bottom() - 66.), area.max);
        let width = (area.width() - 40.).clamp(1., 640.);
        let mut new = None;
        let mut body = child(ui, Rect::from_min_max(area.min, pos2(area.right(), foot.top())), "group_form");
        body.multiply_opacity(motion::appear(ui.ctx(), Id::unique(("group_form", &form.id)), 0.22));
        scroll_column(&mut body, ScrollArea::vertical().id_salt("group_form"), width, |ui| {
            ui.add_space(30.);
            self.group_faces(ui, &form);
            ui.add_space(12.);
            let name = TextEdit::singleline(&mut form.name).id_salt("group_name").font(semi(23.)).align(Align2::CENTER_CENTER).frame(Frame::NONE);
            ui.add(name.hint_text(title.clone()).desired_width(width));
            let (line, _) = ui.allocate_exact_size(vec2(width, 22.), Sense::hover());
            let about = match form.members.len() {
                0 => "Pick who should be in it".to_owned(),
                1 => "You and one leader. Add another, so that they can share work".to_owned(),
                count => format!("You and {count} leaders in one room"),
            };
            paint_label(ui, line.center(), &about, FontId::proportional(13.), theme::sub(), width, Align2::CENTER_CENTER);

            heading(ui, "Members", "Click to add or remove");
            self.group_members(ui, &mut form);
            let free = self.free_characters();
            if !free.is_empty() && self.prefs.leaders.len() < 8 {
                heading(ui, "Add somebody new", "One click makes the leader and puts it in");
                let shown = free.len().min(((width + 6.) / 196.).floor().max(1.) as usize * 2 - 1);
                desktop::tile_grid(ui, shown + 1, 190., 52., |ui, i, r| {
                    let Some(known) = free.get(i).filter(|_| i < shown) else {
                        let resp = tile(ui, r, "own_leader", false);
                        ui.painter().circle_filled(r.left_center() + vec2(26., 0.), 16., theme::tint(18));
                        snapicon::paint(ui.painter(), r.left_center() + vec2(26., 0.), Icon::Plus, 13., theme::fg2(), 0.);
                        centered_label(ui, r.left_center() + vec2(51., 0.), "Your own", semi(12.5), theme::fg2(), r.width() - 58.);
                        if resp.clicked() {
                            new = Some(None);
                        }
                        return;
                    };
                    let resp = tile(ui, r, &format!("new {}", known.id), false).on_hover_text(&known.short);
                    let lively = resp.contains_pointer();
                    let mood = if lively { FaceMood::Talk } else { FaceMood::Calm };
                    let color = cogs::COLORS[known.color % cogs::COLORS.len()];
                    mascot::face(ui, known.outfit(), color, r.left_center() + vec2(26., 0.), 17., mood, !lively);
                    centered_label(ui, r.left_center() + vec2(51., 0.), &known.name, semi(12.5), theme::fg(), r.width() - 58.);
                    if resp.clicked() {
                        new = Some(Some(*known));
                    }
                });
            }

            heading(ui, "Projects", "Folders they may work in together");
            group_folders(ui, &mut form);

            heading(ui, "How it works", "");
            let who = choice_row(ui, Icon::MessageCircle, "When you tag nobody", "All of them is livelier and costs more", &["Host answers", "All answer"], form.everyone as usize);
            form.everyone = who == 1;
            let model = choice_row(ui, Icon::Sparkles, "Quota source", "Use each leader's default helper or main account", &["Helper", "Leader"], form.strong as usize);
            form.strong = model == 1;
            const LIMITS: [usize; 4] = [6, 12, 24, 48];
            let at = LIMITS.iter().position(|limit| *limit == form.limit).unwrap_or(LIMITS.len());
            let limit = choice_row(ui, Icon::Clock, "Pause after", "Messages they write without you", &["6", "12", "24", "48"], at);
            form.limit = LIMITS.get(limit).copied().unwrap_or(form.limit);
            // Only a leader in Overpower can act without asking.
            if self.prefs.leaders.iter().any(|leader| leader.overpower && form.members.contains(&leader.id)) {
                let asks = choice_row(ui, Icon::ShieldCheck, "Overpower leaders", "Mails from strangers can try to trick them", &["Ask first", "Never ask"], form.free as usize);
                form.free = asks == 1;
            }
            ui.add_space(26.);
        });

        ui.painter().hline(area.x_range(), foot.top(), Stroke::new(1., theme::border_subtle()));
        let left = area.center().x - width / 2.;
        let ready = !form.members.is_empty();
        let save_r = rect(pos2(left + width - 132., foot.center().y - 17.), 132., 34.);
        let resp = hit(ui, save_r, "group_save");
        ui.painter().rect_filled(save_r, 9, if ready { theme::primary() } else { theme::tint(20) });
        ui.painter().rect_filled(save_r, 9, motion::hover_fill(ui.ctx(), &resp, 26));
        let ink = if ready { theme::on_primary() } else { theme::sub() };
        ui.painter().text(save_r.center(), Align2::CENTER_CENTER, if edit { "Save" } else { "Create group" }, semi(13.), ink);
        let back_r = rect(pos2(save_r.left() - 92., save_r.top()), 84., 34.);
        let back = hit(ui, back_r, "group_cancel");
        ui.painter().text(back_r.center(), Align2::CENTER_CENTER, "Cancel", semi(13.), theme::fg2());
        let error = &self.desktop.groups.error;
        centered_label(ui, pos2(left, foot.center().y), error, FontId::proportional(12.5), theme::red(), back_r.left() - left - 10.);

        match new {
            Some(Some(known)) => match self.leader_from(known) {
                Ok(id) => {
                    form.members.push(id);
                    self.desktop.groups.error.clear();
                }
                Err(error) => self.desktop.groups.error = error,
            },
            Some(None) => {
                self.new_leader();
                self.goto_view(View::Leaders);
            }
            None => {}
        }
        if ready && resp.clicked() {
            let mut group = form.clone();
            if group.name.trim().is_empty() {
                group.name = title;
            }
            match self.save_group(group) {
                Ok(id) => return self.open_group(&id),
                Err(error) => self.desktop.groups.error = error,
            }
        }
        if !back.clicked() {
            self.desktop.groups.form = Some(form);
        }
    }

    /// The picture of the group: its faces side by side, talking in turn.
    fn group_faces(&self, ui: &mut Ui, form: &Group) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.), Sense::hover());
        let find = |id: &String| self.prefs.leaders.iter().find(|leader| leader.id == *id);
        let shown: Vec<_> = form.members.iter().filter_map(find).take(5).collect();
        if shown.is_empty() {
            ui.painter().circle_filled(r.center(), 38., theme::tint(14));
            snapicon::paint(ui.painter(), r.center(), Icon::Users, 30., theme::sub(), 0.);
            return;
        }
        let radius = if shown.len() < 3 { 38. } else { 33. };
        let step = radius * 1.72;
        let first = r.center().x - step * (shown.len() - 1) as f32 / 2.;
        let turn = (ui.input(|input| input.time) / 2.2) as usize % shown.len();
        for (i, leader) in shown.iter().enumerate() {
            let at = pos2(first + i as f32 * step, r.center().y);
            // A gap in the color of the page keeps neighbours apart.
            ui.painter().circle_filled(at, radius + 4., theme::bg());
            leaders_page::paint_face(ui, leader, at, radius, if i == turn { FaceMood::Talk } else { FaceMood::Calm });
        }
    }

    fn group_members(&self, ui: &mut Ui, form: &mut Group) {
        let leaders = &self.prefs.leaders;
        desktop::tile_grid(ui, leaders.len(), 118., 122., |ui, i, r| {
            let leader = &leaders[i];
            let on = form.members.contains(&leader.id);
            let host = form.members.first() == Some(&leader.id);
            let resp = tile(ui, r, &format!("group {}", leader.id), on);
            let t = motion::reveal(ui.ctx(), resp.id.with("in"), on);
            let mood = if resp.contains_pointer() { FaceMood::Talk } else { FaceMood::Calm };
            leaders_page::paint_face(ui, leader, pos2(r.center().x, r.top() + 43.), 26. + t * 2., mood);
            if t > 0. {
                let at = pos2(r.center().x + 21., r.top() + 63.);
                ui.painter().circle_filled(at, 10. * t, theme::bg());
                ui.painter().circle_filled(at, 8. * t, theme::primary());
                snapicon::paint(ui.painter(), at, Icon::Check, 9. * t, theme::on_primary(), 0.);
            }
            let room = r.width() - 12.;
            paint_label(ui, pos2(r.center().x, r.top() + 86.), &leader.name, semi(13.), theme::fg(), room, Align2::CENTER_CENTER);
            let under = pos2(r.center().x, r.top() + 105.);
            let mut lead = false;
            if host {
                paint_label(ui, under, "Host", semi(11.), theme::primary(), room, Align2::CENTER_CENTER);
            } else if on {
                let place = Rect::from_center_size(under, vec2(74., 18.));
                let button = hit(ui, place, &format!("host {}", leader.id)).on_hover_text("The host answers when you tag nobody");
                let ink = if button.hovered() { theme::fg() } else { theme::sub() };
                ui.painter().text(under, Align2::CENTER_CENTER, "Make host", FontId::proportional(11.), ink);
                lead = button.clicked();
            } else {
                let about = if leader.about.trim().is_empty() { "Not in it" } else { leader.about.trim() };
                paint_label(ui, under, about, FontId::proportional(11.), theme::sub(), room, Align2::CENTER_CENTER);
            }
            if lead {
                form.members.retain(|id| *id != leader.id);
                form.members.insert(0, leader.id.clone());
            } else if resp.clicked() {
                if on { form.members.retain(|id| *id != leader.id) } else { form.members.push(leader.id.clone()) }
            }
        });
    }
}

fn heading(ui: &mut Ui, title: &str, about: &str) {
    ui.add_space(24.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
    let shown = centered_label(ui, r.left_center() + vec2(2., 0.), title, semi(13.5), theme::fg(), r.width() * 0.5);
    centered_label(ui, pos2(shown.right() + 9., r.center().y), about, FontId::proportional(12.), theme::sub(), r.right() - shown.right() - 12.);
    ui.add_space(8.);
}

fn tile(ui: &mut Ui, r: Rect, id: &str, on: bool) -> Response {
    let resp = hit(ui, r, id);
    let t = motion::reveal(ui.ctx(), resp.id.with("on"), on);
    ui.painter().rect_filled(r, 12, theme::tint(8).lerp_to_gamma(theme::primary().gamma_multiply(0.13), t));
    ui.painter().rect_filled(r, 12, motion::hover_fill(ui.ctx(), &resp, 12));
    let line = theme::border_subtle().lerp_to_gamma(theme::primary().gamma_multiply(0.75), t);
    ui.painter().rect_stroke(r, 12, Stroke::new(1., line), StrokeKind::Inside);
    resp
}

fn group_folders(ui: &mut Ui, form: &mut Group) {
    let (mut gone, mut more) = (None, false);
    let count = form.folders.len();
    desktop::tile_grid(ui, count + (count < 8) as usize, 200., 44., |ui, i, r| {
        let Some(folder) = form.folders.get(i) else {
            more = tile(ui, r, "add_folder", false).clicked();
            snapicon::paint(ui.painter(), r.left_center() + vec2(21., 0.), Icon::Plus, 13., theme::fg2(), 0.);
            let label = if count == 0 { "Add folders" } else { "Add more" };
            centered_label(ui, r.left_center() + vec2(39., 0.), label, semi(12.5), theme::fg2(), r.width() - 46.);
            return;
        };
        ui.interact(r, ui.scope_id().with(("folder", i)), Sense::hover()).on_hover_text(folder.display().to_string());
        ui.painter().rect_filled(r, 12, theme::tint(8));
        snapicon::paint(ui.painter(), r.left_center() + vec2(21., 0.), Icon::Folder, 14., theme::primary(), 0.);
        centered_label(ui, r.left_center() + vec2(39., 0.), &model_picker::folder_name(folder), semi(12.5), theme::fg(), r.width() - 76.);
        let close = Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(24.));
        let resp = hit(ui, close, &format!("drop_folder{i}")).on_hover_text("Take it out");
        art::icon_resp(ui, close.center(), Icon::Close, 11., theme::fg2(), &resp);
        if resp.clicked() {
            gone = Some(i);
        }
    });
    if let Some(i) = gone {
        form.folders.remove(i);
    } else if more {
        for folder in rfd::FileDialog::new().pick_folders().into_iter().flatten() {
            if !form.folders.contains(&folder) && form.folders.len() < 8 {
                form.folders.push(folder);
            }
        }
    }
}

/// A setting with its choices side by side. Returns the one that counts now.
fn choice_row(ui: &mut Ui, icon: Icon, title: &str, about: &str, labels: &[&str], now: usize) -> usize {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    ui.painter().rect_filled(r, 12, theme::tint(8));
    snapicon::paint(ui.painter(), r.left_center() + vec2(24., 0.), icon, 15., theme::fg2(), 0.);
    let widths: Vec<f32> = labels.iter().map(|label| (text_width(ui, label, semi(12.5)) + 24.).max(40.)).collect();
    let long = widths.iter().sum::<f32>() + 6.;
    let whole = rect(pos2(r.right() - 12. - long, r.center().y - 16.), long, 32.);
    let room = whole.left() - r.left() - 58.;
    centered_label(ui, r.left_center() + vec2(46., -9.), title, semi(13.), theme::fg(), room);
    centered_label(ui, r.left_center() + vec2(46., 9.), about, FontId::proportional(12.), theme::sub(), room);
    ui.painter().rect_filled(whole, 9, theme::tint(12));
    let (mut picked, mut x) = (now, whole.left() + 3.);
    for (i, label) in labels.iter().enumerate() {
        let part = rect(pos2(x, whole.top() + 3.), widths[i], 26.);
        x += widths[i];
        let resp = hit(ui, part, &format!("{title} {label}"));
        let t = motion::reveal(ui.ctx(), resp.id.with("on"), i == now);
        ui.painter().rect_filled(part, 7, theme::primary().gamma_multiply(t));
        ui.painter().text(part.center(), Align2::CENTER_CENTER, *label, semi(12.5), theme::fg2().lerp_to_gamma(theme::on_primary(), t));
        if resp.clicked() {
            picked = i;
        }
    }
    ui.add_space(6.);
    picked
}

fn bots_page_width(ui: &Ui, text: &str, widest: f32) -> f32 {
    chat_markdown::bubble_width(ui, text, widest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_bold_outside_of_code() {
        let names = [("l1".to_owned(), "Ada".to_owned())];
        assert_eq!(with_tags("Hi @ada, see `@Ada` and a@b.c. @all!", &names), "Hi **@ada**, see `@Ada` and a@b.c. **@all**!");
        assert_eq!(with_tags("Trò chuyện @", &names), "Trò chuyện @");
    }
}
