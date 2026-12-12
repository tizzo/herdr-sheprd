//! Switching to, closing and reopening tabs.
//!
//! Closing a tab ends the processes in it, so before closing we record what
//! is needed to bring it back: the split layout (with each pane's cwd), the
//! tab label and position, the workspace (which herdr closes along with its
//! last tab), which pane was focused or zoomed, and any agent session that can
//! be resumed (Claude, Codex). Records go on a small undo stack on disk, so
//! "reopen" works from the TUI and the CLI, even after sheprd restarts.

use crate::herdr::{Herdr, Pane, Snapshot};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

const MAX_UNDO: usize = 20;

/// Everything needed to rebuild a closed tab.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosedTab {
    /// herdr session this came from (see `Herdr::session_key`).
    pub session: String,
    pub tab_id: String,
    /// Label as shown (may be herdr's automatic number).
    pub label: String,
    /// Label to restore; `None` lets herdr number the tab.
    pub custom_label: Option<String>,
    pub workspace_id: String,
    pub workspace_label: String,
    pub workspace_index: usize,
    pub tab_index: usize,
    /// The workspace held only this tab, so herdr closed it too.
    pub workspace_closed: bool,
    /// herdr `layout.export` tree with pane IDs removed.
    pub root: Value,
    /// Preorder leaf index of the tab's focused pane.
    pub focused_leaf: Option<usize>,
    pub zoomed: bool,
    /// (preorder leaf index, shell command) to resume agent sessions.
    pub resume: Vec<(usize, String)>,
}

impl ClosedTab {
    pub fn pane_count(&self) -> usize {
        leaves(&self.root).len()
    }
}

/// Pane IDs of a layout tree, in preorder.
fn leaves(node: &Value) -> Vec<Option<String>> {
    match node["type"].as_str() {
        Some("split") => {
            let mut v = leaves(&node["first"]);
            v.extend(leaves(&node["second"]));
            v
        }
        _ => vec![node["pane_id"].as_str().map(String::from)],
    }
}

fn strip_pane_ids(node: &mut Value) {
    if let Some(o) = node.as_object_mut() {
        o.remove("pane_id");
        for k in ["first", "second"] {
            if let Some(child) = o.get_mut(k) {
                strip_pane_ids(child);
            }
        }
    }
}

/// The shell command that resumes this pane's agent session, if we know one.
pub fn resume_command(p: &Pane) -> Option<String> {
    let s = p.agent_session.as_ref()?;
    let safe = !s.value.is_empty()
        && s.value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if s.kind != "id" || !safe {
        return None;
    }
    match s.agent.as_str() {
        "claude" => Some(format!("claude --resume {}", s.value)),
        "codex" => Some(format!("codex resume {}", s.value)),
        _ => None,
    }
}

/// Auto-generated tab labels are just their position; don't freeze those.
fn custom_label(label: &str) -> Option<String> {
    let l = label.trim();
    (!l.is_empty() && !l.chars().all(|c| c.is_ascii_digit())).then(|| l.to_string())
}

/// The tab this sheprd process runs in, if it runs inside herdr.
pub fn own_tab(snap: &Snapshot) -> Option<String> {
    let pane = std::env::var("HERDR_PANE_ID").ok()?;
    snap.pane(&pane).map(|p| p.tab_id.clone())
}

