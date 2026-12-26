// npm run check                      tests dist and writes checks/results.json
// npm run check -- words             runs only the groups you name, and writes nothing
// npm run check -- layout 900x700    does that at the sizes you name
// BROWSER=webkit npm run check -- layout    walks the page in WebKit instead of Chrome
import { chromium, webkit } from 'playwright';
import AxeBuilder from '@axe-core/playwright';
import lighthouse from 'lighthouse';
import { launch as launchChrome } from 'chrome-launcher';
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import { serve } from '../preview.mjs';
import { faults, grade, wordsOf } from './words.mjs';
import { newParts } from './parts.mjs';
import { barChecks } from './bar.mjs';

const GPU = ['--enable-gpu', '--use-angle=metal', '--ignore-gpu-blocklist'];
const isSize = a => /^\d+x\d+$/.test(a), only = process.argv.slice(2).filter(a => !isSize(a)), named = process.argv.slice(2).filter(isSize).map(a => a.split('x').map(Number));
const SIZES = named.length ? named : [[320, 568], [320, 640], [360, 740], [375, 553], [375, 667], [390, 844], [768, 1024], [1024, 768], [1440, 900], [1920, 1080], [1280, 640], [844, 390], [720, 450], [932, 430], [780, 360], [568, 320]];
const sideways = ([width, height]) => height < 500 && width > height; // a phone held sideways
const CAMERA = process.env.BROWSER === 'webkit' ? [] : named.length ? named.filter(s => sideways(s) && s[0] >= 780) : [[932, 430], [844, 390], [780, 360]]; // these are walked twice: the second time with a camera at the side, which only Chrome can play
const EDITIONS = { live: 'no-preference', still: 'reduce' }; // reduced motion gets the still edition
const LIMIT = { live: 16, still: 19 }, WORDS = 420, FIRST_LOAD = { live: 150, still: 1000 }; // screens, words and KB at most

const { server, url } = await serve(4721);
const chrome = process.env.BROWSER === 'webkit' ? await webkit.launch() : await chromium.launch({ channel: 'chrome', args: GPU }).catch(() => chromium.launch({ channel: 'chromium', args: GPU }));
const open = async ([width, height], edition = 'live', more = {}) => {
  const phone = width < 600 || sideways([width, height]), { browser = chrome, at = url, late, block, camera, before, ...rest } = more;
  const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: phone ? 2 : 1, isMobile: phone, hasTouch: phone, reducedMotion: EDITIONS[edition], ...rest });
  const page = await context.newPage();
  page.said = [];
  page.on('console', m => ['error', 'warning'].includes(m.type()) && page.said.push(`${m.type()}: ${m.text()}`));
  page.on('pageerror', e => page.said.push(`page error: ${e.message}`));
  page.on('requestfailed', r => page.said.push(`request failed: ${r.url()} ${r.failure()?.errorText}`));
  page.on('response', r => r.status() >= 400 && page.said.push(`${r.status()}: ${r.url()}`));
  page.on('request', r => /^https?:/.test(r.url()) && !r.url().startsWith(at) && page.said.push(`request to another server: ${r.url()}`));
  if (late) await page.route('**/main.js', async r => { await new Promise(f => setTimeout(f, late)); await r.continue(); });
  if (block) await page.route('**/scrollcraft.js', r => r.abort());
  if (camera) await makeRoom(page, ROOM);
  await before?.(context, page);
  await page.goto(at, { waitUntil: late ? 'commit' : 'load' });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(700);
  return page;
};
// A phone held sideways has a camera at one side and a bar at the foot, and tells the page how much room they take.
const ROOM = { top: 0, left: 59, right: 59, bottom: 21 }, NO_ROOM = { top: 0, left: 0, right: 0, bottom: 0 };
const makeRoom = async (page, insets) => (page.cdp ??= await page.context().newCDPSession(page)).send('Emulation.setSafeAreaInsetsOverride', { insets });
// Lets everything the last scroll set off come to rest.
const settle = async page => { await page.waitForTimeout(80); await page.evaluate(() => Promise.all(document.getAnimations().filter(a => a.playState === 'running').map(a => a.finished.catch(() => {})))); };
const isLive = page => page.evaluate(() => document.documentElement.classList.contains('live'));
const middle = list => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const pool = async (jobs, n = 5) => { const out = [], left = jobs.map((job, i) => [i, job]); await Promise.all(Array.from({ length: n }, async () => { for (let next; (next = left.shift());) out[next[0]] = await next[1](); })); return out; };

// Every word a reader can see, block by block, in reading order.
const visibleText = () => {
  const blocks = [];
  const box = el => { while (getComputedStyle(el).display.startsWith('inline') && !el.matches('a, button, .bar a')) el = el.parentElement; return el; };
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode, el = node.parentElement;
    if (!node.data.trim()) { if (blocks.at(-1)?.home.contains(el)) blocks.at(-1).text += ' '; continue; } // the gap between two tags is a space
    if (el.closest('script, style') || !el.checkVisibility()) continue;
    const kind = el.closest('.heard, .after') ? 'spoken' : el.closest('code') ? 'command' : el.closest('.app, .slab') ? 'picture' : el.closest('.map dl, .lip:not(.all)') ? 'board' : 'page'; // 'board': the names and lines of the 36 boards
    const home = kind === 'command' ? el.closest('code') : el.closest('h1, h2, h3, p, button, dt, dd, .bar a, .wish') ?? box(el), last = blocks.at(-1);
    const size = parseFloat(getComputedStyle(el).fontSize);
    if (last?.home === home && last.kind === kind) { last.text += node.data; last.size = Math.min(last.size, size); }
    else blocks.push({ home, kind, text: node.data, size, tag: home.tagName.toLowerCase() });
  }
  return blocks.map(({ home, ...b }) => ({ ...b, id: home.id, text: b.text.replace(/\s+/g, ' ').trim() }));
};

