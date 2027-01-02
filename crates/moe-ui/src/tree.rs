//! The rows of the sidebar, from what the Host said and what the person chose to see, and the command that puts a row in another place. Plain
//! data: `view/sidebar.rs` draws one row at a time and asks nothing else.

use std::collections::{BTreeMap, HashMap, HashSet};

use moe_core::sidebar_layout::project_folded;
use moe_core::tiles::Pane;
use moe_proto::{
    Command, Lane, LayoutOp, ProjectsReply, SavedView, SessionInfo, SessionStatus, Slot,
    ViewDriver, ViewInfo,
};

use crate::cards::{Card, Cards, inside};
use crate::files::Shelf;
use crate::writes::orchestrates;

/// What a person wants to know of a session without opening it. In order: of several, a closed row shows the last one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mark {
    #[default]
    Quiet,
    /// It stopped working and was not opened since.
    Finished,
    Working,
    /// It waits for an answer, or its card for a decision.
    Waiting,
}

/// What of the list is shown. A view choice: nothing is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Waiting,
    Running,
    Idle,
    Archived,
}

/// What the list of one project is made of, besides its orchestrator and who works for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// [`Tool::CODE`].
    Code,
    /// [`Tool::DOCS`].
    Docs,
    /// The pages that are open now, each a tab of its browser.
    Views,
    /// What the tests and the agents left of what they tried. Only when there is some.
    Results,
    /// Who works for it, and its other conversations.
    Talks,
}

/// What a person goes to from the list of one project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    /// What waits for the person.
    Inbox,
    Board,
    Shelf(Shelf),
    Pane(Pane),
}

impl Tool {
    /// What goes on in the project now: the first of its places.
    pub const OVERVIEW: Tool = Tool::Shelf(Shelf::Overview);
    /// What is done with its code.
    pub const CODE: &[Tool] = &[
        Tool::Board,
        Tool::Pane(Pane::Changes),
        Tool::Pane(Pane::Tasks),
        Tool::Shelf(Shelf::Source),
        Tool::Shelf(Shelf::Symbols),
        Tool::Pane(Pane::Terminal),
    ];
    /// What its agents have at hand. They are in the column at the right, with who works on it.
    pub const PROJECT: &[Tool] = &[Tool::Shelf(Shelf::Skills), Tool::Shelf(Shelf::Servers)];
    /// What is written of it, by what it is.
    pub const DOCS: &[Tool] = &[
        Tool::Shelf(Shelf::Decisions),
        Tool::Shelf(Shelf::Logbook),
        Tool::Shelf(Shelf::Machines),
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Tool::Inbox => "inbox",
            Tool::Board => "board",
            Tool::Shelf(shelf) => shelf.slug(),
            Tool::Pane(pane) => crate::panel::slug(pane),
        }
    }
}

/// A View of a project: a page that is open now, or one an agent saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewId {
    Live(u16),
    Saved(i64),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// The name of a part of the list of one project.
    Part {
        part: Part,
        project: String,
        folded: bool,
    },
    /// `waits` is how many of its things wait for the person.
    Tool {
        tool: Tool,
        project: String,
        waits: usize,
    },
    /// `works`: an agent is using it now. `failed`: something it checked did not pass.
    View {
        id: ViewId,
        project: String,
        title: String,
        /// It is the screen of an app or of a device, and not a page.
        app: bool,
        works: bool,
        failed: bool,
    },
    /// Goes to the page of all the results of the project.
    AllResults { project: String, count: usize },
    Section {
        /// `None` for the folders that are no project of the list.
        slot: Option<Slot>,
        name: Option<String>,
        /// How many projects are in it.
        count: usize,
        folded: bool,
        mark: Mark,
    },
    Project {
        path: String,
        name: String,
        code: Option<String>,
        /// Where it is in the layout; `None` when it is no project of the list, so it has no place to be moved to.
        slot: Option<Slot>,
        /// The session of its orchestrator, which has no row of its own: this row is it.
        orchestrator: Option<String>,
        /// What that one says, whether the row is open or not.
        own: Mark,
        /// Of the orchestrator: when something last happened in it, when its usage limit ends and whether it failed.
        times: Times,
        folded: bool,
        mark: Mark,
        /// The list is of this project only: the row is its orchestrator, and it does not fold.
        alone: bool,
    },
    Session {
        id: String,
        title: String,
        /// The folder it is under. `None` in the list of chats.
        project: Option<String>,
        /// It is one of the board's workers.
        card: Option<(String, String)>,
        worker: bool,
        /// It does a part of the work of another agent, with no card.
        mate: bool,
        /// How strong it was asked to be, for an agent that works for another.
        grade: Option<String>,
        /// The code of the engine it runs on.
        agent: String,
        /// It has not taken a turn yet.
        fresh: bool,
        /// The model of a card's worker.
        model: Option<String>,
        times: Times,
        mark: Mark,
        archived: bool,
        /// It is under a project whose row is of another machine.
        on: Option<Elsewhere>,
        going: Option<Going>,
    },
    /// The board's workers of a project that are left out until this row is opened. `count` is how many.
    Workers {
        project: String,
        count: usize,
        folded: bool,
        mark: Mark,
    },
    /// An open row with nothing in it. It has the key of that row.
    Nothing { of: String },
}