/// Record a tab, then close it (ending its processes).
pub fn close_tab(h: &Herdr, snap: &Snapshot, tab_id: &str) -> Result<ClosedTab> {
    let tab = snap
        .tab(tab_id)
        .with_context(|| format!("tab {tab_id} not found"))?;
    if own_tab(snap).as_deref() == Some(tab_id) {
        bail!("tab {tab_id} is the one sheprd is running in");
    }
    let ws = &tab.workspace_id;
    let workspace = snap
        .workspace(ws)
        .with_context(|| format!("workspace {ws} not found"))?;
    let exported = h.rpc("layout.export", json!({ "tab_id": tab_id }))?;
    let layout = &exported["layout"];
    let mut root = layout["root"].clone();
    if root.is_null() {
        bail!("herdr returned no layout for {tab_id}");
    }
    let ids = leaves(&root);
    let index_of = |pane: &str| ids.iter().position(|p| p.as_deref() == Some(pane));
    let focused_leaf = layout["focused_pane_id"].as_str().and_then(index_of);
    let resume = snap
        .panes_in(tab_id)
        .filter_map(|p| Some((index_of(&p.pane_id)?, resume_command(p)?)))
        .collect();
    strip_pane_ids(&mut root);

    let record = ClosedTab {
        session: h.session_key(),
        tab_id: tab_id.to_string(),
        label: tab.label.clone(),
        custom_label: custom_label(&tab.label),
        workspace_id: ws.clone(),
        workspace_label: workspace.label.clone(),
        workspace_index: snap
            .workspaces
            .iter()
            .position(|w| &w.workspace_id == ws)
            .unwrap_or(0),
        tab_index: snap
            .tabs_in(ws)
            .position(|t| t.tab_id == tab_id)
            .unwrap_or(0),
        workspace_closed: snap.tabs_in(ws).count() == 1,
        root,
        focused_leaf,
        zoomed: layout["zoomed"].as_bool().unwrap_or(false),
        resume,
    };
    // Save first: if closing fails we have a harmless extra record, never a lost tab.
    push(&record)?;
    if let Err(e) = h.call(&["tab", "close", tab_id]) {
        let _ = pop(&record.session);
        return Err(e);
    }
    Ok(record)
}

pub struct Reopened {
    pub tab_id: String,
    pub workspace_id: String,
    pub resumed: usize,
}

/// Rebuild a closed tab where it was, without moving the user's view.
pub fn reopen(h: &Herdr, c: &ClosedTab) -> Result<Reopened> {
    let snap = h.snapshot()?;
    let label = c.custom_label.clone();
    let (applied, workspace_id) = if snap.workspace(&c.workspace_id).is_some() {
        let r = h.rpc(
            "layout.apply",
            json!({"workspace_id": c.workspace_id, "tab_label": label, "root": c.root, "focus": false}),
        )?;
        let tab = r["layout"]["tab_id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let n = snap.tabs_in(&c.workspace_id).count();
        h.rpc(
            "tab.move",
            json!({"tab_id": tab, "insert_index": c.tab_index.min(n)}),
        )?;
        (r, c.workspace_id.clone())
    } else {
        // The workspace went away with its last tab: recreate it, fill its
        // starter tab with the layout, and put it back in its old position.
        let first_cwd = first_cwd(&c.root);
        let w = h.rpc(
            "workspace.create",
            json!({"label": c.workspace_label, "cwd": first_cwd, "focus": false}),
        )?;
        let ws = w["workspace"]["workspace_id"]
            .as_str()
            .context("workspace.create returned no workspace id")?
            .to_string();
        let starter = w["tab"]["tab_id"]
            .as_str()
            .context("workspace.create returned no tab id")?;
        let r = h.rpc(
            "layout.apply",
            json!({"tab_id": starter, "tab_label": label, "root": c.root, "focus": false}),
        )?;
        let n = snap.workspaces.len();
        h.rpc(
            "workspace.move",
            json!({"workspace_id": ws, "insert_index": c.workspace_index.min(n)}),
        )?;
        (r, ws)
    };

    let layout = &applied["layout"];
    let tab_id = layout["tab_id"]
        .as_str()
        .context("layout.apply returned no tab id")?
        .to_string();
    let panes: Vec<String> = leaves(&layout["root"]).into_iter().flatten().collect();

    let mut resumed = 0;
    for (i, cmd) in &c.resume {
        if let Some(p) = panes.get(*i)
            && h.call(&["pane", "run", p, cmd]).is_ok()
        {
            resumed += 1;
        }
    }

    // Give the tab back its focused (and zoomed) pane. Focusing a pane moves
    // the user's view, so return it to where it was straight after.
    if let Some(target) = c.focused_leaf.and_then(|i| panes.get(i))
        && (panes.len() > 1 || c.zoomed)
    {
        h.rpc("pane.focus", json!({ "pane_id": target }))?;
        if c.zoomed {
            h.rpc("pane.zoom", json!({"pane_id": target, "mode": "on"}))?;
        }
        if let Some(back) = &snap.focused_pane_id {
            let _ = h.rpc("pane.focus", json!({ "pane_id": back }));
        }
    }
    Ok(Reopened {
        tab_id,
        workspace_id,
        resumed,
    })
}

fn first_cwd(node: &Value) -> Value {
    match node["type"].as_str() {
        Some("split") => first_cwd(&node["first"]),
        _ => node["cwd"].clone(),
    }
}

/// Bring a tab, pane or workspace to the front in herdr.
pub fn switch_to(h: &Herdr, snap: &Snapshot, id: &str) -> Result<String> {
    if let Some(p) = snap.pane(id) {
        h.rpc("pane.focus", json!({ "pane_id": id }))?;
        return Ok(p.tab_id.clone());
    }
    if snap.tab(id).is_some() {
        h.call(&["tab", "focus", id])?;
        return Ok(id.to_string());
    }
    if snap.workspace(id).is_some() {
        h.call(&["workspace", "focus", id])?;
        return Ok(id.to_string());
    }
    bail!("no tab, pane or workspace called '{id}'")
}

// ---------- undo stack on disk ----------

fn state_file() -> PathBuf {
    let base = std::env::var_os("HERDR_SHEPRD_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_STATE_HOME").map(|d| PathBuf::from(d).join("herdr-sheprd"))
        })
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state/herdr-sheprd"))
        })
        .unwrap_or_else(|| PathBuf::from(".herdr-sheprd"));
    base.join("closed-tabs.json")
}

