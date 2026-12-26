// The star. Faceplate's own eyes turn into stars, and the nearer the reader's hand, the more star they are.
// The style sheet does the same in one step, for people who want less motion. The link itself is plain HTML, and nothing here holds it back.
export function star(wish, calm) {
  // A finger cannot come close without touching. So on a touch screen the eyes turn when the whole face is on the screen.
  const whole = tell => matchMedia('(hover: none)').matches && new IntersectionObserver(([e]) => tell(e.isIntersecting), { threshold: .98 }).observe(wish.querySelector('.lips'));
  if (calm.matches) return whole(seen => wish.classList.toggle('near', seen));

  const css = getComputedStyle(wish), [square, shape] = ['--square', '--star'].map(name => css.getPropertyValue(name).trim());
  // 0 is a window, 1000 a star, and 2000 far too much star, which only the spring reaches.
  const moves = [...wish.querySelectorAll('i')].flatMap((eye, i) => {
    const lean = i ? 8 : -8;
    const frames = [{ clipPath: square, transform: 'none' }, { clipPath: shape, transform: `translateY(-3%) scale(1.04) rotate(${lean}deg)` }, { clipPath: shape, transform: `translateY(-7%) scale(1.3) rotate(${lean * 2.4}deg)` }];
    const both = [eye.animate(frames, { duration: 2000, fill: 'both' }), eye.firstElementChild.animate({ scale: [1, .62, .5] }, { duration: 2000, fill: 'both' })];
    for (const move of both) move.pause();
    return both;
  });
  let much = 0, speed = 0, goal = 0, last = 0, raf = 0, held = false, near = 0;

  function step(now) {
    const dt = Math.min(.032, (now - last) / 1000); last = now;
    speed += ((goal - much) * 320 - speed * 15) * dt; much += speed * dt;
    if (Math.abs(goal - much) < .002 && Math.abs(speed) < .02) { much = goal; speed = 0; }
    for (const move of moves) move.currentTime = Math.max(0, Math.min(1.9, much)) * 1000;
    raf = much === goal && !speed ? 0 : requestAnimationFrame(step);
  }
  function aim() {
    const to = held ? 1 : near;
    if (to === 1 && goal < 1) burst();
    goal = to;
    if (!raf) { last = performance.now(); raf = requestAnimationFrame(step); }
  }
  // Small stars fly off both eyes, once.
  function burst() {
    const box = wish.getBoundingClientRect();
    for (let i = 0; i < 34; i++) {
      const s = document.createElement('b'), turn = Math.random() * Math.PI * 2, far = box.width * (.35 + Math.random() * .75), size = 14 + Math.random() ** 2 * box.width * .13;
      s.style.cssText = `left:${i % 2 ? 75 : 25}%;width:${size}px;background:var(${i % 3 ? '--w' : '--c'})`;
      wish.prepend(s);
      s.animate([{ transform: 'scale(.2)' }, { transform: `translate(${Math.cos(turn) * far}px, ${Math.sin(turn) * far * .8 - far * .25}px) rotate(${turn * 120}deg)`, offset: .7 }, { transform: `translate(${Math.cos(turn) * far * 1.08}px, ${Math.sin(turn) * far * .8 + far * .1}px) rotate(${turn * 160}deg) scale(0)` }], { duration: 800 + Math.random() * 700, easing: 'cubic-bezier(.1, .7, .3, 1)' }).finished.then(() => s.remove(), () => s.remove());
    }
  }

  const hold = on => { held = on; aim(); };
  wish.addEventListener('pointerenter', e => e.pointerType === 'mouse' && hold(true));
  wish.addEventListener('pointerleave', e => e.pointerType === 'mouse' && hold(wish.matches(':focus-visible')));
  wish.addEventListener('pointerdown', burst);
  wish.addEventListener('focus', () => wish.matches(':focus-visible') && hold(true));
  wish.addEventListener('blur', () => hold(false));
  // A mouse close by already wakes the eyes a little.
  addEventListener('pointermove', e => {
    if (e.pointerType !== 'mouse' || held) return;
    const b = wish.getBoundingClientRect(), far = Math.hypot(Math.max(b.left - e.clientX, 0, e.clientX - b.right), Math.max(b.top - e.clientY, 0, e.clientY - b.bottom));
    const to = Math.max(0, .5 * (1 - far / 360));
    if (to !== near) { near = to; aim(); }
  }, { passive: true });
  whole(seen => { near = +seen; aim(); });
}
