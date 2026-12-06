# rex-mcp-view: design

Show MCP tool results, MCP App tools included, as terminal UI in a Rex pane beside you, and put several sources on one dashboard.

## Data flow

```
claude.ai connector result (JSON file / stdin) ─┐
                                                ├─> translate() ─> A2UI v1.0 messages ─> a2ui-base MessageProcessor
MCP server (stdio | streamable HTTP) ── rmcp ───┘    (pure, ours)                          │
          ^ advertises io.modelcontextprotocol/ui                                          v
saved view (~/.config) ── refresh: rmcp call | claude -p                 a2ui-tui SurfaceRenderer -> ratatui Buffer
                                                                                           │ theme::apply (palette by role)
                                                                                           v
                                     Rex split pane right of $REX_BLOCK (default), --float layer, or --inline in this pane
                                                    + OSC 7501 status (working / error / idle)
```

One binary, `mcp-view`:
- `render [FILE|-]`: a `CallToolResult` (or just its `content`) from a file or stdin.
- `connect -- CMD ARGS...` / `connect --url URL`: an rmcp client. Lists tools, resources, prompts; marks App tools; calls a tool on Enter.
- `save NAME ...` / `open NAME`: saved views that refresh (below).
- `dash NAME`, `dash check NAME`, `dash`: dashboards (below and [docs/DASHBOARDS.md](docs/DASHBOARDS.md)).
- Without `--inline`, and when `$REX_BLOCK` is set, the process runs the same command with `--inline` in a new pane split right of `$REX_BLOCK` (`rex split -b $REX_BLOCK --split=right --label mcp-view --env PATH`), prints the pane ids, and exits. A pane is the default because only there does the terminal's own background, transparency included, show through: a floating layer has to be opaque. `--float` keeps the floating layer (`rex whoami --json`, then `rex api call session.new_layer` in that window), painted ANSI black, colour 0 of the user's theme, rather than the kit's RGB paper. stdin input is copied to a private temp file first, because the new pane has no stdin. `--focus` defaults to `auto`, the rule from rex-tui-kit's agent-board: the pane takes keyboard focus only when `$REX_BLOCK` is the focused block of the session's active window (`session.view`), i.e. the owner launched it from where they type; otherwise it opens without focus. `--focus=true|false` forces it; agents pass `--focus=false`. `rex::auto_focus` is unit-tested.
- `--print` (or stdout not a TTY): draw once to a plain-text buffer and print it. This is the non-interactive mode.
- A reader that closes stdout early (`mcp-view dash check NAME | head`) ends the run quietly with status 0: a panic hook in `main` catches std's "failed printing to stdout: Broken pipe". Other broken pipes, such as an MCP server that died, still report as errors.

## Renderer: `a2ui-tui` 0.3.1 + `a2ui-base` 0.3.1 (Liangdi/a2ui, MIT), pinned `=0.3.1`

`a2ui-base` is the published crate pinned `=0.3.1`. `a2ui-tui` 0.3.1 is vendored in `vendor/a2ui-tui` (via `[patch.crates-io]`) with one Cargo.toml change: every ratatui-image 11.x release enables `chafa-dyn` by default, which needs system libchafa, so the copy sets `default-features = false, features = ["crossterm","image-defaults"]`. Source files are unchanged; LICENSE and VENDORED.md keep the credit. Drop the copy once upstream makes chafa optional.

| Candidate | Verdict |
|---|---|
| **Liangdi/a2ui** (`a2ui-tui`, `a2ui-base`) | **Chosen.** Published on crates.io, Ratatui 0.30, all 18 basic components, v1.0 message processor, measure + `render_scrolled`, focus and key dispatch. No build scripts. Quiet since July, so we pin it. |
| seago/a2ui-rs | Not on crates.io (git dep or copy), 2 stars; we would own its upkeep. |
| chainyo/a2ui-rs | Active and Apache-2.0, but headless: no Ratatui renderer, so we would write one. |

What reading its code found, and what we do about it:
- Colours are hard-coded ANSI names (Cyan headings, DarkGray borders, Yellow focus). No theme hook, so `theme::apply` remaps the finished buffer by role: Reset/White -> text, Black bg -> background, DarkGray -> line on box-drawing cells and muted elsewhere, Gray -> muted, Green -> good, Yellow -> warn, Red -> bad, Cyan/Blue -> accent, Magenta -> idle. With the default palette this is close to the identity. No fork needed.
- The Image component reads **local file paths** (and SVG via resvg, whose default resolver can follow file hrefs). Server content is untrusted, so `sanitize()` keeps only `data:image/(png|jpeg|gif|webp)` URLs on every Image we emit or pass through; anything else becomes the text placeholder. Audio playback is behind a feature we leave off.
- Every Text gets a 1-cell margin (3 rows per line of text), so key/value data goes into one Markdown-ish Text per object instead of one Row per field.

