// The checks of the bar at the top: every size, every state, every link, the menu and the colours. run.mjs starts them.
import { chromium, webkit } from 'playwright';
import AxeBuilder from '@axe-core/playwright';
import { makeBuilds } from './parts.mjs';

const SIZES = [[320, 568], [360, 640], [390, 844], [430, 932], [568, 320], [844, 390], [768, 1024], [1024, 768], [1280, 640], [1440, 900], [1920, 1080]];
const ZOOMED = [[720, 450], [640, 320], [512, 384], [960, 540]]; // the same screens at 200% zoom
const HUB = 'https://github.com/vib-z/faceplate';
const PLACES = { '#jobs': '#jobs .big', '#safety': '#p-safe .big', '#boards': '#boards .big', '#get': '#get .big' }; // where each link leads, and the heading it must show
// What the bar must say while each part fills most of the screen. The beginning and the end are no places in the bar.
const SAYS = { 'p-hero': '', 'p-miss': '', 'p-rise': '', 'p-needs': '', jobs: '#jobs', 'p-see': '#jobs', 'p-reads': '#jobs', 'p-safe': '#safety', boards: '#boards', get: '#get', star: '' };

// Runs in the page. Reaches each thing, and measures its ring against every line of words, against the eyes over them, and against the face in the name.
const RINGS = async q => {
  const seen = e => e.checkVisibility({ visibilityProperty: true, opacityProperty: true }) && !e.closest('.heard'), cut = [], rings = [];
  const words = () => {
    const out = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) { const n = walk.currentNode, r = document.createRange(); if (!n.data.trim() || !seen(n.parentElement)) continue; r.selectNodeContents(n); for (const b of r.getClientRects()) if (b.width > 2) out.push({ of: n.parentElement, text: n.data.trim().slice(0, 30), l: b.left + 1, t: b.top + b.height * .2, r: b.right - 1, b: b.bottom - b.height * .2 }); }
    for (const i of document.querySelectorAll('.bar i, .first i')) { if (!seen(i)) continue; const lid = parseFloat(getComputedStyle(i).getPropertyValue('--lid')), b = i.getBoundingClientRect(), mid = (b.top + b.bottom) / 2, h = b.height * lid / 2; out.push({ of: i, text: 'the eyes', l: b.left, t: mid - h, r: b.right, b: mid + h }); }
    const f = document.querySelector('.name img'), b = f.getBoundingClientRect(); return [...out, { of: f, text: 'the face in the name', l: b.left + b.width * .13, t: b.top + b.height * .13, r: b.right - b.width * .13, b: b.bottom - b.height * .13 }];
  };
  for (const e of [...document.querySelectorAll(q)].filter(seen)) {
    e.focus({ preventScroll: true }); await new Promise(r => setTimeout(r, 30));
    for (const x of [e, ...e.querySelectorAll('*')]) {
      const s = getComputedStyle(x), w = parseFloat(s.outlineWidth), o = parseFloat(s.outlineOffset), b = x.getBoundingClientRect(); if (s.outlineStyle === 'none' || !w) continue;
      const name = (e.getAttribute('aria-label') || e.textContent).trim().slice(0, 24), shade = Math.max(0, ...s.boxShadow.split(/,(?![^(]*\))/).filter(v => !/inset|none/.test(v)).map(v => parseFloat(v.replace(/rgba?\([^)]*\)/, '').trim().split(/\s+/)[3])));
      rings.push(name);
      for (const t of words()) {
        if (!!t.of.closest('.bar') !== !!e.closest('.bar')) continue;
        const own = e.contains(t.of), far = Math.max(o + w, shade), hits = by => t.l < b.right + by && t.r > b.left - by && t.t < b.bottom + by && t.b > b.top - by, inside = t.l >= b.left - o && t.r <= b.right + o && t.t >= b.top - o && t.b <= b.bottom + o;
        if (own ? !inside && hits(o + w) : hits(far)) cut.push(`the ring of "${name}" touches "${t.text}"`);
      }
    }
  }
  return { cut, rings };
};

