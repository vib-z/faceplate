#!/usr/bin/env python3
"""This machine's CPU, memory, disks, network and top processes as JSON, for
recipes/system.toml. macOS and Linux, Python 3 standard library only.

    python3 sysmon.py           one sample
    python3 sysmon.py --check   the test

It reads only. To draw history and rates it keeps the last 60 samples in a
file in the temp folder (ponytail: one file per user, fine for one
dashboard; two dashboards sampling at once just share it).
"""

import json
import os
import platform
import shutil
import socket
import subprocess
import sys
import tempfile
import time

STATE = os.path.join(tempfile.gettempdir(), f"faceplate-sysmon-{os.getuid()}.json")
KEEP = 60


def run(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True, timeout=5).stdout


def memory():
    if sys.platform == "darwin":
        total = int(run("sysctl", "-n", "hw.memsize"))
        page, pages = 16384, {}
        for line in run("vm_stat").splitlines():
            if "page size of" in line:
                page = int(line.split("page size of")[1].split()[0])
            elif ":" in line:
                k, v = line.split(":", 1)
                pages[k.strip()] = int(v.strip().rstrip(".") or 0)
        used = (pages.get("Pages active", 0) + pages.get("Pages wired down", 0)
                + pages.get("Pages occupied by compressor", 0)) * page
    else:
        info = {}
        for line in open("/proc/meminfo"):
            k, v = line.split(":", 1)
            info[k] = int(v.split()[0]) * 1024
        total, used = info["MemTotal"], info["MemTotal"] - info.get("MemAvailable", info.get("MemFree", 0))
    return {"total_gb": round(total / 2**30, 1), "used_gb": round(used / 2**30, 1),
            "percent": round(100 * used / total, 1)}


def disks():
    mounts = ["/System/Volumes/Data"] if sys.platform == "darwin" else ["/"]
    if os.path.isdir(os.path.expanduser("~")) and os.path.expanduser("~") not in mounts:
        mounts.append(os.path.expanduser("~"))
    out, seen = [], set()
    for m in mounts:
        if not os.path.exists(m):
            continue
        u = shutil.disk_usage(m)
        if (u.total, u.used) in seen:
            continue
        seen.add((u.total, u.used))
        out.append({"mount": m, "total_gb": round(u.total / 2**30, 1), "used_gb": round(u.used / 2**30, 1),
                    "free_gb": round(u.free / 2**30, 1), "percent": round(100 * u.used / u.total, 1)})
    return out


def net_totals():
    """Bytes received and sent per interface since boot (loopback skipped)."""
    tot = {}
    if sys.platform == "darwin":
        for line in run("netstat", "-ib").splitlines()[1:]:
            f = line.split()
            if len(f) >= 10 and f[2].startswith("<Link#") and not f[0].startswith("lo"):
                rx, tx = int(f[-5]), int(f[-2])
                if rx or tx:
                    tot[f[0]] = (rx, tx)
    else:
        for line in open("/proc/net/dev").readlines()[2:]:
            name, rest = line.split(":", 1)
            f = rest.split()
            if not name.strip().startswith("lo") and (int(f[0]) or int(f[8])):
                tot[name.strip()] = (int(f[0]), int(f[8]))
    return tot


def cpu_percent(cores):
    if sys.platform == "darwin":
        return min(100.0, sum(float(x) for x in run("ps", "-A", "-o", "%cpu=").split()) / cores)
    f = [int(x) for x in open("/proc/stat").readline().split()[1:]]
    return {"idle": f[3] + f[4], "total": sum(f)}  # turned into a percent against the last sample


def processes(n=12):
    rows = []
    for line in run("ps", "-Ao", "pid=,pcpu=,pmem=,rss=,comm=").splitlines():
        f = line.split(None, 4)
        if len(f) == 5:
            rows.append({"pid": int(f[0]), "cpu": float(f[1]), "mem": float(f[2]),
                         "rss_mb": round(int(f[3]) / 1024, 1), "name": os.path.basename(f[4])[:40]})
    return sorted(rows, key=lambda r: -r["cpu"])[:n]