fn load_all() -> Vec<ClosedTab> {
    std::fs::read_to_string(state_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_all(all: &[ClosedTab]) -> Result<()> {
    let path = state_file();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(all)?)?;
    std::fs::rename(&tmp, &path).with_context(|| format!("writing {}", path.display()))
}

fn push(c: &ClosedTab) -> Result<()> {
    let mut all = load_all();
    all.push(c.clone());
    // Keep the newest MAX_UNDO per session.
    let mut seen = 0;
    let keep: Vec<bool> = all
        .iter()
        .rev()
        .map(|x| {
            if x.session == c.session {
                seen += 1;
                seen <= MAX_UNDO
            } else {
                true
            }
        })
        .collect();
    let mut keep = keep.into_iter().rev();
    all.retain(|_| keep.next().unwrap_or(true));
    save_all(&all)
}

/// Closed tabs for this session, oldest first.
pub fn closed(session: &str) -> Vec<ClosedTab> {
    load_all()
        .into_iter()
        .filter(|c| c.session == session)
        .collect()
}

fn pop(session: &str) -> Option<ClosedTab> {
    let mut all = load_all();
    let i = all.iter().rposition(|c| c.session == session)?;
    let c = all.remove(i);
    save_all(&all).ok()?;
    Some(c)
}

/// Reopen the most recently closed tab of this session.
pub fn reopen_last(h: &Herdr) -> Result<(ClosedTab, Reopened)> {
    let session = h.session_key();
    let c = closed(&session).pop().context("no closed tabs to reopen")?;
    let r = reopen(h, &c)?;
    pop(&session);
    Ok((c, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr::AgentSession;

    #[test]
    fn leaves_are_preorder_and_ids_strip() {
        let mut root = json!({"type":"split","direction":"right","ratio":0.3,
            "first":{"type":"pane","pane_id":"w1:p2","cwd":"/a"},
            "second":{"type":"split","direction":"down","ratio":0.6,
                "first":{"type":"pane","pane_id":"w1:p3"},
                "second":{"type":"pane","pane_id":"w1:p4"}}});
        let ids: Vec<_> = leaves(&root).into_iter().flatten().collect();
        assert_eq!(ids, ["w1:p2", "w1:p3", "w1:p4"]);
        strip_pane_ids(&mut root);
        assert!(!root.to_string().contains("pane_id"));
        assert_eq!(leaves(&root).len(), 3);
        assert_eq!(first_cwd(&root), json!("/a"));
    }

    #[test]
    fn resume_commands_only_for_safe_known_sessions() {
        let pane = |agent: &str, kind: &str, value: &str| Pane {
            agent_session: Some(AgentSession {
                agent: agent.into(),
                kind: kind.into(),
                value: value.into(),
            }),
            ..Default::default()
        };
        assert_eq!(
            resume_command(&pane("claude", "id", "efc529aa-951b")).as_deref(),
            Some("claude --resume efc529aa-951b")
        );
        assert_eq!(
            resume_command(&pane("codex", "id", "abc")).as_deref(),
            Some("codex resume abc")
        );
        assert_eq!(resume_command(&pane("claude", "id", "x; rm -rf ~")), None);
        assert_eq!(resume_command(&pane("claude", "path", "abc")), None);
        assert_eq!(resume_command(&pane("gemini", "id", "abc")), None);
        assert_eq!(resume_command(&Pane::default()), None);
    }
}
