# Community boards

Boards people made with faceplate and shared here. Open one from a clone of the repo:

```sh
faceplate dash boards/agent-standup.toml
```

| File | Shows | Data |
|---|---|---|
| agent-standup.toml | agents working and blocked, what waits on you, cost by agent | `gallery/data/fleet.json` (made up) |
| service-status.toml | what is wrong now, 90 days of uptime, latency, regions | `gallery/data/status_page.json` (made up) |
| watchlist.toml | a price tape, symbols, one symbol's candles, the day's movers | `gallery/data/desk.json` (made up) |

## What belongs here

- A board that someone else could open and learn from: one TOML file that answers a clear question.
- Data that is public, or made up. Made-up data goes in `boards/data/NAME.json` beside the board, or the board can read the gallery's `gallery/data/`.
- No secrets, tokens or keys. No real account, project, team, channel or user IDs, no email addresses, no private repo names, no real session text. Use `<placeholders>` where a reader puts their own.
- Sources that only read. Actions, if any, only echo, as in `recipes/agent-fleet.toml`.

A board that reads a live service (an MCP tool or a claude.ai connector) is welcome too, as long as it has placeholders for every ID and a made-up result to check it with (see below).

## Names

- `kebab-case.toml`, named for what it shows: `deploy-queue.toml`, not `my-board.toml`.
- Its data file, if it has one, has the same name: `boards/data/deploy-queue.json`.
- The board's `title` says what it shows, too.
- Start the file with a comment: what it shows, where its data comes from, how to point it at real data, and the recipe it was made from if any.

## How each board is checked

Before you open a pull request:

```sh
faceplate dash check boards/NAME.toml
```

Every panel must say `ok`.

A board on a live service (an MCP tool, a connector, or a command that needs your account) needs two more things, so a reviewer can check it without your account:

1. A made-up result in the tool's shape, saved as `boards/data/NAME.json`, and the check run against it: `faceplate dash check boards/NAME.toml --seed SOURCE_ID=boards/data/NAME.json`. `--seed` works with `dash check` only.
2. A screenshot or capture of a simulated copy, never of your live data. Copy the board to a scratch file in `boards/`, change the live source to `file = "data/NAME.json"`, and capture that copy. Leave the copy out of the pull request.

The reviewer runs the same check, opens the board at 60 and 160 columns (`faceplate --print --width 60 dash boards/NAME.toml`), and reads the TOML and any data file for anything private. The pull request template asks for the same things: `.github/PULL_REQUEST_TEMPLATE/board.md`.
