# Gallery

Every panel kind, drawn on made-up data. Open it from any folder:

```sh
faceplate dash gallery                 # in a terminal, or a Rex pane
faceplate --print dash gallery         # once, as text
faceplate --json dash gallery          # once, as JSON for agents
```

The gallery shows each kind twice, at a third and at half of the screen. Under 70 columns every panel is full width. Its spec is `gallery/gallery.toml` and its data is `gallery/data/*.json`; both ship inside the binary, and `dash gallery` writes them to `~/.cache/faceplate/gallery/` before it opens.

## Live data

`gallery/sim.py` (Python 3, standard library) writes every feed the gallery and the recipes read. Each feed is a pure function of the clock, so two runs in the same second agree, and `SIM_NOW=<epoch seconds>` freezes it for tests.

```sh
python3 gallery/sim.py                  # list the feeds
python3 gallery/sim.py prices           # one feed as JSON
python3 gallery/sim.py --check          # the test
python3 gallery/sim.py --watch ~/.cache/faceplate/gallery/data   # the gallery moves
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
| motion | queues with a backlog and drain rate, a sync up and down, timers in seconds left, feature flags, a voice note that records |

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
 ◆ Gallery · eve…  ⟳ refresh
╭ kpi · requests per second ─╮
│            150.1           │
│                            │
╰────────────────────────────╯
  : commands  ? help  q quit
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












                                : commands  ? help  q quit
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
































                                                                                                                                    : commands  ? help  q quit
```

### gauge

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "gauge · p95 ms as a dial: lower is better, target 250 ms"
source = "metrics"
kind = "gauge"
value = "now.p95_ms"
max = 1000
target = "targets.p95_ms"
bands = [500, 300]
dial = true
format = "int"
suffix = " ms"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ gauge · p95 ms as a dial: l╮
│     570 ms of 1,000 ms     │
│ ██████┃███████▊▓▓▓▓▓▓▓▓▓▓▓ │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ gauge · p95 ms as a dial: lower is better, target 250 ms ╮
│                       ⢀⣠⣴⣶⣶⡆⢰⣶⡖⠢⢄⡀                       │
│                    ⢀⣤⡈⢿⣿⣿⠿⠿⠃⠘⢿   ⠈⠑⢤⡀                    │
│                   ⣠⣿⣿⣿⠄⠉     ⡜      ⠙⢄                   │
│                  ⣰⣿⣿⡟⠁⠁      ⡇       ⠈⢆                  │
│                 ⢰⣿⣿⡟        ⢸         ⠈⡆                 │
│                 ⢸⣿⣿⠃        ⡎          ⡇                 │
│                    570 ms of 1,000 ms                    │
│          57% · poor · 320 ms over target 250 ms          │
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ gauge · p95 ms as a dial: lower is better, target 250 ms ────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                         ⢀⣠⣴⣶⣶⡆⢰⣶⡖⠢⢄⡀                                                                         │
│                                                                      ⢀⣤⡈⢿⣿⣿⠿⠿⠃⠘⢿   ⠈⠑⢤⡀                                                                      │
│                                                                     ⣠⣿⣿⣿⠄⠉     ⡜      ⠙⢄                                                                     │
│                                                                    ⣰⣿⣿⡟⠁⠁      ⡇       ⠈⢆                                                                    │
│                                                                   ⢰⣿⣿⡟        ⢸         ⠈⡆                                                                   │
│                                                                   ⢸⣿⣿⠃        ⡎          ⡇                                                                   │
│                                                                      570 ms of 1,000 ms                                                                      │
│                                                            57% · poor · 320 ms over target 250 ms                                                            │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ bar · log lines by source ─╮
│worker ██████████████████ 23│
│+4 more                     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ bar · log lines by source ───────────────────────────────╮
│worker ████████████████████████████████████████████████ 23│
│cache  ███████████████████████                          11│
│db     ██████████████████▊                               9│
│auth   ██████████████▋                                   7│
│api    ██████████████▋                                   7│
╰──────────────────────────────────────────────────────────╯











                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ bar · log lines by source ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│worker ████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████ 23│
│cache  ██████████████████████████████████████████████████████████████████████▊                                                                              11│
│db     █████████████████████████████████████████████████████████▉                                                                                            9│
│auth   █████████████████████████████████████████████                                                                                                         7│
│api    █████████████████████████████████████████████                                                                                                         7│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯































                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ sparkline · errors per seco╮
│                           █│
│ ▅█  █   █▂▅▄   ▄▂ █ ▂     █│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ sparkline · errors per second ───────────────────────────╮
│                                                         █│
│                                                         █│
│    ▂                           ▂  ▂                     █│
│   ▅█    █                      █  █   █         █       █│
│   ██    █ ▅   ▅               ██  █   █ █▅   ▅  █       █│
│   ██▂ █ █ █  ██ ▅▂█     █   ▂ ██  █   ████   ██▂█ █     █│
╰──────────────────────────────────────────────────────────╯










                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ sparkline · errors per second ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                      ██                                      │
│                                                                                                                      ██                                      │
│            ▂▂                                                      ▂▂    ▂▂                                          ██                                      │
│          ▅▅██        ██                                            ██    ██      ██                  ██              ██                                      │
│          ████        ██  ▅▅      ▅▅                              ████    ██      ██  ██▅▅      ▅▅    ██              ██                                      │
│  ██      ████▂▂  ██  ██  ██    ████  ▅▅▂▂██          ██      ▂▂  ████    ██      ████████      ████▂▂██  ██          ██                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ pie · log levels ──────────╮
│█████████████████▓▓▓▓▓▓▒▒▒░░│
│█ info 61%  +3 more         │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ pie · log levels ────────────────────────────────────────╮
│    ⣀⣤⣤⣤⣤⣀                                                │
│  ⣴⣿⣿⠿⠿⠿⠿⣿⣿⣦   ● info                              35  61%│
│ ⣼⣿⡟⠁    ⠈⢻⣿⣧  ● debug                             12  21%│
│ ⣿⣿⡇  57  ⢸⣿⣿  ● warn                               5   9%│
│ ⢻⣿⣧⡀    ⢀⣼⣿⡟  ● error                              5   9%│
│  ⠻⣿⣿⣶⣶⣶⣶⣿⣿⠟                                              │
│    ⠉⠛⠛⠛⠛⠉                                                │
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ pie · log levels ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│    ⣀⣤⣤⣤⣤⣀                                                                                                                                                    │
│  ⣴⣿⣿⠿⠿⠿⠿⣿⣿⣦   ● info                                                                                                                                  35  61%│
│ ⣼⣿⡟⠁    ⠈⢻⣿⣧  ● debug                                                                                                                                 12  21%│
│ ⣿⣿⡇  57  ⢸⣿⣿  ● warn                                                                                                                                   5   9%│
│ ⢻⣿⣧⡀    ⢀⣼⣿⡟  ● error                                                                                                                                  5   9%│
│  ⠻⣿⣿⣶⣶⣶⣶⣿⣿⠟                                                                                                                                                  │
│    ⠉⠛⠛⠛⠛⠉                                                                                                                                                    │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ list · checklist ──────────╮
│• Read the brief        done│
│+9 more                     │
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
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
  { path = "agents[].last_line", title = "Last line", priority = 9 },
  { path = "agents[].cost_usd", title = "Cost", format = "money", meter = true },
]
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ table · agents ────────────╮
│research     ▲ blocked      │
│core         ◐ working      │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ table · agents ──────────────────────────────────────────╮
│Agent     State      Last line                        Cost│
│research  ▲ blocked  needs a merge from m…  ██████▍░ $0.60│
│core      ◐ working  writing docs/GALLERY…  █████▋░░ $0.53│
│motion    ▲ blocked  QUESTION.md: which c…  ████████ $0.75│
│charts    ◐ working  rendering at 60x20     ██████▌░ $0.61│
│agents    ◐ working  reading the brief      ████▊░░░ $0.44│
│recipes   ◐ working  running cargo test     ██████░░ $0.56│
│review    ○ idle     waiting for input      ██████▏░ $0.58│
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ table · agents ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Agent                   State                     Last line                                                                                               Cost│
│research                ▲ blocked                 needs a merge from main                                                                       ██████▍░ $0.60│
│core                    ◐ working                 writing docs/GALLERY.md                                                                       █████▋░░ $0.53│
│motion                  ▲ blocked                 QUESTION.md: which colour for warn?                                                           ████████ $0.75│
│charts                  ◐ working                 rendering at 60x20                                                                            ██████▌░ $0.61│
│agents                  ◐ working                 reading the brief                                                                             ████▊░░░ $0.44│
│recipes                 ◐ working                 running cargo test                                                                            ██████░░ $0.56│
│review                  ○ idle                    waiting for input                                                                             ██████▏░ $0.58│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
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

# Panels for people and agents working together (the agents lane).
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ text · log tail ───────────╮
│19:43:43 INFO  db     cache │
│warmed: 281 keys            │
╰────────────────────────────╯
  : commands  ? help  q quit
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
│19:43:59 INFO  worker cache warmed: 77 keys               │
│19:44:00 INFO  auth   user 4128 signed in                 │
│19:44:05 DEBUG cache  pool size 101                       │
│19:44:07 INFO  worker job 5668 finished                   │
│19:44:13 DEBUG worker retrying job 1522                   │
│19:44:14 INFO  worker GET /api/items 200 in 393ms         │
│19:44:16 INFO  cache  GET /api/items 200 in 5ms           │
│19:44:17 INFO  cache  user 6552 signed in                 │
│19:44:21 INFO  cache  user 9043 signed in                 │
│19:44:25 DEBUG api    pool size 5                         │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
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
│19:43:59 INFO  worker cache warmed: 77 keys                                                                                                                   │
│19:44:00 INFO  auth   user 4128 signed in                                                                                                                     │
│19:44:05 DEBUG cache  pool size 101                                                                                                                           │
│19:44:07 INFO  worker job 5668 finished                                                                                                                       │
│19:44:13 DEBUG worker retrying job 1522                                                                                                                       │
│19:44:14 INFO  worker GET /api/items 200 in 393ms                                                                                                             │
│19:44:16 INFO  cache  GET /api/items 200 in 5ms                                                                                                               │
│19:44:17 INFO  cache  user 6552 signed in                                                                                                                     │
│19:44:21 INFO  cache  user 9043 signed in                                                                                                                     │
│19:44:25 DEBUG api    pool size 5                                                                                                                             │
│19:44:26 WARN  cache  slow query took 176ms                                                                                                                   │
│19:44:27 DEBUG worker retrying job 7014                                                                                                                       │
│19:44:29 ERROR auth   timeout calling payments after 145ms                                                                                                    │
│19:44:31 DEBUG worker pool size 37                                                                                                                            │
│19:44:41 INFO  db     GET /api/items 200 in 154ms                                                                                                             │
│19:44:48 INFO  cache  GET /api/items 200 in 62ms                                                                                                              │
│19:44:49 ERROR worker timeout calling payments after 5ms                                                                                                      │
│19:44:52 INFO  db     GET /api/items 200 in 111ms                                                                                                             │
│19:44:53 INFO  db     user 4237 signed in                                                                                                                     │
│19:44:55 ERROR db     job 9729 failed: connection reset                                                                                                       │
│19:45:06 DEBUG worker pool size 228                                                                                                                           │
│19:45:07 INFO  worker job 8984 finished                                                                                                                       │
│19:45:10 INFO  db     GET /api/items 200 in 209ms                                                                                                             │
│19:45:23 WARN  worker slow query took 20ms                                                                                                                    │
│19:45:27 WARN  api    slow query took 62ms                                                                                                                    │
│19:45:29 WARN  auth   slow query took 506ms                                                                                                                   │
│19:45:31 INFO  db     cache warmed: 66 keys                                                                                                                   │
│19:45:33 INFO  worker GET /api/items 200 in 272ms                                                                                                             │
│19:45:34 INFO  worker cache warmed: 8 keys                                                                                                                    │
│19:45:35 INFO  worker cache warmed: 716 keys                                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
                                                                                                                                    : commands  ? help  q quit
```

### alert

```toml
[[source]]
id = "checks"
file = "data/checks.json"
refresh_every = "5s"

[[panel]]
title = "alert · the worst check"
source = "checks"
kind = "alert"
fields = { severity = "status", message = "name", since = "checked" }
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ alert · the worst check ───╮
│▲ DEGRADED  mail · for 0s   │
╰────────────────────────────╯

  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ alert · the worst check ─────────────────────────────────╮
│▲ DEGRADED  mail · for 0s                                 │
╰──────────────────────────────────────────────────────────╯















                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ alert · the worst check ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│▲ DEGRADED  mail · for 0s                                                                                                                                     │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



































                                                                                                                                    : commands  ? help  q quit
```

### agents

```toml
[[source]]
id = "agents"
file = "data/agents.json"
refresh_every = "2s"

[[panel]]
title = "agents · the board"
source = "agents"
kind = "agents"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ agents · the board ────────╮
│▲ blocked research     32s  │
│◐ working core         56s  │
╰────────────────────── 1/7 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ agents · the board ─────── ▲ 2 blocked · ◐ 4 working ────╮
│▲ blocked research     32s  needs a merge from main       │
│◐ working core         56s  writing docs/GALLERY.md       │
│▲ blocked motion       48s  QUESTION.md: which colour for…│
│◐ working charts       22s  rendering at 60x20            │
│◐ working agents        1m  reading the brief             │
│◐ working recipes       1m  running cargo test            │
│○ idle    review        1m  waiting for input             │
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ agents · the board ────────────────────────────────────────────────────────────────────────────────────── ▲ 2 blocked · ◐ 4 working · ○ 1 idle · 7 total ────╮
│▲ blocked research     32s  needs a merge from main                                                                                                           │
│◐ working core         56s  writing docs/GALLERY.md                                                                                                           │
│▲ blocked motion       48s  QUESTION.md: which colour for warn?                                                                                               │
│◐ working charts       22s  rendering at 60x20                                                                                                                │
│◐ working agents        1m  reading the brief                                                                                                                 │
│◐ working recipes       1m  running cargo test                                                                                                                │
│○ idle    review        1m  waiting for input                                                                                                                 │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### approvals

```toml
[[source]]
id = "approvals"
file = "data/approvals.json"
refresh_every = "5s"

[[panel]]
title = "approvals · waiting on you"
source = "approvals"
kind = "approvals"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ approvals · waiting on you ╮
│● low    Add label to 30 Li…│
│▲ medium Delete 14 stale pr…│
╰────────────────────── 3/3 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ approvals · waiting on you ─ 3 waiting · 1 high risk ────╮
│● low    Add label to 30 Linear issues agent:agents     3m│
│▲ medium Delete 14 stale preview depl…   deploy-bot    55s│
│✕ high   Raise ad budget to $300/day      agent:ads    10s│
╰──────────────────────────────────────────────────────────╯













                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ approvals · waiting on you ───────────────────────────────────────────────────────────────────────────────────────────────────── 3 waiting · 1 high risk ────╮
│● low    Add label to 30 Linear issues                                                                                                     agent:agents     3m│
│▲ medium Delete 14 stale preview deploys                                                                                                     deploy-bot    55s│
│✕ high   Raise ad budget to $300/day                                                                                                          agent:ads    10s│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

































                                                                                                                                    : commands  ? help  q quit
```

### tasks

```toml
[[source]]
id = "tasks"
file = "data/tasks.json"
refresh_every = "5s"

[[panel]]
title = "tasks · the plan"
source = "tasks"
kind = "tasks"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ tasks · the plan ──────────╮
│✓ Read the brief            │
│✓ Port the generators       │
╰───────────────────── 1/10 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ tasks · the plan ────────────── 7/10 done ███████░░░ ────╮
│✓ Read the brief                                   recipes│
│✓ Port the generators                                 core│
│✓ Add the kinds to spec.rs                          agents│
│✓ Draw at three sizes                               agents│
│✓ Write the render tests                            agents│
│✓ Gallery spec                                        core│
│✓ Docs entry                                        charts│
│◐ Merge main                                 doing  motion│
│○ Review on another model                           charts│
│○ Write REPORT.md                                   motion│
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ tasks · the plan ────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 7/10 done ███████░░░ ────╮
│✓ Read the brief                                                                                                                                       recipes│
│✓ Port the generators                                                                                                                                     core│
│✓ Add the kinds to spec.rs                                                                                                                              agents│
│✓ Draw at three sizes                                                                                                                                   agents│
│✓ Write the render tests                                                                                                                                agents│
│✓ Gallery spec                                                                                                                                            core│
│✓ Docs entry                                                                                                                                            charts│
│◐ Merge main                                                                                                                                     doing  motion│
│○ Review on another model                                                                                                                               charts│
│○ Write REPORT.md                                                                                                                                       motion│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
```

### jobprogress

```toml
[[source]]
id = "jobs"
file = "data/jobs.json"
refresh_every = "2s"

[[panel]]
title = "jobprogress · a build"
source = "jobs"
kind = "jobprogress"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ jobprogress · a build ─────╮
│◐ parse (2/6) running       │
│17% · ETA 2m                │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ jobprogress · a build ────────────────── step 2 of 6 ────╮
│✓ fetch sources        20s  done                          │
│◐ parse                 0s  running                       │
│○ evaluate panels           pending                       │
│○ render                    pending                       │
│○ snapshot tests            pending                       │
│○ publish                   pending                       │
│████████▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  17%│
│elapsed 20s · ETA ~2m 50s                                 │
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ jobprogress · a build ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── step 2 of 6 ────╮
│✓ fetch sources        20s  done                                                                                                                              │
│◐ parse                 0s  running                                                                                                                           │
│○ evaluate panels           pending                                                                                                                           │
│○ render                    pending                                                                                                                           │
│○ snapshot tests            pending                                                                                                                           │
│○ publish                   pending                                                                                                                           │
│█████████████████████████▌░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  17%│
│elapsed 20s · ETA ~2m 50s                                                                                                                                     │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
```

### checks

```toml
[[source]]
id = "checks"
file = "data/checks.json"
refresh_every = "5s"

[[panel]]
title = "checks · services"
source = "checks"
kind = "checks"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ checks · services ─────────╮
│● api    up       262ms     │
│● web    up       128ms     │
╰────────────────────── 1/8 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ checks · services ─────────────────────────── 7/8 up ────╮
│● api    up       262ms       ● web    up       128ms     │
│● db     up        36ms       ● queue  up       233ms     │
│● auth   up        20ms       ● search up       113ms     │
│● cdn    up       324ms       ▲ mail   degraded  20ms     │
╰──────────────────────────────────────────────────────────╯












                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ checks · services ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 7/8 up ────╮
│● api    up       262ms   ● web    up       128ms   ● db     up        36ms   ● queue  up       233ms   ● auth   up        20ms   ● search up       113ms     │
│● cdn    up       324ms   ▲ mail   degraded  20ms                                                                                                             │
│                                                                                                                                                              │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                    : commands  ? help  q quit
```

### log

```toml
[[source]]
id = "logs"
file = "data/logs.json"
refresh_every = "2s"

[[panel]]
title = "log · follows the newest line"
source = "logs"
kind = "log"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ log · follows the newest li╮
│19:46:32 INFO  GET /api/ite…│
│19:46:39 INFO  GET /api/ite…│
╰──────────────────── 57/57 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ log · follows the newest line ─ 57 lines · following ────╮
│19:45:44 DEBUG retrying job 6280                          │
│19:45:46 DEBUG pool size 404                              │
│19:45:48 INFO  user 9197 signed in                        │
│19:45:51 DEBUG retrying job 6726                          │
│19:45:52 INFO  GET /api/items 200 in 420ms                │
│19:45:53 INFO  user 5911 signed in                        │
│19:45:56 WARN  rate limit at 80% for key 1908             │
│19:45:58 INFO  user 3094 signed in                        │
│19:46:00 ERROR job 1286 failed: connection reset          │
│19:46:10 INFO  cache warmed: 52 keys                      │
│19:46:11 ERROR timeout calling payments after 656ms       │
│19:46:18 DEBUG retrying job 2486                          ┃
│19:46:25 INFO  user 5359 signed in                        ┃
│19:46:28 INFO  user 9018 signed in                        ┃
│19:46:32 INFO  GET /api/items 200 in 705ms                ┃
│19:46:39 INFO  GET /api/items 200 in 467ms                ┃
╰────────────────────────────────────────────────── 57/57 ─╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ log · follows the newest line ───────────────────────────────────────────────────────────────────────────────────────────────────── 57 lines · following ────╮
│19:44:48 INFO  GET /api/items 200 in 62ms                                                                                                                     │
│19:44:49 ERROR timeout calling payments after 5ms                                                                                                             │
│19:44:52 INFO  GET /api/items 200 in 111ms                                                                                                                    │
│19:44:53 INFO  user 4237 signed in                                                                                                                            │
│19:44:55 ERROR job 9729 failed: connection reset                                                                                                              │
│19:45:06 DEBUG pool size 228                                                                                                                                  │
│19:45:07 INFO  job 8984 finished                                                                                                                              │
│19:45:10 INFO  GET /api/items 200 in 209ms                                                                                                                    │
│19:45:23 WARN  slow query took 20ms                                                                                                                           │
│19:45:27 WARN  slow query took 62ms                                                                                                                           │
│19:45:29 WARN  slow query took 506ms                                                                                                                          │
│19:45:31 INFO  cache warmed: 66 keys                                                                                                                          │
│19:45:33 INFO  GET /api/items 200 in 272ms                                                                                                                    │
│19:45:34 INFO  cache warmed: 8 keys                                                                                                                           ┃
│19:45:35 INFO  cache warmed: 716 keys                                                                                                                         ┃
│19:45:36 INFO  job 5549 finished                                                                                                                              ┃
│19:45:37 INFO  user 8270 signed in                                                                                                                            ┃
│19:45:38 INFO  user 5515 signed in                                                                                                                            ┃
│19:45:39 INFO  GET /api/items 200 in 167ms                                                                                                                    ┃
│19:45:40 INFO  GET /api/items 200 in 6ms                                                                                                                      ┃
│19:45:44 DEBUG retrying job 6280                                                                                                                              ┃
│19:45:46 DEBUG pool size 404                                                                                                                                  ┃
│19:45:48 INFO  user 9197 signed in                                                                                                                            ┃
│19:45:51 DEBUG retrying job 6726                                                                                                                              ┃
│19:45:52 INFO  GET /api/items 200 in 420ms                                                                                                                    ┃
│19:45:53 INFO  user 5911 signed in                                                                                                                            ┃
│19:45:56 WARN  rate limit at 80% for key 1908                                                                                                                 ┃
│19:45:58 INFO  user 3094 signed in                                                                                                                            ┃
│19:46:00 ERROR job 1286 failed: connection reset                                                                                                              ┃
│19:46:10 INFO  cache warmed: 52 keys                                                                                                                          ┃
│19:46:11 ERROR timeout calling payments after 656ms                                                                                                           ┃
│19:46:18 DEBUG retrying job 2486                                                                                                                              ┃
│19:46:25 INFO  user 5359 signed in                                                                                                                            ┃
│19:46:28 INFO  user 9018 signed in                                                                                                                            ┃
│19:46:32 INFO  GET /api/items 200 in 705ms                                                                                                                    ┃
│19:46:39 INFO  GET /api/items 200 in 467ms                                                                                                                    ┃
╰────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 57/57 ─╯
                                                                                                                                    : commands  ? help  q quit
```

### feed

```toml
[[source]]
id = "events"
file = "data/events.json"
refresh_every = "5s"

[[panel]]
title = "feed · team activity"
source = "events"
kind = "feed"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ feed · team activity ──────╮
│Today                       │
│  19:46 raj        opened i…│
╰───────────────────── 1/25 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ feed · team activity ───────────────────── 25 events ────╮
│Today                                                     ┃
│  19:46 raj        opened incident INC-463                ┃
│  19:46 mei        opened incident INC-432                ┃
│  19:44 raj        new signup from the pricing page       ┃
│  19:42 kai        merged #337 into main                  ┃
│  19:41 raj        approved run #889                      ┃
│  19:40 deploy-bot opened incident INC-688                ┃
│  19:39 deploy-bot p95 over 250ms for 2m                  ┃
│  19:39 sam        p95 over 250ms for 2m                  ┃
│  19:38 ana        commented on #445                      ┃
│  19:36 ana        deployed web to production             │
│  19:34 ana        deployed web to production             │
│  19:33 deploy-bot approved run #571                      │
│  19:33 mei        p95 over 250ms for 2m                  │
│  19:32 ana        opened incident INC-230                │
│  19:31 mei        merged #889 into main                  │
╰─────────────────────────────────────────────────── 1/25 ─╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ feed · team activity ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 25 events ────╮
│Today                                                                                                                                                         │
│  19:46 raj        opened incident INC-463                                                                                                                    │
│  19:46 mei        opened incident INC-432                                                                                                                    │
│  19:44 raj        new signup from the pricing page                                                                                                           │
│  19:42 kai        merged #337 into main                                                                                                                      │
│  19:41 raj        approved run #889                                                                                                                          │
│  19:40 deploy-bot opened incident INC-688                                                                                                                    │
│  19:39 deploy-bot p95 over 250ms for 2m                                                                                                                      │
│  19:39 sam        p95 over 250ms for 2m                                                                                                                      │
│  19:38 ana        commented on #445                                                                                                                          │
│  19:36 ana        deployed web to production                                                                                                                 │
│  19:34 ana        deployed web to production                                                                                                                 │
│  19:33 deploy-bot approved run #571                                                                                                                          │
│  19:33 mei        p95 over 250ms for 2m                                                                                                                      │
│  19:32 ana        opened incident INC-230                                                                                                                    │
│  19:31 mei        merged #889 into main                                                                                                                      │
│  19:31 raj        opened incident INC-132                                                                                                                    │
│  19:30 kai        merged #919 into main                                                                                                                      │
│  19:28 sam        merged #422 into main                                                                                                                      │
│  19:28 raj        deployed web to production                                                                                                                 │
│  19:26 sam        approved run #624                                                                                                                          │
│  19:24 kai        p95 over 250ms for 2m                                                                                                                      │
│  19:23 agent:core deployed web to production                                                                                                                 │
│  19:23 sam        commented on #486                                                                                                                          │
│  19:22 raj        new signup from the pricing page                                                                                                           │
│  19:21 deploy-bot commented on #355                                                                                                                          │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯









                                                                                                                                    : commands  ? help  q quit
```

