use crate::herdr::{Herdr, Snapshot, Tab};
use crate::mover::{Dest, move_tabs};
use crate::tabs;
use anyhow::Result;
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout, Margin, Position, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, List, ListItem, ListState, Paragraph, Wrap},
};
use std::cell::Cell;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(3);
const ACCENT: Color = Color::Cyan;

#[derive(PartialEq, Clone, Copy)]
enum Focus {
    Workspaces,
    Tabs,
}

enum Mode {
    Normal,
    Filter,
    Dest {
        cursor: usize,
        /// Tabs being moved, fixed when the picker opens.
        tabs: Vec<String>,
        /// Fuzzy filter over workspace names, typed after `/`.
        query: String,
        /// Keys go to `query` (after `/`) rather than navigation.
        typing: bool,
    },
    /// Right-click menu for one tab.
    Menu {
        tab_id: String,
        at: Position,
        cursor: usize,
    },
    /// "Close this tab?" dialog.
    ConfirmClose {
        tab_id: String,
    },
    /// Name a new workspace; `tabs` are moved into it (empty = just create it).
    NewName {
        input: String,
        tabs: Vec<String>,
    },
    Help,
}

enum Action {
    Move(Vec<String>, Dest),
    Create(String),
    Close(String),
    Reopen,
}

const MENU: [&str; 3] = ["Switch to", "Move to…", "Close…"];

struct Drag {
    tab_id: String,
    tabs: Vec<String>,
    origin: Position,
    pos: Position,
    active: bool,
}

pub struct App {
    h: Herdr,
    snap: Snapshot,
    focus: Focus,
    ws_cursor: usize,
    tab_cursor: usize,
    selected: HashSet<String>,
    filter: String,
    mode: Mode,
    status: Option<(String, bool)>,
    pending: Option<Action>,
    drag: Option<Drag>,
    last_refresh: Instant,
    quit: bool,
    // Where lists were last drawn (area, scroll offset), for mouse hit-testing.
    ws_hit: Cell<Option<(Rect, usize)>>,
    tab_hit: Cell<Option<(Rect, usize)>>,
    modal_hit: Cell<Option<(Rect, usize)>>,
    button_hit: Cell<Option<Rect>>,
    /// Close / Cancel buttons of the confirm dialog.
    confirm_hit: Cell<Option<(Rect, Rect)>>,
}

impl App {
    pub fn new(h: Herdr) -> Result<Self> {
        let snap = h.snapshot()?;
        let ws_cursor = snap
            .focused_workspace_id
            .as_ref()
            .and_then(|f| snap.workspaces.iter().position(|w| &w.workspace_id == f))
            .unwrap_or(0);
        Ok(Self {
            h,
            snap,
            focus: Focus::Tabs,
            ws_cursor,
            tab_cursor: 0,
            selected: HashSet::new(),
            filter: String::new(),
            mode: Mode::Normal,
            status: None,
            pending: None,
            drag: None,
            last_refresh: Instant::now(),
            quit: false,
            ws_hit: Cell::new(None),
            tab_hit: Cell::new(None),
            modal_hit: Cell::new(None),
            button_hit: Cell::new(None),
            confirm_hit: Cell::new(None),
        })
    }

