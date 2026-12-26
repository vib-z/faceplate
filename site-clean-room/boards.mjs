// Turns src/boards.json, drawn by the real app, into rows of text for the page: a picture side and the side your AI reads.
import { readFile } from 'node:fs/promises';

const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
// Red and yellow parts that say something is wrong are orange here. Every other colour is a step between white, cyan and grey.
const wrong = /✕|CRITICAL|WARNING|\bdown\b|degraded|▲ medium|^▲ ?$|ERROR/;
const part = ([text, colour, marks = '']) => {
  const c = [1, 3].includes(colour) && wrong.test(text) ? 'o' : colour ? `c${colour}` : marks.includes('d') ? 'd' : '';
  const names = [c, marks.includes('b') && 'b', marks.includes('r') && 'r'].filter(Boolean).join(' ');
  return names ? `<i class="${names}">${esc(text)}</i>` : esc(text);
};

// Breaks a text into rows of `width`, between words. A row of blocks with no space in it is cut.
export function wrap(text, width) {
  const rows = [''];
  for (let word of text.split(' ')) {
    while (word.length > width) { if (rows.at(-1)) rows.push(''); rows[rows.length - 1] = word.slice(0, width); word = word.slice(width); rows.push(''); }
    const last = rows.length - 1;
    if (!rows[last]) rows[last] = word;
    else if (rows[last].length + 1 + word.length <= width) rows[last] += ' ' + word;
    else rows.push(word);
  }
  return rows.filter((row, i) => row || !i);
}

// What an AI gets for each panel: its title, its kind and what it says. In plain text, with one letter of margin at the left.
const plain = cols => ({ title, kind, summary }) => {
  if (cols < 60) {
    const heads = wrap(title, cols - kind.length - 4);
    return heads.map((t, i) => ` <b>${esc(t)}</b>` + (i ? '' : ' '.repeat(cols - 2 - t.length - kind.length) + esc(kind))).concat(wrap(summary, cols - 2).map(row => ' ' + esc(row)));
  }
  const says = wrap(summary, cols - 47), heads = wrap(title, 28);
  return Array.from({ length: Math.max(says.length, heads.length) }, (_, i) => `  <b>${esc((heads[i] ?? '').padEnd(30))}</b>${esc((i ? '' : kind).padEnd(14))}${esc(says[i] ?? '')}`);
};
// Empty rows above and between the panels, as many as the board has room for, up to two.
const airy = (panels, rows) => {
  const gap = Math.max(0, Math.min(2, Math.floor((rows - panels.flat().length) / panels.length)));
  return panels.map((p, i) => [...Array(i ? gap : Math.min(1, gap)).fill(''), ...p]);
};

export async function boards() {
  const drawn = JSON.parse(await readFile('src/boards.json', 'utf8')), groups = JSON.parse(await readFile('src/names.json', 'utf8'));
  const byId = Object.fromEntries((drawn.boards ?? drawn).map(b => [b.id, b])), ids = groups.flatMap(([, list]) => list.map(([id]) => id));
  if (ids.length !== Object.keys(byId).length || ids.some(id => !byId[id])) throw new Error('names.json and boards.json do not hold the same boards');
  const sizes = Object.fromEntries(['wide', 'narrow', 'tiny'].map(size => [size, Object.fromEntries(ids.map(id => {
    const { cols, lines } = byId[id][size];
    return [id, [lines.map(line => line.map(part).join('')), airy(byId[id].ai.map(plain(cols)), size === 'wide' ? 34 : 28)]];
  }))]));
  return { groups, sizes };
}

if (process.argv[1] === import.meta.filename) {
  const { sizes } = await boards(), { gzipSync } = await import('node:zlib');
  for (const [size, all] of Object.entries(sizes)) console.log(size, Object.keys(all).length, 'boards', (JSON.stringify(all).length / 1000).toFixed(0), 'KB,', (gzipSync(JSON.stringify(all)).length / 1000).toFixed(1), 'KB zipped; rows', Math.max(...Object.values(all).map(([a]) => a.length)), 'and', Math.max(...Object.values(all).map(([, b]) => b.flat().length)));
}
