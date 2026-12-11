import { useEffect, useRef, useState } from "preact/hooks";
import {
  IconArrowDown, IconArrowUpRight, IconBrandGithub, IconBrandLinkedin, IconBrandX, IconCheck, IconCopy,
  IconFileOff, IconHandClick, IconLock, IconPlug, IconTerminal2,
} from "@tabler/icons-preact";
import { Kinds, Recipes } from "./gallery";
import { Board } from "./board";
import { decode, wordmark } from "./motion";
import { cellFit, Cmd, ic, Screen, Term, Toml, type Kind, type Recipe } from "./ui";

const REPO = "https://github.com/vib-z/faceplate";
const INSTALL = "brew install vib-z/tap/faceplate";
const CURL = `curl --proto '=https' --tlsv1.2 -LsSf ${REPO}/releases/latest/download/faceplate-installer.sh | sh`;
const NAV = ["kinds", "recipes", "docs"] as const;
/** GitHub's own mark, used to link to the repository under GitHub's logo guidelines. */
const GH = "M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.58.11.79-.25.79-.56v-2.23c-3.2.7-3.88-1.36-3.88-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.71.08-.71 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.69 0-1.26.45-2.28 1.18-3.08-.12-.29-.51-1.46.11-3.04 0 0 .97-.31 3.16 1.18a11 11 0 0 1 5.75 0c2.2-1.49 3.16-1.18 3.16-1.18.62 1.58.23 2.75.11 3.04.73.8 1.18 1.82 1.18 3.08 0 4.42-2.69 5.39-5.25 5.68.41.36.78 1.06.78 2.15v3.19c0 .31.21.68.79.56A11.5 11.5 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z";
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
const RULES = [
  [IconTerminal2, "Commands ask once.", <>An <code>exec</code> source shows the exact program, arguments and folder and waits for your y/N, and asks again if the command changes. Writer names like <code>rm</code> are refused, but that is a name check, not a sandbox.</>],
  [IconPlug, "Connectors ask once per tool.", <>You confirm each connector and tool the first time.</>],
  [IconLock, "MCP tools must be read-only.", <>A direct MCP source calls a tool only if the server marks it <code>readOnlyHint</code>, and declines any other without asking.</>],
  [IconFileOff, "Secret files are refused by name.", <>A file whose name looks like a secret, such as <code>.env</code> or <code>token</code>, is not read. That is a filename check, not a scan.</>],
  [IconHandClick, "Actions need you.", <>They run only when you pick one with its key, a click or the command palette, and then answer y/N. Never during a refresh, and never in <code>--print</code> or <code>--json</code>.</>],
] as const;
const NEXT = [
  ["faceplate dash NAME", <>Open your own board. It reads <span class="mono">~/.config/faceplate/dashboards/NAME.toml</span>.</>],
  ["faceplate dash check NAME", <>Check a board's TOML and list every problem at once.</>],
  ["faceplate --print dash NAME", <>Draw a board once, as plain text.</>],
  ["faceplate --json dash NAME", <>Read a board as JSON, for an agent or a script.</>],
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

/** The section on screen, so the nav can mark it, as a focused panel takes the accent border. */
function useOn() {
  const [on, setOn] = useState("");
  useEffect(() => {
    const io = new IntersectionObserver((es) => {
      for (const e of es) if (e.isIntersecting) setOn(e.target.id);
    }, { rootMargin: "-45% 0px -50% 0px" });
    for (const id of ["top", "demo", "why", "watch", "agents", ...NAV, "safety", "install", "creator"]) { const el = document.getElementById(id); if (el) io.observe(el); }
    return () => io.disconnect();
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

/** The floating pill: the mark and name, three links in faceplate's own lowercase, and GitHub with its stars.
 *  The mark is drawn inline with no tile, so its panels take the nav's text colour in either theme and the
 *  prompts and mouth are cut out to the nav behind. The tiled icons (favicon.svg, the PNGs, docs/media/logo)
 *  are separate files. */
function Nav({ on }: { on: string }) {
  const stars = useStars();
  return (
    <header class="nav">
      <a class="nav__name mono" href="#top"><svg class="nav__mark" viewBox="0 0 32 32" width="18" height="18" aria-hidden="true"><path fill="currentColor" fill-rule="evenodd" d="M4,6H15V18H4Z M6,9H8L11,12 8,15H6L9,12Z M11,13H13V15H11Z M4,20H28V26H4Z M8,22H24V24H8Z" /><path fill="#42d6e8" fill-rule="evenodd" d="M17,6H28V18H17Z M19,9H21L24,12 21,15H19L22,12Z M24,13H26V15H24Z" /></svg>faceplate</a>
      <nav class="nav__links mono" aria-label="Sections">
        {NAV.map((id) => <a href={`#${id}`} aria-current={on === id ? "true" : undefined}>{id}</a>)}
      </nav>
      <a class="nav__gh" href={REPO} aria-label={`faceplate on GitHub${stars !== null ? `, ${stars} stars` : ""}`}>
        <svg class="nav__ghi" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d={GH} /></svg><span class="nav__ghw">GitHub</span>
        {stars !== null && <span class="nav__stars mono"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m12 2.6 2.9 6 6.5.8-4.8 4.5 1.2 6.5L12 17.2l-5.8 3.2 1.2-6.5-4.8-4.5 6.5-.8Z" /></svg>{stars}</span>}
      </a>
    </header>
  );
}

/** The install command as a pill: the whole pill copies. A refused clipboard says to select it instead. */
function InstallPill() {
  const [said, say] = useState("");
  const timer = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async () => {
    try { await navigator.clipboard.writeText(INSTALL); say("Copied"); } catch { say("Select and copy"); }
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => say(""), 1600);
  };
  const Icon = said === "Copied" ? IconCheck : IconCopy;
  return (
    <button type="button" class="pill" onClick={copy} aria-label={`Copy the install command: ${INSTALL}`}>
      <span class="pill__p mono" aria-hidden="true">$</span><code>{INSTALL}</code>
      <span class="pill__i"><Icon {...ic} />{said && <span class="pill__said">{said}</span>}</span>
      <span class="sr" aria-live="polite">{said}</span>
    </button>
  );
}

function Name() {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => decode(ref.current!, "faceplate"), []);
  return <p class="name mono" aria-label="faceplate"><span ref={ref} aria-hidden="true">faceplate</span><span class="cursor" aria-hidden="true" /></p>;
}

function Wordmark() {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => wordmark(ref.current!), []);
  return <canvas ref={ref} class="word" aria-hidden="true" />;
}

/** A section heading in two lines: the claim, then its second half in the muted ink. */
const H2 = ({ a, b, id }: { a: string; b?: string; id?: string }) => <h2 id={id}>{a}{b && <> <span>{b}</span></>}</h2>;

export function App() {
  const { kinds, recipes, failed: kindsFailed, fit } = useCaptures();
  const on = useOn();
  const drawn = recipes?.filter((r) => r.html).length ?? 15;
  const gauge = kinds?.find((k) => k.kind === "gauge");
  return (
    <div class="page">
      <a class="skip" href="#main">Skip to content</a>
      <Nav on={on} />
      <main id="main">
        <section class="hero" id="top" aria-labelledby="promise">
          <Name />
          <h1 id="promise"><span>The live board</span> <span class="lit">you and your agents both work from.</span></h1>
          <p class="lede">Running several coding agents at once? Give them one board to share with you. Write it in TOML, feed it from MCP tools, commands and files, and watch it live while your agents read the same board as JSON.</p>
          <div class="hero__do">
            <a class="btn-ink" href="#kinds">Browse the 91 panel kinds <IconArrowDown {...ic} /></a>
            <InstallPill />
          </div>
        </section>

        <section class="demo" id="demo" aria-label="A live board">
          <div class="frame night">
            <div class="frame__bar mono" aria-hidden="true"><span class="frame__dots"><i /><i /><i /></span><span>faceplate · showcase board</span><span /></div>
            <div class="frame__body"><Board fit={fit} /></div>
          </div>
          <dl class="facts">
            <div><dt class="mono">91</dt><dd>panel kinds</dd></div>
            <div><dt class="mono">33</dt><dd>ready recipes</dd></div>
            <div><dt class="mono">1</dt><dd>TOML file per board</dd></div>
            <div><dt class="mono">--json</dt><dd>for agents, once or as a stream</dd></div>
          </dl>
        </section>

        <section class="why" id="why" aria-labelledby="why-h">
          <H2 id="why-h" a="One board, for you and your agents." b="The same data, two readers." />
          <div class="why__cols">
            <p>The goal is agents that run a company by themselves: always on, on any machine and any OS, acting on live feedback from the real world. For that, people and agents need the same live picture, one they can both check and rely on before they act.</p>
            <p>faceplate is step one. You write one board in TOML. faceplate draws it for you in the terminal, and your agents read the same panel data as JSON, once or as a stream of changes. An agent can write a board, read it back and act on what it shows, within the limits you set.</p>
          </div>
        </section>

        <section class="bento" aria-label="How it works">
          <article class="tile tile--dark span-7 reveal" id="watch" aria-labelledby="watch-h">
            <div class="tile__say">
              <H2 id="watch-h" a="Watch it run." b="The gallery board, recorded in a terminal." />
              <p>Type one command. The panels draw in cell by cell, then the numbers and charts update as their sources refresh.</p>
              <Cmd lines={["faceplate dash gallery"]} />
            </div>
            <Term title="faceplate dash gallery">
              <img src="media/hero.gif" width="1200" height="760" loading="lazy" alt="The gallery board opening in a terminal: panels draw in, then numbers and charts update live" />
            </Term>
          </article>

          <article class="tile span-5 reveal" aria-labelledby="toml-h">
            <div class="tile__say">
              <H2 id="toml-h" a="One TOML file per board." b="This one draws the gauge below." />
              <p><code>faceplate dash check NAME</code> checks a board and lists every problem at once.</p>
            </div>
            <div class="spec">
              <div class="spec__bar mono"><span>gauge.toml</span>{gauge?.check && <span class="ok"><IconCheck {...ic} /> passes dash check</span>}</div>
              {gauge ? <Toml text={gauge.toml} /> : <div class="spec__wait" aria-hidden="true" />}
              {gauge && <div class="spec__out"><Screen html={gauge.html} cols={60} /></div>}
            </div>
          </article>

          <article class="tile tile--dark span-12 tile--wide reveal" id="agents" aria-labelledby="agents-h">
            <Term title="a market recipe · --json --follow | jq">
              <img src="media/json.png" width="1200" height="760" loading="lazy" alt="A market board on the left. On the right, its --json --follow stream through jq: each change event carries a panels array of the panels that changed, printed one title and summary per line" />
            </Term>
            <div class="tile__say">
              <H2 id="agents-h" a="Agents read the same board." b="As JSON, once or as a stream of changes." />
              <p>Each panel comes with a one-line summary, the same line it draws when it folds. An agent sees what you see without scraping the screen.</p>
              <Cmd lines={["faceplate --json dash gallery", "faceplate --json --follow dash board.toml | jq -c \\", "  'select(.event == \"change\") | .panels[] | {title, summary}'"]} />
              <p class="small">The first line works straight after install: the gallery ships in the binary and is read once. <code>--follow</code> streams a board file you write, one event per change, each with a <code>panels</code> array. In the picture: a market recipe on the left, and its stream on the right.</p>
            </div>
          </article>
        </section>

        <section class="sec" id="kinds" aria-labelledby="kinds-h">
          <div class="sec__head">
            <H2 id="kinds-h" a="91 panel kinds." b="Every capture below is real output." />
            <p>One board per kind, drawn by the binary at 60 columns and captured with its colours. They use your terminal's own 16 colours, shown here as a dark terminal draws them. Pick a group, or press <kbd>/</kbd> to find one. All data is simulated.</p>
          </div>
          {kindsFailed
            ? <p class="empty">The captures did not load. Run <code>docs/site/build.sh</code>, then serve this folder.</p>
            : <Kinds kinds={kinds} />}
        </section>

        <section class="sec" id="recipes" aria-labelledby="recipes-h">
          <div class="sec__head">
            <H2 id="recipes-h" a="33 recipes." b="Whole boards to copy, one TOML file each." />
            <p>{drawn} of them run on the gallery's simulated feeds, so they are drawn here at 120 columns. Pick one, then click it to see it larger.</p>
          </div>
          <Recipes recipes={recipes} />
        </section>

        <section class="safety" id="safety" aria-labelledby="safety-h">
          <div class="rule rule--head">
            <H2 id="safety-h" a="Each kind of source has its own gate." />
          </div>
          {RULES.map(([Icon, t, d]) => (
            <div class="rule reveal">
              <span class="rule__ic"><Icon {...ic} size={20} /></span>
              <h3>{t}</h3>
              <p>{d}</p>
            </div>
          ))}
        </section>

        <section class="last" id="install" aria-labelledby="install-h">
          <div class="last__do">
            <H2 id="install-h" a="Install it." b="One command, then open the gallery." />
            <p class="tag mono">macOS · Linux</p>
            <Cmd lines={[INSTALL]} />
            <p class="last__or">On Linux without Homebrew, the shell installer:</p>
            <Cmd lines={[CURL]} />
            <Cmd lines={["faceplate dash gallery"]} />
            <dl class="next">
              {NEXT.map(([c, d]) => <div><dt class="mono">{c}</dt><dd>{d}</dd></div>)}
            </dl>
          </div>
          <nav class="last__docs" id="docs" aria-labelledby="docs-h">
            <h3 id="docs-h">Read more.</h3>
            <ul class="docs">
              {DOCS.map(([label, href]) => <li><a href={href}><span>{label}</span><IconArrowUpRight {...ic} /></a></li>)}
            </ul>
          </nav>
        </section>

        <section class="maker" id="creator" aria-labelledby="maker-h">
          <div class="maker__say">
            <h2 id="maker-h">Made by Vaibhav Rana.</h2>
            <p>I'm working toward agents that run an always-on company by themselves, on any machine, acting on live feedback from the real world. Each project below is one piece of that.</p>
            <ul class="links mono">
              {MAKER.map(([label, href, Icon]) => <li><a href={href}><Icon {...ic} />{label}</a></li>)}
            </ul>
          </div>
          <div>
            <h3 class="maker__h">More from the creator</h3>
            <ul class="docs docs--more">
              {MORE.map(([name, href, say]) => <li><a href={href}><span><b class="mono">{name}</b> {say}</span><IconArrowUpRight {...ic} /></a></li>)}
            </ul>
          </div>
        </section>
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
