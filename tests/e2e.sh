#!/usr/bin/env bash
# End-to-end tests for herdr-sheprd's CLI (list, apply, move, go, close, reopen) against a real,
# throwaway herdr server (your own session is never touched).
#
# Usage: tests/e2e.sh [path/to/herdr-sheprd]     requires: herdr, jq
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${1:-$ROOT/target/release/herdr-sheprd}
SESSION=hmgr-e2e-$$
export DEMO_HOME HERDR_DEMO_SESSION=$SESSION
DEMO_HOME=$(mktemp -d)
unset HERDR_PANE_ID HERDR_TAB_ID HERDR_WORKSPACE_ID HERDR_ENV HERDR_SHEPRD_DEBUG
export HERDR_SOCKET_PATH="$HOME/.config/herdr/sessions/$SESSION/herdr.sock"
export HERDR_SHEPRD_STATE_DIR="$DEMO_HOME/state"
# A fake `claude` on the server's PATH records how `reopen` resumes sessions.
mkdir -p "$DEMO_HOME/bin"
printf '#!/bin/sh\necho "$@" >> "%s/claude-calls"\nexec sleep 600\n' "$DEMO_HOME" >"$DEMO_HOME/bin/claude"
chmod +x "$DEMO_HOME/bin/claude"
export PATH="$DEMO_HOME/bin:$PATH"

"$ROOT/docs/demo/start-server.sh" "$SESSION" "$DEMO_HOME/.server" || exit 1
cleanup() {
  herdr session stop "$SESSION" >/dev/null 2>&1
  herdr session delete "$SESSION" >/dev/null 2>&1
  rm -rf "$DEMO_HOME"
}
trap cleanup EXIT
"$ROOT/docs/demo/fixture.sh" || { echo "fixture failed"; exit 1; }
# Terminal titles are set asynchronously; wait until every tab has one.
for _ in $(seq 100); do
  [ "$("$BIN" list --json 2>/dev/null | jq '[.[] | select(.title != "")] | length')" = 12 ] && break
  sleep 0.1
done

pass=0 fail=0
check() { # name, shell condition
  if eval "$2"; then pass=$((pass + 1)); echo "ok    $1"
  else fail=$((fail + 1)); echo "FAIL  $1"; echo "      condition: $2"; fi
}
hm() { "$BIN" "$@"; }
tid() { hm list --json | jq -r --arg t "$1" '.[] | select(.title == $t) | .tab_id'; }
wsid() { hm list --json | jq -r --arg w "$1" '[.[] | select(.workspace == $w) | .workspace_id][0] // empty'; }
fingerprint() { hm list --json | jq -c '[.[] | [.tab_id, .workspace_id, .label]]'; }
layout() { herdr api snapshot | jq -c --arg t "$1" '.result.snapshot.layouts[] | select(.tab_id == $t) | {s: [.splits[] | [.direction, .ratio]], r: [.panes[] | .rect]}'; }

echo "== list"
L=$(hm list)
check "lists all 12 tabs" '[ "$(grep -c "^w" <<<"$L")" -eq 12 ]'
check "workspace summary header" 'grep -q "^# workspaces: w[0-9A-Za-z]*=Inbox(9) .*=Personal(2) .*=Infra(1)" <<<"$L"'
check "column header" 'grep -q "^TAB	WORKSPACE	LABEL	STATUS	PANES	TITLE	CWD$" <<<"$L"'
check "rows carry title and ~-relative cwd" 'grep -q "	Inbox	auth-tests	idle	1	Fix flaky auth integration tests	~/code/web-app$" <<<"$(HOME=$DEMO_HOME hm list)"'
check "--grep matches cwd/title (3 billing tabs)" '[ "$(hm list --grep BILLING | grep -c "^w")" -eq 3 ]'
check "--workspace by case-insensitive label" '[ "$(hm list -w personal | grep -c "^w")" -eq 2 ]'
check "--status filter" '[ "$(hm list -s working | grep -c "^w")" -eq 4 ]'
check "--json is valid and complete" '[ "$(hm list --json | jq length)" -eq 12 ]'
check "--json shows multi-pane tab" '[ "$(hm list --json | jq "[.[] | select(.label == \"logs\")][0].panes")" -eq 2 ]'
check "--json carries agent" '[ "$(hm list --json | jq -r "[.[] | select(.label == \"dashboard\")][0].agent")" = claude ]'
CUR=$(tid "Bump ingress-nginx chart")
check "current tab is marked *" 'HERDR_TAB_ID=$CUR hm list | grep -q "^\*$CUR	"'
check "unknown workspace filter errors" '! hm list -w nope 2>/dev/null'

