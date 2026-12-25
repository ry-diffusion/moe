use std::time::Duration;

use gpui::{Context, KeyDownEvent, Window};

use crate::app::Moe;
use crate::tiles::Pane;
use moe_host::terminals::{self, NewTab, OpenError};

impl Moe {
    // ---- Terminal -----------------------------------------------------------------------

    /// The pane is drawn at `rows` × `cols`: opens the user's shell when the session has none, sizes the one on screen, keeps the redraw ticking.
    pub(crate) fn local_term_prepare(&mut self, sid: u64, rows: u16, cols: u16, cx: &mut Context<Self>) -> Result<(), String> {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let empty = self.panels.terms.lock().of.get(&sid).is_none_or(Vec::is_empty);
        if empty {
            self.open_term_tab(sid, &cwd, None, false, rows, cols).map_err(|e| e.to_string())?;
        }
        if let Some(t) = self.panels.terms.lock().active(sid) {
            t.resize(rows, cols);
        }
        self.ensure_term_ticking(cx);
        Ok(())
    }

    /// What the Terminal pane draws for `sid`: the tabs and the screen of the one on show.
    pub(crate) fn local_term_view(&self, sid: u64) -> Option<moe_ui::terminal::TermView> {
        use moe_ui::terminal::{TermCell, TermGrid, TermRgb, TermTabView, TermView};
        let all = self.panels.terms.lock();
        let tabs = all.of.get(&sid).filter(|t| !t.is_empty())?;
        let active = all.shown.get(&sid).copied();
        let idx = tabs.iter().position(|t| Some(t.id) == active).unwrap_or(0);
        let grid = tabs[idx].term.snapshot();
        let c = |c: moe_term::Rgb| TermRgb { r: c.r, g: c.g, b: c.b };
        Some(TermView {
            tabs: tabs.iter().map(|t| TermTabView { id: t.id, title: t.name(), dead: t.term.exited() }).collect(),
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
        self.panels.terms.lock().shown.insert(sid, id);
        window.focus(&self.panels.term_focus, cx);
    }

    /// Opens a Terminal tab for `sid` running the user's login shell in `cwd`.
    pub fn open_term_tab(&mut self, sid: u64, cwd: &std::path::Path, title: Option<String>, by_agent: bool, rows: u16, cols: u16) -> Result<u32, OpenError> {
        let title = title.unwrap_or_else(|| self.i18n.t("panel-terminal"));
        terminals::open(&self.panels.terms, sid, NewTab { cwd, title, by_agent, rows, cols })
    }

    /// The tab on screen for `sid`.
    pub fn active_term(&self, sid: u64) -> Option<std::sync::Arc<moe_term::Term>> {
        self.panels.terms.lock().active(sid).map(|t| t.term.clone())
    }

    /// Text `read_terminal` would see, to tell when new output arrived.
    pub fn term_probe(&self, sid: Option<u64>, tab: Option<&str>) -> Option<String> {
        self.panels.terms.probe(sid?, tab)
    }

    /// The agent's Terminal tools, on the tabs this window shows ([`terminals::agent_tool`]).
    pub fn terminal_tool(&mut self, tool: &str, a: &serde_json::Value, from: Option<u64>, cx: &mut Context<Self>) -> Result<String, String> {
        let sid = from.ok_or(terminals::NO_SESSION)?;
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let result = terminals::agent_tool(&self.panels.terms, tool, a, sid, &cwd, self.i18n.t("panel-terminal"));
        cx.notify();
        result
    }

    pub(crate) fn local_term_key(&mut self, sid: u64, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        // The shell ended (exit, ^D): any key opens a new one.
        if self.active_term(sid).is_some_and(|t| t.exited()) {
            let mut tabs = self.panels.terms.lock();
            let dead = tabs.active(sid).map(|t| t.id);
            tabs.close(|_, t| Some(t.id) == dead);
            drop(tabs);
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
            if let Some(t) = self.panels.terms.lock().active(sid) {
                t.type_in(&bytes);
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
                    if this.current_id().and_then(|s| this.active_term(s)).is_some_and(|t| t.changed()) {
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
