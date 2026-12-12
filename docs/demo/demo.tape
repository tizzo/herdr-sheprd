# Render with:  DEMO_HOME=/tmp/demohome HERDR_SHEPRD_BIN=$(pwd)/target/release/sheprd vhs docs/demo/demo.tape
# (run from the repo root after docs/demo/fixture.sh has populated the hmdemo session)

Output "docs/demo.gif"
Set Shell "bash"
Set FontSize 15
Set Width 1280
Set Height 540
Set Padding 16
Set Theme "Catppuccin Mocha"
Set TypingSpeed 70ms
Set Framerate 24

Hide
Type "export HERDR_SOCKET_PATH=$HOME/.config/herdr/sessions/hmdemo/herdr.sock HOME=$DEMO_HOME PS1='$ ' && unset HERDR_PANE_ID HERDR_TAB_ID HERDR_WORKSPACE_ID && cd ~ && clear"
Enter
Sleep 500ms
Show

Type "sheprd" Sleep 400ms
Hide
Ctrl+U
Type "$HERDR_SHEPRD_BIN"
Enter
Sleep 1s
Show
Sleep 2s

# Browse the Inbox a bit
Down Sleep 350ms Down Sleep 350ms Down Sleep 350ms Down Sleep 350ms
Down Sleep 350ms Down Sleep 350ms Down Sleep 350ms Down Sleep 1s

# Search across workspaces, select every match, move them to a new workspace
Type "/" Sleep 400ms
Type "billing" Sleep 1.2s
Enter Sleep 300ms
Type "a" Sleep 1s
Type "n" Sleep 800ms
Type "Billing" Sleep 600ms
Enter Sleep 2s

# Clear search, pick two web-app tabs, move them to a new workspace
Escape Sleep 800ms
Type "K" Sleep 400ms
Type " " Sleep 500ms
Type " " Sleep 900ms
Type "n" Sleep 600ms
Backspace 10 Sleep 300ms
Type "Web App" Sleep 600ms
Enter Sleep 2s

# Move one tab into an existing workspace via the picker
Type "K" Sleep 400ms Down Sleep 700ms
Type "m" Sleep 1.5s
Enter Sleep 2s

# Tab menu on "dashboard" (a Claude session): switch herdr to it
Type "/" Sleep 300ms
Type "dashboard" Sleep 800ms
Enter Sleep 500ms
Type "." Sleep 1.5s
Enter Sleep 1.8s

# Close it (asks first), then undo: it comes back and Claude resumes
Type "." Sleep 900ms
Down Sleep 400ms Down Sleep 800ms
Enter Sleep 3s
Enter Sleep 2s
Type "u" Sleep 3s
Escape Sleep 600ms

# Look at the result
Left Sleep 500ms
Down Sleep 900ms Down Sleep 900ms Down Sleep 900ms Down Sleep 1.2s
Type "?" Sleep 2.5s
Escape Sleep 600ms
Hide
Type "q" Sleep 800ms
