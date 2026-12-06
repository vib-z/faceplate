# Reading a board as an agent

`docs/AGENTS.md` in the faceplate repo has every kind's JSON shape. This page is what you need most of the time.

## Once

```sh
faceplate --json dash NAME      # NAME is a saved board, or a path to a .toml
faceplate --json agents         # the board of local coding agents
```

Stale sources refresh first. The result has the board's title, when the data was fetched, and each panel's `id`, `title`, `kind`, `data`, `summary`, `caption`, `error` and `source_error`. Each source has its `fetched_at`, `age`, `refresh_every` and `error`.

- `summary` is the panel in one line, the same line it draws when it folds: `$341.84 ▲ +14.7% vs last month`. Every panel has one.
- `caption` is the text for one thing in the panel, such as the selected row. It is empty on most panels.
- `data` has exact values. Use it when you need a number, not the summary's rounding.

## Following changes

```sh
faceplate --json --follow dash NAME
```

The first line has `"event": "full"` and every panel. Each later line has `"event": "change"` and only the panels whose data, error or source error changed. It runs until killed, so run it in the background or under a timeout. To see only what changed:

```sh
faceplate --json --follow dash NAME | jq -c 'select(.event == "change") | .panels[] | {title, summary}'
```

## As text

`faceplate --print --width 100 dash NAME` draws the board once as plain text, the way a person would see it.

## State words

| Glyph | Word | Means |
|---|---|---|
| `▲` | blocked | waiting on the user, for an answer or an approval |
| `◐` | working | busy |
| `✓` | done | finished |
| `○` | idle | nothing to do |
| `✕` | error | failed |
| `·` | unknown | no state reported |

Other words map to the closest one and print as written: `succeeded` is done, `needs input` is blocked, `queued` is idle.

## Acting on what you read

A board's actions belong to the user. They run only when the user picks one on purpose (its key, a click or the command palette), after a y/N that shows the exact command or tool call. If what you read calls for an action, tell the user which key and what it will run; do not press it for them.
