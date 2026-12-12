#!/bin/bash
# Populate the "hmdemo" herdr session with fake-but-realistic data for the README recording.
# Usage: docs/demo/start-server.sh hmdemo /tmp/demohome/.server && DEMO_HOME=/tmp/demohome docs/demo/fixture.sh
# (HERDR_DEMO_SESSION picks another session name.)
H="${DEMO_HOME:?set DEMO_HOME}"; mkdir -p "$H"/code/{billing-api,web-app,infra} "$H"/notes
export HERDR_SOCKET_PATH="$HOME/.config/herdr/sessions/${HERDR_DEMO_SESSION:-hmdemo}/herdr.sock"; unset HERDR_PANE_ID HERDR_TAB_ID HERDR_WORKSPACE_ID HERDR_ENV
for w in $(herdr workspace list | jq -r '.result.workspaces[].workspace_id'); do herdr workspace close $w >/dev/null; done
fake() { # pane title state
  herdr pane run "$1" "printf '\\033]2;$2\\007'; sleep 999999" >/dev/null
  [ -n "$3" ] && herdr pane report-agent "$1" --source demo --agent claude --state "$3" >/dev/null
}
ws() { herdr workspace create --label "$1" --cwd "$2" --no-focus | jq -r '.result.workspace.workspace_id, .result.root_pane.pane_id, .result.tab.tab_id'; }
tab() { # ws label cwd title state
  local args=(--workspace "$1" --cwd "$3" --no-focus); [ -n "$2" ] && args+=(--label "$2")
  local p=$(herdr tab create "${args[@]}" | jq -r .result.root_pane.pane_id); fake "$p" "$4" "$5"; echo "$p"
}
read -r IN INP INT < <(ws Inbox $H/code/billing-api | xargs)
fake $INP "Refactor invoice PDF generation" working
tab $IN auth-tests $H/code/web-app "Fix flaky auth integration tests" idle >/dev/null
tab $IN "" $H/code/billing-api "Stripe webhook retries" blocked >/dev/null
DASH=$(tab $IN dashboard $H/code/web-app "Dashboard dark mode polish" working)
# A resumable Claude session, so closing and reopening the tab can resume it.
herdr pane report-agent-session "$DASH" --source herdr:claude --agent claude --agent-session-id demo-dashboard >/dev/null
tab $IN "" $H/code/billing-api "Proration edge cases" idle >/dev/null
tab $IN k8s $H/code/infra "Bump ingress-nginx chart" idle >/dev/null
tab $IN meal-plan $H/notes "Plan meals for the week" idle >/dev/null
tab $IN "" $H/notes "Draft Q1 roadmap" working >/dev/null
L=$(tab $IN logs $H/code/web-app "tail -f api.log" "")
L2=$(herdr pane split $L --direction right --ratio 0.5 --cwd $H/code/web-app --no-focus | jq -r .result.pane.pane_id); fake $L2 "npm run dev" ""
read -r PE PEP PET < <(ws Personal $H/notes | xargs); fake $PEP "Organize tax documents" idle
herdr tab rename $PET taxes >/dev/null
tab $PE garden $H/notes "Garden layout ideas" idle >/dev/null
read -r INF INFP INFT < <(ws Infra $H/code/infra | xargs); fake $INFP "terraform plan staging" working
herdr tab rename $INFT terraform >/dev/null
herdr workspace focus $IN >/dev/null; herdr tab focus $INT >/dev/null
