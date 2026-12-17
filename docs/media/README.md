# Recordings

Every image here is recorded with [VHS](https://github.com/charmbracelet/vhs) (MIT) from a tape in `tapes/`, on the gallery's simulated data only. Theme: Catppuccin Mocha, 1200x760 (the social preview is 1280x640).

| File | Tape | Shows |
|---|---|---|
| hero.gif | hero.tape | `gallery/motion.toml` opening, then live |
| board.png, board.gif, confirm.png | board.tape | `recipes/ops.toml`, and the read-only check before it runs its commands |
| agents.png, action.png | agents.tape | `recipes/agent-fleet.toml`, and the y/N an action opens |
| agents.gif | agents-board.tape | `faceplate agents --demo`: made-up sessions, under 10 s at 1000x600 |
| market.png, market.gif | market.tape | `recipes/trading-desk.toml` |
| table.png, table.gif | table.tape | a table with filter chips (`tapes/tasks.toml`) and the inspector |
| json.png, json.gif | json.tape | a board beside `faceplate --json --follow` (needs tmux and jq) |
| social.png | social.tape, social-board.tape, logo/faceplate-mark-social.png | the original repository preview with the trading board |

## Re-record

From the repo root, with `vhs` installed (`brew install vhs`) and a release build on `PATH`:

```sh
cargo build --release
export PATH="$PWD/target/release:$PATH"
for t in hero board agents agents-board market table json; do vhs docs/media/tapes/$t.tape; done

# the original trading board preview
vhs docs/media/tapes/social.tape && vhs docs/media/tapes/social-board.tape
ffmpeg -i /tmp/faceplate-social-title.png -i /tmp/faceplate-social-board.png -i docs/media/logo/faceplate-mark-social.png \
  -filter_complex "[0][1]vstack,pad=1280:640:0:(oh-ih)/2:color=0x1e1e2e[c];[c][2]overlay=41:54" -y docs/media/social.png
cp docs/media/social.png docs/site/social.png
```

Boards open minimal, as they do by default: about 3 s with chrome, then the content alone. Each tape types its command out of frame and starts recording once the board has opened, so no GIF starts on an empty terminal. Each tape sources `tapes/setup.sh` first, out of frame. It sets `HOME` to a fresh `/tmp/faceplate-demo` and copies `gallery/` and `recipes/` there, so a recording never reads your own dashboards, caches or confirms, and never writes into the repo. The json tape runs tmux on its own socket (`-L faceplate-demo`) and kills only that server.

## Website link preview

The website uses [agent-inbox.png](../site/agent-inbox.png). It pairs the Faceplate mark with the first seven rows of an 82 × 13 terminal running the inbox demo. The sessions are made up. The title and subtitle above the terminal are part of the 1280 × 640 card.

To check those rows from a build with inbox support, run this in an 82-column pane. Press `q` to exit.

```sh
FACEPLATE_REDUCED_MOTION=1 ./target/debug/faceplate --inline agents --demo --inbox
```
