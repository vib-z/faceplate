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
Show
Type "faceplate dash recipes/ops.toml"
Enter
Sleep 2s
Screenshot docs/media/confirm.png
Type "y"
Sleep 5s
Screenshot docs/media/board.png
Sleep 2s
Type "q"
Sleep 500ms

# End on the empty prompt the GIF starts on, so it loops cleanly.
Hide
Type "clear"
Enter
Sleep 300ms
Show
Sleep 1s
