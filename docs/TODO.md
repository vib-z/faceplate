# Not in v1

- **App HTML:** open an App's real HTML in terminal-browser in a Rex layer, through a localhost host page running ext-apps `/app-bridge` (needs npm; untested in a floating layer).
- **Charts:** draw number series with Ratatui `Chart`/`Sparkline` instead of the one-line Unicode sparkline.
- **OAuth:** sign in to remote servers that need it (rmcp has an `auth` feature).
- **Polish:** ratatui-image for crisp images through Kitty placeholders, and tachyonfx transitions.
- **Argument forms:** build a form from a tool's `inputSchema`; v1 takes `--args JSON`.
- **Upstream a2ui-tui:** drop `vendor/a2ui-tui` once ratatui-image's chafa feature is optional upstream.
- **Denser layout:** a2ui-tui gives every Text a one-cell margin; a compact mode would fit more rows.
