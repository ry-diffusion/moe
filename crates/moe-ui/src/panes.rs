//! What the panes of the open conversation read, and what they send by themselves: the terminal, the changes and the tasks of the project. A pane out
//! of sight asks for nothing. The window says what is in sight ([`Need`]); each turn of the clock asks for what that lacks.

use std::collections::HashMap;

use base64::Engine;
use moe_core::diff::DLine;
use moe_proto::{
    BlastRadius, Changes, Command, DesignOpened, FileDiff, ProjectTasksReply, ProtoError, Reply,
    Response, SessionDigest, TermScreen, TermTabView, TermTabs,
};
use rune::machine::Attempt;

use crate::load::{Load, LoadError};
use crate::model::{CHANGES_AFTER, Fetch, Patience, TABS_AFTER};
use crate::writes::Pending;

/// The Host holds the question about a screen this long when nothing changes there, so that nobody asks many times a second.
const SCREEN_WAIT_MS: u32 = 5000;
/// What one message to a shell holds.
const TYPED_MAX: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    /// The tabs of a session.
    Tabs(String),
    /// The screen of a tab, when it is no longer the one of this revision.
    Screen(String, Option<u64>),
    Changes(String),
    Diff(String, String),
    Blast(String),
    /// The tasks a project has.
    Tasks(String),
    /// What the whole conversation made: its subagents, its files, its artifacts and its connectors.
    Digest(String),
}

impl Ask {
    pub(crate) fn command(&self) -> Command {
        match self {
            Ask::Tabs(key) => Command::ListTermTabs {
                session_id: key.clone(),
            },
            Ask::Screen(tab, since) => Command::ReadTerm {
                tab: tab.clone(),
                since: *since,
                wait_ms: since.map(|_| SCREEN_WAIT_MS),
            },
            Ask::Changes(key) => Command::GetChanges {
                session_id: key.clone(),
            },
            Ask::Diff(key, path) => Command::GetFileDiff {
                session_id: key.clone(),
                path: path.clone(),
            },
            Ask::Blast(key) => Command::GetBlastRadius {
                session_id: key.clone(),
            },
            Ask::Tasks(project) => Command::ListProjectTasks {
                project: project.clone(),
            },
            Ask::Digest(key) => Command::GetSessionDigest {
                session_id: key.clone(),
            },
        }
    }
}

/// What is in sight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Need {
    pub session: Option<String>,
    pub terminal: bool,
    pub changes: bool,
    /// The runs of the session, whatever its conversation tells of them.
    pub runs: bool,
    /// The project whose tasks are in sight.
    pub tasks: Option<String>,
    /// How many items the conversation has and whether its agent works, while what it made is in sight.
    pub digest: Option<(usize, bool)>,
}

#[derive(Debug, Default)]
pub struct Panes {
    pub need: Need,
    /// The session all of this is of.
    of: Option<String>,
    pub tabs: Fetch<TermTabs>,
    tabs_at: Option<f64>,
    /// The tab each session shows.
    picked: HashMap<String, String>,
    pub screen: Fetch<TermScreen>,
    screen_of: Option<String>,
    /// What was typed and did not leave yet.
    typed: Vec<u8>,
    /// The columns and rows that fit, and the ones a tab was told.
    size: Option<(u16, u16)>,
    told: Option<(String, (u16, u16))>,
    /// The first shell was asked for since the pane came in sight: nobody is given a second one by itself.
    opened: bool,
    pub changes: Fetch<Changes>,
    changes_at: Option<f64>,
    /// The file whose lines show.
    pub file: Option<String>,
    pub diff: Fetch<FileDiff>,
    pub lines: Vec<DLine>,
    diff_old: bool,
    /// What else the changes touch is open.
    pub blast_open: bool,
    pub blast: Fetch<BlastRadius>,
    blast_old: bool,
    pub tasks: Fetch<ProjectTasksReply>,
    tasks_of: Option<String>,
    tasks_at: Option<f64>,
    pub digest: Fetch<SessionDigest>,
    digest_at: Option<f64>,
    /// What the Host did, for the forms that wait to know it.
    pub(crate) done: Vec<Command>,
    /// The page of a pull request, for the browser of this computer.
    pub(crate) page: Option<String>,
    /// A design that is ready to open.
    pub(crate) design_page: Option<DesignOpened>,
    /// The design whose save was refused for what only a copy gets around.
    pub(crate) design_copy: Option<String>,
}

/// It was never asked for, was lost with the connection, or its time came.
fn wants<T>(f: &Fetch<T>, at: Option<f64>, now: f64) -> bool {
    f.load.is_idle()
        || f.load.is_offline()
        || (f.load.waiting_for().is_none() && at.is_some_and(|at| now >= at))
}

