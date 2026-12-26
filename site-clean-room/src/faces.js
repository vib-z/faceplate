// Every face on the page has the logo's eyes. They look at the reader's hand, or at whatever the keyboard has reached.
export const LOOK = '<svg class="look" viewBox="6 9 7 6" aria-hidden="true"><path d="M6,9H8L11,12 8,15H6L9,12Z M11,13H13V15H11Z"/></svg>';

export function faces() {
  let x = 0, y = 0, due = 0;
  const look = () => {
    due = 0;
    const seen = [...document.querySelectorAll('.look, .bar i, .first i')].map(eye => [eye, eye.parentElement.getBoundingClientRect()]).filter(([, b]) => b.bottom > 0 && b.top < innerHeight);
    for (const [eye, b] of seen) {
      const dx = x - b.x - b.width / 2, dy = y - b.y - b.height / 2, far = Math.max(140, Math.hypot(dx, dy));
      eye.style.setProperty('--x', (dx / far).toFixed(2)); eye.style.setProperty('--y', (dy / far).toFixed(2));
    }
  };
  const at = (u, v) => { x = u; y = v; due ||= requestAnimationFrame(look); };
  for (const type of ['pointermove', 'pointerdown']) addEventListener(type, e => at(e.clientX, e.clientY), { passive: true });
  addEventListener('focusin', e => { const b = e.target.getBoundingClientRect(); at(b.x + b.width / 2, b.y + b.height / 2); });
}
