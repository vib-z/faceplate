// Builds dist. Plain static files, relative links, works from any folder.
import { build, transform } from 'esbuild';
import { cp, mkdir, readFile, writeFile, readdir, rm } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const out = 'dist';
if (existsSync(out)) for (const f of await readdir(out)) await rm(`${out}/${f}`, { recursive: true });
await mkdir(out, { recursive: true });

const read = f => readFile(`src/${f}`, 'utf8');
const sign = id => `<svg class="sg"><use href="#s-${id}"/></svg>`;
const cells = ([id, state, project, ago, title, tool], when = '') => `<div class="cells ${when}">`
  + `<span class="st">${sign(id === 'asks' ? 'needs' : id)}${state}</span><span class="pj">${project}</span><span class="ago">${ago}</span>`
  + `<span class="ti">${title}</span><span class="tool">${tool}</span></div>`;
// The job that asks is drawn twice: busy, then asking. The page shows the second one, at the top, unless a script plays the change.
const row = r => `<div class="row row-${r[0]}">${r[0] === 'asks' ? cells(['works', 'working', r[2], '14s ago', r[4], r[5]], 'was') + cells(r, 'now') : cells(r)}</div>`;

// The still edition's pictures, made from the live scene by tools/stills.mjs. The live edition never loads them.
const stills = JSON.parse(await read('stills.json'));
// Each is drawn once for every shape of screen, so the picture never runs behind the words.
const shapes = { side: '(min-width: 560px) and (max-height: 560px) and (min-aspect-ratio: 4/3)', short: '(min-width: 800px) and (min-aspect-ratio: 9/5)', wide: '(min-width: 800px) and (min-aspect-ratio: 3/2)', square: '(min-width: 800px) and (min-aspect-ratio: 21/20)', tablet: '(min-width: 600px)', small: '(max-height: 720px)' };
const still = name => {
  const { alt, tall, ...rest } = stills[name];
  const size = ([w, h]) => `width="${w}" height="${h}"`;
  const sources = Object.keys(shapes).filter(k => rest[k]).map(k => `<source media="${shapes[k]}" srcset="stills/${name}-${k}.webp" ${size(rest[k])}>`).join('');
  return `<picture class="still">${sources}<img src="stills/${name}-tall.webp" ${size(tall)} alt="${alt}" loading="lazy" decoding="async"></picture>`;
};

let html = await read('index.html');
html = html
  .replace('/*LIVE*/', (await transform(await read('live.js'), { minify: true })).code.trim())
  .replace('<!--APP-->', (await read('app.html')).replace('<!--ROWS-->', JSON.parse(await read('rows.json')).map(row).join('\n    ')))
  // Long commands may only break between their parts. The text itself stays exactly the same.
  .replace(/(<code[^>]*>)([^<]*)(<\/code>)/g, (_, a, text, b) => a + text.split(/(?<=[^|] )|(?<=:\/\/)|(?<=\w\/)|(?<=faceplate-)/).map(t => t.replace(/^(.*\S)/, '<span>$1</span>')).join('<wbr>') + b)
  // The last two words of a paragraph stay together, so no word sits alone on the last line in any browser.
  .replace(/([^\s<>]+ [^\s<>]+)<\/p>/g, '<span class="nb">$1</span></p>')
  .replace(/<!--PIC (\w+)-->/g, (_, name) => still(name));
// Link previews need full addresses. They are only known when the site has a home: SITE_URL=https://... npm run build
if (process.env.SITE_URL) html = html.replace('content="share.png"', `content="${new URL('share.png', process.env.SITE_URL.replace(/\/?$/, '/'))}"`);
await writeFile(`${out}/index.html`, html);

await build({ entryPoints: ['src/main.js'], bundle: true, minify: true, target: 'es2020', outfile: `${out}/main.js`, legalComments: 'none' });
await writeFile(`${out}/style.css`, (await transform(await read('style.css'), { loader: 'css', minify: true })).code);

// ScrollCraft ships as it is, byte for byte.
for (const f of ['scrollcraft.js', 'scrollcraft.css']) await cp(`src/engine/${f}`, `${out}/${f}`);
for (const d of ['fonts', 'img', 'stills']) if (existsSync(`src/${d}`)) await cp(`src/${d}`, `${out}/${d}`, { recursive: true });
for (const f of ['share.png', 'licences.txt']) if (existsSync(`src/${f}`)) await cp(`src/${f}`, `${out}/${f}`);
console.log('built dist');