### kanban

```toml
[[source]]
id = "tasks"
file = "data/tasks.json"
refresh_every = "5s"

[[panel]]
title = "kanban · tasks by status"
source = "tasks"
kind = "kanban"
lanes = ["todo", "doing", "done"]
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ kanban · tasks by status ──╮
│todo 2 · doing 1 · done 7   │
│• Review on another … charts│
╰────────────────────── 1/2 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ kanban · tasks by status ────────────────────────────────╮
│todo 2             doing 1            done 7              │
│────────────────── ────────────────── ────────────────────│
│Review on another… Merge main         Read the brief      │
│  charts             motion             recipes           │
│Write REPORT.md                       Port the generators │
│  motion                                core              │
│                                      Add the kinds to sp…│
│                                        agents            │
│                                      Draw at three sizes │
│                                        agents            │
│                                      Write the render te…│
│                                        agents            │
│                                      Gallery spec        │
│                                        +1 more           │
╰──────────────────────────────────────────────────────────╯


                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ kanban · tasks by status ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│todo 2                                               doing 1                                              done 7                                              │
│──────────────────────────────────────────────────── ──────────────────────────────────────────────────── ────────────────────────────────────────────────────│
│Review on another model                              Merge main                                           Read the brief                                      │
│  charts                                               motion                                               recipes                                           │
│Write REPORT.md                                                                                           Port the generators                                 │
│  motion                                                                                                    core                                              │
│                                                                                                          Add the kinds to spec.rs                            │
│                                                                                                            agents                                            │
│                                                                                                          Draw at three sizes                                 │
│                                                                                                            agents                                            │
│                                                                                                          Write the render tests                              │
│                                                                                                            agents                                            │
│                                                                                                          Gallery spec                                        │
│                                                                                                            +1 more                                           │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






















                                                                                                                                    : commands  ? help  q quit
```

### clock

```toml
[[panel]]
title = "clock · here and elsewhere"
kind = "clock"
zones = ["UTC", "America/New_York", "Asia/Kolkata"]
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ clock · here and elsewhere ╮
│19:46:40 · Sat 5 Dec        │
│UTC 19:46  ·  New York 14:46│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ clock · here and elsewhere ──────────────────────────────╮
│                ▀█  █▀█   █ █ █▀▀   █ █ █▀█               │
│                 █  ▀▀█ : ▀▀█ █▀█ : ▀▀█ █ █               │
│                ▀▀▀ ▀▀▀     ▀ ▀▀▀     ▀ ▀▀▀               │
│                   19:46:40 · Sat 5 Dec                   │
│               UTC 19:46  ·  New York 14:46               │
│                     Kolkata 01:16 +1d                    │
╰──────────────────────────────────────────────────────────╯










                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ clock · here and elsewhere ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                  ▀█  █▀█   █ █ █▀▀   █ █ █▀█                                                                 │
│                                                                   █  ▀▀█ : ▀▀█ █▀█ : ▀▀█ █ █                                                                 │
│                                                                  ▀▀▀ ▀▀▀     ▀ ▀▀▀     ▀ ▀▀▀                                                                 │
│                                                                     19:46:40 · Sat 5 Dec                                                                     │
│                                                                 UTC 19:46  ·  New York 14:46                                                                 │
│                                                                       Kolkata 01:16 +1d                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






























                                                                                                                                    : commands  ? help  q quit
```

### diffstat

```toml
[[source]]
id = "diff"
file = "data/diff.json"
refresh_every = "10s"

[[panel]]
title = "diffstat · this branch"
source = "diff"
kind = "diffstat"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ diffstat · this branch ────╮
│src/dash/ui.rs     +263 −29 │
│src/dash/model.rs   +14 −37 │
╰────────────────────── 1/6 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ diffstat · this branch ──────────────────────────────────╮
│src/dash/ui.rs          +263 −29  ++++++++++++++++++++++−−│
│src/dash/model.rs        +14 −37  +−−−−                   │
│src/dash/spec.rs          +2  −1  +                       │
│docs/GALLERY.md          +90 −50  ++++++++−−−−            │
│gallery/sim.py           +15  −4  ++                      │
│recipes/ads.toml        +160 −77  ++++++++++++++−−−−−−    │
│6 files changed, +544 −198                                │
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ diffstat · this branch ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│src/dash/ui.rs                                                                                                              +263 −29  ++++++++++++++++++++++−−│
│src/dash/model.rs                                                                                                            +14 −37  +−−−−                   │
│src/dash/spec.rs                                                                                                              +2  −1  +                       │
│docs/GALLERY.md                                                                                                              +90 −50  ++++++++−−−−            │
│gallery/sim.py                                                                                                               +15  −4  ++                      │
│recipes/ads.toml                                                                                                            +160 −77  ++++++++++++++−−−−−−    │
│6 files changed, +544 −198                                                                                                                                    │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### thread

```toml
[[source]]
id = "thread"
file = "data/thread.json"
refresh_every = "5s"

[[panel]]
title = "thread · owner and agents"
source = "thread"
kind = "thread"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ thread · owner and agents ─╮
│agent:recipes · 19:46       │
││ Yes: watchlist, candles,  │
╰────────────────────── 2/2 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ thread · owner and agents ─────────────── 2 messages ────╮
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│───────────────────────── Today ──────────────────────────│
│owner · 19:46                                             │
││ Can you add a markets dashboard?                        │
│agent:recipes · 19:46                                     │
││ Yes: watchlist, candles, movers. Checking shapes now.   │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ thread · owner and agents ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 2 messages ────╮
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
│─────────────────────────────────────────────────────────────────────────── Today ────────────────────────────────────────────────────────────────────────────│
│owner · 19:46                                                                                                                                                 │
││ Can you add a markets dashboard?                                                                                                                            │
│agent:recipes · 19:46                                                                                                                                         │
││ Yes: watchlist, candles, movers. Checking shapes now.                                                                                                       │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### inspect

```toml
[[source]]
id = "fleet"
file = "data/fleet.json"
refresh_every = "2s"

[[panel]]
title = "inspect · the fleet file"
source = "fleet"
kind = "inspect"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ inspect · the fleet file ──╮
│▾ (root) {9 keys}           │
│    updated: "2026-12-05T19…│
╰───────────────────── 1/10 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ inspect · the fleet file ───────────────── 323 nodes ────╮
│▾ (root) {9 keys}                                         │
│    updated: "2026-12-05T19:46:40Z"                       │
│    budget_usd: 25                                        │
│    spent_usd: 4.07                                       │
│  ▸ agents [7]                                            │
│  ▸ counts {5 keys}                                       │
│  ▸ approvals [3]                                         │
│  ▸ tasks [10]                                            │
│  ▸ log [29]                                              │
│  ▸ quota [2]                                             │
│                                                          │
│                                                          │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ inspect · the fleet file ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 323 nodes ────╮
│▾ (root) {9 keys}                                                                                                                                             │
│    updated: "2026-12-05T19:46:40Z"                                                                                                                           │
│    budget_usd: 25                                                                                                                                            │
│    spent_usd: 4.07                                                                                                                                           │
│  ▸ agents [7]                                                                                                                                                │
│  ▸ counts {5 keys}                                                                                                                                           │
│  ▸ approvals [3]                                                                                                                                             │
│  ▸ tasks [10]                                                                                                                                                │
│  ▸ log [29]                                                                                                                                                  │
│  ▸ quota [2]                                                                                                                                                 │
│                                                                                                                                                              │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### needs

```toml
[[source]]
id = "agents"
file = "data/agents.json"
refresh_every = "2s"

[[panel]]
title = "needs · waiting on you"
source = "agents"
kind = "needs"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ needs · waiting on you ────╮
│▲ blocked motion · night · …│
│  QUESTION.md: which colour │
╰────────────────────── 1/2 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ needs · waiting on you ─────────────────── 2 waiting ────╮
│▲ blocked motion · night · waiting 48s                    │
│  QUESTION.md: which colour for warn?                     │
│                                                          │
│▲ blocked research · night · waiting 32s                  │
│  needs a merge from main                                 │
│                                                          │
│                                                          │
│                                                          │
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ needs · waiting on you ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 2 waiting ────╮
│▲ blocked motion · night · waiting 48s                                                                                                                        │
│  QUESTION.md: which colour for warn?                                                                                                                         │
│                                                                                                                                                              │
│▲ blocked research · night · waiting 32s                                                                                                                      │
│  needs a merge from main                                                                                                                                     │
│                                                                                                                                                              │
│                                                                                                                                                              │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
```

### calls

```toml
[[source]]
id = "calls"
file = "data/calls.json"
refresh_every = "5s"

[[panel]]
title = "calls · what the agent ran"
source = "calls"
kind = "calls"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ calls · what the agent ran ╮
│◐ Ran cargo test a…  running│
│  └ running 12 tests        │
╰────────────────────── 5/5 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ calls · what the agent ran ──── 5 calls · ✕ 1 failed ────╮
│✓ Ran rg -n "Via::" src                          ok · 0.1s│
│  └ … +2 lines                                            │
│    src/dash/library.rs:49:  via: Via::Connector(c),      ┃
│    src/dash/ui.rs:1815:  if let Via::Connector(_) = a.vi…┃
│    src/dash/ui.rs:1990:  Via::Exec => "a command".into(),┃
│✓ Edited src/dash/ui/agents.rs (+212 -18)        ok · 0.0s┃
│  └ (no output)                                           ┃
│✕ Ran cargo test                            exit 101 · 39s┃
│  └ … +4 lines                                            ┃
│        dash::ui::agents::tests::every_kind_renders       ┃
│                                                          ┃
│    test result: FAILED. 85 passed; 1 failed              ┃
│◐ Ran cargo test agents                      running · 12s┃
│  └ running 12 tests                                      ┃
│    test dash::collab::tests::needs_wait_oldest_first ...…┃
╰──────────────────────────────────────────────────── 5/5 ─╯

                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ calls · what the agent ran ──────────────────────────────────────────────────────────────────────────────────────────── 5 calls · ✕ 1 failed · following ────╮
