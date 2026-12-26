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
            *out += &format!("<circle cx='{x}' cy='{y}' r='{}' fill='{}'/>", c.radius, hex(c.fill));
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
                        FontFamily::Proportional => "Inter",
                        FontFamily::Name(name) if name.as_ref() != "code" => "Inter;font-weight:600",
                        _ => "IBM Plex Mono,Consolas",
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
        ("winter", theme::ThemeId::WinterNight),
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
            events, time: Some(step as f64), screen_rect: Some(area), ..Default::default() };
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
    for clipped in &scene.shapes {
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
            art += &format!("<rect x='{}' y='{}' width='{}' height='{}' rx='7' fill='{}' stroke='{}'/><text x='{x}' y='{}' text-anchor='{anchor}' style='font-size:12.5px;font-family:Inter' fill='{}'>{text}</text>",
                r.left(), r.top(), r.width(), r.height(), hex(theme::tint(10)), hex(theme::border()), r.top().max(r.center().y - 40.) + 4.5 + (r.height() * 0.5).min(40.), hex(theme::fg()));
        }
    }
    format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='{0}' height='{1}'><rect width='{0}' height='{1}' fill='{2}'/>{art}</svg>", area.width(), area.height(), hex(theme::bg()))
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
    save("more", capture(&ctx, &mut app, &mut textures, area, 0, &[pos2(60., 24. + 34. * 5.)], home));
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

fn paint_with(shape: &Shape, textures: &std::collections::HashMap<TextureId, String>, out: &mut String) {
    let picture = |id: &TextureId, r: Rect, out: &mut String| {
        if let Some(data) = textures.get(id) {
            *out += &format!("<image x='{}' y='{}' width='{}' height='{}' preserveAspectRatio='none' href='data:image/png;base64,{data}'/>", r.left(), r.top(), r.width(), r.height());
        }
    };
    match shape {
        Shape::Vec(all) => all.iter().for_each(|shape| paint_with(shape, textures, out)),
        Shape::Rect(r) if r.brush.is_some() => picture(&r.brush.as_ref().unwrap().fill_texture_id, r.rect, out),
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
