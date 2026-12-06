#!/usr/bin/env python3
"""A job folder as JSON, for gallery/job.toml.

    python3 job.py [JOB_FOLDER] [--panes REX_STATUS.json]

The folder comes from the argument, else FACEPLATE_JOB. Each subfolder with a
BRIEF.md is a lane. For each lane: its Rex pane's state (from `faceplate
rex-status --json`, matched by label: the lane's name, or a label ending in
-<lane> such as night-charts), whether it has a REPORT.md, an open question
(a QUESTION*.md whose name does not say "answered") verbatim, the newest
commit of the worktree its BRIEF names ("Worktree `path`, branch `name`"),
and when anything in it last changed. It only reads.
"""
import json
import os
import re
import subprocess
import sys
import time


def age(secs):
    secs = max(0, int(secs))
    if secs < 60:
        return "now"
    m, h, d = secs // 60, secs // 3600, secs // 86400
    if d:
        return f"{d}d {h % 24}h"
    if h:
        return f"{h}h {m % 60:02d}m"
    return f"{m}m"


def panes(path):
    """Rex's panes: from a file, else from rex-status; [] outside Rex."""
    try:
        if path:
            with open(path) as f:
                doc = json.load(f)
        else:
            out = subprocess.run(["faceplate", "rex-status", "--json"], capture_output=True, text=True, timeout=10)
            doc = json.loads(out.stdout)
        return doc.get("blocks", []), None
    except (OSError, ValueError, subprocess.SubprocessError) as e:
        return [], f"no pane states: {e}"


def pane_for(lane, blocks):
    exact = [b for b in blocks if b.get("label") == lane]
    suffix = [b for b in blocks if str(b.get("label", "")).endswith("-" + lane)]
    return (exact + suffix + [None])[0]


def commit(lane_dir, brief):
    tree = re.search(r"[Ww]orktree\s+`([^`]+)`", brief)
    if not tree:
        return None
    path = os.path.join(lane_dir, os.path.expanduser(tree.group(1)))
    branch = re.search(r"branch\s+`([^`]+)`", brief)
    ref = branch.group(1) if branch else "HEAD"
    try:
        out = subprocess.run(["git", "-C", path, "log", "-1", "--format=%h%x09%ct%x09%s", ref, "--"],
                             capture_output=True, text=True, timeout=10)
        sha, at, subject = out.stdout.strip().split("\t", 2)
        return {"sha": sha, "at": int(at), "subject": subject, "branch": branch.group(1) if branch else None}
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


def lane(job, name, blocks, note, now):
    d = os.path.join(job, name)
    files = [os.path.join(r, f) for r, _, fs in os.walk(d) for f in fs]
    with open(os.path.join(d, "BRIEF.md")) as f:
        brief = f.read()
    asks = sorted(f for f in os.listdir(d) if f.startswith("QUESTION") and "answered" not in f.lower())
    question = None
    if asks:
        with open(os.path.join(d, asks[0])) as f:
            question = f.read().strip()
    c = commit(d, brief)
    changed = max([os.path.getmtime(f) for f in files] + ([c["at"]] if c else []))
    p = pane_for(name, blocks)
    report = os.path.exists(os.path.join(d, "REPORT.md"))
    if question:
        state = "blocked"
    elif p:
        state = p.get("state") or "unknown"
    else:
        state = "done" if report else "unknown"
    if not question and p and state in ("blocked", "error"):
        question = p.get("msg") or None
    said = question or (p or {}).get("msg") or ("REPORT.md written" if report else "") or note or ""
    return {
        "lane": name,
        "state": state,
        "pane": p.get("state", "unknown") if p else ("unknown" if note else "none"),
        "pane_label": p.get("label") if p else None,
        "block_id": p.get("block_id") if p else None,
        "report": "yes" if report else "no",
        "question": question,
        "asking": "yes" if asks else "no",
        "question_file": asks[0] if asks else None,
        "question_at": int(os.path.getmtime(os.path.join(d, asks[0]))) if asks else None,
        "commit": f"{c['sha']} {c['subject']}" if c else None,
        "changed": int(changed),
        "age": age(now - changed),
        "msg": said,
    }


def main(argv):
    pane_file = None
    if "--panes" in argv:
        i = argv.index("--panes")
        pane_file = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
    job = argv[0] if argv else os.environ.get("FACEPLATE_JOB") or os.environ.get("MCP_VIEW_JOB")
    if not job:
        sys.exit("job.py: give the job folder: FACEPLATE_JOB=~/jobs/<job>, or add it after job.py in the spec")
    job = os.path.expanduser(job)
    if not os.path.isdir(job):
        sys.exit(f"job.py: no folder {job}")
    blocks, note = panes(pane_file)
    now = time.time()
    names = sorted(n for n in os.listdir(job) if os.path.isfile(os.path.join(job, n, "BRIEF.md")))
    print(json.dumps({
        "job": os.path.basename(os.path.normpath(job)),
        "note": note,
        "lanes": [lane(job, n, blocks, note, now) for n in names],
    }, indent=1))


if __name__ == "__main__":
    main(sys.argv[1:])
