// The dial: one number from 0 to 1 that runs the picture. The scroll turns it.
import { run } from './loop.js';
import { arrived } from './pages.js';
import { Spring } from './spring.js';

const clamp = (n) => Math.min(1, Math.max(0, n));
const ramp = (t) => t * t * t * (t * (6 * t - 15) + 10);
const times = (rows, v) => rows.map((row) => row[0] * v[0] + row[1] * v[1] + row[2] * v[2]);
const linear = (c) => (c > 0.04045 ? ((c + 0.055) / 1.055) ** 2.4 : c / 12.92);
const encoded = (c) => (c > 0.0031308 ? 1.055 * c ** (1 / 2.4) - 0.055 : c * 12.92);

// Colours blend in the cube-rooted cone space of OKLab (Björn Ottosson). A straight line there is a
// straight line in OKLab, so brightness changes evenly on the way.
const CONES = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]];
const BACK = [[4.0767416621, -3.3077115913, 0.2309699292], [-1.2684380046, 2.6097574011, -0.3413193965], [-0.0041960863, -0.7034186147, 1.707614701]];
export const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
const toCones = (hex) => times(CONES, rgb(hex).map(linear)).map(Math.cbrt);
const fromCones = (v) => times(BACK, v.map((n) => n ** 3)).map((n) => encoded(clamp(n)));

/**
 * looks: [{ at: 0, top: '#…', haze: .4, sun: [.7, .2] }, …]. Every look has the same names.
 * Returns look(n): colours as [r, g, b] from 0 to 1, numbers and pairs as they are.
 */
export function createLooks(looks) {
  if (looks.length < 2) throw new Error('The dial needs two looks or more');
  const list = [...looks].sort((a, b) => a.at - b.at).map(({ at, ...rest }) => ({ at, parts: Object.entries(rest).map(([name, v]) => [name, typeof v === 'string', typeof v === 'string' ? toCones(v) : v]) }));
  return (n) => {
    const later = list.findIndex((look) => look.at > n);
    const b = later < 0 ? list.length - 1 : Math.max(later, 1);
    const [from, to] = [list[b - 1], list[b]];
    const t = clamp((n - from.at) / (to.at - from.at));
    const blend = (p, q) => p + (q - p) * t;
    return Object.fromEntries(from.parts.map(([name, colour, v], i) => {
      const w = to.parts[i][2];
      const mixed = Array.isArray(v) ? v.map((p, k) => blend(p, w[k])) : blend(v, w);
      return [name, colour ? fromCones(mixed) : mixed];
    }));
  };
}