const groups = {
  async words(ok) {
    const phone = await open([390, 844], 'still'), blocks = await phone.evaluate(visibleText), page = blocks.filter(b => b.kind === 'page').map(b => b.text);
    const all = grade(page), body = grade(blocks.filter(b => b.kind === 'page' && b.tag === 'p').map(b => b.text));
    ok(all.words >= 200 && all.words <= WORDS, `${all.words} words, ${WORDS} at most`);
    ok(all.longest <= 14, `longest sentence ${all.longest} words, 14 at most`);
    ok(all.average <= 9 && body.average <= 9, `average sentence ${all.average} words, ${body.average} without headings and buttons, 9 at most`);
    ok(all.grade <= 5 && body.grade <= 5, `reading grade ${all.grade}, ${body.grade} without headings and buttons, 5 at most`);
    const hidden = await phone.evaluate(() => [document.title, ...[...document.querySelectorAll('meta[name=description], meta[property$=title], meta[property$=description], meta[property$=alt]')].map(m => m.content), ...[...document.querySelectorAll('[alt], [aria-label], [title]')].flatMap(e => ['alt', 'aria-label', 'title'].map(a => e.getAttribute(a)))].filter(Boolean));
    const bad = [...blocks.filter(b => !['command', 'picture'].includes(b.kind)).map(b => b.text), ...await phone.evaluate(() => [...document.querySelectorAll('.app')].map(e => e.innerText)), ...hidden].flatMap(faults); // a board's drawing is the app's own work, so its words are not ours
    ok(!bad.length, 'no word from the list, no long dash, British spelling', bad);
    // The live edition and the page without JavaScript hold the same words.
    const bare = await open([390, 844], 'still', { javaScriptEnabled: false }), live = await open([390, 844]);
    // The picture of the app plays a change in the live edition, so there only the page's own words are compared.
    const text = list => [...new Set(list.filter(b => b.tag !== 'button' && ['page', 'command'].includes(b.kind)).map(b => b.text))].join('\n'), app = p => p.evaluate(() => document.querySelector('.app').innerText), press = await phone.evaluate(() => document.querySelector('.press').textContent);
    ok(text(await bare.evaluate(visibleText)) === text(blocks).replace(press, '') && await app(bare) === await app(phone), 'every word is there without JavaScript, but for the one line that asks for a press');
    // The 36 boards: their names and lines are in the page itself, in plain sight without JavaScript.
    const drawn = JSON.parse(readFileSync('src/boards.json', 'utf8')), ids = (drawn.boards ?? drawn).map(b => b.id), list = await bare.evaluate(() => [...document.querySelectorAll('.map [data-id]')].map(e => [e.dataset.id, ...['dt', 'dd'].map(q => { const t = e.querySelector(q); return t.checkVisibility() ? t.textContent : ''; })]));
    const names = list.map(b => b[1]), lines = list.map(b => b[2]), said = grade(lines);
    ok(ids.length === 36 && list.length === 36 && ids.every(id => list.some(b => b[0] === id)) && new Set(names).size === 36 && names.every(Boolean) && lines.every(Boolean), 'without JavaScript, all 36 boards are there, each with a name of its own and a line', list);
    ok(names.every(n => wordsOf(n).length <= 4), `the longest name of a board has ${Math.max(...names.map(n => wordsOf(n).length))} words, 4 at most`);
    ok(lines.every(l => wordsOf(l).length <= 9) && said.longest <= 9, `the longest line of a board has ${said.longest} words, 9 at most`);
    ok(said.grade <= 5 && grade([...page, ...lines]).average <= 9, `the lines of the boards: reading grade ${said.grade}, 5 at most`);
    ok(![...names, ...lines].flatMap(faults).length, 'the names and lines hold no word from the list, no long dash, British spelling', [...names, ...lines].flatMap(faults));
    ok(text(await live.evaluate(visibleText)) === text(blocks), 'the live and the still edition say the same');
    // The picture of the app keeps the app's own rules: its order, its counts, and never the words a job asked.
    const shown = await bare.evaluate(() => { const each = (q, of) => [...document.querySelectorAll(q)].map(of), text = e => e.textContent; return { rows: each('.row', r => [...r.lastElementChild.children].map(text)), counts: each('.t b', b => b.lastElementChild.textContent) }; });
    const states = ['needs you', 'working', 'waiting for you', 'idle'], age = t => parseInt(t) * { s: 1, m: 60, h: 3600 }[t.match(/^\d+([smh]) ago$/)?.[1]], rank = r => states.indexOf(r[0]) * 1e6 + age(r[2]);
    ok(shown.rows.length === 6 && shown.rows.every((r, i) => r.length === 5 && states.includes(r[0]) && rank(r) > (i ? rank(shown.rows[i - 1]) : -1)), 'the picture of the app: needs you first, then working, waiting, idle, the newest first in each', shown.rows);
    ok(states.slice(0, 3).every((state, i) => +shown.counts[i] === shown.rows.filter(r => r[0] === state).length), 'the picture of the app: the counts match the rows', shown.counts);
    ok(!(await bare.evaluate(() => document.querySelector('.app').textContent + document.querySelector('.app').getAttribute('aria-label'))).includes('?'), 'the picture of the app: no question is quoted');
    const links = p => p.evaluate(() => [...document.links].map(a => a.getAttribute('href').split('?')[0]).join(' '));
    ok(await links(bare) === await links(phone), 'every link is there without JavaScript');
    const small = (await pool(SIZES.map(s => async () => { const p = await open(s, 'still'), b = await p.evaluate(visibleText); await p.context().close(); return b.filter(b => b.kind !== 'spoken' && b.size < (b.kind === 'picture' ? 14 : 17)).map(b => `${s.join('x')}: ${b.size}px ${b.text}`); }))).flat();
    ok(!small.length, 'text is 17px or more, and 14px or more inside a picture of the app', small);
    const { longWords, ...numbers } = all;
    return { ...numbers, withoutHeadingsAndButtons: { average: body.average, grade: body.grade }, linesOfTheBoards: { words: said.words, longest: said.longest, average: said.average, grade: said.grade }, wordsOfThreeBeatsOrMore: longWords };
  },

  async console(ok) {
    const safari = await webkit.launch().catch(() => null), seen = {};
    const runs = [[[1440, 900], 'live'], [[390, 844], 'live'], [[1440, 900], 'still'], [[390, 844], 'still'], ...(safari ? [[[390, 844], 'live', safari], [[390, 844], 'still', safari]] : [])];
    await pool(runs.map(([size, edition, browser]) => async () => {
      const page = await open(size, edition, browser && { browser }), name = `${browser ? 'WebKit' : 'Chrome'} ${size.join('x')} ${edition}`;
      if (edition === 'live') {
        const orange = await decode(page, { x: 0, y: 0, width: size[0], height: size[1] }, 'let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 240 && d[i + 1] > 60 && d[i + 1] < 110 && d[i + 2] < 60) n++; return 100 * n / w / h;');
        ok(orange > 5, `${name}: the world is drawn, and the orange face fills ${orange.toFixed(0)}% of the first screen`);
      }
      const end = await page.evaluate(() => document.documentElement.scrollHeight);
      for (let y = 0; y <= end; y += size[1] / 5) { await page.evaluate(y => scrollTo(0, y), y); await page.waitForTimeout(40); }
      await page.waitForTimeout(500);
      seen[name] = { live: await isLive(page), problems: page.said };
      ok(!page.said.length, `${name}: no errors, warnings, failed requests or other servers`, page.said);
      ok((await isLive(page)) === (edition === 'live'), `${name}: shows the ${edition} edition`);
    }));
    await safari?.close();
    return seen;
  },

  async layout(ok) {
    const lengths = {}, intoRoom = {};
    await pool(EDITIONS_AND_SIZES().map(([edition, size, camera]) => async () => {
      const page = await open(size, edition, { camera }), name = `${size.join('x')} ${edition}${camera ? ' with a camera' : ''}`, bad = new Set(), hidden = new Set();
      let lines = 0;
      const [end, H] = await page.evaluate(() => [document.documentElement.scrollHeight, innerHeight]);
      lengths[name] = +(end / H).toFixed(2);
      ok(end / H <= LIMIT[edition] || size[1] <= 560, `${name}: ${lengths[name]} screens long${size[1] <= 560 ? ', and free to be, on a screen this low' : ''}`);
      for (let y = 0; y < end; y += H * .23) {
        await page.evaluate(y => scrollTo(0, y), y); await settle(page);
        for (const b of await page.evaluate(troubles)) bad.add(b);
        const { fresh, count } = await page.evaluate(() => ({ fresh: window.fresh, count: window.lines }));
        lines = count;
        if (fresh.length) for (const text of await twice(page, () => unseen(page, fresh))) hidden.add(text);
      }
      ok(!bad.size, `${name}: no sideways scroll, no cut, covered or overlapping text, contrast of 4.5 or more`, [...bad].slice(0, 12));
      const missed = await page.evaluate(neverWhole);
      ok(!hidden.size && !missed.length && lines > 60, `${name}: ${lines} lines of text, each one is whole on the screen at some point, and its ink shows`, { covered: [...hidden], neverWhole: missed });
      if (edition === 'live') { const cut = await behindWords(page); ok(!cut.length, `${name}: no piece of the board, or of the AI behind it, is cut off by the words or the bar`, cut); }
      if (sideways(size)) { const cut = await cutFaces(page, edition); ok(!cut.length, `${name}: the big orange face is whole, clear of the bar and of every edge`, cut); }
      if (edition === 'still') {
        const stray = await strayPictures(page);
        ok(!stray.length, `${name}: no picture touches a word, and no face is cut by the edge of its picture`, stray);
        if (size[0] === 390 || size[0] === 1440) { const tight = await inkGaps(page); ok(!tight.length, `${name}: no two lines of big type touch`, tight); }
      }
      if (camera) {
        const { far, short, most } = await underCamera(page);
        intoRoom[name] = most;
        ok(!far.length, `${name}: words, links and buttons reach ${most}px at most into its room, 6 or less`, far);
        ok(!short.length, `${name}: every colour still runs to the edges of the screen`, short);
      }
      await page.context().close();
    }), 6);
    if (named.length) return { screensLong: lengths, pixelsIntoTheRoomForACamera: intoRoom };
    // Every still picture, dot by dot. Only sky may touch its top edge, or a face is cut there. And its last row must go with the one above it: a row that is half a dot high shows the page behind.
    const files = readdirSync('dist/stills'), album = await open([390, 844], 'still');
    const flawed = await album.evaluate(async files => (await Promise.all(files.map(async f => {
      const im = await createImageBitmap(await (await fetch('stills/' + f)).blob()), g = new OffscreenCanvas(im.width, im.height).getContext('2d'); g.drawImage(im, 0, 0);
      const row = y => g.getImageData(0, y, im.width, 1).data, top = row(0), sky = top.map((v, i) => top[i % 4]);
      const unlike = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 60) n++; return n / im.width; };
      return [unlike(top, sky) > .01 && `${f}: a face is cut at the top`, unlike(row(im.height - 1), row(im.height - 2)) > .3 && `${f}: a line runs along its foot`];
    }))).flat().filter(Boolean), files);
    ok(files.length > 40 && !flawed.length, `${files.length} still pictures: only sky touches the top edge, and no line runs along the foot`, flawed);
    // A slow connection: hold the script back. The first words must already stand where they will stay.
    for (const size of [[390, 844], [1440, 900]]) {
      const place = () => [...document.querySelectorAll('h1, h2, h3')].filter(h => h.checkVisibility({ opacityProperty: true })).map(h => [h, h.getBoundingClientRect()]).filter(([, r]) => r.top < innerHeight).map(([h, r]) => `${h.tagName} ${r.x} ${r.y} ${r.width} ${r.height}`).join(', ');
      const page = await open(size, 'live', { late: 1500 }), before = await page.evaluate(place);
      await page.waitForTimeout(2200);
      ok(before === await page.evaluate(place) && /^H1[^,]*$/.test(before), `${size[0]} wide: nothing jumps when the script arrives late`, before);
      const broken = await open(size, 'live', { block: true });
      const wrong = await broken.evaluate(troubles); ok(!await isLive(broken) && !wrong.length, `${size[0]} wide: without its script the page falls back to the still edition`, wrong);
    }
    // Where a drawn part ends, its last row of dots must belong to one side or the other. Phones often put that edge between two dots.
    const safari = await webkit.launch().catch(() => null);
    await Promise.all([['Chrome', chrome], ...(safari ? [['WebKit', safari]] : [])].map(async ([who, browser]) => {
      const page = await open([390, 664], 'live', { browser }), stray = [];
      for (const id of ['flight', 'flight2']) for (const part of [0, .33, .66]) {
        const seam = await page.evaluate(([id, part]) => { const end = () => document.getElementById(id).getBoundingClientRect().bottom; scrollTo(0, Math.round(end() + scrollY - innerHeight * .55) + part); return end(); }, [id, part]);
        await page.waitForTimeout(900); // the last colour has landed
        const rows = await decode(page, { x: 0, y: Math.floor(seam) - 6, width: 12, height: 12 }, 'return Array.from({ length: h }, (_, y) => [...d.slice(y * w * 4, y * w * 4 + 3)]);');
        const first = rows[0], last = rows.at(-1);
        if (rows.some(row => row.some((v, i) => v < Math.min(first[i], last[i]) - 6 || v > Math.max(first[i], last[i]) + 6))) stray.push(`${id} at ${seam.toFixed(2)}`);
      }
      ok(!stray.length, `${who} on a phone: no stray line where a drawn part ends`, stray);
      // One job stops and asks: it goes from fourth place to the top, and the counts turn. Scrolling straight past must do it too, and going back must undo it.
      const place = async at => { await page.evaluate(at => scrollTo(0, scrollY + document.querySelector('.rows').getBoundingClientRect().top - at * innerHeight), at); await page.waitForTimeout(1100); return page.evaluate(() => { const top = e => e.getBoundingClientRect().top, asks = document.querySelector('.row-asks'); return [...document.querySelectorAll('.row')].filter(r => top(r) <= top(asks)).length + (document.querySelector('.app').classList.contains('asked') ? ' asks' : ' works'); }); };
      const places = [await place(.9), await place(-2), await place(.9), await place(.3)];
      ok(String(places) === '4 works,1 asks,4 works,1 asks', `${who} on a phone: the job that asks jumps from fourth place to the top, and the counts turn`, places);
      await page.context().close();
    }));
    await safari?.close();
    return { screensLong: lengths, pixelsIntoTheRoomForACamera: intoRoom };
  },

  // One job stops and asks, and its row jumps to the top. That moment explains the app, so the whole row must be seen where it lands: clear of the bar and of everything else, for long enough.
  async jump(ok) {
    const STEP = 20, out = {}, wanted = named.length ? named.map(s => [...s, 120]) : [
      [844, 390, 120], [720, 450, 120], [640, 320, 80], [375, 553, 120], [360, 560, 120], [320, 568, 120], [360, 600, 120], [375, 629, 120], [360, 640, 120], [320, 640, 120], [390, 664, 120], [412, 732, 120],
      [390, 844, 200], [768, 1024, 380], [1024, 500, 120], [1024, 768, 320], [1280, 640, 200], [1440, 900, 380], [1920, 1080, 480]]; // the big ones as long as they were when the short ones were fixed
    await pool(wanted.map(([width, height, need]) => async () => {
      const page = await open([width, height]), from = await page.evaluate(() => document.querySelector('.rows').getBoundingClientRect().top + scrollY - innerHeight);
      let seen = 0;
      for (let y = Math.round(from); y < from + height + 60; y += STEP) {
        await page.evaluate(y => scrollTo(0, y), y); await settle(page);
        seen += STEP * await page.evaluate(() => {
          const row = document.querySelector('.row-asks'), r = row.querySelector('.now').getBoundingClientRect(), n = 24;
          return document.querySelector('.app').classList.contains('asked') && r.top >= 0 && r.bottom <= innerHeight && Array.from({ length: n }, (_, i) => r.top + 1 + (r.height - 2) * i / (n - 1)).every(y => [.03, .5, .97].every(k => row.contains(document.elementFromPoint(r.left + r.width * k, y))));
        });
      }
      out[`${width}x${height}`] = seen;
      ok(seen >= need, `${width}x${height}: after its jump the whole orange row is seen for ${seen} px of scroll, ${need} or more`);
      await page.context().close();
    }), 6);
    return { pixelsOfScroll: out };
  },

  async access(ok) {
    const count = {};
    await pool([[390, 844], [1440, 900]].flatMap(size => ['live', 'still'].map(edition => async () => {
      const page = await open(size, edition);
      for (const [place, k] of [['top', 0], ['middle', .5], ['names of the boards', '.map'], ['one board', '.face'], ['what your AI reads', '.slab'], ['setup', '#get'], ['star', '#star'], ['end', 1]]) {
        if (k === '.slab') await page.locator('.eye[data-side="ai"]').click();
        else await page.evaluate(k => scrollTo(0, k.at ? document.querySelector(k).getBoundingClientRect().top + scrollY - document.querySelector('.bar').offsetHeight : k * (document.documentElement.scrollHeight - innerHeight)), k);
        await page.waitForTimeout(k === '.slab' ? 1600 : 800);
        const { violations, passes } = await new AxeBuilder({ page }).analyze(), name = `${size.join('x')} ${edition}, ${place}`;
        count[name] = { violations: violations.length, rulesPassed: passes.length };
        ok(!violations.length, `${name}: no axe violations`, violations.map(v => `${v.id}: ${v.nodes.map(n => n.target).join(' | ')}`));
      }
      const heads = await page.evaluate(() => [...document.querySelectorAll('h1, h2, h3, h4')].map(h => +h.tagName[1]));
      ok(heads.filter(h => h === 1).length === 1 && heads[0] === 1 && heads.every((h, i) => !i || h - heads[i - 1] <= 1), `${size[0]} ${edition}: one h1, headings in order`, heads);
      const tiny = await page.evaluate(() => [...document.querySelectorAll('a, button')].filter(e => e.checkVisibility({ visibilityProperty: true })).map(e => [e.textContent, e.getBoundingClientRect()]).filter(([, r]) => r.width < 44 || r.height < 44).map(([t, r]) => `${t} ${r.width}x${r.height}`));
      ok(!tiny.length, `${size[0]} ${edition}: every link and button is 44px or more`, tiny);
      await page.reload(); await page.waitForTimeout(900); // so Tab starts from the top
      // Keyboard: Tab visits every link and button in order. Each one is on the screen, clear of the bar, with a ring.
      await page.evaluate(() => scrollTo(0, 0)); await page.waitForTimeout(600); // the bar turns back to its first side
      const expect = await page.evaluate(() => [...document.querySelectorAll('a, button')].filter(e => e.checkVisibility({ visibilityProperty: true })).map(e => e.textContent)), got = [];
      for (let i = 0; i < expect.length; i++) {
        await page.keyboard.press('Tab'); await page.waitForTimeout(450);
        got.push(await page.evaluate(() => { const e = document.activeElement, r = e.getBoundingClientRect(), bar = !!e.closest('.bar'); return { text: e.textContent, ok: [e, ...e.children].some(x => getComputedStyle(x).outlineStyle !== 'none') && (!e.closest('.say') || +getComputedStyle(e.closest('.say')).opacity === 1) && r.top >= (bar ? 0 : document.querySelector('.bar').offsetHeight) && r.bottom <= innerHeight && document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)?.closest('a, button') === e }; }));
      }
      ok(got.every((g, i) => g.ok && g.text === expect[i]), `${size[0]} ${edition}: Tab reaches ${expect.length} links and buttons in order, each in view with a ring`, got.filter(g => !g.ok));
      await page.locator('.get').filter({ visible: true }).first().focus(); await page.keyboard.press('Enter'); await page.waitForTimeout(700);
      ok(await page.evaluate(() => Math.abs(document.getElementById('get').getBoundingClientRect().top) < 3 || scrollY + innerHeight >= document.documentElement.scrollHeight - 2), `${size[0]} ${edition}: the main button leads to the line to copy`);
    })));
    return count;
  },

  // What a reader sees before the page is complete: never an empty picture, never a word that is cut off.
  async start(ok) {
    const own = await webkit.launch(), holes = {}; // chrome is WebKit already when BROWSER says so
    await pool([['Chrome', chrome], ['WebKit', own]].map(([name, browser]) => async () => {
      const page = await open([390, 844], 'live', { browser, before: (_, page) => page.addInitScript(() => {
        // The picture is empty from the moment it gets a size until it is drawn. After every frame: was it empty, and on the screen?
        let empty = true; window.holes = 0; window.work = 0;
        for (const side of ['width', 'height']) { const d = Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, side); Object.defineProperty(HTMLCanvasElement.prototype, side, { ...d, set(v) { if (this.matches('.world')) empty = true; d.set.call(this, v); } }); }
        const { clear } = WebGL2RenderingContext.prototype; WebGL2RenderingContext.prototype.clear = function (what) { empty = false; clear.call(this, what); };
        addEventListener('webglcontextlost', () => { empty = true; }, true);
        const frame = t => { requestAnimationFrame(frame); while (performance.now() - t < window.work); const { port1, port2 } = new MessageChannel(); port1.onmessage = () => { const c = document.querySelector('.world'); if (c && empty && getComputedStyle(c).visibility === 'visible') window.holes++; }; port2.postMessage(0); };
        requestAnimationFrame(frame);
      }) });
      const count = async (what, act) => { await page.evaluate(() => { window.holes = 0; }); await act(); await page.waitForTimeout(500); const n = await page.evaluate(() => window.holes); (holes[name] ??= {})[what] = n; ok(!n, `${name}: no empty picture on the screen, ${what}`, n && `${n} frames`); };
      const first = await page.evaluate(() => window.holes); ok(await isLive(page) && !first, `${name}: no empty picture on the screen, before the first one is ready`, first && `${first} frames`);
      await count('when the window changes size', async () => { for (const [width, height] of [[400, 844], [420, 800], [844, 390], [390, 844]]) { await page.setViewportSize({ width, height }); await page.waitForTimeout(120); } });
      const sharp = () => page.evaluate(() => document.querySelector('.world').width), before = await sharp();
      await count('when a slow device gets fewer pixels', async () => { await page.evaluate(() => { window.work = 48; }); for (let i = 0; i < 30 && await sharp() === before; i++) { await page.evaluate(() => scrollBy(0, 40)); await page.waitForTimeout(100); } await page.evaluate(() => { window.work = 0; }); });
      ok(await sharp() < before, `${name}: a slow device does get fewer pixels`, [before, await sharp()]);
      await page.evaluate(() => scrollTo(0, 0)); await page.waitForTimeout(900);
      await count('when the graphics chip lets go of it and comes back', async () => {
        await page.evaluate(() => { window.chip = window.__world.gl.getExtension('WEBGL_lose_context'); window.chip.loseContext(); }); await page.waitForTimeout(300);
        const [gone, sky] = await page.evaluate(() => [getComputedStyle(document.querySelector('.world')).visibility, getComputedStyle(document.querySelector('#flight .stage')).backgroundColor]);
        ok(gone === 'hidden' && sky === 'rgb(66, 214, 232)', `${name}: without a graphics chip the words stand on their own colour`, [gone, sky]);
        await page.evaluate(() => window.chip.restoreContext()); await page.waitForTimeout(900);
        ok(await page.evaluate(() => getComputedStyle(document.querySelector('.world')).visibility) === 'visible', `${name}: the picture comes back with the graphics chip`);
      });
      await page.context().close();
      for (const size of [[320, 568], [390, 844], [844, 390], [1024, 768], [1440, 900]]) for (const edition of ['live', 'still']) {
        const page = await open(size, edition, { browser, before: (_, page) => page.route('**/anybody.woff2', r => r.abort()) });
        const [cut, crowded, words] = await page.evaluate(() => {
          const cut = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), range = document.createRange(); let words = 0;
          while (walk.nextNode()) { const e = walk.currentNode.parentElement; if (!walk.currentNode.data.trim() || e.closest('script, style, .heard, .slab') || !e.checkVisibility({ visibilityProperty: true })) continue; range.selectNodeContents(walk.currentNode); words++; for (const r of range.getClientRects()) if (r.left < -.5 || r.right > document.documentElement.clientWidth + .5) cut.push(`${walk.currentNode.data.trim().slice(0, 40)}: ${r.left.toFixed(0)} to ${r.right.toFixed(0)}`); }
          const row = [...document.querySelectorAll('.bar .name span, .bar .sw, .bar .places a > span, .bar .more span, .bar > .get span')].filter(e => e.checkVisibility({ visibilityProperty: true }) && e.getBoundingClientRect().width).map(e => [e.textContent, e.getBoundingClientRect()]).filter(([, r]) => r.top < 72).sort((a, b) => a[1].left - b[1].left);
          return [cut, row.filter(([, r], i) => i && r.left < row[i - 1][1].right + 2).map(([t], i) => t), words];
        });
        ok(words > 60 && !cut.length && !crowded.length, `${name} ${size.join('x')} ${edition}: before its own letters arrive, every word fits`, [...new Set(cut)].concat(crowded));
        await page.context().close();
      }
    }), 2);
    await own.close();
    return holes;
  },

  async scrollcraft(ok) {
    // The originals, as they were when this site was built, and the skill's own files if they are on this computer.
    const originals = { 'scrollcraft.js': 'cf038048d4f592584b633ff28012fdfbf258064659a43627a738b56cd06cb7e8', 'scrollcraft.css': 'e19eb3aa73b0944626ca56e6e427c76f44753481e04d60f4bac20e8cf1d7758a' }, sum = f => createHash('sha256').update(readFileSync(f)).digest('hex'), out = {};
    for (const [f, original] of Object.entries(originals)) {
      const skill = `${os.homedir()}/.claude/skills/scrollcraft/engine/${f}`;
      out[f] = sum(`dist/${f}`);
      ok(out[f] === original && (!existsSync(skill) || sum(skill) === out[f]), `${f} is the original, byte for byte`);
    }
    return out;
  },

  async speed(ok) {
    const runs = [];
    for (let i = 0; i < 4; i++) {
      const edition = i < 3 ? 'live' : 'still';
      const c = await launchChrome({ chromeFlags: ['--headless=new', '--no-first-run', ...(edition === 'live' ? GPU : ['--disable-gpu', '--disable-software-rasterizer'])] });
      const { lhr } = await lighthouse(url, { port: c.port, output: 'json', logLevel: 'error', onlyCategories: ['performance', 'accessibility', 'best-practices', 'seo'] });
      await c.kill();
      const files = lhr.audits['network-requests'].details.items, value = id => lhr.audits[id].numericValue;
      runs.push({
        edition: files.some(f => /stills\//.test(f.url)) ? 'still' : 'live', performance: Math.round(lhr.categories.performance.score * 100), accessibility: Math.round(lhr.categories.accessibility.score * 100),
        bestPractices: Math.round(lhr.categories['best-practices'].score * 100), seo: Math.round(lhr.categories.seo.score * 100),
        lcpSeconds: +(value('largest-contentful-paint') / 1000).toFixed(2), cls: +value('cumulative-layout-shift').toFixed(4), blockingMs: Math.round(value('total-blocking-time')), firstLoadKB: +(files.reduce((n, f) => n + f.transferSize, 0) / 1000).toFixed(1),
      });
    }
    const mid = Object.fromEntries(Object.keys(runs[0]).filter(k => k !== 'edition').map(k => [k, middle(runs.slice(0, 3).map(r => r[k]))]));
    ok(runs.slice(0, 3).every(r => r.edition === 'live'), 'Lighthouse measured the live edition');
    for (const [name, r] of [['live', mid], ['still', runs[3]]]) {
      ok(r.performance >= 90 && r.accessibility >= 95, `${name}: Lighthouse on mobile, performance ${r.performance}, accessibility ${r.accessibility}`);
      ok(r.lcpSeconds <= 2.5 && r.cls <= .1 && r.firstLoadKB <= FIRST_LOAD[name], `${name}: LCP ${r.lcpSeconds} s, CLS ${r.cls}, first load ${r.firstLoadKB} KB, ${FIRST_LOAD[name]} at most`);
    }
    return { middleOfThree: mid, runs };
  },

  async smoothness(ok) {
    const out = {};
    for (const [name, size, slow, need] of [['desktop', [1440, 900], 1, 58], ['phone', [390, 844], 4, 50]]) {
      const runs = [];
      for (let i = 0; i < 3; i++) {
        const page = await open(size), cdp = await page.context().newCDPSession(page);
        const gpu = await page.evaluate(() => { const gl = document.createElement('canvas').getContext('webgl2'); return gl.getParameter(gl.getExtension('WEBGL_debug_renderer_info').UNMASKED_RENDERER_WEBGL); });
        ok(await isLive(page) && !/swiftshader|llvmpipe|software|basic render/i.test(gpu), `${name}: real graphics chip, ${gpu}`);
        await cdp.send('Emulation.setCPUThrottlingRate', { rate: slow });
        await page.waitForTimeout(1200);
        const length = await page.evaluate(() => { window.__t = []; const tick = t => { __t.push(t); window.__r = requestAnimationFrame(tick); }; window.__r = requestAnimationFrame(tick); return document.documentElement.scrollHeight - innerHeight; });
        // A real scroll gesture, handled by the browser the way it handles a finger or a wheel.
        await cdp.send('Input.synthesizeScrollGesture', { x: size[0] / 2, y: size[1] / 2, yDistance: -length, speed: 1000, gestureSourceType: slow > 1 ? 'touch' : 'mouse', preventFling: true });
        const { t, reached } = await page.evaluate(() => { cancelAnimationFrame(__r); return { t: __t, reached: scrollY / (document.documentElement.scrollHeight - innerHeight) }; });
        const gaps = t.slice(1).map((v, i) => v - t[i]).sort((a, b) => a - b), time = (t.at(-1) - t[0]) / 1000;
        runs.push({ fps: +(gaps.length / time).toFixed(1), within20ms: +(100 * gaps.filter(g => g <= 20).length / gaps.length).toFixed(1), slowestMs: +gaps.at(-1).toFixed(1), seconds: +time.toFixed(1), reached: +reached.toFixed(2) });
        await page.context().close();
      }
      const fps = middle(runs.map(r => r.fps)), within = middle(runs.map(r => r.within20ms));
      ok(runs.every(r => r.reached > .97), `${name}: scrolled the whole page`);
      ok(fps >= need && (slow > 1 || within >= 95), `${name}: ${fps} frames a second, ${within}% of frames within 20 ms`);
      out[name] = { fps, within20ms: within, runs };
    }
    return out;
  },
};