/// What a row says of the time and of trouble, from what the Host sent. Unix seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Times {
    pub last: Option<i64>,
    pub asleep_until: Option<i64>,
    /// Its agent failed, and it is not at work again.
    pub failed: bool,
}

/// Now, in the seconds a Host tells its times in.
pub(crate) fn unix_now() -> i64 {
    let since = moe_core::transcript::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

pub fn times_of(s: &SessionInfo) -> Times {
    let place = s.place.as_ref();
    Times {
        last: place.and_then(|p| p.last_activity),
        asleep_until: place.and_then(|p| p.asleep_until),
        failed: place.is_some_and(|p| p.failed) && !running(s),
    }
}

pub const SESSION: &str = "session-";

pub fn session_key(id: &str) -> String {
    format!("{SESSION}{id}")
}

pub const PROJECT: &str = "project-";

pub fn project_key(path: &str) -> String {
    format!("{PROJECT}{path}")
}

pub const PART_VIEWS: &str = "part-views";

/// Of the places of a project.
pub const TOOL: &str = "go-";

fn workers_key(project: &str) -> String {
    format!("workers-{project}")
}

pub fn section_key(slot: Option<Slot>) -> String {
    match slot {
        Some(Slot::Pinned) => "section-pinned".into(),
        Some(Slot::Group(i)) => format!("section-{i}"),
        Some(Slot::Ungrouped) => "section-ungrouped".into(),
        None => "section-elsewhere".into(),
    }
}

/// How many of a project's workers are listed before the others are left out, as in the current interface (`moe-ui`, `tasks::SUBS_SHOWN`).
pub const WORKERS_SHOWN: usize = 5;

impl Row {
    pub fn key(&self) -> String {
        match self {
            Row::Section { slot, .. } => section_key(*slot),
            Row::Project { path, .. } => project_key(path),
            Row::Session { id, .. } => session_key(id),
            Row::Workers { project, .. } => workers_key(project),
            Row::Nothing { of } => format!("nothing-{of}"),
            Row::Part { part, .. } => match part {
                Part::Code => "part-code".into(),
                Part::Docs => "part-docs".into(),
                Part::Views => PART_VIEWS.into(),
                Part::Results => "part-results".into(),
                Part::Talks => "part-talks".into(),
            },
            Row::Tool { tool, .. } => format!("{TOOL}{}", tool.slug()),
            Row::AllResults { .. } => "view-all-of".into(),
            Row::View { id, .. } => match id {
                ViewId::Live(no) => format!("view-live-{no}"),
                ViewId::Saved(id) => format!("view-saved-{id}"),
            },
        }
    }

    /// `None` for a row that does not open.
    pub fn folded(&self) -> Option<bool> {
        match self {
            Row::Project { alone: true, .. } => None,
            Row::Section { folded, .. }
            | Row::Part { folded, .. }
            | Row::Project { folded, .. }
            | Row::Workers { folded, .. } => Some(*folded),
            Row::Session { .. }
            | Row::Nothing { .. }
            | Row::Tool { .. }
            | Row::View { .. }
            | Row::AllResults { .. } => None,
        }
    }
}

/// A conversation under the row that its project has in the list of another machine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Elsewhere {
    /// What the machine it runs on is called.
    pub machine: String,
    /// It is the orchestrator of the project there, which has no row of its own.
    pub leads: bool,
}

/// The projects of this machine that another one of the window has too (MOE-1609).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Twinned {
    /// What this machine is called.
    pub name: String,
    pub of: BTreeMap<String, Twin>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Twin {
    /// Its row is in the list of another machine.
    pub away: bool,
    /// What its conversations on the others tell the row they are under. `None`: it has none there, or none that the filter keeps.
    pub up: Option<Mark>,
}

