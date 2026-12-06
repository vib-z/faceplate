// The page's two effects: the name that decodes in the hero, and the footer wordmark made of cells.
// Both follow cell-motion (https://github.com/vib-z/cell-motion, MIT, (c) vib-z), which faceplate's own
// motion is ported from: every frame is a pure function of time that lights cells, in steps, never smoothed.
// `ease` and the scan's head-and-trail come from cell-motion/core; the shade ladder is its SHADES.

const SHADES = "░▒▓█";
const ease = (u: number) => u * u * (3 - 2 * u);
const hash = (a: number, b: number, c = 0) => {
  let h = (a * 374761393 + b * 668265263 + c * 2147483647) | 0;
  h = (h ^ (h >>> 13)) * 1274126177;
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
};
export const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Run `draw(t)` at `fps` until it returns false. Returns a stop function. */
function clock(fps: number, draw: (t: number) => boolean): () => void {
  let raf = 0, last = -1;
  const t0 = performance.now();
  const tick = (now: number) => {
    const f = Math.floor(((now - t0) / 1000) * fps);
    if (f !== last) { last = f; if (!draw(f / fps)) return; }
    raf = requestAnimationFrame(tick);
  };
  raf = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(raf);
}

/** The name settles out of shade glyphs, one cell after another, once. `el` already holds the final text. */
export function decode(el: HTMLElement, text: string): () => void {
  if (still()) return () => {};
  const done = (i: number) => 0.2 + i * 0.075;
  const stop = clock(16, (t) => {
    let html = "";
    for (let i = 0; i < text.length; i++) {
      html += t >= done(i) ? text[i] : `<i>${SHADES[Math.floor(hash(i, Math.floor(t * 16)) * 4)]}</i>`;
    }
    el.innerHTML = html;
    return t < done(text.length);
  });
  return () => { stop(); el.textContent = text; };
}

// A 5 x 7 cell face for the nine letters of the name.
const FACE: Record<string, string[]> = {
  F: ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
  A: ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
  C: ["01111", "10000", "10000", "10000", "10000", "10000", "01111"],
  E: ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
  P: ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
  L: ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
  T: ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
};
const WORD = "FACEPLATE", COLS = WORD.length * 6 - 1, ROWS = 8; // one empty row above the letters
const lit = (x: number, y: number) => y > 0 && x % 6 < 5 && FACE[WORD[Math.floor(x / 6)]!]![y - 1]![x % 6] === "1";

/**
 * The wordmark on a canvas of cells. On first sight the letters flicker through the shade ladder in the
 * series colours and settle left to right; after that a light crosses every 7 s, its trail falling through
 * cyan, blue and magenta. With reduced motion it is drawn once, at rest.
 */
export function wordmark(canvas: HTMLCanvasElement): () => void {
  const ctx = canvas.getContext("2d")!;
  let ink = "", series: string[] = [], seen = -1, stop = () => {}, visible = false;

  const colours = () => {
    const s = getComputedStyle(canvas), v = (n: string) => s.getPropertyValue(n).trim();
    ink = v("--ink");
    series = ["--a6", "--a5", "--a4", "--a2", "--a3", "--a1"].map(v); // faceplate's series order
  };
  const size = () => {
    const w = Math.round(canvas.clientWidth * devicePixelRatio);
    if (!w) return;
    canvas.width = w;
    canvas.height = Math.floor(w / COLS) * ROWS;
  };
  const draw = (t: number): boolean => {
    const cell = Math.floor(canvas.width / COLS), gap = Math.max(1, Math.round(cell * 0.14));
    const x0 = Math.floor((canvas.width - cell * COLS + gap) / 2), dot = Math.max(1, Math.round(cell * 0.12));
    const frame = Math.floor(t * 16), pass = t % 7, head = pass < 2.4 ? ease(pass / 2.4) * (COLS + 8) - 1 : -99;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    for (let y = 0; y < ROWS; y++) for (let x = 0; x < COLS; x++) {
      const px = x0 + x * cell, py = y * cell, rest = 0.42 - y * 0.03; // dimmer toward the foot
      if (!lit(x, y)) {
        ctx.globalAlpha = 0.16; ctx.fillStyle = ink;
        ctx.fillRect(px + (cell - gap - dot) / 2, py + (cell - gap - dot) / 2, dot, dot);
        continue;
      }
      const settle = 0.25 + (x / COLS) * 1.1 + hash(x, y) * 0.3, b = Math.floor(head - x);
      if (t < settle) { // not yet settled: a shade in a series colour
        ctx.fillStyle = series[Math.floor(hash(x, y, frame >> 2) * 6)]!;
        ctx.globalAlpha = (1 + Math.floor(hash(x, y, frame) * 4)) / 4;
      } else if (t < settle + 0.14) { ctx.fillStyle = ink; ctx.globalAlpha = 0.95; } // the flash as it lands
      else if (t > 2 && b >= 0 && b < 7) { // the passing light: head, then cyan, blue, magenta
        ctx.fillStyle = b === 0 ? ink : series[b < 3 ? 0 : b < 5 ? 2 : 1]!;
        ctx.globalAlpha = Math.max(rest, [0.95, 1, 0.85, 0.8, 0.6, 0.5, 0.35][b]!);
      } else { ctx.fillStyle = ink; ctx.globalAlpha = rest; }
      ctx.fillRect(px, py, cell - gap, cell - gap);
    }
    return true;
  };
  const rest = () => draw(1e6 * 7 + 5); // any moment between two passes
  const run = () => {
    stop();
    if (still() || !visible) { rest(); return; }
    if (seen < 0) seen = performance.now();
    const t0 = (performance.now() - seen) / 1000; // the entrance plays once, however often it scrolls into view
    let was = false;
    stop = clock(16, (t) => {
      const tt = t0 + t, busy = tt < 2 || tt % 7 < 2.6;
      if (busy || was) draw(tt); // idle between passes: nothing to redraw
      was = busy;
      return true;
    });
  };

  colours(); size(); rest();
  const io = new IntersectionObserver(([e]) => { visible = !!e?.isIntersecting; run(); }, { threshold: 0.2 });
  io.observe(canvas);
  const ro = new ResizeObserver(() => { size(); rest(); });
  ro.observe(canvas);
  const theme = () => { colours(); rest(); };
  const mo = new MutationObserver(theme);
  mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  const dark = matchMedia("(prefers-color-scheme: dark)"), slow = matchMedia("(prefers-reduced-motion: reduce)");
  dark.addEventListener("change", theme); slow.addEventListener("change", run);
  const hidden = () => { if (document.hidden) stop(); else run(); };
  document.addEventListener("visibilitychange", hidden);
  return () => {
    stop(); io.disconnect(); ro.disconnect(); mo.disconnect();
    dark.removeEventListener("change", theme); slow.removeEventListener("change", run);
    document.removeEventListener("visibilitychange", hidden);
  };
}