fn read<T: Response>(answer: Result<Reply, LoadError>) -> Result<T, LoadError> {
    let unreadable = |e: ProtoError| LoadError::Unreadable(e.message);
    answer.and_then(|r| r.into_response().map_err(unreadable))
}

/// Whether this changed what is shown.
fn take<T: Clone + PartialEq>(
    f: &mut Fetch<T>,
    attempt: Attempt,
    came: Result<T, LoadError>,
) -> bool {
    let (was, failed) = (f.shown().cloned(), f.load.error().is_some());
    let waited = f.patience != Patience::Quiet;
    f.load.finish(attempt, came)
        && (waited || failed || f.load.error().is_some() || f.shown() != was.as_ref())
}

impl Panes {
    /// The tab on screen: the one picked, or else the newest.
    pub fn tab(&self) -> Option<&TermTabView> {
        let tabs = &self.tabs.shown()?.tabs;
        let picked = self.of.as_ref().and_then(|of| self.picked.get(of));
        let is = |t: &&TermTabView| Some(&t.tab) == picked;
        tabs.iter().find(is).or(tabs.last())
    }

    pub fn pick(&mut self, session: String, tab: String) {
        self.picked.insert(session, tab);
    }

    /// The screen of the tab on show, when it is here.
    pub fn screen(&self) -> Option<&TermScreen> {
        let tab = &self.tab()?.tab;
        self.screen.shown().filter(|s| s.tab == *tab)
    }

    pub(crate) fn type_in(&mut self, bytes: &[u8]) {
        self.typed.extend_from_slice(bytes);
    }

    /// The columns and rows there is room for.
    pub(crate) fn fits(&mut self, size: (u16, u16)) {
        self.size = Some(size);
    }

    pub(crate) fn show_file(&mut self, path: Option<String>) {
        self.file = path;
        self.diff = Fetch::default();
        self.lines.clear();
    }

    /// The tabs are others now.
    pub(crate) fn look_at_tabs(&mut self, now: f64) {
        self.tabs_at = Some(now);
    }

    pub(crate) fn look_at_changes(&mut self, now: f64) {
        self.changes_at = Some(now);
    }

    /// The radius was turned on or off: one refused before that may be given now, though the changes are the same.
    pub(crate) fn look_at_blast(&mut self, now: f64) {
        self.look_at_changes(now);
        self.blast_old = true;
    }

    /// The file of the tasks may be another now.
    pub(crate) fn look_at_tasks(&mut self, now: f64) {
        self.tasks_at = Some(now);
    }

    /// The connection fell. What was typed is not kept: it would run later, when nobody looks.
    pub(crate) fn cut(&mut self) {
        self.typed.clear();
    }

    /// Another column is the active one now, and these are its panes. What the window still has to do, and what it knows for all of them, goes on
    /// with it.
    pub(crate) fn hands_over(&mut self, to: &mut Self) {
        to.done.append(&mut self.done);
        to.page = self.page.take().or(to.page.take());
        to.design_page = self.design_page.take().or(to.design_page.take());
        for (session, tab) in &self.picked {
            let picked = to.picked.entry(session.clone());
            picked.or_insert_with(|| tab.clone());
        }
    }

    pub(crate) fn waits_for(&self, ask: &Ask, attempt: Attempt) -> bool {
        let waits = match ask {
            Ask::Tabs(_) => self.tabs.load.waiting_for(),
            Ask::Screen(..) => self.screen.load.waiting_for(),
            Ask::Changes(_) => self.changes.load.waiting_for(),
            Ask::Diff(..) => self.diff.load.waiting_for(),
            Ask::Blast(_) => self.blast.load.waiting_for(),
            Ask::Tasks(_) => self.tasks.load.waiting_for(),
            Ask::Digest(_) => self.digest.load.waiting_for(),
        };
        waits == Some(attempt)
    }

