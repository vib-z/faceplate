# Gallery

Every panel kind, drawn on made-up data. Open it from any folder:

```sh
mcp-view dash gallery                 # in a terminal, or a Rex pane
mcp-view --print dash gallery         # once, as text
mcp-view --json dash gallery          # once, as JSON for agents
```

The gallery shows each kind twice, at a third and at half of the screen. Under 70 columns every panel is full width. Its spec is `gallery/gallery.toml` and its data is `gallery/data/*.json`; both ship inside the binary, and `dash gallery` writes them to `~/.cache/rex-mcp-view/gallery/` before it opens.

## Live data

`gallery/sim.py` (Python 3, standard library) writes every feed the gallery and the recipes read. Each feed is a pure function of the clock, so two runs in the same second agree, and `SIM_NOW=<epoch seconds>` freezes it for tests.

```sh
python3 gallery/sim.py                  # list the feeds
python3 gallery/sim.py prices           # one feed as JSON
python3 gallery/sim.py --check          # the test
python3 gallery/sim.py --watch ~/.cache/rex-mcp-view/gallery/data   # the gallery moves
SIM_NOW=1796500000 python3 gallery/sim.py --write gallery/data       # refresh the frozen copy
```

| Feed | What it is |
|---|---|
| prices | six symbols random-walking every 2 s, day OHLC and 40 one-minute bars each |
| metrics | requests per second, p50 and p95 latency, errors, CPU, memory, with a minute of history |
| agents | seven agents in Rex's states, each with `shown` (glyph plus word, `◐ working`) |
| fleet | what a fleet writes to one file: agents with cost, approvals, checklist, shared log, budget |
| tasks | a checklist that fills over ten minutes |
| logs | the newest 60 log lines (time, level, source, message), as rows and as text |
| events | who did what, newest first |
| deploys | deployments with state, branch and build time |
| checks | health checks with status, latency and uptime |
| funnel | five funnel steps |
| activity | 26 weeks of daily counts and an hour-by-weekday grid |
| jobs | one CI build moving through its steps |
| approvals | asks waiting for a yes, with risk |
| pipeline | sales deals and stages |
| thread | a short conversation |
| diff | files changed with lines added and removed |

A spec reads a feed in one of two ways. Run it on each refresh with `exec = ["python3", "../gallery/sim.py", "prices"]`, or read the frozen copy with `file = "data/prices.json"`. With `refresh_every` on the source and `--watch` running, a file source goes live too.

## Every kind

Each section below has the panel's spec and what it draws at 30x6, 60x20 and 160x40, on the gallery's data, in the terminal theme. `cargo test` checks these captures against the code. After a change to how a kind draws, run `UPDATE_GALLERY=1 cargo test gallery` and commit the new captures.

<!-- captures: written by `UPDATE_GALLERY=1 cargo test gallery` -->

### kpi

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "kpi · requests per second"
source = "metrics"
kind = "kpi"
value = "now.rps"
format = "number"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ kpi · requests per second ─╮
│            150.1           │
│                            │
╰────────────────────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ kpi · requests per second ───────────────────────────────╮
│                     ▀█  █▀▀ █▀█   ▀█                     │
│                      █  ▀▀█ █ █    █                     │
│                     ▀▀▀ ▀▀▀ ▀▀▀ ▀ ▀▀▀                    │
│                                                          │
╰──────────────────────────────────────────────────────────╯












                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ kpi · requests per second ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                       ▀█  █▀▀ █▀█   ▀█                                                                       │
│                                                                        █  ▀▀█ █ █    █                                                                       │
│                                                                       ▀▀▀ ▀▀▀ ▀▀▀ ▀ ▀▀▀                                                                      │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                                 ? help  q quit
```

### gauge

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "gauge · p95 ms against target"
source = "metrics"
kind = "gauge"
value = "now.p95_ms"
max = "targets.p95_ms"
format = "int"
suffix = " ms"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ gauge · p95 ms against targ╮
│      570 ms of 250 ms      │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━ │
╰────────────────────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ gauge · p95 ms against target ───────────────────────────╮
│                     570 ms of 250 ms                     │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ │
│                           100%                           │
│                                                          │
╰──────────────────────────────────────────────────────────╯












                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ gauge · p95 ms against target ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                       570 ms of 250 ms                                                                       │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ │
│                                                                             100%                                                                             │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                                 ? help  q quit
```

### bar

```toml
[[source]]
id = "logs"
file = "data/logs.json"
refresh_every = "2s"

[[panel]]
title = "bar · log lines by source"
source = "logs"
kind = "bar"
group_by = "lines[].source"
sort = "desc"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ bar · log lines by source ─╮
│worker    ███████████████ 23│
│cache     ███████         11│
╰ worker · 23 (23 rows) ─────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ bar · log lines by source ───────────────────────────────╮
│worker              ███████████████████████████████████ 23│
│cache               ████████████████                    11│
│db                  █████████████                        9│
│auth                ██████████                           7│
│api                 ██████████                           7│
╰ worker · 23 (23 rows) ───────────────────────────────────╯











                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ bar · log lines by source ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│worker                   ██████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████ 23│
│cache                    ██████████████████████████████████████████████████████████████                                                                     11│
│db                       ██████████████████████████████████████████████████                                                                                  9│
│auth                     ███████████████████████████████████████                                                                                             7│
│api                      ███████████████████████████████████████                                                                                             7│
╰ worker · 23 (23 rows) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯































                                                                                                                                                 ? help  q quit
```

### sparkline

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "sparkline · errors per second"
source = "metrics"
kind = "sparkline"
value = "series[].errors"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ sparkline · errors per seco╮
│                           █│
│ ▅█  █   █▂▅▄   ▄▂ █ ▂     █│
╰ 1 · 0 ─────────────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ sparkline · errors per second ───────────────────────────╮
│                                                         █│
│    ▁                           ▁  ▁                     █│
│   ▆█    █                     ▂█  █   █ ▂       █       █│
│   ██▁ ▅ █ █  ▅█ ▃▁▅     ▅   ▁ ██  █   █▅██   █▅▁█ ▅     █│
╰ 1 · 0 ───────────────────────────────────────────────────╯












                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ sparkline · errors per second ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                      ██                                      │
│            ▁▁                                                      ▁▁    ▁▁                                          ██                                      │
│          ▆▆██        ██                                          ▂▂██    ██      ██  ▂▂              ██              ██                                      │
│  ▅▅      ████▁▁  ▅▅  ██  ██    ▅▅██  ▃▃▁▁▅▅          ▅▅      ▁▁  ████    ██      ██▅▅████      ██▅▅▁▁██  ▅▅          ██                                      │
╰ 1 · 0 ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                                 ? help  q quit
```

### pie

```toml
[[source]]
id = "logs"
file = "data/logs.json"
refresh_every = "2s"