/// What a move to another computer does to a conversation (MOE-1610).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Going {
    Goes,
    /// It stopped in the middle, and nobody answers in it until the person says what to do.
    Stuck,
    /// It goes on at the computer of this name.
    Went(String),
    /// It is there, and waits for the other computer to let it go.
    Came,
}

/// By the conversation.
pub type Goings = BTreeMap<String, Going>;

/// What the conversations of a project tell the row they are under, and their rows.
pub type Talks = (Mark, Vec<Row>);

/// Everything the rows are made of.
pub struct Look<'a> {
    /// `None` while the Host has not said its projects: the sessions are then under their folders.
    pub projects: Option<&'a ProjectsReply>,
    pub sessions: &'a [SessionInfo],
    pub cards: Option<&'a Cards>,
    pub filter: Filter,
    /// What the person opened or closed in this window, by the key of the row.
    pub folds: &'a HashMap<String, bool>,
    /// The sessions that stopped working and were not opened since.
    pub finished: &'a HashSet<String>,
    /// The project the list is narrowed to; `None` is all of them.
    pub focus: Option<&'a str>,
    /// How many things of that one wait for the person.
    pub waits: usize,
    /// The overview is one of its places: the person did not turn it off.
    pub overview: bool,
    /// The pages that are open, of every project, and the Views saved in the one the list is narrowed to.
    pub live: &'a [ViewInfo],
    pub saved: &'a [SavedView],
    pub twins: &'a Twinned,
    pub goings: &'a Goings,
}

impl<'a> Look<'a> {
    /// Who started the agent of this row, when another agent did.
    fn helper_of(&self, row: &Row) -> Option<&'a str> {
        let Row::Session { id, .. } = row else {
            return None;
        };
        let s = self.sessions.iter().find(|s| s.session_id == *id)?;
        s.parent.as_deref().filter(|_| helper(s))
    }
}

pub fn running(s: &SessionInfo) -> bool {
    matches!(s.status, SessionStatus::Running | SessionStatus::Connecting)
}

pub fn archived(s: &SessionInfo) -> bool {
    s.place.as_ref().is_some_and(|p| p.archived)
}

pub fn in_chats(s: &SessionInfo) -> bool {
    s.place.as_ref().is_some_and(|p| p.in_chats)
}

/// The helpers of a conversation, which no list shows.
pub fn hidden(s: &SessionInfo) -> bool {
    s.place.as_ref().is_some_and(|p| moe_core::is_side(&p.role))
}

fn worker(s: &SessionInfo) -> bool {
    let place = s.place.as_ref();
    place.is_some_and(|p| {
        p.card.is_some() || matches!(p.role.as_str(), "worker" | "reviewer" | moe_core::HELPER)
    })
}

/// An agent another one started for a part of its work.
pub fn helper(s: &SessionInfo) -> bool {
    let place = s.place.as_ref();
    place.is_some_and(|p| p.role == moe_core::HELPER)
}

pub fn card_of<'a>(s: &SessionInfo, cards: Option<&'a Cards>) -> Option<&'a Card> {
    cards?.get(&s.place.as_ref()?.card?)
}

pub fn folder(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// The folder a session is listed under: the project of its card, the project its own folder is in, or its own folder.
pub fn project_of(s: &SessionInfo, projects: Option<&ProjectsReply>) -> String {
    if let Some(p) = s.place.as_ref().and_then(|p| p.project.clone()) {
        return p;
    }
    let listed = projects.map(|p| p.projects.as_slice()).unwrap_or_default();
    let around = listed.iter().filter(|p| inside(p, &s.cwd));
    around.max_by_key(|p| p.len()).unwrap_or(&s.cwd).clone()
}

pub fn project_name(path: &str, projects: Option<&ProjectsReply>) -> String {
    let given = projects.and_then(|p| p.names.get(path)).cloned();
    given.unwrap_or_else(|| folder(path).to_string())
}

pub fn mark(s: &SessionInfo, cards: Option<&Cards>, finished: &HashSet<String>) -> Mark {
    let lane = card_of(s, cards).map(|c| c.lane);
    if s.place.as_ref().is_some_and(|p| p.waiting) || lane == Some(Lane::NeedsYou) {
        Mark::Waiting
    } else if running(s) {
        Mark::Working
    } else if finished.contains(&s.session_id) || lane == Some(Lane::Done) {
        Mark::Finished
    } else {
        Mark::Quiet
    }
}

/// The same of a conversation that goes to another computer, or went: whose turn it is there says nothing here.
pub fn mark_going(mark: Mark, going: Option<&Going>) -> Mark {
    match going {
        None => mark,
        Some(Going::Stuck) => Mark::Waiting,
        Some(Going::Goes | Going::Came) => Mark::Working,
        Some(Going::Went(_)) => Mark::Quiet,
    }
}

fn keeps(filter: Filter, s: &SessionInfo, mark: Mark) -> bool {
    if archived(s) {
        return filter == Filter::Archived;
    }
    match filter {
        Filter::All => true,
        Filter::Waiting => mark == Mark::Waiting,
        Filter::Running => running(s),
        Filter::Idle => !running(s) && mark != Mark::Waiting,
        Filter::Archived => false,
    }
}

/// The pages that are open for the conversations of this project, and the ones that are of none.
pub fn live_in<'a>(
    live: &'a [ViewInfo],
    sessions: &'a [SessionInfo],
    projects: Option<&'a ProjectsReply>,
    project: &'a str,
) -> impl Iterator<Item = &'a ViewInfo> {
    live.iter().filter(move |v| {
        if v.project.is_some() {
            return v.project.as_deref() == Some(project);
        }
        let of = v.session_id.as_ref();
        let of = of.and_then(|id| sessions.iter().find(|s| s.session_id == *id));
        v.session_id.is_none() || of.is_some_and(|s| project_of(s, projects) == project)
    })
}

