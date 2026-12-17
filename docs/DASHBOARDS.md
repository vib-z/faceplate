# Dashboards

A dashboard is one TOML file: the MCP tools to call, the panels to draw from their results, and the actions you may run. Put it in `~/.config/faceplate/dashboards/NAME.toml`, then:

```sh
faceplate dash --inspect NAME # read the plan without fetching data (source build)
faceplate dash NAME           # open it in a pane beside you
faceplate dash check NAME     # test panels with data, including fresh local reads and approved commands
faceplate dash check NAME --seed calendar=result.json   # dry-run on a result you already have
faceplate dash save NAME FILE # check a spec, then keep it in the library (- reads stdin; --replace overwrites)
faceplate dash gallery        # every panel kind on made-up data (docs/GALLERY.md); recipes/ has 33 ready dashboards
faceplate dash                # the library: pick one to open, q in it comes back (a plain list when piped)
faceplate --json dash NAME    # for agents: every panel's data as JSON, stale sources refreshed first
```

Ready sources for Vercel, PostHog, Wispr Flow, Google Calendar, Linear and Gmail are in [RECIPES.md](RECIPES.md).

## Inspect an unfamiliar board

From a source build, run `./target/debug/faceplate dash --inspect gallery/herdr.toml`. You can also pass a saved name, including `inspect`. Add `--json` before `dash` for the same [plan as JSON](AGENTS.md#inspect-before-opening).

Inspection validates the TOML and lists sources, refresh intervals, panels and actions. It reads no source data, starts no commands or servers and leaves caches and saved boards alone. A board with no refresh timer can still fetch data when opened.

Review the original file before running it. The plan shortens paths and URLs, omits arguments and leaves approvals unchecked. It cannot establish safety. In particular, `dash check` can read local files and run previously approved commands.

## The spec

```toml
title = "Inbox"
stale_after = "30m"            # older results refresh on open and when you come back (s, m, h, d)
refresh_every = "5m"           # optional: live, refetch on this interval while it is open
chrome = "minimal"             # optional: always, minimal or none; unsaid, settings.toml decides (minimal); see Minimal chrome

[[source]]                     # one MCP tool call (or file = "...", or exec = [...]: see below)
id = "inbox"
connector = "Gmail"            # a claude.ai connector, or command = ["./server", "--flag"], or url = "http://host/mcp"
                               # command starts a server on your computer, from the spec's folder, after a yes (see Safety)
tool = "search_threads"
args = { query = "is:unread in:inbox", pageSize = 20, view = "THREAD_VIEW_SUMMARY" }

[[panel]]
id = "unread"
title = "Unread"
source = "inbox"
kind = "table"                 # kpi, bar, line, sparkline, pie, table, list, text, gauge
size = "full"                  # small (1/4 width), medium (1/3), large (1/2), full; on a wide pane (see Sizes)
priority = 2                   # 1 always shown, 2 (the default), 3 folds first in a small pane
columns = [
  { path = "threads[].messages[0].sender", title = "From" },
  { path = "threads[].messages[0].subject", title = "Subject" },
]

[[action]]                     # runs only from its key, after a y/N confirm
key = "d"
label = "Draft reply"
connector = "Gmail"            # or command, url, or source = "<source id>" to reuse its server
tool = "create_draft"
panel = "unread"               # the panel whose selected row fills {templates}
args = { replyToMessageId = "{messages[0].id}", to = ["{messages[0].sender}"] }
confirm = "Create a draft reply? It is saved, not sent."
```

Panel fields:

| Field | For | Meaning |
|---|---|---|
| `value` | all but text and table | the number (kpi, gauge, bar, line, sparkline) or the right-hand text (list) |
| `label` | bar, line, sparkline, pie, list | each item's name |
| `group_by` | bar, line, sparkline, pie; table | one item per distinct value, in first-seen order; a table gathers its rows under a header per value (see [grouped_table](#grouped_table)) |
| `agg` | kpi, gauge, grouped series, grouped table subtotals | `sum`, `count`, `avg`, `min`, `max`, `first`, `last` |
| `columns` | table | paths, or `{ path, title, format, priority, meter, spark, delta, range }`: see [Tables](#tables) |
| `max` | gauge | a number or a path |
| `warn`, `bad` | kpi, meter, level | a reading at or past the line takes the warn or bad tone and says so; a crossing pulses twice and posts a toast. `warn` above `bad` means low readings are the bad ones |
| `text` | text | Markdown: headings, lists, tasks, code, quotes, tables, links (below) |
| `format` | numbers | `number` (1,234.5), `int`, `compact` (1.2k), `money` ($1,234.50), `percent`; plus `prefix` and `suffix`. From 1e15 up, every format prints 1.0e30. A number too small for its places prints 4.0e-3, not 0, except in `int`. |
| `sort`, `limit` | series | `desc`, `asc` or `label`; keep the first N. A pie sorts `desc` and keeps 6 slices by default, folding the rest into Other |
| `id`, `size`, `height`, `color` | all | name for actions, width, rows, a colour for this panel |
| `priority` | all | 1 always shown, 2 the default, 3 first to fold when the pane is small |
| `key` | rows | the field that tells rows apart across refreshes when they have no `id` (`key = "name"`). A selection stays on its row when rows are added above it, change, or move. Without `id` or `key` it goes by the kind's own identity (a tree's path, a tool call's id), else the whole row. When its row is gone it falls to the next row that stayed, else the one before. When no row stayed, focus keeps its place but nothing is picked: an action on the panel asks for a fresh pick first |

Without `agg`, a path that ends at the rows counts them (`events[]`), a path into rows sums (`data[].amount`), and a path with no `[]` takes the value.

A pie is a donut with a legend of names, values and shares. When the panel is narrow the legend drops the share first, then the donut, before it cuts a name. Under five rows a donut cannot be read, so the pie draws as a composition bar: one bar split into its parts, each in its own fill (`█ ▓ ▒ ░`) as well as its colour, with the names and shares underneath (`█ info 61%  ▓ debug 21%  +2 more`). Give a pie `height = 4` to get the bar on purpose.

### Tables

The header stays put while the rows scroll. Number columns sit at the right edge, and long text ends in `…`.

```toml
columns = [
  { path = "agents[].label", title = "Agent" },
  { path = "agents[].last_line", title = "Last line", priority = 9 },
  { path = "agents[].cost_usd", title = "Cost", format = "money", meter = true },
]
```

- `meter = true` draws a bar in eighths beside the number, scaled to the column's largest value. The number is always printed too.
- A spark table, after Tremor's spark charts in tables: `spark = "rows[].history"` draws each row's series after the number as a sparkline of its last eight points, on the row's own low to high, with the last point marked. `delta = true` reads the number as a change and writes it `▲ +2.4%`, `▼ −1.2%` or `■ 0%`, in the good, bad or muted role; a change its format would round to nothing reads `▲ <1` (an integer column) or in full, `▲ +1.0e-4%`, never `+0`. `range = true` draws a small `├──●┤` for where the number sits in the row's series, or in the column's low to high without one. A narrow table drops the range, then the spark, before it drops a column. Sorting by a delta column sorts by the number. A point that is null or no number is a gap: it keeps its place, drawn blank (`▁ ▆█ ▃`). Hover a row for each series' first, low, high and last, and how many gaps; `--json` adds the series as `series` by column title, a gap as `null`. The one-line form ends in the selected row's spark: `6 rows · BTC · 62,874.87 · ▲ +6.6% ▁▂▅▅█`. **Motion**: in, the header draws, then the rows arrive top down over half a second, each spark tracing left to right as its row lands. Update: a changed cell goes bold from its first changed digit for 300 ms, the `▲`/`▼` stays, a spark shifts by its new point, and rows keep their place unless you sorted. Attention: none of its own. Rest: rows, sparks with the last point marked, and changes with their glyphs.
- A data table, after shadcn's data table and its tasks example: `facets = ["Status", "Priority"]` (column titles or paths) puts a toolbar over the table with a chip per value and its count, `Status ✓ done 25  ○ todo 19  ◐ working 16 · Priority medium 27`, most first, with a state glyph when the value is a state word. `f` steps through the chips and filters by one, a click on a chip does too. Click the same chip again, or press Esc, to clear it. A chip is one value as written: −5 and 5 are two chips, and so are the number `1` and the text `"1"`, which then show as `1` and `"1"`; only the glyph drawn before a state word is left out of a chip's text. A chip you pick stays on its value as typed: when a refresh brings a look-alike (the number `1` beside your `"1"`), your chip turns to `"1"` and still keeps the same rows. The counts follow the `/` text filter. `select = true` adds a tick box per row: space ticks the selected row, `a` ticks every row shown (or none), `Y` copies the ticked rows as tab-separated text with a header, and Esc clears them. A tick belongs to its record: the row's `id` (or `key`, `uuid`) as written, so `1` and `"1"` are two records, and a ticked row keeps its tick when its other fields change. A row without an id is known by all of its fields, so two equal rows are still two, and an edit makes it a new, unticked row. With `group_by`, a group's header is not a record: it has no box, and the count, `a` and `Y` take the records the filters keep, those in folded groups included. The footer reads `3 of 68 selected` (of the rows the filters keep), the keys of any action on the panel, and the page, `1–13 of 68 · page 1/6`; PgUp and PgDn go a whole page, to its first row, so every page is one the footer names, the last included. When the arrows leave the view between pages, the footer gives the range alone. `c` opens a column checklist, where space hides or shows a column. The one-line form adds ` · 3 selected · Status: done`. `--print` draws the first page with the toolbar and footer; `--json` gives every row the filters keep. **Motion**: in, the toolbar and header draw, then the rows arrive top down. Update: a changed cell goes bold from its first changed digit and a chip whose count moved goes bold, both for 300 ms; ticking is immediate. Attention: an action's confirm is the board's usual y/N. Rest: rows, chip counts, and `3 of 68 selected`.

```toml
[[panel]]
title = "Watchlist"
source = "prices"
kind = "table"
columns = [
  { path = "symbols[].symbol", title = "Symbol" },
  { path = "symbols[].last", title = "Last", format = "number", spark = "symbols[].trend", range = true },
  { path = "symbols[].change_percent", title = "Change", format = "percent", delta = true },
]
```

- `priority` decides which columns stay when the panel is narrow. Higher numbers go first; without it a column's number is its position, so columns go from the right. The header shows how many are hidden (`+2`), and the details (Enter) still show them all.
- `s` sorts by the first column, then turns it around, then moves to the next column. After the last, the source's order comes back. Click a header to sort by that column. The second click turns it around. The third brings back the source's order. Numbers sort high to low first, text A to Z, names with numbers in number order (`web-2` before `web-10`), and empty cells always last. Whole numbers compare exactly, so `9007199254740993` sorts after `9007199254740992`. A comma in a number is a thousands separator only, in groups of three (`1,204.5`): `2,5` is text, not 25, and so are `1,2e3` (commas group digits in threes, and only before the point and any exponent), `NaN` and `inf`; text in a number column sorts after the numbers whichever way it runs. The header marks the column with `▲` or `▼`.
- `/` filters the focused table or list: type, and only rows containing the text (in any column, any case) stay. Enter keeps the filter, Esc clears it. The bottom line shows the filter and how many rows match (`/ web  3 of 12`).

## Files and commands

A source can read a file or run a command instead of calling a tool. Either is read like a tool's text: JSON, or text the mapping reads (pipe tables become rows).

```toml
[[source]]
id = "orders"
file = "data/orders.json"      # relative to this spec's folder; ~ is your home

[[source]]
id = "prs"
exec = ["gh", "pr", "list", "--json", "number,title,author"]
```

- `file` is read again on every refresh. A missing or unreadable file shows its error in the panel, and the last good data stays.
- `file` reads the file you name, and follows links: the spec is yours. The file a link leads to is checked like the name you wrote, so a link to a name that looks like it holds a secret is refused. Only a regular file is read; a pipe or a device is refused at once, without waiting on it.
- `exec` runs the program directly, never through a shell, from the spec's folder, with no input. It has 20 seconds; after that it is stopped. Its stdout is the data. When it exits with an error, the panel shows the end of its stderr.
- A file or a command's output is read up to 8 MB. Past that the panel says so, and a command is stopped.
- `exec` only reads. A command that looks like it writes is refused when the spec loads: programs such as `rm`, `mv`, `cp`, `tee`, `kill` or `sudo`, and any word such as `push`, `delete`, `create`, `apply`, `post` or `run` (`--method=POST`, `-XPOST` and a group such as `-sXPOST` count too). The spec file is yours: anything it runs, you wrote.
- A file or command source takes no `connector`, `command`, `url`, `tool` or `args`, and an `[[action]]` cannot reuse it.
- `builtin = "agents"` is faceplate's own reader of the Claude Code and Codex sessions on this machine. It takes no path. `faceplate agents` is the board built on it: see [AGENTS-BOARD.md](AGENTS-BOARD.md).
- `dash check` reads files and runs confirmed commands fresh, so a spec of local sources checks with no `--seed`. A command you have not confirmed is not run (see Safety).
- `dash save` copies the spec into the library folder, and relative paths then start there. Give `~/...` or absolute paths for files kept elsewhere.

## Live refresh

`refresh_every = "5s"` on the dashboard refetches every source on that interval while the dashboard is open; a source's own `refresh_every` wins. Live fetches run in the background: keys, the mouse, drawing and actions carry on, and a fetch of one source never starts while the last is still running. The header shows `○ live · 5s`; for a second after live data lands, the dot fills: `● live · 5s`. A failed fetch never fills it. A failed fetch keeps the last good data, shows the error in the panel's caption, and tries again on the next interval.

Every panel with a source says how fresh it is in its top-right corner: `just now`, `20s ago`, `3m ago`. From twice its source's interval (or the dashboard's `stale_after`, for a source that is not live) it says `stale 3m` in the warn role and its values dim. From five times it says `✕ stale 12m` in the bad role. While a refresh you asked for runs, the needle and `refreshing` sit there; after a failed fetch, `✕ failed · R retries`. The data stays on screen through all of it. A one-line summary ends with the short word: `stale`, `✕ stale` or `✕ failed`. A panel with no data and a failed source says so in its middle: `✕ refresh failed`, the reason (the home folder as `~`, wrapped between words and after a `/`), and `R retry · r all`; its corner says only `✕ failed`. A panel that has never fetched says `○ no data yet` and `r refresh`; one whose data holds no rows says `∅ nothing to show`.

Connector sources refresh through a `claude -p` run that costs money, so they never refresh faster than every 5 minutes, whatever the spec says. A connector tool you have not confirmed as read-only never refreshes on a timer: press `r` once to be asked.

A KPI's change line (`▲ +12 (+8.1%) since last change`) compares with the last result that differed, so it holds between live refetches until the data moves again.

In `--print` and `--json`, a live source counts as stale once it is older than its interval.

## Motion panels

Thirteen more kinds show work in flight. Each one reads as text: a glyph plus the data's own word, a number or a time, never colour alone. `gallery/motion.toml` shows every kind on the frozen sim feeds in `gallery/data`; run `python3 gallery/sim.py --watch gallery/data` beside it to see them move. `docs/GALLERY.md` has captures of each kind at three sizes.

| Kind | Shows | Fields |
|---|---|---|
| `progress` | a bar per item; a finished line becomes `✓ name 3.1s` | `value`, `max`, `label`, `elapsed` |
| `steps` | a checklist: `✓` done, a moon for how far, `○ pending` | `label`, `value` (a 0-1 fraction or a state word), `elapsed` |
| `meter` | a bar that takes the warn or bad role past `warn` and `bad` and says so | `value`, `max`, `label`, `warn`, `bad` |
| `heartbeat` | one heartbeat pulses while fresh; rows show a shade that fades with age (`█ ▓ ▒ ░`) and the age; `○ stale 2h` once stale | `value` (a time, or an age in seconds), `label`, `stale` (default 5m) |
| `status` | Rex's state words: `✓ done`, `◐ working`, `▲ blocked`, `○ idle`, `✕ error`, `· unknown` | `value` (the state word), `label` |
| `queue` | a row of dots with its count, rate and drain time | `value` (backlog), `rate` (per second), `label` |
| `transfer` | up fills left to right, down right to left | `up`, `down`, `max` |
| `level` | the latest samples as columns in eighths, newest on the right | `value` (a series), `warn`, `bad`, `limit` |
| `tape` | a ticker tape of symbol, value and change | `label`, `value`, `delta` |
| `countdown` | a ring of twelve dots and the time left; `overdue 3m` after | `value` (a due time, or seconds left), `max` (the span, such as `"25m"`) |
| `typewriter` | text whose new part types itself in | `value` or `text` |
| `toggle` | a switch and the word `on` or `off` for each named state, such as a feature flag | `label`, `value` (a bool, a number with 0 as off, or a word such as `enabled`) |
| `listening` | a recording's bars, as tall as its level, with `● recording 0:42` or `○ idle` | `value` (a level: a 0-1 fraction, of `max`, or a percent; or a word or bool), `elapsed` (seconds so far, or the start time) |

Without `label`, the panel shows one item for the whole result, larger. `agg` on progress, meter, queue or transfer also makes one item. Times are ISO 8601, Unix seconds or milliseconds; ages and spans are seconds, or text such as `"90s"`, `"4m"` or `"2h"`. A status word that is not one of Rex's maps to the closest (`succeeded` is done, `needs input` is blocked, `queued` is idle) and is still printed as written.

```toml
[[panel]]
title = "Build jobs"
source = "ci"
kind = "progress"
label = "jobs[].name"
value = "jobs[].done"
max = "jobs[].total"
elapsed = "jobs[].took"         # seconds; a finished line shows it

[[panel]]
title = "Cores"
source = "system"
kind = "meter"
label = "cores[].name"
value = "cores[].usage"
max = 100
warn = 70                       # warn above bad means low readings are the bad ones
bad = 90

[[panel]]
title = "Services"
source = "system"
kind = "heartbeat"
label = "services[].name"
value = "services[].seen"       # when it last pinged
stale = "1h"

[[panel]]
title = "Agents"
source = "fleet"
kind = "status"
label = "agents[].name"
value = "agents[].state"

[[panel]]
title = "Queues"
source = "system"
kind = "queue"
label = "queues[].name"
value = "queues[].backlog"
rate = "queues[].per_sec"

[[panel]]
title = "Sync"
source = "system"
kind = "transfer"
up = "sync.sent"
down = "sync.received"
max = "sync.size"

[[panel]]
title = "Requests a second"
source = "system"
kind = "level"
value = "requests[]"
warn = 240

[[panel]]
title = "Markets"
source = "quotes"
kind = "tape"
label = "quotes[].symbol"
value = "quotes[].price"
delta = "quotes[].change"       # optional: else the change since the last fetch

[[panel]]
title = "Focus timer"
source = "schedule"
kind = "countdown"
value = "focus.ends"
max = "25m"

[[panel]]
title = "Notes"
source = "work"
kind = "typewriter"
value = "notes"

[[panel]]
id = "flags"
title = "Flags"
source = "app"
kind = "toggle"
label = "flags[].name"
value = "flags[].on"

[[action]]                      # space on the panel asks to run it
key = "t"
label = "Flip flag"
panel = "flags"
exec = ["./flags", "set", "{name}", "{to_word}"]
confirm = "Flip the selected flag?"

[[panel]]
title = "Voice note"
source = "recorder"
kind = "listening"
value = "take.level"            # null while it is not recording
elapsed = "take.seconds"
```

A toggle only shows and asks. Space on a focused toggle panel runs the action whose `panel` is that panel, behind y/N; the action does the work, and the next refresh shows the switch move. Each toggle row also carries `{to}` (the bool a flip sets) and `{to_word}` (`on` or `off`) for the action to use. A spec action on space wins.

A listening item records while its value is a number, or a word or bool that means on (`recording`, `true`, `on`); null, `false` and words such as `idle` or `stopped` mean idle. Its time counts on from the fetch while it records.

### How the dashboard moves

Motion is stepped, under 3 Hz, and in the panel's own colour roles. Backgrounds stay the terminal's. A panel has at most one loop, in its title, and its rows hold still, except where the motion is the message: an agent at work, and a recording.

- The dashboard draws only when something changed: data, a key or the pointer, a resize, a running animation, or a second that moves an age or a countdown. A frame that matches the screen is not written, so an idle dashboard writes nothing. Each frame it does write is one synchronized update, so it appears whole.
- A refresh shows the needle `⠒⠤` in the header and the panel title.
- A chart draws in once, in 500 ms, when its first data arrives and when the board opens on data it already had. Lines, sparklines, scatter dots, candles, small multiples, timelines and uptime cells trace in left to right; the axes, their numbers and a threshold stand from the first frame. A scorecard's bars and a gauge grow from their baseline, a gauge's dial sweeps up from its left end, a pie sweeps clockwise from twelve o'clock in 24 steps, and waffle cells fill in reading order. Histogram, stacked and grouped bars grow from their baseline, funnel stages widen from their centre, treemap tiles arrive one a step, largest first, and a flow draws in left to right. A bar chart's bars grow from their baseline one after another, top first; an area traces in left to right on standing axes; a bullet's bars grow on standing bands, and each target lands once its bar is whole. A heatmap and a calendar develop: every cell is there from the first frame and its shade deepens a step a frame, so light cells finish first and the darkest last. A KPI's big digits roll up from zero as an odometer's do, each in its own place, and its change line comes once they land. A tape's entries arrive left to right, each in its place. A map's places land one a step, the selected place first and then the highest, each with its name where it rests; the land and the summary stand. Every word and number is final from the first frame.
- New rows in a list, table, log, feed, thread or motion panel arrive one a frame, top down, within eight frames. Rows already there keep their place. On first data, and when the board opens on data it already had, a list and the people and agents kinds (agents, tasks, approvals, alert, checks, needs, kanban, thread, diff stat, job progress, inspect, diff) cascade every row in the same way. So do the rows of progress, meter, heartbeat, status, queue, transfer, countdown and toggle, while progress, meter and transfer bars grow from their baseline. An agenda's events arrive the same way beside a month grid that stands from the first frame, and a text panel's lines appear top down in 500 ms. A kanban's cards arrive a row at a time across its lanes, and a job's progress bar grows from its baseline as its steps arrive. The rows of a log, a feed, steps, calls and quota cascade in the same way.
- A `status` row that says working and has no value to show thinks: three dots roll, `●•·`. Reduced motion shows `◐`.
- A flipped switch moves its knob across in four steps.
- A recording's bars rise and fall three times a second, as tall as its level.
- A KPI, a meter reading or a level's newest sample that crosses into warn or bad shows reversed twice in two seconds, then stays bold beside its word, and a toast says so. Only the crossing pulses: a reading already past the line stays bold and still.
- A running progress row shows its pace once a second result has come: `~3m` left at the rate between the last two results, counting down between fetches, or `stalled` once nothing has moved for 30 seconds. A single progress panel says `about 3m left` or `stalled 2m`.
- A panel whose data changes pings once in its title (`· ∘ ○ ◌`). A feed that changes on every refresh pings once, then stays quiet until ten seconds pass without a change.
- A KPI, a bar or a meter settles on its new value in eighths within 300 ms. So do a chart's shapes when its data changes: a gauge's bar and dial, pie slices, waffle cells, funnel stages, histogram columns, stacked and grouped bars, an area's bands and a bullet's bars. A bar that is new grows in from its baseline. The printed numbers are the new ones from the first frame.
- A changed price on a tape goes bold from its first changed digit for 300 ms. Its `▲` or `▼` stays until the next change. When over a quarter of the values change at once, none flash.
- Any panel's changed number goes bold from its first changed digit the same way. When over half of a panel's numbers change in one refresh, none of them flash, since that is a new picture and not news about one number. A single changed number always flashes.
- A step or status that turns done draws its check in once (`⠄ ⢄ ⢤ ⢼ ✓`).
- A panel with anything blocked breathes in its title: `▓ 1 blocked`. The confirm and read-only prompts breathe the same way while they wait for you.
- A panel with no data yet shows its shape in shade glyphs with a scan across it, and the word `loading`.
- Toasts say what finished, failed or now waits for you, and why a refresh failed. Each shows for four seconds in the top right corner. `@` opens the log of every toast so far.

`motion = false` at the top of a spec, or `FACEPLATE_REDUCED_MOTION=1` or `REDUCE_MOTION=1` in the environment, rests every animation on its still frame. New rows arrive at once, and a crossing goes straight to bold. Numbers, ages, countdowns and recording times stay live. Every `--print` snapshot is drawn still.

### Minimal chrome

Every board is minimal unless it says `chrome = "always"`, your [settings](#settings) say otherwise, or you print it. `chrome = "minimal"` at the top of a spec (`"hover"`, its first name, still reads), or `--minimal` on the command line for any board, keeps a board to its content while you are not using it. Every number, chart, bar, axis, legend, label and table stays exactly where it is. What hides is the chrome: the header (title, live status, refresh button), the page tabs, the footer (actions, shortcuts, pages), each panel's box, and the controls inside panels (range toggles, tab bars, filter chips, a metric strip's underline). A panel keeps its title as a dim label where its top border was, so a chart still has a name. Hidden chrome leaves its cells blank, so nothing moves when it comes back.

Chrome shows for about 3 seconds when a board opens, then fades, so you see what is there to reach for. After that, what shows it is the `reveal` setting:

- `click` (the default): while the pane has focus, from the terminal's FocusGained to its FocusLost, and for 5 seconds after a click or tap. Moving the mouse shows nothing. A terminal that reports no focus (a phone) gets the 5 seconds after a tap only.
- `hover`: for 2 seconds after the mouse last moves (terminals report no mouse leave, so the timeout is the leave). Focus and clicks do not show or hold it, and a click acts at once.
- `both`: either of the above.

In every mode chrome shows for 5 seconds after a key, and while a popup, the palette, help, the inspector, a filter prompt, a filter menu or a confirm is open.

While it shows, the panel under the mouse (else the focused one) has its full box and the others dim boxes, so the grid reads without every frame competing. Losing focus hides it at once. With click or both, when chrome is hidden a tap or click only reveals it and does nothing else, as on a video player; the next one acts. A click on a `.md` link is the exception: it opens the reader at once. A tap on empty space while it shows hides it. Only a real FocusGained counts as focus, so a phone, which reports none, never keeps chrome up for good. Keys always act, and show chrome as they do.

On a board of several panels each panel keeps a faint `·` where its box's top-left corner was, so big boards stay apart at rest.

Trouble never hides: a failed or stale source and a blocked panel keep their mark in the panel's top-right corner, and a panel that cannot draw says so in its body.

Chrome fades through dim over 300 ms each way; `FACEPLATE_REDUCED_MOTION=1` (or `motion = false`) shows and hides it at once. `chrome = "none"` never shows it, apart from the trouble marks; every key still works and `?` still opens help. `--print` draws a board that asks for minimal or none (by its spec, `--minimal` or settings.toml) as it looks at rest, and any other with its frames; `--json` and `--follow` are unchanged. `recipes/system.toml` uses it.

### Settings

`~/.config/faceplate/settings.toml`, beside `theme.toml`, holds your own defaults for every board:

```toml
[chrome]
mode = "minimal"   # "always" | "minimal" | "none"
reveal = "click"   # "click" | "hover" | "both"
```

A `~/.config/rex-mcp-view` folder from before the rename is moved to `~/.config/faceplate` on first run and left as a link. A missing file or key takes the default shown. A wrong key or value stops the board with a message naming it and what it may be (`chrome.reveal = "tap": use "click", "hover" or "both"`). There is no settings screen: edit the file.

The chrome mode comes from, first to last: `--minimal`, the board's own `chrome =`, settings.toml, then minimal. So a board that says `chrome = "always"` keeps its frames whatever your settings say. Reveal comes from `--reveal click|hover|both` for one run, then settings.toml, then click.

## Panels for people and agents

Seventeen more kinds show people and agents working together: who is busy, who waits on you, what they ran and what they changed. Each row reads as text, with Rex's glyph plus the data's own word (`▲ blocked`, `◐ working`, `✓ done`, `○ idle`, `✕ error`, `· unknown`), never colour alone. Rows keep the data's order, so nothing jumps while you read it. Instead, the title counts what needs you: `✕ 1 error · ▲ 1 blocked`.

These kinds need no paths. Each reads its rows from `items`, or else from the first list in the result. The keys in `fields` are role names. Each value is a path into the data for that role. The table lists each role and the data names it tries in order when you leave that role out.

```toml
[[panel]]
title = "Agents"
source = "fleet"
kind = "agents"
items = "panes"
# These keys are roles. The paths on the right name fields in each row.
fields = { label = "display_name", last = "latest_message" }
```

| Kind | Shows | Roles → default data names in order |
|---|---|---|
| `agents` | each agent's state, how long it has been in it, and what it last said; the one waiting longest | `label` → `label`, `name`, `title`, `id`<br>`state` → `state`, `status`<br>`since` → `since`, `updated_at`, `started_at`, `started`<br>`last` → `msg`, `last`, `message`, `last_line`, `title` |
| `needs` | a card per blocked or failed agent, longest wait first, with its question verbatim and the panel's action keys under it | `label` → `label`, `name`, `title`, `id`<br>`state` → `state`, `status`<br>`since` → `since`, `updated_at`, `started_at`, `started`<br>`question` → `question`, `msg`, `last`, `message`, `last_line`, `title`<br>`where` → `where`, `window`, `place`, `host` |
| `tasks` | a plan or checklist with owners and `7/10 done`; Markdown `- [x]` lines work as they are | `title` → `title`, `name`, `text`, `task`<br>`done` → `done`, `completed`, `checked`<br>`status` → `status`, `state`<br>`owner` → `owner`, `assignee`, `who` |
| `jobprogress` | one job's steps with times, `step 2 of 6`, a bar for the whole job, elapsed and ETA | `name` → `name`, `title`, `step`<br>`state` → `state`, `status`<br>`started` → `started`, `started_at`, `start`<br>`ended` → `ended`, `finished`, `finished_at`, `end`<br>`secs` → `secs`, `seconds`, `duration`, `elapsed`<br>`expected` → `expected`, `estimate` |
| `calls` | the commands and tools an agent ran: `✓ Ran cargo build  ok · 4.2s`, then the last three lines of output | `call` → `command`, `cmd`, `call`, `tool`, `name`, `toolName`<br>`verb` → `verb`, `action`<br>`status` → `exit`, `exit_code`, `code`, `status`, `state`<br>`secs` → `duration`, `secs`, `seconds`, `took`, `elapsed`<br>`output` → `output`, `stdout`, `result`, `tail`, `text`, `errorText`, `error`<br>`input` → `input`, `args`, `arguments`, `parameters`<br>`at` → `at`, `time`, `started`, `ts` |
| `log` | log lines with their level; follows the newest until you move up<br>Plain text lines work too. | `time` → `time`, `ts`, `timestamp`, `at`<br>`level` → `level`, `severity`, `lvl`<br>`text` → `msg`, `message`, `text`, `line` |
| `feed` | who did what, newest first, under day headings; `--json` gives each event's `at` in seconds and `at_ms` in milliseconds | `at` → `at`, `time`, `ts`, `timestamp`, `date`, `created_at`<br>`who` → `who`, `actor`, `user`, `author`, `by`<br>`what` → `what`, `text`, `message`, `action`, `title`, `event` |
| `thread` | a conversation, oldest first, under day headings; follows the newest | `who` → `who`, `from`, `author`, `sender`, `role`, `user`<br>`text` → `text`, `message`, `content`, `body`, `msg`<br>`at` → `at`, `time`, `ts`, `created_at` |
| `kanban` | cards in lanes; columns when wide, one lane with tabs when narrow<br>`lanes` sets the lane order. | `status` → `status`, `state`, `lane`, `column`<br>`title` → `title`, `name`, `text`<br>`owner` → `owner`, `assignee`, `who` |
| `approvals` | requests waiting on you, pending first, with risk and age | `what` → `what`, `title`, `request`, `action`, `summary`<br>`who` → `who`, `by`, `requester`, `agent`, `from`<br>`risk` → `risk`, `severity`, `level`<br>`at` → `at`, `asked`, `time`, `created_at`, `since`<br>`status` → `status`, `state` |
| `alert` | the open conditions, worst first, each with its level in capitals and how long it has been open | `severity` → `severity`, `level`, `status`<br>`message` → `message`, `msg`, `text`, `title`, `what`<br>`since` → `since`, `at`, `started`, `time` |
| `checks` | a grid of health checks: `✕ search down timeout` | `name` → `name`, `check`, `service`, `id`, `title`<br>`status` → `status`, `state`, `up`, `ok`<br>`latency` → `latency_ms`, `latency`, `ms`, `duration`<br>`last` → `last`, `checked`, `checked_at`, `at`, `since` |
| `quota` | usage against a limit: a bar, the percent with a word at 80% (`high`) and 100% (`full`), the amounts and when it resets | `name` → `name`, `label`, `title`, `metric`<br>`used` → `used`, `value`, `spent`, `current`, `count`<br>`limit` → `limit`, `max`, `budget`, `quota`, `total`, `capacity`<br>`unit` → `unit`, `units`<br>`resets` → `resets`, `reset_at`, `resets_at`, `reset` |
| `diffstat` | files changed with `+added −removed`; reads `git diff --numstat` output as it is | `path` → `path`, `file`, `filename`, `name`<br>`added` → `added`, `additions`, `insertions`, `plus`<br>`removed` → `removed`, `deletions`, `minus` |
| `diff` | a unified diff: file headers with counts, hunks, both line numbers, `+` and `-`<br>Reads text directly or tries `diff`, `patch`, `text` in an object. | None. |
| `inspect` | any JSON as a tree that folds | None. |
| `clock` | the time in large digits, other zones under it, or a countdown<br>`zones` shows other time zones. | `until` → `until`<br>`since` → `since` |

Where a motion kind is close, use the plainer one when it is enough:

- `status` lists state words. `agents` adds how long each has been in its state, its last message, the attention counts and actions on the selected agent.
- `steps` lists steps. `jobprogress` adds a bar and ETA for the whole job. `tasks` adds owners and reads Markdown checklists.
- `meter` is any number against a max with your own `warn` and `bad`. `quota` knows units (`124k of 200k tokens`, `$18.40 of $25.00`) and reset times.
- `approvals` is for requests an agent files. `needs` is for agents stuck on a question.

Any row that turns done, error or blocked raises a toast, as in the motion kinds. A panel narrower than 12 columns draws a tiny form: the most urgent glyph and one number, such as `✕ 1 error`. One row high, it draws a one-line summary. `gallery/agents.toml` shows every kind on made-up data, and `docs/GALLERY.md` has captures at three sizes.

### The Rex fleet

`faceplate rex-status --json` prints every pane in the Rex session as JSON: its label and block id, its Rex state word and message, when that state began, its window, title and program. `--others` leaves out the pane the dashboard runs in. `gallery/fleet.toml` builds the board on it with no pane named in the file:

```toml
[[source]]
id = "fleet"
exec = ["faceplate", "rex-status", "--json", "--others"]

[[panel]]
id = "needs"
title = "Waiting on you"
source = "fleet"
kind = "needs"

[[action]]
key = "m"
label = "Answer"
panel = "needs"
input = "Your answer (Enter submits it in that pane)"
exec = ["rex", "send", "--submit", "-b", "{block_id}", "{input}"]
confirm = "Send this answer to the pane?"
```

### Herdr terminals

`hc ls --json` lists the live terminals of a herdr-core server: each one's address (`t7`), name, program, folder, its `state` and, when its program reports one, its `status` word (`idle`, `working`, `done`, `blocked` or `error`). `gallery/herdr.toml` builds a board on it with no terminal named in the file. Blocked and failed terminals get a needs card; every terminal gets a row with its status and program. A terminal with no name shows its address, and one whose program reports nothing reads `unknown`:

```toml
[[source]]
id = "hc"
exec = ["hc", "ls", "--json"]

[[panel]]
id = "needs"
title = "Waiting on you"
source = "hc"
kind = "needs"
items = "terminals"
fields = { label = "name ?? address", state = "status", question = "agent", where = "cwd" }

[[action]]
key = "m"
label = "Answer"
panel = "needs"
input = "Your answer (Enter submits it in that terminal)"
exec = ["hc", "send", "--force", "{address}", "--", "{input}"]
confirm = "Send this answer to the terminal?"
```

`hc send` will not type into a blocked program without `--force`, so Answer passes it: you typed the answer and said yes to the exact command. On the terminals panel, `s` sends a message with `hc send` (no `--force`) and `i` runs `hc interrupt`. An answer that is only a write word such as `approve`, `stop` or `delete`, one that starts with `-` and holds such a word, or one that holds a word that looks like a secret such as `token`, is refused before the confirm. Add a word (`approve it`), or answer in the terminal with `hc attach`. hc lists no question text or time for a status, so the card shows the program and folder instead.

The board lists its own terminal too. Run these commands in an hc terminal or any shell that can reach the server:

```sh
curl -fsSLO https://raw.githubusercontent.com/vib-z/faceplate/main/gallery/herdr.toml
hc run --bg --name board faceplate --inline dash herdr.toml
hc attach board
```

### A job folder

`gallery/job.toml` shows a job folder of agent lanes: each subfolder with a `BRIEF.md`. It runs `gallery/job.py`, a small stdlib script. For each lane it shows the state of the Rex pane labelled after it (`charts`, or `night-charts`), whether it has a `REPORT.md`, an open `QUESTION*.md` (one whose name does not say `answered`) verbatim in a needs card, the newest commit of the worktree its brief names ("Worktree `path`, branch `name`"), and when anything in it last changed. The spec names no job. Give the folder in the environment, or add it after `job.py` in the spec:

```sh
FACEPLATE_JOB=~/jobs/<job> faceplate dash gallery/job.toml
```

### Actions that run a command

An action can run a program with `exec = [...]` in place of a tool. It runs without a shell, from the spec's folder, and has 20 seconds. `{field}` fills from the selected row, as in `args`. `input = "prompt"` asks for a line of text first and fills `{input}`. The text goes to the row selected when the prompt opened, which the prompt names. If a refresh removes that row before Enter, nothing is sent and a message says so. The y/N confirm shows the folder, the program's full path and every argument in quotes, with tabs, newlines, quotes, backslashes and every character that is not plain ASCII written as escapes (`\t`, `\u{200b}`, `\u{754c}`), so each character takes one visible cell. That is exactly what runs: a bare program name is found on PATH when the confirm opens, not again later. `y` works only once every line of the confirm has been on screen, in a window wide enough to draw every character of it. Scroll with ↓ or PgDn; a window too small to show it, or too narrow for a wide character, says so. `exec` stands alone: no `connector`, `command`, `url`, `source`, `tool` or `args` beside it. Values from the row or the input never act as options or programs:

- The program, the first word, cannot be a `{template}`.
- A filled-in value, from the row or typed, is checked before the confirm opens. It never names a secret, and an argument the spec left to a template is never a write word such as `delete`. A write the spec spells out itself is the action's own, and the confirm shows it.
- A value that begins an argument before any `--` cannot start with `-`. Put `--` before free text, as in `["rex", "send", "--submit", "-b", "{block_id}", "--", "{input}"]`; anything after it is text.
- A `{block_id}` must be a Rex block ID: `block:` then letters, digits and dashes.

A value that breaks a rule stops the action before its confirm, with a message.

### Keys in these panels

`/` filters the focused panel, Enter keeps the filter and Esc clears it. `f` pauses or follows a log, thread or call list, and End follows too. `w` wraps a log's long lines. `←` and `→` move between kanban lanes and fold an inspect tree. `[` and `]`, or `p` and `n`, jump between a diff's hunks. PgUp, PgDn, Home and End move as usual. `g` and `G` move as usual unless the board has an action on that key. The action wins on every kind. Space on a toggle panel flips the selected switch with the panel's action, behind y/N. A spec action on the same key wins over a panel's own key, and `?` lists the keys of the focused panel.

## For agents: `--json`

```sh
faceplate --json dash NAME          # same as --print --json
```

Prints the dashboard as JSON after refreshing stale sources, the way `--print` prints it as text:

```jsonc
{
  "title": "Shop, live",
  "updated": 1796524909,             // the oldest source's fetch time (Unix seconds), or null
  "age": "just now",
  "live_every": 5,                   // the shortest live interval in seconds, or null
  "panels": [
    { "id": null, "title": "Revenue", "kind": "kpi", "source_id": "orders",
      "data": { "value": 1196.0, "text": "$1,196.00" },
      "previous": 997.0, "caption": null, "error": null },
    { "id": "orders", "title": "Orders", "kind": "table", "source_id": "orders",
      "data": { "columns": ["id", "customer", "total"], "rows": [["A-1001", "Ana Lima", "$49.00"]] },
      "previous": null, "caption": null, "error": null }
  ],
  "sources": [
    { "id": "orders", "from": "file data/orders.json", "fetched_at": 1796524909, "age": "just now",
      "age_seconds": 0, "has_data": true, "freshness": "fresh", "refresh_every": 5, "error": null }
  ]
}
```

Each panel’s `source_id` names its source or is null for a panel without one. The source’s `age_seconds` counts whole seconds since its last successful fetch, with future timestamps counted as zero. Without a successful fetch, `has_data` is false and `age_seconds` is null.

The terminal and JSON use the same freshness rules. A manual refresh shows `refreshing`. A background fetch keeps the previous warning visible. A fetch error takes precedence over age and gives `failed`, even if `has_data` is true and panels still show the last good values. Otherwise a source without data is `missing`. A successful result starts `fresh`, becomes `stale` at twice `refresh_every` and `very_stale` at five times that interval. Without a live interval, the thresholds are `stale_after` and five times `stale_after`. JSON samples these fields at output. Age changes alone, including crossing a threshold, never trigger a `--follow` event.

`data` by kind: kpi `{value, text}`, gauge `{value, max, text}`, bar, line, sparkline and pie `{points: [{label, value, text, rows}]}`, table `{columns, rows}`, list `{items: [{label, detail}]}`, text `{text}`. `value` is the number to compute with; `text` is what a person sees. `previous` is a KPI's or gauge's number in the last different result. `error` is the panel's error, or `refresh failed: ...` when it still shows older data. `data` is null when there is nothing to show.

`faceplate --json --follow dash NAME` keeps running. It prints this as one line (`"event": "full"`), then a line with only the panels whose data or error changed (`"event": "change"`) each time a refresh changes them, until it is killed. Each panel carries `error`, what a person sees, and `source_error`, its source's latest failure, so a source that fails behind a panel already in error still makes a line. So does a source with no panel: that line lists every source and no panels. A picture panel's `status` counts too: follow loads each picture its data names, and the line comes when the picture moves from `loading` to `ready` or `failed`. `docs/AGENTS.md` says how an agent reads and answers a dashboard.

What an agent should use: `--json` to read numbers and rows; `rex capture -b BLOCK --trim` to see what the person in the pane sees right now (their selection, an open popup); `--print --width 130` for the same layout as text.

## Chart kinds

Twenty more kinds draw charts. The gallery shows every one on made-up data: run `faceplate dash gallery`, or see the captures in [GALLERY.md](GALLERY.md). Each follows the same rules as the basic kinds. Hovering an item shows its exact numbers on the panel's bottom edge. Click an item to select it. A second single click clears the selection. Every number a chart shows is also written as text, so `--print` and a screen reader of the terminal get it. In a short panel (one to three rows) each kind falls back to a one-line form, usually a sparkline and a summary. On a tight board, such as a 40x12 pane, that line sits beside the panel's title and drops whole words as it narrows: a histogram says `n 60 · p50 180 · p90 202.8 · p99 569.7` and then `p50 180 · p99 569.7`, a funnel `Visited 12,132 → Paid 107 · 0.9%`, an agenda `next Deploy window · Today 21:00`, an uptime panel `web 99.89% ✕ · +3 · 90d`. A gauge with a target joins the number strip.

Chart fields, on top of the panel fields above:

| Field | For | Meaning |
|---|---|---|
| `series` | line, bar, area, stacked, grouped, heatmap, multiples | several numbers per row: paths, or `{ path, title }`. A bar with several series draws as grouped |
| `split_by` | the same | long data: one series per distinct value of this path; needs `group_by` or `label` for the other axis |
| `bins` | histogram | how many bins, 1 to 200; without it the bins are picked on round edges |
| `x`, `y` | scatter | the two numbers per point (`value` sizes the dot, `label` names it) |
| `open`, `high`, `low`, `close` | candles | the four prices per row |
| `target` | line, gauge, bullet, scorecard | a number or a path: a threshold line, the gauge's and bullet's marker, the scorecard's goal |
| `compare` | scorecard | what the change is measured against: a number or a path (default: the previous point) |
| `bands` | gauge, bullet | the edges of the poor, fair and good ranges: rising, `bands = [70, 90]`, or falling when lower is better, `bands = [500, 300]` (the target then counts as met at or below it) |
| `dial` | gauge | `true` draws a half-circle dial instead of a bar |
| `src` | image | a file (from the spec's folder), an `https://` URL or a `data:` URI |
| `stack` | column_chart | `true` stacks the series in one column, with the total over it |
| `series` | combo | the first path draws columns on the left axis, each next one a line on the right; `{ path, title, format, prefix, suffix }` gives a series its own number format |
| `target` | combo | a number or a path read once: a threshold on the line's axis |
| `low`, `high` | range_bar | paths to each row's low and high (a 52-week range, a forecast band) |
| `open`, `close` | range_bar | a path to a mark on the track, `┊`: the open, else the previous close; the move from it shows as `▲ +1.2%` |
| `shared` | range_bar | `true` puts every row on one axis, from the lowest low to the highest high (default: each row's own range fills its track) |
| `grid` | radar | the web behind the shapes: `polygon` (default), `circle` or `none` |
| `window` | depth | the price range either side of the mid, in percent of it (default: out to the farthest level) |

A chart's summary line (`22 points · x 19–111 · y 1,000–95.6k · r 0.95`) keeps its parts whole. Where it does not fit, parts drop from the end and the line ends in `· …`, or the parts wrap onto the next row when the box has one, so a number is never cut.

Series show their own glyph as well as their colour: stacked bars fill with `█ ▓ ▒ ░`, the others mark with `■ ● ▲ ◆ ▼ ★`. Click a legend entry, or press its number 1 to 9, to hide or show that series. A spec action on the same key wins.

### histogram

How values spread: counts per bin, with p50, p90 and p99 marked on the axis and written above it. Each percentile is a value from the data (nearest rank), never one estimated inside a bin. Values too far apart to bin are a panel error. Each bin's edges rise and read apart in the panel's format. When the bins asked for would not, there are half as many until they do, and values that all print the same share one bin named by that value: `3 values, all 1.0e30`.

```toml
[[panel]]
title = "Request latency (ms)"
source = "latency"
kind = "histogram"
value = "requests[].ms"
```

### stacked and grouped

Several numbers per label, as one bar of parts (`stacked`, total on the right) or side by side (`grouped`, a value per bar). Wide data uses `series`; long data uses `group_by` and `split_by`. A stack adds its parts, so a negative part in a `stacked` or `area` chart is a panel error; `grouped` and `line` show signed values. With a series hidden, the total beside each stack is the total of the series shown, and the caption gives the full total and then that one: `total 13 · 10 shown`.

```toml
[[panel]]
title = "Signups by plan"
source = "signups"
kind = "stacked"               # or grouped
group_by = "days[].date | day"
split_by = "days[].plan"
value = "days[].n"
agg = "sum"
```

### line with several series, and area

`line` with `series` or `split_by` draws one braille line per series, with the last values in the legend and each series' mark at its end. `target` adds a threshold line with its value, on a plain one-series line too. It is a number, a path kept once in the result (`targets.p95_ms`, no `[]`), or a path per row that gives the same value on every row; one that changes from row to row is a panel error, since a threshold is one line. A path without `[]` is read once for a bullet or scorecard `target` or `compare` too. Its one series takes the name of the value's last field (`p95_ms`), as a `series` path does, so the legend never repeats the panel title. `area` stacks the series as filled bands, each with its own texture.

```toml
[[panel]]
title = "Requests per hour"
source = "traffic"
kind = "line"                  # or area
label = "hours[].t | hour"
series = ["hours[].web", "hours[].api", { path = "hours[].jobs", title = "background jobs" }]
target = 900
```

### heatmap

A grid of shades in one colour: `·` for zero, then `░ ▒ ▓ █`. A cell no row gave a value is `╌`, and the legend then adds `╌ no data`. The legend says what each shade covers. When any value is negative the scale runs from the lowest value to the highest, darker higher, and the legend shows its ends (`-8 ░▒▓█ 12`). The line under the grid and the one-line form name the same peak, from the cells that have values. A box too short for a row per series shows, as rows allow: the column totals as one strip, their labels, the series ranked by their totals, the strip's scale, then the peak and the total. Weekdays, months and numbers sort in their own order, and whole-number axes such as hours keep their quiet columns. Arrows move by cell.

```toml
[[panel]]
title = "Tickets opened"
source = "tickets"
kind = "heatmap"
group_by = "tickets[].opened | hour"      # columns
split_by = "tickets[].opened | weekday"   # rows
```

### calendar

A year of days as weeks across and weekdays down, with month names on top. The line below gives the total, active days, the best day and the current streak. A calendar counts things, so a negative day is a panel error. A box too short for the weekday rows runs the days in rows, oldest first, under the month names, then the legend (saying when older days are left out: `the last 78 of 182 days`) and the summary. Left and right move a week.

```toml
[[panel]]
title = "Commits this year"
source = "commits"
kind = "calendar"
label = "days[].date"
value = "days[].n"             # or group_by = "events[].at | date" to count rows per day
size = "full"
```

### scatter

Points on two axes, with the correlation written out. `value` sizes each dot. `format`, `prefix` and `suffix` are for y, the value: x and the dot size are plain numbers, since they are usually other units (days to close beside dollars). From three rows the plot draws; under that, the line of counts and ranges stands alone.

```toml
[[panel]]
title = "Deals"
source = "deals"
kind = "scatter"
x = "deals[].days"
y = "deals[].value"
value = "deals[].seats"
label = "deals[].name"
```

### candles

Open, high, low and close per row. Rising candles are hollow (`║`), falling ones solid (`┃`), so direction reads without colour. The header gives the last close and its change, and a tag marks it on the price axis while that candle is on screen. A missing price, a price that is not a finite number, a high under its low, or an open or close outside them is a panel error naming the row (`row 2: close is missing`), because a candle is never made up to fit or left out unsaid. When every label is a time, the bars are sorted by the instant, so offsets and newest-first feeds read left to right in time.

```toml
[[panel]]
title = "Daily prices"
source = "prices"
kind = "candles"
label = "bars[].date"
open = "bars[].open"
high = "bars[].high"
low = "bars[].low"
close = "bars[].close"
format = "money"
```

### bullet

Actual against target on bands of shade (`▓` poor, `▒` fair, `░` good). The value is a bar, the target a `┃`, and the text says `87 / 100`, with `✓` once the target is met.

```toml
[[panel]]
title = "Quarter goals"
source = "goals"
kind = "bullet"
label = "goals[].name"
value = "goals[].pct"
target = "goals[].target"
max = 120
bands = [70, 90]
```

### gauge with a target, bands or a dial

A gauge with `target`, `bands` or `dial = true` draws the bands as shades along its bar (`▓` poor, `▒` fair, `░` good), the value in eighths, and the target as `┃`. With `dial = true` and five rows or more, it is a half-circle in braille: the value fills the arc from the left, band edges are gaps in it, a needle points at the value and a tick marks the target. The words are always printed under it: `570 ms of 1,000 ms`, then `57% · poor · 320 ms over target 250 ms`. When the panel is narrow that line drops the band, then the long target words (`320 ms over`), so it is never cut mid-word. In one row the gauge is a short bar followed by the value and its status.

```toml
[[panel]]
title = "p95 latency"
source = "metrics"
kind = "gauge"
value = "now.p95_ms"
max = 1000
target = "targets.p95_ms"
bands = [500, 300]             # falling: lower is better
dial = true
suffix = " ms"
```

### waffle

A 10 by 10 grid of a hundred cells. With `max` it shows one share (`■` filled, `□` empty, and the percent beside it). With `group_by` or `label` it splits the cells between categories, each with its own glyph and a legend; rows that share a label are one category, merged as in a treemap.

```toml
[[panel]]
title = "Signup share by plan"
source = "signups"
kind = "waffle"
group_by = "days[].plan"
value = "days[].n"
agg = "sum"
```

### funnel

Steps in the data's order, each bar sized against the first, with the share of the first on the right and the step-to-step conversion between rows. Every size says a conversion the same way: a decimal under 10% (`0.9%`), `—` after a step of zero, since nothing converts from nothing, and never `0%` or `100%` unless it is exact. A negative step is a panel error, as is a negative part in a waffle or treemap. Without a row per step, the steps run on in words, each conversion with the step it leads to (`→ 31% → Viewed pricing 3,770`); a long name is cut before a number is, and steps past the last row are counted (`+4`). One row says the first and last steps and the conversion between them. Shares of a whole in pies, waffles and treemaps round too, but a part above nothing says `<1%` and a part short of the whole says `>99%`.

```toml
[[panel]]
title = "Signup funnel"
source = "funnel"
kind = "funnel"
label = "steps[].step"
value = "steps[].n"
```

### treemap

Parts of a whole as tiles, largest first (squarified). A label is one tile: rows that share a `label` merge as with `group_by`, by `agg` (a sum unless it says otherwise), so `label = "deals[].owner"` gives a tile per owner. Tiles name themselves where they fit. The rest are listed on the last row, and hovering any tile shows it. A box under six rows lists the parts instead, each `name value share` whole on its row, and counts the ones with no room: `Lead $101.8k 29% · +4`.

```toml
[[panel]]
title = "Disk use (GB)"
source = "disk"
kind = "treemap"
label = "folders[].name"
value = "folders[].gb"
```

### scorecard

One number in big digits (and as text), its change against `compare` or the previous point, a sparkline of its history and, with `target`, a dotted target line and how far along it is.

```toml
[[panel]]
title = "MRR"
source = "mrr"
kind = "scorecard"
value = "months[].mrr"
label = "months[].month"
target = 60000
format = "money"
```

### multiples

One small sparkline per series on a shared scale, each with its name and last value.

```toml
[[panel]]
title = "CPU % by host"
source = "hosts"
kind = "multiples"
label = "samples[].t"
split_by = "samples[].host"
value = "samples[].cpu"
```

### agenda

A month and the events coming up. The month grid starts on Monday, shows today reversed, and marks each day with an event in bold with a `•`. Beside it (or above it, in a tall narrow panel) the upcoming events are listed from the start of today: the day's name on its first event, then the time (or `all day` for an event given as a date) and the title. Events already over are dimmed. The last line names the next one: `next: Deploy window · Today 21:00 · in 1h 13m`. Arrows walk the events and the month follows the selection; a click on a marked day picks its first event. A second single click clears the pick. In a short panel only the list and that line show, and in one row only the line.

```toml
[[panel]]
title = "This month"
source = "meetings"
kind = "agenda"
label = "meetings[].title"     # each event's title
value = "meetings[].start"     # a time (ISO or epoch) or a date (2026-12-09)
```

### image

A picture from a file, a URL or a `data:` URI (`src`), or from a path in the result (`value`). With `src` the panel needs no source. `label` gives its alt text; a literal works too: `label = 'alt ?? "A sunset"'`. The line under it always gives the alt text, the size and how it was drawn, because a screen capture holds no pictures.

The picture loads in the background when the data arrives, at most 20 MB, and stays in memory. Drawing never fetches or decodes, a `data:` URI included: until the picture is ready the panel says `loading image…`. A file is read again when its size or time changes, so a picture that appears or changes in place shows up. A refresh (`r`) reads every picture's file or URL again, panels without a source included. Without one, a URL that failed is tried again every 10 seconds, and a live fetch reads a URL's picture again once it is 30 seconds old. The old picture stays on screen until the new one has loaded. A picture that cannot load says why on the bottom line (`✕ No such file or directory`), with the alt text on the line above when the panel has room for both. In the JSON view its data carries a `status` (`ready`, `loading` or `failed`), and a failure is the panel's `error`. Terminals that speak the Kitty graphics protocol (Rex, Kitty, Ghostty) get the picture itself; others get half blocks (`▀`). Both are the one exception to the colour rule: a picture's colours are its own, so half blocks paint backgrounds, and Kitty's placeholders carry an id in an RGB foreground colour.

```toml
[[panel]]
title = "Photo"
source = "photos"
kind = "image"
value = "photos[].file"         # or src = "data/sunset.png"
label = "photos[].caption"
```

### timeline, uptime, map and flow

These four need no paths, like the agents kinds. Each reads its rows from `items`, or else from the first list in the result. Each column, called a role, has default names it looks for, and `fields` points a role elsewhere when the names differ. A role a kind does not have is an error, so a typo shows up at once.

| Kind | Role | Names it looks for |
|---|---|---|
| timeline | `label` | `name`, `label`, `title`, `operation`, `operationName`, `span`, `step`, `id` |
| | `start`, `end` | `start`, `start_time`, `startTime`, `started_at`, `startTimeUnixNano`; `end`, `end_time`, `endTime`, `ended_at`, `finished_at`, `endTimeUnixNano` |
| | `duration` | `duration`, `secs`, `seconds`, `took`, `elapsed` (used when there is no end) |
| | `lane`, `id`, `parent` | `lane`; `id`, `span_id`, `spanId`; `parent`, `parent_id`, `parentId`, `parent_span_id` |
| | `state` | `state`, `status`, `result`, `conclusion` |
| uptime | `label` | `name`, `service`, `component`, `label`, `title`, `id` |
| | `buckets` | `buckets`, `history`, `days`, `checks`, `statuses`: a list per service |
| | `status`, `at` | `status`, `state`, `up`, `ok`, `uptime`, `value`; `at`, `date`, `day`, `time`, `timestamp` |
| map | `label`, `value`, `state` | `name`, `label`, `city`, `title`, `region`, `id`; `value`, `count`, `total`; `state`, `status` |
| | `lat`, `lon` | `lat`, `latitude`; `lon`, `lng`, `long`, `longitude` |
| flow | `id`, `label` | `id`, `key`, `name`, `label`; `name`, `label`, `title`, `step`, `job` |
| | `needs` | `needs`, `after`, `depends_on`, `dependencies`, `deps`, `upstream`, `upstream_task_ids`: an id or a list of ids |
| | `state`, `secs` | `state`, `status`, `conclusion`, `result`; `duration`, `secs`, `seconds`, `took`, `elapsed` |

A time is epoch seconds, milliseconds, microseconds or nanoseconds (told apart by size), or an ISO time such as `2026-12-05T09:05:00Z`. A small number is an offset, such as milliseconds from the start of a trace; the panel's `suffix` names its unit. States read as in the agents kinds: `✓ done`, `◐ working`, `○ todo`, `▲ blocked`, `✕ error`.

#### timeline

Spans on one shared time axis. When rows have parent ids that match other rows' ids, they draw as a waterfall, each span indented under its parent, as in a trace. Otherwise each lane gets a row (swimlanes) with every span named after its bar, or, without lanes, each span gets a row of its own. A span without a lane, among spans with one, goes on a last lane named `—`. When the rows do not all fit, the box shows the rows with a failed, blocked or running span first, then the longest, in their own order, so a trace keeps its slow span in view; scrolled or focused, it shows a window that follows the wheel or the selection. Every start and end must be a real time, or every one a plain number; a mix is a panel error, since one axis cannot hold both. A bar starts on a half block and ends on an eighth block, so 17 minutes and 20 minutes differ on screen. Axis ticks land on round steps: clock times (`10:00`) for real times, round numbers with the suffix (`50 ms`) for offsets. A `┊` marks now when it falls in range. Each row starts with its state glyph, and a waterfall row also writes its duration. The last line counts spans and failures and names the longest: `9 spans · 412 ms · longest GET /api/orders 412 ms · ✕ 1 failed`. Arrows walk the spans and the bottom edge gives each one's times; the wheel scrolls a long trace.

```toml
[[panel]]
title = "One request's trace"
source = "trace"
kind = "timeline"
suffix = " ms"                  # the spans' start and end are ms from the start

[[panel]]
title = "Today's deploys"
source = "rollouts"
kind = "timeline"
items = "runs"
fields = { label = "name", lane = "service" }
```

#### uptime

One row per service and one cell per bucket, newest on the right, with the share up as text after it: `api ███▄██ 99.96% · 90d`. A cell is `█` up, `▄` degraded, `▁` down, `▒` maintenance and `·` no data. When there are more buckets than columns, a cell covers several and shows the worst of them. A bucket's status can be a ratio (`0.9995`), a percent (`99.95`, or `"0.5%"`, which is always a percent), `true` or `false`, or a word from a status page (`operational`, `degraded_performance`, `partial_outage`, `major_outage`, `under_maintenance`). A ratio under `warn` percent (99.9 unless set) is degraded and under `bad` (95) is down. From 99% up the share keeps two decimals. It is always cut, never rounded up. `100%` means every bucket has a record and every one was fully up. A word such as `partial_outage` carries no ratio, so a service with one shows how many buckets were fully up instead: `88/90 up`. A service fully up wherever it has a record, but with gaps, says the same: `89/90 up`. Otherwise maintenance and empty buckets do not count toward the share, and the count leaves out only maintenance. The window (`90d`) comes from the buckets' times. Services come either with a list of buckets each, or as flat rows with a name and a time that are grouped by name. When buckets have times, the columns are those times, oldest on the left, and services line up by time (daily buckets by date), so a newest-first feed or a service missing a day still reads right. A bucket without a time beside buckets with one is a panel error, since there is no one window to place it on. Without times, services line up by position, the shorter padded on the old side. The axis says `90d ago` and `now` only while the newest bucket covers the present: it has begun and not long ended; an older history names its first and last buckets instead. Arrows move along time; up and down move between services.

```toml
[[panel]]
title = "Uptime"
source = "status"
kind = "uptime"
items = "services"
fields = { buckets = "days", status = "uptime", at = "date" }
warn = 99.9
bad = 95
```

#### map

Places on a world map drawn in braille, from ratatui's built-in coastline (a finer one from 100 columns). Each place is a `●`, or `✕` when its state is an error, with its name and value beside it. Labels go right of the marker or left of it, whichever is free, and the selected place and then the biggest values get first pick, so a crowded corner keeps its most important names. The last line counts places and names the highest and the down: `10 places · highest Sydney 142 ms · ✕ 1 down`. Under 30 columns or 8 rows the map gives way to a list, biggest first.

```toml
[[panel]]
title = "p95 by region"
source = "regions"
kind = "map"
fields = { value = "p95_ms" }
suffix = " ms"
```

#### flow

A pipeline: each step a box, a column per stage, and an edge to each step from what it needs. The stage is the longest chain of needs before a step, so steps that can run together share a column, and an edge that skips stages runs through them on a lane of its own. Within a column, steps are ordered to keep edges from crossing. Each box holds the state glyph, the name and the time it took. Where boxes do not fit, the times go first, then the borders and the spacing; where bare names do not fit, the flow becomes a list: `✕ e2e 4m 12s ← build, lint`. A list too long for its box shows the failed, blocked and running steps first, then the slowest, in their own order; focused, it follows the selection. A needs loop is cut, not drawn. A flow of more than 2,000 steps is a panel error. Arrows walk the steps column by column, and the selected step's edges light up in the accent. The last line counts states and names the longest chain: `✕ 1 error · ◐ 1 working · ○ 2 todo · ✓ 5 done · longest checkout → build → e2e → package → deploy 6m 40s`. Where that does not fit, every state keeps its glyph and number, the worst named while it fits (`✕ 1 error  ◐ 1  ○ 2  ✓ 5`), before states give way to the count (`9 steps`).

```toml
[[panel]]
title = "CI run"
source = "ci"
kind = "flow"
items = "jobs"
fields = { secs = "duration" }  # the default names already cover these rows
```

## Card kinds

Card kinds display data the way a web dashboard's cards, tables and lists do, after the shadcn/ui blocks, and keep the house rules: theme colours by role, every number printed, a glyph and a word for each state, and a one-line form that drops whole words as the box narrows. Each moves in four ways, named in its **Motion** line: how it enters on its first data, how it shows an update, how it asks for attention, and how it reads at rest. Under reduced motion (`motion = false` or `FACEPLATE_REDUCED_MOTION=1`) and in `--print`, each draws its rest frame at once.

| Kind | Shows | Fields |
|---|---|---|
| `stat_card` | a KPI as a card: the value, its change as a badge with the period, a trend line and a note | `value`, `compare`, `period`, `note`, `good`, `format`, `agg`, `warn`, `bad` |
| `table` with `spark`, `delta`, `range` columns | a spark table: a sparkline, a change and a range per row (see [Tables](#tables)) | column options |
| `table` with `facets`, `select` | a data table: facet chips with counts, tick boxes, a column checklist and a page footer (see [Tables](#tables)) | `facets`, `select` |
| `calendar` with `month = true` | a month grid: the latest month as seven columns of days, each its number and value, today reversed, a total per week and the month in one line (see [month_grid](#month_grid)) | `month`, `warn`, `bad`, `format` |
| `heatmap` with `cohort = true` | a cohort table: a row per cohort with its size, a column per period, each cell a shade and a percent, a weighted average at the foot (see [cohort](#cohort)) | `cohort` |
| `table` with `versus = true` | a compare table: options across, features down under their groups, `✓` and `—`, the starred option bold, `▲ best` on each number row's best; narrow, one option at a time (see [compare_table](#compare_table)) | `versus`, `recommend`, column `group` and `good` |
| `table` with `group_by` | a grouped table: a header row per group with its size and subtotals, rows indented under it, groups that fold (see [grouped_table](#grouped_table)) | `group_by`, `agg` |
| `bar` with `rank = true` | a leaderboard: rank, how each row moved, initials, a muted second field, a bar and the value (see [leaderboard](#leaderboard)) | `rank`, `fields.detail` |
| `calls` with an `input` | tool calls: a card per call with its state, name, time, input and first line of output (see [tool_calls](#tool_calls)) | `input` among the calls roles |
| `tree` | rows as a tree, from paths or id and parent: guides, folds, a state glyph per node, a size bar in eighths and the value, folders adding up (see [tree](#tree)) | `label`, `value`, `fields` (`id`, `parent`, `state`), `format` |
| `token_meter` | a context window as one bar of input, output, reasoning and cache tokens, the share used and the cost; a row per agent | `items`, `fields` (`label`, `input`, `output`, `reasoning`, `cache`, `max`, `cost`, `input_cost`, `output_cost`, `reasoning_cost`, `cache_cost`), `max` |
| `badges` | pills of a glyph, a word and a count on lines that wrap: `● open 12   ▲ blocked 2   ✓ merged 31`, a zero dim, a signed count a move (see [badges](#badges)) | `items`, `fields` (`label`, `value`, `state`, `waiting`), `format`, `good` |
| `changelog` | releases and incidents newest first along a rail: a header with the version, day, tag and age, the title, notes in Markdown, an incident's stage (see [changelog](#changelog)) | `items`, `fields` (`version`, `date`, `tag`, `title`, `body`, `status`) |
| `a2ui` | the UI its source describes: A2UI messages drawn as they are, any other tool result through the same mapping `faceplate render` uses; buttons run only the board's own actions (see [a2ui](#a2ui)) | `path`; actions with `on` |

### stat_card

The section card of shadcn's dashboard: the value in big digits (bold text when the box is narrow), then a badge `▲ +12.5%` in the good or bad role with the amount and the period (`+$138.89 vs last month`), a bold trend line (`Trending up ↗`) and a muted note. `compare` is a number or a path. Without it the card measures against its previous different result and says `since last change`. `good = "down"` makes a fall the good kind, for costs, errors and latency: the trend line then says `· better` or `· worse`. No change reads `■ 0.0% flat`; a change from zero reads `▲ new` or `▼ new`, since it has no percent, and is better or worse by its direction as any other move; flat means flat at the values' own scale, so 1e-16 to 2e-16 is `▲ +100.0%`; a change too large for a number keeps its percent (−1e308 to 1e308 is `▲ +200.0%`) and drops the amount, and with no percent either it reads `▲ too large to show`; a value that is not a number reads `—`, and so does a badge without both numbers. `warn` and `bad` work as on a KPI. Four stat cards in a row make the section-cards strip, and on a tight board each joins the number strip.

- One line: `$1,250.00 ▲ +12.5% vs last month`, then `$1,250.00 ▲ +12.5%`, then `$1.2k ▲ +12.5%`, then `$1.2k ▲12.5%`.
- Hover: `$1,250.00 vs $1,111.11 last month` on the bottom edge. Enter opens the inspector.
- `--json`: `{value, text, compare, delta, delta_overflow, delta_pct, badge, better, period, note}`, `delta` to nine significant digits, and `null` with `delta_overflow: true` when the change is too large for a number.
- **Motion**: in, a scan skeleton in the card's shape while it loads, then the number counts up from zero in eased eighths over half a second while the trend and note arrive top down, and the badge draws last in a row kept for it. Update: the number settles to its new value in three steps and goes bold from its first changed digit for 300 ms; the badge's arrow changes only when the sign does; the title pings. Attention: crossing `warn` or `bad` pulses the value reversed twice, then it stays bold with its word beside the badge, and a toast says why. Rest: value, badge with sign, percent and period, trend and note.

```toml
[[panel]]
title = "Total Revenue"
source = "sales"
kind = "stat_card"
value = "revenue.this_month"
compare = "revenue.last_month"
period = "last month"
format = "money"
note = "Visitors for the last 6 months"

[[panel]]
title = "Cloud spend"
source = "billing"
kind = "stat_card"
value = "spend.month"
compare = "spend.last_month"
period = "last month"
format = "money"
good = "down"                   # a rise is the bad kind
```

### compare_table

After shadcn's pricing and comparison tables. A `table` with `versus = true` turns its rows into options across and its columns into features down. The first column names the options:

```text
          Free           ★ Pro           Team
Billing
  Price   $0 ▲ best      $12             $30
Usage
  Seats   1              10 ▲ best       10 ▲ best
  API     1,000          50,000 ▲ best   40,000
Security
  SSO     —              ✓               ✓
```

A column's `group` puts its feature under a subheading, and `good = "down"` makes the lowest number best (a price). `true` reads `✓` in the good role; `false`, null or empty read `—`, and hover tells them apart (`not included`, `no value given`); numbers and words read in the column's format, and a number written as text (`"0"`) is a number, best included. A cell written as `{"value": true, "note": "Google only"}` carries a note that hover shows. In a row of numbers the best gets `▲ best`, every one of a tie, none when all are equal; a row with a word in it (`unlimited`) has no best, since the word may beat every number. `recommend = "Pro"` stars an option: `★` in its header and its cells bold. It must name one option: when two share the name, the panel says so as its error rather than star either. Columns keep room for a mark beside every number that could be best, so a mark that moves never moves the columns. Tighter, the mark is `▲` alone; narrower still, one option at a time with `‹2/3›` beside it.

- Keys: `←→` an option (narrow, the option shown), `↑↓` a feature. Click a cell to select it and its column. A second single click clears both marks.
- One line: `3 options · ★ Pro · 9 features`, or `best value Pro` (the option most often best) without a star.
- Hover a cell: `Pro · Single sign-on · included · Google only`.
- `--json`: `options`, `recommended`, and per feature its `name`, `group`, `values` (`false` where given as false, `null` where no value was given), `notes` and `best`.
- **Motion**: in, the rows arrive top down, a few a frame, and the best marks draw once they have all arrived. Update: a changed cell flashes from its first changed character; a best mark that moves steps across the options between, a column a frame. Attention: none. Rest: the table.

```toml
[[panel]]
title = "Plans"
source = "plans"
kind = "table"
versus = true
recommend = "Pro"
columns = [
  { path = "plans[].name", title = "Plan" },
  { path = "plans[].price", title = "Price a month", format = "int", prefix = "$", good = "down", group = "Billing" },
  { path = "plans[].seats", title = "Seats", format = "int", group = "Usage" },
  { path = "plans[].sso", title = "Single sign-on", group = "Security" },
]
```

### month_grid

After shadcn's calendar and the month views of trading journals. A `calendar` with `month = true` draws the month of its latest dated row as a grid, Monday first:

```text
   Mon    Tue    Wed    Thu    Fri    Sat    Sun  week
            1      2      3      4      5      6
        +$621  −$177   −$30         +$400        +$814
     7      8      9     10     11     12     13
Dec +$814 · 2 up · 2 down · best 1 Dec +$621
```

`label` is the date (`2026-12-09`, a time after it is fine) and `value` the day's figure. A date must be a real one: `2025-02-31` is left out and the foot says so in the warn colour, `2025-02-31 is no date, left out`. A time with an offset or `Z` is an instant and counts on the day it falls on in the board's time zone, so `2025-01-31T23:30:00-02:00` is 1 Feb on a board in UTC; a time without one is taken as the board's own. Calendar heatmaps and cohort periods read dates the same way. Rows on the same day add up, and a day no row fell on shows its number alone. When any day is below zero the month reads as gains and losses: values carry `+` and `−`, gains in the good role and losses in the bad. Otherwise each day carries a shade of the best day. Today's number is reversed. A day past `bad` is bold in the bad role (set `warn` above `bad` when low is bad: `warn = -50`, `bad = -100`). Days take two lines when the month fits, one line with the value beside the number when it does not, then the number and `▲ ▼ ·` or a shade, then the glyph alone. A day never grows wider than its value and a few cells.

- Keys: `←→` move a day, `↑↓` a week, `Home` and `End` the month's ends. Enter shows the day's value and rows.
- One line: `Dec +$814 · 2 up · 2 down · best 1 Dec +$621`, whole parts only.
- Hover a day: `Wed 2 Dec · −$177.00 · 1 event`.
- `--json`: `month`, the `days` with a value (`date`, `value`, `events`), `weeks`, `total`, `up`, `down`, `best` and `invalid_dates`.
- **Motion**: in, the weeks arrive top down, a row a frame, their values and totals growing. Update: a changed day settles on its new figure in steps and its changed digits flash bold, its week's total with it; at midnight the today mark moves once. Attention: when the latest day is past `bad`, the title breathes `▓ Sat 5 Dec past bad`, the panel's one loop. Rest: the month.

```toml
[[panel]]
title = "Net sales by day"
source = "shop"
kind = "calendar"
month = true
label = "days[].date"
value = "days[].net"
format = "money"
warn = -50
bad = -100
```

### cohort

After the retention tables of product analytics tools and shadcn's table blocks. A `heatmap` with `cohort = true` reads its rows (`group_by`) as cohorts and its columns (`split_by`) as periods since each cohort started:

```text
cohort         W0    W1    W2    W3
W48 · 1,204  █100  ▓ 62  ▒ 41  ░ 18
W49 ·   980  █100  ▓ 60  ▒ 39
W50 · 1,110  █100  ▓ 58
avg          █100  ▓ 60  ▒ 40  ░ 18
```

Each cell is the period's `value` as a share of the cohort's first period, so counts (people still active) and percentages (100, 62, 41) both work. The shade before the number says the same at a glance: `█` from 80%, `▓` from 50%, `▒` from 25%, `░` above 0. A cell reads 0 or 100 only when it is: 1 of 10,000 reads `<1` and 9,999 `>99`. A value below zero or over the cohort's size is no retention: it shows `!` in the warn colour in place of the shade, `<0` or its percent, and its hover adds `below zero` or `more than the cohort started with`. Periods run in their own order, whatever order the rows name them in: by the number in each label when every label is the same words around one number (`W0`, `W1`, `week 12`), by date when every label is a date, else as the rows name them. The first period is the baseline, and a cohort's size is its value there; a cohort with no count in it has no shares, and hover says `no W0 count to compare with`. Periods a cohort has not reached stay blank, which makes the triangle. The `avg` row weights each cohort by its size: everyone still there over everyone who started, across the cohorts that reached that period. Narrow, the sizes go first, then the gaps narrow, then the later periods, with `+3` in the header.

It is a heatmap option rather than a kind of its own: it reads its data the way a heatmap does, long (`group_by`, `split_by`, `value`) or wide (`series`).

- Keys: `↑↓` move by cohort, `←→` by period inside the row; Enter opens the cell.
- One line: `W1 62% · W4 41% · W8 18% avg`, the averages at the second period, the middle one and the last, dropping from the right.
- Hover a cell: `W48 · W3 · 41% · 494 of 1,204`, or `not reached yet`.
- `--json`: `cohorts` (each with its `size`), `periods`, `cells` as percents, unrounded (99.99, not 100), with `null` for a period not reached, the raw `values` and the `average` row, also unrounded.
- **Motion**: in, the periods reveal a column at a time, each cell's shade first and its number a step later. Update: a changed cell goes bold from its first changed digit; a new cohort's row arrives a cell a frame. Attention: none. Rest: the triangle and its average.

```toml
[[panel]]
title = "Weekly retention"
source = "product"
kind = "heatmap"
group_by = "retention[].cohort"
split_by = "retention[].week"
value = "retention[].active"
cohort = true
```

### grouped_table

After shadcn's data table with grouped rows and TanStack Table's grouping. A `table` panel with `group_by` gathers its rows under a header row per group:

```text
Item                   Status             Amount
▾ Engineering  4 rows                 $39,000.00
  Cloud hosting        approved       $18,400.00
  Laptops              pending        $12,600.00
▸ Design  3 rows                       $7,900.00
```

The header row carries the group's name, how many rows it has and a subtotal under each number column: their sum, or `agg` (`avg`, `min`, `max`, `count`, `first`, `last`). Rows keep the table's sort inside their group; groups go by the sort column's subtotal when it has one, else by the first subtotal, high to low, else by size. Sorting by the first column puts groups in name order too. Rows with no group value gather under `(none)`. A group is its value as written, so the number `1` and the text `"1"` are two groups, and the text `"(none)"` is not the rows with no value; where two groups would read the same, the text one is shown in quotes. A subtotal never adds across units: when a group's rows carry different `currency` or `unit` fields, the header gives one subtotal per unit in plain numbers, `10 USD · 20 EUR`, and `--json` gives them as `{"USD": 10, "EUR": 20}`. Rows with no unit (none, null or `""`) are their own subtotal: the header says `5 (no unit)` and `--json` keys it `""`, so a unit literally named `no unit` or `(no unit)` stays apart. Subtotals go by the unit as typed: a unit that reads empty (`{"name": ""}`, `[]`), reads `(no unit)`, or reads like another unit (`1` and `"1"`) is named by its JSON instead, in the header and as its `--json` key; a name still taken then gets ` #2`, ` #3`, so every unit keeps its own subtotal. The filter works on rows; a group with none left goes.

It is a table option rather than a kind of its own: every table column works here, and a grouped table can be a data table too.

- Keys: `←` folds the selected row's group, `→` opens a folded group, `F` folds every group, or opens them all when all are folded.
- One line: `4 groups · 12 rows · top Engineering $39,000.00`, whole parts only, with `▲ 1 blocked` when a fold hides one.
- Hover a header: `Design · 3 rows · Amount: $7,900.00 · 1 blocked or failed`.
- `--print` shows every group open. `--json` adds `groups`, each with its `group`, `rows`, `folded`, `subtotals` and `items`; `rows` holds the data rows alone.
- **Motion**: in, the headers arrive top down, then the open groups' rows. Update: a changed subtotal goes bold from its first changed digit, as table cells do. Opening a group cascades its rows in, one a frame; folding is immediate. Attention: a folded group that hides a blocked, failed or error row turns its `▸` to the bad role, and the title says so with a breathing `▓ 1 blocked or failed in Design`, the panel's one loop. Rest: groups, sizes and subtotals.

```toml
[[panel]]
title = "Spend by team"
source = "finance"
kind = "table"
group_by = "spend[].team"
columns = [
  { path = "spend[].item", title = "Item" },
  { path = "spend[].status", title = "Status" },
  { path = "spend[].amount", title = "Amount", format = "money" },
]
```

### leaderboard

After shadcn's leaderboard blocks and Tremor's bar lists. A `bar` panel with `rank = true` ranks its rows high to low (ties by name; `limit` keeps the top) and draws each as:

```text
1  ═   AL  Acme Ltd     acme.example        ████████████████████ $12,430.00
2  ▲2  DL  Dune Labs    dunelabs.example    ███████████████████▌  $9,250.00
3  ▼1  BF  Blue Finch   bluefinch.example   ██████████████████▎   $9,130.00
```

The rank; how the row moved when the order last changed (`▲2`, `▼1`, `═` for the same place, `new` for a newcomer), in the good, bad, muted or accent role, kept until the order changes again; two letters for the avatar, from two words or the first two letters of one; the name in bold; a muted second field from `fields = { detail = "rows[].domain" }`, written from the root as `label` is; a bar in eighths; the value. Narrow, the second field goes first, then the initials, then the bar (the value says it), then the moves, so names stay whole. `label`, `value`, `group_by` and `agg` work as on any bar panel. A row is known across a fetch by its `id` (or `key`, `uuid`) as written, else by its name and second field together, so two rows of one name keep their own moves and the selection stays with its row.

It is a bar panel option rather than a kind of its own: it reads its rows the way a bar does.

- One line: `#1 Acme $12,430.00 · #2 Dune $9,250.00 ▲2`, as many as fit, moves only where there are some.
- Hover a row: `#2 Dune Labs · dunelabs.example · $9,250.00 · ▲2, was #4`.
- `--json`: each row's `rank`, `prev_rank`, `new`, `moved`, `label`, `detail` and `value`.
- **Motion**: in, the rows arrive top down while their bars grow in eighths. Update: a row whose rank changed slides from its old place one row a frame, passing over the others, and its move appears and stays; values settle on their new numbers. Attention: none. Rest: ranks, moves and values.

```toml
[[panel]]
title = "Top accounts"
source = "crm"
kind = "bar"
label = "accounts[].name"
value = "accounts[].revenue"
rank = true
fields = { detail = "accounts[].domain" }
format = "money"
limit = 10
```

### tool_calls

After AI Elements' Tool and the AI SDK's tool parts. A `calls` panel whose calls carry an input (`input`, `args`, `arguments` or `parameters`, or `fields.input`) draws each call as a small card instead of a command log:

```text
✓ done               search_web                         1.4s
  query: "shadcn charts" · limit: 5
  └ 5 results · ui.shadcn.com/charts first
✕ error              run_sql                            0.3s
  query: "select plan, count(*) from usage group by 1"
  └ relation "usage" does not exist
▲ awaiting approval  send_email                    y approve
  to: "team@example.com" · subject: "Weekly digest"
```

The state reads the AI SDK's words: `input-streaming` and `input-available` are `◐ working`, `approval-requested` is `▲ awaiting approval`, `output-available` is `✓ done`, `output-error` is `✕ error` with its `errorText`, `output-denied` is `○ denied`. Common words (`running`, `ok`, `failed`) work too. The name comes from `toolName` or the other call roles, the time from `duration`, or live from `at` while the call works. A call awaiting approval shows the panel's action keys at its right, so `y approve` runs the action on that call after the usual y/N. Naming `fields.input` marks the panel as this variant in the gallery and in `--json`.

- One line: `✓ 12 · ◐ 1 search_web · ▲ 1 awaiting · ✕ 1 error`; narrow, the done and denied counts go first.
- Hover a call: its name, state, time and whole input. Enter opens the whole call, input and output.
- `--print` draws every call as at rest; `--json` adds each call's `input`.
- **Motion**: in, the cards arrive top down. Update: a working call's dots roll (`●•·`) beside its word and its time counts up; a call that finishes draws its check a stroke a frame (`⠄ ⢄ ⢤ ⢼ ✓`) while the first line of its output types in; an error shows `✕` and toasts. Attention: a call awaiting approval puts `▓ 1 awaiting` in the title, breathing, and toasts once (`Tools: send_email awaiting approval`). Rest: the glyph and word per call.

```toml
[[panel]]
title = "Tool calls"
id = "tools"
source = "chat"
kind = "calls"
items = "messages[-1].parts"
fields = { input = "input", at = "started" }

[[action]]
key = "y"
label = "approve"
panel = "tools"
tool = "approve_tool_call"
args = { id = "{toolCallId}" }
```

### tree

After shadcn's file tree and collapsible sidebar, and the size view of disk usage tools. A `tree` panel reads its rows as nodes and draws them depth first:

```text
▾ app                         ██████████ 7,330
├─ ▾ src                      ███████▌   5,480
│  ├─ ▾ ui                    █████▎     3,870
│  │  ├─ ✓ table.rs           ██▏        1,520
│  │  └─ ◐ cards.rs           █▍         1,010
│  └─ ✕ spec.rs               ▉            640
└─ ▸ tests                    ▉            600
```

`label` names each node. As a path (`files[].path`, `src/dash/ui.rs`), every prefix becomes a folder. With `fields = { id = "nodes[].id", parent = "nodes[].parent" }`, `label` is the name and each row hangs under its parent; a row whose parent is missing or unknown is a root, and a loop is drawn once. An id is its value as written, so `1` and `"1"` are two nodes, and two nodes of one name stay two: a fold, the selection and a flash follow the id, not the name. `value` is the node's size: a folder shows its own value plus everything under it, children go largest first, and the bar is a share of the largest root. Without `value` every row counts one and rows keep their order. `fields.state` gives a node a state word, drawn as a glyph (`✓` done, `◐` working, `▲` blocked, `✕` failed, `○` other); a leaf without one shows `·`. In a narrow pane the bar goes first. The leftmost guides also go when a deep row needs room for its branch and name. Names that still do not fit end with `…`.

Use `bars = false` to hide each node's bar and number and give its name more room. Values still determine sorting and totals and remain available on hover and in `--json`.

- Keys: `↑↓` walk the nodes shown, `←` folds a node or goes to its parent, `→` opens a folded node or goes to its first child, `/` filters by name and keeps each match's ancestors.
- One line: `app 7,330 · 12 items · largest src 75%`, whole parts only, with `▲ 1 blocked` when a fold hides one.
- Hover a node: `app/src/ui/cards.rs · 1,010 · 14% of app · working`.
- `--print` opens the tree to the depth that fits and counts the rest: `+5 more`. `--json` nests `tree` with each node's `name`, `path`, `value`, `state` and `children`.
- **Motion**: in, the rows arrive depth first, top down, while their bars grow. Update: a changed value goes bold from its first changed digit, its folders' totals with it; a new node arrives under its parent a frame later. Opening a fold cascades its rows in, one a frame; folding is immediate. Attention: a folded node that hides a blocked or failed one turns its `▸` to the bad role, and the title breathes `▓ 1 blocked in tests`, the panel's one loop. Rest: the nodes, their sizes and states.

```toml
[[panel]]
title = "Project by lines"
source = "repo"
kind = "tree"
label = "files[].path"
value = "files[].lines"
fields = { state = "files[].status" }
format = "int"
```

### token_meter

After AI Elements' Context and assistant-ui's context breakdown and cost meter. One bar holds the four kinds of token against the context window, each in its own fill as well as its colour: `█` input, `▓` output, `▒` reasoning, `░` cache read, then `·` for the room left. Beside it: `62% used`, with `high` from 80% and `full` at 100% in the warn and bad roles, and the amounts (`124k/200k`). Past the window the share is its real size and says so, `120% used over limit`, while the bar stays full; a window of 0 reads `over a 0 limit` with a full bar once anything is used. A count or cost that is there but no number (`"n/a"`) is the panel's error, not a zero, and so are counts or costs that add up past what a number holds. Under it the cost line, `$0.42 · in $0.12 · out $0.27 · reasoning $0.03`, and a legend that names the fills with their counts. Less than a cent reads `<$0.01`, never `$0.00`, the total included: costs add up to twelve significant digits, so 0.00000004 stays above nothing. With several rows (one per agent, named by `label`) each gets a bar and a cost line, the fullest first, and the bars, shares and amounts line up. Without a window, bars share the largest context's scale. A negative count is the panel's error.

It is its own kind rather than a `quota` option: quota draws one plain bar per row, and this one splits a bar into parts and carries a cost. It shares quota's words for 80% and 100%.

`items` names the rows (default: the first list in the result, else the result as one row), and `fields` maps a role to a path when the default names do not match: `input` (`input_tokens`, `prompt_tokens`), `output` (`output_tokens`, `completion_tokens`), `reasoning`, `cache` (`cache_read_input_tokens`, `cached_tokens`), `max` (`context_window`), `cost` (`cost_usd`; without it the parts' costs are added), and `input_cost` and the rest (`costs.input`). A panel `max = 200000` sets the window for every row.

- One line: `136k/200k 68% used · $0.42 · in $0.12 · out $0.27`, then `136k/200k 68% used · $0.42`, then `68% · $0.42`. With agents: `opus 85% high · mid 50% · small 10%`.
- Hover a row: `opus · 170k of 200k tokens (85%) · in 150k · out 20k · $0.50 in all`. ↑↓ pick a row and Enter opens it.
- `--json`: `{used, max, share, over, word, parts, costs, cost}` (`share` is the real ratio, 1.2 past the window), or `{rows: [...]}` for several.
- **Motion**: in, the bar fills left to right in its order, input first, over half a second. Update: each part settles on its new size in eighths, and the cost goes bold from its first changed digit for 300 ms. Attention: crossing 80% or 100% pulses the share reversed twice, then it stays bold beside its word, and a toast says so (`Context: 88% used high`). Rest: the bar, the share with its word, and the cost line.

```toml
[[panel]]
title = "Context"
source = "session"
kind = "token_meter"
items = "usage"                 # input_tokens, output_tokens, context_window, costs.input ...

[[panel]]
title = "Agents' context"
source = "fleet"
kind = "token_meter"
items = "agents"
max = 200000
fields = { label = "name", cost = "spend.usd" }

### badges

After shadcn's badge. A `badges` panel draws a pill per row of `items`, left to right, onto as many lines as it needs:

```text
● open 12   ▲ blocked 2   ✕ failing 1   ✓ merged 31
○ drafts 0   ▲ vs last week +12%
```

A pill is a glyph, a word and its count in bold. The glyph comes from the `state`, else from the word: `merged`, `done` and the like read `✓` in the good role, `failed` and `error` `✕` in the bad, `blocked` and `waiting` `▲` in the warn role, and the rest `●` in the panel's colour. A count written with a sign (`+12%`, `-3`) is a move: `▲` or `▼`, good or bad by `good` as on a stat card. A count of zero dims to `○`. A word over 16 cells is cut in its pill; hover shows it whole. An object of counts, `{"open": 12, "merged": 31}`, makes a pill a key, in its order. When the box has fewer lines than the pills need, the last line ends in `+3` for the rest. The roles default to `label` (or `name`, `word`, `title`), `value` (or `count`, `n`, `total`), `state` (or `status`, `tone`) and `waiting` (or `needs_owner`, `attention`); `fields` sets any of them.

- Use `←→` or a click to select a badge. A second single click clears the highlight. Double-click a badge to open its details. If the panel has an action, `Enter` asks y/N with `{label}` filled from the badge. Otherwise `Enter` opens its details.
- One line: the same pills, the smallest counts dropped into `+3` as it narrows, what waits on the owner last, then the words: `▲ 2  +4`.
- Hover a pill: `blocked 2 · waiting on you`.
- `--print` wraps every pill that fits the panel's lines. `--json`: per badge its `label`, `value`, `text`, `state` and `waiting`.
- **Motion**: in, the pills arrive left to right. Update: a changed count steps from its old value and its changed digits flash in the panel's colour, through the shared gate; a new pill pings where its glyph goes; a pill at zero dims. Attention: a pill waiting on the owner (`waiting = true`, or a blocked state) is named in the title, where it breathes in steps: `▓ blocked 2`. Rest: the pills.

```toml
[[panel]]
id = "prs"
title = "Pull requests"
source = "github"
kind = "badges"
items = "counts"

[[action]]
key = "o"
label = "List them"
panel = "prs"
exec = ["gh", "pr", "list", "--search", "--", "{label}"]
```

### changelog

After shadcn's changelog and status-page blocks. A `changelog` puts its entries newest first along a rail, a `●` at each and a `│` between:

```text
▲ Search slow · 5 Dec                              46m ago
│ investigating → identified → monitoring → resolved
│ Search takes up to 8 s.
│
● v4.2 · 4 Dec · [New]                              1d ago
│ Saved views
│ • Saved views keep a filter
│ • Faster boards
│ … 4 more lines
│
✓ Webhooks delayed · 1 Dec                          4d ago
```

An entry is a row of `items` (the first array when unset). Its header is the version (else the title), the day (with the year when not this year), the tag in brackets in the panel's colour, and the age at the right. The title follows when there is a version. The notes are Markdown, as in a `text` panel, wrapped with bullets hanging; the list shows three lines of each and counts the rest. An entry with a `status` is an incident: its stages `investigating → identified → monitoring → resolved` with the one reached bold, `▲` on the rail while it is open and `✓` once resolved. A status outside the four shows as written. The header drops its age, then its tag, then its day as the box narrows, and the stages shorten to `identified 2/4`. The role names default to `version`, `date` (or `published_at`, `at`, `created_at`, `time`), `tag` (or `label`, `type`, `kind`), `title` (or `name`, `summary`), `body` (or `notes`, `text`, `description`) and `status` (or `state`); `fields` sets any of them.

- Keys: `↑↓` an entry; `Enter` opens the whole entry, its notes as written. Click an entry to select it. A second single click clears the highlight.
- One line: an open incident first, else the newest entry: `v4.2 · 4 Dec · 6 changes · 1d ago`, dropping whole parts from the right.
- Hover an entry: `v4.2 · Fri 4 Dec 2026 · 6 changes · 1d ago`.
- `--print` shows the newest entries in full and counts the rest: `+2 older`. `--json`: per entry its `version`, `date`, `at_ms` (Unix milliseconds, so entries in one second stay apart), `tag`, `title`, `body`, `status` and `changes`.
- **Motion**: in, the rail traces down and the entries arrive along it. Update: a new entry opens at the top two rows a frame, pushing the rail down, and the title pings. Attention: a newly opened incident's `▲` pulses once (bold, hollow, steady, 0.4 s a step) and a toast names it. Rest: the list.

```toml
[[panel]]
title = "Releases"
source = "status"
kind = "changelog"
items = "changes"
```

### a2ui

A panel whose source draws it. An MCP server author ships their own panel as A2UI, and every faceplate user sees it with no new faceplate build:

```text
╭ Deploy ─────────────────────────────── 12s ago ╮
│ Deploy api v2.14                               │
│ ✓ build passed                                 │
│ ✓ tests 412 passed                             │
│ ◐ canary 25% of traffic                        │
│ ○ rollout waits for you                        │
│ ┌────────────────────────────────────────────┐ │
│ │ Acknowledge                                │ │
│ └────────────────────────────────────────────┘ │
╰────────────────────────────────────────────────╯
```

- `source` is any source. `path` (optional) says where the UI is in its data; without it the whole result is read.
- If the data is A2UI messages (a list of `createSurface`, `updateComponents` and `updateDataModel` messages, in `structuredContent`, a JSON text block, or an embedded resource whose mime type says `a2ui`), they are drawn as they are. Anything else goes through the tool result mapping that `faceplate render` uses, so any tool result can be a panel: objects as `key: value` lines, lists as cards, number lists as sparklines.
- MCP Apps (HTML `ui://` resources) are not drawn: the panel shows the result's text fallback under one line saying so.
- The panel draws in the terminal's colours, by theme role, with no painted backgrounds. The margins a2ui-tui leaves around each component for a full screen are dropped, so it fits small boxes. Images show as their description in brackets.
- Use `↑↓`, PgUp, PgDn, Home, End or the wheel to scroll. `g` and `G` scroll when the board has no action on those keys. Use `←→` to pick a button and Enter to press it.
- A click on a button with a board action opens that action’s question. The button’s label must be on screen. Click an unbound button to select it and see its status. A second single click clears the selection, and a double-click opens its details. A click on empty panel space clears the selection.
- A complete `.md` path drawn in the panel can open the reader. It must lead inside the board’s folder, including through symlinks. A click on the path opens the reader even when the path is part of a button label.
- One line, and `--json`'s `summary`: the first heading, else the first text, else `N items`. `--json` also gives `buttons` (each one's A2UI action `name`, `label` and the row its action reads), `components`, `app` and the sanitized `messages`.
- **Motion**: in, the rows arrive top down, as in a text panel. Update: the surface is laid out again and draws whole. Rest: the surface.

**Buttons.** A button runs nothing by itself. It runs only an `[[action]]` the board defines for that panel, matched by the button's A2UI action name with `on`:

```toml
[[panel]]
id = "deploy"
title = "Deploy"
source = "deploys"
kind = "a2ui"
path = "card"

[[action]]
key = "a"
label = "Acknowledge"
panel = "deploy"
on = "ack"
exec = ["deployctl", "ack", "--", "{deploy}"]
confirm = "Acknowledge the deploy?"
```

- The action goes through the usual path: its confirm with the exact command or tool and final arguments, the same hostile-data rules as any row (a value never becomes the program or an option; free text goes after `--`), and the button can be pressed only when the frame showed its label and the action context still matches.
- `{fields}` read the pressed button: `{name}` its action name, `{label}` its words, `{button}` its component id, and each key of the A2UI action's `context`, a path in it read from the surface's data.
- With `input = "..."` the action asks for a line first; what you type fills both `{input}` and `{value}`.
- The action's own key presses its button too. A button with no matching action is drawn dim, and pressing it says which button has no action.
- `on` needs `panel` to name an `a2ui` panel; two actions cannot be on one name in one panel. A button inside a template list is drawn but cannot be pressed.

**Safety.** What a server sends is untrusted. Every string has control characters stripped and is cut at 4,000 characters; lists and objects keep 200 items; data nests at most six levels; a surface keeps 800 components and draws at most 500 rows. Only the first surface is drawn. Number and currency precision is limited to 20 places. Button rows have a 4 KB limit each and a 64 KB limit together. A component tree that contains itself, nests more than 32 deep or would draw more than 50,000 components is not drawn; the panel says why. Images appear as descriptions. URLs and filenames in image components never load.

**A server returning A2UI.** A tool's result can carry the UI as its `structuredContent`, or as a JSON text block:

```json
{"content": [{"type": "text", "text": "[{\"version\": \"v1.0\", \"createSurface\": {\"surfaceId\": \"deploy\", \"catalogId\": \"basic\"}}, {\"version\": \"v1.0\", \"updateComponents\": {\"surfaceId\": \"deploy\", \"components\": [{\"id\": \"root\", \"component\": \"Column\", \"children\": [\"title\", \"ack\"]}, {\"id\": \"title\", \"component\": \"Text\", \"text\": \"Deploy api v2.14\", \"variant\": \"h3\"}, {\"id\": \"ack\", \"component\": \"Button\", \"child\": \"ack_label\", \"action\": {\"event\": {\"name\": \"ack\", \"context\": {\"deploy\": \"api v2.14\"}}}}, {\"id\": \"ack_label\", \"component\": \"Text\", \"text\": \"Acknowledge\"}]}}]"}]}
```

## Things that move

Twelve more kinds show markets, messages, places and flows that change while you watch. They follow "How the dashboard moves": motion plays only for a reason (data arrived, a value changed, someone must act, a line was crossed), steps under 3 Hz, and every kind rests on a still frame that reads on its own. Each section ends with a Motion line: what draws on the first data (in), on new data (update), when something needs you (attention), and the still frame (rest). `motion = false` and `FACEPLATE_REDUCED_MOTION=1` show the rest frame at once, and `--print` always does. The gallery has each on made-up data; run `python3 gallery/sim.py --watch gallery/data` beside it to see them move.

Like the plots, the kinds that read whole rows need no paths: `items` names the rows (or, for an order book, the object that holds both sides) and `fields` points a role elsewhere when the names differ.

### orderbook

Asks over bids with the spread between them. Each level shows its price, its size and the running total out from the spread, and a depth bar that grows from the right edge toward the numbers: asks in the bad role with `▓`, bids in the good role with `█`, so the sides read apart without colour. The best level on each side is bold. Prices and sizes keep the decimals the data writes them with (`0.500`), so the columns line up. The spread row says `spread 0.5 · 0.8 bp`, or `crossed by 0.5` when the best bid is over the best ask. A level of size 0 is one the exchange removed. Up to ten levels a side show; arrows walk every level and the window follows. Hovering a level gives `ask 62,874.5 · 0.812 · cum 4.100 · 0.6 bp from mid`. One row high, it is `bid 62,874.0 × 1.200 │ ask 62,874.5 × 0.812 · spread 0.5 · 0.1 bp`, dropping the sizes, then the words, then all but the spread as it narrows.

| Role | Names it looks for |
|---|---|
| `bids`, `asks` | `bids`, `bid`, `buy`, `buys`, `b`; `asks`, `ask`, `sell`, `sells`, `a`: lists of levels |
| `price`, `size` | `price`, `px`, `p`, `rate`; `size`, `qty`, `quantity`, `amount`, `volume`, `sz`, `q` |

A level is an object or an exchange's `[price, size]` pair; numbers may be strings. `group = 0.5` buckets prices to that step (bids round down, asks up) and adds the sizes. `warn` and `bad` are spreads in basis points. A price or size that is not a number, or a negative size, is a panel error naming the row (`asks row 3: size lots is not a number`).

```toml
[[panel]]
title = "BTC-USD book"
source = "markets"
kind = "orderbook"
items = "book"                  # the object with bids and asks
group = 0.5
warn = 2                        # bp
```

Motion: in: the spread row first, then levels cascade out from it, asks up and bids down, each bar growing from the right edge, within 600 ms · update: a changed size goes bold from its first changed digit for 300 ms (none flash when over a quarter change); bars settle on their new totals; a new level grows its bar in; a level that left keeps its row for three frames, dimming through `▓ ▒ ░`, then the rows close · attention: a spread that crosses `warn` or `bad` pulses reversed twice, then holds bold beside its word · rest: the ladder with every number.

### odometer

A kpi whose digits roll. It takes the same keys as `kpi` (`value`, `agg`, `format`, `warn`, `bad`) and draws the same big digits, change line and crossing alarm. When the value changes, each digit that changed rolls through the digits between the old and the new one, up for a rise and down for a fall, while the digits left of the change hold still. The `▲ +12` line updates once the roll ends. Hovering the number gives the exact value and the one before: `1,284 · was 1,261`. The rest frame is the kpi's, so `--print` and `--json` never show a half-rolled digit.

```toml
[[panel]]
title = "Requests per second"
source = "metrics"
kind = "odometer"
value = "now.rps"
```

Motion: in: the digits roll up from zero in four steps · update: each changed digit rolls through the digits between, up for a rise and down for a fall, within 300 ms; digits left of the change hold, and the change line follows at the end · attention: a crossing of `warn` or `bad` pulses reversed twice, then bold, and posts a toast · rest: the number and its change line.

### notifications

Two-line cards, newest on top, as an app's notification centre shows them. The first line is a glyph for the card's type, its title and its age (`2m ago`), with `●` while it is unread; the second is the detail, muted. Unread titles are bold, and the panel's title counts them: `● 3 unread`. The glyph comes from the type word: `$` for payments and orders, `@` for mentions and messages, and `✓ ✕ ▲ ◐` for words that mean done, failed, waiting and working; anything else is `◆`. Cards that do not fit end in `+12 older`, and arrows walk them all. Hovering a card gives its whole detail. One row high it is `● 3 unread · Payment received · 2m`, dropping the age, then the title.

| Role | Names it looks for |
|---|---|
| `title`, `detail` | `title`, `subject`, `summary`, `what`, `name`, `text`; `detail`, `body`, `description`, `desc`, `message`, `msg` |
| `at` | `at`, `time`, `ts`, `timestamp`, `date`, `created_at`, `created` |
| `read`, `unread` | `read`, `seen`, `is_read`, `read_at` (a time counts as read); `unread`, `new`, `is_new` |
| `type`, `needs` | `type`, `kind`, `category`, `level`, `severity`; `needs`, `needs_owner`, `action_required`, `urgent` |

Without a read or unread flag a card shows no `●`. A time it cannot read shows as written. To mark a card read from the board, give the panel an `[[action]]` (such as `key = "r"`, `label = "Mark read"`); it runs on the selected card after a y/N.

```toml
[[panel]]
title = "Inbox"
source = "app"
kind = "notifications"
items = "notifications"
```

Motion: in: cards cascade top down, one a frame · update: a new card enters at the top while the others step down a row a frame; the title pings and counts the unread · attention: a card that needs the owner breathes its glyph until it is read · rest: cards with titles, details and ages.

### reasoning

A model's thinking, as a chat app shows it. While the data says it is still working, a header `◐ Thinking… 12s` sits over the text, which shows its last lines under a rule. When it is done the panel folds to one line, `✓ Thought for 14s · 38 lines`, and Enter opens the whole text. A chain of thought shows its steps under the header as `✓ ◐ ○` lines with the sources each one used as `[docs.rs]` chips. The time is the data's own `secs`, its start to its end, or, while it streams, its start to now. Hovering the header gives the time and the number of lines. One row high it is `◐ Thinking 12s · "checking the merge…"`, or `✓ Thought for 14s · 38 lines` when done.

| Role | Names it looks for |
|---|---|
| `text` | `text`, `reasoning`, `thinking`, `content`, `output`, `message` |
| `state`, `done` | `state`, `status` (a word for working or done); `done`, `finished`, `complete`, `is_done` |
| `started`, `ended`, `secs` | `started`, `started_at`, `start`, `since`; `ended`, `ended_at`, `finished_at`, `done_at`; `secs`, `seconds`, `elapsed`, `duration` |
| `steps` | `steps`, `chain`, `chain_of_thought`: a list of strings or rows with `label`, `state` and `sources` |

`items` names the object (default: the result). A plain string is the text of a finished thought. An end time means done. Steps that are not a list, or a `secs` that is not a number, are a panel error.

```toml
[[panel]]
title = "Reasoning"
source = "agent"
kind = "reasoning"
items = "thought"
```

Motion: in: the header, then the text types in · update: new text types on; the shimmer brightens one letter of `Thinking…` at a time at 3 Hz, only while streaming, as the panel's one loop; done draws the check and folds the text away in two steps · attention: none · rest: `✓ Thought for 14s · 38 lines`, or the header and the last lines while it streams.

### globe

Places on a globe that turns to what just happened. It is an orthographic globe in braille, drawn from Ratatui's coastline, with the far side hidden. Each place on the near side is a marker, `●`, or `✕` when its state means down, with its name and value beside it where there is room. The globe faces the newest event (the place with the latest `at`), a place that just went down, or the place you select, and rests there. Routes between places draw as great circles (dashed when failed). With room beside it, the places are listed with their ages, `○` for one on the far side; the last row says `12 places · newest Tokyo 2s ago · ✕ 1 down`. Under 30 columns or 8 rows it is the map's list. Hovering a marker gives `Tokyo 120 · 2s ago · 35.7°N 139.7°E`.

| Role | Names it looks for |
|---|---|
| `label`, `lat`, `lon` | as `map`: `name`, `label`, `city`...; `lat`, `latitude`; `lon`, `lng`, `long`, `longitude` |
| `value`, `state`, `at` | `value`, `count`, `total`; `state`, `status`; `at`, `time`, `ts`, `last`, `last_seen`, `updated` |
| `routes` | `routes`, `arcs`, `links`, `flows`: a list beside the places, each with `from` and `to` (a place's name, or an object with `lat` and `lon`), `rate`, `count` and `state` |

A place without a latitude and longitude on Earth is left out, as the map does. A route to a name that is not a place is a panel error (`routes row 2: no place called Paris`).

```toml
[[panel]]
title = "Requests by region"
source = "edge"
kind = "globe"
items = "places"
```

Motion: in: the outline traces from 12 o'clock, the land sweeps in, the markers ping in one by one (`· ∘ ○ ◌`), then the routes trace · update: the globe turns to the newest event over six frames on 24 angles and its marker pings; a new route traces from its start · attention: a place that goes down turns to the front, shows `✕`, pulses reversed twice and posts a toast · rest: a still globe facing the newest event or the selection.

### trades

A time-and-sales tape, as a variant of `log`: prints newest on top. A row is `12:01:03.120  ▲ BUY  0.512 @ 62,874.5` and a bar of the size against the largest print shown, in the side's colour. A print at least `large` is marked `★`, its size bold. The title says `buy 61% · 20/s · vwap 62,871.2`: the buyers' share of the size, prints a second, and the volume-weighted price. A narrow box drops the bar, then the milliseconds, then the time, then the side's word; the one-line form is `▲ 62,874.5 ×0.512 · buy 61% · 20/s`, dropping stats from the end. Hovering a print gives `BUY 0.512 @ 62,874.5 · 32,191.74 notional · 2026-12-05 19:46:39.120`. Click once to select it. A second single click clears the highlight.

The rows (`items`) have `time`, `side`, `price` and `size`, by those names or `ts`, `qty`, `amount`, `px` and the like. An exchange's array `[time, price, size, side]` reads too. A side of `buy`, `b`, `bid` or `true` is a buy; `sell`, `s`, `ask` or `false` a sell; anything else is `—`. Times in seconds, milliseconds or ISO all read; one that is not a time shows as written. A price or size that is not a number is a panel error. `--print` gives the stats and the three newest prints.

```toml
[[panel]]
title = "BTC tape"
source = "trades"
kind = "trades"
items = "trades"
large = 4    # ★ at this size
alert = 10   # a toast at this size
```

Motion: in: the rows cascade top down on the board's entrance clock · update: new prints come in at the top one a frame and push the others down (a few a frame when more than eight came); a large print is bold for 300 ms and keeps its `★`; the title's stats settle · attention: a print at least `alert` posts a toast · rest: the tape of prints.

Known limits of the market kinds (`orderbook`, `trades`) and of times, all past what a terminal board needs:

- Order book depth rounds at no more than 300 decimals, so sizes near `1e-301` total 0.
- A `group` near `1e308` can round a price past the largest number; it shows as infinite rather than as a panel error.
- A tape whose sides differ by more than about 300 orders of magnitude (`1e308` against `1e-300`) loses the smaller side from `buy_share` and the title.
- `buy_share` in JSON is the plain ratio: a side under a millionth of the other rounds it to 0 or 1, though the title keeps `<1%` or `99%`.
- Times hold about a microsecond as Unix seconds in a float: nanoseconds apart tie, and a shorter interval reads 0 s.

### beam

Sources into a hub and the hub out to sinks: connectors into a board, webhooks into an app, MCP servers into an agent. Sources sit in a column on the left, the hub is a box in the middle and sinks are on the right, joined by rounded edges (`╮`, `╰`) that meet the hub at `┤` and `├`. Each edge's rate sits on it, short and in the panel's suffix (`42/min`). A failing edge is dashed (`╌`) and its node says `✕` in place of `●`. When the box is too small to draw it, it lists the edges, `✕ stripe → agent 42/min failing`; the one-line form is `4 in → agent → 2 out · ✕ 1 failing (stripe)`, dropping words to fit. Hovering an edge or its node gives `stripe → agent 42/min · 1,204 events · last 19:46:39 · ✕ 401 Unauthorized`. Click once to select it. A second single click clears the highlight.

| Role | Names it looks for |
|---|---|
| `hub` | `hub`, `center`, `centre`, `app`, `agent` (beside the rows; a string or an object with `name`; default `hub`) |
| `name`, `dir` | `name`, `label`, `id`, `title`, `source`; `dir`, `direction`, `side`, `flow` (`out`, `sink`, `to`, `egress`, `dest` and the like are sinks; anything else a source) |
| `rate`, `count` | `rate`, `per_min`, `per_sec`, `rps`, `throughput`; `count`, `total`, `events`, `n` |
| `state`, `error`, `at` | `state`, `status`, `health`; `error`, `last_error`, `err`, `message`; `at`, `last`, `last_event`, `updated`, `time` |

`items` names the edges. A row that is not an object is left out; one with no name is `edge 3`. A `rate` or `count` below zero, infinite or not a number is a panel error naming the edge (`stripe: rate -5 is below zero`); one left out is not shown. `--print` gives `4 in → agent → 2 out` and every edge.

```toml
[[panel]]
title = "Connectors"
source = "agent"
kind = "beam"
items = "edges"
suffix = "/min"
```

Motion: in: the nodes and the hub draw, then the edges trace from the sources to the hub and on to the sinks · update: an edge whose `count` rose carries one pulse, `•` with a two-cell trail, along it in five steps; its rate flashes · attention: an edge that starts failing goes dashed with `✕`, sends one pulse back from the hub and posts a toast · rest: nodes, edges and rates.

### stepper

Steps on one line, as a variant of `steps`: `✓ Cart ━━ ✓ Shipping ━━ ◑ Payment ╾─── ○ Confirm`. A finished step is `✓` and the connector after it is heavy. The current step shows how far it is as a moon (`○ ◔ ◑ ◕ ●`) and the connector after it fills by half cells to match; a step whose state is a word that means working shows `◉`. A blocked step breathes and the title counts it (`▓ 1 blocked`); a failed one is `✕`; the rest are `○`. The row under the line says `step 3 of 4 · Payment 40%`. When the names do not fit beside the dots they go under them, and when the slots are too narrow for that the steps stand one a row with their words, as `steps` draws them, around the current step. The one-line form drops words: `step 3 of 4 · Payment 40%`, `3/4 Payment 40%`, `3/4 Payment`, `3/4`. Hovering a step gives its caption, `Payment · 40%` or `Cart · done · took 20s`. Click once to select it. A second single click clears the highlight.

It takes exactly the keys of `steps`: `label` (each step's name), `value` (its state: a word, or a fraction from 0 to 1) and `elapsed` (how long a finished step took). A state that is a number outside 0 to 1 is a panel error that names the step, `step Cart: 1.2 is not a fraction from 0 to 1`, never a step drawn as done or pending.

```toml
[[panel]]
title = "Checkout"
source = "orders"
kind = "stepper"
label = "steps[].name"
value = "steps[].state"
elapsed = "steps[].seconds"
```

Motion: in: the steps trace left to right, one whole step (dot, name and connector) a frame on the board's entrance clock, the caption whole from the first · update: when a fraction rises the current connector fills toward it and the moon steps with it, settling in eighths; a step that finishes draws its check (`⠄ ⢄ ⢤ ⢼ ✓`) · attention: a blocked step breathes and the title counts it · rest: glyphs and step names.

### marquee

One row of items, as a variant of `tape`: headlines, customers or events joined by ` · `. When they fit the row holds still. When they do not, it shows the items that fit whole and how many more there are, `Rates hold for a third month · Oil slips on supply news +6`, and moves on by one item each time the source refreshes. It never moves on a timer of its own, and a row that has only just started to overflow begins at its first item. Hovering an item holds the row and gives the item whole on the bottom edge. Click once to select it. A second single click clears the highlight. The wheel moves the row an item a notch, either way, round past the ends. An item that came with this refresh is bold until the next. The one-line form is the same row at rest, so it drops whole items for the count. `--print` lists every item, one a row.

It takes the keys of `tape`. With only `value` each item is its text; with `label` too an item reads `ACME 12.50`, and `delta` adds `▲0.40` or `▼0.40`. An item is the same item across refreshes by its label, or by its text when there is no label.

```toml
[[panel]]
title = "Headlines"
source = "news"
kind = "marquee"
value = "news[].title"
```

Motion: in: items arrive left to right on the board's entrance clock · update: when the row overflows it slides by one item in four steps, only on a refresh or a turn of the wheel; items new with the refresh are bold until the next · attention: none · rest: the items that fit and `+3`.

### carousel

One item at a time, with dots under it for the rest: `● ○ ○ ○`. An item is a value or a quote. A value shows its label, the value in big digits when there is room, its change (`▲ 12%` or `▼ 0.4%`) and a line of detail. A quote shows its words in italics and `— its author` under them. `←` and `→`, the wheel, a click on a dot, or a click on `‹` and `›` at the ends move to another item. It never moves on a timer. When a refresh changes an item, the carousel moves to it once and its number rolls to the new value; it stays put while the pointer is on it. Hovering gives the item's caption on the bottom edge: `1/4 Revenue $48.2k ▲ 12% · this month so far`. When the dots do not fit they become `3/12`, and with only one row the item reads `Revenue $48.2k ▲ 12%`. The one-line form drops words: `1/4 Revenue $48.2k ▲ 12%`, `1/4 $48.2k ▲ 12%`, `1/4 $48.2k`, `1/4`. `--print` lists every item one under another, `1/4 Revenue $48.2k ▲ 12%`, and `--json` gives each item's numbers.

It reads `items` (the list of items) and these roles from each, with the paths tried when `fields` leaves one out:

| Role | Tried in order |
|---|---|
| `label` | `label`, `name`, `title`, `metric`, `key` |
| `value` | `value`, `amount`, `total`, `count`, `v` |
| `delta` | `delta`, `change`, `diff`, `trend` |
| `quote` | `quote`, `testimonial`, `text`, `body` |
| `author` | `author`, `by`, `who`, `from` |
| `detail` | `detail`, `note`, `caption`, `description`, `subtitle` |

A value or change that comes as text is shown as written, so `"$48.2k"` and `"+12%"` keep their signs and units; a number takes the panel's `format`. An item with a quote is a quote.

```toml
[[panel]]
title = "Highlights"
source = "summary"
kind = "carousel"
items = "cards"
```

Motion: in: the first item's digits roll up from zero and the dots arrive left to right, on the board's entrance clock · update: a move slides in two steps, half way then there; a refresh that changes an item moves to it once and its changed digits roll to the new value · attention: none · rest: one item and the dots.

### orbit

A centre (a lead, a service) with its satellites on braille rings, one ring per state: working on the inner ring, blocked and failed on the middle one, idle, done and to do on the outer one. Each satellite is a glyph and a short name: `◐` working, `▲` blocked, `✕` failed, `✓` done, `○` idle or to do. Names sit on the outer side of their glyph, so they clear the centre. Satellites on a ring are spread evenly round it in the data's order, and the rings are staggered so they do not line up. Blocked satellites breathe and the title counts them, `▓ 2 blocked`. Hovering a satellite gives `motion · blocked · waiting on review · since 19:46:19` on the bottom edge. Click once to select it. A second single click clears the highlight. Enter opens its row. A box under 30 cells wide or 9 rows tall lists a satellite a row, ring by ring, with its message. The one-line form drops words: `◐ 4 working · ▲ 2 blocked · ○ 1 idle`, `◐ 4 · ▲ 2 · ○ 1`, `▲ 2 blocked`, `▲ 2`. `--print` gives the counts, then each ring: `working: core, charts`, `blocked: motion`.

It reads `items` (the satellites) and these roles, with the paths tried when `fields` leaves one out. `centre` is read from the whole result, the others from each satellite.

| Role | Tried in order |
|---|---|
| `centre` | `centre`, `center`, `hub`, `lead`, `service` |
| `name` | `name`, `label`, `id`, `agent`, `title` |
| `state` | `state`, `status` |
| `message` | `message`, `msg`, `task`, `doing`, `detail`, `note` |
| `at` | `at`, `updated`, `since`, `time`, `last` |

```toml
[[panel]]
title = "Fleet"
source = "fleet"
kind = "orbit"
items = "agents"
fields = { centre = 'lead ?? "lead"', message = "last_line" }
```

A satellite that becomes blocked or fails posts a toast, `motion blocked: waiting on review`.

Motion: in: the rings sweep clockwise from twelve o'clock on the board's entrance clock and each satellite pings in as the sweep reaches it · update: a satellite whose state changes travels to its place on the new ring in four steps, the short way round, a dot marking where it stood a step before; the others on the rings it left and joined slide to their new places with it; one that finishes draws its check (`⠄ ⢄ ⢤ ⢼ ✓`) · attention: blocked satellites breathe and the title counts them · rest: the rings with glyphs and names.

### routes

Routes between places on a world map, as a variant of `map`. Each route is an arc in braille raised above the straight line from its origin to its end, with its rate at its midpoint (`1.2k/s`, short, in the panel's suffix) and a marker and a name at each end. A failed route is dashed and its rate says `✕`. `dots = true` draws the land as a lattice of dots instead of a coastline. On a tall box the routes are listed under the map, highest rate first; the last row says `8 routes · top London → New York 1.2k/s · ✕ 1 failed`. Under 30 columns or 8 rows it is that list alone. Hovering an arc or its rate gives `London → New York 1.2k/s · 5,000 so far`.

The rows are the routes (`items`), each with `from` and `to` (a place's name, or an object with its own `lat` and `lon`), `rate`, `count` and `state`; the places come from `places` beside them, with the roles of `globe`. A route to a name that is not a place is a panel error, and so is a name that two places share: give them an `id`, or write the end out with its `lat` and `lon`. A route goes the short way round, so one from 170°E to 170°W leaves one edge of the map and comes in at the other. A `rate` or `count` that is below zero, infinite or not a number is a panel error that says which; one left out is simply not shown.

```toml
[[panel]]
title = "Requests between regions"
source = "edge"
kind = "routes"
items = "routes"
suffix = "/s"
dots = true
```

Motion: in: the arcs trace from origin to end one after another, each endpoint pinging as its arc lands · update: a route whose `count` rose carries one pulse, `•` with a two-cell trail, along its arc in five steps; a changed rate flashes from its first changed character; a new route traces from its start · attention: a route that fails goes dashed with `✕`, pulses reversed twice and posts a toast · rest: arcs, rates and endpoint names.

### column_chart

Vertical columns for a value over labels such as months, days or versions. `bar` stays horizontal and ranked; this is the shape people expect for periods. Each column is one to six cells wide, as wide as the box allows, and ends in an eighth block, so heights differ by an eighth of a row. The y axis has three round ticks. X labels thin to every nth, counted from the newest, so none is cut, and the picked one always shows. A value is written over its column where it fits. `series` or `split_by` draws the series side by side, each in its own texture (`█ ▓ ▒ ░`) and colour; `stack = true` stacks them, with the total over each column, and a negative part is then a panel error. A value that is there but not a number (`"NaN"`, `"inf"`, `"oops"`), or parts that add up past what a number holds, is a panel error naming the series and label; this holds for every charts2 kind that reads `series` or `split_by`. A column the data gives no value draws nothing and reads `—`, left out of the total, max and min, never counted as 0. Otherwise a negative value hangs below a zero rule (`▔`), in half rows. Labels that are all times read in time order, whatever order the feed sent them in. When the columns do not all fit, the newest show, and the window follows the selection. The last line reads `12 columns · last Dec $48.2k · total $506.1k · max Nov $52.1k · min Feb $31k`. Under seven rows the panel is `▃▅▇█▆ Dec $48.2k · max Nov $52.1k`, then `Dec $48.2k`, with the rest of that line under it. Arrows walk the columns, and the bottom edge gives every series at the one picked. With `warn` or `bad`, the newest total says `warn` or `bad` when past the line.

Motion: while the first data loads, a skeleton of columns in shades with the scan across it. Then the columns grow from the baseline in eighths, one after another left to right, within 500 ms. On a change each column settles to its new height in eighths within 300 ms, a new period grows in at the right, and a changed value over its column goes bold from its first changed digit, unless over a quarter of the values changed at once. The newest total crossing `warn` or `bad` pulses reversed twice, then holds bold, with a toast. At rest the columns, their values and the last line read on their own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Revenue by month"
source = "billing"
kind = "column_chart"
label = "months[].month"
value = "months[].revenue"
format = "compact"
prefix = "$"

[[panel]]
title = "Signups by plan"
source = "billing"
kind = "column_chart"
label = "months[].month"
series = ["months[].free", "months[].pro", "months[].team"]
stack = true
```

### diverging_bar

Signed changes from one zero, a variant of `bar` (which clamps negatives to zero): movers, deltas, variance. One rule `│` stands at the true zero, so a range that runs both ways about equally centres it. Rises grow right in eighths in the good role; falls grow left in the bad role, their last cell in half blocks (`▕ ▐`). Every row ends in its value with its sign and glyph, aligned in one column: `▲ +15.34%`, `▼ −1.41%` (a true minus), `= 0`. Rows sort by value, highest first, unless `sort` says otherwise. The last line counts them and names the ends: `4 up · 2 down · best INITC +15.34% · worst HOOLI −4.3%`. Hovering or picking a row gives `HOOLI ▼ −4.3% · 6th of 6 by change`. In one row: `▲ INITC +15.3% · ▼ HOOLI −4.3% · 4 up 2 down`, then without the count, then the best alone. A row past `warn` or `bad` says the word after its value.

Motion: while the first data loads, a skeleton of rows in shades with the scan. Then the bars grow out of the zero rule both ways, one row after another, within 500 ms. On a change each bar settles in eighths within 300 ms; a bar that crosses zero shrinks to the rule and grows on the other side, its `▲` or `▼` flipping at the rule, while its number already reads the new value. Changed values go bold from their first changed digit, unless over a quarter changed at once. A row crossing `warn` or `bad` pulses reversed twice, then holds bold, with a toast. At rest the bars, the signed values and the last line read on their own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Movers, change %"
source = "prices"
kind = "diverging_bar"
label = "symbols[].symbol"
value = "symbols[].change_percent"
format = "number"
suffix = "%"
warn = -4                      # falling: a lower value is worse
bad = -8
```

### combo

Columns and a line over the same labels, each on its own axis in its own unit: revenue in dollars on the left, margin in percent on the right. The first `series` path draws columns, in a lighter texture (`▓`) than a column chart's, ending in eighths; each next path draws a braille line through the middle of each column. Where a line and a column meet in one cell, the line's dots win, so both read. Each axis has three round ticks in its series' format, which a `{ path, title, format, prefix, suffix }` entry sets. The legend gives each series' last value: `▓ revenue $48.2k  ● margin 31%`. `target` draws a dotted threshold `┄` on the line's axis, its value at the right. The last line reads `12 columns · revenue total $506.1k · margin avg 31% · last Dec $48.2k · 31%`. In one row: `revenue $48.2k ▼ 7.5% · margin 31% ▼ 2 pt`, the columns' change in percent and a percent line's in points, then without the changes, then the columns' value alone. Hovering or picking a column gives both values, `Nov · revenue $52.1k · margin 33%`, and marks the line's point there. With `warn` or `bad`, the line's last value says the word when past a line.

Motion: while the first data loads, a skeleton of columns in shades with the scan. Then the columns grow from the baseline, and the line traces left to right over them, 500 ms in all. On a change the columns and the line settle in eighths within 300 ms, and the legend's last values go bold from their first changed digit, unless over a quarter of the values changed at once. The line's last value crossing `warn` or `bad` pulses reversed twice, then holds bold, with a toast. At rest both series, both axes and the last line read on their own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Revenue and margin"
source = "billing"
kind = "combo"
label = "months[].month"
series = [
  { path = "months[].revenue", title = "revenue", format = "compact", prefix = "$" },
  { path = "months[].margin", title = "margin", format = "int", suffix = "%" },
]
target = 30
```

### waterfall

A bridge from a start total through signed steps to an end total: MRR movement (new, expansion, contraction, churn), a P&L bridge, budget variance. Each step floats from the running total before it: rises `█` in the good role, falls `▓` in the bad role, totals `▒` in the panel's colour. A wide, tall box draws columns, with a dotted connector `┈` at each running total and every change written over a rise or under a fall (`+$12.1k`, `−$3.9k`); every step is named under its column, cut to fit. A narrow or short box draws a row per step on one shared axis, then the change and the running total: `churn ▓▓▓ −$3.9k $48.2k`. When every running total sits well above zero, the axis starts at a round number under the lowest, so the steps read, and the totals start at a break `≈`, on the axis too (`≈$30k┤`). Rows read by role, like timeline: `label` (`name`, `label`, `step`, `title`, `category`), `value` (`value`, `amount`, `delta`, `change`) and `total` (`total`, `is_total`, `subtotal`, `type`, `kind`: `true`, or a word such as `total`, `subtotal`, `start` or `end`). A total resets the running total. When the data has no end total, one named `end` closes the bridge with the steps' sum. When a total disagrees with the steps before it, the last line says so in the bad role: `✕ the steps add up to $48.2k, end says $48.1k`. The check adds the steps in the decimals the data wrote, so 0.1 + 0.2 closes on 0.3 and a +2 on 10,000,000,000,000,000 does not close on the same number. Otherwise it reads `start $40k · end $48.2k · net +$8.2k · 4 steps`. In one row: `$40k → $48.2k · +$12.1k new · −$3.9k churn`, then `$40k → $48.2k · net +$8.2k`, then the ends. Hovering or picking a step gives `+$12.1k new · running $52.1k`. With `warn` or `bad`, the end total alarms when it crosses a line.

Motion: while the first data loads, a skeleton of columns in shades with the scan. Then the bridge builds: each step grows from the running total in eighths, one after another, its connector drawn as it lands, the end total last, within 500 ms. On a change the steps that moved settle within 300 ms, the rest stay still. The end total crossing `warn` or `bad` pulses reversed twice, then holds bold, with a toast. At rest every step is signed and every total plain; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "MRR movement"
source = "billing"
kind = "waterfall"
items = "mrr"                   # rows such as { step = "new", amount = 12100 }
format = "compact"
prefix = "$"
```

### depth

An order book's depth: price across with the mid in the middle, cumulative size up. Bids fill a stepped area to the left in the good role (`█`), asks to the right in the bad role (`▓`), in vertical eighths so each level's step stays crisp. A `┊` marks the mid. The header gives `mid 62,874.5 · spread 0.5 (0.08 bp) · bids 230.4 · asks 208.81`, each side's size within the window, then `within 0.08%` and, when the window leaves some of the book out, the whole book's sizes (`book 293.11 / 265.18`), which the last line gives too; a crossed book (best bid over best ask) says `✕ crossed` there instead of a spread. `window = 0.08` shows the prices within 0.08% of the mid; without it the chart reaches the farthest level. The window's ends and the mid sit under the plot, and the last line reads `bids 230.4 within 0.08% · asks 208.81 · imbalance +5% · 48 levels`. The book reads by role, as the `orderbook` kind does: `items` names the book (or the result is the book), `bids` (`bids`, `buy`, `buys`) and `asks` (`asks`, `sell`, `sells`) are lists of levels, and each level gives `price` (`price`, `px`, `p`, or the first of a pair) and `size` (`size`, `qty`, `quantity`, `amount`, `volume`, `q`, or the second of a pair), so exchange feeds of `[price, size]` pairs read as they come. In one row: `bid 230.4 ◀ 62,874.5 ▶ 208.81 ask · spread 0.5`, then without the spread, then `mid 62,874.5`. Arrows walk the levels, bids from the best down and then asks; hovering a column or picking a level gives `bid 62,874.25 · size 1.2 · bids to here 1.2 · 0.25 from mid` and marks its price under the plot. `warn` and `bad` apply to the imbalance, in percent, which the header then names. In `--json`, `bids_total` and `asks_total` are the whole book, and `bids_within` and `asks_within` the window's (`window` is its percent). Sizes on a side that add up past what a number holds are a panel error.

Motion: while the first data loads, a skeleton in shades with the scan. Then both sides trace outward from the mid, bids to the left and asks to the right, within 500 ms. On a change each column settles to its new depth in eighths within 300 ms, and the mid and spread go bold from their first changed digit. An imbalance crossing `warn` or `bad` pulses the header reversed twice, then holds bold, with a toast. At rest both sides and the header numbers read on their own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "BTC-USD depth"
source = "exchange"
kind = "depth"
items = "book"                  # { bids = [[price, size], ...], asks = [...] }
format = "number"
window = 0.08
warn = 25                       # an imbalance of 25% either way
```

### sankey

Flows between stages: traffic sources to signup to plans, a budget to its departments, energy from source to use. Each node is a column of `█` as tall as its throughput, one stage after another, and each flow a braille band between two nodes as thick as its value, in its source's colour, with a seam of one dot between bands so they read apart. Nodes are ordered within a stage to cut crossings. Every node carries its name and throughput: the first stage's to its left, the others' to their right (`Signup 7.9k`). A node that both takes in and sends out flow, and sends out other than it takes in, gives both in the warn role (`Y 10 in · 100 out`), and the last line starts with it: `Y in 10 ≠ out 100`. A flow of 0 draws no band. A flow that closes a loop is left out, never drawn backwards, and the last line says so: `12.1k in · 4 stages · top Signup → Free 63% · 13 flows · 1 looping flow left out`. A box too narrow for bands lists the flows, biggest first, each with its share of its source: `Signup → Free 4.9k · 63%`. Rows read by role: `from` (`source`, `from`, `src`), `to` (`target`, `to`, `dst`, `dest`) and `value` (`value`, `count`, `amount`, `weight`, `flow`); a result with `links` or `flows` and `nodes` (as Recharts sends it, links naming nodes by position) reads as it comes, and each position is its own node even when two share a name. In `--json`, every node has an `id`, its position or else its name, and links name nodes by `id`. A negative flow is a panel error. In one row: `12.1k in · 4 stages · top Signup → Free 63%`, then `12.1k in · 4 stages`, then `12.1k in`. A stage with more nodes than the box has rows lists the flows too, so no node is left out. Arrows walk the flows, then the nodes, and the picked one draws in the accent; hovering a band anywhere it is drawn gives `Google → Signup 3.8k · 63% of Google`, and hovering a node gives what it takes in and sends out: `Signup · in 7.9k from 2 flows · out 7.1k to 2 flows`. `warn` and `bad` apply to what flows in. `--print` adds the flows ranked under the bands, each with its share of what its source sends out (`Signup → Pro 54 · 54%`), up to 20 rows; past that the last row says how many smaller flows it leaves out.

Motion: while the first data loads, a skeleton of node columns in shades with the scan. Then the nodes grow from their foot, and the bands trace left to right, stage by stage, within 500 ms. On a change every band and node settles to its new thickness within 300 ms; the rest stay still. What flows in crossing `warn` or `bad` pulses reversed twice, then holds bold, with a toast. At rest every node shows its name and number; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Visits to plans"
source = "analytics"
kind = "sankey"
items = "funnel"                # rows such as { source = "Google", target = "Signup", value = 3810 }
format = "compact"
```

### radial

Progress toward a goal as rings: activity rings, a quota, a budget used, several goals side by side. Each ring fills clockwise from twelve o'clock to its share of its `max`, in braille over a dim track, outer ring first, each in its own colour (a single ring in the panel's). A ring past its max is full, and its numbers say how far past (`900 / 600 150%`). Percents are cut, never rounded up: 599.6 of 600 reads `99%`, and so does any value short of its max, however close. Past the max the ring stays full but the percent reads on (`150%`); a percent too large for a number (1e308 of 1e-308) reads `out of range`, with the value and max as given. Beside the rings, a row each: `● Move 420 / 600 70%`, and `✓` after a ring that reached its max, so a full ring never relies on colour. A single ring carries its percent in the middle. A narrow box keeps only each ring's percent beside it, then draws a row per ring instead: `Exercise ▰▰▰▱▱▱ 27 / 60 45%`. The last line reads `3 rings · 1 full · lowest Exercise 45%`, or for one ring `1 ring · 30% to go`. `value` gives each ring's amount, with `label` or `group_by` for several; `max` is a number, a path read once, or a path per row (`activity[].goal`); without it each ring is measured against the largest. A negative amount is a panel error. In one row: `Move 420 / 600 70% · Exercise 27 / 60 45% · Stand 12 / 12 100% ✓`, then the percents alone; a single ring reads `▰▰▰▰▰▰▰▱▱▱ 70% · 420 / 600`. Arrows walk the rings; hovering a ring or its row gives `Move 420 / 600 · 70%`. `warn` and `bad` apply to each ring's percent, past 100% too.

Motion: while the first data loads, a ring skeleton in shades with the scan. Then every ring sweeps clockwise from twelve o'clock in steps of the clock face (15° each) to its share, within 500 ms. On a change a ring settles to its new share in eighths within 300 ms, and its numbers go bold from the first changed digit, unless most rings changed at once. A ring crossing `warn` or `bad` pulses reversed twice, then holds bold, with a toast. At rest each ring stops at its share with its numbers beside it; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Activity"
source = "health"
kind = "radial"
label = "activity[].ring"
value = "activity[].done"
max = "activity[].goal"
```

### share_area

How a whole splits over time: traffic by channel, revenue by plan, a team's time by kind of work. It is the `area` kind's 100% variant: every column is filled to the full height, each series a band in its own texture and colour (`█ ▓ ▒ ░`), stacked in the series' order from the bottom, so a band's thickness is its share and textures keep the bands apart without colour. The axis reads `100%`, `50%` and `0%`. The legend over the plot gives each series' latest share and which way it moved since the first point: `█ organic 36% ▼ · ▓ paid 30% ▲ · ▒ social 24% ▲ · ░ referral 7% ▼` (`=` when it held). Shares are whole percents, cut and never rounded up, so no share reads more than it is and they never add past 100% (29.9% reads `29%`); a part above nothing reads `<1%`, and only the whole, the one part above zero, reads `100%` (1e308 beside 1 reads `99%` and `<1%`). Parts too large to add up still split: two parts of `1e308` read 50% each, and the edge says the total is too large to add up. The first and last labels sit under the plot. The last line reads `largest organic 36% · organic ▼ −15 pts since W1 · 12 points`. It reads data as `column_chart` does: `label` with `series`, or `split_by`. A negative part is a panel error; a point where every part is zero has no shares, so the columns nearest it are left blank at any width, and with more points than columns it still keeps the one column nearest it, and its caption gives the values and says so: `W2 · a 0 · b 0 · a total of 0 has no shares`. In one row: the legend without textures, then without arrows, then the first two series. Arrows walk the points; hovering a column or picking a point gives `W5 · organic 46% · paid 24% · social 20% · referral 9% · of 1,017` and marks its label. Click a legend entry or press its number from 1 to 9 to hide that series. The rest fill the whole. Click the entry or press its number again to bring it back.

Motion: while the first data loads, a skeleton of bands in shades with the scan. Then all the bands trace in together, left to right, on the board's entrance clock, within 500 ms. On a change each point's shares settle to their new split in eighths within 300 ms, and a legend share that changed goes bold from its first changed digit, unless most changed at once. At rest the bands and legend read on their own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Visits by channel"
source = "analytics"
kind = "share_area"
label = "weeks[].week"
series = ["weeks[].organic", "weeks[].paid", "weeks[].social", "weeks[].referral"]
```

### radar

Several measures of one or more things side by side: product scores, a team's skills, a service's health on five fronts. One spoke per axis from a centre, clockwise from the top, over a muted, dotted web at a third, two thirds and the outside (`grid = "polygon"`, `"circle"` or `"none"`). Each series is a braille polygon in its own colour with a mark at every vertex (`● ▲ ◆ ■`), so series read apart without colour. Each axis names itself at its spoke's end; with one series the name carries the value (`quality 9`). From 60 columns a table beside the web gives every value, a row per axis and a column per series under its mark; narrower, a legend row names the series. The outside is `max` when it is a number, else a round number over the largest value. The last line reads `ours best quality 9 · worst cost 3 · rival best speed 8 · worst support 5 · 6 axes`. It reads data as `column_chart` does: `label` names the axes, with `value`, `series` or `split_by`. Fewer than three axes, or a box too small for the web, lists the axes: `quality · ours 9 · rival 7`. A negative value is a panel error (a radar measures out from its centre). In one row: the summary, then the first series' best and worst, then the count of axes. Arrows walk the axes; hovering a spoke, a name or a table row gives `quality · ours 9 · rival 7` and marks it. Clicking a series' number from 1 to 9 hides it.

Motion: while the first data loads, a web skeleton in shades with the scan. Then the web stands, muted, from the first frame, and every shape grows out from the centre to its values on the board's entrance clock, within 500 ms; the vertex marks land with it. On a change each vertex settles to its new value in eighths within 300 ms; the rest stay still. At rest the shapes, names and table read on their own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Product scores"
source = "survey"
kind = "radar"
label = "scores[].axis"
series = ["scores[].ours", "scores[].rival"]
max = 10
```

### range_bar

Where a value sits between a low and a high, a row each: a price in its 52-week range, a reading in its normal band, a forecast's range. It is the `bullet` kind's variant for a range instead of a target. Each row reads `ACME  176.8 124.2 ├───────────┊●──────┤ 198.2 71% of range  ▲ +1.2%`: the label, the value, the low, a track from `├` to `┤` with `●` at the value and `┊` at the mark (`open`, else `close`), the high, where the value sits in words and its move from the mark. A value past either end sits on that end and reads `above range` or `below range`; a low equal to its high reads `flat range`. `bands` shade the track between their edges (`─`, `┄`, `═`), on the value's scale as for `bullet`. With `shared = true` every row sits on one axis, from the lowest low to the highest high, labelled over the rows, so the rows compare. As the box narrows, the low and high go first, then the move, then the words; the value always stays. The last line reads `INITC at its high 88.4 · lowest UMBRL 3% of range · 6 rows`. Rows read `label`, `value`, `low` and `high` paths; a row missing one is left out, and a word where a number goes, or a low over its high, is a panel error. In one row: `ACME 176.8 ├─────●──┤ 71% of range ▲ +1.2%`, then without the track, then the value. Arrows walk the rows; hovering one gives `ACME 176.8 · range 124.2–198.2 · 71% of range · ▲ from 174.7`. `warn` and `bad` apply to each row's value: a row past a line gives its value in the line's colour with the word beside it (`70 warn`), at rest as well as when it crosses, and so does the one-line form.

Motion: while the first data loads, a skeleton of tracks in shades with the scan. Then the tracks trace left to right, and the markers slide from the low to their values, on the board's entrance clock, within 500 ms. On a change a marker settles to its new place within 300 ms and its value goes bold from the first changed digit, unless most rows moved at once. A value that passes its high or its low reads `new high` or `new low` in the accent, pulses reversed twice, then holds bold, with a toast (`Stocks: ACME 199.1 new high`); a value crossing `warn` or `bad` does the same with its word. At rest every row reads on its own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "52-week range"
source = "quotes"
kind = "range_bar"
label = "stocks[].sym"
value = "stocks[].last"
low = "stocks[].low52"
high = "stocks[].high52"
close = "stocks[].prev"
```

### bump

Rank over time: top pages by visits each week, a league table, which product leads each month. Ranks are worked out per period from the values, highest first (`sort = "asc"` ranks the lowest first, for times and costs); equal totals tie (exactly, or within a billionth where an average or a value like `"1e-1"` leaves a float), and a tie keeps the order the series come in; `-0` ties `0`. A whole number past 2^53, which a number cannot hold exactly, is a panel error, since values that differ there could read equal and rank wrong; so is a sum that lands past it (two rows of 2^53 and 1), or one too large to add exactly. A sum or average is added once, exactly in the data's own decimals, and that total is what ranks the cell and what it shows: 2^53, 1 and -2^53 total 1, and 0.1 + 0.2 ties 0.3. Only the values the chart reads are checked, never another field in the row. #1 is the top row and the ranks run down the left (`#1` to `#5`). Each item is a braille line joining its ranks, with its own mark at every period (`● ▲ ◆ ■ ○ ◇`), so lines read apart without colour. At the right, by its rank in the latest period, each item gives its name and its last move in places: `■ signup ▲1`, `○ changelog ▲2`, `◆ blog ▼1`, or `=` when it never moved. An item the latest period leaves out stands below the ranked ones with its last rank and when it had it, `● a #1 in W1`, and never leads. The first and last periods sit under the plot. Picking an item draws it in the accent and mutes the rest. A box too small for a row per rank and two columns per period lists the standings: `#1 signup ▲1 · was #4 in W1`. The last line reads `leader signup since W6 · biggest climb changelog ▲2 in W8 · 5 items over 8 periods`. It reads data as `column_chart` does, with `label` for the periods and `series` (or `split_by`) for the items; an item with no value in a period is left out of that period's ranks and its line skips it. In one row: the standings as far as they fit, `#1 signup ▲1 · #2 changelog ▲2 · #3 pricing ▼1`. Arrows walk the items; hovering a line or a name gives `docs · #3 → #4 in W8 · W8 780`. `--print` adds each item's rank in each period under the lines, latest at the right (`A  #1  #2  #1`); when the periods do not all fit, the latest that do, under a `…`. Up to 20 rows; past that, and in a standings list cut short, the last row says how many more items there are.

Motion: while the first data loads, a skeleton of lines in shades with the scan. Then the lines trace in period by period, left to right, on the board's entrance clock, within 500 ms. On a change an item whose rank moved slides to its new row in dot steps within 300 ms, and the rest stay still. At rest every line and name reads on its own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Top pages"
source = "analytics"
kind = "bump"
label = "pages[].week"
series = ["pages[].docs", "pages[].pricing", "pages[].blog", "pages[].signup"]
```

### boxplot

How samples spread, a group per row on one shared axis: request latency by service, build times by runner, order sizes by region. Each row reads `api ├────▒▒│▒────┤ ·  ·  p50 188 · IQR 157–203`: whiskers `├─` `─┤` out to the furthest samples within 1.5 IQR of the box, the box `▒` from p25 to p75, the median as a bold `│`, and every sample past the whiskers as `·`. The median and quartiles stand beside each row as numbers; in a narrow box they go first, and the hover keeps them. The axis under the rows runs between round numbers around every sample (`0`, `300`, `600`). Quartiles are nearest-rank values, so each is a real sample. The last line reads `widest search IQR 196–306 · highest p50 search 257 · 8 outliers · 165 samples · 4 groups`, or for one group its middle. `value` gives the samples: a number per row, or a list of numbers per row (`latency[].ms`), with `label` or `group_by` for the groups. A word among the samples is skipped; a number that is NaN or infinite (`"NaN"`, `"inf"`) is a panel error naming the group and how many, since leaving it out would change n and every quartile; samples too far apart to share an axis are a panel error. In one row: `api p50 188 · IQR 157–203 · 2 outliers`, then shorter. Arrows walk the groups; hovering a row gives `api · n 42 · p50 188 · IQR 157–203 · whiskers 102–257 · mean 193 · 2 outliers`.

Motion: while the first data loads, a skeleton of boxes in shades with the scan. Then each box opens out from its median, and its whiskers reach out after it, on the board's entrance clock, within 500 ms; the outliers land last. On a change the box, whiskers and median settle to their new places within 300 ms, and a median that changed goes bold from its first changed digit, unless most groups moved at once. At rest every row reads on its own; `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Latency by service"
source = "metrics"
kind = "boxplot"
label = "latency[].svc"
value = "latency[].ms"          # a list of samples per service
```

### icicle

A hierarchy as stacked rows, the way a terminal reads a sunburst: spend by team and service, disk use by folder, headcount by org. The top row names where you are (`all`, or `all › eng` once zoomed) and what it is worth. Under it is a band per level: a bar of tiles, each as wide as its share of the tile above it with a gap between tiles, and a row of names with shares (`eng 75%`, `infra 42%`) where they fit. A part's tiles take its colour all the way down, so a group reads as one. When the box has no room for a bar per level, each level is one row of names with `▏` between tiles; levels that still don't fit, and tiles too thin for a cell, are counted in the last line. A parent worth more than its parts leaves the rest of its span blank. The last line reads `12,380 in all · 3 levels · 20 parts · biggest eng 75%`. Rows come from `items`, each with a `path` (`eng/infra/compute`, split on `/`, `>` or `›`) or an `id` and `parent`, a `value` and an optional `label`; parents may come after their children and a loop falls back to the top. A negative row, checked before rows on one node are added, or values too big to add, is a panel error, and so is a row without a path among rows with one, since it would be dropped. In one row: `eng 75% › infra 55% · +3 more`, then shorter. Arrows walk the tiles: ← → along a row, ↑ to the parent, ↓ to the biggest part. Enter zooms into a tile that has parts, so it fills the width with its own shares, and Esc goes back up; Enter on a part with nothing under it opens the inspector. Hovering a tile gives `all › eng › infra · 5,170 · 55% of eng · 42% of all`. `--json` lists every node with its path, depth, value and share of all.

Motion: while the first data loads, a skeleton of bands in shades with the scan. Then the levels draw in from the top, one after another, each tile widening from its left edge in eighths, on the board's entrance clock, within 500 ms; names land once their band is whole. A zoom slides: the chosen tile widens to the full width in four steps (Esc slides it back). On a change the tile edges settle to their new places within 300 ms, and a share that changed goes bold from its first changed digit, unless most tiles changed at once. At rest the tiles hold their names, shares and the way down. `motion = false`, `FACEPLATE_REDUCED_MOTION=1` and `--print` draw the rest frame at once.

```toml
[[panel]]
title = "Cloud spend by team"
source = "billing"
kind = "icicle"
items = "spend"                 # rows of {path = "eng/infra/compute", value = 3100}
format = "int"
```

## Mapping language

A path walks the tool's result: `structuredContent` when the server sends it, else the JSON in its text (when one block holds JSON and the rest is a note, that block), else the text itself. A string holding a pipe table (`day|views` then rows, or Markdown pipes) reads as rows named by its header.

- `a.b` reads a key, `a[0]` an index, `a[]` every item. The part up to the first `[]` is the panel's rows: one table row, list item or bar input each.
- `x ?? y` takes the first that is not missing. Every path in it walks the same rows. A literal can come last: `resultCountEstimate ?? 0`.
- `| day` (Mon 7 Dec), `| date` (2026-12-07), `| weekday`, `| month` (2026-12), `| time` (09:30), `| hour` (09) and `| len` transform the value. The date and time ones also take epoch seconds or milliseconds (UTC). A malformed timestamp, or an epoch past year 9999, gives a missing value (—). Numbers in strings ("1,204", "1.27%") count as numbers.
- A string that holds JSON (Meta Ads sends `"ad_entities": "[{...}]"`) is read as that JSON, so `ad_entities[].name` walks it.
- A text panel with a source and no `value` shows the source's whole text: a Markdown report, or prose a tool sends instead of rows.

A `text` panel draws Markdown one line per source line, so it scrolls like the text it is, except a table:

| Markdown | Drawn |
|---|---|
| `# Title`, `## Section` | bold in the accent role, the first underlined; the `#` marks go |
| `- item`, `* item`, nested by two spaces | `• item`, then `◦ item` |
| `- [x] done`, `- [ ] open` | `✓ done`, `○ open` |
| `1. step` | `1. step` |
| ```` ```sh ```` ... ```` ``` ```` | a `┌─ sh` and `└─` frame with `│ ` before each line; nothing inside is changed |
| `> quote` | `▎ quote` in italics |
| `---` | a rule across the panel |
| `**bold**`, `*italic*`, `` `code` `` | bold, italic, code in the accent role |
| `[the runbook](https://example.com/run)` | `the runbook ‹https://example.com/run›`, so a capture keeps the address |
| `[the plan](docs/plan.md)`, a bare `docs/plan.md` | `the plan ‹docs/plan.md›` and `docs/plan.md`, underlined: a click opens the reader |
| a table: a header row, a `\|:--\|:-:\|--:\|` row, then rows up to a blank line | a grid with box borders, the header bold, each column aligned as its delimiter says (see below) |

```toml
[[panel]]
title = "Release notes"
kind = "text"
text = """
# Release 4.2
- [x] Tag the build
- [ ] Write the notes
See [the runbook](https://example.com/run).
"""
```

A text or typewriter panel is as tall as the rows its text draws at the panel's width: wrapped lines, and a table's borders and ruled rows, count. `height = N` sets the box instead. On a live board the box starts at up to 8 rows and grows into rows the board has spare until it shows every line, up to 60, then scrolls. `--print` draws the whole text. While the board runs, a text panel with a source keeps the tallest box it has had at that width, so a report that comes back shorter does not move the panels under it.

A table (GitHub's pipe tables, read by pulldown-cmark) fits the panel: when it is too wide, the widest columns narrow first and their cells wrap inside them, and wrapped rows are ruled off from each other. Too narrow for about three cells a column, or for any header's longest word, each row is drawn as `Header: value` lines instead. A `\|` in a cell, in a code span too, is a pipe; an unescaped `|` in a code span still splits the cell, as the spec says. A short row gets empty cells and a long one is cut to the header. Links in cells link as anywhere else; a label and its address link only within their own cell.

```markdown
| Day | What | Owner |
|:----|:----:|------:|
| Tue 15 | X thread, then [Reddit](https://reddit.com/r/ClaudeCode) | me |
```

```
┌────────┬─────────────────────────────────────────────────────────┬───────┐
│ Day    │                          What                           │ Owner │
├────────┼─────────────────────────────────────────────────────────┼───────┤
│ Tue 15 │ X thread, then Reddit ‹https://reddit.com/r/ClaudeCode› │    me │
└────────┴─────────────────────────────────────────────────────────┴───────┘
```

A one-line summary shows the first line without its markup; a table row as its cells, `Day · What · Owner`.

Links in a `text` panel, in `changelog` notes and in the reader are clickable, and so is a bare web address or `.md` path an `a2ui` panel draws:

- An `http` or `https` address is an OSC 8 link. This works for a bare address, `<https://...>` and `[label](https://...)`. When an address wraps within one text area, each part opens the full address. All parts must be visible and unchanged. If a part is cut off or covered, the other parts carry no link. An address drawn whole on one row keeps its own destination. Use the terminal's own link click. With the mouse captured, many terminals need Cmd or Shift.
- In the spec's own text, a `text` panel with no source, an eligible Markdown web link shows just its underlined label. The label as written must contain no controls or invisible characters that would be escaped. The escaped address must be at most 120 characters. Its host can contain only ASCII letters, digits, dots and hyphens. It may have a port of one to five digits. A `.md` name in the label must match the last part of the URL path, before any `?` or `#`, ignoring ASCII case. These links keep their addresses beside their labels if the window has fewer than three rows or cannot fit 120 cells above the footer.
- Hover over a label-only link to see its whole escaped address. It fills as many rows as needed from the bottom of the window. If the footer shows a status or error, the address ends just above it. A hidden address links only when nothing on screen can stop you from seeing it on hover. While a popup or toast is on screen, the label is plain text and no preview appears. Data from sources, tables, changelogs, the reader, a2ui and toasts keeps the address visible. `--print`, output to a pipe and `FACEPLATE_LINKS=0` keep the address next to the label and write no OSC 8. `--json` keeps the original Markdown.
- A label with no visible characters, as in `[](https://...)` or `[](plan.md)`, shows the address or path alone. A `<…>` with no valid web address is plain text. A label with an invalid destination stays plain. So does a label that contains `http://` or `https://` anywhere unless it is the address itself, or names a different `.md` file. These checks read the label as drawn, past any zero-width characters.
- If a destination is shown beside an eligible label, the label also links, even across a wrap. A Markdown web destination that differs from what CommonMark reads stays visible without a link. A `.md` link must still show its full path on one row. A wide-letter label such as `[計画](plan.md)` leaves only its path clickable.
- A `.md` path opens the reader: a Markdown link to one, a bare path ending in `.md` in a `text` panel, or a top-level text field of a row a panel draws this frame (not a nested one, and not one only the inspector shows) that ends in `.md` and has no spaces, wherever that text is drawn whole in a panel, a toast or the inspector. The header and the footer link nothing: the footer naming a path you clicked is no link. Each is underlined. The reader fills the body like a zoomed panel, titled with the file name, and draws the whole file as a `text` panel does. The path starts at the spec's folder (a link inside the reader, at that file's folder), or is absolute, or starts with `~/`. A path drawn on screen only in the spec's own text, a `text` panel with no source, may lead anywhere; a path spelled out whole on one row anywhere else too (in any other panel, in a `text` panel with a source, in a strip, in a toast, or in the inspector), linked there or not, or a link inside a file the reader shows, must stay inside the board's folder, links and all, even when the spec's text names it too. A copy that a panel cuts short or wraps across rows is not spelled out whole, so it does not count. The reader applies the checks of a `file` source: a regular file only, no secret-looking name, and the file the path leads to must end in `.md` too. It refuses a file over 1 MB. It reads the file again each time it opens and runs nothing, so it asks nothing. A missing or refused path shows one line in the footer instead: the path as written and the reason first, the full paths last.
- In action `args`, `{path}` reads the selected row. A string that is only `{path}` keeps the value's type; inside other text it is written out.

| Required to hide an address | When the check fails |
| --- | --- |
| The renderer reads the whole Markdown destination and its closing `)`. It scans past spaces, balanced parentheses and escaped parentheses. A destination in `<…>` ends at its closing `>`. | The source text through the end of the line stays visible without a link. |
| CommonMark reads the same span as one link whose destination matches the raw text between the parentheses byte for byte. | The address stays visible without a link. This includes character references, backslash escapes, angle brackets and titles that change what CommonMark reads. |

`dash check` names the first step of a path that finds nothing and the keys that are there instead.

## Colours

By default the dashboard uses your terminal's own theme: its foreground and background, and the named ANSI colours by role. You can change them, and what you set wins, RGB and backgrounds included. Later layers override earlier ones:

1. the default `terminal` preset
2. `~/.config/faceplate/theme.toml`, for every view and dashboard
3. a dashboard's `[theme]` section
4. `--theme terminal|tokens|tokens-light`, which picks a preset outright

```toml
[theme]
preset = "tokens"               # start from the kit's truecolor palette
accent = "magenta"              # a name, an index (0-255), #rrggbb, or "default"
background = "#101418"
series = ["cyan", "#ff8800", "green"]   # one colour per panel, in order
```

Roles: `text`, `muted`, `line`, `background`, `accent` (focus, selection), `good` (up, done), `warn` (confirms), `bad` (down, errors), `idle`, `series`. A panel's `color` beats `series`.

## Safety

- The `faceplate connect` confirmation shows the name the server gives itself, even when you connect by command or URL.
- `connect` waits 250 ms before taking `y` or `n`. If the question does not fit, `n` can still cancel after the wait. To run the tool, make the pane big enough to show the whole question first.
- Tools and prompts without a text name are left out. `faceplate connect` and `faceplate save` print one count outside the full-screen view. Boards leave them out silently.
- An `exec` source runs a program on your computer, as you, so it runs only after you say yes. The first time a dashboard would run a command you have not confirmed, one question lists every such command of the dashboard. Each command has its own lines: the folder it runs in, the program as found on PATH, and each argument, all in quotes with tabs, newlines, quotes, backslashes and every character that is not plain ASCII written as escapes (`\t`, `\u{200b}`, `\u{754c}`), so each character takes one visible cell. Connector tools not yet confirmed are in the same question, each connector and tool name quoted the same way. The question scrolls (↓, space, the wheel), and `y` waits until every row of it has been on screen, in a question wide enough to draw every character; a narrower one says to make the window wider. A command is resolved once, when the dashboard opens: its folder, and its program's path (found on PATH, or the spec's folder joined with a path like `./x`). The question shows that record, the yes and the cache name it, and it is what runs; nothing looks the program up again until the dashboard is opened again. A yes is remembered in `~/.config/faceplate/read-only.json` once for each command, for exactly that program path, those arguments and that folder. A changed or added command asks again on its own, and so does one that resolves to another path when reopened. The yes is for the path, not the file's contents: a program updated in place keeps it. A command that cannot be resolved asks nothing and fails with its reason; so does one whose folder or program path is not valid UTF-8, since it could not be shown or remembered exactly, and so does a program written `~/...` while `HOME` is not UTF-8. A yes from before the rename names the old `~/.config/rex-mcp-view` folder; it keeps holding under `~/.config/faceplate` for the same program path and folder there, with every argument unchanged. A malformed old command key cannot carry a yes to the new path. `n` refuses them all until you press `r`. `--print`, `--json`, `--follow` and `dash check` never run a command you have not confirmed; its panel says `not confirmed: open it once and press y`.
- An MCP server a board starts from `command = [...]` runs a program on your computer too, so it asks the same yes, in the same question, before it first starts: the folder, the program as found on PATH (or the spec's folder joined with a path like `./server`) and each argument, all in quotes and escaped the same way. The command is resolved once when the dashboard opens and starts from the spec's folder, exactly as shown. The yes is remembered apart from a command's: a yes for an `exec` command never starts a server, and a yes for a server never runs an `exec` command, even with the same program and arguments. Any change to the program, its arguments or the folder asks again. `--print`, `--json`, `--follow` and `dash check` never start a server you have not confirmed. An action's server starts only after its y/N, which shows that server's command line by line, and that yes is remembered for it. An HTTP MCP server (`url = ...`) starts no process on your computer, so it asks nothing new. A claude.ai connector starts no server of the board's, but it runs the local `claude -p` client, and asks once for each tool, as below.
- A yes, for a command or a server, is for its pathname, as above: if the program file, or a symlink to it, is replaced, faceplate does not notice. The question comes when a command or server you have not confirmed would first run or start, so a dashboard that opens on fresh cached data may ask only at its next refresh. `y` saves exactly what the question showed; a command or server that lost its yes while the question was open stays blocked and says `not confirmed`. Every question and confirm draws each value exactly, at any window size: a long value wraps character by character, never at a word, so no space or other character is lost at the end of a row, and its rows read together are the value. That covers folders, programs and arguments, connector and tool names, HTTP URLs, the path of a board that reads your sessions, and an action's tool and JSON arguments.
- Sources only read. An `exec` command that looks like it writes is refused when the spec loads (see Files and commands). That word check is an early warning; your yes is the guard. A source tool named like a writer (`send_*`, `create_*`, `delete_*`...) is refused. A server tool must say `readOnlyHint: true`. The first refresh of a connector tool asks you whether it only reads, in the same one question, and remembers a yes in `~/.config/faceplate/read-only.json`. That yes is for the exact connector and tool pair. If an older yes was stored as one line and either name contains a space, faceplate asks again. Going back to v0.1.1 makes it ask everything again if you saved a yes for a connector with a space in its name or its tool name, and the first yes you give there replaces the saved answers. Two faceplate processes saving a yes at the same time keep both answers in the store.
- Actions run only from their key or button, never during a refresh you started (a live fetch in the background does not block them), never in `--print` or without a terminal, and only after `y` on a confirm that shows the exact tool and final arguments, and the command that starts its server when it has one, every name and value in plain ASCII with other characters escaped as `\u{...}`. The action's `label` is in the popup border. Each row of the board author's `confirm` or `input` question starts with a vertical bar, even when the words wrap. The words keep their script and width. They are not covered by a yes and cannot change what runs. Controls and invisible format characters show as escapes like `\u{200b}`. The Input popup uses the same ASCII escapes and character wrap for its row target. Enter goes on to the confirm.
- An `a2ui` panel draws what a server describes, but its buttons run only actions the board itself defines (`on`), behind the same confirm; the server's text is cleaned and capped (see [a2ui](#a2ui)).
- Spec files never hold secrets: arguments, commands and URLs that look like keys or tokens are refused.
- All connector sources refresh in one `claude -p` run (haiku), allowed only those tools. Each panel shows the tool's raw result, matched by its call id and checked against the arguments asked for. A connector action runs in its own `claude -p` allowed only that tool.

## Example: a business dashboard (made up)

Three stdio and HTTP servers. This is `tests/fixtures/dash_sales.toml`, trimmed:

```toml
title = "Sales this week"

[[source]]
id = "payments"
command = ["payments-mcp"]
tool = "list_charges"
args = { limit = 100 }

[[source]]
id = "analytics"
url = "http://localhost:8808/mcp"
tool = "daily_active_users"

[[panel]]
title = "Revenue"
source = "payments"
kind = "kpi"
value = "data[].amount"
format = "money"

[[panel]]
title = "Revenue by plan"
source = "payments"
kind = "bar"
group_by = "data[].plan"
value = "data[].amount"
format = "money"
sort = "desc"

[[panel]]
title = "Daily active users"
source = "analytics"
kind = "line"
value = "series[].users"
label = "series[].date | day"

[[panel]]
id = "charges"
title = "Latest charges"
source = "payments"
kind = "table"
columns = ["data[].customer.name", { path = "data[].amount", title = "Amount", format = "money" }]

[[action]]
key = "e"
label = "Email receipt"
command = ["mail-mcp"]
tool = "send_receipt"
panel = "charges"
args = { to = "{customer.email}", amount = "{amount}" }
```

## Example: my week from claude.ai connectors

```toml
title = "My week"

[[source]]
id = "calendar"
connector = "Google Calendar"
tool = "list_events"
args = { orderBy = "startTime", pageSize = 100 }   # no time range: the next 7 days

[[source]]
id = "issues"
connector = "Linear"
tool = "list_issues"
args = { assignee = "me", limit = 100, fields = ["title", "status"] }

[[source]]
id = "inbox"
connector = "Gmail"
tool = "search_threads"
args = { query = "is:unread in:inbox newer_than:7d", pageSize = 20 }

[[panel]]
title = "Unread this week"
source = "inbox"
kind = "kpi"
value = "resultCountEstimate ?? 0"   # Gmail sends {} when nothing matches

[[panel]]
title = "Events by day"
source = "calendar"
kind = "bar"
group_by = "events[].start.dateTime ?? events[].start.date | day"   # all-day events have only a date
size = "large"

[[panel]]
title = "Issues by status"
source = "issues"
kind = "bar"
group_by = "issues[].status"
sort = "desc"
size = "large"
```

## Sizes, priority and zoom

The board fits the pane it is in. Nothing is drawn too small to read, and nothing disappears without a word.

The pane's width picks the grid:

| Pane | Grid |
|---|---|
| under 40 columns, or under 6 rows | numbers on one line, the other panels as one-line summaries |
| 40 to 79 columns | one column; numbers two to a row |
| 80 to 119 columns | two columns; small numbers four to a row, full panels the whole row |
| 120 columns and over | the spec's sizes as written |

A pane 84 columns or narrower and 44 rows or taller also gets one column. A pane must be 2 columns past a threshold before it drops a tier, so dragging a split does not make the board flap.

When the panels do not fit, the board gives up room in this order, cheapest first, one panel at a time from the bottom:

1. Every panel shrinks to its comfortable minimum height.
2. The numbers (`kpi` and `gauge`) move to a strip on one line: `Deploys today 12 │ Visitors 18,342 │ Revenue $12.9k`.
3. Priority 3 panels fold into the "more" line.
4. Priority 2 panels become one-line summaries, then fold.
5. Priority 1 panels become one-line summaries. They never fold.

A step that a later step made unneeded is undone, as long as nothing costlier stays. The focused panel never shrinks to one line; if it still does not fit, the pane scrolls. Spare rows give a one-line summary its box back when the box fits (priority 1 first), then go to boxes that can grow, then give one-line summaries a second row: the whole title above, a longer summary below. A small pane never leaves blank rows below its panels.

```toml
[[panel]]
title = "Visits per day"
kind = "line"
priority = 1          # always shown; 2 is the default; 3 folds first
```

Every kind has a one-line form, so an agent reading the pane still gets the numbers:

| Kind | One line |
|---|---|
| kpi | the value and its change: `12  ▲ +3 since last change` |
| gauge | `$1,692.00 of $2,000.00 ━━━━━━── 85%` |
| line, sparkline | the trend and the last value: `▁▃▆▃▆█ 1,860` |
| bar, pie | the top items: `view 48% · click 31% · +2` |
| table | the row count and the selected row: `12 rows · web · ready · main` |
| list | the item count and the selected item |
| text | the first line |

A panel with 1 or 2 rows draws its title and this line without a border. A boxed panel too short for its full form draws a trend and this line inside its border.

The "more" line names the folded panels: `▾ 2 more  Branches · Meeting kinds  m opens`. Click a name, or press `m`, to open it zoomed; `m` again opens the next one. Tab skips folded panels.

The header and footer give way too. The title shortens first (to 12 characters), then the age and live text shorten, and the ⟳ refresh button always stays. Under about 15 columns it is the `⟳` alone, never a cut word. In the footer, action buttons shrink to their keys, then hints go in this order: `↕ wheel for more`, `: commands`, `m more`, and last `? help` and `q quit`.

Zoom: `z`, or a double-click on a panel's title, gives the focused panel the whole pane in its full form, with `zoom · Esc to go back` on its border. `z` or Esc goes back.

### Pages

A spec may split its panels into pages. Each `[[page]]` has a title and its panels, named by id or title. A panel may be on more than one page, and once a spec has pages, every panel must be on one.

```toml
[[page]]
title = "Deploys"
panels = ["Deploys today", "Deploy states", "Latest deploys"]

[[page]]
title = "Traffic"
panels = ["Visitors", "Visits per day", "Deploys today"]
```

Without pages of its own, a dashboard pages itself when over a third of its panels would be out of sight at 40 columns or more: in order, each page holds as many panels as fit with nothing folded, and it is named after its first panel. Under 40 columns the numbers strip and one-line summaries already show the most at once, so there are no automatic pages there.

A tab row under the header names the pages (a rail with `nav = "sidebar"`, below): ` 1 Deploys   2 Traffic   3 Meetings`, with the page on show reversed. Pages that do not fit become `← +2` and `+3 →`. The digits `1` to `9` open a page (a spec action on the digit wins), a click on a name opens it, and Tab runs on from a page's last panel into the next page. The command palette lists each page. The footer says `1-3 pages`. The pages also stack into one long board: the wheel moves it a row at a time, through one page into the next, and the tab row (or the rail) follows the page at mid-screen. A page cut by the top or bottom edge shows its part in view, and nothing reflows while it moves. `--print` draws every panel and no pages.

`tests/fixtures/dash_board.toml` is a made-up fourteen-panel board for trying every size: `faceplate dash tests/fixtures/dash_board.toml`, then resize the pane.

### Sidebar

`nav = "sidebar"` names a board's pages in a rail down the left instead of a tab row, after shadcn's sidebar blocks. Each `[[page]]` may add a `group`, the heading over it and the pages after it, and a `glyph`, one narrow character. Without a glyph a page takes its title's first letter. A group's pages sit together, and a sidebar needs pages of its own.

```toml
nav = "sidebar"

[[page]]
title = "Overview"
glyph = "◆"
group = "Service"
panels = ["Requests", "Errors"]

[[page]]
title = "Releases"
group = "Service"
panels = ["Deploys"]
```

From 100 columns each page shows its glyph, its title and its problems: the panels on it whose data or source failed, and those with something blocked (`▲ 1`). The last line sums the board as `▲ 1 failed · 1 blocked`, shorter as room runs out, or `✓ all clear`. Headings give way first when the pages need the rows.

```
 Service        │ ╭ Requests ──────
▌◆ Overview     │ │
 R Releases ▲ 1 │ │
                │
 Edge           │
 ∿ Latency  ▲ 1 │
                │
 ▲ 2 problems   │
```

From 60 columns the rail folds to glyphs, with `▲` beside a page with problems (sidebar-07). Under 60, or when the pages do not fit its height, the rail goes and the header names the page instead: ` ◆ Releases ▲ 1 · 3 pages`. The page count goes first when room is short. The digits open a page, a click on a page opens it, and a click on the header's page name opens the next. Hovering a page names it beside the rail with its panel count and problems: ` Overview · 2 panels · all clear `. `--print` draws every panel and no rail. `recipes/dashboard-01.toml` has one.

Motion: in, the rows cascade in top down, one a frame, the board's sum last · update, the marker `▌` slides to a new page in four steps with a dim trail, and a page's count that changed goes bold for 300 ms · attention, another page's problem count breathes (`▒ 1`) · rest, the rail with its counts. Reduced motion and `--print` show the rest frame.

## Blocks

Blocks are whole pieces of a dashboard, after shadcn's blocks: a range toggle on a chart, cards that drive a chart, tabs that hold panels, filters for the whole board, a sidebar, the inspector's history and a bento grid. `recipes/` puts them together into whole boards on made-up data.

### range toggle

`ranges` puts a range toggle in a chart's top border: ` 7d · 30d ·[90d]`. `range_by` is the time of each row (any date or time `dash` reads, compared to the precision it is written in, down to the nanosecond), and `range` the range shown first (the last listed by default). Rows outside the window drop before anything is summed, so the chart, the legend and every number on the panel cover the same days. A window ends at the newest row, so a feed that stopped yesterday still shows its last 30 days. Ranges are written as a number and a unit (`90s`, `12h`, `7d`, `4w`, `3mo`, `1y`) or `all`; one longer than a dashboard can count (about 292 million years) is a spec error. They work on the panels whose rows are windowed before they are read and that sum to a total: kpi, odometer, gauge, scorecard, line, area, bar, column_chart, stacked, grouped, multiples, share_area, sparkline, pie, funnel, treemap, waffle, diverging_bar, radar, heatmap, calendar, combo, histogram, table and list (not their card forms). Any other kind with `ranges` is a spec error (`a trades panel cannot window its rows`). The total is the number for a number panel, the sum of the points or shown cells for a chart, a combo's bars, a histogram's count, and a table's or list's rows.

```toml
[[panel]]
title = "Visitors"
source = "visitors"
kind = "area"
label = "days[].date | day"
series = ["days[].desktop", "days[].mobile"]
ranges = ["7d", "30d", "90d"]
range_by = "days[].date"
range = "30d"
```

The bottom border gives the window, its total, its change against the window before, and each other range's total: `last 30 days · total 13,910 · ▲ +9.6% vs prior 30d · 7d 3,255 · 90d 38,531`, whole parts only. Hidden series leave the totals too. The window before counts when the data covers it, however few rows it holds: a sparse feed still compares. When the data starts inside it, no change is given rather than one against part of a window, and the border says so (`no full 30d before`; `--json` gives `prior_covered: false`). `all` has nothing before it. A change from nothing takes the new value's sign: `▲ new`, or `▼ new` below zero. Once the owner moves the selection, the bottom border shows the selected point instead, as on any chart.

`<` and `>` switch the focused panel's range (a spec action on the key wins), and a click on a range switches to it. Hovering a range gives its window and total: `90d · last 90 days · total 38,531 · click to show`. Where the toggle does not fit it shortens to `‹[30d]›`, whose arrows click to the range before and after. The one-line form is `30d · 13,910 · ▲ +9.6% · ▁▃▅█`. `--print` draws the range shown first with every range's total in the bottom border; `--json` adds `range` (the range on show, its window, total, the total before and the change) and `ranges` (each name, window and total).

Motion. In: as its chart. Update: on a switch the bracket slides to the new range a tab a frame, its last place dim for a frame (four steps at most), the chart retraces from the left within 300 ms with a two-column dim edge, and the window total settles in eighths. New data from a refresh moves as the chart does, with no retrace. Attention: none of its own. Rest: the range on show bracketed and the bottom border reading `last 30 days · total …`; `--print`, `motion = false` and `FACEPLATE_REDUCED_MOTION=1` switch at once.

### metric_tabs

A strip of cards that are tabs for one chart, after shadcn's interactive bar chart: each card is a series of the chart it `drives`, with its number over the chart's window and its change against the window before. The chosen card is bracketed and underlined, and kept by what it is: a spec card by its place among `cards` (two may share a title), a card made per series by its series. New data that reorders the series keeps it, and if its series is gone the first card shows and the footer says so (`Traffic: beta is no longer in the data, so alpha shows`). Its chart shows only that series (the others, with a card or not, show as `○ mobile off` in its legend), so the chart's total, the card's sum and the tabs panel's `--json` range total agree. A `column_chart` shows one series at a time anyway: the tabs set which, and the columns retrace on a switch; it names its `series` rather than splitting by a field. The cards take the chart's source, series and range, so they always cover the days the chart shows, and its range toggle moves them too.

```toml
[[panel]]
title = "Traffic"
kind = "metric_tabs"
drives = "visitors"            # the id or title of a line, area, bar, stacked, grouped or column chart
cards = [                      # optional: one card per series, summed
  { series = "desktop", title = "Desktop" },
  { series = "mobile", title = "Mobile" },
  { series = "mobile", title = "Busiest mobile day", agg = "max", format = "int" },
]
```

A card names a series by its legend name and may set `title`, `agg` (`sum` by default, or `avg`, `min`, `max`, `first`, `last`, `count`) and `format`, `prefix`, `suffix`. Cards narrower than 14 columns stack as rows, `▌[Desktop]  7,455 ▲ +9.9%`, and a one-row box reads `● Desktop 7,455 ▲ +9.9% · Mobile 6,455 ▲ +9.2%`, or `● Desktop 7,455 ▲ · Mobile 6,455 ▲` when every change does not fit, whole cards only; `●` marks the chosen card. With no rows in the window a card says `—`.

`←` and `→` choose the card before or after on the focused strip, and a click chooses one. Hovering a card gives its exact number and the window before: `Mobile · 6,455 · ▲ +9.2% vs prior 30d (5,909) · last 30 days · click to show`; the bottom border says the same of the chosen card. `--print` draws the chosen card bracketed and its chart with that series alone; `--json` adds `cards` (each title, series, value, prior and change), `selected` and `drives`.

Motion. In: the numbers settle up in eighths, then the underline draws in under the chosen card from the left. Update: a new choice slides the underline in four steps with its last place dim for a frame, the chart retraces from the left within 300 ms, and the others go muted in its legend at once; new data settles each number and bolds it from the first changed digit for 300 ms, and its `▲` or `▼` stays. Attention: none of its own. Rest: the chosen card bracketed and underlined; `--print`, `motion = false` and `FACEPLATE_REDUCED_MOTION=1` switch at once.

### board filters

Choices the whole board takes, after the date range picker in shadcn's dashboard example and Tremor's filter bars. Each `[[filter]]` is a list of options; a source takes one by naming it as `{filter.<id>}` in its `exec` arguments, its tool `args` or its `file` path. The chips sit in a row under the header: `Region [all] · Plan [Pro]`.

```toml
[[filter]]
id = "range"
options = ["7d", "30d", "90d"]
default = "30d"                # optional: the first option

[[filter]]
id = "region"
title = "Region"               # optional: the id, capitalised
options = ["all", "eu", "us"]

[[source]]
id = "revenue"
exec = ["./revenue.sh", "--since", "{filter.range}", "--region={filter.region}"]
refresh_every = "5m"
```

Choosing an option fills the sources that take that filter and refetches only those; every other source keeps its data. Every value is checked as the source it fills in, the same as a source as written: an option that makes an exec write or change something, or that names a secret, is a spec error that names the filter, the option and the source. A choice that fails only with another filter's value is not made; the footer says why (`B "ete" not chosen: source "s": "delete" looks like it writes or changes something`), and a saved pair that fails opens on the defaults. A value goes in as it is: text in it that looks like `{filter.other}` is never filled, so a source depends only on the filters its own text names. A file path filled from a filter stays inside the board's folder: an option that makes it absolute or climbs out with `..` is a spec error, and a path that leads out through a link is refused when it is read (`east.json leads outside the board's folder, where a file path filled from a filter must stay: …`). A file path written out in full, with no filter in it, still reads wherever it names. A filled command is a new command, so the first time each one runs it asks to be confirmed like any other. The panels those sources feed keep the old choice's data under the refresh needle, and the chip shows the choice on its way after its value (`Region [all → north]`). When every source the choice fills has landed, the chip, the saved choice and the data change together, and no change line compares one choice with another. If one of them fails, answers with a tool error (`isError`), or its command is not confirmed, the choice is not made: the chip, the commands and the data stay as they were, and the footer says why (`Region "north" not chosen: its command was not confirmed read-only`). The choice persists per board, in the board's cache, once its data has landed. A filter no source takes, a source that names a filter the board lacks, a default that is not an option and a program made of a filter are all spec errors.

When the body beside the sidebar's rail is under 80 columns, or under two rows, the chip row folds into one header word, `filters 2`; one choice each frame decides both, so exactly one of them shows. `f` opens the first filter's options under its chip (or the word): `↑` `↓` move, `←` `→` go to the filter before or after, `Enter` chooses, `Esc` closes. Click a chip to open it and click it again to close it. Click an option to choose it. A click elsewhere also closes the options. Hovering a chip lists its options at the row's right end. An action on `f`, or a focused conversation panel (whose `f` follows), keeps the key; the chips still take clicks. `--print` writes `filters: Range 30d · Region all` under the header at any width, and `--json` adds `filters`, each with its id, title, value and options.

Motion. In: the chips draw with the header. Update: a changed chip's value goes bold for 300 ms and the panels it feeds show the refresh needle until their data lands. Attention: none. Rest: the chips with their values; reduced motion and `--print` show it at once.

### tab_group

Panels in one box, one at a time, after shadcn's Tabs in its dashboard example (`Outline · Past Performance · Key Personnel`). A `tab_group` panel names the panels it shows, by id or title; each one stays a whole panel, with its own source, selection and scroll, and the group only chooses which one draws. The tabs sit in the top border where the title was, each with its item count when its panel holds rows: `╭[Outline 16]· Past performance 3 · Key personnel 2 ──`. The box is as tall as the tallest of them needs, so switching never moves the board.

```toml
[[panel]]
title = "Proposal"
kind = "tab_group"
panels = ["outline", "past", "personnel"]
size = "full"                  # optional: the first panel's size

[[panel]]
id = "outline"
title = "Outline"
source = "work"
kind = "table"
```

The focus rests on the panel on show, so its own keys and clicks work as they would anywhere. `[` and `]` show the tab before or after, round, and a click on a tab shows it; a diff panel keeps `[` and `]` for its hunks, so there use the clicks. Tab walks the board past the hidden panels. Choosing a hidden panel by name (the palette, or anything that focuses it) brings its tab up. Hovering a tab gives that panel's one line in the bottom border (`Key personnel · 2 rows`).

When the tabs do not fit the border, the tab on show stands with arrows and the count of the others, `‹[Outline 16]› +2`; the arrows are the tabs before and after. On one line the group names every tab, `Outline 16 on show · Past performance 3 · Key personnel 2`, then `Outline 16 · 2 more tabs`, then `Outline 16 +2`, then the tab alone; a hidden panel that failed is marked `✕`, and named in the shorter line when there is room (`· ✕ Past performance`). `--print` draws every panel under its own title, in the group's place. In `--json` the group's `data` is its `tabs` (each panel's id, title and count, and `shown` true for the one on show) and `shown`, the title of the tab on show.

A panel sits in one group; a group holds panels, not groups, and needs two or more. A name that is no panel's id or title, or a name listed twice, is an error naming the group.

Motion. In: the tabs enter from the corner whole, one a frame, each with the separator before it, then the panel on show makes its own entrance when its data lands. Update: switching slides the bracket to the new tab over four frames with a dim trail while the content swaps at once; a tab's count that changed goes bold from its first changed digit for 300 ms. Attention: a hidden tab whose panel failed shows `✕` before its name, breathing while motion runs. Rest: the tab on show in brackets; reduced motion and `--print` show it at once.

### Detail drawer

A table or list panel with `history` or `related` opens its rows in a detail drawer, after dashboard-01's row drawer. It is the inspector (Enter on a row) with two more parts. `history` is a path to each row's list of numbers (numbers written as text count). A list with an entry that is not a number is not charted, since closing the gap would put two samples side by side; the line says so instead (`history · 1 of 5 entries is not a number: not charted`), and the fields keep the list as it is. The drawer draws it above the row's fields as columns, three rows tall when there is room and one row on a short screen, under a line of words: `history · 16 points · 0–9 · now 9 ▲ +8`. `related` names another panel by id or title, and `related_by` the key they share: this panel's path, then that panel's, such as `["outline[].reviewer", "people[].name"]`. The drawer lists that panel's rows whose key equals the row open's: `Key personnel 1 item • Name ana · Role Delivery lead`. A row with no key says so, and no match reads `Key personnel: none with people[].name "ana"`. Both work on tables and lists; `history` and the first `related_by` path walk the panel's own rows.

```toml
[[panel]]
id = "outline"
title = "Outline"
source = "work"
kind = "table"
history = "outline[].history"
related = "personnel"
related_by = ["outline[].reviewer", "people[].name"]
```

At 80 columns, with some of the row's fields left out here:

```
╭ Header: Cover page · Section type: Cover page · Status: In progress · Page ✕ ╮
│ history · 16 points · 0–1 · now 1 ▲ +1                                       │
│                                     ████████████                             │
│                                     ████████████                             │
│                                     ████████████                             │
│                                                                              │
│ header         Cover page                                                    │
│ reviewer       ana                                                           │
│ history        ▁▁▁▁▁▁▁▁▁▁▁▁████ 16 values · 0–1                              │
│                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1                │
│ Key personnel  1 item                                                        │
│                • Name ana · Role Delivery lead · Years 12 · Time 60%         │
╰ row 1 of 16 · [ ] rows · c copies · Esc closes ──────────────────────────────╯
```

From 100 columns the drawer keeps the right half, so the board stays in sight; narrower, it takes the board until Esc. The fields keep every number of the history, so the exact values are there to read. `--json` carries `history`, one list per row in the panel's `data`, and `related`, the other panel's id. `--print` never opens a drawer. `recipes/dashboard-01.toml` has one on its outline.

Motion: in, the drawer slides in from the right edge in four steps over the board, then its history traces in from the left · update, `[` or `]` opens another row and its history traces again, with no slide · attention: none · rest, the drawer with its history and fields. Reduced motion shows the rest frame at once.

### Bento layout

A board's `layout` puts its panels on a grid, after Magic UI's and Aceternity's bento grids. Each string is a row and each letter a cell: `a` is the first panel, `b` the second, and `.` leaves a cell empty. A panel takes every cell with its letter, so it can span columns and rows, and its cells must make a rectangle. Every panel a tab group does not hold needs at least one cell. A board with `[[page]]` blocks has no layout, because the pages place its panels. Each of these is a spec error that names the letter and the panel. A tab group takes one area for itself and the panels it holds: give its cells to the group's letter, and none to theirs (`layout: 'b' ("First") is a tab of the group "Group", which holds its place`).

```toml
title = "Product analytics"
layout = [
  "aaaacc",
  "bbbbcc",
  "bbbbcc",
  "bbbbdd",
  "eeffdd",
  "eeffdd",
]
```

The grid shows from 100 columns when the board has four rows for each grid row. Narrower or shorter, the board falls back to its plain grid in the layout's reading order (left to right, top to bottom, by each panel's first cell), and each panel keeps its own one-line form when it has to fold. `--print` keeps that reading order too. Hover, click and the inspector work as on each panel. `recipes/product-analytics.toml` has one.

At 120x30:

```
 ◆ Product analytics                                                         ● live · 1m  updated just now   ⟳ refresh
╭ Traffic ─────────────────────────────────────────────────────────── just now ╮╭ Visit to paid · 30 days ─── just now ╮
│ [Page views] 100.9k      │ Visitors  34.6k         │ Signups  1.2k  ▲ +16.4% ││Visited   ███████████████ 35,606  100%│
│ ━━━━━━━━━━━━━━━━━━━━━━━━                                                     ││               ↓ 32%                  │
╰ Page views · 100.9k · ▲ +11.6% vs prior 30d (90.4k) · last 30 days ──────────╯│Viewed p…      █████      11,365   32%│
╭ By day ─────────────────────────────────────────── 7d ·[30d]· 90d ─ just now ╮│               ↓ 12%                  │
│         5k┤                                                                  ││Signed up        █         1,339  3.8%│
│                      ▅           ▁     █       ▇             ▂     ▅         ││               ↓ 58%                  │
│                    ▇ █ ▄       ▅ █ ▄   █       █ ▅ █ ▆     ▆ █ ▄ █ █         ││Activated        █           779  2.2%│
│            ▂     ▄ █ █ █       █ █ █ █ █     ▅ █ █ █ █     █ █ █ █ █         ││               ↓ 21%                  │
│            █     █ █ █ █ ▇     █ █ █ █ █   ▂ █ █ █ █ █ ▃   █ █ █ █ █         ││Subscrib…        █           166  0.5%│
│       2.5k┤█ ▇   █ █ █ █ █ ▂ ▃ █ █ █ █ █   █ █ █ █ █ █ █   █ █ █ █ █ ▃       ││                                      │
│            █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █       ││                                      │
│            █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █       ││                                      │
│            █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █       │╰──────────────────────────────────────╯
│          0┤█ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █       │╭ Retention by signup week ── just now ╮
│                      Wed 11 Nov  Tue 17 Nov  Mon 23 Nov  Sun 29 Nov  Sat 5 D…││Oct 8  ██ ▒▒ ▒▒ ▒▒ ▒▒ ░░ ░░ ░░        │
│last Sat 5 Dec 2.2k · total 100.9k · max Fri 20 Nov 4.5k · …                  ││Oct 15 ██ ▒▒ ▒▒ ▒▒ ▒▒ ░░ ░░ ╌╌        │
╰ last 30 days · total 100.9k · ▲ +11.6% vs prior 30d ─────────────────────────╯│Oct 22 ██ ▒▒ ▒▒ ▒▒ ░░ ░░ ╌╌ ╌╌        │
╭ Top pages · 30 days ─────── just now ╮╭ Plan mix by week ────────── just now ╮│Oct 29 ██ ▒▒ ▒▒ ▒▒ ▒▒ ╌╌ ╌╌ ╌╌        │
│1  /                     ███████ 24.2k││█ free 55% ▼ · ▓ pro 32% ▲ · ▒ team 1…││Nov 5  ██ ▒▒ ▒▒ ▒▒ ╌╌ ╌╌ ╌╌ ╌╌        │
│2  /pricing              ████▍   15.1k││100%┤▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒││Nov 12 ██ ▒▒ ▒▒ ╌╌ ╌╌ ╌╌ ╌╌ ╌╌        │
│3  /blog/launch-week     ███▎    11.4k││     ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓││Nov 19 ██ ▒▒ ╌╌ ╌╌ ╌╌ ╌╌ ╌╌ ╌╌        │
│4  /docs/getting-start…  ███▎    11.1k││ 50%┤█████████████████████████████████││Nov 26 ██ ╌╌ ╌╌ ╌╌ ╌╌ ╌╌ ╌╌ ╌╌        │
│5  /docs/api             ██       7.1k││     █████████████████████████████████││       week 0   week 3   week 6       │
│6  /changelog            █▊       6.1k││  0%┤█████████████████████████████████││· 0  ░ ≤25%  ▒ ≤50%  ▓ ≤75%  █ ≤100%  │
│7  /customers            █▌         5k││     Sat 12 Sep              Sat 5 Dec││max 100% at week 0 · Nov 26           │
│8  /docs/billing         █▏         4k││largest free 55% · …                  ││total 1,649.8%                        │
╰──────────────────────────────────────╯╰──────────────────────────────────────╯╰──────────────────────────────────────╯
                                                                                            : commands  ? help  q quit
```

Motion: in, the panels come in reading order, each with its own entrance, two frames apart (the last ones together after 16 frames) · update: none of its own, a resize is immediate · attention: none · rest, the grid. Reduced motion and `--print` show the rest frame.

## Keys and mouse

Press `?` to open help. Scroll with ↑ and ↓, `k` and `j`, PgUp and PgDn or the mouse wheel. Home returns to the top. End jumps to the bottom, where you can find panel shortcuts and board actions when available. Press `?` or Esc to return to the board, then `q` to quit.

Tab and Shift-Tab move between panels, and on into the next page when a dashboard has pages; `1` to `9` open a page. `z` zooms the focused panel (or double-click its title) and `m` opens a folded panel. `:` or Ctrl-P opens the command palette: type part of a name to find a panel, an action or a key, then Enter runs it (a folded panel opens zoomed). Each match shows the key that does the same thing. Arrows select a bar, point or row, and the panel's bottom edge shows its exact value. Enter (or a double-click) opens the inspector: every field of the selected row as `key  value` lines. A long value wraps under its value column; a list of numbers shows its shape and range (`▁▂▄▆█ 20 values · 23.03–25.26`) above every number; a list of objects shows one item a row (`• symbol ACME · last 176.83`). From 100 columns it is a drawer over the right half, so the panels stay in sight; narrower, it takes the width. `[` and `]` move to the previous and next row, `c` copies the row (title first, then `key: value` lines) to the clipboard, a click on a `.md` path in it opens the reader, and Esc closes it. `r` (or the ⟳ button) refreshes everything, `R` the focused panel's source. Action keys and buttons sit in the footer, `/` filters the focused panel, `@` opens the message and toast log, `?` lists every key, and `q` quits. Hovering shows a value. Click a bar, point or row to select it. A second single click clears the highlight and hover caption and keeps the row for the next arrow key. Move the pointer to show the hover caption again. If a refresh replaces every row, click a row to pick it, even if it is already lit. A click away from the rows, including a panel title or a number in the strip, also clears the highlight. The wheel scrolls the table or list under the pointer without moving the selection. A notch moves a short view one row and a long one, or the board, three; a fast swipe goes a little further, never more than a third of the view at once. One swipe stays on what it started on, even as the board moves under a still pointer, until the wheel rests for 150 ms or a key is pressed; when that panel reaches its end the swipe stops there, and the next one scrolls the board. Shift with the wheel, or a sideways swipe, moves a table too wide for its columns one column at a time. Whatever scrolls shows a thin bar on its edge for about a second. On a chart with several series, a legend click or 1 to 9 hides or shows one (on a dashboard without pages). On a heatmap or calendar, left and right move across the grid. On a table, `s` or a header click sorts. A click on a `.md` path opens the reader, and so does `read <path>` in the palette (`:`), which lists the `.md` paths drawn on screen when it opens; in the reader ↑ ↓ PgUp PgDn Home End and the wheel scroll, and Esc goes back. Esc backs out: it closes a popup, clears a filter or leaves zoom, and never quits; only `q` (or Ctrl-C) quits.
