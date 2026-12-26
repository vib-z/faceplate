// The checks of the four newer parts: the boards, the setup, the switch and the star. run.mjs starts them.
import { webkit, chromium } from 'playwright';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { serve } from '../preview.mjs';
import { grade, lineFor, wordsOf } from './words.mjs';

const HOME = 'https://vib-z.github.io/faceplate/', HUB = 'https://github.com/vib-z/faceplate';
const EM = .632; // how wide a letter of the drawings is
const HAND = 'handoff/v1-switch.html'; // the same switch, for the other site
// A page with rude styles of its own, for that switch to stand on.
const RUDE = '<style>* { margin: 0; letter-spacing: .1em } nav { position: fixed; bottom: 0; display: block } header a, a:link, #head nav a { color: red; background: lime; padding: 20px; font-size: 40px; text-transform: uppercase } i { display: none } span { font: italic 30px serif } a::after { content: "!" }</style>';

// Two more builds, in a folder of their own: one with both addresses set, one with none. And a small page that stands in for v1.
export async function makeBuilds() {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'faceplate-')), hits = [], make = (name, env) => promisify(execFile)('node', ['build.mjs'], { env: { ...process.env, SITE_URL: '', V1_URL: '', ...env, OUT: path.join(folder, name) } });
  const v1 = http.createServer((q, r) => { if (!/favicon/.test(q.url)) hits.push(Date.now()); r.setHeader('content-type', 'text/html; charset=utf-8'); r.end(`<!doctype html><title>stand-in</title><meta name="viewport" content="width=device-width">${/handed/.test(q.url) ? `${RUDE}<header id="head">${readFileSync(HAND, 'utf8').replace('V2_URL', a.url)}</header>` : ''}<h1>A stand-in for v1</h1>`); });
  await new Promise(f => v1.listen(0, '127.0.0.1', f));
  const other = `http://127.0.0.1:${v1.address().port}/some/place/`;
  await Promise.all([make('with', { SITE_URL: 'https://example.org/face', V1_URL: other }), make('without', {})]);
  const a = await serve(4721, 4739, path.join(folder, 'with')), b = await serve(4721, 4739, path.join(folder, 'without'));
  return { other, hits, with: a.url, without: b.url, html: name => readFileSync(path.join(folder, name, 'index.html'), 'utf8'), stop() { for (const s of [a.server, b.server, v1]) { s.closeAllConnections(); s.close(); } rmSync(folder, { recursive: true }); } };
}

