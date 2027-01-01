//! The Terminal tabs of the sessions (card MOE-1105): one registry in the Host's process, used by the current app's pane, by the agents'
//! terminal tools and by the `term_*` commands of a client. A tab is the user's login shell; its scrollback is capped by `moe-term`.
//!
//! The shells do not go through the actor: whoever holds a [`Terminals`] locks it for a moment, so a frame of the window never waits for the
//! Host. Opening a shell is slow, so [`open`] does it outside the lock.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use moe_core::resources::Owner;
use moe_core::tasks::record::Record;
use moe_term::Term;

/// A client that read a tab this recently still has it on screen.
const WATCHED: Duration = Duration::from_secs(10);
/// How many tabs one session holds: each is a shell and up to 10,000 lines of scrollback.
pub const MAX_TABS: usize = 32;

/// One tab of a session's Terminal pane, after Claude's (the agent can open, type into, read and stop tabs; the user sees and controls the
/// same tabs).
pub struct TermTab {
    pub id: u32,
    pub title: String,
    pub cwd: PathBuf,
    pub term: Arc<Term>,
    pub by_agent: bool,
    /// The `run_task` run this tab only follows: the tab goes when the run ends (card #1198). `None` once somebody typed in it.
    pub run: Option<String>,
    size: (u16, u16),
    read_at: Option<Instant>,
}

impl TermTab {
    /// The title the shell gave itself, else the one it was opened with.
    pub fn name(&self) -> String {
        self.term.title().unwrap_or_else(|| self.title.clone())
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        if self.size != (rows, cols) {
            self.term.resize(rows, cols);
            self.size = (rows, cols);
        }
    }

    /// What somebody typed. The shell is theirs from here on: it stays when the run it followed ends.
    pub fn type_in(&mut self, bytes: &[u8]) {
        self.run = None;
        self.term.write(bytes);
    }
}

#[derive(Default)]
pub struct Tabs {
    /// Session → its tabs (the user's and the ones its agent opened).
    pub of: HashMap<u64, Vec<TermTab>>,
    /// Session → the tab the window shows. A client keeps its own pick.
    pub shown: HashMap<u64, u32>,
    /// The `run_task` runs that already got a tab (card #824): each gets one at most once by itself.
    pub followed: HashSet<String>,
    last: u32,
}

/// The registry, shared by the window and the Host.
#[derive(Clone, Default)]
pub struct Terminals(Arc<Mutex<Tabs>>);

impl Terminals {
    pub fn lock(&self) -> MutexGuard<'_, Tabs> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Text `read_terminal` would see, to tell when new output arrived.
    pub fn probe(&self, sid: u64, tab: Option<&str>) -> Option<String> {
        self.lock().find(sid, tab).map(|t| t.term.tail(50))
    }
}

impl Tabs {
    /// The tab on show in the window for `sid`, else its first one.
    pub fn active(&mut self, sid: u64) -> Option<&mut TermTab> {
        let shown = self.shown.get(&sid).copied();
        let tabs = self.of.get_mut(&sid)?;
        let i = tabs.iter().position(|t| Some(t.id) == shown).unwrap_or(0);
        tabs.get_mut(i)
    }

    /// A session's tab by id; none or "0" is the one on screen (Claude's primary tab).
    pub fn find(&mut self, sid: u64, tab: Option<&str>) -> Option<&mut TermTab> {
        match tab.filter(|t| !t.is_empty() && *t != "0") {
            Some(t) => self.of.get_mut(&sid)?.iter_mut().find(|x| x.id.to_string() == t),
            None => self.active(sid),
        }
    }

    /// A tab by id alone: ids are never reused while Moe runs.
    pub fn by_id(&mut self, tab: &str) -> Option<&mut TermTab> {
        self.of.values_mut().flatten().find(|t| t.id.to_string() == tab)
    }

    /// The last `lines` of each tab.
    pub fn tails(&self, lines: usize) -> Vec<String> {
        self.of.values().flatten().map(|t| t.term.tail(lines)).collect()
    }

    /// The shells, for the task manager: whose, its pid, and the title of its tab.
    pub fn shells(&self) -> Vec<(Owner, u32, String)> {
        self.of.iter().flat_map(|(sid, tabs)| tabs.iter().filter_map(|t| Some((Owner::Term(*sid, t.id), t.term.pid()?, t.title.clone())))).collect()
    }

