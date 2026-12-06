import { defineConfig } from "vite";
import preact from "@preact/preset-vite";

// The page builds into docs/site, beside the files docs/site/build.sh makes there (kinds.json, recipes.json,
// media/) and its two scripts. So the folder is never emptied, and the bundle has fixed names: a rebuild
// replaces app.js and app.css instead of leaving hashed copies behind.
// `npm run dev` and `npm run preview` serve the same data through publicDir.
export default defineConfig(({ command }) => ({
  base: "./",
  plugins: [preact()],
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
  preview: { port: 4173 },
}));
