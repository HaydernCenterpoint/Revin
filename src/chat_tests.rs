//! Long turns with many tool calls, drawn without a window.
use super::*;

fn sample_turn(calls: usize, working: bool) -> Chat {
    let mut chat = Chat::draft("Tools".into());
    chat.connected = true;
    chat.waiting = working;
    let call = |kind: &str, title: &str, status: &str| agent::ToolCallState {
        id: String::new(),
        title: title.into(),
        kind: kind.into(),
        status: status.into(),
        live: String::new(),
        input: String::new(),
        output: "ok".into(),
        expanded: false,
        file: None,
    };
    let file = |counts| Some(agent::ToolFile { path: "src/parser.rs".into(), counts });
    chat.items.push(ChatItem::User("Make the parser faster".into()));
    for i in 0..calls {
        if i % 3 == 0 {
            let text = format!("I should look at how scope {i} is kept before changing the loop.");
            chat.items.push(ChatItem::Thought { text, expanded: false });
        }
        let mut tool = match i % 7 {
            0 => call("read", "Read src/parser.rs", "completed"),
            1 => call("search", "Search for `fn step` in src", "completed"),
            2 => call("execute", "Run `cargo test parser`", "completed"),
            3 => call("edit", "Edit src/parser.rs", "completed"),
            4 => call("fetch", "https://docs.rs/logos", "completed"),
            5 => call("execute", "Run `git diff --stat`", "failed"),
            _ => call("other", "docs: search", "completed"),
        };
        match i % 7 {
            0 => tool.file = file(None),
            3 => tool.file = file(Some((12, 4))),
            _ => {}
        }
        chat.items.push(ChatItem::Tool(tool));
    }
    if working {
        let last = call("execute", "Run `cargo bench`", "in_progress");
        chat.items.push(ChatItem::Tool(last));
    } else {
        let text = "The parser is 40% faster.".into();
        chat.items.push(ChatItem::Assistant(text));
    }
    chat
}

fn draw(ctx: &Context, chat: &mut Chat, time: f64, height: f32) -> crate::ui::Scene {
    let size = rect(Pos2::ZERO, 760., height);
    let input = RawInput {
        time: Some(time),
        screen_rect: Some(size),
        ..Default::default()
    };
    let mut scene = ctx.run_ui(input, |ui| {
        chat.transcript(ui, size, 720., false);
    });
    scene.textures_delta.clear();
    scene
}

#[test]
fn a_long_turn_folds_into_one_line_and_then_rests() {
    let ctx = Context::default();
    ctx.set_fonts(crate::font_definitions());
    let mut chat = sample_turn(240, false);
    for i in 0..30 {
        draw(&ctx, &mut chat, i as f64 * 0.1, 600.);
    }
    let shown = |chat: &Chat| {
        let rows = &chat.transcript_layout.rows;
        rows.iter().filter(|row| row.height > 0.).count()
    };
    assert_eq!(shown(&chat), 2);
    // Nothing moves, so nothing asks to be drawn again.
    draw(&ctx, &mut chat, 20., 600.);
    ctx.take_repaint();
    draw(&ctx, &mut chat, 21., 600.);
    assert!(!ctx.take_repaint());

    chat.transcript_layout.groups.insert(1, true);
    for i in 0..40 {
        draw(&ctx, &mut chat, 30. + i as f64 * 0.1, 600.);
    }
    assert_eq!(shown(&chat), chat.items.len());

    // While the agent works, the newest calls stay in view.
    let mut busy = sample_turn(240, true);
    for i in 0..30 {
        draw(&ctx, &mut busy, 50. + i as f64 * 0.1, 600.);
    }
    assert_eq!(shown(&busy), 5);
    assert!(ctx.take_repaint());
}

pub(crate) fn hex(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    format!("rgba({r},{g},{b},{:.3})", a as f32 / 255.)
}

fn points(line: &[Pos2]) -> String {
    let all: Vec<String> = line.iter().map(|p| format!("{:.2},{:.2}", p.x, p.y)).collect();
    all.join(" ")
}

pub(crate) fn svg(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Vec(all) => all.iter().for_each(|shape| svg(shape, out)),
        Shape::LineSegment { points: line, stroke } => {
            *out += &format!(
                "<polyline points='{}' fill='none' stroke='{}' stroke-width='{}'/>",
                points(line),
                hex(stroke.color),
                stroke.width
            );
        }
        Shape::Path(path) => {
            let ink = match path.stroke.color {
                epaint::ColorMode::Solid(c) => hex(c),
                _ => "none".into(),
            };
            let tag = if path.closed { "polygon" } else { "polyline" };
            *out += &format!(
                "<{tag} points='{}' fill='{}' stroke='{ink}' stroke-width='{}'/>",
                points(&path.points),
                hex(path.fill),
                path.stroke.width
            );
        }
        Shape::Circle(c) => {
            let (x, y) = (c.center.x, c.center.y);
            *out += &format!("<circle cx='{x}' cy='{y}' r='{}' fill='{}' stroke='{}' stroke-width='{}'/>", c.radius, hex(c.fill), hex(c.stroke.color), c.stroke.width);
        }
        Shape::Rect(r) => {
            *out += &format!(
                "<rect x='{}' y='{}' width='{}' height='{}' rx='{}' fill='{}' stroke='{}' stroke-width='{}'/>",
                r.rect.left(),
                r.rect.top(),
                r.rect.width(),
                r.rect.height(),
                r.corner_radius.nw,
                hex(r.fill),
                hex(r.stroke.color),
                r.stroke.width
            );
        }
        Shape::Text(text) => {
            let job = &text.galley.job;
            let mut byte = 0;
            for row in &text.galley.rows {
                for glyph in &row.glyphs {
                    let at_text = job.text[byte..].find(glyph.chr).map_or(byte, |i| byte + i);
                    let section = job.sections.iter().find(|s| {
                        (s.byte_range.start.0..s.byte_range.end.0).contains(&at_text)
                    });
                    let format = &section.or(job.sections.last()).unwrap().format;
                    byte = (at_text + glyph.chr.len_utf8()).min(job.text.len());
                    let mut ink = text.override_text_color.unwrap_or(format.color);
                    if ink == Color32::PLACEHOLDER {
                        ink = text.fallback_color;
                    }
                    let family = match &format.font_id.family {
                        FontFamily::Proportional => "Geist,sans-serif",
                        FontFamily::Name(name) if name.as_ref() != "code" => "Geist,sans-serif;font-weight:600",
                        _ => "Geist Mono,monospace",
                    };
                    let at = text.pos + row.pos.to_vec2() + glyph.pos.to_vec2();
                    let c = match glyph.chr {
                        '&' => "&amp;".into(),
                        '<' => "&lt;".into(),
                        c => c.to_string(),
                    };
                    *out += &format!(
                        "<text x='{:.2}' y='{:.2}' style='font-size:{}px;font-family:{family}' fill='{}' opacity='{}'>{c}</text>",
                        at.x,
                        at.y,
                        format.font_id.size,
                        hex(ink),
                        text.opacity_factor
                    );
                }
            }
        }
        _ => {}
    }
}