## A2UI mapping (`translate`, pure, fixture-tested)

| MCP input | A2UI |
|---|---|
| Tool title / error flag | Text `h2` header; `isError` adds a red "Error" caption |
| `text` block, not JSON | Text (`body`), Markdown kept as text |
| `text` block that parses as JSON, or `structuredContent` (preferred; duplicate text JSON is dropped) | structured mapping below |
| array of objects | List of Cards, one per item (first string field as the card title) |
| object | Card: one Text of `key: value` lines for scalars, nested Cards for nested objects/arrays |
| array of numbers | Text: count, min, max, last, plus a Unicode sparkline line (real charts deferred) |
| array of scalars | Text bullet lines |
| `image` block | Image with a `data:` URL (raster only) + description |
| `audio`, `blob` resources | Text placeholder with mime type and size |
| `resource_link`, embedded text resource | Card with URI, name, mime type; text resources are mapped like text blocks |
| tool linked to `ui://` (`_meta.ui.resourceUri`) | Card "MCP App": URI, visibility, CSP, permissions, plus an "Open App" Button with a failing `checks` rule (shown disabled) |
| a payload that is already A2UI (message or array of messages, or a resource whose mime type mentions `a2ui`) | passed through after `sanitize()`; unknown catalogs are re-pointed to the basic catalog and unknown components (e.g. `McpApp`) fall back to the renderer's generic key/value box |

Depth and size are capped (depth 6, 200 items per array, 4000 chars per string) so a hostile result cannot blow up the layout.

## Safety
- Tool gate: `readOnlyHint: true` runs without asking; anything else shows a y/N confirm in the UI and is refused in `--print`/non-interactive runs. `--no-call` never sends `tools/call` or `resources/read`.
- App HTML is never rendered or executed. Server text is shown as text; control characters are stripped before drawing.
- No OAuth; never reads secret, token or `.env` files; saved views refuse arguments, URLs or commands that look like secrets.

## Saved views (v1)
- `save NAME --tool T [--args JSON] [--stale 30m] [--result FILE] (-- CMD... | --url URL | --connector SERVER)` writes `~/.config/rex-mcp-view/views/NAME.json` (source, tool, args, `stale_after_secs`, `read_only_confirmed`). `--result` seeds the cache.
- Cache: `~/.cache/rex-mcp-view/NAME.json` = `{fetched_at, result}`.
- `open NAME` shows the cache at once ("updated 2h ago"), refreshes if stale; `r` refreshes. The header shows freshness and "refreshing…"; OSC 7501 `working` while it runs.
- Refresh: connect sources re-list tools, re-check `readOnlyHint`, call. claude.ai connectors run `claude -p --model haiku --tools ToolSearch --allowedTools ToolSearch,mcp__claude_ai_<Server>__<tool> --output-format stream-json --verbose --no-session-persistence` (ToolSearch must stay: with ~1000 connector tools Claude Code defers their definitions; `--tools ""` overflowed the prompt in the live check) and take the raw `tool_result` block for that `tool_use` id, never the model's prose. The UI says the refresh costs a Claude call.
- Saving: connect tools must be `readOnlyHint: true` (checked live); connector tools need the owner's interactive "only reads? y/N" (refused without a TTY) and are refused outright when the name starts with a write verb (send, create, delete, update, save, trash, ...). NAME is `[A-Za-z0-9_-]{1,64}`.

## Theme

The default preset, `terminal`, is the user's own terminal theme: default foreground and background (`Color::Reset`), and named ANSI colours by role. Muted text and lines are DarkGray, good (done, up) Green, warn (confirms, blocked) Yellow, bad (errors, down) Red, accent (focus, selection) Cyan, idle DarkGray, and panels take series colours in turn (Cyan, Magenta, Blue, Green, Yellow, Red). No RGB anywhere by default, and no painted background; a test draws every dashboard panel kind plus the confirm popup and asserts every cell's background is `Reset` and no foreground is RGB. `--theme tokens|tokens-light` is the explicit opt-in to the rex-tui-kit truecolor palette from `tokens/tokens.json`.

Whatever the user specifies wins, RGB and backgrounds included. `Palette::resolve` layers `~/.config/rex-mcp-view/theme.toml`, then a dashboard's `[theme]`, each choosing a preset and overriding any role or the series list; a `--theme` flag picks its preset outright. `--float` turns a `Reset` background into `Black`, since a layer must cover what is under it.

