//! Moving a whole tab to another workspace.
//!
//! herdr has no "move tab to workspace" operation, only `pane move`. A tab is
//! moved by rebuilding its split tree from the snapshot layout, moving the
//! first pane into a fresh tab in the destination, then moving every other
//! pane in preorder, splitting the pane that currently occupies its region.
//! herdr closes the emptied source tab (and workspace) by itself.

use crate::herdr::{Herdr, Layout, LayoutPane, Rect, Snapshot};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Dest {
    Workspace(String),
    New(String),
}

#[derive(Debug)]
pub enum Node {
    Leaf(String),
    Split {
        dir: &'static str,
        ratio: f64,
        a: Box<Node>,
        b: Box<Node>,
    },
}

impl Node {
    fn first_leaf(&self) -> &str {
        match self {
            Node::Leaf(id) => id,
            Node::Split { a, .. } => a.first_leaf(),
        }
    }
}

/// Reconstruct the binary split tree from herdr's flat layout description.
pub fn build_tree(layout: &Layout) -> Node {
    let panes: Vec<&LayoutPane> = layout.panes.iter().collect();
    build(layout.area, &panes, layout)
}

fn build(r: Rect, panes: &[&LayoutPane], layout: &Layout) -> Node {
    if panes.len() == 1 {
        return Node::Leaf(panes[0].pane_id.clone());
    }
    let matched = layout.splits.iter().find(|s| s.rect == r);
    let mut dirs = vec!["right", "down"];
    if matched.is_some_and(|s| s.direction == "down") {
        dirs.reverse();
    }
    for dir in dirs {
        let hint = matched.filter(|s| s.direction == dir).map(|s| s.ratio);
        if let Some(b) = boundary(r, panes, dir, hint) {
            let (ra, rb, geo) = if dir == "right" {
                let w = b - r.x;
                (
                    Rect { width: w, ..r },
                    Rect {
                        x: b,
                        width: r.width - w,
                        ..r
                    },
                    w as f64 / r.width as f64,
                )
            } else {
                let h = b - r.y;
                (
                    Rect { height: h, ..r },
                    Rect {
                        y: b,
                        height: r.height - h,
                        ..r
                    },
                    h as f64 / r.height as f64,
                )
            };
            let (pa, pb): (Vec<&LayoutPane>, Vec<&LayoutPane>) =
                panes.iter().partition(|p| start(p.rect, dir) < b);
            return Node::Split {
                dir,
                ratio: hint.unwrap_or(geo),
                a: Box::new(build(ra, &pa, layout)),
                b: Box::new(build(rb, &pb, layout)),
            };
        }
    }
    // Unrecognisable geometry: degrade to an even chain rather than failing.
    let mut sorted = panes.to_vec();
    sorted.sort_by_key(|p| (p.rect.y, p.rect.x));
    let mut node = Node::Leaf(sorted.pop().unwrap().pane_id.clone());
    while let Some(p) = sorted.pop() {
        node = Node::Split {
            dir: "right",
            ratio: 0.5,
            a: Box::new(Node::Leaf(p.pane_id.clone())),
            b: Box::new(node),
        };
    }
    node
}

fn start(r: Rect, dir: &str) -> i64 {
    if dir == "right" { r.x } else { r.y }
}
fn end(r: Rect, dir: &str) -> i64 {
    if dir == "right" {
        r.x + r.width
    } else {
        r.y + r.height
    }
}

