import { makeWorld } from './world.js';
import { cues, skyAt, flight, flight2 } from './score.js';
import { LINE } from '../bar.js';

const clamp = (x, a = 0, b = 1) => x < a ? a : x > b ? b : x;
const WIPE = .32; // seconds for one colour to replace another
const FIELD = ['#0a0a0a', '#fcfcfc', '#42d6e8', '#ff5512'];

// Runs the live edition: one canvas, drawn only while something is happening.
export function start({ canvas, gl }) {
  const $ = id => document.getElementById(id);
  let world = makeWorld(gl);
  const acts = [['flight', flight], ['flight2', flight2]].map(([id, score]) => {
    const el = $(id), stage = el.querySelector('.stage');
    for (const [name, [from, to]] of Object.entries(cues[id])) {
      const say = stage.querySelector(`[data-pic="${name}"] .say`);
      say.dataset.scCue = `${from} ${to} 0 0`;
      say.dataset.scRise = '0';
    }
    return { id, el, stage, score, box: {}, pos: 0 };
  });
  // The page is sixteen screens long at most, so the pinned parts share what the plain ones leave.
  const plain = [...document.querySelectorAll('main > section:not(.flight), .foot')].reduce((sum, el) => sum + el.offsetHeight, 0) / innerHeight;
  const room = Math.max(6.3, Math.min(8.6, 15.6 - plain));
  acts.forEach((a, i) => { a.el.dataset.scSpan = (room * [.49, .51][i]).toFixed(2); });
  const engine = ScrollCraft.mount(document.body);
  canvas.className = 'world';
  canvas.setAttribute('aria-hidden', 'true');
  canvas.style.visibility = 'hidden'; // an empty canvas is black, so nobody sees it before its first picture
  acts[0].stage.prepend(canvas);
  // The bar's link to the words on safety needs a spot that scrolls with the page, and here those words stand still. So its anchor moves out of them.
  const safety = $('safety');
  acts[1].el.append(safety);

  let dpr = Math.min(devicePixelRatio || 1, 2);
  let w = 0, h = 0, H = 0, wide = false, low = false, act = acts[0];
  let raf = 0, last = 0, t = 0, born = 0, input = -9, slow = 0;
  let pointer = [0, 0], point = [0, 0], hand = 0, moved = -9, tap = { at: -9, x: 0, y: 0 }, bigBlink = -9;
  const gaze = [0, 0];
  const colour = {}; // which colour each field shows, and since when

  function measure() {
    w = canvas.clientWidth; H = canvas.clientHeight;
    const css = getComputedStyle(document.documentElement);
    const bar = document.querySelector('.bar').offsetHeight + 6;
    [wide, low] = ['--beside', '--low'].map(name => css.getPropertyValue(name).trim() === '1');
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(H * dpr);
    for (const a of acts) {
      h = a.stage.offsetHeight;
      const top = a.stage.getBoundingClientRect(), r = a.el.getBoundingClientRect();
      a.top = r.top + scrollY; a.travel = r.height - h;
      for (const name in cues[a.id]) {
        const say = a.stage.querySelector(`[data-pic="${name}"] .say`).getBoundingClientRect();
        // Beside the words a picture has the whole height under the bar.
        const x = wide ? say.right - top.left + w * .015 : 0, y = wide ? bar : say.bottom - top.top + 10;
        a.box[name] = { x, y, w: w - x, h: h - y, in: w - x - (wide ? say.left - top.left : 0) }; // in: as far as the page's own margin
      }
    }
    // It passes the bar's line when the words come on, and a link to it lands in the middle of their time.
    const { top, travel } = acts[1], [from, to] = cues.flight2.safe, line = innerHeight * LINE;
    safety.style.top = `${travel * from + line}px`; safety.style.scrollMarginTop = `${line - travel * (to - from) / 2}px`;
    if (born && !gl.isContextLost()) { cancelAnimationFrame(raf); draw(last * 1000); } // a new size empties the canvas, so fill it at once
    wake();
  }

  // A colour that changes in one quick downward wipe.
  function wipe(name, to, now) {
    const c = colour[name] ??= { from: to, to, at: -9 };
    if (c.to !== to) { c.from = c.to; c.to = to; c.at = now; }
    const k = clamp((now - c.at) / WIPE);
    return { pair: [c.from, c.to], k: k < 1 ? k * k * (3 - 2 * k) : 1, busy: k < 1 };
  }

  function draw(ms) {
    raf = 0;
    const now = ms / 1000, dt = Math.min(.05, now - last);
    last = now;
    if (!world.ready()) return wake();
    if (!born) { born = now; input = now; }

    // If this screen cannot keep up, draw fewer pixels rather than fewer frames.
    slow = dt > .024 ? slow + 1 : Math.max(0, slow - 1);
    if (slow > 24 && dpr > 1) { dpr = Math.max(1, dpr * .75); slow = 0; canvas.width = Math.round(w * dpr); canvas.height = Math.round(H * dpr); }

    // Whichever pinned part is on the screen owns the canvas.
    const y = scrollY;
    const shown = acts.find(a => y < a.top + a.travel + h && y + H > a.top);
    if (!shown) return;
    if (act !== shown) { act = shown; act.stage.prepend(canvas); act.pos = clamp((y - act.top) / act.travel); }

    // Progress comes from the stage's own height, so a phone's address bar cannot move it.
    const goal = clamp((y - act.top) / act.travel), gap = goal - act.pos;
    act.pos = Math.abs(gap) * act.travel > h * 1.3 || Math.abs(gap) < 1e-5 ? goal : act.pos + gap * (1 - Math.exp(-dt * 11));

    const awake = clamp((input + 4.2 - now) / 1.4);
    t += dt * awake;
    const near = now - moved < 1.6 ? 1 : 0;
    hand += (near - hand) * (1 - Math.exp(-dt * 6));
    if (Math.abs(near - hand) < .004) hand = near;
    for (const i of [0, 1]) point[i] += (pointer[i] - point[i]) * (1 - Math.exp(-dt * 14));

    const p = act.pos, live = engine.acts.find(a => a.el === act.el).p;
    const sky = wipe('sky-' + act.id, skyAt(act.id, live), now);
    const px = [(point[0] + 1) / 2 * w, (1 - point[1]) / 2 * h];
    const ground = look => {
      const dx = px[0] - look.to[0], dy = (look.over ? h - px[1] : px[1]) - look.to[1];
      const d = [0, 1, 2].map(i => look.x[i] * dx - look.y[i] * dy - look.z[i] * look.f);
      const k = (.4 - look.eye[1]) / d[1];
      return k > 0 && k < 50 ? [look.eye[0] + d[0] * k, look.eye[2] + d[2] * k] : [-99, -99];
    };
    const enter = clamp((now - born) / 1.5), since = now - tap.at;
    const pulse = (now - bigBlink) / .5;

    const v = {
      w, h, H, wide, low, box: act.box, t, awake, enter, hand, point,
      sky: sky.pair, wipe: Math.round(sky.k * canvas.height) * (sky.busy ? 1 : 0) || (sky.busy ? 0 : canvas.height),
      rim: sky.pair[1] === 1 ? 2 : 1,
      blink: awake > .3 && t % 3.4 > 3.28 ? 1 : 0,
      hop: Math.abs(Math.sin(t * 5.2)) * awake, bob: Math.abs(Math.sin(t * 9)) * .03 * awake,
      bigLid: pulse > 0 && pulse < 1 ? Math.min(1, Math.sin(pulse * Math.PI) * 1.6) : 0,
      // Where an eye looks: at the reader's hand if it moves, else straight out.
      eye(look, at) {
        const [x, y] = look ? look.seen(at) : at;
        const dx = px[0] - x, dy = y - px[1], l = Math.hypot(dx, dy) || 1, k = Math.min(1, l / 140) * hand;
        return [dx / l * k, dy / l * k];
      },
      // The big face's eyes rest on whole cells, so no plate ever stops half turned.
      big(script) {
        const to = [script[0] + (point[0] * 3 - script[0]) * hand, script[1] + (-point[1] * 5 - script[1]) * hand];
        for (const i of [0, 1]) {
          const goal = Math.round(to[i]);
          gaze[i] += (goal - gaze[i]) * (1 - Math.exp(-dt * 9));
          if (Math.abs(goal - gaze[i]) < .02) gaze[i] = goal;
        }
        return gaze;
      },
      poke: look => [...ground(look), hand, 0],
      ring: look => since < 1.6 ? [tap.x, tap.y, since * 16, Math.exp(-since * 2.6)] : [-99, -99, 0, 0],
    };
    if (act.blinkAt !== undefined && (p - act.blinkAt) * (act.was - act.blinkAt) < 0) bigBlink = now;
    act.was = p;

    const shot = act.score(p, v);
    if (tap.fresh) { [tap.x, tap.y] = ground(shot.look); tap.fresh = false; }
    world.draw({ width: canvas.width, height: canvas.height, vp: shot.look.vp, ...shot });
    canvas.style.visibility = '';

    if (awake > 0 || act.pos !== goal || sky.busy) wake(false);
  }

  function wake(byReader = true) {
    if (byReader) input = performance.now() / 1000;
    if (!raf) { if (byReader && performance.now() / 1000 - last > .1) last = performance.now() / 1000; raf = requestAnimationFrame(draw); }
  }
  const at = (x, y) => { pointer = [x / w * 2 - 1, 1 - y / h * 2]; moved = performance.now() / 1000; wake(); };
  acts[0].blinkAt = .664; acts[1].blinkAt = .84;

  // Tab can reach a link before its words are on the screen, so take the reader to them.
  for (const a of acts) a.stage.addEventListener('focusin', e => {
    const [from, to] = cues[a.id][e.target.closest('.part').dataset.pic], p = (scrollY - a.top) / a.travel;
    if (p < from || p > to) requestAnimationFrame(() => scrollTo(0, a.top + a.travel * (from + to) / 2));
  });
  addEventListener('scroll', () => wake(), { passive: true });
  addEventListener('scroll', () => document.documentElement.classList.add('moved'), { passive: true, once: true });
  addEventListener('pointermove', e => e.pointerType === 'mouse' && at(e.clientX, e.clientY), { passive: true });
  for (const type of ['touchstart', 'touchmove']) addEventListener(type, e => at(e.touches[0].clientX, e.touches[0].clientY), { passive: true });
  canvas.addEventListener('click', e => { at(e.clientX, e.clientY); point = [...pointer]; tap = { at: performance.now() / 1000, fresh: true, x: -99, y: -99 }; bigBlink = tap.at; });
  // A phone may take the picture away for a while. The words then stand on the plain colour they were made for.
  canvas.addEventListener('webglcontextlost', e => { e.preventDefault(); cancelAnimationFrame(raf); raf = 1; canvas.style.visibility = 'hidden'; act.stage.style.background = FIELD[colour['sky-' + act.id]?.to ?? 2]; });
  canvas.addEventListener('webglcontextrestored', () => { world = makeWorld(gl); raf = 0; wake(); });
  document.addEventListener('visibilitychange', () => document.hidden || wake());
  new ResizeObserver(measure).observe(canvas);
  document.fonts.ready.then(measure);
}