    /// What the panes in sight lack now.
    pub(crate) fn next(&mut self, now: f64, pending: &[Pending]) -> (Vec<Ask>, Vec<Command>) {
        let (mut asks, mut does) = (Vec::new(), Vec::new());
        if self.of != self.need.session {
            *self = Self {
                of: self.need.session.clone(),
                need: std::mem::take(&mut self.need),
                picked: std::mem::take(&mut self.picked),
                done: std::mem::take(&mut self.done),
                page: self.page.take(),
                design_page: self.design_page.take(),
                size: self.size,
                ..Self::default()
            };
        }
        let Some(key) = self.of.clone() else {
            return (asks, does);
        };
        if self.need.terminal {
            self.terminal(now, &key, pending, &mut asks, &mut does);
        } else {
            self.opened = false;
            self.typed.clear();
        }
        if self.need.changes {
            if wants(&self.changes, self.changes_at, now) {
                asks.push(Ask::Changes(key.clone()));
            }
            if let Some(path) = &self.file
                && wants(&self.diff, self.diff_old.then_some(now), now)
            {
                asks.push(Ask::Diff(key.clone(), path.clone()));
            }
            let on = self.changes.shown().is_some_and(|c| c.blast_radius);
            if self.blast_open && on && wants(&self.blast, self.blast_old.then_some(now), now) {
                asks.push(Ask::Blast(key.clone()));
            }
        } else {
            // Agents and editors change the files meanwhile: they are read again when the pane comes back.
            self.changes_at = Some(now);
        }
        if self.need.digest.is_some() {
            let at = self.digest_at.filter(|_| self.digest_is_old());
            if wants(&self.digest, at, now) {
                asks.push(Ask::Digest(key));
            }
        }
        if let Some(project) = &self.need.tasks {
            if self.tasks_of.as_ref() != Some(project) {
                self.tasks = Fetch::default();
            }
            if wants(&self.tasks, self.tasks_at, now) {
                asks.push(Ask::Tasks(project.clone()));
            }
        } else {
            // Agents and editors write that file too: it is read again when the pane comes back.
            self.tasks_at = Some(now);
        }
        (asks, does)
    }

    fn terminal(
        &mut self,
        now: f64,
        key: &str,
        pending: &[Pending],
        asks: &mut Vec<Ask>,
        does: &mut Vec<Command>,
    ) {
        if wants(&self.tabs, self.tabs_at, now) {
            asks.push(Ask::Tabs(key.to_string()));
        }
        // Who asked for one gets that one, not one more.
        let opens = |c: &Command| {
            matches!(
                c,
                Command::TermOpen { .. } | Command::OpenTaskTerminal { .. }
            )
        };
        self.opened |= pending.iter().any(|p| opens(&p.command));
        let tab = self.tab().map(|t| t.tab.clone());
        if self.screen_of != tab {
            self.screen = Fetch::default();
            self.screen_of.clone_from(&tab);
            self.typed.clear();
        }
        let Some(tab) = tab else {
            let none = matches!(&self.tabs.load, Load::Ready(t) if t.tabs.is_empty());
            if none && !std::mem::replace(&mut self.opened, true) {
                does.push(open_tab(key));
            }
            return;
        };
        // Who closes the last one wanted none.
        self.opened = true;
        let ask = match &self.screen.load {
            Load::Ready(s) if s.running => Some(Some(s.revision)),
            Load::Idle => Some(None),
            load if load.is_offline() => Some(None),
            _ => None,
        };
        asks.extend(ask.map(|since| Ask::Screen(tab.clone(), since)));
        // One at a time: the Host takes each on its own, and what is typed may not change places.
        let out = |is: fn(&Command) -> bool| pending.iter().any(|p| is(&p.command));
        if !self.typed.is_empty() && !out(|c| matches!(c, Command::TermInput { .. })) {
            let rest = self.typed.split_off(self.typed.len().min(TYPED_MAX));
            let typed = std::mem::replace(&mut self.typed, rest);
            does.push(Command::TermInput {
                tab: tab.clone(),
                data: base64::engine::general_purpose::STANDARD.encode(typed),
            });
        }
        if let Some((cols, rows)) = self.size
            && self.told.as_ref() != Some(&(tab.clone(), (cols, rows)))
            && !out(|c| matches!(c, Command::TermResize { .. }))
        {
            self.told = Some((tab.clone(), (cols, rows)));
            does.push(Command::TermResize { tab, cols, rows });
        }
    }

    /// It leaves now. True when the screen changes for that: what is asked again and again does so unseen.
    pub(crate) fn begin(&mut self, ask: &Ask, attempt: Attempt, now: f64) -> bool {
        fn first<T>(f: &mut Fetch<T>, attempt: Attempt, now: f64) -> bool {
            let new = f.shown().is_none();
            f.begin(attempt, now, Patience::Quiet);
            new
        }
        match ask {
            Ask::Tabs(_) => {
                self.tabs_at = None;
                first(&mut self.tabs, attempt, now)
            }
            Ask::Screen(..) => first(&mut self.screen, attempt, now),
            Ask::Changes(_) => {
                self.changes_at = None;
                first(&mut self.changes, attempt, now)
            }
            Ask::Diff(..) => {
                self.diff_old = false;
                first(&mut self.diff, attempt, now)
            }
            Ask::Blast(_) => {
                self.blast_old = false;
                first(&mut self.blast, attempt, now)
            }
            Ask::Tasks(project) => {
                self.tasks_of = Some(project.clone());
                self.tasks_at = None;
                first(&mut self.tasks, attempt, now)
            }
            Ask::Digest(_) => {
                self.digest_at = None;
                first(&mut self.digest, attempt, now)
            }
        }
    }