const brightness = (c) => { const [r, g, b] = c.map(linear); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
/** The ink that reads best on the worst of these colours, and the contrast it has there. */
export function pickInk(behind, inks) {
  const grounds = behind.map(brightness);
  const scored = Object.entries(inks).map(([name, hex]) => {
    const mine = brightness(rgb(hex));
    return { name, ratio: Math.min(...grounds.map((g) => (Math.max(g, mine) + 0.05) / (Math.min(g, mine) + 0.05))) };
  });
  return scored.sort((a, b) => b.ratio - a.ratio)[0];
}

/** The number at a place on the page. It stands still inside a section and turns while a border crosses the middle of the screen. */
export const numberAt = (middle, band, first, borders) => borders.reduce((n, b) => n + (b.at - n) * ramp(clamp((middle - b.y) / band + 0.5)), first);

/**
 * The number nearest to n that is clear. Between a dark and a bright look no ink reads well, so the dial passes there and never rests.
 * The steps are the same for every n. So the goal stands still while somebody scrolls through such a place.
 */
export function nearest(n, clear) {
  if (clear(n)) return n;
  const k = Math.round(n * 200);
  for (let off = 0; off <= 200; off++) for (const at of [k - off, k + off]) if (at >= 0 && at <= 200 && clear(at / 200)) return at / 200;
  return n;
}

const memory = {
  get: () => { try { return sessionStorage.dial; } catch { return undefined; } },
  set: (n) => { try { sessionStorage.dial = n; } catch { /* storage is blocked: the next page starts at its own number */ } },
};

/**
 * sections  elements with data-at="0.4", in page order
 * behind    names of the colours that text can sit on
 * words     every colour that words have on the ground, for each ink
 * onChange  gets (look, number) at the start and on every change
 */
export function startDial({ looks, behind, inks, words, sections = document.querySelectorAll('[data-at]'), blend = 0.5, onChange }) {
  const lookAt = createLooks(looks);
  const root = document.documentElement;
  const theme = document.querySelector('meta[name="theme-color"]');
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const list = [...sections];
  let borders = [];
  let themed = 0;
  // True when the browser fades into this page: at first, and again when Back brings it out of the cache.
  let fades = arrived;
  let kept = false;
  // While a reload puts the scroll back, there is nothing to turn. Safari may do that a moment after "load".
  // So a scroll is the visitor's once they have touched something, and from a second after "load" on.
  let theirs = false;
  const visitor = () => { theirs = true; };
  for (const name of ['wheel', 'pointerdown', 'keydown']) addEventListener(name, visitor, { once: true, passive: true });
  const loaded = () => setTimeout(visitor, 1000);
  if (document.readyState === 'complete') loaded(); else addEventListener('load', loaded, { once: true });

  const grounds = (look) => behind.map((key) => look[key]);
  const inkOn = (look) => pickInk(grounds(look), inks).name;
  const clear = (n) => { const look = lookAt(n); return words[inkOn(look)].every((hex) => pickInk(grounds(look), { hex }).ratio >= 4.5); };
  const goal = () => nearest(numberAt(scrollY + innerHeight / 2, innerHeight * blend, Number(list[0].dataset.at), borders), clear);
  const measure = () => { borders = list.slice(1).map((el) => ({ y: el.getBoundingClientRect().top + scrollY, at: Number(el.dataset.at) })); };
  measure();
  // After a page change, start with the picture of the last page and turn from there.
  const needle = new Spring(Number((arrived ? memory.get() : undefined) ?? goal()), { response: 0.7, rest: 0.0004 });

  const show = () => {
    const look = lookAt(needle.value);
    const name = inkOn(look);
    if (root.dataset.ink !== name) root.dataset.ink = name;
    // Browser bars repaint for this one. Ten times a second is plenty.
    if (theme && (needle.resting || performance.now() - themed > 100)) {
      themed = performance.now();
      theme.content = `#${look[behind[0]].map((v) => Math.round(v * 255).toString(16).padStart(2, '0')).join('')}`;
    }
    onChange?.(look, needle.value);
  };
  const turn = (dt) => { needle.step(dt); show(); return !needle.resting; };
  const aim = () => {
    const to = goal();
    if (to === needle.goal) return;
    // The browser still shows the last page's picture. An ink that turns now would stand on the wrong ground.
    if (fades && !globalThis.handedOver) return;
    if (calm.matches || (!arrived && !theirs)) needle.jump(to); else needle.aim(to);
    run(turn);
  };
  show();
  aim();
  addEventListener('scroll', aim, { passive: true });
  addEventListener('handover', aim);
  addEventListener('pagehide', () => memory.set(needle.goal));
  // The browser kept this page with its old number, and the last page has turned the light since.
  // The number that page saved is not there at pageshow. It is at pagereveal, just before the first frame.
  addEventListener('pageshow', (e) => { kept = e.persisted; });
  addEventListener('pagereveal', (e) => {
    if (!kept || !e.viewTransition) return;
    fades = true;
    needle.jump(Number(memory.get() ?? needle.goal));
    show();
  });
  new ResizeObserver(() => { measure(); aim(); }).observe(document.body);
  return { get number() { return needle.value; } };
}
