// Makes the pictures of the still edition, and the share picture, from the live scene.
// Run it from the site folder while `npm run preview` is up: node tools/stills.mjs http://127.0.0.1:4720/ [only one: share, or a shape such as side]
import { chromium } from 'playwright';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import fs from 'node:fs';
const [url, only] = process.argv.slice(2), out = 'src/stills/', list = JSON.parse(fs.readFileSync('src/stills.json', 'utf8'));
fs.mkdirSync(out, { recursive: true });
const shots = { flight: { hero: 0, miss: .29, rise: .6, needs: .93 }, flight2: { see: .16, reads: .53, safe: .9 } };
const b = await chromium.launch({ channel: 'chrome', args: ['--enable-gpu', '--use-angle=metal', '--ignore-gpu-blocklist'] });
const open = async (width, height, deviceScaleFactor) => {
  const p = await (await b.newContext({ viewport: { width, height }, deviceScaleFactor, isMobile: width < 600 })).newPage();
  await p.goto(url); await p.waitForTimeout(1800);
  if (!await p.evaluate(() => document.documentElement.classList.contains('live'))) throw new Error('no WebGL here');
  return p;
};
const go = (p, act, at) => p.evaluate(([act, at]) => { const el = document.getElementById(act), r = el.getBoundingClientRect(); scrollTo(0, 2 * Math.round((r.top + scrollY + at * (r.height - el.querySelector('.stage').offsetHeight)) / 2)); }, [act, at]); // whole dots at every scale used here, so no hairline shows at the foot
const packing = [], pack = promisify(execFile);
// On wide screens the picture lies over the words' column, so there its sky becomes see-through.
const webp = (png, file, sky) => {
  fs.writeFileSync(file + '.png', png);
  const clear = sky ? pack('ffmpeg', ['-y', '-loglevel', 'error', '-i', file + '.png', '-vf', `format=rgba,colorkey=${sky}:0.01:0`, file + '-clear.png']).then(() => fs.renameSync(file + '-clear.png', file + '.png')) : Promise.resolve();
  packing.push(clear.then(() => pack('cwebp', ['-quiet', '-lossless', '-z', '8', file + '.png', '-o', file + '.webp'])).then(() => fs.unlinkSync(file + '.png')));
};
const size = (px, k) => px.map(v => Math.round(v * k));

const wide = ['wide', 'square', 'short', 'side'];
await Promise.all([['tall', 390, 844, 2.5], ['small', 390, 664, 2.5], ['tablet', 768, 1024, 1.5], ['square', 1024, 768, 1.5], ['wide', 1440, 900, 1.5], ['short', 1280, 640, 1.5], ['side', 844, 390, 2.5]].filter(([kind]) => !only || kind === only).map(async ([kind, w, h, k]) => {
  const p = await open(w, h, k);
  for (const [act, parts] of Object.entries(shots)) for (const [name, at] of Object.entries(parts)) {
    await go(p, act, at);
    await p.waitForTimeout(4900); // until the scene has come to rest
    // Under the words, down to the foot of the screen. An even height is a whole number of dots. On half a dot, the last row shows the page behind.
    const top = wide.includes(kind) ? 0 : await p.evaluate(n => { const b = document.querySelector(`[data-pic="${n}"] .say`).getBoundingClientRect().bottom; return innerHeight - 2 * Math.floor((innerHeight - b) / 2); }, name);
    const hide = await p.addStyleTag({ content: '.bar { opacity: 0 !important } .say { visibility: hidden !important }' });
    let clip = { x: 0, y: top, width: w, height: h - top };
    // Held sideways, the picture has a place of its own beside the words. One row of faces runs on to the left of that, and none may be cut, so that picture starts sooner. The style sheet makes it fit.
    // An even number is a whole dot here. On half a dot, the last column shows the page behind.
    if (kind === 'side') { const x = await p.evaluate(n => { const s = document.querySelector(`[data-pic="${n}"] .say`); return 2 * Math.floor((s.getBoundingClientRect().left + parseFloat(getComputedStyle(s).maxWidth) + innerWidth * .015) / 2); }, name) - (name === 'miss' ? 24 : 0); clip = { x, y: 0, width: w - x, height: h }; }
    const field = wide.includes(kind) && kind !== 'side' && await p.evaluate(n => getComputedStyle(document.querySelector(`[data-pic="${n}"] .big`)).backgroundColor, name);
    if (field && !field.startsWith('rgb(')) throw new Error(`${name}: the words have no solid field to take the sky from, only ${field}`);
    const sky = field && '0x' + field.match(/\d+/g).map(v => (+v).toString(16).padStart(2, '0')).join('');
    webp(await p.screenshot({ clip }), `${out}${name}-${kind}`, sky);
    list[name][kind] = size([clip.width, clip.height], k);
    await hide.evaluate(n => n.remove());
  }
}));
fs.writeFileSync('src/stills.json', '{\n' + Object.entries(list).map(([n, v]) => `  "${n}": ${JSON.stringify(v)}`).join(',\n') + '\n}\n');

// The share picture shows one board and its two readers: you, who look at it, and your AI behind it.
if (!only || only === 'share') {
  const p = await open(1200, 630, 1);
  await p.addStyleTag({ content: '.bar .get, .sw, .places, .say p { display: none !important } .say { background: none !important } :root { --plate: 96px !important; --W: 505px !important; --bar: 142px !important } .bar { font-size: 25px }' });
  await p.evaluate(() => {
    const big = document.querySelector('#p-see .big');
    big.innerHTML = ['Boards for', 'you and', 'your AI.'].map(t => `<span class="ln" style="--z:.25;--m:.02;width:max-content">${t}</span>`).join('');
    for (const line of big.children) { let low = 50, high = 150; for (let i = 0; i < 16; i++) { const m = (low + high) / 2; line.style.setProperty('--s', m + '%'); line.offsetWidth > big.clientWidth ? high = m : low = m; } }
  });
  for (const height of [600, 630]) { await p.setViewportSize({ width: 1200, height }); await p.waitForTimeout(300); } // so the scene measures its new place
  await go(p, 'flight2', .16); await p.waitForTimeout(5200);
  await p.screenshot({ path: 'src/share.png' });
}
await Promise.all(packing);
await b.close();
