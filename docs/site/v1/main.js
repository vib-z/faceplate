import { startCells } from './cells.js';
import { startDial } from './dial.js';
import { startDivider } from './divider.js';
import { startGround } from './ground.js';
import { arrived } from './pages.js';
import { UNIT, behind, inks, looks, picture, words } from './picture.js';
import { startNav } from './nav.js';
import { startPill } from './pill.js';
import { flowWhenLarge, keepPlace, onStage } from './scenes.js';
import { startStar } from './star.js';
import { startSwitch } from './switch.js';
import { answer, askAgain, asks, catchUp, left, onSessions } from './sessions.js';
import { startWall } from './wall.js';

const find = (s) => document.querySelector(s);
const all = (s) => document.querySelectorAll(s);

let ground;
const feed = startCells(() => ground?.touch());
// The last page's ground is still on the screen. A slow start here would dim it.
if (arrived) find('.ground canvas').style.transition = 'none';
ground = startGround(find('.ground'), { picture, unit: UNIT, feed, soon: arrived });
startDial({ looks, behind, inks, words, onChange: (look) => ground.show(look) });

startSwitch(all('[data-v2]'));
startStar(find('.star'), feed.like);

const wanted = () => left()[0] ?? 'clear';
const pill = startPill(find('.pill'), { first: wanted });
// Without its button a menu would be a place that nobody can open.
if (!window.lost) startNav(find('.pill'), find('.asks'), pill.unfit);
// The card opens by itself only while nothing lies where it opens. Where there is no room the visitor opens it.
let room = false;
// If a file of the page did not come, its button is not there, and nobody could close it again.
const ask = () => pill.page(room && !window.lost ? wanted() : null);
if (find('.two')) onStage(find('.two'), find('.two .stay'), find('.drawer'), (now) => { room = now; ask(); });

// Words for how many are left. Without scripts the page says two, which is what the demo shows.
onSessions(() => {
  const n = left().length;
  Object.assign(document.documentElement.dataset, { left: n, asks: left().join(' ') });
  find('[data-count]').textContent = ['0 need you', '1 wants you', '2 want you'][n];
  find('[data-working]').textContent = 7 - n;
  for (const el of all('[data-when]')) el.hidden = !el.dataset.when.includes(n);
  for (const el of all('[data-ask]')) el.toggleAttribute('data-done', !asks(el.dataset.ask));
  ask();
});
addEventListener('pageshow', (e) => { if (e.persisted) catchUp(); });
// The whole block with the words for the agent can be pressed. Who selects a part of it wants that part.
const pressedBlock = (el) => (String(getSelection()) ? null : el.closest('[data-copies]')?.querySelector('button'));
// A page at a plain http address has no clipboard. The old way still works there: mark the text and ask for a copy of it.
function copyMarked(code, text) {
  getSelection().selectAllChildren(code);
  const plain = (e) => { e.preventDefault(); e.clipboardData.setData('text/plain', text); };
  document.addEventListener('copy', plain, { once: true });
  const done = document.execCommand('copy');
  document.removeEventListener('copy', plain);
  if (done) getSelection().removeAllRanges();
  return done;
}
const SAYS = { billing: 'billing-api is working again.', web: 'web-app is working again.' };
document.addEventListener('click', async (e) => {
  const button = e.target.closest('button') ?? pressedBlock(e.target);
  if (button?.dataset.answer) {
    answer(button.dataset.answer);
    pill.turn(wanted(), `${SAYS[button.dataset.answer]} ${left().length ? 'One session still wants you.' : 'Nothing needs you.'}`);
  } else if (button?.dataset.again !== undefined) {
    // The pill first: while its button is still there, it can take the focus along.
    pill.turn('billing', 'Two sessions want you again.');
    askAgain();
    // On the page this button has gone now. Keep the keyboard next to it. The pill looks after its own.
    if (!button.closest('.pill')) button.closest('.stay').querySelector('button:not([hidden])').focus({ preventScroll: true });
  } else if (button?.dataset.copy !== undefined) {
    const code = button.closest('.run').querySelector('code');
    button.dataset.label ??= button.textContent;
    // An open dialog silences the header, so it has a status of its own.
    const says = (button.closest('dialog') ?? document).querySelector('[role=status]');
    const text = code.textContent.trim();
    if (await navigator.clipboard?.writeText(text).then(() => true, () => false) || copyMarked(code, text)) {
      button.textContent = button.dataset.next ?? 'Copied';
      says.textContent = button.dataset.next ?? 'Copied to the clipboard.';
    } else {
      button.textContent = button.dataset.next ? 'Selected. Copy it, then paste it to your agent.' : 'Selected';
      says.textContent = 'Selected. Press Command C or Control C to copy it.';
    }
    clearTimeout(button.back);
    // Who has to switch to another window needs time to read what comes next.
    button.back = setTimeout(() => { button.textContent = button.dataset.label; says.textContent = ''; }, button.dataset.next ? 9000 : 1800);
  }
});

// A link at the end of the rail can take the focus before the rail has come that far.
find('.kinds')?.addEventListener('focusin', ({ target, currentTarget: act }) => {
  if (act.offsetHeight < innerHeight * 2) return;
  // Two presses of Tab can come before one frame. Then the rail still stands where the first one found it.
  for (const engine of window.ScrollCraft?.instances ?? []) engine.read();
  const { left: from, right: to } = target.getBoundingClientRect();
  if (from < 0 || to > innerWidth) scrollTo({ top: act.offsetTop + act.offsetHeight - innerHeight - 2, behavior: 'instant' });
});

// What one can press listens before anything else is loaded. If a file of the page did not come, it shows what it shows without scripts.
if (!window.lost) {
  if (find('.split')) startDivider(find('.split'));
  if (find('.wall')) startWall();
}

// The rest is not needed for the first screen.
const later = async () => {
  // Not so when a file of the page did not come. Then the page shows what it shows without scripts.
  const whole = document.documentElement.classList.contains('js');
  const engine = whole ? window.ScrollCraft.mount(document.body) : null;
  flowWhenLarge(all('.sort, .watch'), () => { engine?.layout(); engine?.read(); });
  // After the scenes have settled for the new window.
  keepPlace(all('main > section:not(.wall), .group, .foot'));
  if (!whole) return;
  (await import('./crisp.js')).keepCrisp(all('.board, .logs, .split, .rail .t, .wall article'), find('.rail'));
};
if (window.requestIdleCallback) requestIdleCallback(later, { timeout: 1200 }); else setTimeout(later, 300);

// The head of the page asks for this. An error above, or a file that did not come, and it is not set.
window.runs = true;
if (!window.lost) window.early?.click();
