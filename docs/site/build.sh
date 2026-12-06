#!/bin/sh
# Regenerate the showcase captures (kinds.json, recipes.json) from a release
# build, in a throwaway HOME, on the gallery's frozen simulated data.
#   docs/site/build.sh            # everything
#   docs/site/build.sh kpi radar  # just these kinds
# Needs tmux and Python 3.11+. Then open docs/site/index.html.
set -e
cd "$(dirname "$0")/../.."
cargo build --release --quiet
PATH="${CARGO_TARGET_DIR:-$PWD/target}/release:$PATH" python3 docs/site/build.py "$@"
# the page's two recordings, copied so docs/site stands on its own
mkdir -p docs/site/media && cp docs/media/hero.gif docs/media/json.png docs/site/media/
