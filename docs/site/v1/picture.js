// The number is how much of the noise has become a picture: logs, then bars, then a curve, then a face.

/** Every look has the same names. logs, bars, curve and mark say how much of each picture is there. */
export const looks = [
  { at: 0, top: '#17161f', mid: '#14141f', low: '#0f0f18', tone: '#50526a', logs: 1, bars: 0, curve: 0, mark: 0 },
  { at: 0.35, top: '#04303a', mid: '#032a34', low: '#02232c', tone: '#0b4a57', logs: 0, bars: 1, curve: 0, mark: 0 },
  { at: 0.5, top: '#053a46', mid: '#04323d', low: '#032b35', tone: '#0f5f6e', logs: 0, bars: 1, curve: 0, mark: 0 },
  // Straight from deep teal to paper would lead through a dead grey.
  { at: 0.58, top: '#4fb9c8', mid: '#44b0c0', low: '#3aa5b5', tone: '#86d8e2', logs: 0, bars: 0.55, curve: 0.35, mark: 0 },
  { at: 0.66, top: '#fbf9f4', mid: '#f8f5ee', low: '#f4f0e6', tone: '#a9e6ec', logs: 0, bars: 0, curve: 1, mark: 0 },
  { at: 1, top: '#4bdaeb', mid: '#42d6e8', low: '#3acfe1', tone: '#2fbccd', logs: 0, bars: 0, curve: 0, mark: 1 },
];
export const behind = ['top', 'mid', 'low'];
export const inks = { dark: '#0a0a0a', light: '#ffffff' };
/** Every colour that words have on the ground with each ink. The dial rests only where all of them can be read. */
export const words = { dark: ['#0e1c22', '#6a3e00', '#1341a3'], light: ['#ffffff', '#f9e2af', '#a9c8ff'] };

/** How many places can hush the cells at once. */
export const HUSHES = 8;
/** One pixel of the shader is this many CSS pixels. A character is 2 by 4 of them. */
export const UNIT = 4;

/**
 * Everything is drawn in whole cells. Fed from outside, all in pixels of the shader from the top left:
 *   hush[n]  boxes that words stand in, as left, top, right, bottom
 *   face     left, top, size of one step of the mark, and 1 when it is on the page
 *   eyes     how far the left and the right eye are open, and where they look: -1 to 1 across and down
 *   mood     how much the eyes are stars, and how much the mouth smiles
 */
