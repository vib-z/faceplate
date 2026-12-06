# The board under the title in docs/media/social.png.
Output "/tmp/faceplate-social-board.gif"
Set Shell "bash"
Set Theme "Catppuccin Mocha"
Set FontSize 12
Set Width 1280
Set Height 470
Set Padding 16
Hide
Type "source docs/media/tapes/setup.sh && clear"
Enter
Sleep 500ms
Type "faceplate dash recipes/trading-desk.toml"
Enter
Sleep 2s
Type "y"
Sleep 5500ms
Show
Sleep 200ms
Screenshot "/tmp/faceplate-social-board.png"
