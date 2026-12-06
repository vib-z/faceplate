# A data table with filter chips, then the inspector on one row.
# Re-record from the repo root: vhs docs/media/tapes/table.tape (see docs/media/README.md)
Output docs/media/table.gif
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
Type "faceplate dash gallery/tasks.toml"
Enter
Sleep 700ms
Show
Sleep 4500ms
Type "f"
Sleep 1s
Type "f"
Sleep 1s
Down 3
Sleep 500ms
Enter
Sleep 2s
Screenshot docs/media/table.png
Escape
Sleep 500ms
Hide
Type "q"
Sleep 300ms
