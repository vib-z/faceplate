// A picture that comes to rest between two pixels has soft letters. Each capture moves by the part of a pixel that is missing.
export function keepCrisp(captures, rail) {
  const moved = new Map();
  let timer;
  const fix = () => {
    const whole = (n) => Math.round(n * devicePixelRatio) / devicePixelRatio;
    const wants = [...captures].filter((el) => el.offsetWidth).map((el) => {
      const [x, y] = moved.get(el) ?? [0, 0];
      const { left, top } = el.getBoundingClientRect();
      const [at, down] = [left - x, top - y];
      return [el, whole(at) - at, whole(down) - down];
    });
    for (const [el, x, y] of wants) {
      moved.set(el, [x, y]);
      const to = Math.hypot(x, y) < 0.004 ? '' : `${x.toFixed(3)}px ${y.toFixed(3)}px`;
      if (el.style.translate !== to) el.style.translate = to;
    }
  };
  const soon = () => { clearTimeout(timer); timer = setTimeout(fix, 90); };
  new ResizeObserver(soon).observe(document.body);
  addEventListener('resize', soon);
  // What stands still in a scene rests at another part of a pixel than while it moves with the page.
  addEventListener('scroll', soon, { passive: true });
  // The engine moves the rail by hundredths of a pixel, and after the last scroll it still glides for a while.
  if (rail) new MutationObserver(soon).observe(rail, { attributeFilter: ['style'] });
}
