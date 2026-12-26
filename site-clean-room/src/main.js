import { start } from './world/stage.js';
import { boards } from './boards.js';
import { faces } from './faces.js';
import { star } from './star.js';
import { bar } from './bar.js';

const calm = matchMedia('(prefers-reduced-motion: reduce)');

// The copy button. It needs JavaScript, so JavaScript adds it. The line is plain text either way.
const take = document.getElementById('get'), code = take.querySelector('code'), after = take.querySelector('.after');
const copy = document.createElement('button');
copy.className = 'copy';
copy.type = 'button';
copy.textContent = 'Copy';
code.querySelectorAll('span').forEach((word, i) => word.style.setProperty('--i', i));
let timer;
copy.addEventListener('click', async () => {
  let ok = true;
  try { await navigator.clipboard.writeText(code.textContent); }
  catch {
    getSelection().selectAllChildren(code);
    ok = document.execCommand('copy');
  }
  copy.textContent = ok ? 'Copied' : 'Not copied';
  copy.dataset.done = ok ? 'yes' : 'no';
  after.textContent = ok ? 'Now paste it into Claude Code or Codex.' : 'The line is selected, so you can copy it yourself.';
  if (ok && !calm.matches) { take.classList.remove('fed'); void take.offsetWidth; take.classList.add('fed'); }
  clearTimeout(timer);
  timer = setTimeout(() => { copy.textContent = 'Copy'; copy.removeAttribute('data-done'); }, 2600);
});
code.after(copy);

// The switch slides at once, while the browser is already on its way to the other page. Back brings this page as it was left, so it slides back.
const sw = document.querySelector('.sw');
if (sw) {
  sw.querySelector('a').addEventListener('click', e => { if (!(e.metaKey || e.ctrlKey || e.shiftKey || e.altKey)) sw.classList.add('go'); });
  addEventListener('pageshow', () => sw.classList.remove('go'));
}

// On a phone, one tap sends this page to the reader's own computer.
const send = document.querySelector('.send');
if (navigator.share) send.addEventListener('click', e => {
  e.preventDefault();
  navigator.share({ title: document.title, url: new URL(send.href).searchParams.get('body') }).catch(() => {});
});

if (!calm.matches) faces();
star(document.querySelector('.wish'), calm);
bar();
boards(document.getElementById('boards'), calm);

// One job on the pictured board stops and asks. It turns orange and jumps to the top, and the counts above change.
// It waits until its line, the fourth of six, is in view. A low screen has no room for that and for the top of the list too, so there it goes when the counts reach the bar.
// Both watched areas reach far past the screen, so scrolling straight past the picture counts too.
const app = document.querySelector('.app');
if (!calm.matches) {
  app.classList.add('plays');
  const four = 4 / 6 - .005, below = matchMedia('(min-width: 1000px)').matches ? 110 : 28, now = {}; // four of the six rows, this many px above the foot of the screen
  const watch = (part, at, rootMargin, test) => new IntersectionObserver(seen => {
    now[part] = test(seen.pop().intersectionRatio);
    app.classList.toggle('asked', now.rows || now.tally);
  }, { threshold: at, rootMargin }).observe(app.querySelector('.' + part));
  watch('rows', four, `99999px 0px -${below}px 0px`, seen => seen >= four);
  watch('tally', .98, `-${document.querySelector('.bar').offsetHeight + 6}px 0px 99999px 0px`, seen => seen < .98);
}

// The live edition, when the first script on the page found that this browser can show it.
const live = document.documentElement.classList;
if (window.__world && live.contains('live')) {
  try { start(window.__world); } catch { live.remove('live'); } // the still edition is under it, complete
  calm.addEventListener('change', () => location.reload());
}
