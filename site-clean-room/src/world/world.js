import { crowdVS, crowdFS, starVS, starFS, tileVS, tileFS } from './shaders.js';
import { N, layers, cells } from './pictures.js';

// The two jobs with a part to play. ASKS is the one that needs you. BUSY is the one you are watching.
export const ASKS = [36, 42], BUSY = [32, 48];
export const COLOURS = [[.0392, .0392, .0392], [.9882, .9882, .9882], [.2588, .8392, .9098], [1, .3333, .0706]];

// A rounded slab, stored as corner signs and arc directions so that one mesh fits every size.
function slab(seg) {
  const ring = [], v = [], index = [];
  [[1, 1], [-1, 1], [-1, -1], [1, -1]].forEach(([x, y], q) => {
    for (let k = 0; k <= seg; k++) { const a = (q + k / seg) * Math.PI / 2; ring.push([x, y, Math.cos(a), Math.sin(a)]); }
  });
  const add = (z, face) => { const at = v.length / 6; for (const r of ring) v.push(...r, z, face); return at; };
  const n = ring.length, front = add(1, 0), back = add(-1, 1), near = add(1, 2), far = add(-1, 2);
  for (let i = 1; i < n - 1; i++) index.push(front, front + i, front + i + 1, back, back + i + 1, back + i);
  for (let i = 0; i < n; i++) { const j = (i + 1) % n; index.push(near + i, far + i, far + j, near + i, far + j, near + j); }
  return { v: new Float32Array(v), index: new Uint16Array(index) };
}

// The giant tile everything stands on: a flat top and a rim.
function tile(half, r, depth, seg = 14) {
  const ring = [], v = [];
  const corners = [[1, 1], [1, -1], [-1, -1], [-1, 1]].map(([x, z], q) => Array.from({ length: seg + 1 }, (_, k) => {
    const a = Math.PI / 2 - (q + k / seg) * Math.PI / 2;
    return [N / 2 + x * (half - r) + Math.cos(a) * r, N / 2 + z * (half - r) + Math.sin(a) * r];
  }));
  // The straight sides are cut into short pieces too, so they bend with the ground.
  corners.forEach((c, q) => {
    const [x, z] = c[seg], [u, w] = corners[(q + 1) % 4][0];
    ring.push(...c);
    for (let k = 1; k < 12; k++) ring.push([x + (u - x) * k / 12, z + (w - z) * k / 12]);
  });
  const rings = 14, inward = ([x, z], k) => [N / 2 + (x - N / 2) * k, N / 2 + (z - N / 2) * k];
  const point = ([x, z], y, side) => v.push(x, y, z, side);
  for (let i = 0; i < ring.length; i++) {
    const a = ring[i], b = ring[(i + 1) % ring.length];
    for (let k = 0; k < rings; k++) {
      const a0 = inward(a, k / rings), b0 = inward(b, k / rings), a1 = inward(a, (k + 1) / rings), b1 = inward(b, (k + 1) / rings);
      point(a0, 0, 0); point(a1, 0, 0); point(b1, 0, 0); point(a0, 0, 0); point(b1, 0, 0); point(b0, 0, 0);
    }
    point(a, 0, 1); point(a, -depth, 1); point(b, -depth, 1); point(a, 0, 1); point(b, -depth, 1); point(b, 0, 1);
  }
  return new Float32Array(v);
}