Judgement calls, where the starting rules bent or needed reading:
- Selection and buttons use reverse video, not a palette background. The rules allow either. Reverse video swaps the terminal's own foreground and background, so it reads in every theme, light or dark, and needs no colour that might clash.
- Popups, the confirm included, keep the terminal background. The rules allow painting the confirm, but `Clear` already blanks what is under it, and the warn-coloured border plus Yellow "Yes" button mark it as the dangerous moment more clearly than a fill would, without fighting a transparent terminal.
- The gauge is a `LineGauge` (a thick line, filled in the panel colour over the line colour), not `Gauge`, which paints its bar as a background.
- KPI changes are green up and red down regardless of meaning (more errors is "up" too). Knowing which way is good needs a spec field; until then direction is the honest signal.
- The selected sparkline bar takes the accent colour so it stands out from its series colour; the focused panel border is accent too, as the brief asks.

## Dashboards

`mcp-view dash NAME` reads `~/.config/rex-mcp-view/dashboards/NAME.toml` and draws native Ratatui panels; A2UI is not involved, because these are charts and tables of mapped values, not arbitrary component trees.

**Why TOML.** The owner writes these by hand. TOML has comments, `[[panel]]` arrays of tables read top to bottom like the screen, multi-line strings for text panels, and no indentation to get wrong. JSON has no comments and YAML's indentation and implicit typing (`no`, `1.0`, `on`) make small edits risky. The `toml` crate (MIT/Apache-2.0, default features off) is the one new dependency. Spec types use `deny_unknown_fields`, and `Dashboard::parse` collects every problem in one message instead of stopping at the first.

Modules: `spec` parses and compiles (paths parsed once, colours resolved, sources and panels cross-checked); `mapping` is the path language (paths with `[]`, `??` fallbacks ending optionally in a literal, `| day` transforms, `agg`, number formats); `model` turns a result into `PanelData`; `ui` draws and handles input and owns no I/O; `mod.rs` owns the cache, refresh and action runs, `dash check`, and the event loop.

Refresh:
- The cache (`~/.cache/rex-mcp-view/dash-NAME.json`, mode 0600) keeps each source's latest and previous result, keyed by the call; changing a source's tool or arguments drops its cached result. It shows at once with "updated 2h ago". Sources older than `stale_after` refresh on open, on `FocusGained`, and on any key or click when the owner comes back.
- Direct sources (`command`, `url`) refresh in parallel through rmcp, each re-checking `readOnlyHint` before the call.
- All connector sources refresh in one `claude -p --model haiku --tools ToolSearch --allowedTools ToolSearch,<each tool> --output-format stream-json`. Each `tool_result` is matched to its `tool_use` id, the call's input must equal the arguments asked for (else "called with different arguments"), and a missing call is an error for that panel only. The footer reports the run's cost.
- `file` and `exec` sources (`spec::Fetch::File`, `Fetch::Exec`) read locally on a runtime task: the file again on each refresh, the command without a shell from the spec's folder with null stdin and a 20 s timeout (`kill_on_drop`). Their text is wrapped as a text-content tool result, so `data_root` reads it exactly like a tool's text: JSON, else pipe tables. `exec` refuses writer programs and writer words when the spec loads.
- Live refresh (`refresh_every`): `Dash::due` lists sources whose interval has passed since their last fetch ended, and the event loop starts them each tick as live fetches (`SourceState.live`). A live fetch draws no spinner, does not make `busy()` true (so keys and actions carry on), and never asks the read-only question. `start_refresh` in `mod.rs` drops sources already fetching, so no path can stack two fetches of one source. Connector sources are floored at 5 minutes when the spec compiles. A refetch that returns the same result keeps `prev`, so a KPI's change line holds until the data moves.
- `--json` (`json_view`) prints each panel's `PanelData::json`, caption and error, and each source's fetch time. A new `PanelData` variant adds its arm to `PanelData::json`.
- Errors stay inside the panel that needed the source.

Actions run from an explicit key or button only. `action_gate` refuses without a TTY, in `--print`, and while a refresh someone asked for runs (a live fetch does not count), and is checked again when `y` is pressed. The confirm shows the exact tool and the final arguments after `{templates}` are filled from the selected row. A direct action calls the tool once through rmcp (no read-only check: the confirm is the gate); a connector action runs `claude -p` allowed only that tool. The raw result opens in a popup.

Layout: `layout.rs` is pure. `plan(needs, focus, height, mode)` turns each panel's `Need` (size, priority, whether it is a number, natural, minimum and maximum height) into a `Plan`: the number strip, rows of panels with their spans and heights, and the folded panels. `Mode` is the width tier (`of`, and `settle` for 2 columns of hysteresis). The ladder runs cheapest loss first, an undo pass restores steps a later one made unneeded (never a cheaper loss while a costlier one stays), and spare rows grow panels up to their maximum. Tests cover 40x12, 80x24, 120x40 and 200x60 with a fourteen-panel board shaped like a real one. `ui/body.rs` draws a plan: the strip, the rows (paging only when even one-line forms do not fit), the "more" line, or the zoomed panel. `ui/compact.rs` is the compact-form hook: `min_height`, `max_height`, `full_form_fits` and `compact_line` each match on `Kind` with a `_` arm, so a new kind works from day one and gets better with its own arms. The chart kinds answer in one place: `compact_line` asks `chart_line` in `ui/charts.rs` first, which returns `None` for core's kinds; each chart's line is a ladder of shorter forms, the first that fits wins. `draw_panel` picks the form: one line (1 or 2 rows, or under 12 columns), compact inside the border (box too short), else full.

