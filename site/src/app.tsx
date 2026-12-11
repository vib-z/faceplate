import { useEffect, useRef, useState } from "preact/hooks";
import { IconArrowDown, IconArrowUpRight, IconBrandGithub, IconBrandLinkedin, IconBrandX } from "@tabler/icons-preact";
import { Kinds, Recipes } from "./gallery";
import { Board } from "./board";
import { decode, wordmark } from "./motion";
import { cellFit, Cmd, ic, Term, type Kind, type Recipe } from "./ui";

const REPO = "https://github.com/vib-z/faceplate";
const INSTALL = "brew install vib-z/tap/faceplate";
const CURL = `curl --proto '=https' --tlsv1.2 -LsSf ${REPO}/releases/latest/download/faceplate-installer.sh | sh`;
const NAV = ["why", "kinds", "recipes", "watch", "agents", "safety", "install"] as const;
const DOCS = [
  ["Repository and README", REPO],
  ["Dashboards: the spec", `${REPO}/blob/main/docs/DASHBOARDS.md`],
  ["For agents", `${REPO}/blob/main/docs/AGENTS.md`],
  ["The gallery", `${REPO}/blob/main/docs/GALLERY.md`],
  ["Recipes", `${REPO}/blob/main/docs/RECIPES.md`],
  ["Security", `${REPO}/blob/main/SECURITY.md`],
] as const;
const MAKER = [
  ["GitHub", "https://github.com/vib-z", IconBrandGithub],
  ["@vib_z on X", "https://x.com/vib_z", IconBrandX],
  ["LinkedIn", "https://www.linkedin.com/in/vaibhav-rana1", IconBrandLinkedin],
] as const;
const MORE = [
  ["stampede", "https://github.com/vib-z/stampede", "Send a task from your phone, and a Claude Code lead does it in Herdr on your Mac with other agents. Nothing is merged, sent or spent until you say yes."],
  ["tremor", "https://github.com/vib-z/tremor", "A calmer layout for the Herdr desktop app, with a live map of every agent, readable Claude Code and Codex chat, and usage per machine."],
  ["herdr-layouts", "https://github.com/vib-z/herdr-layouts", "Seven layouts for the Herdr app, each with its own mod, a recipe and a recorded demo."],
] as const;

const same = (h: string) => h;

/** Both capture files, with every glyph fitted to its cell. `failed` when the kinds did not load. */
function useCaptures() {
  const [got, set] = useState<{ kinds: Kind[] | null; recipes: Recipe[] | null; failed?: boolean; fit: (h: string) => string }>({ kinds: null, recipes: null, fit: same });
  useEffect(() => {
    const json = (url: string) => fetch(url).then((r) => r.json());
    Promise.all([json("kinds.json") as Promise<Kind[]>, (json("recipes.json") as Promise<Recipe[]>).catch(() => [])])
      .then(async ([kinds, recipes]) => {
        const fit = await cellFit([...kinds, ...recipes].map((x) => x.html ?? ""));
        set({ fit, kinds: kinds.map((k) => ({ ...k, html: fit(k.html) })), recipes: recipes.map((r) => (r.html ? { ...r, html: fit(r.html) } : r)) });
      })
      .catch(() => set({ kinds: null, recipes: null, failed: true, fit: same }));
  }, []);
  return got;
}

/** The section on screen: the bar selects it and its pane takes the accent border, as a focused panel does. */
function useOn() {
  const [on, setOn] = useState("");
  useEffect(() => {
    const io = new IntersectionObserver((es) => {
      for (const e of es) if (e.isIntersecting) setOn(e.target.id);
    }, { rootMargin: "-45% 0px -50% 0px" });
    for (const id of ["top", ...NAV, "creator"]) { const el = document.getElementById(id); if (el) io.observe(el); }
    return () => io.disconnect();
  }, []);
  return on;
}

/** The bar across the top, in the words of faceplate's own header line. */
function Bar({ on }: { on: string }) {
  return (
    <nav class="bar mono" aria-label="Sections">
      <a class="bar__name" href="#top"><b aria-hidden="true">◆</b> faceplate</a>
      <div class="bar__wins">
        {NAV.map((id) => <a href={`#${id}`} aria-current={on === id ? "true" : undefined}>{id}</a>)}
      </div>
      <span class="bar__state"><em aria-hidden="true">●</em> live · 92 kinds · 33 recipes</span>
      <a class="bar__out" href={REPO} aria-label="faceplate on GitHub"><IconBrandGithub {...ic} size={16} /><span>GitHub</span></a>
    </nav>
  );
}

/** A pane of the board: a thin rounded border with its title set into the top edge, as faceplate draws a panel. */
function Pane({ id, title, meta, lit, cls = "", children }: { id?: string; title: string; meta?: string; lit?: boolean; cls?: string; children: preact.ComponentChildren }) {
  return (
    <section class={`pane ${cls}`} id={id} data-on={lit || undefined}>
      <span class="pane__t mono" aria-hidden="true">{title}</span>
      {meta && <span class="pane__m mono" aria-hidden="true">{meta}</span>}
      {children}
    </section>
  );
}