[[panel]]
title = "pie · log levels"
source = "logs"
kind = "pie"
group_by = "lines[].level"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ pie · log levels ──────────╮
│⢠⠖⠲⡄ ● info          35  61%│
│⠘⠦⠴⠃ ● debug         12  21%│
╰ info · 35 (35 rows) ───────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ pie · log levels ────────────────────────────────────────╮
│    ⣀⣤⣤⣶⣶⣦⣄                                               │
│  ⣴⣿⣿⠿⠿⠿⠿⣿⣿⣿⣄  ● info                              35  61%│
│ ⣼⣿⡟⠁    ⠈⢻⣿⣿⡆ ● debug                             12  21%│
│ ⣿⣿⡇  61% ⢸⣿⣿⡇ ● warn                               5   9%│
│ ⢻⣿⣧⡀    ⢀⣼⣿⣿⠇ ● error                              5   9%│
│  ⠻⣿⣿⣶⣶⣶⣶⣿⣿⣿⠋                                             │
│   ⠙⠻⠿⠿⠿⠿⠟⠋                                               │
╰ info · 35 (35 rows) ─────────────────────────────────────╯









                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ pie · log levels ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│    ⣀⣤⣤⣶⣶⣦⣄                                                                                                                                                   │
│  ⣴⣿⣿⠿⠿⠿⠿⣿⣿⣿⣄  ● info                                                                                                                                  35  61%│
│ ⣼⣿⡟⠁    ⠈⢻⣿⣿⡆ ● debug                                                                                                                                 12  21%│
│ ⣿⣿⡇  61% ⢸⣿⣿⡇ ● warn                                                                                                                                   5   9%│
│ ⢻⣿⣧⡀    ⢀⣼⣿⣿⠇ ● error                                                                                                                                  5   9%│
│  ⠻⣿⣿⣶⣶⣶⣶⣿⣿⣿⠋                                                                                                                                                 │
│   ⠙⠻⠿⠿⠿⠿⠟⠋                                                                                                                                                   │
╰ info · 35 (35 rows) ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                                 ? help  q quit
```

### list

```toml
[[source]]
id = "fleet"
file = "data/fleet.json"
refresh_every = "2s"

[[panel]]
title = "list · checklist"
source = "fleet"
kind = "list"
label = "tasks[].title"
value = "tasks[].status"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ list · checklist ──────────╮
│• Read the brief        done│
│• Port the generators   done│
╰ Read the brief · done ─────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ list · checklist ────────────────────────────────────────╮
│• Read the brief                                      done│
│• Port the generators                                 done│
│• Add the kinds to spec.rs                            done│
│• Draw at three sizes                                 done│
│• Write the render tests                              done│
│• Gallery spec                                        done│
│• Docs entry                                          done│
│• Merge main                                         doing│
│• Review on another model                             todo│
│• Write REPORT.md                                     todo│
╰ Read the brief · done ───────────────────────────────────╯






                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ list · checklist ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│• Read the brief                                                                                                                                          done│
│• Port the generators                                                                                                                                     done│
│• Add the kinds to spec.rs                                                                                                                                done│
│• Draw at three sizes                                                                                                                                     done│
│• Write the render tests                                                                                                                                  done│
│• Gallery spec                                                                                                                                            done│
│• Docs entry                                                                                                                                              done│
│• Merge main                                                                                                                                             doing│
│• Review on another model                                                                                                                                 todo│
│• Write REPORT.md                                                                                                                                         todo│
╰ Read the brief · done ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                                 ? help  q quit
```

### table

```toml
[[source]]
id = "fleet"
file = "data/fleet.json"
refresh_every = "2s"

[[panel]]
title = "table · agents"
source = "fleet"
kind = "table"
size = "large"
columns = [
  { path = "agents[].label", title = "Agent" },
  { path = "agents[].shown", title = "State" },
  { path = "agents[].last_line", title = "Last line" },
  { path = "agents[].cost_usd", title = "Cost", format = "money" },
]
```

30x6:

```text
● live · 2s  updated just now
╭ table · agents ────────────╮
│Age  Sta  Last line     Cost│
│res  ▲ b  needs a mer  $0.60│
╰ Agent: research · State: ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ table · agents ──────────────────────────────────────────╮
│Agent    State     Last line                          Cost│
│researc  ▲ blocke  needs a merge from main           $0.60│
│core     ◐ workin  writing docs/GALLERY.md           $0.53│
│motion   ▲ blocke  QUESTION.md: which colour for wa  $0.75│
│charts   ◐ workin  rendering at 60x20                $0.61│
│agents   ◐ workin  reading the brief                 $0.44│
│recipes  ◐ workin  running cargo test                $0.56│
│review   ○ idle    waiting for input                 $0.58│
╰ Agent: research · State: ▲ blocked · Last line: needs  ──╯








                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ table · agents ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Agent                    State                      Last line                                                                                             Cost│
│research                 ▲ blocked                  needs a merge from main                                                                              $0.60│
│core                     ◐ working                  writing docs/GALLERY.md                                                                              $0.53│
│motion                   ▲ blocked                  QUESTION.md: which colour for warn?                                                                  $0.75│
│charts                   ◐ working                  rendering at 60x20                                                                                   $0.61│
│agents                   ◐ working                  reading the brief                                                                                    $0.44│
│recipes                  ◐ working                  running cargo test                                                                                   $0.56│
│review                   ○ idle                     waiting for input                                                                                    $0.58│
╰ Agent: research · State: ▲ blocked · Last line: needs a merge from main · Cost: $0.60 ───────────────────────────────────────────────────────────────────────╯




























                                                                                                                                                 ? help  q quit
```

### text

```toml
[[source]]
id = "logs"
file = "data/logs.json"
refresh_every = "2s"

[[panel]]
title = "text · log tail"
source = "logs"
kind = "text"
value = "text"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ text · log tail ───────────╮
│19:43:43 INFO  db     cache │
│warmed: 281 keys            │
╰────────────────────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ text · log tail ─────────────────────────────────────────╮
│19:43:43 INFO  db     cache warmed: 281 keys              │
│19:43:45 DEBUG cache  pool size 470                       │
│19:43:46 INFO  worker job 5918 finished                   │
│19:43:47 DEBUG worker retrying job 7259                   │
│19:43:50 INFO  cache  job 9023 finished                   │
│19:43:58 INFO  auth   job 8088 finished                   │
╰──────────────────────────────────────────────────────────╯










                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ text · log tail ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│19:43:43 INFO  db     cache warmed: 281 keys                                                                                                                  │
│19:43:45 DEBUG cache  pool size 470                                                                                                                           │
│19:43:46 INFO  worker job 5918 finished                                                                                                                       │
│19:43:47 DEBUG worker retrying job 7259                                                                                                                       │
│19:43:50 INFO  cache  job 9023 finished                                                                                                                       │
│19:43:58 INFO  auth   job 8088 finished                                                                                                                       │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






























                                                                                                                                                 ? help  q quit
```

### histogram

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "histogram · p95 latency over the last minute (ms)"
source = "metrics"
kind = "histogram"
value = "series[].p95_ms"
size = "medium"
```

30x6:

