import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { Copy, Lightbox, Screen, type Kind, type Recipe, type Shot } from "./ui";
import { still } from "./motion";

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

/**
 * The kinds as one terminal, a panel inside the pane as faceplate nests them: the groups as a tab strip, a `/`
 * prompt line, one group's cards, and a status line. ← → (and Home, End) move between groups, `/` finds across
 * every group, Enter opens a card, Escape clears the search. All of them are one tab or one search away.
 * The body takes the group's own height, so the page scrolls straight through it; the tabs and the prompt stick
 * under the bar and the status line to the foot of the screen while it passes.
 */
export function Kinds({ kinds }: { kinds: Kind[] | null }) {
  const [group, setGroup] = useState("");
  const [q, setQ] = useState("");
  const [at, setAt] = useState(-1);
  const [woke, wake] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const tabs = useRef<HTMLDivElement>(null);
  const term = useRef<HTMLDivElement>(null);
  const pin = useRef<number | null>(null);

  useEffect(() => { // "/" finds, as it does in faceplate
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (e.key !== "/" || e.metaKey || e.ctrlKey || /^(INPUT|TEXTAREA)$/.test(t.tagName) || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      // on a phone the find line does not stick, so mid-gallery it is above the screen: bring the gallery's top back
      const bar = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--bar")) || 56;
      const above = (input.current?.getBoundingClientRect().bottom ?? bar) < bar;
      input.current?.focus({ preventScroll: true });
      input.current?.closest(".kt")?.scrollIntoView({ block: above ? "start" : "nearest", behavior: still() ? "auto" : "smooth" });
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);

  const groups = useMemo(() => [...new Set((kinds ?? []).map((k) => k.group))], [kinds]);
  const g = group || groups[0] || "";
  const s = q.trim().toLowerCase();
  const hit = (k: Kind) => !s || `${k.kind} ${k.line} ${k.title} ${k.group}`.toLowerCase().includes(s);
  const shown = useMemo(() => (kinds ?? []).filter((k) => (s ? hit(k) : k.group === g)), [kinds, g, s]);
  /** What the large view steps through: every kind in tab order, or the matches while a search is on. */
  const seq = useMemo(() => (s ? shown : groups.flatMap((x) => (kinds ?? []).filter((k) => k.group === x))), [s, shown, groups, kinds]);
  const shots: Shot[] = useMemo(() => seq.map((k) => ({ name: k.kind, group: k.group, line: k.line, html: k.html, cols: 60, toml: k.toml, check: k.check })), [seq]);
  const gi = groups.indexOf(g);
  /** Before the cards change, note where the terminal's top edge is, so the page does not jump when the group's
   *  height does. If the edge was already under the bar (you were reading inside the group), the new group starts
   *  from its first row instead, just under the bar. */
  const hold = () => { pin.current = term.current?.getBoundingClientRect().top ?? null; };
  useLayoutEffect(() => {
    const was = pin.current, el = term.current;
    pin.current = null;
    if (was === null || !el) return;
    const bar = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--bar")) || 56;
    const want = was < bar ? bar + 12 : was;
    const d = el.getBoundingClientRect().top - want;
    if (Math.abs(d) >= 1) window.scrollBy({ top: d, behavior: "instant" });
  }, [g, s]);

  const pick = (to: string, focus = false) => {
    hold(); setGroup(to); setQ("");
    if (focus) (tabs.current?.children[groups.indexOf(to)] as HTMLElement | undefined)?.focus();
  };
  const clear = () => { hold(); setQ(""); input.current?.focus({ preventScroll: true }); };
  /** Next and Previous cross group boundaries; the tab follows, held so the page behind the dialog stays put. */
  const go = (i: number) => {
    const to = seq[i]?.group;
    if (!s && to && to !== g) { hold(); setGroup(to); }
    setAt(i);
  };
  /** The card it came from may be gone (the group changed), so focus the card of the kind it closed on. */
  const shut = () => {
    const name = seq[at]?.kind;
    setAt(-1);
    if (name) requestAnimationFrame(() => term.current?.querySelector<HTMLElement>(`[aria-describedby="k-${CSS.escape(name)}"]`)?.focus());
  };
  const move = (e: KeyboardEvent) => {
    const n = groups.length;
    const i = e.key === "ArrowRight" ? (gi + 1) % n : e.key === "ArrowLeft" ? (gi - 1 + n) % n : e.key === "Home" ? 0 : e.key === "End" ? n - 1 : -1;
    if (i < 0) return;
    e.preventDefault(); pick(groups[i]!, true);
  };

  return (
    <>
      <div class="kt inset" ref={term}>
        <span class="inset__t mono" aria-hidden="true">faceplate dash gallery</span>
        <div class="kt__head">
        <div class="kt__tabs mono" role="tablist" aria-label="Groups of panel kinds" ref={tabs} onKeyDown={move}>
          {groups.map((x, i) => (
            <button type="button" role="tab" id={`kt-${i}`} aria-selected={!s && x === g} aria-controls={s ? undefined : "kt-panel"} tabIndex={x === g ? 0 : -1} onClick={() => pick(x)}>
              {x}<small>{(kinds ?? []).filter((k) => k.group === x && hit(k)).length}</small>
            </button>
          ))}
          {!kinds && <span class="kt__wait">loading the captures</span>}
        </div>
        <label class="kt__find mono">
          <span class="kt__slash" aria-hidden="true">/</span>
          <span class="sr">Search all kinds</span>
          <input ref={input} id="find-kind" type="search" placeholder="find a kind, e.g. latency" value={q} autocomplete="off" spellcheck={false}
            onInput={(e) => { hold(); setQ(e.currentTarget.value); }}
            onKeyDown={(e) => { if (e.key !== "Escape") return; e.preventDefault(); if (q) clear(); else e.currentTarget.blur(); }} />
          <kbd aria-hidden="true">{q ? "esc" : "/"}</kbd>
        </label>
        </div>
        <div class="kt__body" {...(s ? { role: "region", "aria-label": "Search results" } : { role: "tabpanel", id: "kt-panel", "aria-labelledby": `kt-${gi}` })}>
          {!kinds && <div class="grid" aria-hidden="true">{Array.from({ length: 6 }, () => <div class="card card--wait" />)}</div>}
          {kinds && !shown.length && (
            <div class="empty">
              <p>No kind matches <q>{q}</q>.</p>
              <button type="button" class="btn" onClick={clear}>Clear the search</button>
            </div>
          )}
          {!!shown.length && <div class="grid">{shown.map((k) => <Card key={k.kind} k={k} on={woke === k.kind} wake={() => wake(k.kind)} open={() => setAt(seq.indexOf(k))} />)}</div>}
        </div>
        <div class="kt__status mono">
          <span class="kt__keys" aria-hidden="true"><kbd>←</kbd><kbd>→</kbd> group <kbd>/</kbd> find <kbd>↵</kbd> open <kbd>esc</kbd> clear</span>
          <span aria-live="polite">{kinds ? (s ? (shown.length ? `${shown.length} of ${kinds.length} match` : "No match") : `${g} · ${shown.length} of ${kinds.length}`) : "loading"}</span>
        </div>
      </div>
      {at >= 0 && shots[at] && <Lightbox shots={shots} at={at} go={go} close={shut} />}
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
            <div class="inset">
              <span class="inset__t mono" aria-hidden="true">{r.file}</span>
              <button type="button" class="card__scr" onClick={() => setBig(sel)} aria-label={`Show ${r.title} larger`}>
                <Screen html={r.html!} cols={120} />
              </button>
            </div>
            <p>{r.what}</p>
          </div>
        )}
      </div>
      <h3 class="sub">For your own accounts <span class="mono">{need.length}</span></h3>
      <p class="lead2">These read connectors or tools you sign into, so they are not drawn here.</p>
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
