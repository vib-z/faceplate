---
name: faceplate
description: Build, check and read faceplate boards, live terminal dashboards that a person and their agents both work from. A board is one TOML file of sources (MCP tools, files, read-only commands) and panels (91 kinds), and every board can be read as JSON. Use when the user asks for a terminal dashboard, a live view, a board of their coding agents, a chart or table that refreshes in the terminal, or wants an agent to read a dashboard's data; also to install faceplate, open its gallery or check a board.
---

# faceplate

faceplate draws live dashboards in the terminal. A board is one TOML file: the sources to read, the panels to draw from them, and any actions the user may run. The same board is readable as JSON, so you see what the user sees.

## Install

Check first: `command -v faceplate`. If it is missing, give the user the line for their system (`uname -s`):

```sh
# macOS
brew install vib-z/tap/faceplate
# Linux, x86_64 or arm64
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vib-z/faceplate/releases/latest/download/faceplate-installer.sh | sh
# anywhere with Rust 1.90 or newer
cargo install --git https://github.com/vib-z/faceplate --locked
```

On macOS give the brew line, not the curl line: the shell installer skips its checksum check when `sha256sum` is missing, as it is on a stock Mac.

The recipes and community boards read files from the repo, so clone `https://github.com/vib-z/faceplate` to use them.

This skill ships in the faceplate Claude Code plugin. To add it to another Claude Code, the user types these two commands inside Claude Code, in this order:

```text
/plugin marketplace add vib-z/faceplate
/plugin install faceplate@faceplate
```

## Start from something that exists

- `faceplate agents`: the user's own Claude Code and Codex sessions on this machine, with no setup. It reads local session files only and sends nothing anywhere.
- `faceplate dash gallery`: every panel kind on made-up data. `docs/GALLERY.md` has each kind's snippet.
- `recipes/` (33 boards) and `boards/` (community boards). `docs/RECIPES.md` lists each recipe and the source it was checked against.

## Write a board

1. Copy the nearest recipe or board. Never start from a blank file.
2. Point its sources at real data. Each source is one of: `file = "data.json"`, `exec = ["program", "arg"]` (no shell, no stdin, 20 s limit; it must only read), `command = [...]` or `url = "..."` with a `tool` (an MCP server), or `connector` with a `tool` (a claude.ai connector). `refresh_every = "2s"` makes a source live.
3. Pick each panel's kind by the question it answers. The catalogue is in [references/building-boards.md](references/building-boards.md).
4. Check it: `faceplate dash check board.toml`. Every panel must say `ok`. `--seed ID=result.json` stands in for a source you cannot call yet.
5. Open it: `faceplate dash board.toml`. To keep it, `faceplate dash save NAME board.toml` copies the TOML, and only the TOML, to `~/.config/faceplate/dashboards/`; then `faceplate dash NAME` opens it. A saved board resolves relative paths from that folder: `file` paths, and the folder an `exec` source runs in. Before you save, write the board's data paths in full, or put its data files in that folder beside the saved board. Do not overwrite a saved board the user made without asking.

The full spec is `docs/DASHBOARDS.md` in the repo.

## Read a board as an agent

```sh
faceplate --json dash NAME              # every panel's data, summary and errors, once
faceplate --json --follow dash NAME     # then one line per change, until killed
faceplate --print --width 100 dash NAME # the board drawn once as plain text
```

- Read each panel's `summary` first: the panel in one line, with numbers printed. Panels that show work states (`agents`, `status`, `steps`, `flow`, `calls`, `tasks`) write each state as a word, most beside a glyph (`▲ 2 blocked · 4 working · 1 idle`). Use `data` for exact values.
- Run `--follow` in the background or under a timeout and read lines as they come. Do not poll in a loop of your own.
- `faceplate --json agents` gives the agents board the same way.

Shapes, events and state words: [references/reading-boards.md](references/reading-boards.md).

## Safety rules

Each kind of source has its own gate. Say what each one does, and no more:

- `exec` sources: the first time, faceplate asks the user y/N and shows the exact program, arguments and folder. A changed command asks again. A program or argument named like a writer (`rm`, `send_*`, `delete`) is refused when the spec loads, but that is a check on names, not a sandbox: a confirmed program runs with the user's permissions.
- Connector sources ask once per connector and tool.
- Direct MCP sources (`command` or `url`) ask nothing. faceplate starts or connects to the server and calls the tool only if the server marks it `readOnlyHint: true`; any other tool is declined without a prompt.
- `file` sources refuse a file whose name looks like it holds a secret (`token`, `password`, `.env` and the like). That is a filename check, not a scan of the contents.
- The y/N answers are the user's: tell them to press `y`, never send it for them. `--json`, `--print`, `--follow` and `dash check` never ask; they run only `exec` sources and connector tools the user has already confirmed, and if a panel reports it is waiting for a yes, say so and stop. They do start direct MCP servers.
- Add an action only when the user asks for one. Actions run only when the user picks one on purpose (its key, a click or the command palette) and then answers y/N; never do either for them.
- Specs never hold secrets, tokens or real account IDs. Keep them in the user's config folder, never in a repo; shared boards use placeholders or made-up data.

## In a terminal, and inside Rex

faceplate runs on macOS and Linux. In an interactive terminal it draws live in the current one and uses its colours. Outside Rex, with its output piped, it prints the board once as text.

Inside [Rex](https://www.superlogical.com/rex) (`$REX_BLOCK` is set), `faceplate` opens in a new pane to the right instead, unless you pass `--print` or `--json`; `--inline` keeps it in the current pane and `--float` opens a floating layer. `faceplate rex-status --json` lists the session's panes and their states, and `rex capture -b BLOCK --trim` reads what a pane shows as text. Never type into a pane the user did not ask you to.
