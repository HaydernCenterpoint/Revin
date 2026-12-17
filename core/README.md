# aicore

A new, from-scratch agent core in Rust. It talks to any model with an Anthropic
Messages or OpenAI-compatible Chat Completions API, runs a tool loop with
permission prompts, loads MCP servers from the `mcpServers` block that Claude
Desktop uses, and exposes everything over a small NDJSON protocol so a GUI
can drive it.

No code was copied from Claude Desktop. The design follows what its shipped
package shows about how its pieces fit together (see "What Claude Desktop's core
looks like" below).

## Build and test

```powershell
.\build.cmd                 # release build -> target\release\aicore.exe
.\build.cmd test            # 26 unit tests
```

`build.cmd` uses the same GNU toolchain + Zig dlltool setup as the parent
project. HTTPS uses Windows' own TLS (schannel through `native-tls`), so no C
compiler is needed.

## Use

The API key is only read from the environment: `AICORE_API_KEY`, else
`ANTHROPIC_API_KEY` / `ANTHROPIC_AUTH_TOKEN` (Anthropic dialect) or
`OPENAI_API_KEY` (OpenAI dialect). `--api-key-env NAME` picks another variable.
The base URL comes from `--base-url`, `AICORE_BASE_URL`, then `ANTHROPIC_BASE_URL`
/ `OPENAI_BASE_URL`.

```powershell
aicore --model claude-sonnet-5-5                        # interactive chat
aicore --model claude-sonnet-5-5 run "summarize README.md"
aicore --provider openai --base-url http://127.0.0.1:11434 --model qwen3 chat   # e.g. Ollama
aicore --claude-desktop-mcp mcp                         # start Claude Desktop's MCP servers, list tools
aicore sessions                                         # saved transcripts
aicore --resume <id> chat
```

Chat commands: `/model ID`, `/mode MODE`, `/tools`, `/clear`, `/save`, `/exit`.
Ctrl+C interrupts the current turn. Outside a turn it exits.

### Permission modes (`--mode`)

| mode | reads | file edits | commands, MCP tools |
|---|---|---|---|
| `ask` (default) | run | ask | ask |
| `accept-edits` | run | run | ask |
| `auto` | run | run | run |
| `read-only` | run | refused | refused |

MCP tools that declare `annotations.readOnlyHint: true` count as reads.
"Always" answers are remembered per tool for the session.

### Built-in tools

`read_file`, `list_dir`, `write_file`, `edit_file` (unique exact replace) and
`run_command` (`cmd.exe /C`, timeout, output capped at 30 KB). File tools are
confined to `--workspace` by lexical path checks. Symlinks inside the
workspace are not resolved, and `run_command` is not sandboxed: it runs with
your user rights, which is why it asks by default.

## NDJSON protocol (`aicore serve`)

One JSON object per line. The core writes events to stdout and reads commands from stdin.

Events (core → client):

```json
{"type":"ready","protocol":1,"session_id":"s…","provider":"anthropic","model":"…","mode":"ask","workspace":"…","tools":["read_file","…"]}
{"type":"mcp_status","server":"echo","ok":true,"detail":"2 tools"}
{"type":"text_delta","text":"…"}
{"type":"thinking_delta","text":"…"}
{"type":"tool_call","id":"toolu_…","name":"read_file","input":{"path":"a.txt"}}
{"type":"permission_request","id":"toolu_…","tool":"run_command","input":{…},"risk":"execute"}
{"type":"tool_result","id":"toolu_…","name":"read_file","content":"…","is_error":false}
{"type":"turn_complete","stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":2},"model_calls":3}
{"type":"error","message":"…"}
```

Every turn ends with `turn_complete`. A failed turn sends `error` first and
then `stop_reason: "error"`.

Commands (client → core):

```json
{"type":"user","text":"…"}
{"type":"permission_response","id":"toolu_…","decision":"allow" | "allow_always" | "deny","reason":"optional"}
{"type":"interrupt"}
{"type":"set_model","model":"…"}
{"type":"set_mode","mode":"accept-edits"}
{"type":"clear"}
{"type":"shutdown"}
```

`scripts/serve_smoke.py` is a complete client in about 60 lines. It denies every
permission request. `scripts/echo_mcp.py` is a minimal MCP server for testing.

## Agent Client Protocol (`aicore acp`, `aicore::acp`)

aicore is also an ACP agent: `initialize`, `session/new` (including ACP
`mcpServers`), `session/load` (replays the saved transcript), `session/prompt`
with streamed `session/update` (message and thought chunks, `tool_call` /
`tool_call_update` with diffs for file edits), `session/request_permission`,
`session/cancel`, `session/set_mode`, `session/set_model` and
`session/set_config_option` (mode and model selects).

- Over stdio: `aicore --model ID acp`. Use this for editors that run ACP agents, such as Zed.
- In-process: `aicore::acp::run(config, receiver, outbox)` runs it on channels.
  The Devin Rust app does this in `Transport::aicore`.

## Architecture

```
main.rs        hosts: terminal (TtyHost), NDJSON (NdjsonHost), ACP over stdio, CLI parsing
acp.rs         ACP agent (sessions, streaming updates, permission requests, replay)
engine.rs      Session: user turn → stream → tool calls → gate → results → repeat
permission.rs  Gate: mode × risk → allow / deny / ask the host
tools.rs       Tool trait, registry, built-in workspace tools
mcp.rs         stdio JSON-RPC MCP client, claude_desktop_config.json loader
provider/      Provider trait; anthropic.rs (Messages SSE), openai.rs (Chat Completions SSE)
message.rs     neutral conversation model (Anthropic wire shape)
sse.rs         Server-Sent Events reader
store.rs       JSON transcripts in %LOCALAPPDATA%\aicore\sessions (override: AICORE_HOME)
```

Important invariants:

- Every `tool_use` gets a `tool_result`, including denied, unknown and
  interrupted calls. Without that, the next API request is rejected.
- If the first model call of a turn fails, the prompt is removed again so a retry
  doesn't send it twice. Later failures keep finished tool work. The next
  prompt is then added to the trailing user message so roles keep alternating.
- OpenAI-compatible servers sometimes send `finish_reason: "stop"` together
  with tool calls. The decoder treats any tool call as `tool_use`.

## What Claude Desktop's core looks like

These notes come from static analysis of Claude Desktop 19.28495.1 for Windows
(`app.asar`, SHA-256 `6ef233ec…ac1d`). The code was read and never run, so
anything about runtime behavior is inferred from code structure.

- **Shell, not model.** The app is Electron (`@ant/desktop`, main
  `.vite/build/launcher.js`). Its main view loads `https://claude.ai`, so chat
  and inference happen in the web app and Anthropic's servers, not on your PC.
  No model weights or inference code are in the package.
- **Bridge.** The preload `mainView.js` exposes about 80 typed interfaces on
  `window["claude.web"]` and `window["claude.settings"]` (for example
  `LocalSessions` with about 530 methods, `MCP`, `Extensions`, `ClaudeCode`,
  `FileSystem`, `ClaudeVM`). Each method is an `ipcRenderer.invoke` on a channel named
  `$eipc_message$_<uuid>_$_claude.web_$_<Interface>_$_<method>`.
- **MCP host.** `claude_desktop_config.json` → `mcpServers` → servers started
  as Electron utility processes (`mcp-runtime/nodeHost.js` receives a
  MessagePort and bridges stdio). There is also an in-process `directMcpHost.js`.
- **Code tab.** A bundled Agent SDK starts the Claude Code CLI with
  `--input-format stream-json --output-format stream-json`: newline-delimited
  JSON over pipes. aicore's `serve` mode copies that pattern.
- **Workers.** Separate workers handle PTY, file indexing, transcript search,
  shell PATH lookup, MSAL auth, a local-frame HTML rewriter (WASM), and an
  emulator gRPC bridge.

How aicore maps to that: the web app's chat loop becomes `engine.rs` running
locally against any API. The IPC bridge becomes the NDJSON protocol. The MCP host
becomes `mcp.rs`, reading the same config shape. Permission prompts become `permission.rs`.

## Known limits

- MCP: stdio servers only, no HTTP/SSE transports, no resources/prompts, no OAuth.
- Thinking blocks are kept and replayed for Anthropic. They are dropped when
  you talk to OpenAI-compatible servers.
- With the real Anthropic API, resuming a transcript that contains tool calls with
  `--no-tools` may be rejected, because tool blocks need a `tools` list. The local
  gateway allowed it.
- No images or attachments in prompts yet. No prompt caching.
