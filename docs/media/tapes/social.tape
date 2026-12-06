# The top strip of docs/media/social.png (1280x640, GitHub's social preview).
# docs/media/README.md has the ffmpeg line that stacks it on the board from social-board.tape.
Output "/tmp/faceplate-social-title.gif"
Set Shell "bash"
Set Theme "Catppuccin Mocha"
Set FontSize 30
Set Width 1280
Set Height 150
Set Padding 28
Hide
Type "source docs/media/tapes/setup.sh && clear"
Enter
Type `clear && printf '\033[?25l\033[1;36m◆ faceplate\033[0m\n\033[2mlive terminal dashboards that you and your agents both read\033[0m' && sleep 5`
Enter
Sleep 1s
Show
Sleep 200ms
Screenshot "/tmp/faceplate-social-title.png"