export function newParts({ open, pool, troubles, chrome, url, SIZES, EDITIONS, WORDS, visibleText }) {
  const wait = ms => new Promise(f => setTimeout(f, ms));
  // Runs one check in Chrome and in WebKit, side by side.
  const both = async work => { const safari = await webkit.launch(); try { await Promise.all([['Chrome', chrome], ['WebKit', safari]].map(([who, browser]) => work(who, browser))); } finally { await safari.close(); } };

  const boards = async ok => {
    const given = JSON.parse(readFileSync('src/boards.json', 'utf8')), drawn = given.boards ?? given, letters = s => [...s.replace(/\s/g, '')].sort().join(''), out = {};
    // Every board, both sides, at every size, in both browsers. The reader's own way of pressing comes after this.
    await both(async (who, browser) => pool(SIZES.map(size => async () => {
      const page = await open(size, 'still', { browser }), name = `${who} ${size.join('x')}`;
      const r = await page.evaluate(everyBoard, EM), file = r.size;
      ok(r.seen === 36, `${name}: 36 boards open and turn over (${file})`, r.seen);
      ok(!r.crooked.length, `${name}: in every row, each letter, block and dot is one cell wide`, r.crooked.slice(0, 6));
      ok(!r.cut.length && r.type >= 14, `${name}: nothing in a board, its name or its line is cut, and its type is ${r.type}px`, r.cut.slice(0, 6));
      ok(!r.moved.length, `${name}: nothing on the page moves when a board turns over`, r.moved);
      // What stands there is what the app drew, sign for sign, and what an AI gets, word for word.
      const wrong = drawn.filter(b => { const t = r.text[b.id], picture = b[file].lines.map(l => l.map(p => p[0]).join('').trimEnd()); return !t?.ai || t.you.some((row, i) => row.trimEnd() !== (picture[i] ?? '')) || t.ai.length !== b.ai.length || b.ai.some((p, i) => letters(t.ai[i]) !== letters(p.title + p.kind + p.summary)); }).map(b => b.id);
      ok(!wrong.length, `${name}: both sides hold exactly what the app gave`, wrong);
      out[name] = { drawing: file, type: r.type };
      await page.context().close();
    }), 4));

    // Each board by finger, by mouse and by keyboard, one after another, the way a reader does it.
    const shows = (page, title, side) => page.waitForFunction(([title, side]) => { const f = document.querySelector('.face'); return f.querySelector('h3').textContent === title && f.dataset.side === side && [...f.querySelectorAll('.eye')].every(e => (e.getAttribute('aria-pressed') === 'true') === (e.dataset.side === side)) && getComputedStyle(f.querySelector(side === 'you' ? '.front' : '.back')).visibility === 'visible'; }, [title, side], { timeout: 4000 }).then(() => true, () => false);
    const inView = (page, q) => page.evaluate(q => { const r = document.querySelector(q).getBoundingClientRect(); return r.top < innerHeight * .5 && r.bottom > innerHeight * .25; }, q);
    const ways = {
      finger: { size: [390, 844], async go(page, pick, title) {
        await pick.tap(); if (!await shows(page, title, 'you') || !await inView(page, '.slab')) return 'did not open';
        await page.locator('.eye[data-side="ai"]').tap(); if (!await shows(page, title, 'ai')) return 'did not turn over';
        await page.locator('.all').tap(); if (!await inView(page, '.map')) return 'no way back to the names';
      } },
      mouse: { size: [1440, 900], async go(page, pick, title) {
        await pick.click(); if (!await shows(page, title, 'you') || !await inView(page, '.slab')) return 'did not open';
        await page.locator('.slab').click({ position: { x: 200, y: 120 } }); if (!await shows(page, title, 'ai')) return 'did not turn over';
      } },
      keyboard: { size: [1440, 900], async go(page, pick, title, i) {
        if (!i) await pick.focus(); else await page.keyboard.press('Tab');
        if (!await pick.evaluate(e => e === document.activeElement)) return 'Tab does not reach it';
        await page.keyboard.press('Enter'); if (!await shows(page, title, 'you')) return 'did not open';
        await page.keyboard.press('Enter'); if (!await shows(page, title, 'ai')) return 'did not turn over';
      } },
    };
    await both((who, browser) => Promise.all(Object.entries(ways).filter(([way]) => who === 'Chrome' || way === 'finger').map(async ([way, { size, go }]) => {
      const page = await open(size, 'still', { browser }), picks = page.locator('.pick'), bad = [];
      const titles = await picks.allTextContents();
      if (way === 'keyboard') { await picks.first().focus(); await page.keyboard.press('Enter'); await shows(page, titles[0], 'you'); await picks.nth(1).focus(); await page.keyboard.press('Enter'); await shows(page, titles[1], 'you'); } // so the first one is not open already
      for (const [i, title] of titles.entries()) { const why = await go(page, picks.nth(i), title, i); if (why) bad.push(`${title}: ${why}`); }
      ok(titles.length === 36 && !bad.length, `${who}, by ${way}: all 36 boards open with one press and turn over with one more`, bad);
      if (way === 'mouse') {
        const look = pick => pick.evaluate(e => { const s = getComputedStyle(e); return [s.backgroundColor, s.color, s.boxShadow].join(' '); });
        const chosen = await look(picks.last()), rest = await look(picks.nth(3)); await picks.nth(3).hover(); const pointed = await look(picks.nth(3));
        ok(new Set([chosen, rest, pointed]).size === 3 && pointed.split(' rgb')[0] === rest.split(' rgb')[0], 'pointing at a name frames it, and does not make it look like the board you chose', { chosen, rest, pointed });
      }
      if (way === 'keyboard') {
        await picks.first().focus(); await page.keyboard.press('ArrowDown'); const second = await page.evaluate(() => document.activeElement.textContent);
        await page.keyboard.press('w'); const jumped = await page.evaluate(() => document.activeElement.textContent);
        ok(second === titles[1] && /^w/i.test(jumped), 'in the names, the arrow keys go to the next one, and a letter jumps to a name that starts with it', [second, jumped]);
        const told = await page.evaluate(() => { const p = document.querySelector('.pick'); return [document.getElementById(p.getAttribute('aria-describedby')).textContent, document.querySelectorAll('.pick[aria-current="true"]').length, document.querySelector('.front').getAttribute('aria-label')]; });
        ok(wordsOf(told[0]).length > 3 && told[1] === 1 && /as a picture/.test(told[2]), 'a screen reader hears each line with its name, which board is open, and what the picture is', told);
      }
      await page.context().close();
    })));

    // With motion on, the mouth shuts and opens and the rows turn in a wave. It must come to rest, and leave nothing behind.
    const page = await open([390, 844]), files = [];
    page.on('request', r => /boards\//.test(r.url()) && files.push(r.url().split('/').pop()));
    const early = await page.evaluate(() => performance.getEntriesByType('resource').some(r => /boards\//.test(r.name)));
    await page.locator('.pick', { hasText: 'Watchlist' }).tap(); await shows(page, 'Watchlist', 'you'); await wait(700);
    await page.locator('.slab').tap({ position: { x: 120, y: 200 } }); await shows(page, 'Watchlist', 'ai'); await wait(1700);
    const rest = await page.evaluate(() => ({ moving: document.querySelector('.face').getAnimations({ subtree: true }).length, clip: getComputedStyle(document.querySelector('.slab')).clipPath, flat: [...document.querySelectorAll('.back span.r')].every(r => { const m = new DOMMatrix(getComputedStyle(r).transform); return Math.abs(m.m22 - 1) < .001 && Math.abs(m.m23) < .001; }) }));
    ok(!rest.moving && rest.clip === 'none' && rest.flat, 'with motion on, a board opens, turns over and comes to rest', rest);
    ok(!early && String(files) === 'narrow.json', 'the drawings load when the reader comes near, and only the size that fits', [early, files]);
    await page.context().close();
    // Without a connection the page says so, and the next press tries again.
    const cut = await open([390, 844], 'still', { before: (_, page) => page.route('**/boards/*.json', r => r.abort()) });
    await cut.locator('.pick', { hasText: 'Deals' }).tap(); await cut.waitForTimeout(300); const told = await cut.locator('.lip p').textContent();
    await cut.unroute('**/boards/*.json'); await cut.locator('.pick', { hasText: 'Deals' }).tap(); await cut.waitForFunction(() => document.querySelectorAll('.front span.r').length > 20, null, { timeout: 4000 }).catch(() => {});
    ok(/did not load/.test(told) && await shows(cut, 'Deals', 'you') && await cut.locator('.front span.r').count() > 20, 'a board that did not load says so, and one more press loads it', told);
    await cut.context().close();
    return out;
  };

  const setup = async ok => {
    const page = await open([1440, 900], 'still'), site = await page.getAttribute('meta[property="og:url"]', 'content'), line = lineFor(site);
    const seen = await page.evaluate(() => ({ codes: [...document.querySelectorAll('code, pre, kbd, samp')].map(c => c.textContent), lists: document.querySelectorAll('ol').length, words: document.body.innerText.replace(document.querySelector('code').innerText, '').replace('“curl”', ''), buttons: document.querySelectorAll('.take button').length, send: new URL(document.querySelector('.send').href).searchParams.get('body'), phone: document.querySelector('.later').checkVisibility() }));
    ok(seen.codes.length === 1 && seen.codes[0] === line, `the page holds one line to copy, letter for letter: ${line}`, seen.codes);
    ok(!seen.lists && seen.buttons === 1 && !/\b(?:curl|brew|npm|npx|sudo|bash|git clone|faceplate agents)\b|\$ /i.test(seen.words), 'no other command, no numbered steps, one button');
    const file = await page.request.get(new URL('setup.md', url).href), same = readFileSync('src/setup.md');
    ok(file.ok() && Buffer.compare(await file.body(), same) === 0, 'setup.md is served next to the page, byte for byte');
    const guide = String(same).split('\n'), named = JSON.parse(readFileSync('src/names.json', 'utf8')).flatMap(([, boards]) => boards), lost = named.filter(([id, name]) => !['recipes', 'boards'].some(folder => guide.includes(`- ${name}: \`${folder}/${id}.toml\``)));
    ok(named.length === 36 && !lost.length, 'setup.md lists all 36 boards by their names on the page, each next to its own id', lost);
    ok(await page.getAttribute('.take p a[href="setup.md"]', 'href') === 'setup.md', 'a quiet link opens it, to read it first');
    const phone = await open([390, 844], 'still');
    ok(seen.send === site && !seen.phone && await phone.locator('.later').isVisible(), 'people on a phone, and only they, can send themselves this address', [seen.send, seen.phone]);

    // Playwright's own small Chromium keeps its clipboard to itself, so this never touches yours.
    const browser = await chromium.launch(), copied = {};
    const changed = async (page, button, look) => (await page.waitForFunction(([b, look]) => b.firstChild.data !== 'Copy' && eval(look)(b), [await button.elementHandle(), String(look)], { timeout: 5000 }).catch(() => null))?.jsonValue();
    for (const [size, edition] of [[[390, 844], 'still'], [[1440, 900], 'still'], [[390, 844], 'live']]) for (const way of ['clipboard', 'fallback']) {
      const page = await open(size, edition, { browser, permissions: ['clipboard-read', 'clipboard-write'] }), button = page.locator('.copy');
      if (way === 'fallback') await page.evaluate(() => { navigator.clipboard.writeText = () => Promise.reject(new Error('no')); });
      await page.evaluate(() => navigator.clipboard.write([new ClipboardItem({ 'text/plain': 'nothing' })]));
      await (size[0] < 600 ? button.tap() : button.click());
      const [shown, said] = await changed(page, button, b => [b.firstChild.data, document.querySelector('.after').textContent]) ?? [], got = await page.evaluate(() => navigator.clipboard.readText());
      ok(got === line && shown === 'Copied' && /paste it into Claude Code or Codex/.test(said), `${size[0]} wide, ${edition}, ${way}: the button copies the line, shows it and says what comes next`, [got, shown, said]);
      copied[`${size[0]} ${edition} ${way}`] = got;
      await page.context().close();
    }
    // When a browser refuses to copy, the button says so in one line that fits, and the line is selected.
    for (const size of [[320, 640], [360, 740], [390, 844], [844, 390], [1440, 900]]) {
      const page = await open(size, 'still', { browser }), button = page.locator('.copy');
      await page.evaluate(() => { navigator.clipboard.writeText = () => Promise.reject(new Error('no')); document.execCommand = () => false; });
      await (size[0] < 600 || size[1] < 500 ? button.tap() : button.click());
      const seen = await changed(page, button, b => { const words = document.createRange(); words.selectNode(b.firstChild); const lines = [...words.getClientRects()], box = b.getBoundingClientRect(); return { label: b.firstChild.data, lines: lines.length, spare: Math.min(lines[0].left - box.left, box.right - lines[0].right), selected: String(getSelection()).trim(), said: document.querySelector('.after').textContent }; }) ?? {}, bad = await page.evaluate(troubles);
      ok(seen.label === 'Not copied' && seen.lines === 1 && seen.spare >= 6 && seen.selected === line && /selected/.test(seen.said) && !bad.length, `${size.join('x')}, copying fails: the button says "${seen.label}", which fits, and the line is selected`, [seen, bad]);
      await page.context().close();
    }
    await browser.close();
    return { address: site, copied };
  };

  let builds;
  const theSwitch = async ok => {
    builds = await makeBuilds();
    const { other, hits } = builds, there = `${new URL(other).origin}/**`, took = {};
    try {
      const html = builds.html('with'), bare = builds.html('without');
      ok(!html.includes(HOME) && ['og:url" content="', 'og:image" content="', 'body='].every(q => html.includes(`${q}https://example.org/face/`)), 'SITE_URL reaches the phone help and the share picture, and the default address is gone');
      ok(!/V1_URL|SITE_URL|class="sw/.test(bare) && bare.includes(`${HOME}share.png`), 'without V1_URL there is no switch in the page, and the address is the default one');
      const plain = await open([390, 844], 'still', { at: builds.with }), command = await plain.evaluate(() => document.querySelector('code').textContent);
      ok(command === lineFor('https://example.org/face/'), 'the line to copy carries the address from SITE_URL', command);
      const all = grade((await plain.evaluate(visibleText)).filter(b => b.kind === 'page').map(b => b.text));
      ok(all.words <= WORDS, `with the switch the page has ${all.words} words, ${WORDS} at most`);

      // In view, whole, and clear of its neighbours at every size. And no gap without it.
      await pool([...SIZES, [320, 454]].flatMap(size => Object.keys(EDITIONS).map(edition => async () => { // the last one is the smallest phone there is, with its browser's bars showing
        const name = `${size.join('x')} ${edition}`, page = await open(size, edition, { at: builds.with });
        const look = () => page.evaluate(() => { const box = q => { const r = document.querySelector(q)?.getBoundingClientRect(); return r && [r.left, r.top, r.right, r.bottom].map(v => +v.toFixed(1)); }; const get = [...document.querySelectorAll('.get')].find(e => e.checkVisibility({ visibilityProperty: true })); get.id ||= 'way-in'; return { name: box('.name'), get: box(`#${get.id}`), sw: box('.sw'), v1: box('.sw-1'), v2: box('.sw-2'), h1: box('h1'), W: innerWidth, H: innerHeight }; });
        const r = await look(), apart = (a, b) => Math.max(b[0] - a[2], a[0] - b[2], b[1] - a[3], a[1] - b[3]), bad = await page.evaluate(troubles);
        const near = { 'name and switch': apart(r.name, r.sw), 'switch and Get Faceplate': apart(r.sw, r.get), 'name and Get Faceplate': apart(r.name, r.get), 'switch and headline': apart(r.sw, r.h1) };
        ok(r.sw[0] >= 8 && r.sw[1] >= 0 && r.sw[2] <= r.W - 8 && r.sw[3] <= r.H && [r.v1, r.v2].every(b => b[2] - b[0] >= 44 && b[3] - b[1] >= 44) && Object.values(near).every(gap => gap >= 8) && !bad.length, `${name}: the switch is in view, whole, and clear of its neighbours`, { near, r, bad });
        await page.goto(builds.without); await page.waitForTimeout(300);
        const gap = await page.evaluate(() => { const at = id => { const p = document.getElementById(id); return parseFloat(getComputedStyle(p).paddingTop); }; return [document.querySelectorAll('.sw').length, at('p-hero') - at('p-miss')]; });
        ok(!gap[0] && Math.abs(gap[1]) < 1, `${name}: without V1_URL nothing is there, and there is no gap`, gap);
        await page.context().close();
      })), 5);

      // It goes there within 300 ms, by mouse, finger and keyboard, and Back shows v2 again, also when the browser kept the old page as it was.
      const keeps = await chromium.launch({ channel: 'chrome', ignoreDefaultArgs: ['--disable-back-forward-cache'] }), safari = await webkit.launch();
      const awake = page => page.evaluate(() => { const s = document.querySelector('.sw'), knob = new DOMMatrix(getComputedStyle(s, '::before').transform).m41; return { going: s.classList.contains('go'), knob: Math.abs(knob) < 1, on: s.querySelector('[aria-current]').textContent, kept: window.kept }; });
      for (const [who, browser] of [['Chrome', keeps], ['WebKit', safari]]) for (const [way, size] of [['mouse', [1440, 900]], ['finger', [390, 844]], ['keyboard', [1440, 900]]]) {
        const page = await open(size, 'live', { at: builds.with, browser, before: (_, page) => page.addInitScript(() => addEventListener('pageshow', e => { window.kept = e.persisted; })) }), link = page.locator('.sw a'), n = hits.length;
        if (way === 'keyboard') await link.focus(); else if (way === 'mouse') await link.hover();
        const began = Date.now(); // the press itself starts here
        await Promise.all([page.waitForURL(there), way === 'keyboard' ? page.keyboard.press('Enter') : way === 'finger' ? link.tap() : link.click()]);
        took[`${who} ${way}`] = hits[n] - began;
        ok(page.url() === other && hits[n] - began <= 300, `${who}, by ${way}: v1 opens in the same tab, ${hits[n] - began} ms after the press`, page.url());
        await page.goBack({ waitUntil: 'commit' }); await page.waitForTimeout(900); // a page that was kept does not load again
        const back = await awake(page);
        ok(!back.going && back.knob && back.on === 'site v2', `${who}, by ${way}: Back shows v2 again${back.kept ? ' (the page was kept as it was)' : ''}`, back);
        if (who === 'Chrome' && way === 'mouse') ok(back.kept, 'Chrome really kept the page as it was, so this tests what it should');
        // Some browsers keep the page but not this one. So play that moment too.
        await page.evaluate(() => { document.querySelector('.sw').classList.add('go'); dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true })); }); await page.waitForTimeout(400);
        ok(!(await awake(page)).going, `${who}, by ${way}: a page that comes back as it was left shows v2`);
        await page.context().close();
      }
      // The usual keys open it in a new tab, and this page stays on v2.
      const page = await open([1440, 900], 'live', { at: builds.with }), [tab] = await Promise.all([page.context().waitForEvent('page'), page.locator('.sw a').click({ modifiers: ['ControlOrMeta'] })]);
      await tab.waitForURL(there); await page.waitForTimeout(300);
      ok(tab.url() === other && page.url() === builds.with && !(await awake(page)).going, 'with the usual key it opens in a new tab, and this page stays on v2');
      const quiet = await open([390, 844], 'still', { at: builds.with, javaScriptEnabled: false });
      const says = await quiet.locator('.sw').evaluate(e => [e.innerText.replace(/\s+/g, ' ').trim(), e.getAttribute('aria-label'), e.querySelector('a').target]).catch(e => [String(e)]);
      await quiet.locator('.sw a').tap(); await quiet.waitForURL(there);
      ok(quiet.url() === other && says[0] === 'site v1 site v2' && /versions of this website/.test(says[1]) && !says[2], 'without JavaScript it is a plain link, and it says that these are versions of this website', says);
      for (const p of [page, quiet, plain]) await p.context().close();
      // The same switch for the other site, tried on a page with rude styles of its own. There v1 is on, and v2 is the link.
      for (const [who, browser] of [['Chrome', keeps], ['WebKit', safari]]) {
        const page = await open([320, 640], 'live', { at: `${new URL(other).origin}/handed/`, browser }), link = page.locator('#fpv1v2 a');
        const look = () => page.evaluate(() => { const nav = document.getElementById('fpv1v2'), a = nav.querySelector('a'), size = e => { const r = e.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; }; return { on: nav.querySelector('[aria-current]').textContent, slid: nav.className, size: String([...size(nav), ...size(a)]), type: getComputedStyle(a).font, ink: getComputedStyle(a).color, field: getComputedStyle(a).backgroundColor, files: performance.getEntriesByType('resource').filter(e => !/favicon|^data:/.test(e.name)).length }; });
        const seen = await look();
        ok(seen.on === 'site v1' && seen.size === '152,52,72,44' && seen.ink === 'rgb(252, 252, 252)' && /^17px.*fpv1v2/.test(seen.type) && /, 0\)$/.test(seen.field) && !seen.files, `${who}: the switch for the other site keeps its look on a page with rude styles, and needs no other file`, seen);
        const began = Date.now(), asked = page.waitForRequest(builds.with).then(() => Date.now() - began);
        await Promise.all([page.waitForURL(builds.with), link.tap()]);
        ok(await asked <= 300, `${who}: it opens v2 in the same tab, ${await asked} ms after the press`);
        await page.goBack({ waitUntil: 'commit' }); await page.waitForTimeout(700);
        await page.keyboard.press('Shift'); await link.focus(); const ring = await link.evaluate(a => getComputedStyle(a).outline);
        ok(/3px/.test(ring) && /solid/.test(ring), `${who}: it shows where the keyboard is`, ring);
        const back = await look();
        ok(back.on === 'site v1' && !back.slid, `${who}: and Back shows v1 there`, back);
        await page.context().close();
      }
      // A plate may spring, but it never leaves the outline: every step of each move is measured, not only where it stops.
      for (const [who, browser] of [['Chrome', keeps], ['WebKit', safari]]) for (const [what, at, nav, go] of [['this site', builds.with, '.sw', 'go'], ...(existsSync(HAND) ? [['the other site', `${new URL(other).origin}/handed/`, '#fpv1v2', 'fpv1v2-go']] : [])]) {
        const page = await open([1440, 900], 'live', { at, browser }), out = {};
        await page.addStyleTag({ content: `${nav}${nav}::before, ${nav}${nav} a::before { transition-duration: 9s !important }` });
        const moves = { 'pointed at': () => page.hover(`${nav} a`), left: () => page.mouse.move(700, 600), pressed: () => page.evaluate(([nav, go]) => document.querySelector(nav).classList.add(go), [nav, go]), 'and back': () => page.evaluate(([nav, go]) => document.querySelector(nav).classList.remove(go), [nav, go]) };
        for (const [move, start] of Object.entries(moves)) {
          await start(); await page.waitForTimeout(100);
          out[move] = await page.evaluate(nav => {
            const el = document.querySelector(nav), box = (e, part) => {
              const s = getComputedStyle(e, part), r = e.getBoundingClientRect(), m = new DOMMatrix(s.transform), [ox, oy] = s.transformOrigin.split(' ').map(parseFloat), x = r.left + parseFloat(s.left), y = r.top + parseFloat(s.top);
              const xs = [0, parseFloat(s.width)].map(v => x + ox + (v - ox) * m.a + m.e), ys = [0, parseFloat(s.height)].map(v => y + oy + (v - oy) * m.d + m.f);
              return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys) + (m.d < -.001 ? 99 : 0)]; // a plate that turns inside out is out
            };
            const own = el.getBoundingClientRect(), line = getComputedStyle(el, '::after').content === 'none' ? [own.left, own.top, own.right, own.bottom] : box(el, '::after');
            const plates = el.getAnimations({ subtree: true }).filter(a => a.effect.pseudoElement === '::before' && a.effect.target.tagName !== 'I'); let worst = -99;
            for (let t = 0; t <= 9000; t += 50) { for (const a of plates) { a.pause(); a.currentTime = t; } for (const a of plates) { const b = box(a.effect.target, '::before'); worst = Math.max(worst, line[0] - b[0], line[1] - b[1], b[2] - line[2], b[3] - line[3]); } }
            for (const a of plates) a.finish();
            return +worst.toFixed(1);
          }, nav);
        }
        ok(Object.values(out).every(v => v > -99 && v <= .5), `${who}, the switch for ${what}: no plate leaves the outline while it moves`, out);
        await page.context().close();
      }
      await keeps.close(); await safari.close();
    } finally { builds.stop(); }
    return { millisecondsFromPressToRequest: took };
  };

  const star = async ok => {
    const took = {}, html = readFileSync('dist/index.html', 'utf8'); // nothing here ever reaches GitHub: a small stand-in answers for it
    const standIn = context => context.route('https://github.com/**', r => r.fulfill({ contentType: 'text/html', body: '<title>stand-in</title>' }));
    const ways = [['mouse', [1440, 900]], ['finger', [390, 844]], ['keyboard', [1440, 900]]];
    await both((who, browser) => Promise.all([...Object.keys(EDITIONS), 'no script'].map(async edition => { for (const [way, size] of ways) {
      if (edition === 'no script' && way === 'keyboard') continue;
      const name = `${who}, ${edition}, by ${way}`, page = await open(size, edition === 'live' ? 'live' : 'still', { browser, before: standIn, ...(edition === 'no script' && { javaScriptEnabled: false }) }), link = page.locator('.wish'), shape = () => page.evaluate(() => [...document.querySelectorAll('.wish i')].map(i => getComputedStyle(i).clipPath));
      const square = await shape();
      await page.evaluate(() => scrollTo(0, document.querySelector('#star').getBoundingClientRect().top + scrollY));
      if (way === 'mouse') await link.hover(); else if (way === 'keyboard') { const alt = who === 'WebKit' ? 'Alt+' : ''; await link.focus(); await page.keyboard.press(`${alt}Shift+Tab`); await page.keyboard.press(`${alt}Tab`); } // Safari's own key for links is Alt and Tab
      await wait(900);
      const stars = await shape();
      if (edition !== 'no script' || way === 'mouse') ok(stars.every((s, i) => s !== square[i] && /polygon/.test(s)), `${name}: its eyes turn into stars`, stars);
      if (edition !== 'no script') await page.evaluate(() => addEventListener('click', e => { window.press = { held: e.defaultPrevented, ms: performance.now() - e.timeStamp }; }));
      const began = Date.now(), [tab] = await Promise.all([page.context().waitForEvent('page'), way === 'finger' ? link.tap() : way === 'keyboard' ? page.keyboard.press('Enter') : link.click()]);
      const ms = Date.now() - began; took[name] = ms;
      await tab.waitForURL('https://github.com/**');
      ok(tab.url() === HUB && page.url().startsWith(url), `${name}: a press opens the project's page in a new tab`, [tab.url(), ms]);
      if (edition !== 'no script') {
        const press = await page.evaluate(() => window.press);
        ok(!press.held && press.ms < 100, `${name}: at once, for the page holds the press for only ${press.ms.toFixed(1)} ms`, press);
        ok(await tab.evaluate(() => window.opener === null), `${name}: the new tab cannot reach back`);
        await tab.close(); await page.bringToFront(); await wait(4200);
        ok(!await page.evaluate(() => document.querySelector('#star').getAnimations({ subtree: true }).filter(a => a.playState === 'running').length), `${name}: everything comes to rest within five seconds`);
      }
      await page.context().close();
    } })));
    ok(new RegExp(`<a class="wish" href="${HUB}" target="_blank" rel="noopener">`).test(html), 'the star is a real link in the page itself');
    ok(!/thank|\bstars\b|stargazer/i.test(html.replace(/<style[\s\S]*?<\/style>/g, '')), 'no thanks for a star, and no number of stars');
    return { millisecondsFromPressToNewTab: took };
  };

  return { boards, setup, switch: theSwitch, star };
}

