# rex-mcp-view

`mcp-view` shows MCP tool results, MCP App tools included, as terminal UI in a [Rex](https://www.superlogical.com/rex) floating layer instead of raw JSON or a browser window.

```
MCP server or connector result -> translate -> A2UI v1.0 -> a2ui-tui (Ratatui) -> Rex floating layer, in the rex-tui-kit theme
```

See [DESIGN.md](DESIGN.md) for the data flow, the A2UI mapping and the safety rules, and [docs/TODO.md](docs/TODO.md) for what v1 leaves out.

## Use

```sh
# A tool result (a CallToolResult, or just its content) from a file or stdin
mcp-view render result.json
claude-output | mcp-view render -

# An MCP server over stdio or streamable HTTP (no auth in v1)
mcp-view connect -- npx -y some-mcp-server
mcp-view connect --url http://127.0.0.1:8080/mcp
mcp-view connect --no-call -- ./server          # browse only
mcp-view connect --call get_stats --args '{"days":7}' -- ./server

# Saved views that refresh
mcp-view save today --connector "Google Calendar" --tool list_events --args '{"pageSize":10}' --stale 30m
mcp-view save stats --tool project_stats -- ./server
mcp-view open today                              # cached at once, refreshed when stale; r refreshes
```

- Inside Rex (`$REX_BLOCK` set), `mcp-view` opens a floating layer in the window that holds your pane and returns its ids as JSON. `--inline` runs in the current pane.
- `--focus` is `auto` by default: the layer takes the keyboard only when launched from the focused pane of the active window (where you are typing). `--focus=true|false` forces it. Agents pass `--focus=false`.
- `--print` draws once as plain text (also used when stdout is not a terminal). `--theme light|dark`.
- Status goes to Rex with OSC 7501: `working` during a call (with progress when the server sends it), `error` on failure, `idle` otherwise.

## Safety

- Tools annotated `readOnlyHint: true` run without asking. Anything else asks for a y/N confirm, and is refused in non-interactive runs. `--no-call` sends no `tools/call` or `resources/read`.
- Server content is untrusted: App HTML is never rendered or run, control characters are stripped, and images are shown only from raster `data:` URLs (the renderer would otherwise read local file paths).
- No OAuth. Never reads secret, token or `.env` files. View files refuse anything that looks like a secret, and tools named like writers (`send_*`, `create_*`, `delete_*`...) cannot be saved.
- claude.ai connector views refresh through `claude -p` allowed to use only that one tool (plus ToolSearch to load it). The UI says each refresh costs a Claude call, and the result shown is the raw `tool_result`, never the model's retelling.

## What it looks like

Made-up data from the test server in this repo (`cargo run --example test_server`), blank lines trimmed:

```
 ○ mcp-view · mcp-view-test-server
TOOLS (3)                        │
  project_stats ro               │ project_stats
  weather_app ◆app ro            │
  delete_note                    │ ╭──────────────────────────────────────────────╮
RESOURCES (1)                    │ │ projects                                     │
  weather-app                    │ │ ╭──────────────────────────────────────────╮ │
PROMPTS (1)                      │ │ │ atlas                                    │ │
  summarize_projects             │ │ │ owner: Ana                               │ │
                                 │ │ │ open: 12                                 │ │
                                 │ │ │ status: on track                         │ │
 project_stats · 0.3s  ↑↓ select · enter call/read · space/pgdn scroll · q quit
```

An App-linked tool gets a card with its `ui://` URI, visibility, CSP and permissions, and a disabled "Open App" button (blank lines trimmed):

```
 ○ mcp-view · weather_app
 ╭──────────────────────────────────────────────────────────────────╮
 │ MCP App                                                          │
 │ uri: ui://weather/app.html                                       │
 │ visibility: ["model","app"]                                      │
 │ csp: {"connectDomains":[],"resourceDomains":["https://cdn.exam…  │
 │ permissions: {"clipboardWrite":{}}                               │
 │ ┌──────────────────────────────────────────────────────────────┐ │
 │ │ Open App (not in v1)                                         │ │
```

## Build and test

```sh
cargo build                     # Rust 1.100.1 via rust-toolchain.toml
cargo test                      # translator fixtures, TestBackend snapshots, in-process rmcp client-server test
cargo clippy --all-targets
UPDATE_SNAPSHOTS=1 cargo test   # accept renderer snapshot changes
```

`tokens/tokens.json` is a copy of `rex-tui-kit/tokens/tokens.json`; a test fails when the copy differs from `~/code/rex-tui-kit/tokens/tokens.json` on a machine that has it.

## Credits

- [rmcp](https://github.com/modelcontextprotocol/rust-sdk), the official Rust MCP SDK (Apache-2.0).
- [Ratatui](https://github.com/ratatui/ratatui) and [crossterm](https://github.com/crossterm-rs/crossterm) (MIT).
- [a2ui-tui and a2ui-base](https://github.com/Liangdi/a2ui) by Liangdi (MIT): the A2UI renderer. `a2ui-tui` 0.3.1 is vendored in `vendor/a2ui-tui` with one Cargo.toml change (no system libchafa); see `vendor/a2ui-tui/VENDORED.md`.
- The [A2UI specification](https://github.com/a2ui-project/a2ui) (Apache-2.0) and its MCP catalog.
- The [MCP Apps extension](https://github.com/modelcontextprotocol/ext-apps) (`io.modelcontextprotocol/ui`).

## Licence

MIT. See [LICENSE](LICENSE).
