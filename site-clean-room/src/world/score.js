import { ASKS, BUSY, lens } from './world.js';

// Field colours by number: 0 black, 1 white, 2 cyan, 3 orange (only ever "needs you").
// When each block of words is on, as a share of its own pinned stretch of scroll.
export const cues = {
  flight: { hero: [0, .15], miss: [.179, .377], rise: [.406, .726], needs: [.794, 1] },
  flight2: { see: [0, .3], reads: [.4, .67], safe: [.76, 1] },
};
// The colour behind the words changes in the gaps between blocks, never behind one.
const skies = {
  flight: [[0, 2], [.164, 0], [.391, 2]],
  flight2: [[0, 1], [.725, 2]],
};
export const skyAt = (act, p) => skies[act].reduce((now, [from, colour]) => p >= from ? colour : now, skies[act][0][1]);

const clamp = (x, a = 0, b = 1) => x < a ? a : x > b ? b : x;
const mix = (a, b, t) => typeof a === 'number' ? a + (b - a) * t : a.map((v, i) => v + (b[i] - v) * t);
const smooth = t => t * t * (3 - 2 * t);
const step = (p, a, b) => smooth(clamp((p - a) / (b - a)));
const deg = Math.PI / 180;

// Values at points along the scroll, eased in between.
function track(p, ...keys) {
  let i = 0;
  while (i < keys.length - 2 && p >= keys[i + 1][0]) i++;
  const [a, va] = keys[i], [b, vb] = keys[i + 1];
  return mix(va, vb, step(p, a, b));
}
function path(p, keys) {
  let i = 0;
  while (i < keys.length - 2 && p >= keys[i + 1][0]) i++;
  const [a, x] = keys[i], [b, y] = keys[i + 1], t = step(p, a, b);
  return {
    at: mix(x.at, y.at, t), to: mix(x.to, y.to, t), px: x.px * (y.px / x.px) ** t,
    el: mix(x.el, y.el, t), az: mix(x.az, y.az, t), fov: mix(x.fov, y.fov, t),
  };
}

const O = [ASKS[0] + .5, ASKS[1] + .5], B = [BUSY[0] + .5, BUSY[1] + .5];

// A face, built on one width.
const face = (f, tall = 1) => ({ eyes: [f * .15, f * .17, f * .225, f * .17 * tall], mouth: [0, -f * .235 * tall, f * .15] });

function star(cam, { at, w, h, d = .3, pitch, yaw, tint, f, tall, gaze, pupil = .46, lid = 0, sign, corner = .16 }) {
  const { eyes, mouth } = face(f, tall);
  return { uVP: cam.vp, uAt: at, uSize: [w, h, d], uTurn: [pitch, yaw, Math.min(w, h) * corner], uTint: tint, uEyes: eyes, uLook2: [...gaze, pupil, lid], uMouth: [...mouth, sign] };
}