/// Draws a working, a finished and an opened turn into SVG files.
#[test]
#[ignore = "writes preview images"]
fn tool_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let themes = [
        ("dark", theme::ThemeId::DesktopDark),
        ("light", theme::ThemeId::DesktopLight),
        ("new_year", theme::ThemeId::NewYear),
    ];
    for (name, id) in themes {
        theme::set(id);
        let mut page = String::new();
        for (i, (calls, working, open)) in
            [(14, true, false), (9, false, false), (9, false, true)].into_iter().enumerate()
        {
            let ctx = Context::default();
            ctx.set_fonts(crate::font_definitions());
            let mut chat = sample_turn(calls, working);
            if open {
                chat.transcript_layout.groups.insert(1, true);
                for item in &mut chat.items {
                    let ChatItem::Tool(tool) = item else { continue };
                    if tool.title.contains("cargo") {
                        tool.expanded = true;
                        tool.input = r#"{"command":"cargo test parser"}"#.into();
                        tool.output = "running 3 tests\ntest parser::nested ... ok\ntest result: ok. 3 passed".into();
                    } else if tool.kind == "edit" {
                        tool.expanded = true;
                        tool.output = "--- a/src/parser.rs\n+++ b/src/parser.rs\n@@ -10,3 +10,3 @@\n fn step(&mut self) {\n-    self.scan_all();\n+    self.scan_next();\n }".into();
                    }
                }
            }
            let mut scene = draw(&ctx, &mut chat, 0., 900.);
            for k in 1..12 {
                scene = draw(&ctx, &mut chat, k as f64 * 0.27, 900.);
            }
            page += &format!(
                "<g transform='translate({} 0)'><rect width='760' height='900' fill='{}'/>",
                i * 770,
                hex(theme::bg())
            );
            scene.shapes.iter().for_each(|clipped| svg(&clipped.shape, &mut page));
            page += "</g>";
        }
        let page = format!("<svg xmlns='http://www.w3.org/2000/svg' width='2300' height='900'>{page}</svg>");
        fs::write(folder.join(format!("{name}.svg")), page).unwrap();
    }
}

/// Draws the tabs of the right pane, wide and narrow, into SVG files.
#[test]
#[ignore = "writes preview images"]
fn pane_tabs_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    for (name, id) in [("tabs_dark", theme::ThemeId::DesktopDark), ("tabs_light", theme::ThemeId::DesktopLight)] {
        theme::set(id);
        let ctx = Context::default();
        ctx.set_fonts(crate::font_definitions());
        let mut page = String::new();
        let mut scene = ctx.run_ui(RawInput::default(), |ui| {
            for (i, (width, open, count)) in [(712., 0, 3), (712., 2, 3), (400., 2, 12), (212., 5, 3)].into_iter().enumerate() {
                let bar = rect(pos2(8., 8. + i as f32 * 48.), width, 36.);
                ui.painter().rect_filled(bar, 0, theme::chrome());
                let tabs = RightTab::ALL.map(|tab| (tab, tab.icon(), tab.label(), if tab.label() == "Changes" { count } else { 0 }));
                pane_tabs(ui, bar, &tabs, RightTab::ALL[open], &format!("tabs{i}"));
            }
        });
        scene.textures_delta.clear();
        scene.shapes.iter().for_each(|clipped| svg(&clipped.shape, &mut page));
        let page = format!("<svg xmlns='http://www.w3.org/2000/svg' width='730' height='200'><rect width='730' height='200' fill='{}'/>{page}</svg>", hex(theme::bg()));
        fs::write(folder.join(format!("{name}.svg")), page).unwrap();
    }
}

fn png(image: &ColorImage) -> String {
    let [w, h] = image.size();
    let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let picture = image::RgbaImage::from_raw(w as u32, h as u32, bytes).unwrap();
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    voice::b64_encode(&out.into_inner())
}

/// An app without an account or other agents. Its data goes to the output folder, because the app
/// saves settings and opens its door for phones as soon as it runs.
fn preview_app(ctx: &Context) -> App {
    let data = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap()).join("data");
    fs::create_dir_all(&data).unwrap();
    // SAFETY: a preview is run alone, before the app starts any thread.
    unsafe { std::env::set_var(if cfg!(windows) { "LOCALAPPDATA" } else { "XDG_DATA_HOME" }, &data) };
    assert!(platform::app_dir().starts_with(&data));
    let mut app = workspace(ctx, native::Host::detached());
    app.auth = agent::Auth::Offline;
    app.desktop.acp_agents.clear();
    app
}

#[test]
#[ignore = "uses the isolated preview workspace"]
fn quiet_sessions_wait_for_permission_and_keep_polling() {
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    app.prefs.desktop.flash_window = true;
    app.prefs.desktop.system_alerts = false;
    app.prefs.desktop.show_permissions = true;
    app.prefs.desktop.show_finished = true;
    app.desktop.focus.quiet = true;
    ctx.input_mut(|i| i.focused = false);
    let (transport, incoming, outgoing) = agent::Transport::simulated();
    app.chat = Chat::draft("Quiet session".into());
    app.chat.id = Some("quiet".into());
    app.chat.connected = true;
    app.chatting = true;
    app.transport = Some(transport);
    app.view = View::Editor;
    let request = app.chat.prompt("check changes".into(), &[]);
    incoming.send(Ok(serde_json::json!({
        "id":"approval", "method":"session/request_permission", "params":{}
    }))).unwrap();
    app.poll_tabs();
    assert_eq!(app.chat.permissions.len(), 1);
    assert!(outgoing.try_recv().is_err());
    assert!(app.view == View::Editor);
    assert!(!ctx.take_attention());
    assert!(!app.desktop.alerts[0].read);
    app.chat.answer(None);
    incoming.send(Ok(serde_json::json!({
        "id": request["id"], "result": {"stopReason":"end_turn"}
    }))).unwrap();
    app.poll_tabs();
    assert!(!app.chat.waiting);
    assert!(!ctx.take_attention());
    assert_eq!(app.desktop.alerts.len(), 2);
    assert!(app.desktop.alerts.iter().all(|a| !a.read));
}

/// Draws every Settings page into SVG files. Buttons and fields are drawn by the system, so they
/// are only outlined here.
#[test]
#[ignore = "writes preview images"]
fn settings_preview() {
    use account::SettingsTab as Tab;
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    let pages = [
        ("account", Tab::Account, 0), ("notifications", Tab::Notifications, 0), ("memory", Tab::Memory, 0),
        ("look_theme", Tab::Appearance, 0), ("look_text", Tab::Appearance, 1), ("look_background", Tab::Appearance, 2),
        ("look_otters", Tab::Appearance, 3), ("look_home", Tab::Appearance, 4), ("app_general", Tab::Desktop, 0),
        ("app_chat", Tab::Desktop, 1), ("app_agents", Tab::Desktop, 2), ("app_permissions", Tab::Desktop, 3),
        ("app_extensions", Tab::Desktop, 4), ("shortcuts", Tab::Shortcuts, 0), ("connections", Tab::Connections, 0),
        ("discord", Tab::Discord, 0), ("phone", Tab::Phone, 0), ("organization", Tab::Organization, 0),
        ("cloud", Tab::Directory, 0), ("automations", Tab::Automations, 0), ("bots", Tab::Bots, 0),
        ("harness_defaults", Tab::Harness, 0), ("harness_agent", Tab::Harness, 1), ("harness_model", Tab::Harness, 2),
        ("about", Tab::About, 0), ("analytics", Tab::Analytics, 0),
    ];
    app.prefs.aicore_only = std::env::var_os("GUEST").is_some();
    app.prefs.desktop.memory = true;
    app.prefs.desktop.presence.on = true;
    app.prefs.desktop.remote.on = true;
    app.prefs.desktop.translate_to = "Vietnamese".into();
    for (look, id, width) in [
        ("dark", theme::ThemeId::DesktopDark, 1160.), ("light", theme::ThemeId::DesktopLight, 1160.),
        ("narrow", theme::ThemeId::DesktopDark, 560.),
    ] {
        app.prefs.theme = id;
        theme::set(id);
        let area = rect(Pos2::ZERO, width, 1000.);
        for (name, tab, part) in pages {
            app.settings_tab = tab;
            ctx.data_mut(|data| data.insert_temp(Id::unique(("settings_part", tab)), part as usize));
            let slow = if look == "dark" { 40 } else { 0 };
            let page = capture(&ctx, &mut app, &mut textures, area, slow, &[], |app, ui| app.settings_screen(ui, area));
            fs::write(folder.join(format!("set_{look}_{name}.svg")), page).unwrap();
        }
    }
}

