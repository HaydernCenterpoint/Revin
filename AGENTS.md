# Working on Revin

- Test: `build.cmd test --bin revin --locked`. Release: `build.cmd build --release --locked`. The binary is `target/gnu/release/revin.exe`.
- The owner plays games on this PC. While a game or a full-screen app runs, open no windows, send no input and build at low priority. Check before every on-screen test.
- To see the chat without a window, run the ignored test `tool_preview` with `CHAT_OUT` set to a folder. It writes SVG files that headless Chrome can turn into pictures.
- `src/toolicon_data.rs` is written by `scripts/generate_toolicons.py`.
- Finished work goes to `main`.
