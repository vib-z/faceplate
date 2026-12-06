## A new board

**What it shows** (one line):

**File:** `boards/NAME.toml` (and `boards/data/NAME.json` if it has made-up data)

**Data source:** where its data comes from (made up, the gallery's data, a public API, an MCP tool or connector with placeholders):

**Made from:** the recipe or board it started from, if any:

### What it looks like

One screenshot, or a text capture pasted in a code block. For a board on a live service, capture a simulated copy whose live source reads `file = "data/NAME.json"` instead (see `boards/README.md`), never your live data:

```sh
faceplate --print --width 100 dash boards/NAME.toml
```

### Checks

- [ ] `faceplate dash check boards/NAME.toml` passes, and every panel says `ok`
- [ ] Live service only: `boards/data/NAME.json` holds a made-up result in the tool's shape, and `faceplate dash check boards/NAME.toml --seed SOURCE_ID=boards/data/NAME.json` passes
- [ ] Live service only: the screenshot or capture shows the simulated copy, not my live data
- [ ] Nothing private: no secrets, tokens, keys, real IDs, email addresses, private repo names or real session text, in the TOML, the data or the capture
- [ ] Every source only reads; any action only echoes
- [ ] The file starts with a comment that says what it shows and how to point it at real data