export const picture = `
uniform vec4 hush[${HUSHES}], face, eyes, mood;

const vec3 BLACK = vec3(.039), PAPER = vec3(.988), CYAN = vec3(.259, .839, .910);
const vec3 WARN = vec3(.976, .886, .686), WAIT = vec3(.537, .706, .980);
// The terminal's own colours: red, green, yellow, blue, pink, cyan.
const vec3 INKS[6] = vec3[6](vec3(.953, .545, .659), vec3(.651, .890, .631), vec3(.976, .886, .686), vec3(.537, .706, .980), vec3(.961, .761, .906), vec3(.498, .863, .918));
// A star in 11 by 11 cells, one number for each row.
const int STAR[11] = int[11](32, 112, 112, 2047, 1022, 508, 248, 508, 476, 910, 514);
// Context used by each of the seven demo sessions, in shares of 150k.
const float USED[7] = float[7](.96, .55, .15, .67, .27, .79, .39);

bool within(vec2 p, float x0, float y0, float x1, float y1) { return p.x >= x0 && p.y >= y0 && p.x < x1 && p.y < y1; }

// Words of the page stand somewhere between two cells of a line.
bool taken(float from, float to, float line) {
  for (int i = 0; i < ${HUSHES}; i++) if (line >= floor(hush[i].y / 4.) - 1. && line <= ceil(hush[i].w / 4.) && to > floor(hush[i].x / 2.) - 2. && from < ceil(hush[i].z / 2.) + 2.) return true;
  return false;
}

// Log lines in columns. Each column runs at its own pace, one whole line at a time.
vec4 logs_(vec2 p, vec2 cell) {
  float all = size.x / 2., count = max(2., floor(all / 25.)), wide = floor(all / count);
  float s = min(floor(cell.x / wide), count - 1.), x = cell.x - s * wide;
  vec3 own = rnd(vec2(s, 1.), 2.);
  float t = seconds * (.7 + 1.5 * own.x) + own.y * 40.;
  float line = cell.y + floor(t + .9 * sin(t));
  vec3 r = rnd(vec2(line, s), 3.);
  if (r.x < .1 || x >= wide - 2.) return vec4(0);
  vec3 c = tone;
  if (x >= 5.) {
    if (x == 5. || x == 9.) return vec4(0);
    // Words of the log go as a whole, with everything behind them on the line. No loose end stays.
    if (x < 9. && taken(s * wide, s * wide + 14., cell.y)) return vec4(0);
    if (x < 9.) c = r.y < .06 ? INKS[0] : r.y < .16 ? INKS[2] : mix(tone, INKS[5], .55);
    else {
      if (x > 10. + r.z * wide) return vec4(0);
      float k = x + floor(r.y * 6.), slot = floor(k / 7.);
      vec3 w = rnd(vec2(line * 8. + slot, s), 4.);
      float start = x - k + slot * 7., end = start + 2. + floor(w.x * 4.);
      if (x > end || start < 10. || end > min(wide - 3., 10. + r.z * wide) || taken(s * wide, s * wide + end + 1., cell.y)) return vec4(0);
      c = w.y < .5 ? tone * 1.35 : INKS[int(w.z * 5.99)] * (.55 + .45 * w.y);
    }
  } else if (x > 3. || taken(s * wide, s * wide + 14., cell.y)) return vec4(0);
  // Bodies of letters, with a few that reach up or down.
  float y = p.y - cell.y * 4., tall = rnd(vec2(p.x, line), 5.).x;
  bool on = y > 1. && y < 3. || y < 1. && tall > .72 || y > 3. && tall < .1;
  return vec4(c, on ? 1. : 0.);
}

// Seven bars, one for each session. The two that want something are lit.
vec4 bars_(vec2 p, vec2 cell) {
  float rows = floor(size.y / 4.), step_ = rows / 7., band = min(6., floor(cell.y / step_)), y = cell.y - floor(band * step_);
  if (y < 1. || y >= floor(step_) - 1.) return vec4(0);
  int i = int(band);
  float cells = floor(size.x / 2.), end = floor(cells * USED[i]);
  if (cell.x >= end) return vec4(0);
  vec3 c = tone * (.72 + .28 * cell.x / end);
  float lit = i == 0 ? eyes.x : i == 1 ? eyes.y : 0.;
  c = mix(c, i == 0 ? WARN : WAIT, step(rnd(cell, 6.).x, lit));
  // Work goes on at the end of the others.
  float edge = end - cell.x;
  if (lit < .5 && edge < 9.) return vec4(tone * 1.5, step(rnd(vec2(cell.x + floor(seconds * 3.), band), 7.).x, edge / 9.));
  return vec4(c, 1);
}

// One calm area chart along the bottom.
vec4 curve_(vec2 p, vec2 cell) {
  float x = cell.x * .016;
  float top = size.y * (.74 - .17 * layers(vec2(x - seconds * .017, seconds * .006), 3));
  float back = size.y * (.68 - .2 * layers(vec2(x * .8 - seconds * .007 + 40., 3.), 3));
  float depth = p.y - top, far = p.y - back;
  if (depth > 0.) {
    if (depth < 2.) return vec4(tone * .82, 1);
    return vec4(tone, step(rnd(floor(p / 2.), 8.).x, .5 - depth / size.y));
  }
  if (far > 0. && far < 1.) return vec4(tone * .9, 1);
  return vec4(0);
}

// Faceplate's mark on its own 32 steps: two panes, a prompt in each, and a line below.
vec4 mark_(vec2 p) {
  vec2 g = (p - face.xy) / face.z, q = floor(g) + .5;
  float asleep = 1. - max(eyes.x, eyes.y);
  if (asleep > .5) for (int i = 0; i < 3; i++) {
    // It snores: three letters, one after the other, each larger than the last.
    float big = max(1., floor(face.z * (.4 + .2 * float(i))));
    vec2 z = floor((p - face.xy - floor(face.z * vec2(23. + 2.9 * float(i), -2.6 - 1.9 * float(i)))) / big);
    if (fract(seconds * .3) > .12 + .2 * float(i) && within(z, 0., 0., 4., 5.) && (z.y == 0. || z.y == 4. || z.x + z.y == 4.)) return vec4(BLACK, 1);
  }
  if (!within(q, 0., 0., 32., 32.)) return vec4(0);
  vec2 rim = min(q, 32. - q);
  if (rim.x + rim.y < 4.) return vec4(0);
  vec3 c = BLACK;
  if (within(q, 4., 20., 28., 26.)) {
    float side = abs(q.x - 16.);
    // The mouth: a straight line, or one whose ends go up.
    bool line = mood.y > rnd(q, 13.).x
      ? q.y > 21. && (q.y < 22. ? side > 7. && side < 9. : q.y < 23. ? side > 6. && side < 8. : q.y < 24. ? side < 7. : q.y < 25. && side < 6.)
      : within(q, 8., 22., 24., 24.);
    c = line ? BLACK : PAPER;
  }
  bool left = within(q, 4., 6., 15., 18.), right = within(q, 17., 6., 28., 18.);
  if (left || right) {
    float open = left ? eyes.x : eyes.y;
    c = mix(BLACK, left ? PAPER : CYAN, .3 + .7 * open);
    open *= step(.028, fract(seconds / 5.1));
    vec2 e = q - vec2(left ? 4. : 17., 6.) - (open > .5 ? floor(vec2(eyes.z, eyes.w * 2.) + .5) : vec2(0));
    bool prompt = abs(e.x - (6. - abs(e.y - 6.))) < 1.1 && abs(e.y - 6.) < 3. || within(e, 7., 7., 9., 9.);
    if (open > .5 ? prompt : within(e, 2., 6., 9., 7.)) c = BLACK;
    if (mood.x > rnd(q, 12.).x) {
      // The stars hop, one after the other. They fill the eye, so they do not look around.
      vec2 at = floor(q - vec2(left ? 4. : 17., 6. + step(.5, fract(seconds * .8 + (left ? 0. : .5)))));
      c = within(at, 0., 0., 11., 11.) && (STAR[int(at.y)] >> int(at.x) & 1) == 1 ? WARN : BLACK;
    }
  }
  return vec4(c, 1);
}

vec3 picture(vec2 at, float wide) {
  vec2 p = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y), cell = floor(p / vec2(2., 4.));
  vec3 c = mix(mix(low, mid, smoothstep(0., .5, at.y)), top, smoothstep(.5, 1., at.y));
  // Cells give way to words, a little unevenly from line to line.
  float ragged = floor(rnd(vec2(cell.y, 0.), 9.).x * 5.);
  bool quiet = false;
  // Words near the left edge keep the whole margin free: a few cells there would only be crumbs.
  for (int i = 0; i < ${HUSHES}; i++) quiet = quiet || within(cell, hush[i].x < size.x * .1 ? 0. : floor(hush[i].x / 2.) - 2. - ragged, floor(hush[i].y / 4.) - 1., ceil(hush[i].z / 2.) + 2. + ragged, ceil(hush[i].w / 4.) + 1.);
  // Things change over in runs of eight cells, so a line falls into place as pieces of a line.
  vec3 turn = rnd(vec2(floor(cell.x / 8.), cell.y), 10.);
  if (logs > turn.x || !quiet) {
    vec4 one = logs > turn.x ? logs_(p, cell) : bars > 1. - turn.x ? bars_(p, cell) : curve > turn.y ? curve_(p, cell) : vec4(0);
    c = mix(c, one.rgb, one.a);
  }
  if (face.w > 0. && mark > rnd(floor((p - face.xy) / face.z), 11.).x) { vec4 m = mark_(p); c = mix(c, m.rgb, m.a); }
  return c;
}`;
