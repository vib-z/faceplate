import { ASKS, BUSY, lens } from './world.js';

// Field colours by number: 0 black, 1 white, 2 cyan, 3 orange (only ever "needs you").
// When each block of words is on, as a share of its own pinned stretch of scroll.
export const cues = {
  flight: { hero: [0, .105], miss: [.125, .264], rise: [.284, .508], needs: [.556, .685], works: [.69, .785], waits: [.79, .885], idle: [.89, 1] },
  flight2: { looks: [0, .31], own: [.345, .685], reads: [.71, 1] },
};
// The colour behind the words changes in the gaps between blocks, never behind one.
const skies = {
  flight: [[0, 2], [.115, 0], [.274, 2]],
  flight2: [[0, 1], [.325, 2], [.697, 1]],
  signs: [[0, 3], [.687, 1], [.787, 2], [.887, 0]],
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

function star(cam, { at, w, h, d = .3, pitch, yaw, tint, wipe = 0, f, tall, gaze, pupil = .46, lid = 0, sign, corner = .16, shift = [0, 0] }) {
  const { eyes, mouth } = face(f, tall);
  return {
    uAt: at, uSize: [w, h, d], uTurn: [pitch, yaw, Math.min(w, h) * corner], uTint: tint, uWipe: wipe,
    uEyes: eyes, uLook2: [gaze[0], gaze[1], pupil, lid], uMouth: [mouth[0] + shift[0], mouth[1] + shift[1], mouth[2], sign],
  };
}

// v: { w, h (stage), H (canvas), wide, low, box: {part: {x, y, w, h}}, t, awake, enter, hand, point, ring, poke, wipe, sky }
export function flight(p, v) {
  const { w, h, H, wide, low, box } = v;
  const mid = b => [b.x + b.w / 2, b.y + b.h / 2];
  const hb = box.hero, mb = box.miss, rb = { ...box.rise, w: box.rise.in };
  const sb = [box.works, box.waits, box.idle].reduce((a, b) => b.w * b.h < a.w * a.h ? b : a, box.needs); // one face for four signs, clear of the longest words
  // On a wide screen the giant is bigger and the planet smaller, so the crowd falls away from the words.
  const giant = wide ? [4.4, 5.1] : [2.7, 3.2], watched = wide ? [2.5, 2.9] : [2.1, 2.5];
  const heroPx = wide ? Math.min(hb.w * .8, h * (low ? .53 : .62)) / giant[0] : Math.min(hb.w * .6, hb.h * .62) / giant[0];
  const missPx = wide ? Math.min(mb.w * .56, h * .46) / watched[0] : Math.min(mb.w * .56, mb.h * .62) / watched[0];
  const heroTo = wide ? [hb.x + hb.w * .5, h * .59] : [hb.x + hb.w * .5, hb.y + hb.h * .5];
  const missTo = wide ? [mb.x + mb.w * (low ? .47 : .4), h * .7] : [mb.x + mb.w * .42, mb.y + mb.h * .6];
  const mid0 = giant[1] / 2;
  const inBox = Math.min(rb.w, rb.h * (wide ? .93 : 1)) / 66;
  const [sx, sy] = mid(sb), signPx = 200;
  const found = px => { const [x, y] = mid(rb); return [x + (O[0] - 32) * px, y + (O[1] - 32) * px]; };
  const cam = path(p, [
    [0, { at: [O[0], mid0, O[1]], to: heroTo, px: heroPx, el: (wide ? 5 : 10) * deg, az: -7 * deg, fov: 26 * deg }],
    [.1, { at: [O[0], mid0, O[1]], to: heroTo, px: heroPx * 1.08, el: (wide ? 4 : 8) * deg, az: 5 * deg, fov: 26 * deg }],
    [.15, { at: [B[0], watched[1] * .55, B[1]], to: missTo, px: missPx, el: 7 * deg, az: -23 * deg, fov: 26 * deg }],
    [.245, { at: [B[0], watched[1] * .55, B[1]], to: missTo, px: missPx * 1.07, el: 8 * deg, az: -17 * deg, fov: 26 * deg }],
    [.3, { at: [33, 0, 40], to: wide ? [rb.x + rb.w * .6, h * .7] : [w * .5, rb.y + rb.h * .56], px: inBox * (wide ? 1.12 : 1.4), el: 40 * deg, az: -14 * deg, fov: 34 * deg }],
    // From here the camera hangs on the one that asks, so the dive goes straight to it.
    [.36, { at: [O[0], 0, O[1]], to: found(inBox), px: inBox, el: 89.9 * deg, az: 0, fov: 30 * deg }],
    [.505, { at: [O[0], 0, O[1]], to: found(inBox * 1.02), px: inBox * 1.02, el: 89.9 * deg, az: 0, fov: 30 * deg }],
    [.565, { at: [O[0], 0, O[1]], to: [sx, sy], px: signPx, el: 89.9 * deg, az: 0, fov: 30 * deg }],
    [1, { at: [O[0], 0, O[1]], to: [sx, sy], px: signPx, el: 89.9 * deg, az: 0, fov: 30 * deg }],
  ]);
  const look = lens(cam, w, H, h);
  const order = step(p, .28, .36), sign = step(p, .508, .56);
  const awake = v.awake, side = [look.x[0], look.x[2]];
  // The planet: its top is under whoever this view is about.
  const flat = 1 - step(p, .25, .32), top = mix(O, B, step(p, .1, .15));
  const bend = [...top, ...mix(low ? [.14, .008] : wide ? [.056, .008] : [.014, .001], low ? [.19, .002] : wide ? [.07, .002] : [.016, .001], step(p, .1, .15)).map(k => k * flat)];
  const drop = ([x, z]) => { const dx = x - top[0], dz = z - top[1], a = dx * side[0] + dz * side[1], b = -dx * side[1] + dz * side[0]; return a * a * bend[2] + b * b * bend[3]; };

  // The one that needs you: a giant in the crowd, then one cell of the big face, then the whole screen.
  const coverW = 2 * Math.max(sx, w - sx) * 1.4 / signPx, coverH = 2 * Math.max(sy, H - sy) * 1.4 / signPx;
  const cell = [3.2, 3.2], one = [1, 1], tallO = track(p, [.1, 0], [.15, 1]);
  const from = mix(mix(giant, watched.map(x => x * 1.12), tallO), cell, order);
  const size = [from[0] * (coverW / from[0]) ** sign, from[1] * (coverH / from[1]) ** sign];
  const eager = v.hop * (1 - order) * (.05 + .26 * tallO);
  const toYou = Math.atan2(look.eye[0] - O[0], look.eye[2] - O[1]), up = Math.atan2(look.eye[1] - 1.5, Math.hypot(look.eye[0] - O[0], look.eye[2] - O[1]));
  // The camera is close to this face, and closer still on a low screen, so it looks bigger than its size. The second half keeps it whole there.
  const signF = Math.min(sb.w * .96, sb.h * (wide ? .86 : .8), Math.min(sb.w * (low ? 1.13 : 1.25), sb.h * 1.2) * (1 - 150 / h)) / signPx, signTall = clamp(sb.h / sb.w, 1, wide ? 1.05 : 1.3);
  const f = mix(from[0], signF, sign);
  const which = track(p, [.68, 0], [.705, 1]) + track(p, [.778, 0], [.803, 1]) + track(p, [.877, 0], [.902, 1]);
  const scan = Math.sin(p * 210);
  const mood = p < .685 ? [0, 0] : p < .785 ? [scan * .8, -.75] : [0, 0];
  const settle = p < .5 ? v.eye(look, [O[0], 2, O[1]]) : v.eye(null, [sx, sy - signF * signPx * .15]);
  const lid = track(p, [.68, 0], [.705, .3]) + track(p, [.778, 0], [.803, -.3]) + track(p, [.877, 0], [.9, 1]);
  const pitch = mix(mix(up * .8, up * .8, order), 90 * deg, order);
  const asks = star(look, {
    at: [O[0], Math.cos(pitch) * size[1] / 2 + Math.sin(pitch) * .15 + eager + order * .5 + sign * .6 - drop(O), O[1]],
    w: size[0], h: size[1], pitch, yaw: toYou * (1 - order), tint: [...v.sign, 0, 0], wipe: v.signWipe,
    f, tall: mix(1, signTall, sign), gaze: mix(settle, mood, step(p, .68, .69) * (1 - v.hand * .5)), pupil: mix(.46, .42, sign), lid: clamp(lid + v.blink * (1 - order)), sign: which,
    corner: mix(.17, 0, sign),
  });
  // The one you are watching. It is close, busy and in the way.
  const pitchB = mix(up * .8, 90 * deg, order), sizeB = mix(mix([1.2, 1.4], watched, tallO), one, order);
  const yawB = Math.atan2(look.eye[0] - B[0], look.eye[2] - B[1]);
  const busy = star(look, {
    at: [B[0], Math.cos(pitchB) * sizeB[1] / 2 + Math.sin(pitchB) * .15 + (1 - order) * v.bob - drop(B), B[1]],
    w: sizeB[0], h: sizeB[1], pitch: pitchB, yaw: yawB * (1 - order), tint: [1, 1, 2, 0], f: sizeB[0] * .98, gaze: [Math.sin(p * 160) * .7, -.8], lid: .22, sign: 1,
  });

  // The big face looks for the one that asks, finds it, then looks at you.
  const search = p < .385 ? [0, 0] : p < .42 ? [3, -5] : p < .46 ? [2, 5] : [0, 0];
  const g = v.big(search);
  return {
    look, sky: v.sky, wipe: v.wipe, rim: sign < 1 ? 1 : null,
    crowdOf: sign < 1 ? (order > 0 ? 'all' : 'crowd') : null,
    common: {
      uEye: look.eye, uOrder: [order, 32, 38], uPic: [0, 0, 0], uPupil: [...g, ...g], uPupilOn: 1, uLid: v.bigLid,
      uBig: [O[0], O[1], mix(giant[0], .5, order), mix(giant[0] * .6, 0, order) * (1 - sign) + sign * 3], uMate: [B[0], B[1], 1 + tallO * 1.4, (1 - order) * (.4 + tallO * 1.1)],
      uSee: [...look.eye, step(p, .25, .285)], uLook: mix(.78, 1, step(p, .25, .3)),
      uT: v.t, uIn: v.enter, uCalm: awake, uPoke: v.poke(look), uRing: v.ring(look),
      uBend: bend, uSide: side, uClear: track(p, [0, 0], [.1, look.f / cam.px - 3.6], [.15, look.f / cam.px + .7], [.245, look.f / cam.px + .7], [.29, 0]),
    },
    stars: sign < 1 ? [asks, busy] : [asks],
  };
}

export function flight2(p, v) {
  const { w, h, H, box, wide, low } = v;
  const mid = (b, x = .5, y = .5) => [b.x + b.w * x, b.y + b.h * y];
  const [lb, ob, rb] = [box.looks, box.own, box.reads].map(b => ({ ...b, w: b.in }));
  // The tile's shadow on the screen grows as it turns, so it is sized by its turned width.
  const fit = (b, az, k = 1) => Math.min(b.w * (wide ? 1 : 1.02), b.h * (low ? 1 : 1.1)) / 64 / (Math.cos(az * deg) + Math.abs(Math.sin(az * deg))) * k;
  // On a big screen the AI that reads is a giant under the tile, so the two are fitted as one tall picture. The numbers below are shares of it.
  const big = wide && !low, readPx = big ? Math.min(fit(rb, 12, .94), (h - 90) / 120) : fit(rb, 12, .82);
  const readAt = big ? [rb.x + rb.w * .5, h / 2 + 25 - readPx * 27] : mid(rb, .44, wide ? .4 : .38);
  const cam = path(p, [
    [0, { at: [32, 0, 32], to: mid(lb), px: fit(lb, 9), el: 72 * deg, az: -9 * deg, fov: 24 * deg }],
    [.3, { at: [32, 0, 32], to: mid(lb), px: fit(lb, 9, 1.05), el: 74 * deg, az: 9 * deg, fov: 24 * deg }],
    [.4, { at: [32, 0, 32], to: mid(ob), px: fit(ob, 24, wide ? 1.02 : .98), el: 50 * deg, az: 24 * deg, fov: 24 * deg }],
    [.66, { at: [32, 0, 32], to: mid(ob), px: fit(ob, 14), el: 55 * deg, az: 14 * deg, fov: 24 * deg }],
    [.78, { at: [32, 0, 32], to: readAt, px: readPx, el: 60 * deg, az: -12 * deg, fov: 24 * deg }],
    [1, { at: [32, 0, 32], to: readAt, px: readPx * 1.02, el: 57 * deg, az: (big ? -13 : -18) * deg, fov: 24 * deg }],
  ]);
  cam.az += v.point[0] * v.hand * 5 * deg;
  cam.el = Math.min(89.9 * deg, cam.el - v.point[1] * v.hand * 4 * deg);
  const look = lens(cam, w, H, h);
  const turn = clamp((p - .32) / .12);
  const g = v.big(p < .1 ? [0, 0] : p < .2 ? [3, 5] : [0, 0]);
  const stars = [];
  const size = 3.2;
  if (turn < .5) stars.push(star(look, { at: [O[0], .16, O[1]], w: size, h: size, pitch: 90 * deg, yaw: 0, tint: [3, 3, 0, 0], f: size, gaze: [0, 0], sign: 0 }));

  // An AI comes to read. It looks at the screen, line by line, then at you.
  const come = step(p, .7, .77);
  if (come > 0) {
    const read = step(p, .76, .92), back = step(p, .92, .98), line = (read * 3) % 1;
    // It stands under the tile or at its corner, clear of the numbers and never off the screen.
    const px = (big ? 52 : 27) * cam.px, spot = big ? [readAt[0] + readPx * 14, h / 2 + 25 + readPx * 30] : look.seen([60, 0, 74]);
    const u = Math.min(spot[0], w - px * .66), y = mix(h + px, Math.min(spot[1], h - px * .68), come);
    const near = look.f / cam.px * .62, k = near / look.f; // closer than the tile, so it stands in front
    const at = look.eye.map((e, i) => e - look.z[i] * near + look.x[i] * (u - cam.to[0]) * k - look.y[i] * (y - cam.to[1]) * k);
    stars.push(star(look, {
      at, w: px * k, h: px * 1.12 * k, d: px * .1 * k, pitch: cam.el, yaw: cam.az + mix(big ? .3 : .5, .08, back), tint: [2, 2, 0, 0],
      f: px * .96 * k, gaze: mix(mix([-.95 + line * 1.1, .95 - Math.floor(read * 2.99) * .3], [0, 0], back), v.eye(null, [u, y]), v.hand * back), sign: 1, lid: v.blink,
    }));
  }
  return {
    look, sky: v.sky, wipe: v.wipe, rim: v.rim, crowdOf: 'full',
    common: {
      uEye: look.eye, uOrder: [1, 32, 32], uPic: [0, 1, turn], uPupil: [...g, ...g], uPupilOn: 1, uLid: v.bigLid,
      uBig: [O[0], O[1], 1, 0], uMate: [B[0], B[1], 1, 0], uSee: [...look.eye, 0], uLook: 1,
      uT: v.t, uIn: 1, uCalm: 0, uPoke: v.poke(look), uRing: v.ring(look), uBend: [32, 32, 0, 0], uSide: [1, 0], uClear: 0,
    },
    stars,
  };
}
