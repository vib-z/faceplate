// The divider between two readers of one board. The board on the left has a real capture for every width,
// so while it is pulled the board lays itself out again in whole columns, and the JSON on the right wraps again.
import { run } from './loop.js';
import { follow } from './pull.js';
import { Spring, softLimit } from './spring.js';

const files = new Map();
/** One board at every width, and its JSON. It loads when somebody comes near it or chooses it. */
const load = (name) => {
  if (!files.has(name)) files.set(name, fetch(`boards/${name}.json`).then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); }).catch((e) => { files.delete(name); throw e; }));
  return files.get(name);
};
const near = (el) => new Promise((come) => { new IntersectionObserver(([e], eye) => { if (e.isIntersecting) { eye.disconnect(); come(); } }, { rootMargin: '150% 0px' }).observe(el); });

/** Everything listens from the start. What needs a file waits for it, or asks for it again. */
export function startDivider(split) {
  const show = split.parentElement;
  const [board, bar, says] = ['pre', '[role=separator]', 'output'].map((s) => show.querySelector(s));
  const json = split.querySelector('.right pre');
  const choices = [...show.querySelectorAll('[data-board]')];
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const left = split.querySelector('.left'), leave = () => left.removeAttribute('tabindex');
  // The board that is shown, and the one that was asked for last. The first one stands in the page.
  let [now, wanted] = [choices[0], choices[0]];
  let boards, least, most;
  const width = new Spring(0, { response: 0.55, damping: 0.3, rest: 0.05 });
  let [home, shown, ch, room, from] = [0, 0, 0, 0, 0];

  // What fits here: the other pane keeps a few columns on every screen.
  const limit = (cols) => Math.max(least, Math.min(most, room - 12, cols));
  function draw(again) {
    const cols = limit(Math.round(width.value));
    if (cols === shown && !again) return;
    shown = cols;
    board.innerHTML = boards[cols].join('\n');
    split.style.setProperty('--cols', cols);
    says.textContent = `${cols} columns`;
    bar.setAttribute('aria-valuenow', cols);
    bar.setAttribute('aria-valuetext', `${cols} columns`);
  }
  const swing = (dt) => { width.step(dt); draw(); return !width.resting; };
  function settle(cols) {
    home = limit(cols);
    if (calm.matches) { width.jump(home); draw(); } else { width.aim(home, 0); run(swing); }
  }
  function measure() {
    ch = board.querySelector('.ruler')?.offsetWidth / 10 || parseFloat(getComputedStyle(board).fontSize) * 0.6;
    room = Math.floor(split.clientWidth / ch);
    bar.setAttribute('aria-valuemin', least);
    bar.setAttribute('aria-valuemax', limit(most));
    home = limit(room > 100 ? 84 : 36);
    width.jump(home);
    draw();
  }
  /** The first file that arrives, of whichever board, brings the divider to life. */
  function begin(file) {
    boards = file.boards;
    const widths = Object.keys(boards).map(Number);
    [least, most] = [widths[0], widths.at(-1)];
    measure();
    let last = innerWidth;
    addEventListener('resize', () => { if (innerWidth !== last) { last = innerWidth; measure(); } });
    // Only now can it be used, so only now can Tab reach it.
    bar.tabIndex = 0;
    // Until now the board could be too wide for its half, and the keyboard had to reach it. Now it fits. Who stands on it stays.
    if (document.activeElement === left) left.addEventListener('blur', leave, { once: true }); else leave();
  }
  function change(button, file) {
    now = button;
    boards = file.boards;
    json.innerHTML = file.json;
    for (const b of choices) b.setAttribute('aria-pressed', b === button);
    left.setAttribute('aria-label', `The board as a person sees it: ${button.textContent}.`);
    const [you, they] = show.querySelectorAll('.readers dd');
    you.textContent = button.dataset.you;
    they.textContent = button.dataset.they;
    // The new board arrives narrow and swings out to its place, so both halves lay themselves out before your eyes.
    if (!calm.matches) width.jump(limit(home - 14));
    draw(true);
    settle(home);
  }
  /** Loads a board and shows it. Says whether the divider can be used then. */
  async function bring(button, swings = button !== now) {
    wanted = button;
    try {
      const file = await load(button.dataset.board);
      if (!boards && (button === wanted || button === now)) begin(file);
      // Somebody may have chosen another one while this one was on its way.
      if (button === wanted && swings) change(button, file);
    } catch {
      if (button === wanted) { wanted = now; says.textContent = 'It did not load'; }
    }
    return Boolean(boards);
  }
  // Nobody has asked for this one, so nothing is said if it fails.
  near(split).then(() => load(now.dataset.board)).then((file) => { if (!boards) begin(file); }, () => {});
  follow(bar, {
    // With no file yet there is nothing to pull. When it comes, the divider goes to the finger.
    start() { from = shown; split.dataset.held = ''; if (!boards) bring(wanted); },
    move(by) {
      if (!boards) return;
      from ||= shown;
      const wish = from + by / ch;
      const end = limit(wish);
      width.jump(end + softLimit(wish - end, 3));
      split.style.setProperty('--give', `${(softLimit(wish - end, 3) * ch).toFixed(1)}px`);
      draw();
    },
    // Let go, and it swings home through every width on the way.
    end() { delete split.dataset.held; split.style.setProperty('--give', '0px'); if (boards) settle(home); },
  });
  for (const button of choices) button.addEventListener('click', () => bring(button, true));
  bar.addEventListener('keydown', (e) => {
    const to = { ArrowLeft: home - 1, ArrowRight: home + 1, PageDown: home - 10, PageUp: home + 10, Home: least, End: most }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    home = limit(to);
    width.jump(home);
    draw();
  });
  for (const button of show.querySelectorAll('[data-by]')) button.addEventListener('click', async () => { if (boards || await bring(wanted)) settle(home + Number(button.dataset.by)); });
}
