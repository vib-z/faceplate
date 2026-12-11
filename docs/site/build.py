"""Regenerate docs/site/kinds.json and recipes.json from the faceplate binary.

Every capture is real faceplate output: a one-panel board per kind (cut from
gallery/gallery.toml) and each recipe that runs on gallery/sim.py, drawn in a
tmux pane under reduced motion and captured with its colours (capture-pane -e),
then turned into HTML spans that use the page's 16 ANSI colours. It runs in a
throwaway HOME on the gallery's frozen data, never the owner's boards.
Run through build.sh.
"""
import html, json, os, re, shutil, subprocess, sys, tempfile, time, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "docs", "site")
SOCK = "faceplate-site"
KIND_W, RECIPE_W, RECIPE_H = 60, 120, 38

# Groups and one plain line per kind. Every gallery kind must be here.
KINDS = {
 "Numbers and cards": {
  "kpi": "One number, large, with its unit and change.",
  "stat_card": "A number against a period before, with a badge saying whether that is good.",
  "scorecard": "A number against its target, with a sparkline of the way there.",
  "gauge": "How full something is against a limit, with bands or a dial.",
  "bullet": "Progress against plan, with the bands that say how it is going.",
  "meter": "A short value on a bar between its bounds.",
  "level": "A live level that rises and falls, with its peak held.",
  "odometer": "A counter whose digits roll to the new value.",
  "countdown": "Time left until each deadline.",
  "clock": "The time here and in other places.",
  "quota": "How much of each limit is spent.",
  "token_meter": "Context windows filled by input, output, reasoning and cache.",
  "radial": "Rings that fill to a share of each goal.",
  "progress": "Steps of a job with a bar each.",
  "alert": "The one thing that is wrong, loud.",
  "text": "A note in Markdown, with clickable links, tables, and .md names that open in a reader.",
  "badges": "Counts as labelled badges, such as pull requests by state.",
  "toggle": "Switches that are on or off, such as feature flags.",
  "transfer": "Bytes moving, with rate and time left.",
 },
 "Charts": {
  "bar": "Named values as horizontal bars.",
  "column_chart": "Values over time as columns, stacked or side by side.",
  "diverging_bar": "Gains and losses either side of zero.",
  "line": "One or more series over time.",
  "area": "Series over time as filled areas.",
  "share_area": "Each series' share of the whole over time.",
  "sparkline": "A trend in one line of text.",
  "combo": "Columns and a line on two axes.",
  "histogram": "How values spread across buckets.",
  "stacked": "Parts of each total, stacked.",
  "grouped": "Parts of each total, side by side.",
  "pie": "Shares of a whole.",
  "waffle": "Shares as a grid of a hundred cells.",
  "heatmap": "A value on two axes, such as hour by weekday.",
  "calendar": "Daily counts on a calendar, GitHub style.",
  "scatter": "Points on two measures, sized by a third.",
  "funnel": "How many reach each step.",
  "treemap": "Parts of a total as nested boxes.",
  "icicle": "A hierarchy as bands, the whole at the top.",
  "sankey": "How quantities flow from one stage to the next.",
  "waterfall": "How a total moves step by step.",
  "multiples": "The same small chart for each host or series.",
  "radar": "Scores on several axes as a shape.",
  "bump": "Rank over time for each item.",
  "boxplot": "Spread of each group: quartiles, whiskers and outliers.",
  "range_bar": "Where a value sits in its range, such as a 52-week low and high.",
  "uptime": "Days up and down per service.",
  "map": "Values by region on a world map.",
  "image": "A picture, drawn with the terminal's image support or blocks.",
 },
 "Tables and lists": {
  "table": "Rows and columns, sortable and filterable.",
  "list": "Rows with a state each.",
  "log": "Log lines that follow the newest.",
  "typewriter": "Text that types in as it arrives.",
  "feed": "Who did what, newest first.",
  "kanban": "Items in columns by status.",
  "queue": "Backlogs and how fast they drain.",
  "agenda": "What is on today and next.",
  "timeline": "Events on swimlanes over the day.",
  "notifications": "An inbox with unread counts.",
  "changelog": "Releases and incidents in order.",
  "tree": "A hierarchy with sizes, folding.",
  "inspect": "A JSON document to browse.",
  "diff": "The change itself, line by line.",
  "diffstat": "Files changed, with lines added and removed.",
 },
 "Market": {
  "candles": "Open, high, low and close bars.",
  "tape": "Tickers moving across, with change.",
  "orderbook": "Bids and asks with their sizes.",
  "depth": "Cumulative depth on both sides of the mid.",
  "trades": "Prints as they happen, with buy share and VWAP.",
 },
 "Agents and work": {
  "agents": "Each agent's state, message and age.",
  "status": "A compact state per agent or service.",
  "heartbeat": "When each agent last did something.",
  "approvals": "Asks waiting for your yes, with risk.",
  "needs": "Questions waiting on you, word for word.",
  "tasks": "A checklist that fills as work is done.",
  "thread": "A conversation between owner and agents.",
  "calls": "Tool calls an agent ran, with their state.",
  "reasoning": "An agent's thinking, step by step.",
  "listening": "A voice note being recorded.",
  "checks": "Health checks with latency.",
  "jobprogress": "One build moving through its steps.",
  "steps": "The steps of a run, done or not.",
  "stepper": "An order or flow moving through stages.",
  "flow": "A run as a graph, with the failed node marked.",
 },
 "Motion": {
  "globe": "Traffic by region on a turning globe.",
  "routes": "Requests between regions, as moving routes.",
  "beam": "Connectors feeding an agent, with their rates.",
  "orbit": "The fleet as satellites circling by state.",
  "marquee": "Headlines scrolling past.",
  "carousel": "Highlights, one at a time.",
 },
 "Layout and navigation": {
  "metric_tabs": "Cards that choose what another chart shows.",
  "tab_group": "Several panels in one box, as tabs.",
  "a2ui": "A server's own panel: the UI its tool result describes, its buttons running only the board's actions.",
 },
}