/// Runs a few frames, with clicks at the end, and turns the last one into an SVG picture.
fn capture(
    ctx: &Context,
    app: &mut App,
    textures: &mut std::collections::HashMap<TextureId, String>,
    area: Rect,
    slow: u64,
    clicks: &[Pos2],
    draw: impl Fn(&mut App, &mut Ui),
) -> String {
    capture_paced(ctx, app, textures, area, slow, clicks, 1., draw)
}

/// Like `capture`, with so many seconds between frames. Few of them show a motion halfway.
#[allow(clippy::too_many_arguments)]
fn capture_paced(
    ctx: &Context,
    app: &mut App,
    textures: &mut std::collections::HashMap<TextureId, String>,
    area: Rect,
    slow: u64,
    clicks: &[Pos2],
    pace: f64,
    draw: impl Fn(&mut App, &mut Ui),
) -> String {
    let from = ctx.input(|input| input.time);
    let mut last = None;
    for step in 0..14 + clicks.len() * 4 {
        app.poll_background();
        let mut events = Vec::new();
        // A click takes a few frames: over it, down, up.
        if let Some((pos, phase)) = step.checked_sub(10).and_then(|at| Some((*clicks.get(at / 4)?, at % 4))) {
            events.push(match phase {
                1 | 2 => Event::PointerButton { pos, button: PointerButton::Primary, pressed: phase == 1, modifiers: Modifiers::NONE },
                _ => Event::PointerMoved(pos),
            });
        }
        let input = RawInput {
            events, time: Some(from + (step + 1) as f64 * pace), screen_rect: Some(area), ..Default::default() };
        let mut scene = ctx.run_ui(input, |ui| draw(app, ui));
        for (id, delta) in std::mem::take(&mut scene.textures_delta.set) {
            for delta in delta.iter().filter(|delta| delta.pos.is_none()) {
                let epaint::ImageData::Color(image) = &delta.image;
                textures.insert(id, png(image));
            }
        }
        scene.textures_delta.clear();
        last = Some(scene);
        std::thread::sleep(std::time::Duration::from_millis(slow));
    }
    let scene = last.unwrap();
    let mut art = String::new();
    for clipped in scene.shapes.iter().chain(&scene.overlays) {
        let c = clipped.clip_rect.intersect(area);
        art += &format!("<svg x='{0}' y='{1}' width='{2}' height='{3}' viewBox='{0} {1} {2} {3}'>", c.left(), c.top(), c.width().max(0.), c.height().max(0.));
        paint_with(&clipped.shape, textures, &mut art);
        art += "</svg>";
    }
    for control in &scene.controls {
        let (r, text) = match &control.kind {
            crate::ui::Kind::Button => (control.rect, control.info.label.clone()),
            crate::ui::Kind::Field { value, hint, .. } => (control.rect, if value.is_empty() { hint.clone() } else { value.clone() }),
            _ => continue,
        };
        let text: String = text.chars().take(60).collect::<String>().replace('&', "&amp;").replace('<', "&lt;");
        let field = matches!(control.kind, crate::ui::Kind::Field { .. });
        let (x, anchor) = if field { (r.left() + 10., "start") } else { (r.center().x, "middle") };
        if control.clip.is_positive() {
            art += &format!("<rect x='{}' y='{}' width='{}' height='{}' rx='7' fill='{}' stroke='{}'/><text x='{x}' y='{}' text-anchor='{anchor}' style='font-size:12.5px;font-family:Geist,sans-serif' fill='{}'>{text}</text>",
                r.left(), r.top(), r.width(), r.height(), hex(theme::tint(10)), hex(theme::border()), r.top().max(r.center().y - 40.) + 4.5 + (r.height() * 0.5).min(40.), hex(theme::fg()));
        }
    }
    format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='{0}' height='{1}'><rect width='{0}' height='{1}' fill='{2}'/>{art}</svg>", area.width(), area.height(), hex(theme::bg()))
}

#[test]
#[ignore = "writes preview images"]
fn new_year_preview() {
    use chrono::{Datelike, Local, TimeZone};
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    let area = rect(Pos2::ZERO, 860., 540.);
    theme::set(theme::ThemeId::NewYear);
    let year = Local::now().year() + 1;
    let target = Local.with_ymd_and_hms(year, 1, 1, 0, 0, 0).earliest().unwrap();
    let image = crate::new_year::scene(crate::new_year::size(area, 1.), true);
    let city = ctx.load_texture("harbor", image, TextureOptions::NEAREST);
    for (i, time) in [0., 1.4, 2.6, 4.5].into_iter().enumerate() {
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |_, ui| {
            ui.painter().image(city.id(), area, rect(Pos2::ZERO, 1., 1.), Color32::WHITE);
            crate::new_year::fireworks(ui.painter(), area, area, time, true);
            crate::new_year::clock_at(ui, pos2(430., 90.), target + chrono::Duration::seconds(i as i64 - 2));
        });
        fs::write(folder.join(format!("midnight_{i}.svg")), page).unwrap();
    }
}

#[test]
#[ignore = "writes preview images"]
fn workspace_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    app.prefs.aicore_only = false;
    app.prefs.selected_acp_agent.clear();
    app.desktop.team_lists = [false; 2];
    let mut textures = std::collections::HashMap::new();
    app.folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    app.catalog.models = agent::parse_models_list(MODELS);
    app.prefs.leaders.clear();
    for (name, model, outfit) in [("Holo", "swe-2-1-medium", 4), ("Himmel", "gpt-6-3-astra-high", 19)] {
        app.prefs.leaders.push(sessions::leaders::Leader {
            name: name.into(), id: name.into(), model: model.into(), outfit, ..Default::default()
        });
    }
    for (name, width, height, side, palette) in [
        ("wide", 1460., 900., 264., theme::ThemeId::Ember),
        ("collapsed", 1460., 900., 52., theme::ThemeId::Ember),
        ("resized", 1460., 900., 52., theme::ThemeId::Ember),
        ("light", 1080., 720., 264., theme::ThemeId::DesktopLight),
        ("small", 490., 690., 52., theme::ThemeId::DesktopDark),
        ("new_year", 1460., 900., 264., theme::ThemeId::NewYear),
        ("dawn", 1080., 720., 52., theme::ThemeId::NewYearDawn),
        ("new_year_small", 520., 720., 52., theme::ThemeId::NewYear),
        ("new_year_tiny", 392., 560., 52., theme::ThemeId::NewYear),
    ] {
        theme::set(palette);
        app.view = View::Sessions;
        let area = rect(Pos2::ZERO, width, height);
        let content = Rect::from_min_max(pos2(side, TOP_BAR), area.max);
        app.art.canvas = Rect::from_min_max(pos2(0., TOP_BAR), area.max);
        app.prefs.desktop.team_width = (name == "resized").then_some(470.);
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| {
            app.title_bar(ui, area, true, side);
            app.unified_sidebar(ui, rect(pos2(0., TOP_BAR), side, height - TOP_BAR), if side > 52. { 1. } else { 0. });
            app.home(ui, content);
        });
        fs::write(folder.join(format!("home_{name}.svg")), page).unwrap();
    }
    let area = rect(Pos2::ZERO, 1460., 900.);
    let content = Rect::from_min_max(pos2(52., TOP_BAR), area.max);
    theme::set(theme::ThemeId::Ember);
    app.prefs.groups = (1..=24).map(|i| sessions::groups::Group {
        id: format!("preview-{i}"), name: format!("Project team {i}"),
        members: vec!["Holo".into(), "Himmel".into()], ..Default::default()
    }).collect();
    app.hub.sessions = (1..=24).map(|i| agent::hub::RemoteSession {
        id: format!("preview-{i}"), title: format!("Review changes {i}"), cwd: app.folder.clone(),
        created_at: String::new(), updated_at: "2026-12-28T12:00:00Z".into(), is_locked: false,
    }).collect();
    let y = TOP_BAR + 14. + 49. + 104. + 26.;
    for (name, clicks, expected) in [
        ("sessions", vec![pos2(1300., y + 44.)], [false, true]),
        ("both", vec![pos2(1300., y)], [true, true]),
        ("groups", vec![pos2(1300., y + 44. + (content.height() - 28. - 245.) / 2.)], [true, false]),
    ] {
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &clicks, |app, ui| app.home(ui, content));
        fs::write(folder.join(format!("dock_{name}.svg")), page).unwrap();
        assert_eq!(app.desktop.team_lists, expected);
    }
    app.prefs.groups.truncate(1);
    let dock = |app: &mut App, ui: &mut Ui| app.home(ui, content);
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], dock);
    fs::write(folder.join("dock_single.svg"), page).unwrap();
    capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(1300., y + 44. + 38.)], dock);
    assert_eq!(app.desktop.team_lists, [true, true]);
    capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(1424., y)], dock);
    assert!(app.desktop.groups.form.is_some());
    app.desktop.groups.form = None;
    app.prefs.groups.clear();
    app.hub.sessions.clear();
    let area = rect(Pos2::ZERO, 1160., 760.);
    theme::set(theme::ThemeId::Ember);
    for (name, view) in [("welcome", View::Sessions), ("settings", View::Settings), ("board", View::Board)] {
        app.view = view;
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| match view {
            View::Settings => app.settings_screen(ui, area),
            View::Board => app.session_board(ui, area),
            _ => app.login_screen(ui, area),
        });
        fs::write(folder.join(format!("{name}.svg")), page).unwrap();
    }
}