    /// The answer came. True when the screen changes.
    pub(crate) fn finish(
        &mut self,
        now: f64,
        ask: &Ask,
        attempt: Attempt,
        answer: Result<Reply, LoadError>,
    ) -> bool {
        match ask {
            Ask::Tabs(_) => {
                let changed = take(&mut self.tabs, attempt, read(answer));
                if self.tabs.load.error().is_none() {
                    self.tabs_at.get_or_insert(now + TABS_AFTER);
                }
                changed
            }
            Ask::Screen(..) => {
                let mut came = read::<TermScreen>(answer);
                if let Ok(new) = &mut came
                    && new.rows.is_none()
                {
                    new.rows = self.screen.shown().and_then(|s| s.rows.clone());
                }
                let changed = take(&mut self.screen, attempt, came);
                // The tab may be gone.
                if matches!(self.screen.load.error(), Some(LoadError::Refused(_))) {
                    self.tabs_at = Some(now);
                }
                changed
            }
            Ask::Changes(_) => {
                let changed = take(&mut self.changes, attempt, read(answer));
                if self.changes.load.error().is_none() {
                    self.changes_at.get_or_insert(now + CHANGES_AFTER);
                    // A line may be another with the same counts, which are all this tells.
                    self.diff_old = true;
                }
                if changed && let Some(c) = self.changes.shown() {
                    let there = |f: &String| c.files.iter().any(|c| c.path == *f);
                    self.file.take_if(|f| !there(f));
                    self.blast_old = true;
                }
                changed
            }
            Ask::Diff(..) => {
                let changed = take(&mut self.diff, attempt, read(answer));
                if changed && let Some(d) = self.diff.shown() {
                    self.lines = moe_core::diff::parse(&d.text);
                }
                changed
            }
            Ask::Blast(_) => take(&mut self.blast, attempt, read(answer)),
            Ask::Tasks(_) => {
                let changed = take(&mut self.tasks, attempt, read(answer));
                if self.tasks.load.error().is_none() {
                    self.tasks_at.get_or_insert(now + CHANGES_AFTER);
                }
                changed
            }
            Ask::Digest(_) => {
                let changed = take(&mut self.digest, attempt, read(answer));
                if self.digest.load.error().is_none() {
                    self.digest_at.get_or_insert(now + CHANGES_AFTER);
                }
                changed
            }
        }
    }

    /// Moves the patience on; true when the screen changes. A question about a screen that did not change is held by the Host, not late.
    pub(crate) fn tick(&mut self, now: f64) -> bool {
        let screen = self.screen.shown().is_none() && self.screen.tick(now);
        screen
            | self.tabs.tick(now)
            | self.changes.tick(now)
            | self.diff.tick(now)
            | self.blast.tick(now)
            | self.tasks.tick(now)
            | self.digest.tick(now)
    }

    fn digest_is_old(&self) -> bool {
        let total = self.digest.shown().map(|d| d.total);
        // A subagent goes on inside the item it has.
        let old = |(items, works): (usize, bool)| works || total != Some(items);
        self.need.digest.is_some_and(old)
    }

    pub(crate) fn due(&self) -> Option<f64> {
        let idle = |f: Option<f64>, waits: bool| f.filter(|_| !waits);
        let (terminal, changes) = (self.need.terminal, self.need.changes);
        let all = [
            idle(self.tabs_at, self.tabs.load.waiting_for().is_some()).filter(|_| terminal),
            idle(self.changes_at, self.changes.load.waiting_for().is_some()).filter(|_| changes),
            idle(self.tasks_at, self.tasks.load.waiting_for().is_some())
                .filter(|_| self.need.tasks.is_some()),
            self.screen.due().filter(|_| self.screen.shown().is_none()),
            self.tabs.due(),
            self.changes.due(),
            self.diff.due(),
            self.blast.due(),
            self.tasks.due(),
            self.digest.due(),
            idle(self.digest_at, false).filter(|_| self.digest_is_old()),
        ];
        all.into_iter().flatten().min_by(f64::total_cmp)
    }
}

/// A shell in the folder of the session.
pub(crate) fn open_tab(session: &str) -> Command {
    Command::TermOpen {
        session_id: Some(session.into()),
        cwd: None,
        title: None,
    }
}
