# KPIs and charts: recipes/ops.toml, after the read-only confirm.
# Re-record from the repo root: vhs docs/media/tapes/board.tape (see docs/media/README.md)
Output docs/media/board.gif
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
Type "faceplate dash recipes/ops.toml"
Enter
Sleep 700ms
Show
Sleep 2s
Screenshot docs/media/confirm.png
Type "y"
Sleep 6s
Screenshot docs/media/board.png
Sleep 2s
Hide
Type "q"
Sleep 300ms