#[test]
#[ignore = "writes preview images"]
fn model_browser_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    let catalog = agent::parse_models_list(MODELS);
    let models: Vec<_> = catalog.iter().map(|m| agent::ConfigChoice {
        value: m.id.clone(), name: m.name.clone(), description: String::new(), icon: String::new(),
    }).collect();
    for (name, width, palette) in [("picker", 1160., theme::ThemeId::Ember), ("picker_small", 480., theme::ThemeId::DesktopLight)] {
        theme::set(palette);
        let area = rect(Pos2::ZERO, width, 760.);
        let draw = |app: &mut App, ui: &mut Ui| {
            ui.painter().rect_filled(area, 0, theme::bg());
            let id = "gpt-6-3-astra-medium";
            let anchor = model_picker::button(ui, rect(pos2(110., 680.), 214., 34.), name, id, "GPT-6.3 Astra Medium");
            model_picker::show_menu(&anchor, &mut app.model_picker_state, &models, None, &catalog,
                &["Claude Opus 5.6".into()], &[], id, id, &[], "", &[], "", false, "Devin Local", false);
        };
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(200., 692.)], draw);
        fs::write(folder.join(format!("{name}.svg")), page).unwrap();
        assert!(app.model_picker_state.inspected.is_some());
        if width > 768. {
            let filtered = capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(249., 263.)], draw);
            fs::write(folder.join("picker_filter.svg"), filtered).unwrap();
            assert!(app.model_picker_state.inspected.as_deref().is_some_and(|v| v.starts_with("claude")));
        }
        capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(24., 740.)], draw);
    }
    if let Ok(raw) = fs::read_to_string(folder.join("catalog.txt")) {
        let catalog = agent::parse_models_list(&raw);
        assert!(!catalog.is_empty());
        for entry in &catalog {
            assert_ne!(model_picker::provider_name(entry), "Other", "Missing logo: {}", entry.id);
        }
        let models: Vec<_> = catalog.iter().map(|m| agent::ConfigChoice {
            value: m.id.clone(), name: m.name.clone(), description: String::new(), icon: String::new(),
        }).collect();
        app.model_picker_state = Default::default();
        theme::set(theme::ThemeId::Ember);
        let page = capture(&ctx, &mut app, &mut textures, rect(Pos2::ZERO, 980., 710.), 0, &[pos2(190., 650.)], |app, ui| {
            ui.painter().rect_filled(ui.max_rect(), 0, theme::bg());
            let id = "glm-5-3-max";
            let anchor = model_picker::button(ui, rect(pos2(130., 633.), 186., 34.), "catalog", id, "GLM-5.3 Max");
            model_picker::show_menu(&anchor, &mut app.model_picker_state, &models, None, &catalog, &[], &[], id, id, &[], "", &[], "", false, "Devin Local", false);
        });
        fs::write(folder.join("picker_catalog.svg"), page).unwrap();
    }
}

#[test]
#[ignore = "isolated workspace with simulated ACP login"]
fn chatgpt_workspace_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    app.prefs.choose_workspace = true;
    app.prefs.selected_acp_agent = "other".into();
    app.desktop.acp_agents = vec![agent::AcpAgent {
        id: "codex-acp".into(), name: "Codex".into(), available: true, enabled: true,
        cmd: "python".into(), args: vec!["-u".into(), "-c".into(), r#"import json,sys
for line in sys.stdin:
    msg=json.loads(line)
    if msg["method"]=="initialize":
        result={"authMethods":[{"id":"chatgpt"}]}
    elif msg["method"]=="authenticate" and msg["params"]["methodId"]=="chatgpt":
        result={}
    else:
        raise RuntimeError("Unexpected request")
    print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":result}))
"#.into()], env: vec![], version: String::new(), description: String::new(),
    }];
    app.start_with("codex-acp");
    app.cancel_provider_login();
    assert_eq!(app.prefs.selected_acp_agent, "other");
    assert!(app.choosing_workspace());
    app.start_with("codex-acp");
    for _ in 0..150 {
        app.poll_agents();
        if !app.choosing_workspace() { break; }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!app.choosing_workspace(), "{}", app.desktop.agent_store.login_error);
    assert_eq!(app.prefs.selected_acp_agent, "codex-acp");
    assert!(app.third_party_agent() && app.view == View::Sessions && !app.chatting);
    assert!(app.prefs.provider_bots.is_empty());
    let area = rect(Pos2::ZERO, 460., 610.);
    theme::set(theme::ThemeId::DesktopLight);
    app.bots_page.sidebar_open = true;
    let mut textures = std::collections::HashMap::new();
    let wide = rect(Pos2::ZERO, 1240., 820.);
    let page = capture(&ctx, &mut app, &mut textures, wide, 0, &[], |app, ui| {
        app.unified_sidebar(ui, rect(wide.min, 260., wide.height()), 1.);
        app.home(ui, Rect::from_min_max(pos2(260., 0.), wide.max));
    });
    fs::write(folder.join("chatgpt_home.svg"), page).unwrap();
    if let Some(path) = std::env::var_os("REVIN_DEMO_PCM") {
        app.prefs.desktop.speech_fast = true;
        app.draft = "Release checklist:".into();
        app.preview_recording(fs::read(path).unwrap());
        for _ in 0..1200 {
            app.poll_dictation();
            if !app.desktop.dictation.active() { break; }
            assert!(app.notice.is_empty(), "{}", app.notice);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("Voice draft: {}", app.draft);
        assert!(app.draft.starts_with("Release checklist: "));
        assert!(app.draft.to_lowercase().contains("test"));
        assert!(!app.chatting && app.transport.is_none() && !app.auth.is_ready());
        let page = capture(&ctx, &mut app, &mut textures, wide, 0, &[], |app, ui| {
            app.unified_sidebar(ui, rect(wide.min, 260., wide.height()), 1.);
            app.home(ui, Rect::from_min_max(pos2(260., 0.), wide.max));
        });
        fs::write(folder.join("chatgpt_voice.svg"), page).unwrap();
        theme::set(theme::ThemeId::DesktopDark);
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.home(ui, area));
        fs::write(folder.join("chatgpt_voice_compact.svg"), page).unwrap();
        theme::set(theme::ThemeId::DesktopLight);
    }
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(380., 21.)], |app, ui| app.bots_screen(ui, area));
    fs::write(folder.join("provider_compact.svg"), page).unwrap();
    app.desktop.acp_agents.clear();
    app.draft = "Do not send".into();
    app.pick_guest_agent();
    app.start_session("Unavailable".into(), None);
    assert!(!app.chatting && app.notice.contains("unavailable"));
    assert_eq!(app.draft, "Do not send");
}

