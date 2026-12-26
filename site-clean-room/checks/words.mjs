// Counts and grades the words of the page. Used by run.mjs.
// Nothing here is clever: a sentence ends at a full stop, a question mark, or the end of its block.

export const COMMANDS = {
  'c-mac': 'brew install vib-z/tap/faceplate',
  'c-linux': "curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vib-z/faceplate/releases/latest/download/faceplate-installer.sh | sh",
  'c-demo': 'faceplate agents --demo',
  'c-run': 'faceplate agents',
};

// The brief's list, in every form a word can take, then more words of the same kind.
const BANNED = [
  'agentic', 'autonom\\w*', 'orchestrat\\w*', 'workflows?', 'pipelines?', 'observab\\w*', 'telemetr\\w*', 'real[- ]?time', 'sessions?', 'instances?',
  'CLIs?', 'TUIs?', 'MCP', 'TOML', 'JSON', 'APIs?', 'SDKs?', 'repos?', 'repositor\\w*', 'binar\\w*', 'runtimes?', 'config\\w*', 'LLMs?', 'prompt\\w*', 'fleets?', 'stack\\w*',
  'ecosystems?', 'solutions?', 'platforms?', 'seamless\\w*', 'power\\w*', 'effortless\\w*', 'robust\\w*', 'unlock\\w*', 'empower\\w*', 'elevat\\w*', 'transform\\w*',
  'supercharg\\w*', 'boost\\w*', 'streamlin\\w*', 'leverag\\w*', 'scal(?:e|es|ed|able|ing)', 'cutting[- ]edge', 'next[- ]level', 'AI[- ]powered', 'mission control',
  'command cent(?:re|er)', 'single pane of glass', 'at a glance', 'source of truth', 'agents?',
  'dashboards?', 'monitoring', 'integrat\\w*', 'deploy\\w*', 'framework\\w*', 'backend', 'frontend', 'productivity', 'intuitive\\w*', 'innovat\\w*', 'revolution\\w*',
  'game[- ]chang\\w*', 'ultimate\\w*', 'magic\\w*', 'delight\\w*', 'simply', 'blazing\\w*', 'lightning', 'utilis\\w*', 'multiplex\\w*', 'daemon\\w*', 'terminal emulator',
];
const AMERICAN = ['colors?', 'center\\w*', 'license\\w*', 'organiz\\w*', 'realiz\\w*', 'analyz\\w*', 'recogniz\\w*', 'customiz\\w*', 'favorite\\w*', 'gray', 'behavior\\w*', 'cancel(?:ed|ing)', 'catalog'];

const find = (text, list) => [...text.matchAll(new RegExp(`(?<![\\w-])(?:${list.join('|')})(?![\\w-])`, 'gi'))].map(m => m[0]);
export const faults = text => [
  ...find(text, BANNED).map(w => `banned word: ${w}`),
  ...find(text, AMERICAN).map(w => `not British: ${w}`),
  ...(/[\u2012-\u2015]| - |--/.test(text) ? [`long dash: ${text}`] : []),
  ...(/\bnot (?:just|only)\b.*\bbut\b/i.test(text) ? [`"not just this, but that": ${text}`] : []),
];

export const wordsOf = text => text.match(/[\p{L}\p{N}][\p{L}\p{N}’'-]*/gu) ?? [];
export const sentencesOf = text => text.split(/(?<=[.!?][”"’)]?)\s+(?=[“"‘(]?[\p{Lu}\p{N}])/u).map(s => s.trim()).filter(s => wordsOf(s).length);

const SAID = { faceplate: 2, codex: 2, claude: 1, ai: 2, ok: 2, linux: 2, github: 2, homebrew: 2, mit: 3, mac: 1, vaibhav: 2, rana: 2, idle: 2, code: 1, free: 1, i: 1, q: 1, enter: 2, terminal: 3, window: 2, windows: 2, licence: 2, version: 2, being: 2, quiet: 2, goes: 1, something: 2, someone: 2, sometimes: 2, everyone: 3, another: 3, visitors: 3, finished: 2, yourself: 2, numbers: 2, offline: 2, 'made-up': 2, 'add-on': 2, sales: 1, teaches: 2, every: 2 };
export function syllables(word) {
  let w = word.toLowerCase().replace(/[’']/g, '');
  if (SAID[w]) return SAID[w];
  if (w.includes('-')) return w.split('-').reduce((n, p) => n + syllables(p), 0);
  w = w.replace(/[^a-z]/g, '');
  if (w.length <= 3) return 1;
  w = w.replace(/(?:[^laeiouy]es|[^laeiouytd]ed|[^laeiouy]e)$/, '').replace(/^y/, '');
  return (w.match(/[aeiouy]{1,2}/g) ?? ['a']).length;
}

export function grade(blocks) {
  const sentences = blocks.flatMap(sentencesOf), words = sentences.flatMap(wordsOf), beats = words.reduce((n, w) => n + syllables(w), 0);
  const longest = sentences.reduce((a, b) => wordsOf(b).length > wordsOf(a).length ? b : a, '');
  return {
    words: words.length, sentences: sentences.length, average: +(words.length / sentences.length).toFixed(2),
    longest: wordsOf(longest).length, longestSentence: longest,
    grade: +(.39 * words.length / sentences.length + 11.8 * beats / words.length - 15.59).toFixed(2),
    longWords: [...new Set(words.filter(w => syllables(w) > 2).map(w => w.toLowerCase()))],
  };
}