export function barChecks({ open, pool, decode, chrome, url, EDITIONS, theirs = SIZES }) {
  const wait = ms => new Promise(f => setTimeout(f, ms)), small = ([w]) => w < 1000, both = Object.keys(EDITIONS);
  const quiet = context => context.route('https://github.com/**', r => r.fulfill({ contentType: 'text/html', body: '<title>stand-in</title>' })); // nothing here ever reaches GitHub
  const press = (page, q, touch) => touch ? page.locator(q).tap() : page.locator(q).click();
  const touchy = page => page.evaluate(() => matchMedia('(pointer: coarse)').matches);
  const menu = page => page.evaluate(() => { const more = document.querySelector('.more'); return { open: document.documentElement.classList.contains('open'), told: more.getAttribute('aria-expanded'), word: more.textContent, focus: document.activeElement.closest('.places') ? 'menu' : document.activeElement === more ? 'button' : document.activeElement.className, behind: [...document.querySelectorAll('main, footer')].every(e => e.inert), y: Math.round(scrollY) }; });
  const isShut = m => !m.open && m.told === 'false' && m.word === 'Menu' && !m.behind, isOpen = m => m.open && m.told === 'true' && m.word === 'Close' && m.behind && m.focus === 'menu';

  return async ok => {
    const builds = await makeBuilds(), safari = await webkit.launch(), keeps = await chromium.launch({ channel: 'chrome', ignoreDefaultArgs: ['--disable-back-forward-cache'] }), numbers = {}, jobs = [], plan = list => jobs.push(...list);
    const at = { 'with the switch': builds.with, 'without it': builds.without };
    try {
      // 1. Every size, with the switch and without it: at the top, further down, and with the menu open.
      plan([...theirs, ...(theirs === SIZES ? ZOOMED : [])].flatMap(size => Object.entries(at).flatMap(([kind, address]) => both.map(edition => async () => {
        const name = `${size.join('x')} ${edition}, ${kind}`, page = await open(size, edition, { at: address, before: quiet }), bad = {};
        const top = await page.evaluate(barNow);
        bad.top = top.bad;
        ok(top.get && (kind === 'without it' || top.sw), `${name}: ${kind === 'without it' ? 'a' : 'the switch and a'} way to get Faceplate in view before any scrolling`, top);
        for (const k of [.3, .8]) { await page.evaluate(k => scrollTo(0, k * document.documentElement.scrollHeight), k); await wait(500); const now = await page.evaluate(barNow); bad[`${k * 100}% down`] = now.bad; if (!now.get) bad[`${k * 100}% down`].push('no way to get Faceplate'); }
        if (small(size)) { await press(page, '.more', await touchy(page)); await wait(900); bad['menu open'] = (await page.evaluate(barNow)).bad; }
        ok(!Object.values(bad).flat().length, `${name}: nothing overlaps or is cut, and all of it is 44px or more`, bad);
        await page.context().close();
      }))));

      // 2. Without scripts every link is in plain sight.
      plan(theirs.map(size => async () => {
        const page = await open(size, 'still', { at: builds.with, javaScriptEnabled: false }), { bad, seen, sw, get } = await page.evaluate(barNow);
        ok(!bad.length && sw && get && ['Faceplate', 'site v1', 'See it', 'Safety', 'Boards', 'GitHub', 'Get Faceplate'].every(w => seen.includes(w)), `${size.join('x')}: without scripts every link in the bar is in plain sight`, { bad, seen });
        await page.context().close();
      }));

      // 3. Every link lands with its heading whole under the bar, and the bar says so.
      plan(theirs.flatMap(size => both.map(edition => async () => {
        const page = await open(size, edition, { at: builds.with, before: quiet }), touch = await touchy(page), wrong = [];
        for (const [hash, heading] of [...Object.entries(PLACES), ...Object.entries(PLACES).reverse()]) {
          if (small(size) && !(hash === '#get' && size[0] >= 560)) { await press(page, '.more', touch); await wait(450); await press(page, `.places a[href="${hash}"]`, touch); }
          else await press(page, `${small(size) ? '.bar > .get' : `.places a[href="${hash}"]`}`, touch);
          await wait(edition === 'live' ? 900 : 350);
          const said = await page.evaluate(landed, [hash, heading]); if (said) wrong.push(said);
        }
        ok(!wrong.length, `${size.join('x')} ${edition}: every link lands with its heading in full view under the bar, and the bar says where you are`, wrong);
        await page.context().close();
      })));

      // 4. "You are here", all the way down and all the way up. It must name the part that fills most of the screen.
      plan([[390, 844], [844, 390], [1024, 768], [1440, 900]].flatMap(size => both.map(edition => async () => {
        const page = await open(size, edition, { at: builds.with }), wrong = [], down = [], parts = new Set();
        const look = y => page.evaluate(async ([y, ids]) => {
          scrollTo(0, y); for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
          const live = document.documentElement.classList.contains('live'), share = e => { const r = e.getBoundingClientRect(); return (Math.min(innerHeight, r.bottom) - Math.max(0, r.top)) / innerHeight; };
          // In the live page the parts of a flight share one stage, and only one of them has its words on.
          const most = ids.map(id => document.getElementById(id)).find(p => share(live && p.closest('.stage') || p) > .61 && !(live && p.closest('.stage') && !/events: auto/.test(p.querySelector('.say').getAttribute('style'))));
          return { lit: [...new Set([...document.querySelectorAll('.bar a[aria-current="true"]')].map(a => a.hash))].join(), part: most?.id };
        }, [y, Object.keys(SAYS)]);
        const end = await page.evaluate(() => document.documentElement.scrollHeight - innerHeight), ys = [...Array.from({ length: Math.ceil(end / (size[1] * .13)) }, (_, i) => Math.round(i * size[1] * .13)), end];
        for (const y of ys) { const { lit, part } = await look(y); down.push(lit); if (part) { parts.add(part); if (lit !== SAYS[part]) wrong.push(`${y}: ${part} fills the screen, but the bar says ${lit || 'nothing'}`); } }
        for (const [i, y] of [...ys.entries()].reverse()) { const { lit } = await look(y); if (lit !== down[i]) wrong.push(`${y}, on the way up: ${lit}, and it was ${down[i]}`); }
        ok(!wrong.length && new Set(down).size === 5 && parts.size === 11, `${size.join('x')} ${edition}: "you are here" is right at ${ys.length} places, down and up`, { parts: parts.size, wrong: wrong.slice(0, 9) });
        await page.context().close();
      })));

      // 5. The menu, by finger and by keyboard, in both browsers.
      plan([['Chrome', chrome], ['WebKit', safari]].flatMap(([who, browser]) => both.flatMap(edition => [[390, 844], [844, 390]].map(size => async () => {
        const name = `${who} ${size.join('x')} ${edition}`, page = await open(size, edition, { at: builds.with, browser, before: quiet }), more = page.locator('.more');
        await page.evaluate(() => scrollTo(0, Math.round(.4 * document.documentElement.scrollHeight))); await wait(400);
        const y = (await menu(page)).y;
        await more.tap(); await wait(700);
        const opened = await menu(page), reach = await page.evaluate(() => { const hit = new Set(); for (let y = 5; y < innerHeight; y += 24) for (let x = 5; x < innerWidth; x += 24) if (document.elementFromPoint(x, y)?.closest('main, footer')) hit.add(`${x},${y}`); return hit.size; });
        await page.mouse.move(size[0] / 2, size[1] * .6); if (who === 'Chrome') await page.mouse.wheel(0, 700);
        if (who === 'Chrome') await (await page.context().newCDPSession(page)).send('Input.synthesizeScrollGesture', { x: size[0] / 2, y: Math.round(size[1] * .7), yDistance: -Math.round(size[1] * .5), speed: 2000, gestureSourceType: 'touch' });
        await wait(250); const still = (await menu(page)).y;
        await more.tap(); await wait(400); const shut = await menu(page);
        ok(isOpen(opened) && !reach && opened.y === y && still === y && isShut(shut) && shut.focus === 'button' && shut.y === y, `${name}: a finger opens and closes the menu, and the page behind it stands still`, { y, opened, reach, still, shut });
        await more.tap(); await wait(350); await page.evaluate(() => document.activeElement.blur()); await page.keyboard.press('Escape'); await wait(300);
        ok(isShut(await menu(page)), `${name}: Escape closes it wherever the focus is`);
        // Now the keyboard. Safari's own key for links is Alt and Tab.
        const tab = who === 'WebKit' ? 'Alt+Tab' : 'Tab', back = who === 'WebKit' ? 'Alt+Shift+Tab' : 'Shift+Tab', stops = [];
        await more.focus(); await page.keyboard.press('Enter'); await wait(600); const byKey = await menu(page);
        const where = () => page.evaluate(() => document.activeElement.closest('.bar') ? document.activeElement.textContent : 'out of the bar');
        const first = await where(); for (let i = 0; i < 12; i++) { await page.keyboard.press(tab); stops.push(await where()); }
        const around = stops.indexOf(first) + 1; await page.keyboard.press(back); const before = await where();
        await page.keyboard.press('Escape'); await wait(300); const escaped = await menu(page);
        ok(isOpen(byKey) && !stops.includes('out of the bar') && around >= 6 && stops[around] === stops[0] && before === stops[10] && isShut(escaped) && escaped.focus === 'button' && escaped.y === y, `${name}: by keyboard the focus goes in, stays in, goes round after ${around} stops, and Escape brings it back to the button`, { byKey, stops, before, escaped });
        await page.context().close();
      }))));

      // On a phone the bar turns over after the first screen. What has turned away must be gone, in both browsers: Safari draws a hairline of a word that stands edge-on.
      plan([['Chrome', chrome], ['WebKit', safari]].flatMap(([who, browser]) => both.flatMap(edition => [[320, 640], [390, 844]].map(size => async () => {
        const page = await open(size, edition, { at: builds.with, browser, before: quiet });
        await page.evaluate(() => scrollTo(0, Math.round(innerHeight * 1.2))); await wait(900);
        const [left, right, here] = await page.evaluate(() => [document.querySelector('.name img').getBoundingClientRect().right + 2, document.querySelector('.bar > .get').getBoundingClientRect().left - 2, !!document.querySelector('.here[aria-current]')]);
        const left_over = await decode(page, { x: left, y: 0, width: right - left, height: 50 }, 'let n = 0; for (let p = 0; p < d.length; p += 4) if (Math.max(d[p], d[p + 1], d[p + 2]) > 30) n++; return n;');
        ok(!here && right - left > 40 && !left_over, `${who} ${size.join('x')} ${edition}: the bar turns over, and nothing of its first side is left`, { left, right, here, left_over });
        await page.context().close();
      }))));

      // 6. What a screen reader is told.
      plan([['Chrome', chrome], ['WebKit', safari]].map(([who, browser]) => async () => {
        const page = await open([390, 844], 'still', { at: builds.with, browser }), told = () => page.locator('.bar').ariaSnapshot();
        const shut = await told(); await page.locator('.more').tap(); await wait(400); const opened = await told(), behind = who === 'Chrome' ? (await (await page.context().newCDPSession(page)).send('Accessibility.getFullAXTree')).nodes.filter(n => !n.ignored && n.role?.value === 'heading').length : 0;
        ok(/button "Menu"(?! \[expanded\])/.test(shut) && !/Safety/.test(shut) && /button "Close" \[expanded\]/.test(opened) && ['See it', 'Safety', 'Boards', 'GitHub, in a new tab', 'Get Faceplate'].every(n => opened.includes(`link "${n}"`)) && !behind, `${who}: a screen reader hears whether the menu is open, finds its links only then, and nothing of the page behind it`, { shut, opened, behind });
        await page.locator('.places a[href="#boards"]').tap(); await wait(500);
        const now = await told(); await page.locator('.more').tap(); await wait(300);
        ok(/link "Boards"/.test(await told()) && await page.locator('.places a[href="#boards"]').getAttribute('aria-current') === 'true' && !/expanded/.test(now), `${who}: and it hears which place it is in`);
        await page.context().close();
      }));

      // 7. It never gets stuck: a turned phone, a wider window, the Back button.
      plan([['Chrome', keeps], ['WebKit', safari]].flatMap(([who, browser]) => both.map(edition => async () => {
        const page = await open([390, 844], edition, { at: builds.with, browser, before: quiet }), name = `${who} ${edition}`;
        for (const size of [[844, 390], [390, 844], [1440, 900], [390, 844]]) {
          if (await page.locator('.more').isVisible()) { await page.locator('.more').tap(); await wait(350); }
          await page.setViewportSize({ width: size[0], height: size[1] }); await wait(700);
          const now = await menu(page), { bad } = await page.evaluate(barNow);
          ok(isShut(now) && !bad.length, `${name}: turned or widened to ${size.join('x')} with the menu open, it is closed and everything fits`, { now, bad });
        }
        await page.locator('.more').tap(); await wait(350); await page.locator('.places a[href="#boards"]').tap(); await wait(700);
        const there = await page.evaluate(() => location.hash); await page.goBack(); await wait(500); const back = await menu(page);
        ok(there === '#boards' && !await page.evaluate(() => location.hash) && isShut(back), `${name}: Back after a link in the menu goes back, with the menu closed`, back);
        await page.setViewportSize({ width: 320, height: 640 }); await wait(700);
        await page.locator('.more').tap(); await wait(350); await page.locator('.places a[href="#boards"]').tap(); await wait(700);
        await page.locator('.more').tap(); await wait(350); const over = await menu(page); await page.goBack(); await wait(500); const top = await menu(page);
        ok(isOpen(over) && over.y > 1000 && isShut(top) && top.focus === 'button' && top.y === 0, `${name}: Back with the menu open again, at 320x640, closes it and goes to the top`, { over, top });
        await page.setViewportSize({ width: 390, height: 844 }); await wait(700);
        await page.locator('.more').tap(); await wait(350); await Promise.all([page.waitForURL(`${new URL(builds.other).origin}/**`), page.locator('.sw a').tap()]);
        await page.goBack({ waitUntil: 'commit' }); await wait(900); const home = await menu(page);
        await page.locator('.more').tap(); await wait(350); const again = await menu(page);
        ok(isShut(home) && isOpen(again), `${name}: back from the other site the menu is closed, and it still works`, { home, again });
        await page.context().close();
      })));

      // 8. axe, with the menu open.
      plan([[390, 844], [320, 568], [844, 390]].flatMap(size => both.map(edition => async () => {
        const page = await open(size, edition, { at: builds.with, before: quiet }); await page.locator('.more').tap(); await wait(1500);
        const { violations } = await new AxeBuilder({ page }).analyze();
        ok(!violations.length, `${size.join('x')} ${edition}: no axe violations with the menu open`, violations.map(v => `${v.id}: ${v.nodes.map(n => n.target).join(' | ')}`));
        await page.context().close();
      })));

      // 9. The bar's contrast, from real pixels: on every colour, over the moving pictures, and where one colour slides under it into the next.
      plan([[390, 844], [1440, 900]].flatMap(size => both.map(edition => async () => {
        const page = await open(size, edition, { at: builds.with, before: quiet }), low = [], spots = await page.evaluate(() => {
          const y = q => document.querySelector(q).getBoundingClientRect().top + scrollY, end = document.documentElement.scrollHeight - innerHeight, act = document.querySelector('.live .flight'), out = { 'the first screen': 0, 'black': y('#jobs'), 'white': y('#boards'), 'cyan': y('#get'), 'black at the end': y('#star') };
          for (let k = 1; k < 12; k++) out[`the pictures, ${k} of 11`] = act ? y('#flight') + k / 12 * (act.offsetHeight - innerHeight) : k / 12 * y('#jobs');
          for (let k = 1; k < 8; k++) out[`the turning board, ${k} of 7`] = act ? y('#flight2') + k / 8 * (document.querySelector('#flight2').offsetHeight - innerHeight) : y('#p-see') + k / 8 * (y('#boards') - y('#p-see'));
          for (const id of ['jobs', 'boards', 'get', 'star']) for (const d of [12, 34, 60]) out[`${id} slides under it, ${d}px`] = y(`#${id}`) - d;
          return Object.fromEntries(Object.entries(out).map(([k, v]) => [k, Math.min(end, Math.round(v))]));
        });
        let least = 99, words = 0;
        for (const [spot, y] of Object.entries(spots)) {
          await page.evaluate(y => scrollTo(0, y), y); await wait(edition === 'live' ? 650 : 420);
          const list = await page.evaluate(() => { const box = r => ({ x: r.x, y: r.y, w: r.width, h: r.height }), range = document.createRange(); return [...document.querySelectorAll('.bar span, .bar i')].filter(e => e.checkVisibility({ visibilityProperty: true }) && e.getBoundingClientRect().bottom > 0 && e.getBoundingClientRect().height > 3).map(e => { if (e.matches('i')) return { what: `the eyes of ${e.parentElement.textContent}`, need: 3, ...box(e.getBoundingClientRect()) }; range.selectNodeContents(e); return { what: e.textContent, need: 4.5, ...box(range.getBoundingClientRect()) }; }); });
          const bottom = await page.evaluate(() => document.querySelector('.bar').getBoundingClientRect().bottom);
          const seen = await decode(page, { x: 0, y: 0, width: size[0], height: Math.ceil(bottom) + 20 }, CONTRAST, { list, bottom, width: size[0] });
          for (const s of seen) { words++; least = Math.min(least, s.ratio); if (s.ratio < s.need) low.push(`${spot}: ${s.what} ${s.ratio.toFixed(2)}`); }
        }
        numbers[`${size.join('x')} ${edition}`] = { lowestContrast: +least.toFixed(2), measured: words };
        ok(!low.length && words > 200, `${size.join('x')} ${edition}: from ${words} measures of real pixels, at ${Object.keys(spots).length} places, the lowest contrast is ${least.toFixed(2)}`, low.slice(0, 9));
        await page.context().close();
      })));

      // 10. Every state looks different, in black and white too, with motion and without. And no edge of a head ever runs through a word.
      plan(both.flatMap(edition => [[[1440, 900], '.places a[href="#safety"]', '#safety'], [[1440, 900], '.places .get', '#get'], [[1920, 1080], '.places .get', '#get'], [[1440, 900], '.sw-1'], [[1440, 900], '.name'], [[390, 844], '.more', 'open'], [[390, 844], '.here'], [[390, 844], '.bar > .get', '#get'], [[320, 568], '.bar > .get', '#get'], [[844, 390], '.bar > .get', '#get'], [[844, 390], '.places a[href="#safety"]', '#safety'], [[320, 568], '.places a[href="#safety"]', '#safety'], [[390, 844], '.places .get', '#get'], [[390, 844], '.first']].map(([size, q, here]) => async () => {
        const page = await open(size, edition, { at: builds.with, before: quiet, isMobile: false, hasTouch: false }), link = page.locator(q), inMenu = small(size) && q.startsWith('.places'), shots = {}, faint = [], away = [size[0] / 2, q === '.first' ? 200 : size[1] - 4];
        if (inMenu) { await page.locator('.more').click(); await wait(900); }
        if (['.here', '.bar > .get'].includes(q)) { await page.evaluate(() => document.querySelector('#boards').scrollIntoView()); await wait(900); }
        const clip = await link.evaluate(e => { const r = e.getBoundingClientRect(); return { x: r.x - 4, y: Math.max(0, r.y - 4), width: r.width + 8, height: r.height + 24 }; });
        // The word, as thin bands: four through its middle, one through a tail if it has one, one just above it and one just under it. Its ink shows in the first ones, and it all stands on one colour.
        const bands = () => link.locator('span').evaluate((e, c) => { const n = document.createRange(); n.selectNodeContents(e); const r = n.getBoundingClientRect(); return [.35, .43, .51, .59, ...(/[gpy]/.test(e.textContent) ? [.84] : []), .08, .98].map(k => ({ x: r.x - c.x, y: r.y - c.y + r.height * k, w: r.width, h: r.height * (k > .9 || k < .1 ? .04 : .08) })); }, clip);
        // Only light and dark count here, not colour: 1 for a light dot, 0 for a dark one. Cyan and white are both light, and orange is not in the bar.
        const shoot = async state => { await wait(500); shots[state] = await decode(page, clip, 'const out = []; for (let i = 0; i < d.length; i += 4) out.push(.2126 * d[i] + .7152 * d[i + 1] + .0722 * d[i + 2] > 128 ? 1 : 0); return out;'); const list = await bands(), seen = (await decode(page, clip, CONTRAST, { list, bottom: 9, width: clip.width })).slice(0, list.length), field = seen.at(-1).field; if (seen.slice(0, -2).some((s, i) => s.ratio < 4.5 || s.share < (i < 4 ? .07 : .008)) || seen.at(-2).field !== field || seen.some(s => s.field !== field && s.ink !== field)) faint.push(`${state}: ${seen.map(s => `${s.ratio.toFixed(1)} on ${Math.round(s.share * 100)}%, ${s.field.toString(16)}`).join('; ')}`); };
        await page.mouse.move(...away); await shoot('at rest');
        await link.hover(); await shoot('pointed at'); await page.mouse.down(); await shoot('pressed'); await page.mouse.move(...away); await page.mouse.up();
        await page.keyboard.press('Shift'); await link.focus(); await shoot('reached by keyboard'); await page.evaluate(() => document.activeElement.blur());
        if (here === 'open') { await link.click(); await page.mouse.move(...away); await page.evaluate(() => document.activeElement.blur()); await wait(400); await shoot('you are here'); }
        else if (here) { if (inMenu) { await page.keyboard.press('Escape'); await page.locator('.more').click(); await page.locator(q).click(); await wait(500); await page.locator('.more').click(); await page.mouse.move(...away); await page.evaluate(() => document.activeElement.blur()); await wait(700); } else { await page.evaluate(h => document.querySelector(h).scrollIntoView(), here); await wait(700); } await shoot('you are here'); }
        if (here) { await link.hover(); await page.mouse.down(); await shoot('you are here, and pressed'); await page.mouse.move(...away); await page.mouse.up(); }
        const names = Object.keys(shots), alike = names.flatMap((a, i) => names.slice(i + 1).map(b => [a, b, shots[a].filter((v, k) => v !== shots[b][k]).length / shots[a].length])).filter(([a, b, d]) => d < .012 && !(a === 'pressed' && /pressed/.test(b)));
        ok(names.length === (here ? 6 : 4) && !alike.length && !faint.length, `${edition}, ${q} at ${size.join('x')}: its ${names.length} states differ in shape, not only in colour, and its word can be read in each`, { alike, faint });
        await page.context().close();
      })));
      // 11. A ring goes round a thing, and never through a word: not its own, and not a neighbour's. The whole page, and the bar in each of its states.
      plan([['Chrome', chrome], ['WebKit', safari]].flatMap(([who, browser]) => [[320, 568], [390, 844], [844, 390], [1024, 768], [1440, 900]].map(size => async () => {
        const page = await open(size, 'still', { at: builds.with, browser, before: quiet }), cut = [], rings = new Set();
        const look = async (state, q) => { await wait(700); await page.keyboard.press('Shift'); const seen = await page.evaluate(RINGS, q); for (const r of seen.rings) rings.add(r); cut.push(...seen.cut.map(c => `${state}: ${c}`)); };
        await look('at the top', 'a, button');
        await page.evaluate(() => { document.activeElement.blur(); document.querySelector('#boards').scrollIntoView(); }); await look('at the boards', '.bar a, .bar button');
        if (await page.locator('.more').isVisible()) { await page.locator('.more').focus(); await page.keyboard.press('Enter'); await look('menu open', '.bar a, .bar button'); }
        ok(rings.size > 45 && !cut.length, `${who} ${size.join('x')}: ${rings.size} things can be reached by keyboard, and no ring runs through a word`, cut);
        await page.context().close();
      })));

      await pool(jobs, 8);
    } finally { builds.stop(); await safari.close(); await keeps.close(); }
    return { contrast: numbers };
  };
}