#[test]
#[ignore = "writes preview images"]
fn provider_bot_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    theme::set(theme::ThemeId::Ember);
    let area = rect(Pos2::ZERO, 1020., 710.);
    app.desktop.acp_agents = [("codex-acp", "Codex"), ("claude-acp", "Claude Agent"), ("gemini", "Gemini CLI")].into_iter().map(|(id, name)| agent::AcpAgent {
        id: id.into(), name: name.into(), available: true, enabled: true, cmd: "preview-not-installed".into(),
        env: vec![], args: vec![], version: String::new(), description: String::new(),
    }).collect();
    app.bots_page.sidebar_open = true;
    app.view = View::Bots;
    app.prefs.selected_acp_agent = "codex-acp".into();
    app.set_send_target(crate::model_picker::SendTarget::Local);
    let draw = |app: &mut App, ui: &mut Ui| {
        app.bots_screen(ui, area);
        app.provider_bot_dialog(ui.ctx());
    };
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], draw);
    fs::write(folder.join("provider_bots.svg"), page).unwrap();
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(176., 21.)], draw);
    fs::write(folder.join("provider_menu.svg"), page).unwrap();
    capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(440., 66.)], draw);
    app.chat = agent::Chat::new(agent::Backend::Local, Some("original".into()), "Original".into());
    app.chatting = true;
    app.folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let original = app.chat.tab_id;
    app.draft = "Review the new model picker and check the empty state.".into();
    app.begin_bot_handoff();
    let dialog = |app: &mut App, ui: &mut Ui| {
        ui.painter().rect_filled(area, 0, theme::bg());
        app.provider_bot_dialog(ui.ctx());
    };
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], dialog);
    fs::write(folder.join("provider_handoff.svg"), page).unwrap();
    let first = pos2(418., 221.);
    let accept = pos2(670., 590.);
    capture(&ctx, &mut app, &mut textures, area, 0, &[first, accept], dialog);
    assert_eq!(app.chat.tab_id, original);
    assert!(app.background.is_empty());
    assert!(app.draft.starts_with("Review the new"));
    let bot = &mut app.desktop.acp_agents[0];
    bot.cmd = "python".into();
    bot.args = vec!["-u".into(), "-c".into(), r#"import sys,json
for line in sys.stdin:
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        result = {"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}
    elif msg.get("method") == "session/new":
        result = {"sessionId":"preview-child"}
    elif msg.get("method") == "session/prompt":
        raise RuntimeError("A draft must not auto-send")
    else:
        continue
    print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":result}))
"#.into()];
    app.begin_bot_handoff();
    capture(&ctx, &mut app, &mut textures, area, 6, &[first, accept], dialog);
    assert_eq!(app.chat.parent, Some(original));
    assert!(app.chat.is_third_party());
    for _ in 0..100 {
        app.poll_background();
        if app.chat.connected { break; }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.chat.id.as_deref(), Some("preview-child"));
    assert!(app.chat.pending.is_empty() && app.draft.starts_with("Review the new"));
    app.chat.items.push(agent::ChatItem::Assistant("Checked.".into()));
    app.return_to_parent(true);
    assert_eq!(app.chat.tab_id, original);
    assert!(app.draft.starts_with("Review the new"));
    assert_eq!(app.attachments.last().unwrap().0, "child-reply.md");
    app.edit_provider_bot(None);
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], dialog);
    fs::write(folder.join("provider_create.svg"), page).unwrap();
}

#[test]
#[ignore = "writes preview images"]
fn routing_sheet_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    theme::set(theme::ThemeId::DesktopDark);
    app.desktop.acp_agents = [("codex-acp", "Codex"), ("claude", "Claude Code"), ("gemini", "Gemini CLI")]
        .into_iter().map(|(id, name)| agent::AcpAgent {
            id: id.into(), name: name.into(), cmd: "preview-only".into(), args: vec![], env: vec![],
            description: String::new(), version: String::new(), available: true, enabled: true,
        }).collect();
    let lead = sessions::leaders::Leader {
        name: "Himmel".into(), id: "sheet_leader".into(), source: "codex-acp".into(),
        external_only: true, helpers: vec!["claude".into(), "gemini".into()], parallel: 2,
        office: folder.join("sheet-preview"), ..Default::default()
    };
    app.prefs.leaders = vec![lead.clone()];
    assert_eq!(app.source_agent(&lead.source).unwrap().name, "Codex");
    assert!(app.source_agent("removed").is_err());
    app.desktop.desks.form = Some(lead);
    app.desktop.desks.form_tab = leader_form::LeaderTab::Models;
    let area = rect(Pos2::ZERO, 1160., 790.);
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.leader_form(ui, area));
    fs::write(folder.join("sources.svg"), page).unwrap();
    app.settings_tab = account::SettingsTab::Harness;
    settings_ui::open_part(&ctx, app.settings_tab, "Task sheet");
    app.prefs.desktop.task_rows = crate::harness_sheet::parse_rows(
        "Check parser tests\tHimmel\t25000\t2.5\nReview diff\tHimmel\t2000\t10\nWrite release notes", &app.prefs.leaders, 3,
    ).unwrap();
    for (name, width) in [("sheet", 1260.), ("sheet_small", 620.)] {
        let area = rect(Pos2::ZERO, width, 760.);
        let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.settings_screen(ui, area));
        fs::write(folder.join(format!("{name}.svg")), page).unwrap();
    }
    let area = rect(Pos2::ZERO, 1260., 760.);
    let draw = |app: &mut App, ui: &mut Ui| app.settings_screen(ui, area);
    let original = app.prefs.desktop.task_rows.clone();
    capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(908., 274.)], draw);
    assert_eq!(app.prefs.desktop.task_rows[0], original[2]);
    capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(908., 274.)], draw);
    assert_eq!(app.prefs.desktop.task_rows[0], original[0]);
    let tmp = tempfile::tempdir().unwrap();
    for dir in ["work", "status"] { fs::create_dir(tmp.path().join(dir)).unwrap(); }
    for (id, title, state, model) in [
        ("a", "Review parser changes", "review", "Claude Code"),
        ("b", "Add integration tests", "waiting", "Gemini CLI"),
        ("c", "Update documentation", "working", "Codex"),
    ] {
        fs::write(tmp.path().join(format!("work/{id}.json")), serde_json::json!({"id": id, "title":title}).to_string()).unwrap();
        fs::write(tmp.path().join(format!("status/{id}.json")), serde_json::json!({
            "id":id, "state":state, "model":model, "report":"Parser updated. All 16 parser tests passed.",
            "note":"Tracked diff clean. Review changes and tests."
        }).to_string()).unwrap();
    }
    app.desktop.desks.preview_crew("sheet_leader", tmp.path());
    app.open_live_job("sheet_leader".into(), "a".into());
    let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], draw);
    fs::write(folder.join("live_jobs.svg"), page).unwrap();
}

