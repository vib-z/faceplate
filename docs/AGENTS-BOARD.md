# The agents board

```sh
faceplate agents
```

It shows the Claude Code and Codex sessions on this machine: which are working, which wait for your reply, and which look stuck on a prompt. It needs no spec file and asks no questions. Sessions that need you sort to the top.

![faceplate agents --demo](media/agents.gif)

The recording is `faceplate agents --demo`, made-up sessions that move. It reads no session file.

## What it shows

- A headline row: how many sessions need you, are working, and wait for your reply, and the cost today.
- A table of sessions: state, project (the folder name), how long since the session last changed, a short title, the agent (Claude Code or Codex), the last tool it called, its git branch, its model and the context it used.
- The recent tool calls of every session, newest at the bottom.
- Where it looked, or what to do when it found nothing.

The title is the session's own title when it has one (a title you set, or the one Claude Code writes for the session; Codex's session name), else the opening prompt you typed, cut to one line.

Cost today adds up the cost Claude Code records for each session on the board that changed today. It is the whole session's cost, so a session that began yesterday counts in full. Codex records no cost, so its sessions add nothing.

## Options

- `--since 3d` shows sessions changed in the last 3 days. The default is 24 hours.
- `--demo` draws the board on made-up data, for screenshots and recordings.
- `faceplate --json agents` prints the board as JSON for agents. Beside the usual `panels` and `sources`, `agents` holds every session (`tool`, `project`, `cwd`, `branch`, `model`, `state`, `guess`, `signal`, `age`, `active_at`, `last_tool`, `context_tokens`, `cost_usd`, `title`), a `summary` with the counts, and the recent `calls`.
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

It reads regular files and skips links, pipes and devices. Files changed within `--since` count, newest ahead, at most 40. From each file it reads the opening 64 KB (for the opening prompt) and the last 256 KB (for everything else), however large the file is. A line that is not JSON, or that the window cuts, is skipped.

On the Mac it was built on, with 2,791 Claude Code session files (13 GB with their subagent files) and 3,209 Codex files, one read of the 40 newest sessions took 92 to 175 ms in a release build, with a 24 hour or a 30 day window. Inside Rex, the opening read waits about 1.2 s for Rex's pane states (never more than 1.5 s); later reads use the latest answer while Rex is asked again in the background.

## States

Each rule is checked in this order. "Quiet" is the time since the session file last changed.

| State | When |
|---|---|
| ▲ needs you | A tool call has no result and it asks you something (`AskUserQuestion`, `ExitPlanMode`, Codex's `request_user_input`) or Codex recorded an approval request. |
| ○ idle | Quiet for more than 30 minutes. |
| ◐ working | Quiet for 10 seconds or less. |
| ▲ needs you? | A tool call has had no result for more than 60 seconds. That is likely a permission prompt, so it is a guess, and the board marks it with `?` (`guess` is true in `--json`). It does not apply when Claude Code runs with permissions bypassed, or to tools that run long on their own (`Task`, `Agent`, `Workflow`). |
| ◐ working | A tool call is running, or your prompt or a tool result was the last thing written. |
| ● waiting for you | The assistant replied and the turn ended, or you interrupted it. |

The file alone cannot tell a permission prompt from a command that runs for minutes, such as a long build, hence the `?`. Rex can: a state from Rex, or an explicit question or approval request, is a plain `needs you`.

### Inside Rex

When it runs in a Rex terminal, the board also asks Rex for each pane's state, as `faceplate rex-status --json` gives it (OSC 7501). A pane running Claude Code or Codex in the same folder as a session is matched to the newest such session. For a matched session Rex's word wins: `working` is working, `blocked` or `error` is needs you, `idle` or `done` is waiting for you (idle after 30 quiet minutes). The `signal` field in `--json` says which one decided: `rex` or `file`. Asking Rex runs the `rex` command, at most every 5 seconds, in the background, and stops it after 1.5 seconds.

## Privacy

- It reads local files, in the folders above and nowhere else.
- It sends nothing anywhere and opens no network connection.
- It writes no file of its own. `faceplate agents` and `--demo` keep no cache: session titles, prompts and tool calls stay in memory. On a board of your own that mixes this source with others, the cache keeps only the other sources' results. Like every faceplate command it reads your theme and settings from `~/.config/faceplate`, and the first faceplate command run after the rename moves `~/.config/rex-mcp-view` there and leaves a link at the old path.
- Outside Rex it runs no program. Inside Rex it runs `rex` to read pane states, and gives that lookup 1.5 seconds; past that, or on any error, it reads the files alone.
- `--demo` reads no session file and does not ask Rex.
- A board of your own that uses `builtin = "agents"` asks once before it reads the sessions ("This board reads your Claude Code and Codex sessions."), as a board's commands do. Until you say yes, `--print`, `--json` and `dash check` leave it out. `faceplate agents` itself never asks.