groups.bar = barChecks({ open, pool, decode: (...a) => decode(...a), chrome, url, EDITIONS, ...(named.length && { theirs: named }) });
Object.assign(groups, newParts({ open, pool, settle, troubles, isLive, chrome, url, SIZES, EDITIONS, WORDS, visibleText }));
const EDITIONS_AND_SIZES = () => [[SIZES], [CAMERA, true]].flatMap(([sizes, camera]) => sizes.flatMap(size => Object.keys(EDITIONS).map(edition => [edition, size, camera])));

// Runs inside the page: what is wrong with the text on the screen right now?
function troubles() {
  const bad = [], W = innerWidth, H = innerHeight, seen = [], known = window.known ??= new Map();
  // The bar is a solid plate with a white edge, and the face of the place where you are hangs out below it. Without its script it scrolls away with the page, so there it covers nothing.
  const bar = document.querySelector('.bar'), solid = getComputedStyle(bar).position === 'fixed', LOW = solid ? bar.getBoundingClientRect().bottom + 4 : 0, hang = [...bar.querySelectorAll('[aria-current="true"]')].filter(a => a.checkVisibility({ visibilityProperty: true })).map(a => a.getBoundingClientRect()).filter(r => r.bottom > 0).map(r => ({ left: r.left, right: r.right, low: r.bottom + parseFloat(getComputedStyle(bar).getPropertyValue('--hang')) + 4 }));
  window.fresh = []; // lines of text that are whole on the screen for the first time
  if (document.documentElement.scrollWidth > W || document.body.scrollWidth > W) bad.push('sideways scroll');
  const rgb = c => c.match(/[\d.]+/g).map(Number), light = ([r, g, b]) => [r, g, b].map(v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((n, v, i) => n + v * [.2126, .7152, .0722][i], 0);
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode, el = node.parentElement, text = node.data.trim().slice(0, 30);
    if (!text || el.closest('script, style, .heard') || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    let clipped = false; for (let e = el; e; e = e.parentElement) if (/inset\(.*100%/.test(getComputedStyle(e).clipPath)) clipped = true;
    if (clipped) continue;
    const range = document.createRange(); range.selectNodeContents(node);
    const size = parseFloat(getComputedStyle(el).fontSize);
    for (const [i, r] of [...range.getClientRects()].entries()) {
      if (r.bottom < 0 || r.top > H || r.width < 1 || r.height < 1) continue; // off the screen, or turned away
      if (r.left < -1 || r.right > W + 1) bad.push(`cut at the side: ${text}`);
      for (let e = el; e && e !== document.body; e = e.parentElement) { const s = getComputedStyle(e); if (/hidden|clip/.test(s.overflowX)) { const b = e.getBoundingClientRect(); if (r.left < b.left - 1 || r.right > b.right + 1) bad.push(`cut by its box: ${text}`); } }
      // Is something else on top of it? The bar is meant to be.
      const mid = r.top + r.height / 2, tops = [.1, .5, .9].map(k => mid > 0 && mid < H ? document.elementFromPoint(r.left + r.width * k, mid) : null).filter(Boolean);
      const under = !el.closest('.bar') && (mid < LOW || tops.some(t => t.closest('.bar')));
      if (under) continue;
      const row = el.closest('.r'); // in a drawing, the next sign of the same row may answer for the edge of this one
      if (tops.some(t => !t.contains(el) && !el.contains(t) && !(row && t.closest('.r') === row))) bad.push(`covered: ${text} by ${tops.map(t => t.className || t.tagName)}`);
      // Words that scroll away slide under the bar, so only what is below it can touch anything. Words that stand still must keep clear of it.
      const pinned = el.closest('.live .stage')?.getBoundingClientRect().top === 0, y = mid - size * .36;
      if (pinned && (y < LOW || hang.some(f => y < f.low && f.left < r.right && f.right > r.left))) bad.push(`under the bar: ${text}`);
      if (!el.closest('.big')) seen.push({ node, text, x: r.left, y: el.closest('.bar') ? y : Math.max(LOW, y), r: r.right, b: mid + size * .36 });
      let e = el, paint; while (e && !(paint = [getComputedStyle(e), getComputedStyle(e, '::before')].find((s, i) => (!i || s.content !== 'none' && s.position === 'absolute') && !/, 0\)|transparent/.test(s.backgroundColor)))) e = e.parentElement; // an eye has its field on ::before, so it can blink
      const ink = rgb(getComputedStyle(el).color), field = rgb((paint ?? getComputedStyle(document.body)).backgroundColor);
      if (y > LOW && mid + size * .36 < H && r.width > 4 && !known.get(node)?.has(i)) { known.set(node, (known.get(node) ?? new Set()).add(i)); if (!row || /^\w+( \w+)*$/.test(text) && !/ {2}/.test(node.data)) window.fresh.push({ text, ink, field, x: r.left, y: r.top, w: r.width, h: r.height }); } // bars and gaps in a drawing are all ink or all field
      const a = light(ink), b = light(field), ratio = (Math.max(a, b) + .05) / (Math.min(a, b) + .05);
      if (ratio < 4.5 && !el.closest('.bar')) bad.push(`contrast ${ratio.toFixed(2)}: ${text}`); // the bar's own check reads its colours from real pixels, because its heads move
    }
  }
  for (const a of seen) for (const b of seen) if (a.node !== b.node && a.x < b.r - 1 && b.x < a.r - 1 && a.y < b.b - 1 && b.y < a.b - 1 && a.y <= b.y) bad.push(`overlap: ${a.text} / ${b.text}`);
  // Boxes with something to press must stay inside the box around them, and clear of each other.
  const boxes = [...document.querySelectorAll('.lip, .copy, .eye, .bar a, .wish, .first')].filter(e => e.checkVisibility({ visibilityProperty: true })).map(e => [e, e.getBoundingClientRect(), e.parentElement.getBoundingClientRect()]);
  for (const [e, r, p] of boxes) if (r.left < p.left - 1 || r.right > p.right + 1) bad.push(`sticks out of its box: ${e.className} ${e.textContent.trim().slice(0, 24)}`);
  for (const [a, r] of boxes) for (const [b, q] of boxes) if (a !== b && !a.contains(b) && !b.contains(a) && a.closest('.bar') === b.closest('.bar') && !(a.closest('.bar') && (!solid || a.closest('.places') && b.closest('.places'))) && r.left < q.right + 4 && q.left < r.right + 4 && r.top < q.bottom + 4 && q.top < r.bottom + 4) bad.push(`boxes touch: ${a.className} / ${b.className}`);
  // At rest, with its part at the top of the screen, a heading stands clear of the bar.
  for (const h of document.querySelectorAll('section:not(.flight) .big, html:not(.live) .part .big')) {
    const gap = h.getBoundingClientRect().top - h.closest('section:not(.flight), .part').getBoundingClientRect().top;
    if (gap < LOW) bad.push(`heading ${gap}px from the top of its part, under the bar: ${h.textContent}`);
  }
  const live = document.documentElement.classList.contains('live'), on = [...document.querySelectorAll('.flight .say')].filter(s => +getComputedStyle(s).opacity > .1 && s.getBoundingClientRect().bottom > 0 && s.getBoundingClientRect().top < H);
  if (live && on.length > 1 && on.some((s, i) => i && s.closest('.flight') === on[i - 1].closest('.flight'))) bad.push('two blocks of words at once');
  window.lines = [...known.values()].reduce((sum, s) => sum + s.size, 0);
  return bad;
}

// Runs inside the page after a walk down it: which lines of text were never whole on the screen?
function neverWhole() {
  const out = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode, el = node.parentElement, range = document.createRange();
    if (!node.data.trim() || el.closest('script, style, .heard, .bar, .was, .flip') || !el.checkVisibility({ visibilityProperty: true })) continue; // .flip: the counts, which turn while they slide away
    range.selectNodeContents(node);
    [...range.getClientRects()].forEach((r, i) => { if (r.width > 4 && !window.known.get(node)?.has(i)) out.push(node.data.trim().slice(0, 30)); });
  }
  return out;
}

