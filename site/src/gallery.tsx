import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { Copy, Lightbox, Screen, type Kind, type Recipe, type Shot } from "./ui";

const CLIP = 10; // rows a gallery card shows; taller captures fade out and open whole in the large view

/**
 * One kind, in faceplate's minimal mode: at rest the bare capture and a dim name. Hover or focus draws the
 * chrome in: the border, with the name and Copy set into its bottom edge, and the kind's one line.
 * On a touch screen the first tap draws the chrome and the second opens the large view.
 */
function Card({ k, on, wake, open }: { k: Kind; on: boolean; wake: () => void; open: () => void }) {
  const tap = () => { if (!on && matchMedia("(hover: none)").matches) wake(); else open(); };
  return (
    <article class="card" data-on={on || undefined}>
      <button type="button" class="card__scr" onClick={tap} aria-label={`Show ${k.kind} larger`} aria-describedby={`k-${k.kind}`}>
        <Screen html={k.html} cols={60} rows={k.rows} clip={CLIP} />
      </button>
      <p class="card__line" id={`k-${k.kind}`}>{k.line}</p>
      <div class="card__edge">
        <h4 class="mono">{k.kind}</h4>
        <i />
        <Copy text={k.toml} label="copy toml" cls="btn--edge" />
      </div>
    </article>
  );
}

export function Kinds({ kinds }: { kinds: Kind[] | null }) {
  const [group, setGroup] = useState("All");
  const [q, setQ] = useState("");
  const [at, setAt] = useState(-1);
  const [woke, wake] = useState("");
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => { // "/" finds, as it does in faceplate
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (e.key !== "/" || e.metaKey || e.ctrlKey || /^(INPUT|TEXTAREA)$/.test(t.tagName) || document.querySelector("dialog[open]")) return;
      e.preventDefault(); input.current?.focus();
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);

  const groups = useMemo(() => [...new Set((kinds ?? []).map((k) => k.group))], [kinds]);
  const shown = useMemo(() => {
    const s = q.trim().toLowerCase();
    return (kinds ?? []).filter((k) => (group === "All" || k.group === group) && (!s || `${k.kind} ${k.line} ${k.title} ${k.group}`.toLowerCase().includes(s)));
  }, [kinds, group, q]);
  const shots: Shot[] = useMemo(() => shown.map((k) => ({ name: k.kind, group: k.group, line: k.line, html: k.html, cols: 60, toml: k.toml, check: k.check })), [shown]);
  const sections = group === "All" && !q.trim() ? groups.map((g) => [g, shown.filter((k) => k.group === g)] as const) : [["", shown] as const];

  return (
    <>
      <div class="tools">
        <div class="chips" role="group" aria-label="Filter by group">
          {["All", ...groups].map((g) => (
            <button type="button" class="chip" aria-pressed={g === group} onClick={() => setGroup(g)}>
              {g} <span>{g === "All" ? kinds?.length ?? 92 : kinds!.filter((k) => k.group === g).length}</span>
            </button>
          ))}
        </div>
        <label class="find">
          <span class="sr">Search kinds</span>
          <input ref={input} id="find-kind" type="search" placeholder="Search, e.g. latency" value={q} autocomplete="off" spellcheck={false}
            onInput={(e) => setQ(e.currentTarget.value)} onKeyDown={(e) => { if (e.key === "Escape") { setQ(""); e.currentTarget.blur(); } }} />
          <kbd aria-hidden="true">/</kbd>
        </label>
      </div>
      <p class="count mono" aria-live="polite">{kinds ? `${shown.length} of ${kinds.length} kinds` : "Loading the captures"}</p>
      {!kinds && <div class="grid" aria-hidden="true">{Array.from({ length: 8 }, () => <div class="card card--wait" />)}</div>}
      {kinds && !shown.length && (
        <div class="empty">
          <p>No kind matches <q>{q}</q>{group !== "All" && <> in {group}</>}.</p>
          <button type="button" class="btn" onClick={() => { setQ(""); setGroup("All"); }}>Show all 92</button>
        </div>
      )}
      {sections.map(([g, ks]) => !!ks.length && (
        <section class="group" key={g}>
          {g && <h3>{g} <span class="mono">{ks.length}</span></h3>}
          <div class="grid">{ks.map((k) => <Card key={k.kind} k={k} on={woke === k.kind} wake={() => wake(k.kind)} open={() => setAt(shown.indexOf(k))} />)}</div>
        </section>
      ))}
      {at >= 0 && shots[at] && <Lightbox shots={shots} at={at} go={setAt} close={() => setAt(-1)} />}
    </>
  );
}

export function Recipes({ recipes }: { recipes: Recipe[] | null }) {
  const drawn = useMemo(() => (recipes ?? []).filter((r) => r.html), [recipes]);
  const need = useMemo(() => (recipes ?? []).filter((r) => !r.html), [recipes]);
  const [sel, setSel] = useState(0);
  const [big, setBig] = useState(-1);
  const list = useRef<HTMLDivElement>(null);
  const shots: Shot[] = useMemo(() => drawn.map((r) => ({ name: r.title, group: `${r.panels} panels`, line: r.what, html: r.html!, cols: 120, file: r.file })), [drawn]);
  const r = drawn[sel];
  const move = (e: KeyboardEvent) => {
    const d = e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : e.key === "ArrowUp" || e.key === "ArrowLeft" ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const i = (sel + d + drawn.length) % drawn.length;
    setSel(i);
    const tab = list.current?.children[i] as HTMLElement | undefined;
    tab?.focus(); tab?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };
  if (!recipes) return <p class="count mono">Loading the recipes</p>;
  return (
    <>
      <div class="pick">
        <div class="pick__list" role="tablist" aria-label="Recipes drawn here" aria-orientation="vertical" ref={list} onKeyDown={move}>
          {drawn.map((d, i) => (
            <button type="button" role="tab" id={`r-${d.name}`} aria-selected={i === sel} aria-controls="recipe-view" tabIndex={i === sel ? 0 : -1} onClick={() => setSel(i)}>
              <span>{d.title}</span><small class="mono">{d.panels}</small>
            </button>
          ))}
        </div>
        {r && (
          <div class="pick__view" role="tabpanel" id="recipe-view" aria-labelledby={`r-${r.name}`}>
            <button type="button" class="card__scr" onClick={() => setBig(sel)} aria-label={`Show ${r.title} larger`}>
              <Screen html={r.html!} cols={120} />
            </button>
            <p>{r.what} <span class="mono file">{r.file}</span></p>
          </div>
        )}
      </div>
      <h3 class="sub">For your own accounts <span class="mono">{need.length}</span></h3>
      <p class="lead2">These read connectors or tools you sign into, so there is no simulated data to draw them with here.</p>
      <ul class="needs">
        {need.map((n) => (
          <li>
            <b>{n.title}</b>
            <span>{n.what}</span>
            <small class="mono">needs {n.needs?.join(", ")}</small>
          </li>
        ))}
      </ul>
      {big >= 0 && shots[big] && <Lightbox shots={shots} at={big} go={(i) => { setBig(i); setSel(i); }} close={() => setBig(-1)} />}
    </>
  );
}