B1=$(tid "Refactor invoice PDF generation"); B2=$(tid "Stripe webhook retries"); B3=$(tid "Proration edge cases")
MEAL=$(tid "Plan meals for the week"); LOGS=$(tid "tail -f api.log"); TF=$(tid "terraform plan staging")
LOGS_LAYOUT=$(layout "$LOGS")
BEFORE=$(fingerprint)

echo "== validation (nothing may change)"
BAD="{\"move\": {\"Nowhere\": [\"w99:t1\", \"$B1\"], \"Other\": [\"$B1\"]}, \"rename\": {\"$B2\": \"  \"}, \"rename_workspaces\": {\"ghost\": \"x\"}}"
OUT=$(echo "$BAD" | hm apply 2>&1); RC=$?
check "invalid plan exits non-zero" '[ $RC -ne 0 ]'
check "reports every problem at once" 'grep -q "w99:t1 not found" <<<"$OUT" && grep -q "listed under both" <<<"$OUT" && grep -q "empty label" <<<"$OUT" && grep -q "ghost" <<<"$OUT"'
check "says nothing was changed" 'grep -q "nothing was changed" <<<"$OUT"'
check "session untouched after invalid plan" '[ "$(fingerprint)" = "$BEFORE" ]'
check "unknown plan keys rejected" '! echo "{\"moves\": {}}" | hm apply >/dev/null 2>&1'
check "malformed JSON rejected" '! echo "{nope" | hm apply >/dev/null 2>&1'
check "missing plan file errors" '! hm apply /nonexistent.json >/dev/null 2>&1'
check "empty plan is a no-op" '[ "$(echo "{}" | hm apply)" = "nothing to do" ]'

PLAN="$DEMO_HOME/plan.json"
cat >"$PLAN" <<EOF
{
  "move": {
    "Billing": ["$B1", "$B2", "$B3"],
    "personal": ["$MEAL"],
    "+Inbox": ["$LOGS"]
  },
  "rename": {"$B2": "stripe-webhooks"},
  "rename_workspaces": {"Infra": "Ops"}
}
EOF

echo "== dry run"
OUT=$(hm apply --dry-run "$PLAN"); RC=$?
check "dry run succeeds" '[ $RC -eq 0 ]'
check "dry run announces itself" 'grep -q "^DRY RUN" <<<"$OUT"'
check "dry run lists creations, moves, renames" 'grep -q "create workspace .Billing." <<<"$OUT" && grep -q "^move $LOGS .logs. \[2 panes\]: Inbox -> Inbox" <<<"$OUT" && grep -q "rename tab $B2" <<<"$OUT" && grep -q "rename workspace .* .Infra. -> .Ops." <<<"$OUT"'
check "dry run changes nothing" '[ "$(fingerprint)" = "$BEFORE" ]'
check "dry run --json flags dry_run" '[ "$(hm apply -n --json "$PLAN" | jq .dry_run)" = true ]'

echo "== apply"
R=$(hm apply --json "$PLAN"); RC=$?
check "apply succeeds" '[ $RC -eq 0 ] && [ "$(jq -r .error <<<"$R")" = null ]'
check "5 tabs reported moved with new IDs" '[ "$(jq "[.moved[] | select(.new_tab_id != null)] | length" <<<"$R")" -eq 5 ]'
check "two workspaces created with IDs" '[ "$(jq "[.created_workspaces[] | select(.workspace_id != null)] | length" <<<"$R")" -eq 2 ]'
NEW_B2=$(jq -r --arg t "$B2" '.moved[] | select(.tab_id == $t) | .new_tab_id' <<<"$R")
NEW_LOGS=$(jq -r --arg t "$LOGS" '.moved[] | select(.tab_id == $t) | .new_tab_id' <<<"$R")
check "every reported new ID exists" '[ "$(jq -r ".moved[].new_tab_id" <<<"$R" | while read -r t; do hm list --json | jq -e --arg t "$t" "any(.[]; .tab_id == \$t)" >/dev/null || echo missing; done)" = "" ]'
check "Billing holds the 3 billing tabs" '[ "$(hm list -w Billing | grep -c "^w")" -eq 3 ]'
check "rename followed the moved tab" '[ "$(hm list --json | jq -r --arg t "$NEW_B2" ".[] | select(.tab_id == \$t) | .label")" = stripe-webhooks ]'
check "existing workspace matched case-insensitively" '[ "$(hm list --json | jq -r "[.[] | select(.label == \"meal-plan\")][0].workspace")" = Personal ]'
check "+Inbox forced a second Inbox" '[ "$(hm list --json | jq -r "[.[].workspace] | map(select(. == \"Inbox\")) | length")" -ge 2 ] && [ "$(herdr workspace list | jq "[.result.workspaces[] | select(.label == \"Inbox\")] | length")" -eq 2 ]'
check "2-pane split layout identical after move" '[ "$(layout "$NEW_LOGS")" = "$LOGS_LAYOUT" ]'
check "workspace renamed" '[ -n "$(wsid Ops)" ] && [ -z "$(wsid Infra)" ]'
check "agent identity survives the move" '[ "$(hm list --json | jq -r "[.[] | select(.title == \"Refactor invoice PDF generation\")][0].agent")" = claude ]'
check "old tab IDs are gone" '! echo "{\"move\": {\"Personal\": [\"$B1\"]}}" | hm apply >/dev/null 2>&1'

