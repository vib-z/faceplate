# <img src="docs/media/logo/faceplate-mark.svg" width="36" height="36" alt=""> faceplate

Faceplate shows your Claude Code and Codex sessions in one terminal dashboard. See who needs an answer, who is still working and who has finished a turn. A supervising agent can read the same board as JSON. Add live data from MCP tools, commands and files with [one TOML file](docs/DASHBOARDS.md).

On macOS, install with Homebrew. For Linux or Cargo, see [Install](#install).

```sh
brew install vib-z/tap/faceplate
faceplate agents --demo
```

The demo runs offline with seven made-up sessions. It needs no account and reads no session files. In **Sessions**, Claude Code on `billing-api` needs you. Codex on `web-app` is **waiting for you**. The other five are working.

<img src="docs/media/agents.gif" width="640" alt="faceplate agents: one session needs you, one waits for your reply, five are working, with today's cost and the latest tool calls (made-up sessions from --demo)">

Press `q` to quit. With `jq`, pick out the waiting turn from the same demo.

```sh
faceplate --json agents --demo | jq '[.agents.sessions[] | select(.state == "waiting for you") | {project, tool, state}]'
```

```json
[{"project":"web-app","tool":"Codex","state":"waiting for you"}]
```

Run `faceplate agents` to read your own local sessions. A `?` marks a guess. A long build can look like a permission prompt. The full board can show prompts, paths and tool arguments. Check it before sharing.

**Try the inbox.** Run `faceplate agents --help`. If it lists both `--inbox` and `--redact`, open the two-session demo with `faceplate agents --demo --inbox`. Press `q` to quit, then run `faceplate --json agents --demo --inbox --redact` for redacted JSON.

The 0.1.3 release has neither flag. If either is missing, [build from a checkout](docs/AGENTS-BOARD.md#inbox-from-source) and check `./target/debug/faceplate agents --help` for both flags before trying the redacted demo.

```sh
./target/debug/faceplate --json agents --demo --inbox --redact
```

Read the first [inbox item](docs/AGENTS.md#read-the-inbox) for its reason and signal. Redaction replaces projects and session IDs with aliases for this run. Tool names, counts, reasons and timing remain visible.

## Install

On macOS, with Homebrew:

```sh
brew install vib-z/tap/faceplate
```

On Linux, with the shell installer (use brew on a Mac: this installer skips its checksum check where `sha256sum` is missing, as on a stock Mac):

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vib-z/faceplate/releases/latest/download/faceplate-installer.sh | sh
```

Or build it with cargo, Rust 1.90 or newer:

```sh
cargo install --git https://github.com/vib-z/faceplate --locked
```

Each installs one binary, `faceplate`. Start with `faceplate agents --demo`. The gallery ships inside the binary. The recipes read files from the repo, so clone it to run them:

```sh
git clone https://github.com/vib-z/faceplate
cd faceplate
```

Recipes on simulated data need Python 3 (standard library only).

## Use it from Claude Code

The repo is a Claude Code plugin with one skill that teaches an agent to install faceplate, build and check a board, and read boards as JSON. Inside Claude Code, type these two commands, in this order:

```text
/plugin marketplace add vib-z/faceplate
/plugin install faceplate@faceplate
```

The plugin is the [plugins/faceplate/](plugins/faceplate/skills/faceplate/SKILL.md) folder, and that folder is all an install copies. Read the skill there first if you like.

## Teach a board by pointing

Point at a counter and say “call this Backlog and warn at twenty”. In the [Teach demo](docs/site/teach.html), GPT-6.3 Astra read a narrated recording. Faceplate matched the readings to three of 72 local fields and built a terminal board. Try `faceplate teach --demo` in a source build. [Run it against fresh data or teach your own board](docs/TEACH.md). You need aligned JSON samples and reviewed observations. The CLI does the matching locally.

## Replay a handoff

In a source build with [Replay](docs/REPLAY.md), run `faceplate replay --demo`. At five seconds the speaker says nobody needs a reply. The terminal still shows a pending question. Step through the observations in a browser or read them as JSON. Replay accepts a local agent stream or reviewed observations from a clip. The sample uses GPT-6.3 Astra in Codex to read the recording.

## What it is

faceplate draws live terminal dashboards that you and your agents both read. A dashboard is one TOML file: the sources to read (MCP tools, commands and files), the panels to draw from them, and the actions you may run. It has 92 panel kinds, including numbers, charts, tables, agent panels and server-drawn A2UI, 33 ready recipes and a gallery of every kind on made-up data. It moves where the data moves: panels enter, numbers settle and changed cells flash, in your terminal's own colours. Every board can also be read as JSON, once or as a stream of changes, so an agent sees what you see.

It runs on macOS and Linux. In an interactive terminal it draws live; outside Rex, with its output piped, it prints the board once as text. In [Rex](https://www.superlogical.com/rex) it opens in a split pane beside you.

**Links, Markdown files and tables.** Text panels draw clickable links. Click a `.md` path to open it in the board’s reader. Tables draw as grids.

## Why it exists

The goal is agents that run a company by themselves: always on, on any machine and any OS, acting on live feedback from the real world. For that, people and agents need the same live picture of what is happening, one they can both check and rely on before they act.

faceplate is step one. You write one board in TOML. faceplate draws it for you in the terminal, and your agents read the same panel data as JSON, once or as a stream of changes. Reading a board grants no permission to act. You choose and confirm each dashboard action.

## Try it in 30 seconds

1. The gallery, every kind on made-up data:

   ```sh
   faceplate dash gallery
   ```

2. A recipe. Recipes live in the repo and run a small simulator with Python 3, so clone it first. Review the exact command and folder before deciding whether to confirm:

   ```sh
   git clone https://github.com/vib-z/faceplate && cd faceplate
   faceplate dash recipes/trading-desk.toml
   ```

3. Your own board. Save this as `board.toml` with a `stats.json` beside it:

   ```toml
   title = "My first board"
   stale_after = "10m"

   [[source]]
   id = "stats"
   file = "stats.json"

   [[source]]
   id = "prs"
   exec = ["gh", "pr", "list", "--repo", "cli/cli", "--state", "all", "--limit", "5", "--json", "title,state"]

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

   [[panel]]
   title = "Pull requests"
   source = "prs"
   kind = "table"
   size = "full"
   columns = [
     { path = "[].title", title = "Title" },
     { path = "[].state", title = "State" },
   ]
   ```

   ```json
   { "signups": 42, "days": [ {"day": "Mon", "n": 31}, {"day": "Tue", "n": 38}, {"day": "Wed", "n": 42} ] }
   ```

   ```sh
   faceplate dash check board.toml   # can run previously confirmed local commands
   faceplate dash board.toml
   ```

   A source can also be an MCP server (`command = [...]` or `url = "..."` with a `tool`), or a claude.ai connector. [docs/DASHBOARDS.md](docs/DASHBOARDS.md) has the whole spec.

## A short tour

KPIs and charts (`recipes/ops.toml`):

![Service health: requests, latency, error rate, checks and queues](docs/media/board.png)

An agent fleet: who is working, who is blocked, what waits on you, and what it costs (`recipes/agent-fleet.toml`):

![Agent fleet: states, approvals, plan, cost by agent and a shared log](docs/media/agents.png)

faceplate runs in a herdr-core terminal (`hc`). `gallery/herdr.toml` shows your hc terminals with the status each program reports, lists the blocked and failed ones on top, and answers one with `hc send` after you confirm the exact command.

It is one file, so you can fetch it without the clone:

```sh
curl -fsSLO https://raw.githubusercontent.com/vib-z/faceplate/main/gallery/herdr.toml
hc run --bg --name board faceplate --inline dash herdr.toml
hc attach board
```

On first open, check the command and folder before confirming `hc ls --json`.

A market board with an order book, depth and a trade tape (`recipes/trading-desk.toml`):

![Trading desk: tape, watchlist, candles, order book, depth and trades](docs/media/market.png)

A data table with filter chips, and the inspector open on one row:

![A task table filtered to todo, with the inspector on the right](docs/media/table.png)

Every kind, with its spec and what it draws at three sizes, is in [docs/GALLERY.md](docs/GALLERY.md).

## For agents

```sh
faceplate --json dash NAME             # every panel's data, summary and errors, once
faceplate --json --follow dash NAME    # then one line per change, until killed
faceplate --print --width 100 dash NAME   # the board drawn once as plain text
```

Each panel carries a `summary`: the panel in one line, with numbers printed. Panels that show work states (`agents`, `status`, `steps`, `flow`, `calls`, `tasks`) write each state as a word, most beside a glyph (`▲ 2 blocked · 4 working · 1 idle`), so the summary never depends on colour. On the right below, an agent follows the board on the left:

![A market board beside the JSON change stream an agent reads from it](docs/media/json.png)

[docs/AGENTS.md](docs/AGENTS.md) has the JSON shapes and the rules agents follow.

## Safety

Each kind of source has its own gate:

- `exec` sources ask you y/N once, on a prompt that shows the exact program, arguments and folder, and ask again if the command changes. A program or argument named like a writer (`rm`, `delete`, `send_*`) is refused when the board loads. That is a check on names, not a sandbox: a program you confirm runs with your permissions.
- A local MCP server (`command`) needs its own confirmation before a dashboard starts it. Faceplate remembers the program path, arguments and folder separately from `exec`. Approval covers the path even if the executable is later replaced.
- An HTTP MCP source (`url`) can connect without asking. For either transport, a dashboard source calls a tool only if the server declares `readOnlyHint: true`. The server supplies that hint and can be wrong.
- Connector sources ask once per connector and tool. Refreshes run `claude -p` and can cost money.
- File sources reject names that suggest secrets (`token`, `password`, `.env`). The check covers filenames only.
- A custom board with `builtin = "agents"` needs confirmation for its spec path. The built-in `faceplate agents` reads sessions without asking. Its demo skips session files and Rex status queries.
- Dashboard reads with `--json`, `--print` or `--follow` never prompt. Refreshes skip unconfirmed sources but can start approved programs, read files and contact HTTP servers.
- `dash check` never prompts. It reads unseeded file sources and can run previously confirmed commands and previously confirmed custom session readers. It uses cached or seeded results for MCP and connector tools without contacting them. A seed replaces only the named source.
- Actions run only when you pick one on purpose, with its key, a click or the command palette, and then answer y/N. Never during a refresh, never in `--print` or `--json`.
- Server content is untrusted: App HTML is never run and control characters are stripped.

For a static read on source builds, check `./target/debug/faceplate dash --help` for `--inspect` first. Where implemented, `./target/debug/faceplate dash --inspect NAME` describes the spec without fetching sources or verifying approvals. If unavailable, read the TOML directly.

![The read-only check before a board runs its commands](docs/media/confirm.png)

[SECURITY.md](SECURITY.md) has the full model and how to report a problem.

## More ways to use it

```sh
# A tool result (a CallToolResult, or just its content) from a file or stdin
faceplate render result.json
some-agent-output | faceplate render -

# An MCP server over stdio or streamable HTTP (no auth yet)
faceplate connect -- npx -y some-mcp-server
faceplate connect --url http://127.0.0.1:8080/mcp
faceplate connect --no-call -- ./server          # browse only
faceplate connect --call get_stats --args '{"days":7}' -- ./server

# Saved views that refresh
faceplate save stats --tool project_stats -- ./server
faceplate open stats                              # cached at once, refreshed when stale; r refreshes

# The dashboard library: ~/.config/faceplate/dashboards/NAME.toml
faceplate dash save my-week spec.toml             # check a spec, then copy it there
faceplate dash my-week
faceplate dash                                    # list them
```

A saved spec reads relative `file` paths from the library folder, so give paths outside it in full.

faceplate was called rex-mcp-view: on first run a `~/.config/rex-mcp-view` or `~/.cache/rex-mcp-view` folder is moved to the new name and left as a link, and the old `MCP_VIEW_*` variables still work.

- Colours come from your terminal: its foreground, background and named ANSI colours, by role. `--theme tokens` opts into a truecolor palette, and a dashboard's `[theme]` can set any role.
- Hover for exact values and click to select a row. A second single click clears the highlight. Double-click a row to open its details. `?` lists the keys.
- Boards are minimal by default: only the content shows until the pane has focus or you click (`--reveal hover` or `both` for the mouse), and the header, footer, panel boxes and controls hide without moving anything. `chrome = "always"` in a dashboard, or `[chrome] mode` and `reveal` in `~/.config/faceplate/settings.toml`, change it (see [docs/DASHBOARDS.md](docs/DASHBOARDS.md#settings)).
- Inside Rex (a non-empty `$REX_BLOCK`), `faceplate` opens in a new pane to the right of yours unless you pass `--print` or `--json`; `--float` opens a floating layer and `--inline` stays in the current pane. Elsewhere it runs in the current terminal. Empty `REX_BLOCK` and `REX_SERVER` values are treated as unset.

## Docs

- [docs/DASHBOARDS.md](docs/DASHBOARDS.md): the dashboard spec, every kind's fields, sources, actions, layout and motion
- [docs/GALLERY.md](docs/GALLERY.md): every kind drawn at three sizes
- [docs/RECIPES.md](docs/RECIPES.md): the 33 recipes, and checked sources for Vercel, PostHog, Linear, Gmail, Google Calendar and more
- [The agents board](docs/AGENTS-BOARD.md) explains session states, guesses and privacy.
- [docs/AGENTS.md](docs/AGENTS.md): reading boards from an agent
- [DESIGN.md](DESIGN.md): data flow, the A2UI mapping for tool results, and the safety rules
- [boards/](boards/README.md): boards people shared, and how to share yours
- [CONTRIBUTING.md](CONTRIBUTING.md): build, test, add a kind, and share a board

## Credits

- [rmcp](https://github.com/modelcontextprotocol/rust-sdk), the official Rust MCP SDK (Apache-2.0).
- [Ratatui](https://github.com/ratatui/ratatui) and [crossterm](https://github.com/crossterm-rs/crossterm) (MIT).
- [a2ui-tui and a2ui-base](https://github.com/Liangdi/a2ui) by Liangdi (MIT): the A2UI renderer for tool results. `a2ui-tui` 0.3.1 is vendored in `vendor/a2ui-tui` with local renderer and build patches. See [VENDORED.md](vendor/a2ui-tui/VENDORED.md).
- cell-motion (MIT): `src/motion/` is a Rust port of its generators. See [NOTICE](NOTICE).
- The [A2UI specification](https://github.com/a2ui-project/a2ui) (Apache-2.0) and the [MCP Apps extension](https://github.com/modelcontextprotocol/ext-apps).
- The recordings in `docs/media/` are made with [VHS](https://github.com/charmbracelet/vhs); the tapes are in `docs/media/tapes/`.

## Made by

[Vaibhav Rana](https://github.com/vib-z) · [@vib_z on X](https://x.com/vib_z) · [LinkedIn](https://www.linkedin.com/in/vaibhav-rana1)

I'm working toward agents that run an always-on company by themselves, on any machine, acting on live feedback from the real world. Each project below is one piece of that.

## More from the creator

- [stampede](https://github.com/vib-z/stampede): send a task from your phone, and a Claude Code lead does it in Herdr on your Mac with other agents. By default nothing is merged, sent or spent until you say yes.
- [tremor](https://github.com/vib-z/tremor): a calmer layout for the Herdr desktop app, with a live map of every agent, readable Claude Code and Codex chat, and usage per machine.
- [herdr-layouts](https://github.com/vib-z/herdr-layouts): seven layouts for the Herdr app, each with its own mod, a recipe and a recorded demo.

## Licence

MIT. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
