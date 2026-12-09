#!/bin/bash
# Start a throwaway herdr server whose panes run a bare bash (no rc files), so
# demos and tests don't depend on (or get derailed by) your shell config.
# Usage: docs/demo/start-server.sh <session-name> <scratch-dir>
set -euo pipefail
SESSION=${1:?session name}; DIR=${2:?scratch dir}
mkdir -p "$DIR"
printf '#!/bin/sh\nexec /bin/bash --noprofile --norc\n' >"$DIR/bare-shell"
chmod +x "$DIR/bare-shell"
printf '[terminal]\ndefault_shell = "%s"\n' "$DIR/bare-shell" >"$DIR/herdr-config.toml"
(env -u HERDR_SOCKET_PATH -u HERDR_ENV -u HERDR_PANE_ID -u HERDR_TAB_ID -u HERDR_WORKSPACE_ID \
  HERDR_CONFIG_PATH="$DIR/herdr-config.toml" nohup herdr --session "$SESSION" server >/dev/null 2>&1 &)
SOCK="$HOME/.config/herdr/sessions/$SESSION/herdr.sock"
for _ in $(seq 100); do [ -S "$SOCK" ] && exit 0; sleep 0.1; done
echo "herdr server for session $SESSION did not start" >&2; exit 1