    /// Takes the tabs `gone` names out; what was on show moves to the first one left. Answers how many went.
    pub fn close(&mut self, gone: impl Fn(u64, &TermTab) -> bool) -> usize {
        let mut closed = 0;
        let shown = &mut self.shown;
        self.of.retain(|sid, tabs| {
            let before = tabs.len();
            tabs.retain(|t| !gone(*sid, t));
            closed += before - tabs.len();
            if !tabs.iter().any(|t| Some(t.id) == shown.get(sid).copied()) {
                match tabs.first() {
                    Some(t) => shown.insert(*sid, t.id),
                    None => shown.remove(sid),
                };
            }
            !tabs.is_empty()
        });
        closed
    }

    /// Closes the tabs whose run ended (card #1198): each held a login shell, its scrollback and a parse buffer until Moe quit. The log stays
    /// on disk and "Open in terminal" shows it again. The tab somebody is looking at waits (`on_screen`: the session whose pane the window
    /// shows; or a client that read it a moment ago), and one somebody typed in is a shell like any other.
    pub fn close_ended(&mut self, runs: &[Record], on_screen: Option<u64>) -> usize {
        let live = |id: &String| runs.iter().any(|r| r.id == *id && !r.state.ended());
        let ended = |t: &TermTab| t.run.as_ref().is_some_and(|id| !live(id));
        if !self.of.values().flatten().any(ended) {
            return 0;
        }
        let shown = on_screen.and_then(|s| Some((s, *self.shown.get(&s)?)));
        let closed = self.close(|sid, t| ended(t) && shown != Some((sid, t.id)) && t.read_at.is_none_or(|at| at.elapsed() > WATCHED));
        if closed > 0 {
            tracing::info!(closed, "terminal tabs of ended runs closed");
        }
        closed
    }

    /// The tab of `tab` for a client that draws it: it counts as on screen for a moment.
    pub fn read(&mut self, tab: &str) -> Option<&TermTab> {
        let t = self.by_id(tab)?;
        t.read_at = Some(Instant::now());
        Some(t)
    }
}

/// What a new tab is.
pub struct NewTab<'a> {
    pub cwd: &'a Path,
    pub title: String,
    pub by_agent: bool,
    pub rows: u16,
    pub cols: u16,
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("the session has {MAX_TABS} terminal tabs open; close one first")]
    TooMany,
    #[error(transparent)]
    Term(#[from] moe_term::Error),
    #[error("{0}")]
    Exe(String),
}

/// Opens a tab for `sid` running the user's login shell. Blocking: a process starts.
pub fn open(terminals: &Terminals, sid: u64, new: NewTab<'_>) -> Result<u32, OpenError> {
    let full = |tabs: &Tabs| tabs.of.get(&sid).is_some_and(|t| t.len() >= MAX_TABS);
    if full(&terminals.lock()) {
        return Err(OpenError::TooMany);
    }
    let NewTab { cwd, title, by_agent, rows, cols } = new;
    let term = Arc::new(Term::spawn(cwd, rows, cols)?);
    let mut tabs = terminals.lock();
    if full(&tabs) {
        return Err(OpenError::TooMany);
    }
    // From the clock on, as a number the Moe of before did not give: the step of an old conversation would show a tab that is not its own.
    let minute = u32::try_from(moe_db::now() / 60).unwrap_or(0);
    tabs.last = tabs.last.max(minute) + 1;
    let id = tabs.last;
    tracing::info!(sid, id, cwd = %cwd.display(), by_agent, rows, cols, "terminal tab opened");
    tabs.of.entry(sid).or_default().push(TermTab { id, title, cwd: cwd.to_path_buf(), term, by_agent, run: None, size: (rows, cols), read_at: None });
    // The user's own shell stays on screen; an agent's first tab shows when there is none.
    if !by_agent || !tabs.shown.contains_key(&sid) {
        tabs.shown.insert(sid, id);
    }
    Ok(id)
}

/// What the Terminal tools answer a caller that is no session.
pub const NO_SESSION: &str = "the Terminal tools work from inside a Moe session";

/// The tools [`agent_tool`] answers.
pub const AGENT_TOOLS: [&str; 5] = ["run_in_terminal", "read_terminal", "open_terminal_tab", "list_terminal_tabs", "stop_terminal_tab"];