```text
● live · 2s  updated just now
╭ histogram · p95 latency ove╮
│▁█▃▁▁▁▁▁▁▁                  │
│n 60 · p50 180 · p90 227 · p│
╰ 100–150 · 2 of 60 (3%) ────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ histogram · p95 latency over the last minute (ms) ───────╮
│n 60 · p50 180 · p90 227 · p99 570                        │
│46       46                                               │
│        ████                                              │
│        ████                                              │
│        ████  11                                          │
│    2   ████ ▂▂▂▂                                1        │
│ 0 ▂▂▂▂ ████ ████                               ▁▁▁▁      │
│   ────────┬───┬─────────────────────────────────┬───     │
│   100  150  200  250  300  350  400  450  500  550       │
╰ 100–150 · 2 of 60 (3%) ──────────────────────────────────╯







                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ histogram · p95 latency over the last minute (ms) ───────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│n 60 · p50 180 · p90 227 · p99 570                                                                                                                            │
│46                      46                                                                                                                                    │
│                  ██████████████                                                                                                                              │
│                  ██████████████                                                                                                                              │
│                  ██████████████       11                                                                                                                     │
│         2        ██████████████ ▂▂▂▂▂▂▂▂▂▂▂▂▂▂                                                                                                 1             │
│ 0 ▂▂▂▂▂▂▂▂▂▂▂▂▂▂ ██████████████ ██████████████                                                                                           ▁▁▁▁▁▁▁▁▁▁▁▁▁▁      │
│   ────────────────────────┬─────────────┬─────────────────────────────────────────────────────────────────────────────────────────────────────┬─────────     │
│   100            150            200            250            300            350            400            450            500            550         600     │
╰ 100–150 · 2 of 60 (3%) ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



























                                                                                                                                                 ? help  q quit
```

### stacked

```toml
[[source]]
id = "signups"
file = "data/signups.json"

[[panel]]
title = "stacked · signups by day and plan"
source = "signups"
kind = "stacked"
group_by = "days[].date | day"
split_by = "days[].plan"
value = "days[].n"
agg = "sum"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ stacked · signups by day an╮
│Sun 22 N… █████▓▓▒        67│
│Mon 23 N… ███████▓▓▒      86│
╰ Sun 22 Nov · Free 47 · P ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ stacked · signups by day and plan ───────────────────────╮
│█ Free  ▓ Pro  ▒ Team                                     │
│Sun 22 Nov ████████████████▓▓▓▓▓▒▒                      67│
│Mon 23 Nov ████████████████████▓▓▓▓▓▓▓▒▒▒               86│
│Tue 24 Nov █████████████████████▓▓▓▓▓▓▓▓▒▒▒             94│
│Wed 25 Nov ██████████████████████▓▓▓▓▓▓▓▓▒▒▒            96│
│Thu 26 Nov ███████████████████████▓▓▓▓▓▓▓▓▓▓▒▒▒        104│
│Fri 27 Nov ███████████████████████▓▓▓▓▓▓▓▓▓▒▒          100│
│Sat 28 Nov █████████████████▓▓▓▓▒▒                      66│
│Sun 29 Nov ████████████▓▓▓▓▓▒▒                          54│
│Mon 30 Nov ████████████████████████████▓▓▓▓▓▓▓▒▒▒▒     113│
│Tue 1 Dec  ██████████████████████████▓▓▓▓▓▓▓▓▒▒▒       109│
│Wed 2 Dec  █████████████████████████▓▓▓▓▓▓▓▓▓▓▒▒▒▒     113│
╰ Sun 22 Nov · Free 47 · Pro 14 · Team 6 · total 67 ───────╯




                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ stacked · signups by day and plan ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│█ Free  ▓ Pro  ▒ Team                                                                                                                                         │
│Sun 22 Nov ██████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒                                                                    67│
│Mon 23 Nov ███████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒                                               86│
│Tue 24 Nov ███████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒                                     94│
│Wed 25 Nov ████████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒                                   96│
│Thu 26 Nov ████████████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒                         104│
│Fri 27 Nov ██████████████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒                              100│
│Sat 28 Nov ███████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒                                                                     66│
│Sun 29 Nov ████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒                                                                                   54│
│Mon 30 Nov ████████████████████████████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒               113│
│Tue 1 Dec  ██████████████████████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒                   109│
│Wed 2 Dec  █████████████████████████████████████████████████████████████████████████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒               113│
╰ Sun 22 Nov · Free 47 · Pro 14 · Team 6 · total 67 ───────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                                 ? help  q quit
```

### grouped

```toml
[[source]]
id = "signups"
file = "data/signups.json"

[[panel]]
title = "grouped · signups by weekday and plan"
source = "signups"
kind = "grouped"
group_by = "days[].date | weekday"
split_by = "days[].plan"
value = "days[].n"
agg = "sum"
sort = "label"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ grouped · signups by weekda╮
│Mon Free 139 · Pro 42 · Team│
│Tue Free 137 · Pro 47 · Team│
╰ Mon · Free 139 · Pro 42  ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ grouped · signups by weekday and plan ───────────────────╮
│■ Free  ● Pro  ▲ Team                                     │
│Mon ■ ███████████████████████████████████████████▉     139│
│    ● █████████████▎                                    42│
│    ▲ █████▋                                            18│
│Tue ■ ███████████████████████████████████████████▎     137│
│    ● ██████████████▉                                   47│
│    ▲ ██████                                            19│
│Wed ■ ███████████████████████████████████████████▎     137│
│    ● ████████████████▊                                 53│
│    ▲ ██████                                            19│
│Thu ■ █████████████████████████████████████████████▊   145│
│    ● ████████████████▍                                 52│
│    ▲ █████▋                                            18│
│Fri ■ ████████████████████████████████████████████████ 152│
│    ● █████████████████▍                                55│
│    ▲ █████▋                                            18│
╰ Mon · Free 139 · Pro 42 · Team 18 · total 199 ───────────╯
                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ grouped · signups by weekday and plan ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│■ Free  ● Pro  ▲ Team                                                                                                                                         │
│Mon ■ ███████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████▍             139│
│    ● ████████████████████████████████████████▉                                                                                                             42│
│    ▲ █████████████████▌                                                                                                                                    18│
│Tue ■ █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████▍               137│
│    ● █████████████████████████████████████████████▊                                                                                                        47│
│    ▲ ██████████████████▌                                                                                                                                   19│
│Wed ■ █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████▍               137│
│    ● ███████████████████████████████████████████████████▋                                                                                                  53│
│    ▲ ██████████████████▌                                                                                                                                   19│
│Thu ■ █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████▏       145│
│    ● ██████████████████████████████████████████████████▋                                                                                                   52│
│    ▲ █████████████████▌                                                                                                                                    18│
│Fri ■ ████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████ 152│
│    ● █████████████████████████████████████████████████████▌                                                                                                55│
│    ▲ █████████████████▌                                                                                                                                    18│
│                                                                                                                                                              │
│                                                                                                                                                              │
╰ Mon · Free 139 · Pro 42 · Team 18 · total 199 ───────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


















                                                                                                                                                 ? help  q quit
```

### line

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "line · p50 and p95 latency with a 500 ms threshold"
source = "metrics"
kind = "line"
label = "series[].t | time"
series = [{ path = "series[].p50_ms", title = "p50" }, { path = "series[].p95_ms", title = "p95" }]
target = 500
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ line · p50 and p95 latency ╮
│■ p50 ▂▄▆▃█▁█▆▅▄▇▆█▅▂▁▁ 38.3│
│● p95 ▂▁▁▁▁▁▁▁▂▁▁▁▁▁▁█ 569.7│
╰ 19:45 · p50 39.3 · p95 1 ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ line · p50 and p95 latency with a 500 ms threshold ──────╮
│■ p50 38.3  ● p95 569.7                                   │
│600│⡇                                                    ●│
│   │⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒ 500 │
│   │⡇                                                    ⡇│
│300│⡇                                                    ⡇│
│   │•⠤⡠⠤⢄⡠⠤⠤⠤⠤⠤⠤⡠⠤⢄⣀⣀⣀⣀⣀⣀⣀⠤⠤⠤⢄⣀⢄  ⣀⡀⢀⣀⣀⡠⢄⠤⣀⣀⢄   ⢀⡀ ⣀⣀⣀  ⢸ │
│   │⡇                           ⠉⠉ ⠈⠁        ⠉⠉⠉⠁⠈⠉   ⠉⠉⠉ │
│0  │•⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒■│
│   └──────────────────────────────────────────────────────│
│   19:45                                             19:46│
╰ 19:45 · p50 39.3 · p95 184.1 · total 223.4 ──────────────╯






                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ line · p50 and p95 latency with a 500 ms threshold ──────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│■ p50 38.3  ● p95 569.7                                                                                                                                       │
