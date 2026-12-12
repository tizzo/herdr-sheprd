//! herdr-sheprd: move herdr tabs between workspaces. The binaries
//! `herdr-sheprd` and `sheprd` both call [`run`].

mod app;
mod herdr;
mod mover;
mod plan;
mod tabs;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use std::io::Read;

const SKILL: &str = include_str!("../skills/herdr-sheprd/SKILL.md");

/// Move herdr tabs between workspaces, keeping their split layouts.
///
/// Run with no command for the TUI. `list` and `apply` are built for scripts
/// and AI agents (see `herdr-sheprd --skill`).
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// herdr session to talk to (default: the one this shell runs in)
    #[arg(long, global = true)]
    session: Option<String>,
    /// Print the agent skill (instructions for Claude & other agents) and exit
    #[arg(long)]
    skill: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Move tabs without the TUI
    Move {
        /// Tab IDs (e.g. w2:t13). Defaults to the current tab ($HERDR_TAB_ID).
        tabs: Vec<String>,
        /// Destination workspace: ID (w5) or exact label
        #[arg(long, short, conflicts_with = "new")]
        to: Option<String>,
        /// Create a new workspace with this name as the destination
        #[arg(long, short)]
        new: Option<String>,
    },
    /// List tabs compactly: one line per tab, plus a workspace summary
    List {
        /// Only this workspace (ID or label)
        #[arg(long, short)]
        workspace: Option<String>,
        /// Case-insensitive substring match on label, title, cwd, workspace, agent
        #[arg(long, short)]
        grep: Option<String>,
        /// Only tabs with this agent status (working, blocked, done, idle, unknown)
        #[arg(long, short)]
        status: Option<String>,
        /// Emit JSON instead of the tab-separated table
        #[arg(long)]
        json: bool,
    },
    /// Apply a JSON reorganisation plan (moves, new workspaces, renames) in one go
    ///
    /// Plan: {"move": {"<workspace id | label | new name | +force-new>": ["w2:t1", ...]},
    ///        "rename": {"<tab id>": "label"}, "rename_workspaces": {"<id|label>": "label"}}
    ///
    /// The whole plan is validated first; if anything is wrong nothing changes.
    Apply {
        /// Plan file, or - for stdin (default)
        #[arg(default_value = "-")]
        plan: String,
        /// Show what would happen without changing anything
        #[arg(long, short = 'n')]
        dry_run: bool,
        /// Emit a JSON report (old -> new tab IDs, created workspaces, ...)
        #[arg(long)]
        json: bool,
    },
    /// Switch herdr to a tab, pane or workspace
    Go {
        /// Tab, pane or workspace ID (e.g. w2:t13, w2:p4B, w5), or a workspace label
        #[arg(required_unless_present = "grep", conflicts_with = "grep")]
        target: Option<String>,
        /// Go to the first tab matching this text (label, title, cwd, workspace, agent)
        #[arg(long, short)]
        grep: Option<String>,
    },
    /// Close tabs, ending their processes (undo with `reopen`)
    Close {
        /// Tab IDs (e.g. w2:t13)
        #[arg(required = true)]
        tabs: Vec<String>,
        /// Don't ask for confirmation (required when not run from a terminal)
        #[arg(long, short)]
        yes: bool,
    },
    /// Reopen the most recently closed tab: layout, cwds, label, position, focus,
    /// and Claude/Codex sessions resumed
    Reopen {
        /// List the closed tabs that can be reopened instead (newest first)
        #[arg(long)]
        list: bool,
    },
    /// Print the reconstructed split tree of every multi-pane tab (read-only)
    #[command(hide = true)]
    Tree,
}

/// Write to stdout, exiting quietly if the reader went away (`herdr-sheprd list | head`).
fn out(s: &str) {
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    if let Err(e) = o.write_all(s.as_bytes()).and_then(|_| o.flush()) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("error writing output: {e}");
        std::process::exit(1);
    }
}