// Runs inside the page: is anything in the bar cut, covered, too small, or too close to its neighbour? And are the switch and a way in on the screen?
function barNow() {
  const W = innerWidth, H = innerHeight, bad = [], range = document.createRange(), root = document.documentElement;
  const ink = (t, size) => { const mid = t.top + t.height / 2; return { left: t.left, right: t.right, width: t.width, top: mid - size * .4, bottom: mid + size * .4, height: size * .8 }; }; // a line of text is higher than its letters
  const face = r => new DOMRect(r.x + r.width * .1, r.y + r.height * .1, r.width * .8, r.height * .8); // the picture of the logo has an empty edge
  const shown = [...document.querySelectorAll('.bar a, .bar button, .sw-2, .first')].filter(e => e.checkVisibility({ visibilityProperty: true })).map(e => {
    const words = e.querySelector('span'), away = words.getBoundingClientRect().height < 3; range.selectNodeContents(words); return { e, name: e.textContent, r: e.getBoundingClientRect(), t: away || +getComputedStyle(words).opacity < .1 ? face(e.querySelector('img').getBoundingClientRect()) : ink(range.getBoundingClientRect(), parseFloat(getComputedStyle(words).fontSize)) }; // on a phone the name turns away, and its face stays
  }).filter(({ r }) => r.bottom > 0 && r.top < H);
  for (const { e, name, r, t } of shown) {
    if (e.matches('.first') && r.bottom > H) { bad.push(`${name}: below the first screen`); continue; }
    if (e.matches('.first') && r.top < document.querySelector('.bar').getBoundingClientRect().bottom) continue; // it slides away under the bar
    if (r.width < 44 || r.height < 44) bad.push(`${name}: ${r.width.toFixed(1)} x ${r.height.toFixed(1)}`);
    if (r.left < 0 || r.right > W || r.top < -1 || r.bottom > H + 1) bad.push(`${name}: off the screen`);
    if (t.left < Math.max(r.left, 4) - .5 || t.right > Math.min(r.right, W - 4) + .5 || t.top < r.top - 1 || t.bottom > r.bottom + 1) bad.push(`${name}: its words are cut, ${Math.round(t.left)}-${Math.round(t.right)} in ${Math.round(r.left)}-${Math.round(r.right)}`);
    for (const k of [.05, .5, .95]) { const on = document.elementFromPoint(t.left + t.width * k, t.top + t.height / 2); if (on && !e.contains(on) && !on.contains(e)) bad.push(`${name}: covered by ${on.className || on.tagName}`); }
  }
  // Two neighbours never overlap, and their words stay 8px apart, so nobody reads them as one.
  shown.forEach((a, i) => shown.slice(i + 1).forEach(b => {
    const apart = (p, q) => Math.max(p.left - q.right, q.left - p.right, p.top - q.bottom, q.top - p.bottom);
    if (apart(a.r, b.r) < -.5) bad.push(`${a.name} and ${b.name} overlap`); else if (apart(a.t, b.t) < 8) bad.push(`${a.name} and ${b.name}: their words are ${apart(a.t, b.t).toFixed(1)}px apart`);
  }));
  const inView = q => shown.some(({ e, r }) => e.matches(q) && r.top >= 0 && r.bottom <= H && e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)));
  // Nothing crowds the headline.
  if (!scrollY && !root.classList.contains('open')) {
    const h1 = document.querySelector('h1').getBoundingClientRect(), first = document.querySelector('.first').getBoundingClientRect(), low = document.querySelector('.bar').getBoundingClientRect().bottom;
    if (h1.top < low + 4) bad.push(`the headline is ${(h1.top - low).toFixed(1)}px below the bar`);
    if (first.width && first.top < document.querySelector('#p-hero .say p').getBoundingClientRect().bottom + 8) bad.push('the first button touches the words above it');
  }
  return { bad, seen: shown.map(s => s.name), sw: inView('.sw-1') && inView('.sw-2'), get: inView('.get') };
}