    pub fn run(mut self, term: &mut DefaultTerminal) -> Result<()> {
        while !self.quit {
            term.draw(|f| self.draw(f))?;
            if let Some(action) = self.pending.take() {
                self.execute(action);
                continue;
            }
            if event::poll(Duration::from_millis(250))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => self.on_key(k),
                    Event::Mouse(m) => self.on_mouse(m),
                    _ => {}
                }
            }
            if matches!(self.mode, Mode::Normal)
                && self.drag.is_none()
                && self.last_refresh.elapsed() > REFRESH
            {
                self.refresh();
            }
        }
        Ok(())
    }

    // ---------- data helpers ----------

    fn current_ws(&self) -> Option<&str> {
        self.snap
            .workspaces
            .get(self.ws_cursor)
            .map(|w| w.workspace_id.as_str())
    }

    fn global_search(&self) -> bool {
        !self.filter.is_empty()
    }

    /// Tabs shown in the right-hand list: the current workspace, or every
    /// workspace when a search filter is active.
    fn visible_tabs(&self) -> Vec<&Tab> {
        let q = self.filter.to_lowercase();
        self.snap
            .tabs
            .iter()
            .filter(|t| {
                if q.is_empty() {
                    Some(t.workspace_id.as_str()) == self.current_ws()
                } else {
                    self.haystack(t).contains(&q)
                }
            })
            .collect()
    }

    fn haystack(&self, t: &Tab) -> String {
        let mut s = t.label.to_lowercase();
        for p in self.snap.panes_in(&t.tab_id) {
            for part in [&p.terminal_title_stripped, &p.cwd, &p.agent]
                .into_iter()
                .flatten()
            {
                s.push(' ');
                s.push_str(&part.to_lowercase());
            }
        }
        s
    }

    fn cursor_tab(&self) -> Option<&Tab> {
        self.visible_tabs().get(self.tab_cursor).copied()
    }

    /// Tabs the next action applies to: the selection, else the cursor tab.
    fn targets(&self) -> Vec<String> {
        if self.selected.is_empty() {
            self.cursor_tab()
                .map(|t| vec![t.tab_id.clone()])
                .unwrap_or_default()
        } else {
            // Keep herdr's display order.
            self.snap
                .tabs
                .iter()
                .filter(|t| self.selected.contains(&t.tab_id))
                .map(|t| t.tab_id.clone())
                .collect()
        }
    }

    fn title_of(&self, t: &Tab) -> String {
        self.snap
            .panes_in(&t.tab_id)
            .find_map(|p| {
                p.terminal_title_stripped
                    .clone()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_default()
    }

    fn refresh(&mut self) {
        let keep_ws = self.current_ws().map(String::from);
        let keep_tab = self.cursor_tab().map(|t| t.tab_id.clone());
        match self.h.snapshot() {
            Ok(s) => {
                self.snap = s;
                if let Some(w) = keep_ws
                    && let Some(i) = self
                        .snap
                        .workspaces
                        .iter()
                        .position(|x| x.workspace_id == w)
                {
                    self.ws_cursor = i;
                }
                self.ws_cursor = self
                    .ws_cursor
                    .min(self.snap.workspaces.len().saturating_sub(1));
                let vis: Vec<String> = self
                    .visible_tabs()
                    .iter()
                    .map(|t| t.tab_id.clone())
                    .collect();
                if let Some(i) = keep_tab.and_then(|id| vis.iter().position(|t| *t == id)) {
                    self.tab_cursor = i;
                }
                self.tab_cursor = self.tab_cursor.min(vis.len().saturating_sub(1));
                let live: HashSet<_> = self.snap.tabs.iter().map(|t| t.tab_id.clone()).collect();
                self.selected.retain(|id| live.contains(id));
            }
            Err(e) => self.status = Some((format!("refresh failed: {e:#}"), true)),
        }
        self.last_refresh = Instant::now();
    }

    fn execute(&mut self, action: Action) {
        let (targets, dest) = match action {
            Action::Move(t, d) => (t, d),
            Action::Close(id) => return self.close(&id),
            Action::Reopen => return self.reopen(),
            Action::Create(name) => {
                let r = self
                    .h
                    .call(&["workspace", "create", "--label", &name, "--no-focus"]);
                self.refresh();
                match r {
                    Ok(v) => {
                        let id = v["workspace"]["workspace_id"].as_str().unwrap_or_default();
                        if let Some(i) = self
                            .snap
                            .workspaces
                            .iter()
                            .position(|w| w.workspace_id == id)
                        {
                            self.ws_cursor = i;
                            self.tab_cursor = 0;
                            self.filter.clear();
                        }
                        self.status = Some((format!("Created workspace {name}"), false));
                    }
                    Err(e) => self.status = Some((format!("{e:#}"), true)),
                }
                return;
            }
        };
        let result = move_tabs(&self.h, &self.snap, &targets, &dest);
        self.refresh();
        match result {
            Ok((ws, n)) => {
                let name = self
                    .snap
                    .workspace(&ws)
                    .map(|w| w.label.clone())
                    .unwrap_or(ws);
                self.status = Some((
                    format!("Moved {n} tab{} → {name}", if n == 1 { "" } else { "s" }),
                    false,
                ));
                self.selected.clear();
            }
            Err(e) => self.status = Some((format!("{e:#}"), true)),
        }
    }

    fn close(&mut self, id: &str) {
        let r = tabs::close_tab(&self.h, &self.snap, id);
        self.refresh();
        self.status = Some(match r {
            Ok(c) => {
                self.selected.remove(id);
                (format!("Closed “{}” · press u to undo", c.label), false)
            }
            Err(e) => (format!("{e:#}"), true),
        });
    }

    fn reopen(&mut self) {
        let r = tabs::reopen_last(&self.h);
        self.refresh();
        self.status = Some(match r {
            Ok((c, r)) => {
                self.show_tab(&r.workspace_id, &r.tab_id);
                let resumed = match r.resumed {
                    0 => String::new(),
                    1 => ", resumed its agent session".into(),
                    n => format!(", resumed {n} agent sessions"),
                };
                (format!("Reopened “{}”{resumed}", c.label), false)
            }
            Err(e) => (format!("{e:#}"), true),
        });
    }

    /// Point the cursors at a tab (leaving any search).
    fn show_tab(&mut self, ws: &str, tab: &str) {
        if let Some(i) = self
            .snap
            .workspaces
            .iter()
            .position(|w| w.workspace_id == ws)
        {
            self.filter.clear();
            self.ws_cursor = i;
            self.focus = Focus::Tabs;
            if let Some(j) = self.visible_tabs().iter().position(|t| t.tab_id == tab) {
                self.tab_cursor = j;
            }
        }
    }

    fn switch_to(&mut self, id: &str) {
        let label = self
            .snap
            .tab(id)
            .map(|t| t.label.clone())
            .unwrap_or_default();
        self.status = Some(match tabs::switch_to(&self.h, &self.snap, id) {
            Ok(_) => (format!("Switched herdr to “{label}”"), false),
            Err(e) => (format!("{e:#}"), true),
        });
    }

    /// Open the close dialog, unless it's the tab sheprd itself runs in.
    fn ask_close(&mut self, id: String) {
        if tabs::own_tab(&self.snap).as_deref() == Some(id.as_str()) {
            self.mode = Mode::Normal;
            self.status = Some(("That's the tab sheprd is running in".into(), true));
        } else {
            self.mode = Mode::ConfirmClose { tab_id: id };
        }
    }

    fn open_dest(&mut self, tabs: Vec<String>) {
        if tabs.is_empty() {
            self.status = Some(("Nothing to move".into(), true));
            return;
        }
        let cursor = dest_default(&self.snap, &tabs);
        self.mode = Mode::Dest {
            cursor,
            tabs,
            query: String::new(),
            typing: false,
        };
    }

    fn menu_choose(&mut self, tab_id: String, i: usize) {
        self.mode = Mode::Normal;
        match i {
            0 => self.switch_to(&tab_id),
            1 => {
                // Act on the selection if the clicked tab is part of it.
                let tabs = if self.selected.contains(&tab_id) {
                    self.targets()
                } else {
                    vec![tab_id]
                };
                self.open_dest(tabs);
            }
            2 => self.ask_close(tab_id),
            _ => {}
        }
    }

    /// Workspaces that would be left empty (and closed by herdr) by moving `tabs`.
    fn emptied_workspaces(&self, tabs: &[String], dest_ws: Option<&str>) -> Vec<String> {
        let targets: HashSet<_> = tabs.iter().cloned().collect();
        self.snap
            .workspaces
            .iter()
            .filter(|w| Some(w.workspace_id.as_str()) != dest_ws)
            .filter(|w| {
                let mut tabs = self.snap.tabs_in(&w.workspace_id).peekable();
                tabs.peek().is_some() && tabs.all(|t| targets.contains(&t.tab_id))
            })
            .map(|w| w.label.clone())
            .collect()
    }

    // ---------- input ----------

    fn on_key(&mut self, k: KeyEvent) {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        match &mut self.mode {
            Mode::Normal => self.key_normal(k),
            Mode::Help => self.mode = Mode::Normal,
            Mode::Filter => match k.code {
                KeyCode::Esc => {
                    self.filter.clear();
                    self.tab_cursor = 0;
                    self.mode = Mode::Normal;
                }
                KeyCode::Enter if self.filter.trim() == "exit" => self.quit = true,
                KeyCode::Enter | KeyCode::Down | KeyCode::Up => {
                    self.mode = Mode::Normal;
                    self.focus = Focus::Tabs;
                }
                KeyCode::Backspace => {
                    self.filter.pop();
                    self.tab_cursor = 0;
                }
                KeyCode::Char(c) => {
                    self.filter.push(c);
                    self.tab_cursor = 0;
                }
                _ => {}
            },
            Mode::Dest {
                cursor,
                tabs,
                query,
                typing,
            } => {
                let rows = dest_rows(&self.snap, query);
                let n = rows.len();
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                let (down, up) = ((*cursor + 1) % n, (*cursor + n - 1) % n);
                match k.code {
                    KeyCode::Down | KeyCode::Tab => *cursor = down,
                    KeyCode::Up | KeyCode::BackTab => *cursor = up,
                    KeyCode::Char('n' | 'j') if ctrl => *cursor = down,
                    KeyCode::Char('p' | 'k') if ctrl => *cursor = up,
                    KeyCode::Enter => {
                        let row = rows.get(*cursor).copied().flatten();
                        let tabs = std::mem::take(tabs);
                        let query = std::mem::take(query);
                        self.choose_dest(row, tabs, &query);
                    }
                    // Search mode: keys edit the query.
                    _ if *typing => {
                        match k.code {
                            KeyCode::Esc => {
                                query.clear();
                                *typing = false;
                            }
                            KeyCode::Backspace if query.is_empty() => *typing = false,
                            KeyCode::Backspace => drop(query.pop()),
                            KeyCode::Char('u') if ctrl => query.clear(),
                            KeyCode::Char(c) if !ctrl => query.push(c),
                            _ => return,
                        }
                        // Typing jumps to the best match; clearing restores the default.
                        *cursor = if query.is_empty() {
                            dest_default(&self.snap, tabs)
                        } else {
                            0
                        };
                    }
                    KeyCode::Char('/') => *typing = true,
                    KeyCode::Char('j') => *cursor = down,
                    KeyCode::Char('k') => *cursor = up,
                    KeyCode::Char('g') | KeyCode::Home => *cursor = 0,
                    KeyCode::Char('G') | KeyCode::End => *cursor = n - 1,
                    KeyCode::Char('n') => {
                        let tabs = std::mem::take(tabs);
                        self.open_new_name(tabs);
                    }
                    KeyCode::Esc if !query.is_empty() => {
                        query.clear();
                        *cursor = dest_default(&self.snap, tabs);
                    }
                    KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Normal,
                    _ => {}
                }
            }
            Mode::Menu { tab_id, cursor, .. } => match k.code {
                KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Normal,
                KeyCode::Down | KeyCode::Char('j') => *cursor = (*cursor + 1) % MENU.len(),
                KeyCode::Up | KeyCode::Char('k') => {
                    *cursor = (*cursor + MENU.len() - 1) % MENU.len()
                }
                KeyCode::Enter => {
                    let (id, c) = (std::mem::take(tab_id), *cursor);
                    self.menu_choose(id, c);
                }
                _ => {}
            },
            Mode::ConfirmClose { tab_id } => match k.code {
                KeyCode::Char('y') | KeyCode::Enter => {
                    let id = std::mem::take(tab_id);
                    self.mode = Mode::Normal;
                    self.status = Some(("Closing…".into(), false));
                    self.pending = Some(Action::Close(id));
                }
                KeyCode::Char('n') | KeyCode::Esc | KeyCode::Char('q') => self.mode = Mode::Normal,
                _ => {}
            },
            Mode::NewName { input, tabs } => match k.code {
                KeyCode::Esc => self.mode = Mode::Normal,
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char(c) => input.push(c),
                KeyCode::Enter if !input.trim().is_empty() => {
                    let name = input.trim().to_string();
                    let tabs = std::mem::take(tabs);
                    self.mode = Mode::Normal;
                    if tabs.is_empty() {
                        self.status = Some(("Creating…".into(), false));
                        self.pending = Some(Action::Create(name));
                    } else {
                        self.status = Some(("Moving…".into(), false));
                        self.pending = Some(Action::Move(tabs, Dest::New(name)));
                    }
                }
                _ => {}
            },
        }
    }

    /// `ws` is a workspace index, or None for "New workspace" (named `query`, if any).
    fn choose_dest(&mut self, ws: Option<usize>, tabs: Vec<String>, query: &str) {
        match ws {
            None if !query.trim().is_empty() => {
                self.mode = Mode::NewName {
                    input: query.trim().to_string(),
                    tabs,
                }
            }
            None => self.open_new_name(tabs),
            Some(i) => self.move_to_ws(i, tabs),
        }
    }

    fn move_to_ws(&mut self, i: usize, tabs: Vec<String>) {
        if let Some(w) = self.snap.workspaces.get(i) {
            let ws = w.workspace_id.clone();
            self.mode = Mode::Normal;
            self.status = Some(("Moving…".into(), false));
            self.pending = Some(Action::Move(tabs, Dest::Workspace(ws)));
        }
    }

    fn row_at(hit: Option<(Rect, usize)>, pos: Position) -> Option<usize> {
        let (area, offset) = hit?;
        let inner = area.inner(Margin {
            horizontal: 1,
            vertical: 1,
        });
        inner
            .contains(pos)
            .then(|| offset + (pos.y - inner.y) as usize)
    }

    fn ws_row_at(&self, pos: Position) -> Option<usize> {
        Self::row_at(self.ws_hit.get(), pos).filter(|&i| i < self.snap.workspaces.len())
    }

    fn on_button(&self, pos: Position) -> bool {
        self.button_hit.get().is_some_and(|r| r.contains(pos))
    }

    fn on_mouse(&mut self, m: MouseEvent) {
        let pos = Position {
            x: m.column,
            y: m.row,
        };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => self.mouse_down(pos),
            MouseEventKind::Down(MouseButton::Right) => self.right_click(pos),
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(d) = &mut self.drag {
                    d.pos = pos;
                    d.active |= pos != d.origin;
                }
            }
            MouseEventKind::Up(MouseButton::Left) => self.mouse_up(pos),
            MouseEventKind::ScrollDown => self.scroll(pos, 1),
            MouseEventKind::ScrollUp => self.scroll(pos, -1),
            _ => {}
        }
    }

    fn scroll(&mut self, pos: Position, delta: i64) {
        match &mut self.mode {
            Mode::Dest { cursor, query, .. } => {
                let n = dest_rows(&self.snap, query).len() as i64;
                *cursor = (*cursor as i64 + delta).clamp(0, n - 1) as usize;
                return;
            }
            Mode::Normal | Mode::Filter => {}
            _ => return,
        }
        let tabs_len = self.visible_tabs().len();
        if Self::row_at(self.ws_hit.get(), pos).is_some() {
            self.focus = Focus::Workspaces;
            self.step(delta, tabs_len);
        } else if Self::row_at(self.tab_hit.get(), pos).is_some() {
            self.focus = Focus::Tabs;
            self.step(delta, tabs_len);
        }
    }

    fn mouse_down(&mut self, pos: Position) {
        let in_modal = self.modal_hit.get().is_some_and(|(a, _)| a.contains(pos));
        match &mut self.mode {
            Mode::Help => {
                self.mode = Mode::Normal;
                return;
            }
            Mode::Dest {
                cursor,
                tabs,
                query,
                ..
            } => {
                let rows = dest_rows(&self.snap, query);
                if let Some(i) = Self::row_at(self.modal_hit.get(), pos).filter(|&i| i < rows.len())
                {
                    *cursor = i;
                    let tabs = std::mem::take(tabs);
                    let query = std::mem::take(query);
                    self.choose_dest(rows[i], tabs, &query);
                } else if !in_modal {
                    self.mode = Mode::Normal;
                }
                return;
            }
            Mode::Menu { tab_id, .. } => {
                if let Some(i) = Self::row_at(self.modal_hit.get(), pos).filter(|&i| i < MENU.len())
                {
                    let id = std::mem::take(tab_id);
                    self.menu_choose(id, i);
                } else {
                    self.mode = Mode::Normal;
                }
                return;
            }
            Mode::ConfirmClose { tab_id } => {
                match self.confirm_hit.get() {
                    Some((close, _)) if close.contains(pos) => {
                        let id = std::mem::take(tab_id);
                        self.mode = Mode::Normal;
                        self.status = Some(("Closing…".into(), false));
                        self.pending = Some(Action::Close(id));
                    }
                    Some((_, cancel)) if cancel.contains(pos) || !in_modal => {
                        self.mode = Mode::Normal
                    }
                    _ => {}
                }
                return;
            }
            Mode::NewName { .. } => {
                if !in_modal {
                    self.mode = Mode::Normal;
                }
                return;
            }
            Mode::Filter => self.mode = Mode::Normal, // keep the filter, act on the click
            Mode::Normal => {}
        }

        if self.on_button(pos) {
            self.open_create();
        } else if let Some(i) = self.ws_row_at(pos) {
            self.focus = Focus::Workspaces;
            self.filter.clear();
            self.ws_cursor = i;
            self.tab_cursor = 0;
        } else if let Some(i) = Self::row_at(self.tab_hit.get(), pos) {
            if i >= self.visible_tabs().len() {
                return;
            }
            self.focus = Focus::Tabs;
            self.tab_cursor = i;
            let Some(id) = self.cursor_tab().map(|t| t.tab_id.clone()) else {
                return;
            };
            // Dragging a selected tab drags the whole selection; otherwise just that tab.
            let tabs = if self.selected.contains(&id) {
                self.targets()
            } else {
                vec![id.clone()]
            };
            self.drag = Some(Drag {
                tab_id: id,
                tabs,
                origin: pos,
                pos,
                active: false,
            });
        }
    }

    fn right_click(&mut self, pos: Position) {
        if !matches!(self.mode, Mode::Normal | Mode::Filter | Mode::Menu { .. }) {
            return;
        }
        self.drag = None;
        let Some(i) = Self::row_at(self.tab_hit.get(), pos) else {
            self.mode = Mode::Normal;
            return;
        };
        if i >= self.visible_tabs().len() {
            self.mode = Mode::Normal;
            return;
        }
        self.focus = Focus::Tabs;
        self.tab_cursor = i;
        if let Some(id) = self.cursor_tab().map(|t| t.tab_id.clone()) {
            // Open just below and right of the pointer so the row stays readable.
            self.mode = Mode::Menu {
                tab_id: id,
                at: Position {
                    x: pos.x + 1,
                    y: pos.y + 1,
                },
                cursor: 0,
            };
        }
    }

    fn mouse_up(&mut self, pos: Position) {
        let Some(d) = self.drag.take() else { return };
        if !d.active {
            // A plain click toggles selection.
            if !self.selected.remove(&d.tab_id) {
                self.selected.insert(d.tab_id);
            }
            return;
        }
        if self.on_button(pos) {
            self.open_new_name(d.tabs);
        } else if let Some(i) = self.ws_row_at(pos) {
            let ws = self.snap.workspaces[i].workspace_id.clone();
            if d.tabs
                .iter()
                .all(|t| self.snap.tab(t).is_some_and(|t| t.workspace_id == ws))
            {
                self.status = Some(("Already in that workspace".into(), false));
            } else {
                self.status = Some(("Moving…".into(), false));
                self.pending = Some(Action::Move(d.tabs, Dest::Workspace(ws)));
            }
        }
    }

    fn drag_label(&self, tabs: &[String]) -> String {
        match tabs {
            [one] => self
                .snap
                .tab(one)
                .map(|t| t.label.clone())
                .unwrap_or_default(),
            many => format!("{} tabs", many.len()),
        }
    }

    /// Prompt for a workspace name; `tabs` get moved into it.
    fn open_new_name(&mut self, tabs: Vec<String>) {
        let suggestion = tabs
            .first()
            .and_then(|id| self.snap.tab(id))
            .map(|t| t.label.clone())
            .filter(|l| !l.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or_default();
        self.mode = Mode::NewName {
            input: suggestion,
            tabs,
        };
    }

    /// The "+ New workspace" button: takes the selection along if there is one.
    fn open_create(&mut self) {
        let tabs = if self.selected.is_empty() {
            vec![]
        } else {
            self.targets()
        };
        self.open_new_name(tabs);
    }

    fn key_normal(&mut self, k: KeyEvent) {
        let tabs_len = self.visible_tabs().len();
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.tab_cursor = 0;
                } else {
                    self.selected.clear();
                }
            }
            KeyCode::Char('?') => self.mode = Mode::Help,
            KeyCode::Char('/') => {
                self.mode = Mode::Filter;
                self.focus = Focus::Tabs;
            }
            KeyCode::Char('r') => {
                self.refresh();
                self.status = Some(("Refreshed".into(), false));
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = if self.focus == Focus::Tabs {
                    Focus::Workspaces
                } else {
                    Focus::Tabs
                }
            }
            KeyCode::Left | KeyCode::Char('h') => self.focus = Focus::Workspaces,
            KeyCode::Right | KeyCode::Char('l') => self.focus = Focus::Tabs,
            KeyCode::Down | KeyCode::Char('j') => self.step(1, tabs_len),
            KeyCode::Up | KeyCode::Char('k') => self.step(-1, tabs_len),
            KeyCode::PageDown | KeyCode::Char('J') => self.step(10, tabs_len),
            KeyCode::PageUp | KeyCode::Char('K') => self.step(-10, tabs_len),
            KeyCode::Home => self.step(-10_000, tabs_len),
            KeyCode::End | KeyCode::Char('G') => self.step(10_000, tabs_len),
            KeyCode::Char(' ') => {
                if let Some(id) = self.cursor_tab().map(|t| t.tab_id.clone()) {
                    if !self.selected.remove(&id) {
                        self.selected.insert(id);
                    }
                    self.focus = Focus::Tabs;
                    self.step(1, tabs_len);
                }
            }
            KeyCode::Char('a') => {
                let ids: Vec<_> = self
                    .visible_tabs()
                    .iter()
                    .map(|t| t.tab_id.clone())
                    .collect();
                if ids.iter().all(|i| self.selected.contains(i)) {
                    ids.iter().for_each(|i| {
                        self.selected.remove(i);
                    });
                } else {
                    self.selected.extend(ids);
                }
            }
            KeyCode::Enter | KeyCode::Char('m')
                if self.focus == Focus::Tabs || k.code == KeyCode::Char('m') =>
            {
                self.open_dest(self.targets());
            }
            KeyCode::Enter => self.focus = Focus::Tabs,
            KeyCode::Char('n') | KeyCode::Char('N') => {
                let t = self.targets();
                if !t.is_empty() {
                    self.open_new_name(t);
                }
            }
            KeyCode::Char('c') => self.open_create(),
            KeyCode::Char('g') | KeyCode::Char('o') => {
                if let Some(t) = self.cursor_tab().map(|t| t.tab_id.clone()) {
                    self.switch_to(&t);
                }
            }
            KeyCode::Char('x') | KeyCode::Delete => {
                if let Some(t) = self.cursor_tab().map(|t| t.tab_id.clone()) {
                    self.ask_close(t);
                }
            }
            KeyCode::Char('u') => {
                self.status = Some(("Reopening…".into(), false));
                self.pending = Some(Action::Reopen);
            }
            KeyCode::Menu | KeyCode::Char('.') => {
                // Keyboard equivalent of right-click, next to the cursor row.
                if let (Some(t), Some((area, offset))) = (
                    self.cursor_tab().map(|t| t.tab_id.clone()),
                    self.tab_hit.get(),
                ) {
                    let y = area.y + 1 + (self.tab_cursor.saturating_sub(offset)) as u16;
                    self.mode = Mode::Menu {
                        tab_id: t,
                        at: Position { x: area.x + 4, y },
                        cursor: 0,
                    };
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, d: i64, tabs_len: usize) {
        let (cur, len) = match self.focus {
            Focus::Workspaces => (&mut self.ws_cursor, self.snap.workspaces.len()),
            Focus::Tabs => (&mut self.tab_cursor, tabs_len),
        };
        if len == 0 {
            return;
        }
        *cur = (*cur as i64 + d).clamp(0, len as i64 - 1) as usize;
        if self.focus == Focus::Workspaces {
            self.tab_cursor = 0;
        }
    }

    // ---------- rendering ----------

    fn draw(&self, f: &mut Frame) {
        let [main, detail, footer] = Layout::vertical([
            Constraint::Min(5),
            Constraint::Length(6),
            Constraint::Length(1),
        ])
        .areas(f.area());
        let ws_width = self
            .snap
            .workspaces
            .iter()
            .map(|w| w.label.chars().count())
            .max()
            .unwrap_or(10) as u16
            + 14;
        let [left, right] = Layout::horizontal([
            Constraint::Length(ws_width.clamp(22, 40)),
            Constraint::Min(30),
        ])
        .areas(main);

        let [ws_list, button] =
            Layout::vertical([Constraint::Min(3), Constraint::Length(3)]).areas(left);

        self.draw_workspaces(f, ws_list);
        self.draw_button(f, button);
        self.draw_tabs(f, right);
        self.draw_detail(f, detail);
        self.draw_footer(f, footer);

        match &self.mode {
            Mode::Dest {
                cursor,
                tabs,
                query,
                typing,
            } => self.draw_dest(f, *cursor, tabs, query, *typing),
            Mode::Menu { at, cursor, .. } => self.draw_menu(f, *at, *cursor),
            Mode::ConfirmClose { tab_id } => self.draw_confirm(f, tab_id),
            Mode::NewName { input, tabs } => self.draw_new_name(f, input, tabs.len()),
            Mode::Help => draw_help(f),
            _ => {}
        }
        self.draw_drag_chip(f);
    }

    fn panel(&self, title: Line<'static>, active: bool) -> Block<'static> {
        let style = if active {
            Style::new().fg(ACCENT)
        } else {
            Style::new().fg(Color::DarkGray)
        };
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(style)
            .title(title)
    }

    fn draw_workspaces(&self, f: &mut Frame, area: Rect) {
        let active = self.focus == Focus::Workspaces && !self.global_search();
        let items: Vec<ListItem> = self
            .snap
            .workspaces
            .iter()
            .map(|w| {
                let sel = self
                    .snap
                    .tabs_in(&w.workspace_id)
                    .filter(|t| self.selected.contains(&t.tab_id))
                    .count();
                let mut spans = vec![
                    status_glyph(w.agent_status.as_deref()),
                    Span::raw(" "),
                    Span::styled(w.label.clone(), Style::new().bold()),
                    Span::styled(
                        format!("  {}", w.tab_count),
                        Style::new().fg(Color::DarkGray),
                    ),
                ];
                if sel > 0 {
                    spans.push(Span::styled(
                        format!(" ●{sel}"),
                        Style::new().fg(Color::Magenta),
                    ));
                }
                ListItem::new(Line::from(spans))
            })
            .collect();
        let drop = self.active_drag().and_then(|d| self.ws_row_at(d.pos));
        let (style, symbol) = if drop.is_some() {
            (drop_style(), "⇢")
        } else {
            (hl(active), "▌")
        };
        let list = List::new(items)
            .block(self.panel(
                Line::from(" Workspaces ").bold(),
                active || self.active_drag().is_some(),
            ))
            .highlight_style(style)
            .highlight_symbol(symbol);
        let sel = drop.or((!self.global_search()).then_some(self.ws_cursor));
        let mut st = ListState::default().with_selected(sel);
        f.render_stateful_widget(list, area, &mut st);
        self.ws_hit.set(Some((area, st.offset())));
    }

    fn draw_tabs(&self, f: &mut Frame, area: Rect) {
        let active = self.focus == Focus::Tabs;
        let tabs = self.visible_tabs();
        let global = self.global_search();
        let items: Vec<ListItem> = tabs
            .iter()
            .map(|t| {
                let checked = self.selected.contains(&t.tab_id);
                let mut spans = vec![
                    Span::styled(
                        if checked { "◉ " } else { "○ " },
                        if checked {
                            Style::new().fg(Color::Magenta).bold()
                        } else {
                            Style::new().fg(Color::DarkGray)
                        },
                    ),
                    status_glyph(t.agent_status.as_deref()),
                    Span::raw(" "),
                ];
                if global {
                    let ws = self
                        .snap
                        .workspace(&t.workspace_id)
                        .map(|w| w.label.as_str())
                        .unwrap_or("?");
                    spans.push(Span::styled(
                        format!("{ws} › "),
                        Style::new().fg(Color::Blue),
                    ));
                }
                spans.push(Span::styled(t.label.clone(), Style::new().bold()));
                if t.pane_count > 1 {
                    spans.push(Span::styled(
                        format!(" [{}]", t.pane_count),
                        Style::new().fg(Color::Yellow),
                    ));
                }
                let title = self.title_of(t);
                if !title.is_empty() && title != t.label {
                    spans.push(Span::styled(
                        format!("  {title}"),
                        Style::new().fg(Color::DarkGray),
                    ));
                }
                ListItem::new(Line::from(spans))
            })
            .collect();

        let title = if global {
            Line::from(vec![
                Span::raw(" Search "),
                Span::styled(format!("“{}”", self.filter), Style::new().fg(Color::Yellow)),
                Span::raw(format!(
                    " · {} match(es) across all workspaces ",
                    tabs.len()
                )),
            ])
        } else {
            let name = self
                .snap
                .workspaces
                .get(self.ws_cursor)
                .map(|w| w.label.clone())
                .unwrap_or_default();
            Line::from(vec![
                Span::raw(" Tabs in "),
                Span::styled(name, Style::new().bold()),
                Span::raw(" "),
            ])
        };
        let mut block = self.panel(title, active);
        if !self.selected.is_empty() {
            block = block.title_bottom(
                Line::from(format!(" {} selected ", self.selected.len()))
                    .fg(Color::Magenta)
                    .right_aligned(),
            );
        }
        let list = List::new(items)
            .block(block)
            .highlight_style(hl(active))
            .highlight_symbol("▌");
        let mut st =
            ListState::default().with_selected((!tabs.is_empty()).then_some(self.tab_cursor));
        f.render_stateful_widget(list, area, &mut st);
        self.tab_hit.set(Some((area, st.offset())));
    }

    fn draw_detail(&self, f: &mut Frame, area: Rect) {
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(Color::DarkGray))
            .title(" Panes ");
        let lines: Vec<Line> = match self.cursor_tab() {
            None => vec![Line::from("No tab").dim()],
            Some(t) => self
                .snap
                .panes_in(&t.tab_id)
                .map(|p| {
                    let cwd = crate::plan::home_abbrev(p.cwd.as_deref().unwrap_or_default());
                    Line::from(vec![
                        status_glyph(p.agent_status.as_deref()),
                        Span::styled(
                            format!(" {:<8}", p.agent.clone().unwrap_or_else(|| "shell".into())),
                            Style::new().fg(ACCENT),
                        ),
                        Span::styled(format!("{cwd}  "), Style::new().fg(Color::Blue)),
                        Span::raw(p.terminal_title_stripped.clone().unwrap_or_default()),
                        Span::styled(format!("  {}", p.pane_id), Style::new().fg(Color::DarkGray)),
                    ])
                })
                .collect(),
        };
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_footer(&self, f: &mut Frame, area: Rect) {
        let line = match (&self.mode, &self.status) {
            _ if self.active_drag().is_some() => Line::from(Span::styled(
                " Drop on a workspace or ＋ New workspace · release anywhere else to cancel",
                Style::new().fg(Color::Magenta),
            )),
            (Mode::Filter, _) => Line::from(vec![
                Span::styled(" / ", Style::new().fg(Color::Black).bg(Color::Yellow)),
                Span::raw(format!(" {}▏", self.filter)),
                Span::styled(
                    "   enter: done  esc: clear",
                    Style::new().fg(Color::DarkGray),
                ),
            ]),
            (_, Some((msg, err))) => Line::from(Span::styled(
                format!(" {msg}"),
                if *err {
                    Style::new().fg(Color::Red)
                } else {
                    Style::new().fg(Color::Green)
                },
            )),
            _ => keys_line(&[
                ("space", "select"),
                ("a", "all"),
                ("m/⏎", "move"),
                ("n", "move→new"),
                ("/", "search"),
                ("g", "go to"),
                ("x", "close"),
                ("u", "undo"),
                ("?", "help"),
                ("q", "quit"),
            ]),
        };
        f.render_widget(Paragraph::new(line), area);
    }

    fn draw_menu(&self, f: &mut Frame, at: Position, cursor: usize) {
        let full = f.area();
        let (w, h) = (16u16, MENU.len() as u16 + 2);
        let area = Rect {
            x: at.x.min(full.width.saturating_sub(w)),
            y: if at.y + h <= full.height {
                at.y
            } else {
                at.y.saturating_sub(h - 1)
            },
            width: w.min(full.width),
            height: h.min(full.height),
        };
        f.render_widget(Clear, area);
        let items: Vec<ListItem> = MENU
            .iter()
            .map(|m| {
                let style = if m.starts_with("Close") {
                    Style::new().fg(Color::Red)
                } else {
                    Style::new()
                };
                ListItem::new(Line::from(format!(" {m}")).style(style))
            })
            .collect();
        let list = List::new(items)
            .block(
                Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(Style::new().fg(ACCENT)),
            )
            .highlight_style(hl(true));
        let mut st = ListState::default().with_selected(Some(cursor));
        f.render_stateful_widget(list, area, &mut st);
        self.modal_hit.set(Some((area, 0)));
    }

    fn draw_confirm(&self, f: &mut Frame, tab_id: &str) {
        let Some(t) = self.snap.tab(tab_id) else {
            return;
        };
        let panes: Vec<_> = self.snap.panes_in(tab_id).collect();
        let mut lines = vec![Line::from("")];
        for p in &panes {
            let what = p.agent.clone().unwrap_or_else(|| "shell".into());
            let title = p.terminal_title_stripped.clone().unwrap_or_default();
            let cwd = crate::plan::home_abbrev(p.cwd.as_deref().unwrap_or_default());
            lines.push(Line::from(vec![
                Span::raw("  "),
                status_glyph(p.agent_status.as_deref()),
                Span::styled(format!(" {what:<8}"), Style::new().fg(ACCENT)),
                Span::styled(format!("{cwd}  "), Style::new().fg(Color::Blue)),
                Span::styled(title, Style::new().fg(Color::DarkGray)),
            ]));
        }
        let resumable = panes
            .iter()
            .filter(|p| tabs::resume_command(p).is_some())
            .count();
        lines.push(Line::from(""));
        lines.push(Line::from(
            "  Ends every process in this tab. Undo (u) brings back the",
        ));
        lines.push(Line::from(if resumable > 0 {
            "  layout, folders, label and position, and resumes agent sessions."
        } else {
            "  layout, folders, label and position, but not running programs."
        }));
        lines.push(Line::from(""));
        let ws_gone = self.snap.tabs_in(&t.workspace_id).count() == 1;
        if ws_gone {
            let name = self
                .snap
                .workspace(&t.workspace_id)
                .map(|w| w.label.clone())
                .unwrap_or_default();
            lines.insert(
                lines.len() - 1,
                Line::from(format!("  Last tab in “{name}”: the workspace closes too."))
                    .fg(Color::Yellow),
            );
        }
        let h = lines.len() as u16 + 3;
        let area = centered(f.area(), 72, h);
        self.modal_hit.set(Some((area, 0)));
        f.render_widget(Clear, area);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(Color::Red))
            .title(Line::from(format!(" Close “{}”? ", t.label)).bold())
            .title_bottom(Line::from(" y/⏎ close · n/esc cancel ").fg(Color::DarkGray));
        f.render_widget(Paragraph::new(lines).block(block), area);

        // Buttons on the last inner row.
        let y = (area.y + area.height).saturating_sub(3);
        let close = Rect {
            x: (area.x + area.width).saturating_sub(25),
            y,
            width: 11,
            height: 1,
        };
        let cancel = Rect {
            x: (area.x + area.width).saturating_sub(13),
            y,
            width: 10,
            height: 1,
        };
        f.render_widget(
            Paragraph::new(" Close ")
                .centered()
                .style(Style::new().fg(Color::White).bg(Color::Red).bold()),
            close,
        );
        f.render_widget(
            Paragraph::new(" Cancel ")
                .centered()
                .style(Style::new().fg(Color::Black).bg(Color::Gray)),
            cancel,
        );
        self.confirm_hit.set(Some((close, cancel)));
    }

    fn draw_dest(
        &self,
        f: &mut Frame,
        cursor: usize,
        targets: &[String],
        query: &str,
        typing: bool,
    ) {
        let rows = dest_rows(&self.snap, query);
        // Size for the unfiltered list so the box doesn't jump while typing.
        let area = centered(
            f.area(),
            54,
            (self.snap.workspaces.len() as u16 + 5).min(f.area().height.saturating_sub(2)),
        );
        f.render_widget(Clear, area);
        let src: HashSet<_> = targets
            .iter()
            .filter_map(|id| self.snap.tab(id))
            .map(|t| t.workspace_id.clone())
            .collect();

        let items: Vec<ListItem> = rows
            .iter()
            .map(|row| match row {
                None if query.trim().is_empty() => ListItem::new(Line::from(vec![
                    Span::styled("＋ ", Style::new().fg(Color::Green).bold()),
                    Span::styled("New workspace…", Style::new().fg(Color::Green)),
                ])),
                None => ListItem::new(Line::from(vec![
                    Span::styled("＋ ", Style::new().fg(Color::Green).bold()),
                    Span::styled("New workspace ", Style::new().fg(Color::Green)),
                    Span::styled(
                        format!("“{}”", query.trim()),
                        Style::new().fg(Color::Green).bold(),
                    ),
                ])),
                Some(i) => {
                    let w = &self.snap.workspaces[*i];
                    let hits = fuzzy(query, &w.label).map(|(_, p)| p).unwrap_or_default();
                    let mut spans = vec![Span::raw("  ")];
                    for (ci, ch) in w.label.chars().enumerate() {
                        let st = if hits.contains(&ci) {
                            Style::new().bold().fg(Color::Yellow)
                        } else {
                            Style::new().bold()
                        };
                        spans.push(Span::styled(ch.to_string(), st));
                    }
                    spans.push(Span::styled(
                        format!("  {} tabs", w.tab_count),
                        Style::new().fg(Color::DarkGray),
                    ));
                    if src.len() == 1 && src.contains(&w.workspace_id) {
                        spans.push(Span::styled(
                            "  (source)",
                            Style::new().fg(Color::DarkGray).italic(),
                        ));
                    }
                    ListItem::new(Line::from(spans))
                }
            })
            .collect();

        let what = if targets.len() == 1 {
            self.snap
                .tab(&targets[0])
                .map(|t| format!("“{}”", t.label))
                .unwrap_or_default()
        } else {
            format!("{} tabs", targets.len())
        };
        let dest_ws = rows
            .get(cursor)
            .copied()
            .flatten()
            .and_then(|i| self.snap.workspaces.get(i))
            .map(|w| w.workspace_id.as_str());
        let emptied = self.emptied_workspaces(targets, dest_ws);
        let mut block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(ACCENT))
            .title(Line::from(format!(" Move {what} to… ")).bold());
        if !emptied.is_empty() {
            block = block.title_bottom(
                Line::from(format!(" closes empty: {} ", emptied.join(", "))).fg(Color::Yellow),
            );
        }
        let inner = block.inner(area);
        f.render_widget(block, area);
        let [search, _, list_area] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .areas(inner);
        let prompt = if typing || !query.is_empty() {
            Line::from(vec![
                Span::styled(" / ", Style::new().fg(Color::Black).bg(Color::Yellow)),
                Span::styled(
                    format!(" {query}{}", if typing { "▏" } else { "" }),
                    Style::new().bold(),
                ),
            ])
        } else {
            Line::from(Span::styled(
                " j/k move · / search · n new · ⏎ move · esc cancel",
                Style::new().fg(Color::DarkGray),
            ))
        };
        f.render_widget(Paragraph::new(prompt), search);
        f.render_widget(
            Paragraph::new(Line::from("─".repeat(inner.width as usize)).fg(Color::DarkGray)),
            Rect {
                y: search.y + 1,
                height: 1,
                ..search
            },
        );

        let list = List::new(items)
            .highlight_style(hl(true))
            .highlight_symbol("▌");
        let mut st = ListState::default().with_selected(Some(cursor));
        f.render_stateful_widget(list, list_area, &mut st);
        // row_at() expects a bordered area: report one whose inside is the list.
        let hit = Rect {
            x: list_area.x - 1,
            y: list_area.y - 1,
            width: list_area.width + 2,
            height: list_area.height + 2,
        };
        self.modal_hit.set(Some((hit, st.offset())));
    }

    fn active_drag(&self) -> Option<&Drag> {
        self.drag.as_ref().filter(|d| d.active)
    }

    fn draw_button(&self, f: &mut Frame, area: Rect) {
        self.button_hit.set(Some(area));
        let hot = self.active_drag().is_some_and(|d| self.on_button(d.pos));
        let style = if hot {
            drop_style()
        } else {
            Style::new().fg(Color::Green)
        };
        let label = if self.selected.is_empty() || self.active_drag().is_some() {
            "＋ New workspace".to_string()
        } else {
            format!("＋ New ws ({})", self.selected.len())
        };
        let p = Paragraph::new(Line::from(label).bold().centered())
            .style(style)
            .block(
                Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(style),
            );
        f.render_widget(p, area);
    }

    /// A little chip that follows the pointer while dragging.
    fn draw_drag_chip(&self, f: &mut Frame) {
        let Some(d) = self.active_drag() else { return };
        let text = format!(" ⇢ {} ", self.drag_label(&d.tabs));
        let full = f.area();
        let w = (text.chars().count() as u16).min(full.width);
        let x = (d.pos.x + 2).min(full.width.saturating_sub(w));
        let area = Rect {
            x,
            y: d.pos.y.min(full.height.saturating_sub(1)),
            width: w,
            height: 1,
        };
        f.render_widget(Clear, area);
        f.render_widget(
            Paragraph::new(text).style(Style::new().fg(Color::Black).bg(Color::Magenta).bold()),
            area,
        );
    }

    fn draw_new_name(&self, f: &mut Frame, input: &str, n: usize) {
        let area = centered(f.area(), 54, 5);
        self.modal_hit.set(Some((area, 0)));
        f.render_widget(Clear, area);
        let (title, hint) = if n == 0 {
            (" New workspace ".to_string(), " ⏎ create · esc cancel ")
        } else {
            (
                format!(
                    " New workspace for {n} tab{} ",
                    if n == 1 { "" } else { "s" }
                ),
                " ⏎ create & move · esc cancel ",
            )
        };
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(Color::Green))
            .title(Line::from(title).bold())
            .title_bottom(Line::from(hint).fg(Color::DarkGray));
        let text = vec![
            Line::from(""),
            Line::from(vec![
                Span::raw(" Name: "),
                Span::styled(format!("{input}▏"), Style::new().bold()),
            ]),
        ];
        f.render_widget(Paragraph::new(text).block(block), area);
    }
}