│600│⡇                                                                                                                                                        ●│
│   │⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒ 500 │
│   │⡇                                                                                                                                                       ⡸ │
│300│⡇                                                                                                                                                      ⢀⠇ │
│   │•⡠⠤⠤⣀⣀⣀⠤⠤⠤⠤⠤⣀⣀⡠⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⣀⣀⡠⠤⠤⠤⠤⢄⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⡠⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⣀⣀⣀⣀⣀⠤⠤⣀     ⣀⣀⣀⣀⣀  ⢀⣀⣀⣀⣀⣀⣀⣀⡠⠤⠤⣀⣀⡠⠤⠤⢄⣀⣀⣀⣀⡠⠤⢄⡀         ⢀⣀⣀     ⢀⣀⣀⣀⣀⣀⣀⣀         ⡸  │
│   │⡇                                                                               ⠉⠉⠉⠉⠉     ⠉⠉⠁                       ⠈⠉⠉⠉⠉⠉⠉⠉⠉⠉⠁  ⠉⠉⠉⠉⠉⠁       ⠉⠉⠉⠉⠉⠉⠉⠉⠉⠁  │
│0  │•⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒■│
│   └──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────│
│   19:45                                                                                                                                                 19:46│
╰ 19:45 · p50 39.3 · p95 184.1 · total 223.4 ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                                 ? help  q quit
```

### area

```toml
[[source]]
id = "traffic"
file = "data/traffic.json"

[[panel]]
title = "area · requests per hour by service"
source = "traffic"
kind = "area"
label = "hours[].t | hour"
series = ["hours[].web", "hours[].api", "hours[].jobs"]
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ area · requests per hour by╮
│■ web  ▂▂▄▅▆▇▇▇███▇▆▅▄▃▁ 326│
│● api  ▁▃▄▅▆▇▇████▇▆▅▄▃▁ 339│
╰ 00 · web 250 · api 335 · ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ area · requests per hour by service ─────────────────────╮
│■ web 326  ● api 339  ▲ jobs 173                          │
│2,000┤                                 ⢀⣀⡀⡀ ⣀             │
│                               ⡀⡔⠄⡂⣌⣋⡍⡂⡥⡆⡁⡂⡁⡦⣅⡃⠆⣀         │
│                           ⡠⡐⢄⡋⡅⡂⡋⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡊⡓⡢⣍⡂⠄⡀     │
│                        ⡀⠔⡃⡕⡊⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡊⡓⡆⡅⡂⠄  │
│1,000┤⣀           ⢀ ⡀⠄⡂⡅⡖⡋⡂⡂⡂⡂⡂⣂⡂⡦⡢⡢⡢⡢⡲⡢⡢⡫⡣⡢⡲⡢⡢⡆⣂⡂⡂⡂⡂⡂⡃⡃⡂▲│
│      ⣂⠅⡠⠤⡤ ⡀ ⡀⠤⡄⠔⡃⡅⡒⡋⡂⡂⡂⣂⡂⡦⡢⡫⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡢⡢⡢⡂⡂⡂⡂●│
│      ⡂⡊⡒⡓⡒⡃⡂⡁⡂⡓⡂⡋⡂⡂⡢⡦⡢⡲⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡣⡢■│
│    0┤⡫⡢⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪│
│      00                                                23│
╰ 00 · web 250 · api 335 · jobs 248 · total 833 ───────────╯






                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ area · requests per hour by service ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│■ web 326  ● api 339  ▲ jobs 173                                                                                                                              │
│2,000┤                                                                                                 ⢀⣀⣀⣀⣀⣀⣀⡀ ⡀ ⡀ ⡀⣀⣀⣀⡀                                     │
│                                                                                ⣀ ⡤⠄⡒⠄⡂⠄⡂⠄⣂⣄⣂⣍⣋⣍⣋⣍⡋⡍⡂⡅⡢⡥⡦⡥⡦⡁⡂⡁⡂⡁⡂⡁⡂⡁⡂⡥⡦⡅⡂⣅⣂⠍⡋⠄⡒⠆⡠⠄⣀⡀                          │
│                                                                   ⣀⡀⠠⡄⠔⡒⠆⡂⢄⣋⡍⡋⡥⡆⡁⡒⡃⡂⡋⡋⡋⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡊⡋⡂⡓⡒⡁⡢⡥⡂⣍⣃⠔⡒⠄⡠⠤⡀⢀⡀               │
│                                                           ⣀⡀⠤⡀⠖⡂⣍⡂⡥⡆⡑⡂⡃⡋⡃⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡋⡃⡂⡓⡂⡡⡦⡅⣋⡅⡂⠖⡂⠄⡤⠄⣀     │
│1,000┤⡀⣀                                   ⣀⡀⠤⡀⠄⡀⠄⡀⠄⡐⠖⡂⣄⡋⡅⡦⡅⡒⡃⡊⡃⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⣂⣂⡂⡂⡢⡦⡦⡦⡢⡢⡢⡢⡢⡢⡢⡢⡢⡢⡢⡲⡲⡲⡲⡢⡢⡢⡢⡢⡢⡫⡫⡫⡫⡣⡢⡢⡢⡢⡢⡲⡲⡲⡢⡢⡢⡦⡦⡆⡂⡂⣂⣂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡋⡃⡃⡒⡃⡦⡍⡃⠖⡀▲│
│      ⡂⣅⡂⠍⡂⠖⡀⠤⡤⠤⡤⠤⡤⠤⡄ ⡀ ⡀ ⡀ ⡀ ⡀⠠⡤⠤⡤⠄⡀⠄⡀⠖⡂⢍⣂⡅⡦⡅⡂⡓⡒⡃⡂⡋⡋⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⣂⣂⡂⡢⡦⡢⡲⡲⡢⡢⡪⡫⡫⡫⡫⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡫⡣⡢⡲⡲⡢⡢⡢⡦⡦⡂⡂⣂⣂⡂⡂⡂⡂⡂⡂⡂⡊⡃●│
│      ⡂⡂⡂⡂⡋⡃⡒⡓⡒⡓⡒⡓⡒⡓⡒⡃⡂⡁⡂⡁⡂⡁⡂⡁⡂⡁⡒⡓⡒⡃⡂⡃⡂⡋⡃⡂⡂⡂⣂⡂⡂⡂⡦⡦⡦⡦⡢⡢⡢⡲⡲⡲⡢⡢⡫⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡫⡣⡢⡲⡢⡢⡦■│
│    0┤⡫⡫⡫⡢⡢⡢⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡲⡢⡪⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪│
│      00                                                                                                                                                    23│
╰ 00 · web 250 · api 335 · jobs 248 · total 833 ───────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                                 ? help  q quit
```

### heatmap

```toml
[[source]]
id = "activity"
file = "data/activity.json"

