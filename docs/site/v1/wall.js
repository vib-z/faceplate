// The wall of kinds: find one, and look at one closely with the TOML that draws it.
export function startWall() {
  const input = document.querySelector('#find');
  const wall = document.querySelector('.wall');
  const says = document.querySelector('.find output');
  const groups = [...document.querySelectorAll('.group')];
  const cards = [...document.querySelectorAll('article')].map((el) => ({ el, words: `${el.id} ${el.querySelector('p').textContent} ${el.closest('.group').querySelector('h3').textContent}`.toLowerCase() }));
  const search = () => {
    const wish = input.value.trim().toLowerCase().split(/\s+/);
    let n = 0;
    for (const { el, words } of cards) { el.hidden = !wish.every((w) => words.includes(w)); n += !el.hidden; }
    for (const g of groups) {
      const left = g.querySelectorAll('article:not([hidden])').length;
      g.hidden = !left;
      g.querySelector('small').textContent = left;
    }
    says.textContent = `${n} ${n === 1 ? 'kind' : 'kinds'}`;
    // The list has a new length. From wherever somebody types, its start comes to its place below the pill.
    if (document.activeElement === input) wall.scrollIntoView();
  };
  input.addEventListener('input', search);
  // Somebody may have typed before this file arrived.
  if (input.value) search();
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { input.value = ''; input.dispatchEvent(new Event('input')); }
  });

  const big = document.querySelector('.big');
  const [code, copy] = ['code', '[data-copy]'].map((s) => big.querySelector(s));
  let toml;
  wall.addEventListener('click', async (e) => {
    const kind = e.target.closest('[data-toml]')?.dataset.toml;
    if (!kind) return;
    const card = document.getElementById(kind);
    big.querySelector('h2').textContent = kind;
    big.querySelector('p').textContent = card.querySelector('p').textContent;
    big.querySelector('.t').innerHTML = card.querySelector('.t').innerHTML;
    code.textContent = '';
    Object.assign(copy, { disabled: true, textContent: 'Copy' });
    // It opens at once and the text follows, so no dialog comes up over what the visitor does next.
    big.showModal();
    toml ??= fetch('toml.json').then((r) => r.json()).catch(() => { toml = null; });
    const text = (await toml)?.[kind];
    if (big.querySelector('h2').textContent !== kind) return;
    code.textContent = text ?? 'This did not load. Close it and try again.';
    copy.disabled = !text;
  });
  big.addEventListener('click', (e) => { if (e.target === big) big.close(); });
  // A held Enter would open it, close it from its Close button, and open it again.
  for (const el of [wall, big]) el.addEventListener('keydown', (e) => { if (e.repeat && e.key === 'Enter') e.preventDefault(); });
}
