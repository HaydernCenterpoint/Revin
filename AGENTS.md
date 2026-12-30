# Working on Revin

- UI work: read `DESIGN.md` first. Reuse `src/action_rows.rs` for choices, `motion::menu` for popovers and `settings_ui::section` for grouped settings. Do not stack default buttons inside menus. Review rendered states, including the open menu, at wide and compact widths before declaring a UI complete.

- Test: `build.cmd test --bin revin --locked`. Release: `build.cmd build --release --locked`. The binary is `target/gnu/release/revin.exe`.
- The owner plays games on this PC. While a game or a full-screen app runs, open no windows, send no input and build at low priority. Check before every on-screen test.
- To see the chat without a window, run the ignored test `tool_preview` with `CHAT_OUT` set to a folder. It writes SVG files that headless Chrome can turn into pictures.
- `src/tonal_data.rs` is written by `python scripts/import_tonal.py <Tonal-24px-Collection.zip>`. Keep the layer order used by the animation renderer.
- Finished work goes to `main`.