Keys: `ui/keys.rs` holds every dashboard-wide key in one table (`BINDINGS`): what help prints, the footer hint and its rank, and the key the palette presses. `local_keys` lists what the focused panel's kind answers, for help; a kind with keys of its own adds an arm. Reserved keys for spec actions are `q r R ? j k h l z : / @`; `m` is a convenience a spec action can take. `ui/commands.rs` is the command palette: a small subsequence matcher (word starts and runs score higher; nucleo is MPL, so it is reference only), panels, actions and the table's keys as matches, and running a match by replaying its key through `Dash::key`.

Freshness: `ui/fresh.rs` turns a panel's source state into words (`Fresh`: a long and a short form, a colour role, whether values dim). Stale is 2x a live source's interval or 1x `stale_after`; bad is 5x. `corner_marks` places the panel's top-right marks by importance: a warning, the zoom and motion's blocked mark may shorten the title to 8 characters; a ping and a plain age only take free room. Dimming sets `DIM` on the panel's inner area before its content draws, so content keeps it without each kind knowing.

Markdown: `ui/markdown.rs` draws a `text` panel line by line with no dependency (pulldown-cmark would be MIT, but a small subset needs no crate). One screen line per source line keeps natural heights and scrolling exact. Inline markup is a scanner over chars: a `_` inside a word stays (snake_case), a `*` before a space stays (`2 * 3`), and a link keeps its address in sight for captures.

Pages: `ui/pages.rs` makes the frame's `Tab` list: the spec's `[[page]]` blocks, or automatic pages from 40 columns once over a third of the panels would be out of sight (greedy, in order, each page fits with nothing folded and nothing cut from the strip). `plan_of` runs the pure layout on a page's panels and maps the plan back to panel numbers, so `layout.rs` knows nothing about pages. The page on show follows the focus when the focus moves off it.

Inspector: `ui/inspect.rs` draws `Popup::Detail` when it carries a panel (the toast log has none and keeps the plain popup). `c` returns `Effect::Copy`; the event loop calls `copy`, which writes OSC 52 and also pipes to `pbcopy`, `wl-copy` or `xclip`, because many terminals (Rex included) ignore OSC 52. The status says "copied" only when a local tool took it.

Look: rounded borders, the accent border on the focused panel, a needle spinner per refreshing panel, a three-row half-block digit font for KPIs (ours, about 40 lines; `tui-big-text` pulls in proc-macro crates for one feature), numbers right-aligned in bars and tables, and the exact value of whatever is hovered or selected on the panel's bottom edge.

Mouse: crossterm capture with any-motion tracking and focus events. `draw` records hit regions in screen coordinates (panels, items, buttons, popup buttons) and `hit_at` reads them, so hit-testing is tested on `TestBackend` exactly as drawn. A click focuses and selects, a double-click (400 ms) opens details, the wheel scrolls the table or list under the pointer and never moves the selection (`ui/scroll.rs`: the loop drains every queued event before one draw, a gesture latches to one target and axis for 150 ms, and one `step` rule sizes every scroller's move), and clicks outside a confirm are ignored rather than taken as an answer. A panic hook releases mouse capture before the terminal is restored.

## Crates and licences

| Crate | Licence | Use |
|---|---|---|
| rmcp 3.12 (client, server, child-process, streamable-http-client-reqwest) | Apache-2.0 | MCP client and the test server |
| ratatui 0.30, crossterm 0.29 | MIT | Drawing and input |
| a2ui-tui / a2ui-base 0.3.1 | MIT | A2UI renderer (see above) |
| toml 1 (std, parse, serde) | MIT / Apache-2.0 | Dashboard specs and theme files |
| tokio, serde, serde_json, clap, base64, anyhow | MIT / Apache-2.0 | Plumbing |

Toolchain: Rust 1.100.1 via `rust-toolchain.toml` (ratatui 0.30.2 and rmcp need 1.88+; the default here is 1.86). Debug builds without debuginfo to save disk.

## Deferred (also in `docs/TODO.md`)
App HTML in terminal-browser via ext-apps `/app-bridge`; Ratatui `Chart`/`Sparkline` for series in single views (dashboards have them); OAuth for remote servers; ratatui-image and tachyonfx polish; argument forms from `inputSchema` (v1 takes `--args JSON`).
