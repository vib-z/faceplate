// Every pixel is one of four flat colours. Orange only ever means "needs you".
const colours = `
const vec3 K = vec3(.0392), W = vec3(.9882), C = vec3(.2588, .8392, .9098), O = vec3(1., .3333, .0706);
vec3 paint(float c) { return c > 2.5 ? O : c > 1.5 ? C : c > .5 ? W : K; }`;

// A job's mouth is its sign: 0 needs you, 1 working, 2 waiting for you, 3 idle.
const shapes = `
float box(vec2 p, vec2 h) { vec2 d = abs(p) - h; return length(max(d, 0.)) + min(max(d.x, d.y), 0.); }
float mouth(vec2 p, float r, float s) {
  float l = length(p);
  if (s < .5) { p.y += r * .28; p.x = abs(p.x); return max(dot(p, vec2(.866, .5)) - r * .64, -p.y - r * .64); }
  if (s < 1.5) return min(abs(l - r * .85) - r * .15, max(l - r, p.x));
  if (s < 2.5) return l - r;
  return abs(l - r * .8) - r * .2;
}
float fill(float d) { return clamp(.5 - d / max(fwidth(d), 1e-5), 0., 1.); }`;

// The ground curves away from one point, like a very small planet. uBend: where, then how much sideways and away.
const curve = `
uniform vec4 uBend;
uniform vec2 uSide;
vec2 along(vec2 p) { vec2 d = p - uBend.xy; return vec2(dot(d, uSide), dot(d, vec2(-uSide.y, uSide.x))); }
float drop(vec2 p) { vec2 a = along(p); return dot(a * a, uBend.zw); }`;

const plate = `
layout(location = 0) in vec4 a0; // corner sign, arc direction
layout(location = 1) in vec2 a1; // front or back, which face
vec3 slab(vec3 size, float r) { return vec3(a0.xy * (size.xy * .5 - r) + a0.zw * r, a1.x * size.z * .5); }
vec3 turn(vec3 l, float pitch, float yaw) {
  float c = cos(pitch), s = sin(pitch);
  l = vec3(l.x, l.y * c + l.z * s, l.z * c - l.y * s);
  c = cos(yaw); s = sin(yaw);
  return vec3(l.x * c + l.z * s, l.y, l.z * c - l.x * s);
}`;

