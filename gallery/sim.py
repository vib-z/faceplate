#!/usr/bin/env python3
"""Made-up live data for the gallery and demos. Python 3 standard library only.

    python3 gallery/sim.py FEED        print one feed as JSON
    python3 gallery/sim.py             list the feeds
    python3 gallery/sim.py --check     check every feed (the test)
    python3 gallery/sim.py --write DIR       write every feed to DIR/FEED.json once
    python3 gallery/sim.py --watch DIR [S]   rewrite them every S seconds (default 1)

--watch is how file sources go live: a spec reads `file = "data/prices.json"`
with `refresh_every = "1s"` while this runs.

Every feed is a pure function of the clock: no state files, and two calls a
few seconds apart read like the same live system a moment later. Set
SIM_NOW=<epoch seconds> to freeze the clock (tests, captures).
"""

import json
import math
import os
import sys
import time
from datetime import datetime, timezone

NOW = float(os.environ.get("SIM_NOW") or time.time())


def iso(t):
    return datetime.fromtimestamp(t, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def noise(*key):
    """A stable number in [0, 1) for a key: the same key, the same number."""
    h = 2166136261
    for ch in ":".join(map(str, key)):
        h = ((h ^ ord(ch)) * 16777619) & 0xFFFFFFFF
    h ^= h >> 13
    h = (h * 0x5BD1E995) & 0xFFFFFFFF
    return (h ^ (h >> 15)) / 2**32


def pick(seq, *key):
    return seq[int(noise(*key) * len(seq))]


# --- prices: a random walk per symbol, 1-minute OHLC bars --------------------

SYMBOLS = {  # symbol: (name, base price, volatility)
    "ACME": ("Acme Corp", 182.0, 1.0),
    "GLOBX": ("Globex", 64.5, 1.6),
    "INITC": ("Initech", 23.1, 2.2),
    "UMBR": ("Umbrella", 412.0, 0.7),
    "HOOLI": ("Hooli", 97.8, 1.3),
    "BTC": ("Bitcoin (sim)", 61250.0, 2.0),
}
TICK = 2  # seconds per price tick
BAR = 60  # seconds per bar


def price(sym, i):
    _, base, vol = SYMBOLS[sym]
    p1, p2, p3 = (noise(sym, n) * 6.283 for n in "abc")
    walk = (
        0.030 * math.sin(i / 900 + p1)
        + 0.012 * math.sin(i / 170 + p2)
        + 0.004 * math.sin(i / 40 + p3)
        + 0.003 * (noise(sym, i) - 0.5)
    )
    return round(base * math.exp(walk * vol), 2)


def bars(sym, n=40):
    now_i = int(NOW // TICK)
    per = BAR // TICK
    last_bar = now_i // per
    out = []
    for b in range(last_bar - n + 1, last_bar + 1):
        ticks = [price(sym, i) for i in range(b * per, min((b + 1) * per, now_i + 1))]
        out.append({
            "time": b * BAR,
            "open": ticks[0],
            "high": max(ticks),
            "low": min(ticks),
            "close": ticks[-1],
            "volume": int(2000 + 8000 * noise(sym, "v", b)),
        })
    return out


def prices():
    day_start = int(NOW // 86400) * 86400 // TICK
    now_i = int(NOW // TICK)
    symbols, all_bars = [], {}
    for sym, (name, _, _) in SYMBOLS.items():
        last, open_ = price(sym, now_i), price(sym, day_start)
        day = [price(sym, i) for i in range(day_start, now_i + 1, 30)] + [last]
        all_bars[sym] = bars(sym)
        symbols.append({
            "symbol": sym,
            "name": name,
            "last": last,
            "open": open_,
            "high": max(day),
            "low": min(day),
            "change": round(last - open_, 2),
            "change_percent": round((last - open_) / open_ * 100, 2),
            "volume": sum(b["volume"] for b in all_bars[sym]),
            "trend": day[-20:],
        })
    return {"updated": iso(NOW), "symbols": symbols, "bars": all_bars}


# --- agents: a fleet whose states change ------------------------------------

AGENTS = ["research", "core", "motion", "charts", "agents", "recipes", "review"]
STATES = ["working", "working", "working", "idle", "blocked", "done", "error"]
LINES = {
    "working": ["running cargo test", "editing src/dash/ui.rs", "reading the brief",
                "rendering at 60x20", "writing docs/GALLERY.md", "calling list_issues"],
    "idle": ["waiting for input", "> "],
    "blocked": ["QUESTION.md: which colour for warn?", "needs a merge from main"],
    "done": ["REPORT.md written", "all tests pass"],
    "error": ["error[E0308]: mismatched types", "test dash::ui::tests failed"],
}


def agent_state(name, t):
    period = 40 + int(noise(name, "p") * 80)
    seg = int(t // period)
    state = pick(STATES, name, seg)
    return state, seg * period


GLYPHS = {"blocked": "▲", "working": "◐", "done": "✓", "idle": "○", "error": "✕", "unknown": "·"}


def agents():
    out = []
    for n, name in enumerate(AGENTS):
        state, since = agent_state(name, NOW)
        out.append({
            "block": f"block:sim-{n:02d}",
            "label": name,
            "window": "night" if n < 6 else "review",
            "state": state,
            # Rex's state words with their glyphs, so a capture reads without colour.
            "shown": f"{GLYPHS[state]} {state}",
            "since": iso(since),
            "for_secs": int(NOW - since),
            "last_line": pick(LINES[state], name, int(NOW // 7)),
            "tokens": int(20000 + (NOW % 3600) * (5 + 20 * noise(name, "t"))),
        })
    counts = {s: sum(a["state"] == s for a in out) for s in dict.fromkeys(STATES)}
    return {"updated": iso(NOW), "agents": out, "counts": counts}


# --- tasks: a checklist that fills up over ten minutes ----------------------

TASK_TITLES = ["Read the brief", "Port the generators", "Add the kinds to spec.rs",
               "Draw at three sizes", "Write the render tests", "Gallery spec",
               "Docs entry", "Merge main", "Review on another model", "Write REPORT.md"]


def tasks():
    cycle = NOW % 600
    out = []
    for j, title in enumerate(TASK_TITLES):
        done = cycle > (j + 1) * 55
        status = "done" if done else ("doing" if cycle > j * 55 else "todo")
        out.append({"title": title, "done": done, "status": status,
                    "owner": pick(AGENTS[:6], "owner", j)})
    return {"tasks": out, "done": sum(t["done"] for t in out), "total": len(out)}


# --- logs: a tail, newest last ----------------------------------------------

LEVELS = ["info"] * 6 + ["debug"] * 2 + ["warn", "error"]
SOURCES = ["api", "worker", "db", "auth", "cache"]
MESSAGES = {
    "info": ["GET /api/items 200 in {ms}ms", "job {id} finished", "user {id} signed in",
             "cache warmed: {ms} keys"],
    "debug": ["pool size {ms}", "retrying job {id}"],
    "warn": ["slow query took {ms}ms", "rate limit at 80% for key {id}"],
    "error": ["timeout calling payments after {ms}ms", "job {id} failed: connection reset"],
}


def log_line(i):
    level = pick(LEVELS, "lvl", i)
    msg = pick(MESSAGES[level], "msg", i).format(
        ms=int(5 + 900 * noise("ms", i) ** 3), id=1000 + int(9000 * noise("id", i)))
    return {"time": iso(i), "level": level, "source": pick(SOURCES, "src", i), "message": msg}


def logs(n=60):
    now = int(NOW)
    rows = [log_line(i) for i in range(now - 3 * n, now + 1) if noise("emit", i) < 0.34][-n:]
    text = "\n".join(f"{r['time'][11:19]} {r['level'].upper():5} {r['source']:6} {r['message']}" for r in rows)
    return {"lines": rows, "text": text,
            "counts": {lv: sum(r["level"] == lv for r in rows) for lv in ["error", "warn", "info", "debug"]}}


# --- metrics: one sample per second, the last minute -------------------------

def sample(t):
    rps = 120 + 40 * math.sin(t / 50) + 25 * (noise("rps", t) - 0.5)
    spike = 1 + 2.5 * (noise("spike", t // 20) > 0.92)
    return {
        "t": iso(t),
        "rps": round(rps, 1),
        "p50_ms": round(38 + 6 * noise("p50", t), 1),
        "p95_ms": round((140 + 30 * math.sin(t / 30) + 40 * noise("p95", t)) * spike, 1),
        "errors": int(3 * noise("err", t) ** 4 * spike * 4),
        "cpu": round(35 + 20 * math.sin(t / 80) + 10 * noise("cpu", t), 1),
        "mem": round(61 + 4 * math.sin(t / 400), 1),
    }


def metrics(n=60):
    now = int(NOW)
    series = [sample(t) for t in range(now - n + 1, now + 1)]
    last = series[-1]
    prev = sample(now - 60)
    return {"now": {**last, "error_rate": round(100 * sum(s["errors"] for s in series) /
                                                  max(1, sum(s["rps"] for s in series)), 3)},
            "prev": prev, "series": series,
            "targets": {"p95_ms": 250, "error_rate": 1.0, "cpu": 80}}


# --- events: who did what, newest first -------------------------------------

WHO = ["ana", "raj", "sam", "mei", "kai", "agent:core", "agent:charts", "deploy-bot"]
WHAT = [("deploy", "deployed web to production"), ("merge", "merged #{n} into main"),
        ("comment", "commented on #{n}"), ("alert", "p95 over 250ms for 2m"),
        ("signup", "new signup from the pricing page"), ("approve", "approved run #{n}"),
        ("incident", "opened incident INC-{n}")]


def events(n=25):
    out, i = [], int(NOW // 37)
    while len(out) < n:
        if noise("ev", i) < 0.6:
            kind, text = pick(WHAT, "what", i)
            out.append({"time": iso(i * 37), "who": pick(WHO, "who", i), "kind": kind,
                        "what": text.format(n=100 + int(900 * noise("n", i)))})
        i -= 1
    return {"events": out}


# --- deploys, checks, funnel, activity, jobs, approvals, pipeline, thread, diff

def deploys(n=20):
    out, i = [], int(NOW // 900)
    while len(out) < n:
        if noise("dep", i) < 0.55:
            t = i * 900
            state = "BUILDING" if NOW - t < 120 else pick(["READY"] * 8 + ["ERROR", "CANCELED"], "st", i)
            out.append({"name": pick(["web", "api", "docs", "admin"], "proj", i), "state": state,
                        "target": pick(["production", None, None], "tgt", i),
                        "branch": pick(["main", "feat/charts", "fix/login", "night/recipes"], "br", i),
                        "created": t * 1000, "duration_s": int(40 + 200 * noise("dur", i))})
        i -= 1
    return {"deployments": out}


CHECKS = ["api", "web", "db", "queue", "auth", "search", "cdn", "mail"]
# Edge regions at their real coordinates, with a usual p95 in ms.
REGIONS = [("Frankfurt", 50.11, 8.68, 38), ("London", 51.51, -0.13, 41), ("Virginia", 38.95, -77.45, 52),
           ("Oregon", 45.84, -119.7, 64), ("São Paulo", -23.55, -46.63, 118), ("Mumbai", 19.08, 72.88, 97),
           ("Singapore", 1.35, 103.82, 88), ("Tokyo", 35.68, 139.69, 74), ("Sydney", -33.87, 151.21, 142)]


def day_uptime(name, d):
    """A day's uptime %: most days whole, some a little short, a few with an outage."""
    r = noise("day", name, d)
    if r < 0.7:
        return 100.0
    if r < 0.97:
        return round(100 - 0.08 * noise("dip", name, d), 3)
    return round(100 - 6 * noise("out", name, d), 3)


def checks():
    out = []
    for name in CHECKS:
        r = noise("chk", name, int(NOW // 30))
        status = "down" if r > 0.95 else "degraded" if r > 0.85 else "up"
        # 90 days of uptime, today's day short when the check is not up now.
        today = int(NOW // 86400)
        history = [{"date": iso(d * 86400)[:10], "uptime": day_uptime(name, d)} for d in range(today - 89, today + 1)]
        cap = {"down": 97.0, "degraded": 99.5}.get(status, 100.0)
        history[-1]["uptime"] = min(history[-1]["uptime"], cap)
        out.append({"name": name, "status": status,
                    "latency_ms": None if status == "down" else int(20 + 400 * noise("lat", name, int(NOW // 10)) ** 2),
                    "uptime": round(sum(h["uptime"] for h in history) / len(history), 2),
                    "checked": iso(int(NOW // 10) * 10), "history": history})
    # The open conditions, worst first, for an alert banner.
    alerts = [{"severity": "critical" if c["status"] == "down" else "warning",
               "message": f'{c["name"]} is {c["status"]}', "since": c["checked"]}
              for c in sorted(out, key=lambda c: c["status"] != "down") if c["status"] != "up"]
    regions = [{"name": name, "lat": lat, "lon": lon,
                "status": "down" if noise("reg", name, int(NOW // 30)) > 0.96 else "up",
                "p95_ms": int(base * (0.8 + 0.6 * noise("rlat", name, int(NOW // 10))))}
               for name, lat, lon, base in REGIONS]
    return {"checks": out, "up": sum(c["status"] == "up" for c in out), "total": len(out), "alerts": alerts,
            "regions": regions}


def funnel():
    j = noise("fun", int(NOW // 60))
    n = 12000 + int(800 * j)
    steps = []
    for name, rate in [("Visited", 1), ("Viewed pricing", 0.31), ("Started signup", 0.42),
                       ("Verified email", 0.71), ("Created project", 0.55), ("Paid", 0.18)]:
        n = int(n * rate * (0.97 + 0.06 * noise("rate", name, int(NOW // 60))))
        steps.append({"step": name, "people": n})
    # Launch is at the next six-hour mark, so the countdown always runs.
    return {"steps": steps, "launch_at": iso((NOW // 21600 + 1) * 21600)}


def activity(days=182):
    today = int(NOW // 86400)
    daily = [{"date": iso(d * 86400)[:10],
              "count": 0 if noise("day", d) < 0.25 else int(12 * noise("cnt", d) ** 2 * (1.4 if (d + 4) % 7 < 5 else 0.5))}
             for d in range(today - days + 1, today + 1)]
    hours = [{"weekday": wd, "hour": h,
              "count": int(40 * noise("h", wd, h) * (1.0 if 8 <= h <= 19 else 0.2) * (1.0 if wd not in ("Sat", "Sun") else 0.4))}
             for wd in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] for h in range(24)]
    return {"daily": daily, "hourly": hours, "total": sum(d["count"] for d in daily)}


JOB_STEPS = [("fetch sources", 20), ("parse", 15), ("evaluate panels", 40), ("render", 30),
             ("snapshot tests", 60), ("publish", 25)]


def jobs():
    period = sum(s for _, s in JOB_STEPS) + 30
    run, cycle = int(NOW // period), NOW % period
    fails = noise("fail", run) > 0.8
    out, t = [], 0
    for k, (name, secs) in enumerate(JOB_STEPS):
        if cycle >= t + secs:
            state, took = "done", secs
        elif cycle >= t:
            state, took = "running", int(cycle - t)
            if fails and k == 4 and cycle - t > secs / 2:
                state = "failed"
        else:
            state, took = "pending", None
        out.append({"name": name, "state": state, "seconds": took, "expected": secs})
        if state in ("running", "failed"):
            out += [{"name": n2, "state": "skipped" if state == "failed" else "pending", "seconds": None, "expected": s2}
                    for n2, s2 in JOB_STEPS[k + 1:]]
            break
        t += secs
    done = sum(s["state"] == "done" for s in out)
    return {"job": f"build #{run % 1000}", "started": iso(run * period), "steps": out,
            "done": done, "total": len(out), "elapsed": int(cycle)}


# A CI run as a graph: name, seconds and what each job needs.
CI_JOBS = [("checkout", 8, []), ("lint", 20, ["checkout"]), ("build", 90, ["checkout"]),
           ("unit", 45, ["build"]), ("snapshot", 70, ["build"]), ("e2e", 110, ["build"]),
           ("package", 15, ["unit", "snapshot", "lint"]), ("deploy", 30, ["package", "e2e"])]


def build():
    """The CI run going now. A job starts when what it needs is done. Some
    runs fail halfway through e2e, and what needs e2e is skipped. Times are
    seconds from the run's start."""
    ends, plan = {}, []
    for name, secs, needs in CI_JOBS:
        start = max((ends[n] for n in needs), default=0)
        ends[name] = start + secs
        plan.append((name, secs, needs, start))
    period = max(ends.values()) + 30
    run, t = int(NOW // period), NOW % period
    fails = noise("cifail", run) > 0.75
    out, failed = [], set()
    for name, secs, needs, start in plan:
        breaks = fails and name == "e2e"
        end = start + (secs // 2 if breaks else secs)
        if failed & set(needs):
            state, s, e = "skipped", None, None
            failed.add(name)
        elif t >= end:
            state, s, e = ("failure" if breaks else "success"), start, end
            if breaks:
                failed.add(name)
        elif t >= start:
            state, s, e = "in_progress", start, int(t)
        else:
            state, s, e = "queued", None, None
        out.append({"name": name, "needs": needs, "status": state, "start": s, "end": e,
                    "duration": None if s is None else e - s})
    return {"run": f"CI run #{run % 1000}", "started": iso(run * period), "jobs": out,
            "done": sum(j["status"] == "success" for j in out), "total": len(out), "elapsed": int(t)}


def request():
    """The slowest request of the last half minute as a trace: spans with
    parents, in ms from its start. When payments is slow, the call times out."""
    k = int(NOW // 30)
    slow = noise("req", k)
    timeout = slow > 0.75
    spans = []

    def span(i, parent, name, start, took, status="ok"):
        spans.append({"span_id": str(i), "parent_id": parent, "name": name, "start": start,
                      "end": start + took, "status": status})
        return start + took

    t = span(2, "1", "auth.check", 2, int(8 + 22 * noise("auth", k)))
    span(4, "3", "db.pool.acquire", t + 2, int(1 + 9 * noise("pool", k)))
    t = span(3, "1", "db.query orders", t + 1, int(30 + 90 * noise("db", k)))
    pay = 1500 if timeout else int(90 + 500 * slow)
    bad = "error" if timeout else "ok"
    span(6, "5", "http POST /charge", t + 4, pay - 6, bad)
    t = span(5, "1", "payments.charge", t + 2, pay, bad)
    if not timeout:
        t = span(7, "1", "cache.set", t + 1, int(2 + 6 * noise("cache", k)))
    t = span(8, "1", "render json", t + 1, int(5 + 15 * noise("render", k)))
    spans.insert(0, {"span_id": "1", "parent_id": None, "name": "GET /api/orders", "start": 0, "end": t + 2,
                     "status": bad})
    return {"trace_id": "%016x" % int(noise("tid", k) * 2 ** 63), "spans": spans}


def approvals():
    base = int(NOW // 45)
    asks = [("Deploy api to production", "agent:core", "high"), ("Send weekly digest to 2,400 users", "agent:recipes", "high"),
            ("Merge night/charts into main", "agent:charts", "medium"), ("Delete 14 stale preview deploys", "deploy-bot", "medium"),
            ("Raise ad budget to $300/day", "agent:ads", "high"), ("Add label to 30 Linear issues", "agent:agents", "low")]
    out = []
    for k in range(base - 5, base + 1):
        if noise("ask", k) < 0.7:
            what, who, risk = asks[k % len(asks)]
            out.append({"id": f"req-{k % 10000}", "what": what, "who": who, "risk": risk, "asked": iso(k * 45)})
    return {"approvals": out[::-1]}


STAGES = [("Lead", 0.9), ("Qualified", 0.6), ("Demo", 0.45), ("Proposal", 0.3), ("Negotiation", 0.2), ("Won", 0.12)]


def pipeline():
    deals = []
    for k in range(18):
        stage = pick([s for s, _ in STAGES], "stage", k, int(NOW // 600))
        days = int(60 * noise("cd", k))
        deals.append({"name": f"Deal {chr(65 + k)}", "stage": stage, "amount": int(2000 + 48000 * noise("amt", k) ** 2),
                      "owner": pick(["ana", "raj", "mei"], "own", k),
                      "close_date": iso((int(NOW // 86400) + days) * 86400)[:10], "days_to_close": days})
    by_stage = [{"stage": s, "deals": sum(d["stage"] == s for d in deals),
                 "amount": sum(d["amount"] for d in deals if d["stage"] == s)} for s, _ in STAGES]
    return {"deals": deals, "stages": by_stage, "total": sum(d["amount"] for d in deals)}


def thread():
    lines = [("owner", "Can you add a markets dashboard?"), ("agent:recipes", "Yes: watchlist, candles, movers. Checking shapes now."),
             ("agent:recipes", "TradingView is not marked read-only, so it needs your yes."), ("owner", "ok, use the sim for the gallery"),
             ("agent:charts", "candles kind landed on night/charts"), ("agent:recipes", "Switched the markets panel to candles.")]
    n = 2 + int(NOW // 20) % (len(lines) - 1)
    start = int(NOW // 20) * 20 - 20 * n
    return {"messages": [{"time": iso(start + 20 * k), "who": w, "text": t} for k, (w, t) in enumerate(lines[:n])]}


def diff():
    files = ["src/dash/ui.rs", "src/dash/model.rs", "src/dash/spec.rs", "docs/GALLERY.md", "gallery/sim.py", "recipes/ads.toml"]
    out = [{"path": f, "added": int(300 * noise("add", f, int(NOW // 120)) ** 2), "removed": int(80 * noise("rm", f, int(NOW // 120)) ** 2)} for f in files]
    return {"files": out, "added": sum(f["added"] for f in out), "removed": sum(f["removed"] for f in out),
            "patch": patch(out[:2])}


def patch(files):
    """A short made-up unified diff for the first files, for a diff panel."""
    out = []
    for f in files:
        n = 10 + int(200 * noise("ln", f["path"], int(NOW // 120)))
        out += [f"diff --git a/{f['path']} b/{f['path']}", f"--- a/{f['path']}", f"+++ b/{f['path']}",
                f"@@ -{n},5 +{n},7 @@ fn draw_panels(&self, f: &mut Frame, body: Rect) {{",
                "     let rows = self.rows(body.width);",
                "-    let heights: Vec<u16> = rows.iter().map(|r| self.tallest(r)).collect();",
                "+    // Short screens squash every row to its compact form first.",
                "+    let heights: Vec<u16> = rows.iter().map(|r| self.fit(r, body.height)).collect();",
                "+    let squashed = heights.iter().sum::<u16>() > body.height;",
                "     let focus_row = self.focus_row(&rows);",
                "-    let mut page = self.page.get();",
                "+    let mut page = if squashed { 0 } else { self.page.get() };",
                "     let mut y = body.y;"]
    return "\n".join(out) + "\n"


def fleet():
    """What a fleet of agents writes to one JSON file: the agent board,
    approvals waiting, a shared log, a checklist and the cost so far."""
    a = agents()
    for row in a["agents"]:
        row["cost_usd"] = round(row["tokens"] / 1e6 * 9, 2)
        row["task"] = pick(TASK_TITLES, "task", row["label"], int(NOW // 120))
    spent = round(sum(r["cost_usd"] for r in a["agents"]), 2)
    log = [{"time": r["time"], "who": pick(AGENTS, "lw", r["time"]), "level": r["level"], "message": r["message"]}
           for r in logs(30)["lines"]]
    tokens = sum(r["tokens"] for r in a["agents"])
    quota = [{"name": "Spend", "used": spent, "limit": 25, "unit": "$"},
             {"name": "Tokens", "used": tokens, "limit": 2_000_000, "unit": "tokens",
              "resets": iso((NOW // 86400 + 1) * 86400)}]
    return {"updated": iso(NOW), "budget_usd": 25, "spent_usd": spent, "agents": a["agents"],
            "counts": a["counts"], "approvals": approvals()["approvals"], "tasks": tasks()["tasks"], "log": log, "quota": quota}


def motion():
    """For the motion kinds: queues with a backlog and a drain rate, a sync
    with gigabytes up and down, timers in seconds left (negative: overdue),
    feature flags that flip now and then, and a voice note that records for
    a minute and a half in every two."""
    s = int(NOW)
    queues = [{"name": "email", "backlog": int(24 + 22 * math.sin(s / 9)), "per_sec": 3.5},
              {"name": "webhooks", "backlog": 0, "per_sec": 9.0},
              {"name": "exports", "backlog": 7, "per_sec": 0.0}]
    size = 3.5
    sync = {"sent_gb": round(size * (s % 70) / 70, 2), "received_gb": round(min(size, size * ((s + 20) % 50) / 40), 2),
            "size_gb": size}
    timers = [{"name": name, "left_s": span - (s + off) % span, "span_s": span}
              for name, span, off in [("Focus", 1500, 0), ("Standup", 3600, 900), ("Code freeze", 14400, 3000)]]
    timers.append({"name": "Invoice run", "left_s": -60 - s % 600, "span_s": 3600})
    flags = [{"name": name, "on": (s // period) % 2 == 1}
             for name, period in [("dark-mode", 900), ("beta-search", 420), ("new-billing", 1800), ("audit-log", 86400)]]
    t = (s + 2) % 120
    take = t < 90
    voice = {"recording": take, "level": round(0.25 + 0.6 * abs(math.sin(s / 3)), 2) if take else None,
             "seconds": t if take else 90}
    return {"queues": queues, "sync": sync, "timers": timers, "flags": flags, "voice": voice}


def plans(s):
    """Made-up plans for the compare table. Team's API allowance changes
    every twenty seconds, so the best mark moves between Pro and Team."""
    team_api = 40000 + (s // 20 % 2) * 20000
    return [
        {"name": "Free", "price": 0, "seats": 1, "storage": 5, "api": 1000, "sso": False, "audit": False,
         "support": "community", "sla": None},
        {"name": "Pro", "price": 12, "seats": 10, "storage": 100, "api": 50000,
         "sso": {"value": True, "note": "Google only"}, "audit": False, "support": "email", "sla": 99.9},
        {"name": "Team", "price": 30, "seats": 50, "storage": 1000, "api": team_api, "sso": True, "audit": True,
         "support": "priority", "sla": 99.99},
    ]


def changes(s):
    """A made-up product's changelog. An incident opens every minute at
    twenty seconds in, moves a stage every ten and is gone at the minute,
    so the changelog shows a new entry, an open incident and its stages."""
    day = 86400
    d = lambda n: iso((s // day - n) * day + 15 * 3600)
    out = [
        {"version": "v4.2", "date": d(1), "tag": "New", "title": "Saved views and a faster board",
         "body": "- **Saved views**: keep a filter and its columns under a name\n- Boards open in half the time\n"
                 "- `--print` keeps colours with `--color always`\n- Export a view as CSV\n"
                 "- Keyboard help lists every panel's keys\n- Fewer redraws while idle"},
        {"title": "Webhook deliveries delayed", "date": d(4), "status": "resolved",
         "body": "Deliveries ran up to **12 minutes** late from 09:10 to 09:52 UTC.\n\n"
                 "- A queue worker stalled after a deploy\n- We rolled it back and drained the queue\n"
                 "- No events were lost"},
        {"version": "v4.1.3", "date": d(6), "tag": "Fix",
         "body": "- Sparklines no longer drop the last point\n- A tree keeps its selection across a refresh"},
        {"version": "v4.1", "date": d(17), "tag": "Improved", "title": "Calendars and month grids",
         "body": "1. A month grid shows each day's value\n2. Weeks total on the right\n3. Today is marked"},
        {"version": "v4.0", "date": d(33), "tag": "Breaking", "title": "A new config format",
         "body": "- Panels are `[[panel]]` tables\n- Old configs convert with `faceplate migrate`"},
    ]
    phase = s % 60
    if phase >= 20:
        stage = ["investigating", "identified", "monitoring", "resolved"][(phase - 20) // 10]
        out.append({"title": "Search results slow", "date": iso(s - (phase - 20)), "status": stage,
                    "body": "Search takes up to 8 s for some workspaces.\n\n- Updates follow here"})
    return out


def prs(s):
    """Made-up pull request counts for the badges. Open moves every ten
    seconds, merged climbs, a failing pill comes and goes every half
    minute, drafts sit at zero and blocked waits on the owner."""
    out = [
        {"label": "open", "count": 12 + s // 10 % 3},
        {"label": "blocked", "count": 2, "waiting": True},
        {"label": "merged", "count": 31 + s // 20 % 5},
        {"label": "drafts", "count": 0},
        {"label": "vs last week", "count": "+12%"},
    ]
    if s // 30 % 2:
        out.insert(2, {"label": "failing", "count": 1, "state": "failed"})
    return out


def cards():
    """For the card kinds: section stats with last month's figures (they
    tick every few seconds, so a stat card's change line moves)."""
    s = int(NOW)
    tick = s // 5
    stats = {
        "revenue": {"now": round(1250 + 40 * math.sin(tick / 3), 2), "before": 1111.11},
        "customers": {"now": 1234 + int(6 * math.sin(tick / 4)), "before": 1408},
        "accounts": {"now": 45678, "before": 45678},
        "growth": {"now": round(4.5 + 0.3 * math.sin(tick / 5), 1), "before": 0},
        "spend": {"now": round(342.5 + 12 * math.sin(tick / 6), 2), "before": 298},
    }
    # A context window that fills over twenty minutes and starts again, and
    # three agents' contexts. Prices per million tokens: in 3, out 15,
    # reasoning 15, cache read 0.3.
    def context(label, start, span, window):
        t = ((s + start) % span) / span
        used = 0.05 + 0.97 * t
        parts = {"input": used * 0.55, "output": used * 0.3, "reasoning": used * 0.05, "cache_read": used * 0.1}
        tokens = {k: int(v * window) for k, v in parts.items()}
        price = {"input": 3, "output": 15, "reasoning": 15, "cache_read": 0.3}
        costs = {k: round(tokens[k] * price[k] / 1e6, 4) for k in tokens}
        row = dict(tokens, context_window=window, costs=costs, cost=round(sum(costs.values()), 4))
        if label:
            row["label"] = label
        return row
    agents = [context(name, off, span, 200000) for name, off, span in
              [("research", 300, 1500), ("charts", 900, 1100), ("review", 100, 2600)]]
    # Sixty-eight made-up tasks, as in shadcn's tasks example; a few change
    # state each minute.
    verbs = ["Fix", "Write", "Review", "Ship", "Test", "Refactor", "Document", "Measure"]
    things = ["the login form", "the export job", "the sync retry", "dark mode", "the billing page",
              "the search index", "the release notes", "the cache layer", "the onboarding email"]
    states = ["working", "done", "done", "todo", "blocked", "done", "todo", "working"]
    tasks = []
    for k in range(68):
        st = states[int(noise("task", k, s // 60) * len(states))] if k % 7 == 0 else pick(states, "task", k)
        tasks.append({"id": f"TASK-{8700 + k * 13}", "title": f"{pick(verbs, 'v', k)} {pick(things, 't', k)}",
                      "status": st, "priority": pick(["low", "medium", "high", "medium"], "p", k),
                      "label": pick(["bug", "feature", "docs"], "l", k), "points": 1 + int(noise("pts", k) * 8)})
    # An assistant's tool calls in the AI SDK's shape. Every twenty seconds
    # the last call moves on a step: awaiting approval, done, then a new
    # one working, then denied.
    phase = (s // 20) % 4
    last = [("approval-requested", None), ("output-available", "Sent to 3 people"),
            ("input-available", None), ("output-denied", None)][phase]
    tool_calls = [
        {"toolCallId": "call_1", "toolName": "search_web", "state": "output-available",
         "input": {"query": "shadcn charts", "limit": 5}, "output": "5 results · ui.shadcn.com/charts first",
         "duration": 1.4},
        {"toolCallId": "call_2", "toolName": "fetch_page", "state": "output-available",
         "input": {"url": "https://example.com/pricing"}, "output": "200 OK · 14 kB of HTML", "duration": 2.4},
        {"toolCallId": "call_3", "toolName": "run_sql", "state": "output-error",
         "input": {"query": "select plan, count(*) from usage group by 1"},
         "errorText": "relation \"usage\" does not exist", "duration": 0.3},
        {"toolCallId": "call_4", "toolName": "summarize", "state": "input-available",
         "input": {"pages": 3, "style": "bullets"}, "started": iso(NOW - 4 - s % 20)},
        {"toolCallId": "call_5", "toolName": "send_email", "state": last[0],
         "input": {"to": "team@example.com", "subject": "Weekly digest"},
         **({"output": last[1], "duration": 0.8} if last[1] else {}),
         **({"started": iso(NOW - s % 20)} if last[0] == "input-available" else {})},
    ]
    # Made-up accounts by revenue; the middle of the table trades places
    # every ten seconds.
    accounts = [("Acme Ltd", "acme.example", 12400), ("Blue Finch", "bluefinch.example", 9100),
                ("Cobalt & Co", "cobalt.example", 8700), ("Dune Labs", "dunelabs.example", 8650),
                ("Ember Works", "ember.example", 6200), ("Fern Hollow", "fernhollow.example", 4100),
                ("Granite Bay", "granite.example", 2900)]
    swing = 300 if (s // 10) % 2 else -300
    leaders = [{"name": n, "domain": d, "revenue": v + (swing if n == "Dune Labs" else 0) + (s // 5 % 7) * 10}
               for n, d, v in accounts]
    # Made-up spend by team for the grouped table; one line is blocked, and
    # a cloud bill grows every five seconds.
    lines = [("Engineering", "Cloud hosting", "approved", 18200), ("Engineering", "CI minutes", "approved", 4100),
             ("Engineering", "Laptops", "pending", 12600), ("Engineering", "Monitoring", "approved", 3900),
             ("Sales", "Conference booth", "approved", 9800), ("Sales", "CRM seats", "approved", 7400),
             ("Sales", "Travel", "pending", 5200), ("Design", "Font licences", "approved", 1900),
             ("Design", "Prototype tool", "blocked", 2400), ("Design", "User research", "approved", 3600),
             ("Support", "Help desk seats", "approved", 4800), ("Support", "Phone line", "approved", 1100)]
    spend = [{"team": t, "item": n, "status": st, "amount": v + (s // 5 % 12) * 25 * (n == "Cloud hosting")}
             for t, n, st, v in lines]
    # Made-up weekly retention, long form: nine cohorts, the newest with
    # one week behind it. Each cohort's latest week is still filling in.
    curve = [100, 62, 48, 41, 36, 31, 27, 22, 18]
    retention = []
    for k in range(9):
        size = 900 + int(noise("cohort", k) * 400)
        for w in range(9 - k):
            share = curve[w] + (0 if w == 0 else int(noise("ret", k, w) * 7) - 3)
            active = round(size * share / 100) + (s // 5 % 6) * 2 * (w == 8 - k and w > 0)
            retention.append({"cohort": f"W{44 + k}", "week": f"W{w}", "active": active})
    # A made-up project by lines for the tree: one file grows while it is
    # worked on, one fails, one is blocked, and a new one comes and goes
    # every twenty seconds.
    files = [("app/src/main.rs", 210, "done"), ("app/src/ui/table.rs", 1520, "done"),
             ("app/src/ui/cards.rs", 980 + (s // 5 % 6) * 15, "working"), ("app/src/ui/charts.rs", 1340, "done"),
             ("app/src/model.rs", 760, "done"), ("app/src/spec.rs", 640, "failed"),
             ("app/tests/render.rs", 420, "done"), ("app/tests/gallery.rs", 180, "blocked"),
             ("app/docs/guide.md", 350, "done"), ("app/docs/gallery.md", 900, "done")]
    if (s // 20) % 2:
        files.append(("app/src/ui/tree.rs", 120, "working"))
    files = [{"path": p, "lines": n, "status": st} for p, n, st in files]
    # Made-up daily net sales for the month grid: a few sales or refunds a
    # day, some days a loss, and today's still adding up.
    today = s // 86400
    net = []
    for d in range(today - 34, today + 1):
        date = datetime.fromtimestamp(d * 86400, timezone.utc).strftime("%Y-%m-%d")
        for j in range(1 + int(noise("orders", d) * 4)):
            v = round(700 * noise("net", d, j) - 220)
            if d == today:
                v = round(v * (s % 86400) / 86400) + (s // 5 % 6) * 15 * (j == 0)
            net.append({"date": date, "net": v})
        if noise("refund", d) > 0.5 and d != today:
            net.append({"date": date, "net": -round(500 + 900 * noise("refund", d, 1))})
    return {"updated": iso(NOW), "stats": stats, "context": context(None, 520, 1200, 200000), "agents": agents,
            "tasks": tasks, "tool_calls": tool_calls, "leaders": leaders, "spend": spend, "retention": retention,
            "files": files, "net": net, "plans": plans(s), "changes": changes(s), "prs": prs(s)}


def markets():
    """For the market kinds: an order book around the made-up BTC price, in
    steps of 0.5, whose sizes shift a few levels at a time."""
    tick = 0.5
    t = int(NOW)
    mid = price("BTC", int(NOW // TICK))
    best_bid = math.floor(mid / tick) * tick
    best_ask = best_bid + tick * (1 + int(noise("gap", t // 6) * 2))

    def level(side, k, p):
        base = 0.04 + 2.4 * noise(side, round(p, 1)) ** 2 + 0.25 * k
        # A few levels move each second; the rest hold.
        moved = noise(side, k, t) > 0.75
        size = base * (1 + (0.35 * math.sin(t / 3 + k) if moved else 0))
        return [f"{p:.1f}", f"{size:.3f}"]

    asks = [level("ask", k, best_ask + k * tick * (1 + k // 6)) for k in range(14)]
    bids = [level("bid", k, best_bid - k * tick * (1 + k // 6)) for k in range(14)]

    # The tape: a few prints a second at the touch, the last 30 of them,
    # newest first; one in twenty is large.
    trades = []
    for sec in range(t, t - 20, -1):
        for j in reversed(range(int(noise("n", sec) * 4))):
            buy = noise("side", sec, j) > 0.42
            size = 0.002 + 0.9 * noise("size", sec, j) ** 3
            if noise("big", sec, j) > 0.95:
                size = 4 + 8 * noise("huge", sec, j)
            ms = sec * 1000 + int(noise("ms", sec, j) * 1000) // (j + 1)
            at = best_ask if buy else best_bid
            trades.append({"ts": ms, "side": "buy" if buy else "sell", "price": f"{at:.1f}", "qty": f"{size:.3f}"})
    trades.sort(key=lambda x: -x["ts"])
    return {"updated": iso(NOW), "symbol": "BTC-USD (sim)", "book": {"asks": asks, "bids": bids}, "trades": trades[:30]}


NOTES = [
    ("payment", "Payment received", "Invoice {n} from Acme Corp · ${amt}"),
    ("mention", "New comment on the launch doc", "\"Can we move the date to Friday?\""),
    ("deploy", "Deploy finished", "web {n} is live in 2 regions"),
    ("error", "Webhook failed", "POST /hooks/orders returned 502 three times"),
    ("approval", "Refund needs approval", "Order {n} · ${amt} · asked by support"),
    ("success", "Export ready", "orders-{n}.csv · 1.2 MB"),
]


def inbox():
    """For notifications: a card every 9 seconds, newest first. The three
    newest are unread; a refund waiting for approval needs the owner."""
    step = 9
    now = int(NOW // step)
    cards = []
    for k in range(10):
        n = now - k
        kind, title, detail = NOTES[n % len(NOTES)]
        amt = 20 + int(noise("amt", n) * 480)
        cards.append({
            "title": title,
            "detail": detail.format(n=1000 + n % 9000, amt=amt),
            "at": iso(n * step),
            "type": kind,
            "unread": k < 3,
            "needs": kind == "approval" and k < 3,
        })
    return {"updated": iso(NOW), "notifications": cards}


ROUTES = [("London", "Virginia"), ("Frankfurt", "Singapore"), ("Virginia", "Oregon"), ("Tokyo", "Sydney"),
          ("London", "Mumbai"), ("São Paulo", "Virginia"), ("Singapore", "Tokyo"), ("Frankfurt", "London")]


def edges():
    """For globe and routes: the edge regions, one of them with the newest
    request every six seconds, and the routes between them with a rate and
    a running count that rises on its own beat."""
    step, n = 6, len(REGIONS)
    turn = int(NOW // step)
    places = [{"name": name, "lat": lat, "lon": lon,
               "value": int(base * 10 * (0.8 + 0.4 * noise("rpm", name, int(NOW // 10)))),
               "last_seen": iso((turn - (turn - k) % n) * step),
               "status": "down" if noise("edge", name, int(NOW // 60)) > 0.97 else "up"}
              for k, (name, lat, lon, base) in enumerate(REGIONS)]
    beat = int(NOW % 86400 // 2)  # counts since midnight
    routes = [{"from": a, "to": b,
               "rate": int(200 + 1800 * noise("route", a, b) * (0.9 + 0.2 * noise("rr", a, b, int(NOW // 10)))),
               "count": 1000 * (k + 1) + beat // (3 + k),
               "status": "failed" if noise("rfail", a, b, int(NOW // 60)) > 0.93 else "ok"}
              for k, (a, b) in enumerate(ROUTES)]
    return {"updated": iso(NOW), "places": places, "routes": routes}


THOUGHT = [
    "The test fails only on the merge commit, so start from the merge base.",
    "The base passes, so the conflict resolution changed something.",
    "Checking the merge: the config loader was edited on both sides.",
    "One side renamed refresh to refresh_every; the other added a default.",
    "The resolution kept the old name, so the default never applies.",
    "Fix: read refresh_every, and fall back to refresh with a warning.",
]


def thinking():
    """For reasoning: a thought every 30 seconds that streams for 20, its
    text arriving a sentence every few seconds, then done."""
    cycle, stream = 30, 20
    start = int(NOW // cycle) * cycle
    age = NOW - start
    done = age >= stream
    said = THOUGHT if done else THOUGHT[: 1 + int(age / stream * len(THOUGHT))]
    def step(label, at, sources=()):
        state = "complete" if done or age > at + 6 else "active" if age > at else "pending"
        return {"label": label, "status": state, "sources": list(sources)}
    out = {
        "status": "complete" if done else "running",
        "started_at": iso(start),
        "reasoning": "\n".join(said),
        "steps": [step("Find where it breaks", 0, ["ci log"]), step("Read the merge", 6, ["git diff", "config.rs"]),
                  step("Write the fix", 12)],
    }
    if done:
        out["secs"] = stream
    return {"updated": iso(NOW), "thought": out}


CONNECTORS = [("github", "in", 32), ("stripe", "in", 48), ("linear", "in", 9), ("gmail", "in", 21),
              ("slack", "out", 40), ("postgres", "out", 110)]


def connectors():
    """For beam: connectors into an agent and out of it. Each counts its
    events since midnight, some rising every refresh; stripe fails for a
    third of every minute."""
    day = NOW % 86400
    edges = []
    for name, way, per_min in CONNECTORS:
        tick = int(day // 2)
        # Quiet edges skip some refreshes, so not every pulse fires at once.
        busy = sum(1 for k in range(tick - 30, tick + 1) if noise(name, k) > 0.35)
        count = int(per_min * day / 60 * 0.6) + busy
        failing = name == "stripe" and int(NOW // 20) % 3 == 0
        edges.append({
            "name": name,
            "dir": way,
            "rate": round(per_min * (0.8 + 0.4 * noise("rate", name, int(NOW // 10))), 1),
            "count": count,
            "status": "error" if failing else "ok",
            "error": "401 Unauthorized: the API key was revoked" if failing else None,
            "at": iso(NOW - int(noise("at", name, tick) * 9)),
        })
    return {"updated": iso(NOW), "hub": "agent", "edges": edges}


def checkout():
    """For stepper: an order going through four steps over 80 seconds, each
    step's state its fraction done; payment waits on the bank for a while."""
    t = (NOW + 48) % 80
    names = ["Cart", "Shipping", "Payment", "Confirm"]
    steps = []
    for k, name in enumerate(names):
        frac = min(1.0, max(0.0, (t - 20 * k) / 20))
        state = "blocked" if name == "Payment" and 50 <= t < 56 else round(frac, 2)
        steps.append({"name": name, "state": state, "seconds": round(20 * frac, 1) if frac >= 1 else None})
    return {"updated": iso(NOW), "order": 1000 + int((NOW + 48) // 80) % 9000, "steps": steps}


HEADLINES = ["Chip makers lead the rally", "Rates hold for a third month", "Oil slips on supply news",
             "A quiet open in Tokyo", "Retail sales beat estimates", "Bond yields edge lower",
             "Shipping costs ease again", "Factory orders rise in March", "Gold steadies near its high",
             "Jobless claims fall", "Housing starts beat forecasts", "Copper climbs on demand hopes",
             "A strong week for small caps", "The dollar softens", "Grain prices drift higher",
             "Airlines gain on lower fuel", "Consumer mood improves", "Tech leads a late recovery"]


def headlines(n=8):
    """For marquee: the newest headlines, a new one every 15 seconds."""
    i = int(NOW // 15)
    return {"updated": iso(NOW), "news": [{"title": HEADLINES[(i - k) % len(HEADLINES)], "at": iso((i - k) * 15)}
                                          for k in range(n)]}


QUOTES = [("Setup took minutes and the team never looked back.", "A head of support"),
          ("We see a failing deploy before anyone asks about it.", "A platform lead"),
          ("It is the one screen we keep open all day.", "An operations manager")]


def highlights():
    """For carousel: three numbers and a quote. Revenue moves every 20
    seconds, users every minute; the quote changes each hour."""
    i, m = int(NOW // 20), int(NOW // 60)
    rev = 48000 + int(900 * noise("rev", i))
    users = 1180 + int(60 * noise("users", m))
    quote, by = QUOTES[int(NOW // 3600) % len(QUOTES)]
    return {"updated": iso(NOW), "cards": [
        {"label": "Revenue", "value": f"${rev / 1000:.1f}k", "delta": f"+{rev / 430 - 100:.0f}%", "detail": "this month so far"},
        {"label": "Active users", "value": users, "delta": users - 1173, "detail": "in the last hour"},
        {"label": "Churn", "value": "2.1%", "delta": "-0.4%", "detail": "trailing 30 days"},
        {"quote": quote, "author": by},
    ]}


FEEDS = {f.__name__: f for f in [prices, agents, tasks, logs, metrics, events, deploys, checks,
                                  funnel, activity, jobs, build, request, approvals, pipeline, thread, diff,
                                  fleet, motion, cards, markets, inbox, thinking, edges, connectors, checkout,
                                  headlines, highlights]}


# --- blocks lane: dashboard blocks and recipes --------------------------------


def visitors(days=91):
    """Daily visitors by device for the last 91 days, as shadcn's interactive
    area chart shows them: a weekly rhythm (mobile up at weekends), a slow
    rise, and the odd spike."""
    today = int(NOW // 86400)
    out = []
    for d in range(today - days + 1, today + 1):
        weekend = (d + 3) % 7 >= 5  # 1970-01-01 was a Thursday
        rise = 1 + 0.35 * (d - today + days) / days
        spike = 1.7 if noise("spike", d) > 0.95 else 1.0
        desktop = 210 * (0.7 if weekend else 1.0) * rise * spike * (0.8 + 0.4 * noise("desktop", d))
        mobile = 150 * (1.45 if weekend else 1.0) * rise * spike * (0.75 + 0.5 * noise("mobile", d))
        out.append({"date": iso(d * 86400)[:10], "desktop": round(desktop), "mobile": round(mobile)})
    return {"days": out}


SECTIONS = [  # (header, section type, target pages)
    ("Cover page", "Cover page", 1), ("Table of contents", "Table of contents", 2), ("Executive summary", "Narrative", 4),
    ("Technical approach", "Narrative", 12), ("Design", "Narrative", 8), ("Capabilities", "Narrative", 6),
    ("Integration with current systems", "Narrative", 7), ("What sets us apart", "Narrative", 3),
    ("Services we offer", "Technical content", 9), ("Rollout plan", "Planning", 5), ("Risks and how we handle them", "Narrative", 4),
    ("Pricing", "Financials", 3), ("Team and staffing", "Narrative", 4), ("Timeline", "Planning", 2),
    ("Support after launch", "Technical content", 3), ("Appendix", "Reference", 10),
]
REVIEWERS = ["ana", "raj", "mei", "tom"]


def proposal():
    """A proposal being written, after shadcn's dashboard-01: four cards with
    six months behind them, the outline with who reviews what, past work,
    key people and the documents in focus. Sections finish over time."""
    today = datetime.fromtimestamp(NOW, timezone.utc)
    months = []
    for k in range(6):
        m = today.year * 12 + today.month - 1 - 5 + k  # calendar months, oldest first
        months.append({
            "month": f"{m // 12}-{m % 12 + 1:02d}",
            "revenue": int(38000 * (1 + 0.04 * k) * (0.92 + 0.16 * noise("rev", m))),
            "customers": int(1100 * (1.15 - 0.03 * k) * (0.8 + 0.4 * noise("cus", m))),
            "accounts": int(41000 + 900 * k + 600 * noise("acc", m)),
            "growth": round(2.5 + 2.5 * noise("gro", m), 1),
        })
    hour = int(NOW // 3600)
    outline = []
    for k, (header, kind, pages) in enumerate(SECTIONS):
        done_at = 12 + int(200 * noise("done", k))  # hours into the quarter
        start_at = done_at - 30 - int(60 * noise("start", k))
        at = hour % 240 + 24
        status = "Done" if at >= done_at else "In progress" if at >= start_at else "Not started"

        def written_at(t):
            return pages if t >= done_at else 0 if t < start_at else max(1, int(pages * (t - start_at) / (done_at - start_at)))

        outline.append({"header": header, "type": kind, "status": status, "target": pages, "pages": written_at(at),
                        "limit": pages + 1 + int(3 * noise("lim", k)),
                        "reviewer": pick(REVIEWERS, "rev", k) if noise("assign", k) > 0.2 else "unassigned",
                        # Pages written, six hours apart, the last now.
                        "history": [written_at(at - 6 * j) for j in range(15, -1, -1)]})
    past = [
        {"project": "Records portal rebuild", "client": "Northwind (sim)", "year": "2025 Q3", "value": 420000, "rating": "Exceeded"},
        {"project": "Field app for inspectors", "client": "Contoso (sim)", "year": "2024 Q4", "value": 185000, "rating": "Met"},
        {"project": "Payments migration", "client": "Fabrikam (sim)", "year": "2024 Q1", "value": 310000, "rating": "Met"},
    ]
    people = [
        {"name": "ana", "role": "Delivery lead", "years": 12, "time": "60%"},
        {"name": "raj", "role": "Lead engineer", "years": 9, "time": "100%"},
    ]
    documents = [{"title": t, "owner": pick(REVIEWERS, "own", t), "words": int(800 + 5200 * noise("w", t, hour // 6)),
                  "updated": iso((hour - int(70 * noise("upd", t, hour // 6))) * 3600)}
                 for t in ["Requirements matrix", "Security answers", "Pricing sheet", "Staffing plan", "Past work summaries"]]
    done = sum(o["status"] == "Done" for o in outline)
    return {"months": months, "outline": outline, "past": past, "people": people, "documents": documents,
            "done": done, "sections": len(outline)}


FEEDS.update({f.__name__: f for f in [visitors, proposal]})


RUN_STEPS = [  # (plan step, what it thinks, the call it makes, its output, files it touches)
    ("Read the reports page and its tests", "The export belongs next to the existing filters. The page already builds rows for the table, so the CSV can reuse them instead of querying again.",
     ["rg", "-n", "build_rows", "src/reports"], "src/reports/page.rs:41: fn build_rows(filter: &Filter) -> Vec<Row>", []),
    ("Add an export button", "One button in the toolbar, disabled while rows load. It should export what the filters show, not the whole table.",
     ["cargo", "check", "-p", "reports"], "    Checking reports v0.3.1\n    Finished `dev` profile in 3.4s", ["src/reports/toolbar.rs"]),
    ("Write the CSV writer", "Quote every field and write dates as ISO, so a spreadsheet never guesses the format. Money stays in cents with a header that says so.",
     ["cargo", "test", "-p", "reports", "csv"], "running 6 tests\ntest csv::quotes_commas ... ok\ntest result: ok. 6 passed", ["src/reports/csv.rs", "src/reports/toolbar.rs"]),
    ("Ask before touching the shared schema", "Exports should record when they ran, which needs an exported_at column in the shared schema. That is not mine to change without a yes.",
     None, None, ["src/reports/csv.rs"]),
    ("Test with 10,000 rows", "Ten thousand rows must stream: buffering them all doubles memory. Writing row by row keeps it flat.",
     ["cargo", "test", "-p", "reports", "--", "--ignored", "large"], "test csv::ten_thousand_rows ... ok (1.8s)", ["src/reports/csv.rs", "tests/export.rs"]),
    ("Commit and open a draft PR", "Everything passes. One commit, the PR as a draft so the schema change gets its own review.",
     ["git", "commit", "-m", "Reports export to CSV"], "[export-csv 4f2a9c1] Reports export to CSV\n 4 files changed, 212 insertions(+), 9 deletions(-)", ["src/reports/csv.rs", "src/reports/toolbar.rs", "tests/export.rs", "migrations/0042_exported_at.sql"]),
]


def agent_run():
    """One agent's run on one task, a step every 30 seconds: what it was
    asked, what it thinks, the commands it ran, its plan and queue, what
    it changed, its tests and the tokens it spent. It stops once to ask."""
    tick = int(NOW // 30)
    n = len(RUN_STEPS) + 2
    k = tick % n  # 0..len: the step under way; len and len+1: done
    start = (tick - k) * 30
    done = k >= len(RUN_STEPS)
    step = min(k, len(RUN_STEPS) - 1)
    blocked = k == 3
    thread = [{"who": "owner", "text": "Add CSV export to the reports page. Keep the filters.", "at": iso(start)}]
    thread += [{"who": "agent:builder", "text": f"{RUN_STEPS[j][0]}: done." if j < k else f"Working on: {RUN_STEPS[j][0].lower()}.", "at": iso(start + 30 * j + 5)}
               for j in range(min(k + 1, len(RUN_STEPS)))]
    if k > 3:
        thread.insert(5, {"who": "owner", "text": "yes, add exported_at", "at": iso(start + 30 * 3 + 20)})
    calls = []
    for j in range(min(k + 1, len(RUN_STEPS))):
        argv, out = RUN_STEPS[j][2], RUN_STEPS[j][3]
        if argv is None:
            calls.append({"toolName": "apply_migration", "input": {"file": "db/schema.sql", "change": "add column exported_at"},
                          "state": "output-available" if j < k else "approval-requested", "at": iso(start + 30 * j + 8),
                          "duration": 0.6 if j < k else None, "output": "ALTER TABLE exports ADD COLUMN exported_at" if j < k else ""})
            continue
        running = j == k and not done and int(NOW) % 30 < 12
        calls.append({"toolName": "bash", "input": {"command": " ".join(argv)}, "state": "input-available" if running else "output-available",
                      "duration": None if running else round(0.4 + 4 * noise("dur", j), 1),
                      "at": iso(start + 30 * j + 8), "output": "" if running else out})
    plan = [{"title": t, "done": j < k, "status": "blocked" if j == k and blocked else "in progress" if j == k else "done" if j < k else "todo",
             "owner": "builder"} for j, (t, *_rest) in enumerate(RUN_STEPS)]
    queue = [{"title": t, "done": done and j == 0, "owner": o} for j, (t, o) in enumerate(
        [("Document the export in the user guide", "builder"), ("Add XLSX after the CSV lands", "owner"), ("Review the schema change", "owner")])]
    touched = sorted({f for j in range(step + 1) for f in RUN_STEPS[j][4]})
    files = [{"path": f, "added": int(10 + 90 * noise("add", f, step)), "removed": int(12 * noise("rm", f, step))} for f in touched]
    tests = [("csv::quotes_commas", 2), ("csv::iso_dates", 2), ("csv::money_in_cents", 2), ("toolbar::disabled_while_loading", 1),
             ("export::ten_thousand_rows", 4), ("export::keeps_filters", 4)]
    checks = [{"name": t, "status": "pass" if k > at or done else "running" if k == at else "pending",
               "latency_ms": int(40 + 900 * noise("t", t)) if k > at or done else None} for t, at in tests if k >= at - 1 or done]
    if k == 4 and int(NOW) % 30 < 10:
        checks[-1]["status"] = "fail"
    context = int(18000 + (180000 - 18000) * min(1.0, (k + (NOW % 30) / 30) / (len(RUN_STEPS) + 0.4)))
    meters = [{"name": "context", "used": context, "limit": 200000, "unit": "tokens"},
              {"name": "output", "used": int(context * 0.09), "limit": 32000, "unit": "tokens"},
              {"name": "cost", "used": round(context / 200000 * 2.4, 2), "limit": 5, "unit": "usd"}]
    usage = {"input_tokens": int(context * 0.55), "output_tokens": int(context * 0.09), "reasoning_tokens": int(context * 0.06),
             "cache_read_input_tokens": context - int(context * 0.55) - int(context * 0.09) - int(context * 0.06),
             "context_window": 200000, "cost_usd": round(context / 200000 * 2.4, 2)}
    needs = [{"label": "builder", "state": "blocked", "since": iso(start + 30 * 3 + 2),
              "question": "The export needs an exported_at column in the shared schema. OK to add it?"}] if blocked else []
    state = "done" if done else "blocked" if blocked else "working"
    reasoning = "Done. The PR is open as a draft." if done else RUN_STEPS[step][1]
    thought = {"text": reasoning, "state": "done" if done or blocked else "working", "started": iso(start + 30 * step + 2)}
    if done or blocked:
        thought["ended"] = iso(start + 30 * step + 14)
    return {"agent": "builder", "task": "Add CSV export to the reports page", "state": state, "step": RUN_STEPS[step][0],
            "thread": thread, "reasoning": reasoning, "thought": thought, "calls": calls, "plan": plan, "queue": queue, "files": files,
            "added": sum(f["added"] for f in files), "removed": sum(f["removed"] for f in files),
            "checks": checks, "meters": meters, "usage": usage, "needs": needs}


FEEDS.update({f.__name__: f for f in [agent_run]})


def desk(focus="ACME", levels=10):
    """The prices feed plus one symbol's order book (sizes around the last
    price, as rows and as [price, size] levels), a tape of the last trades,
    and where each symbol's last sits in its day range."""
    p = prices()
    s = next(x for x in p["symbols"] if x["symbol"] == focus)
    mid, step, at = s["last"], 0.05, int(NOW // 2)
    size = lambda side, k: int(40 + 960 * noise(side, focus, k, at) ** 2 * (1 + k / levels))
    bids = [(round(mid - step * (k + 0.5), 2), size("bid", k)) for k in range(levels)]
    asks = [(round(mid + step * (k + 0.5), 2), size("ask", k)) for k in range(levels)]
    book = [{"bid": b, "bid_size": bs, "ask": a, "ask_size": as_} for (b, bs), (a, as_) in zip(bids, asks)]
    trades = []
    for k in range(24):
        t = int(NOW) - 3 * k - int(2 * noise("gap", k, int(NOW // 3)))
        buy = noise("side", t) > 0.45
        trades.append({"time": iso(t), "side": "buy" if buy else "sell", "price": round(mid + (step if buy else -step) * noise("px", t), 2),
                       "size": int(5 + 400 * noise("sz", t) ** 3)})
    ranges = [{"symbol": x["symbol"], "where": round(100 * (x["last"] - x["low"]) / max(x["high"] - x["low"], 1e-9), 1),
               "open": round(100 * (x["open"] - x["low"]) / max(x["high"] - x["low"], 1e-9), 1)} for x in p["symbols"]]
    return {**p, "focus": focus, "book": book, "spread": round(asks[0][0] - bids[0][0], 2),
            "levels": {"bids": [list(b) for b in bids], "asks": [list(a) for a in asks]},
            "trades": trades, "ranges": ranges}


FEEDS.update({f.__name__: f for f in [desk]})


INCIDENTS = [("api", "Elevated error rate on writes", 42), ("mail", "Delayed delivery to one provider", 95),
             ("search", "Slow queries after an index rebuild", 28), ("web", "Static assets failed in one region", 12),
             ("db", "Failover to the replica", 7), ("auth", "Sign-in errors for SSO accounts", 33)]


def status_page():
    """A public status page: the overall state, what is open now, 90 days
    of uptime per service, latency percentiles, past incidents and the
    regions that check from outside."""
    c = checks()
    open_now = [x for x in c["checks"] if x["status"] != "up"]
    down = sum(x["status"] == "down" for x in open_now)
    summary = ("All systems operational" if not open_now
               else f"{down} down" if down == len(open_now) else f"{len(open_now)} degraded" if not down
               else f"{down} down, {len(open_now) - down} degraded")
    minute = int(NOW // 60)
    latency = []
    for m in range(minute - 59, minute + 1):
        base = 80 + 30 * math.sin(m / 9) + 25 * noise("p50", m)
        latency.append({"time": iso(m * 60), "p50": round(base), "p95": round(base * (1.9 + 0.4 * noise("p95", m))),
                        "p99": round(base * (3.1 + 1.2 * noise("p99", m) ** 2))})
    day = int(NOW // 86400)
    # Changelog entries (status, title, body), with the feed's who and what kept.
    incidents = [{"at": iso((day - 3 - 11 * k) * 86400 + int(86400 * noise("inc", k))), "who": svc,
                  "what": f"Resolved · {what} · {mins} min", "status": "resolved", "title": what,
                  "body": f"{svc}: resolved after {mins} min."} for k, (svc, what, mins) in enumerate(INCIDENTS)]
    incidents = [{"at": x["checked"], "who": x["name"], "what": f"Investigating · {x['name']} is {x['status']}",
                  "status": "investigating", "title": f"{x['name']} is {x['status']}",
                  "body": f"{x['name']}: checks report {x['status']}; we are looking into it."} for x in open_now] + incidents
    return {"summary": summary, "operational": not open_now, "alerts": c["alerts"],
            "services": [{"name": x["name"], "days": x["history"]} for x in c["checks"]],
            "checks": c["checks"], "up": c["up"], "total": c["total"], "latency": latency,
            "incidents": incidents,
            "regions": [{**r, "p95_ms": None if r["status"] == "down" else r["p95_ms"]} for r in c["regions"]]}


FEEDS.update({f.__name__: f for f in [status_page]})

PAGES = ["/", "/pricing", "/docs/getting-started", "/blog/launch-week", "/docs/api", "/changelog", "/customers", "/docs/billing",
         "/signup", "/about"]


def product(days=91):
    """A product's analytics, after PostHog and Plausible: page views,
    visitors and signups a day, the funnel from a visit to a paid plan,
    weekly retention by signup cohort, the top pages and the plan mix."""
    today = int(NOW // 86400)
    hour = (NOW % 86400) / 86400
    out, plans = [], []
    for d in range(today - days + 1, today + 1):
        weekend = (d + 3) % 7 >= 5
        rise = 1 + 0.5 * (d - today + days) / days
        part = hour if d == today else 1.0
        visitors = 900 * (0.62 if weekend else 1.0) * rise * (0.85 + 0.3 * noise("pv", d)) * part
        out.append({"date": iso(d * 86400)[:10], "pageviews": round(visitors * (2.6 + 0.6 * noise("depth", d))),
                    "visitors": round(visitors), "signups": round(visitors * (0.028 + 0.012 * noise("su", d)))})
        if (d - today) % 7 == 0:
            pro = 0.22 + 0.10 * (d - today + days) / days + 0.02 * noise("pro", d)
            team = 0.08 + 0.05 * (d - today + days) / days + 0.01 * noise("team", d)
            plans.append({"week": iso(d * 86400)[:10], "free": round(1800 * (1 - pro - team)), "pro": round(1800 * pro),
                          "team": round(1800 * team)})
    month = out[-30:]
    visits = sum(r["visitors"] for r in month)
    steps, n = [], visits
    for step, keep in [("Visited", 1.0), ("Viewed pricing", 0.31), ("Signed up", 0.12), ("Activated", 0.58), ("Subscribed", 0.21)]:
        n = round(n * keep * (0.95 + 0.1 * noise("f", step, today // 7)))
        steps.append({"step": step, "n": n})
    cohort = []
    for w in range(8, 0, -1):
        start = (today // 7 - w) * 7
        for age in range(w):
            kept = 100 * (0.42 + 0.08 * noise("c0", w)) * (0.86 ** age) + (0 if age else 58)
            week = datetime.fromtimestamp(start * 86400, timezone.utc).strftime("%b %-d")
            cohort.append({"week": week, "age": f"week {age}", "retained": round(min(100, kept), 1)})
    pages = sorted(({"path": p, "views": round(sum(r["pageviews"] for r in month) * share)}
                    for p, share in zip(PAGES, [0.24, 0.15, 0.11, 0.09 + 0.05 * noise("blog", today), 0.07, 0.06, 0.05, 0.04, 0.035, 0.02])),
                   key=lambda r: -r["views"])
    return {"days": out, "funnel": steps, "cohort": cohort, "pages": pages, "plans": plans}


FEEDS.update({f.__name__: f for f in [product]})


def a2ui():
    """A deploy card as A2UI messages, the way an MCP server ships its own
    panel: a heading, the steps so far and one button. The canary's share
    climbs every ten seconds; the button only names the action "ack", and
    the board decides what that runs."""
    s = int(NOW)
    canary = [5, 10, 25, 50][s // 10 % 4]
    steps = [f"✓ build passed", "✓ tests 412 passed", f"◐ canary {canary}% of traffic", "○ rollout waits for you"]
    comps = [
        {"id": "root", "component": "Column", "children": ["title", "steps", "ack"]},
        {"id": "title", "component": "Text", "text": "Deploy api v2.14", "variant": "h3"},
        {"id": "steps", "component": "List", "children": [f"s{k}" for k in range(len(steps))]},
        *({"id": f"s{k}", "component": "Text", "text": t, "variant": "body"} for k, t in enumerate(steps)),
        {"id": "ack", "component": "Button", "child": "ack_label",
         "action": {"event": {"name": "ack", "context": {"deploy": "api v2.14"}}}},
        {"id": "ack_label", "component": "Text", "text": "Acknowledge"},
    ]
    card = [
        {"version": "v1.0", "createSurface": {"surfaceId": "deploy", "catalogId": "basic"}},
        {"version": "v1.0", "updateComponents": {"surfaceId": "deploy", "components": comps}},
    ]
    return {"updated": iso(NOW), "card": card}


FEEDS.update({f.__name__: f for f in [a2ui]})


def write_all(folder):
    os.makedirs(folder, exist_ok=True)
    for name, f in FEEDS.items():
        path = os.path.join(folder, name + ".json")
        with open(path + ".tmp", "w") as out:
            json.dump(f(), out, indent=1)
        os.replace(path + ".tmp", path)  # a reader never sees half a file


def check():
    global NOW
    for at in (1796500000, 1796500033.5, time.time()):
        NOW = at
        for name, f in FEEDS.items():
            out = json.loads(json.dumps(f()))
            assert out and isinstance(out, dict), name
    NOW = 1796500000
    p = prices()
    assert all(s["low"] <= min(s["open"], s["last"]) and s["high"] >= max(s["open"], s["last"]) for s in p["symbols"])
    assert all(b["low"] <= b["open"] <= b["high"] and b["low"] <= b["close"] <= b["high"] for s in p["bars"].values() for b in s)
    NOW += 2
    assert prices()["bars"]["ACME"][-2] == p["bars"]["ACME"][-2], "history is stable between calls"
    assert len(logs()["lines"]) > 10 and metrics()["series"][-1]["t"].endswith("Z")
    assert sum(s["state"] == "running" for s in jobs()["steps"]) <= 1
    # Across whole CI runs, a job starts only after what it needs succeeded,
    # and some runs fail.
    seen = set()
    for t in range(1796500000, 1796500000 + 3000, 7):
        NOW = t
        by = {j["name"]: j for j in build()["jobs"]}
        for j in by.values():
            seen.add(j["status"])
            if j["start"] is not None:
                assert all(by[n]["status"] == "success" for n in j["needs"]), (t, j)
    assert {"success", "failure", "skipped", "in_progress", "queued"} <= seen, seen
    print(f"ok: {len(FEEDS)} feeds")


if __name__ == "__main__":
    arg = sys.argv[1] if len(sys.argv) > 1 else ""
    if arg == "--check":
        check()
    elif arg in ("--write", "--watch") and len(sys.argv) > 2:
        every = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0
        while True:
            write_all(sys.argv[2])
            if arg == "--write":
                break
            time.sleep(every)
            NOW = time.time()
    elif arg in FEEDS:
        print(json.dumps(FEEDS[arg](), indent=1))
    else:
        print("feeds: " + " ".join(FEEDS) + "\n(python3 gallery/sim.py FEED prints one as JSON)",
              file=sys.stderr if arg else sys.stdout)
        sys.exit(2 if arg else 0)