/// Index of the workspace the move picker starts on: the first one that
/// isn't a source of the move (row 0 is "New workspace").
fn dest_default(snap: &Snapshot, tabs: &[String]) -> usize {
    let src: HashSet<&str> = tabs
        .iter()
        .filter_map(|id| snap.tab(id))
        .map(|t| t.workspace_id.as_str())
        .collect();
    snap.workspaces
        .iter()
        .position(|w| !src.contains(w.workspace_id.as_str()))
        .map_or(0, |i| i + 1)
}

/// Rows of the move picker: `None` is "New workspace", `Some(i)` a workspace
/// index. Unfiltered, "New" comes first; filtered, matches come first, best
/// first, and "New <query>" last.
fn dest_rows(snap: &Snapshot, query: &str) -> Vec<Option<usize>> {
    if query.trim().is_empty() {
        return std::iter::once(None)
            .chain((0..snap.workspaces.len()).map(Some))
            .collect();
    }
    let mut hits: Vec<(i64, usize)> = snap
        .workspaces
        .iter()
        .enumerate()
        .filter_map(|(i, w)| fuzzy(query, &w.label).map(|(s, _)| (s, i)))
        .collect();
    hits.sort_by_key(|&(s, i)| (std::cmp::Reverse(s), i));
    hits.into_iter()
        .map(|(_, i)| Some(i))
        .chain(std::iter::once(None))
        .collect()
}