[[panel]]
title = "heatmap · activity by hour and weekday"
source = "activity"
kind = "heatmap"
group_by = "hourly[].hour"
split_by = "hourly[].weekday"
value = "hourly[].count"
agg = "sum"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ heatmap · activity by hour ╮
│░░░░░░░░▓█▓█▓▓▓█████░░░░    │
│max 39 at 16 · Tue · total 1│
╰ 0 · Mon · 3 ───────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ heatmap · activity by hour and weekday ──────────────────╮
│Mon ░░░░░░░░░░░░··░░▒▒▒▒▒▒▒▒▒▒▒▒░░████▒▒████░░··░░░░      │
│Tue ░░░░░░░░░░░░░░░░▒▒██░░▓▓░░▓▓▓▓▒▒██▒▒▓▓░░░░░░░░░░      │
│Wed ░░░░░░··░░··░░░░░░▓▓▓▓▒▒▒▒░░▓▓▓▓▒▒░░▒▒▓▓░░░░░░░░      │
│Thu ░░░░░░░░··░░░░░░▒▒██··▓▓░░▒▒··▓▓▓▓▓▓▒▒▓▓░░░░░░░░      │
│Fri ░░░░░░░░░░░░░░░░░░▓▓░░▒▒██▒▒▓▓▒▒··▓▓▒▒▓▓░░░░░░░░      │
│Sat ··········░░··░░░░··▒▒▒▒░░▒▒▒▒▒▒··▒▒░░░░░░··░░░░      │
│Sun ····░░··░░░░░░··░░░░▒▒▒▒··░░▒▒▒▒··▒▒░░░░······░░      │
│    0 1 2 3 4 5 6 7 8 9 10  12  14  16  18  20  22        │
│· 0  ░ ≤9  ▒ ≤19  ▓ ≤29  █ ≤39   max 39 at 16 · Tue · tota│
╰ 0 · Mon · 3 ─────────────────────────────────────────────╯







                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ heatmap · activity by hour and weekday ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Mon ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ····· ░░░░░ ▒▒▒▒▒ ▒▒▒▒▒ ▒▒▒▒▒ ▒▒▒▒▒ ▒▒▒▒▒ ▒▒▒▒▒ ░░░░░ █████ █████ ▒▒▒▒▒ █████ █████ ░░░░░ ····· ░░░░░ ░░░░░           │
│Tue ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ▒▒▒▒▒ █████ ░░░░░ ▓▓▓▓▓ ░░░░░ ▓▓▓▓▓ ▓▓▓▓▓ ▒▒▒▒▒ █████ ▒▒▒▒▒ ▓▓▓▓▓ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░           │
│Wed ░░░░░ ░░░░░ ░░░░░ ····· ░░░░░ ····· ░░░░░ ░░░░░ ░░░░░ ▓▓▓▓▓ ▓▓▓▓▓ ▒▒▒▒▒ ▒▒▒▒▒ ░░░░░ ▓▓▓▓▓ ▓▓▓▓▓ ▒▒▒▒▒ ░░░░░ ▒▒▒▒▒ ▓▓▓▓▓ ░░░░░ ░░░░░ ░░░░░ ░░░░░           │
│Thu ░░░░░ ░░░░░ ░░░░░ ░░░░░ ····· ░░░░░ ░░░░░ ░░░░░ ▒▒▒▒▒ █████ ····· ▓▓▓▓▓ ░░░░░ ▒▒▒▒▒ ····· ▓▓▓▓▓ ▓▓▓▓▓ ▓▓▓▓▓ ▒▒▒▒▒ ▓▓▓▓▓ ░░░░░ ░░░░░ ░░░░░ ░░░░░           │
│Fri ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ░░░░░ ▓▓▓▓▓ ░░░░░ ▒▒▒▒▒ █████ ▒▒▒▒▒ ▓▓▓▓▓ ▒▒▒▒▒ ····· ▓▓▓▓▓ ▒▒▒▒▒ ▓▓▓▓▓ ░░░░░ ░░░░░ ░░░░░ ░░░░░           │
│Sat ····· ····· ····· ····· ····· ░░░░░ ····· ░░░░░ ░░░░░ ····· ▒▒▒▒▒ ▒▒▒▒▒ ░░░░░ ▒▒▒▒▒ ▒▒▒▒▒ ▒▒▒▒▒ ····· ▒▒▒▒▒ ░░░░░ ░░░░░ ░░░░░ ····· ░░░░░ ░░░░░           │
│Sun ····· ····· ░░░░░ ····· ░░░░░ ░░░░░ ░░░░░ ····· ░░░░░ ░░░░░ ▒▒▒▒▒ ▒▒▒▒▒ ····· ░░░░░ ▒▒▒▒▒ ▒▒▒▒▒ ····· ▒▒▒▒▒ ░░░░░ ░░░░░ ····· ····· ····· ░░░░░           │
│    0     1     2     3     4     5     6     7     8     9     10    11    12    13    14    15    16    17    18    19    20    21    22    23              │
│· 0  ░ ≤9  ▒ ≤19  ▓ ≤29  █ ≤39   max 39 at 16 · Tue · total 1,510                                                                                             │
╰ 0 · Mon · 3 ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



























                                                                                                                                                 ? help  q quit
```

### calendar

```toml
[[source]]
id = "activity"
file = "data/activity.json"

[[panel]]
title = "calendar · daily activity"
source = "activity"
kind = "calendar"
label = "daily[].date"
value = "daily[].count"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ calendar · daily activity ─╮
│·▓·█░·░·░·▒░░·▓▓▒·····░▓·▓░·│
│554 total · 100 of 182 days │
╰ 2026-06-07 Sun · 0 ────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ calendar · daily activity ───────────────────────────────╮
│    Jun     Jul     Aug       Sep     Oct     Nov         │
│Mon   · · · ▒ ▒ · · · ░ ░ ░ · · · ░ · · ░ · · · ░ ▓ ░ ▓ ░ │
│      ▒ ░ ░ ░ ▓ ▒ ▓ ▓ ░ · ▒ ▒ ░ ▓ ░ · ░ · · · · █ · · ▒ ▓ │
│Wed   · · ▒ · · ▓ █ · ░ █ ░ · ░ · · ░ ░ █ · ░ █ · █ ▒ · · │
│      ▓ · ░ ░ ░ ▒ · · · · ░ · ▓ ▒ ░ █ · ░ ░ ░ · · ░ ░ · ▓ │
│Fri   ░ · · ▒ ░ · · · ░ · ░ · ░ · · ▒ · · ░ ░ · · · ░ · ░ │
│      ░ ▒ · ▒ · ░ · ░ ░ ░ · · ░ · ░ ▒ · · ░ ░ ░ ░ ░ · · · │
│    · ▓ ░ · · · · ░ ▒ █ ▒ ░ ▒ · █ ▒ · ▒ · █ · ░ · · ▓ ·   │
│less · ░ ▒ ▓ █ more                                       │
│554 total · 100 of 182 days active · best 16 on Tue 3 Nov │
╰ 2026-06-07 Sun · 0 ──────────────────────────────────────╯






                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ calendar · daily activity ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│    Jun     Jul     Aug       Sep     Oct     Nov       Dec                                                                                                   │
