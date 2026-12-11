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
- `command = ["server", "args"]` and `tool = "name"`: a local MCP server over stdio. `url = "http://..."` with `tool` for streamable HTTP. No prompt: the tool is called only if the server marks it `readOnlyHint: true`, and declined otherwise.
- `connector = "Name"` and `tool = "name"`: a claude.ai connector, called through one `claude -p` run limited to that tool. The user confirms each connector and tool once. Each refresh costs a Claude call, so keep `stale_after` long.
- `args = { ... }` passes arguments to a tool. `refresh_every = "2s"` makes a file or exec source live; others refresh when `stale_after` passes.

To learn a tool's result shape before writing panels, call it once and save the result, or browse it with `faceplate connect -- SERVER ARGS`.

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

```sh
faceplate dash check board.toml                       # every panel must say ok
faceplate dash check board.toml --seed prs=prs.json   # stand in for a source you cannot call here
faceplate --print --width 60 dash board.toml          # see it narrow
faceplate --print --width 160 dash board.toml         # and wide
```

A board should read without colour: numbers printed, states as a glyph and a word. Leave a `[theme]` out unless the user asks for one; faceplate uses the terminal's own colours.