/// Find a cut line that cleanly separates the panes into two non-empty groups.
fn boundary(r: Rect, panes: &[&LayoutPane], dir: &str, ratio: Option<f64>) -> Option<i64> {
    let (rs, rlen) = if dir == "right" {
        (r.x, r.width)
    } else {
        (r.y, r.height)
    };
    let mut valid: Vec<i64> = panes
        .iter()
        .map(|p| start(p.rect, dir))
        .filter(|&c| c > rs)
        .filter(|&c| {
            let left = panes.iter().filter(|p| end(p.rect, dir) <= c).count();
            let right = panes.iter().filter(|p| start(p.rect, dir) >= c).count();
            left > 0 && right > 0 && left + right == panes.len()
        })
        .collect();
    valid.sort();
    valid.dedup();
    match ratio {
        Some(ratio) => {
            let target = rs as f64 + ratio * rlen as f64;
            valid.into_iter().min_by(|a, b| {
                (*a as f64 - target)
                    .abs()
                    .total_cmp(&(*b as f64 - target).abs())
            })
        }
        None => valid.into_iter().next(),
    }
}

/// Auto-generated tab labels are just their position; don't freeze those.
fn custom_label(label: &str) -> Option<&str> {
    let l = label.trim();
    (!l.is_empty() && !l.chars().all(|c| c.is_ascii_digit())).then_some(l)
}

fn moved_pane(r: &Value) -> Result<(String, String, String)> {
    if r["move_result"]["changed"] == Value::Bool(false) {
        bail!("herdr declined to move the pane (changed: false)");
    }
    let p = &r["move_result"]["pane"];
    let get = |k: &str| p[k].as_str().map(String::from);
    match (get("pane_id"), get("tab_id"), get("workspace_id")) {
        (Some(a), Some(b), Some(c)) => Ok((a, b, c)),
        _ => bail!("unexpected pane move response: {r}"),
    }
}

pub struct Moved {
    pub workspace_id: String,
    pub tab_id: String,
}

pub fn move_tab(h: &Herdr, snap: &Snapshot, tab_id: &str, dest: &Dest) -> Result<Moved> {
    let tab = snap
        .tab(tab_id)
        .with_context(|| format!("tab {tab_id} not found"))?;
    let tree = match snap.layout(tab_id) {
        Some(l) if !l.panes.is_empty() => build_tree(l),
        _ => {
            let panes: Vec<_> = snap.panes_in(tab_id).collect();
            match panes.as_slice() {
                [p] => Node::Leaf(p.pane_id.clone()),
                [] => bail!("tab {tab_id} has no panes"),
                _ => bail!("no layout for multi-pane tab {tab_id}"),
            }
        }
    };

    // herdr silently refuses to move panes out of a zoomed tab.
    if let Some(l) = snap.layout(tab_id).filter(|l| l.zoomed) {
        let zp = l.focused_pane_id.as_deref().unwrap_or(tree.first_leaf());
        h.call(&["pane", "zoom", zp, "--off"])
            .context("unzooming source tab")?;
    }

    let first = tree.first_leaf();
    let label = custom_label(&tab.label);
    let mut args = vec!["pane", "move", first];
    match dest {
        Dest::Workspace(ws) => {
            args.extend(["--new-tab", "--workspace", ws]);
            if let Some(l) = label {
                args.extend(["--label", l]);
            }
        }
        Dest::New(name) => {
            args.extend(["--new-workspace", "--label", name]);
            if let Some(l) = label {
                args.extend(["--tab-label", l]);
            }
        }
    }
    args.push("--no-focus");
    let (new_first, new_tab, new_ws) = moved_pane(&h.call(&args)?)?;

    let mut ids = HashMap::from([(first.to_string(), new_first.clone())]);
    place(h, &tree, &new_first, &new_tab, &mut ids)
        .with_context(|| format!("tab '{}' was only partially moved", tab.label))?;

    if let Some(l) = snap.layout(tab_id)
        && let Some(new_focus) = l.focused_pane_id.as_ref().and_then(|f| ids.get(f))
        && l.zoomed
    {
        let _ = h.call(&["pane", "zoom", new_focus, "--on"]);
    }
    Ok(Moved {
        workspace_id: new_ws,
        tab_id: new_tab,
    })
}

