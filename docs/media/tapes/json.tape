# A board on the left, and what an agent reads from it on the right: faceplate --json --follow.
# Re-record from the repo root: vhs docs/media/tapes/json.tape (see docs/media/README.md)
Output docs/media/json.gif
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
Type "tmux -L faceplate-demo -f /dev/null new-session -s demo"
Enter
Sleep 1s
Type "tmux set -g status off && tmux set -g pane-border-style fg=colour8 && tmux set -g pane-active-border-style fg=colour8 && clear"
Enter
Sleep 500ms
Type "faceplate dash recipes/market-board.toml"
Enter
Sleep 700ms
Show
Sleep 2s
Type "y"
Sleep 2s
Ctrl+B
Type "%"
Sleep 500ms
Type `faceplate --json --follow dash recipes/market-board.toml | jq -c 'select(.event == "change") | .panels[] | {title, summary}'`
Enter
Sleep 10s
Screenshot docs/media/json.png
Sleep 1s
Hide
Ctrl+C
Sleep 300ms
Type "tmux -L faceplate-demo kill-server"
Enter
Sleep 500ms
