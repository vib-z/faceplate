import { useEffect, useRef, useState } from "preact/hooks";
import { Kinds, Recipes } from "./gallery";
import { decode, wordmark } from "./motion";
import { cellFit, Cmd, Term, type Kind, type Recipe } from "./ui";

const REPO = "https://github.com/vib-z/faceplate";
const INSTALL = `cargo install --git ${REPO} --locked`;
const NAV = [["kinds", "kinds"], ["recipes", "recipes"], ["agents", "agents"], ["safety", "safety"], ["install", "install"]] as const;
const DOCS = [
  ["Repository and README", REPO],
  ["Dashboards: the spec", `${REPO}/blob/main/docs/DASHBOARDS.md`],
  ["For agents", `${REPO}/blob/main/docs/AGENTS.md`],
  ["The gallery", `${REPO}/blob/main/docs/GALLERY.md`],
  ["Recipes", `${REPO}/blob/main/docs/RECIPES.md`],
  ["Security", `${REPO}/blob/main/SECURITY.md`],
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

/** The bar across the top, after tmux's status line: the section on screen is the selected window. */
function Bar() {
  const [on, setOn] = useState("");
  useEffect(() => {
    const io = new IntersectionObserver((es) => {
      for (const e of es) if (e.isIntersecting) setOn(e.target.id);
    }, { rootMargin: "-45% 0px -50% 0px" });
    for (const [id] of NAV) { const el = document.getElementById(id); if (el) io.observe(el); }
    return () => io.disconnect();
  }, []);
  return (
    <nav class="bar mono" aria-label="Sections">
      <a class="bar__name" href="#top">faceplate</a>
      <div class="bar__wins">
        {NAV.map(([id, label]) => <a href={`#${id}`} aria-current={on === id ? "true" : undefined}>{label}</a>)}
      </div>
      <a class="bar__out" href={REPO}>GitHub ↗</a>
    </nav>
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
  const { kinds, recipes, failed: kindsFailed } = useCaptures();
  const drawn = recipes?.filter((r) => r.html).length ?? 15;
  return (
    <div class="page" id="top">
      <Bar />
      <main>
        <header class="hero">
          <div class="tile hero__say">
            <Name />
            <p class="lede">Live terminal dashboards <span>that you and your agents both read, fed by MCP tools, files and commands.</span></p>
            <Cmd lines={[INSTALL]} />
            <a class="more" href="#kinds">Browse the 91 panel kinds <span aria-hidden="true">↓</span></a>
          </div>
          <div class="tile hero__show">
            <Term title="faceplate dash gallery">
              <img src="media/hero.gif" width="1200" height="760" alt="The gallery board opening in a terminal: panels draw in, then numbers and charts update live" />
            </Term>
          </div>
        </header>

        <dl class="tile facts">
          <div><dt class="mono">91</dt><dd>panel kinds</dd></div>
          <div><dt class="mono">33</dt><dd>ready recipes</dd></div>
          <div><dt class="mono">1</dt><dd>TOML file per board</dd></div>
          <div><dt class="mono">--json</dt><dd>for agents, once or as a stream</dd></div>
        </dl>

        <section class="tile sec" id="kinds">
          <h2>91 panel kinds. <span>Every capture below is real output.</span></h2>
          <p class="lead2">One board per kind, drawn by the binary at 60 columns and captured with its colours. They are your terminal's own 16 colours, so they follow this page's light or dark theme. All data is simulated.</p>
          {kindsFailed
            ? <p class="empty">The captures did not load. Run <code>docs/site/build.sh</code>, then serve this folder.</p>
            : <Kinds kinds={kinds} />}
        </section>

        <section class="tile sec" id="recipes">
          <h2>33 recipes. <span>Whole boards to copy, one TOML file each.</span></h2>
          <p class="lead2">{drawn} of them run on the gallery's simulated feeds, so they are drawn here at 120 columns. Pick one, then click it to see it larger.</p>
          <Recipes recipes={recipes} />
        </section>

        <section class="duo" id="agents">
          <div class="tile duo__show">
            <Term title="faceplate --json --follow dash market">
              <img src="media/json.png" width="1200" height="760" loading="lazy" alt="A market board on the left; on the right, one JSON line per changed panel, each with its title and a one-line summary" />
            </Term>
          </div>
          <div class="tile duo__say">
            <h2>Agents read the same board. <span>As JSON, once or as a stream of changes.</span></h2>
            <p>Each panel comes with a one-line summary, the same line it draws when it folds. An agent sees what you see without scraping the screen.</p>
            <Cmd lines={["faceplate --json dash fleet", "faceplate --json --follow dash fleet | jq -c \\", "  'select(.event == \"change\") | .panels[] | {title, summary}'"]} />
            <p class="small">In the picture: a board on the left, and <code>--json --follow</code> on the same board on the right.</p>
          </div>
        </section>

        <section class="tile sec" id="safety">
          <h2>It asks before it runs anything.</h2>
          <dl class="rules">
            <div><dt>Commands wait for your yes.</dt><dd>A command a source runs, or an MCP tool not marked read-only, shows the exact program, arguments and folder first. The yes is remembered for that exact command.</dd></div>
            <div><dt>Actions run only from their key.</dt><dd>After a y/N that shows what will run. Never during a refresh, and never in <code>--print</code> or <code>--json</code>.</dd></div>
            <div><dt>Server content is untrusted.</dt><dd>App HTML is never run, control characters are stripped, and secret files are never read.</dd></div>
          </dl>
        </section>

        <section class="duo duo--even" id="install">
          <div class="tile duo__say">
            <h2>Install it. <span>One command, then open the gallery.</span></h2>
            <Cmd lines={[INSTALL]} />
            <Cmd lines={["faceplate dash gallery"]} />
            <p class="small">Needs Rust 1.90 or newer.</p>
          </div>
          <nav class="tile duo__say" aria-label="Documentation">
            <h2>Read more.</h2>
            <ul class="docs">
              {DOCS.map(([label, href]) => <li><a href={href}><span>{label}</span><span class="mono" aria-hidden="true">↗</span></a></li>)}
            </ul>
          </nav>
        </section>
      </main>

      <footer class="tile foot">
        <div class="foot__row">
          <div>
            <p class="foot__name mono">faceplate</p>
            <p>Live terminal dashboards that you and your agents both read.</p>
          </div>
          <div class="foot__small">
            <p>MIT License. Copyright (c) 2026 vib-z.</p>
            <p>Motion generators ported from <a href="https://github.com/vib-z/cell-motion">cell-motion</a> (MIT, vib-z). A2UI rendering from the vendored <a href="https://github.com/Liangdi/a2ui">a2ui-tui</a> (MIT, Liangdi). Colour tokens from rex-tui-kit (MIT). Recordings and captures on simulated data only.</p>
          </div>
        </div>
        <Wordmark />
      </footer>
    </div>
  );
}