/// Draws what someone without a Devin account sees, and the requests of a session.
#[test]
#[ignore = "writes preview images"]
fn guest_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    theme::set(theme::ThemeId::DesktopDark);
    let area = rect(Pos2::ZERO, 1160., 800.);
    let main = Rect::from_min_max(pos2(264., 0.), area.max);
    let mut save = |name: &str, page: String| fs::write(folder.join(format!("guest_{name}.svg")), page).unwrap();
    save("welcome", capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.login_screen(ui, area)));
    let small = rect(Pos2::ZERO, 460., 560.);
    theme::set(theme::ThemeId::DesktopLight);
    save("compact", capture(&ctx, &mut app, &mut textures, small, 0, &[], |app, ui| app.login_screen(ui, small)));
    theme::set(theme::ThemeId::DesktopDark);
    app.continue_as_guest();
    app.auth = agent::Auth::Offline;
    app.pick_guest_agent();
    assert!(app.guest() && app.aicore_mode && !app.cloud_mode);
    app.open_tools(tools_view::ToolsTab::Plugins);
    assert!(app.view == View::Settings && app.settings_tab == account::SettingsTab::Connections);
    app.open_editor_mode(ide::IdeEngine::RsCode);
    assert!(app.ide.engine == ide::IdeEngine::BuiltIn);
    app.goto_view(View::Sessions);
    let home = |app: &mut App, ui: &mut Ui| {
        app.unified_sidebar(ui, rect(area.min, 264., area.height()), 1.);
        app.home(ui, main);
    };
    save("home", capture(&ctx, &mut app, &mut textures, area, 40, &[], home));
    save("more", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(60., 88. + 34. * 6.)], home));
    save("profile", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(60., 776.)], home));
    app.settings_tab = account::SettingsTab::Analytics;
    save("usage", capture(&ctx, &mut app, &mut textures, area, 1500, &[], |app, ui| app.settings_screen(ui, area)));

    app.chat = sample_turn(3, false);
    app.chat.title = "Provision service".into();
    app.chat.items.push(ChatItem::User("look at this
[Attached: Pasted image, notes.pdf]".into()));
    app.chat.items.push(ChatItem::Assistant(
        "Opened https://github.com/HaydernCenterpoint/Revin/pull/16 and https://gitlab.com/acme/imu/-/merge_requests/89.".into(),
    ));
    app.chat.items.push(ChatItem::User("
[Attached: notes.pdf]".into()));
    app.chatting = true;
    save("chat", capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.conversation(ui, area)));
    let at: f32 = std::env::var("LINKS_X").ok().and_then(|x| x.parse().ok()).unwrap_or(960.);
    save("links", capture(&ctx, &mut app, &mut textures, area, 300, &[pos2(at, 20.)], |app, ui| app.conversation(ui, area)));
}

/// Two leaders on free models share a small task in a group chat, without a window.
#[test]
#[ignore = "runs Devin with the account of this computer"]
fn live_group() {
    use sessions::groups::{Group, dir};
    use std::time::{Duration, Instant};
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    app.auth = agent::Auth::check(ctx.clone(), false);
    for (id, name, persona) in [("t1", "Ada", "Calm and exact"), ("t2", "Bao", "A cheerful pirate")] {
        let office = sessions::leaders::desk(id).join(name);
        app.prefs.leaders.push(sessions::leaders::Leader { id: id.into(), name: name.into(), persona: persona.into(), office, ..Default::default() });
    }
    let wait = |app: &mut App, limit: u64, done: &dyn Fn(&App) -> bool| {
        let start = Instant::now();
        while !done(app) && start.elapsed() < Duration::from_secs(limit) {
            app.poll_background();
            app.catalog.poll(&mut app.chat.config.model);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    wait(&mut app, 60, &|app| app.auth.is_ready() && !app.catalog.models.is_empty());
    assert!(app.auth.is_ready() && !app.catalog.models.is_empty(), "not signed in, or no models");
    let id = app.save_group(Group { name: "Revin test".into(), members: vec!["t1".into(), "t2".into()], limit: 8, ..Default::default() }).unwrap();
    app.open_group(&id);
    let ask = "Share this between you two. Ada writes one short slogan for a tea shop into slogan.txt in the shared folder. Then Bao reads that file and posts how many words it has. Then stop.";
    app.desktop.groups.rooms.get_mut(&id).unwrap().draft = ask.into();
    app.say_in_group(&id);
    let start = Instant::now();
    wait(&mut app, 20, &|app| app.desktop.groups.rooms[&id].busy());
    // Quiet for a moment, because a tag wakes the next one.
    let mut quiet = 0;
    while quiet < 4 && start.elapsed() < Duration::from_secs(400) {
        wait(&mut app, 400, &|app| !app.desktop.groups.rooms[&id].busy());
        wait(&mut app, 1, &|_| false);
        quiet = if app.desktop.groups.rooms[&id].busy() { 0 } else { quiet + 1 };
    }
    let room = &app.desktop.groups.rooms[&id];
    println!("--- after {} s, paused {}", start.elapsed().as_secs(), room.paused);
    room.messages.iter().for_each(|message| println!("[{}] {}", message.from, message.text));
    println!("slogan: {:?}", fs::read_to_string(dir(&id).join("room").join("slogan.txt")));
    println!("seats: {}", fs::read_to_string(dir(&id).join("seats.json")).unwrap_or_default());
    app.end_turns(&id);
    assert!(room_has(&app, &id, "t1") && room_has(&app, &id, "t2"));
}

fn room_has(app: &App, id: &str, from: &str) -> bool {
    app.desktop.groups.rooms[id].messages.iter().any(|message| message.from == from)
}

const MODELS: &str = "Available models

SWE-2.1 (swe-2.1)
  swe-2-1-medium  SWE-2.1 Medium  [262K context, Free]
  swe-2-1-high    SWE-2.1 High    [262K context, Free]
SWE-2.2 (swe-2.2)
  swe-2-2-high  SWE-2.2 High  [262K context, Free]
GPT-6.3 Astra (gpt-6.3-astra)
  gpt-6-3-astra-medium  GPT-6.3 Astra Medium  [1M context, $8 / 1M Input · $0.8 / 1M Cached input · $40 / 1M Output]
  gpt-6-3-astra-high    GPT-6.3 Astra High    [1M context, $8 / 1M Input · $0.8 / 1M Cached input · $40 / 1M Output]
Claude Opus 5.6 (claude-opus-5.6)
  claude-opus-5-6-low     Claude Opus 5.6 Low     [1M context, $4 / 1M Input · $20 / 1M Output]
  claude-opus-5-6-medium  Claude Opus 5.6 Medium  [1M context, $4 / 1M Input · $20 / 1M Output]
  claude-opus-5-6-high    Claude Opus 5.6 High    [1M context, $4 / 1M Input · $20 / 1M Output]
Claude Sonnet 5 (claude-sonnet-5)
  claude-sonnet-5-high  Claude Sonnet 5 High  [1M context, $2 / 1M Input · $10 / 1M Output]
DeepSeek V4.1 Flash (deepseek-v4.1-flash)
  deepseek-v4-1-flash-high  DeepSeek V4.1 Flash High  [1M context, $0.3 / 1M Input · $1.2 / 1M Output]
";

/// Draws the chat of a leader while it greets, thinks, talks and works, and the page of leaders.
#[test]
#[ignore = "writes preview images"]
fn leader_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    theme::set(theme::ThemeId::DesktopDark);
    app.prefs.desktop.look.mascots.on = false;
    let area = rect(Pos2::ZERO, 1260., 700.);
    let main = Rect::from_min_max(pos2(264., 0.), area.max);
    app.prefs.leaders.clear();
    for (id, name, outfit, color) in [("p1", "Himmel", 19, 5), ("p2", "Ada", 13, 1), ("p3", "Bao", 10, 0)] {
        let office = sessions::leaders::desk(id).join(name);
        app.prefs.leaders.push(sessions::leaders::Leader { id: id.into(), name: name.into(), outfit, color, office, ..Default::default() });
    }
    app.folder = app.prefs.leaders[0].office.clone();
    app.chat = Chat::new(agent::Backend::Local, None, "Himmel".into());
    (app.chat.connected, app.chat.waiting) = (true, false);
    app.chatting = true;
    app.view = View::Sessions;
    // The page only needs to see that the program is there.
    let program = platform::app_dir().join("memory").join(if cfg!(windows) { "agent-memory.exe" } else { "agent-memory" });
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    if !program.exists() {
        fs::File::create_new(program).unwrap();
    }
    let screen = |app: &mut App, ui: &mut Ui| {
        app.unified_sidebar(ui, rect(area.min, 264., area.height()), 1.);
        app.conversation(ui, main);
    };
    let save = |name: &str, page: String| fs::write(folder.join(format!("leader_{name}.svg")), page).unwrap();
    save("greets", capture(&ctx, &mut app, &mut textures, area, 0, &[], screen));
    app.chat.items.push(ChatItem::User("Make a landing page for my shop.".into()));
    app.chat.waiting = true;
    save("thinks", capture(&ctx, &mut app, &mut textures, area, 0, &[], screen));
    app.chat.items.push(ChatItem::Assistant("On it! I will split this into two pieces of work. ".repeat(14)));
    save("talks", capture(&ctx, &mut app, &mut textures, area, 0, &[], screen));
    app.view = View::Leaders;
    let page = |app: &mut App, ui: &mut Ui| app.leaders_screen(ui, area);
    save("page", capture(&ctx, &mut app, &mut textures, area, 0, &[], page));
    app.desktop.library.open(Some("captain-nemo".into()));
    save("library", capture(&ctx, &mut app, &mut textures, area, 0, &[], page));
    app.desktop.library = Default::default();
    app.new_leader();
    if let Some(form) = &mut app.desktop.desks.form {
        form.character = "the-quiet-mage".into();
        form.persona = characters::find("the-quiet-mage").unwrap().persona.clone();
    }
    save("form", capture(&ctx, &mut app, &mut textures, area, 0, &[], page));
    for (name, y, expected) in [
        ("team", 315., "Helper sources"),
        ("access", 357., "Project only"),
        ("rules", 399., "For its team"),
        ("connections", 441., "Create the leader first"),
        ("profile", 273., "Character"),
    ] {
        let svg = capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(250., y + 16.)], page);
        // The SVG painter writes one text element per glyph.
        let visible: String = svg.split("<text ").skip(1)
            .filter_map(|element| element.split_once('>')?.1.split_once("</text>").map(|(text, _)| text))
            .collect();
        save(name, svg);
        assert!(visible.contains(expected), "Missing {expected} on {name}");
        assert_eq!(app.desktop.desks.form.as_ref().unwrap().character, "the-quiet-mage");
    }
    let halfway = capture_paced(&ctx, &mut app, &mut textures, area, 0, &[pos2(250., 331.)], 0.03, page);
    save("halfway", halfway);
    save("back", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(250., 289.)], page));
    app.desktop.desks.form = None;
    app.catalog.models = agent::parse_models_list(MODELS);
    let leader = &mut app.prefs.leaders[0];
    (leader.model, leader.about) = ("claude-opus-5-6-high".into(), "Web shops and design".into());
    (leader.paid, leader.team) = (true, vec!["swe-2-2-high".into(), "swe-2-1-medium".into(), "gpt-6-3-astra-high".into()]);
    leader.discord = sessions::discord::Link { on: true, bot: "100000000000000009".into(), name: "Himmel".into(), people: vec![("1".into(), "Dat".into())], manage: true };
    app.edit_leader("p1");
    let tall = rect(Pos2::ZERO, 1260., 1150.);
    let page_tall = |app: &mut App, ui: &mut Ui| app.leaders_screen(ui, tall);
    app.desktop.desks.form_tab = leader_form::LeaderTab::Models;
    save("models", capture(&ctx, &mut app, &mut textures, tall, 0, &[], page_tall));
    save("model_menu", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(720., 136.)], page));
    save("model_selected", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(720., 320.)], page));
    assert_eq!(app.desktop.desks.form.as_ref().unwrap().model, "swe-2-1-medium");
    if let Ok(bytes) = fs::read(folder.join("portrait-input.png")) {
        let avatar = leaders_page::load_avatar(&ctx, &bytes).unwrap();
        app.desktop.desks.picture = Some((bytes, avatar));
        app.desktop.desks.form.as_mut().unwrap().picture = true;
        app.desktop.desks.form_tab = leader_form::LeaderTab::Profile;
        save("portrait", capture(&ctx, &mut app, &mut textures, area, 0, &[], page));
        save("portrait_zoom", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(522., 360.), pos2(704., 360.)], page));
        assert_eq!(app.desktop.desks.form.as_ref().unwrap().crop, [1, 0, -1]);
    }
    app.desktop.desks.form_tab = leader_form::LeaderTab::Connections;
    save("discord", capture(&ctx, &mut app, &mut textures, area, 0, &[], page));
    app.prefs.leaders[0].discord = Default::default();
    save("discord_new", capture(&ctx, &mut app, &mut textures, area, 0, &[], page));
    app.new_leader();
    let narrow = rect(Pos2::ZERO, 420., 700.);
    save("compact", capture(&ctx, &mut app, &mut textures, narrow, 0, &[], |app, ui| app.leaders_screen(ui, narrow)));
    save("roster", capture(&ctx, &mut app, &mut textures, narrow, 0, &[pos2(272., 39.)], |app, ui| app.leaders_screen(ui, narrow)));
    assert!(app.desktop.desks.form.is_none());
    assert_eq!(app.prefs.leaders.len(), 3);
    use sessions::groups::{Group, Message, NOTE, Room, USER};
    let group = Group { id: "g1".into(), name: "Shop team".into(), members: vec!["p1".into(), "p2".into(), "p3".into()], limit: 12, ..Default::default() };
    app.prefs.groups.push(group.clone());
    let now = chrono::Utc::now().timestamp();
    let said = |from: &str, text: &str, ago: i64| Message { from: from.into(), text: text.into(), at: now - ago, files: Vec::new() };
    let mut messages = vec![
        said(USER, "@all We need a landing page for the shop. Read the brief and share the work.", 900),
        said("p1", "I read the brief. I take the **page and the styles**. @Ada, can you write the texts? @Bao, please check the prices.", 860),
        said("p2", "Sure, I take the texts. Tone: warm and short.

- Headline
- Three reasons
- One button", 830),
        said("p2", "The texts are ready in `texts.md`. @Himmel, use the second headline.", 700),
        said("p3", "Two prices in the brief differ from the sheet. I fixed them in `prices.json`.", 690),
        said(NOTE, "The leaders wrote 12 messages without you, so they wait. Say something, or let them go on.", 600),
        said(USER, "Looks good, go on", 60),
    ];
    messages[0].files.push("C:/shop/brief.pdf".into());
    app.desktop.groups.rooms.insert("g1".into(), Room { messages, paused: true, draft: "Thanks @".into(), ..Default::default() });
    app.open_group("g1");
    save("group", capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| {
        app.unified_sidebar(ui, rect(area.min, 264., area.height()), 1.);
        app.groups_screen(ui, main);
    }));
    app.desktop.groups.form = Some(Group { members: vec!["p1".into(), "p3".into()], folders: vec!["C:/work/shop".into()], ..group });
    app.prefs.leaders[0].overpower = true;
    let long = rect(Pos2::ZERO, 996., 1120.);
    save("group_form", capture(&ctx, &mut app, &mut textures, long, 0, &[], |app, ui| app.groups_screen(ui, long)));
    app.prefs.leaders.truncate(1);
    app.new_group();
    save("group_new", capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| {
        app.unified_sidebar(ui, rect(area.min, 264., area.height()), 1.);
        app.groups_screen(ui, main);
    }));
    save("login", capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.login_screen(ui, area)));
}

