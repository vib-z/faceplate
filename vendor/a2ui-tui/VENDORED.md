# Vendored a2ui-tui 0.3.1

Source: crates.io `a2ui-tui` 0.3.1, from https://github.com/Liangdi/a2ui (MIT, Copyright (c) 2026 Liangdi; see LICENSE).

One change, in `Cargo.toml`: `ratatui-image` is used with `default-features = false` and
`features = ["crossterm", "image-defaults"]`. Every ratatui-image 11.x release turns on `chafa-dyn`
by default, which needs the system libchafa through pkg-config. Images still render through
ratatui-image's own protocols (kitty, iTerm2, sixel, halfblocks). No source file is changed.

Drop this copy and depend on the published crate again once upstream makes chafa optional.
