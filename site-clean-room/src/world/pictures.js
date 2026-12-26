// The tile is 64 cells wide, two for each unit of the logo. A picture says what every cell shows:
// a colour (0 black, 1 white, 2 cyan) and a height.
export const N = 64;

// Letters 5 high and 3 wide, one number per row. The V needs 5 across, or it reads as a U.
const glyphs = {
  S: [7, 4, 7, 1, 7], A: [7, 5, 7, 5, 5], L: [4, 4, 4, 4, 7], E: [7, 4, 6, 4, 7], P: [7, 5, 7, 4, 4], R: [6, 5, 6, 5, 5],
  I: [7, 2, 2, 2, 7], C: [7, 4, 4, 4, 7], V: [17, 27, 10, 14, 4], T: [7, 2, 2, 2, 2], O: [7, 5, 5, 5, 7], ' ': [0],
  0: [7, 5, 5, 5, 7], 1: [2, 6, 2, 2, 7], 2: [7, 1, 7, 4, 7], 3: [7, 1, 3, 1, 7], 4: [5, 5, 7, 1, 1], 6: [7, 4, 7, 5, 7], 8: [7, 5, 7, 5, 7], 9: [7, 5, 7, 1, 7],
};

function sheet() {
  const data = new Uint8Array(N * N * 2);
  const put = (x, y, colour, height = 0) => { data[(y * N + x) * 2] = colour; data[(y * N + x) * 2 + 1] = height * 8; };
  const block = (x, y, w, h, colour, height) => { for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) put(x + i, y + j, colour, height); };
  const word = (text, x, y, colour, size = 1) => {
    for (const ch of text) {
      const rows = glyphs[ch], wide = Math.max(1, 32 - Math.clz32(Math.max(...rows)));
      rows.forEach((row, j) => { for (let i = 0; i < wide; i++) if (row >> (wide - 1 - i) & 1) block(x + i * size, y + j * size, size, size, colour); });
      x += wide * size + Math.max(1, size - 1) * (size > 1 ? 2 : 1);
    }
  };
  return { data, block, word };
}

// Layer 0: the logo. The marks in the eyes are drawn by the shader, so that they can move.
const logo = sheet();
logo.block(8, 12, 22, 24, 1);
logo.block(34, 12, 22, 24, 2);
logo.block(8, 40, 48, 12, 1);
logo.block(16, 44, 32, 4, 0);

// Layer 1: a screen of your own. Bars where the left eye was, a line in the right eye, a number for the mouth.
const own = sheet();
own.word('SALES', 8, 12, 1);
[4, 8, 6, 13].forEach((height, i) => own.block(8 + i * 6, 31, 4, 4, i === 3 ? 2 : 1, height));
own.word('PRICE', 35, 12, 2);
[33, 32, 30, 31, 32, 30, 28, 27, 28, 29, 27, 25, 24, 25, 24, 22, 21, 22, 21, 20, 20, 20].forEach((y, i) => own.block(34 + i, y, 1, 3, 2, 1));
own.word('96', 8, 41, 1, 2);
own.word('VISITORS', 24, 46, 1);

// Layer 2: the back of that board, the same facts as plain rows of text. It is seen turned over, so it is written upside down.
const back = sheet();
[['SALES', '4 8 6 13'], ['PRICE', '20 TO 33'], ['VISITORS', '96']].forEach(([what, says], i) => { back.word(what, 8, 11 + i * 15, 2); back.word(says, 8, 18 + i * 15, 1); });
const over = new Uint8Array(back.data.length);
for (let y = 0; y < N; y++) over.set(back.data.subarray(y * N * 2, (y + 1) * N * 2), (N - 1 - y) * N * 2);

export const layers = [logo.data, own.data, over];

const seeded = seed => () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };

// Every cell that any picture uses, with four random numbers. The crowd is the first `crowd` of them.
export function cells(stars) {
  const random = seeded(4711), first = [], rest = [], last = [];
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const i = (y * N + x) * 2;
    const row = [x, y, random(), random(), random(), random()];
    if (stars.some(([a, b]) => a === x && b === y)) last.push(row);
    else if (logo.data[i]) first.push(row);
    else if (own.data[i] || over[i]) rest.push(row);
  }
  return { data: new Float32Array([...first, ...rest, ...last].flat()), crowd: first.length, all: first.length + rest.length };
}
