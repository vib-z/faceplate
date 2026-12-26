// The ground: one shader behind the whole page, drawn as cheaply as it can be.
import { run } from './loop.js';

const CORNERS = `#version 300 es
void main() { gl_Position = vec4(vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4. - 1., 0, 1); }`;

/** GLSL that every picture can use. */
export const TOOLS = `
// Whole-number hash: pcg3d, Jarzynski and Olano, JCGT 2020. The same picture on every graphics chip.
uvec3 pcg(uvec3 v) {
  v = v * 1664525u + 1013904223u;
  v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
  v ^= v >> 16u;
  v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
  return v;
}
// Three even random numbers from 0 to 1 for a cell.
vec3 rnd(vec2 cell, float seed) { return vec3(pcg(uvec3(ivec3(cell, seed) + 32768))) / 4294967295.; }
// Gradient noise, about -1 to 1 and 0 on average.
float noise(vec2 p) {
  vec2 cell = floor(p), f = p - cell, u = f * f * f * (f * (f * 6. - 15.) + 10.);
  float v[4];
  for (int i = 0; i < 4; i++) { vec2 corner = vec2(i & 1, i >> 1); v[i] = dot(rnd(cell + corner, 0.).xy * 2. - 1., f - corner); }
  return mix(mix(v[0], v[1], u.x), mix(v[2], v[3], u.x), u.y) * 1.6;
}
// Noise on noise. Each layer is turned, so the grid never shows.
float layers(vec2 p, int count) {
  float sum = 0., size = .5;
  for (int i = 0; i < count; i++, size *= .5) { sum += size * noise(p); p = vec2(p.x * .8 - p.y * .6, p.x * .6 + p.y * .8) * 2.03 + 17.; }
  return sum;
}
// Light that fades with the square of the distance. 1 in the middle.
float glow(vec2 p, vec2 at, float size) { vec2 d = p - at; return size * size / (dot(d, d) + size * size); }
`;

/** Judges the gaps between drawings by the middle one of every 24, so a single long task does not count. */
export function createJudge({ slowMs = 48, cuts = 2 } = {}) {
  let gaps = [];
  return (gap) => {
    if (gap > 500) { gaps = []; return 'fine'; }
    if (gaps.push(gap) < 24) return 'fine';
    const middle = gaps.sort((a, b) => a - b)[12];
    gaps = [];
    if (middle < slowMs) return 'fine';
    return cuts-- > 0 ? 'cut' : 'stop';
  };
}

/**
 * el       <div class="ground"><canvas></canvas></div>, with a CSS gradient of the same colours
 * picture  GLSL with vec3 picture(vec2 at, float wide). `at` is 0 to 1 from the bottom left.
 *          It sees TOOLS, `seconds`, `pointer` (-1 to 1) and every name of the look as a uniform.
 * unit     one pixel of the shader is this many CSS pixels, always a whole number, so every cell is as large as the next
 * feed     returns more uniforms for each drawing, as { name: numbers for a vec4 or a list of them }. The picture declares them
 * soon     true starts it now, false when the page has loaded and is idle
 */
