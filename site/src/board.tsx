import { useEffect, useMemo, useRef } from "preact/hooks";
import columns from "virtual:hero";
import { clock, hash, SHADES, stepTo, still } from "./motion";
import { untag } from "./ui";

// A capture as a grid of cells, so the board can light them one by one and write new digits into them.
type Cell = [ch: string, cls: string];
const ENT: Record<string, string> = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#x27;": "'", "&#39;": "'" };
const esc = (c: string) => (c === "&" ? "&amp;" : c === "<" ? "&lt;" : c === ">" ? "&gt;" : c);

function parse(html: string): Cell[][] {
  const rows: Cell[][] = [[]];
  let cls = "";
  for (const [tok] of html.matchAll(/<span class="([^"]*)">|<\/span>|&[#\w]+;|[\s\S]/gu)) {
    if (tok.startsWith("<span")) cls = tok.slice(13, -2);
    else if (tok === "</span>") cls = "";
    else if (tok === "\n") rows.push([]);
    else rows.at(-1)!.push([ENT[tok] ?? tok, cls]);
  }
  return rows;
}
/** Cells back to the capture's markup. `at` may swap a cell's glyph (or blank it) for the entrance. */
function markup(rows: Cell[][], at?: (x: number, y: number, ch: string) => string): string {
  let out = "";
  rows.forEach((row, y) => {
    let open = "";
    row.forEach(([ch, cls], x) => {
      const c = at && ch !== " " ? at(x, y, ch) : ch;
      const k = c === " " && !/\bb/.test(cls) ? (/\bb/.test(open) ? "" : open) : cls; // a plain space keeps the open span
      if (k !== open) { out += (open ? "</span>" : "") + (k ? `<span class="${k}">` : ""); open = k; }
      out += esc(c);
    });
    out += (open ? "</span>" : "") + (y < rows.length - 1 ? "\n" : "");
  });
  return out;
}

// faceplate's three-row half-block digits (src/dash/ui/body.rs), for the number that ticks.
const DIGITS: Record<string, string[]> = {
  "0": ["█▀█", "█ █", "▀▀▀"], "1": ["▀█ ", " █ ", "▀▀▀"], "2": ["▀▀█", "█▀▀", "▀▀▀"], "3": ["▀▀█", " ▀█", "▀▀▀"], "4": ["█ █", "▀▀█", "  ▀"],
  "5": ["█▀▀", "▀▀█", "▀▀▀"], "6": ["█▀▀", "█▀█", "▀▀▀"], "7": ["▀▀█", "  █", "  ▀"], "8": ["█▀█", "█▀█", "▀▀▀"], "9": ["█▀█", "▀▀█", "▀▀▀"], ".": [" ", " ", "▀"],
};
const big = (text: string) => [0, 1, 2].map((r) => [...text].map((d) => DIGITS[d]![r]).join(" "));

/**
 * The hero: a board of real captures in faceplate's own grid. Its cells resolve in once, panel after panel,
 * through the shade ladder; then the price ticks, rolling to each new value in eight steps as an odometer does.
 * At rest, and with reduced motion, it is the captures as drawn.
 */
export function Board({ fit }: { fit: (html: string) => string }) {
  const grids = useMemo(() => columns.map((col) => col.map((p) => {
    const g = parse(untag(p.html));
    if (p.kind === "gauge") g.splice(g.length - 1, 0, g.at(-2)!.map((c) => [...c] as Cell)); // one more empty row, so both columns end level
    return g;
  })), []);
  const first = useMemo(() => grids.map((col) => col.map((g) => markup(g))), [grids]);
  const root = useRef<HTMLDivElement>(null);
  const fitted = useRef(fit);
  fitted.current = fit;
  /** True while the entrance draws every frame, which picks up a new fit by itself. */
  const entering = useRef(false);

  // The fit arrives with the captures, at any time. After the entrance, repaint every panel at rest, the price as it stands.
  useEffect(() => {
    if (entering.current) return;
    const pres = root.current!.querySelectorAll("pre");
    grids.flat().forEach((g, i) => { pres[i]!.innerHTML = fit(markup(g)); });
  }, [grids, fit]);

  useEffect(() => {
    const pres = [...root.current!.querySelectorAll("pre")];
    const flat = grids.flat();
    const paint = (i: number, at?: Parameters<typeof markup>[1]) => { pres[i]!.innerHTML = fitted.current(markup(flat[i]!, at)); };
    if (still()) return;
    entering.current = true;

    const kpi = flat[0]!, x0 = kpi[1]!.findIndex(([c], x) => x > 1 && c !== " ");
    let price = 176.83, from = price, to = price, t1 = 0, stopTick = () => {};
    const write = (v: number) => {
      big(v.toFixed(2)).forEach((line, r) => [...line].forEach((ch, i) => { kpi[1 + r]![x0 + i]![0] = ch; }));
      paint(0);
    };
    const tick = () => clock(16, (t) => {
      if (still()) return false;
      if (document.hidden) return true;
      if (t >= t1) { from = price = to; to = Math.min(199, Math.max(150, to + (hash(Math.floor(t * 16), 7) - 0.48) * 1.9)); t1 = t + 2.6; }
      const u = 1 - (t1 - t) / 2.6, v = stepTo(from, to, u / 0.2);
      if (u <= 0.26 && v !== price) write((price = v));
      return true;
    });

    const span = 0.22, done = flat.length * 0.09 + 0.3 + 0.22 + 0.2 + span;
    const stopIn = clock(16, (t) => {
      flat.forEach((g, i) => paint(i, (x, y, ch) => {
        const s = i * 0.09 + (y / g.length) * 0.3 + (x / 60) * 0.22 + hash(x, y, i) * 0.2;
        return t < s ? " " : t < s + span ? SHADES[Math.floor(hash(x, y, Math.floor(t * 16)) * 4)]! : ch;
      }));
      if (t < done && !still()) return true;
      entering.current = false;
      flat.forEach((_, i) => paint(i));
      if (!still()) stopTick = tick();
      return false;
    });
    return () => { stopIn(); stopTick(); entering.current = false; };
  }, [grids]);

  return (
    <div class="board mono night" ref={root} role="img" aria-label="A faceplate board of six panels: a price in large digits, a line chart, a bar chart, a gauge, the agent fleet and an order book">
      <div class="board__grid" aria-hidden="true">
        {first.map((col) => <div class="board__col">{col.map((html) => <pre dangerouslySetInnerHTML={{ __html: html }} />)}</div>)}
      </div>
      <div class="board__foot" aria-hidden="true">: commands &nbsp;? help &nbsp;q quit</div>
    </div>
  );
}
