# The Faceplate site, version 2

This is a one-page site for Faceplate. It was made from scratch in December 2026, without looking at `site/` or `docs/site/`, and it uses nothing from them. It is not live. The live site is still `docs/site/`.

## See it

You need Node 22.19 or later. In this folder, run:

```sh
npm ci
npm run build
npm run preview
```

The last command prints an address on your own computer. Open it in a browser.

One page holds two editions with the same words:

- **Live** shows a moving crowd in 3D. It needs a browser with WebGL2.
- **Still** shows pictures. You get it when your device asks for less motion, or when the browser has no WebGL2 or no JavaScript.

## Set its addresses

```sh
SITE_URL=https://example.com/faceplate/ V1_URL=https://example.com/v1/ npm run build
```

- `SITE_URL` is where this site lives. It goes into the line people copy, into the help for people on a phone, and into the share picture's address. The default is `https://vib-z.github.io/faceplate/`.
- `V1_URL` is where version 1 lives. With it, the bar has a switch between site v1 and site v2. Without it, there is no switch and no gap.

The page works in any folder on any server. `setup.md` must stay next to it, because the line people copy fetches that file.

## Check it

```sh
npx playwright install chromium webkit
npm run check
```

This tests the built page in Chrome and WebKit, and writes `checks/results.json`. To run only some groups, name them: `npm run check -- words boards`. To test other window sizes, add them: `npm run check -- layout jump 900x700`. To run the layout group in Safari's engine, put `BROWSER=webkit` in front.

| Group | What it tests |
|---|---|
| `words` | Word count, sentence length, reading grade, words to avoid, and that everything is there without JavaScript |
| `bar` | The bar at 11 window sizes and at 200% zoom: every state, every link, the menu by finger and keyboard, what a screen reader is told, a turned phone, the Back button, and its contrast from real pixels |
| `boards` | All 36 boards open and turn over by finger, mouse and keyboard, and every sign stands in its column |
| `setup` | The line, the copy button, `setup.md`, and what people send themselves |
| `switch` | Builds the page with and without `V1_URL`, then goes to a small stand-in page and back |
| `star` | A press opens the project's page in a new tab. A stand-in answers, so the tests never reach GitHub |
| `start` | The first moments: no empty picture before the first one or after a change of size, and words that fit before their font has arrived |
| `console`, `layout`, `jump`, `access` | Errors, 16 window sizes, the job that jumps to the top, and use by everyone |
| `scrollcraft` | ScrollCraft is the original, byte for byte |
| `speed`, `smoothness` | Lighthouse, first load and frame rate, measured on your computer. Stop other heavy work first |

## Change it

- **Words.** They are in `src/index.html`. The jobs in the picture of the job board are in `src/rows.json`.
- **Boards.** Their names, lines and groups are in `src/names.json`. The drawings are in `src/boards.json`, as the app drew them. `boards.mjs` turns both into the page.
- **The bar.** Its links are in `src/index.html`, its looks at the top of `src/style.css`, and what it does in `src/bar.js`. The switch is in `src/switch.html`.
- **Big type.** After you change a heading or a board's name, run `node tools/fit.mjs`. It stretches each line until it fills its column.
- **The crowd.** After you change `src/world/`, start the preview and run `node tools/stills.mjs http://127.0.0.1:4720/`. It draws the pictures of the still edition and the share picture again.
- **Tools.** Both use Google Chrome. `stills.mjs` also needs `ffmpeg` and `cwebp`.
- **ScrollCraft.** Leave `src/engine/` as it is.
- **Fonts.** They hold English letters, digits, common signs, and the blocks and dots the boards are drawn with. A letter with an accent shows in another font.

## Put it live

1. Build it with its addresses, as above.
2. Serve the `dist` folder. Today `.github/workflows/pages.yml` serves `docs/site`, so that workflow needs the build step and the new path.
3. Before the next crate release, add `site-clean-room/` to `exclude` in `Cargo.toml`. Without that, the crate carries this folder.
4. To let visitors come back from site v1, paste `handoff/v1-switch.html` into that site. The first lines of the file say how.