/// The tabs that are open now.
fn views(look: &Look, path: &str) -> Vec<Row> {
    let live = live_in(look.live, look.sessions, look.projects, path).map(|v| Row::View {
        id: ViewId::Live(v.view),
        project: path.into(),
        title: if v.title.is_empty() {
            v.url.clone()
        } else {
            v.title.clone()
        },
        app: !v.kind.is_page(),
        works: v.driver == ViewDriver::Agent,
        failed: false,
    });
    live.collect()
}

/// How many results are under their name; the others are in the page of all of them.
pub const RESULTS_SHOWN: usize = 8;

/// What failed comes first.
fn results(look: &Look, path: &str) -> Vec<Row> {
    let (failed, passed): (Vec<_>, Vec<_>) = look.saved.iter().partition(|v| v.failed > 0);
    let saved = failed.into_iter().chain(passed).map(|v| Row::View {
        id: ViewId::Saved(v.id),
        project: path.into(),
        // The file of a test is the same for all that are in it, and there is no room for it: the page has the whole name.
        title: match v.title.rsplit_once(" › ") {
            Some((_, test)) if v.ran => test.into(),
            _ => v.title.clone(),
        },
        app: false,
        works: false,
        failed: v.failed > 0,
    });
    let mut all: Vec<Row> = saved.collect();
    // One more line for one more result would be the same room.
    if all.len() > RESULTS_SHOWN + 1 {
        let count = all.len();
        all.truncate(RESULTS_SHOWN);
        all.push(Row::AllResults {
            project: path.into(),
            count,
        });
    }
    all
}

