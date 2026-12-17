# The agents board

[Install Faceplate](../README.md#install), then try the offline demo. You need no account or dashboard file.

```sh
faceplate agents --demo
```

![faceplate agents --demo](media/agents.gif)

In this recording, Claude Code on `billing-api` needs attention. Codex on `web-app` is waiting for your next turn. Press `q` to quit the board. To see the waiting sessions as JSON, use `jq`.

```sh
faceplate --json agents --demo | jq '[.agents.sessions[] | select(.state == "waiting for you") | {project, tool, state}]'
```

For your own sessions, run `faceplate agents`. It reads local files without asking. Check the [privacy notes](#privacy) before sharing your screen.

## Check your installed inbox

Run `faceplate agents --help`. If it lists both `--inbox` and `--redact`, use your installed copy.

```sh
faceplate agents --demo --inbox
```

Press `q` to quit. For redacted JSON, run `faceplate --json agents --demo --inbox --redact`. In the examples below, use `faceplate` in place of `./target/debug/faceplate`.

## Inbox from source

The 0.1.3 release has no inbox. If `faceplate agents --help` lacks `--inbox` or `--redact`, use a checkout that includes both. From the repository root, build with Rust 1.90 or newer and run the resulting binary.

```sh
cargo build --locked
./target/debug/faceplate agents --demo --inbox
```

The demo shows just `billing-api` and `web-app`. If the Reason column is hidden, select a row with ↑ or ↓ and press Enter or click **Enter details**. The inspector shows the reason and signal. Press Esc to return to the inbox.

Press `q` to quit, then read the same two rows with `jq`.

```sh
./target/debug/faceplate --json agents --demo --inbox | jq '.agents.inbox | map({project, tool, priority, reason, signal, guess})'
```

Drop `--demo` to check local sessions. By default the inbox reads the 40 newest files changed in the last 24 hours. Working and idle sessions count towards that limit even though they have no inbox row. An older question can fall outside the scan.

Check Activity for coverage warnings. In local inbox JSON, `.agents.coverage.scanned` counts files selected within `--since`. The `unknown` count is part of `scanned`. It counts files where neither the records read nor a matching Rex state identified the turn. The `omitted` count covers other files in the window skipped because of the limit.

`read_errors` counts observed I/O failures during discovery and reading. One directory failure can hide many files. A selected file can also count as unknown. Missing optional session roots are normal. Treat missing coverage fields or any nonzero `unknown`, `omitted` or `read_errors` as a partial scan, even when fresh. Keep the visible rows.

An empty file or a title alone can leave the turn unknown. This does not mean the file is corrupt. The full board can show an unknown turn as waiting. The inbox leaves it out until it has evidence. A partial last line does not erase earlier complete records.

Use `--since` to widen the time window and `--limit` to read more files. The local inbox accepts limits from 1 to 200, including with `--redact`. If files are still omitted at 200, check the older sessions directly.

```sh
./target/debug/faceplate agents --inbox --since 3d --limit 100
```

When several inbox rows share a project name, the Project column adds a short mark before the name. Different folders can have the same name. A short ID such as `s-1` appears as `#co-s-1` for Codex or `#cl-s-1` for Claude Code. Longer IDs use a six-digit hexadecimal mark derived from the tool and ID. Redacted rows use the session alias. A suffix such as `.2` distinguishes matching marks. The last row for a project returns to the plain name or alias.

In JSON, `display` holds the screen label and `project` keeps the name or alias. Track sessions by `tool` and `id` because collision suffixes can change when rows leave.

The inbox sorts rows by priority, oldest activity first within each group.

| Priority | What to check |
|---|---|
| `needs_you` | Look for a pending question, a recorded approval request or a Rex pane reporting blocked or error. |
| `possible` | A tool went quiet. Check whether it is still running before assuming it needs permission. |
| `waiting` | Check the last turn. The agent may simply have finished. |

Age measures time since the last activity. A pending prompt can be older than the most recent activity. If the inbox is empty, read `.agents.note` for missing sessions, coverage warnings or confirmation that the scanned sessions are working or idle. See [the JSON guide](AGENTS.md#read-the-inbox) for a read-only handoff.

### Hide project names and session IDs

Before sharing your screen or a JSON stream, add `--redact` to `--inbox`. Try it with the demo first.

```sh
./target/debug/faceplate agents --demo --inbox --redact
./target/debug/faceplate --json --follow agents --demo --inbox --redact
```

Look for “Redacted inbox” on screen or `.agents.redacted` set to `true` in JSON. Sessions with the same project folder name share a project alias. Each session keeps its own ID alias across refreshes, including when it leaves the inbox. Restarting Faceplate changes the aliases.

Redaction does not guarantee anonymity. Viewers can still see the number of sessions, which ones belong together, the agent tool, priority, reason, signal and activity times.

For a compact [read-only summary](AGENTS.md#read-the-inbox), run this from the checkout. Omit `--follow` for a snapshot. No output means no result, so never infer an empty inbox from silence.

```sh
./target/debug/faceplate --json --follow agents --demo --inbox --redact | jq -c --unbuffered -f examples/triage.jq
```

## What the full board shows

- A headline row: how many sessions need you, are working, and wait for your reply, and the cost today.
- A table of sessions: state, project (the folder name), how long since the session last changed, a short title, the agent (Claude Code or Codex), the last tool it called, its git branch, its model and the context it used.
- The recent tool calls of every session, newest at the bottom.
- Where it looked, or what to do when it found nothing.

The title is the session's own title when it has one (a title you set, or the one Claude Code writes for the session; Codex's session name), else the opening prompt you typed, cut to one line.

Cost today adds up the cost Claude Code records for each session on the board that changed today. It is the whole session's cost, so a session that began yesterday counts in full. Codex records no cost, so its sessions add nothing.

## Options

- `--since 3d` shows sessions changed in the last 3 days. The default is 24 hours.
- `--demo` draws the board on made-up data, for screenshots and recordings.
- `faceplate --json agents` prints the board as JSON for agents. Beside the usual `panels` and `sources`, `agents` holds every session in `.agents.sessions` (`id`, `tool`, `project`, `cwd`, `branch`, `model`, `state`, `guess`, `signal`, `age`, `active_at`, `last_tool`, `context_tokens`, `cost_usd`, `title`), a `summary` with the counts, and the recent `calls`.
- `faceplate --print agents` draws it once as text. `--follow` works as for any board.

The board refreshes every 2 seconds. A board of your own can use the same source:

```toml
[[source]]
id = "agents"
builtin = "agents"
since = "3d"          # optional
refresh_every = "2s"
```

`builtin = "agents"` takes `since` and `refresh_every` and nothing else. It takes no path, file, command or arguments, so a spec cannot point it at another folder.

## What it reads

- Claude Code: `${CLAUDE_CONFIG_DIR:-~/.claude}/projects/*/*.jsonl`.
- Codex: `${CODEX_HOME:-~/.codex}/sessions/**/rollout-*.jsonl`, and `session_index.jsonl` beside it for session names.

It reads regular files and skips links, pipes and devices. It selects the newest files within `--since`, breaking ties by path. The cap is 40 unless you set `--limit` on the local inbox. From each file it reads the opening 64 KiB (for the opening prompt) and the last 256 KiB (for everything else), however large the file is. A line that is not JSON, or that the window cuts, is skipped.

On the Mac it was built on, with 2,791 Claude Code session files (13 GB with their subagent files) and 3,209 Codex files, one read of the 40 newest sessions took 92 to 175 ms in a release build, with a 24 hour or a 30 day window. Inside Rex, the opening read waits about 1.2 s for Rex's pane states (never more than 1.5 s); later reads use the latest answer while Rex is asked again in the background.

## States

Faceplate checks the file rules in this order. A matching Rex state can override them. "Quiet" is the time since the session file last changed.

| State | When |
|---|---|
| ▲ needs you | Codex recorded an approval request for a pending call, or a question tool (`AskUserQuestion`, `ExitPlanMode`, `request_user_input`, `request_user_input_async`) has been pending for more than 3 seconds. |
| ○ idle | Quiet for more than 30 minutes. |
| ◐ working | Quiet for 10 seconds or less. |
| ▲ needs you? | A tool call has no result after more than 60 quiet seconds. It might be a permission prompt, and the board marks it with `?` (`guess` is true in `--json`). It does not apply when Claude Code runs with permissions bypassed, or to tools that run long on their own (`Task`, `Agent`, `Workflow`). |
| ◐ working | A tool call is running, or your prompt or a tool result was the last thing written. |
| ● waiting for you | The assistant replied, you interrupted the turn, or the reader could not identify the last turn. |

Faceplate shows a pending question once its own record is more than 3 seconds old or the file has been quiet for more than 3 seconds. Updates from other tools do not restart the question clock. If the timestamp is missing, invalid or in the future, only file activity can establish the delay. A quiet file still qualifies when the clock catches up. The displayed age and `active_at` always use file activity.

An approval request takes priority over the newest pending question. Otherwise, if there is no question, Faceplate checks the newest pending tool. The board still shows the last tool called, even if an earlier call needs you. A result clears only the matching call. An interruption or an explicit turn end (Claude Code `end_turn`, Codex `task_complete`) clears all pending calls.

“Question pending” means the reader saw a question call without a matching result. An async call can return before you reply. Once it returns, the call alone cannot tell Faceplate whether you answered, so it stops flagging that question.

A long build can look like a permission prompt. Only that inferred need gets `guess: true`. Even with `guess: false`, missing or truncated events can leave the reader with an incomplete picture. Check the original session before deciding what to do.

### Inside Rex

Inside Rex, Faceplate matches a Claude Code or Codex pane to the newest session for that tool in the same folder. A recognised program status (OSC 7501) takes priority over file evidence. `working` means working, `blocked` or `error` means needs you, and `idle` or `done` means waiting for you (idle after 30 quiet minutes). The JSON `signal` field shows whether `rex` or `file` decided the state.

If the status is missing, unrecognised, malformed or late, the board uses the session file. The standalone `faceplate rex-status --json` command can infer `working` from a foreground agent alone. That inference cannot hide a pending question on the board. Faceplate asks Rex in the background at most once every 5 seconds and gives the lookup 1.5 seconds.

## Privacy

The full board and JSON can reveal opening prompts, working directories and tool arguments. The inbox omits titles, working directories, branches, transcripts, tool calls and search paths. Project names and session IDs can still identify work. Neither view can send a reply or grant approval.

- It reads local files, in the folders above and nowhere else.
- It sends nothing anywhere and opens no network connection.
- It writes no file of its own. `faceplate agents` and `--demo` keep no cache: session titles, prompts and tool calls stay in memory. On a board of your own that mixes this source with others, the cache keeps only the other sources' results. Like every faceplate command it reads your theme and settings from `~/.config/faceplate`, and the first faceplate command run after the rename moves `~/.config/rex-mcp-view` there and leaves a link at the old path.
- Outside Rex it runs no program. Inside Rex it runs `rex` to read pane states, and gives that lookup 1.5 seconds; past that, or on any error, it reads the files alone.
- `--demo` reads no session file and does not ask Rex.
- A board of your own that uses `builtin = "agents"` asks once before it reads the sessions ("This board reads your Claude Code and Codex sessions."), as a board's commands do. Until you say yes, `--print`, `--json` and `dash check` leave it out. `faceplate agents` itself never asks.
