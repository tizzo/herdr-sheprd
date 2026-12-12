//! Agent-friendly commands: a compact `list` and a batch `apply` of a JSON plan.
//!
//! These exist so that an LLM agent (or a script) can see every tab in a few
//! hundred tokens and reorganise a whole session in one validated call,
//! instead of parsing `herdr api snapshot` and issuing one `pane move` per pane.

use crate::herdr::{Herdr, Snapshot, Tab};
use crate::mover::{Dest, move_tab};
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

// ---------------------------------------------------------------- list

#[derive(Serialize)]
pub struct TabRow {
    pub tab_id: String,
    pub workspace_id: String,
    pub workspace: String,
    pub label: String,
    pub status: String,
    pub panes: u32,
    pub agent: Option<String>,
    pub title: String,
    pub cwd: String,
    pub current: bool,
}

#[derive(Default)]
pub struct ListFilter {
    pub workspace: Option<String>,
    pub grep: Option<String>,
    pub status: Option<String>,
}

pub(crate) fn home_abbrev(path: &str) -> String {
    let Ok(home) = std::env::var("HOME") else {
        return path.to_string();
    };
    if home.is_empty() {
        return path.to_string();
    }
    // Also try the canonical form: on macOS /var is really /private/var, etc.
    let canon = std::fs::canonicalize(&home)
        .ok()
        .and_then(|p| p.to_str().map(String::from));
    for h in std::iter::once(home.as_str()).chain(canon.as_deref()) {
        let h = h.trim_end_matches('/');
        if path == h || path.starts_with(&format!("{h}/")) {
            return format!("~{}", &path[h.len()..]);
        }
    }
    path.to_string()
}