fn paint_with(shape: &Shape, textures: &std::collections::HashMap<TextureId, String>, out: &mut String) {
    let picture = |id: &TextureId, r: Rect, out: &mut String| {
        if let Some(data) = textures.get(id) {
            *out += &format!("<image x='{}' y='{}' width='{}' height='{}' preserveAspectRatio='none' href='data:image/png;base64,{data}'/>", r.left(), r.top(), r.width(), r.height());
        }
    };
    match shape {
        Shape::Vec(all) => all.iter().for_each(|shape| paint_with(shape, textures, out)),
        Shape::Rect(r) if r.brush.is_some() => picture(&r.brush.as_ref().unwrap().fill_texture_id, r.rect, out),
        // A round picture that shows a part of its texture.
        Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() && mesh.vertices.len() > 40 => {
            let r = mesh.calc_bounds();
            let uv = Rect::from_points(&mesh.vertices.iter().map(|vertex| vertex.uv).collect::<Vec<_>>());
            let size = vec2(r.width() / uv.width(), r.height() / uv.height());
            let whole = Rect::from_min_size(r.min - vec2(uv.left() * size.x, uv.top() * size.y), size);
            let (c, id) = (r.center(), format!("round{}", out.len()));
            *out += &format!("<clipPath id='{id}'><circle cx='{}' cy='{}' r='{}'/></clipPath><g clip-path='url(#{id})' style='image-rendering:pixelated'>", c.x, c.y, r.width() / 2.);
            picture(&mesh.texture_id, whole, out);
            *out += "</g>";
        }
        Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() => picture(&mesh.texture_id, mesh.calc_bounds(), out),
        other => svg(other, out),
    }
}

