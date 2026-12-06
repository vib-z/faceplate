#!/usr/bin/env python3
"""Made-up live data for gallery/motion-live.toml: a pure function of the
current time, printed as JSON. Usage: simulate.py work|system|markets|schedule

Every value moves on a slow cycle, so each motion kind has something to show:
jobs finish and collapse to a check, steps advance, meters cross warn and
bad, pings age, queues drain, prices tick, deadlines count down and notes grow.
"""
import json
import math
import sys
import time


def iso(t):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t))


def clamp(v, lo, hi):
    return max(lo, min(hi, v))


def work(t):
    phase = t % 60
    jobs = [
        {"name": "build", "done": int(clamp(phase * 6, 0, 200)), "total": 200, "took": 33.3},
        {"name": "test", "done": int(clamp((phase - 20) * 4, 0, 40)), "total": 40, "took": 10.0},
        {"name": "lint", "done": 18, "total": 18, "took": 1.2},
        {"name": "deploy", "done": int(clamp(phase - 40, 0, 10)), "total": 10, "took": 10.0},
    ]
    for j in jobs:
        if j["done"] < j["total"]:
            del j["took"]
    step_phase = t % 48
    steps = []
    for k, name in enumerate(["Lint", "Typecheck", "Bundle", "Deploy"]):
        p = round(clamp((step_phase - 10 * k) / 10, 0, 1), 2)
        steps.append({"name": name, "progress": p, **({"took": 10.0} if p >= 1 else {})})
    cycle = ["working", "waiting", "done", "failed", "queued"]
    agents = [
        {"name": f"agent-{k + 1}", "state": cycle[(k + int(t // 6)) % 5]} for k in range(5)
    ]
    deploy = ["deploying"] * 4 + ["done"] * 2 + ["failed", "waiting"]
    lines = [
        "# Release notes",
        "- Steps draw a check when they finish",
        "- Meters take a tone past warn and bad",
        "- Prices tick along the tape",
        "- Deadlines count down in dots",
        "- **Everything** reads as text in a capture",
    ]
    shown = 1 + int(t // 4) % len(lines)
    return {
        "jobs": jobs,
        "release": {"done": int(t // 10) % 13, "total": 12},
        "steps": steps,
        "agents": agents,
        "deploy": {"state": deploy[int(t // 5) % len(deploy)]},
        "notes": "\n".join(lines[:shown]),
    }


def system(t):
    s = int(t)
    cores = [
        {"name": f"cpu{k}", "usage": round(clamp(50 + 48 * math.sin(s / (5 + k) + k), 0, 100))}
        for k in range(4)
    ]

    def req(x):
        return round(200 + 60 * math.sin(x / 6) + 25 * math.sin(x / 2.3))

    return {
        "cores": cores,
        "disk": {"used": round(430 + 60 * math.sin(s / 20)), "size": 500},
        "requests": [req(x) for x in range(s - 23, s + 1)],
        "sync": {"sent": round((s % 35) / 10, 1), "received": round(min(3.5, (s % 25) / 5), 1), "size": 3.5},
        "services": [
            {"name": "api", "seen": iso(t - (s % 4))},
            {"name": "db", "seen": iso(t - (s % 90))},
            {"name": "cache", "seen": iso(t - 7200)},
            {"name": "worker", "age": s % 20},
        ],
        "queues": [
            {"name": "email", "backlog": round(24 + 22 * math.sin(s / 9)), "per_sec": 3.5},
            {"name": "webhooks", "backlog": 0, "per_sec": 9},
            {"name": "exports", "backlog": 7, "per_sec": 0},
        ],
    }


def markets(t):
    s = int(t)
    out = []
    for k, (sym, base) in enumerate(
        [("ACME", 191.2), ("GLOBX", 402.1), ("INITC", 58.75), ("UMBRL", 12.04), ("STARK", 880.5), ("WAYNE", 133.33)]
    ):
        price = lambda x: round(base * (1 + 0.03 * math.sin(x / (7 + k) + k)), 2)
        out.append({"symbol": sym, "price": price(s), "change": round(price(s) - price(s - 3), 2)})
    return {"quotes": out}


def schedule(t):
    s = int(t)
    return {
        "deadlines": [
            {"name": "Code freeze", "due": iso(s - s % 600 + 600)},
            {"name": "Design review", "due": iso(s - s % 3600 + 7800)},
            {"name": "Invoice run", "due": iso(s - 300)},
        ],
        "focus": {"ends": iso(s - s % 1500 + 1500)},
    }


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "work"
    print(json.dumps({"work": work, "system": system, "markets": markets, "schedule": schedule}[what](time.time())))
