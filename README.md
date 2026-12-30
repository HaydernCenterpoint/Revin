<div align="center">
  <img src="./assets/readme-logo.png" width="96" alt="Revin logo">
  <h1>Revin</h1>
  <p><strong>It's Devin, but in Rust.</strong></p>
  <p>A fast, native desktop app for your coding agents.<br>
  Run Devin on your computer or in the cloud, or bring your own model.</p>
  <p>
    <a href="https://github.com/HaydernCenterpoint/Revin/releases/latest"><img src="https://img.shields.io/badge/Download-Windows_·_macOS_·_Linux-5b8cff?style=for-the-badge" alt="Download for Windows, macOS and Linux"></a>
    <img src="https://img.shields.io/badge/Rust-native-f0803c?style=for-the-badge&logo=rust&logoColor=white" alt="Written in Rust">
    <img src="https://img.shields.io/badge/status-beta-8a63d2?style=for-the-badge" alt="Beta">
  </p>
  <p>
    <a href="#features">Features</a> &nbsp;·&nbsp;
    <a href="#install">Install</a> &nbsp;·&nbsp;
    <a href="#first-session">First session</a> &nbsp;·&nbsp;
    <a href="#development">Development</a> &nbsp;·&nbsp;
    <a href="#credits">Credits</a>
  </p>
</div>

<p align="center">
  <img src="./assets/readme/home.webp" width="1000" alt="Revin's home screen in the Winter Night theme, with a snowy village and pixel otters on the prompt box">
</p>

<p align="center">
  <a href="https://github.com/HaydernCenterpoint/Revin/releases/latest/download/Revin-demo.mp4"><img src="./assets/readme/demo.webp" width="640" alt="Watch the demo video"></a><br>
  <sub>Watch the demo (60 seconds, with sound)</sub>
</p>

> [!NOTE]
> Revin is an unofficial client. It is not made by or affiliated with Cognition, the makers of Devin.

## Why Revin

- **Light.** The window opens in about 0.3 seconds and the app uses about 120 to 155 MB of memory. Minimized, it uses close to no CPU.
- **Everything in one window.** Chat, editor, terminal, browser, pull requests and bots.
- **Your choice of agent.** Devin, any agent from the ACP registry, or your own model through the built-in aicore agent.

<sub>Measured on Windows 11 with a Core i5-13500HX. The agents and tools you run need memory of their own.</sub>

## Features

### See every step

Long runs of tool calls fold into one line that you can open. Edits show their line counts and commands show their output.

<p align="center">
  <img src="./assets/readme/tools.webp" width="900" alt="A chat in which the agent has read, edited and tested code">
</p>

### Every subagent is an otter

When the agent starts subagents, each one digs itself out of the ground, works, and goes back when it is done. Each also has its own line in the chat, so their answers do not mix.

<p align="center">
  <img src="./assets/readme/subagents.webp" width="760" alt="Four otters on the prompt box, one for the agent and one for each of its three subagents">
</p>

### Steer it while it works

Turn on **Auto-steer** in the send menu, and your message reaches the agent in the middle of its task. Or let messages wait in the queue.

### Work side by side

Drag a tab into the window to watch up to four sessions at once. Click one to type in it.

<p align="center">
  <img src="./assets/readme/side-by-side.webp" width="900" alt="Two sessions next to each other">
</p>

### Split a big task with `/swarm`

One agent plans, several work in parallel in their own Git worktrees, and the first one reviews and tests the result. Your project changes only when you press **Apply**.

<p align="center">
  <img src="./assets/readme/swarm.webp" width="760" alt="A swarm at work: progress, times and the model of each task">
</p>

### Edit without leaving

An editor, a terminal, search, Git changes and a browser open beside the chat.

<p align="center">
  <img src="./assets/readme/editor.webp" width="900" alt="A Rust file open next to the chat, with an icon for every file type">
</p>

### Make it yours

19 themes, your own fonts, colors and wallpaper, and otters with 38 games and hobbies. Click one to see a trick.

<p align="center">
  <img src="./assets/readme/themes.webp" width="900" alt="Four themes: Desktop Light, Tokyo Night, Bloom and Snow Day">
