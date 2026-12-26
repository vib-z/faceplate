// Sets the big type. For every heading in src/index.html it works out, from the drawn letters:
//   --s  how far each line stretches, so its ink fills the block from edge to edge
//   --l  the step to the left that puts the first letter's ink exactly on the margin
//   --m  the space above each line, so the gap between the ink of two lines is always the same
//   --e  the space under the heading, measured from its lowest ink
// Sizes are shares of the block's width, so they hold at any screen size.
// A heading marked data-line stands on one line on wide screens, so it gets --ws, --wm and --we for that too.
// Run it from the site folder: node tools/fit.mjs
import fs from 'node:fs';
import { chromium } from 'playwright';
const root = process.cwd() + '/', file = root + 'src/index.html';
const GAP = 28, NEAR = 12, LEAD = .84, W = 1000;
let html = fs.readFileSync(file, 'utf8');
const font = fs.readFileSync(root + 'src/fonts/anybody.woff2').toString('base64');
const b = await chromium.launch({ channel: 'chrome' }), p = await b.newPage({ viewport: { width: 1200, height: 900 } });
await p.setContent(`<style>@font-face{font-family:A;src:url(data:font/woff2;base64,${font});font-weight:500 900;font-stretch:50% 150%}
body{margin:0}.q{font:900 100px A;letter-spacing:-.02em;white-space:nowrap}svg{display:block}text{font-family:A;font-weight:900;letter-spacing:-.02em}
.ln{display:block;white-space:nowrap;font-family:A;font-weight:900;letter-spacing:-.02em;line-height:${LEAD}}</style><span class=q id=s>x</span><div id=r></div>`);
await p.evaluate(() => document.fonts.load('900 100px A'));

const stretch = (text, z) => p.evaluate(({ text, z }) => {
  const s = document.getElementById('s'); s.textContent = text;
  const w = q => { s.style.fontStretch = q + '%'; return (s.getBoundingClientRect().width + 2) / 100 * z; };
  let lo = 50, hi = 150; for (let i = 0; i < 20; i++) { const m = (lo + hi) / 2; w(m) > 1 ? hi = m : lo = m; }
  return { s: +lo.toFixed(1), fill: w(lo) };
}, { text, z });

// Ink above and below the baseline, column by column.
async function ink(text, z, s) {
  await p.evaluate(({ text, z, s, W }) => { document.getElementById('r').innerHTML = `<svg width=1150 height=700><text x=50 y=400 font-size=${z * W} style="font-stretch:${s}%"></text></svg>`; document.querySelector('text').textContent = text; }, { text, z, s, W });
  const png = (await p.locator('svg').screenshot()).toString('base64');
  return p.evaluate(async png => {
    const im = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob()), c = new OffscreenCanvas(im.width, im.height), g = c.getContext('2d');
    g.drawImage(im, 0, 0); const d = g.getImageData(0, 0, im.width, im.height).data, top = [], bottom = [];
    for (let x = 0; x < im.width; x++) { let t = null, l = null; for (let y = 0; y < im.height; y++) if (d[(y * im.width + x) * 4] < 128) { t ??= y - 400; l = y - 400 + 1; } top.push(t); bottom.push(l); }
    return { top, bottom };
  }, png);
}
const baselines = lines => p.evaluate(({ lines, W }) => {
  const r = document.getElementById('r');
  r.innerHTML = '<h2 style="margin:0">' + lines.map(l => `<span class=ln style="font-size:${l.z * W}px;font-stretch:${l.s}%">${l.text}<i style="display:inline-block"></i></span>`).join('') + '</h2>';
  const box = r.firstChild.getBoundingClientRect();
  return { at: [...r.querySelectorAll('i')].map(i => i.getBoundingClientRect().bottom - box.top), height: box.height };
}, { lines, W });
// The font leaves blank space beside each letter, a lot of it next to a wide capital I. So the last step fits the ink itself.
const edges = i => [i.top.findIndex(v => v !== null) - 50, i.top.findLastIndex(v => v !== null) + 1 - 50];
async function fill(text, z) {
  let { s } = await stretch(text, z), i, a, b;
  for (let n = 0; n < 5; n++) { i = await ink(text, z, s); [a, b] = edges(i); if (Math.abs(b - a - (W - 2)) < 1.5) break; s = +Math.max(50, Math.min(150, s * (W - 2) / (b - a))).toFixed(1); }
  if (b - a < W * .985) console.log('<-- does not fill:', text, (b - a) / W);
  return { s, ink: i, l: -a };
}
const least = a => Math.min(...a.filter(v => v !== null)), most = a => Math.max(...a.filter(v => v !== null)), short = v => String(+(v / W).toFixed(4)).replace(/^(-?)0\./, '$1.');