export const crowdVS = `#version 300 es
precision highp float;
precision highp usampler2DArray;
${plate}${curve}
layout(location = 2) in vec2 cell;
layout(location = 3) in vec4 r;
uniform mat4 uVP;
uniform vec3 uEye, uOrder, uPic;
uniform vec4 uPupil, uBig, uMate, uPoke, uRing, uSee;
uniform float uT, uIn, uLook, uPupilOn, uCalm, uLid, uClear;
uniform usampler2DArray uPics;
out vec2 vP;
flat out vec2 vH;
flat out vec4 vId;
flat out vec4 vEye, vMood;
const float PI = 3.14159265;

float prompt(vec2 p) {
  float d = abs(p.y - 24.);
  float chevron = max((abs(p.x - 19.5 + d) - 2.) * .7071, d - 6.);
  vec2 b = abs(p - vec2(24., 28.)) - 2.;
  return min(chevron, max(b.x, b.y));
}
vec2 crowdOut(vec2 p, vec4 big) {
  vec2 v = p - big.xy;
  float l = max(length(v), .001);
  return p + v / l * big.w * exp(-l * l / (big.z * big.z));
}
void main() {
  vec2 at = cell + .5;
  uvec2 A = texelFetch(uPics, ivec3(cell, int(uPic.x)), 0).rg, B = texelFetch(uPics, ivec3(cell, int(uPic.y)), 0).rg;
  float q = clamp(uPic.z * 1.7 - at.x / 64. * .5 - r.x * .2, 0., 1.);
  q = q * q * (3. - 2. * q);
  float cA = float(A.r), cB = float(B.r);
  float dark = cA < .5 ? 1. : 0., darkB = cB < .5 ? 1. : 0.;
  if (uPupilOn > .5 && cA > .5 && at.y < 38.) {
    vec2 g = at.x < 32. ? uPupil.xy : uPupil.zw;
    dark = 1. - smoothstep(-.3, .3, prompt(at - g - vec2(at.x < 32. ? 0. : 26., 0.)));
    dark = max(dark, smoothstep(-.7, .7, abs(at.y - 24.) - mix(13.5, 1.1, uLid)));
  }
  float kind = q < .5 ? cA : cB;
  if (kind < .5) kind = max(cA, cB);
  float tall = mix(float(A.g), float(B.g), q) / 8.;
  float flip = mix(dark, darkB, q) * PI;

  float o = clamp(uOrder.x * 1.9 - distance(at, uOrder.yz) / 64. * .9, 0., 1.);
  o = o * o * (3. - 2. * o);

  float up = clamp(uIn * 2.2 - (64. - at.y) / 64. * .9 - r.x * .3, 0., 1.);
  up = 1. - pow(1. - up, 3.) * cos(up * 7.);
  if (cA < .5) up = 0.;

  vec2 p = mix(at + (r.zw - .5) * .34, at, o);
  p = crowdOut(crowdOut(p, uBig), uMate);
  // Whoever stands between the reader and the story ducks into the floor.
  float duck = uClear > 0. ? 1. - smoothstep(uClear - 1.2, uClear, distance(p, uEye.xz) + r.x * .5) : 0.;
  vec3 size = mix(vec3(.74 + .16 * r.x, .82 + .7 * r.y * r.y, .17), vec3(1., 1., .3 + tall), o);
  float state = r.w < .82 ? 1. : r.w < .92 ? 2. : 3.;

  vec3 toEye = uEye - vec3(p.x, .6, p.y);
  float yaw = mix((r.z - .5) * 2.3, atan(toEye.x, toEye.z), uLook) * (1. - o);
  float stand = mix(PI * 1.5, atan(toEye.y, length(toEye.xz)) * uLook, up);
  float pitch = mix(stand, PI * .5 + flip, o);

  float near = distance(p, uPoke.xy), wave = distance(p, uRing.xy) - uRing.z;
  float hop = uPoke.z * exp(-near * near / 5.) * .5 + uRing.w * exp(-wave * wave / 3.) * 1.4;
  hop += (1. - o) * uCalm * (state == 1. ? .035 * abs(sin(uT * 5. + r.x * 40.)) : 0.);
  if (cA < .5) hop *= o;

  float round = mix(.15, .1, o), lean = -atan(2. * uBend.z * along(p).x) * .8;
  vec3 l = slab(size, round);
  l.xy = vec2(l.x * cos(lean) - l.y * sin(lean), l.y * cos(lean) + l.x * sin(lean));
  vec3 w = turn(l, pitch, yaw);
  w.xz -= uSide * sin(lean) * size.y * .5 * up;
  w += vec3(p.x, abs(cos(pitch)) * size.y * .5 + abs(sin(pitch)) * size.z * .5 + hop - drop(p) - duck * 2.6, p.y);
  gl_Position = uVP * vec4(w, 1.);

  vP = a0.xy * (size.xy * .5 - round) + a0.zw * round;
  vH = size.xy * .5;
  vId = vec4(a1.y, kind, state, max(flip / PI * o, (1. - up) * (1. - o)));
  float step1 = floor(uT * 1.6 + r.y * 20.);
  vec2 g = vec2(fract(r.x * 7. + step1 * .618) * 1.7 - .85, -.8);
  if (state == 2.) g = vec2(0., .1);
  vec3 c = vec3(p.x, size.y * .5, p.y), v = uSee.xyz - c;
  vec3 right = turn(vec3(1., 0., 0.), pitch, yaw), above = turn(vec3(0., 1., 0.), pitch, yaw);
  vec2 s = vec2(dot(v, right), dot(v, above)) / (length(v) * .55 + .01);
  g = mix(g, clamp(s, -1., 1.), uSee.w * (1. - o));
  float blink = step(fract(uT * .21 + r.x * 9.), .035);
  vEye = vec4(.12 + .055 * r.y, .1 + .085 * r.x, .19 + .035 * r.z, .13 + .05 * r.w) * vec4(1., 1., size.x / .86, 1.);
  vMood = vec4(g, state == 3. ? .93 : max(blink, state == 1. ? .2 * r.z : 0.), .11 + .055 * r.z);
}`;