│Mon   · · · ▒ ▒ · · · ░ ░ ░ · · · ░ · · ░ · · · ░ ▓ ░ ▓ ░                                                                                                     │
│      ▒ ░ ░ ░ ▓ ▒ ▓ ▓ ░ · ▒ ▒ ░ ▓ ░ · ░ · · · · █ · · ▒ ▓                                                                                                     │
│Wed   · · ▒ · · ▓ █ · ░ █ ░ · ░ · · ░ ░ █ · ░ █ · █ ▒ · ·                                                                                                     │
│      ▓ · ░ ░ ░ ▒ · · · · ░ · ▓ ▒ ░ █ · ░ ░ ░ · · ░ ░ · ▓                                                                                                     │
│Fri   ░ · · ▒ ░ · · · ░ · ░ · ░ · · ▒ · · ░ ░ · · · ░ · ░                                                                                                     │
│      ░ ▒ · ▒ · ░ · ░ ░ ░ · · ░ · ░ ▒ · · ░ ░ ░ ░ ░ · · ·                                                                                                     │
│    · ▓ ░ · · · · ░ ▒ █ ▒ ░ ▒ · █ ▒ · ▒ · █ · ░ · · ▓ ·                                                                                                       │
│less · ░ ▒ ▓ █ more   554 total · 100 of 182 days active · best 16 on Tue 3 Nov · streak 0                                                                    │
│                                                                                                                                                              │
╰ 2026-06-07 Sun · 0 ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                                 ? help  q quit
```

### scatter

```toml
[[source]]
id = "deals"
file = "data/deals.json"

[[panel]]
title = "scatter · deals by days open and value (dot size: seats)"
source = "deals"
kind = "scatter"
x = "deals[].days"
y = "deals[].value"
value = "deals[].seats"
label = "deals[].name"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ scatter · deals by days ope╮
│22 points · x 19–111 · y    │
│1,000–95.6k · r 0.95        │
╰ Bluefin · x 22 · y 3,100 ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ scatter · deals by days open and value (dot size: seats) ╮
│22 points · x 19–111 · y 1,000–95.6k · r 0.95             │
│100k│                                       ⣠⣶⣾⣿⣿⡆        │
│    │                            ⣴⣿⣷⡄       ⠻⣿⡿⠛⠋  ⢠⣾⣿⣦   │
│    │                            ⠙⠿⠟⠁              ⠈⠻⠿⠋   │
│    │                         ⣠⣶⣦⡀                        │
│    │                         ⠻⣿⡿⠃                        │
│    │                                                     │
│    │                            ⢰⣿⣷                      │
│    │                      ⣾⣿⡆    ⠉⠁                      │
│    │         ⠸⠿⣤⡄⢰⣶⢠⣤     ⠈⠉                             │
│   0│    ⢴⢴⣴⠄⢴⠄ ⠉⠁  ⠈⠉                                    │
│     10                                                120│
╰ Bluefin · x 22 · y 3,100 · size 10 ──────────────────────╯




                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ scatter · deals by days open and value (dot size: seats) ────────────────────────────────────────────────────────────────────────────────────────────────────╮
│22 points · x 19–111 · y 1,000–95.6k · r 0.95                                                                                                                 │
│100k│                                                                                                                    ⢀⣴⣶⣄  ⣾⣿⣿⡆                           │
│    │                                                                                    ⢠⣾⣿⣦                            ⠘⢿⣿⠟  ⠈⠛⠋             ⢠⣾⣿⣦           │
│    │                                                                                    ⠈⠻⠿⠋                                                  ⠈⠻⠿⠋           │
│    │                                                                            ⣠⣶⣦⡀                                                                         │
│    │                                                                            ⠻⣿⡿⠃                                                                         │
│    │                                                                                                                                                         │
│    │                                                                                     ⣾⣿⡆                                                                 │
│    │                                                                 ⢰⣿⣷                 ⠈⠉                                                                  │
│    │                            ⠸⠿   ⣤⡄    ⢰⣶    ⢠⣤                   ⠉⠁                                                                                     │
│   0│            ⢴⠄ ⠠⢴⠄⡄⢴⠄   ⠠⡦       ⠉⠁          ⠈⠉                                                                                                          │
│     10                                                                                                                                                    120│
╰ Bluefin · x 22 · y 3,100 · size 10 ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                                 ? help  q quit
```

### candles

```toml
[[source]]
id = "prices"
file = "data/prices.json"
refresh_every = "2s"

