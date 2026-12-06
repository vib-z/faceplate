#!/usr/bin/env python3
"""A git repository's recent history as JSON, for recipes/repo.toml.

    python3 gitlog.py [REPO] [DAYS]     default: this folder, 30 days

Reads only (git log). One row per commit with its day, author, subject and
lines changed, plus totals by day and by author.
"""
import json
import subprocess
import sys

repo = sys.argv[1] if len(sys.argv) > 1 else "."
days = int(sys.argv[2]) if len(sys.argv) > 2 else 30
out = subprocess.run(
    ["git", "-C", repo, "log", f"--since={days}.days", "--no-merges", "--date=short",
     "--pretty=format:\x1e%h\x1f%ad\x1f%an\x1f%s", "--numstat"],
    capture_output=True, text=True, timeout=15)
if out.returncode:
    sys.exit(out.stderr.strip() or "git log failed")
commits = []
for block in out.stdout.split("\x1e")[1:]:
    head, *stats = block.strip("\n").split("\n")
    sha, day, author, subject = head.split("\x1f")
    added = removed = files = 0
    for line in stats:
        f = line.split("\t")
        if len(f) == 3:
            files += 1
            added += int(f[0]) if f[0].isdigit() else 0
            removed += int(f[1]) if f[1].isdigit() else 0
    commits.append({"sha": sha, "day": day, "author": author, "subject": subject,
                    "files": files, "added": added, "removed": removed})
by_day = {}
for c in commits:
    by_day[c["day"]] = by_day.get(c["day"], 0) + 1
print(json.dumps({
    "repo": repo, "days": days, "commits": commits,
    "per_day": [{"day": d, "commits": n} for d, n in sorted(by_day.items())],
    "added": sum(c["added"] for c in commits), "removed": sum(c["removed"] for c in commits),
}, indent=1))