/// A reply with everything a message can show.
const RICH: &str = r#"Đã xong. **Doanh thu quý 4** tăng đều, chi tiết bên dưới.

```chart
{"type":"bar","title":"Doanh thu theo tháng","unit":"tr","data":{"labels":["T9","T10","T11","T12"],"datasets":[{"label":"Bán lẻ","data":[42,58,73,96]},{"label":"Đại lý","data":[30,35,41,52]},{"type":"line","label":"Mục tiêu","data":[40,50,65,80]}]}}
```

## Phân bổ

- **Bán lẻ** tăng 32% so với tháng trước
- Đại lý vượt mục tiêu từ `T11`

| Kênh | T11 | T12 |
|---|--:|--:|
| Bán lẻ | 73 | 96 |
| Đại lý | 41 | 52 |

> Số liệu tháng 12 tính đến ngày 24.

```chart
{"type":"doughnut","title":"Token theo model","data":[{"label":"Opus","value":412000},{"label":"Sonnet","value":268000},{"label":"Haiku","value":90500}]}
```

```mermaid
graph LR
 A[Người dùng] --> B{Cần công cụ?}
 B -->|Có| C[Chạy lệnh]
 B -->|Không| D[Trả lời]
 C --> D
```

```rust
/// Đọc cấu hình.
fn load(path: &Path) -> io::Result<Config> {
    let text = fs::read_to_string(path)?; // có thể lỗi
    Ok(parse(&text, 42))
}
```

![Ảnh chụp](out/shot.png)

![Bản ghi màn hình](out/clip.mp4)

![Từ web](https://example.org/a.png)
"#;

/// Draws a finished reply, one that is being written, and a thought, into SVG files.
#[test]
#[ignore = "writes preview images"]
fn reply_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let project = PathBuf::from(std::env::var_os("CHAT_MEDIA").unwrap());
    for (name, id) in [("dark", theme::ThemeId::DesktopDark), ("light", theme::ThemeId::DesktopLight)] {
        let ctx = Context::default();
        let mut app = preview_app(&ctx);
        theme::set(id);
        app.folder = project.clone();
        app.chat = Chat::draft("Báo cáo".into());
        app.chatting = true;
        app.chat.items.push(ChatItem::User("Tổng hợp giúp tôi".into()));
        app.chat.items.push(ChatItem::Assistant(RICH.into()));
        let mut textures = std::collections::HashMap::new();
        let area = rect(Pos2::ZERO, 900., 2300.);
        let hover = [pos2(420., 260.)];
        let page = capture(&ctx, &mut app, &mut textures, area, 250, &hover, |app, ui| app.conversation(ui, area));
        fs::write(folder.join(format!("reply_{name}.svg")), page).unwrap();

        let thought = "**Đọc mã nguồn**\n\nXem `transcript` trước để biết chữ đi đường nào.\n\n**So sánh hai cách**\n\nCách một phân tích lại toàn bộ mỗi lần. Cách hai chỉ đọc khối cuối, nên rẻ hơn nhiều. Phần còn lại là làm sao để chữ hiện ra đều tay, không giật từng cụm khi mạng gửi về không đều, và không lộ các dấu **Markdown đang viết d";
        for (part, items) in [
            ("thought", vec![ChatItem::Thought { text: thought.into(), expanded: false }]),
            ("open", vec![ChatItem::Thought { text: thought.into(), expanded: true }]),
            ("writing", vec![ChatItem::Assistant(RICH[..RICH.find("có thể").unwrap()].split("```mermaid").next().unwrap().to_owned() + "Tiếp theo là **phần còn đang vi")]),
        ] {
            app.chat.items.truncate(1);
            app.chat.items.extend(items);
            app.chat.waiting = true;
            app.chat.connected = true;
            let area = rect(Pos2::ZERO, 900., 900.);
            let page = capture(&ctx, &mut app, &mut textures, area, 0, &[], |app, ui| app.conversation(ui, area));
            fs::write(folder.join(format!("{part}_{name}.svg")), page).unwrap();
        }
    }
}

/// Time for each frame while a long reply comes in. `cargo test --release stream_bench -- --ignored --nocapture`
#[test]
#[ignore = "measures time"]
fn stream_bench() {
    let mut body = String::new();
    for i in 0..60 {
        body += &format!("## Phần {i}\n\nMột đoạn văn với **chữ đậm**, `mã` và [liên kết](https://example.org/{i}) để đọc.\n\n- mục một\n- mục hai\n\n```rust\nfn step_{i}(x: u32) -> u32 {{\n    let y = x + {i}; // cộng\n    y * 2\n}}\n```\n\n| a | b |\n|---|---|\n| 1 | {i} |\n\n");
    }
    let ctx = Context::default();
    ctx.set_fonts(crate::font_definitions());
    let mut chat = sample_turn(3, true);
    chat.items.push(ChatItem::Assistant(String::new()));
    let (mut times, mut end) = (Vec::new(), 0);
    while end < body.len() {
        end = (end + 40).min(body.len());
        while !body.is_char_boundary(end) {
            end += 1;
        }
        let Some(ChatItem::Assistant(text)) = chat.items.last_mut() else { unreachable!() };
        *text = body[..end].to_owned();
        let started = std::time::Instant::now();
        draw(&ctx, &mut chat, 100. + times.len() as f64 * 0.016, 900.);
        times.push(started.elapsed().as_secs_f64() * 1000.);
    }
    let tail = &mut times[body.len() / 40 * 3 / 4..].to_vec();
    tail.sort_by(f64::total_cmp);
    println!("BENCH {} bytes, last quarter: median {:.2} ms, p95 {:.2} ms, worst {:.2} ms", body.len(), tail[tail.len() / 2], tail[tail.len() * 95 / 100], tail[tail.len() - 1]);
}

/// Draws the tray below the prompt with its two panels, for this repository.
#[test]
#[ignore = "writes preview images"]
fn work_preview() {
    let folder = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap());
    let ctx = Context::default();
    let mut app = preview_app(&ctx);
    let mut textures = std::collections::HashMap::new();
    theme::set(theme::ThemeId::DesktopDark);
    app.prefs.desktop.look.mascots.on = false;
    app.folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    app.chat = sample_turn(3, false);
    let (transport, _events, _sent) = crate::agent::Transport::simulated();
    app.transport = Some(transport);
    (app.chat.connected, app.chatting, app.view) = (true, true, View::Sessions);
    app.git.refresh(ctx.clone(), &app.folder.clone());
    while app.git.loading {
        app.git.poll();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for (name, width, clicks) in [("tray", 1000., vec![]), ("files", 1000., vec![pos2(760., 667.)]), ("tree", 1000., vec![pos2(325., 667.)]), ("narrow", 420., vec![])] {
        let area = rect(Pos2::ZERO, width, 700.);
        let page = capture(&ctx, &mut app, &mut textures, area, 40, &clicks, |app, ui| app.conversation(ui, area));
        fs::write(folder.join(format!("leader_{name}.svg")), page).unwrap();
    }
}
