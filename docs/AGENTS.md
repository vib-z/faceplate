# Dashboards for agents

An agent reads a dashboard as data. It acts on what it sees only through the owner: the owner presses the dashboard's keys, or says yes first. States are Rex's words.

## Read a dashboard

Once, as JSON:

```sh
mcp-view --json dash NAME
```

Stale sources refresh first. The result has the title, when the data was fetched, and every panel's `id`, `title`, `kind`, `data`, `caption` (the text a person sees), `error` (what the panel shows) and `source_error` (its source's latest failure, even when the panel has an error of its own). Each source has its `fetched_at`, `age`, `refresh_every` and `error`.

To wait for changes, follow it:

```sh
mcp-view --json --follow dash NAME
```

The first line has every panel and `"event": "full"`. After that, each line has `"event": "change"` and only the panels whose data, error or source error changed, with every source's age and error. A source that fails with no panel to show it still makes a line, with no panels. A caption that only moves with the clock ("blocked for 56m") is not a change. Live sources refetch on their `refresh_every`. The rest refetch when their `stale_after` passes. It runs until it is killed.

Run it in the background, or under a timeout, and read the lines as they come. Do not poll in a loop of your own, and nothing needs drawing. For example, to see only what changed:

```sh
mcp-view --json --follow dash fleet | jq -c 'select(.event == "change") | .panels[] | {title, caption}'
```

To read a pane that a person is looking at, capture its screen as text:

```sh
rex capture -b BLOCK --trim
```

Every panel prints numbers, and states as glyph plus word, so the text carries what the colours show. `--unwrap` joins soft-wrapped lines. `mcp-view --print --width 100 dash NAME` draws a dashboard once as text.

## Answer what a pane shows

- Actions belong to the owner. A dashboard action runs only from its key, after a y/N confirm that shows the exact command or tool call. Do not press those keys for the owner.
- `mcp-view rex-status --json` lists every pane in the Rex session: `label`, `block_id`, `state`, `msg`, `since`, `window`, `title` and `program`. `--others` leaves out your own pane.
- `rex send --submit -b BLOCK -- "text"` types into another pane (`--` keeps text that starts with `-` from reading as a flag). Send it only after the owner has said yes to that text for that pane.
- To ask the owner something, set your pane to `blocked` with the question as its message (your harness reports it to Rex), or write `QUESTION.md` in your lane folder. The fleet board (`gallery/fleet.toml`) and the job board (`gallery/job.toml`) show it verbatim in a needs card, where the owner can answer it.

## State words

Rex's program states (OSC 7501), as every panel prints them:

| Glyph | Word | Means |
|---|---|---|
| `▲` | blocked | waiting on the owner, for an answer or an approval |
| `◐` | working | busy |
| `✓` | done | finished |
| `○` | idle | nothing to do |
| `✕` | error | failed |
| `·` | unknown | no state reported |

Other words map to the closest one and are printed as written. For example, `succeeded` is done, `needs input` is blocked and `queued` is idle.