// v: { w, h (stage), H (canvas), wide, low, box: {part: {x, y, w, h}}, t, awake, enter, hand, point, ring, poke, wipe, sky }
export function flight(p, v) {
  const { w, h, H, wide, low, box } = v;
  const mid = b => [b.x + b.w / 2, b.y + b.h / 2];
  const hb = box.hero, mb = box.miss, rb = { ...box.rise, w: box.rise.in }, nb = box.needs;
  // On a wide screen the giant is bigger and the planet smaller, so the crowd falls away from the words.
  const giant = wide ? [4.4, 5.1] : [2.7, 3.2], watched = wide ? [2.5, 2.9] : [2.1, 2.5];
  const heroPx = wide ? Math.min(hb.w * .8, h * (low ? .53 : .62)) / giant[0] : Math.min(hb.w * .6, hb.h * .62) / giant[0];
  const missPx = wide ? Math.min(mb.w * .56, h * .46) / watched[0] : Math.min(mb.w * .56, mb.h * .62) / watched[0];
  const heroTo = wide ? [hb.x + hb.w * .5, h * .59] : [hb.x + hb.w * .5, hb.y + hb.h * .5];
  const missTo = wide ? [mb.x + mb.w * (low ? .47 : .4), h * .7] : [mb.x + mb.w * .42, mb.y + mb.h * .6];
  const mid0 = giant[1] / 2;
  const inBox = Math.min(rb.w, rb.h * (wide ? .93 : 1)) / 66;
  const [sx, sy] = mid(nb), signPx = 200;
  const found = px => { const [x, y] = mid(rb); return [x + (O[0] - 32) * px, y + (O[1] - 32) * px]; };
  const cam = path(p, [
    [0, { at: [O[0], mid0, O[1]], to: heroTo, px: heroPx, el: (wide ? 5 : 10) * deg, az: -7 * deg, fov: 26 * deg }],
    [.143, { at: [O[0], mid0, O[1]], to: heroTo, px: heroPx * 1.08, el: (wide ? 4 : 8) * deg, az: 5 * deg, fov: 26 * deg }],
    [.214, { at: [B[0], watched[1] * .55, B[1]], to: missTo, px: missPx, el: 7 * deg, az: -23 * deg, fov: 26 * deg }],
    [.35, { at: [B[0], watched[1] * .55, B[1]], to: missTo, px: missPx * 1.07, el: 8 * deg, az: -17 * deg, fov: 26 * deg }],
    [.429, { at: [33, 0, 40], to: wide ? [rb.x + rb.w * .6, h * .7] : [w * .5, rb.y + rb.h * .56], px: inBox * (wide ? 1.12 : 1.4), el: 40 * deg, az: -14 * deg, fov: 34 * deg }],
    // From here the camera hangs on the one that asks, so the dive goes straight to it.
    [.514, { at: [O[0], 0, O[1]], to: found(inBox), px: inBox, el: 89.9 * deg, az: 0, fov: 30 * deg }],
    [.721, { at: [O[0], 0, O[1]], to: found(inBox * 1.02), px: inBox * 1.02, el: 89.9 * deg, az: 0, fov: 30 * deg }],
    [.807, { at: [O[0], 0, O[1]], to: [sx, sy], px: signPx, el: 89.9 * deg, az: 0, fov: 30 * deg }],
    [1, { at: [O[0], 0, O[1]], to: [sx, sy], px: signPx, el: 89.9 * deg, az: 0, fov: 30 * deg }],
  ]);
  const look = lens(cam, w, H, h);
  const order = step(p, .4, .514), sign = step(p, .726, .8);
  const awake = v.awake, side = [look.x[0], look.x[2]];
  // The planet: its top is under whoever this view is about.
  const flat = 1 - step(p, .357, .457), top = mix(O, B, step(p, .143, .214));
  const bend = [...top, ...mix(low ? [.14, .008] : wide ? [.056, .008] : [.014, .001], low ? [.19, .002] : wide ? [.07, .002] : [.016, .001], step(p, .143, .214)).map(k => k * flat)];
  const drop = ([x, z]) => { const dx = x - top[0], dz = z - top[1], a = dx * side[0] + dz * side[1], b = -dx * side[1] + dz * side[0]; return a * a * bend[2] + b * b * bend[3]; };

  // The one that needs you: a giant in the crowd, then one cell of the big face, then the whole screen.
  const coverW = 2 * Math.max(sx, w - sx) * 1.4 / signPx, coverH = 2 * Math.max(sy, H - sy) * 1.4 / signPx;
  const cell = [3.2, 3.2], one = [1, 1], tallO = track(p, [.143, 0], [.214, 1]);
  const from = mix(mix(giant, watched.map(x => x * 1.12), tallO), cell, order);
  const size = [from[0] * (coverW / from[0]) ** sign, from[1] * (coverH / from[1]) ** sign];
  const eager = v.hop * (1 - order) * (.05 + .26 * tallO);
  const toYou = Math.atan2(look.eye[0] - O[0], look.eye[2] - O[1]), up = Math.atan2(look.eye[1] - 1.5, Math.hypot(look.eye[0] - O[0], look.eye[2] - O[1]));
  // The camera is close to this face, and closer still on a low screen, so it looks bigger than its size. The second half keeps it whole there.
  const signF = Math.min(nb.w * .96, nb.h * (wide ? .86 : .8), Math.min(nb.w * (low ? 1.13 : 1.25), nb.h * 1.2) * (1 - 150 / h)) / signPx, signTall = clamp(nb.h / nb.w, 1, wide ? 1.05 : 1.3);
  const f = mix(from[0], signF, sign);
  const gaze = p < .714 ? v.eye(look, [O[0], 2, O[1]]) : v.eye(null, [sx, sy - signF * signPx * .15]);
  const pitch = mix(up * .8, 90 * deg, order);
  const asks = star(look, {
    at: [O[0], Math.cos(pitch) * size[1] / 2 + Math.sin(pitch) * .15 + eager + order * .5 + sign * .6 - drop(O), O[1]],
    w: size[0], h: size[1], pitch, yaw: toYou * (1 - order), tint: [3, 3, 0, 0],
    f, tall: mix(1, signTall, sign), gaze, pupil: mix(.46, .42, sign), lid: v.blink, sign: 0, corner: mix(.17, 0, sign),
  });
  // The one you are watching. It is close, busy and in the way.
  const pitchB = mix(up * .8, 90 * deg, order), sizeB = mix(mix([1.2, 1.4], watched, tallO), one, order);
  const yawB = Math.atan2(look.eye[0] - B[0], look.eye[2] - B[1]);
  const busy = star(look, {
    at: [B[0], Math.cos(pitchB) * sizeB[1] / 2 + Math.sin(pitchB) * .15 + (1 - order) * v.bob - drop(B), B[1]],
    w: sizeB[0], h: sizeB[1], pitch: pitchB, yaw: yawB * (1 - order), tint: [1, 1, 2, 0], f: sizeB[0] * .98, gaze: [Math.sin(p * 112) * .7, -.8], lid: .22, sign: 1,
  });

  // The big face looks for the one that asks, finds it, then looks at you.
  const search = p < .55 ? [0, 0] : p < .6 ? [3, -5] : p < .657 ? [2, 5] : [0, 0];
  const g = v.big(search);
  return {
    look, sky: v.sky, wipe: v.wipe, rim: sign < 1 ? 1 : null,
    crowdOf: sign < 1 ? (order > 0 ? 'all' : 'crowd') : null,
    common: {
      uEye: look.eye, uOrder: [order, 32, 38], uPic: [0, 0, 0], uTall: 1, uPupil: [...g, ...g], uPupilOn: 1, uLid: v.bigLid,
      uBig: [O[0], O[1], mix(giant[0], .5, order), mix(giant[0] * .6, 0, order) * (1 - sign) + sign * 3], uMate: [B[0], B[1], 1 + tallO * 1.4, (1 - order) * (.4 + tallO * 1.1)],
      uSee: [...look.eye, step(p, .357, .407)], uLook: mix(.78, 1, step(p, .357, .429)),
      uT: v.t, uIn: v.enter, uCalm: awake, uPoke: v.poke(look), uRing: v.ring(look),
      uBend: bend, uSide: side, uClear: track(p, [0, 0], [.143, look.f / cam.px - 3.6], [.214, look.f / cam.px + .7], [.35, look.f / cam.px + .7], [.414, 0]),
    },
    stars: sign < 1 ? [asks, busy] : [asks],
  };
}

