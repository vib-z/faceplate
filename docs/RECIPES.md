# Recipes

Sources whose result shapes have been checked against live servers, with a panel that reads each one. Copy a source and its panels into a spec, run `faceplate dash check FILE`, then `faceplate dash save NAME FILE` to put it in the library. Placeholders are in `<angle brackets>`.

The full spec is in [DASHBOARDS.md](DASHBOARDS.md). Panel kinds: kpi, bar, line, sparkline, pie, table, list, text, gauge.

## Ready dashboards

Whole dashboards are in `recipes/`. Open one with `faceplate dash recipes/NAME.toml`, or fill in its placeholders and `faceplate dash save NAME recipes/NAME.toml`. "Live" means the source was called against a real account and the recipe passed `dash check` on that result. "Sim" means it runs on made-up data from `gallery/sim.py` and works as it is. "Local" means it reads this machine.

| File | Shows | From | Checked |
|---|---|---|---|
| ads | spend, clicks, ROAS, spend per day, CTR trend, campaigns by status, anomalies | Meta Ads | live |
| ads-creative | spend, CTR and frequency by ad over 7 days | Meta Ads | live |
| sales | pipeline by stage, sequences, tasks due | Apollo | live (an empty account) |
| cycle | issues created and done per day | Linear | live |
| triage | my issues by status and priority, in progress, urgent | Linear | live |
| meetings | meetings and focus time by day, who is in the next ones | Google Calendar, Wispr Flow | live |
| inbox-zero | unread by sender, old and starred threads; archive, mark read and draft reply, each behind y/N | Gmail | live |
| voice | latest voice notes, meetings per day, transcripts | Letterly, Wispr Flow | live |
| ship | latest deploy and CI run, failed deploys, runtime errors, open PRs | Vercel, gh | live |
| product | funnel, retention by weekly cohort, event mix | PostHog | live |
| growth | visitors, signups, sources, top pages | PostHog | live |
| content | pieces by stage, most read pages | Linear, PostHog | live |
| my-day | next meetings, unread primary mail, in progress, latest deploys | Wispr Flow, Gmail, Linear, Vercel | live |
| week-review | done, shipped, met and measured in 7 days | Linear, Vercel, Wispr Flow, PostHog | live |
| prs | open PRs by review state and author, latest CI run | gh | live (a public repo) |
| markets | watchlist, movers, the open chart | TradingView (local stdio) | result shape only, see below |
| market-board | six symbols ticking every 2 s, movers, closes, volume | sim | sim |
| agent-fleet | agents with glyph and state word, approvals, checklist, log, spend against budget | a JSON file agents write | sim |
| ops | requests, latency, errors, health checks, deploys | sim | sim |
| incident | what is down, log tail, events, latency against target | sim | sim |
| release | a build step by step, files changed, deploys | sim | sim |
| logs | newest lines, counts by level and source | sim | sim |
| revenue | deals by stage and owner, closing soonest | sim | sim |
| activity | 26 weeks of daily counts, by month, weekday and hour | sim | sim |
| launch | funnel, traffic per second, what just happened | sim | sim |
| review-queue | asks waiting, files changed, the thread | sim | sim |
| dashboard-01 | after shadcn's dashboard-01: four cards with six months behind them, visitors with a range toggle, a tab group of the proposal outline, past work and key people whose outline rows open a detail drawer with each section's history and its reviewer, and a sidebar with the documents on a page of their own | sim | sim |
| agent-run | after AI Elements: one agent's run, what it waits on, its tokens, its thinking, the conversation, tool calls, plan and queue, the commit and its tests | sim | sim |
| trading-desk | one symbol's desk: tape, watchlist, candles, order book, depth, trades, day ranges and movers | sim | sim |
| status-page | after OpenStatus: what is open now, 90 days of uptime per service, latency p50, p95 and p99, services and regions now, incident history | sim | sim |
| product-analytics | after PostHog and Plausible: page views, visitors and signups as metric tabs over daily columns with a range toggle, the funnel from a visit to a paid plan, retention by signup week, ranked top pages, the plan mix, on a bento grid from 100 columns | sim | sim |
| system | CPU, memory, disk, network, busiest processes, every 2 s | `recipes/feeds/sysmon.py` | local (macOS, Linux) |
| repo | commits, authors and churn over 30 days | `recipes/feeds/gitlog.py` | local |

The sim recipes are templates as well as demos: swap the `exec` source for a command or tool that prints the same fields.

## Vercel: deployments

```toml
[[source]]
id = "deploys"
connector = "Vercel"
tool = "list_deployments"
args = { slug = "<team-slug>", limit = 100 }

[[panel]]
title = "Deploys by project"
source = "deploys"
kind = "pie"
group_by = "result.deployments.deployments[].name"

[[panel]]
title = "Production vs preview"
source = "deploys"
kind = "pie"
group_by = "result.deployments.deployments[].target ?? \"preview\""   # previews have target null

[[panel]]
title = "Deploys per day"
source = "deploys"
kind = "bar"
group_by = "result.deployments.deployments[].created | day"   # created is epoch ms
limit = 8
```

Rows also carry `state` (READY, ERROR, BUILDING...), `url`, `meta.githubCommitRef`, `meta.githubCommitMessage` and `inspectorUrl`.

## PostHog: any HogQL query