SIM_RECIPES = ["ops", "agent-fleet", "trading-desk", "market-board", "incident", "launch",
               "logs", "release", "review-queue", "revenue", "status-page", "activity",
               "agent-run", "dashboard-01", "product-analytics"]


def sh(*a, **k):
    return subprocess.run(a, capture_output=True, text=True, **k)


def blocks(text):
    parts = re.split(r"(?m)^(?=\[\[(?:panel|source)\]\])", text)
    src, pan = {}, []
    for b in parts[1:]:
        d = tomllib.loads(b.split("\n", 1)[1])
        b = b.rstrip() + "\n"
        if b.startswith("[[source]]"):
            src[d["id"]] = b
        else:
            pan.append((d, b))
    return src, pan


def kind_board(kind, src, pan):
    """The gallery's first panel of KIND, the panels it names and their sources."""
    first = next((d, b) for d, b in pan if d["kind"] == kind)
    ids = {d.get("id"): (d, b) for d, b in pan if d.get("id")}
    chosen, seen = [], set()

    def add(d, b):
        if id(b) in seen:
            return
        seen.add(id(b))
        for v in d.values():
            for s in v if isinstance(v, list) else [v]:
                if isinstance(s, str) and s in ids and s != d.get("id"):
                    add(*ids[s])
        chosen.append((d, b))

    add(*first)
    # a panel named by the first one (a tab's panels, a driven chart) comes first
    sources = []
    for d, _ in chosen:
        s = d.get("source")
        if s and s not in sources:
            sources.append(s)
    title = re.sub(r"^[a-z_]+ · ", "", first[0]["title"])
    body = "\n".join(src[s] for s in sources) + "\n" + "\n".join(
        re.sub(r'(?m)^title = "[a-z_]+ · ', 'title = "', b) for _, b in chosen)
    return title, f'title = "{title}"\nstale_after = "3650d"\n\n' + body.strip() + "\n"


class Pane:
    def __init__(self, env):
        self.env = env

    def run(self, cwd, board, w, h, confirm=False):
        envs = " ".join(f"{k}={v}" for k, v in self.env.items())
        cmd = f"env {envs} faceplate --inline dash {board}; sleep 600"
        sh("tmux", "-L", SOCK, "kill-session", "-t", "cap")
        sh("tmux", "-L", SOCK, "new-session", "-d", "-s", "cap", "-x", str(w), "-y", str(h), "-c", cwd, cmd)
        try:
            if confirm:
                self.settle()
                # the read-only check: scroll it to the end, then say yes
                for _ in range(20):
                    if "only read" not in self.grab(False):
                        break
                    sh("tmux", "-L", SOCK, "send-keys", "-t", "cap", "Space", "Space", "Space", "y")
                    time.sleep(0.6)
            out = self.settle()
        finally:
            sh("tmux", "-L", SOCK, "kill-session", "-t", "cap")
        return out

    def grab(self, esc=True):
        return sh("tmux", "-L", SOCK, "capture-pane", "-p", "-t", "cap", *(["-e"] if esc else [])).stdout

    def settle(self):
        last, same = None, 0
        for _ in range(40):
            time.sleep(0.4)
            now = self.grab(False)
            same = same + 1 if now == last and now.strip() else 0
            last = now
            if same >= 3:
                break
        return self.grab()


