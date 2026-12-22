<div align="center">
  <img src="./assets/readme-logo.png" width="112" alt="Revin logo">
  <h1>Revin</h1>
  <p><strong>An unofficial desktop client for Devin, built in Rust.</strong><br>
  Run Devin locally or in the cloud, or use your own model alongside the editor and terminal.</p>
  <p>
    <a href="#workspace">Workspace</a>
    &nbsp;·&nbsp;
    <a href="#installation">Installation</a>
    &nbsp;·&nbsp;
    <a href="#first-session">First session</a>
    &nbsp;·&nbsp;
    <a href="#development">Development</a>
    &nbsp;·&nbsp;
    <a href="#credits">Credits</a>
  </p>
</div>

<p align="center">
  <img src="./assets/readme-workspace.png" width="1200" alt="Revin on macOS with the file explorer, Rust source code and an aicore prompt side by side">
</p>

## Workspace

Switch between **Agents** and **IDE** from the top left. In the IDE, open the
agent panel to ask a question while reading the code.

| View | What you can do |
| --- | --- |
| **Home** | Choose a project, model and execution environment. Check activity and pull requests. |
| **Sessions** | Keep tasks running in separate tabs, review tool requests and queue follow-ups. |
| **IDE** | Browse files, edit code, search the project and run a terminal in the selected folder. |
| **Review** | Browse pull requests from GitHub and Devin Cloud. |
| **Bots and automations** | Set up agents with custom instructions and schedule recurring tasks. |

Local sessions can work in a checkout, a separate Git worktree or a remote
workspace over SSH. Windows also supports WSL.

## Installation

### Desktop builds