def sample():
    now = time.time()
    cores = os.cpu_count() or 1
    try:
        state = json.load(open(STATE))
    except (OSError, ValueError):
        state = {"history": [], "last": None}
    last = state.get("last") or {}
    cpu = cpu_percent(cores)
    if isinstance(cpu, dict):  # Linux: percent busy since the last sample
        prev = last.get("cpu_raw") or cpu
        dt, di = cpu["total"] - prev["total"], cpu["idle"] - prev["idle"]
        cpu_raw, cpu = cpu, round(100 * (1 - di / dt), 1) if dt else 0.0
    else:
        cpu_raw = None
    nets, ifaces = net_totals(), []
    dt = now - last.get("t", now)
    for name, (rx, tx) in nets.items():
        prx, ptx = (last.get("net", {}).get(name) or (rx, tx))
        ifaces.append({"iface": name,
                       "rx_kbps": round((rx - prx) / dt / 1024, 1) if dt > 0 else 0.0,
                       "tx_kbps": round((tx - ptx) / dt / 1024, 1) if dt > 0 else 0.0,
                       "rx_total_gb": round(rx / 2**30, 2), "tx_total_gb": round(tx / 2**30, 2)})
    ifaces.sort(key=lambda r: -(r["rx_total_gb"] + r["tx_total_gb"]))
    ifaces = [i for i in ifaces if i["rx_total_gb"] + i["tx_total_gb"] >= 0.01][:4]
    mem = memory()
    load = os.getloadavg()
    point = {"e": round(now, 1), "t": time.strftime("%H:%M:%S", time.localtime(now)), "cpu": round(cpu, 1), "mem": mem["percent"],
             "rx_kbps": round(sum(i["rx_kbps"] for i in ifaces), 1),
             "tx_kbps": round(sum(i["tx_kbps"] for i in ifaces), 1), "load1": round(load[0], 2)}
    # Only this run's last two minutes: a sample from before a pause would
    # stretch the chart across the gap.
    recent = [p for p in state.get("history") or [] if now - p.get("e", 0) <= 2 * KEEP]
    history = recent[-(KEEP - 1):] + [point]
    try:
        tmp = STATE + ".tmp"
        with open(tmp, "w") as f:
            json.dump({"history": history, "last": {"t": now, "net": nets, "cpu_raw": cpu_raw}}, f)
        os.replace(tmp, STATE)
    except OSError:
        pass
    boot = None
    if sys.platform == "darwin":
        raw = run("sysctl", "-n", "kern.boottime")
        boot = int(raw.split("sec =")[1].split(",")[0]) if "sec =" in raw else None
    else:
        boot = now - float(open("/proc/uptime").read().split()[0])
    return {
        "host": (run("scutil", "--get", "LocalHostName").strip() if sys.platform == "darwin" else "")
        or socket.gethostname().split(".")[0],
        "os": f"{platform.system()} {platform.release()}",
        "uptime_h": round((now - boot) / 3600, 1) if boot else None,
        "cpu": {"percent": round(cpu, 1), "cores": cores, "load1": round(load[0], 2),
                "load5": round(load[1], 2), "load15": round(load[2], 2)},
        "memory": mem,
        "disks": disks(),
        "net": ifaces,
        "procs": processes(),
        "history": history,
    }


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        a = sample()
        b = sample()
        assert 0 <= b["cpu"]["percent"] <= 100 and 0 < b["memory"]["percent"] < 100, b
        assert b["disks"] and b["procs"] and len(b["history"]) >= 2, b
        assert all(i["rx_kbps"] >= 0 for i in b["net"])
        print(f"ok: {b['host']}, {len(b['history'])} samples, cpu {b['cpu']['percent']}%")
    else:
        print(json.dumps(sample(), indent=1))
