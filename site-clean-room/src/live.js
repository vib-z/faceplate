// Runs first. Says that scripts run, so the page has its last shape from the start. Then turns the live edition on, only when this browser can show it well.
(d => {
  d.documentElement.classList.add('js');
  try {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const canvas = d.createElement('canvas');
    const gl = canvas.getContext('webgl2', { alpha: false, antialias: true, powerPreference: 'high-performance', failIfMajorPerformanceCaveat: true });
    if (!gl) return;
    window.__world = { canvas, gl };
    d.documentElement.classList.add('live');
  } catch { /* the still edition is already complete */ }
})(document);