/// What goes under each project, by the session it is of.
fn sorted(look: &Look) -> BTreeMap<String, Under> {
    // An agent another one started is of the card of that one.
    let of_card = |s: &SessionInfo| {
        let who = s.parent.as_ref().filter(|_| helper(s));
        let who = who.and_then(|p| look.sessions.iter().find(|s| s.session_id == *p));
        card_of(who.unwrap_or(s), look.cards)
    };
    // The name of who works on the card comes first. The code of the card is beside it already.
    let title = |s: &SessionInfo| {
        let Some(card) = card_of(s, look.cards) else {
            return s.title.clone();
        };
        let bare = s.title.strip_prefix(&card.code);
        let bare = bare.map_or(s.title.as_str(), str::trim_start);
        let works = s.place.as_ref().is_some_and(|p| p.role == "worker");
        match card.persona.as_ref().filter(|_| works) {
            Some(who) => format!("{} · {bare}", who.name),
            None => bare.to_string(),
        }
    };
    let row = |s: &SessionInfo, project: Option<String>, mark| Row::Session {
        id: s.session_id.clone(),
        title: title(s),
        project,
        card: of_card(s).map(|c| (c.code.clone(), c.project.clone())),
        worker: worker(s),
        mate: helper(s),
        grade: s.place.as_ref().and_then(|p| p.grade.clone()),
        agent: s.agent.clone(),
        fresh: s.turns == 0,
        model: s
            .place
            .as_ref()
            .filter(|p| matches!(p.role.as_str(), "worker" | moe_core::HELPER))
            .and_then(|p| p.model.clone())
            .filter(|m| !m.is_empty()),
        times: times_of(s),
        mark,
        archived: archived(s),
        on: None,
        going: look.goings.get(&s.session_id).cloned(),
    };
    // The Host's order holds inside each project; folders of no project go by name, so they do not move around.
    let mut of: BTreeMap<String, Under> = BTreeMap::new();
    let listed = |path: &String| look.projects.is_some_and(|p| p.projects.contains(path));
    for s in look.sessions.iter().filter(|s| !hidden(s)) {
        let mark = mark(s, look.cards, look.finished);
        let mark = mark_going(mark, look.goings.get(&s.session_id));
        // The conversations about no project are reached from the Hub.
        if in_chats(s) || !keeps(look.filter, s, mark) {
            continue;
        }
        let project = project_of(s, look.projects);
        let under = of.entry(project.clone()).or_default();
        // A project with a conversation starts open, as in the other interface; one with only finished work of the board does not.
        under.recent |= !worker(s) || running(s) || mark == Mark::Waiting;
        // A card that is done says so for good: only the end of a work that was not seen yet goes up to the project.
        let seen = mark == Mark::Finished && !look.finished.contains(&s.session_id);
        let up = if seen { Mark::Quiet } else { mark };
        under.mark = under.mark.max(up);
        if orchestrates(s) && s.cwd == project && listed(&project) {
            under.orchestrator = Some((s.session_id.clone(), mark, times_of(s)));
            if look.twins.of.contains_key(&project) {
                under.leads = Some(row(s, Some(project), mark));
            }
        } else if worker(s) {
            under
                .workers
                .push((running(s), up, row(s, Some(project), mark)));
        } else {
            under.sessions.push(row(s, Some(project), mark));
        }
    }
    of
}

/// The conversations of the projects that are on another machine too, for the one row both have. Of the agents of the board, the ones at work
/// or waiting: the rest is on the board of their machine.
pub fn talks(look: &Look) -> BTreeMap<String, Talks> {
    if look.twins.of.is_empty() {
        return BTreeMap::new();
    }
    let mut of = sorted(look);
    let one = |path: &String| {
        let mut under = of.remove(path)?;
        under.workers.retain(|w| w.0 || w.1 == Mark::Waiting);
        let mut rows: Vec<Row> = under.leads.take().into_iter().collect();
        let leads = rows.len();
        push_workers(look, &mut rows, path.clone(), under.workers);
        rows.extend(under.sessions);
        for (i, row) in rows.iter_mut().enumerate() {
            if let Row::Session { on, .. } = row {
                let machine = look.twins.name.clone();
                *on = Some(Elsewhere {
                    machine,
                    leads: i < leads,
                });
            }
        }
        Some((path.clone(), (under.mark, rows)))
    };
    look.twins.of.keys().filter_map(one).collect()
}

pub fn build(look: &Look) -> Vec<Row> {
    let mut of = sorted(look);
    if let Some(path) = look.focus {
        return one_project(look, path, of.remove(path).unwrap_or_default());
    }
    let away = |path: &String| look.twins.of.get(path).is_some_and(|t| t.away);
    of.retain(|path, _| !away(path));
    for (path, twin) in look.twins.of.iter().filter(|(_, t)| !t.away) {
        if let Some(up) = twin.up {
            let under = of.entry(path.clone()).or_default();
            under.mark = under.mark.max(up);
        }
    }
    let mut out = Vec::new();
    let everything = look.filter == Filter::All;
    let mut sections = Vec::new();
    if let Some(p) = look.projects {
        let layout = p.layout.clone().unwrap_or_default();
        for s in layout.sections(&p.projects) {
            sections.push((Some(s.slot), s.name, s.folded, s.header, s.projects));
        }
    }
    let known = |path: &String| sections.iter().any(|s| s.4.contains(path));
    let elsewhere: Vec<String> = of.keys().filter(|p| !known(p)).cloned().collect();
    if !elsewhere.is_empty() {
        let named = look.projects.is_some_and(|p| !p.projects.is_empty());
        sections.push((None, None, false, named, elsewhere));
    }
    for (slot, name, folded, header, mut projects) in sections {
        let had = projects.len();
        projects.retain(|p| !away(p));
        // All that was in it is in the list of another machine.
        if had > 0 && projects.is_empty() {
            continue;
        }
        // A filter shows what it found, and only that.
        if !everything {
            projects.retain(|p| of.contains_key(p));
            if projects.is_empty() {
                continue;
            }
        }
        if header {
            let key = section_key(slot);
            let folded = everything && look.folds.get(&key).copied().unwrap_or(folded);
            let marks = projects.iter().filter_map(|p| of.get(p)).map(|u| u.mark);
            let mark = marks.max().unwrap_or_default();
            out.push(Row::Section {
                slot,
                name,
                count: projects.len(),
                folded,
                mark,
            });
            if folded {
                continue;
            }
            if projects.is_empty() {
                out.push(Row::Nothing { of: key });
            }
        }
        for path in projects {
            let under = of.remove(&path).unwrap_or_default();
            push_project(look, &mut out, slot, path, under);
        }
    }
    out
}

