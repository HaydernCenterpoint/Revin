# Devin Rust

Windows first milestone: double-click `build.cmd` or run `.\build.cmd` here.
It puts rustup first for this process only and uses the local Zig installation
for DLL import libraries if present. With a working MSVC linker and Windows SDK,
`cargo run --locked` also targets the same source.

Create an optimized build with `.\build.cmd build --release --locked`, then
run `.\install.cmd` to install Devin Rust for the current Windows user and add
it to the Start menu. If you have both builds, choose `install.cmd gnu` or
`install.cmd msvc`. For a packaged release, extract the full Windows ZIP
and run `install.cmd` in the extracted folder.

1. Click **Sign in with Devin**. Complete the CLI's browser login and wait
   for **Devin connected**. The app does not ask for passwords or store tokens.
2. Choose your project with **+** in the composer. **Open folder** also opens
   the editor; click Sessions to return. Only use projects you trust.
3. **Send** starts a real agent turn using your Devin account. Save or
   Ctrl+Enter on the dashboard stores a local prompt without sending it.
4. Review permission requests in the chat. Send or queue follow-ups with
   Ctrl+Enter. Stopping a turn, a failed turn or a disconnect pauses queued
   messages in that tab. **Send next** resumes the queue. New text and voice
   messages leave it paused. Session tabs can keep local, cloud,
   aicore, child, SSH and WSL conversations running in the background.
5. Select a saved conversation to reload it via Devin. Drafts have no agent
   session until sent. Session history lists work started from this app.

Open folder switches to the editor. Use the left pane to open or create text
files, Ctrl+S to save, Refresh after external changes and Terminal for a Windows
command prompt in the selected folder. Tabs keep their original absolute paths
when switching folders. Only UTF-8 text up to 2 MB is supported.

## macOS and Linux

The same app builds on macOS and Linux with `./build.sh` (`./build.sh build --release`,
`./build.sh test`). Linux needs `pkg-config libasound2-dev libssl-dev libgtk-3-dev
libxkbcommon-dev libwayland-dev`. GitHub Actions (`.github/workflows/build.yml`) builds and
tests all three systems on every push and uploads a Windows installer ZIP,
`devin-rust.exe`, `Devin Rust.app` (zipped,
ad-hoc signed, not notarized) and a Linux tarball as artifacts.

What differs per system lives in `src/platform.rs`:

- Devin's files are read from the per-user config folder: `%APPDATA%\Devin`,
  `~/Library/Application Support/Devin` or `~/.config/Devin`. The `devin` agent is found in the
  Devin desktop app bundle, a standalone install, `~/.local/bin` or on `PATH`.
- macOS keeps its native traffic lights and window resizing; Windows and Linux use the app's own
  caption buttons. Shortcuts use Cmd on macOS and Ctrl elsewhere.
- Windows draws icons with Segoe MDL2 Assets. macOS and Linux use `assets/devin-icons.ttf`, a
  subset of Fluent UI System Icons (MIT, `assets/FLUENT-ICONS-LICENSE`) at the same code points.
  `scripts/subset_fluent_icons.py` regenerates it when the UI uses a new icon.
- CI starts the Linux build under Xvfb with `scripts/smoke-linux.sh` to check that the window opens.
- The browser pane uses WebView2 on Windows and WebKit on macOS. Linux opens pages in
  the default browser and can attach a URL to a draft. WSL sessions require Windows.
- Devin Cloud WebSockets use WinHTTP on Windows and tungstenite over native TLS elsewhere; voice
  call audio uses winmm on Windows and cpal (CoreAudio, ALSA) elsewhere.
- Replies are read aloud with Windows speech, `say` on macOS, or eSpeak / speech-dispatcher on
  Linux. Local voice calls and the mic dictation button rely on Windows speech, so on macOS and
  Linux call a Devin Cloud session instead (the mic button explains the system alternative).

## Your own model (aicore)

