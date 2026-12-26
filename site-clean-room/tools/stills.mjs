// Makes the pictures of the still edition, and the share picture, from the live scene.
// Run it from site-clean-room/ while `npm run preview` is up: node tools/stills.mjs http://127.0.0.1:4720/ [share: only the share picture]
import { chromium } from 'playwright';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import fs from 'node:fs';
const url = process.argv[2], out = 'src/stills/', list = JSON.parse(fs.readFileSync('src/stills.json', 'utf8'));
fs.mkdirSync(out, { recursive: true });
const shots = { flight: { hero: 0, miss: .2, rise: .47, needs: .65, works: .75, waits: .85, idle: .95 }, flight2: { looks: .16, own: .56, reads: .85 } };
const signs = ['needs', 'works', 'waits', 'idle'];
const b = await chromium.launch({ channel: 'chrome', args: ['--enable-gpu', '--use-angle=metal', '--ignore-gpu-blocklist'] });
const open = async (width, height, deviceScaleFactor) => {
  const p = await (await b.newContext({ viewport: { width, height }, deviceScaleFactor, isMobile: width < 600 })).newPage();
  await p.goto(url); await p.waitForTimeout(1800);
  if (!await p.evaluate(() => document.documentElement.classList.contains('live'))) throw new Error('no WebGL here');
  return p;
};
const go = (p, act, at) => p.evaluate(([act, at]) => { const el = document.getElementById(act), r = el.getBoundingClientRect(); scrollTo(0, r.top + scrollY + at * (r.height - el.querySelector('.stage').offsetHeight)); }, [act, at]);
const packing = [], pack = promisify(execFile);
// On wide screens the picture lies over the words' column, so there its sky becomes see-through.
const webp = (png, file, sky) => {
  fs.writeFileSync(file + '.png', png);
  const clear = sky ? pack('ffmpeg', ['-y', '-loglevel', 'error', '-i', file + '.png', '-vf', `format=rgba,colorkey=${sky}:0.01:0`, file + '-clear.png']).then(() => fs.renameSync(file + '-clear.png', file + '.png')) : Promise.resolve();
  packing.push(clear.then(() => pack('cwebp', ['-quiet', '-lossless', '-z', '8', file + '.png', '-o', file + '.webp'])).then(() => fs.unlinkSync(file + '.png')));
};
const size = (px, k) => px.map(v => Math.round(v * k));

const wide = ['wide', 'square', 'short'];
if (process.argv[3] !== 'share') await Promise.all([['tall', 390, 844, 2.5], ['small', 390, 664, 2.5], ['tablet', 768, 1024, 1.5], ['square', 1024, 768, 1.5], ['wide', 1440, 900, 1.5], ['short', 1280, 640, 1.5]].map(async ([kind, w, h, k]) => {
  const p = await open(w, h, k);
  for (const [act, parts] of Object.entries(shots)) for (const [name, at] of Object.entries(parts)) {
    if (kind !== 'tall' && signs.includes(name)) continue;
    await go(p, act, at);
    await p.waitForTimeout(4900); // until the scene has come to rest
    const top = wide.includes(kind) ? 0 : await p.evaluate(n => Math.ceil(document.querySelector(`[data-pic="${n}"] .say`).getBoundingClientRect().bottom), signs.includes(name) ? 'waits' : name);
    const hide = await p.addStyleTag({ content: '.bar, .say { visibility: hidden !important }' });
    let clip = { x: 0, y: top, width: w, height: h - top };
    if (signs.includes(name)) clip = { x: 15, y: 402, width: 360, height: 398 };
    const field = wide.includes(kind) && await p.evaluate(n => getComputedStyle(document.querySelector(`[data-pic="${n}"] .big`)).backgroundColor, name);
    if (field && !field.startsWith('rgb(')) throw new Error(`${name}: the words have no solid field to take the sky from, only ${field}`);
    const sky = field && '0x' + field.match(/\d+/g).map(v => (+v).toString(16).padStart(2, '0')).join('');
    webp(await p.screenshot({ clip }), `${out}${name}-${kind}`, sky);
    list[name][kind] = size([clip.width, clip.height], k);
    await hide.evaluate(n => n.remove());
  }
}));
fs.writeFileSync('src/stills.json', '{\n' + Object.entries(list).map(([n, v]) => `  "${n}": ${JSON.stringify(v)}`).join(',\n') + '\n}\n');

const p = await open(1200, 630, 1);
await p.addStyleTag({ content: '.get, .say p { display: none !important } .say { background: none !important } :root { --W: 560px !important; --bar: 108px !important } .bar { top: 26px !important; transform: scale(1.25); transform-origin: 0 0 }' });
await p.evaluate(() => dispatchEvent(new Event('resize'))); await p.waitForTimeout(5200);
await p.screenshot({ path: 'src/share.png' });
await Promise.all(packing);
await b.close();