echo "== edge cases"
OUT=$(echo "{\"move\": {\"Inbox\": [\"$NEW_B2\"]}}" | hm apply 2>&1)
check "ambiguous label refused, suggests ID" 'grep -q "ambiguous" <<<"$OUT" && grep -q "use the workspace ID" <<<"$OUT"'
GARDEN=$(tid "Garden layout ideas")
OUT=$(echo "{\"move\": {\"Personal\": [\"$GARDEN\"]}}" | hm apply)
check "tab already there is skipped" 'grep -q "^skip $GARDEN: already in Personal" <<<"$OUT"'
OUT=$(echo "{\"move\": {\"Personal\": [\"$TF\"]}, \"rename_workspaces\": {\"Ops\": \"x\"}}" | hm apply 2>&1)
check "can't rename a workspace the plan empties" 'grep -q "emptied by this plan" <<<"$OUT"'
OUT=$(echo "{\"move\": {\"Personal\": [\"$TF\"]}}" | hm apply -n)
check "dry run warns the workspace will close" 'grep -q "warning: workspace .Ops. .* will be emptied and closed" <<<"$OUT"'
OUT=$(echo "{\"move\": {\"Personal\": [\"$TF\"]}}" | hm apply)
check "text report shows new IDs" 'grep -q "^moved $TF .terraform.: Ops -> Personal, now w[^ ]* in w" <<<"$OUT"'
check "emptied workspace was closed" '[ -z "$(wsid Ops)" ] && ! herdr workspace list | jq -e ".result.workspaces[] | select(.label == \"Ops\")" >/dev/null'
OUT=$(hm move "$(tid "Garden layout ideas")" --to billing)
check "plain 'move' subcommand still works" 'grep -q "^moved 1 tab(s)" <<<"$OUT" && [ "$(hm list -w Billing | grep -c "^w")" -eq 4 ]'
echo "== go / close / reopen"
snapf() { herdr api snapshot | jq -r ".result.snapshot.$1"; }
panes_of() { herdr api snapshot | jq -r --arg t "$1" '.result.snapshot.panes[] | select(.tab_id == $t) | .pane_id'; }
tab_index() { hm list --json | jq -r --arg t "$1" --arg w "$2" '[.[] | select(.workspace_id == $w) | .tab_id] | index($t)'; }
tab_focus() { herdr api snapshot | jq -c --arg t "$1" '.result.snapshot as $s | $s.layouts[] | select(.tab_id == $t) | {zoomed, i: ([.panes[].pane_id] | index($s.layouts[] | select(.tab_id == $t) | .focused_pane_id))}'; }

PRO=$(tid "Proration edge cases")
hm go --grep "proration edge" >/dev/null
check "go --grep switches to the matching tab" '[ "$(snapf focused_tab_id)" = "$PRO" ]'
LP2=$(panes_of "$NEW_LOGS" | sed -n 2p)
hm go "$LP2" >/dev/null
check "go <pane> focuses that exact pane" '[ "$(snapf focused_pane_id)" = "$LP2" ]'
hm go personal >/dev/null
check "go <workspace label> switches workspace" '[ "$(snapf focused_workspace_id)" = "$(wsid Personal)" ]'
check "go to an unknown target fails" '! hm go nope 2>/dev/null'

# The 2-pane logs tab: second pane runs a resumable Claude session, is focused and zoomed.
herdr pane report-agent-session "$LP2" --source herdr:claude --agent claude --agent-session-id e2e-sess-1 >/dev/null
herdr pane zoom "$LP2" --on >/dev/null
hm go "$PRO" >/dev/null
USER_PANE=$(snapf focused_pane_id)
LOGS_WS=$(hm list --json | jq -r --arg t "$NEW_LOGS" '.[] | select(.tab_id == $t) | .workspace_id')
LOGS_IDX=$(tab_index "$NEW_LOGS" "$LOGS_WS")
LOGS_FOCUS=$(tab_focus "$NEW_LOGS")
LOGS_LAYOUT=$(layout "$NEW_LOGS")
check "setup: logs tab is zoomed on its 2nd pane" '[ "$LOGS_FOCUS" = "{\"zoomed\":true,\"i\":1}" ]'

