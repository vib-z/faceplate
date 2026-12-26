/**
 * Calls back with true while a section fills the whole window and its words stand in view, clear of what opens above them. Else with false.
 *   words  stand still near the lower edge while the section goes by
 *   above  the box of what opens, at its largest
 *   spare  a share of the window at both ends, so it is closed again before anything gets there
 */
export function onStage(section, words, above, call, spare = 0.15) {
  let last = null;
  const read = () => {
    // Words that a reader's own spacing makes this tall would lose their first line if they stood still.
    section.toggleAttribute('data-tall', words.offsetHeight > innerHeight * 0.8);
    const { top, bottom } = section.getBoundingClientRect();
    const by = innerHeight * spare;
    const said = words.getBoundingClientRect();
    const clear = said.top >= above.getBoundingClientRect().bottom + 8 && said.bottom <= innerHeight;
    const now = clear && top <= -by && bottom >= innerHeight + by;
    if (now !== last) call((last = now));
  };
  addEventListener('scroll', read, { passive: true });
  addEventListener('resize', read);
  // Also at the start, and when the letters come or a reader makes them larger.
  const sizes = new ResizeObserver(read);
  for (const el of [words, above]) sizes.observe(el);
}

/** Calls back with how far a section has come: 0 as its top enters the screen, 1 when its end does. */
export function onProgress(section, call) {
  let last = -1;
  const read = () => {
    const box = section.getBoundingClientRect();
    const p = Math.min(1, Math.max(0, (innerHeight - box.top) / box.height));
    if (p !== last) call((last = p));
  };
  addEventListener('scroll', read, { passive: true });
  addEventListener('resize', read);
  read();
}

/**
 * Scenes are as tall as the window makes them, so a window that changes moves the page under the visitor.
 * This keeps what is in the middle of the window there. sections in page order.
 */
export function keepPlace(sections) {
  const page = document.documentElement;
  let place = null;
  const read = () => {
    const middle = innerHeight / 2;
    const section = [...sections].findLast((el) => el.offsetHeight && el.getBoundingClientRect().top <= middle);
    const box = section?.getBoundingClientRect();
    // Who is at the top stays at the top.
    place = scrollY > 0 && box ? { section, top: box.top, share: (middle - box.top) / box.height, tall: page.scrollHeight, seen: String([innerWidth, innerHeight]) } : null;
  };
  addEventListener('scroll', read, { passive: true });
  addEventListener('resize', () => {
    // The bars of a phone's browser come and go while the page scrolls, and the page keeps its height.
    if (place && place.tall !== page.scrollHeight) {
      const box = place.section.getBoundingClientRect();
      // Who types has a keyboard on the screen that came up from below. For them the top stays, not the middle.
      const by = document.activeElement?.matches('input') ? box.top - place.top : box.top + box.height * place.share - innerHeight / 2;
      scrollBy({ top: by, behavior: 'instant' });
    }
    read();
  });
  // Reads once at the start too: after a reload nobody has scrolled yet. Later the page can get another
  // height without a scroll, as when a search hides half of it. A page that Back brings into another window
  // hears of its own height before "resize". The place it knows is still the right one then.
  new ResizeObserver(() => { if (!place || place.seen === String([innerWidth, innerHeight])) read(); }).observe(document.body);
}

/**
 * A reader's own text spacing can make a scene larger than the screen, and a pinned scene would cut off the rest.
 * Such a scene gets data-flow: the stylesheet lets it stand still at its end and scroll by. Calls back when that changes.
 */
export function flowWhenLarge(acts, call) {
  for (const act of acts) {
    const stage = act.querySelector('[data-sc-stage]');
    const parts = [...stage.children];
    const look = () => {
      // Once it flows its parts are smaller, so only a new window asks again. On a low one it flows anyway.
      if (getComputedStyle(stage).position !== 'sticky') return;
      const tall = Math.max(...parts.map((el) => el.offsetTop + el.offsetHeight)) - Math.min(...parts.map((el) => el.offsetTop));
      if (tall <= innerHeight - 48 && !parts.some((el) => [...el.children].some((kid) => kid.offsetWidth > el.clientWidth + 2))) return;
      act.dataset.flow = '';
      call();
    };
    const sizes = new ResizeObserver(look);
    for (const el of parts.flatMap((part) => [part, ...part.children])) sizes.observe(el);
    addEventListener('resize', () => { if ('flow' in act.dataset) { delete act.dataset.flow; look(); call(); } });
  }
}
