# The agent fleet board: recipes/agent-fleet.toml, then the y/N an action opens.
# Re-record from the repo root: vhs docs/media/tapes/agents.tape (see docs/media/README.md)
# Its GIF is not kept: docs/media/agents.gif is the agents board's (agents-board.tape).
Output "/tmp/faceplate-fleet.gif"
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
Type "faceplate dash recipes/agent-fleet.toml"
Enter
Sleep 700ms
Show
Sleep 2s
Type "y"
Sleep 5500ms
Screenshot docs/media/agents.png
Type "a"
Sleep 1500ms
Screenshot docs/media/action.png
Type "n"
Sleep 1s
Hide
Type "q"
Sleep 300ms