export function startGround(el, { picture, unit = 4, feed = () => ({}), restFps = 30, soon = false }) {
  const canvas = el.querySelector('canvas');
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  // There is nothing to save in so few pixels. A slow chip loses the drift, not the cells.
  const judge = createJudge({ cuts: 0 });
  let look, gl, places, box, fitted, drawnAt = 0, touched = false, stopped = false;

  const kind = (v) => (Array.isArray(v) ? `vec${v.length}` : 'float');
  const source = () => `#version 300 es
precision highp float;
uniform vec2 size;
uniform float seconds;
${Object.entries(look).map(([name, v]) => `uniform ${kind(v)} ${name};`).join('\n')}
out vec4 colour;
${TOOLS}${picture}
void main() {
  colour = vec4(picture(gl_FragCoord.xy / size, size.x / size.y), 1);
}`;

  function build() {
    gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, powerPreference: 'low-power' });
    if (!gl) { el.dataset.plain = ''; return; }
    const program = gl.createProgram();
    fitted = '';
    const shaders = Object.entries({ VERTEX_SHADER: CORNERS, FRAGMENT_SHADER: source() }).map(([kindOf, glsl]) => {
      const made = gl.createShader(gl[kindOf]);
      gl.attachShader(program, made);
      gl.shaderSource(made, glsl);
      gl.compileShader(made);
      return made;
    });
    gl.linkProgram(program);
    // LINK_STATUS blocks until the driver is done, so look at the free flag once a frame first.
    const later = gl.getExtension('KHR_parallel_shader_compile');
    run(() => {
      if (gl.isContextLost()) return false;
      if (later && !gl.getProgramParameter(program, later.COMPLETION_STATUS_KHR)) return true;
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
        console.error(`The ground did not compile. ${shaders.map((s) => gl.getShaderInfoLog(s)).join('')}${gl.getProgramInfoLog(program)}`);
        return false;
      }
      gl.useProgram(program);
      places = Object.fromEntries(['size', 'seconds', ...Object.keys(look), ...Object.keys(feed())].map((name) => [name, gl.getUniformLocation(program, name)]));
      touched = true;
      run(draw);
      return false;
    });
  }

  function paint() {
    const pixels = [box.width, box.height].map((side) => Math.max(1, Math.ceil(side / unit)));
    if (String(pixels) !== fitted) {
      [canvas.width, canvas.height] = pixels;
      // Up to a pixel wider than the screen. Stretched to fit, some cells would be larger than others.
      canvas.style.width = `${pixels[0] * unit}px`;
      canvas.style.height = `${pixels[1] * unit}px`;
      gl.viewport(0, 0, ...pixels);
      fitted = String(pixels);
    }
    gl.uniform2fv(places.size, pixels);
    // Wall time, so the next page continues the same clouds. Kept small, as shaders count in 32 bits.
    gl.uniform1f(places.seconds, calm.matches ? 600 : (Date.now() / 1000) % 7200);
    for (const [name, v] of Object.entries(look)) Array.isArray(v) ? gl[`uniform${v.length}fv`](places[name], v) : gl.uniform1f(places[name], v);
    for (const [name, v] of Object.entries(feed())) gl.uniform4fv(places[name], v);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    el.dataset.on = '';
  }

  const drifts = () => !calm.matches && !stopped;
  function draw(dt, now) {
    if (!places || !box) return false;
    const busy = touched;
    if ((busy || drifts()) && now - drawnAt >= 1000 / (busy ? 60 : restFps) - 4) {
      const verdict = judge(now - drawnAt);
      if (verdict === 'stop') stopped = true;
      drawnAt = now;
      touched = false;
      paint();
    }
    return touched || drifts();
  }

  const dressPlain = () => { for (const [name, v] of Object.entries(look)) if (v.length === 3) el.style.setProperty(`--${name}`, `rgb(${v.map((c) => Math.round(c * 255)).join(' ')})`); };
  new ResizeObserver(([entry]) => { box = entry.contentRect; touched = true; run(draw); }).observe(el);
  calm.addEventListener('change', () => { touched = true; run(draw); });
  canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); places = null; delete el.dataset.on; dressPlain(); });
  canvas.addEventListener('webglcontextrestored', build);
  const begin = () => (window.requestIdleCallback ? requestIdleCallback(build, { timeout: 1500 }) : setTimeout(build, 200));
  if (soon) queueMicrotask(build); else if (document.readyState === 'complete') begin(); else addEventListener('load', begin, { once: true });

  return {
    /** Something that feed() returns has changed. */
    touch() { touched = true; run(draw); },
    show(next) {
      look = next;
      if (!places) dressPlain();
      touched = true;
      run(draw);
    },
  };
}