// Runs inside the page after a press on a link: null, or what is wrong.
function landed([hash, heading]) {
  const h = document.querySelector(heading), r = h.getBoundingClientRect(), bar = document.querySelector('.bar'), low = bar.getBoundingClientRect().bottom + 4, says = [...document.querySelectorAll('.bar a[aria-current="true"]')], hang = parseFloat(getComputedStyle(bar).getPropertyValue('--hang')) + 4;
  const under = says.filter(a => a.checkVisibility({ visibilityProperty: true })).map(a => a.getBoundingClientRect()).some(a => a.bottom > 0 && a.left < r.right && a.right > r.left && a.bottom + hang > r.top + r.height * .02);
  const faults = [
    (r.top < low - .5 || r.bottom > innerHeight) && `its heading is at ${Math.round(r.top)} to ${Math.round(r.bottom)}, the bar ends at ${low}, the screen at ${innerHeight}`, under && 'the face that hangs from the bar touches the heading',
    !h.checkVisibility() || [...h.querySelectorAll('.ln')].concat(h).some(e => +getComputedStyle(e.closest('.say') ?? e).opacity < .95) && 'its heading is not to be seen',
    (!says.length || says.some(a => a.hash !== hash)) && `the bar says ${says.map(a => a.hash) || 'nothing'}`, document.activeElement !== h && 'the focus is not on its heading', document.documentElement.classList.contains('open') && 'the menu is still open',
  ].filter(Boolean);
  return faults.length ? `${hash}: ${faults.join(', ')}` : null;
}