/// The agent's Terminal tools (Claude Desktop's `run_in_terminal`, `read_terminal`, `open_terminal_tab`, `list_terminal_tabs`,
/// `stop_terminal_tab`) for session `sid`. A new tab opens in `cwd` and is called `title` when the call says nothing else. Blocking: it may
/// start a shell.
pub fn agent_tool(terminals: &Terminals, tool: &str, a: &serde_json::Value, sid: u64, cwd: &Path, title: String) -> Result<String, String> {
    use serde_json::json;
    let tab = a["tab_id"].as_str().map(str::to_string).or_else(|| a["tab_id"].as_u64().map(|n| n.to_string()));
    match tool {
        "list_terminal_tabs" => {
            let tabs: Vec<serde_json::Value> = terminals.lock().of.get(&sid).map_or_default(|v| {
                v.iter().map(|t| json!({"tab_id": t.id.to_string(), "title": t.name(), "cwd": t.cwd, "running": !t.term.exited(), "opened_by_you": t.by_agent})).collect()
            });
            Ok(if tabs.is_empty() { "No Terminal tabs in this session.".into() } else { serde_json::to_string_pretty(&tabs).unwrap_or_default() })
        }
        "read_terminal" => {
            let lines = a["lines"].as_u64().unwrap_or(200).clamp(1, 1000) as usize;
            let mut tabs = terminals.lock();
            let t = tabs.find(sid, tab.as_deref()).ok_or("No such Terminal tab (list_terminal_tabs shows them; the user has not opened one yet if there is none).")?;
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
                terminals.lock().find(sid, Some(t)).filter(|x| !x.term.exited()).map(|x| x.id).ok_or_else(|| format!("No running tab \"{t}\"; omit tab_id to open a new one."))
            });
            let id = if let Some(r) = existing { r? } else {
                let asked = a["cwd"].as_str().map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir());
                let title = a["title"].as_str().map_or(title, str::to_string);
                open(terminals, sid, NewTab { cwd: asked.as_deref().unwrap_or(cwd), title, by_agent: true, rows: 30, cols: 110 }).map_err(|e| e.to_string())?
            };
            let mut tabs = terminals.lock();
            let t = tabs.find(sid, Some(&id.to_string())).ok_or("The tab was closed.")?;
            if let Some(c) = command {
                tracing::info!(sid, tab = id, command = c, "agent typed into a terminal tab");
                t.type_in(format!("{c}\r").as_bytes());
            }
            let info = json!({"tab_id": id.to_string(), "cwd": t.cwd}).to_string();
            Ok(format!("{info}\nRead its output with read_terminal {{\"tab_id\": \"{id}\", \"wait_for_output_ms\": 2000}}; stop it with stop_terminal_tab {{\"tab_id\": \"{id}\"}} (the user can too, with Ctrl-C in that tab)."))
        }
        "stop_terminal_tab" => {
            let t = tab.ok_or("tab_id is required")?;
            let mut all = terminals.lock();
            let tabs = all.of.get_mut(&sid).ok_or("No Terminal tabs in this session.")?;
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
    }
}

/// A tab in session `sid` that follows run `r` (`moe task-attach`): the one it has, or a new one. It prints the log and waits without
/// printing, so a run that sits in the queue adds nothing to the scrollback (card MOE-1218). Blocking.
pub fn open_run(terminals: &Terminals, sid: u64, r: &Record) -> Result<u32, OpenError> {
    let title = format!("{} · {}", r.name, r.id);
    if let Some(t) = terminals.lock().of.get(&sid).and_then(|v| v.iter().find(|t| t.title == title)) {
        return Ok(t.id);
    }
    let exe = std::env::current_exe().map_err(|e| OpenError::Exe(e.to_string()))?;
    let cmd = crate::run_task::attach_command(&exe, r);
    let id = open(terminals, sid, NewTab { cwd: Path::new(&r.cwd), title, by_agent: true, rows: 30, cols: 110 })?;
    let mut tabs = terminals.lock();
    tabs.followed.insert(r.id.clone());
    if let Some(t) = tabs.find(sid, Some(&id.to_string())) {
        t.run = Some(r.id.clone());
        t.term.write(format!("{cmd}\r").as_bytes());
    }
    tracing::info!(sid, tab = id, run = %r.id, "run_task shown in a terminal tab");
    Ok(id)
}