fn place(
    h: &Herdr,
    node: &Node,
    occupant: &str,
    tab: &str,
    ids: &mut HashMap<String, String>,
) -> Result<()> {
    if let Node::Split { dir, ratio, a, b } = node {
        let src = b.first_leaf();
        let ratio = format!("{:.4}", ratio.clamp(0.05, 0.95));
        let r = h.call(&[
            "pane",
            "move",
            src,
            "--tab",
            tab,
            "--split",
            dir,
            "--target-pane",
            occupant,
            "--ratio",
            &ratio,
            "--no-focus",
        ])?;
        let (new_b, _, _) = moved_pane(&r)?;
        ids.insert(src.to_string(), new_b.clone());
        place(h, a, occupant, tab, ids)?;
        place(h, b, &new_b, tab, ids)?;
    }
    Ok(())
}

/// Move several tabs; a new workspace is created once, then reused.
pub fn move_tabs(
    h: &Herdr,
    snap: &Snapshot,
    tab_ids: &[String],
    dest: &Dest,
) -> Result<(String, usize)> {
    let mut dest = dest.clone();
    let mut dest_ws = match &dest {
        Dest::Workspace(w) => w.clone(),
        Dest::New(_) => String::new(),
    };
    let mut n = 0;
    for id in tab_ids {
        if snap.tab(id).is_some_and(|t| t.workspace_id == dest_ws) {
            continue;
        }
        let moved = move_tab(h, snap, id, &dest)
            .with_context(|| format!("after moving {n} of {} tab(s)", tab_ids.len()))?;
        dest_ws = moved.workspace_id.clone();
        dest = Dest::Workspace(moved.workspace_id);
        n += 1;
    }
    Ok((dest_ws, n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr::Split;

    fn lp(id: &str, x: i64, y: i64, w: i64, h: i64) -> LayoutPane {
        LayoutPane {
            pane_id: id.into(),
            rect: Rect {
                x,
                y,
                width: w,
                height: h,
            },
        }
    }

    fn render(n: &Node) -> String {
        match n {
            Node::Leaf(id) => id.clone(),
            Node::Split { dir, ratio, a, b } => {
                format!("({} {dir}@{ratio:.2} {})", render(a), render(b))
            }
        }
    }

    #[test]
    fn rebuilds_nested_layout_from_real_snapshot() {
        // Taken from a live herdr 0.9.5 snapshot: A | (B / (C / D))
        let split = |d: &str, r: f64, x, y, w, h| Split {
            direction: d.into(),
            ratio: r,
            rect: Rect {
                x,
                y,
                width: w,
                height: h,
            },
        };
        let l = Layout {
            area: Rect {
                x: 0,
                y: 0,
                width: 114,
                height: 75,
            },
            panes: vec![
                lp("A", 0, 0, 57, 75),
                lp("B", 57, 0, 57, 24),
                lp("C", 57, 24, 57, 26),
                lp("D", 57, 50, 57, 25),
            ],
            splits: vec![
                split("right", 0.5028, 0, 0, 114, 75),
                split("down", 0.3208, 57, 0, 57, 75),
                split("down", 0.5, 57, 24, 57, 51),
            ],
            ..Default::default()
        };
        assert_eq!(
            render(&build_tree(&l)),
            "(A right@0.50 (B down@0.32 (C down@0.50 D)))"
        );
    }

    #[test]
    fn grid_without_split_metadata_falls_back_to_geometry() {
        let l = Layout {
            area: Rect {
                x: 0,
                y: 0,
                width: 100,
                height: 40,
            },
            panes: vec![
                lp("A", 0, 0, 50, 20),
                lp("B", 0, 20, 50, 20),
                lp("C", 50, 0, 50, 40),
            ],
            ..Default::default()
        };
        assert_eq!(render(&build_tree(&l)), "((A down@0.50 B) right@0.50 C)");
    }

    #[test]
    fn numeric_labels_are_not_custom() {
        assert_eq!(custom_label("4"), None);
        assert_eq!(custom_label("email"), Some("email"));
    }
}
