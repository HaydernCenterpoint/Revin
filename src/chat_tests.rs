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
