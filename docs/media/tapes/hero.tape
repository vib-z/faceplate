# The motion gallery opening, then live: sim.py rewrites its feeds every second.
# Re-record from the repo root: vhs docs/media/tapes/hero.tape (see docs/media/README.md)
Output docs/media/hero.gif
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
Type "(python3 gallery/sim.py --watch gallery/data >/dev/null 2>&1 &) && clear"
Enter
Sleep 1500ms

Type "faceplate dash gallery/motion.toml"
Sleep 400ms
Enter
Sleep 700ms
Show
Sleep 9s
Hide
Type "q"
Sleep 300ms