[[panel]]
title = "candles · ACME one-minute bars"
source = "prices"
kind = "candles"
label = "bars.ACME[].time | time"
open = "bars.ACME[].open"
high = "bars.ACME[].high"
low = "bars.ACME[].low"
close = "bars.ACME[].close"
format = "money"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ candles · ACME one-minute b╮
│$176.83 ▼ -$0.15 (-0.08%)  1│
│█▇▇▆▆▆▆▆▅▅▄▃▂▂▂▃▃▃▂▂▁▁▂▃▄▄▄▄│
╰ 19:07 · O $176.99 H $177 ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ candles · ACME one-minute bars ──────────────────────────╮
│$176.83 ▼ -$0.15 (-0.08%)  19:46                          │
│          ╷║┃┃┃                                   $180.53 │
│   ╷┃╷   ║║╵ ┃┃┃                                          │
│  ╷║┃┃┃║║║║   ┃┃┃  ╷╷                                     │
│ ╷║║  ╵╵║      ┃┃║║║┃┃                                    │
│╷║╵              ╵  ╵┃┃                                   │
│║║                    ┃             ║║║┃         ◀$176.83 │
│                      ┃┃           ╷║╵                    │
│                       ┃┃╷╷║┃║┃    ║║                     │
│                        ┃║║╵╵╵┃┃  ║║                      │
│                              ┃│┃║║               $173.77 │
│19:07                              19:46                  │
╰ 19:07 · O $176.99 H $177.32 L $176.55 C $177.09 (+0.06 ──╯




                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ candles · ACME one-minute bars ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│$176.83 ▼ -$0.15 (-0.08%)  19:46                                                                                                                              │
│                    ╷ ║ ┃ ┃ ┃                                                                                                                         $180.53 │
│      ╷ ┃ ╷       ║ ║ ╵   ┃ ┃ ┃                                                                                                                               │
│    ╷ ║ ┃ ┃ ┃ ║ ║ ║ ║       ┃ ┃ ┃     ╷ ╷                                                                                                                     │
│  ╷ ║ ║     ╵ ╵ ║             ┃ ┃ ║ ║ ║ ┃ ┃                                                                                                                   │
│╷ ║ ╵                             ╵     ╵ ┃ ┃                                                                                                                 │
│║ ║                                         ┃                           ║ ║ ║ ┃                                                                      ◀$176.83 │
│                                            ┃ ┃                       ╷ ║ ╵                                                                                   │
│                                              ┃ ┃ ╷ ╷ ║ ┃ ║ ┃         ║ ║                                                                                     │
│                                                ┃ ║ ║ ╵ ╵ ╵ ┃ ┃     ║ ║                                                                                       │
│                                                            ┃ │ ┃ ║ ║                                                                                 $173.77 │
│19:07                                                                      19:46                                                                              │
╰ 19:07 · O $176.99 H $177.32 L $176.55 C $177.09 (+0.06%) ────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                                 ? help  q quit
```

### bullet

```toml
[[source]]
id = "goals"
file = "data/goals.json"

[[panel]]
title = "bullet · quarter goals, % of plan"
source = "goals"
kind = "bullet"
label = "goals[].name"
value = "goals[].pct"
target = "goals[].target"
max = 120
bands = [70, 90]
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ bullet · quarter goals, % o╮
│Revenue █████▊░┃    87 / 100│
│New cu… ██████▉┃ 104 / 100 ✓│
╰ Revenue · 87 of target 1 ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ bullet · quarter goals, % of plan ───────────────────────╮
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒░░░┃░░░░            │
│Revenue       ███████████████████████▎░░░┃░░░░    87 / 100│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒░░░┃░░░░            │
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒░░░┃░░░░            │
│New customers ███████████████████████████┃░░░░ 104 / 100 ✓│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒░░░┃░░░░            │
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒░┃░░░░░░            │
│Retention     ████████████████████████▊┃░░░░░░     93 / 95│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒░┃░░░░░░            │
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒┃░░░░░░░            │
│Support SLA   ██████████████████▉▒▒▒▒▒┃░░░░░░░     71 / 90│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒┃░░░░░░░            │
╰ Revenue · 87 of target 100 (87%) ────────────────────────╯




                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ bullet · quarter goals, % of plan ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░┃░░░░░░░░░░░░░░░░░░░░░            │
│Revenue       ███████████████████████████████████████████████████████████████████████████████████████████████▊▒▒▒░░░░░░░░░░░┃░░░░░░░░░░░░░░░░░░░░░    87 / 100│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░┃░░░░░░░░░░░░░░░░░░░░░            │
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░┃░░░░░░░░░░░░░░░░░░░░░            │
│New customers ██████████████████████████████████████████████████████████████████████████████████████████████████████████████┃███▍░░░░░░░░░░░░░░░░░ 104 / 100 ✓│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░┃░░░░░░░░░░░░░░░░░░░░░            │
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░┃░░░░░░░░░░░░░░░░░░░░░░░░░░            │
│Retention     ██████████████████████████████████████████████████████████████████████████████████████████████████████▎░░┃░░░░░░░░░░░░░░░░░░░░░░░░░░     93 / 95│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░┃░░░░░░░░░░░░░░░░░░░░░░░░░░            │
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒┃░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░            │
│Support SLA   ██████████████████████████████████████████████████████████████████████████████▏▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒┃░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     71 / 90│
│              ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒┃░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░            │
╰ Revenue · 87 of target 100 (87%) ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                                 ? help  q quit
```

### waffle

```toml
[[source]]
id = "signups"
file = "data/signups.json"

[[panel]]
title = "waffle · signup share by plan"
source = "signups"
kind = "waffle"
group_by = "days[].plan"
value = "days[].n"
agg = "sum"
size = "medium"
```

30x6:

```text
● live · 2s  updated just now
╭ waffle · signup share by pl╮
│■■■■■■■■■■■■■■■■■■■●●●●●●●▲▲│
│■ Free              879  68%│
╰ Free · 879 (14 rows) ──────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ waffle · signup share by plan ───────────────────────────╮
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                       ■ Free  879  68%│
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                       ● Pro   310  24%│
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                       ▲ Team  111   9%│
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                       │
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                       │
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                       │
│■ ■ ■ ■ ■ ■ ■ ■ ● ●                                       │
│● ● ● ● ● ● ● ● ● ●                                       │
│● ● ● ● ● ● ● ● ● ●                                       │
│● ● ▲ ▲ ▲ ▲ ▲ ▲ ▲ ▲                                       │
╰ Free · 879 (14 rows) ────────────────────────────────────╯






                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ waffle · signup share by plan ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                                                                                                           ■ Free  879  68%│
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                                                                                                           ● Pro   310  24%│
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                                                                                                           ▲ Team  111   9%│
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                                                                                                                           │
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                                                                                                                           │
│■ ■ ■ ■ ■ ■ ■ ■ ■ ■                                                                                                                                           │
│■ ■ ■ ■ ■ ■ ■ ■ ● ●                                                                                                                                           │
│● ● ● ● ● ● ● ● ● ●                                                                                                                                           │
│● ● ● ● ● ● ● ● ● ●                                                                                                                                           │
│● ● ▲ ▲ ▲ ▲ ▲ ▲ ▲ ▲                                                                                                                                           │
╰ Free · 879 (14 rows) ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                                 ? help  q quit
```

### funnel

```toml
[[source]]
id = "funnel"
file = "data/funnel.json"

[[panel]]
title = "funnel · signup funnel"
source = "funnel"
kind = "funnel"
label = "steps[].step"
value = "steps[].people"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ funnel · signup funnel ────╮
│Visited 12.1k → 31% → Viewed│
│pricing 3,770 → 42% →       │
╰ Visited · 12,132 ──────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ funnel · signup funnel ──────────────────────────────────╮
│Visited        ██████████████████████████████ 12,132  100%│
│                           ↓ 31%                          │
│Viewed pricing           █████████             3,770   31%│
│                           ↓ 42%                          │
│Started signup              ████               1,568   13%│
│                           ↓ 72%                          │
│Verified email              ███                1,125    9%│
│                           ↓ 54%                          │
│Created proje…               ██                  610    5%│
│                           ↓ 18%                          │
│Paid                         █                   107    1%│
╰ Visited · 12,132 ────────────────────────────────────────╯





                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ funnel · signup funnel ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Visited         █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████ 12,132  100%│
│                                                                              ↓ 31%                                                                           │
│Viewed pricing                                              ████████████████████████████████████████                                               3,770   31%│
│                                                                              ↓ 42%                                                                           │
│Started signup                                                          █████████████████                                                          1,568   13%│
│                                                                              ↓ 72%                                                                           │
│Verified email                                                            ████████████                                                             1,125    9%│
│                                                                              ↓ 54%                                                                           │
│Created project                                                              ██████                                                                  610    5%│
│                                                                              ↓ 18%                                                                           │
│Paid                                                                            █                                                                    107    1%│
╰ Visited · 12,132 ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

























                                                                                                                                                 ? help  q quit
```

### treemap

```toml
[[source]]
id = "pipeline"
file = "data/pipeline.json"

[[panel]]
title = "treemap · pipeline value by stage"
source = "pipeline"
kind = "treemap"
group_by = "deals[].stage"
value = "deals[].amount"
agg = "sum"
format = "money"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ treemap · pipeline value by╮
│Negotiation $129.2k 37% ·   │
│Lead $101.8k 29% · Won      │
╰ Lead · $101,796.00 (4 ro ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ treemap · pipeline value by stage ───────────────────────╮
│╭Negotiation────────╮╭Lead───────────╮╭Won───────────────╮│
││                   ││               ││                  ││
││                   ││               ││                  ││
││                   ││               ││                  ││
││                   ││               │╰────────$54.9k 16%╯│
││                   ││               │╭Qualif…╮╭Demo─────╮│
││                   ││               ││       ││         ││
││                   ││               ││       ││         ││
││                   ││               ││       ││         ││
││                   ││               ││       │╰──$29k 8%╯│
│╰────────$129.2k 37%╯╰────$101.8k 29%╯╰───────╯▒▒▒▒▒▒▒▒▒▒▒│
│also: Qualified $30.5k · Proposal $6,079.00               │
╰ Lead · $101,796.00 (4 rows) ─────────────────────────────╯




                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ treemap · pipeline value by stage ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│╭Negotiation─────────────────────────────────────────────╮╭Lead────────────────────────────────────────╮╭Won────────────────────╮╭Qualified──╮╭Demo──────────╮│
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           ││              ││
││                                                        ││                                            ││                       ││           │╰───────$29k 8%╯│
││                                                        ││                                            ││                       ││           │╭Proposal──────╮│
│╰─────────────────────────────────────────────$129.2k 37%╯╰─────────────────────────────────$101.8k 29%╯╰─────────────$54.9k 16%╯╰──$30.5k 9%╯╰──$6,079.00 2%╯│
╰ Lead · $101,796.00 (4 rows) ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                                 ? help  q quit
```

### scorecard

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "scorecard · requests per second against a target of 150"
source = "metrics"
kind = "scorecard"
value = "series[].rps"
label = "series[].t | time"
target = 150
size = "medium"
```

30x6:

```text
● live · 2s  updated just now
╭ scorecard · requests per se╮
│150.1  ▲ +9.4 (+6.7%) vs 19:│
│▄▂▄▃▅▆▇▆▅▄▅▁▄█  100% of targ│
╰ 19:45 · 92.5 ──────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ scorecard · requests per second against a target of 150 ─╮
│▀█  █▀▀ █▀█   ▀█                                          │
│ █  ▀▀█ █ █    █                                     150.1│
│▀▀▀ ▀▀▀ ▀▀▀ ▀ ▀▀▀                                         │
│▲ +9.4 (+6.7%) vs 19:46                                   │
│┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈▂▁┈▂┈┈▂▁┈┈┈┈▄▄▂▄▃▅▆▇▆▅▃▅▁▄█│
│           ▂ ▃▂▃ ▆▁ ▃▄▄▅▃▁ ▄▇ ███▂█▇▅██▅▅▅▇███████████████│
│▅▁█▆█▁▃▅▄▁▂█▆███▅██▇██████████████████████████████████████│
│100% of target 150 ✓                                      │
╰ 19:45 · 92.5 ────────────────────────────────────────────╯








                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ scorecard · requests per second against a target of 150 ─────────────────────────────────────────────────────────────────────────────────────────────────────╮
│▀█  █▀▀ █▀█   ▀█                                                                                                                                              │
│ █  ▀▀█ █ █    █                                                                                                                                         150.1│
│▀▀▀ ▀▀▀ ▀▀▀ ▀ ▀▀▀                                                                                                                                             │
│▲ +9.4 (+6.7%) vs 19:46                                                                                                                                       │
│┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈▃▃▁▁┈┈▂▂┈┈┈┈▂▂▂▂┈┈┈┈┈┈┈┈▄▄▄▄▂▂▅▅▃▃▅▅▆▆▇▇▆▆▅▅▄▄▅▅▁▁▄▄██┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈│
│        ▁▁                ▃▃  ▄▄▃▃▄▄  ▆▆▂▂  ▃▃▅▅▅▅▅▅▃▃▁▁▁▁▅▅▇▇▁▁██████▂▂██▇▇▆▆████▆▆▆▆▅▅▇▇██████████████████████████████                                      │
│▁▁▁▁▆▆▂▂██▇▇██▂▂▄▄▆▆▅▅▃▃▃▃██▇▇██████▆▆██████████████████████████████████████████████████████████████████████████████████                                      │
│100% of target 150 ✓                                                                                                                                          │
╰ 19:45 · 92.5 ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                                 ? help  q quit
```

### multiples

```toml
[[source]]
id = "hosts"
file = "data/hosts.json"

[[panel]]
title = "multiples · CPU % by host"
source = "hosts"
kind = "multiples"
label = "samples[].t"
split_by = "samples[].host"
value = "samples[].cpu"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ multiples · CPU % by host ─╮
│web-1 33   web-2 40   …     │
│                            │
╰ web-1 · last 10:29 33 ·  ──╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ multiples · CPU % by host ───────────────────────────────╮
│web-1           33 web-2           40 api-1           50  │
│                        ▂              ▂▂▃▁ ▂▂▂▂ ▂▃▃▃▁▁▁  │
│▇▆▆▆▆▇▆█▆▇█▆▆█▆▄▇▆ █▆█▇▆█▇▇▆▇▇▆▆▇▆██▇ ██████████████████  │
│                                                          │
│api-2           47 db-1            66 cache-1         19  │
│▁▁ ▂▁▁▇▆█▇▅ ▂▁  ▁  ▃▃▄▅▄▄▂▁▃▄▄▃▃▃▄▅▄▃                     │
│██████████████████ ██████████████████ ▃▃▁▁▂▂▂▂▃▂▁▂▁▂▂▂▂▃  │
│                                                          │
╰ web-1 · last 10:29 33 · low 26 · high 47 ────────────────╯








                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ multiples · CPU % by host ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│web-1                  33 web-2                  40 api-1                  50 api-2                  47 db-1                   66 cache-1                19   │
│                                                                                           ▆▄█▆▂                  ▁▁          ▃                               │
│                          ▁    ▁      ▃             ▄ ▁▃▃▃▃▁▃▃▆▃ ▃▄▄▄▁▄▅▆▆▂▃▁ ▁ ▃▄▂▂▁▁▂ ▄▂▃█████ ▄▂▁ ▁  ▇▅█▅▅██▆▅████▄▂▆▇▇▆▆▆▇█▇▇                             │
│█▅▅▇▃▄▆▆▄▅▄▄▇▄▇▄▆▇▅▄▇▄▁▅▃ █▇▆▆██▇█▅▇▆▄█▅▆▃▆▅▅▄▆▄▇█▆ █▇██████████▇████████████ █████████▇███████████████ █████████████████████████                             │
│█████████████████████████ █████████████████████████ █████████████████████████ █████████████████████████ █████████████████████████ ▂▇▁▂▅▄▆▅▇▁▃▄▄▄▄▇▃▂▃▁▄▄▅▄▇   │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
╰ web-1 · last 10:29 33 · low 26 · high 47 ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                                 ? help  q quit
```

### image

```toml
[[panel]]
title = "image · a picture from a data URI"
kind = "image"
src = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAgCAIAAADbtmxLAAAA0klEQVR42u3RwQoBcRTF4fMk8xDWHkQTIVLTlAgZIjXRRIiU55I0SSRJEkmSZMNilsS/K3UWU9/61+le3Ic6FdwGYSq49qJUcOnEqeDcSlLByUlRwbFhUMHBNqlgX0tTwa6SoYJtKUcFm2KBCtZ5iwpW2TIVLNPVXzxc69UvQSzMmtjbNR5xE3PDlvmwxiPLYpaqC3xd4xGUMU04AoqDBGW4saaA4iBBGZNIW0BxkKCMsd4VUBwkKGMU6gsoDhKUoQV0KtCCOhXCC/kv81/mv+y/nqrVMypkVj30AAAAAElFTkSuQmCC"
label = 'alt ?? "A sunset, drawn by code"'
size = "medium"
```

30x6:

```text
● live · 2s  updated just now
╭ image · a picture from a da╮
│                            │
│A sunset, drawn by code · 48│
╰────────────────────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ image · a picture from a data URI ───────────────────────╮
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│A sunset, drawn by code · 48×32 · text                    │
╰──────────────────────────────────────────────────────────╯


                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ image · a picture from a data URI ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│A sunset, drawn by code · 48×32 · text                                                                                                                        │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






















                                                                                                                                                 ? help  q quit
```

<!-- end of captures -->