/// Case-insensitive fuzzy match: every query character must appear in
/// `text` in order. Returns a score (higher is better) and the matched char
/// positions. Rewards consecutive runs, word starts and an early first match.
fn fuzzy(query: &str, text: &str) -> Option<(i64, Vec<usize>)> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if q.is_empty() {
        return Some((0, vec![]));
    }
    let t: Vec<char> = text.chars().collect();
    let lower: Vec<char> = t
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let word_start = |i: usize| {
        i == 0 || !t[i - 1].is_alphanumeric() || (t[i - 1].is_lowercase() && t[i].is_uppercase())
    };
    // Try every start of the first character; keep the best greedy match.
    let mut best: Option<(i64, Vec<usize>)> = None;
    for start in (0..lower.len()).filter(|&i| lower[i] == q[0]) {
        let mut pos = vec![start];
        let mut j = start + 1;
        for &qc in &q[1..] {
            // Prefer a word start, else the next occurrence.
            let rest = j..lower.len();
            let next = rest
                .clone()
                .find(|&i| lower[i] == qc && (i == j || word_start(i)))
                .or_else(|| rest.clone().find(|&i| lower[i] == qc));
            match next {
                Some(i) => {
                    pos.push(i);
                    j = i + 1;
                }
                None => break,
            }
        }
        if pos.len() < q.len() {
            continue;
        }
        let mut score = 100 - start.min(50) as i64;
        for (k, &p) in pos.iter().enumerate() {
            if word_start(p) {
                score += 30;
            }
            if k > 0 {
                let gap = (p - pos[k - 1] - 1) as i64;
                score += if gap == 0 { 40 } else { -gap.min(20) };
            }
        }
        score -= (t.len() as i64 - q.len() as i64).max(0);
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, pos));
        }
    }
    best
}

