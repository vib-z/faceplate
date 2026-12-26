// The bar. It knows where the reader is, and on a smaller screen it opens into a menu.
export function bar() {
  const root = document.documentElement, head = document.querySelector('.bar'), more = head.querySelector('.more'), word = more.querySelector('span'), menu = head.querySelector('.places');
  const links = [...head.querySelectorAll('a[href^="#"]:not(.name)')], $ = id => document.getElementById(id), star = $('star');
  
  // On a smaller screen the places are in the menu. So of all their faces the bar shows one: where the reader is. It comes down beside the way in.
  const now = document.createElement('a');
  now.className = 'here';
  now.innerHTML = '<i></i><span></span>';
  head.querySelector('.get').before(now);
  let was = '', turn;
  function show(here) {
    if (here === was) return;
    was = here;
    clearTimeout(turn);
    now.removeAttribute('aria-current');
    const place = [...menu.querySelectorAll('a[href^="#"]:not(.get)')].find(a => a.hash === here);
    if (place) turn = setTimeout(() => { now.href = here; now.querySelector('span').textContent = place.textContent; now.setAttribute('aria-current', 'true'); }, 160); // the last face has gone up by now
  }

  // Where is the reader? In the last place whose start has come above a line on the screen. The star at the end is no place in the bar, so there every face sleeps.
  // It asks the document each time: the live edition moves the start of one of them.
  let due = 0;
  function look() {
    due = 0;
    const line = innerHeight * LINE, passed = el => el.getBoundingClientRect().top <= line;
    const here = passed(star) ? '' : links.map(a => a.hash).filter(hash => passed($(hash.slice(1)))).pop();
    for (const a of links) if (a.hash === here) a.setAttribute('aria-current', 'true'); else a.removeAttribute('aria-current');
    show(here ?? '');
    root.classList.toggle('past', scrollY > innerHeight * .3);
  }
  const soon = () => { due ||= requestAnimationFrame(look); };
  addEventListener('scroll', soon, { passive: true });
  new ResizeObserver(soon).observe(document.body);

  function open(yes, back = true) {
    if (yes === root.classList.contains('open')) return;
    root.classList.toggle('open', yes);
    more.setAttribute('aria-expanded', yes);
    word.textContent = yes ? 'Close' : 'Menu';
    for (const el of document.querySelectorAll('main, footer')) el.inert = yes;
    if (yes) menu.querySelector('a').focus({ preventScroll: true }); else if (back) more.focus({ preventScroll: true });
  }
  more.addEventListener('click', () => open(!root.classList.contains('open')));

  // While it is open, the keyboard stays inside it. Escape closes it.
  addEventListener('keydown', e => {
    if (!root.classList.contains('open')) return;
    if (e.key === 'Escape') open(false);
    if (e.key !== 'Tab') return;
    const all = [...head.querySelectorAll('a, button')].filter(a => a.checkVisibility({ visibilityProperty: true })), end = e.shiftKey ? all[0] : all.at(-1);
    if (e.target === end) { e.preventDefault(); all.at(e.shiftKey ? -1 : 0).focus(); }
  });
  // A place is a plain link. The browser goes there, and the keyboard and the screen reader go to its heading.
  head.addEventListener('click', e => {
    const a = e.target.closest('a[href^="#"]');
    if (!a || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    open(false, false);
    setTimeout(() => document.querySelector(a.hash === '#safety' ? '#p-safe .big' : `${a.hash} .big`).focus({ preventScroll: true }));
  });
  // The browser's Back goes to another place on this page. The menu closes, and the keyboard is on its button again.
  addEventListener('popstate', () => open(false));
  // A turned phone, a wider window, or a page that comes back from another one: the menu is closed.
  let width = root.clientWidth;
  addEventListener('resize', () => { if (root.clientWidth !== width) { width = root.clientWidth; open(false, false); } });
  for (const type of ['pagehide', 'pageshow']) addEventListener(type, () => open(false, false));
  look();
}
export const LINE = .4; // how far down the screen, as a share of its height, a place has to come before the reader is there
