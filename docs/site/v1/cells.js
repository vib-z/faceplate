// What the ground has to know about the page: where words stand, where the face goes, and what it looks at.
import { run } from './loop.js';
import { HUSHES, UNIT } from './picture.js';
import { asks, onSessions } from './sessions.js';
import { Spring } from './spring.js';

export function startCells(touch) {
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const hush = new Float32Array(HUSHES * 4);
  const face = new Float32Array(4);
  const eyes = new Float32Array(4);
  const mood = new Float32Array(4);
  const lids = ['billing', 'web'].map((name) => new Spring(asks(name) ? 1 : 0, { response: 0.5, damping: 1, rest: 0.01 }));
  const gaze = [0, 0].map(() => new Spring(0, { response: 0.35, damping: 0.9, rest: 0.02 }));
  const [stars, smile] = [0.5, 0.7].map((response) => new Spring(0, { response, damping: 1, rest: 0.01 }));
  const stands = [...document.querySelectorAll('[data-face]')];
  // There is one face, and it stands where the visitor is.
  const nearest = () => {
    const off = (el) => { const b = el.getBoundingClientRect(); return Math.abs(b.top + b.height / 2 - innerHeight / 2); };
    return stands.reduce((a, b) => (a && off(a) <= off(b) ? a : b), null);
  };
  const near = new Set();
  const watch = new IntersectionObserver((entries) => { for (const e of entries) e.isIntersecting ? near.add(e.target) : near.delete(e.target); touch(); });
  for (const el of document.querySelectorAll('[data-hush]')) watch.observe(el);

  function step(dt) {
    const busy = [...lids, ...gaze, stars, smile].filter((s) => !s.resting);
    for (const s of busy) s.step(dt);
    touch();
    return busy.length > 0;
  }
  onSessions(() => {
    lids.forEach((lid, i) => { const to = asks(['billing', 'web'][i]) ? 1 : 0; if (calm.matches) lid.jump(to); else lid.aim(to); });
    run(step);
  });
  /** The face looks at a point on the screen. */
  function look(x, y) {
    const stand = nearest();
    if (!stand || calm.matches) return;
    const box = stand.getBoundingClientRect();
    if (box.bottom < 0 || box.top > innerHeight) return;
    const to = [(x - box.left - box.width / 2) / (box.width * 0.6), (y - box.top - box.height / 2) / (box.height * 0.6)];
    gaze.forEach((s, i) => s.aim(Math.max(-1, Math.min(1, to[i]))));
    run(step);
  }
  addEventListener('pointermove', (e) => look(e.clientX, e.clientY), { passive: true });
  addEventListener('pointerdown', (e) => look(e.clientX, e.clientY), { passive: true });
  addEventListener('focusin', (e) => { if (e.target !== document.body) { const b = e.target.getBoundingClientRect(); look(b.left + b.width / 2, b.top + b.height / 2); } });
  addEventListener('scroll', touch, { passive: true });

  /** The eyes turn into stars, and the mouth smiles. */
  feed.like = (near, done) => {
    for (const [spring, to] of [[stars, near || done], [smile, done]]) if (calm.matches) spring.jump(Number(to)); else spring.aim(Number(to));
    run(step);
  };
  return feed;

  function feed() {
    hush.fill(-99);
    let i = 0;
    for (const el of near) {
      if (i === HUSHES) break;
      // ScrollCraft fades cues. The cells come back when the words have gone.
      const cue = el.closest('[data-sc-cue]');
      if (cue && getComputedStyle(cue).opacity < 0.04) continue;
      const b = el.getBoundingClientRect();
      hush.set([b.left / UNIT, b.top / UNIT, b.right / UNIT, b.bottom / UNIT], 4 * i++);
    }
    face[3] = 0;
    const stand = nearest();
    // At the second place it is awake: it wants something else there.
    const second = stand && stand !== stands[0];
    if (stand) {
      const b = stand.getBoundingClientRect();
      const grain = Math.max(1, Math.floor(Math.min(b.width, b.height) / 32 / UNIT));
      const at = (start, room) => Math.round((start + (room - grain * 32 * UNIT) / 2) / UNIT);
      face.set([at(b.left, b.width), at(b.top, b.height), grain, b.bottom > -200 && b.top < innerHeight + 200 ? 1 : 0]);
    }
    eyes.set([second ? 1 : lids[0].value, second ? 1 : lids[1].value, gaze[0].value, gaze[1].value]);
    mood.set(second ? [stars.value, smile.value] : [0, 0]);
    return { hush, face, eyes, mood };
  }
}