// Decodes a picture of the page inside the page itself.
const decode = async (page, clip, work, arg) => {
  const png = (await page.screenshot({ clip, animations: 'disabled' })).toString('base64');
  return page.evaluate(async ([png, work, arg]) => { const im = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob()), c = new OffscreenCanvas(im.width, im.height), g = c.getContext('2d', { willReadFrequently: true }); g.drawImage(im, 0, 0); return new Function('d', 'w', 'h', 'arg', work)(g.getImageData(0, 0, im.width, im.height).data, im.width, im.height, arg); }, [png, work, arg]);
};
// On a busy computer a photograph can come before the whole page is painted. So what one photograph finds only counts when another one, a second later, finds it too.
const twice = async (page, look) => { const first = await look(); if (!first.length) return first; await page.waitForTimeout(1000); const again = await look(); return first.filter(one => again.includes(one)); };
// The page can say a word is there while a picture lies over it. So look at the screen: which lines show no ink on their own field?
const unseen = (page, lines) => decode(page, { x: 0, y: 0, ...page.viewportSize() }, `
  const k = w / arg.width, off = (p, c) => Math.abs(d[p] - c[0]) + Math.abs(d[p + 1] - c[1]) + Math.abs(d[p + 2] - c[2]);
  return arg.lines.filter(l => { let ink = 0, field = 0, all = 0;
    for (let y = Math.round(l.y * k); y < (l.y + l.h) * k; y++) for (let x = Math.round(l.x * k); x < (l.x + l.w) * k; x++) { const p = (y * w + x) * 4; all++; if (off(p, l.ink) < off(p, l.field)) ink++; else if (off(p, l.field) < 40) field++; }
    return ink < all * .03 || field < all * .2; }).map(l => l.text);`, { lines, width: page.viewportSize().width });
