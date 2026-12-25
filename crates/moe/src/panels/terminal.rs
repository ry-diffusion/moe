use std::time::Duration;

use gpui::{Context, KeyDownEvent, Window};

use crate::app::Moe;
use crate::tiles::Pane;

/// One tab of a session's Terminal pane, after Claude's (the agent can open, type into,
/// read and stop tabs; the user sees and controls the same tabs).
pub struct TermTab {
    pub id: u32,
    pub title: String,
    pub cwd: std::path::PathBuf,
    pub term: moe_term::Term,
    pub by_agent: bool,
    /// The `run_task` run this tab only follows: the tab goes when the run ends (card #1198). `None` once somebody typed in it.
    pub run: Option<String>,
    size: (u16, u16),
}

impl Moe {
    // ---- Terminal -----------------------------------------------------------------------

    /// The pane is drawn at `rows` × `cols`: opens the user's shell when the session has none, sizes the one on screen, keeps the redraw ticking.
    pub(crate) fn local_term_prepare(&mut self, sid: u64, rows: u16, cols: u16, cx: &mut Context<Self>) -> Result<(), String> {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        if self.panels.terms.get(&sid).is_none_or(Vec::is_empty) {
            self.open_term_tab(sid, &cwd, None, false, rows, cols).map_err(|e| e.to_string())?;
        }
        let active = self.panels.term_tab.get(&sid).copied();
        let tabs = self.panels.terms.get_mut(&sid).expect("opened above");
        let idx = tabs.iter().position(|t| Some(t.id) == active).unwrap_or(0);
        if tabs[idx].size != (rows, cols) {
            tabs[idx].term.resize(rows, cols);
            tabs[idx].size = (rows, cols);
        }
        self.ensure_term_ticking(cx);
        Ok(())
    }

    /// What the Terminal pane draws for `sid`: the tabs and the screen of the one on show.
    pub(crate) fn local_term_view(&self, sid: u64) -> Option<moe_ui::terminal::TermView> {
        use moe_ui::terminal::{TermCell, TermGrid, TermRgb, TermTabView, TermView};
        let tabs = self.panels.terms.get(&sid).filter(|t| !t.is_empty())?;
        let active = self.panels.term_tab.get(&sid).copied();
        let idx = tabs.iter().position(|t| Some(t.id) == active).unwrap_or(0);
        let grid = tabs[idx].term.snapshot();
        let c = |c: moe_term::Rgb| TermRgb { r: c.r, g: c.g, b: c.b };
        Some(TermView {
            tabs: tabs.iter().map(|t| TermTabView { id: t.id, title: t.term.title().unwrap_or_else(|| t.title.clone()), dead: t.term.exited() }).collect(),
            active: tabs[idx].id,
            exited: tabs[idx].term.exited(),
            grid: TermGrid {
                rows: grid.rows.iter().map(|r| r.iter().map(|x| TermCell { ch: x.ch, fg: c(x.fg), bg: x.bg.map(c), bold: x.bold, inverse: x.inverse }).collect()).collect(),
                cursor: grid.cursor,
                cursor_visible: grid.cursor_visible,
            },
        })
    }

    /// A click on tab `id`: show it and give it the keyboard.
    pub(crate) fn local_term_select(&mut self, sid: u64, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.term_tab.insert(sid, id);
        window.focus(&self.panels.term_focus, cx);
    }

    /// Opens a Terminal tab for `sid` running the user's login shell in `cwd`.
    pub fn open_term_tab(&mut self, sid: u64, cwd: &std::path::Path, title: Option<String>, by_agent: bool, rows: u16, cols: u16) -> moe_term::Result<u32> {
        let term = moe_term::Term::spawn(cwd, rows, cols)?;
        let id = self.panels.next_tab;
        self.panels.next_tab += 1;
        tracing::info!(sid, id, cwd = %cwd.display(), by_agent, rows, cols, "terminal tab opened");
        let title = title.unwrap_or_else(|| self.i18n.t("panel-terminal"));
        self.panels.terms.entry(sid).or_default().push(TermTab { id, title, cwd: cwd.to_path_buf(), term, by_agent, run: None, size: (rows, cols) });
        // The user's own shell stays on screen; an agent's first tab shows when there is none.
        if !by_agent || !self.panels.term_tab.contains_key(&sid) {
            self.panels.term_tab.insert(sid, id);
        }
        Ok(id)
    }

