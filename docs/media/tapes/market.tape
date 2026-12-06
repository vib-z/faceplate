# A market board: recipes/trading-desk.toml, with its order book, depth and trades.
# Re-record from the repo root: vhs docs/media/tapes/market.tape (see docs/media/README.md)
Output docs/media/market.gif
Set Shell "bash"
Set Theme "Catppuccin Mocha"
Set FontSize 12
Set Width 1200
Set Height 760
Set Padding 16
Set Framerate 24
Set TypingSpeed 40ms

Hide
Type "source docs/media/tapes/setup.sh && clear"
Enter
Sleep 500ms
Type "faceplate dash recipes/trading-desk.toml"
Enter
Sleep 700ms
Show
Sleep 2s
Type "y"
Sleep 5500ms
Screenshot docs/media/market.png
Sleep 4s
Hide
Type "q"
Sleep 300ms