fn draw_help(f: &mut Frame) {
    let rows = [
        ("j/k ↑/↓", "move cursor (J/K page, Home/End or G)"),
        ("h/l ←/→ tab", "switch between workspaces and tabs"),
        (
            "space, click",
            "select / unselect tab (click a workspace to open it)",
        ),
        (
            "drag",
            "drag tab(s) onto a workspace or ＋ New workspace to move",
        ),
        ("a", "select all visible tabs (toggle)"),
        ("esc", "clear search, then selection"),
        ("/", "search tabs in ALL workspaces (label, title, cwd)"),
        (
            "m / enter",
            "move selection (or cursor tab) to a workspace; / to filter",
        ),
        ("n", "move selection into a new workspace"),
        (
            "c, ＋ button",
            "create a workspace (takes the selection along)",
        ),
        ("g, o", "switch herdr to the cursor tab (sheprd stays open)"),
        ("right-click, .", "tab menu: Switch to · Move to… · Close…"),
        ("x, delete", "close the cursor tab (asks first)"),
        ("u", "undo close: reopen the last closed tab"),
        ("r", "refresh now (auto-refreshes every 3s)"),
        ("q, /exit", "quit"),
    ];
    let area = centered(f.area(), 84, rows.len() as u16 + 5);
    f.render_widget(Clear, area);
    let mut lines = vec![Line::from("")];
    lines.extend(rows.iter().map(|(k, d)| {
        Line::from(vec![
            Span::styled(format!("  {k:<16}"), Style::new().fg(ACCENT).bold()),
            Span::raw(*d),
        ])
    }));
    lines.push(Line::from(""));
    lines.push(Line::from("  Split layouts are preserved. Emptied workspaces close.").dim());
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ACCENT))
        .title(" herdr-sheprd ".bold());
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
}

