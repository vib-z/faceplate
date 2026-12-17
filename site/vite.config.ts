import { readFileSync } from "node:fs";
import { defineConfig, type Plugin } from "vite";
import preact from "@preact/preset-vite";

// The hero board is six real captures, in two columns of equal height. They are read from kinds.json when
// the page builds and go into the bundle, so the first screen is whole before any fetch returns.
// After docs/site/build.sh makes new captures, run `npm run build` again.
const HERO = [["kpi", "line", "bar", "gauge"], ["agents", "orderbook"]];
const hero = (): Plugin => ({
  name: "hero-captures",
  resolveId: (id) => (id === "virtual:hero" ? "\0hero" : null),
  load(id) {
    if (id !== "\0hero") return null;
    const kinds: { kind: string; html: string }[] = JSON.parse(readFileSync(new URL("../docs/site/kinds.json", import.meta.url), "utf8"));
    const pick = (k: string) => { const c = kinds.find((x) => x.kind === k); if (!c) throw new Error(`hero: no capture for ${k}`); return { kind: k, html: c.html }; };
    return `export default ${JSON.stringify(HERO.map((col) => col.map(pick)))}`;
  },
});

// The page builds into docs/site, beside the files docs/site/build.sh makes there (kinds.json, recipes.json,
// media/) and its two scripts. So the folder is never emptied, and the bundle has fixed names: a rebuild
// replaces app.js and app.css instead of leaving hashed copies behind.
// `npm run dev` serves the same data through publicDir.
export default defineConfig(({ command }) => ({
  base: "./",
  plugins: [preact(), hero()],
  publicDir: command === "serve" ? "../docs/site" : false,
  build: {
    outDir: "../docs/site",
    emptyOutDir: false,
    target: "es2022",
    modulePreload: false,
    rollupOptions: {
      output: { entryFileNames: "assets/app.js", chunkFileNames: "assets/[name].js", assetFileNames: "assets/app[extname]" },
    },
  },
}));