function Name() {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => decode(ref.current!, "faceplate"), []);
  return <h1 class="mono" aria-label="faceplate"><span ref={ref} aria-hidden="true">faceplate</span><span class="cursor" aria-hidden="true" /></h1>;
}

function Wordmark() {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => wordmark(ref.current!), []);
  return <canvas ref={ref} class="word" aria-hidden="true" />;
}

export function App() {
  const { kinds, recipes, failed: kindsFailed, fit } = useCaptures();
  const on = useOn();
  const drawn = recipes?.filter((r) => r.html).length ?? 15;
  return (
    <div class="page">
      <Bar on={on} />
      <main>
        <header class="hero" id="top">
          <div class="hero__say">
            <div class="hero__name">
              <Name />
              <p class="lede">The live board <span>you and your agents both work from.</span></p>
              <p class="sub">Running several coding agents at once? Give them one board to share with you. Write it in TOML, feed it from MCP tools, commands and files, and watch it live while your agents read the same board as JSON.</p>
            </div>
            <div class="hero__do">
              <Cmd lines={[INSTALL]} />
              <a class="more" href="#kinds">Browse the 92 panel kinds <IconArrowDown {...ic} /></a>
            </div>
            <dl class="facts">
              <div><dt class="mono">92</dt><dd>panel kinds</dd></div>
              <div><dt class="mono">33</dt><dd>ready recipes</dd></div>
              <div><dt class="mono">1</dt><dd>TOML file per board</dd></div>
              <div><dt class="mono">--json</dt><dd>for agents, once or as a stream</dd></div>
            </dl>
          </div>
          <div class="pane pane--board" data-on>
            <Board fit={fit} />
          </div>
        </header>

        <Pane id="why" title="why" meta="where this goes" lit={on === "why"}>
          <h2>One board, for you and your agents. <span>The same data, two readers.</span></h2>
          <p class="lead2">The goal is agents that run a company by themselves: always on, on any machine and any OS, acting on live feedback from the real world. For that, people and agents need the same live picture, one they can both check and rely on before they act.</p>
          <p class="lead2">faceplate is step one. You write one board in TOML. faceplate draws it for you in the terminal, and your agents read the same panel data as JSON, once or as a stream of changes. An agent can write a board, read it back and act on what it shows, within the limits you set.</p>
        </Pane>

        <Pane id="kinds" title="kinds" meta="92 · simulated data" lit={on === "kinds"}>
          <h2>92 panel kinds. <span>Every capture below is real output.</span></h2>
          <p class="lead2">One board per kind, drawn by the binary at 60 columns and captured with its colours. They are your terminal's own 16 colours, so they follow this page's light or dark theme. All data is simulated.</p>
          {kindsFailed
            ? <p class="empty">The captures did not load. Run <code>docs/site/build.sh</code>, then serve this folder.</p>
            : <Kinds kinds={kinds} />}
        </Pane>

        <Pane id="recipes" title="recipes" meta={`33 · ${drawn} drawn here`} lit={on === "recipes"}>
          <h2>33 recipes. <span>Whole boards to copy, one TOML file each.</span></h2>
          <p class="lead2">{drawn} of them run on the gallery's simulated feeds, so they are drawn here at 120 columns. Pick one, then click it to see it larger.</p>
          <Recipes recipes={recipes} />
        </Pane>

        <Pane id="watch" title="watch" meta="recorded" lit={on === "watch"} cls="duo">
          <div class="duo__say">
            <h2>Watch it run. <span>The gallery board, recorded in a terminal.</span></h2>
            <p>Type one command. The panels draw in cell by cell, then the numbers and charts update as their sources refresh.</p>
            <Cmd lines={["faceplate dash gallery"]} />
          </div>
          <Term title="faceplate dash gallery">
            <img src="media/hero.gif" width="1200" height="760" loading="lazy" alt="The gallery board opening in a terminal: panels draw in, then numbers and charts update live" />
          </Term>
        </Pane>

        <Pane id="agents" title="agents" meta="--json" lit={on === "agents"} cls="duo duo--flip">
          <Term title="a market recipe · --json --follow | jq">
            <img src="media/json.png" width="1200" height="760" loading="lazy" alt="A market board on the left. On the right, its --json --follow stream through jq: each change event carries a panels array of the panels that changed, printed one title and summary per line" />
          </Term>
          <div class="duo__say">
            <h2>Agents read the same board. <span>As JSON, once or as a stream of changes.</span></h2>
            <p>Each panel comes with a one-line summary, the same line it draws when it folds. An agent sees what you see without scraping the screen.</p>
            <Cmd lines={["faceplate --json dash gallery", "faceplate --json --follow dash board.toml | jq -c \\", "  'select(.event == \"change\") | .panels[] | {title, summary}'"]} />
            <p class="small">The first line works straight after install: the gallery ships in the binary and is read once. <code>--follow</code> streams a board file you write, one event per change, each with a <code>panels</code> array. In the picture: a market recipe on the left, and its stream on the right.</p>
          </div>
        </Pane>

        <Pane id="safety" title="safety" meta="y/N" lit={on === "safety"}>
          <h2>Each kind of source has its own gate.</h2>
          <dl class="rules">
            <div><dt>Commands ask once.</dt><dd>An <code>exec</code> source shows the exact program, arguments and folder and waits for your y/N, and asks again if the command changes. Writer names like <code>rm</code> are refused, but that is a name check, not a sandbox.</dd></div>
            <div><dt>Connectors ask once per tool.</dt><dd>You confirm each connector and tool the first time.</dd></div>
            <div><dt>MCP tools must be read-only.</dt><dd>A direct MCP source calls a tool only if the server marks it <code>readOnlyHint</code>, and declines any other without asking.</dd></div>
            <div><dt>Secret files are refused by name.</dt><dd>A file whose name looks like a secret, such as <code>.env</code> or <code>token</code>, is not read. That is a filename check, not a scan.</dd></div>
            <div><dt>Server panels draw, never run.</dt><dd>An <code>a2ui</code> panel draws the UI a server's data describes, inside its own box. Its buttons run only the actions your board defines, and those still ask y/N.</dd></div>
            <div><dt>Actions need you.</dt><dd>They run only when you pick one with its key, a click or the command palette, and then answer y/N. Never during a refresh, and never in <code>--print</code> or <code>--json</code>.</dd></div>
          </dl>
        </Pane>

        <div class="pair" id="install">
          <Pane title="install" meta="macOS · Linux" lit={on === "install"}>
            <h2>Install it. <span>One command, then open the gallery.</span></h2>
            <Cmd lines={[INSTALL]} />
            <p class="lead2">On Linux without Homebrew, the shell installer:</p>
            <Cmd lines={[CURL]} />
            <Cmd lines={["faceplate dash gallery"]} />
            <dl class="next">
              <div><dt class="mono">faceplate dash NAME</dt><dd>Open your own board. It reads <span class="mono">~/.config/faceplate/dashboards/NAME.toml</span>.</dd></div>
              <div><dt class="mono">faceplate dash check NAME</dt><dd>Check a board's TOML and list every problem at once.</dd></div>
              <div><dt class="mono">faceplate --print dash NAME</dt><dd>Draw a board once, as plain text.</dd></div>
              <div><dt class="mono">faceplate --json dash NAME</dt><dd>Read a board as JSON, for an agent or a script.</dd></div>
            </dl>
          </Pane>
          <Pane title="docs" meta="github.com/vib-z/faceplate">
            <h2>Read more.</h2>
            <ul class="docs">
              {DOCS.map(([label, href]) => <li><a href={href}><span>{label}</span><IconArrowUpRight {...ic} /></a></li>)}
            </ul>
          </Pane>
        </div>

        <Pane id="creator" title="creator" meta="github.com/vib-z" lit={on === "creator"} cls="duo duo--top">
          <div class="duo__say">
            <h2>Made by Vaibhav Rana.</h2>
            <p>I'm working toward agents that run an always-on company by themselves, on any machine, acting on live feedback from the real world. Each project below is one piece of that.</p>
            <ul class="links mono">
              {MAKER.map(([label, href, Icon]) => <li><a href={href}><Icon {...ic} />{label}</a></li>)}
            </ul>
          </div>
          <div>
            <h3 class="mono more-h">More from the creator</h3>
            <ul class="docs docs--more">
              {MORE.map(([name, href, say]) => <li><a href={href}><span><b class="mono">{name}</b> {say}</span><IconArrowUpRight {...ic} /></a></li>)}
            </ul>
          </div>
        </Pane>
      </main>

      <footer class="foot">
        <div class="foot__row">
          <div>
            <p class="foot__name mono"><b aria-hidden="true">◆</b> faceplate</p>
            <p>The live board you and your agents both work from.</p>
          </div>
          <div class="foot__small">
            <p>MIT License. Copyright (c) 2026 vib-z.</p>
            <p>Motion generators ported from cell-motion (MIT, vib-z). A2UI rendering from the vendored <a href="https://github.com/Liangdi/a2ui">a2ui-tui</a> (MIT, Liangdi). Colour tokens from rex-tui-kit (MIT). Icons from <a href="https://tabler.io/icons">Tabler Icons</a> (MIT). Recordings and captures on simulated data only.</p>
          </div>
        </div>
        <Wordmark />
      </footer>
    </div>
  );
}
