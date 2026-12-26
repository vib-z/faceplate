// The star. All links to it go straight to GitHub in a new tab. Here the page only says what is left to do there.
const get = () => { try { return sessionStorage.starred === '1'; } catch { return false; } };

/** section is the end of the start page with the large face. The other page has only the star in the bar. */
export function startStar(section, like) {
  const link = section?.querySelector('.go');
  const face = section?.querySelector('.face');
  const fingers = matchMedia('(hover: none)');
  const over = new Set();
  let done = get();

  const show = () => {
    const near = over.size > 0;
    section?.toggleAttribute('data-near', near || done);
    document.documentElement.toggleAttribute('data-has-starred', done);
    for (const el of document.querySelectorAll('[data-starred]')) el.hidden = !done;
    for (const el of document.querySelectorAll('[data-unstarred]')) el.hidden = done;
    like(near, done);
  };
  const set = (what, on) => { if (on) over.add(what); else over.delete(what); show(); };
  if (section) {
    for (const el of [link, face]) {
      el.addEventListener('pointerenter', (e) => { if (e.pointerType === 'mouse') set(el, true); });
      el.addEventListener('pointerleave', () => set(el, false));
    }
    link.addEventListener('focus', () => set('focus', link.matches(':focus-visible')));
    link.addEventListener('blur', () => set('focus', false));
    // A finger cannot come near without a press. There the middle of the screen counts.
    new IntersectionObserver(([e]) => set('middle', e.isIntersecting && fingers.matches), { rootMargin: '-34% 0px -34% 0px', threshold: 0.6 }).observe(face);
  }

  const pressed = (e) => {
    if (e.button > 1 || !e.target.closest('[data-star]')) return;
    done = true;
    try { sessionStorage.starred = '1'; } catch { /* storage is blocked: this page still knows */ }
    show();
  };
  document.addEventListener('click', pressed);
  document.addEventListener('auxclick', pressed);
  addEventListener('pageshow', (e) => { if (e.persisted && get()) { done = true; show(); } });
  show();
}