/// What is under one project.
#[derive(Default)]
struct Under {
    sessions: Vec<Row>,
    /// Whether it is at work, what it tells the rows above it, and its row.
    workers: Vec<(bool, Mark, Row)>,
    orchestrator: Option<(String, Mark, Times)>,
    /// The row of the orchestrator, of a project that is on another machine too.
    leads: Option<Row>,
    mark: Mark,
    recent: bool,
}

/// The list of one project: its orchestrator, what waits for the person, its places, and who works for it with the other conversations.
fn one_project(look: &Look, path: &str, mut under: Under) -> Vec<Row> {
    let everything = look.filter == Filter::All;
    let nothing = under.sessions.is_empty() && under.workers.is_empty();
    if !everything && nothing && under.orchestrator.is_none() {
        return Vec::new();
    }
    let all = views(look, path);
    // A name of a part, and whether what is under it is drawn.
    let part = |out: &mut Vec<Row>, part| {
        let mut row = Row::Part {
            part,
            project: path.into(),
            folded: false,
        };
        // Read now and then, and long: it opens when asked for. One with nothing in it takes no room.
        let shut =
            matches!(part, Part::Docs | Part::Results) || part == Part::Views && all.is_empty();
        let is = everything && look.folds.get(&row.key()).copied().unwrap_or(shut);
        if let Row::Part { folded, .. } = &mut row {
            *folded = is;
        }
        out.push(row);
        !is
    };
    let calls = |r: &mut Row| {
        matches!(
            r,
            Row::Session {
                mark: Mark::Waiting,
                ..
            }
        )
    };
    let mut waiting: Vec<Row> = under
        .workers
        .extract_if(.., |w| calls(&mut w.2))
        .map(|w| w.2)
        .collect();
    waiting.extend(under.sessions.extract_if(.., calls));
    let (sessions, workers) = (
        std::mem::take(&mut under.sessions),
        std::mem::take(&mut under.workers),
    );
    let layout = look.projects.and_then(|p| p.layout.as_ref());
    let slot = layout.map_or(Slot::Ungrouped, |l| l.slot_of(path));
    let mut out = vec![project_row(look, Some(slot), path, &mut under, false, true)];
    let calls = |c: &&Card| c.lane == Lane::NeedsYou && c.project == path;
    let cards = || {
        let all = look.cards.map(|all| all.values().filter(calls).count());
        all.unwrap_or_default()
    };
    if everything && look.overview {
        out.push(Row::Tool {
            tool: Tool::OVERVIEW,
            project: path.into(),
            waits: 0,
        });
    }
    if everything {
        out.push(Row::Tool {
            tool: Tool::Inbox,
            project: path.into(),
            waits: look.waits,
        });
    }
    // The ones that ask are right under it, a press from their question.
    out.extend(waiting);
    for (name, tools) in [(Part::Code, Tool::CODE), (Part::Docs, Tool::DOCS)] {
        if everything && part(&mut out, name) {
            out.extend(tools.iter().map(|tool| Row::Tool {
                tool: *tool,
                project: path.into(),
                waits: if *tool == Tool::Board { cards() } else { 0 },
            }));
        }
    }
    if everything && part(&mut out, Part::Views) {
        if all.is_empty() {
            out.push(Row::Nothing {
                of: PART_VIEWS.into(),
            });
        }
        out.extend(all.iter().cloned());
    }
    let results = results(look, path);
    if everything && !results.is_empty() && part(&mut out, Part::Results) {
        out.extend(results);
    }
    // The last, because it is the one that grows.
    let some = !sessions.is_empty() || !workers.is_empty();
    if (everything || some) && part(&mut out, Part::Talks) {
        push_workers(look, &mut out, path.into(), workers);
        out.extend(sessions);
    }
    out
}

