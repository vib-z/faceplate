// The links to the sections: where they stand, which one is lit, and what a press does. The jump itself is the browser's.
const page = document.documentElement;

/** root is the bar with its cards. fallback takes the focus when its element is not to be seen any more. wide() hears that everything is on one line. */
export function startNav(root, fallback, wide) {
  const [nav, bar, home, menu] = ['nav', '.pill-bar', '.home', '#pill-menu'].map((s) => root.querySelector(s));
  const links = [...nav.querySelectorAll('a')];
  const parts = links.map((a) => (a.pathname === location.pathname ? document.getElementById(a.hash.slice(1)) : null));

  // On one line, or in the menu. A reader's own letters can be too wide for a window that is wide enough for ours.
  function fit() {
    const focus = document.activeElement;
    home.after(nav);
    page.removeAttribute('data-small');
    const small = innerWidth < 1024 || bar.scrollWidth > bar.clientWidth;
    page.toggleAttribute('data-small', small);
    if (small) menu.prepend(nav); else wide();
    if (root.contains(focus)) (focus.checkVisibility({ visibilityProperty: true }) ? focus : fallback).focus({ preventScroll: true });
  }
  const sizes = new ResizeObserver(fit);
  for (const el of [bar, home, fallback]) sizes.observe(el);

  // The last part that has come past the middle of the window. There the ground changes, too.
  let lit = -2;
  function mark() {
    const now = parts.findLastIndex((el) => el && el.getBoundingClientRect().top <= innerHeight / 2 + 1);
    if (now === lit) return;
    lit = now;
    links.forEach((a, i) => (i === now ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current')));
  }
  addEventListener('scroll', mark, { passive: true });
  addEventListener('resize', mark);
  new ResizeObserver(mark).observe(document.body);

  // The keyboard goes on in the part, not behind the link.
  function enter(part) {
    if (!part.hasAttribute('tabindex')) {
      part.tabIndex = -1;
      part.addEventListener('blur', () => part.removeAttribute('tabindex'), { once: true });
    }
    part.focus({ preventScroll: true });
  }
  nav.addEventListener('click', (e) => {
    const part = parts[links.indexOf(e.target.closest('a'))];
    if (part && !(e.metaKey || e.ctrlKey || e.shiftKey || e.altKey)) enter(part);
  });
  // Back brings the visitor to where they were, and the keyboard with them. A press on a link sends the same event,
  // but its entry in the history is new and has no mark yet.
  const arrive = () => history.replaceState({ ...history.state, seen: true }, '');
  addEventListener('popstate', ({ state }) => {
    if (state?.seen) setTimeout(() => { mark(); enter(parts[lit] ?? document.querySelector('main')); }, 60); else arrive();
  });
  arrive();
  fit();
  mark();
}