# ---- ANSI to HTML -----------------------------------------------------------

def rgb256(n):
    if n < 232:
        n -= 16
        f = lambda v: 0 if v == 0 else 55 + v * 40
        return "#%02x%02x%02x" % (f(n // 36), f(n // 6 % 6), f(n % 6))
    v = 8 + (n - 232) * 10
    return "#%02x%02x%02x" % (v, v, v)


def colour(params, i):
    """(colour, next index) for 38/48 extended forms."""
    if params[i + 1] == 5:
        n = params[i + 2]
        return (n if n < 16 else rgb256(n)), i + 3
    r, g, b = params[i + 2:i + 5]
    return "#%02x%02x%02x" % (r, g, b), i + 5


def to_html(text):
    st = {"fg": None, "bg": None, "b": 0, "d": 0, "i": 0, "u": 0, "r": 0, "s": 0}
    out, cur, buf = [], None, []

    def style():
        fg, bg = st["fg"], st["bg"]
        if st["r"]:
            fg, bg = (bg if bg is not None else "bg"), (fg if fg is not None else "fg")
        cls, css = [], []
        for pre, c in (("f", fg), ("b", bg)):
            if c is None:
                continue
            if isinstance(c, int):
                cls.append(f"{pre}{c}")
            elif c in ("fg", "bg"):
                cls.append(f"{pre}{c}")
            else:
                css.append(("color:" if pre == "f" else "background:") + c)
        for k, c in (("b", "B"), ("d", "D"), ("i", "I"), ("u", "U"), ("s", "S")):
            if st[k]:
                cls.append(c)
        return " ".join(cls), ";".join(css)

    def flush():
        if buf:
            t = html.escape("".join(buf), quote=False)
            c, s = cur
            if c or s:
                t = '<span%s%s>%s</span>' % (f' class="{c}"' if c else "", f' style="{s}"' if s else "", t)
            out.append(t)
            buf.clear()

    for tok in re.split(r"(\x1b\[[0-9;]*m)", text):
        if not tok.startswith("\x1b["):
            for ch in tok:
                if ch == "\n":
                    flush()
                    out.append("\n")
                    cur = None
                    continue
                plain = ch == " " and st["bg"] is None and not (st["r"] or st["u"] or st["s"])
                s = (cur or ("", "")) if plain else style()
                if s != cur:
                    flush()
                    cur = s
                buf.append(ch)
            continue
        p = [int(x) if x else 0 for x in tok[2:-1].split(";")] or [0]
        i = 0
        while i < len(p):
            n = p[i]
            if n == 0:
                st.update(fg=None, bg=None, b=0, d=0, i=0, u=0, r=0, s=0)
            elif n in (1, 2, 3, 4, 7, 9):
                st[{1: "b", 2: "d", 3: "i", 4: "u", 7: "r", 9: "s"}[n]] = 1
            elif n == 22:
                st["b"] = st["d"] = 0
            elif n in (23, 24, 27, 29):
                st[{23: "i", 24: "u", 27: "r", 29: "s"}[n]] = 0
            elif 30 <= n <= 37:
                st["fg"] = n - 30
            elif 90 <= n <= 97:
                st["fg"] = n - 82
            elif 40 <= n <= 47:
                st["bg"] = n - 40
            elif 100 <= n <= 107:
                st["bg"] = n - 92
            elif n == 39:
                st["fg"] = None
            elif n == 49:
                st["bg"] = None
            elif n in (38, 48):
                c, i = colour(p, i)
                st["fg" if n == 38 else "bg"] = c
                continue
            i += 1
    flush()
    return "".join(out)


def trim(raw, chrome):
    """Lines of a capture without the board's title row, footer and blank tail."""
    lines = raw.rstrip("\n").split("\n")
    if chrome:
        lines = lines[1:]
        while lines and not re.sub(r"\x1b\[[0-9;]*m", "", lines[-1]).strip():
            lines.pop()
        if lines and "q quit" in lines[-1]:
            lines.pop()
    while lines and not re.sub(r"\x1b\[[0-9;]*m", "", lines[-1]).strip():
        lines.pop()
    return "\n".join(l.rstrip() for l in to_html("\n".join(lines)).split("\n")), len(lines)


def main():
    if not shutil.which("faceplate") or not shutil.which("tmux"):
        sys.exit("build.py: needs faceplate and tmux on PATH")
    tmp = tempfile.mkdtemp(prefix="faceplate-site-")
    home = os.path.join(tmp, "home")
    os.makedirs(home)
    shutil.copytree(os.path.join(ROOT, "gallery"), os.path.join(tmp, "gallery"))
    shutil.copytree(os.path.join(ROOT, "recipes"), os.path.join(tmp, "recipes"))
    env = {"HOME": home, "FACEPLATE_REDUCED_MOTION": "1", "TERM": "xterm-256color",
           "PATH": os.environ["PATH"].replace(" ", "\\ ")}
    run_env = {**os.environ, "HOME": home, "FACEPLATE_REDUCED_MOTION": "1"}
    run_env.pop("REX_BLOCK", None)
    pane = Pane(env)
    gal = os.path.join(tmp, "gallery")
    src, pan = blocks(open(os.path.join(gal, "gallery.toml")).read())

    gallery_kinds = {d["kind"] for d, _ in pan}
    listed = {k for g in KINDS.values() for k in g}
    if gallery_kinds != listed:
        sys.exit(f"build.py: kinds differ: missing {sorted(gallery_kinds - listed)}, extra {sorted(listed - gallery_kinds)}")

    only = set(sys.argv[1:])
    kinds = []
    for group, ks in KINDS.items():
        for kind, line in ks.items():
            if only and kind not in only:
                continue
            title, toml = kind_board(kind, src, pan)
            path = os.path.join(gal, f"k-{kind}.toml")
            open(path, "w").write(toml)
            check = sh("faceplate", "dash", "check", path, cwd=gal, env=run_env)
            ok = check.returncode == 0 and "spec ok" in check.stdout
            printed = sh("faceplate", "--print", "--width", str(KIND_W), "dash", path, cwd=gal, env=run_env).stdout
            h = min(max(len(printed.rstrip("\n").split("\n")), 6), 40)
            art, rows = trim(pane.run(gal, path, KIND_W, h), True)
            kinds.append({"kind": kind, "group": group, "line": line, "title": title,
                          "toml": toml, "check": ok, "rows": rows, "html": art})
            print(f"{'ok ' if ok else 'BAD'} {kind:15} {rows:3} rows", flush=True)

    recipes = []
    if not only:
        for f in sorted(os.listdir(os.path.join(tmp, "recipes"))):
            if not f.endswith(".toml"):
                continue
            name = f[:-5]
            text = open(os.path.join(tmp, "recipes", f)).read()
            comment = " ".join(l[1:].strip() for l in text.split("\n") if l.startswith("#"))
            what = re.split(r"(?<=\.)\s", comment, maxsplit=1)[0]
            title = tomllib.loads(text).get("title", name)
            conns = sorted(set(re.findall(r'(?m)^connector = "([^"]+)"', text)))
            r = {"file": f"recipes/{f}", "name": name, "title": title, "what": what,
                 "panels": len(re.findall(r"(?m)^\[\[panel\]\]", text))}
            if name in SIM_RECIPES:
                art, rows = trim(pane.run(os.path.join(tmp, "recipes"), f, RECIPE_W, RECIPE_H, confirm=True), False)
                r.update(html=art, rows=rows)
            else:
                needs = conns or (["TradingView Desktop"] if "tradingview" in text else
                                  ["gh, signed in"] if '"gh"' in text else
                                  ["a git repository"] if "gitlog" in text else ["this machine's stats"])
                r["needs"] = needs
            recipes.append(r)
            print(f"recipe {name:18} {'drawn' if 'html' in r else 'needs ' + ', '.join(r['needs'])}", flush=True)

    if only:
        kj = os.path.join(OUT, "kinds.json")
        old = {k["kind"]: k for k in json.load(open(kj))} if os.path.exists(kj) else {}
        for k in kinds:
            old[k["kind"]] = k
        order = [k for g in KINDS.values() for k in g]
        kinds = [old[k] for k in order if k in old]
    json.dump(kinds, open(os.path.join(OUT, "kinds.json"), "w"), ensure_ascii=False, separators=(",", ":"))
    if recipes:
        json.dump(recipes, open(os.path.join(OUT, "recipes.json"), "w"), ensure_ascii=False, separators=(",", ":"))
    sh("tmux", "-L", SOCK, "kill-server")
    shutil.rmtree(tmp, ignore_errors=True)
    bad = [k["kind"] for k in kinds if not k["check"]]
    print(f"{len(kinds)} kinds, {sum('html' in r for r in recipes)} recipes drawn; check failed: {bad or 'none'}")


if __name__ == "__main__":
    main()