fn project_row(
    look: &Look,
    slot: Option<Slot>,
    path: &str,
    under: &mut Under,
    folded: bool,
    alone: bool,
) -> Row {
    let (orchestrator, own, times) = match under.orchestrator.take() {
        Some((id, own, times)) => (Some(id), own, times),
        None => (None, Mark::default(), Times::default()),
    };
    Row::Project {
        orchestrator,
        own,
        times,
        name: project_name(path, look.projects),
        code: look.projects.and_then(|p| p.codes.get(path)).cloned(),
        path: path.into(),
        slot,
        folded,
        mark: under.mark,
        alone,
    }
}

fn push_project(
    look: &Look,
    out: &mut Vec<Row>,
    slot: Option<Slot>,
    path: String,
    mut under: Under,
) {
    let everything = look.filter == Filter::All;
    let key = project_key(&path);
    let layout = look.projects.and_then(|p| p.layout.as_ref());
    let [closed, opened] = layout.map_or([false; 2], |l| [l.is_closed(&path), l.is_opened(&path)]);
    let by_itself = project_folded(closed, opened, under.recent);
    let folded = everything && look.folds.get(&key).copied().unwrap_or(by_itself);
    let alone = under.orchestrator.is_none();
    out.push(project_row(look, slot, &path, &mut under, folded, false));
    if folded {
        return;
    }
    if alone && under.sessions.is_empty() && under.workers.is_empty() {
        out.push(Row::Nothing { of: key });
    }
    push_workers(look, out, path, under.workers);
    out.extend(under.sessions);
}

fn push_workers(
    look: &Look,
    out: &mut Vec<Row>,
    path: String,
    mut workers: Vec<(bool, Mark, Row)>,
) {
    // The ones at work first; the sort keeps the Host's order among equals.
    workers.sort_by_key(|w| !w.0);
    // The ones an agent started are under it.
    let mut under: Vec<(bool, Mark, Row)> = Vec::new();
    let (helpers, own): (Vec<_>, Vec<_>) = workers
        .into_iter()
        .partition(|w| look.helper_of(&w.2).is_some());
    let mut helpers: Vec<_> = helpers.into_iter().map(Some).collect();
    for w in own {
        let key = w.2.key();
        under.push(w);
        let its = |h: &&mut Option<(bool, Mark, Row)>| {
            let row = h.as_ref().map(|h| &h.2);
            row.and_then(|r| look.helper_of(r))
                .is_some_and(|of| session_key(of) == key)
        };
        under.extend(helpers.iter_mut().filter(its).filter_map(Option::take));
    }
    // The ones of the orchestrator, or of a conversation that is not here, come first.
    let mut workers: Vec<_> = helpers.into_iter().flatten().chain(under).collect();
    let shut = look.folds.get(&workers_key(&path)).copied().unwrap_or(true);
    let folds = look.filter == Filter::All && workers.len() > WORKERS_SHOWN;
    let rest = workers.split_off(if folds { WORKERS_SHOWN } else { workers.len() });
    out.extend(workers.into_iter().map(|w| w.2));
    if folds {
        let more = Row::Workers {
            project: path,
            count: rest.len(),
            folded: shut,
            mark: rest.iter().map(|w| w.1).max().unwrap_or_default(),
        };
        if !shut {
            out.extend(rest.into_iter().map(|w| w.2));
        }
        out.push(more);
    }
}

/// The rows that have to be open for this session to be seen.
pub fn way_to(s: &SessionInfo, projects: Option<&ProjectsReply>) -> Vec<String> {
    let path = project_of(s, projects);
    let slot = projects.filter(|p| p.projects.contains(&path)).map(|p| {
        let layout = p.layout.as_ref();
        layout.map_or(Slot::Ungrouped, |l| l.slot_of(&path))
    });
    let mut way = vec![section_key(slot), project_key(&path)];
    if worker(s) {
        way.push(workers_key(&path));
    }
    way
}

fn at(rows: &[Row], key: &str) -> Option<usize> {
    rows.iter().position(|r| r.key() == key)
}

fn put_project(project: &str, to: Slot, before: Option<String>) -> Command {
    Command::EditSidebar {
        edit: LayoutOp::MoveProject {
            project: project.into(),
            to,
            before,
        },
    }
}

/// The project after `path` in its section, or `None` when it is the last.
fn next_project(rows: &[Row], path: &str, but: &str) -> Option<String> {
    let from = at(rows, &project_key(path))?;
    let rest = rows[from + 1..].iter();
    rest.take_while(|r| !matches!(r, Row::Section { .. }))
        .find_map(|r| match r {
            Row::Project { path, .. } if path != but => Some(path.clone()),
            _ => None,
        })
}

