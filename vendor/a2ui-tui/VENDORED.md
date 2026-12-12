# Vendored a2ui-tui 0.3.1

Source: crates.io `a2ui-tui` 0.3.1, from https://github.com/Liangdi/a2ui (MIT, Copyright (c) 2026 Liangdi; see LICENSE).

One change, in `Cargo.toml`: `ratatui-image` is used with `default-features = false` and
`features = ["crossterm", "image-defaults"]`. Every ratatui-image 11.x release turns on `chafa-dyn`
by default, which needs the system libchafa through pkg-config. Images still render through
ratatui-image's own protocols (kitty, iTerm2, sixel, halfblocks).

Source changes, each marked `faceplate patch` in the code, because what a source sends is untrusted:

- `src/components/image.rs`: an image is decoded only from a raster `data:` URI, with bounded
  dimensions and memory. A local path, a remote URL or SVG is never opened; it shows as the text
  placeholder. Before the body is decoded into a buffer, the declared type must be PNG, JPEG, GIF
  or WebP and the encoded body at most 8 MB; the decoded bytes must sniff as one of those four,
  and are decoded as that format. The comments that described file and SVG support say so.
- `src/surface.rs`: `render_scrolled` lays out at most `MAX_SCRATCH_ROWS` rows off screen, so a
  server's `minHeight` cannot make it allocate a `u16::MAX`-row buffer. The fallback for an
  unmeasurable surface paints the tree without modal overlays, just like the scrolled path.
- `src/components/button.rs`: `record_buttons` returns where each button was drawn, enabled or
  not, with its visible label row, so a caller hit-tests the button only once the label is drawn.
- `src/wrap.rs` and `src/components/text.rs`: Text and the board reader use the same wrap
  workaround for ratatui-widgets 0.3.2. Text measures the same wrapped rows it renders.
- `src/wrap/web.rs`: Text can report the parts of each web address its layout paints.

Drop this copy and depend on the published crate again once upstream makes chafa optional.
