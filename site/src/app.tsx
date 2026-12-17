import { useEffect, useRef, useState } from "preact/hooks";
import {
  IconArrowDown, IconArrowUpRight, IconBrandGithub, IconBrandLinkedin, IconBrandX, IconFileOff, IconHandClick, IconLock, IconPlug,
  IconAppWindow, IconBrandProducthunt, IconPlayerPlay, IconStarFilled, IconTerminal2,
} from "@tabler/icons-preact";
import { Kinds, Recipes } from "./gallery";
import { Board } from "./board";
import { productHuntLaunch } from "./launch";
import { decode, wordmark } from "./motion";
import { cellFit, Cmd, ic, Term, type Kind, type Recipe } from "./ui";

const LAUNCH = productHuntLaunch();
const REPO = "https://github.com/vib-z/faceplate";
const INBOX_GUIDE = `${REPO}/blob/main/docs/AGENTS-BOARD.md#inbox-from-source`;
const INBOX = "./target/debug/faceplate agents --demo --inbox";
const INSTALL = "brew install vib-z/tap/faceplate";
const DEMO = "faceplate agents --demo";
const CURL = `curl --proto '=https' --tlsv1.2 -LsSf ${REPO}/releases/latest/download/faceplate-installer.sh | sh`;
const NAV = ["kinds", "recipes", "install", "docs"] as const;
/** Every pane the page lights as it crosses the middle of the screen. Only NAV has a tab in the bar. */
const PANES = ["top", "why", "kinds", "recipes", "watch", "agents", "safety", "install", "docs", "creator"];
/** GitHub's own mark, used to link to the repository under GitHub's logo guidelines. */
const GH = "M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.58.11.79-.25.79-.56v-2.23c-3.2.7-3.88-1.36-3.88-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.71.08-.71 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.69 0-1.26.45-2.28 1.18-3.08-.12-.29-.51-1.46.11-3.04 0 0 .97-.31 3.16 1.18a11 11 0 0 1 5.75 0c2.2-1.49 3.16-1.18 3.16-1.18.62 1.58.23 2.75.11 3.04.73.8 1.18 1.82 1.18 3.08 0 4.42-2.69 5.39-5.25 5.68.41.36.78 1.06.78 2.15v3.19c0 .31.21.68.79.56A11.5 11.5 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z";
const DOCS = [
  ["Repository and README", REPO],
  ["Inbox and redaction guide", INBOX_GUIDE],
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

const RULES = [
  [IconTerminal2, "Commands ask once.", <>An <code>exec</code> source shows the exact program, arguments and folder and waits for your y/N, and asks again if the command changes. Writer names like <code>rm</code> are refused, but that is a name check, not a sandbox.</>],
  [IconPlug, "Local MCP servers ask separately.", <>Before a board starts a local MCP source, confirm the program path, arguments and folder separately from <code>exec</code>. Changes to those details require a new confirmation. Replacing the binary at the same path does not.</>],
  [IconLock, "HTTP MCP sources can connect without asking.", <>For local and HTTP sources, a board calls only tools marked <code>readOnlyHint: true</code>. The server supplies this hint and can be wrong.</>],
  [IconPlug, "Connector refreshes can cost money.", <>You confirm each claude.ai connector and tool pair once. Every refresh runs the local <code>claude -p</code> client and uses a Claude call.</>],
  [IconTerminal2, "Local sessions can contain private data.", <><code>faceplate agents</code> reads session files without asking. A custom board needs confirmation for its spec path. The demo skips session files and Rex queries.</>],
  [IconFileOff, "Secret files are refused by name.", <>A file whose name looks like a secret, such as <code>.env</code> or <code>token</code>, is not read. That is a filename check, not a scan.</>],
  [IconAppWindow, "Server panels draw, never run.", <>An <code>a2ui</code> panel draws the UI a server's data describes, inside its own box. Its buttons run only the actions your board defines, and those still ask y/N.</>],
  [IconHandClick, "Actions need you.", <>They run only when you pick one with its key, a click or the command palette, and then answer y/N. Never during a refresh, and never in <code>--print</code> or <code>--json</code>.</>],
] as const;

/** Both capture files, with every glyph fitted to its cell. `failed` when the kinds did not load. */
function useCaptures() {
  const [got, set] = useState<{ kinds: Kind[] | null; recipes: Recipe[] | null; failed?: boolean }>({ kinds: null, recipes: null });
  useEffect(() => {
    const json = (url: string) => fetch(url).then((r) => r.json());
    Promise.all([json("kinds.json") as Promise<Kind[]>, (json("recipes.json") as Promise<Recipe[]>).catch(() => [])])
      .then(async ([kinds, recipes]) => {
        const fit = await cellFit([...kinds, ...recipes].map((x) => x.html ?? ""));
        set({ kinds: kinds.map((k) => ({ ...k, html: fit(k.html) })), recipes: recipes.map((r) => (r.html ? { ...r, html: fit(r.html) } : r)) });
      })
      .catch(() => set({ kinds: null, recipes: null, failed: true }));
  }, []);
  return got;
}

/** The section on screen: the bar selects it and its pane takes the accent border, as a focused panel does. */
function useOn() {
  const [on, setOn] = useState("");
  useEffect(() => {
    // The trigger is a 1px line across the middle of the screen, in pixels: a percentage rootMargin resolves against
    // the root's width, not its height. A pane is current while it covers the line; in a gap between panes none is.
    let io: IntersectionObserver | undefined;
    const lit = new Set<string>();
    const build = () => {
      io?.disconnect(); lit.clear();
      const mid = Math.floor(innerHeight / 2);
      io = new IntersectionObserver((es) => {
        for (const e of es) e.isIntersecting ? lit.add(e.target.id) : lit.delete(e.target.id);
        setOn(PANES.find((id) => lit.has(id)) ?? "");
      }, { rootMargin: `${-mid}px 0px ${-(innerHeight - mid - 1)}px 0px` });
      for (const id of PANES) { const el = document.getElementById(id); if (el) io.observe(el); }
    };
    build();
    addEventListener("resize", build);
    return () => { removeEventListener("resize", build); io?.disconnect(); };
  }, []);
  return on;
}

/** The repository's star count once it is above 0. At 0, or when the fetch fails, the button shows no number. */
function useStars() {
  const [n, set] = useState<number | null>(null);
  useEffect(() => {
    fetch("https://api.github.com/repos/vib-z/faceplate").then((r) => (r.ok ? r.json() : null))
      .then((j) => { if (Number.isFinite(j?.stargazers_count) && j.stargazers_count > 0) set(j.stargazers_count); }).catch(() => {});
  }, []);
  return n;
}

/** Panel Face, faceplate's mark, drawn inline with no tile: the panels take the ink, the right eye the cyan, and the
 *  prompts and mouth are cut out (evenodd) so the ground shows through. Each eye is its own path, so it can blink.
 *  The hero's copy is cropped to the ink, to stand beside the name like a letter. favicon.svg and the PNG icons
 *  beside it, and docs/media/logo/, carry the same mark. */
function Mark({ size, hero }: { size?: number; hero?: boolean }) {
  return (
    <svg class={hero ? "face face--hero" : "face nav__mark"} viewBox={hero ? "4 6 24 20" : "0 0 32 32"} width={size} height={size} aria-hidden="true">
      <path class="face__eye" fill="currentColor" fill-rule="evenodd" d="M4,6H15V18H4Z M6,9H8L11,12 8,15H6L9,12Z M11,13H13V15H11Z" />
      <path class="face__eye" fill="#42d6e8" fill-rule="evenodd" d="M17,6H28V18H17Z M19,9H21L24,12 21,15H19L22,12Z M24,13H26V15H24Z" />
      <path fill="currentColor" fill-rule="evenodd" d="M4,20H28V26H4Z M8,22H24V24H8Z" />
    </svg>
  );
}

function Launch() {
  const dialog = useRef<HTMLDialogElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  if (!LAUNCH) return null;
  const play = () => {
    dialog.current?.showModal();
    void video.current?.play().catch(() => video.current?.focus());
  };
  return (
    <div class="launch">
      <a class="launch__link" href={LAUNCH.href} aria-label={LAUNCH.label}>
        <IconBrandProducthunt {...ic} size={28} />
        <span><small class="mono">Launched on</small>Product Hunt</span>
        <IconArrowUpRight {...ic} />
      </a>
      <button type="button" class="launch__play mono" onClick={play} aria-haspopup="dialog">
        <IconPlayerPlay {...ic} />Demo · 15s
      </button>
      <dialog class="lb launch__demo" ref={dialog} aria-labelledby="inbox-title" onClose={() => video.current?.pause()}>
        <header class="lb__head">
          <h3 id="inbox-title">Agent inbox</h3>
          <button type="button" class="btn" onClick={() => dialog.current?.close()}>Close <kbd>esc</kbd></button>
        </header>
        <video ref={video} controls playsInline muted preload="none" src="media/inbox.mp4" aria-describedby="inbox-summary" />
        <p id="inbox-summary">The source build shows two sample sessions. Claude Code needs a reply in billing-api.
          Codex has finished its turn in web-app. Open the original session to respond.</p>
      </dialog>
    </div>
  );
}

/** The bar across the top, in the shape of faceplate's own header line: the mark and name, the tabs, then GitHub. */
function Bar({ on }: { on: string }) {
  const stars = useStars();
  return (
    <header class="bar mono">
      <a class="bar__name" href="#top"><Mark size={22} />faceplate</a>
      <nav class="bar__wins" aria-label="Sections">
        {NAV.map((id) => <a href={`#${id}`} aria-current={on === id ? "true" : undefined}>{id}</a>)}
      </nav>
      <a class="gh" href={REPO} aria-label={`faceplate on GitHub${stars !== null ? `, ${stars} stars` : ""}`}>
        <svg class="gh__i" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d={GH} /></svg><span class="gh__w">GitHub</span>
        {stars !== null && <span class="gh__stars"><IconStarFilled size={12} aria-hidden="true" />{stars}</span>}
      </a>
    </header>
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
  return <h1 class="mono" aria-label="faceplate"><Mark hero /><span ref={ref} aria-hidden="true">faceplate</span><span class="cursor" aria-hidden="true" /></h1>;
}

function Wordmark() {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => wordmark(ref.current!), []);
  return <canvas ref={ref} class="word" aria-hidden="true" />;
}

export function App() {
  const { kinds, recipes, failed: kindsFailed } = useCaptures();
  const on = useOn();
  const [playing, play] = useState(false);
  /** How many kinds, from kinds.json once it loads; the number before that is the same count, written down. */
  const nk = kinds?.length ?? 92;
  const drawn = recipes?.filter((r) => r.html).length ?? 15;
  return (
    <div class="page">
      <Bar on={on} />
      <main>
        <header class="hero" id="top">
          <div class="hero__say">
            <div class="hero__name">
              <Launch />
              <Name />
              <p class="lede">Which agent needs you?</p>
              <p class="sub">See pending prompts and waiting turns across Claude Code and Codex in one terminal dashboard. Pick a session to inspect its JSON.</p>
            </div>
            <div class="hero__do">
              <a class="replay-link" href="replay.html">
                <IconPlayerPlay {...ic} />Replay a missed request in a sample handoff
              </a>
              <p class="small">The offline demo shows all seven sample sessions.</p>
              <Cmd lines={[DEMO]} primary />
              <div class="hero__links">
                <a class="go mono" href="#install">Install Faceplate <IconArrowDown {...ic} /></a>
                <a href="#kinds">Browse {nk} panel kinds</a>
              </div>
            </div>
          </div>
          <div class="preview">
            <Board />
            <p class="small">This inbox shows two of the seven sessions. <a href="#why">Try it with your build</a></p>
          </div>
          <dl class="facts">
            <div><dt class="mono">{nk}</dt><dd>panel kinds</dd></div>
            <div><dt class="mono">33</dt><dd>ready recipes</dd></div>
            <div><dt class="mono">1</dt><dd>TOML file per board</dd></div>
            <div><dt class="mono">--json</dt><dd>for agents, once or as a stream</dd></div>
          </dl>
        </header>

        <Pane id="why" title="inbox" meta="offline demo" lit={on === "why"}>
          <h2>Try the two-session inbox.</h2>
          <p class="lead2">Press <kbd>q</kbd> to leave the demo. Run <code>faceplate agents --help</code> and look for both <code>--inbox</code> and <code>--redact</code>.</p>
          <div class="cols">
            <div>
              <h3>Both flags listed</h3>
              <p>Open the inbox with your installed copy.</p>
              <Cmd lines={["faceplate agents --demo --inbox"]} />
              <p>Claude Code needs you on <b>billing-api</b>. Codex has finished its turn on <b>web-app</b>. Press <kbd>q</kbd> to quit, then try redacted JSON.</p>
              <Cmd lines={["faceplate --json agents --demo --inbox --redact"]} />
            </div>
            <div>
              <h3>Either flag missing</h3>
              <p>The 0.1.3 release has neither flag. Use Rust 1.90 or newer at the root of a <a href={REPO}>Faceplate checkout</a> that includes both.</p>
              <Cmd lines={["cargo build --locked", INBOX]} />
              <p>Press <kbd>q</kbd>, then try the redacted JSON from this build.</p>
              <Cmd lines={["./target/debug/faceplate --json agents --demo --inbox --redact"]} />
            </div>
          </div>
          <p class="lead2">In either demo, <code>--redact</code> replaces project names and session IDs with aliases for this run. Tools, counts, priorities, reasons, signals and timing remain visible in <code>.agents.inbox[]</code>.</p>
          <p class="lead2"><a href={INBOX_GUIDE}>Read the inbox guide</a> for local sessions, scan limits and redaction.</p>
        </Pane>

        <Pane id="kinds" title="kinds" meta={`${nk} · simulated data`} lit={on === "kinds"}>
          <h2>{nk} panel kinds. <span>Every capture below is real output.</span></h2>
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
            <button type="button" class="recording" onClick={() => play(!playing)}>
              {playing && <img src="media/hero.gif" width="1200" height="760" alt="" />}
              <span>{playing ? "Stop playback" : "▶ Play gallery recording"}</span>
            </button>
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
            {RULES.map(([Icon, rule, say]) => <div><dt><Icon {...ic} size={20} />{rule}</dt><dd>{say}</dd></div>)}
          </dl>
        </Pane>

        <div class="pair">
          <Pane id="install" title="install" meta="macOS · Linux" lit={on === "install"}>
            <h2>Install it. <span>Choose an installer, then try the demo.</span></h2>
            <p class="lead2">With Homebrew on macOS or Linux</p>
            <Cmd lines={[INSTALL]} primary />
            <p class="lead2">On Linux without Homebrew</p>
            <Cmd lines={[CURL]} />
            <p class="lead2">Try all seven sample sessions offline</p>
            <Cmd lines={[DEMO]} />
            <dl class="next">
              <div><dt class="mono">faceplate dash NAME</dt><dd>Open your own board. It reads <span class="mono">~/.config/faceplate/dashboards/NAME.toml</span>.</dd></div>
              <div><dt class="mono">faceplate dash check NAME</dt><dd>Check a board's TOML and list every problem at once.</dd></div>
              <div><dt class="mono">faceplate --print dash NAME</dt><dd>Draw a board once, as plain text.</dd></div>
              <div><dt class="mono">faceplate --json dash NAME</dt><dd>Read a board as JSON, for an agent or a script.</dd></div>
            </dl>
          </Pane>
          <Pane id="docs" title="docs" meta="github.com/vib-z/faceplate" lit={on === "docs"}>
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
            <p class="foot__name mono"><Mark size={20} />faceplate</p>
            <p>Terminal dashboards for you and your agents.</p>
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