    /// The tab on screen for `sid`.
    pub fn active_term(&self, sid: u64) -> Option<&moe_term::Term> {
        let tabs = self.panels.terms.get(&sid)?;
        let active = self.panels.term_tab.get(&sid);
        tabs.iter().find(|t| Some(&t.id) == active).or(tabs.first()).map(|t| &t.term)
    }

    /// A session's tab by id; none or "0" is the one on screen (Claude's primary tab).
    fn term_tab_for(&self, sid: u64, tab: Option<&str>) -> Option<&TermTab> {
        let tabs = self.panels.terms.get(&sid)?;
        if let Some(t) = tab.filter(|t| !t.is_empty() && *t != "0") { tabs.iter().find(|x| x.id.to_string() == t) } else {
            let active = self.panels.term_tab.get(&sid);
            tabs.iter().find(|t| Some(&t.id) == active).or(tabs.first())
        }
    }

    /// Text `read_terminal` would see, to tell when new output arrived.
    pub fn term_probe(&self, sid: Option<u64>, tab: Option<&str>) -> Option<String> {
        self.term_tab_for(sid?, tab).map(|t| t.term.tail(50))
    }

    /// The agent's Terminal tools (Claude Desktop's `run_in_terminal`, `read_terminal`,
    /// `open_terminal_tab`, `list_terminal_tabs`, `stop_terminal_tab`).
    pub fn terminal_tool(&mut self, tool: &str, a: &serde_json::Value, from: Option<u64>, cx: &mut Context<Self>) -> Result<String, String> {
        use serde_json::json;
        let sid = from.ok_or("the Terminal tools work from inside a Moe session")?;
        let tab = a["tab_id"].as_str().map(str::to_string).or_else(|| a["tab_id"].as_u64().map(|n| n.to_string()));
        let result = match tool {
            "list_terminal_tabs" => {
                let tabs: Vec<serde_json::Value> = self.panels.terms.get(&sid).map_or_default(|v| {
                    v.iter().map(|t| json!({"tab_id": t.id.to_string(), "title": t.term.title().unwrap_or_else(|| t.title.clone()), "cwd": t.cwd, "running": !t.term.exited(), "opened_by_you": t.by_agent})).collect()
                });
                Ok(if tabs.is_empty() { "No Terminal tabs in this session.".into() } else { serde_json::to_string_pretty(&tabs).unwrap_or_default() })
            }
            "read_terminal" => {
                let lines = a["lines"].as_u64().unwrap_or(200).clamp(1, 1000) as usize;
                let t = self.term_tab_for(sid, tab.as_deref()).ok_or("No such Terminal tab (list_terminal_tabs shows them; the user has not opened one yet if there is none).")?;
                Ok(format!("[tab {} · {} · {}]\n{}", t.id, t.cwd.display(), if t.term.exited() { "shell ended" } else { "running" }, t.term.tail(lines)))
            }
            "run_in_terminal" | "open_terminal_tab" => {
                let command = a["command"].as_str().map(str::trim).filter(|c| !c.is_empty());
                if tool == "run_in_terminal" && command.is_none() {
                    return Err("command is required".into());
                }
                if command.is_some_and(|c| c.contains('\n')) {
                    return Err("command must be one line".into());
                }
                let existing = tab.as_deref().filter(|_| tool == "run_in_terminal").map(|t| {
                    self.term_tab_for(sid, Some(t)).filter(|x| !x.term.exited()).map(|x| x.id).ok_or_else(|| format!("No running tab \"{t}\"; omit tab_id to open a new one."))
                });
                let id = if let Some(r) = existing { r? } else {
                    let cwd = a["cwd"].as_str().map(std::path::PathBuf::from).filter(|p| p.is_absolute() && p.is_dir())
                        .or_else(|| self.sessions().get(sid).map(|s| s.cwd().to_path_buf()))
                        .unwrap_or_else(|| self.cwd.clone());
                    self.open_term_tab(sid, &cwd, a["title"].as_str().map(str::to_string), true, 30, 110).map_err(|e| e.to_string())?
                };
                let t = self.panels.terms.get_mut(&sid).and_then(|v| v.iter_mut().find(|t| t.id == id)).expect("tab just found or opened");
                if let Some(c) = command {
                    t.run = None;
                    tracing::info!(sid, tab = id, command = c, "agent typed into a terminal tab");
                    t.term.write(format!("{c}\r").as_bytes());
                }
                let info = json!({"tab_id": id.to_string(), "cwd": t.cwd}).to_string();
                Ok(format!("{info}\nRead its output with read_terminal {{\"tab_id\": \"{id}\", \"wait_for_output_ms\": 2000}}; stop it with stop_terminal_tab {{\"tab_id\": \"{id}\"}} (the user can too, with Ctrl-C in that tab)."))
            }
            "stop_terminal_tab" => {
                let t = tab.ok_or("tab_id is required")?;
                let tabs = self.panels.terms.get_mut(&sid).ok_or("No Terminal tabs in this session.")?;
                let i = tabs.iter().position(|x| x.id.to_string() == t).ok_or_else(|| format!("No tab \"{t}\"."))?;
                if !tabs[i].by_agent {
                    return Err("That is the user's tab: you can only stop tabs you opened.".into());
                }
                if a["close"].as_bool() == Some(true) {
                    tabs.remove(i);
                    tracing::info!(sid, tab = %t, "agent closed a terminal tab");
                    Ok(format!("Closed tab {t}."))
                } else {
                    tabs[i].term.write(b"\x03");
                    Ok(format!("Sent Ctrl-C to tab {t}."))
                }
            }
            other => Err(format!("unknown tool {other}")),
        };
        cx.notify();
        result
    }