const HUSH = '.hush .bar { opacity: 0 !important } .hush .say { visibility: hidden !important }';
// The still pictures load late and are painted when the browser finds the time. A check needs them all, right now.
const paint = page => page.evaluate(() => Promise.all([...document.images].map(i => { i.loading = 'eager'; i.decoding = 'sync'; return i.decode().catch(() => {}); })));
// Still edition: take each picture away and put it back. No line of words may change by it, not even its last letter.
// And where a picture ends before the screen does, only its sky may touch that edge. Anything else is a face cut in half.
async function strayPictures(page) {
  const bad = new Set(), full = { x: 0, y: 0, ...page.viewportSize() };
  await page.addStyleTag({ content: '.bare .still { visibility: hidden !important }' });
  await paint(page);
  const look = async (id, foot) => {
    const spot = await page.evaluate(([id, foot]) => {
      const part = document.getElementById(id), r = part.getBoundingClientRect();
      if (foot && r.height < innerHeight + 1) return null;
      scrollTo(0, Math.round(scrollY + (foot ? r.bottom - innerHeight : r.top)));
      document.body.classList.add('bare');
      const lines = [...part.querySelectorAll('.ln, p')].flatMap(e => { const r = document.createRange(); r.selectNodeContents(e); return [...r.getClientRects()]; }).filter(r => r.width > 2).map(r => [r.left, r.top + r.height * .15, r.right, r.bottom - r.height * .15]);
      const img = part.querySelector('img'), b = img.getBoundingClientRect(), s = getComputedStyle(img), left = b.left + parseFloat(s.paddingLeft), at = parseFloat(s.objectPosition) / 100;
      const spare = s.objectFit === 'contain' ? b.right - left - img.naturalWidth * Math.min((b.right - left) / img.naturalWidth, b.height / img.naturalHeight) : 0;
      return { lines, box: [b.left, b.top, b.right, b.bottom], under: document.querySelector('.bar').getBoundingClientRect().bottom + 20, ends: [left + spare * at, b.right - spare * (1 - at)] };
    }, [id, foot]);
    if (!spot) return [];
    await decode(page, full, 'window.bare = d');
    await page.evaluate(() => document.body.classList.remove('bare'));
    const { covers, shows, cut } = await decode(page, full, `const k = w / arg.width;
      const changes = ([l, t, r, b], by) => { for (let y = Math.max(0, Math.ceil(t * k)); y < Math.min(h, b * k); y++) for (let x = Math.max(0, Math.ceil(l * k)); x < Math.min(w, r * k); x++) { const p = (y * w + x) * 4; if (Math.abs(d[p] - bare[p]) + Math.abs(d[p + 1] - bare[p + 1]) + Math.abs(d[p + 2] - bare[p + 2]) > by) return true; } return false; };
      const low = arg.box[3], top = Math.max(arg.box[1], arg.under), [from, to] = arg.ends; // nothing counts up there: a face in the bar may still be moving
      return { covers: arg.lines.some(([l, t, r, b]) => changes([l, Math.max(t, arg.under), r, b], 40)), shows: changes(arg.box, 200), cut: from > 1 && changes([from, top, from + 1, low], 60) || to < arg.width - 1 && changes([to - 1, top, to, low], 60) };`, { ...spot, width: full.width });
    return [
      covers && `${id}: a picture touches the words`,
      cut && `${id}: a face is cut by the edge of its picture`,
      !foot && !shows && Math.min(full.height, spot.box[3]) - spot.box[1] > 80 && `${id}: its picture does not show`, // so this check never passes on a picture that was not painted yet
    ].filter(Boolean);
  };
  for (const id of await page.evaluate(() => [...document.querySelectorAll('.part')].map(p => p.id))) for (const foot of [false, true]) for (const found of await twice(page, () => look(id, foot))) bad.add(found);
  return [...bad];
}
// Live edition: take the words and the bar away, and nothing but sky may be where they were. A piece of the board there would look cut off.
// The AI's head behind the board has round corners. The scene has a far edge, and that would cut a corner off in a straight line. So look along the diagonal, from where the two edges would meet: the head starts after .29 of the corner's size when it is round, and after .5 when it is cut.
async function behindWords(page) {
  const bad = [];
  await page.addStyleTag({ content: HUSH });
  for (const id of ['see', 'reads', 'safe']) for (const at of [.1, .5, .9]) {
    const boxes = await page.evaluate(([id, at]) => {
      const part = document.getElementById('p-' + id), act = part.closest('.flight'), say = part.querySelector('.say'), [from, to] = say.dataset.scCue.split(' ').map(Number);
      scrollTo(0, scrollY + act.getBoundingClientRect().top + (from + (to - from) * at) * (act.offsetHeight - part.closest('.stage').offsetHeight));
      document.body.classList.add('hush');
      const r = say.getBoundingClientRect(), bar = document.querySelector('.bar').offsetHeight;
      return [[0, 0, innerWidth, bar], [r.left, bar, r.right, r.bottom]];
    }, [id, at]);
    await page.waitForTimeout(1200);
    const { n, corners } = await decode(page, { x: 0, y: 0, ...page.viewportSize() }, `let n = 0; const k = w / arg.width;
      for (const [l, t, r, b] of arg.boxes) for (let y = Math.ceil(t * k); y < Math.min(h, b * k); y++) for (let x = Math.ceil(l * k); x < Math.min(w, r * k); x++) { const p = (y * w + x) * 4; if (Math.abs(d[p] - d[0]) + Math.abs(d[p + 1] - d[1]) + Math.abs(d[p + 2] - d[2]) > 60) n++; }
      const cyan = (x, y) => { const p = (y * w + x) * 4; return d[p] < 120 && d[p + 1] > 180 && d[p + 2] > 200; }, first = (from, test) => { while (from < w + h && !test(from)) from++; return from; };
      const row = y => { const l = first(0, x => cyan(x, y)), r = first(0, x => cyan(w - 1 - x, y)); return w - l - r > 8 * k ? [l, r] : null; };
      const y = first(0, y => y >= h || row(y)); let R = 0, now; while ((now = row(y + R)) && R < .16 * (w - now[0] - now[1])) R++;
      const corners = !now ? ['no head'] : [x => x, x => w - 1 - x].map((at, i) => {
        const top = x => first(y - 1, y => cyan(at(x), y)), side = y => first(0, x => cyan(at(x), y)), x1 = now[i] + R, t = top(x1), y1 = t + R, l = side(y1);
        const cy = t + (top(x1 + R) - t) / R * (l - x1), cx = l + (side(y1 + (R >> 1)) - l) / (R >> 1) * (cy - y1);
        return +(first(0, n => cyan(at(Math.round(cx + n)), Math.round(cy + n))) / R).toFixed(2);
      });
      return { n: Math.round(n / k / k), corners };`, { boxes, width: page.viewportSize().width });
    if (n) bad.push(`${id}, ${at * 100}% through: ${n} square pixels`);
    if (id !== 'safe' && !corners.every(gap => gap > .1 && gap < .4)) bad.push(`${id}, ${at * 100}% through: the head has lost a corner, ${corners}`);
  }
  await page.evaluate(() => document.body.classList.remove('hush'));
  return bad;
}
// A sign is a face without an outline: two eyes and a mouth on a plain field. So look below the bar for three shapes, and see that each one is clear of every edge.
async function cutFaces(page, edition) {
  const bad = [], live = edition === 'live';
  await page.addStyleTag({ content: HUSH });
  if (!live) await paint(page);
  for (const id of ['needs']) {
    const clip = await page.evaluate(([id, live]) => {
      const part = document.getElementById('p-' + id), BAR = document.querySelector('.bar').offsetHeight + 4, by = y => scrollTo(0, scrollY + y);
      if (live) { const act = part.closest('.flight'), [from, to] = part.querySelector('.say').dataset.scCue.split(' ').map(Number); by(act.getBoundingClientRect().top + (from + to) / 2 * (act.offsetHeight - part.closest('.stage').offsetHeight)); }
      else by(part.getBoundingClientRect().top);
      document.body.classList.add('hush');
      const r = part.getBoundingClientRect(), x = r.left + 2, y = Math.max(BAR, r.top + 2); // 2: the seam between two parts can fall between two dots
      return { x, y, width: r.right - 2 - x, height: Math.min(innerHeight, r.bottom - 2) - y };
    }, [id, live]);
    await page.waitForTimeout(live ? 1500 : 100);
    const shapes = await decode(page, clip, `const s = 2, W = w / s | 0, H = h / s | 0, left = new Set(), out = [];
      for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) { const p = (y * w + x) * s * 4; if (Math.abs(d[p] - d[0]) + Math.abs(d[p + 1] - d[1]) + Math.abs(d[p + 2] - d[2]) > 120) left.add(y * W + x); }
      for (const first of left) { const todo = [first], box = [W, H, 0, 0]; let n = 0; left.delete(first);
        for (let at; (at = todo.pop()) !== undefined; n++) { const x = at % W, y = (at - x) / W; box[0] = Math.min(box[0], x); box[1] = Math.min(box[1], y); box[2] = Math.max(box[2], x); box[3] = Math.max(box[3], y);
          for (const [a, b] of [[x - 1, y], [x + 1, y], [x, y - 1], [x, y + 1]]) if (a >= 0 && a < W && left.delete(b * W + a)) todo.push(b * W + a); }
        if (n > 20) out.push(box.map(v => Math.round(v * s * arg / w))); }
      return out;`, clip.width);
    await page.evaluate(() => document.body.classList.remove('hush'));
    if (shapes.length !== 3 || shapes.some(([l, t, r, b]) => l < 4 || t < 4 || r > clip.width - 6 || b > clip.height - 6)) bad.push({ [id]: shapes, in: clip });
  }
  return bad;
}
// Colours run on under the camera and the bar at the foot. Words, links and buttons keep out. Only big type hangs out a little, by 6px at most, and the camera ends about 11px before its room does.
async function underCamera(page) {
  const all = [];
  for (const id of await page.evaluate(() => [...document.querySelectorAll('.part')].map(p => p.id).concat('the end', 'the menu'))) {
    // Look at each part where it stands still: in the live edition in the middle of its time, in the still one at the top of the screen.
    if (id === 'the menu') await page.locator('.more').click();
    else await page.evaluate(id => {
      const part = document.getElementById(id), act = part?.closest('.live .flight'), [from, to] = act ? part.querySelector('.say').dataset.scCue.split(' ').map(Number) : [0, 0];
      scrollTo(0, part ? scrollY + (act ?? part).getBoundingClientRect().top + (from + to) / 2 * (act ? act.offsetHeight - innerHeight : 0) : document.body.scrollHeight);
    }, id);
    await settle(page);
    all.push(...await page.evaluate(([id, room]) => {
      const part = document.getElementById(id), range = document.createRange(), walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      const shown = e => e.checkVisibility({ visibilityProperty: true }), found = [...document.querySelectorAll('a:not(.name), button, .name > *')].filter(shown).map(e => [e, e.getBoundingClientRect()]); // the name's own box is wider than what you see of it, to leave room for its ring
      while (walk.nextNode()) { const e = walk.currentNode.parentElement; if (walk.currentNode.data.trim() && !e.closest('script, style, .heard') && shown(e)) { range.selectNodeContents(walk.currentNode); for (const r of range.getClientRects()) if (r.width > 1) found.push([e, r]); } }
      return found.map(([e, r]) => [Math.max(room.left - r.left, r.right - innerWidth + room.right, (part ?? document.querySelector('.foot')).contains(e) ? r.bottom - innerHeight + room.bottom : 0), e.textContent.trim().slice(0, 30)]);
    }, [id, ROOM]));
  }
  await page.locator('.more').click(); await settle(page);
  const edges = () => page.evaluate(() => [...document.querySelectorAll('body *')].filter(e => e.checkVisibility() && (/^(canvas|img)$/i.test(e.tagName) || !/, 0\)$/.test(getComputedStyle(e).backgroundColor))).map(e => { const r = e.getBoundingClientRect(); return `${e.id || e.className || e.tagName}${r.left < .5 ? ', left edge' : ''}${r.right > innerWidth - .5 ? ', right edge' : ''}`; }));
  const now = await edges();
  await makeRoom(page, NO_ROOM); await settle(page);
  return { far: [...new Set(all.filter(([px]) => px > 6).map(([px, text]) => `${px.toFixed(1)}px: ${text}`))], short: (await edges()).filter((e, i) => e !== now[i]), most: +Math.max(...all.map(([px]) => px)).toFixed(1) };
}
// Big type is set tight, so measure the ink itself: draw each line alone and find the space between neighbours.
async function inkGaps(page) {
  const bad = [];
  await page.addStyleTag({ content: '.ink .bar, .ink .still, .ink .say p { visibility: hidden !important } .ink .ln { visibility: hidden } .ink .ln.solo { visibility: visible }' });
  const heads = await page.evaluate(() => [...document.querySelectorAll('.big')].filter(h => h.querySelectorAll('.ln').length > 1 && getComputedStyle(h.querySelector('.ln')).display === 'block').map((h, i) => { h.dataset.ink = i; return h.querySelectorAll('.ln').length; }));
  for (const [i, n] of heads.entries()) {
    const clip = await page.evaluate(i => { const h = document.querySelector(`[data-ink="${i}"]`); scrollTo(0, h.getBoundingClientRect().top + scrollY - 140); document.body.classList.add('ink'); const r = h.getBoundingClientRect(); return { x: r.x - 6, y: r.y - 30, width: r.width + 12, height: Math.min(innerHeight - r.y + 30, r.height + 70) }; }, i);
    const lines = [];
    for (let k = 0; k < n; k++) {
      await page.evaluate(([i, k]) => document.querySelectorAll(`[data-ink="${i}"] .ln`).forEach((l, j) => l.classList.toggle('solo', j === k)), [i, k]);
      lines.push(await decode(page, clip, 'const top = [], low = []; for (let x = 0; x < w; x++) { let a = null, b = null; for (let y = 0; y < h; y++) { const p = (y * w + x) * 4; if (Math.abs(d[p] - d[0]) + Math.abs(d[p + 1] - d[1]) + Math.abs(d[p + 2] - d[2]) > 150) { a ??= y; b = y; } } top.push(a); low.push(b); } return { top, low };'));
    }
    await page.evaluate(() => document.body.classList.remove('ink'));
    for (let k = 1; k < n; k++) { let gap = 1e9; lines[k - 1].low.forEach((b, x) => { if (b !== null) for (let s = -4; s <= 4; s++) if (lines[k].top[x + s] != null) gap = Math.min(gap, lines[k].top[x + s] - b); }); if (gap < 3) bad.push(`heading ${i + 1}, lines ${k} and ${k + 1}: ${gap}px`); }
  }
  return bad;
}

