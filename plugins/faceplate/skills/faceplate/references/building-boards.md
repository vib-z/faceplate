# Building a board

The full spec is `docs/DASHBOARDS.md` in the faceplate repo. This page is the short version.

## A minimal board

```toml
title = "My first board"
stale_after = "10m"

[[source]]
id = "stats"
file = "stats.json"            # JSON, or a pipe table

[[panel]]
title = "Signups today"
source = "stats"
kind = "kpi"
value = "signups"

[[panel]]
title = "Signups by day"
source = "stats"
kind = "bar"
label = "days[].day"
value = "days[].n"
```

Paths read into the source's result: `a.b` is a field, `rows[].x` is a field of every item in a list.

## Sources

- `file = "data.json"`: read, never written. Relative paths are from the spec's folder, and for a saved board that is the library folder, so `dash save` breaks them unless the data sits there too. Write paths in full for a board you will save. A file whose name looks like it holds a secret is refused; that is a filename check only.
- `exec = ["program", "arg"]`: run with no shell, no stdin and a 20 second limit, from the spec's folder. It must only read. It runs only after the user's y/N for that exact program, arguments and folder. A program or argument named like a writer is refused, but that is a name check, not a sandbox.
- `command = ["server", "args"]` with `tool = "name"` starts a local MCP server over stdio only after the owner confirms the resolved program, arguments and folder. An `exec` approval cannot authorise a server. `url = "http://..."` with `tool` connects over HTTP without a startup prompt. Either source calls only tools marked `readOnlyHint: true` by the server. Verify that you trust the server before connecting.
- `connector = "Name"` with `tool = "name"` uses the local `claude -p` client. The user confirms each connector and tool once. Refreshes can cost money.
- `builtin = "agents"` reads local Claude Code and Codex sessions after confirmation for the board's spec path. The reader accepts `since` and `refresh_every`. Session data stays out of the dashboard cache.
- `args = { ... }` supplies tool arguments. Set `refresh_every` on a source or as a board default for periodic reads. Connector intervals have a five-minute minimum. Without an interval, check `stale_after` before assuming data is current.

Prefer a synthetic result when designing panels. An explicit `faceplate connect -- SERVER ARGS` starts that program without the board's startup prompt.

## Panel kinds, by the question they answer

- How much: `kpi`, `stat_card`, `scorecard`, `gauge`, `radial`, `bullet`, `meter`, `quota`, `token_meter`, `odometer`.
- Over time: `line`, `area`, `share_area`, `combo`, `column_chart`, `sparkline`, `level`, `candles`, `calendar`, `heatmap`, `multiples`, `bump`, `timeline`, `uptime`, `changelog`.
- Compare and compose: `bar`, `diverging_bar`, `range_bar`, `stacked`, `grouped`, `waterfall`, `pie`, `waffle`, `treemap`, `icicle`, `sankey`, `funnel`, `histogram`, `boxplot`, `scatter`, `radar`, `map`, `globe`, `routes`.
- Rows: `table`, `list`, `tree`, `badges`, `text` (Markdown), `inspect` (a JSON tree), `image`, `a2ui` (the UI an A2UI source describes, with buttons bound to `[[action]] on = "<name>"`).
- Markets: `orderbook`, `depth`, `trades`, `tape`, `candles`.
- Work in motion: `flow`, `progress`, `steps`, `stepper`, `jobprogress`, `status`, `heartbeat`, `queue`, `transfer`, `countdown`, `clock`, `agenda`, `marquee`, `carousel`, `beam`, `orbit`, `typewriter`, `toggle`, `listening`.
- People and agents: `agents`, `needs`, `approvals`, `tasks`, `kanban`, `log`, `calls`, `feed`, `notifications`, `reasoning`, `thread`, `alert`, `checks`, `diffstat`, `diff`.
- One panel, several views: `tab_group`, `metric_tabs`. `[[filter]]` adds chips whose choice a source reads as `{filter.<id>}`.

`faceplate dash gallery` shows every kind on made-up data, and `docs/GALLERY.md` has each one's spec and what it draws at three sizes.

## Layout

- `size`: `small` (a quarter), `medium` (a third), `large` (a half) or `full`.
- `priority = 1` keeps a panel on screen longest when space runs out; `3` folds first.
- `[[page]]` groups panels into tabs.
- Boards are minimal by default: only the content shows until the pane has focus or the user clicks. `chrome = "always"` in the spec keeps the frame.

## Check before you hand it over

For a static review, check `faceplate dash --help` first. On source builds implementing `--inspect`, use `faceplate dash --inspect board.toml` to read declarations without loading sources. This cannot establish approval or successful execution. If unsupported, review the TOML directly.

Run these only when the user has authorised the source reads. `dash check` reads unseeded files and can run confirmed commands and custom session readers. It skips unconfirmed reads and uses cached or seeded data for MCP and connector tools. A seed replaces just that source for the check. Look for missing results even on exit code zero. A seeded pass verifies the mapping against the sample only. The print commands can refresh sources, including HTTP tools.

```sh
faceplate dash check board.toml                       # every panel must say ok
faceplate dash check board.toml --seed stats=stats.json   # stand in for a source you cannot call here
faceplate --print --width 60 dash board.toml          # see it narrow
faceplate --print --width 160 dash board.toml         # and wide
```

A board should read without colour: numbers printed, states as a glyph and a word. Leave a `[theme]` out unless the user asks for one; faceplate uses the terminal's own colours.
