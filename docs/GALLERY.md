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

### line

```toml
[[source]]
id = "metrics"
file = "data/metrics.json"
refresh_every = "2s"

[[panel]]
title = "line · requests per second"
source = "metrics"
kind = "line"
value = "series[].rps"
label = "series[].t | time"
size = "large"
```

30x6:

```text
● live · 2s  updated just now
╭ line · requests per second ╮
│▄▅▅▁▅▃▃▅▅▃▃▃▃▆▆▅▆▆▇▇▇▇▆▆▇▅▆█│
│150.1 now · 92.5 to 150.1   │
╰ 19:45 · 92.5 ──────────────╯
               ? help  q quit
```

60x20:

```text
 ◆ Gallery · ev… ● live · 2s  updated just now   ⟳ refresh
╭ line · requests per second ──────────────────────────────╮
│160│⡇                                                     │
│   │⡇                                                     │
│   │⡇                                             ⢀⢄     ⡜│
│   │⡇                                          ⢠⡀⡰⠁ ⠑⢄⢀⡄⢠⠃│
│   │⡇                             ⣄ ⢀       ⢀⠏⢦⠃⠑⠁    ⠁⢣⡎ │
│   │⡇                            ⡜⠈⡆⢸⡆ ⡸⢹   ⡸          ⠘  │
│   │⡇                ⡀         ⡆⢀⠇ ⡇⡇⠘⣄⠇⠈⡆ ⢀⠇             │
│125│⡇              ⢀ ⣧  ⢀⠖⠔⡄  ⢸⢱⢸  ⢱⡇ ⠈  ⠉⠉⠊              │
│   │⡇           ⡄⡸⠢⠻⡀⡟⡄⢀⠎  ⠘⡄ ⡇⠸⡜  ⢸                      │
│   │⡇  ⢠⡀⢀     ⢠⢣⠇  ⣿ ⠱⡸    ⠈⠙  ⠃                         │
│   │⡇ ⡀⡜⠑⠹⡀    ⢸⠘   ⢹  ⠁                                  │
│   │⡇⢠⢇⡇  ⡇⢠⠓⡄ ⡜                                          │
│   │⡇⡸⠸   ⢱⠃ ⠘⠤⠃                                          │
│90 │•⠃                                                    │
│   └──────────────────────────────────────────────────────│
│   19:45                                             19:46│
╰ 19:45 · 92.5 ────────────────────────────────────────────╯
                                             ? help  q quit
```

160x40:

```text
 ◆ Gallery · every panel kind                                                                                        ● live · 2s  updated just now   ⟳ refresh
╭ line · requests per second ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│160│⡇                                                                                                                                                         │
│   │⡇                                                                                                                                                         │
│   │⡇                                                                                                                                                         │
│   │⡇                                                                                                                                                        ⢀│
│   │⡇                                                                                                                                      ⡠⡀               ⢀⠎│
│   │⡇                                                                                                                                   ⣀⠔⠊ ⠈⠢⡀             ⡜ │
│   │⡇                                                                                                                            ⡀   ⢠⠒⠉      ⠈⠑⠢⡀  ⢀⠴⡀    ⡰⠁ │
│   │⡇                                                                                                                   ⢀⠖⠒⠒⢄   ⡜⠈⠢⡀⡔⠁           ⠈⠑⠔⠁ ⠱⡀  ⢠⠃  │
│   │⡇                                                                                    ⢀⢄                             ⡸    ⠑⢄⠎   ⠈                   ⢣ ⢠⠃   │
│   │⡇                                                                                   ⢀⠎ ⠑⢄    ⡸⡄      ⡰⠒⠤⡄          ⢀⠇                               ⢣⠃    │
│   │⡇                                                                                  ⢀⠎   ⠘⡄   ⡇⠘⡄    ⢠⠃  ⠸⡀         ⡸                                      │
│   │⡇                                                                             ⡄    ⡜     ⢇  ⢰⠁ ⠘⡄   ⡜    ⢣        ⢀⠇                                      │
│   │⡇                                                ⢠                           ⡜⢱   ⢠⠃     ⢸  ⡸   ⠈⠢⡀⢰⠁    ⠈⡆      ⢠⠊                                       │
│125│⡇                                                ⡜⢇         ⣀   ⣀⢄          ⡜ ⠘⡄  ⡸      ⠈⡆ ⡇     ⠈⠃      ⠘⠒⠊⠉⠑⠢⠔⠁                                        │
│   │⡇                                          ⢀⡄    ⡇⠘⡄      ⡠⠊ ⠉⠒⠉ ⠈⠢⡀       ⡸   ⢇ ⢀⠇       ⢣⢰⠁                                                             │
│   │⡇                                     ⢀⠦⢄⡀⡠⠃⢸   ⢸  ⢱    ⢀⠎         ⠑⡄     ⢰⠁   ⠸⡀⢸        ⠸⡸                                                              │
│   │⡇                                ⢀⢧   ⡜  ⠈   ⡇  ⡜   ⢇   ⡜           ⠈⢢   ⢀⠇     ⡇⡇         ⠃                                                              │
│   │⡇                                ⢸ ⢇ ⢠⠃      ⠸⡀ ⡇   ⠈⢆ ⡰⠁             ⠉⠒⠢⠎      ⠸                                                                         │
│   │⡇         ⡸⠢⡀ ⡠⠺⡀                ⡇ ⠘⡄⡎        ⢇⢸     ⠈⢦⠃                                                                                                  │
│   │⡇        ⢀⠇ ⠈⠊  ⢇               ⢰⠁  ⠘         ⠸⡜                                                                                                          │
│   │⡇   ⢀⢆   ⢸      ⢸      ⡠⡀       ⡎              ⠁                                                                                                          │
│   │⡇   ⡸⠈⢆  ⡇       ⡇   ⡠⠊ ⠈⠑⢄    ⢠⠃                                                                                                                         │
│   │⡇  ⢀⠇ ⠈⢆⢸        ⢱ ⢀⠜     ⠈⢆   ⡸                                                                                                                          │
│   │⡇  ⡜   ⠈⠇        ⠈⡦⠃        ⠣⠤⠒⠃                                                                                                                          │
│   │•⣀⣠⠃                                                                                                                                                      │
│90 │⡇                                                                                                                                                         │
│   └──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────│
│   19:45                                                                                                                                                 19:46│
╰ 19:45 · 92.5 ────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯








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
│                                                         █│
│    ▂                           ▂  ▂                     █│
│   ▅█    █                      █  █   █         █       █│
│   ██    █ ▅   ▅               ██  █   █ █▅   ▅  █       █│
│   ██▂ █ █ █  ██ ▅▂█     █   ▂ ██  █   ████   ██▂█ █     █│
╰ 1 · 0 ───────────────────────────────────────────────────╯










                                             ? help  q quit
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
                                                                                                                                                 ? help  q quit
```

<!-- end of captures -->