const parts = [...html.matchAll(/<(h[123]) class="big"([^>]*)>(.*?)<\/\1>/g)];
for (const [whole, tag, marks, body] of parts) {
  const line = marks.includes('data-line');
  const lines = [...body.matchAll(/data-z="([\d.]+)"[^>]*>([^<]*)</g)].map(m => ({ z: +m[1], raw: m[2], text: m[2].trim() }));
  for (const l of lines) Object.assign(l, await fill(l.text, l.z));
  const base = await baselines(lines);
  let used = 0;
  lines.forEach((l, i) => {
    if (!i) l.m = -(base.at[0] + least(l.ink.top));
    else {
      let need = 0; const a = lines[i - 1].ink.bottom, c = l.ink.top;
      for (let x = 0; x < a.length; x++) if (a[x] !== null) for (let d = -NEAR; d <= NEAR; d++) if (c[x + d] != null) need = Math.max(need, a[x] - c[x + d]);
      l.m = need + GAP - (base.at[i] - base.at[i - 1]);
    }
    used += l.m;
  });
  const last = lines.at(-1), e = base.at.at(-1) + most(last.ink.bottom) - base.height;
  let style = `--e:${short(e)}`;
  if (line) {
    const text = lines.map(l => l.text).join(' '), z = .118, q = await stretch(text, z), i = await ink(text, z, q.s), n = await baselines([{ z, s: q.s, text }]);
    style += `;--ws:${q.s}%;--wm:${short(-(n.at[0] + least(i.top)))};--we:${short(n.at[0] + most(i.bottom) - n.height)}`;
  }
  const next = `<${tag} class="big"${marks.replace(/ style="[^"]*"/, '')} style="${style}">` + lines.map(l => { const z = String(l.z).replace(/^0/, ''); return `<span class="ln" data-z="${z}" style="--z:${z};--s:${l.s}%;--m:${short(l.m)};--l:${short(l.l)}">${l.raw}</span>`; }).join('') + `</${tag}>`;
  html = html.replace(whole, next);
  console.log(lines.map(l => `${l.text} ${l.s}% ${short(l.m)} left ${short(l.l)}`).join(' | '), '|', style);
}
fs.writeFileSync(file, html);

// The names of the boards and of their groups: each fills its window, or gets as wide as it can. A letter is .148 of the window high; style.css knows that number too.
const list = root + 'src/names.json', groups = JSON.parse(fs.readFileSync(list, 'utf8'));
for (const group of groups) { group[2] = Math.min(100, (await stretch(group[0], .148)).s); for (const b of group[1]) b[3] = (await stretch(b[1], .148)).s; }
fs.writeFileSync(list, '[\n' + groups.map(([title, boards, s]) => `  [${JSON.stringify(title)}, [\n${boards.map(b => `    ${JSON.stringify(b).replace(/,(?=")/g, ', ').replace(/,(?=[\d.]+\]$)/, ', ')}`).join(',\n')}\n  ], ${s}]`).join(',\n') + '\n]\n');
await b.close();
