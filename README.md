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

Find tab IDs with `herdr tab list` or `herdr api snapshot | jq '.result.snapshot.tabs'`.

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
cargo test           # layout-reconstruction unit tests
cargo clippy --all-targets -- -D warnings
```

To try moves without touching your real session, start a throwaway herdr
server and point herdrmgr at it:

```sh
herdr --session scratch server &
herdrmgr --session scratch
herdr session stop scratch && herdr session delete scratch
```

### Re-recording the demo GIF

The demo uses [VHS](https://github.com/charmbracelet/vhs) and a scripted herdr
session filled with fake data. It never shows your real tabs:

```sh
cargo build --release
herdr --session hmdemo server &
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