</p>

### And more

| | |
| --- | --- |
| **Projects** | Start a session in any project with one click, or chat with no project at all. |
| **Charts and diagrams** | `chart` blocks (Chart.js JSON) and Mermaid diagrams are drawn in the chat. |
| **Pictures and videos** | Pictures and GIFs show in the chat. Videos and sound play next to it (in your system's viewer on Linux). |
| **Use it from your phone** | Experimental. The Devin app on your phone can pass messages to Revin. See [below](#from-your-phone). |
| **Dictation** | Speak into an editable draft with on-device Whisper, including in a ChatGPT / Codex workspace without Devin. |
| **Tray otter** | On Windows, an otter in the tray types while agents work and asks when one needs you. |
| **Focus mode** | On Windows, games and fullscreen apps silence Revin until you return. Use **More > Focus mode** to switch it on manually. |
| **Less memory** | On Windows, sessions that are done go to sleep after 10 minutes and wake when you open them. |
| **Duplicate a session** | Copy a conversation from an older message, even while the agent works. |
| **Bots and automations** | Chat with local bots and schedule recurring Devin tasks through the v3 API. |
| **Plugins and MCP** | Browse the marketplace, and add, sign in to or switch off MCP servers. |
| **Usage** | Tokens by model for this month and overall, counted on your computer. |
| **Computer Use** | On Windows, let other agents operate the apps you approve. Off by default, and Esc stops it. |
| **Discord** | Show what you are up to, in your own words, with an otter. Off by default. |

## Install

Get the newest version from [Releases](https://github.com/HaydernCenterpoint/Revin/releases/latest).

| System | File | How to start |
| --- | --- | --- |
| **Windows** x64 | `RevinSetup.exe` | Run it and choose **Install**. |
| **Windows** ARM64 | `RevinSetup-arm64.exe` | Run it and choose **Install**. |
| **Windows**, no setup | `Revin-Windows-x64.zip` or `-arm64.zip` | Extract it and run `Revin.exe`. |
| **macOS**, Apple Silicon | `Revin-macOS-arm64.dmg` or `.zip` | Open it and drag Revin to Applications. |
| **macOS**, Intel | `Revin-macOS-x64.dmg` or `.zip` | Open it and drag Revin to Applications. |
| **Ubuntu and Debian** x64 | `Revin-Linux.deb` | `sudo apt install ./Revin-Linux.deb` |
| **Other Linux** x64 | `Revin-Linux.tar.gz` | Extract it and run `./revin`. Needs glibc 2.35 or newer. |

> [!IMPORTANT]
> The Windows setup is signed with a self-made certificate, so SmartScreen warns about an unknown publisher. Choose **More info**, then **Run anyway**.
>
> Revin is not notarized by Apple. If macOS refuses to open it, go to **System Settings > Privacy & Security** and choose **Open Anyway**.

**Updates.** On Windows, a Revin that you installed looks for a new version when it starts and shows a button to install it. It checks the download against its SHA-256 first. You can turn this off in **Settings > About**. On macOS and Linux, download the new file.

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

- **Local** requires the `devin` CLI. Make it available on your `PATH` and sign
  in through the CLI or choose **Log in** in Revin.
- **Cloud** requires a [personal access token](https://docs.devin.ai/api-reference/personal-access-tokens)
  beginning with `cog_`. Choose **Sign in to Cloud** on the welcome screen
  or select **Cloud** on Home. Paste the token and
  choose **Sign in**. **Remember me** saves it in the system keychain after
  verification. **Log out** removes the saved token.
  You can also set `DEVIN_PAT` before launching Revin. It takes precedence
  over the saved token and is used only for that process.
  Set `DEVIN_ORG_ID` to select a specific organization. By default Revin uses
  the sessions organization reported by `GET /v3/self`.
  Revin uses [ACP v2](https://docs.devin.ai/api-reference/acp) for cloud chat
  and the public v3 API for sessions and automations.

On **Home**, choose **Local** or **Cloud**, select your project and describe
the task. Press **Enter** to send it. To keep the prompt locally, open the
arrow menu next to Send and choose **Save as draft**.

Cloud voice, Devin transcription, hosted bots, private analytics and account
preference APIs are disabled pending approval from Cognition.

Sending a task can consume Devin credits. The agent can read project files,
edit code and run commands with the permissions you grant. Open trusted
projects and review requests in the conversation.

### With your own model

Choose **Use your own model** on the welcome screen.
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

### From your phone

This is experimental. It uses Devin's [Local Hands](https://docs.devin.ai/work-with-devin/local-hands), so it needs a Devin account, and Revin has to stay open.

1. In Revin, turn on **Settings → Phone**.
2. In the Devin app on your phone, start a Cloud session and write
   `Connect to my computer and run revin-remote`.
3. Ask for what you want, such as "start a session in my-app and fix the login".

While it is connected, that Cloud session can run commands on your computer, with the permissions you choose there. Keep **Smart permissions** on.

### Reviewing delegated work

Open **Harness > Task sheet > Live jobs**, or click a task in Leadership.
Select a row to see its report, workspace, recent transitions and retry count.
The **Plan** tab is still a planning sheet; editing it never dispatches work.

Tasks with declared files, detected edit or command activity, or isolated
checkouts go through a local check and wait for review. Cloud results also
wait for review. Dependencies only unblock on completion or acceptance.
Missing prerequisites stay queued. **Recheck** examines tracked Git changes
for whitespace errors and conflicts; it doesn't test functionality. Inspect
untracked files yourself. **Request revision** sends work back through the
scheduler and can use the helper's quota.

Under **Leadership > Edit > Models**, enable **Separate Git worktrees** for
clean repositories with a commit. Each helper gets a detached checkout.
Review and integrate the changes into the original project yourself before
choosing **Confirm integrated**. Revin doesn't merge or remove these trees.
The optional **Run Rust tests in worktrees** runs `cargo test --locked --offline`
in that checkout. Enable it only for trusted code: Cargo's offline flag does
not sandbox build scripts or tests. During Focus mode, recheck after returning.

Interrupted local tasks pause for inspection. **Resume** requeues work;
check for side effects before resuming, especially without a saved session.
Active cloud sessions with known IDs are polled again. A stalled label means
no observed local activity for ten minutes, not that a process was killed.

### Working without interruptions

Under **App Settings > General > Notifications**, choose **Games & fullscreen**
(Windows default), **Background** (whenever you leave Revin), or **Off**.
Automatic focus ends when you switch back to Revin, not when a game changes
screens. Use **Background** for windowed games that Revin doesn't recognize.

Other sessions keep running while a request waits for your approval. Computer
Use is unavailable during focus; a blocked desktop action may need a retry.
When you return, **Review** opens the pending leader or Inbox. **Dismiss**
clears only the recap. **Stay quiet** keeps focus on until you choose **End focus**.
Revin doesn't control notifications from other programs.

### Continuing a task

Open **Sessions** to resume a conversation. You can queue follow-ups while
the agent works, or send them to it right away. A stop, error or disconnect pauses the queue for that tab.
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
- **Dictation** uses local Whisper on supported Windows and Linux builds. Click the mic, download the model once if prompted, speak, then click the checkmark. Review the draft before sending. This is not ChatGPT Voice and does not use a subscription or API key. Other platforms use the system dictation shortcut.
- **Voice** uses Windows speech for local calls. Text-to-speech uses Windows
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
Program logos come from [Simple Icons](https://simpleicons.org) (CC0) and flags from [circle-flags](https://github.com/HatScripts/circle-flags) (MIT). The logos belong to their owners.

Controls and tool calls use the Tonal 24px Collection, derived from Hugeicons Stroke Rounded
([MIT](assets/TONAL-LICENSE)), with layered animations drawn by Revin.

The music of the demo is played with recorded instruments from [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) (CC0).

Diagrams are drawn with [mermaid-rs-renderer](https://github.com/1jehuang/mermaid-rs-renderer) (MIT).

Many of the otters' games are inspired by [Clawd 400](https://github.com/khiqwq/clawd-400) by khiqwq. The drawings are Revin's own.

Computer Use on Windows is built on [Freefall](https://github.com/walidboulanouar/freefall) (MIT, Copyright (c) 2026 Freefall contributors).