// Runs inside the page: opens every board, turns it over, and measures each row on both sides.
async function everyBoard(EM) {
  const face = document.querySelector('.face'), slab = face.querySelector('.slab'), css = getComputedStyle(face), size = css.getPropertyValue('--size').trim(), pause = ms => new Promise(f => setTimeout(f, ms));
  const crooked = [], cut = [], text = {}, moved = [], foot = () => document.getElementById('get').getBoundingClientRect().top + scrollY, range = document.createRange(), type = parseFloat(getComputedStyle(slab).fontSize), cell = type * EM;
  scrollTo(0, face.getBoundingClientRect().top + scrollY - 80);
  // Every sign the drawings use, in both weights: ten of them must be ten cells wide.
  const all = await (await fetch(`boards/${size}.json`)).json(), signs = new Set(JSON.stringify(all).replace(/\\"/g, '"').replace(/<[^>]*>/g, '')), probe = document.createElement('span');
  probe.style.cssText = 'position:absolute;white-space:pre;visibility:hidden'; slab.append(probe);
  await document.fonts.load(`400 ${type}px Cells`, '█'); await document.fonts.load(`700 ${type}px Cells`, '█');
  for (const weight of [400, 700]) for (const sign of signs) { probe.style.fontWeight = weight; probe.textContent = sign.repeat(10); const w = probe.getBoundingClientRect().width; if (Math.abs(w - 10 * cell) > .2) crooked.push(`${sign} (${weight}): ${(w / cell / 10).toFixed(3)} cells`); }
  probe.remove();
  let seen = 0;
  for (const entry of document.querySelectorAll('.map [data-id]')) {
    const pick = entry.querySelector('.pick'), title = pick.textContent, sides = {};
    if (pick.scrollWidth > pick.clientWidth || pick.getBoundingClientRect().right > innerWidth) cut.push(`the name ${title}`);
    pick.click(); let before;
    for (let i = 0; i < 1000 && !(face.querySelector('h3').textContent === title && face.dataset.side === 'you'); i++) await pause(5);
    for (const side of ['you', 'ai']) {
      if (side === 'ai') face.querySelector('.eye[data-side="ai"]').click();
      await pause(0);
      const el = face.querySelector(side === 'you' ? '.front' : '.back'), rows = [...el.querySelectorAll('span.r')], box = slab.getBoundingClientRect();
      if (getComputedStyle(el).visibility !== 'visible') { cut.push(`${title}, ${side}: not to be seen, the face shows ${face.dataset.side}, ${face.querySelector('h3').textContent}`); break; }
      if (side === 'you') before = foot(); else if (Math.abs(foot() - before) > 1) moved.push(`${title}: ${foot() - before}px`);
      for (const [i, row] of rows.entries()) {
        const t = row.textContent; if (!t.trim()) continue;
        range.selectNodeContents(row); const r = range.getBoundingClientRect(), n = [...t].length;
        if (Math.abs(r.width - n * cell) > cell * .15) crooked.push(`${title}, ${side}, row ${i + 1}: ${r.width.toFixed(1)}px for ${n} cells of ${cell.toFixed(2)}px`);
        if (r.left < Math.max(0, box.left) - .5 || r.right > Math.min(innerWidth, box.right) + .5 || r.top < box.top - .5 || r.bottom > box.bottom + .5) cut.push(`${title}, ${side}, row ${i + 1}`);
      }
      sides[side] = side === 'you' ? rows.map(r => r.textContent) : [...el.querySelectorAll('p:not([aria-hidden])')].map(p => p.textContent);
      if (side === 'ai') seen++;
    }
    for (const e of face.querySelectorAll('.lip h3, .lip p, .all span')) if (e.scrollWidth > e.clientWidth + 1 && e.clientWidth) cut.push(`${title}: ${e.textContent}`);
    text[entry.dataset.id] = sides;
  }
  return { size, seen, crooked, cut, type, text, moved };
}