fn drop_style() -> Style {
    Style::new()
        .fg(Color::Black)
        .bg(Color::Magenta)
        .add_modifier(Modifier::BOLD)
}

fn hl(active: bool) -> Style {
    if active {
        Style::new()
            .bg(Color::Rgb(40, 50, 70))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(Color::Rgb(35, 35, 40))
    }
}

fn status_glyph(s: Option<&str>) -> Span<'static> {
    match s {
        Some("working") => Span::styled("◐", Style::new().fg(Color::Yellow)),
        Some("blocked") => Span::styled("●", Style::new().fg(Color::Red)),
        Some("done") => Span::styled("✓", Style::new().fg(Color::Green)),
        Some("idle") => Span::styled("○", Style::new().fg(Color::Gray)),
        _ => Span::styled("·", Style::new().fg(Color::DarkGray)),
    }
}

fn keys_line(keys: &[(&str, &str)]) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (k, d) in keys {
        spans.push(Span::styled(k.to_string(), Style::new().fg(ACCENT).bold()));
        spans.push(Span::styled(
            format!(" {d}   "),
            Style::new().fg(Color::DarkGray),
        ));
    }
    Line::from(spans)
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use super::fuzzy;

    #[test]
    fn fuzzy_matches_subsequence_case_insensitively() {
        assert!(fuzzy("bil", "Billing").is_some());
        assert!(fuzzy("BLNG", "billing").is_some());
        assert!(fuzzy("pso", "Personal").is_some());
        assert!(fuzzy("xyz", "Personal").is_none());
        assert!(fuzzy("gnillib", "billing").is_none());
        assert_eq!(fuzzy("", "anything").unwrap().0, 0);
    }

    #[test]
    fn fuzzy_ranks_prefix_and_word_starts_higher() {
        let s = |q, t| fuzzy(q, t).unwrap().0;
        assert!(s("inf", "Infra") > s("inf", "Main fork"));
        assert!(s("hs", "herdr-sheprd") > s("hs", "hashes"));
        assert!(s("per", "Personal") > s("per", "Upper deck"));
    }

    #[test]
    fn fuzzy_reports_positions() {
        assert_eq!(fuzzy("hs", "herdr-sheprd").unwrap().1, vec![0, 6]);
        assert_eq!(fuzzy("ops", "Ops").unwrap().1, vec![0, 1, 2]);
    }
}
