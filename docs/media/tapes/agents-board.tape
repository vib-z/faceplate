# faceplate agents --demo: made-up sessions, one needs you, one waits on your reply.
# Re-record from the repo root: vhs docs/media/tapes/agents-board.tape (see docs/media/README.md)
Output docs/media/agents.gif
Set Shell "bash"
Set Theme "Catppuccin Mocha"
Set FontSize 14
Set Width 1000
Set Height 600
Set Padding 14
Set Framerate 20
Set TypingSpeed 40ms

Hide
Type "source docs/media/tapes/setup.sh && unset CLAUDE_CONFIG_DIR CODEX_HOME && clear"
Enter
Sleep 500ms
Type "faceplate agents --demo"
Enter
Sleep 900ms
Show
Sleep 8s
Hide
Type "q"
Sleep 300ms
