# herdr-sheprd

**Move [herdr](https://herdr.dev) tabs between workspaces with a few keystrokes or a
drag of the mouse. Split layouts are rebuilt exactly and running agents keep
running.**

![herdr-sheprd demo: search tabs across workspaces, move them into new and existing workspaces](docs/demo.gif)

[![CI](https://github.com/tizzo/herdr-sheprd/actions/workflows/ci.yml/badge.svg)](https://github.com/tizzo/herdr-sheprd/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/tizzo/herdr-sheprd)](https://github.com/tizzo/herdr-sheprd/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

The installed binary is called **`herdr-sheprd`**, with **`sheprd`** as a short
alias. Every command below works with either name.

---

## Why?

Running many coding agents in herdr fills a workspace with tabs quickly. You
then want to regroup them: billing work in one workspace, web app work in
another. **herdr has no "move this tab to that workspace" command.** Its
`tab.move` API only reorders tabs inside the same workspace.

You can do it by hand: read `herdr api snapshot`, find every pane in the tab,
work out the split tree, run `herdr pane move` once per pane with the right
`--split`, `--target-pane` and `--ratio`, and keep track of the pane IDs that
change along the way. herdr-sheprd does all of that for you.

## Features

- **Two-pane TUI.** Workspaces are on the left and their tabs on the right.
  Each tab shows its agent status (◐ working, ● blocked, ✓ done, ○ idle) and
  terminal title, so tabs with default numbered labels are still easy to tell
  apart.
- **Search across every workspace** (`/`). Matches tab labels, terminal titles,
  working directories and agent names. Select all the matches and move them in
  one go.
- **Multi-select** with `space` / `a` or by clicking.
- **Drag and drop.** Drag tabs onto a workspace, or onto **＋ New workspace**.
- **Exact layouts.** Multi-pane tabs are rebuilt with the same split
  directions and ratios. Zoomed tabs stay zoomed.
- **Safe moves.** Agents and processes keep running, because panes move and
  nothing restarts. You're warned when a move will empty (and close) a
  workspace.
- **Built for Claude and other AI agents.** `herdr-sheprd list` describes every
  tab in about 15 tokens per line. `herdr-sheprd apply` carries out a whole
  reorganization from one validated JSON plan. A bundled
  [skill](skills/herdr-sheprd/SKILL.md) teaches Claude Code the workflow.
- **Switch, close and undo.** Jump herdr to any tab from the TUI (`g`, or
  right-click → **Switch to**) or the shell (`sheprd go --grep billing`).
  Closing a tab asks first, and **undo** (`u` / `sheprd reopen`) brings it back
  where it was: layout, folders, label, focused pane, and Claude or Codex
  sessions resumed.
- **Scriptable CLI.** `herdr-sheprd move <tabs…> --to <workspace>` works for
  keybindings and scripts.
- **Live view.** Refreshes every 3 seconds, so statuses stay current.

## Install

### Prebuilt binaries

Every [release](https://github.com/tizzo/herdr-sheprd/releases/latest) includes
binaries for:

| Platform | Asset |
| --- | --- |
| macOS (Apple Silicon) | `herdr-sheprd-aarch64-apple-darwin.tar.gz` |
| macOS (Intel) | `herdr-sheprd-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 (static, musl) | `herdr-sheprd-x86_64-unknown-linux-musl.tar.gz` |
| Linux arm64 (static, musl) | `herdr-sheprd-aarch64-unknown-linux-musl.tar.gz` |
| Windows x86_64 | `herdr-sheprd-x86_64-pc-windows-msvc.zip` |
| Windows arm64 | `herdr-sheprd-aarch64-pc-windows-msvc.zip` |

One-liner for macOS and Linux. Pick your target from the table above:

```sh
TARGET=aarch64-apple-darwin   # e.g. x86_64-unknown-linux-musl
curl -fsSL "https://github.com/tizzo/herdr-sheprd/releases/latest/download/herdr-sheprd-$TARGET.tar.gz" \
  | tar xz --strip-components=1 -C /usr/local/bin \
      "herdr-sheprd-$TARGET/herdr-sheprd" "herdr-sheprd-$TARGET/sheprd"
```

Each archive has a matching `.sha256` file if you want to verify the download.

> **macOS Gatekeeper:** if you download the archive with a browser, macOS may
> refuse to run the unsigned binary. Clear the quarantine flag with
> `xattr -d com.apple.quarantine /usr/local/bin/herdr-sheprd /usr/local/bin/sheprd`. `curl` downloads
> aren't quarantined.

### With Cargo

```sh
cargo install --git https://github.com/tizzo/herdr-sheprd
```

### From source

```sh
git clone https://github.com/tizzo/herdr-sheprd && cd herdr-sheprd
cargo install --path .
```

### Upgrading from `herdrmgr`

Before 0.3.0 the binary was called `herdrmgr`. Remove the old one with
`cargo uninstall herdrmgr` (or delete it from wherever you unpacked it), and
reinstall the skill under its new name (see below), removing
`~/.claude/skills/herdrmgr`.

### Requirements

- A running herdr server, with the `herdr` CLI on your `PATH`. Inside a herdr
  pane, herdr-sheprd uses `$HERDR_BIN_PATH` and `$HERDR_SOCKET_PATH`
  automatically.
- Developed and tested against **herdr 0.9.5** (socket protocol 22).

## Quick start

From any herdr pane:

```sh
sheprd        # or: herdr-sheprd
```

1. Highlight a tab with `j`/`k` and press `space` to select it, or click it.
2. Press `m` and pick a destination workspace (`/` fuzzy-filters the list). To
   move it somewhere new, press `n` and type a name.
3. That's it. The tab, every pane in it, and the processes in those panes are
   now in the other workspace.

## Let Claude organize your tabs

Ask Claude Code something like *"organize my herdr tabs by project"* or *"move
everything about billing into its own workspace"*. With the skill installed,
Claude will:

1. Run `herdr-sheprd list` to see every tab. That's about 9 KB for 80 tabs, versus
   about 120 KB of raw `herdr api snapshot` JSON.
2. Propose a grouping, run `herdr-sheprd apply --dry-run`, and show you the result.
3. Once you approve, run `herdr-sheprd apply`. One command does every move, new
   workspace and rename, and the report gives each tab's new ID.

Install the skill for Claude Code:

```sh
mkdir -p ~/.claude/skills/herdr-sheprd
herdr-sheprd --skill > ~/.claude/skills/herdr-sheprd/SKILL.md
```

If you set `CLAUDE_CONFIG_DIR`, use `$CLAUDE_CONFIG_DIR/skills/herdr-sheprd`
instead. For other agents, put the output of `herdr-sheprd --skill` in their
instructions. Re-run the command after upgrading so the skill matches the
binary.

## TUI reference

### Keyboard

| Key | Action |
| --- | --- |
| `j`/`k`, `↑`/`↓` | Move the cursor (`J`/`K` page, `Home`/`End` or `G` top/bottom) |
| `h`/`l`, `←`/`→`, `tab` | Switch between the workspaces and tabs lists |
| `space` | Select / unselect the tab under the cursor |
| `a` | Select all visible tabs (press again to unselect) |
| `/` | Search tabs in **all** workspaces (`enter` to keep, `esc` to clear) |
| `m` / `enter` | Move the selection (or the cursor tab) to a workspace. In the picker, `j`/`k` or `↑`/`↓` to choose, `/` to fuzzy-filter, `n` for a new workspace, `esc` clears the filter then cancels |
| `n` | Move the selection into a **new** workspace |
| `c` | Create a workspace (selected tabs, if any, move into it) |
| `g` / `o` | **Switch to** the cursor tab in herdr. sheprd stays open in its own tab |
| `x` / `delete` | **Close** the cursor tab (asks first) |
| `u` | **Undo** the last close: reopen the tab |
| `.` / `menu` key | Open the tab menu (same as right-click) |
| `r` | Refresh now |
| `esc` | Clear the search, then the selection |
| `?` | Help |
| `q`, `/exit`, `ctrl+c` | Quit |

### Mouse

| Gesture | Action |
| --- | --- |
| Click a tab | Select / unselect it |
| Click a workspace | Show its tabs |
| Drag a tab onto a workspace | Move it there. If the grabbed tab is selected, the whole selection moves |
| Drag onto **＋ New workspace** | Name a new workspace and move the tab(s) into it |
| Click **＋ New workspace** | Create a workspace. Selected tabs, if any, move into it |
| Click in the "Move to…" picker | Move to that workspace |
| Right-click a tab | Tab menu: **Switch to**, **Move to…**, **Close…** |
| Click **Close** / **Cancel** | Answer the close dialog |
| Scroll wheel | Move the cursor in the list under the pointer |

While you drag, a chip follows the pointer and the drop target lights up.
Release anywhere else to cancel. Because herdr-sheprd captures the mouse, use
**shift-drag** (option-drag in some terminals) to select text while it's open.

### What's on screen

- **Workspaces panel:** workspace status, name and tab count. `●N` in magenta
  means N tabs in that workspace are selected.
- **Tabs panel:** a selection marker (◉/○), status, label, `[N]` for tabs with
  N panes, and the terminal title in grey. During a search, each tab is
  prefixed with `Workspace ›`.
- **Panes panel:** for the highlighted tab, each pane's agent, status, working
  directory, title and pane ID.
- **Status line:** key hints, or the result of the last action ("Moved 3 tabs →
  Billing").

## CLI reference

```text
herdr-sheprd [--session <name>]                         # launch the TUI
herdr-sheprd [--session <name>] move [TABS]... (--to <workspace> | --new <name>)
herdr-sheprd [--session <name>] list [--workspace <w>] [--grep <text>] [--status <s>] [--json]
herdr-sheprd [--session <name>] apply [PLAN | -] [--dry-run] [--json]
herdr-sheprd [--session <name>] go (<tab | pane | workspace> | --grep <text>)
herdr-sheprd [--session <name>] close <TABS>... [--yes]
herdr-sheprd [--session <name>] reopen [--list]
herdr-sheprd --skill                                    # print the agent skill
```

`--to` accepts a workspace ID (`w5`) or label (`Personal`, case-insensitive).
With no tab IDs, `move` moves the tab you're running it from
(`$HERDR_TAB_ID`).

```sh
# Move two tabs into the "Personal" workspace
herdr-sheprd move w2:t13 w2:t2H --to Personal

# Move a tab into a brand-new workspace
herdr-sheprd move w2:t13 --new "Billing"

# Move *this* tab somewhere else (handy from a herdr keybinding)
herdr-sheprd move --to Infra

# Talk to a different herdr session
herdr-sheprd --session work
```

### `list`

```console
$ herdr-sheprd list --grep billing
# workspaces: w1=Inbox(9) w2=Personal(2) w3=Infra(1)
TAB	WORKSPACE	LABEL	STATUS	PANES	TITLE	CWD
w1:t1	Inbox	1	working	1	Refactor invoice PDF generation	~/code/billing-api
w1:t3	Inbox	3	blocked	1	Stripe webhook retries	~/code/billing-api
w1:t5	Inbox	5	idle	1	Proration edge cases	~/code/billing-api
```

- The output is tab-separated, so `cut -f1` gives you just the IDs.
- When run inside herdr, the tab you're in is marked `*`.
- Filters: `--workspace` (ID or label), `--grep` (matches label, title,
  folder, workspace or agent), and `--status` (`working`, `blocked`, `done`,
  `idle` or `unknown`).
- `--json` prints the same rows as objects, plus `workspace_id`, `agent` and
  `current`.

### `apply`

`apply` carries out a whole reorganization from one JSON plan, read from a
file or from stdin:

```json
{
  "move": {
    "Billing":  ["w1:t1", "w1:t3", "w1:t5"],
    "personal": ["w1:t7"],
    "+Inbox":   ["w1:t9"]
  },
  "rename": { "w1:t3": "stripe-webhooks" },
  "rename_workspaces": { "Infra": "Ops" }
}
```

- **`move`** maps a destination to a list of tab IDs. The destination can be a
  workspace ID, an existing label (case-insensitive), or a new name, which
  creates that workspace. Prefix the name with `+` to always create a new
  workspace, even if one with that label exists. Tabs already in their
  destination are skipped.
- **`rename`** maps a tab ID to its new label. Use the tab IDs from before the
  move: if the tab also moves, herdr-sheprd renames it in its new home.
- **`rename_workspaces`** maps a workspace ID or label to its new label.

```console
$ herdr-sheprd apply --dry-run plan.json
DRY RUN, nothing was changed. This is what would happen:
create workspace 'Billing'
move w1:t1 '1': Inbox -> Billing
…
warning: workspace 'Inbox' (w1) will be emptied and closed by herdr

$ herdr-sheprd apply plan.json        # or: cat plan.json | herdr-sheprd apply
created workspace 'Billing' (w4)
moved w1:t1 '1': Inbox -> Billing, now w4:t1 in w4
…
```

- **Checked first.** Every tab and workspace in the plan is checked against
  one snapshot before anything happens. If any part is wrong (an unknown tab,
  a tab listed twice, an ambiguous label, an empty name, or renaming a
  workspace the plan empties), nothing changes, and every problem is listed at
  once.
- **New IDs.** Moved tabs get new IDs, which the report shows. `--json`
  returns the old ID, new ID and workspace for each move, plus created
  workspaces, renames, skips and warnings.
- **Stops on failure.** If herdr fails partway, herdr-sheprd stops. The report
  shows everything done up to that point plus the error, and exits with
  status 1.

Find tab IDs with `herdr-sheprd list`.

### `go`

Switches herdr's view to a tab, a specific pane, or a workspace. Takes an ID
(`w2:t13`, `w2:p4B`, `w5`), a workspace label, or `--grep <text>` for the first
tab whose label, title, folder, workspace or agent matches.

```console
$ sheprd go --grep "stripe webhook"
switched to w5:t2 'stripe-webhooks' in Billing
```

### `close` and `reopen`

`close` ends every process in the tab, so it asks first (`--yes` skips the
question, and is required when there's no terminal to ask on). Before closing,
sheprd records what it needs to rebuild the tab, and `reopen` puts it back:

- the same **split layout** (directions and ratios), each pane's **folder** and
  pane name,
- the same **label** and **position** in the same workspace. If it was the
  workspace's last tab, herdr closed the workspace too, so it's recreated with
  its name and position,
- the **focused pane** (and zoom) inside the tab,
- **agent sessions**: panes running Claude Code or Codex restart with
  `claude --resume <id>` / `codex resume <id>`.

Other programs don't come back (shells start fresh in the right folder), and
terminal titles return once the programs set them again. Reopening doesn't move
your view. Closed tabs are remembered per herdr session, newest last (up to
20), in `~/.local/state/herdr-sheprd/closed-tabs.json`, so undo works across
sheprd restarts and between the TUI and the CLI.

```console
$ sheprd close w2:t3Z
  w2:t3Z 'notion': 1 pane(s), running claude
Close 1 tab(s), ending their processes? [y/N] y
closed w2:t3Z 'notion' (1 pane(s), 1 resumable agent session(s)); undo with: sheprd reopen
$ sheprd reopen
reopened 'notion' as w2:t41 in Assistant, resumed 1 agent session(s)
```

## How it works

herdr can move single **panes** across workspaces (`herdr pane move`), so
herdr-sheprd builds a "move tab" out of pane moves:

1. It reads the tab's layout from `herdr api snapshot`. Each pane comes as a
   rectangle and each split as a direction, ratio and rectangle.
2. It rebuilds the **binary split tree** from that flat geometry. At each
   region it finds the cut line that cleanly separates the panes, using the
   recorded split to choose direction and ratio.
3. It moves the tree's first pane into a fresh tab in the destination
   (`--new-tab --workspace …` or `--new-workspace`), keeping the tab's label.
4. It walks the tree in preorder. For each split it moves the first pane of
   the second child next to the pane currently filling that region, using the
   original `--split` direction and `--ratio`. The result is the same layout,
   cell for cell.
5. herdr closes the emptied source tab, and the source workspace if that was
   its last tab.

## Good to know

- **Zoomed tabs:** herdr ignores `pane move` on a zoomed tab. It returns
  `"changed": false` and moves nothing. herdr-sheprd unzooms the tab first and
  re-zooms the same pane at the destination.
- **Pane IDs change** when a pane moves to another workspace (`w2:p5` → `w7:p1`).
  Agents keep running, but scripts that saved old pane IDs need to look them up
  again.
- **Numeric tab labels** like `3` are treated as herdr's auto-generated labels,
  so the tab is renumbered at its destination. Custom labels are kept.
- **Moved tabs go to the end** of the destination workspace's tab list.
- **Emptied workspaces close.** That's herdr's behaviour. The "Move to…" picker
  warns you first.
- **Switching (and restoring a pane's focus) talks to herdr's socket
  directly**, because the `herdr` CLI can't focus a pane by ID or rebuild a
  layout. That needs macOS or Linux, which is where herdr runs anyway.
- **New workspaces** get herdr's default working directory (`new_cwd` in your
  herdr config).

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| `failed to run herdr` | Put `herdr` on your `PATH`, or set `HERDR_BIN_PATH=/path/to/herdr`. |
| Shows the wrong / an empty session | Outside herdr, pass `--session <name>`, or set `HERDR_SOCKET_PATH`. `herdr session list` shows them. |
| A move failed halfway | The error says how many tabs moved, and which tab was only partly moved. Moved tabs have new IDs, so check the result in herdr (or the TUI) and move what's left. |
| `reopen` says "no closed tabs" | Undo history is per herdr session. Outside herdr, pass the same `--session` you closed it with. |
| Anything else | Run with `HERDR_SHEPRD_DEBUG=1 herdr-sheprd move …`. Every herdr command and its JSON response is printed to stderr. |

## Development

```sh
cargo run            # TUI against your current herdr session
cargo test           # unit tests (layout reconstruction, plan validation)
cargo clippy --all-targets -- -D warnings
cargo build --release && tests/e2e.sh   # end-to-end tests against a real herdr
```

`tests/e2e.sh` needs `herdr` and `jq`. It starts a throwaway herdr server with
fake tabs and agents (and a fake `claude`), then checks `list`, `apply`,
`move`, `go`, `close` and `reopen` against it: 69 checks covering validation,
dry runs, layouts, renames, closing workspaces, restoring closed tabs and more.
Your own session is never touched.

To try moves without touching your real session, start a throwaway herdr
server and point herdr-sheprd at it:

```sh
docs/demo/start-server.sh scratch /tmp/scratch   # panes run a bare bash
DEMO_HOME=/tmp/scratch HERDR_DEMO_SESSION=scratch docs/demo/fixture.sh   # optional fake tabs
herdr-sheprd --session scratch
herdr session stop scratch && herdr session delete scratch
```

### Re-recording the demo GIF

The demo uses [VHS](https://github.com/charmbracelet/vhs) and a scripted herdr
session filled with fake data. It never shows your real tabs:

```sh
cargo build --release
PATH=$PWD/docs/demo/bin:$PATH docs/demo/start-server.sh hmdemo /tmp/demohome/.server   # with a stand-in `claude`
DEMO_HOME=/tmp/demohome docs/demo/fixture.sh
DEMO_HOME=/tmp/demohome HERDR_SHEPRD_BIN=$PWD/target/release/sheprd vhs docs/demo/demo.tape
herdr session stop hmdemo && herdr session delete hmdemo
```

### Releasing

Bump `version` in `Cargo.toml`, commit, then tag and push:

```sh
git tag v0.2.0 && git push origin v0.2.0
```

The [Release workflow](.github/workflows/release.yml) builds all six targets,
packages them with `README.md` and `LICENSE`, and publishes a GitHub release
with checksums and generated notes. You can rebuild an existing tag from the
Actions tab with **Run workflow**.

## License

[MIT](LICENSE)
