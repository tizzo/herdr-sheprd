//! Thin wrapper around the `herdr` CLI's JSON socket-API commands.

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::Value;
use std::process::Command;

#[derive(Clone)]
pub struct Herdr {
    bin: String,
    session: Option<String>,
}

impl Herdr {
    pub fn new(session: Option<String>) -> Self {
        let bin = std::env::var("HERDR_BIN_PATH").unwrap_or_else(|_| "herdr".into());
        Self { bin, session }
    }

    /// Run a herdr command and return its `result` object.
    pub fn call(&self, args: &[&str]) -> Result<Value> {
        let mut cmd = Command::new(&self.bin);
        if let Some(s) = &self.session {
            // An explicit session wins over the socket inherited from the enclosing herdr pane.
            cmd.arg("--session").arg(s).env_remove("HERDR_SOCKET_PATH");
        }
        cmd.args(args);
        let out = cmd
            .output()
            .with_context(|| format!("failed to run `{}`", self.bin))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if std::env::var_os("HERDRMGR_DEBUG").is_some() && args.first() != Some(&"api") {
            eprintln!("herdr {}\n  => {}", args.join(" "), stdout.trim());
        }
        let what = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
        let v: Value = serde_json::from_str(stdout.trim()).map_err(|_| {
            let stderr = String::from_utf8_lossy(&out.stderr);
            anyhow!("herdr {what}: {}{}", stderr.trim(), stdout.trim())
        })?;
        if let Some(err) = v.get("error") {
            let msg = err["message"].as_str().unwrap_or("unknown error");
            let code = err["code"].as_str().unwrap_or("");
            bail!("herdr {what}: {msg} ({code})");
        }
        if !out.status.success() {
            bail!("herdr {what} exited with {}", out.status);
        }
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let r = self.call(&["api", "snapshot"])?;
        serde_json::from_value(r["snapshot"].clone()).context("unexpected snapshot shape")
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub workspaces: Vec<Workspace>,
    pub tabs: Vec<Tab>,
    pub panes: Vec<Pane>,
    pub layouts: Vec<Layout>,
    pub focused_tab_id: Option<String>,
    pub focused_workspace_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub workspace_id: String,
    pub label: String,
    pub number: u32,
    pub tab_count: u32,
    pub pane_count: u32,
    pub agent_status: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub tab_id: String,
    pub workspace_id: String,
    pub label: String,
    pub pane_count: u32,
    pub agent_status: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Pane {
    pub pane_id: String,
    pub tab_id: String,
    pub workspace_id: String,
    pub cwd: Option<String>,
    pub agent: Option<String>,
    pub agent_status: Option<String>,
    pub terminal_title_stripped: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub tab_id: String,
    pub area: Rect,
    pub panes: Vec<LayoutPane>,
    pub splits: Vec<Split>,
    pub zoomed: bool,
    pub focused_pane_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LayoutPane {
    pub pane_id: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Split {
    pub direction: String,
    pub ratio: f64,
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

impl Snapshot {
    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.tab_id == id)
    }
    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.workspace_id == id)
    }
    pub fn tabs_in<'a>(&'a self, ws: &'a str) -> impl Iterator<Item = &'a Tab> + 'a {
        self.tabs.iter().filter(move |t| t.workspace_id == ws)
    }
    pub fn panes_in<'a>(&'a self, tab: &'a str) -> impl Iterator<Item = &'a Pane> + 'a {
        self.panes.iter().filter(move |p| p.tab_id == tab)
    }
    pub fn layout(&self, tab: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.tab_id == tab)
    }
}
