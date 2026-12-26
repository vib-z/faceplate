// The boards. All their names are in the page. This turns each name into a button, and adds the face that shows a board:
// its white eye is yours, its cyan eye is your AI's, and the board is its mouth.
import { LOOK } from './faces.js';

const FIRST = 'sales';

export function boards(section, calm) {
  const map = section.querySelector('.map'), entries = [...map.querySelectorAll('[data-id]')];
  const face = document.createElement('div');
  face.className = 'face';
  face.innerHTML = `<div class="eyes" role="group" aria-label="The two sides of this board">
    <button class="eye" type="button" data-side="you">${LOOK}<span>You see</span></button><button class="eye" type="button" data-side="ai">${LOOK}<span>Your AI reads</span></button></div>
  <div class="mouth"><div class="lip"><h3 tabindex="-1"></h3><p></p></div><div class="slab"><div class="front" role="img"></div><div class="back"></div></div><button class="lip all" type="button"><span>All 36 boards</span></button></div>
  <p class="heard" role="status"></p>`;
  map.after(face);
  const $ = q => face.querySelector(q), front = $('.front'), back = $('.back'), slab = $('.slab'), eyes = [...face.querySelectorAll('.eye')];
  const [upper, lower] = face.querySelectorAll('.lip'), name = $('h3'), line = $('.lip p');
  const css = v => getComputedStyle(face).getPropertyValue(v).trim();

  const files = {}; // size: a promise of all its boards
  const load = size => files[size] ??= fetch(`boards/${size}.json`).then(r => r.ok ? r.json() : Promise.reject(new Error(r.status))).catch(e => { delete files[size]; throw e; });
  let now = entries.find(e => e.dataset.id === FIRST), shown, busy = 0;

  // Turns the board over, one row after another. The wave starts at the row the reader pressed.
  function turn(side, from = 0) {
    for (const s of [front, back]) s.querySelectorAll('.r').forEach((r, i) => r.style.setProperty('--d', Math.abs(i - from)));
    slab.classList.remove('hand'); busy = performance.now() + 1000;
    face.dataset.side = side;
    for (const e of eyes) e.setAttribute('aria-pressed', e.dataset.side === side);
  }

  function tell() {
    const [title, says] = ['.pick', 'dd'].map(q => now.querySelector(q).textContent);
    name.textContent = title; line.textContent = says;
    front.setAttribute('aria-label', `${title}, as a picture. ${says}`);
  }

  async function draw() {
    const size = css('--size'), id = now.dataset.id, [lines, panels] = (await load(size))[id];
    if (now.dataset.id !== id) return; // the reader has already picked another
    tell();
    // Both sides get the same number of rows, and so does every board. So nothing on the page moves when a board turns or another one comes.
    const row = html => `<span class="r">${html || ' '}</span>`, rows = Math.max(css('--rows'), lines.length, panels.flat().length), fill = n => row('').repeat(rows - n);
    front.innerHTML = lines.map(row).join('') + fill(lines.length);
    back.innerHTML = panels.map(p => `<p>${p.map(row).join('')}</p>`).join('') + `<p aria-hidden="true">${fill(panels.flat().length)}</p>`;
    shown = id + size;
  }

  // The mouth shuts on one board and opens on the next. The lips meet in the middle.
  function chew(open) {
    const half = slab.offsetHeight / 2, shut = [{ clipPath: 'inset(50% 0)' }, { transform: `translateY(${half}px)` }, { transform: `translateY(${-half}px)` }], wide = [{ clipPath: 'inset(0)' }, { transform: 'none' }, { transform: 'none' }];
    return Promise.all([slab, upper, lower].map((el, i) => el.animate(open ? [shut[i], wide[i]] : [wide[i], shut[i]], open ? { duration: 300, easing: 'cubic-bezier(.3, 1.35, .5, 1)' } : { duration: 130, easing: 'ease-in', fill: 'forwards' }).finished.catch(() => {})));
  }
  async function pick(entry, byReader) {
    now = entry;
    map.querySelector('[aria-current]')?.removeAttribute('aria-current');
    entry.querySelector('.pick').setAttribute('aria-current', 'true');
    const moves = byReader && !calm.matches;
    try {
      await Promise.all([load(css('--size')), moves && chew(false)]);
      if (now !== entry) return;
      await draw(); turn('you');
      if (byReader) $('.heard').textContent = `${name.textContent}. ${line.textContent}`;
    } catch { // no connection
      tell(); front.innerHTML = back.innerHTML = ''; shown = 0;
      line.textContent = $('.heard').textContent = 'This one did not load. Press its name again.';
    } finally { for (const el of [slab, upper, lower]) for (const a of el.getAnimations()) a.cancel(); }
    if (moves) chew(true);
  }

  const smooth = () => calm.matches ? 'auto' : 'smooth';
  entries.forEach((e, i) => {
    const dt = e.querySelector('dt'), dd = e.querySelector('dd'), b = document.createElement('button');
    b.type = 'button'; b.className = 'pick'; b.textContent = dt.textContent;
    dd.id = `line-${i}`; b.setAttribute('aria-describedby', dd.id); dd.hidden = true;
    dt.replaceChildren(b);
    b.addEventListener('click', () => {
      if (e === now && shown) turn(other()); else pick(e, true);
      // The page brings the whole board into view. Where it stands under the names, the reader's place moves down with it.
      const { top, bottom } = face.getBoundingClientRect();
      if (top > map.getBoundingClientRect().bottom - 1) name.focus({ preventScroll: true });
      if (top < 0 || bottom > innerHeight) face.scrollIntoView({ behavior: smooth() });
    });
  });
  // In the list of names, the arrow keys go up and down, and a letter jumps to the next name that starts with it.
  map.addEventListener('keydown', e => {
    const i = entries.findIndex(x => x.contains(e.target)), step = { ArrowDown: 1, ArrowUp: -1 }[e.key], n = entries.length;
    if (i < 0 || e.ctrlKey || e.metaKey || e.altKey || !(step || /^\S$/.test(e.key))) return;
    const to = step ? entries[(i + step + n) % n] : [...entries, ...entries].slice(i + 1).find(x => x.textContent.toLowerCase().startsWith(e.key.toLowerCase()));
    if (to) { e.preventDefault(); to.querySelector('.pick').focus(); }
  });

  for (const e of eyes) e.addEventListener('click', () => turn(e.dataset.side));
  const other = () => face.dataset.side === 'you' ? 'ai' : 'you', rowAt = e => (e.clientY - front.getBoundingClientRect().top) / front.offsetHeight * front.childElementCount;
  slab.addEventListener('click', e => turn(other(), Math.floor(rowAt(e))));
  // The rows lean under a mouse, like grass under a hand.
  const lean = at => { if (performance.now() < busy) return; slab.classList.add('hand'); for (const s of [front, back]) s.querySelectorAll('.r').forEach((r, i) => r.style.setProperty('--lean', Math.max(0, 1 - Math.abs(i + .5 - at) / 3).toFixed(2))); };
  slab.addEventListener('pointermove', e => e.pointerType === 'mouse' && !calm.matches && lean(rowAt(e)));
  slab.addEventListener('pointerleave', () => lean(-9));
  $('.all').addEventListener('click', () => { now.querySelector('.pick').focus({ preventScroll: true }); map.scrollIntoView({ behavior: smooth() }); });

  // The drawings are fetched when the reader comes near, and again when the window asks for another size.
  tell(); turn('you');
  new IntersectionObserver((seen, watch) => { if (seen.some(e => e.isIntersecting)) { watch.disconnect(); if (!map.querySelector('[aria-current]')) pick(now); } } /* a quick reader may have picked one already */, { rootMargin: '1200px' }).observe(section);
  new ResizeObserver(() => { if (shown && !shown.endsWith(css('--size'))) { shown = 0; draw().then(() => turn(face.dataset.side)); } }).observe(face);
}
