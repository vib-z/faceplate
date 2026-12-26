# The new Faceplate site

This is a new one-page site for Faceplate. It was made from scratch in December 2026, without looking at `site/` or `docs/site/`, and it uses nothing from them. It is not live. The live site is still `docs/site/`.

## See it

You need Node 22.19 or later. In this folder, run:

```sh
npm ci
npm run build
npm run preview
```

The last command prints an address on your own computer. Open it in a browser.

One page holds two versions with the same words:

- **Live** shows a moving crowd in 3D. It needs a browser with WebGL2.
- **Still** shows pictures. You get it when your device asks for less motion, or when the browser has no WebGL2 or no JavaScript.

## Check it

```sh
npx playwright install chromium webkit
npm run check
```

This tests the built page: the words, the commands to copy, the layout at 14 window sizes, the moment a job jumps to the top at 19, the keyboard, access, speed and frame rate. It also checks that a phone's camera covers no words when the phone is held sideways. Speed and frame rate are measured on your computer, so stop other heavy work first.

To run only some checks, name them: `npm run check -- words layout`. To test other window sizes, add them: `npm run check -- layout jump 900x700`.

## Change it

- The words are in `src/index.html`. The jobs in the picture of the app are in `src/rows.json`.
- After you change a heading, run `node tools/fit.mjs`. It stretches each line until it fills the column.
- After you change the crowd in `src/world/`, start the preview and run `node tools/stills.mjs http://127.0.0.1:4720/`. It draws the pictures of the still version again.
- Both tools use Google Chrome. `stills.mjs` also needs `ffmpeg` and `cwebp`.
- Leave `src/engine/` as it is. It holds ScrollCraft, unchanged, and a check compares it with the original.
- The fonts hold English letters, digits and common signs. A letter with an accent shows in another font.

## Put it live

1. Build it with its address, so that link previews find the picture: `SITE_URL=https://vib-z.github.io/faceplate/ npm run build`.
2. Serve the `dist` folder. It works at any address. Today `.github/workflows/pages.yml` serves `docs/site`, so that workflow needs the build step and the new path.
3. Before the next crate release, add `site-clean-room/` to `exclude` in `Cargo.toml`. Without that, the crate carries this folder.