const load = () => os.loadavg().map(n => +n.toFixed(1));
const results = { machine: `${os.cpus()[0].model}, ${os.cpus().length} cores`, passed: true, groups: {} };
async function run(name) {
  const began = Date.now(), checks = [];
  let numbers, error;
  try { numbers = await groups[name]((pass, what, detail) => checks.push({ pass: !!pass, what, ...(!pass && detail !== undefined && { detail }) })); } catch (e) { error = e.stack; }
  const passed = !error && checks.every(c => c.pass);
  results.passed &&= passed;
  results.groups[name] = { passed, seconds: +((Date.now() - began) / 1000).toFixed(1), checks, numbers, ...(error && { error }) };
  console.log(`${passed ? 'pass' : 'FAIL'}  ${name}  (${checks.filter(c => c.pass).length} of ${checks.length}, ${results.groups[name].seconds} s)`);
  for (const c of checks) if (!c.pass || /words|speed|smooth/.test(name)) console.log(`      ${c.pass ? 'ok  ' : 'FAIL'} ${c.what}${c.detail ? '\n           ' + JSON.stringify(c.detail).slice(0, 900) : ''}`);
  if (error) console.log(error);
}
const wanted = name => !only.length || only.includes(name);
await Promise.all(['words', 'bar', 'boards', 'console', 'start', 'layout', 'jump', 'access', 'scrollcraft'].filter(wanted).map(run));
// These three time how soon a press answers, and all the work above would slow it down. So they run one by one, after it.
for (const name of ['setup', 'switch', 'star']) if (wanted(name)) await run(name);
// Other work on this machine spoils speed numbers. These two run alone, after the machine has calmed down.
if (wanted('speed') || wanted('smoothness')) {
  for (let i = 0; i < 12 && os.loadavg()[0] > os.cpus().length * .6; i++) await new Promise(r => setTimeout(r, 5000));
  results.loadBeforeSpeed = load(); console.log(`      load before the speed runs: ${results.loadBeforeSpeed.join(', ')} on ${os.cpus().length} cores`);
}
for (const name of ['speed', 'smoothness']) if (wanted(name)) await run(name);
results.loadAtTheEnd = load();
await chrome.close(); server.close();
if (!only.length) writeFileSync('checks/results.json', JSON.stringify(results, null, 2) + '\n');
console.log(results.passed ? 'All checks passed.' : 'Some checks failed.');
process.exit(results.passed ? 0 : 1);
