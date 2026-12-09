mod app;
mod herdr;
mod mover;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

/// Move herdr tabs between workspaces, keeping their split layouts.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// herdr session to talk to (default: the one this shell runs in)
    #[arg(long, global = true)]
    session: Option<String>,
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
    /// Print the reconstructed split tree of every multi-pane tab (read-only)
    #[command(hide = true)]
    Tree,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let h = herdr::Herdr::new(cli.session);
    match cli.cmd {
        None => {
            let app = app::App::new(h)?;
            let mut term = ratatui::init();
            crossterm::execute!(std::io::stdout(), crossterm::event::EnableMouseCapture)?;
            let res = app.run(&mut term);
            let _ = crossterm::execute!(std::io::stdout(), crossterm::event::DisableMouseCapture);
            ratatui::restore();
            res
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
            println!("moved {n} tab(s) to {ws}");
            Ok(())
        }
    }
}