export function makeWorld(gl) {
  const shader = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); return s; };
  const programs = [[crowdVS, crowdFS], [starVS, starFS], [tileVS, tileFS]].map(([vs, fs]) => {
    const p = gl.createProgram();
    for (const s of [shader(gl.VERTEX_SHADER, vs), shader(gl.FRAGMENT_SHADER, fs)]) gl.attachShader(p, s);
    gl.linkProgram(p);
    return { p, at: {} };
  });
  const [crowd, star, ground] = programs;

  const buffer = (target, data) => { const b = gl.createBuffer(); gl.bindBuffer(target, b); gl.bufferData(target, data, gl.STATIC_DRAW); return b; };
  const input = (at, size, stride, offset, each = 0) => {
    gl.enableVertexAttribArray(at);
    gl.vertexAttribPointer(at, size, gl.FLOAT, false, stride * 4, offset * 4);
    gl.vertexAttribDivisor(at, each);
  };
  const shape = seg => {
    const m = slab(seg), vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    buffer(gl.ARRAY_BUFFER, m.v);
    input(0, 4, 6, 0); input(1, 2, 6, 4);
    buffer(gl.ELEMENT_ARRAY_BUFFER, m.index);
    return { vao, count: m.index.length };
  };
  const plates = cells([ASKS, BUSY]);
  const small = shape(3);
  buffer(gl.ARRAY_BUFFER, plates.data);
  input(2, 2, 6, 0, 1); input(3, 4, 6, 2, 1);
  const big = shape(10);
  const floorVao = gl.createVertexArray(), floor = tile(32, 12, 5);
  gl.bindVertexArray(floorVao);
  buffer(gl.ARRAY_BUFFER, floor);
  input(0, 4, 4, 0);

  const pics = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, pics);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.texStorage3D(gl.TEXTURE_2D_ARRAY, 1, gl.RG8UI, N, N, layers.length);
  layers.forEach((l, i) => gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, i, N, N, 1, gl.RG_INTEGER, gl.UNSIGNED_BYTE, l));
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  gl.enable(gl.DEPTH_TEST);
  gl.enable(gl.CULL_FACE);

  const use = (prog, values) => {
    gl.useProgram(prog.p);
    for (const name in values) {
      const v = values[name];
      const at = prog.at[name] ??= gl.getUniformLocation(prog.p, name);
      if (typeof v === 'number') gl.uniform1f(at, v);
      else if (v.length === 16) gl.uniformMatrix4fv(at, false, v);
      else gl[`uniform${v.length}fv`](at, v);
    }
  };

  return {
    // True once the graphics driver has finished with the shaders, so the first frame does not stall.
    ready() {
      const ext = gl.getExtension('KHR_parallel_shader_compile');
      return !ext || programs.every(({ p }) => gl.getProgramParameter(p, ext.COMPLETION_STATUS_KHR));
    },
    draw({ width, height, vp, sky, wipe, rim, back, crowdOf, common, stars }) {
      gl.viewport(0, 0, width, height);
      gl.disable(gl.SCISSOR_TEST);
      gl.clearColor(...COLOURS[sky[0]], 1);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      if (wipe > 0) {
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0, height - wipe, width, wipe);
        gl.clearColor(...COLOURS[sky[1]], 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        gl.disable(gl.SCISSOR_TEST);
      }
      gl.frontFace(back ? gl.CW : gl.CCW); // upside down, every triangle winds the other way
      if (rim !== null) {
        use(ground, { uVP: vp, uRim: rim, uBend: common.uBend, uSide: common.uSide });
        gl.bindVertexArray(floorVao);
        gl.drawArrays(gl.TRIANGLES, 0, floor.length / 4);
      }
      if (crowdOf) {
        use(crowd, { uVP: vp, ...common });
        gl.bindVertexArray(small.vao);
        gl.drawElementsInstanced(gl.TRIANGLES, small.count, gl.UNSIGNED_SHORT, 0, crowdOf === 'crowd' ? plates.crowd : crowdOf === 'all' ? plates.all : plates.all + 2);
      }
      gl.frontFace(gl.CCW);
      gl.bindVertexArray(big.vao);
      for (const s of stars) {
        use(star, s);
        gl.drawElements(gl.TRIANGLES, big.count, gl.UNSIGNED_SHORT, 0);
      }
    },
  };
}

// A camera described by what it frames: the world point `at` lands on the screen point `to`,
// drawn at `px` pixels to a world unit, seen from an elevation and an angle.
export function lens({ at, to, px, el, az, fov }, w, h, stageH, over = false) {
  const f = stageH / 2 / Math.tan(fov / 2), far = f / px;
  const ce = Math.cos(el), se = Math.sin(el), ca = Math.cos(az), sa = Math.sin(az);
  const x = [ca, 0, -sa], y = [-sa * se, ce, -ca * se], z = [sa * ce, se, ca * ce];
  const eye = at.map((v, i) => v + z[i] * far);
  const dot = a => a[0] * eye[0] + a[1] * eye[1] + a[2] * eye[2];
  const n = Math.max(.05, far * .03), e = far * 1.3 + 160; // the nearest and the farthest it sees: the AI behind its board stands at 1.24 times the distance
  const sx = 2 * to[0] / w - 1, sy = 1 - 2 * to[1] / h, a = 2 * f / w, b = 2 * f / h, c = (e + n) / (n - e), d = 2 * e * n / (n - e);
  const tx = -dot(x), ty = -dot(y), tz = -dot(z);
  const vp = new Float32Array([
    a * x[0] - sx * z[0], b * y[0] - sy * z[0], c * z[0], -z[0],
    a * x[1] - sx * z[1], b * y[1] - sy * z[1], c * z[1], -z[1],
    a * x[2] - sx * z[2], b * y[2] - sy * z[2], c * z[2], -z[2],
    a * tx - sx * tz, b * ty - sy * tz, c * tz + d, -tz,
  ]);
  if (over) for (const i of [1, 5, 9, 13]) vp[i] *= -1; // the whole view upside down
  // Where a point of the world is on the screen.
  const seen = p => { const [u, v, , q] = [0, 1, 2, 3].map(i => vp[i] * p[0] + vp[i + 4] * p[1] + vp[i + 8] * p[2] + vp[i + 12]); return [(u / q + 1) / 2 * w, (1 - v / q) / 2 * h]; };
  return { vp, eye, x, y, z, f, to, over, seen };
}