// Works on the pixels of a picture of the bar: the two colours that fill most of a word's box are its ink and its field. And the bar's own edge must show on the page beneath it.
const CONTRAST = `
  const k = w / arg.width, lin = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4, lum = c => .2126 * lin(c >> 16) + .7152 * lin(c >> 8 & 255) + .0722 * lin(c & 255), ratio = (a, b) => (Math.max(a, b) + .05) / (Math.min(a, b) + .05);
  const at = (x, y) => { const p = (Math.min(h - 1, Math.max(0, y | 0)) * w + Math.min(w - 1, Math.max(0, x | 0))) * 4; return d[p] << 16 | d[p + 1] << 8 | d[p + 2]; };
  const out = arg.list.map(l => { const n = new Map(); for (let y = l.y * k; y < (l.y + l.h) * k; y++) for (let x = l.x * k; x < (l.x + l.w) * k; x++) { const c = at(x, y); n.set(c, (n.get(c) ?? 0) + 1); } const top = [...n].sort((a, b) => b[1] - a[1]).map(e => e[0]), field = top[0], ink = top.find(c => Math.abs((c >> 16) - (field >> 16)) + Math.abs((c >> 8 & 255) - (field >> 8 & 255)) + Math.abs((c & 255) - (field & 255)) > 150) ?? field; return { what: l.what, need: l.need, field, ink, ratio: ratio(lum(field), lum(ink)), share: n.get(ink) / [...n.values()].reduce((a, b) => a + b, 0) }; });
  for (const x of [.2, .4, .5, .6, .8]) { const column = []; for (let y = (arg.bottom - 4) * k; y < (arg.bottom + 14) * k; y++) column.push(lum(at(x * w, y))); out.push({ what: 'the edge of the bar', need: 3, ratio: ratio(Math.min(...column), Math.max(...column)) }); }
  return out;`;