pub fn rows(snap: &Snapshot, f: &ListFilter) -> Result<Vec<TabRow>> {
    let ws_filter = match &f.workspace {
        Some(w) => Some(
            resolve_workspace(snap, w)?
                .ok_or_else(|| anyhow!("no workspace with id or label '{w}'"))?,
        ),
        None => None,
    };
    let current = std::env::var("HERDR_TAB_ID").ok();
    let grep = f.grep.as_ref().map(|g| g.to_lowercase());
    let mut out = vec![];
    for t in &snap.tabs {
        if ws_filter.as_ref().is_some_and(|w| *w != t.workspace_id) {
            continue;
        }
        let panes: Vec<_> = snap.panes_in(&t.tab_id).collect();
        let title = panes
            .iter()
            .find_map(|p| {
                p.terminal_title_stripped
                    .clone()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_default();
        let agent = panes.iter().find_map(|p| p.agent.clone());
        let cwd = panes
            .iter()
            .find_map(|p| p.cwd.as_deref())
            .map(home_abbrev)
            .unwrap_or_default();
        let status = t.agent_status.clone().unwrap_or_else(|| "unknown".into());
        let workspace = snap
            .workspace(&t.workspace_id)
            .map(|w| w.label.clone())
            .unwrap_or_default();
        let row = TabRow {
            tab_id: t.tab_id.clone(),
            workspace_id: t.workspace_id.clone(),
            workspace,
            label: t.label.clone(),
            status,
            panes: t.pane_count.max(panes.len() as u32),
            agent,
            title,
            cwd,
            current: current.as_deref() == Some(t.tab_id.as_str()),
        };
        if f.status
            .as_ref()
            .is_some_and(|s| !row.status.eq_ignore_ascii_case(s))
        {
            continue;
        }
        if let Some(g) = &grep {
            let hay = format!(
                "{} {} {} {} {}",
                row.label,
                row.title,
                row.cwd,
                row.workspace,
                row.agent.as_deref().unwrap_or("")
            )
            .to_lowercase();
            if !hay.contains(g) {
                continue;
            }
        }
        out.push(row);
    }
    Ok(out)
}

fn clip(s: &str, n: usize) -> String {
    let s = s.replace(['\t', '\n'], " ");
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// Compact, tab-separated listing. One line per tab plus a workspace summary.
pub fn render_list(snap: &Snapshot, rows: &[TabRow]) -> String {
    let mut out = String::new();
    let ws: Vec<String> = snap
        .workspaces
        .iter()
        .map(|w| format!("{}={}({})", w.workspace_id, w.label, w.tab_count))
        .collect();
    out.push_str(&format!("# workspaces: {}\n", ws.join(" ")));
    if let Ok(cur) = std::env::var("HERDR_TAB_ID") {
        out.push_str(&format!("# you are in tab {cur} (marked *)\n"));
    }
    out.push_str("TAB\tWORKSPACE\tLABEL\tSTATUS\tPANES\tTITLE\tCWD\n");
    for r in rows {
        out.push_str(&format!(
            "{}{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            if r.current { "*" } else { "" },
            r.tab_id,
            r.workspace,
            clip(&r.label, 40),
            r.status,
            r.panes,
            clip(&r.title, 70),
            r.cwd
        ));
    }
    out
}

// ---------------------------------------------------------------- plan

/// A batch reorganisation, as JSON:
/// `{"move": {"<dest>": ["w2:t1", ...]}, "rename": {"w2:t1": "label"}, "rename_workspaces": {"w2": "label"}}`.
/// `<dest>` is a workspace ID, an existing label (case-insensitive), or the name
/// of a workspace to create. Prefix with `+` to always create a new one.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Plan {
    #[serde(rename = "move")]
    pub moves: BTreeMap<String, Vec<String>>,
    pub rename: BTreeMap<String, String>,
    pub rename_workspaces: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Existing { id: String, label: String },
    New(String),
}

impl Target {
    fn name(&self) -> &str {
        match self {
            Target::Existing { label, .. } => label,
            Target::New(n) => n,
        }
    }
}

#[derive(Debug)]
pub struct Resolved {
    pub moves: Vec<(Target, Vec<String>)>,
    pub skipped: Vec<(String, String)>,
    pub tab_renames: Vec<(String, String, String)>,
    pub ws_renames: Vec<(String, String, String)>,
    pub warnings: Vec<String>,
}

/// Look a workspace up by ID, then exact label, then case-insensitive label.
/// Errors if a label is ambiguous; Ok(None) if nothing matches.
pub(crate) fn resolve_workspace(snap: &Snapshot, key: &str) -> Result<Option<String>> {
    if let Some(w) = snap.workspace(key) {
        return Ok(Some(w.workspace_id.clone()));
    }
    for exact in [true, false] {
        let hits: Vec<_> = snap
            .workspaces
            .iter()
            .filter(|w| {
                if exact {
                    w.label == key
                } else {
                    w.label.eq_ignore_ascii_case(key)
                }
            })
            .collect();
        match hits.as_slice() {
            [] => continue,
            [w] => return Ok(Some(w.workspace_id.clone())),
            many => bail!(
                "workspace label '{key}' is ambiguous ({}); use the workspace ID",
                many.iter()
                    .map(|w| w.workspace_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
    Ok(None)
}

/// Validate a plan against a snapshot without changing anything.
pub fn resolve(plan: &Plan, snap: &Snapshot) -> Result<Resolved> {
    let mut errors = vec![];
    let mut seen: HashMap<&str, &str> = HashMap::new();
    let mut moves = vec![];
    let mut skipped = vec![];
    let mut new_names: HashSet<String> = HashSet::new();

    for (key, tabs) in &plan.moves {
        let target = if let Some(name) = key.strip_prefix('+') {
            Target::New(name.trim().to_string())
        } else {
            match resolve_workspace(snap, key) {
                Ok(Some(id)) => {
                    let label = snap
                        .workspace(&id)
                        .map(|w| w.label.clone())
                        .unwrap_or_default();
                    Target::Existing { id, label }
                }
                Ok(None) => Target::New(key.trim().to_string()),
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            }
        };
        if let Target::New(n) = &target {
            if n.is_empty() {
                errors.push("a destination workspace name is empty".into());
                continue;
            }
            if !new_names.insert(n.to_lowercase()) {
                errors.push(format!("new workspace '{n}' is named twice in the plan"));
            }
        }
        let mut list = vec![];
        for t in tabs {
            if let Some(prev) = seen.insert(t, key) {
                errors.push(format!("tab {t} is listed under both '{prev}' and '{key}'"));
                continue;
            }
            match snap.tab(t) {
                None => errors.push(format!("tab {t} not found")),
                Some(tab) => match &target {
                    Target::Existing { id, .. } if *id == tab.workspace_id => {
                        skipped.push((t.clone(), format!("already in {}", target.name())))
                    }
                    _ => list.push(t.clone()),
                },
            }
        }
        if !list.is_empty() {
            moves.push((target, list));
        }
    }

    let mut tab_renames = vec![];
    for (t, label) in &plan.rename {
        match snap.tab(t) {
            None => errors.push(format!("rename: tab {t} not found")),
            Some(_) if label.trim().is_empty() => {
                errors.push(format!("rename: empty label for {t}"))
            }
            Some(tab) => tab_renames.push((t.clone(), tab.label.clone(), label.trim().to_string())),
        }
    }

    // Which workspaces end up empty (herdr closes them)?
    let moving: HashSet<&str> = moves
        .iter()
        .flat_map(|(_, ts)| ts.iter().map(String::as_str))
        .collect();
    let dests: HashSet<&str> = moves
        .iter()
        .filter_map(|(t, _)| match t {
            Target::Existing { id, .. } => Some(id.as_str()),
            Target::New(_) => None,
        })
        .collect();
    let emptied: Vec<&str> = snap
        .workspaces
        .iter()
        .filter(|w| !dests.contains(w.workspace_id.as_str()))
        .filter(|w| {
            let mut ts = snap.tabs_in(&w.workspace_id).peekable();
            ts.peek().is_some() && ts.all(|t: &Tab| moving.contains(t.tab_id.as_str()))
        })
        .map(|w| w.workspace_id.as_str())
        .collect();

    let mut ws_renames = vec![];
    for (key, label) in &plan.rename_workspaces {
        match resolve_workspace(snap, key) {
            Ok(Some(id)) if emptied.contains(&id.as_str()) => errors.push(format!(
                "rename_workspaces: '{key}' is emptied by this plan and herdr will close it"
            )),
            Ok(Some(_)) if label.trim().is_empty() => {
                errors.push(format!("rename_workspaces: empty label for '{key}'"))
            }
            Ok(Some(id)) => {
                let old = snap
                    .workspace(&id)
                    .map(|w| w.label.clone())
                    .unwrap_or_default();
                ws_renames.push((id, old, label.trim().to_string()));
            }
            Ok(None) => errors.push(format!(
                "rename_workspaces: no workspace with id or label '{key}'"
            )),
            Err(e) => errors.push(format!("rename_workspaces: {e}")),
        }
    }

    if !errors.is_empty() {
        bail!(
            "plan is invalid, nothing was changed:\n  - {}",
            errors.join("\n  - ")
        );
    }
    let warnings = emptied
        .iter()
        .map(|id| {
            let l = snap.workspace(id).map(|w| w.label.as_str()).unwrap_or(id);
            format!("workspace '{l}' ({id}) will be emptied and closed by herdr")
        })
        .collect();
    Ok(Resolved {
        moves,
        skipped,
        tab_renames,
        ws_renames,
        warnings,
    })
}

// ---------------------------------------------------------------- report

#[derive(Serialize, Default)]
pub struct Report {
    pub dry_run: bool,
    pub created_workspaces: Vec<Created>,
    pub moved: Vec<MovedRec>,
    pub skipped: Vec<Skipped>,
    pub renamed_tabs: Vec<Renamed>,
    pub renamed_workspaces: Vec<Renamed>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct Created {
    pub name: String,
    pub workspace_id: Option<String>,
}

#[derive(Serialize)]
pub struct MovedRec {
    pub tab_id: String,
    pub label: String,
    pub panes: u32,
    pub from_workspace: String,
    pub to_workspace: String,
    /// IDs after the move (absent in a dry run). Old tab IDs stop working.
    pub new_tab_id: Option<String>,
    pub new_workspace_id: Option<String>,
}

#[derive(Serialize)]
pub struct Skipped {
    pub tab_id: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Renamed {
    pub id: String,
    pub from: String,
    pub to: String,
}

/// Carry out a resolved plan. Stops at the first failure; the report says what was done.
pub fn execute(h: &Herdr, snap: &Snapshot, r: &Resolved, dry_run: bool) -> Report {
    let mut rep = Report {
        dry_run,
        warnings: r.warnings.clone(),
        skipped: r
            .skipped
            .iter()
            .map(|(t, why)| Skipped {
                tab_id: t.clone(),
                reason: why.clone(),
            })
            .collect(),
        ..Default::default()
    };
    let mut new_ids: HashMap<String, String> = HashMap::new();
    if let Err(e) = run(h, snap, r, dry_run, &mut rep, &mut new_ids) {
        rep.error = Some(format!("{e:#}"));
    }
    rep
}

fn run(
    h: &Herdr,
    snap: &Snapshot,
    r: &Resolved,
    dry_run: bool,
    rep: &mut Report,
    new_ids: &mut HashMap<String, String>,
) -> Result<()> {
    for (target, tabs) in &r.moves {
        let mut dest = match target {
            Target::Existing { id, .. } => Dest::Workspace(id.clone()),
            Target::New(n) => Dest::New(n.clone()),
        };
        let mut created_idx = None;
        if let Target::New(n) = target {
            rep.created_workspaces.push(Created {
                name: n.clone(),
                workspace_id: None,
            });
            created_idx = Some(rep.created_workspaces.len() - 1);
        }
        for t in tabs {
            let tab = snap.tab(t).expect("validated");
            let mut rec = MovedRec {
                tab_id: t.clone(),
                label: tab.label.clone(),
                panes: tab.pane_count,
                from_workspace: snap
                    .workspace(&tab.workspace_id)
                    .map(|w| w.label.clone())
                    .unwrap_or_default(),
                to_workspace: target.name().to_string(),
                new_tab_id: None,
                new_workspace_id: None,
            };
            if !dry_run {
                let m = move_tab(h, snap, t, &dest)
                    .with_context(|| format!("moving tab {t} to '{}'", target.name()))?;
                if let Some(i) = created_idx.take() {
                    rep.created_workspaces[i].workspace_id = Some(m.workspace_id.clone());
                }
                dest = Dest::Workspace(m.workspace_id.clone());
                new_ids.insert(t.clone(), m.tab_id.clone());
                rec.new_tab_id = Some(m.tab_id);
                rec.new_workspace_id = Some(m.workspace_id);
            }
            rep.moved.push(rec);
        }
    }
    for (t, from, to) in &r.tab_renames {
        let id = new_ids.get(t).unwrap_or(t);
        if !dry_run {
            h.call(&["tab", "rename", id, to])
                .with_context(|| format!("renaming tab {id}"))?;
        }
        rep.renamed_tabs.push(Renamed {
            id: id.clone(),
            from: from.clone(),
            to: to.clone(),
        });
    }
    for (w, from, to) in &r.ws_renames {
        if !dry_run {
            h.call(&["workspace", "rename", w, to])
                .with_context(|| format!("renaming workspace {w}"))?;
        }
        rep.renamed_workspaces.push(Renamed {
            id: w.clone(),
            from: from.clone(),
            to: to.clone(),
        });
    }
    Ok(())
}

pub fn render_report(rep: &Report) -> String {
    let mut out = String::new();
    if rep.dry_run {
        out.push_str("DRY RUN, nothing was changed. This is what would happen:\n");
    }
    for c in &rep.created_workspaces {
        match &c.workspace_id {
            Some(id) => out.push_str(&format!("created workspace '{}' ({id})\n", c.name)),
            None if rep.dry_run => out.push_str(&format!("create workspace '{}'\n", c.name)),
            None => {}
        }
    }
    for m in &rep.moved {
        let verb = if rep.dry_run { "move" } else { "moved" };
        let panes = if m.panes > 1 {
            format!(" [{} panes]", m.panes)
        } else {
            String::new()
        };
        let new = match (&m.new_tab_id, &m.new_workspace_id) {
            (Some(t), Some(w)) => format!(", now {t} in {w}"),
            _ => String::new(),
        };
        out.push_str(&format!(
            "{verb} {} '{}'{panes}: {} -> {}{new}\n",
            m.tab_id, m.label, m.from_workspace, m.to_workspace
        ));
    }
    for s in &rep.skipped {
        out.push_str(&format!("skip {}: {}\n", s.tab_id, s.reason));
    }
    for r in &rep.renamed_tabs {
        let verb = if rep.dry_run {
            "rename tab"
        } else {
            "renamed tab"
        };
        out.push_str(&format!("{verb} {} '{}' -> '{}'\n", r.id, r.from, r.to));
    }
    for r in &rep.renamed_workspaces {
        let verb = if rep.dry_run {
            "rename workspace"
        } else {
            "renamed workspace"
        };
        out.push_str(&format!("{verb} {} '{}' -> '{}'\n", r.id, r.from, r.to));
    }
    for w in &rep.warnings {
        out.push_str(&format!("warning: {w}\n"));
    }
    if rep.moved.is_empty()
        && rep.renamed_tabs.is_empty()
        && rep.renamed_workspaces.is_empty()
        && rep.error.is_none()
    {
        out.push_str("nothing to do\n");
    }
    if let Some(e) = &rep.error {
        out.push_str(&format!(
            "ERROR, stopped here (everything above was done): {e}\n"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr::{Pane, Workspace};

    fn snap() -> Snapshot {
        let ws = |id: &str, label: &str, n| Workspace {
            workspace_id: id.into(),
            label: label.into(),
            tab_count: n,
            ..Default::default()
        };
        let tab = |id: &str, w: &str, label: &str| Tab {
            tab_id: id.into(),
            workspace_id: w.into(),
            label: label.into(),
            pane_count: 1,
            agent_status: Some("idle".into()),
        };
        Snapshot {
            workspaces: vec![
                ws("w1", "Inbox", 3),
                ws("w2", "Personal", 1),
                ws("w3", "dup", 1),
                ws("w4", "dup", 1),
            ],
            tabs: vec![
                tab("w1:t1", "w1", "billing"),
                tab("w1:t2", "w1", "2"),
                tab("w1:t3", "w1", "web"),
                tab("w2:t1", "w2", "taxes"),
                tab("w3:t1", "w3", "x"),
                tab("w4:t1", "w4", "y"),
            ],
            panes: vec![Pane {
                pane_id: "w1:p1".into(),
                tab_id: "w1:t1".into(),
                workspace_id: "w1".into(),
                terminal_title_stripped: Some("Fix invoices".into()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn plan(json: &str) -> Plan {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn resolves_existing_new_and_forced_new_destinations() {
        let r = resolve(
            &plan(
                r#"{"move": {"personal": ["w1:t1"], "Billing": ["w1:t2"], "+Inbox": ["w1:t3"]}}"#,
            ),
            &snap(),
        )
        .unwrap();
        let m: BTreeMap<_, _> = r
            .moves
            .iter()
            .map(|(t, ts)| (ts[0].as_str(), t.clone()))
            .collect();
        assert_eq!(
            m["w1:t1"],
            Target::Existing {
                id: "w2".into(),
                label: "Personal".into()
            }
        );
        assert_eq!(m["w1:t2"], Target::New("Billing".into()));
        assert_eq!(m["w1:t3"], Target::New("Inbox".into()));
        // Every Inbox tab leaves, so herdr will close it.
        assert!(
            r.warnings.iter().any(|w| w.contains("Inbox")),
            "{:?}",
            r.warnings
        );
    }

    #[test]
    fn already_there_is_skipped_not_moved() {
        let r = resolve(&plan(r#"{"move": {"w2": ["w2:t1", "w1:t1"]}}"#), &snap()).unwrap();
        assert_eq!(r.moves[0].1, vec!["w1:t1".to_string()]);
        assert_eq!(r.skipped[0].0, "w2:t1");
    }

    #[test]
    fn collects_every_error_before_touching_anything() {
        let err = resolve(
            &plan(
                r#"{"move": {"dup": ["w1:t1"], "A": ["w9:t9", "w1:t2"], "B": ["w1:t2"]},
                    "rename": {"w1:t3": " "}, "rename_workspaces": {"nope": "x"}}"#,
            ),
            &snap(),
        )
        .unwrap_err()
        .to_string();
        for needle in [
            "ambiguous",
            "w9:t9 not found",
            "listed under both",
            "empty label",
            "'nope'",
        ] {
            assert!(err.contains(needle), "missing '{needle}' in:\n{err}");
        }
    }

    #[test]
    fn renaming_a_workspace_that_gets_closed_is_an_error() {
        let err = resolve(
            &plan(r#"{"move": {"Inbox": ["w2:t1"]}, "rename_workspaces": {"w2": "Home"}}"#),
            &snap(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("emptied"), "{err}");
    }

    #[test]
    fn unknown_plan_keys_are_rejected() {
        assert!(serde_json::from_str::<Plan>(r#"{"moves": {}}"#).is_err());
    }

    #[test]
    fn list_filters_and_titles() {
        let s = snap();
        let f = |w: Option<&str>, g: Option<&str>| ListFilter {
            workspace: w.map(Into::into),
            grep: g.map(Into::into),
            status: None,
        };
        assert_eq!(rows(&s, &f(None, Some("invoice"))).unwrap().len(), 1);
        assert_eq!(rows(&s, &f(Some("inbox"), None)).unwrap().len(), 3);
        assert!(rows(&s, &f(Some("dup"), None)).is_err());
        let out = render_list(&s, &rows(&s, &f(None, None)).unwrap());
        assert!(
            out.contains("w1:t1\tInbox\tbilling\tidle\t1\tFix invoices"),
            "{out}"
        );
    }
}
