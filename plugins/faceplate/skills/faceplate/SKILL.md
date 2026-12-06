---
name: faceplate
description: Build, check and read faceplate boards, live terminal dashboards that a person and their agents both work from. A board is one TOML file of sources (MCP tools, files, read-only commands) and panels (91 kinds), and every board can be read as JSON. Use when the user asks for a terminal dashboard, a live view, a board of their coding agents, a chart or table that refreshes in the terminal, or wants an agent to read a dashboard's data; also to install faceplate, open its gallery or check a board.
---

# faceplate

faceplate draws live dashboards in the terminal. A board is one TOML file: the sources to read, the panels to draw from them, and any actions the user may run. The same board is readable as JSON, so you see what the user sees.

## Install

Check first: `command -v faceplate`. If it is missing, give the user one of these to run:

```sh
brew install vib-z/tap/faceplate
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vib-z/faceplate/releases/latest/download/faceplate-installer.sh | sh
cargo install --git https://github.com/vib-z/faceplate --locked   # Rust 1.90 or newer
```

The recipes and community boards read files from the repo, so clone `https://github.com/vib-z/faceplate` to use them.

## Start from something that exists

- `faceplate agents`: the user's own Claude Code and Codex sessions on this machine, with no setup. It reads local session files only and sends nothing anywhere.
- `faceplate dash gallery`: every panel kind on made-up data. `docs/GALLERY.md` has each kind's snippet.
- `recipes/` (33 boards) and `boards/` (community boards). `docs/RECIPES.md` lists each recipe and the source it was checked against.

## Write a board

1. Copy the nearest recipe or board. Never start from a blank file.
2. Point its sources at real data. Each source is one of: `file = "data.json"`, `exec = ["program", "arg"]` (no shell, read-only, 20 s limit), `command = [...]` or `url = "..."` with a `tool` (an MCP server), or `connector` with a `tool` (a claude.ai connector). `refresh_every = "2s"` makes a source live.
3. Pick each panel's kind by the question it answers. The catalogue is in [references/building-boards.md](references/building-boards.md).
4. Check it: `faceplate dash check board.toml`. Every panel must say `ok`. `--seed ID=result.json` stands in for a source you cannot call yet.
5. Open it: `faceplate dash board.toml`. To keep it, `faceplate dash save NAME board.toml` copies it to `~/.config/faceplate/dashboards/`; then `faceplate dash NAME` opens it. Do not overwrite a saved board the user made without asking.

The full spec is `docs/DASHBOARDS.md` in the repo.

## Read a board as an agent

```sh
faceplate --json dash NAME              # every panel's data, summary and errors, once
faceplate --json --follow dash NAME     # then one line per change, until killed
faceplate --print --width 100 dash NAME # the board drawn once as plain text
```

- Read each panel's `summary` first: one line with numbers printed and states written as a glyph plus a word (`▲ blocked`, `◐ working`, `✓ done`). Use `data` for exact values.
- Run `--follow` in the background or under a timeout and read lines as they come. Do not poll in a loop of your own.
- `faceplate --json agents` gives the agents board the same way.

Shapes, events and state words: [references/reading-boards.md](references/reading-boards.md).

## Safety rules

- Sources only read. A program, argument or tool named like a writer (`rm`, `send_*`, `delete`) is refused when the spec loads.
- The first time a board would run a command or a tool not marked read-only, faceplate asks the user y/N and shows the exact program, arguments and folder. That answer is the user's: tell them to press `y`, never send it for them.
- `--json`, `--print`, `--follow` and `dash check` never run a command the user has not confirmed. If a panel reports it is waiting for a yes, say so and stop.
- Add an action only when the user asks for one. Actions run only from their key, after a y/N; never press those keys for the user.
- Specs never hold secrets, tokens or real account IDs. Keep them in the user's config folder, never in a repo; shared boards use placeholders or made-up data.

## In any terminal, and inside Rex

faceplate runs in any terminal: it draws in the current one and uses its colours.

Inside [Rex](https://www.superlogical.com/rex) (`$REX_BLOCK` is set), `faceplate` opens in a new pane to the right instead; `--inline` keeps it in the current pane and `--float` opens a floating layer. `faceplate rex-status --json` lists the session's panes and their states, and `rex capture -b BLOCK --trim` reads what a pane shows as text. Never type into a pane the user did not ask you to.