export const crowdFS = `#version 300 es
precision highp float;
${colours}${shapes}
in vec2 vP;
flat in vec2 vH;
flat in vec4 vId;
flat in vec4 vEye, vMood;
uniform vec3 uOrder;
out vec4 colour;
void main() {
  vec3 base = paint(vId.y);
  if (vId.x > 1.5) base = vId.w > .6 ? K : vId.y > 1.5 ? W : C;
  else if (vId.x > .5) base = K;
  else {
    float px = length(fwidth(vP));
    float eyeY = vH.y - .2 - vEye.w * .9;
    vec2 e = vec2(abs(vP.x) - vEye.z, vP.y - eyeY);
    float open = 1. - vMood.z;
    float ink = fill(box(e, vec2(vEye.x, max(vEye.y * open, .018))));
    vec2 ps = vEye.xy * .44, side = vec2(vP.x < 0. ? -vEye.z : vEye.z, eyeY);
    ink *= 1. - fill(box(vP - side - vMood.xy * (vEye.xy - ps) * .92, ps)) * step(.5, open);
    ink = max(ink, fill(mouth(vP - vec2(0., -vH.y + .13 + vMood.w), vMood.w, vId.z)));
    ink = max(ink, fill(-(box(vP, vH - .13) - .13 + .03)) * (1. - uOrder.x));
    base = mix(base, K, ink * (1. - smoothstep(.05, .125, px)));
  }
  colour = vec4(base, 1.);
}`;

// The few plates with a part to play: the one that asks, the one you watch, the ones that read.
export const starVS = `#version 300 es
precision highp float;
${plate}
uniform mat4 uVP;
uniform vec3 uAt, uSize;
uniform vec3 uTurn; // pitch, yaw, corner
out vec2 vP;
flat out float vFace;
void main() {
  vec3 l = slab(uSize, uTurn.z);
  gl_Position = uVP * vec4(uAt + turn(l, uTurn.x, uTurn.y), 1.);
  vP = l.xy;
  vFace = a1.y;
}`;

export const starFS = `#version 300 es
precision highp float;
${colours}${shapes}
in vec2 vP;
flat in float vFace;
uniform vec4 uTint;   // colour now, colour next, side, back
uniform float uWipe;  // everything above this line already has the next colour
uniform vec4 uEyes;   // half width, half height, distance from the middle, height
uniform vec4 uLook2;  // pupil x, pupil y, pupil size, lid
uniform vec4 uMouth;  // x, y, size, which sign (blends)
out vec4 colour;
void main() {
  if (vFace > .5) { colour = vec4(paint(vFace > 1.5 ? uTint.z : uTint.w), 1.); return; }
  float now = gl_FragCoord.y > uWipe ? uTint.y : uTint.x;
  vec3 base = paint(now), dark = now < .5 ? W : K;
  float open = 1. - uLook2.w;
  vec2 mid = vec2(vP.x < 0. ? -uEyes.z : uEyes.z, uEyes.w);
  float ink = fill(box(vP - mid, vec2(uEyes.x, max(uEyes.y * open, uEyes.y * .09))));
  vec2 ps = uEyes.xy * uLook2.z;
  float hold = fill(box(vP - mid - uLook2.xy * (uEyes.xy - ps) * .9, vec2(ps.x, min(ps.y, max(uEyes.y * open - uEyes.y * .1, 0.)))));
  ink *= 1. - hold * step(.12, open);
  vec2 m = vP - uMouth.xy;
  float s = floor(uMouth.w), f = uMouth.w - s;
  float d = mix(mouth(m, uMouth.z, s), mouth(m, uMouth.z, min(s + 1., 3.)), f);
  ink = max(ink, fill(d));
  colour = vec4(mix(base, dark, ink * (1. - smoothstep(.05, .125, length(fwidth(vP)) / (uEyes.x * 6.)))), 1.);
}`;

export const tileVS = `#version 300 es
precision highp float;
layout(location = 0) in vec4 a;
uniform mat4 uVP;
flat out float vSide;
${curve}
void main() { vSide = a.w; gl_Position = uVP * vec4(a.x, a.y - drop(a.xz), a.z, 1.); }`;
export const tileFS = `#version 300 es
precision highp float;
${colours}
flat in float vSide;
uniform float uRim;
out vec4 colour;
void main() { colour = vec4(vSide > .5 ? paint(uRim) : K, 1.); }`;
