# Contributing

Thanks for looking. Issues and pull requests are welcome. For anything bigger than a fix, open an issue first so we can agree on the shape.

## Build

```sh
cargo build          # Rust 1.100.1, pinned in rust-toolchain.toml; 1.90 is the minimum
cargo run -- dash gallery
```

Debug builds carry no debuginfo (see `[profile.dev]` in Cargo.toml) to save disk. `cargo build --release` is the one to record or time with.

## Test

```sh
cargo test                       # everything: spec and mapping fixtures, TestBackend snapshots, hit-testing, the gallery captures, the sweep, an in-process MCP client and server
cargo clippy --all-targets
python3 gallery/sim.py --check   # the simulator's own test
```

Snapshots are text drawn on Ratatui's `TestBackend`, so a change to how something draws shows up as a text diff. When the change is intended, accept it:

```sh
UPDATE_SNAPSHOTS=1 cargo test    # renderer and dashboard snapshots in tests/snapshots/
UPDATE_GALLERY=1 cargo test gallery   # the captures in docs/GALLERY.md
```

Read the diff before you commit it.

### The sweep

`src/dash/ui/sweep.rs` takes every panel in the gallery, turns its data hostile one way at a time (wide and empty text, extreme numbers, `"NaN"` and `"inf"` as text, empty and one-item lists, 60-character titles, long number decorations), and draws it at every width from 1 to 200 and height from 1 to 50, mid-update and at rest, then prints it at each width. Nothing may panic or hang.

```sh
cargo test hostile_data_never_panics_or_hangs
```

It runs as part of `cargo test`. A case that fails and cannot be fixed in the same change goes in the `known!` list at the bottom of the file, which gives it its own ignored test; take it out once it passes.

### The theme test

`tokens/tokens.json` is a copy of the rex-tui-kit colour tokens. One test compares it with `~/code/rex-tui-kit/tokens/tokens.json` when that file exists, and skips otherwise.

## Add a panel kind

1. Add a variant to `Kind` in `src/dash/spec.rs`, with any fields it needs and their checks. Specs use `deny_unknown_fields`, so a typo in a spec is an error that names the field.
2. Turn a source's result into the kind's `PanelData` in `src/dash/model.rs` (or `charts_model.rs`, `charts2_model.rs` for charts). Give it a `json` arm, so `--json` carries it.
3. Draw it in `src/dash/ui/`: the full form, the one-line form in `compact.rs`, and the `summary` line. Print numbers and write states as a glyph plus a word, so nothing depends on colour.
4. Add a panel to `gallery/gallery.toml` with made-up data in `gallery/data/`. If it should move, add a feed to `gallery/sim.py`. The test `every_kind_is_in_the_gallery` fails until it is there, and the sweep then covers it.
5. Run `UPDATE_GALLERY=1 cargo test gallery` and commit the new captures in `docs/GALLERY.md`.
6. Document its spec fields in `docs/DASHBOARDS.md`, and its `--json` shape in `docs/AGENTS.md`.

The compiler lists every `match` on `Kind` that needs an arm. Many have a `_` arm, so a new kind works at once and gets better with arms of its own.

## Share your board

Made a board others could use? Add it to [`boards/`](boards/README.md).

1. Put the board in `boards/NAME.toml`, named in kebab-case for what it shows, and any made-up data in `boards/data/NAME.json`.
2. Use public or made-up data only. No secrets, tokens, real IDs or real session text; use `<placeholders>` where a reader puts their own.
3. Run `faceplate dash check boards/NAME.toml`. Every panel must say `ok`. A board on a live service also needs a made-up result in `boards/data/NAME.json`, checked with `--seed SOURCE_ID=boards/data/NAME.json`, and its screenshot comes from a simulated copy that reads that file (see [`boards/README.md`](boards/README.md)).
4. Add a row for it to the table in `boards/README.md`.
5. Open a pull request with the board template (add `?template=board.md` to the pull request URL). It asks for the TOML, one screenshot or `--print` capture, the data source, and that the check passes and nothing private is in it.

## Style

- Plain words in docs, UI text and commit messages. A commit subject says what is true after it, such as `Sankey: a printed panel shorter than its flow list draws instead of panicking`.
- No new dependency without a reason in the pull request. Check its licence: MIT, Apache-2.0 or similar.
- Nothing may run a command, call a tool or write a file without the read-only check or the action confirm described in [SECURITY.md](SECURITY.md).

## Recordings

The GIFs and stills in `docs/media/` are recorded with VHS from the tapes in `docs/media/tapes/`. See [docs/media/README.md](docs/media/README.md).
