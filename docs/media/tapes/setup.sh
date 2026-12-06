# Sourced by every tape before it shows anything. A throwaway HOME and a copy
# of gallery/ and recipes/, so a recording never reads your own dashboards,
# caches or confirms, and never writes into the repo. Needs faceplate on PATH.
unset REX_BLOCK REX_SERVER
DEMO=/tmp/faceplate-demo
rm -rf "$DEMO" && mkdir -p "$DEMO/bin"
cp "$(command -v faceplate)" "$DEMO/bin/"
cp -R gallery recipes "$DEMO/"
cp docs/media/tapes/tasks.toml "$DEMO/gallery/"
export HOME="$DEMO" PATH="$DEMO/bin:$PATH" PS1='$ '
cd "$DEMO"
