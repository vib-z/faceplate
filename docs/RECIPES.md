# Recipes

Sources whose result shapes have been checked against live servers, with a panel that reads each one. Copy a source and its panels into a spec, run `mcp-view dash check FILE`, then `mcp-view dash save NAME FILE` to put it in the library. Placeholders are in `<angle brackets>`.

The full spec is in [DASHBOARDS.md](DASHBOARDS.md). Panel kinds: kpi, bar, line, sparkline, pie, table, list, text, gauge.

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

## A new connector

Call its tool once in a Claude session to see the result's shape, write the source and panels, then run `dash check FILE --seed ID=result.json` against that result. When it passes, add the source here.