/// What puts the row `dragged` before or after the row `target`. `None` when it cannot go there, or is there already.
pub fn drop_on(
    rows: &[Row],
    sessions: &[SessionInfo],
    dragged: &str,
    target: &str,
    after: bool,
) -> Option<Command> {
    if dragged == target {
        return None;
    }
    let (from, onto) = (&rows[at(rows, dragged)?], &rows[at(rows, target)?]);
    match (from, onto) {
        (
            Row::Project {
                path,
                slot: Some(was),
                ..
            },
            _,
        ) => {
            let (to, before) = match onto {
                Row::Section { slot, .. } => ((*slot)?, None),
                Row::Project {
                    path: over, slot, ..
                } if after => ((*slot)?, next_project(rows, over, path)),
                Row::Project {
                    path: over, slot, ..
                } => ((*slot)?, Some(over.clone())),
                // Anywhere under a project is after it.
                _ => {
                    let up = rows[..at(rows, target)?].iter().rev();
                    let (over, slot) = up.into_iter().find_map(|r| match r {
                        Row::Project { path, slot, .. } => Some((path, *slot)),
                        _ => None,
                    })?;
                    if over == path {
                        return None;
                    }
                    (slot?, next_project(rows, over, path))
                }
            };
            let still = *was == to && before == next_project(rows, path, path);
            (!still).then(|| put_project(path, to, before))
        }
        (
            Row::Session {
                id,
                project,
                worker: false,
                ..
            },
            Row::Session {
                id: over,
                project: there,
                worker: false,
                ..
            },
        ) if project == there => {
            let rest: Vec<&str> = sessions
                .iter()
                .map(|s| s.session_id.as_str())
                .filter(|s| s != id)
                .collect();
            let to = rest.iter().position(|s| s == over)? + usize::from(after);
            // What is between the two in the Host's list may be of another project: what counts is the order in this one.
            let (from, to_row) = (at(rows, dragged)?, at(rows, target)?);
            let still = if after {
                from == to_row + 1
            } else {
                from + 1 == to_row
            };
            (!still).then(|| Command::MoveSession {
                session_id: id.clone(),
                before: rest.get(to).copied().unwrap_or_default().to_string(),
            })
        }
        _ => None,
    }
}

/// What moves a row one place up or down, for the keyboard. A project goes on to the next section at the end of its own. A group goes with all that
/// is in it.
pub fn step_to(rows: &[Row], sessions: &[SessionInfo], key: &str, down: bool) -> Option<Command> {
    let from = at(rows, key)?;
    let mut ahead: Box<dyn Iterator<Item = &Row>> = if down {
        Box::new(rows[from + 1..].iter())
    } else {
        Box::new(rows[..from].iter().rev())
    };
    let next = match &rows[from] {
        Row::Section {
            slot: Some(Slot::Group(i)),
            ..
        } => {
            let to = i.checked_add_signed(if down { 1 } else { -1 })?;
            // A filter may leave some of them out: then the next one is not on screen, and nothing goes past what is not seen.
            at(rows, &section_key(Some(Slot::Group(to))))?;
            let edit = LayoutOp::MoveGroup(*i, if down { 1 } else { -1 });
            return Some(Command::EditSidebar { edit });
        }
        Row::Session {
            project,
            worker: false,
            ..
        } => {
            let same = |r: &&Row| matches!(r, Row::Session { project: p, worker: false, .. } if p == project);
            ahead.take_while(same).next()?
        }
        Row::Project {
            path,
            slot: Some(slot),
            ..
        } => {
            let stop = |r: &&Row| matches!(r, Row::Section { .. } | Row::Project { .. });
            let next = ahead.find(stop)?;
            // Its own header is above it, so up from there is the end of the section before.
            let Row::Section { slot: there, .. } = next else {
                return drop_on(rows, sessions, key, &next.key(), down);
            };
            if down {
                let first = rows[at(rows, &next.key())? + 1..].iter();
                let first = first
                    .take_while(|r| !matches!(r, Row::Section { .. }))
                    .find_map(|r| match r {
                        Row::Project { path, .. } => Some(path.clone()),
                        _ => None,
                    });
                return Some(put_project(path, (*there)?, first));
            }
            let sections = rows[..from].iter().rev().filter_map(|r| match r {
                Row::Section { slot, .. } => *slot,
                _ => None,
            });
            let before = sections.into_iter().find(|s| s != slot)?;
            return Some(put_project(path, before, None));
        }
        _ => return None,
    };
    drop_on(rows, sessions, key, &next.key(), down)
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
