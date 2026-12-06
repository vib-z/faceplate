# Not in v1

- **App HTML:** open an App's real HTML in terminal-browser in a Rex layer, through a localhost host page running ext-apps `/app-bridge` (needs npm; untested in a floating layer).
- **Charts:** draw number series with Ratatui `Chart`/`Sparkline` instead of the one-line Unicode sparkline.
- **OAuth:** sign in to remote servers that need it (rmcp has an `auth` feature).
- **Polish:** ratatui-image for crisp images through Kitty placeholders, and tachyonfx transitions.
- **Argument forms:** build a form from a tool's `inputSchema`; v1 takes `--args JSON`.
- **Upstream a2ui-tui:** drop `vendor/a2ui-tui` once ratatui-image's chafa feature is optional upstream.
- **Denser layout:** a2ui-tui gives every Text a one-cell margin; a compact mode would fit more rows.

## Dashboards

- **Dates in arguments:** templates like `{today}` or `{week_start}` in source args. For now a "this week" view relies on a tool's own default window (Calendar's is the next 7 days) or a relative query (`newer_than:7d`).
- **Which way is good:** a panel field saying whether up is good, so a KPI of errors turns red when it rises. Today up is green and down is red.
- **Narrow panes:** a long footer status (the refresh cost note) is cut at the pane edge; keep the last few in a popup.
- **Tall panels:** paging moves whole rows of panels, so a panel taller than the screen is clipped.
- **Live check:** `dash check` dry-runs on the cache or `--seed` files; a `--live` flag could refresh first.
- **Action results:** shown as the raw result; open a returned link (a draft's `viewUrl`) with a key.