    pub(crate) fn local_term_key(&mut self, sid: u64, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        // The shell ended (exit, ^D): any key opens a new one.
        if self.active_term(sid).is_some_and(moe_term::Term::exited) {
            let active = self.panels.term_tab.remove(&sid);
            if let Some(tabs) = self.panels.terms.get_mut(&sid) {
                tabs.retain(|t| Some(t.id) != active || !t.term.exited());
                if let Some(first) = tabs.first() {
                    self.panels.term_tab.insert(sid, first.id);
                }
            }
            tracing::info!(sid, "dead terminal tab closed");
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some(term) = self.active_term(sid) else { return };
        let m = &ev.keystroke.modifiers;
        if m.platform {
            return; // ⌘ shortcuts stay Moe's
        }
        let bytes = match (&ev.keystroke.key_char, m.control) {
            (Some(s), false) if !s.is_empty() => s.as_bytes().to_vec(),
            _ => moe_term::key_bytes_mode(&ev.keystroke.key, m.control, m.alt, m.shift, term.app_cursor()),
        };
        if !bytes.is_empty() {
            term.write(&bytes);
            // The shell is the user's from here on: it stays when the run it followed ends.
            let active = self.panels.term_tab.get(&sid).copied();
            if let Some(tabs) = self.panels.terms.get_mut(&sid)
                && let Some(i) = tabs.iter().position(|t| Some(t.id) == active).or((!tabs.is_empty()).then_some(0))
            {
                tabs[i].run = None;
            }
            cx.stop_propagation();
        }
    }

    /// Redraws the terminal while its panel is open and the shell writes.
    fn ensure_term_ticking(&mut self, cx: &mut Context<Self>) {
        if self.panels.ticking {
            return;
        }
        self.panels.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let go = this.update(cx, |this, cx| {
                    let open = this.board.is_none() && this.current_id().and_then(|s| this.layout_of(s)).is_some_and(|l| l.shows(Pane::Terminal));
                    if !open {
                        this.panels.ticking = false;
                        return false;
                    }
                    if this.current_id().and_then(|s| this.active_term(s)).is_some_and(moe_term::Term::changed) {
                        cx.notify();
                    }
                    true
                });
                if !matches!(go, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}
