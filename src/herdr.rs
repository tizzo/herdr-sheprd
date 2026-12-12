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
        if std::env::var_os("HERDR_SHEPRD_DEBUG").is_some() && args.first() != Some(&"api") {
            eprintln!("herdr {}\n  => {}", args.join(" "), stdout.trim());
        }
        let what = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
        // Some commands (e.g. `pane run`) print nothing on success.
        if stdout.trim().is_empty() && out.status.success() {
            return Ok(Value::Null);
        }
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

    /// Session name this client talks to (for per-session state such as the undo stack).
    pub fn session_key(&self) -> String {
        match &self.session {
            Some(s) => s.clone(),
            None => std::env::var("HERDR_SOCKET_PATH").unwrap_or_else(|_| "default".into()),
        }
    }

    #[cfg(unix)]
    fn socket_path(&self) -> std::path::PathBuf {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
            .unwrap_or_default()
            .join("herdr");
        match &self.session {
            Some(s) => config.join("sessions").join(s).join("herdr.sock"),
            None => std::env::var_os("HERDR_SOCKET_PATH")
                .map(Into::into)
                .unwrap_or_else(|| config.join("herdr.sock")),
        }
    }

    /// Send one request straight to herdr's socket API and return its `result`.
    /// Used for methods the `herdr` CLI doesn't expose (focus a pane by ID,
    /// export/apply a layout, reorder tabs and workspaces).
    #[cfg(unix)]
    pub fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;
        let path = self.socket_path();
        let mut sock = UnixStream::connect(&path)
            .with_context(|| format!("connecting to herdr at {}", path.display()))?;
        sock.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
        let req = serde_json::json!({"id": "herdr-sheprd", "method": method, "params": params});
        writeln!(sock, "{req}")?;
        let mut line = String::new();
        BufReader::new(&sock).read_line(&mut line)?;
        if std::env::var_os("HERDR_SHEPRD_DEBUG").is_some() {
            eprintln!("rpc {req}\n  => {}", line.trim());
        }
        let v: Value = serde_json::from_str(line.trim())
            .map_err(|_| anyhow!("herdr {method}: unexpected reply {:?}", line.trim()))?;
        if let Some(err) = v.get("error") {
            let msg = err["message"].as_str().unwrap_or("unknown error");
            let code = err["code"].as_str().unwrap_or("");
            bail!("herdr {method}: {msg} ({code})");
        }
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    }

    #[cfg(not(unix))]
    pub fn rpc(&self, method: &str, _params: Value) -> Result<Value> {
        bail!("herdr {method}: talking to herdr's socket directly needs a Unix platform")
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
    pub focused_pane_id: Option<String>,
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
    pub agent_session: Option<AgentSession>,
    pub terminal_title_stripped: Option<String>,
}

/// The agent's own session identity, as reported to herdr (e.g. a Claude session id).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AgentSession {
    pub agent: String,
    pub kind: String,
    pub value: String,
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
    pub fn pane(&self, id: &str) -> Option<&Pane> {
        self.panes.iter().find(|p| p.pane_id == id)
    }
    pub fn layout(&self, tab: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.tab_id == tab)
    }
}
