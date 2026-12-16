# Devin Rust

Windows first milestone: double-click `build.cmd` or run `.\build.cmd` here.
It puts rustup first for this process only and uses the local Zig installation
for DLL import libraries if present. With a working MSVC linker and Windows SDK,
`cargo run --locked` also targets the same source.

Create an optimized build with `.\build.cmd build --release --locked`, then
run `.\install.cmd` to install Devin Rust for the current Windows user and add
it to the Start menu.

1. Click **Sign in with Devin**. Complete the CLI's browser login and wait
   for **Devin connected**. The app does not ask for passwords or store tokens.
2. Choose your project with **+** in the composer. **Open folder** also opens
   the editor; click Sessions to return. Only use projects you trust.
3. **Send** starts a real agent turn using your Devin account. Save or
   Ctrl+Enter on the dashboard stores a local prompt without sending it.
4. Review permission requests in the chat. Send or queue follow-ups with
   Ctrl+Enter. Stop requests cancellation. Session tabs can keep local, cloud,
   aicore, child, SSH and WSL conversations running in the background.
5. Select a saved conversation to reload it via Devin. Drafts have no agent
   session until sent. Session history lists work started from this app.

Open folder switches to the editor. Use the left pane to open or create text
files, Ctrl+S to save, Refresh after external changes and Terminal for a Windows
command prompt in the selected folder. Tabs keep their original absolute paths
when switching folders. Only UTF-8 text up to 2 MB is supported.

## Research and implementation plan

- [eframe App](https://docs.rs/eframe/0.38.1/eframe/trait.App.html) provides a native
  Rust UI loop. Use egui in `src/main.rs` rather than a webview so the window,
  input handling and drawing are Rust. `src/art.rs` generates a dithered horizon
  and a smooth texture for glass panels, not a screenshot overlay.
- [JSON](https://docs.rs/serde_json/latest/serde_json/) with
  [temporary file replacement](https://docs.rs/tempfile/latest/tempfile/struct.NamedTempFile.html#method.persist)
  in `src/store.rs` keeps prompts, folder paths, creation times and completion
  flags in `%LOCALAPPDATA%\DevinRust\sessions.json` (plaintext). Check round trips
  with `cargo test`. The example dashboard is separate from these records.
- `src/agent.rs` starts `%LOCALAPPDATA%\devin\cli\bin\devin.exe acp` over stdio.
  See [session setup](https://agentclientprotocol.com/protocol/session-setup),
  [streaming](https://agentclientprotocol.com/protocol/prompt-turn) and
  [permissions](https://agentclientprotocol.com/protocol/tool-calls).
  The agent runs under your CLI configuration and permissions. It can change
  files, execute commands, send project context to Devin and consume credits.
  The app stores the session ID with the initial prompt, not a second transcript.
- `src/editor.rs` uses [TextEdit](https://docs.rs/egui/0.38.1/egui/widgets/struct.TextEdit.html#method.code_editor)
  and checks for conflicting disk changes before writing. Run `.\build.cmd test`.
  The native dashboard also exposes Cloud sessions, billing, GitHub pull
  requests, bots, automations, browser previews, worktrees and remote workspaces.