Besides Devin, sessions can run on **aicore**, the agent core in [core/](core/).
It runs inside this app and talks to any Anthropic Messages or OpenAI-compatible API.
No Devin account is needed: on the sign-in screen, choose **Use your own model
instead (aicore)**.

1. **Settings > Harness > aicore · your own model**: pick the API type and set the
   base URL and model. **Test connection** lists the provider's models. The API key
   comes from an environment variable (`AICORE_API_KEY`, or `ANTHROPIC_API_KEY` /
   `OPENAI_API_KEY`) and is never saved. MCP servers can come from Claude Desktop's
   config or from any `mcpServers` JSON file.
2. In the composer, open the send button's chevron and choose **Run with aicore
   (your model)**. The model picker then lists your aicore models.
3. aicore asks before file edits and commands in **Ask** mode, using the same
   permission dialog as Devin. Saved conversations appear in the session list
   marked "aicore", and opening one replays it.

How it fits: aicore implements the Agent Client Protocol, the same protocol
`devin acp` speaks. `Transport::aicore` (`src/agent/transport.rs`) runs it on a thread and
passes the JSON messages over channels, so `Chat::handle` and the whole chat UI
work unchanged. App-side settings live in `src/byom.rs`. Transcripts are kept in
`%LOCALAPPDATA%\aicore\sessions`.

Tests: `.\build.cmd test` includes an offline handshake test. A live test needs a
model gateway:

```powershell
$env:AICORE_TEST_BASE_URL="http://127.0.0.1:10100"; $env:AICORE_TEST_MODEL="devin/claude-haiku-5-5"; .\build.cmd test aicore_tests -- --ignored
```

## Recovering local history

If the app reports that local history is read-only, it could not read
`DevinRust/sessions.json` in the local data folder (`%LOCALAPPDATA%` on Windows,
`~/Library/Application Support` on macOS, `~/.local/share` on Linux). The app opens without local history
and won't overwrite that file or save local draft changes in that run.
Close the app and make a backup first. Restore a known-good copy if you have one.
If you don't, move the unreadable file to a backup location and relaunch to
start with an empty local history. This doesn't delete sessions hosted by Devin.

## Research and implementation plan

- [GPUI Kit](https://github.com/longbridge/gpui-kit) owns the desktop window,
  controls, and event loop. The workspace canvas in `src/native/paint.rs` draws
  custom charts, icons, terminal output and editor rows with GPUI. The standalone
  epaint library provides text layout and geometry.
- [JSON](https://docs.rs/serde_json/latest/serde_json/) with
  [temporary file replacement](https://docs.rs/tempfile/latest/tempfile/struct.NamedTempFile.html#method.persist)
  in `src/store.rs` keeps prompts, folder paths, creation times and completion
  flags in `%LOCALAPPDATA%\DevinRust\sessions.json` (plaintext). Check round trips
  with `cargo test`. The example dashboard is separate from these records.
- `src/agent/transport.rs` starts `%LOCALAPPDATA%\devin\cli\bin\devin.exe acp` over stdio.
  See [session setup](https://agentclientprotocol.com/protocol/session-setup),
  [streaming](https://agentclientprotocol.com/protocol/prompt-turn) and
  [permissions](https://agentclientprotocol.com/protocol/tool-calls).
  The agent runs under your CLI configuration and permissions. It can change
  files, execute commands, send project context to Devin and consume credits.
  The app stores the session ID with the initial prompt, not a second transcript.
- `src/editor.rs` uses the workspace code editor
  and checks for conflicting disk changes before writing. Run `.\build.cmd test`.
  The native dashboard also exposes Cloud sessions, billing, GitHub pull
  requests, bots, automations, browser previews, worktrees and remote workspaces.

## Credits

[HaydernCenterpoint](https://github.com/HaydernCenterpoint) and
[cmdr-chara](https://github.com/cmdr-chara) develop Devin Rust.

Devin Rust is an unofficial desktop client for Devin. The project is not affiliated with Cognition.
