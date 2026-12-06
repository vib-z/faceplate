# rex-mcp-view

`mcp-view` shows MCP tool results, MCP App tools included, as terminal UI in a [Rex](https://www.superlogical.com/rex) pane beside you instead of raw JSON or a browser window. Dashboards put several sources on one screen: KPIs, bar and line charts, tables and lists, refreshed together, with actions behind a confirm.

```
MCP server or connector result -> translate -> A2UI v1.0 -> a2ui-tui (Ratatui) -> a Rex pane, in your terminal's theme
dashboard spec (TOML) -> sources refreshed together -> native Ratatui panels -> a Rex pane
```

See [DESIGN.md](DESIGN.md) for the data flow, the A2UI mapping and the safety rules, [docs/DASHBOARDS.md](docs/DASHBOARDS.md) for dashboards, and [docs/TODO.md](docs/TODO.md) for what is left out.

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

# Dashboards: ~/.config/rex-mcp-view/dashboards/NAME.toml
mcp-view dash my-week                            # open it; cached at once, stale sources refresh
mcp-view dash check my-week                      # validate, and dry-run every panel on the cache
mcp-view dash                                    # list them
```

- Inside Rex (`$REX_BLOCK` set), `mcp-view` splits your pane and runs in a new pane on its right, then prints the pane's ids as JSON. A pane beside you is the default because only there does your terminal theme show as it really is: its own background, transparency included. `--float` opens a floating layer instead, painted ANSI black (colour 0 of your theme) because a layer must cover what is under it. `--inline` runs in the current pane.
- `--focus` is `auto` by default: the new pane takes the keyboard only when launched from the focused pane of the active window (where you are typing). `--focus=true|false` forces it. Agents pass `--focus=false`.
- Colours come from your terminal: its default foreground and background, and its named ANSI colours by role (lines and muted text dark gray, done green, warnings yellow, errors red, accent cyan). Nothing paints a background: selected rows and buttons use reverse video, and popups keep your terminal's background. `--theme tokens|tokens-light` opts into the rex-tui-kit truecolor palette; `~/.config/rex-mcp-view/theme.toml` and a dashboard's `[theme]` can set any role, RGB included (see [docs/DASHBOARDS.md](docs/DASHBOARDS.md#colours)).
- The mouse works throughout: hover for exact values, click to select or press a button, wheel to scroll. Everything also works from the keyboard.
- Boards are minimal by default: only the content shows until the pane has focus or you click (`--reveal hover` or `both` for the mouse), and the header, footer, panel boxes and controls hide without moving anything. `chrome = "always"` in a dashboard, or `[chrome] mode` and `reveal` in `~/.config/rex-mcp-view/settings.toml`, change it (see [docs/DASHBOARDS.md](docs/DASHBOARDS.md#settings)).
- `--print` draws once as plain text (also used when stdout is not a terminal).
- Status goes to Rex with OSC 7501: `working` during a call (with progress when the server sends it), `error` on failure, `idle` otherwise.

## Safety

- Tools annotated `readOnlyHint: true` run without asking. Anything else asks for a y/N confirm, and is refused in non-interactive runs. `--no-call` sends no `tools/call` or `resources/read`.
- Server content is untrusted: App HTML is never rendered or run, control characters are stripped, and images are shown only from raster `data:` URLs (the renderer would otherwise read local file paths).
- No OAuth. Never reads secret, token or `.env` files. View files refuse anything that looks like a secret, and tools named like writers (`send_*`, `create_*`, `delete_*`...) cannot be saved.
- Dashboard actions run only from their key or button, after `y` on a confirm that shows the exact tool and final arguments; never during a refresh, never in `--print`, never without a terminal. Dashboard sources only read, as above.
- Caches (`~/.cache/rex-mcp-view/`) hold real results, so they are written readable by you alone.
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

A dashboard, with made-up data (`tests/fixtures/dash_sales.toml`, as the snapshot test draws it at 100 columns):

```
 ◆ Sales this week                                                      updated 2h ago   ⟳ refresh
╭ Revenue ──────────────╮╭ Charges ──────────────╮╭ Signups ──────────────╮╭ Weekly target ────────╮
│    ▀█    █▀▀ █▀█ ▀▀█  ││          █▀█          ││      ▀█  █▀█ ▀▀█      ││$1,692.00 of $2,000.00 │
│  $  █    █▀█ ▀▀█ █▀▀  ││          █▀█          ││       █  █ █  ▀█      ││  ━━━━━━━━━━━━━━━━━━━━ │
│    ▀▀▀ ▀ ▀▀▀ ▀▀▀ ▀▀▀  ││          ▀▀▀          ││      ▀▀▀ ▀▀▀ ▀▀▀      ││          85%          │
│  ▲ +$199.00 (+13.3%)  ││     ▲ +1 (+14.3%)     ││                       ││                       │
╰ $1,692.00 ────────────╯╰───────────────────────╯╰───────────────────────╯╰───────────────────────╯
╭ Revenue by plan ───────────────────────────────╮╭ Daily active users ────────────────────────────╮
│Enterprise       ███████████████████████ $899.00││1,600│                         ⢀⣀⠤⡀             │
│Team             ███████████████         $597.00││     │                  ⢀⣀⡠⠤⠒⠊⠉⠁  ⠘⢄            │
│Pro              █████                   $196.00││     │    ⣀⣀⠤⠤⠤⠤⠤⠤⠤⠤⠤⠒⠒⠉⠁           ⠣⡀          │
│                                                ││1,250│⠒⠊⠉⠉                           ⠈⢆         │
│                                                ││     │                                 ⠱⡀       │
│                                                ││900  │                                  ⠈⠉⠑⠒⠒⠒⠤⠤│
│                                                ││     └──────────────────────────────────────────│
│                                                ││     Mon 30 Nov                        Sun 6 Dec│
╰────────────────────────────────────────────────╯╰────────────────────────────────────────────────╯
╭ Latest charges ────────────────────────────────╮╭ Signups per day ───────────────────────────────╮
│Customer             Plan                 Amount││                        ██████                  │
│Ana Lima             Pro                  $49.00││                  ▅▅▅▅▅▅██████                  │
│Raj Patel            Team                $199.00││      ██████      ████████████                  │
│Sam Okafor           Pro                  $49.00││████████████▄▄▄▄▄▄████████████▁▁▁▁▁▁            │
│Mei Chen             Enterprise          $899.00││████████████████████████████████████▆▆▆▆▆▆      │
╰────────────────────────────────────────────────╯╰────────────────────────────────────────────────╯
╭ Failed payments ───────────────────────────────╮╭ Notes ─────────────────────────────────────────╮
│• Kai Moreau                        card expired││On call                                         │
│• Noa Levi                    insufficient funds││• Ana until Friday                              │
│                                                ││• Refunds over $500 need a second pair of eyes  │
│                                                ││                                                │
│                                                ││                                                │
│                                                ││                                                │
╰────────────────────────────────────────────────╯╰────────────────────────────────────────────────╯
  e Email receipt                                                                    ? help  q quit
```

## Build and test

```sh
cargo build                     # Rust 1.100.1 via rust-toolchain.toml
cargo test                      # translator, spec and mapping fixtures, TestBackend snapshots and hit-testing, in-process rmcp client-server test
cargo clippy --all-targets
UPDATE_SNAPSHOTS=1 cargo test   # accept renderer and dashboard snapshot changes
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