// One board, two readers. You see the picture on its front. Your AI stands behind it and reads the back. Scroll turns the board over.
const THICK = 5;
export function flight2(p, v) {
  const { w, h, H, box, wide, low } = v;
  const [sb, rb, fb] = [box.see, box.reads, box.safe].map(b => ({ ...b, w: b.in }));
  // The board's shadow on the screen grows as it turns, so it is sized by its turned width.
  // It leaves room above it for the AI's head, so neither the bar nor the words cut that.
  const fit = (b, az, k = 1, tall = wide ? .92 : .9) => Math.min(b.w * (wide ? 1 : 1.02), b.h * tall) / 64 / (Math.cos(az * deg) + Math.abs(Math.sin(az * deg))) * k;
  const at = [32, -THICK / 2, 32], fov = 24 * deg, mid = (b, y = .5) => [b.x + b.w / 2, b.y + b.h * y];
  const low0 = wide ? .58 : .6; // the AI looks over the top edge, so the board stands a little lower
  const cam = path(p, [
    [0, { at, to: mid(sb, low0), px: fit(sb, 12, wide ? 1 : .86), el: 62 * deg, az: 12 * deg, fov }],
    [.27, { at, to: mid(sb, low0), px: fit(sb, 12, wide ? 1.05 : .9), el: 58 * deg, az: 7 * deg, fov }],
    [.42, { at, to: mid(rb, wide ? .625 : low0), px: fit(rb, 8, wide ? .91 : .9), el: -60 * deg, az: -7 * deg, fov }],
    [.65, { at, to: mid(rb, wide ? .625 : low0), px: fit(rb, 8, .94), el: -64 * deg, az: -11 * deg, fov }],
    [.8, { at, to: mid(fb), px: fit(fb, 9, 1, low ? 1 : 1.1), el: 72 * deg, az: -9 * deg, fov }],
    [1, { at, to: mid(fb), px: fit(fb, 9, 1.05, low ? 1 : 1.1), el: 74 * deg, az: 7 * deg, fov }],
  ]);
  cam.az += v.point[0] * v.hand * 5 * deg;
  cam.el -= v.point[1] * v.hand * 4 * deg;
  // Seen from below, the board shows its back. That is the same view from above, turned upside down, so the world is drawn that way.
  const back = cam.el < 0, tilt = clamp(Math.abs(cam.el), .001, 89.9 * deg);
  const look = lens({ ...cam, el: tilt, to: back ? [cam.to[0], h - cam.to[1]] : cam.to }, w, H, h, back);
  const pic = back ? [2, 2, 0] : p < .5 ? [0, 1, clamp((p + .02) / .1)] : [0, 0, 0];
  const g = v.big([0, 0]);

  // Your AI looks over the far edge the whole time. It stands behind the board, so the board hides the rest of it.
  const behind = 1 - step(p, .665, .72), stars = [];
  if (behind > 0) {
    const reads = step(p, .36, .44), px = 27 * cam.px, edge = 30 * Math.sin(tilt) * cam.px;
    const line = (clamp((p - .42) / .22) * 4) % 1;
    const u = cam.to[0] + px * .15, y0 = cam.to[1] - edge - px * mix(.12, .3, reads), y = mix(y0, h + px, 1 - behind); // it leaves before the sky turns its own colour
    const far = look.f / cam.px * 1.24, k = far / look.f, plain = lens({ ...cam, el: 0, az: 0, at: [0, 0, 0] }, w, H, h);
    const spot = [0, 1, 2].map(i => plain.eye[i] - plain.z[i] * far + plain.x[i] * (u - cam.to[0]) * k - plain.y[i] * (y - cam.to[1]) * k);
    stars.push(star(plain, {
      at: spot, w: px * k, h: px * 1.12 * k, d: px * .1 * k, pitch: .12, yaw: -.12, tint: [2, 2, 0, 0], f: px * .96 * k,
      gaze: mix(mix([0, -.9], [-.9 + line * 1.8, -.75], reads), v.eye(null, [u, y]), v.hand * .6), sign: 1, lid: v.blink,
    }));
  }
  return {
    look, sky: v.sky, wipe: v.wipe, rim: v.rim, back, crowdOf: 'full',
    common: {
      uEye: look.eye, uOrder: [1, 32, 32], uPic: pic, uTall: clamp((tilt / deg - 12) / 24), uPupil: [...g, ...g], uPupilOn: 1, uLid: v.bigLid,
      uBig: [O[0], O[1], 1, 0], uMate: [B[0], B[1], 1, 0], uSee: [...look.eye, 0], uLook: 1,
      uT: v.t, uIn: 1, uCalm: 0, uPoke: v.poke(look), uRing: v.ring(look), uBend: [32, 32, 0, 0], uSide: [1, 0], uClear: 0,
    },
    stars,
  };
}
