import { start } from './world/stage.js';

// Copy buttons. They need JavaScript, so JavaScript adds them; the commands are plain text either way.
const heard = document.querySelector('.heard');
const calm = matchMedia('(prefers-reduced-motion: reduce)');
// The face at the end winks with the eye you copied from.
const wink = cmd => calm.matches || cmd.classList.contains('eye') && cmd.animate(
  [{ transform: 'none' }, { transform: 'scaleY(.05)', offset: .35 }, { transform: 'scaleY(.05)', offset: .5 }, { transform: 'none' }], { duration: 420, easing: 'ease-in-out' });
for (const cmd of document.querySelectorAll('.cmd')) {
  const code = cmd.querySelector('code');
  const what = cmd.querySelector('h3').textContent;
  const b = document.createElement('button');
  b.className = 'copy';
  b.type = 'button';
  b.innerHTML = 'Copy<span class="heard"></span>';
  b.lastChild.textContent = `: ${what}`;
  let timer;
  b.addEventListener('click', async () => {
    let ok = true;
    try { await navigator.clipboard.writeText(code.textContent); }
    catch {
      getSelection().selectAllChildren(code);
      ok = document.execCommand('copy');
    }
    b.firstChild.data = ok ? 'Copied' : 'Press and hold the line';
    b.toggleAttribute('data-done', ok);
    if (ok) wink(cmd);
    const said = heard.textContent = ok ? `Copied: ${what}` : 'Could not copy. The line is selected.';
    clearTimeout(timer);
    timer = setTimeout(() => { b.firstChild.data = 'Copy'; b.removeAttribute('data-done'); if (heard.textContent === said) heard.textContent = ''; }, 2600);
  });
  (cmd.querySelector('.lip') || cmd).append(b);
}

// On a phone, one tap sends this page to the reader's own computer.
const send = document.querySelector('.send');
send.href = send.href.replace(/&body=.*/, `&body=${encodeURIComponent(location.href.split('#')[0])}`);
if (navigator.share) send.addEventListener('click', e => {
  e.preventDefault();
  navigator.share({ title: document.title, url: location.href.split('#')[0] }).catch(() => {});
});

// One job on the pictured screen stops and asks once its line is in view. It jumps to the top, and the counts above change.
// The watched area reaches far above the screen, so scrolling straight past the picture counts too.
const app = document.querySelector('.app');
if (!calm.matches) {
  app.classList.add('plays');
  const four = 4 / 6 - .005, below = matchMedia('(min-width: 1000px)').matches ? 130 : 28; // four of the six rows, this many px above the foot of the screen
  new IntersectionObserver(seen => app.classList.toggle('asked', seen.pop().intersectionRatio >= four), { threshold: four, rootMargin: `99999px 0px -${below}px 0px` }).observe(app.querySelector('.rows'));
}

// The live edition, when the first script on the page found that this browser can show it.
const live = document.documentElement.classList;
if (window.__world && live.contains('live')) {
  try { start(window.__world); } catch { live.remove('live'); } // the still edition is under it, complete
  calm.addEventListener('change', () => location.reload());
}