pub fn run() -> Result<()> {
    let cli = Cli::parse();
    if cli.skill {
        out(SKILL);
        return Ok(());
    }
    let h = herdr::Herdr::new(cli.session);
    match cli.cmd {
        Some(Cmd::List {
            workspace,
            grep,
            status,
            json,
        }) => {
            let snap = h.snapshot()?;
            let rows = plan::rows(
                &snap,
                &plan::ListFilter {
                    workspace,
                    grep,
                    status,
                },
            )?;
            if json {
                out(&format!("{}\n", serde_json::to_string_pretty(&rows)?));
            } else {
                out(&plan::render_list(&snap, &rows));
            }
            Ok(())
        }
        Some(Cmd::Apply {
            plan: path,
            dry_run,
            json,
        }) => {
            let mut text = String::new();
            if path == "-" {
                std::io::stdin().read_to_string(&mut text)?;
            } else {
                text = std::fs::read_to_string(&path)
                    .map_err(|e| anyhow::anyhow!("reading {path}: {e}"))?;
            }
            let p: plan::Plan = serde_json::from_str(&text)
                .map_err(|e| anyhow::anyhow!("invalid plan JSON: {e}"))?;
            let snap = h.snapshot()?;
            let resolved = plan::resolve(&p, &snap)?;
            let report = plan::execute(&h, &snap, &resolved, dry_run);
            if json {
                out(&format!("{}\n", serde_json::to_string_pretty(&report)?));
            } else {
                out(&plan::render_report(&report));
            }
            if report.error.is_some() {
                std::process::exit(1);
            }
            Ok(())
        }
        None => {
            let app = app::App::new(h)?;
            let mut term = ratatui::init();
            crossterm::execute!(std::io::stdout(), crossterm::event::EnableMouseCapture)?;
            let res = app.run(&mut term);
            let _ = crossterm::execute!(std::io::stdout(), crossterm::event::DisableMouseCapture);
            ratatui::restore();
            res
        }
        Some(Cmd::Go { target, grep }) => {
            let snap = h.snapshot()?;
            let id = match (target, grep) {
                (_, Some(g)) => {
                    let rows = plan::rows(
                        &snap,
                        &plan::ListFilter {
                            grep: Some(g.clone()),
                            ..Default::default()
                        },
                    )?;
                    let Some(first) = rows.first() else {
                        bail!("no tab matches '{g}'");
                    };
                    if rows.len() > 1 {
                        eprintln!(
                            "{} tabs match '{g}'; going to the first (use an ID to pick another)",
                            rows.len()
                        );
                    }
                    first.tab_id.clone()
                }
                (Some(t), None) => match plan::resolve_workspace(&snap, &t)? {
                    Some(ws) if snap.tab(&t).is_none() && snap.pane(&t).is_none() => ws,
                    _ => t,
                },
                (None, None) => bail!("pass a target ID or --grep <text>"),
            };
            let tab = tabs::switch_to(&h, &snap, &id)?;
            let describe = match snap.tab(&tab) {
                Some(t) => format!(
                    "{tab} '{}' in {}",
                    t.label,
                    snap.workspace(&t.workspace_id)
                        .map_or(t.workspace_id.as_str(), |w| w.label.as_str())
                ),
                None => snap
                    .workspace(&tab)
                    .map_or(tab.clone(), |w| format!("workspace {} '{}'", tab, w.label)),
            };
            out(&format!("switched to {describe}\n"));
            Ok(())
        }
        Some(Cmd::Close { tabs: ids, yes }) => {
            use std::io::IsTerminal;
            let snap = h.snapshot()?;
            for id in &ids {
                if snap.tab(id).is_none() {
                    bail!("tab {id} not found (nothing was closed)");
                }
            }
            if !yes {
                if !std::io::stdin().is_terminal() {
                    bail!("refusing to close tabs without --yes when not run from a terminal");
                }
                for id in &ids {
                    let t = snap.tab(id).unwrap();
                    let agents: Vec<String> =
                        snap.panes_in(id).filter_map(|p| p.agent.clone()).collect();
                    eprintln!(
                        "  {id} '{}': {} pane(s){}",
                        t.label,
                        t.pane_count,
                        if agents.is_empty() {
                            String::new()
                        } else {
                            format!(", running {}", agents.join(", "))
                        }
                    );
                }
                eprint!("Close {} tab(s), ending their processes? [y/N] ", ids.len());
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer)?;
                if !matches!(answer.trim(), "y" | "Y" | "yes") {
                    out("nothing closed\n");
                    return Ok(());
                }
            }
            for id in &ids {
                let snap = h.snapshot()?;
                let c = tabs::close_tab(&h, &snap, id)?;
                out(&format!(
                    "closed {id} '{}' ({} pane(s){}); undo with: sheprd reopen\n",
                    c.label,
                    c.pane_count(),
                    if c.resume.is_empty() {
                        String::new()
                    } else {
                        format!(", {} resumable agent session(s)", c.resume.len())
                    }
                ));
            }
            Ok(())
        }
        Some(Cmd::Reopen { list }) => {
            if list {
                let all = tabs::closed(&h.session_key());
                if all.is_empty() {
                    out("no closed tabs\n");
                }
                for c in all.iter().rev() {
                    out(&format!(
                        "{}\t{}\t{} pane(s)\t{}\n",
                        c.tab_id,
                        c.workspace_label,
                        c.pane_count(),
                        c.label
                    ));
                }
                return Ok(());
            }
            let (c, r) = tabs::reopen_last(&h)?;
            out(&format!(
                "reopened '{}' as {} in {}{}\n",
                c.label,
                r.tab_id,
                c.workspace_label,
                if r.resumed > 0 {
                    format!(", resumed {} agent session(s)", r.resumed)
                } else {
                    String::new()
                }
            ));
            Ok(())
        }
        Some(Cmd::Tree) => {
            let snap = h.snapshot()?;
            for l in snap.layouts.iter().filter(|l| l.panes.len() > 1) {
                println!("{}  {:?}", l.tab_id, mover::build_tree(l));
            }
            Ok(())
        }
        Some(Cmd::Move { mut tabs, to, new }) => {
            let snap = h.snapshot()?;
            if tabs.is_empty() {
                match std::env::var("HERDR_TAB_ID") {
                    Ok(t) => tabs.push(t),
                    Err(_) => bail!("no tab IDs given and $HERDR_TAB_ID is not set"),
                }
            }
            let dest = match (to, new) {
                (_, Some(name)) => mover::Dest::New(name),
                (Some(t), None) => {
                    let ws = snap
                        .workspaces
                        .iter()
                        .find(|w| w.workspace_id == t)
                        .or_else(|| snap.workspaces.iter().find(|w| w.label == t))
                        .or_else(|| {
                            snap.workspaces
                                .iter()
                                .find(|w| w.label.eq_ignore_ascii_case(&t))
                        });
                    match ws {
                        Some(w) => mover::Dest::Workspace(w.workspace_id.clone()),
                        None => bail!("no workspace with id or label '{t}'"),
                    }
                }
                (None, None) => bail!("pass --to <workspace> or --new <name>"),
            };
            let (ws, n) = mover::move_tabs(&h, &snap, &tabs, &dest)?;
            out(&format!("moved {n} tab(s) to {ws}\n"));
            Ok(())
        }
    }
}