check "close without --yes off a terminal refuses" '! hm close "$NEW_LOGS" </dev/null 2>/dev/null && [ -n "$(hm list --json | jq -r --arg t "$NEW_LOGS" ".[] | select(.tab_id == \$t)")" ]'
check "close of an unknown tab fails" '! hm close -y w99:t99 2>/dev/null'
OWN_PANE=$(panes_of "$PRO" | head -1)
check "refuses to close the tab sheprd runs in" '! HERDR_PANE_ID=$OWN_PANE hm close -y "$PRO" 2>/dev/null && [ "$(tid "Proration edge cases")" = "$PRO" ]'
OUT=$(hm close -y "$NEW_LOGS")
check "close reports the resumable session" 'grep -q "^closed $NEW_LOGS .logs. (2 pane(s), 1 resumable agent session(s))" <<<"$OUT"'
check "closed tab is gone" '[ -z "$(tid "tail -f api.log")" ] && [ -z "$(panes_of "$NEW_LOGS")" ]'
check "reopen --list shows it" 'hm reopen --list | grep -q "^$NEW_LOGS	.*	2 pane(s)	logs$"'
OUT=$(hm reopen)
# (logs was its workspace's only tab, so that workspace was recreated, under a new ID)
REOPENED=$(hm list --json | jq -r '[.[] | select(.label == "logs")][0].tab_id')
LOGS_WS=$(hm list --json | jq -r '[.[] | select(.label == "logs")][0].workspace_id')
check "reopen reports the resumed session" 'grep -q "^reopened .logs. as $REOPENED in .*, resumed 1 agent session(s)$" <<<"$OUT"'
check "reopened in the same workspace and position" '[ "$(tab_index "$REOPENED" "$LOGS_WS")" = "$LOGS_IDX" ]'
check "reopened with the same split layout" '[ "$(layout "$REOPENED")" = "$LOGS_LAYOUT" ]'
check "reopened with the same focused, zoomed pane" '[ "$(tab_focus "$REOPENED")" = "$LOGS_FOCUS" ]'
check "your own focus didn't move" '[ "$(snapf focused_pane_id)" = "$USER_PANE" ]'
for _ in $(seq 50); do [ -s "$DEMO_HOME/claude-calls" ] && break; sleep 0.1; done
check "Claude session resumed in the right pane" 'grep -qx -- "--resume e2e-sess-1" "$DEMO_HOME/claude-calls" && [ "$(herdr pane read "$(panes_of "$REOPENED" | sed -n 2p)" | grep -c "claude --resume e2e-sess-1")" -ge 1 ]'
check "undo stack is empty again" 'hm reopen --list | grep -qx "no closed tabs" && ! hm reopen 2>/dev/null'

# Closing a workspace's only tab closes the workspace; reopen brings both back.
hm move "$PRO" --new Solo >/dev/null
SOLO_TAB=$(tid "Proration edge cases")
herdr tab rename "$SOLO_TAB" proration >/dev/null
ws_index() { herdr workspace list | jq -r --arg w "$1" '[.result.workspaces[].label] | index($w)'; }
SOLO_IDX=$(ws_index Solo)
hm close -y "$SOLO_TAB" >/dev/null
check "closing the only tab closes its workspace" '[ "$(ws_index Solo)" = null ]'
hm reopen >/dev/null
check "reopen recreates the workspace in place" '[ "$(ws_index Solo)" = "$SOLO_IDX" ]'
check "...with the tab and its label" '[ "$(hm list -w Solo | cut -f3 | tail -n +3)" = proration ]'
OUT=$(hm close -y "$(hm list --json | jq -r '.[] | select(.label == "proration") | .tab_id')"; hm close -y "$(tid "Plan meals for the week")"; hm reopen; hm reopen)
check "reopen is last-closed-first" '[ "$(grep -c "^reopened" <<<"$OUT")" -eq 2 ] && grep -A1 "^reopened .meal-plan." <<<"$OUT" | grep -q "^reopened .proration."'

check "closed stdout pipe exits cleanly" '"$BIN" list | head -1 >/dev/null; [ "${PIPESTATUS[0]}" -eq 0 ]'
ALIAS="$(dirname "$BIN")/sheprd"
check "sheprd alias lists the same tabs" '[ -x "$ALIAS" ] && diff <("$ALIAS" list) <(hm list) >/dev/null'
check "--skill prints the skill" 'hm --skill | head -3 | grep -q "^name: herdr-sheprd$"'

echo
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
