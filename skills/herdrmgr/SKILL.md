---
name: herdrmgr
description: List, organize and move herdr tabs between workspaces with the herdrmgr CLI. Use when the user asks to organize, tidy, group, sort, move or rename herdr tabs or workspaces, or asks what tabs or agents are open in herdr.
---

# Organizing herdr tabs with herdrmgr

herdr has no built-in way to move a tab to another workspace. `herdrmgr` adds
one: it moves every pane of the tab and rebuilds the exact split layout.
Agents and processes in the panes keep running. Don't run `herdr pane move`
yourself. `herdrmgr apply` handles layouts, zoomed tabs and changed IDs.

## 1. Look: `herdrmgr list`

```sh
herdrmgr list                      # every tab, one line each (cheap: ~15 tokens/tab)
herdrmgr list --grep billing       # label/title/cwd/workspace/agent substring
herdrmgr list -w Inbox -s working  # one workspace / one agent status
herdrmgr list --json               # same rows as JSON
```

Output is tab-separated, with a workspace summary first:

```
# workspaces: w2=Inbox(9) w5=Personal(2)
# you are in tab w2:t4 (marked *)
TAB	WORKSPACE	LABEL	STATUS	PANES	TITLE	CWD
w2:t1	Inbox	1	working	1	Refactor invoice PDF generation	~/code/billing-api
*w2:t4	Inbox	auth-tests	idle	1	Fix flaky auth tests	~/code/web-app
```

- The tab you're running in is marked `*`. Drop the `*` when you use the ID.
- Numeric labels (`1`, `4`) are herdr's defaults. TITLE and CWD tell you what a
  tab is actually doing, so group by those.
- STATUS is the agent state: working, blocked, done, idle or unknown.

## 2. Plan, show, apply: `herdrmgr apply`

Write a plan as JSON. Every key is optional:

```json
{
  "move": {
    "Billing":  ["w2:t1", "w2:t3"],
    "Personal": ["w2:t7"],
    "+Inbox":   ["w2:t9"]
  },
  "rename": { "w2:t3": "stripe-webhooks" },
  "rename_workspaces": { "w5": "Home" }
}
```

- A `move` key is a workspace **ID**, an **existing label** (case-insensitive),
  or the name of a **new** workspace to create. Prefix a name with `+` to always
  create a new workspace, even if one with that label exists.
- `rename` keys are the tab IDs from `list`, the same ones you used in `move`.
  herdrmgr maps them to the new IDs itself.
- Tabs move to the end of the destination workspace. A tab that's already
  there is skipped.

Always dry-run first, then apply:

```sh
herdrmgr apply --dry-run plan.json   # validates everything, changes nothing
herdrmgr apply plan.json             # or pipe: echo '{...}' | herdrmgr apply
herdrmgr apply --json plan.json      # machine-readable report
```

- The whole plan is validated before anything changes: unknown tabs, a tab
  listed twice, ambiguous labels, empty names. If anything is invalid, nothing
  is touched, and every problem is listed so you can fix them all at once.
- The report gives each moved tab's **new tab ID**. Old IDs stop working after
  a move, so run `herdrmgr list` again before planning more changes.
- If a step fails partway, the report says what was done before the error.
  Run `list` again and continue from there.

## Rules of thumb

- **Ask before reorganizing.** Show the user the dry-run output and get a yes
  before running `apply` without `--dry-run`, unless they've already told you
  exactly what to move.
- Only move tabs the user's request covers. Leave the others alone.
- A workspace whose tabs all move out is **closed by herdr**. The dry run warns
  about this, so say it to the user plainly. You can't rename a workspace that
  the plan empties.
- Moving the tab you're running in (`*`) is safe: your process moves with it.
  Your `$HERDR_TAB_ID` still resolves afterwards, but use the new ID from the
  report in plans.
- Good groupings come from the CWD (project) and TITLE (task). Propose names
  the user would recognize, e.g. the repo or project name.
- For a single quick move: `herdrmgr move <tab-id>... --to <workspace>` or
  `--new <name>`.
- Other herdr sessions: add `--session <name>`. Debugging: `HERDRMGR_DEBUG=1`
  prints every herdr call.
