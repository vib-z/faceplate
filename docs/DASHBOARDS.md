# Dashboards

A dashboard is one TOML file: the MCP tools to call, the panels to draw from their results, and the actions you may run. Put it in `~/.config/rex-mcp-view/dashboards/NAME.toml`, then:

```sh
mcp-view dash NAME           # open it in a pane beside you
mcp-view dash check NAME     # validate, then dry-run every panel on the cached results
mcp-view dash check NAME --seed calendar=result.json   # dry-run on a result you already have
mcp-view dash save NAME FILE # check a spec, then keep it in the library (- reads stdin; --replace overwrites)
mcp-view dash                # the library: pick one to open, q in it comes back (a plain list when piped)
```

Ready sources for Vercel, PostHog, Wispr Flow, Google Calendar, Linear and Gmail are in [RECIPES.md](RECIPES.md).

## The spec

```toml
title = "Inbox"
stale_after = "30m"            # older results refresh on open and when you come back (s, m, h, d)

[[source]]                     # one MCP tool call
id = "inbox"
connector = "Gmail"            # a claude.ai connector, or command = ["./server", "--flag"], or url = "http://host/mcp"
tool = "search_threads"
args = { query = "is:unread in:inbox", pageSize = 20, view = "THREAD_VIEW_SUMMARY" }

[[panel]]
id = "unread"
title = "Unread"
source = "inbox"
kind = "table"                 # kpi, bar, line, sparkline, pie, table, list, text, gauge
size = "full"                  # small (1/4 width), medium (1/3), large (1/2), full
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
| `group_by` | bar, line, sparkline, pie | one item per distinct value, in first-seen order |
| `agg` | kpi, gauge, grouped series | `sum`, `count`, `avg`, `min`, `max`, `first`, `last` |
| `columns` | table | paths, or `{ path, title, format }` |
| `max` | gauge | a number or a path |
| `text` | text | Markdown: headings, bullets, bold |
| `format` | numbers | `number` (1,234.5), `int`, `compact` (1.2k), `money` ($1,234.50), `percent`; plus `prefix` and `suffix` |
| `sort`, `limit` | series | `desc`, `asc` or `label`; keep the first N. A pie sorts `desc` and keeps 6 slices by default, folding the rest into Other |
| `id`, `size`, `height`, `color` | all | name for actions, width, rows, a colour for this panel |

Without `agg`, a path that ends at the rows counts them (`events[]`), a path into rows sums (`data[].amount`), and a path with no `[]` takes the value.

## Mapping language

A path walks the tool's result: `structuredContent` when the server sends it, else the JSON in its text (when one block holds JSON and the rest is a note, that block), else the text itself. A string holding a pipe table (`day|views` then rows, or Markdown pipes) reads as rows named by its header.

- `a.b` reads a key, `a[0]` an index, `a[]` every item. The part up to the first `[]` is the panel's rows: one table row, list item or bar input each.
- `x ?? y` takes the first that is not missing. Every path in it walks the same rows. A literal can come last: `resultCountEstimate ?? 0`.
- `| day` (Mon 7 Dec), `| date` (2026-12-07), `| weekday`, `| month` (2026-12) and `| len` transform the value. The date ones also take epoch seconds or milliseconds (UTC). Numbers in strings ("1,204") count as numbers.
- In action `args`, `{path}` reads the selected row. A string that is only `{path}` keeps the value's type; inside other text it is written out.

`dash check` names the first step of a path that finds nothing and the keys that are there instead.

## Colours

By default the dashboard uses your terminal's own theme: its foreground and background, and the named ANSI colours by role. You can change them, and what you set wins, RGB and backgrounds included. Later layers override earlier ones:

1. the default `terminal` preset
2. `~/.config/rex-mcp-view/theme.toml`, for every view and dashboard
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

- Sources only read. A source tool named like a writer (`send_*`, `create_*`, `delete_*`...) is refused. A server tool must say `readOnlyHint: true`. The first refresh of a connector tool asks you whether it only reads, and remembers a yes in `~/.config/rex-mcp-view/read-only.json`.
- Actions run only from their key or button, never during a refresh, never in `--print` or without a terminal, and only after `y` on a confirm that shows the exact tool and final arguments.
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

## Keys and mouse

Tab and Shift-Tab move between panels. Arrows select a bar, point or row, and the panel's bottom edge shows its exact value. Enter (or a double-click) opens its details. `r` (or the ⟳ button) refreshes everything, `R` the focused panel's source. Action keys and buttons sit in the footer, `?` lists every key, and `q` quits. Hovering shows a value, a click selects, and the wheel scrolls the table or list under the pointer without moving the selection.