PostHog has one tool, `exec`. The dashboard repeats only the command written here. `--json` returns `results` as a pipe table (`day|pageviews\n2026-12-01|54`), which the dashboard reads as rows named by the header. PostHog sometimes adds a note in prose after the data; it is ignored.

```toml
[[source]]
id = "traffic"
connector = "PostHog"
tool = "exec"
args = { command = "call --json execute-sql {\"query\": \"SELECT toDate(timestamp) AS day, countIf(event = '$pageview') AS pageviews FROM events WHERE timestamp > now() - INTERVAL 30 DAY GROUP BY day ORDER BY day\"}", context = "daily pageviews for a read-only dashboard" }

[[panel]]
title = "Pageviews per day"
source = "traffic"
kind = "line"
value = "results[].pageviews"
label = "results[].day | day"
```

A one-row query (`SELECT countIf(...) AS pageviews, uniqIf(person_id, ...) AS visitors ...`) feeds KPIs with `value = "results[0].pageviews"`. An `event, count() AS n ... GROUP BY event` query feeds a pie with `value = "results[].n"` and `label = "results[].event"`. Check event names with `read-data-schema` before writing the query; every query on `events` needs a `timestamp` range.

## Wispr Flow: recorded meetings

```toml
[[source]]
id = "meetings"
connector = "Wispr Flow"
tool = "search_meetings"
args = { sort = "start", limit = 50 }   # the latest 50 that have started; no dates needed

[[panel]]
title = "Meetings by series"
source = "meetings"
kind = "pie"
group_by = "meetings[].title"

[[panel]]
title = "Meetings by weekday"
source = "meetings"
kind = "pie"
group_by = "meetings[].start | weekday"
```

Rows also carry `end`, `attendees` (names; `| len` counts them), `has_transcript` and `share_link`. Times are UTC.

## Google Calendar, Linear, Gmail

```toml
[[source]]
id = "calendar"
connector = "Google Calendar"
tool = "list_events"
args = { orderBy = "startTime", pageSize = 100 }   # no time range: the next 7 days
# panel: group_by = "events[].start.dateTime ?? events[].start.date | day"

[[source]]
id = "issues"
connector = "Linear"
tool = "list_issues"
args = { assignee = "me", limit = 100, fields = ["title", "status"] }
# panel: group_by = "issues[].status"

[[source]]
id = "inbox"
connector = "Gmail"
tool = "search_threads"
args = { query = "is:unread in:inbox newer_than:7d", pageSize = 20 }
# panel: value = "resultCountEstimate ?? 0" (Gmail sends {} when nothing matches)
```

## What each connector needs

- **Meta Ads.** Put the analytics fields in `args` (`client_conversation_id`, `advertiser_job`, `include_additional_context`). A connector result counts only when Claude calls the tool with exactly the spec's args, and Claude fills these in when they are missing. `ad_entities` arrives as a JSON string; paths walk into it like any JSON. Percent strings such as `"1.27%"` count as numbers.
- **Apollo.** The same: put `_model`, `_effort`, `_conversation_ref` and `_rationale` in `args`.
- **Letterly.** `list_notes` answers in prose, not rows. Show it with a text panel that has a source and no `value`: the panel shows the whole text.
- **Vercel runtime errors.** `get_runtime_errors` sends Markdown. Show it the same way.
- **GitHub Actions.** `gh run list` is refused because `run` reads as a write verb. Read runs with `gh api repos/<owner>/<repo>/actions/runs?per_page=50 --jq ...` instead.
- **Gmail.** `search_threads` sends `{}` when nothing matches, so counts read `resultCountEstimate ?? 0`. The summary view has no dates.
- **Linear.** Date filters take ISO durations (`createdAt = "-P14D"`). For one bar per day, group by `| date` and set `sort = "label"`; `| day` sorts by weekday name.
- **PostHog.** One `exec` tool runs everything. Put the command in a TOML literal string (`'''call --json execute-sql {...}'''`) so its quotes stay as they are.
- **TradingView.** A local stdio server (`command = ["node", ".../src/server.js"]`). Dashboards call only stdio tools marked `readOnlyHint: true`, and this server marks none yet, so `markets.toml` shows "not marked readOnlyHint: true" until it does. `market-board.toml` is the same board on simulated prices.

## A new recipe in minutes

1. Copy the closest recipe: `cp recipes/ops.toml my.toml`.
2. Get one real result. For a connector, call the tool once in a Claude session and save what it returns as `result.json`. For a command or a file, skip this: `dash check` runs it fresh.
3. Write the source with the exact args you used, then a panel per number or chart. Paths: `a.b`, `a[0]`, `a[]` for the rows, `x ?? y ?? 0` for fallbacks, and `| date`, `| day`, `| time`, `| month`, `| len` to transform. The full list is in [DASHBOARDS.md](DASHBOARDS.md).
4. Check it: `faceplate dash check my.toml --seed ID=result.json`. Every panel says what it would show, and a path that matches nothing lists the keys that are there.
5. Look at it: `faceplate --print --width 100 dash my.toml`, then `faceplate dash my.toml` to open it live.
6. Keep it: `faceplate dash save my my.toml`. It is then `faceplate dash my` from any folder.

When a recipe works against a real account, add its source here and its file to `recipes/` with placeholders in place of names and IDs.
