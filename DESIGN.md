# rex-mcp-view: design

Show MCP tool results, MCP App tools included, as terminal UI in a Rex floating layer.

## Data flow

```
claude.ai connector result (JSON file / stdin) ─┐
                                                ├─> translate() ─> A2UI v1.0 messages ─> a2ui-base MessageProcessor
MCP server (stdio | streamable HTTP) ── rmcp ───┘    (pure, ours)                          │
          ^ advertises io.modelcontextprotocol/ui                                          v
saved view (~/.config) ── refresh: rmcp call | claude -p                 a2ui-tui SurfaceRenderer -> ratatui Buffer
                                                                                           │ theme::apply (owner tokens)
                                                                                           v
                                                    Rex floating layer (session.new_layer) or --inline in this pane
                                                    + OSC 7501 status (working / error / idle)
```

One binary, `mcp-view`:
- `render [FILE|-]`: a `CallToolResult` (or just its `content`) from a file or stdin.
- `connect -- CMD ARGS...` / `connect --url URL`: an rmcp client. Lists tools, resources, prompts; marks App tools; calls a tool on Enter.
- `save NAME ...` / `open NAME`: saved views that refresh (below).
- Without `--inline`, and when `$REX_BLOCK` is set, the process asks Rex for a floating layer in the window that holds `$REX_BLOCK` (`rex whoami --json` gives session and window; `rex api call session.new_layer`) that runs the same command with `--inline`, prints the layer and block ids, and exits. stdin input is copied to a temp file first, because the layer has no stdin. `--focus` defaults to `auto`, the rule from rex-tui-kit's agent-board: the layer takes keyboard focus only when `$REX_BLOCK` is the focused block of the session's active window (`session.view`), i.e. the owner launched it from where they type; otherwise it opens without focus. `--focus=true|false` forces it; agents pass `--focus=false`. `rex::auto_focus` is unit-tested.
- `--print` (or stdout not a TTY): draw once to a plain-text buffer and print it. This is the non-interactive mode.

## Renderer: `a2ui-tui` 0.3.1 + `a2ui-base` 0.3.1 (Liangdi/a2ui, MIT), pinned `=0.3.1`

`a2ui-base` is the published crate pinned `=0.3.1`. `a2ui-tui` 0.3.1 is vendored in `vendor/a2ui-tui` (via `[patch.crates-io]`) with one Cargo.toml change: every ratatui-image 11.x release enables `chafa-dyn` by default, which needs system libchafa, so the copy sets `default-features = false, features = ["crossterm","image-defaults"]`. Source files are unchanged; LICENSE and VENDORED.md keep the credit. Drop the copy once upstream makes chafa optional.

| Candidate | Verdict |
|---|---|
| **Liangdi/a2ui** (`a2ui-tui`, `a2ui-base`) | **Chosen.** Published on crates.io, Ratatui 0.30, all 18 basic components, v1.0 message processor, measure + `render_scrolled`, focus and key dispatch. No build scripts. Quiet since July, so we pin it. |
| seago/a2ui-rs | Not on crates.io (git dep or copy), 2 stars; we would own its upkeep. |
| chainyo/a2ui-rs | Active and Apache-2.0, but headless: no Ratatui renderer, so we would write one. |

What reading its code found, and what we do about it:
- Colours are hard-coded ANSI names (Cyan headings, DarkGray borders, Yellow focus). No theme hook, so `theme::apply` remaps the finished buffer: Reset/White -> ink, Black bg -> paper, DarkGray -> line on box-drawing cells and muted elsewhere, Gray -> muted, Green -> done, Yellow -> blocked, Red -> error, Cyan/Blue -> working (accent), Magenta -> idle. No fork needed.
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

## Crates and licences

| Crate | Licence | Use |
|---|---|---|
| rmcp 3.12 (client, server, child-process, streamable-http-client-reqwest) | Apache-2.0 | MCP client and the test server |
| ratatui 0.30, crossterm 0.29 | MIT | Drawing and input |
| a2ui-tui / a2ui-base 0.3.1 | MIT | A2UI renderer (see above) |
| tokio, serde, serde_json, clap, base64, anyhow | MIT / Apache-2.0 | Plumbing |

Toolchain: Rust 1.100.1 via `rust-toolchain.toml` (ratatui 0.30.2 and rmcp need 1.88+; the default here is 1.86). Debug builds without debuginfo to save disk.

## Deferred (also in `docs/TODO.md`)
App HTML in terminal-browser via ext-apps `/app-bridge`; Ratatui `Chart`/`Sparkline` for series; OAuth for remote servers; ratatui-image and tachyonfx polish; argument forms from `inputSchema` (v1 takes `--args JSON`).