│✓ Ran rg -n "Via::" src                                                                                                                              ok · 0.1s│
│  └ … +2 lines                                                                                                                                                │
│    src/dash/library.rs:49:  via: Via::Connector(c),                                                                                                          ┃
│    src/dash/ui.rs:1815:  if let Via::Connector(_) = a.via {                                                                                                  ┃
│    src/dash/ui.rs:1990:  Via::Exec => "a command".into(),                                                                                                    ┃
│✓ Edited src/dash/ui/agents.rs (+212 -18)                                                                                                            ok · 0.0s┃
│  └ (no output)                                                                                                                                               ┃
│✕ Ran cargo test                                                                                                                                exit 101 · 39s┃
│  └ … +4 lines                                                                                                                                                ┃
│        dash::ui::agents::tests::every_kind_renders                                                                                                           ┃
│                                                                                                                                                              ┃
│    test result: FAILED. 85 passed; 1 failed                                                                                                                  ┃
│◐ Ran cargo test agents                                                                                                                          running · 12s┃
│  └ running 12 tests                                                                                                                                          ┃
│    test dash::collab::tests::needs_wait_oldest_first ... ok                                                                                                  ┃
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 5/5 ─╯





















                                                                                                                                    : commands  ? help  q quit
```

### quota

```toml
[[source]]
id = "usage"
file = "data/usage.json"
refresh_every = "5s"

[[panel]]
title = "quota · context and limits"
source = "usage"
kind = "quota"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ quota · context and limits ╮
│context       62%           │
│5-hour limit  86% high      │
╰────────────────────── 1/5 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ quota · context and limits ──────────────────────────────╮
│context      ████████▋░░░░░  62%       124k of 200k tokens│
│5-hour limit ████████████░░  86% high  resets in 1h 13m   │
│weekly limit █████▊░░░░░░░░  41%       resets in 3d 12h   │
│spend        ██████████▎░░░  74%       $18.40 of $25.00   │
│cache reads                            1.2M tokens        │
╰──────────────────────────────────────────────────────────╯











                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ quota · context and limits ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│context      ██████████████▉░░░░░░░░░  62%       124k of 200k tokens                                                                                          │
│5-hour limit ████████████████████▋░░░  86% high  resets in 1h 13m                                                                                             │
│weekly limit █████████▉░░░░░░░░░░░░░░  41%       resets in 3d 12h                                                                                             │
│spend        █████████████████▋░░░░░░  74%       $18.40 of $25.00                                                                                             │
│cache reads                                      1.2M tokens                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯































                                                                                                                                    : commands  ? help  q quit
```

### diff

```toml
[[source]]
id = "patch"
file = "data/patch.json"
refresh_every = "10s"

[[panel]]
title = "diff · the change itself"
source = "patch"
kind = "diff"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ diff · the change itself ──╮
│src/clock.rs  +3 −2         │
│@@ -12,7 +12,8 @@ pub fn ti…│
╰───────────────────── 1/28 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ diff · the change itself ─── 3 hunks · 2 files +5 −3 ────╮
│src/clock.rs  +3 −2                                       ┃
│@@ -12,7 +12,8 @@ pub fn tick(now: i64) -> Frame {        ┃
│12 12       let step = now / 200;                         ┃
│13    -     let frame = FRAMES[step as usize % 8];        ┃
│   13 +     // Stepped, not smooth: one frame every 200 m…┃
│   14 +     let frame = FRAMES[(step % FRAMES.len() as i6…┃
│14 15       Frame {                                       ┃
│15 16           glyph: frame,                             ┃
│16 17           at: now,                                  ┃
│17 18       }                                             │
│18 19   }                                                 │
│@@ -40,6 +41,6 @@ impl Frame {                            │
│40 41       pub fn word(&self) -> &str {                  │
│41 42           match self.state {                        │
│42    -             State::Busy => "busy",                │
│   43 +             State::Busy => "working",             │
╰─────────────────────────────────────────────────── 1/28 ─╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ diff · the change itself ─────────────────────────────────────────────────────────────────────────────────────────────────────── 3 hunks · 2 files +5 −3 ────╮
│src/clock.rs  +3 −2                                                                                                                                           ┃
│@@ -12,7 +12,8 @@ pub fn tick(now: i64) -> Frame {                                                                                                            ┃
│12 12       let step = now / 200;                                                                                                                             ┃
│13    -     let frame = FRAMES[step as usize % 8];                                                                                                            ┃
│   13 +     // Stepped, not smooth: one frame every 200 ms.                                                                                                   ┃
│   14 +     let frame = FRAMES[(step % FRAMES.len() as i64) as usize];                                                                                        ┃
│14 15       Frame {                                                                                                                                           ┃
│15 16           glyph: frame,                                                                                                                                 ┃
│16 17           at: now,                                                                                                                                      ┃
│17 18       }                                                                                                                                                 ┃
│18 19   }                                                                                                                                                     ┃
│@@ -40,6 +41,6 @@ impl Frame {                                                                                                                                ┃
│40 41       pub fn word(&self) -> &str {                                                                                                                      ┃
│41 42           match self.state {                                                                                                                            ┃
│42    -             State::Busy => "busy",                                                                                                                    ┃
│   43 +             State::Busy => "working",                                                                                                                 ┃
│43 44               State::Free => "idle",                                                                                                                    ┃
│44 45           }                                                                                                                                             ┃
│45 46       }                                                                                                                                                 ┃
│                                                                                                                                                              ┃
│docs/MOTION.md  +2 −1                                                                                                                                         ┃
│@@ -1,4 +1,5 @@                                                                                                                                               ┃
│ 1  1   # Motion                                                                                                                                              ┃
│ 2  2                                                                                                                                                         ┃
│ 3    - -- spinners: smooth                                                                                                                                   ┃
│    3 + Spinners step every 200 ms.                                                                                                                           ┃
│    4 + Idle writes nothing.                                                                                                                                  ┃
│ 4  5   Reduced motion turns them off.                                                                                                                        ┃
╰─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── 1/28 ─╯








                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ histogram · p95 latency ove╮
│▁█▃▁▁▁▁▁▁▁                  │
│n 60 · p50 180 · …          │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ histogram · p95 latency over the last minute (ms) ───────╮
│n 60 · p50 180 · p90 202.8 · p99 569.7                    │
│46       46                                               │
│        ████                                              │
│        ████                                              │
│        ████  11                                          │
│    2   ████ ▂▂▂▂                                1        │
│ 0 ▂▂▂▂ ████ ████                               ▁▁▁▁      │
│   ────────┬─┬───────────────────────────────────┬───     │
│   100  150  200  250  300  350  400  450  500  550       │
╰──────────────────────────────────────────────────────────╯







                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ histogram · p95 latency over the last minute (ms) ───────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│n 60 · p50 180 · p90 202.8 · p99 569.7                                                                                                                        │
│46                      46                                                                                                                                    │
│                  ██████████████                                                                                                                              │
│                  ██████████████                                                                                                                              │
│                  ██████████████       11                                                                                                                     │
│         2        ██████████████ ▂▂▂▂▂▂▂▂▂▂▂▂▂▂                                                                                                 1             │
│ 0 ▂▂▂▂▂▂▂▂▂▂▂▂▂▂ ██████████████ ██████████████                                                                                           ▁▁▁▁▁▁▁▁▁▁▁▁▁▁      │
│   ────────────────────────┬──────┬────────────────────────────────────────────────────────────────────────────────────────────────────────────┬─────────     │
│   100            150            200            250            300            350            400            450            500            550         600     │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ stacked · signups by day an╮
│Sun 22 N… █████▓▓▒        67│
│Mon 23 N… ███████▓▓▒      86│
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ grouped · signups by weekda╮
│Mon Free 139 · Pro 42 · Team│
│Tue Free 137 · Pro 47 · Team│
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


















                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ line · p50 and p95 latency ╮
│▅▅▇▇█▅▂▁▁ p50 38.3 · +1     │
│                            │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ line · p50 and p95 latency with a 500 ms threshold ──────╮
│■ p50 38.3  ● p95 569.7                                   │
│600│                                                     ⢀│
│   │                                                     ●│
│   │⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒ 500 │
│   │                                                     ⡇│
│   │                                                     ⡇│
│   │                                                     ⡇│
│300│                                                     ⡇│
│   │                                                    ⢠⠃│
│   │⣀⢄⢠⠤⢄⡠⠤⠤⠤⠒⠤⣀⢠⠤⡀  ⣀   ⢀⠤⠤⢄⣀ ⣄   ⡀  ⢀⣀⡀⣀  ⡀           ⢸ │
│   │  ⠁         ⠁ ⠈⠑⠊ ⠉⠉⠉⠁    ⠙⠈⠒⠒⠉⠑⠊⠉⠁ ⠈ ⠉⠉⠘⠔⠒⠒⠒⠢⠔⠉⠉⠒⠒⠤⠼ │
│   │                                                      │
│   │ ⣀  ⢀⣀⡀   ⣀  ⢀⣀⣀⡀     ⢀⣀⡀⢀⡀⣀⣀⣀ ⡀⢀⡀⢀⣀⣀    ⡀⢀⡀⢀⣀  ⣀⣀⣀  ■│
│0  │⠉ ⠉⠉⠁ ⠈⠉⠉⠉ ⠉⠉⠁  ⠈⠉⠉⠉⠉⠉⠁ ⠈⠁⠈   ⠉⠈⠁⠈⠁  ⠉⠉⠉⠉⠈⠁⠈⠁ ⠉⠉   ⠉⠉⠉│
│   └──────────────────────────────────────────────────────│
│   19:45                                             19:46│
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ line · p50 and p95 latency with a 500 ms threshold ──────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│■ p50 38.3  ● p95 569.7                                                                                                                                       │
│600│                                                                                                                                                          │
│   │                                                                                                                                                         ●│
│   │                                                                                                                                                         ⢸│
│   │                                                                                                                                                         ⡎│
│   │⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒ 500 │
│   │                                                                                                                                                         ⡇│
│   │                                                                                                                                                        ⢀⠇│
│   │                                                                                                                                                        ⢸ │
│   │                                                                                                                                                        ⢸ │
│   │                                                                                                                                                        ⢸ │
│   │                                                                                                                                                        ⡎ │
│   │                                                                                                                                                        ⡇ │
│300│                                                                                                                                                        ⡇ │
│   │                                                                                                                                                       ⢀⠇ │
│   │                                                                                                                                                       ⢸  │
│   │                                                                                                                                                       ⢸  │
│   │  ⣀    ⣀⠤⠤⠤⢄⡀⢀⡠⠔⠒⠤⠤⠤⣀⣀⡠⠤⠤⠒⠒⠢⠤⠤⣀⣀    ⡠⠤⠒⠢⣀                     ⡠⠤⠤⠤⠤⠤⠤⣀⣀      ⡠⢢                                   ⢀                                    ⢸  │
│   │⠒⠉ ⠉⠒⠔⠊     ⠈⠁                  ⠉⠒⠔⠉     ⠑⠢⢄⣀⠤⠔⠒⠊⠉⠑⠢⠤⢄⣀⣀⣀⣀⣀⣀⡠⠊         ⠉⠑⠒⠤⣀⠔⠁ ⠑⡄   ⢀⡠⠤⠒⠉⠢⢄⢀⡠⠔⠢⠤⣀⡠⠔⠒⠊⠉⠑⠢⠤⠒⠉⠉⠑⠒⠢⢄⡠⠒⠁⠣⡀         ⢀⣀      ⢀⠔⠒⠤⠤⢄⣀⣀         ⡎  │
│   │                                                                                ⠈⠉⠉⠉⠁      ⠁                        ⠘⠤⠒⠉⠉⠉⠉⠉⠉⠉⠁ ⠉⠒⠤⠤⠤⠊⠁       ⠉⠑⠢⢄⣀⡠⠤⠤⣀⡇  │
│   │                                                                                                                                                          │
│   │                                                                                                                                                          │
│   │                                                                                                                                                          │
│   │                                                                                                                                                         ■│
│   │⠒⠊⠉⠉⠒⠒⠒⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠒⠒⠊⠉⠉⠒⠒⠊⠉⠉⠉⠉⠉⠒⠒⠊⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠒⠒⠊⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠑⠒⠒⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠒⠒⠊⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠒⠒⠊⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠒⠒⠊⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠑⠒⠒⠒⠒⠒⠒│
│0  │                                                                                                                                                          │
│   └──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────│
│   19:45                                                                                                                                                 19:46│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯








                                                                                                                                    : commands  ? help  q quit
```

### area

```toml
[[source]]
id = "visitors"
file = "data/visitors.json"

[[panel]]
id = "visitors_area"
title = "area · visitors by device, with a range toggle"
source = "visitors"
kind = "area"
label = "days[].date | day"
series = ["days[].desktop", "days[].mobile"]
ranges = ["7d", "30d", "90d"]
range_by = "days[].date"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ area · visitors by device, ╮
│■ desktop ▁▇▆▇▆▅▃▁▆▅▅▅█▂ 176│
│● mobile  ▅▅▅▄▃▁██▃▅▄▂▆▆ 239│
╰ last 90 days ──────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ area · visitors by device, with a range toggle ──‹[90d]›─╮
│■ desktop 176  ● mobile 239                               │
│800┤                                                      │
│                   ⠐                                      │
│                    ⡃                        ⢀     ⣀     ⡀│
│             ⡀⡀⡀  ⡀ ⡂ ⢀⡠⡀⡄⢀⡀ ⡄⠠⣀⡈⡂ ⣀ ⡔⡂⢀⡀⡂⡢ ⡊⡀⡂⣄⡐⣂⡂⡂⣂⡄⡄⡒⡀●│
│400┤⡤⡂⡌⡃⡄⡀⡋⡠⡂⡂⡂⡂⡂⡒⡢⡃⡂⡐⡃⡂⡒⡊⡂⡂⡀⡂⡂⡂⡂⡂⡃⡂⡂⡂⡂⡂⡂⡂⡂⡃⡂⡂⡂⡂⡂⡂⡂⣂⡂⡂⡂⡂⡂⡂│
│    ⡂⣂⡂⡂⡂⡂⣂⡂⡂⡢⡦⡂⡂⡂⡪⡮⡆⡂⡶⡂⡂⡢⡢⡢⡂⡢⡂⡦⡂⡢⡢⣆⡂⡂⡢⡂⡂⡢⡢⡂⡢⡂⡪⡢⡪⡂⡮⡫⡣⡂⡢⡢⡪⡂│
│    ⡪⡪⡫⡢⡪⡣⡪⡲⡪⡪⡪⡢⡦⡪⡪⡪⡪⡪⡪⡪⡢⡪⡪⡪⡶⡪⡪⡪⡪⡪⡪⡪⡢⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡲⡪⡪⡪⡢⡪⡪⡪■│
│  0┤⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪│
│    Mon 7 Sep                                    Sat 5 Dec│
╰ last 90 days · total 38,531 · no full 90d before ────────╯






                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ area · visitors by device, with a range toggle ───────────────────────────────────────────────────────────────────────────────────────────── 7d · 30d ·[90d]─╮
│■ desktop 176  ● mobile 239                                                                                                                                   │
│800┤                                             ⡀                                                                                                            │
│                                             ⢀   ⡂                                                                                                            │
│                                             ⡂⡄ ⡂⡂⡂                                                                    ⢀   ⡀             ⡀⡀⣀⣀               ⡀ │
│                              ⣀⡀⡀⡀⡀⣄         ⡂⡒ ⡂⡂⡊⣀     ⢀⡀⡀⡤⣄  ⡠⡀   ⡔⡠⡀  ⡠⡠⡄  ⢀⡄⡀⣀⣀⡔⡋⡂⡒⡀⣀  ⡄⣀⣀⡀  ⡀⡀⡂⡂⡂⡀  ⣀⡠⡄⡠⡐⡂⡂⡒⡠⡀  ⡀⡂⡃⡀⡊⡂⡓⡊⡂⡢ ⡠⡀⡒⡒⡒⣄⢀⡂⡂⡂⡂⡂⡊⡂⡀ ⡀⡂⡠⡄⡐⡊⡒⡠⡄⡐⡂⡂●│
│400┤⡤⡤⡐⡊⡢⡀⡐⡋⡋⡓⡠⡤⡄⣀⣀⣀⡄⡊⡋⡒⡠⡤⡐⡂⡃⡂⡂⡂⡂⡂⡂⡂⡊⡂⡂⡢⡀⡀⡃⡂⡂⡪⡆⡃⡂⡂⡂⡂⡒⡀⡐⡊⡂⡂⡂⡂⡂⡂⡓⡂⡂⡊⡒⡒⡂⡂⡂⡂⡓⡀⡂⡂⡂⡊⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡋⡂⡂⡂⡂⡂⡊⡊⡂⡂⡂⡂⡂⡂⡂⡃⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡊⡃⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡃⡂⡂⡂⡂⣂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⣂⡂⡂│
│    ⡂⡂⡂⡦⣂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⡂⣂⡂⡂⡂⡂⣂⡂⣂⡂⡦⡢⡆⡦⣆⡂⡂⡂⡂⡂⡂⡂⣂⡪⡪⡪⡢⡪⡲⡂⡂⡂⡂⣂⡢⡢⡲⡢⡆⡂⡂⡂⡂⡶⡢⡂⣂⡢⡢⡢⡂⡂⡂⡂⣂⡦⡆⡂⣂⡂⡢⡦⡢⣆⡂⡂⡂⡢⡢⡢⡢⡳⣆⣂⡂⡂⡂⡂⡂⡢⡢⡢⡦⡂⡂⡦⡢⡂⡂⣂⡂⡲⡢⡢⡂⣂⡂⡶⡪⡂⡂⡂⣂⡶⡫⡣⡢⡂⡦⡢⡫⡣⡂⡂⡂⡦⡪⡫⡪⡪⡪⡲⡢⣆⡂⡂⡂⡢⡲⡲⡢⡦⡢⡢⡪⡲⡂│
│    ⡢⡫⡪⡪⡪⡫⡪⡪⡢⡦⡦⡢⡫⡫⡫⡢⡫⡪⡪⡪⡢⡲⡢⡪⡪⡪⡪⡪⡪⡪⡪⡪⡣⡢⡆⡲⡪⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡫⡪⡪⡪⡪⡪⡪⡪⡪⡢⡢⡦⡪⡪⡪⡪⡪⡪⡪⡪⡪⡲⡦⡲⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡲⡢⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡲⡢⡫⡪⡪⡪⡪⡪⡪⡪⡪⡪⡢⡲⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡲⡢⡪⡪⡪⡪⡪⡪⡪⡪⡪■│
│  0┤⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪⡪│
│    Mon 7 Sep                                                                                                                                        Sat 5 Dec│
╰ last 90 days · total 38,531 · no full 90d before · 7d 3,255 · 30d 13,910 ────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
```

### metric_tabs

```toml
[[source]]
id = "visitors"
file = "data/visitors.json"

[[panel]]
title = "metric_tabs · desktop or mobile on the area above"
kind = "metric_tabs"
drives = "visitors_area"
cards = [
  { series = "desktop", title = "Desktop" },
  { series = "mobile", title = "Mobile" },
  { series = "mobile", title = "Busiest mobile day", agg = "max" },
]
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ metric_tabs · desktop or mo╮
│▌[Desktop]            20,596│
│  Mobile              17,935│
╰ Desktop · 20,596 ──────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ metric_tabs · desktop or mobile on the area above ───────╮
│ [Desktop]         │ Mobile           │ Busiest mobile…   │
│  20,596           │ 17,935           │ 426               │
│ ━━━━━━━━━━━━━━━━━                                        │
╰ Desktop · 20,596 · last 90 days ─────────────────────────╯













                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ metric_tabs · desktop or mobile on the area above ───────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ [Desktop]                                          │ Mobile                                            │ Busiest mobile day                                  │
│  20,596                                            │ 17,935                                            │ 426                                                 │
│ ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━                                                                                                           │
╰ Desktop · 20,596 · last 90 days ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

































                                                                                                                                    : commands  ? help  q quit
```

### tab_group

```toml
[[panel]]
title = "tab_group · a proposal's outline, past work and people"
kind = "tab_group"
panels = ["proposal_outline", "proposal_past", "proposal_people"]
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭‹[Outline 16]› +2───────────╮
│Cover page                  │
│Table of contents           │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭[Outline 16]· Past performance 3 · Key personnel 2 ───────╮
│Header              Status       Pages  Target  Reviewer  │
│Cover page          In progress      1       1  ana       │
│Table of contents   Not started      0       2  tom       │
│Executive summary   Not started      0       4  raj       │
│Technical approach  Not started      0      12  raj       │
│Design              Not started      0       8  ana       │
│Capabilities        Done             6       6  ana       │
│Integration with …  Done             7       7  ana       │
│What sets us apart  Done             3       3  mei       │
│Services we offer   Done             9       9  raj       │
│Rollout plan        In progress      2       5  tom       │
│Risks and how we …  Not started      0       4  tom       │
│Pricing             In progress      2       3  ana       │
│Team and staffing   Not started      0       4  tom       │
│Timeline            Done             2       2  tom       │
│Support after lau…  Not started      0       3  unassigned│
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭[Outline 16]· Past performance 3 · Key personnel 2 ───────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Header                                                                                Status                         Pages  Target  Reviewer                  │
│Cover page                                                                            In progress                        1       1  ana                       │
│Table of contents                                                                     Not started                        0       2  tom                       │
│Executive summary                                                                     Not started                        0       4  raj                       │
│Technical approach                                                                    Not started                        0      12  raj                       │
│Design                                                                                Not started                        0       8  ana                       │
│Capabilities                                                                          Done                               6       6  ana                       │
│Integration with current systems                                                      Done                               7       7  ana                       │
│What sets us apart                                                                    Done                               3       3  mei                       │
│Services we offer                                                                     Done                               9       9  raj                       │
│Rollout plan                                                                          In progress                        2       5  tom                       │
│Risks and how we handle them                                                          Not started                        0       4  tom                       │
│Pricing                                                                               In progress                        2       3  ana                       │
│Team and staffing                                                                     Not started                        0       4  tom                       │
│Timeline                                                                              Done                               2       2  tom                       │
│Support after launch                                                                  Not started                        0       3  unassigned                │
│Appendix                                                                              Not started                        0      10  mei                       │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



















                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ heatmap · activity by hour ╮
│░░░░░░░░▓█▓█▓▓▓█████░░░░    │
│max 39 at 16 · Tue          │
╰────────────────────────────╯
  : commands  ? help  q quit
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
│· 0  ░ ≤9  ▒ ≤19  ▓ ≤29  █ ≤39   max 39 at 16 · Tue       │
╰──────────────────────────────────────────────────────────╯







                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ calendar · daily activity ─╮
│·▓·█░·░·░·▒░░·▓▓▒·····░▓·▓░·│
│554 total · …               │
╰────────────────────────────╯
  : commands  ? help  q quit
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
│554 total · 100 of 182 days active · …                    │
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ scatter · deals by days ope╮
│22 points · x 19–111        │
│y 1,000–95.6k · r 0.95      │
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ candles · ACME one-minute b╮
│$176.83 ▼ -$0.15 (-0.08%)  1│
│█▇▇▆▆▆▆▆▅▅▄▃▂▂▂▃▃▃▂▂▁▁▂▃▄▄▄▄│
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ bullet · quarter goals, % o╮
│Revenue █████▊░┃    87 / 100│
│New cu… ██████▉┃ 104 / 100 ✓│
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ waffle · signup share by pl╮
│■■■■■■■■■■■■■■■■■■■●●●●●●●▲▲│
│■ Free              879  68%│
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ funnel · signup funnel ────╮
│Visited 12.1k               │
│→ 31% → Viewed pri… 3,770 +4│
╰────────────────────────────╯
  : commands  ? help  q quit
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
│Verified email              ███                1,125  9.3%│
│                           ↓ 54%                          │
│Created proje…               ██                  610  5.0%│
│                           ↓ 18%                          │
│Paid                         █                   107  0.9%│
╰──────────────────────────────────────────────────────────╯





                                : commands  ? help  q quit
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
│Verified email                                                            ████████████                                                             1,125  9.3%│
│                                                                              ↓ 54%                                                                           │
│Created project                                                              ██████                                                                  610  5.0%│
│                                                                              ↓ 18%                                                                           │
│Paid                                                                            █                                                                    107  0.9%│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ treemap · pipeline value by╮
│Negotiation $129.2k 37%     │
│Lead $101.8k 29% · +4       │
╰────────────────────────────╯
  : commands  ? help  q quit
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
│also: Qualified $30.5k 9% · Proposal $6,079.00 2%         │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ scorecard · requests per se╮
│150.1  ▲ +9.4 (+6.7%) vs 19:│
│▄▂▄▃▅▆▇▆▅▄▅▁▄█  100% of targ│
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ multiples · CPU % by host ─╮
│web-1 33   web-2 40   …     │
│                            │
╰────────────────────────────╯
  : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
```

### agenda

```toml
[[source]]
id = "meetings"
file = "data/meetings.json"

[[panel]]
title = "agenda · this month and what is next"
source = "meetings"
kind = "agenda"
label = "meetings[].title"
value = "meetings[].start"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ agenda · this month and wha╮
│Today  09:00    Stand-up    │
│next: Deploy window · …     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ agenda · this month and what is next ────────────────────╮
│   December 2026      Today           09:00    Stand-up   │
│Mo Tu We Th Fr Sa Su                  21:00    Deploy win…│
│    1  2• 3  4• 5• 6  Mon 7 Dec       09:30    Planning   │
│ 7• 8  9•10 11•12 13                  14:00    Design rev…│
│14 15•16 17 18 19 20  Wed 9 Dec       all day  Release no…│
│21•22 23 24 25 26 27  Fri 11 Dec      16:00    Release 0.9│
│28 29 30 31           Tue 15 Dec      10:00    Quarterly …│
│                      Mon 21 Dec      all day  Holiday fr…│
│                      Tue 5 Jan 2027  09:00    Kickoff    │
│next: Deploy window · Today 21:00 · in 1h 13m             │
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ agenda · this month and what is next ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│   December 2026      Today           09:00    Stand-up                                                                                                       │
│Mo Tu We Th Fr Sa Su                  21:00    Deploy window                                                                                                  │
│    1  2• 3  4• 5• 6  Mon 7 Dec       09:30    Planning                                                                                                       │
│ 7• 8  9•10 11•12 13                  14:00    Design review                                                                                                  │
│14 15•16 17 18 19 20  Wed 9 Dec       all day  Release notes due                                                                                              │
│21•22 23 24 25 26 27  Fri 11 Dec      16:00    Release 0.9                                                                                                    │
│28 29 30 31           Tue 15 Dec      10:00    Quarterly review                                                                                               │
│                      Mon 21 Dec      all day  Holiday freeze starts                                                                                          │
│                      Tue 5 Jan 2027  09:00    Kickoff                                                                                                        │
│next: Deploy window · Today 21:00 · in 1h 13m                                                                                                                 │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
```

### timeline

```toml
[[source]]
id = "trace"
file = "data/trace.json"

[[panel]]
title = "timeline · one request's trace as a waterfall"
source = "trace"
kind = "timeline"
suffix = " ms"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ timeline · one request's tr╮
│  GET /api… 412 ms █████████│
│✕     pric…  47 ms       ▐▋ │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ timeline · one request's trace as a waterfall ───────────╮
│                             0 ms          200 ms         │
│  GET /api/orders     412 ms █████████████████████████████│
│    auth.check         18 ms █▌                           │
│    orders.list       328 ms  ▐██████████████████████▊    │
│✓     cache.get         5 ms   ▏                          │
│      db.query orders 208 ms   ▐██████████████            │
│      db.query items   57 ms                  ████▏       │
│✕     pricing.quote    47 ms                      ▐██▋    │
│        retry          27 ms                       ▐█▍    │
│    render json        46 ms                          ███▎│
│9 spans · 412 ms · ✕ 1 failed                             │
╰──────────────────────────────────────────────────────────╯





                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ timeline · one request's trace as a waterfall ───────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                             0 ms            50 ms          100 ms          150 ms          200 ms         250 ms          300 ms          350 ms             │
│  GET /api/orders     412 ms █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████│
│    auth.check         18 ms  █████▋                                                                                                                          │
│    orders.list       328 ms        ▐██████████████████████████████████████████████████████████████████████████████████████████████████████▎                  │
│✓     cache.get         5 ms         █▊                                                                                                                       │
│      db.query orders 208 ms           ▐████████████████████████████████████████████████████████████████▌                                                     │
│      db.query items   57 ms                                                                             ▐█████████████████▎                                  │
│✕     pricing.quote    47 ms                                                                                               ▐██████████████▎                   │
│        retry          27 ms                                                                                                     ████████▋                    │
│    render json        46 ms                                                                                                                ██████████████▌   │
│9 spans · 412 ms · longest GET /api/orders 412 ms · ✕ 1 failed                                                                                                │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

























                                                                                                                                    : commands  ? help  q quit
```

### uptime

```toml
[[source]]
id = "status"
file = "data/status.json"

[[panel]]
title = "uptime · 90 days per service"
source = "status"
kind = "uptime"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ uptime · 90 days per servic╮
│api    ███████▄███▄█ 99.96% │
│web    ████████████▁ 99.89% │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ uptime · 90 days per service ────────────────────────────╮
│api    ████████████████▄████████▄████ 99.96% · 90d        │
│web    ████████████████████████████▁█ 99.89% · 90d        │
│worker ████████████████████▒█████████ 99.99% · 90d        │
│search ··········█████████████████▄██ 99.98% · 90d        │
│       90d ago                    now                     │
╰──────────────────────────────────────────────────────────╯











                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ uptime · 90 days per service ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│api    ████████████████████████████████████████████████▄████████████████████████████▄████████████ 99.96% · 90d                                                │
│web    █████████████████████████████████████████████████████████████████████████████████████▄▁███ 99.89% · 90d                                                │
│worker ██████████████████████████████████████████████████████████████▒███████████████████████████ 99.99% · 90d                                                │
│search ······························███████████████████████████████████████████████████▄████████ 99.98% · 90d                                                │
│       90d ago                                                                                now                                                             │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯































                                                                                                                                    : commands  ? help  q quit
```

### map

```toml
[[source]]
id = "regions"
file = "data/regions.json"

[[panel]]
title = "map · p95 latency by edge region"
source = "regions"
kind = "map"
fields = { value = "p95_ms" }
suffix = " ms"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ map · p95 latency by edge r╮
│✕ Sydney 142 ms             │
│● Johannesburg 131 ms       │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ map · p95 latency by edge region ────────────────────────╮
│         ⢀⣀⣄⢤⣠⣐⣶⣾⢬⡲⡐ ⠂⠊ ⠐⣡⠔    ⣤⣤⠠ ⠠⠠⠄⠠⣂   ⠠⣦⣄ ⡀   ⡀      │
│⢄⢀⣀⡠⠂⠄⠤⠤⠄⣯⣿⣻⣷⣛⢟⣧⠷⣢⣄⡈⣲  ⡠⠴⢟⡀⠐   ⡠⠠⠤⣄⢀⡀⣒⢅⢴⣐⢴⠎⠁  ⠉⠁⠈⠒⠘⠋⠋⠂⠠⠠⠄⠠│
│⠉⠁⠱⣁⣄⠤⠤⣤ ⠉⠒⡲⣤⡨⡚⠛⠺⠱⡻⡀⠈⠦⠎  ⠙⠈⢀⡠⠠⣖⢑⢼⠠⠈⠉⠁              ⡀⠠⢠⠢⡆⠄⠋│
│⠐⠒⠃⠁   ⠐⠳⡄  ⠈⢧⣄London 41 ms ●⡤● Frankfurt 38 ms   ⠈⡪ ⠠⠈ ⠐⠂│
│         ⡂●   ⠐⠛● Virginia 52 ms⢢⡬⠍⠇⢘⢥⠘ ⠈⠎     ⢀⢄⡐⢀⠬⠂     │
│         ⠈⢂⠄ ⢀⢀⢄⠊          ⠄⠁⠈⠐ ⠭⠁⡍ ⢀  Tokyo 66 ms ●      │
│   ⠠⡄      ⠃⢄⠡⡀⠤⠕⣀⡀       ⠌       ⠘⡀ ⠑⡆⠂● Mumbai 97 ms    │
│             ⠈⠊⢥⣈⠨⢀⡀      ⠡        ⠲⠠⠅  ⠈⣠⠁ ⢑⣀⡁⢀⢗⡀        │
│              ⡀ ⠌   ⢂      ⠁⠂Singapore 71 ms ●⡀⢊⠈⢁        │
│                ⠂    ⠁⠁⠄      ⠐   ⠁⠄         ⠉⠆⠅  ⠁⢬⠠⡀    │
│ ⠃              ⠐⢀    ⠐       ⢀⠁   ⠅⣜           ⠠⠒⠉⠄⠄  ⡀ ⠠│
│    São Paulo 118 ms ●⠁          ● Johannesburg 131 ms    │
│                 ⠌ ⠠⠘          ⠈⠄⠂    Sydney 142 ms ✕⠄  ⢐⡄│
│                 ⡅⠔⠁                                ⠋  ⠠⠚ │
│                 ⠹⠄⠈                                      │
│10 places · highest Sydney 142 ms · ✕ 1 down              │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ map · p95 latency by edge region ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                         ⢀⢀⢀⡀⣀⣄⣀⢠⣠⢠⣠⣤⣶⣔⣖⣲⣴⠶⠌⣁⢬⣠⢡⢡⢷⠗⠒⠐⠐ ⠒⠐⠐⠒⠐⠁⠈⠁⠈ ⠂⠐⠃⠒⢒⣤⠤⠂⠒         ⠠⢠⣤⣤⡤⣤⣄⠤       ⠠⠤⠴⠤     ⢀⢀         ⠠⠤⠲⠠⢠⣤⢀⣄⡀⢀                              │
│⡤⡄    ⡀⣀⠤⠤⠄⠤⠄⠄⡀⣀⣀⡀⣀⣀⣀⡀⣠⢤⢶⣝⢾⢿⣿⡻⡛⣻⣛⡆⣟⣷⣻⣿⢟⣻⡮⢛⣘⡺⣓⣲⡠⠤⢨⣁⠁⠁⠁⠉⠲⣦⣠        ⣀⢀⠤⣶⡞⠓               ⡀⡀⠄⡠⠠⠄⣠⣀⢀   ⡀⡀ ⠰⣖⡷⣕⣈⢀⡁⣬⡓⢴⣰⠤⠠⠲ ⠒⠉⠁⠈⠈⠁⠁⠁ ⠈⠐⠃⠛⠐⠐⠂⠐⠐⠐⠦⠤⠠⠌⠝⠞⠒⠉⠉⠭⠠ ⠠⢠⣀⢀⢀⡀⣀⢀⢀ ⣤│
│⠚⠒⠛⠺⠶⢆⣿⣿⡷   ⣀⡀⣀⡀⣀⡀          ⠈⠁⠈⠉ ⠉⠈⠉⠈⢉⠤⠔⠻⠿⠾⢷⣴⡿⠿⢥⢠⠻⣮⠋   ⠉⠆⣄⢀⡀⡤⠒⠒⠂⠉   ⠚⠓⠬⠍⠚⠂       ⡤⠠⠐⠂⠁⣠⡠⣶⣑⡂⣀ ⠈⠒⠎⠚⠉⠉⠉⠁ ⠈     ⠈ ⠉⠉                                ⢀ ⡀⢀⠠⣀⣤⣀⢀⢀⣀⠄⠰⠶│
│      ⠠⠤⠟⠛⠑⠛⠋⠁   ⠈⠈⠉⠱⣦⢄⡀             ⠈⠑⠂⠒⠢⠠⡄⣬⠓  ⠈⠁⠁⠙⠲⠠⣤                   ⢠⡤⣿⣽⠣⣄⣀⡡⠽⠾⠶⠖⠯⠤⠎⠛⠉⠁                                              ⠤⠴⢤⢥⠈⠈ ⠉⠈⡞⡁⡽⠃       │
│                      ⠈⠉⢻⠂● Oregon 64 ms       ⠠⣒⡩⣽⡭⠼⠛⠻⠿         London 41 ms ●⠉⣁⢀● Frankfurt 38 ms⣠⠤⣦⠄                                 ⢀⡀⡠⠔⣃⢯⣂    ⠈          │
│                        ⠘⢄⣀                  ● Virginia 52 ms             ⠰⠧⣤⣤⣴⡫⠅⠤⠼⣯⠍⠽⠟⠛⠶⣿⣻⢽⡬⣉⣥⠉⠉⠁  ⠿⠮⠻                           ⠲⣾⠷⠲⣴⣪⣁⣀⡠● Tokyo 66 ms      │
│                          ⠈⠙⢶⣶⣤⡀    ⣠⠤⠤⠴⠒⠢⢦⣺⣉⡀                          ⢀⡤⠼⠉       ⠈⠉⠙⠒⠚⠁⠓⠒⠒⠒⢶⢏⡀   ⠐⣖⣤⣀⣀⡀                          ⣨⠇  ⠘⠋⠉⠁                   │
│         ⠲⢤⡄                 ⠈⠙⠋⠱⣀⣀ ⢧⣀⣀⡤⣲⠔⠒⠛⢺⣧⣤⣤⣄⣀⡀                    ⢰⠉                     ⠙⣏⠦⡀  ⠈⠉⠉⣉⡽⠋⠈⠁⠉⠢● Mumbai 97 ms ⣤⢢⡴⠐⠒⠉⢘⣃                         │
│                                  ⠈⠉⠉⠉⠑⠒⠻⣭⣟⣀⣀⢀⠤⣤⠤⣄⣀⣀⡄                  ⠺⢄⡀                      ⠁⠺⣴⡲⠶⡍⠉⠁       ⠱⣄⣠⡋     ⠉⢙⣶⠦⣄⢈⠽   ⣀⡽⣿⣦⡄                       │
│                                          ⠉⢉⣩⠇      ⠉⠙⠐⠒⢦⡀               ⠉⠒⠢⠒⠒⠒⠒⠒⠢⠴⡄             ⢀⣀⠤⠊           ⠈⠉⠚     ⠐⠼⡽⣕● Singapore 71 ms                 │
│                                           ⣼⡂           ⠈⠈⠉⠓⠒⠐⠢⢤                  ⠈⠣⣄          ⢠⡖⠁                        ⠉⠲⠽⣦⣈⡓⡒⡾⢑⠿⢿⠁⠚⠓⠛⢾⠖⣝⠒⢂⣢⣠⣴⠶⢠⣀⣀         │
│⡀                                           ⠑⢢⣀              ⢠⠔⠉                    ⡼⠂          ⢱ ⣀⣠⢴⡀                         ⠈⠉⠉⠉⠉⢉⣫⠭⣠⠖⠒⣶⡉⢹⠿⣄⠉⠙   ⠈⠙⠂⢀⡀    ⣀│
│                                               ⠈⡇         ● São Paulo 118 ms        ⠑⡄     ● Johannesburg 131 ms                ⢠⠤⠒⠒⠋⠁     ⠈⠉ ⠈⠒⠦⣀    ⠐⠦⠄   ⠈⠁│
│                                               ⢰⠁      ⢀⡠⠚                           ⠙⢦   ⢀⣀⠴⠃    ⠈⠁                            ⠘⣆Sydney 142 ms ✕⣨⠇           │
│                                              ⢰⠉  ⢀⣠⠄⠽⠋⠉                              ⠈⠉⠉⠉⠁                                      ⠉⠉⠉⠉⠁    ⠉⠉⠢⠤⣤⣔⠚⠁        ⣈⣷⡴⠂│
│                                             ⢠⠿⠁⢀⣲⠏⠁                                                         ⣀                                ⠈⠉       ⠐⠪⠝⠋⠁  │
│                                              ⠓⠲⠯⠷⠔ ⠉⠉                                                                                                        │
│10 places · highest Sydney 142 ms · ✕ 1 down                                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


















                                                                                                                                    : commands  ? help  q quit
```

### flow

```toml
[[source]]
id = "ci"
file = "data/ci.json"

[[panel]]
title = "flow · a CI run: e2e failed"
source = "ci"
kind = "flow"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ flow · a CI run: e2e failed╮
│✕ e2e 4m 12s ← build, lint  │
│◐ api 3m ← build            │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ flow · a CI run: e2e failed ─────────────────────────────╮
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│                       ╭┬▸✕ e2e──╮                        │
│            ╭─▸✓ lint──╯│        │                        │
│            │           ├▸✓ unit─┼─▸○ package─╮           │
│ ✓ checkout─┼─▸✓ build──┤        │            ╰┬▸○ deploy │
│            │           ╰▸◐ api──╯╭────────────╯          │
│            ╰─▸✓ docs──╮          │                       │
│                       ╰──────────╯                       │
│                                                          │
│                                                          │
│                                                          │
│                                                          │
│✕ 1 error · ◐ 1 working · ○ 2 todo · ✓ 5 done             │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ flow · a CI run: e2e failed ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                             ╭────────────╮                                                                   │
│                                                                          ╭┬▸│✕ e2e 4m 12s│─╮                                                                 │
│                                                         ╭──────────────╮ ││ ╰────────────╯ │                                                                 │
│                                                      ╭─▸│✓ lint 21 s   │─╯│                │                                                                 │
│                                                      │  ╰──────────────╯  │ ╭────────────╮ │  ╭─────────╮                                                    │
│                                                      │                    ├▸│✓ unit 1m 5s│─┼─▸│○ package│─╮                                                  │
│                                     ╭──────────────╮ │  ╭──────────────╮  │ ╰────────────╯ │  ╰─────────╯ │  ╭────────╮                                      │
│                                     │✓ checkout 8 s│─┼─▸│✓ build 2m 20s│──┤                │              ╰┬▸│○ deploy│                                      │
│                                     ╰──────────────╯ │  ╰──────────────╯  │ ╭────────────╮ │               │ ╰────────╯                                      │
│                                                      │                    ╰▸│◐ api 3m    │─╯╭──────────────╯                                                 │
│                                                      │  ╭──────────────╮    ╰────────────╯  │                                                                │
│                                                      ╰─▸│✓ docs 15 s   │─╮                  │                                                                │
│                                                         ╰──────────────╯ │                  │                                                                │
│                                                                          ╰──────────────────╯                                                                │
│                                                                                                                                                              │
│✕ 1 error · ◐ 1 working · ○ 2 todo · ✓ 5 done · longest checkout → build → e2e → package → deploy 6m 40s                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




















                                                                                                                                    : commands  ? help  q quit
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
 ◆ Gallery · eve…  ⟳ refresh
╭ image · a picture from a da╮
│                            │
│A sunset, drawn by code · 48│
╰────────────────────────────╯
  : commands  ? help  q quit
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


                                : commands  ? help  q quit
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






















                                                                                                                                    : commands  ? help  q quit
```

### progress

```toml
[[source]]
id = "jobs"
file = "data/jobs.json"
refresh_every = "2s"

[[panel]]
title = "progress · build steps"
source = "jobs"
kind = "progress"
label = "steps[].name"
value = "steps[].seconds"
max = "steps[].expected"
elapsed = "steps[].seconds"
format = "int"
suffix = "s"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ progress · build steps ────╮
│✓ fetch sources        20.0s│
│  parse  ░░░░░░░░░░░░░    0%│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ progress · build steps ──────────────────────────────────╮
│✓ fetch sources                                      20.0s│
│  parse           ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░    0%│
│  evaluate panels ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
│  render          ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
│  snapshot tests  ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
│  publish         ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
╰──────────────────────────────────────────────────────────╯










                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ progress · build steps ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│✓ fetch sources                                                                                                                                          20.0s│
│  parse           ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░    0%│
│  evaluate panels ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
│  render          ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
│  snapshot tests  ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
│  publish         ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░     —│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






























                                                                                                                                    : commands  ? help  q quit
```

### steps

```toml
[[source]]
id = "jobs"
file = "data/jobs.json"
refresh_every = "2s"

[[panel]]
title = "steps · the build"
source = "jobs"
kind = "steps"
label = "steps[].name"
value = "steps[].state"
elapsed = "steps[].seconds"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ steps · the build ─────────╮
│✓ fetch sources        20.0s│
│◐ parse              running│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ steps · the build ───────────────────────────────────────╮
│✓ fetch sources                                      20.0s│
│◐ parse                                            running│
│○ evaluate panels                                  pending│
│○ render                                           pending│
│○ snapshot tests                                   pending│
│○ publish                                          pending│
╰──────────────────────────────────────────────────────────╯










                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ steps · the build ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│✓ fetch sources                                                                                                                                          20.0s│
│◐ parse                                                                                                                                                running│
│○ evaluate panels                                                                                                                                      pending│
│○ render                                                                                                                                               pending│
│○ snapshot tests                                                                                                                                       pending│
│○ publish                                                                                                                                              pending│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






























                                                                                                                                    : commands  ? help  q quit
```

### meter

```toml
[[source]]
id = "checks"
file = "data/checks.json"
refresh_every = "5s"

[[panel]]
title = "meter · check latency"
source = "checks"
kind = "meter"
label = "checks[].name"
value = "checks[].latency_ms"
max = 1000
warn = 300
bad = 600
format = "int"
suffix = " ms"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ meter · check latency ─────╮
│api ███▋░░░░░░░░░░  26%     │
│web █▊░░░░░░░░░░░░  13%     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ meter · check latency ───────────────────────────────────╮
│api    ██████████▊░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  26%     │
│web    █████▎░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  13%     │
│db     █▌░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░   4%     │
│queue  █████████▌░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  23%     │
│auth   ▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░   2%     │
│search ████▋░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  11%     │
│cdn    █████████████▎░░░░░░░░░░░░░░░░░░░░░░░░░░░  32% warn│
│mail   ▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░   2%     │
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ meter · check latency ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│api    █████████████████████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  26%     │
│web    ██████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  13%     │
│db     █████▏░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░   4%     │
│queue  ████████████████████████████████▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  23%     │
│auth   ██▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░   2%     │
│search ███████████████▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  11%     │
│cdn    █████████████████████████████████████████████▋░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  32% warn│
│mail   ██▉░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░   2%     │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
```

### heartbeat

```toml
[[source]]
id = "fleet"
file = "data/fleet.json"
refresh_every = "2s"

[[panel]]
title = "heartbeat · agent activity"
source = "fleet"
kind = "heartbeat"
label = "agents[].label"
value = "agents[].for_secs"
stale = "1m"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ heartbeat · agent activity ╮
│▒ research           32s ago│
│▒ core               56s ago│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ heartbeat · agent activity ──────────────────────────────╮
│▒ research                                         32s ago│
│▒ core                                             56s ago│
│▒ motion                                           48s ago│
│▓ charts                                           22s ago│
│░ agents                                        ○ stale 1m│
│░ recipes                                       ○ stale 1m│
│░ review                                        ○ stale 1m│
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ heartbeat · agent activity ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│▒ research                                                                                                                                             32s ago│
│▒ core                                                                                                                                                 56s ago│
│▒ motion                                                                                                                                               48s ago│
│▓ charts                                                                                                                                               22s ago│
│░ agents                                                                                                                                            ○ stale 1m│
│░ recipes                                                                                                                                           ○ stale 1m│
│░ review                                                                                                                                            ○ stale 1m│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### status

```toml
[[source]]
id = "fleet"
file = "data/fleet.json"
refresh_every = "2s"

[[panel]]
title = "status · agents"
source = "fleet"
kind = "status"
label = "agents[].label"
value = "agents[].state"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ status · age…  ▓ 2 blocked ╮
│▲ research           blocked│
│◐ core               working│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ status · agents ──────────────────────────── ▓ 2 blocked ╮
│▲ research                                         blocked│
│◐ core                                             working│
│▲ motion                                           blocked│
│◐ charts                                           working│
│◐ agents                                           working│
│◐ recipes                                          working│
│○ review                                              idle│
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ status · agents ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── ▓ 2 blocked ╮
│▲ research                                                                                                                                             blocked│
│◐ core                                                                                                                                                 working│
│▲ motion                                                                                                                                               blocked│
│◐ charts                                                                                                                                               working│
│◐ agents                                                                                                                                               working│
│◐ recipes                                                                                                                                              working│
│○ review                                                                                                                                                  idle│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### queue

```toml
[[source]]
id = "motion"
file = "data/motion.json"
refresh_every = "2s"

[[panel]]
title = "queue · backlogs"
source = "motion"
kind = "queue"
label = "queues[].name"
value = "queues[].backlog"
rate = "queues[].per_sec"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ queue · backlogs ──────────╮
│email ●∙∙∙∙∙∙ +21 28 · 3.5/s│
│webhooks             ✓ empty│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ queue · backlogs ────────────────────────────────────────╮
│email    ●∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙           28 · 3.5/s│
│webhooks                                           ✓ empty│
│exports  ●∙∙∙∙∙∙                               7 · stalled│
╰──────────────────────────────────────────────────────────╯













                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ queue · backlogs ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│email    ●∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙∙                                                                                                               28 · 3.5/s│
│webhooks                                                                                                                                               ✓ empty│
│exports  ●∙∙∙∙∙∙                                                                                                                                   7 · stalled│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

































                                                                                                                                    : commands  ? help  q quit
```

### transfer

```toml
[[source]]
id = "motion"
file = "data/motion.json"
refresh_every = "2s"

[[panel]]
title = "transfer · sync"
source = "motion"
kind = "transfer"
up = "sync.sent_gb"
down = "sync.received_gb"
max = "sync.size_gb"
suffix = " GB"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ transfer · sync ───────────╮
│ ████████▋░░░ ░░░░░░▌██████ │
│ ↑ 71%                50% ↓ │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ transfer · sync ─────────────────────────────────────────╮
│ ███████████████████▎░░░░░░░ ░░░░░░░░░░░░░░██████████████ │
│ ↑ 71% 2.5 GB of 3.5 GB           1.75 GB of 3.5 GB 50% ↓ │
│                                                          │
╰──────────────────────────────────────────────────────────╯













                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ transfer · sync ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ ███████████████████████████████████████████████████████░░░░░░░░░░░░░░░░░░░░░░ ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░███████████████████████████████████████ │
│ ↑ 71% 2.5 GB of 3.5 GB                                                                                                               1.75 GB of 3.5 GB 50% ↓ │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

































                                                                                                                                    : commands  ? help  q quit
```

### level

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "level · requests per second"
source = "metrics"
kind = "level"
value = "series[].rps"
warn = 130
bad = 145
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ level · requests per second╮
│▅▅▆▇▇▇▇▇▇▇█▇▇▇▇▆▇█          │
│██████████████████ 150.1 bad│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ level · requests per second ─────────────────────────────╮
│       ▂   ▁ ▁    ▂ ▃▄▄ ▄▂▁▄▄▁▁▁▂▅▅▄▆▅▆▇▇▆▆▅▆▃▅█          │
│▂▇▅█▇█▄█▇▅█████▆▆██▆███▇████████████████████████          │
│████████████████████████████████████████████████          │
│████████████████████████████████████████████████          │
│████████████████████████████████████████████████ 150.1 bad│
╰──────────────────────────────────────────────────────────╯











                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ level · requests per second ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                  ▂       ▁   ▁         ▂   ▃ ▄ ▄   ▄ ▂ ▁ ▄ ▄ ▁ ▁ ▁ ▂ ▅ ▅ ▄ ▆ ▅ ▆ ▇ ▇ ▆ ▆ ▅ ▆ ▃ ▅ █           │
│                            ▁ ▁ ▄ ▂ ▆ ▅ ▆ ▁ ▃ ▄ ▃ ▂ ▂ ▇ ▅ █ ▇ █ ▄ █ ▇ ▅ █ █ █ █ █ ▆ ▆ █ █ ▆ █ █ █ ▇ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █           │
│                            █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █           │
│                            █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █           │
│                            █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █ █  150.1 bad│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯































                                                                                                                                    : commands  ? help  q quit
```

### tape

```toml
[[source]]
id = "prices"
file = "data/prices.json"
refresh_every = "2s"

[[panel]]
title = "tape · watchlist"
source = "prices"
kind = "tape"
label = "symbols[].symbol"
value = "symbols[].last"
delta = "symbols[].change"
size = "full"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ tape · watchlist ──────────╮
│ACME 176.83 ▼2.53  ·  GLOBX │
╰────────────────────────────╯

  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ tape · watchlist ────────────────────────────────────────╮
│ACME 176.83 ▼2.53  ·  GLOBX 67.07 ▲6.87  ·  INITC 25.26 ▲3│
╰──────────────────────────────────────────────────────────╯















                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ tape · watchlist ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ACME 176.83 ▼2.53  ·  GLOBX 67.07 ▲6.87  ·  INITC 25.26 ▲3.36  ·  UMBR 415.51 ▲9.95  ·  HOOLI 97.69 ▼4.41  ·  BTC 62,874.87 ▲3,894.72                         │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



































                                                                                                                                    : commands  ? help  q quit
```

### countdown

```toml
[[source]]
id = "motion"
file = "data/motion.json"
refresh_every = "2s"

[[panel]]
title = "countdown · timers"
source = "motion"
kind = "countdown"
label = "timers[].name"
value = "timers[].left_s"
max = "timers[].span_s"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ countdown · timers ────────╮
│⠀⠹ Focus           8:20 left│
│⣏⣹ Standup          58m left│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ countdown · timers ──────────────────────────────────────╮
│⠀⠹ Focus                                         8:20 left│
│⣏⣹ Standup                                        58m left│
│⣇⣹ Code freeze                                 3h 23m left│
│✕  Invoice run                                  overdue 7m│
╰──────────────────────────────────────────────────────────╯












                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ countdown · timers ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│⠀⠹ Focus                                                                                                                                             8:20 left│
│⣏⣹ Standup                                                                                                                                            58m left│
│⣇⣹ Code freeze                                                                                                                                     3h 23m left│
│✕  Invoice run                                                                                                                                      overdue 7m│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                    : commands  ? help  q quit
```

### typewriter

```toml
[[source]]
id = "logs"
file = "data/logs.json"
refresh_every = "2s"

[[panel]]
title = "typewriter · log tail types in"
source = "logs"
kind = "typewriter"
value = "text"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ typewriter · log tail types╮
│19:43:43 INFO  db     cache │
│warmed: 281 keys            │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ typewriter · log tail types in ──────────────────────────╮
│19:43:43 INFO  db     cache warmed: 281 keys              │
│19:43:45 DEBUG cache  pool size 470                       │
│19:43:46 INFO  worker job 5918 finished                   │
│19:43:47 DEBUG worker retrying job 7259                   │
│19:43:50 INFO  cache  job 9023 finished                   │
│19:43:58 INFO  auth   job 8088 finished                   │
│19:43:59 INFO  worker cache warmed: 77 keys               │
│19:44:00 INFO  auth   user 4128 signed in                 │
│19:44:05 DEBUG cache  pool size 101                       │
│19:44:07 INFO  worker job 5668 finished                   │
│19:44:13 DEBUG worker retrying job 1522                   │
│19:44:14 INFO  worker GET /api/items 200 in 393ms         │
│19:44:16 INFO  cache  GET /api/items 200 in 5ms           │
│19:44:17 INFO  cache  user 6552 signed in                 │
│19:44:21 INFO  cache  user 9043 signed in                 │
│19:44:25 DEBUG api    pool size 5                         │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ typewriter · log tail types in ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│19:43:43 INFO  db     cache warmed: 281 keys                                                                                                                  │
│19:43:45 DEBUG cache  pool size 470                                                                                                                           │
│19:43:46 INFO  worker job 5918 finished                                                                                                                       │
│19:43:47 DEBUG worker retrying job 7259                                                                                                                       │
│19:43:50 INFO  cache  job 9023 finished                                                                                                                       │
│19:43:58 INFO  auth   job 8088 finished                                                                                                                       │
│19:43:59 INFO  worker cache warmed: 77 keys                                                                                                                   │
│19:44:00 INFO  auth   user 4128 signed in                                                                                                                     │
│19:44:05 DEBUG cache  pool size 101                                                                                                                           │
│19:44:07 INFO  worker job 5668 finished                                                                                                                       │
│19:44:13 DEBUG worker retrying job 1522                                                                                                                       │
│19:44:14 INFO  worker GET /api/items 200 in 393ms                                                                                                             │
│19:44:16 INFO  cache  GET /api/items 200 in 5ms                                                                                                               │
│19:44:17 INFO  cache  user 6552 signed in                                                                                                                     │
│19:44:21 INFO  cache  user 9043 signed in                                                                                                                     │
│19:44:25 DEBUG api    pool size 5                                                                                                                             │
│19:44:26 WARN  cache  slow query took 176ms                                                                                                                   │
│19:44:27 DEBUG worker retrying job 7014                                                                                                                       │
│19:44:29 ERROR auth   timeout calling payments after 145ms                                                                                                    │
│19:44:31 DEBUG worker pool size 37                                                                                                                            │
│19:44:41 INFO  db     GET /api/items 200 in 154ms                                                                                                             │
│19:44:48 INFO  cache  GET /api/items 200 in 62ms                                                                                                              │
│19:44:49 ERROR worker timeout calling payments after 5ms                                                                                                      │
│19:44:52 INFO  db     GET /api/items 200 in 111ms                                                                                                             │
│19:44:53 INFO  db     user 4237 signed in                                                                                                                     │
│19:44:55 ERROR db     job 9729 failed: connection reset                                                                                                       │
│19:45:06 DEBUG worker pool size 228                                                                                                                           │
│19:45:07 INFO  worker job 8984 finished                                                                                                                       │
│19:45:10 INFO  db     GET /api/items 200 in 209ms                                                                                                             │
│19:45:23 WARN  worker slow query took 20ms                                                                                                                    │
│19:45:27 WARN  api    slow query took 62ms                                                                                                                    │
│19:45:29 WARN  auth   slow query took 506ms                                                                                                                   │
│19:45:31 INFO  db     cache warmed: 66 keys                                                                                                                   │
│19:45:33 INFO  worker GET /api/items 200 in 272ms                                                                                                             │
│19:45:34 INFO  worker cache warmed: 8 keys                                                                                                                    │
│19:45:35 INFO  worker cache warmed: 716 keys                                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
                                                                                                                                    : commands  ? help  q quit
```

### toggle

```toml
[[source]]
id = "motion"
file = "data/motion.json"
refresh_every = "2s"

[[panel]]
title = "toggle · feature flags"
source = "motion"
kind = "toggle"
label = "flags[].name"
value = "flags[].on"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ toggle · feature flags ────╮
│⠶⢾ dark-mode              on│
│⡷⠶ beta-search           off│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ toggle · feature flags ──────────────────────────────────╮
│⠶⢾ dark-mode                                            on│
│⡷⠶ beta-search                                         off│
│⠶⢾ new-billing                                          on│
│⡷⠶ audit-log                                           off│
╰──────────────────────────────────────────────────────────╯












                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ toggle · feature flags ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│⠶⢾ dark-mode                                                                                                                                                on│
│⡷⠶ beta-search                                                                                                                                             off│
│⠶⢾ new-billing                                                                                                                                              on│
│⡷⠶ audit-log                                                                                                                                               off│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                    : commands  ? help  q quit
```

### listening

```toml
[[source]]
id = "motion"
file = "data/motion.json"
refresh_every = "2s"

[[panel]]
title = "listening · voice note"
source = "motion"
kind = "listening"
value = "voice.level"
elapsed = "voice.seconds"

# Cards: data display (cards.rs, ui/cards.rs).
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ listening · voice note ────╮
│ ▁▁▂▂▂▁▂▂▃▃▃▂▂▂▃▃▃▃▂▁▂▂▂▂▁▁ │
│      ● recording 0:42      │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ listening · voice note ──────────────────────────────────╮
│             ▁▁▂▂▂▁▂▂▃▃▃▂▂▂▃▄▄▃▂▂▂▂▃▃▂▂▁▁▂▂▁▁             │
│                     ● recording 0:42                     │
╰──────────────────────────────────────────────────────────╯














                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ listening · voice note ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                               ▁▁▂▂▂▁▂▂▃▃▃▂▂▂▃▄▄▃▂▂▂▂▃▃▂▂▁▁▂▂▁▁                                                               │
│                                                                       ● recording 0:42                                                                       │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


































                                                                                                                                    : commands  ? help  q quit
```

### stat_card

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "stat_card · revenue against last month"
source = "cards"
kind = "stat_card"
value = "stats.revenue.now"
compare = "stats.revenue.before"
period = "last month"
format = "money"
note = "Visitors for the last 6 months"
size = "medium"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ stat_card · revenue against╮
│ $1,254.42                  │
│ ▲ +12.9% vs last month     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ stat_card · revenue against last month ──────────────────╮
│   ▀█    ▀▀█ █▀▀ █ █   █ █ ▀▀█                            │
│ $  █    █▀▀ ▀▀█ ▀▀█   ▀▀█ █▀▀                            │
│   ▀▀▀ ▀ ▀▀▀ ▀▀▀   ▀ ▀   ▀ ▀▀▀                            │
│                                                          │
│ ▲ +12.9% +$143.31 vs last month                          │
│ Trending up ↗                                            │
│ Visitors for the last 6 months                           │
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ stat_card · revenue against last month ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│   ▀█    ▀▀█ █▀▀ █ █   █ █ ▀▀█                                                                                                                                │
│ $  █    █▀▀ ▀▀█ ▀▀█   ▀▀█ █▀▀                                                                                                                                │
│   ▀▀▀ ▀ ▀▀▀ ▀▀▀   ▀ ▀   ▀ ▀▀▀                                                                                                                                │
│                                                                                                                                                              │
│ ▲ +12.9% +$143.31 vs last month                                                                                                                              │
│ Trending up ↗                                                                                                                                                │
│ Visitors for the last 6 months                                                                                                                               │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### spark_table

```toml
[[source]]
id = "prices"
file = "data/prices.json"
refresh_every = "2s"

[[panel]]
title = "table · spark table: watchlist with trends"
source = "prices"
kind = "table"
columns = [
  { path = "symbols[].symbol", title = "Symbol" },
  { path = "symbols[].name", title = "Name", priority = 9 },
  { path = "symbols[].last", title = "Last", format = "number", spark = "symbols[].trend", range = true },
  { path = "symbols[].change_percent", title = "Change", format = "percent", delta = true },
]
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ table · spark table: watchl╮
│ACME         176.83 ├──●┤   │
│GLOBX         67.07 ├──●┤   │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ table · spark table: watchlist with trends ──────────────╮
│Symbol   Name                Last                   Change│
│ACME     Acme Corp         176.83 ▁▂▃▅▇▇█▇ ├──●┤   ▼ −1.4%│
│GLOBX    Globex             67.07 ▁▂▃▅▆▇██ ├──●┤  ▲ +11.4%│
│INITC    Initech            25.26 ▁▃▂▂▁▃▅█ ├──●┤  ▲ +15.3%│
│UMBR     Umbrella          415.51 ▅▇██▂▁▃▆ ├─●─┤   ▲ +2.5%│
│HOOLI    Hooli              97.69 █▆▄▄▄▃▃▁ ├●──┤   ▼ −4.3%│
│BTC      Bitcoin (sim)  62,874.87 █▆▃▁▁▂▄▅ ├─●─┤   ▲ +6.6%│
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ table · spark table: watchlist with trends ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Symbol                                  Name                                                                                     Last                   Change│
│ACME                                    Acme Corp                                                                              176.83 ▁▂▃▅▇▇█▇ ├──●┤   ▼ −1.4%│
│GLOBX                                   Globex                                                                                  67.07 ▁▂▃▅▆▇██ ├──●┤  ▲ +11.4%│
│INITC                                   Initech                                                                                 25.26 ▁▃▂▂▁▃▅█ ├──●┤  ▲ +15.3%│
│UMBR                                    Umbrella                                                                               415.51 ▅▇██▂▁▃▆ ├─●─┤   ▲ +2.5%│
│HOOLI                                   Hooli                                                                                   97.69 █▆▄▄▄▃▃▁ ├●──┤   ▼ −4.3%│
│BTC                                     Bitcoin (sim)                                                                       62,874.87 █▆▃▁▁▂▄▅ ├─●─┤   ▲ +6.6%│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### token_meter

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "token_meter · one context window"
source = "cards"
kind = "token_meter"
items = "context"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ token_meter · one context w╮
│████████▓▓▓▓▒░····  79% used│
│$1.10 · in $0.26 · out $0.71│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ token_meter · one context window ────────────────────────╮
│████████████████▓▓▓▓▓▓▓▓▓▒░░░········  79% used  159k/200k│
│$1.10 · in $0.26 · out $0.71 · reasoning $0.12            │
│█ in 87k  ▓ out 48k  ▒ reasoning 7.9k  ░ cache 16k        │
╰──────────────────────────────────────────────────────────╯













                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ token_meter · one context window ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│█████████████████████▓▓▓▓▓▓▓▓▓▓▓▒▒░░░░··········  79% used  159k/200k                                                                                         │
│$1.10 · in $0.26 · out $0.71 · reasoning $0.12 · cache <$0.01                                                                                                 │
│█ in 87k  ▓ out 48k  ▒ reasoning 7.9k  ░ cache 16k                                                                                                            │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

































                                                                                                                                    : commands  ? help  q quit
```

### data_table

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "data_table · tasks"
source = "cards"
kind = "table"
columns = [
  { path = "tasks[].id", title = "Task" },
  { path = "tasks[].title", title = "Title" },
  { path = "tasks[].status", title = "Status" },
  { path = "tasks[].priority", title = "Priority" },
  { path = "tasks[].points", title = "Points", format = "number" },
]
facets = ["Status", "Priority"]
select = true
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ data_table · tasks ────────╮
│☐ TASK-8700                 │
│☐ TASK-8713                 │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ data_table · tasks ──────────────────────────────────────╮
│Status ✓ done 25  ○ todo 19  +5        / filter  c columns│
│  Task       Title               Status   Priority  Points│
│☐ TASK-8700  Ship the cache la…  working  low            6│
│☐ TASK-8713  Document the bill…  todo     medium         7│
│☐ TASK-8726  Review the login …  done     low            3│
│☐ TASK-8739  Write the login f…  todo     high           4│
│☐ TASK-8752  Ship dark mode      done     medium         3│
│☐ TASK-8765  Ship the sync ret…  working  low            8│
│☐ TASK-8778  Ship the login fo…  working  high           8│
│☐ TASK-8791  Refactor dark mode  working  low            5│
│☐ TASK-8804  Fix the export job  blocked  low            5│
│☐ TASK-8817  Document the onbo…  done     low            5│
│☐ TASK-8830  Test the onboardi…  blocked  high           7│
│☐ TASK-8843  Review the releas…  done     medium         1│
│☐ TASK-8856  Measure the relea…  done     medium         8│
│0 of 68 selected · space selects     1–13 of 68 · page 1/6│
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ data_table · tasks ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Status ✓ done 25  ○ todo 19  ◐ working 16  ▲ blocked 8 · Priority medium 27  low 25  high 16                                               / filter  c columns│
│  Task                       Title                                                                           Status              Priority               Points│
│☐ TASK-8700                  Ship the cache layer                                                            working             low                         6│
│☐ TASK-8713                  Document the billing page                                                       todo                medium                      7│
│☐ TASK-8726                  Review the login form                                                           done                low                         3│
│☐ TASK-8739                  Write the login form                                                            todo                high                        4│
│☐ TASK-8752                  Ship dark mode                                                                  done                medium                      3│
│☐ TASK-8765                  Ship the sync retry                                                             working             low                         8│
│☐ TASK-8778                  Ship the login form                                                             working             high                        8│
│☐ TASK-8791                  Refactor dark mode                                                              working             low                         5│
│☐ TASK-8804                  Fix the export job                                                              blocked             low                         5│
│☐ TASK-8817                  Document the onboarding email                                                   done                low                         5│
│☐ TASK-8830                  Test the onboarding email                                                       blocked             high                        7│
│☐ TASK-8843                  Review the release notes                                                        done                medium                      1│
│☐ TASK-8856                  Measure the release notes                                                       done                medium                      8│
│☐ TASK-8869                  Test the sync retry                                                             todo                medium                      5│
│☐ TASK-8882                  Refactor the cache layer                                                        blocked             high                        4│
│☐ TASK-8895                  Write dark mode                                                                 done                high                        4│
│☐ TASK-8908                  Test the billing page                                                           done                medium                      4│
│☐ TASK-8921                  Refactor the search index                                                       working             high                        2│
│☐ TASK-8934                  Measure the onboarding email                                                    working             low                         4│
│☐ TASK-8947                  Review dark mode                                                                todo                medium                      2│
│☐ TASK-8960                  Document dark mode                                                              working             low                         2│
│☐ TASK-8973                  Measure the release notes                                                       working             medium                      4│
│☐ TASK-8986                  Test the sync retry                                                             done                high                        7│
│☐ TASK-8999                  Review the sync retry                                                           todo                low                         4│
│☐ TASK-9012                  Ship the login form                                                             done                high                        1│
│☐ TASK-9025                  Refactor the release notes                                                      working             medium                      7│
│☐ TASK-9038                  Ship the billing page                                                           todo                medium                      4│
│☐ TASK-9051                  Document the login form                                                         done                medium                      2│
│☐ TASK-9064                  Test the onboarding email                                                       done                low                         5│
│☐ TASK-9077                  Measure the onboarding email                                                    done                low                         2│
│☐ TASK-9090                  Fix the export job                                                              done                medium                      2│
│☐ TASK-9103                  Document the sync retry                                                         todo                low                         4│
│☐ TASK-9116                  Ship dark mode                                                                  done                low                         2│
│0 of 68 selected · space selects · a all                                                                                                 1–33 of 68 · page 1/3│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
                                                                                                                                    : commands  ? help  q quit
```

### grouped_table

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "grouped_table · spend by team"
source = "cards"
kind = "table"
group_by = "spend[].team"
columns = [
  { path = "spend[].item", title = "Item" },
  { path = "spend[].status", title = "Status" },
  { path = "spend[].amount", title = "Amount", format = "money" },
]
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ grouped_table · spend by te╮
│▾ Engineering  4 rows       │
│  Cloud hosting             │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ grouped_table · spend by team ───────────────────────────╮
│Item                             Status             Amount│
│▾ Engineering  4 rows                           $39,000.00│
│  Cloud hosting                  approved       $18,400.00│
│  CI minutes                     approved        $4,100.00│
│  Laptops                        pending        $12,600.00│
│  Monitoring                     approved        $3,900.00│
│▾ Sales  3 rows                                 $22,400.00│
│  Conference booth               approved        $9,800.00│
│  CRM seats                      approved        $7,400.00│
│  Travel                         pending         $5,200.00│
│▾ Design  3 rows                                 $7,900.00│
│  Font licences                  approved        $1,900.00│
│  Prototype tool                 blocked         $2,400.00│
│  User research                  approved        $3,600.00│
│▾ Support  2 rows                                $5,900.00│
│  Help desk seats                approved        $4,800.00│
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ grouped_table · spend by team ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Item                                                                                                  Status                                            Amount│
│▾ Engineering  4 rows                                                                                                                               $39,000.00│
│  Cloud hosting                                                                                       approved                                      $18,400.00│
│  CI minutes                                                                                          approved                                       $4,100.00│
│  Laptops                                                                                             pending                                       $12,600.00│
│  Monitoring                                                                                          approved                                       $3,900.00│
│▾ Sales  3 rows                                                                                                                                     $22,400.00│
│  Conference booth                                                                                    approved                                       $9,800.00│
│  CRM seats                                                                                           approved                                       $7,400.00│
│  Travel                                                                                              pending                                        $5,200.00│
│▾ Design  3 rows                                                                                                                                     $7,900.00│
│  Font licences                                                                                       approved                                       $1,900.00│
│  Prototype tool                                                                                      blocked                                        $2,400.00│
│  User research                                                                                       approved                                       $3,600.00│
│▾ Support  2 rows                                                                                                                                    $5,900.00│
│  Help desk seats                                                                                     approved                                       $4,800.00│
│  Phone line                                                                                          approved                                       $1,100.00│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



















                                                                                                                                    : commands  ? help  q quit
```

### cohort

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "cohort · weekly retention"
source = "cards"
kind = "heatmap"
group_by = "retention[].cohort"
split_by = "retention[].week"
value = "retention[].active"
cohort = true
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ cohort · weekly retention ─╮
│W44  █100  ▓ 60  ▒ 45  ▒ 38 │
│W45  █100  ▓ 65  ▒ 49  ▒ 41 │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ cohort · weekly retention ───────────────────────────────╮
│cohort         W0    W1    W2    W3    W4    W5    W6   +2│
│W44 · 1,025  █100  ▓ 60  ▒ 45  ▒ 38  ▒ 34  ▒ 31  ▒ 30     │
│W45 · 1,013  █100  ▓ 65  ▒ 49  ▒ 41  ▒ 38  ▒ 33  ▒ 28     │
│W46 · 1,273  █100  ▓ 65  ▓ 50  ▒ 39  ▒ 38  ▒ 33  ▒ 26     │
│W47 · 1,292  █100  ▓ 65  ▓ 51  ▒ 38  ▒ 36  ▒ 31           │
│W48 ·   906  █100  ▓ 61  ▒ 47  ▒ 41  ▒ 36                 │
│W49 · 1,069  █100  ▓ 61  ▓ 51  ▒ 40                       │
│W50 · 1,155  █100  ▓ 60  ▓ 50                             │
│W51 ·   965  █100  ▓ 61                                   │
│W52 · 1,063  █100                                         │
│avg          █100  ▓ 62  ▒ 49  ▒ 39  ▒ 37  ▒ 32  ▒ 28     │
╰──────────────────────────────────────────────────────────╯





                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ cohort · weekly retention ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│cohort         W0    W1    W2    W3    W4    W5    W6    W7    W8                                                                                             │
│W44 · 1,025  █100  ▓ 60  ▒ 45  ▒ 38  ▒ 34  ▒ 31  ▒ 30  ░ 20  ░ 20                                                                                             │
│W45 · 1,013  █100  ▓ 65  ▒ 49  ▒ 41  ▒ 38  ▒ 33  ▒ 28  ▒ 25                                                                                                   │
│W46 · 1,273  █100  ▓ 65  ▓ 50  ▒ 39  ▒ 38  ▒ 33  ▒ 26                                                                                                         │
│W47 · 1,292  █100  ▓ 65  ▓ 51  ▒ 38  ▒ 36  ▒ 31                                                                                                               │
│W48 ·   906  █100  ▓ 61  ▒ 47  ▒ 41  ▒ 36                                                                                                                     │
│W49 · 1,069  █100  ▓ 61  ▓ 51  ▒ 40                                                                                                                           │
│W50 · 1,155  █100  ▓ 60  ▓ 50                                                                                                                                 │
│W51 ·   965  █100  ▓ 61                                                                                                                                       │
│W52 · 1,063  █100                                                                                                                                             │
│avg          █100  ▓ 62  ▒ 49  ▒ 39  ▒ 37  ▒ 32  ▒ 28  ░ 23  ░ 20                                                                                             │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯

























                                                                                                                                    : commands  ? help  q quit
```

### tree

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "tree · a project by lines"
source = "cards"
kind = "tree"
label = "files[].path"
value = "files[].lines"
fields = { state = "files[].status" }
format = "int"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ tree · a project by lines ─╮
│▾ app                  7,330│
│├─ ▾ src               5,480│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ tree · a project by lines ───────────────────────────────╮
│▾ app                                     ██████████ 7,330│
│├─ ▾ src                                  ███████▌   5,480│
││  ├─ ▾ ui                                █████▎     3,870│
││  │  ├─ ✓ table.rs                       ██▏        1,520│
││  │  ├─ ✓ charts.rs                      █▉         1,340│
││  │  └─ ◐ cards.rs                       █▍         1,010│
││  ├─ ✓ model.rs                          █            760│
││  ├─ ✕ spec.rs                           ▉            640│
││  └─ ✓ main.rs                           ▎            210│
│├─ ▾ docs                                 █▊         1,250│
││  ├─ ✓ gallery.md                        █▎           900│
││  └─ ✓ guide.md                          ▌            350│
│└─ ▾ tests                                ▉            600│
│   ├─ ✓ render.rs                         ▋            420│
│   └─ ▲ gallery.rs                        ▎            180│
╰──────────────────────────────────────────────────────────╯

                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ tree · a project by lines ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│▾ app                                                                                                                                         ██████████ 7,330│
│├─ ▾ src                                                                                                                                      ███████▌   5,480│
││  ├─ ▾ ui                                                                                                                                    █████▎     3,870│
││  │  ├─ ✓ table.rs                                                                                                                           ██▏        1,520│
││  │  ├─ ✓ charts.rs                                                                                                                          █▉         1,340│
││  │  └─ ◐ cards.rs                                                                                                                           █▍         1,010│
││  ├─ ✓ model.rs                                                                                                                              █            760│
││  ├─ ✕ spec.rs                                                                                                                               ▉            640│
││  └─ ✓ main.rs                                                                                                                               ▎            210│
│├─ ▾ docs                                                                                                                                     █▊         1,250│
││  ├─ ✓ gallery.md                                                                                                                            █▎           900│
││  └─ ✓ guide.md                                                                                                                              ▌            350│
│└─ ▾ tests                                                                                                                                    ▉            600│
│   ├─ ✓ render.rs                                                                                                                             ▋            420│
│   └─ ▲ gallery.rs                                                                                                                            ▎            180│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





















                                                                                                                                    : commands  ? help  q quit
```

### compare_table

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "compare_table · plans"
source = "cards"
kind = "table"
versus = true
recommend = "Pro"
columns = [
  { path = "plans[].name", title = "Plan" },
  { path = "plans[].price", title = "Price a month", format = "int", prefix = "$", good = "down", group = "Billing" },
  { path = "plans[].seats", title = "Seats", format = "int", group = "Usage" },
  { path = "plans[].storage", title = "Storage", format = "int", suffix = " GB", group = "Usage" },
  { path = "plans[].api", title = "API calls a month", format = "int", group = "Usage" },
  { path = "plans[].sso", title = "Single sign-on", group = "Security" },
  { path = "plans[].audit", title = "Audit log", group = "Security" },
  { path = "plans[].support", title = "Support", group = "Support" },
  { path = "plans[].sla", title = "Uptime SLA", format = "number", suffix = "%", group = "Support" },
]
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ compare_table · plans ─────╮
│‹1/3›           Free        │
│  Price a mon…  $0 ▲ best   │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ compare_table · plans ───────────────────────────────────╮
│                     Free       ★ Pro     Team            │
│Billing                                                   │
│  Price a month      $0 ▲       $12       $30             │
│Usage                                                     │
│  Seats              1          10        50 ▲            │
│  Storage            5 GB       100 GB    1,000 GB ▲      │
│  API calls a month  1,000      50,000 ▲  40,000          │
│Security                                                  │
│  Single sign-on     —          ✓         ✓               │
│  Audit log          —          —         ✓               │
│Support                                                   │
│  Support            community  email     priority        │
│  Uptime SLA         —          99.9%     99.99% ▲        │
│                                                          │
│                                                          │
│                                                          │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ compare_table · plans ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                      Free           ★ Pro           Team                                                                                                     │
│Billing                                                                                                                                                       │
│  Price a month       $0 ▲ best      $12             $30                                                                                                      │
│Usage                                                                                                                                                         │
│  Seats               1              10              50 ▲ best                                                                                                │
│  Storage             5 GB           100 GB          1,000 GB ▲ best                                                                                          │
│  API calls a month   1,000          50,000 ▲ best   40,000                                                                                                   │
│Security                                                                                                                                                      │
│  Single sign-on      —              ✓               ✓                                                                                                        │
│  Audit log           —              —               ✓                                                                                                        │
│Support                                                                                                                                                       │
│  Support             community      email           priority                                                                                                 │
│  Uptime SLA          —              99.9%           99.99% ▲ best                                                                                            │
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯











                                                                                                                                    : commands  ? help  q quit
```

### badges

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "badges · pull requests"
source = "cards"
kind = "badges"
items = "prs"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ badges · pul…  ▓ blocked 2 ╮
│● open 13   ▲ blocked 2     │
│✕ failing 1   +3            │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ badges · pull requests ───────────────────── ▓ blocked 2 ╮
│● open 13   ▲ blocked 2   ✕ failing 1   ✓ merged 31       │
│○ drafts 0   ▲ vs last week +12%                          │
╰──────────────────────────────────────────────────────────╯














                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ badges · pull requests ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────── ▓ blocked 2 ╮
│● open 13   ▲ blocked 2   ✕ failing 1   ✓ merged 31   ○ drafts 0   ▲ vs last week +12%                                                                        │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


































                                                                                                                                    : commands  ? help  q quit
```

### changelog

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "changelog · releases and incidents"
source = "cards"
kind = "changelog"
items = "changes"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ changelog · releases and in╮
│▲ Search results slow       │
││ monitoring 3/4            │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ changelog · releases and incidents ──────────────────────╮
│▲ Search results slow · 5 Dec                     just now│
││ investigating → identified → monitoring → resolved      │
││ Search takes up to 8 s for some workspaces.             │
││ • Updates follow here                                   │
││                                                         │
│● v4.2 · 4 Dec · [New]                              1d ago│
││ Saved views and a faster board                          │
││ • Saved views: keep a filter and its columns under a    │
││   name                                                  │
││ … 5 more lines                                          │
││                                                         │
│✓ Webhook deliveries delayed · 1 Dec                4d ago│
││ investigating → identified → monitoring → resolved      │
││ Deliveries ran up to 12 minutes late from 09:10 to 09:52│
││ UTC.                                                    │
││ … 3 more lines                                          │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ changelog · releases and incidents ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│▲ Search results slow · 5 Dec                                                                                                                         just now│
││ investigating → identified → monitoring → resolved                                                                                                          │
││ Search takes up to 8 s for some workspaces.                                                                                                                 │
││ • Updates follow here                                                                                                                                       │
││                                                                                                                                                             │
│● v4.2 · 4 Dec · [New]                                                                                                                                  1d ago│
││ Saved views and a faster board                                                                                                                              │
││ • Saved views: keep a filter and its columns under a name                                                                                                   │
││ • Boards open in half the time                                                                                                                              │
││ … 4 more lines                                                                                                                                              │
││                                                                                                                                                             │
│✓ Webhook deliveries delayed · 1 Dec                                                                                                                    4d ago│
││ investigating → identified → monitoring → resolved                                                                                                          │
││ Deliveries ran up to 12 minutes late from 09:10 to 09:52 UTC.                                                                                               │
││ • A queue worker stalled after a deploy                                                                                                                     │
││ … 2 more lines                                                                                                                                              │
││                                                                                                                                                             │
│● v4.1.3 · 29 Nov · [Fix]                                                                                                                               6d ago│
││ • Sparklines no longer drop the last point                                                                                                                  │
││ • A tree keeps its selection across a refresh                                                                                                               │
││                                                                                                                                                             │
│● v4.1 · 18 Nov · [Improved]                                                                                                                           17d ago│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯














                                                                                                                                    : commands  ? help  q quit
```

### month_grid

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "month_grid · net sales by day"
source = "cards"
kind = "calendar"
month = true
label = "net[].date"
value = "net[].net"
format = "money"
warn = -50
bad = -100
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ month_grid · net sales by d╮
│Mon Tue Wed Thu Fri Sat Sun │
│     1▲  2▼  3▼  4▲  5▲  6  │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ month_grid · net sales by day ───────────────────────────╮
│   Mon    Tue    Wed    Thu    Fri    Sat    Sun  week    │
│            1      2      3      4      5      6          │
│        +$621  −$177   −$80  +$433  +$176        +$973    │
│     7      8      9     10     11     12     13          │
│                                                          │
│    14     15     16     17     18     19     20          │
│                                                          │
│    21     22     23     24     25     26     27          │
│                                                          │
│    28     29     30     31                               │
│                                                          │
│Dec +$973 · 3 up · 2 down · best 1 Dec +$621              │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ month_grid · net sales by day ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│     Mon      Tue      Wed      Thu      Fri      Sat      Sun  week                                                                                          │
│                1        2        3        4        5        6                                                                                                │
│            +$621    −$177     −$80    +$433    +$176          +$973                                                                                          │
│       7        8        9       10       11       12       13                                                                                                │
│                                                                                                                                                              │
│      14       15       16       17       18       19       20                                                                                                │
│                                                                                                                                                              │
│      21       22       23       24       25       26       27                                                                                                │
│                                                                                                                                                              │
│      28       29       30       31                                                                                                                           │
│                                                                                                                                                              │
│Dec +$973 · 3 up · 2 down · best 1 Dec +$621                                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### tool_calls

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "tool_calls · an assistant's tools"
source = "cards"
kind = "calls"
items = "tool_calls"
fields = { input = "input", at = "started" }

# Things that move (motion2): markets, notifications, places, flows.
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ tool_calls · an assistant's╮
│▲ awaiting approval  send_e…│
│  to: "team@example.com" · …│
╰────────────────────── 5/5 ─╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ tool_calls · an assistant's tools ───────────────────────╮
│✓ done               search_web                       1.4s│
│  query: "shadcn charts" · limit: 5                       │
│  └ 5 results · ui.shadcn.com/charts first                │
│✓ done               fetch_page                       2.4s│
│  url: "https://example.com/pricing"                      │
│  └ 200 OK · 14 kB of HTML                                │
│✕ error              run_sql                          0.3s│
│  query: "select plan, count(*) from usage group by 1"    │
│  └ relation "usage" does not exist                       │
│◐ working            summarize                          4s│
│  pages: 3 · style: "bullets"                             │
│▲ awaiting approval  send_email                           │
│  to: "team@example.com" · subject: "Weekly digest"       │
│                                                          │
│                                                          │
╰──────────────────────────────────────────────────────────╯

                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ tool_calls · an assistant's tools ────────────────────────────────────────────────────────────────────────────────── 5 calls · ✕ 1 failed · ▓ 1 awaiting ────╮
│✓ done               search_web                                                                                                                           1.4s│
│  query: "shadcn charts" · limit: 5                                                                                                                           │
│  └ 5 results · ui.shadcn.com/charts first                                                                                                                    │
│✓ done               fetch_page                                                                                                                           2.4s│
│  url: "https://example.com/pricing"                                                                                                                          │
│  └ 200 OK · 14 kB of HTML                                                                                                                                    │
│✕ error              run_sql                                                                                                                              0.3s│
│  query: "select plan, count(*) from usage group by 1"                                                                                                        │
│  └ relation "usage" does not exist                                                                                                                           │
│◐ working            summarize                                                                                                                              4s│
│  pages: 3 · style: "bullets"                                                                                                                                 │
│▲ awaiting approval  send_email                                                                                                                               │
│  to: "team@example.com" · subject: "Weekly digest"                                                                                                           │
│                                                                                                                                                              │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





















                                                                                                                                    : commands  ? help  q quit
```

### orderbook

```toml
[[source]]
id = "markets"
file = "data/markets.json"
refresh_every = "2s"

[[panel]]
title = "orderbook · BTC-USD (sim)"
source = "markets"
kind = "orderbook"
items = "book"
warn = 2
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ orderbook · BTC-USD (sim) ─╮
│bid 62,874.5 │ ask 62,875.5 │
│spread 1.0 · 0.2 bp         │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ orderbook · BTC-USD (sim) ───────────────────────────────╮
│   price   size   total                              depth│
│62,881.5  2.490  12.401  ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,878.0  2.831   9.911        ▐▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,877.5  1.149   7.080                ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,877.0  1.436   5.931                   ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,876.5  2.383   4.495                       ▓▓▓▓▓▓▓▓▓▓▓▓│
│62,876.0  0.901   2.112                             ▐▓▓▓▓▓│
│62,875.5  1.211   1.211                                ▓▓▓│
│────────────────── spread 1.0 · 0.2 bp ───────────────────│
│62,874.5  1.832   1.832                              █████│
│62,874.0  0.641   2.473                            ▐██████│
│62,873.5  2.005   4.478                       ████████████│
│62,873.0  0.923   5.401                    ▐██████████████│
│62,872.5  1.206   6.607                 ▐█████████████████│
│62,872.0  1.304   7.911              █████████████████████│
│62,868.5  2.970  10.881      █████████████████████████████│
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ orderbook · BTC-USD (sim) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│   price   size   total                                                                                                                                  depth│
│62,884.5  2.999  21.436  ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,883.5  2.321  18.437                    ▐▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,882.5  3.715  16.116                                   ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,881.5  2.490  12.401                                                          ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,878.0  2.831   9.911                                                                         ▐▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,877.5  1.149   7.080                                                                                           ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,877.0  1.436   5.931                                                                                                  ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,876.5  2.383   4.495                                                                                                           ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,876.0  0.901   2.112                                                                                                                          ▓▓▓▓▓▓▓▓▓▓▓▓▓│
│62,875.5  1.211   1.211                                                                                                                               ▐▓▓▓▓▓▓▓│
│──────────────────────────────────────────────────────────────────── spread 1.0 · 0.2 bp ─────────────────────────────────────────────────────────────────────│
│62,874.5  1.832   1.832                                                                                                                           ▐███████████│
│62,874.0  0.641   2.473                                                                                                                       ▐███████████████│
│62,873.5  2.005   4.478                                                                                                           ████████████████████████████│
│62,873.0  0.923   5.401                                                                                                     ▐█████████████████████████████████│
│62,872.5  1.206   6.607                                                                                              █████████████████████████████████████████│
│62,872.0  1.304   7.911                                                                                      █████████████████████████████████████████████████│
│62,868.5  2.970  10.881                                                                   ▐███████████████████████████████████████████████████████████████████│
│62,867.5  1.803  12.684                                                        ▐██████████████████████████████████████████████████████████████████████████████│
│62,866.5  2.984  15.668                                      █████████████████████████████████████████████████████████████████████████████████████████████████│
│62,865.5  4.530  20.198         ▐█████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯














                                                                                                                                    : commands  ? help  q quit
```

### trades

```toml
[[source]]
id = "markets"
file = "data/markets.json"
refresh_every = "2s"

[[panel]]
title = "trades · BTC-USD tape (sim)"
source = "markets"
kind = "trades"
items = "trades"
large = 4
alert = 10
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ trades · BTC-USD tape (sim)╮
│▼ SELL 0.050 @ 62,874.5     │
│▲ BUY  0.002 @ 62,875.5     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ trades · BTC-USD tape …  buy 55% · 1.6/s · vwap 62,875.1 ╮
│19:46:40.343  ▼ SELL 0.050 @ 62,874.5   ▎                 │
│19:46:40.264  ▲ BUY  0.002 @ 62,875.5                     │
│19:46:39.799  ▲ BUY  0.159 @ 62,875.5   ▋                 │
│19:46:39.496  ▼ SELL 4.204 @ 62,874.5 ★ ████████████████  │
│19:46:38.731  ▲ BUY  0.577 @ 62,875.5   ██▎               │
│19:46:36.988  ▼ SELL 0.151 @ 62,874.5   ▋                 │
│19:46:36.227  ▼ SELL 0.803 @ 62,874.5   ███               │
│19:46:35.140  ▲ BUY  0.021 @ 62,875.5   ▏                 │
│19:46:32.406  ▲ BUY  0.381 @ 62,875.5   █▌                │
│19:46:31.407  ▼ SELL 0.376 @ 62,874.5   █▍                │
│19:46:31.159  ▲ BUY  0.012 @ 62,875.5                     │
│19:46:30.955  ▲ BUY  0.010 @ 62,875.5                     │
│19:46:30.047  ▲ BUY  0.006 @ 62,875.5                     │
│19:46:28.314  ▲ BUY  0.285 @ 62,875.5   █▏                │
╰──────────────────────────────────────────────────────────╯


                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ trades · BTC-USD tape (sim) ──────────────────────────────────────────────────────────────────────────────────────────────── buy 55% · 1.6/s · vwap 62,875.1 ╮
│19:46:40.343  ▼ SELL 0.050 @ 62,874.5   ▎                                                                                                                     │
│19:46:40.264  ▲ BUY  0.002 @ 62,875.5                                                                                                                         │
│19:46:39.799  ▲ BUY  0.159 @ 62,875.5   ▋                                                                                                                     │
│19:46:39.496  ▼ SELL 4.204 @ 62,874.5 ★ ████████████████                                                                                                      │
│19:46:38.731  ▲ BUY  0.577 @ 62,875.5   ██▎                                                                                                                   │
│19:46:36.988  ▼ SELL 0.151 @ 62,874.5   ▋                                                                                                                     │
│19:46:36.227  ▼ SELL 0.803 @ 62,874.5   ███                                                                                                                   │
│19:46:35.140  ▲ BUY  0.021 @ 62,875.5   ▏                                                                                                                     │
│19:46:32.406  ▲ BUY  0.381 @ 62,875.5   █▌                                                                                                                    │
│19:46:31.407  ▼ SELL 0.376 @ 62,874.5   █▍                                                                                                                    │
│19:46:31.159  ▲ BUY  0.012 @ 62,875.5                                                                                                                         │
│19:46:30.955  ▲ BUY  0.010 @ 62,875.5                                                                                                                         │
│19:46:30.047  ▲ BUY  0.006 @ 62,875.5                                                                                                                         │
│19:46:28.314  ▲ BUY  0.285 @ 62,875.5   █▏                                                                                                                    │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






















                                                                                                                                    : commands  ? help  q quit
```

### odometer

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "odometer · requests per second"
source = "metrics"
kind = "odometer"
value = "now.rps"
format = "number"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ odometer · requests per sec╮
│            150.1           │
│                            │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ odometer · requests per second ──────────────────────────╮
│                     ▀█  █▀▀ █▀█   ▀█                     │
│                      █  ▀▀█ █ █    █                     │
│                     ▀▀▀ ▀▀▀ ▀▀▀ ▀ ▀▀▀                    │
│                                                          │
╰──────────────────────────────────────────────────────────╯












                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ odometer · requests per second ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                       ▀█  █▀▀ █▀█   ▀█                                                                       │
│                                                                        █  ▀▀█ █ █    █                                                                       │
│                                                                       ▀▀▀ ▀▀▀ ▀▀▀ ▀ ▀▀▀                                                                      │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
































                                                                                                                                    : commands  ? help  q quit
```

### notifications

```toml
[[source]]
id = "inbox"
file = "data/inbox.json"
refresh_every = "2s"

[[panel]]
title = "notifications · inbox (sim)"
source = "inbox"
kind = "notifications"
items = "notifications"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ notifications…  ● 3 unread ╮
│✕ Webhook failed  just now ●│
│+9 older                    │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ notifications · inbox (sim) ───────────────── ● 3 unread ╮
│✕ Webhook failed                                just now ●│
│  POST /hooks/orders returned 502 three times             │
│◆ Deploy finished                                10s ago ●│
│  web 1110 is live in 2 regions                           │
│@ New comment on the launch doc                  19s ago ●│
│  "Can we move the date to Friday?"                       │
│$ Payment received                               28s ago  │
│  Invoice 1108 from Acme Corp · $54                       │
│✓ Export ready                                   37s ago  │
│  orders-1107.csv · 1.2 MB                                │
│◆ Refund needs approval                          46s ago  │
│  Order 1106 · $137 · asked by support                    │
│✕ Webhook failed                                 55s ago  │
│  POST /hooks/orders returned 502 three times             │
│+3 older                                                  │
│                                                          │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ notifications · inbox (sim) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────── ● 3 unread ╮
│✕ Webhook failed                                                                                                                                    just now ●│
│  POST /hooks/orders returned 502 three times                                                                                                                 │
│◆ Deploy finished                                                                                                                                    10s ago ●│
│  web 1110 is live in 2 regions                                                                                                                               │
│@ New comment on the launch doc                                                                                                                      19s ago ●│
│  "Can we move the date to Friday?"                                                                                                                           │
│$ Payment received                                                                                                                                   28s ago  │
│  Invoice 1108 from Acme Corp · $54                                                                                                                           │
│✓ Export ready                                                                                                                                       37s ago  │
│  orders-1107.csv · 1.2 MB                                                                                                                                    │
│◆ Refund needs approval                                                                                                                              46s ago  │
│  Order 1106 · $137 · asked by support                                                                                                                        │
│✕ Webhook failed                                                                                                                                     55s ago  │
│  POST /hooks/orders returned 502 three times                                                                                                                 │
│◆ Deploy finished                                                                                                                                     1m ago  │
│  web 1104 is live in 2 regions                                                                                                                               │
│+2 older                                                                                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



















                                                                                                                                    : commands  ? help  q quit
```

### reasoning

```toml
[[source]]
id = "thinking"
file = "data/thinking.json"
refresh_every = "2s"

[[panel]]
title = "reasoning · debugging a merge (sim)"
source = "thinking"
kind = "reasoning"
items = "thought"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ reasoning · debugging a mer╮
│◐ Thinking… 10s             │
│✓ Find where it breaks      │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ reasoning · debugging a merge (sim) ─────────────────────╮
│◐ Thinking… 10s                                           │
│✓ Find where it breaks [ci log]                           │
│◐ Read the merge [git diff] [config.rs]                   │
│○ Write the fix                                           │
││ Checking the merge: the config loader was edited on both│
││ sides.                                                  │
││ One side renamed refresh to refresh_every; the other    │
││ added a default.                                        │
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ reasoning · debugging a merge (sim) ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│◐ Thinking… 10s                                                                                                                                               │
│✓ Find where it breaks [ci log]                                                                                                                               │
│◐ Read the merge [git diff] [config.rs]                                                                                                                       │
│○ Write the fix                                                                                                                                               │
││ The test fails only on the merge commit, so start from the merge base.                                                                                      │
││ The base passes, so the conflict resolution changed something.                                                                                              │
││ Checking the merge: the config loader was edited on both sides.                                                                                             │
││ One side renamed refresh to refresh_every; the other added a default.                                                                                       │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
```

### globe

```toml
[[source]]
id = "edges"
file = "data/edges.json"
refresh_every = "2s"

[[panel]]
title = "globe · requests by edge region (sim)"
source = "edges"
kind = "globe"
items = "places"
suffix = "/min"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ globe · requests by edge re╮
│● Sydney 1,350/min          │
│● São Paulo 1,314/min       │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ globe · requests by edge region (sim) ───────────────────╮
│        ⢀⣠⣤⠶⠶⠒⠒⠒⠒⠒⠲⠤⣄⡀          ○ Sydney 1,350/min        │
│     ⢀⣴⣺●⢯Virginia 418/min      ● São Paulo 1,314/min     │
│   ⢀⣴⣿⠽⠿⢷⡚⣧⡀         ⣻  ⠙⢦⡀     ○ Mumbai 947/min          │
│  ⡰⠯⠿⠿⣷⡞⠙⠉⠉⢿⠒⢲⣀      ⠈⢳⡀  ⠉⢆    ○ Singapore 792/min       │
│ ⢰⠁   ⢸⠁   ⠈⢧ ⠁⠉⠑⣤     ⠈⠑⠒⣄⠈⡆   ○ Tokyo 690/min           │
│⢠⠇   São Paulo 1,314/min  ⠸⡀⠸⡄  ○ Oregon 536/min          │
│⢸      ⠈⠑⠆   ⠈●⠴⠃          ⡇ ⡇  ● Virginia 418/min        │
│⢨        ⡇   ⡰⠃           ⢸  ⡧  ○ London 387/min          │
│⢸        ⢘ ⢠⠝⠁            ⡏ ⣀⡇  ○ Frankfurt 382/min       │
│⠘⡆       ⢸⡆⣏             ⢰⣃⡰⣿⠃                            │
│ ⠸⡀       ⠣⢷⠞⠁            ⠉⢀⠇                             │
│  ⠱⣀        ⢠⡤            ⣀⠎                              │
│   ⠈⠢⡀     ⣠⡼⣿⢀⣀⡠⠴⢤⣄    ⢀⠔⠁                               │
│     ⠈⠣⢄⡀ ⠘⣏⣀⣉⠙⠉   ⣘⡷⢀⡠⠞⠁                                 │
│        ⠈⠉⠒⠦⠶⠾⠥⡤⠤⠤⠶⠛⠉⠁                                    │
│9 places · newest São Paulo just now                      │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ globe · requests by edge region (sim) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│            ⣀⣤⣴⠶⠶⠖⠒⠒⠒⠒⠒⠦⠤⣀⡀             ○ Sydney 1,350/min  34s ago                                                                                           │
│        ⣠⠴⣞●⠋Virginia 418/min⣀          ● São Paulo 1,314/min  just now                                                                                       │
│      ⣤⡮⢷⣾⣂⣈⣣              ⡖⠋⠉⠳⢦        ○ Mumbai 947/min  52s ago                                                                                             │
│    ⡠⡻⣫⣖⠉⢛⣉⣍⣀⢧⡄            ⢷⡀   ⠙⣄      ○ Singapore 792/min  46s ago                                                                                          │
│  ⢀⠼⠧⠟⠚⢿⡶⡞⠈⠁  ⢻⡉⠙⣆⡀         ⠳⣄   ⠈⠣⡀    ○ Tokyo 690/min  40s ago                                                                                              │
│  ⡎     ⡴⠁     ⢣⡀⠈ ⠋⠒⠦⡄      ⠈⠑⠲⠦⡀ ⢱    ○ Oregon 536/min  10s ago                                                                                             │
│ ⡜      ⢧       ⢳⡀  ⢀⡴⠁          ⢙⡆ ⢣   ● Virginia 418/min  16s ago                                                                                           │
│⢰⠁       São Paulo 1,314/min      ⣇ ⠈⡆  ○ London 387/min  22s ago                                                                                             │
│⢸          ⢘     ⢀●⠒⠁             ⡾  ⡇  ○ Frankfurt 382/min  28s ago                                                                                          │
│⢨          ⢨     ⡜⠁              ⢸⠁  ⡧                                                                                                                        │
│⢸          ⠈⡆  ⢳⠊                ⡸  ⢀⡇                                                                                                                        │
│⠸⡀          ⣇ ⡾⠁                 ⡇ ⢠⢾⠇                                                                                                                        │
│ ⢣          ⢹ ⡷ ⡀               ⠘⠦⠔⢫⡟                                                                                                                         │
│  ⢇          ⠳⠿⠎⠁                  ⡸                                                                                                                          │
│  ⠈⢢⡀           ⣠⡄               ⢀⡔⠁                                                                                                                          │
│    ⠑⣄          ⣿⣆   ⢀⣀⡀        ⣠⠊                                                                                                                            │
│      ⠓⢄⡀    ⢀⣿⠍⠱⢯⣴⡶⠛⠉ ⠉⠻⣤⡀  ⢀⡤⠚                                                                                                                              │
│        ⠉⠢⢄⣀ ⠈⠳⢤⠤⣤      ⣤⠴⣋⡠⠔⠉                                                                                                                                │
│            ⠉⠒⠢⠴⠾⠭⠤⡤⠤⠤⠶⠞⠛⠉                                                                                                                                    │
│9 places · newest São Paulo just now                                                                                                                          │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
















                                                                                                                                    : commands  ? help  q quit
```

### routes

```toml
[[source]]
id = "edges"
file = "data/edges.json"
refresh_every = "2s"

[[panel]]
title = "routes · requests between regions (sim)"
source = "edges"
kind = "routes"
items = "routes"
suffix = "/s"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ routes · requests between r╮
│● Singapore → Tokyo 2k/s    │
│● London → Virginia 1.6k/s  │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ routes · requests between regions (sim) ─────────────────╮
│        ⢀⣤⣴⣶⣶⣶⣿⣿⣿⠿⠿⣍⡉⠉⠉⠉⢉⣷⠋   ⠲⠶⠶⠂ ⠐⠒⣠⡠⢤⣀⣀⣀⠶⠷⠶⣤⣀⣀⡀⢠⣤⣄     │
│⠷⢦⣾⠍⢉⡉⠙⠉⠉⠉⠛⠛⠛⢛⡿⣿⣿⣿⡶⠈⢟⣀⡤⠒⠺⠷⠦  ⢀⠤⢪⣭⡉⠷⠶⠊⠛⠋⠙⠟⠈       ⠉⠉⠁⠈⢉⣉⢙⣋⡇│
│  ⠛⠛⠋⠉⠉⠵⣄⡀ ⣀⣀⠈⠓⠲⠗⢈⣙1.6k/s⠒⠒⢾●⣬●⣟Frankfurt         ⠲⣯⠉⢹⠟⠉  │
│  Oregon⠸●⠉1k/s⠲●⠟Virginia ⣖⣻⣖⣾⡷1k/s⢿⣧⡀        ⢤⣤⡖⣊● Tokyo│
│         ⠉⢷⣄ ⡴⠖⢲⡍⢳⡀       ⡠⠏⠁ ⠉⠒⠛⠺⣇ ⢶⣭⣪⣑⠦⡀    2k/s⠉⣇      │
│   ⠙⠂      ⠙⠢⠷⣻⡍521/s    ⢨⡇       ⠹⣧⣠⠴⠃⠈●⣬Mumbai⣇  ⢸      │
│               ⢛⡏⠉⠉⢳⢦     ⠙⠦⠴⠲⡄    Singapore⣿●⣣⣾⣛952/s    │
│               ⠸⡅   ⢯⠉⢑⡆      ⢱   ⠐⡇⢀       ⠈⠻⠯⢿⣿⢝⣿⣽⣿⠷⣤   │
│⠂               ⠈⢲  ⠘●⡞São Paulo  ⡴⢳⡿         ⢀⠤⠞⠉⠙⠛⢾ ⠠⡗ ⠂│
│                 ⡇ ⣄⡜⠁         ⢳⡤⠼ ⠈⠁        Sydney⡀●⠇  ⣀ │
│                ⢸⠇⡞⠉                   ⢀           ⠙⠏  ⣴⠞⠁│
│                ⠘⠺⠎⠋                   ⠈                  │
│● Singapore → Tokyo 2k/s                                  │
│● London → Virginia 1.6k/s                                │
│● Virginia → Oregon 1k/s                                  │
│8 routes · top Singapore → Tokyo 2k/s · ✕ 1 failed        │
╰──────────────────────────────────────────────────────────╯
                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ routes · requests between regions (sim) ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                         ⣀⡠⣤⣀⢤⣤⣀⡰⠤⣤⣤⣶⣶⣞⣿⣾⣿⣛⣁⢡⠯⠺⢸⣮⢺⠚⣙⠁⣈ ⠉⠈⠈⠁⠊ ⠉ ⠁⠈⠁⠈⠉⠘⣙⣔⠚ ⠂         ⠢⠰⢖⡲⠶⠶⠰⠒       ⠒⠒⠒⠂ ⡀⡀⢀⢀⣀⢀       ⢀⡀⡐⣒⢔⣰⢔⠖⢤⣄⡀⡀⣀         ⢀⡀⣀⢀⣀⣀⢀             │
│⣖⣆⣄⣀⡀⣠⣤⣰⡂⠒⠂⠂⠒⠂⠂⠂⠒⠂⠤⠤⠤⠒⠒⠺⠟⠞⠟⠿⠿⠜⠭⠿⠽⠷⠽⠿⠿⠿⠛⠿⢷⣟⣫⡏⢻⣭⡦⠒⢰⣢⣄⣀  ⠻⣦⠖ 1.6k/s⣤⡄⣠⣺⣓⣋⣁⢀⣀           ⡀⠤ ⠂⡒⣐⠂⠒⠖⣠⢠⡀⣤⣠⣤⢤ ⠊⠯⠻⠥⠆⠄⠴⠲⢅⣿⡟⠊⠈⠊⠈⠉         ⠈⠈⠉⠁⠈ ⠈⠈⠙⠑⠒⠒⠐⠛⠉⠁  ⠃⠐ ⠂⠒⠤⠄⠄⠤⠆⠐⠂⠰⡆│
│  ⠈⠉⠉⠱⠞⢭⣥⣤⡤⣤⡖⠶⠔⠠⠠⠤⠄⠤⣄⣀               ⠴⡌⣁⣉⣁⡛⠙⠺⡐⠛⠛⠾⠽⠵⢠⣀⡠⠤⠚⠓⠚⠙⠭⠋       ⠈⠉⠉⠑⠓⠢⠤⢀⣤⣤  ⠐⢦⣌⣥⣀⣤⠾⢥⣧⣤⡦⣦⣀⣈⣈⢁⣁⢀⣀⡀                                       ⡀⠠ ⠄⠠⠤⠠⢄⡦⠲⣰⠶⠄⠐⠖⠐ ⠛⠃│
│      ⠈⠉           Oregon⡄●⡠⠤⠒⠒⠋⠉1k/s⠓⠒⠢⠤⣀⠈⠚⠛  ⢀⡠⠴⣮⣭⣠⢿⣷⣤               London⢿●⠞⠋⠛●⠛⢋⠉⠉⠁   ⢀1k/s⠑⠒⠢⢤⣉863/s⢀⡀                             ⠈⠈⡩⢾⡧    ⠈⠚⠈⠈        │
│                        ⠮⡀                ⠉⠓●⣴Virginia                    ⢴⣉⣉⣉⣡⡒⣊⣈⣿⣗⣛⣿⠷⠦⣠⡖⣶⣟⣚⢋⣛⠛⠓⠂ ⠋⣮⢹⡖⠢⢄  ⠈⠈⠒⠠⢄⡀                 ⣤⣰⡄⣤⡤⡖⠘⢊⣈⣰⡻⠛⠁               │
│                         ⠈⠉⠳⢴⣦⣀     ⣀⠤⠤⠤⠤⠤⢤⢖⣊⡉⠈⠙⠢⣄                      ⢀⣀⠖⠉⠉⠉⠉    ⠑⠒⠒⠢⠶⠚⠛⠓⠔⠺⣽⣋    ⢠⣤⣀⣀⣀ ⠉⠒⠤⡀    ⠑⠂⢄              2k/s⠋⠻⠛⠋⠊●⢧Tokyo            │
│        ⠐⠲⢤⠄                 ⠈⠛⠉⠶⣀⣀⣘⢥⣀⣀⠤⣤⠐⠚⠛⢾⡤⣤⣤⣄521/s                 ⣶⠁                    ⠈⠺⣷⢤⡀  ⠈⠋⣉⣙⡿⠈⠉⠈⠛⠷● Mumbai⢶⢤ ⡀   ⣤⣦⢤⡲⠖⠋⣚⡁        ⢣                │
│                                   ⠈⠉⠉⠙⠚⠛⢭⣧⣀⣄⣠⠤⣶⠦⠤⠤⠤⣕⣄                ⠈⠫⢤⡀                     ⠈⠉⠿⠶⠶⢮⠍        ⠈⠣⣄⣼⣉    ⠈⠙⢹⣖⠢⢤⣤⠵⠋  ⡤⠟⣷⣶      952/s             │
│                                           ⣠⠞        ⠉⠻⡉⢳⣀⡀⣀             ⠈⠉⠊⠉⠉⠁⠉⠉⠓⢳⠂            ⢀⡠⠔⠒⠁            ⠈⠉     ⠙⠳⢟⢿●⠁Singapore⢄⣀⡀⣀⣀  ⠸⡄⢀             │
│                                           ⠛⢄⡀         ⠈⢆  ⠁⠈⠁⣑⠖                   ⠙⢦          ⠸⡁   ⡀                      ⠁⠒⠓⠾⠿⠭⠥⠼⣯⢧⡬⠍⠉⣉⣛⣡⠦⢥⡭⠽⣷⣟⠋⠒⠲⠤⣄        │
│⠂                                            ⠑⠐⠠⡄       ⠈⢳⡀ ⢀⡼⠁                    ⠰⣇        ⢀⡤⠔⠚⢠⡖⢚⠝                           ⢀⣀⣀⣠⠶⠊⠙⠋ ⠐⠓⠦⠞⠙⠲⣜⡆     ⣀⡒⠂   ⠴⠂│
│                                               ⣰⠁       ⢀⠴●⠉São Paulo               ⠈⠦⣀    ⢀⡠⠞⠁  ⠘⠒⠋                            ⢻⡀      ⡀       ⢹⢱     ⠉      │
│                                              ⣠⠋  ⡀⣀⢀⠷⠒⠋⠁                             ⠘⠒⠊⠉⠉⠁                                    ⠘⠓⠒⠉⠉⠉⠉⠁⠈⠙⠛⠳⠤⡤⣤⣤●⠉Sydney ⢀⣲⣦⣤ │
│                                             ⢠⡟ ⣀⡶⠋⠁ ⡀                                                      ⢠⡀                                ⠙⠉       ⠖⠾⠟⠋⠉  │
│                                             ⠈⠑⠚⠛⠒⠂⠈⠉⠁                                                                                                        │
│● Singapore → Tokyo 2k/s                                                                                                                                      │
│● London → Virginia 1.6k/s                                                                                                                                    │
│● Virginia → Oregon 1k/s                                                                                                                                      │
│● London → Mumbai 1k/s                                                                                                                                        │
│● Tokyo → Sydney 952/s                                                                                                                                        │
│● Frankfurt → Singapore 863/s                                                                                                                                 │
│8 routes · top Singapore → Tokyo 2k/s · ✕ 1 failed                                                                                                            │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯














                                                                                                                                    : commands  ? help  q quit
```

### column_chart

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "column_chart · revenue by month"
source = "charts2"
kind = "column_chart"
label = "months[].month"
value = "months[].revenue"
format = "compact"
prefix = "$"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ column_chart · revenue by m╮
│Dec $48.2k · max Nov $52.1k │
│total $506.1k · …           │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ column_chart · revenue by month ─────────────────────────╮
│   $60k┤                                                  │
│                                            ▁▁▁ ▅▅▅       │
│                                ▁▁▁ ▃▃▃ ▆▆▆ ███ ███ ███   │
│        ▃▃▃         ▅▅▅ ▇▇▇ ▂▂▂ ███ ███ ███ ███ ███ ███   │
│        ███ ▁▁▁ ▇▇▇ ███ ███ ███ ███ ███ ███ ███ ███ ███   │
│   $30k┤███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███   │
│        ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███   │
│        ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███   │
│        ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███   │
│     $0┤███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███ ███   │
│        Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec   │
│last Dec $48.2k · total $506.1k · max Nov $52.1k · …      │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ column_chart · revenue by month ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                             $60k┤                                                                         $49k   $52.1k  $48.2k                              │
│                                                                                  $42.8k  $44.1k  $46.3k  ▁▁▁▁▁▁  ▅▅▅▅▅▅                                      │
│                                  $38.4k                  $39.9k  $41.2k  $37.5k  ▁▁▁▁▁▁  ▃▃▃▃▃▃  ▆▆▆▆▆▆  ██████  ██████  ██████                              │
│                                  ▃▃▃▃▃▃   $31k   $35.6k  ▅▅▅▅▅▅  ▇▇▇▇▇▇  ▂▂▂▂▂▂  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                                  ██████  ▁▁▁▁▁▁  ▇▇▇▇▇▇  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                             $30k┤██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                                  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                                  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                                  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                               $0┤██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████  ██████                              │
│                                  Jan     Feb     Mar     Apr     May     Jun     Jul     Aug     Sep     Oct     Nov     Dec                                 │
│last Dec $48.2k · total $506.1k · max Nov $52.1k · min Feb $31k · 12 columns                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### diverging_bar

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "diverging_bar · movers, change %"
source = "charts2"
kind = "diverging_bar"
label = "movers[].symbol"
value = "movers[].change"
format = "number"
suffix = "%"
warn = -4
bad = -8
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ diverging_bar · movers, cha╮
│▲ INITC +15.3%              │
│4 up · 2 down · …           │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ diverging_bar · movers, change % ────────────────────────╮
│INITC         │████████████████████████████ ▲ +15.34%     │
│GLOBX         │███████████▏                  ▲ +6.12%     │
│UMBRL         │█████▎                        ▲ +2.87%     │
│WAYNE         │█▊                            ▲ +0.95%     │
│ACME       ▐██│                              ▼ −1.41%     │
│HOOLI ████████│                               ▼ −4.3% warn│
│4 up · 2 down · best INITC +15.34% · worst HOOLI −4.3%    │
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ diverging_bar · movers, change % ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│INITC                               │██████████████████████████████████████████████████████████████████████████████████████████████████████████ ▲ +15.34%     │
│GLOBX                               │██████████████████████████████████████████▎                                                                 ▲ +6.12%     │
│UMBRL                               │███████████████████▉                                                                                        ▲ +2.87%     │
│WAYNE                               │██████▋                                                                                                     ▲ +0.95%     │
│ACME                      ██████████│                                                                                                            ▼ −1.41%     │
│HOOLI ██████████████████████████████│                                                                                                             ▼ −4.3% warn│
│4 up · 2 down · best INITC +15.34% · worst HOOLI −4.3%                                                                                                        │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### combo

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "combo · revenue and margin"
source = "charts2"
kind = "combo"
label = "months[].month"
series = [
  { path = "months[].revenue", title = "revenue", format = "compact", prefix = "$" },
  { path = "months[].margin", title = "margin", format = "int", suffix = "%" },
]
target = 30
warn = 28
bad = 25
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ combo · revenue and margin ╮
│revenue $48.2k · margin 31% │
│revenue total $506.1k · …   │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ combo · revenue and margin ──────────────────────────────╮
│▓ revenue $48.2k  ● margin 31%                            │
│ $60k┤                                  ⢀⠤⠒⠑⠢⣀       ├34% │
│                                     ⣀⠤⠊⠁ ▃▃▃ ⠉⠢⡀ ▂▂▂     │
│                      ⣀⢄▁     ▃▃▃ ⣀⠔⠊ ▓▓▓ ▓▓▓ ▓▓⠑⢄▓▓▓     │
│      ▆▆▆     ▃▃▃ ▓⡠⠔⠉▓▓⠣⡀▅▅▅ ▓⡠⠔⠉▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ⠣⡀▓     │
│ $30k┤▓▓▓ ▅▅▅ ▓⢀⡠⠒⠉▓▓ ▓▓▓⠈⢆⢀⡠⠒⠉▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓├31% │
│      ▓▓▓┄▓▓▓┄⡰⠁▓┄▓▓▓┄▓▓▓┄▓⠁▓┄▓▓▓┄▓▓▓┄▓▓▓┄▓▓▓┄▓▓▓┄▓▓▓ 30% │
│      ▓⠢⡀ ▓▓▓⡰⠁▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓     │
│      ▓▓⠑⢄▓▓⡰⠁▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓     │
│   $0┤▓▓▓ ⠣⡰⠁ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓ ▓▓▓├27% │
│      Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec     │
│revenue total $506.1k · margin avg 31% · …                │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ combo · revenue and margin ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│▓ revenue $48.2k  ● margin 31%                                                                                                                                │
│                           $60k┤                                                                     ⣀⡠⠤⠔⠒⠉⠑⠒⠤⢄⣀⡀             ├34%                            │
│                                                                                              ⢀⣀⡠⠤⠒⠊⠉   ▃▃▃▃▃▃  ⠈⠉⠒⠤⡀▇  ▂▂▂▂▂▂                                │
│                                                                ⢀⣀⠤⣀▁▁          ▃▃▃▃▃▃  ⢀⣀⠤⠔⠒⠉⠁ ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓⠈⠑⠢⣀▓▓▓▓▓▓                                │
│                                ▆▆▆▆▆▆          ▃▃▃▃▃▃  ▓▓⣀⡠⠤⠒⠊⠉⠁▓▓▓⠑⠢⢄ ▅▅▅▅▅▅  ▓▓⣀⡠⠤⠒⠊⠉⠁▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ⠑⠢⢄▓▓▓                                │
│                           $30k┤▓▓▓▓▓▓  ▅▅▅▅▅▅  ▓▓▓⢀⣀⠤⠔⠒⠊⠉▓▓▓▓  ▓▓▓▓▓▓ ⠉⠢⢄⡀⢀⣀⠤⠔⠒⠊⠉▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓├31%                            │
│                                ▓▓▓▓▓▓┄┄▓▓▓▓▓▓┄┄▓⡠⠊⠁▓▓┄┄▓▓▓▓▓▓┄┄▓▓▓▓▓▓┄┄▓▓⠈⠁▓▓┄┄▓▓▓▓▓▓┄┄▓▓▓▓▓▓┄┄▓▓▓▓▓▓┄┄▓▓▓▓▓▓┄┄▓▓▓▓▓▓┄┄▓▓▓▓▓▓ 30%                            │
│                                ▓▓⠐⠤⡀▓  ▓▓▓▓▓▓⢀⡠⠊▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓                                │
│                                ▓▓▓▓⠈⠑⠢⣀▓▓▓▓⢀⠔⠁ ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓                                │
│                             $0┤▓▓▓▓▓▓  ⠑⠢⢄⠔⠁▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓  ▓▓▓▓▓▓├27%                            │
│                                Jan     Feb     Mar     Apr     May     Jun     Jul     Aug     Sep     Oct     Nov     Dec                                   │
│revenue total $506.1k · margin avg 31% · last Dec $48.2k · 31% · 12 columns                                                                                   │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### waterfall

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "waterfall · MRR movement this month"
source = "charts2"
kind = "waterfall"
items = "mrr"
format = "compact"
prefix = "$"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ waterfall · MRR movement th╮
│$40k → $48.2k · net +$8.2k  │
│4 steps                     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ waterfall · MRR movement this month ─────────────────────╮
│   $54.5k┤        +$12.1k ██████┈┈▓▓▓▓▓▓                  │
│                  ██████┈┈+$2.4k  −$2.4k┈┈▓▓▓▓▓▓  $48.2k  │
│                  ██████                  ▀▀▀▀▀▀  ▃▃▃▃▃▃  │
│                  ██████                  −$3.9k  ▒▒▒▒▒▒  │
│           $40k   ██████                          ▒▒▒▒▒▒  │
│   $42.2k┤▁▁▁▁▁▁┈┈██████                          ▒▒▒▒▒▒  │
│          ▒▒▒▒▒▒                                  ▒▒▒▒▒▒  │
│          ▒▒▒▒▒▒                                  ▒▒▒▒▒▒  │
│          ▒▒▒▒▒▒                                  ▒▒▒▒▒▒  │
│    ≈$30k┤≈≈≈≈≈≈                                  ≈≈≈≈≈≈  │
│          start   new     expans… contra… churn   end     │
│start $40k · end $48.2k · net +$8.2k · 4 steps            │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ waterfall · MRR movement this month ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                     $54.5k┤        +$12.1k ██████┈┈▓▓▓▓▓▓                                                                    │
│                                                                    ██████┈┈+$2.4k  −$2.4k┈┈▓▓▓▓▓▓  $48.2k                                                    │
│                                                                    ██████                  ▀▀▀▀▀▀  ▃▃▃▃▃▃                                                    │
│                                                                    ██████                  −$3.9k  ▒▒▒▒▒▒                                                    │
│                                                             $40k   ██████                          ▒▒▒▒▒▒                                                    │
│                                                     $42.2k┤▁▁▁▁▁▁┈┈██████                          ▒▒▒▒▒▒                                                    │
│                                                            ▒▒▒▒▒▒                                  ▒▒▒▒▒▒                                                    │
│                                                            ▒▒▒▒▒▒                                  ▒▒▒▒▒▒                                                    │
│                                                            ▒▒▒▒▒▒                                  ▒▒▒▒▒▒                                                    │
│                                                      ≈$30k┤≈≈≈≈≈≈                                  ≈≈≈≈≈≈                                                    │
│                                                            start   new     expans… contra… churn   end                                                       │
│start $40k · end $48.2k · net +$8.2k · 4 steps                                                                                                                │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### depth

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "depth · BTC-USD order book"
source = "charts2"
kind = "depth"
items = "book"
format = "number"
window = 0.08
warn = 25
bad = 50
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ depth · BTC-USD order book ╮
│mid 62,874.5                │
│bids 230.4 within 0.08% · … │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ depth · BTC-USD order book ──────────────────────────────╮
│mid 62,874.5 · spread 0.5 (0.08 bp) · bids 230.4 · asks 2…│
│250┤▂                         ┊                           │
│    █▅                        ┊                          ▄│
│    ██▅                       ┊                        ▃▓▓│
│    ████▄▄                    ┊                      ▓▓▓▓▓│
│125┤███████▃                  ┊                    ▃▓▓▓▓▓▓│
│    ██████████▂               ┊                ▁▄▓▓▓▓▓▓▓▓▓│
│    ████████████▃             ┊             ▁▓▓▓▓▓▓▓▓▓▓▓▓▓│
│    ███████████████▅▃▁▁       ┊         ▂▄▄▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│  0┤████████████████████▄▃▂▂▁▁┊▁▁▂▂▃▄▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│    62,824.2              62,874.5                62,924.8│
│bids 230.4 within 0.08% · asks 208.81 · imbalance +5% · … │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ depth · BTC-USD order book ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│mid 62,874.5 · spread 0.5 (0.08 bp) · bids 230.4 · asks 208.81 within 0.08% · book 293.11 / 265.18                                                            │
│250┤▂                                                                           ┊                                                                             │
│    █▅▅▅                                                                        ┊                                                                            ▄│
│    ████▅▅▅▅                                                                    ┊                                                                     ▃▃▃▃▓▓▓▓│
│    ████████████▄▄▄▄                                                            ┊                                                                 ▓▓▓▓▓▓▓▓▓▓▓▓│
│125┤███████████████████▃▃▃▃                                                     ┊                                                         ▃▃▃▃▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│    ███████████████████████████▂▂▂▂                                             ┊                                              ▁▁▁▁▄▄▄▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│    ███████████████████████████████████▃▃▃                                      ┊                                      ▁▁▁▁▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│    ██████████████████████████████████████████▅▅▅▅▃▃▃▃▁▁▁                       ┊                           ▂▂▂▄▄▄▄▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│  0┤█████████████████████████████████████████████████████████▄▄▄▄▃▃▃▃▂▂▂▂▁▁▁▁▁▁▁┊▁▁▁▁▁▁▁▁▂▂▂▃▃▃▃▄▄▄▄▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│    62,824.2                                                                62,874.5                                                                  62,924.8│
│bids 230.4 within 0.08% · asks 208.81 · imbalance +5% · book 293.11 bid / 265.18 ask · 48 levels                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### sankey

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "sankey · visits to plans this week"
source = "charts2"
kind = "sankey"
items = "funnel"
format = "compact"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ sankey · visits to plans th╮
│12.1k in · 4 stages         │
│top Signup → Free 63% · …   │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ sankey · visits to plans this week ──────────────────────╮
│Referral 1.7k █⡛⠻⠶⣶⣤⣀⣀                                    │
│               ⠈⠑⡀ ⠈⠉⠛⠛⠿█⣿⣿⣶⣶⣤⣀⣀                          │
│  Direct 2.8k █⣿⣿⣿⣿⣿⣿⣿⣿⣿█⣿⣿⣿⣿⣿⣿⣿⣿⣿█                       │
│              █⣭⣍ ⠈⡀⣀⣤⣶⣶█Signup …⣿█Free 4.…⠿█Pro 1.7k     │
│                ⢉⣳⣴⣾⣿⣿⣿⣿█⣶⣶⣤⣉⠉⠛⠻⠿⠿█    ⣰⡿⠋                │
│              █⣿⣿⣿⣿⣿⣿⡟⢛⣭█⠿⢿⣿⣿⣷⣦⣄⡀   ⢀⣴⡾⠋⣠⣴⡾⠿█Lapsed 720   │
│    Google 6k █⣿⣿⡿⠟⠋⢳⣔⢍    ⠈⠙⠿⣿⣿⣿⣿█Trial 3k               │
│              █⣭⣥⣤⣤⣠⣎⣈⣻⣿█     ⠈⠙⠻⠿█⣶⣿⣯⣥⣶⠶⠾⠿⠿█Team 520     │
│              █⠿⠿⠿⣿⣿⣿⣿⣿⣿█Bounce …                         │
│                ⣀⠜⠁⢀⣀⣤⣤⣭█                                 │
│  Social 1.6k █⣿⣵⠶⠾⠛⠉⠉                                    │
│12.1k in · 4 stages · top Signup → Free 63% · 13 flows    │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ sankey · visits to plans this week ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│Referral 1.7k █⣛⣛⡛⠛⠛⠛⠿⠿⠿⠷⠶⠶⠶⠶⠶⣶⣶⣶⣤⣤⣤⣤⣤⣤⣤⣀⣀⣀⣀⣀⣀⣀⣀⡀                                                                                                             │
│                 ⠈⠉⠉⠉⠒⠒⠤⠤⣀⡀          ⠉⠉⠉⠉⠉⠉⠙⠛⠛⠛⠛⠛⠛⠛⠛⠛⠻⠿⠿⠿⠿█⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⣶⣶⣶⣶⣶⣶⣶⣶⣤⣤⣤⣤⣤⣤⣤⣀⣀⣀⣀⣀⣀⣀⣀⡀                                                                 │
│  Direct 2.8k █⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿█⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿█                                                       │
│              █⣭⣭⣭⣭⣭⣭⣍⣉⣉⡉      ⠈⠉⠒⠤⣀⡀  ⢀⣀⣀⣀⣠⣤⣤⣤⣤⣴⣶⣶⣶⣶⣶⣶⣶⣶⣶█Signup 7.9k⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿█Free 4.9k                  ⢀⣀⣀⣠⣤⣤⣴⣶⣶⣶⡾⠿⠿⠿⠿⠿█Pro 1.7k   │
│                    ⠉⠉⣉⣙⣛⣛⣿⣶⣶⣤⣤⣤⣶⣶⣶⣾⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿█⣶⣶⣶⣶⣶⣶⣶⣶⣶⣶⣤⣤⣤⣤⣄⣉⣉⣉⡉⠉⠉⠉⠉⠙⠛⠛⠛⠛⠛⠛⠛⠛⠻⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿█                  ⣀⣀⣠⣤⣴⣶⣶⡿⠿⠿⠛⠛⠋⠉⠉⠁                     │
│              █⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⠿⠿⣿⠿⠛⠛⠛⠛⣛⣛⣋⣉⣭⣭⣭█⠿⠿⠿⠿⠿⠿⢿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣷⣶⣶⣶⣦⣤⣤⣤⣄⣀⣀⣀⣀⣀             ⢀⣀⣀⣀⣠⣤⣤⣴⣶⣶⣾⡿⠿⠿⠛⠛⠉⠉⠁⣀⣀⣀⣠⣤⣤⣤⣴⣶⣶⣶⡶⠾⠿⠿⠿⠿⠿⠿█Lapsed 720 │
│    Google 6k █⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⡿⠿⠿⠿⠟⠛⠛⠛⠋⠉⠉⠉⠉⠛⠛⢷⣶⣶⣤⣿⣗⣚⣻⠭⢍⣉⣁                 ⠉⠉⠉⠉⠛⠛⠛⠻⠿⠿⠿⢿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿█Trial 3k⠛⠛⣛⣋⣉⣉⣤⣤⣤⣴⣶⣶⡶⠿⠛⠛⠛⠉⠉⠉⠉⠁                         │
│              █⣭⣭⣭⣭⣭⣭⣭⣥⣤⣤⣤⣤⣤⣤⣤⣤⣤⣤⣀⣀⣀⣀⣠⣤⣶⣖⣛⣉⣉⣀⣀⣈⣉⣉⣛⣛⣛⣿⣿⣿⣿⣿⣿█                           ⠉⠉⠉⠉⠛⠛⠛⠛⠛⠻⠿⠿⠿⠿⠿⠿█⣶⣶⣶⣚⣛⣿⣿⣿⣿⣿⣿⣭⣭⣭⣭⣭⣤⣤⣤⣶⣶⣶⣶⣶⣶⠶⠶⠶⠶⠶⠶⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿█Team 520   │
│              █⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⠿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿█Bounce 4.2k                                                                                        │
│                   ⢀⣀⣀⣀⣤⡤⠴⠶⠚⠛⠉⠁      ⢀⣀⣀⣀⣀⣀⣀⣠⣤⣤⣤⣤⣤⣤⣤⣤⣤⣭⣭⣭⣭█                                                                                                   │
│  Social 1.6k █⣿⣿⣿⣯⣭⣭⣽⣶⣶⡶⠶⠶⠶⠶⠶⠾⠿⠿⠛⠛⠛⠛⠛⠛⠛⠉⠉⠉⠉⠉⠉⠉⠉⠁                                                                                                             │
│12.1k in · 4 stages · top Signup → Free 63% · 13 flows                                                                                                        │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### radial

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "radial · activity rings today"
source = "charts2"
kind = "radial"
label = "activity[].ring"
value = "activity[].done"
max = "activity[].goal"
format = "number"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ radial · activity rings tod╮
│Move 70%                    │
│3 rings · 1 full · …        │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ radial · activity rings today ───────────────────────────╮
│   ⢀⣠⣴⣶⣿⣿⣿⣿⣶⣦⣄⡀                                           │
│ ⢀⣴⣿⠟⣫⣵⣶⣶⣶⣶⣮⣝⠻⣿⣦⡀                                         │
│⢀⣾⡿⣡⣿⠟⣠⣴⣶⣶⣮⣝⠻⣿⣌⢿⣷⡀                                        │
│⣼⣿⢱⣿⢀⣾⡿⠋⠉⠉⠙⢿⣷⡹⣿⡎⣿⣧  ● Move 420 / 600 70%                  │
│⣿⣿⢸⣿⢸⣿⡇    ⢸⣿⡇⣿⡇⣿⣿  ● Exercise 27 / 60 45%                │
│⢀⣀⡀⣿⠈⢿⣷⣄⣀⣀⣠⣾⡿⣱⣿⢇⣿⡟  ● Stand 12 / 12 100% ✓                │
│⠈⢿⣷⡀⣿⣦⠙⠻⠿⠿⢟⣫⣴⣿⢋⣾⡿⠁                                        │
│ ⠈⠻⣿⣦⣄⡀⠿⠿⠿⠈⢟⣫⣴⣿⠟⠁                                         │
│   ⠈⠙⠻⠿⣿⣿⣿⣿⠿⠟⠋⠁                                           │
│3 rings · 1 full · lowest Exercise 45%                    │
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ radial · activity rings today ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│   ⢀⣠⣴⣶⣿⣿⣿⣿⣶⣦⣄⡀                                                                                                                                               │
│ ⢀⣴⣿⠟⣫⣵⣶⣶⣶⣶⣮⣝⠻⣿⣦⡀                                                                                                                                             │
│⢀⣾⡿⣡⣿⠟⣠⣴⣶⣶⣮⣝⠻⣿⣌⢿⣷⡀                                                                                                                                            │
│⣼⣿⢱⣿⢀⣾⡿⠋⠉⠉⠙⢿⣷⡹⣿⡎⣿⣧  ● Move 420 / 600 70%                                                                                                                      │
│⣿⣿⢸⣿⢸⣿⡇    ⢸⣿⡇⣿⡇⣿⣿  ● Exercise 27 / 60 45%                                                                                                                    │
│⢀⣀⡀⣿⠈⢿⣷⣄⣀⣀⣠⣾⡿⣱⣿⢇⣿⡟  ● Stand 12 / 12 100% ✓                                                                                                                    │
│⠈⢿⣷⡀⣿⣦⠙⠻⠿⠿⢟⣫⣴⣿⢋⣾⡿⠁                                                                                                                                            │
│ ⠈⠻⣿⣦⣄⡀⠿⠿⠿⠈⢟⣫⣴⣿⠟⠁                                                                                                                                             │
│   ⠈⠙⠻⠿⣿⣿⣿⣿⠿⠟⠋⠁                                                                                                                                               │
│3 rings · 1 full · lowest Exercise 45%                                                                                                                        │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
```

### share_area

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "share_area · visits by channel, share"
source = "charts2"
kind = "share_area"
label = "channels[].week"
series = ["channels[].organic", "channels[].paid", "channels[].social", "channels[].referral"]
format = "int"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ share_area · visits by chan╮
│organic 36% ▼ ·             │
│largest organic 36% · …     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ share_area · visits by channel, share ───────────────────╮
│█ organic 36% ▼ · ▓ paid 30% ▲ · ▒ social 24% ▲ · ░ refer…│
│100%┤░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│
│     ▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒│
│     ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│ 50%┤███████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│     █████████████████████████████████████████████████████│
│     █████████████████████████████████████████████████████│
│  0%┤█████████████████████████████████████████████████████│
│     W1                                                W12│
│largest organic 36% · organic ▼ −15 pts since W1 · …      │
╰──────────────────────────────────────────────────────────╯






                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ share_area · visits by channel, share ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│█ organic 36% ▼ · ▓ paid 30% ▲ · ▒ social 24% ▲ · ░ referral 7% ▼                                                                                             │
│100%┤░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│
│     ▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒│
│     ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│ 50%┤███████████████████▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│     █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████│
│     █████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████│
│  0%┤█████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████████│
│     W1                                                                                                                                                    W12│
│largest organic 36% · organic ▼ −15 pts since W1 · 12 points                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























                                                                                                                                    : commands  ? help  q quit
```

### beam

```toml
[[source]]
id = "connectors"
file = "data/connectors.json"
refresh_every = "2s"

[[panel]]
title = "beam · connectors into an agent (sim)"
source = "connectors"
kind = "beam"
items = "edges"
suffix = "/min"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ beam · connectors into an a╮
│● github → agent 37.3/min   │
│+5 more                     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ beam · connectors into an agent (sim) ───────────────────╮
│● github ─ 37.3/min ─╮ ╭───────╮                          │
│                     ╰─┤       │ ╭─ 44.3/min ── ● slack   │
│● stripe ── 43.8/min ──┤ agent ├─╯                        │
│                   ╭───┤       │                          │
│● linear ──────────╯ ╭─┤       ├─╮                        │
│                     │ ╰───────╯ ╰─ 91.7/min ── ● postgres│
│● gmail ─ 17.1/min ──╯                                    │
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ beam · connectors into an agent (sim) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│● github ────────────────────────── 37.3/min ──────────────────────────╮ ╭───────╮                                                                            │
│                                                                       ╰─┤       │ ╭────────────────────────── 44.3/min ─────────────────────────── ● slack   │
│● stripe ─────────────────────────── 43.8/min ───────────────────────────┤ agent ├─╯                                                                          │
│                                                                     ╭───┤       │                                                                            │
│● linear ───────────────────────── 8.5/min ──────────────────────────╯ ╭─┤       ├─╮                                                                          │
│                                                                       │ ╰───────╯ ╰────────────────────────── 91.7/min ─────────────────────────── ● postgres│
│● gmail ────────────────────────── 17.1/min ───────────────────────────╯                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### radar

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "radar · product scores, out of 10"
source = "charts2"
kind = "radar"
label = "scores[].axis"
series = ["scores[].ours", "scores[].rival"]
max = 10
format = "int"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ radar · product scores, out╮
│6 axes                      │
│ours best quality 9 · …     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ radar · product scores, out of 10 ───────────────────────╮
│● ours  ▲ rival                                           │
│                          quality                         │
│                           ⡀⠄●⠄                           │
│                        ⡀⠄⡢⠔⠉▲⠢⢅⠂⠄⡀                       │
│                 ux  ⡀⠄⣁⠔⢊⡠⠔⠉⠅⠉⠖⡳⢤⣀⠂⠄⡀ speed              │
│                     ⠅●⡢▲⡊  ⢀⠅⡀  ⡁⢮▲⠁⡂                    │
│                     ⠅ ⣯⠃ ⢒⠌⡀⠅⡀⢕⠂⡔⢩⠇ ⡂                    │
│                     ⠅ ⢸  ⢐⡀⠂⠅⠂●⠎ ⢸  ⡂                    │
│                     ⠅ ▲●⠂⠁⠁⠂⠕⢈⠎⢁⣢▲  ⡂                    │
│               docs  ⠅⡂⠁⠈⠙⠷⡖⠢▲⣞⠩⠑  ⠁⡂⠆ cost               │
│                       ⠁⠂⠄ ⠈⠣●   ⡀⠂⠁                      │
│                          ⠁⠂⠄⡅⠄⠂⠁                         │
│                          support                         │
│ours best quality 9 · worst cost 3 · …                    │
╰──────────────────────────────────────────────────────────╯


                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ radar · product scores, out of 10 ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                               quality                                                                                        │
│                                                                ⡀⠄●⠄⡀                                                                                         │
│                                                             ⡀⠄⣂⠔⠉▲⠢⡀⠂⠄⡀                                                                                      │
│                                                      ux  ⡀⠄⢁⠤⠊⣀⠔⠊⠅⠋⠞⠶⣄ ⠁⠄⡀ speed                                                              ● ours  ▲ rival│
│                                                         ⡃●⠖⡁⡤⠖⠁  ⡅  ⠁⠂⠝●▲⠂⠅                                                          quality       9        7│
│                                                         ⡂ ⡇▲⠁⠄⡀⠄⠁⠅⠁⠄⡀⠄⡱⡃⡇ ⠅                                                          speed         7        8│
│                                                         ⡂ ⠸⡇  ⠅⠁⡂⠅⡂⠁⣢⠊ ⡺  ⠅                                                          cost          3        6│
│                                                         ⡂ ⢠⣇ ⡀⠅⡁ ⠅ ●⠇⡀⢀⡇  ⠅                                                          support       8        5│
│                                                         ⡂ ▲●⠧⣀⣀ ⠁⠇⢡⣃⠤⡒▲⠂⡀ ⠅                                                          docs          6        7│
│                                                    docs ⠂⠅⡀  ⠈⠣⡍⡑▲⡏⠄⠂   ⡀⠅⠃cost                                                      ux            8        6│
│                                                            ⠁⠂⡀ ⠈⠢●   ⡀⠂⠁                                                                                     │
│                                                               ⠁⠂⠄⡅⠄⠂⠁                                                                                        │
│                                                               support                                                                                        │
│ours best quality 9 · worst cost 3 · rival best speed 8 · worst support 5 · 6 axes                                                                            │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






















                                                                                                                                    : commands  ? help  q quit
```

### stepper

```toml
[[source]]
id = "checkout"
file = "data/checkout.json"
refresh_every = "2s"

[[panel]]
title = "stepper · an order checking out (sim)"
source = "checkout"
kind = "stepper"
label = "steps[].name"
value = "steps[].state"
elapsed = "steps[].seconds"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ stepper · an order checking╮
│   ✓ ━━━━ ✓ ━━━━ ◑ ━╾── ○   │
│ Cart  Shipp… Payme… Confi… │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ stepper · an order checking out (sim) ───────────────────╮
│✓ Cart ━━━━━━ ✓ Shipping ━━━━━━ ◑ Payment ━━╾─── ○ Confirm│
│step 3 of 4 · Payment 40%                                 │
╰──────────────────────────────────────────────────────────╯














                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ stepper · an order checking out (sim) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│✓ Cart ━━━━━━━━━━ ✓ Shipping ━━━━━━━━━━ ◑ Payment ━━━━────── ○ Confirm                                                                                        │
│step 3 of 4 · Payment 40%                                                                                                                                     │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


































                                                                                                                                    : commands  ? help  q quit
```

### marquee

```toml
[[source]]
id = "headlines"
file = "data/headlines.json"
refresh_every = "5s"

[[panel]]
title = "marquee · headlines (sim)"
source = "headlines"
kind = "marquee"
value = "news[].title"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ marquee · headlines (sim) ─╮
│A strong week for small c +7│
╰────────────────────────────╯

  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ marquee · headlines (sim) ───────────────────────────────╮
│A strong week for small caps +7                           │
╰──────────────────────────────────────────────────────────╯















                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ marquee · headlines (sim) ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│A strong week for small caps · Copper climbs on demand hopes · Housing starts beat forecasts · Jobless claims fall · Gold steadies near its high +3           │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



































                                                                                                                                    : commands  ? help  q quit
```

### carousel

```toml
[[source]]
id = "highlights"
file = "data/highlights.json"
refresh_every = "5s"

[[panel]]
title = "carousel · this month's highlights (sim)"
source = "highlights"
kind = "carousel"
items = "cards"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ carousel · this month's hig╮
│    Revenue $48.6k ▲ 13%    │
│          ● ○ ○ ○          ›│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ carousel · this month's highlights (sim) ────────────────╮
│                          Revenue                         │
│                       █ █ █▀█   █▀▀                      │
│                     $ ▀▀█ █▀█   █▀█ k                    │
│                         ▀ ▀▀▀ ▀ ▀▀▀                      │
│                           ▲ 13%                          │
│                     this month so far                    │
│                         ● ○ ○ ○                         ›│
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ carousel · this month's highlights (sim) ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                            Revenue                                                                           │
│                                                                         █ █ █▀█   █▀▀                                                                        │
│                                                                       $ ▀▀█ █▀█   █▀█ k                                                                      │
│                                                                           ▀ ▀▀▀ ▀ ▀▀▀                                                                        │
│                                                                             ▲ 13%                                                                            │
│                                                                       this month so far                                                                      │
│                                                                           ● ○ ○ ○                                                                           ›│
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### orbit

```toml
[[source]]
id = "fleet"
file = "data/fleet.json"
refresh_every = "2s"

[[panel]]
title = "orbit · the fleet by state (sim)"
source = "fleet"
kind = "orbit"
items = "agents"
fields = { centre = 'lead ?? "lead"', message = "last_line", at = "since" }
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ orbit · the …  ▓ 2 blocked ╮
│◐ core · writing docs/GALLER│
│+6 more                     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ orbit · the fleet by state (sim) ─────────── ▓ 2 blocked ╮
│                        ⡀⡀⣀⢀ ⡀⡀⣀⢀⢀                        │
│                 ⢀⢀⠄⠂⠂⠁⠁          ⠈⠈⠐⠐⠠⡀⡀                 │
│              ⢀⠄⠊      ⢀⢀⢀⠠⠠⠄⠤⠠⠠⢀⢀       ⠑⠠⡀              │
│            ⡠⠐⠁    ⢀⠄⠒⠈           ⠈⠈⠐⠄⡀    ⠈⠂⢄            │
│           ⡨     ⡠⠊     ⢀⢀⠠⠠⠄◐ core   ⠈⠂⢄     ⢅           │
│          ⡘     ⡔     ⡠⠊         ⠈⠁⢂     ⠣     ⢃          │
│        motion ▲     ⡨              ⠣    ⠈▲ research      │
│          ⠇  recipes ◐    ◉ lead    ◐ charts   ⠸○ review  │
│          ⠣     ⢃     ⠑⠄⡀         ⡠⠊    ⢀⠜     ⠜          │
│           ⠣⡀    ⠑⠄⡀    ⠈⠐⠐⠐⠐◐ agents  ⡠⠁    ⢀⠜           │
│            ⠈⢂     ⠈⠂⠄⢄           ⢀⡀⠄⠊⠈     ⡐⠁            │
│              ⠁⠢⠠⡀     ⠈⠈⠈⠐⠐⠐⠐⠐⠐⠈⠈      ⢀⠄⠔⠈              │
│                  ⠑⠐⠠⢀⢀⢀          ⡀⡀⡀⠄⠂⠊                  │
│                        ⠈⠈⠁⠁⠁⠈⠈⠈⠁⠁                        │
╰──────────────────────────────────────────────────────────╯


                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ orbit · the fleet by state (sim) ─────────────────────────────────────────────────────────────────────────────────────────────────────────────── ▓ 2 blocked ╮
│                                                                         ⢀⢀⢀⢀⡀⡀⡀⣀⢀⢀⢀                                                                          │
│                                                                   ⡀⡠⠐⠐⠈⠈           ⠈⠈⠈⠐⠠⠄⡀                                                                   │
│                                                               ⢀⡠⠐⠁      ⢀⢀⢀⠠⠄⠄⠄⠄⠤⢀⢀       ⠉⠐⠄⡀                                                               │
│                                                             ⢀⠂⠁     ⡀⠔⠈⠈           ⠈⠈⠐⠄⢄     ⠈⠢⡀                                                             │
│                                                            ⡰⠁    ⢀⠄⠊     ⡀⡀⠄⠤ ◐ core    ⠈⠢⡀    ⠈⠢                                                            │
│                                                           ⡘     ⡠⠃    ⢀⠔⠈          ⠁⠢⡀    ⠈⡂    ⠈⢢                                                           │
│                                                          motion ▲     ⡅              ⢨     ▲ research                                                        │
│                                                           ⡇   recipes ◐    ◉ lead    ⢘◐ charts   ⢨○ review                                                   │
│                                                           ⢢     ⠑⠄    ⠈⠢⢀          ⡀⠔⠁    ⢀⠆     ⠎                                                           │
│                                                            ⠑⡀    ⠈⠢⡀     ⠁⠁⠂⠒ ◐ agents  ⡀⠔⠁    ⢀⠜                                                            │
│                                                             ⠈⠢⡀    ⠈⠈⠂⠄⣀            ⢀⠄⠄⠊     ⢀⠔⠁                                                             │
│                                                               ⠈⠂⠤⢀      ⠈⠈⠐⠐⠐⠐⠐⠐⠐⠈⠈⠈      ⢀⠄⠊                                                                │
│                                                                   ⠁⠂⠂⠤⢀⢀           ⢀⢀⢀⠄⠄⠂⠉                                                                   │
│                                                                         ⠈⠈⠈⠈⠈⠈⠈⠈⠈⠈⠈                                                                          │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






















                                                                                                                                    : commands  ? help  q quit
```

### leaderboard

```toml
[[source]]
id = "cards"
file = "data/cards.json"
refresh_every = "2s"

[[panel]]
title = "leaderboard · top accounts"
source = "cards"
kind = "bar"
label = "leaders[].name"
value = "leaders[].revenue"
rank = true
fields = { detail = "leaders[].domain" }
format = "money"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ leaderboard · top accounts ╮
│1  Acme Ltd      $12,430.00 │
│+6 more                     │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ leaderboard · top accounts ──────────────────────────────╮
│1  AL  Acme Ltd     acme.example        ███████ $12,430.00│
│2  BF  Blue Finch   bluefinch.example   █████▏   $9,130.00│
│3  CC  Cobalt & Co  cobalt.example      ████▉    $8,730.00│
│4  DL  Dune Labs    dunelabs.example    ████▊    $8,380.00│
│5  EW  Ember Works  ember.example       ███▌     $6,230.00│
│6  FH  Fern Hollow  fernhollow.example  ██▍      $4,130.00│
│7  GB  Granite Bay  granite.example     █▋       $2,930.00│
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ leaderboard · top accounts ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│1  AL  Acme Ltd     acme.example        ████████████████████████████████████████ $12,430.00                                                                   │
│2  BF  Blue Finch   bluefinch.example   █████████████████████████████▍            $9,130.00                                                                   │
│3  CC  Cobalt & Co  cobalt.example      ████████████████████████████▏             $8,730.00                                                                   │
│4  DL  Dune Labs    dunelabs.example    ███████████████████████████               $8,380.00                                                                   │
│5  EW  Ember Works  ember.example       ████████████████████                      $6,230.00                                                                   │
│6  FH  Fern Hollow  fernhollow.example  █████████████▎                            $4,130.00                                                                   │
│7  GB  Granite Bay  granite.example     █████████▍                                $2,930.00                                                                   │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### range_bar

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "range_bar · 52-week range, last price"
source = "charts2"
kind = "range_bar"
label = "stocks[].sym"
value = "stocks[].last"
low = "stocks[].low52"
high = "stocks[].high52"
close = "stocks[].prev"
format = "number"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ range_bar · 52-week range, ╮
│ACME  176.8 ├─────────┊●───┤│
│GLOBX  42.1 ├───────────●┊─┤│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ range_bar · 52-week range, last price ───────────────────╮
│ACME  176.8 124.2 ├───────●──┤ 198.2 71% of range  ▲ +1.2%│
│GLOBX  42.1    31 ├────────●─┤ 44.9  79% of range  ▼ −2.1%│
│INITC  88.4  60.2 ├─────────┊● 88.4  100% of range ▲ +2.9%│
│UMBRL  12.3  11.8 ●┊─────────┤ 25.4  3% of range   ▼ −4.7%│
│WAYNE 310.5   250 ├───────●──┤ 330   75% of range  ▲ +1.8%│
│HOOLI  61.2    58 ├●─────────┤ 96.3  8% of range   ▲ +1.8%│
│INITC at its high 88.4 · lowest UMBRL 3% of range · 6 rows│
╰──────────────────────────────────────────────────────────╯









                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ range_bar · 52-week range, last price ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ACME  176.8 124.2 ├───────────────────────────────┊●─────────────┤ 198.2 71% of range  ▲ +1.2%                                                                │
│GLOBX  42.1    31 ├─────────────────────────────────────●──┊─────┤ 44.9  79% of range  ▼ −2.1%                                                                │
│INITC  88.4  60.2 ├──────────────────────────────────────────┊───● 88.4  100% of range ▲ +2.9%                                                                │
│UMBRL  12.3  11.8 ├─●─┊──────────────────────────────────────────┤ 25.4  3% of range   ▼ −4.7%                                                                │
│WAYNE 310.5   250 ├───────────────────────────────┊───●──────────┤ 330   75% of range  ▲ +1.8%                                                                │
│HOOLI  61.2    58 ├──┊●──────────────────────────────────────────┤ 96.3  8% of range   ▲ +1.8%                                                                │
│INITC at its high 88.4 · lowest UMBRL 3% of range · 6 rows                                                                                                    │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯





























                                                                                                                                    : commands  ? help  q quit
```

### bump

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "bump · top pages by visits, rank by week"
source = "charts2"
kind = "bump"
label = "pages[].week"
series = ["pages[].docs", "pages[].pricing", "pages[].blog", "pages[].signup", "pages[].changelog"]
format = "int"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ bump · top pages by visits,╮
│#1 signup ▲1                │
│leader signup since W6 · …  │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ bump · top pages by visits, rank by week ────────────────╮
│#1 ●⠤⠤⠤⠤●⡀   ⢀▲⠤⠤⠤⠤▲⠤⠤⠤⠤▲⡀   ⢀■⠤⠤⠤⠤■⠤⠤⠤⠤⠤■ ■ signup ▲1    │
│         ⠈⠑⣤⠊⠁           ⠈⠑⣤⠊⠁                            │
│#2 ▲⣀⣀⣀⣀▲⠔⠊ ⠑⠢●⣀⣀⣀⣀●    ■⠔⠊ ⠑⠢▲⣀⣀⣀⣀▲     ○ ○ changelog ▲2 │
│                    ⠑⢄⣀⠔⠁           ⠑⠢⡀ ⡜                 │
│                    ⡠⠊⠉⠢⡀             ⢈⠮⢄                 │
│#3 ◆⠉⠉⠉⠉◆⠉⠉⠉⠉⠉◆⠤⡀⢀⠤■    ●⠉⠉⠉⠉⠉●⠉⠉⠉⠉●⠢⢤⠊  ▲ ▲ pricing ▼1   │
│               ⣀⠜⠣⣀                 ⡰⠁⠑⢄⡀                 │
│#4 ■⠒⠒⠒⠒■⠒⠒⠒⠒⠒■    ◆⠒⠒⠒⠒◆⢄⡀ ⢀⡠○⠒⠒⠒⠒○⠁   ⠈● ● docs ▼1      │
│                          ⢈⠶⡁                             │
│#5 ○⠤⠤⠤⠤○⠤⠤⠤⠤⠤○⠤⠤⠤⠤○⠤⠤⠤⠤○⠊⠁ ⠈⠑◆⠤⠤⠤⠤◆⠤⠤⠤⠤⠤◆ ◆ blog ▼1      │
│   W1                                   W8                │
│leader signup since W6 · …                                │
╰──────────────────────────────────────────────────────────╯




                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ bump · top pages by visits, rank by week ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│#1 ●⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤●⠤⣀⣀             ⢀⣀⡠▲⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤▲⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤▲⢄⣀⡀            ⢀⣀⡠■⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤■⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤■ ■ signup ▲1    │
│                          ⠉⠉⠑⠒⢢⣤⣤⣤⣤⠒⠒⠉⠉⠁                                             ⠈⠉⠑⠒⠒⣤⣤⣤⣤⠒⠒⠊⠉⠁                                                           │
│#2 ▲⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀▲⣀⠤⠤⠒⠒⠊⠉⠁    ⠉⠉⠒⠒⠢⠤⢄●⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀●⡀                 ⣀■⡠⠤⠔⠒⠊⠉⠉    ⠉⠉⠑⠒⠢⠤⢄▲⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀▲⣀                 ⢀○ ○ changelog ▲2 │
│                                                               ⠈⠉⠑⠒⠒⠤⠤⣀⣀⣀⣀⡠⠤⠔⠒⠒⠉⠉                                          ⠉⠉⠒⠒⠤⠤⢄⣀⡀    ⢀⡠⠔⠊⠁                 │
│                                                               ⢀⣀⡠⠤⠤⠒⠒⠉⠉⠉⠉⠑⠒⠢⠤⠤⣀⣀                                                  ⠈⣉⠵⠒⠚⠥⠤⣀⣀                  │
│#3 ◆⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉◆⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉◆⠉⠒⠒⠤⠤⣀⣀⡀   ⢀⣀⣀⠤⠤⠒⠒⠉■⠁                 ⠉●⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉●⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉⠉●⠉⠒⠒⠤⠤⣀⣀⡤⠒⠉        ⠉▲ ▲ pricing ▼1   │
│                                              ⣀⣀⠤⠤⠜⠛⠛⠛⠣⠤⠤⣀⣀                                                                ⢀⡠⠔⠊⠁ ⠈⠉⠑⠒⠢⠤⠤⣀⣀                    │
│#4 ■⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒■⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒■⠒⠉⠉             ⠉⠉⠒◆⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒◆⠢⠤⢄⣀⡀        ⢀⣀⡠⠤⠔○⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒⠒○⠊⠁              ⠉⠉⠒● ● docs ▼1      │
│                                                                                       ⢈⣉⣉⠶⠶⠶⠶⣉⣉⡁                                                             │
│#5 ○⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤○⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤○⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤○⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤○⠔⠒⠊⠉⠁        ⠈⠉⠑⠒⠢◆⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤◆⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤⠤◆ ◆ blog ▼1      │
│   W1                                                                                                                                       W8                │
│leader signup since W6 · biggest climb changelog ▲2 in W8 · 5 items over 8 periods                                                                            │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
























                                                                                                                                    : commands  ? help  q quit
```

### boxplot

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "boxplot · request latency by service, ms"
source = "charts2"
kind = "boxplot"
label = "latency[].svc"
value = "latency[].ms"
format = "int"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ boxplot · request latency b╮
│api p50 188 · IQR 157–203   │
│…                           │
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ boxplot · request latency by service, ms ────────────────╮
│api         ├─▒▒│──┤       ·   ·     p50 188 · IQR 157–203│
│auth     ├─│▒┤     ·                 p50 96 · IQR 76–107  │
│search      ├───▒▒▒│▒▒─┤             p50 257 · IQR 196–306│
│db     ·├▒│▒┤·       ·  ·            p50 66 · IQR 52–76   │
│       0            300          600                      │
│widest search IQR 196–306 · highest p50 search 257 · …    │
╰──────────────────────────────────────────────────────────╯










                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ boxplot · request latency by service, ms ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│api                          ├──────────▒▒▒▒▒▒▒│▒▒▒───────────┤                                  ·                   ·                   p50 188 · IQR 157–203│
│auth             ├─────▒▒▒▒│▒▒▒──┤                            ·                                                                          p50 96 · IQR 76–107  │
│search                       ├───────────────────▒▒▒▒▒▒▒▒▒▒▒▒▒│▒▒▒▒▒▒▒▒▒▒─────────┤                                                      p50 257 · IQR 196–306│
│db      ·     ├───▒▒▒│▒▒──────┤  ·                                       ·         ·                                                     p50 66 · IQR 52–76   │
│       0                                                              300                                                            600                      │
│widest search IQR 196–306 · highest p50 search 257 · 8 outliers · 165 samples · 4 groups                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯






























                                                                                                                                    : commands  ? help  q quit
```

### icicle

```toml
[[source]]
id = "charts2"
file = "data/charts2.json"
refresh_every = "5s"

[[panel]]
title = "icicle · cloud spend by team, $ a month"
source = "charts2"
kind = "icicle"
items = "spend"
format = "int"
size = "large"
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ icicle · cloud spend by tea╮
│eng 75% › infra 55%         │
│12,380 in all · 3 levels · …│
╰────────────────────────────╯
  : commands  ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ icicle · cloud spend by team, $ a month ─────────────────╮
│all                                                 12,380│
│███████████████████████████████████████████ ███████ ████ ▌│
│eng 75%                                     sales   ops   │
│███████████████████████ ██████████ ████████ ███ ██ ▌██ █ ▌│
│infra 42%               web 18%    data 16% crm           │
│██████████████ █████ ██ █████ ████ ██████ █               │
│compute 25%    stor…    api   fro… wareh…                 │
│12,380 in all · 3 levels · 20 parts · biggest eng 75%     │
╰──────────────────────────────────────────────────────────╯








                                : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ icicle · cloud spend by team, $ a month ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│all                                                                                                                                                     12,380│
│██████████████████████████████████████████████████████████████████████████████████████████████████████████████████████ ██████████████████████ ███████████ ███ │
│eng 75%                                                                                                                sales 14%              ops 8%          │
│█████████████████████████████████████████████████████████████████ ███████████████████████████ ████████████████████████ ██████████ ███████ ███ ████████ ██ ███ │
│infra 42%                                                         web 18%                     data 16%                 crm 7%     outrea…     support         │
│███████████████████████████████████████ █████████████████ ███████ ███████████████ ███████████ ███████████████████ ████                                        │
│compute 25%                             storage 12%       network api 10%         frontend 8% warehouse 12%       pip…                                        │
│12,380 in all · 3 levels · 20 parts · biggest eng 75%                                                                                                         │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯




























                                                                                                                                    : commands  ? help  q quit
```

### a2ui

```toml
[[source]]
id = "a2ui"
file = "data/a2ui.json"
refresh_every = "2s"

[[panel]]
id = "deploy"
title = "a2ui · a server's own panel"
source = "a2ui"
kind = "a2ui"
path = "card"
height = 12
```

30x6:

```text
 ◆ Gallery · eve…  ⟳ refresh
╭ a2ui · a server's own panel╮
│ Deploy api v2.14           │
│ ✓ build passed             │
╰────────────────────────────╯
  a           ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ a2ui · a server's own panel ─────────────────────────────╮
│ Deploy api v2.14                                         │
│ ✓ build passed                                           │
│ ✓ tests 412 passed                                       │
│ ◐ canary 5% of traffic                                   │
│ ○ rollout waits for you                                  │
│ ┌──────────────────────────────────────────────────────┐ │
│ │ Acknowledge                                          │ │
│ └──────────────────────────────────────────────────────┘ │
│                                                          │
│                                                          │
╰──────────────────────────────────────────────────────────╯






  a Acknowledge                 : commands  ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ a2ui · a server's own panel ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ Deploy api v2.14                                                                                                                                             │
│ ✓ build passed                                                                                                                                               │
│ ✓ tests 412 passed                                                                                                                                           │
│ ◐ canary 5% of traffic                                                                                                                                       │
│ ○ rollout waits for you                                                                                                                                      │
│ ┌──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┐ │
│ │ Acknowledge                                                                                                                                              │ │
│ └──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘ │
│                                                                                                                                                              │
│                                                                                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯


























  a Acknowledge                                                                                                                     : commands  ? help  q quit
```

<!-- end of captures -->
