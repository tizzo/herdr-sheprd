# herdr-sheprd

**Move [herdr](https://herdr.dev) tabs between workspaces with a few keystrokes or a
drag of the mouse. Split layouts are rebuilt exactly and running agents keep
running.**

![herdrmgr demo: search tabs across workspaces, move them into new and existing workspaces](docs/demo.gif)

[![CI](https://github.com/tizzo/herdr-sheprd/actions/workflows/ci.yml/badge.svg)](https://github.com/tizzo/herdr-sheprd/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/tizzo/herdr-sheprd)](https://github.com/tizzo/herdr-sheprd/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

The installed binary is called **`herdrmgr`**.

---

## Why?

Running many coding agents in herdr fills a workspace with tabs quickly. You
then want to regroup them: billing work in one workspace, web app work in
another. **herdr has no "move this tab to that workspace" command.** Its
`tab.move` API only reorders tabs inside the same workspace.

You can do it by hand: read `herdr api snapshot`, find every pane in the tab,
work out the split tree, run `herdr pane move` once per pane with the right
`--split`, `--target-pane` and `--ratio`, and keep track of the pane IDs that
change along the way. herdrmgr does all of that for you.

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
- **Built for Claude and other AI agents.** `herdrmgr list` describes every
  tab in about 15 tokens per line. `herdrmgr apply` carries out a whole
  reorganization from one validated JSON plan. A bundled
  [skill](skills/herdrmgr/SKILL.md) teaches Claude Code the workflow.
- **Scriptable CLI.** `herdrmgr move <tabs…> --to <workspace>` works for
  keybindings and scripts.
- **Live view.** Refreshes every 3 seconds, so statuses stay current.

## Install

### Prebuilt binaries

Every [release](https://github.com/tizzo/herdr-sheprd/releases/latest) includes
binaries for:

| Platform | Asset |
| --- | --- |
| macOS (Apple Silicon) | `herdrmgr-aarch64-apple-darwin.tar.gz` |
| macOS (Intel) | `herdrmgr-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 (static, musl) | `herdrmgr-x86_64-unknown-linux-musl.tar.gz` |
| Linux arm64 (static, musl) | `herdrmgr-aarch64-unknown-linux-musl.tar.gz` |
| Windows x86_64 | `herdrmgr-x86_64-pc-windows-msvc.zip` |
| Windows arm64 | `herdrmgr-aarch64-pc-windows-msvc.zip` |

One-liner for macOS and Linux. Pick your target from the table above:

```sh
TARGET=aarch64-apple-darwin   # e.g. x86_64-unknown-linux-musl
curl -fsSL "https://github.com/tizzo/herdr-sheprd/releases/latest/download/herdrmgr-$TARGET.tar.gz" \
  | tar xz --strip-components=1 -C /usr/local/bin "herdrmgr-$TARGET/herdrmgr"
```

Each archive has a matching `.sha256` file if you want to verify the download.

> **macOS Gatekeeper:** if you download the archive with a browser, macOS may
> refuse to run the unsigned binary. Clear the quarantine flag with
> `xattr -d com.apple.quarantine /usr/local/bin/herdrmgr`. `curl` downloads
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

### Requirements

- A running herdr server, with the `herdr` CLI on your `PATH`. Inside a herdr
  pane, herdrmgr uses `$HERDR_BIN_PATH` and `$HERDR_SOCKET_PATH`
  automatically.
- Developed and tested against **herdr 0.9.5** (socket protocol 22).

## Quick start

From any herdr pane:

```sh
herdrmgr
```

1. Highlight a tab with `j`/`k` and press `space` to select it, or click it.
2. Press `m` and pick a destination workspace. To move it somewhere new, press
   `n` and type a name.
3. That's it. The tab, every pane in it, and the processes in those panes are
   now in the other workspace.

## Let Claude organize your tabs

Ask Claude Code something like *"organize my herdr tabs by project"* or *"move
everything about billing into its own workspace"*. With the skill installed,
Claude will:

1. Run `herdrmgr list` to see every tab. That's about 9 KB for 80 tabs, versus
   about 120 KB of raw `herdr api snapshot` JSON.
2. Propose a grouping, run `herdrmgr apply --dry-run`, and show you the result.
3. Once you approve, run `herdrmgr apply`. One command does every move, new
   workspace and rename, and the report gives each tab's new ID.

Install the skill for Claude Code:

```sh
mkdir -p ~/.claude/skills/herdrmgr
herdrmgr --skill > ~/.claude/skills/herdrmgr/SKILL.md
```

If you set `CLAUDE_CONFIG_DIR`, use `$CLAUDE_CONFIG_DIR/skills/herdrmgr`
instead. For other agents, put the output of `herdrmgr --skill` in their
instructions. Re-run the command after upgrading so the skill matches the
binary.

## TUI reference

### Keyboard

| Key | Action |
| --- | --- |
| `j`/`k`, `↑`/`↓` | Move the cursor (`J`/`K` page, `g`/`G` top/bottom) |
| `h`/`l`, `←`/`→`, `tab` | Switch between the workspaces and tabs lists |
| `space` | Select / unselect the tab under the cursor |
| `a` | Select all visible tabs (press again to unselect) |
| `/` | Search tabs in **all** workspaces (`enter` to keep, `esc` to clear) |
| `m` / `enter` | Move the selection (or the cursor tab) to a workspace |
| `n` | Move the selection into a **new** workspace |
| `c` | Create a workspace (selected tabs, if any, move into it) |
| `o` | Focus the cursor tab in herdr |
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
| Scroll wheel | Move the cursor in the list under the pointer |

While you drag, a chip follows the pointer and the drop target lights up.
Release anywhere else to cancel. Because herdrmgr captures the mouse, use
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
herdrmgr [--session <name>]                         # launch the TUI
herdrmgr [--session <name>] move [TABS]... (--to <workspace> | --new <name>)
herdrmgr [--session <name>] list [--workspace <w>] [--grep <text>] [--status <s>] [--json]
herdrmgr [--session <name>] apply [PLAN | -] [--dry-run] [--json]
herdrmgr --skill                                    # print the agent skill
```

`--to` accepts a workspace ID (`w5`) or label (`Personal`, case-insensitive).
With no tab IDs, `move` moves the tab you're running it from
(`$HERDR_TAB_ID`).

```sh
# Move two tabs into the "Personal" workspace
herdrmgr move w2:t13 w2:t2H --to Personal

# Move a tab into a brand-new workspace
herdrmgr move w2:t13 --new "Billing"

# Move *this* tab somewhere else (handy from a herdr keybinding)
herdrmgr move --to Infra

# Talk to a different herdr session
herdrmgr --session work
```

### `list`

```console
$ herdrmgr list --grep billing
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
  move: if the tab also moves, herdrmgr renames it in its new home.
- **`rename_workspaces`** maps a workspace ID or label to its new label.

```console
$ herdrmgr apply --dry-run plan.json
DRY RUN, nothing was changed. This is what would happen:
create workspace 'Billing'
move w1:t1 '1': Inbox -> Billing
…
warning: workspace 'Inbox' (w1) will be emptied and closed by herdr

$ herdrmgr apply plan.json        # or: cat plan.json | herdrmgr apply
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
- **Stops on failure.** If herdr fails partway, herdrmgr stops. The report
  shows everything done up to that point plus the error, and exits with
  status 1.

Find tab IDs with `herdrmgr list`.

## How it works

herdr can move single **panes** across workspaces (`herdr pane move`), so
herdrmgr builds a "move tab" out of pane moves:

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
  `"changed": false` and moves nothing. herdrmgr unzooms the tab first and
  re-zooms the same pane at the destination.
- **Pane IDs change** when a pane moves to another workspace (`w2:p5` → `w7:p1`).
  Agents keep running, but scripts that saved old pane IDs need to look them up
  again.
- **Numeric tab labels** like `3` are treated as herdr's auto-generated labels,
  so the tab is renumbered at its destination. Custom labels are kept.
- **Moved tabs go to the end** of the destination workspace's tab list.
- **Emptied workspaces close.** That's herdr's behaviour. The "Move to…" picker
  warns you first.
- **New workspaces** get herdr's default working directory (`new_cwd` in your
  herdr config).

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| `failed to run herdr` | Put `herdr` on your `PATH`, or set `HERDR_BIN_PATH=/path/to/herdr`. |
| Shows the wrong / an empty session | Outside herdr, pass `--session <name>`, or set `HERDR_SOCKET_PATH`. `herdr session list` shows them. |
| A move failed halfway | The error says how many tabs moved, and which tab was only partly moved. Moved tabs have new IDs, so check the result in herdr (or the TUI) and move what's left. |
| Anything else | Run with `HERDRMGR_DEBUG=1 herdrmgr move …`. Every herdr command and its JSON response is printed to stderr. |

## Development

```sh
cargo run            # TUI against your current herdr session
cargo test           # unit tests (layout reconstruction, plan validation)
cargo clippy --all-targets -- -D warnings
cargo build --release && tests/e2e.sh   # end-to-end tests against a real herdr
```

`tests/e2e.sh` needs `herdr` and `jq`. It starts a throwaway herdr server with
fake tabs and agents, then checks `list`, `apply` and `move` against it: 46
checks covering validation, dry runs, layouts, renames, closing workspaces and
more. Your own session is never touched.

To try moves without touching your real session, start a throwaway herdr
server and point herdrmgr at it:

```sh
docs/demo/start-server.sh scratch /tmp/scratch   # panes run a bare bash
DEMO_HOME=/tmp/scratch HERDR_DEMO_SESSION=scratch docs/demo/fixture.sh   # optional fake tabs
herdrmgr --session scratch
herdr session stop scratch && herdr session delete scratch
```

### Re-recording the demo GIF

The demo uses [VHS](https://github.com/charmbracelet/vhs) and a scripted herdr
session filled with fake data. It never shows your real tabs:

```sh
cargo build --release
docs/demo/start-server.sh hmdemo /tmp/demohome/.server
DEMO_HOME=/tmp/demohome docs/demo/fixture.sh
DEMO_HOME=/tmp/demohome HERDRMGR_BIN=$PWD/target/release/herdrmgr vhs docs/demo/demo.tape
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