Open a successful [Build workflow run](https://github.com/HaydernCenterpoint/Revin/actions/workflows/build.yml)
and download the artifact for your system. Extract the artifact first.

| System | Package | Getting started |
| --- | --- | --- |
| Windows | `RevinSetup.exe` | Run it and choose **Install**. Revin then finds new versions by itself, in **Settings > About**. |
| Windows | `Revin-Windows.zip` | Extract the entire ZIP and run `install.cmd` to add Revin to the Start menu. |
| macOS | `Revin-macOS.zip` | Extract `Revin.app` and move it to Applications. The build uses an ad hoc signature and lacks Apple notarization. |
| Linux | `Revin-Linux.tar.gz` | Extract the archive and run `./revin` from that directory. |

<details>
<summary><strong>Build from source</strong></summary>

Install [Rust stable](https://rustup.rs/) and your platform's build tools.
On Windows, use the MSVC toolchain with Visual Studio C++ Build Tools and the
Windows SDK. On macOS, install the Xcode Command Line Tools.

On Ubuntu, install the native dependencies first.

```sh
sudo apt install build-essential pkg-config libasound2-dev libssl-dev libgtk-3-dev \
  libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev \
  libxi-dev libgl1-mesa-dev libxkbcommon-x11-dev
```

Clone the project and launch the app.

```sh
git clone https://github.com/HaydernCenterpoint/Revin.git
cd Revin
cargo run --locked
```

| Platform | Run | Release build |
| --- | --- | --- |
| Windows | `.\build.cmd` | `.\build.cmd build --release --locked` |
| macOS and Linux | `./build.sh` | `./build.sh build --release --locked` |

On Windows, `build.cmd` puts rustup first for the current process and uses
the local Zig installation for GNU import libraries when available. Run
`.\install.cmd` after a release build. If both toolchains are present, use
`.\install.cmd msvc` or `.\install.cmd gnu`.

</details>

## First session

### With Devin

1. Install the Devin desktop app or make the `devin` CLI available on your `PATH`.
   **Settings → About** shows the executable the app found.
2. Choose **Log in** and finish authentication in your browser.
3. On **Home**, choose **Local** or **Cloud**, select your project and describe
   the task. Press **Enter** to send it. To keep the prompt locally, open the
   arrow menu next to Send and choose **Save as draft**.

Sending a task can consume Devin credits. The agent can read project files,
edit code and run commands with the permissions you grant. Open trusted
projects and review requests in the conversation.

### With your own model

Choose **Use your own model instead (aicore)** on the welcome screen.
The built-in [aicore agent](./core/README.md) works without a Devin account.

1. Open **Settings → Harness → aicore · your own model**. Select Anthropic
   Messages or an OpenAI-compatible API and enter the base URL and model ID.
2. If the provider requires a key, set `AICORE_API_KEY`, `ANTHROPIC_API_KEY`
   or `OPENAI_API_KEY` in the environment that launches the app. The settings
   store the variable name. Use **Test connection** to list available models.
3. Select **aicore** and your model in the composer. In **Ask** mode, the
   agent requests approval before editing files or running commands.

You can also load MCP servers from Claude Desktop or a JSON file containing
an `mcpServers` object.

### Continuing a task

Open **Sessions** to resume a conversation. You can queue follow-ups while
the agent works. A stop, error or disconnect pauses the queue for that tab.
Choose **Send next** to resume it.

<details>
<summary><strong>Local history and recovery</strong></summary>

Revin stores prompts, folder paths, timestamps, completion status and
Devin session IDs in a local plaintext file. It uses the session ID to reload
the conversation from Devin. Drafts stay on your computer until you send them.

| System | Local history |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Revin\sessions.json` |
| macOS | `~/Library/Application Support/Revin/sessions.json` |
| Linux | `$XDG_DATA_HOME/Revin/sessions.json` (defaults to `~/.local/share/Revin/sessions.json`) |

The app was called Devin Rust before. An existing `DevinRust` folder in the same place stays in use.

If the app reports read-only history, close it and back up the file.
Restore a known-good copy or move the unreadable file aside and relaunch
to start with empty local history. Devin retains your hosted sessions.

aicore stores its own transcripts under `%LOCALAPPDATA%\aicore\sessions`
on Windows or `~/.local/share/aicore/sessions` on macOS and Linux.
Set `AICORE_HOME` to change the parent directory.

</details>

## Development

[GPUI Kit](https://github.com/longbridge/gpui-kit) manages the native window
and event loop. The [workspace renderer](./src/native/paint.rs) draws editor
rows, terminal output, icons and charts using GPUI and epaint.

The [agent transport](./src/agent/transport.rs) starts `devin acp` over stdio
for local Devin sessions. aicore runs in a thread and uses the same
[Agent Client Protocol](https://agentclientprotocol.com/protocol/session-setup)
for streaming responses and permission requests.

<details>
<summary><strong>Platform support</strong></summary>

- **Browser** uses WebView2 on Windows and WebKit on macOS. Linux opens links
  in the system browser and can attach a URL to a draft.
- **Voice** uses Windows speech for local calls and dictation. On macOS and
  Linux, use a Devin Cloud session for calls. Text-to-speech uses Windows
  speech, `say` on macOS and eSpeak or Speech Dispatcher on Linux.
- **Editor** supports UTF-8 files up to 2 MB and checks for external changes
  before saving. Open tabs keep their absolute paths when you switch folders.
- **Icons** use Segoe MDL2 Assets on Windows and a subset of
  [Fluent UI System Icons](./assets/FLUENT-ICONS-LICENSE) elsewhere. Run
  [the subset script](./scripts/subset_fluent_icons.py) when adding icons.

</details>

### Tests

```sh
cargo test --locked
cargo test --locked --manifest-path core/Cargo.toml
```

The app suite includes an offline aicore handshake. To run the optional live
test, set `AICORE_TEST_BASE_URL` and `AICORE_TEST_MODEL` for your gateway,
then run `cargo test --locked aicore_tests -- --ignored`.

## Credits

Developed by [HaydernCenterpoint](https://github.com/HaydernCenterpoint) and
[cmdr-chara](https://github.com/cmdr-chara).

Revin is an unofficial desktop client for Devin. The project is not affiliated with Cognition.

File, folder and language icons come from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) (MIT).

The icons of tool calls and their motion come from [lucide-animated](https://lucide-animated.com) (MIT) and [Lucide](https://lucide.dev) (ISC).

Computer Use on Windows is built on [Freefall](https://github.com/walidboulanouar/freefall) (MIT, Copyright (c) 2026 Freefall contributors).
