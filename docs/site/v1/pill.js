// The status in the bar opens downwards into cards. They lie in a drawer below the plate, and one shape, cut out
// of a box that never changes size, says how far the drawer is out. So the browser lays nothing out while it moves.
import { run } from './loop.js';
import { follow, outcome } from './pull.js';
import { Spring, softLimit } from './spring.js';

/** The visitor comes first, then a notice, then the section in view. With no wish left the pill is closed. */
export const decide = ({ visitor, notice, page }) => visitor ?? notice ?? page ?? 'closed';

const HOVER_MS = 120;
const LEAVE_MS = 280;
/** Room beside the bar for a drawer that is pulled past its end. */
const SPARE = 60;

/** first() names the card that the status opens with. The card "menu" has a key of its own. */
export function startPill(root, { first }) {
  const [skin, bar, button, menuKey, drawer, said] = ['.pill-skin', '.pill-bar', '.asks', '.menu-key', '.drawer', '[role=status]'].map((s) => root.querySelector(s));
  const cards = [...root.querySelectorAll('.pill-card')];
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const wishes = { visitor: null, notice: null, page: null };
  const body = { response: 0.42, damping: 0.8 };
  const place = new Spring(0, body);
  const height = new Spring(0, body);
  const shift = new Spring(0, { response: 0.34, damping: 0.5 });
  let size = null;
  let held = false;
  let hover = 0;
  const stay = () => { clearTimeout(hover); hover = 0; };
  let mouse = null;
  let quiet = 0;
  let hoveredAt = -1e9;

  const current = () => decide(wishes);
  function cut() {
    // Never smaller than the bar, though the spring swings past it: a mouse on the edge would leave and come back.
    const h = Math.max(height.value, size.bar[1]);
    skin.style.clipPath = `inset(0px ${-SPARE}px ${(size.skin[1] - h).toFixed(2)}px ${-SPARE}px round 0px)`;
    // Shut, it is hidden: the cut runs along the edge of the plate, and a row of the drawer would shine through.
    drawer.style.visibility = h - size.bar[1] < 0.5 ? '' : 'visible';
    drawer.style.translate = `${(place.value + shift.value).toFixed(2)}px`;
  }
  function move(dt) {
    const busy = [place, height, held ? null : shift].filter((s) => s && !s.resting);
    for (const s of busy) s.step(dt);
    cut();
    return busy.length > 0;
  }
  function refresh() {
    if (!size) return;
    const card = current();
    const open = size.cards[card];
    if (!open) hoveredAt = -1e9;
    root.dataset.card = card;
    button.setAttribute('aria-expanded', String(Boolean(open) && card !== 'menu'));
    menuKey.setAttribute('aria-expanded', String(card === 'menu'));
    const had = cards.find((c) => c.contains(document.activeElement));
    for (const c of cards) {
      c.inert = c.dataset.card !== card;
      c.toggleAttribute('data-on', !c.inert);
    }
    // The card with the focus has gone. Without this the focus would fall back to the page.
    if (had?.inert) (had.dataset.card === 'menu' && menuKey.offsetWidth ? menuKey : button).focus({ preventScroll: true });
    // The cards hang below the status, the menu below its key. Who opens a closed drawer finds it in its place.
    const last = size.bar[0] - size.drawer;
    const under = card === 'menu' ? last : Math.max(0, Math.min(last, size.button[0] + size.button[1] / 2 - size.drawer / 2));
    if (open) { if (height.value > size.bar[1] + 1) place.aim(under); else place.jump(under); }
    height.aim(size.bar[1] + (open?.[1] ?? 0));
    if (calm.matches) for (const s of [place, height, shift]) s.jump(s.goal);
    run(move);
  }
  function wish(who, card) {
    wishes[who] = card;
    refresh();
  }
  /** Whoever closes the pill is done with all that it shows. Only something new opens it again. */
  function close() {
    stay();
    Object.assign(wishes, { visitor: null, notice: null, page: null });
    refresh();
  }
  function measure() {
    const first = !size;
    const box = (el) => [el.offsetWidth, el.offsetHeight];
    size = { bar: box(bar), skin: box(skin), drawer: drawer.offsetWidth, button: [button.offsetLeft, button.offsetWidth], cards: Object.fromEntries(cards.map((c) => [c.dataset.card, box(c)])) };
    refresh();
    if (first) { height.jump(height.goal); cut(); }
  }

  root.dataset.live = '';
  measure();
  const sizes = new ResizeObserver(measure);
  for (const el of [bar, skin, button, ...cards]) sizes.observe(el);

  const asked = () => !['closed', 'menu'].includes(current());
  const open = () => wish('visitor', asked() ? current() : first());
  const hovered = () => {
    // The card under the mouse may have closed since, and then the mouse lies far below the bar.
    if (!inside()) return;
    if (current() === 'closed') hoveredAt = performance.now();
    // A card that the page opened stays the page's, also under a mouse that came to press it. So it closes when its section goes.
    if (current() !== 'menu' && (wishes.notice || !wishes.page)) open();
  };
  // The browser tells what the mouse did before it draws a frame. A busy page may run a timer first, so this waits for that frame too.
  const later = (ms, then) => {
    stay();
    const mine = setTimeout(() => requestAnimationFrame(() => { if (hover === mine) then(); }), ms);
    hover = mine;
  };
  // A menu was opened by a press, and a press closes it.
  const gone = () => { if (current() !== 'menu' && !root.querySelector(':focus-visible')) wish('visitor', null); };
  // Is the mouse on the status or in the drawer? The place that counts is the one at rest: a press may bring a smaller card,
  // and then the mouse is outside and has not left. The links next to the status open nothing.
  const inside = () => {
    if (!mouse) return false;
    const { left, top } = skin.getBoundingClientRect();
    const [x, y] = [mouse[0] - left, mouse[1] - top];
    const [from, wide] = y <= size.bar[1] ? size.button : [place.goal, size.drawer];
    return x >= from && x <= from + wide && y <= height.goal;
  };
  // Not on pointerenter: the browser sends that one for a mouse that rests, too, after Back or when a card opens below it.
  skin.addEventListener('pointermove', (e) => {
    if (e.pointerType !== 'mouse' || held) return;
    const was = inside();
    mouse = [e.clientX, e.clientY];
    if (was !== inside()) later(...(was ? [LEAVE_MS, gone] : [HOVER_MS, hovered]));
  });
  skin.addEventListener('pointerleave', (e) => {
    const left = inside() && e.pointerType === 'mouse' && !held;
    mouse = null;
    if (left) later(LEAVE_MS, gone);
  });
  button.addEventListener('click', (e) => {
    // Hovering opened it a moment ago, and this click meant the same thing. A busy page hears of it late, the event knows when it was.
    if (e.timeStamp - hoveredAt < 500) return;
    stay();
    if (asked()) close(); else open();
  });
  // Safari gives a pressed button no focus, and Escape has to lead back to it.
  menuKey.addEventListener('click', () => { stay(); menuKey.focus({ preventScroll: true }); if (current() === 'menu') close(); else wish('visitor', 'menu'); });
  // A choice closes the menu. Safari gives a pressed link no focus, so none leaves here either.
  root.querySelector('#pill-menu').addEventListener('click', (e) => { if (e.target.closest('a')) close(); });
  // The cards come after the whole bar in the page, but for the keyboard they come after the status that opens them.
  // Safari's Tab for buttons is Option+Tab, so Alt does not matter.
  root.addEventListener('keydown', (e) => {
    if (e.key !== 'Tab' || e.ctrlKey || e.metaKey || !asked()) return;
    const stops = [...cards.find((c) => c.dataset.card === current()).querySelectorAll('a, button')].filter((b) => b.checkVisibility());
    const at = stops.indexOf(e.target);
    const to = e.shiftKey ? at === 0 && button : e.target === button && stops[0];
    if (to) { e.preventDefault(); to.focus({ preventScroll: true }); }
    // Past the end, or from what comes after the status, the card closes. From the status the browser finds the next one itself.
    else if (!e.shiftKey && (at === stops.length - 1 || at < 0 && button.compareDocumentPosition(e.target) & Node.DOCUMENT_POSITION_FOLLOWING)) {
      if (at >= 0) button.focus({ preventScroll: true });
      close();
    }
  });
  root.addEventListener('keydown', (e) => {
    // A key held a little too long is still one press.
    if (e.repeat && e.key === 'Enter') e.preventDefault();
  });
  // On the document, because a mouse opens a card while the focus is somewhere on the page. A search field and a dialog have their own Escape.
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || e.target.closest('input') || document.querySelector(':modal')) return;
    // It ends a pull as well, and letting go means nothing then.
    if (held) { held = false; shift.aim(0); }
    close();
  });
  root.addEventListener('focusout', (e) => { if (e.relatedTarget && !root.contains(e.relatedTarget)) wish('visitor', null); });
  // Back can bring this page back as it was. The visitor left the pill when they left the page.
  addEventListener('pagehide', () => { stay(); mouse = null; wish('visitor', null); });
  document.addEventListener('pointerdown', (e) => { if (wishes.visitor && !skin.contains(e.target)) wish('visitor', null); });

  // What a pull brings, a press brings too. The focus goes on in the same direction, so Enter goes through the row.
  root.addEventListener('click', ({ target }) => {
    const pressed = target.closest('[data-to]');
    if (!pressed) return;
    const here = document.activeElement === pressed;
    stay();
    wish('visitor', pressed.dataset.to);
    const ways = [...root.querySelectorAll('[data-on] [data-to]')];
    if (here) (ways.find((b) => b.className === pressed.className) ?? ways[0]).focus({ preventScroll: true });
  });
  const turns = cards.filter((c) => 'swipe' in c.dataset).map((c) => c.dataset.card);
  const next = (by) => (current() === 'menu' ? undefined : turns[turns.indexOf(current()) + (by < 0 ? 1 : -1)]);
  follow(skin, {
    start() { held = true; stay(); },
    move(by) { if (!held) return; shift.jump(softLimit(by, next(by) ? 38 : 14)); run(move); },
    end({ by, speed }) {
      if (!held) return;
      held = false;
      const way = outcome(by, speed);
      const to = way && next(way);
      shift.aim(0, Math.max(-700, Math.min(700, speed * 0.4)));
      // The visitor may have let go outside the card that comes.
      if (to) { mouse = null; wish('visitor', to); } else run(move);
    },
  });

  return {
    /** The key of the menu has gone, and nobody could close it. So it goes with its key, not slowly after it. */
    unfit() {
      if (current() !== 'menu') return;
      close();
      for (const s of [place, height, shift]) s.jump(s.goal);
      cut();
    },
    /** What the section in view wants to show, or null. Call it only when that changes: it opens a pill that was closed. */
    page(card) { wish('page', card); },
    /** The visitor did something in or outside the pill that leads to this card, if they have it open. Says the text either way. */
    turn(card, text) {
      said.textContent = text;
      if (current() !== 'closed') wish(wishes.visitor ? 'visitor' : 'page', card);
    },
    /** Shows a card for a moment and says it to screen readers. Not while the visitor is using the pill. */
    notice(card, text, seconds = 4) {
      if (wishes.visitor) return false;
      said.textContent = text;
      wish('notice', card);
      clearTimeout(quiet);
      quiet = setTimeout(() => wish('notice', null), seconds * 1000);
      return true;
    },
  };
}
