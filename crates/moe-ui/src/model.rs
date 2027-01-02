//! What the window knows and how it changes: one state machine, `step(model, now, event) -> effects` (ADR 0135 item 3). Nothing here waits,
//! draws or sends; the effects are carried out by [`crate::app`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use moe_core::Img;
use moe_core::notice::Progress;
use moe_core::say::TranscriptView;
use moe_proto::client::{Link, OLDER_PAGE};
use moe_proto::{
    BlobData, BoardSettings, BoardSnapshotReply, BranchesReply, CardChanges, CardLog, CardReviews,
    CardStart, CardTalk, CardView, Command, Composer, DesignFrames, DesignOpened, Draft, Envelope,
    ErrorCode, Event as Wire, FileDiff, FoundItems, GithubBoard, GithubPreview, GithubStatus,
    Group, Item, LayoutOp, Markdown, Mentions, Notice as HostNotice, NoticesReply, Peer, Peers,
    Places, PluginEffect, Preferences, ProcessEnded, ProjectCreated, ProjectPlan, ProjectSetup,
    ProjectsReply, ProtoError, PullRequestPage, QueuedAction, QueuedMessage, Reason, Reply,
    RequestId, Response, SavedStep, SavedSteps, SavedView, SavedViews, SearchHit, SearchHits,
    SessionDigest, SessionInfo, SessionStarted, SessionStatus, SessionsReply, StartState,
    SymbolKind, TaskOutput, TasksReply, TermOpened, TestLog, TranscriptPage, ViewInfo, Watch,
};
use rune::machine::{Attempt, Effects, Seq};

use crate::ask;
use crate::beside::{Ask, Beside};
use crate::board::{self, Lanes, OpenCard};
use crate::cards::{self, Cards};
use crate::columns::{Aside, Columns, Of};
use crate::complete::Names;
use crate::composer::Boxes;
use crate::glance::{self, Glance, Glances};
use crate::load::{Load, LoadError};
use crate::panes::{self, Panes};
use crate::settings;
use crate::sheets::{self, Sheets};
pub use crate::talk::Conversation;
use crate::talk::{self, Mark, Picture, Put};
use crate::tree::{self, Filter, Look, Row};
use crate::writes::{self, End, Notice, Pending};
use crate::{create, group};

/// How long until the place of a web page is looked at again: it is in the window only after the first drawing.
pub const PLACE_AFTER: f64 = 0.05;
/// How often a page on its way is looked at.
pub const LOOK_AFTER: f64 = 0.15;

/// A loader shows only when the answer takes longer than this, so a fast one does not flash (plan: a first value, to tune in use).
pub const SKELETON_AFTER: f64 = 0.12;
/// After this long without an answer the screen says what it waits for and offers to try again.
pub const SLOW_AFTER: f64 = 10.0;
/// How long a Host that was asked to open is waited for before the button can be pressed again.
pub const OPEN_AGAIN_AFTER: f64 = 20.0;
/// How often the steps a person does outside Moe are looked at again.
pub const SETUP_AFTER: f64 = 2.0;
/// How long a machine that is still connecting is waited for, to go back to a conversation of it.
pub const COME_BACK_AFTER: f64 = 10.0;
/// What is typed is looked for in the conversations once the typing stops for this long.
pub const SEARCH_AFTER: f64 = 0.2;
/// How long what was done offers to be undone.
pub const UNDO_AFTER: f64 = 8.0;
/// The runs of the open conversation are asked for again this long after the last answer, while one of them goes on. No event tells them.
pub const TASKS_AFTER: f64 = 2.0;
/// How long after an answer the map of the symbols is asked for again, while it is being made.
pub const MAP_AFTER: f64 = 1.0;
/// And, once it is made and while somebody looks at it, after this long: the files may have changed.
pub const MAP_AGAIN_AFTER: f64 = 8.0;
/// After an agent wrote in the code that is on the screen it is read again, and what it writes meanwhile comes with it.
pub const CODE_AFTER: f64 = 0.8;
/// An engine that is being installed is looked for this often.
pub const WELCOME_AFTER: f64 = 4.0;
/// What the person writes in a file is kept for the next run after they stop for this long.
pub const KEEP_AFTER: f64 = 1.0;
/// How long an edit stays on the screen, at the least, for who follows all the agents.
pub const EDIT_AFTER: f64 = 2.0;
/// A tab the agent opened, and the end of one that only follows a task, show after this long.
pub const TABS_AFTER: f64 = 3.0;
/// The changes and the file of the tasks are looked at again this often while they are in sight.
pub const CHANGES_AFTER: f64 = 5.0;
/// The same while none goes on: one may start that the conversation does not tell of.
pub const CHIP_AFTER: f64 = 15.0;
/// The same for the messages that wait for its agent.
pub const QUEUE_AFTER: f64 = 2.0;
/// The notices are read again this long after the last answer while a progress is shown in the title bar, and after other news of the
/// Host: no event tells of one. A window with neither does not wake for them.
pub const NOTICES_AFTER: f64 = 3.0;
/// While a Host is at work on a move, the other one is told this often that somebody still leads.
pub const LEADS_AFTER: f64 = 20.0;
/// How long until a step of a move is asked for again, when the Host is busy or the line came back.
pub const STEP_AFTER: f64 = 2.0;
/// How long after the list of the other Moes came it is asked for again.
pub const PEERS_AFTER: f64 = 20.0;
/// The pace of the current interface for the manager and what plugins draw, and for a design.
pub const USE_AFTER: f64 = 2.0;
pub const DESIGN_AFTER: f64 = 5.0;
/// The same while the only thing awaited is a pull request.
pub const WATCH_AFTER: f64 = 30.0;
/// While a pairing code waits for its device, the list of devices is read again this long after the last answer: no event tells of a new one.
pub const DEVICES_AFTER: f64 = 2.0;
/// How long one word for "thinking" stays.
pub const VERB_AFTER: f64 = moe_i18n::THINKING_VERB_MS as f64 / 1000.0;
/// How long a command that ended keeps the room it had while it ran, in the style that shows it run: the time to read its end.
pub const REST_AFTER: f64 = 8.0;
/// The time of a turn is said in seconds.
pub const TURN_AFTER: f64 = 1.0;
/// It is said from its first minute on, as in the current interface.
pub const TURN_SAID: u64 = 60;
/// The most a Host returns in one page.
pub const PAGE: usize = 200;
/// The most conversations a search brings. With more than this the words are too few to choose by.
pub const HITS: usize = 30;
pub use moe_kit::motion::CLOCK_EVERY;
/// One letter is in every conversation.
const LETTERS: usize = 2;
/// How many notices are shown; the oldest leaves first.
const NOTICES: usize = 3;

/// What this interface asks for. A read is asked again by itself when the connection comes back; a write ([`crate::writes`]) never is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    /// The notices again, for the progress of the title bar. Apart from the list of them, which shows its own wait.
    Progress,
    /// The Moes that are opened through this one (ADR 0192).
    Peers,
    Sessions,
    Projects,
    Conversation(String),
    /// The page of a conversation that ends before this item.
    Older(String, usize),
    /// Only what a page says of the item at this place: no event brings it. Nobody waits for it.
    Details(String, usize),
    Picture(Picture),
    /// The logo of a project, by the SHA-256 the Host named.
    Logo(String),
    /// The runs of `run_task` of a session and the queues they are in.
    Tasks(String),
    /// The messages of a session that wait for its agent.
    Queue(String),
    /// What a whole conversation did, for its summary.
    Digest(String),
    /// The items of a session with these words.
    Found(String, String),
    /// The end of the log of a run of a session.
    Output(String, String),
    /// A file the agent delivered, to be saved on this computer.
    File(Picture),
    /// The conversations with these words.
    Search(String),
    /// The branches of this project's folder.
    Branches(String),
    /// Where the tasks of this project may run.
    Places(String),
    /// What "@" and these words may be, in this session.
    Names(String, String),
    /// The symbols of the folder of a session.
    Map(String),
    /// What the Host told the person lately.
    Notices,
    /// Every card, for the board and for the codes in the words. Without them the words stay plain, and only the board says why.
    Cards,
    /// A card with all of its words: the list of them has only their start.
    Card(i64),
    /// What happened to a card.
    CardLog(i64),
    /// What is said on it.
    CardTalk(i64),
    /// The rounds of its review and what it lacks to go in (MOE-1592).
    CardReviews(i64),
    /// The files its branch changes, and how it came into the base.
    CardChanges(i64),
    /// One of them, as git writes it.
    CardDiff(i64, String),
    /// What a test of a round wrote.
    TestLog(i64, i64, String),
    /// The limits and the switches of the board of this project.
    Board(String),
    /// The pull requests this project's board watches.
    Watchers(String),
    /// What the council decided in this project, and the decisions it has on record.
    Council(String),
    /// The files of this project, or of one of its copies, and the text of one of them.
    Files(String, Option<String>),
    /// The copies of it where work goes on.
    Trees(String),
    /// What its agents saved of what they tried, and the steps of one of them.
    SavedViews(String),
    SavedView(String, i64),
    Source(String, Option<String>, String),
    /// What is declared in the source of this project with these letters.
    Symbols(String, String),
    /// The map of its symbols: how it is, and the ones with these words, of this kind when one is said.
    CodeMap(String, String, Option<SymbolKind>),
    /// One of them by its id, with who uses it.
    Symbol(String, String),
    /// The rules of this project, as they are written.
    Rules(String),
    /// What happened in this project.
    Diary(String),
    /// The workers of each machine.
    Machines,
    /// The engines and their models.
    Engines,
    /// The frames of the design that is open in the program of designs, for a card of this project.
    Frames(String),
    /// How the board of this project goes to GitHub.
    Github(String),
    /// What would go there and come back, with the choices as they are saved.
    DryRun(String),
    /// What a pane beside the open conversation shows.
    Panel(panes::Ask),
    /// What a panel beside the conversation shows.
    Beside(Ask),
    /// What a page of the settings is made of.
    Settings(settings::Ask),
    /// Who is in this group chat, and who is at work there.
    Group(String),
    /// The bots that "@" calls.
    Bots,
    /// What Moe would make of this idea, in this folder or else where the last one went.
    Plan(String, Option<String>),
    /// What is left to the person for this new project.
    Setup(String),
}

impl Read {
    /// Its answer is kept for the tab that asked, and not for all of them.
    fn is_of_tab(&self) -> bool {
        matches!(
            self,
            Read::Picture(_)
                | Read::Panel(_)
                | Read::Tasks(_)
                | Read::Queue(_)
                | Read::Found(..)
                | Read::Output(..)
                | Read::Board(_)
                | Read::Card(_)
                | Read::CardLog(_)
                | Read::CardTalk(_)
                | Read::CardReviews(_)
                | Read::CardChanges(_)
                | Read::CardDiff(..)
                | Read::TestLog(..)
                | Read::Frames(_)
                | Read::SavedViews(_)
                | Read::SavedView(..)
                | Read::Watchers(_)
                | Read::Council(_)
                | Read::Files(..)
                | Read::Trees(_)
                | Read::Source(..)
                | Read::CodeMap(..)
                | Read::Symbol(..)
                | Read::Rules(_)
                | Read::Diary(_)
                | Read::Machines
                | Read::Engines
        )
    }

    /// What the lists of every machine are made of. The rest is only for the screen of the one in use.
    fn is_of_lists(&self) -> bool {
        matches!(
            self,
            Read::Sessions
                | Read::Projects
                | Read::Cards
                | Read::Logo(_)
                | Read::Peers
                | Read::Search(_)
                | Read::File(_)
                | Read::Settings(settings::Ask::Preferences)
        )
    }

    /// What is asked for in the place of this when its machine is in use again. `None`: whatever needs it asks by itself then.
    fn for_later(self) -> Option<Self> {
        match self {
            // One for all its items: many may come before somebody looks.
            Read::Details(key, _) => Some(Read::Conversation(key)),
            Read::Older(..)
            | Read::Picture(_)
            | Read::Progress
            | Read::Digest(_)
            | Read::Tasks(_)
            | Read::Queue(_)
            | Read::Found(..)
            | Read::Output(..)
            | Read::Names(..)
            | Read::Panel(_)
            | Read::Beside(_)
            | Read::Group(_) => None,
            other => Some(other),
        }
    }

    pub fn command(&self, page: usize) -> Command {
        match self {
            Read::Sessions => Command::ListSessions {
                all: Some(true),
                status: None,
                project: None,
                session_id: None,
            },
            Read::Projects => Command::ListProjects,
            Read::Panel(ask) => ask.command(),
            Read::Branches(project) => Command::ListBranches {
                project: project.clone(),
            },
            Read::Frames(project) => Command::ListDesignFrames {
                project: project.clone(),
            },
            Read::Places(project) => Command::ListPlaces {
                project: project.clone(),
            },
            Read::Names(key, query) => Command::FindMentions {
                session_id: key.clone(),
                query: query.clone(),
            },
            Read::Map(key) => Command::SymbolMap {
                session_id: key.clone(),
            },
            Read::Notices | Read::Progress => Command::ListNotices,
            Read::Peers => Command::ListPeers,
            Read::Digest(key) => Command::GetSessionDigest {
                session_id: key.clone(),
            },
            Read::Found(key, words) => Command::FindInSession {
                session_id: key.clone(),
                query: words.clone(),
            },
            Read::Output(key, task) => Command::ReadTaskOutput {
                session_id: key.clone(),
                task: task.clone(),
            },
            Read::Search(words) => Command::SearchSessions {
                query: words.clone(),
                archived_only: false,
                limit: HITS,
            },
            Read::Conversation(key) => Command::GetTranscriptPage {
                session_id: key.clone(),
                before: None,
                limit: page,
            },
            Read::Older(key, before) => Command::GetTranscriptPage {
                session_id: key.clone(),
                before: Some(*before),
                limit: OLDER_PAGE,
            },
            Read::Details(key, at) => Command::GetTranscriptPage {
                session_id: key.clone(),
                before: Some(at + 1),
                limit: 1,
            },
            Read::Picture(it) | Read::File(it) => it.command(),
            Read::Logo(sha256) => Picture::Content(sha256.clone()).command(),
            Read::Tasks(key) => Command::ListTasks {
                session_id: key.clone(),
            },
            Read::Queue(key) => Command::GetComposer {
                session_id: key.clone(),
            },
            Read::Cards => Command::BoardSnapshot {
                project: None,
                card: None,
                lanes: vec![],
                all: Some(true),
            },
            Read::Card(card) => Command::GetCard {
                card: *card,
                project: None,
            },
            Read::CardLog(card) => Command::GetCardLog { card: *card },
            Read::CardTalk(card) => Command::GetCardTalk { card: *card },
            Read::CardReviews(card) => Command::GetCardReviews { card: *card },
            Read::CardChanges(card) => Command::GetCardChanges { card: *card },
            Read::CardDiff(card, path) => Command::GetCardDiff {
                card: *card,
                path: path.clone(),
            },
            Read::TestLog(card, round, test) => Command::GetTestLog {
                card: *card,
                round: *round,
                test: test.clone(),
            },
            Read::Board(project) => Command::GetBoardSettings {
                project: project.clone(),
            },
            Read::Watchers(project) => Command::ListWatchers {
                project: project.clone(),
            },
            Read::Council(project) => Command::ListCouncilDecisions {
                project: project.clone(),
            },
            Read::Files(project, copy) => Command::ListProjectFiles {
                project: project.clone(),
                copy: copy.clone(),
            },
            Read::SavedViews(project) => Command::ListSavedViews {
                project: project.clone(),
            },
            Read::SavedView(project, id) => Command::GetSavedView {
                project: project.clone(),
                id: *id,
            },
            Read::Trees(project) => Command::ListWorktrees {
                project: project.clone(),
            },
            Read::Source(project, copy, path) => Command::GetSourceFile {
                project: project.clone(),
                copy: copy.clone(),
                path: path.clone(),
            },
            Read::Symbols(project, query) => Command::FindSymbols {
                project: project.clone(),
                query: query.clone(),
            },
            Read::CodeMap(project, query, kind) => Command::GetCodeMap {
                project: project.clone(),
                query: query.clone(),
                kind: *kind,
            },
            Read::Symbol(project, id) => Command::GetSymbol {
                project: project.clone(),
                id: id.clone(),
            },
            Read::Rules(project) => Command::GetProjectRules {
                project: project.clone(),
            },
            Read::Diary(project) => Command::GetDiary {
                project: project.clone(),
            },
            Read::Machines => Command::ListMachineWorkers,
            Read::Engines => Command::ListEngines,
            Read::Github(project) => Command::GetGithubBoard {
                project: project.clone(),
            },
            Read::DryRun(project) => Command::PreviewGithubBoard {
                project: project.clone(),
            },
            Read::Beside(ask) => ask.command(),
            Read::Settings(ask) => ask.command(),
            Read::Group(key) => Command::GetGroup {
                session_id: key.clone(),
            },
            Read::Bots => Command::GetPreferences,
            Read::Plan(idea, parent) => Command::PlanProject {
                idea: idea.clone(),
                parent: parent.clone(),
            },
            Read::Setup(project) => Command::GetProjectSetup {
                project: project.clone(),
            },
        }
    }
}

/// The files as they were before a message, which can go back with the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesCopy {
    Kept,
    Missing,
    /// The Host was asked and did not answer yet.
    Asked,
    /// This Host is from before they were told: it says so only when it is asked to go back.
    Untold,
}

/// How long the person has waited for a request, in the three steps the screen tells apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Patience {
    #[default]
    Quiet,
    Waiting,
    Slow,
}

/// Moves the patience on after `waited` seconds; true when it changes.
fn grow(patience: &mut Patience, waited: f64) -> bool {
    let next = if waited >= SLOW_AFTER {
        Patience::Slow
    } else if waited >= SKELETON_AFTER {
        Patience::Waiting
    } else {
        *patience
    };
    std::mem::replace(patience, next) != next
}

fn due_at(patience: Patience, since: f64) -> Option<f64> {
    match patience {
        Patience::Quiet => Some(since + SKELETON_AFTER),
        Patience::Waiting => Some(since + SLOW_AFTER),
        Patience::Slow => None,
    }
}

static NOTHING: ProjectsReply = ProjectsReply {
    projects: Vec::new(),
    layout: None,
    names: std::collections::BTreeMap::new(),
    codes: std::collections::BTreeMap::new(),
    person: None,
    icons: std::collections::BTreeMap::new(),
    account: None,
    repositories: std::collections::BTreeMap::new(),
    chosen: std::collections::BTreeMap::new(),
};

/// A [`Load`] and how long its current attempt has been out.
#[derive(Debug)]
pub struct Fetch<T> {
    pub load: Load<T>,
    pub patience: Patience,
    since: f64,
}

/// The Views saved in one project, and how many its conversations said there are.
#[derive(Debug, Default)]
pub(crate) struct Saved {
    of: Option<String>,
    count: Option<u32>,
    all: Fetch<Vec<SavedView>>,
    /// The one that was opened last.
    one: Option<(i64, Fetch<Vec<SavedStep>>)>,
}

// Derived, it would ask for a default of what is read.
impl<T> Default for Fetch<T> {
    fn default() -> Self {
        Self {
            load: Load::default(),
            patience: Patience::default(),
            since: f64::default(),
        }
    }
}

impl<T> Fetch<T> {
    pub fn shown(&self) -> Option<&T> {
        self.load.shown()
    }

    pub(crate) fn begin(&mut self, attempt: Attempt, now: f64, patience: Patience) {
        self.load.begin(attempt);
        self.since = now;
        self.patience = patience;
    }

    /// Moves the patience on; true when the screen changes.
    pub(crate) fn tick(&mut self, now: f64) -> bool {
        if self.load.waiting_for().is_none() {
            return false;
        }
        grow(&mut self.patience, now - self.since)
    }

    pub(crate) fn due(&self) -> Option<f64> {
        self.load.waiting_for()?;
        due_at(self.patience, self.since)
    }
}

/// The conversations with the words that were typed.
#[derive(Debug)]
pub struct Search {
    pub words: String,
    /// When to ask for them; `None` once that was done.
    at: Option<f64>,
    pub hits: Fetch<Vec<SearchHit>>,
    /// The project whose source is looked in too, and what is declared there with those letters.
    pub code: Option<(String, Fetch<moe_proto::Symbols>)>,
}

/// The items of the open conversation with the words that were typed.
#[derive(Debug)]
pub struct Found {
    pub words: String,
    at: Option<f64>,
    pub hits: Fetch<Vec<usize>>,
    /// Which of them the person is at.
    pub place: usize,
}

impl Found {
    /// The places in the transcript, the oldest first.
    pub fn all(&self) -> &[usize] {
        self.hits.load.shown().map_or(&[], Vec::as_slice)
    }
}

/// What is awaited under the id of a request.
#[derive(Debug)]
enum Asked {
    Read(Read, Attempt),
    Write(u64),
    /// Something the message with this number carries.
    Upload(u64),
}

#[derive(Debug)]
pub struct Model {
    /// As the Host confirmed them; [`Model::listed`] has what is on its way too.
    pub sessions: Fetch<Vec<SessionInfo>>,
    pub projects: Fetch<ProjectsReply>,
    /// The two lists with the writes that were not answered yet. Only while there is one.
    ahead: Option<(ProjectsReply, Vec<SessionInfo>)>,
    /// The commands on their way, oldest first.
    pub pending: Vec<Pending>,
    /// The messages of the open conversation that the Host took and that nothing shows yet, each with the reading of the queue that will say
    /// where it is.
    pub(crate) landing: Vec<(Pending, Option<Attempt>)>,
    pub notices: Vec<Notice>,
    /// The pointer or the keyboard is on a notice: none leaves meanwhile.
    held: bool,
    /// The connection fell with a write on its way, so the lists are asked for again when it is back.
    unsure: bool,
    /// The rows of the sidebar. The same `Arc` while nothing in them changes.
    pub rows: Arc<Vec<Row>>,
    pub rows_rev: u64,
    /// Of the open Hub: where the person had stopped, and how far the Host was told it was read.
    pub hub_line: Option<usize>,
    pub(crate) hub_marked: usize,
    /// What the person opened or closed in this window, by the key of the row.
    folds: HashMap<String, bool>,
    /// The sessions that stopped working and were not opened since.
    pub finished: HashSet<String>,
    pub digests: HashMap<String, Load<SessionDigest>>,
    pub search: Option<Search>,
    /// The branches of the projects that were looked at.
    pub branches: HashMap<String, Fetch<BranchesReply>>,
    /// Where the tasks of the projects may run. Read when a conversation of the project opens, and again with the menu.
    pub places: HashMap<String, Fetch<Places>>,
    /// The notices of the Host, the last one first. Read each time the list of them opens: no event tells of one.
    pub told: Fetch<Vec<HostNotice>>,
    /// The ones that show in the corner: only the program that owns the Host says which ([`State::shows`](crate::app::State::shows)).
    pub of_host: Vec<HostNotice>,
    /// The notices as last read for the title bar, when they may be read again, and whether the Host said anything since.
    progress: Fetch<Vec<HostNotice>>,
    progress_at: Option<f64>,
    progress_news: bool,
    /// The Moes that are opened through the first connection, and when they may be asked for again. Only a client that can go through it asks.
    pub(crate) peers: Fetch<Vec<Peer>>,
    pub(crate) peers_at: Option<f64>,
    /// What the computer of the first connection runs on, as it said with that list.
    pub(crate) runs_on: Option<String>,
    /// What the computers of the tasks are called, by what the tasks know each by.
    pub(crate) machine_names: std::collections::BTreeMap<String, String>,
    pub(crate) goes_through: bool,
    /// Every conversation opened since the window appeared: going back to one shows it at once and refreshes over it.
    pub conversations: HashMap<String, Fetch<Conversation>>,
    /// The page above each of them, while it is on its way or when it did not come.
    pub older: HashMap<String, Load<()>>,
    /// What the person opened or closed in each of them.
    pub(crate) marks: HashMap<String, HashSet<Mark>>,
    /// The pictures of the open conversation.
    pub pictures: HashMap<Picture, Load<Img>>,
    /// The logos of the projects, by SHA-256. They stay whatever conversation is open.
    pub logos: HashMap<String, Load<Img>>,
    /// When the rows that say a time are looked at again. `None` while no row says one.
    clock_at: Option<f64>,
    pub tasks: Load<TasksReply>,
    /// When to ask for the runs. `None` while no run of the open conversation goes on.
    pub(crate) tasks_at: Option<f64>,
    /// The person's messages that wait for the agent of the open conversation. No event tells of them, so they are read again when the session
    /// changes and, while there are some, every [`QUEUE_AFTER`].
    pub queue: Load<Vec<QueuedMessage>>,
    pub(crate) queue_at: Option<f64>,
    pub found: Option<Found>,
    /// The item somebody asked to see. The older pages come until it is here.
    pub(crate) seek: Option<usize>,
    /// The end of the log of the run whose id is here.
    pub output: Option<(String, Fetch<TaskOutput>)>,
    pub panes: Panes,
    /// When to read it again, while the run goes on.
    pub(crate) output_at: Option<f64>,
    /// For every conversation, until the window closes, as in the current interface.
    pub view: TranscriptView,
    /// What the box of the open conversation offers (engines, modes, commands), read together with the queue.
    pub about: Option<Composer>,
    /// What is written in each conversation.
    pub boxes: Boxes,
    /// How many words for "thinking" were shown, and when the next one is due while nothing else says that the agent works.
    pub verb: u64,
    pub(crate) verb_at: Option<f64>,
    /// When the time of the turn is looked at again. `None` while no line has room for it.
    pub(crate) turn_at: Option<f64>,
    /// The rows on screen, and whether the first one is about to be. The window tells; [`Event::Tick`] asks for what they need.
    pub seen: Range<usize>,
    pub near_top: bool,
    /// The item the last run was being read at, while it is in a page above the ones that are here.
    pub back_to_item: Option<usize>,
    /// The open conversation shows its end: what is new pushes the rest up, and nobody is reading further back.
    pub at_end: bool,
    pub cards: Fetch<Cards>,
    /// The same with the writes that were not answered yet. Only while there is one about a card.
    cards_ahead: Option<Cards>,
    /// The project whose board is on the screen, in the place of a conversation.
    pub board: Option<String>,
    /// What each of its lanes has, in the order it is drawn. The same `Arc` while nothing in them changes.
    pub lanes: Arc<Lanes>,
    pub lanes_rev: u64,
    /// As the Host confirmed them; [`Model::board_settings`] has what is on its way too.
    pub settings: Fetch<BoardSettings>,
    /// Who is in the open group chat, and the bots.
    pub chat: group::Chat,
    /// An app being made from an idea.
    pub create: create::Create,
    pub sheets: Sheets,
    /// The frames a card can be linked to, of the project they were asked for.
    pub frames: Option<(String, Fetch<DesignFrames>)>,
    /// The pages the agents have open, as the Host last said.
    pub live_views: Vec<ViewInfo>,
    pub(crate) saved: Saved,
    /// The card that is open, over the board or over a conversation.
    pub card: Option<OpenCard>,
    /// The page of an issue has its conversation, its code and its review in parts. On until the person turns it off, and kept by the
    /// window.
    pub issue_parts: bool,
    /// Moves on when [`Model::cards`] changes, and never back: what was drawn from them is kept under it.
    pub cards_rev: u64,
    /// Of the project asked for last ([`Event::Github`]).
    pub github: Fetch<GithubStatus>,
    pub dry_run: Fetch<GithubPreview>,
    /// The choices the dry run was made of.
    pub dry_of: Option<GithubBoard>,
    pub beside: Beside,
    /// The servers that run on the computer of the Host, as it told: the port and the program.
    pub ports: Vec<(u16, String)>,
    /// What the pages of the settings read.
    pub set: settings::Known,
    pub open: Option<String>,
    /// The tabs beside this one, and its place among them.
    pub columns: Columns,
    /// What is kept of each of the others.
    pub(crate) asides: HashMap<String, Aside>,
    /// The tab each question is of, until its answer comes.
    pub(crate) askers: HashMap<Attempt, u32>,
    /// What is in hand now is of a tab that is not the active one ([`Model::as_open`]): the lists stay as they are.
    pub(crate) parked: bool,
    /// A page of the window is over the conversation of the active tab.
    pub(crate) paged: bool,
    /// The session that was started from here and is not in the list yet: it is shown there when it comes.
    started: Option<String>,
    /// What a folder was opened in last: `None` is the file manager. shortcut: only until the window closes; the settings screen keeps it.
    pub folder_app: Option<String>,
    /// The conversations open before this one, the last one last, and the ones gone back from.
    pub back: Vec<String>,
    pub forward: Vec<String>,
    pub filter: Filter,
    /// The project the list is narrowed to, while it is one of the list; `None` is all of them.
    pub focus: Option<String>,
    /// The list is of one project from the start, and of the one of whatever is opened. The program of the product says so.
    pub narrow: bool,
    /// It was made to be of one already: the person may have asked for all of them since.
    narrowed: bool,
    /// What goes on in each project.
    pub(crate) glances: Glances,
    /// The projects that another machine of the window has too, which `crate::twins` says, and their conversations here.
    twins: tree::Twinned,
    /// The conversations that go to another computer, went, or came.
    goings: tree::Goings,
    pub(crate) talks: BTreeMap<String, tree::Talks>,
    /// Counts the times the lists may have changed.
    pub(crate) turns: u64,
    /// The writes that start a conversation nobody is taken to.
    asides_to_come: HashSet<u64>,
    /// The list has the overview of its project.
    overview: bool,
    /// When the connection fell, in Unix seconds: all that is here is as it was then.
    pub(crate) fell_at: Option<i64>,
    /// The Host is on this computer, the only place where the order of the sidebar can be changed.
    pub local: bool,
    pub page: usize,
    /// Which of the window's connections is in use.
    pub connection: usize,
    /// Where that connection is. `None` for a client that has no link to lose (made-up data, a Host in the same process).
    pub link: Option<Link>,
    /// When the person asked to open the Host, until it answers or [`OPEN_AGAIN_AFTER`] passes.
    pub opening: Option<f64>,
    seq: Seq,
    asked: HashMap<RequestId, Asked>,
    count: u64,
    /// The [`Pending::id`] of the last write that was asked for, also when it did not leave.
    pub(crate) last_write: u64,
    /// Another machine is in use (ADR 0233): this one goes on with its lists, and asks for nothing that only the screen needs.
    pub(crate) aside: bool,
    /// What it would have asked for meanwhile.
    missed: HashSet<Read>,
    /// The settings of the computer the window is on, while this is another one.
    pub(crate) of_window: Option<Preferences>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            sessions: Fetch::default(),
            projects: Fetch::default(),
            ahead: None,
            pending: Vec::new(),
            landing: Vec::new(),
            notices: Vec::new(),
            held: false,
            unsure: false,
            rows: Arc::default(),
            rows_rev: 0,
            hub_line: None,
            hub_marked: 0,
            folds: HashMap::new(),
            finished: HashSet::new(),
            digests: HashMap::new(),
            search: None,
            branches: HashMap::new(),
            places: HashMap::new(),
            told: Fetch::default(),
            of_host: Vec::new(),
            progress: Fetch::default(),
            progress_at: None,
            progress_news: true,
            peers: Fetch::default(),
            peers_at: None,
            runs_on: None,
            machine_names: std::collections::BTreeMap::new(),
            goes_through: false,
            conversations: HashMap::new(),
            older: HashMap::new(),
            marks: HashMap::new(),
            pictures: HashMap::new(),
            logos: HashMap::new(),
            clock_at: None,
            tasks: Load::default(),
            tasks_at: None,
            queue: Load::default(),
            queue_at: None,
            found: None,
            seek: None,
            output: None,
            panes: Panes::default(),
            output_at: None,
            view: TranscriptView::default(),
            about: None,
            boxes: Boxes::default(),
            verb: 0,
            verb_at: None,
            turn_at: None,
            seen: 0..0,
            near_top: false,
            back_to_item: None,
            at_end: true,
            cards: Fetch::default(),
            cards_ahead: None,
            board: None,
            lanes: Arc::default(),
            lanes_rev: 0,
            settings: Fetch::default(),
            chat: group::Chat::default(),
            create: create::Create::default(),
            sheets: Sheets::default(),
            frames: None,
            live_views: Vec::new(),
            saved: Saved::default(),
            card: None,
            issue_parts: true,
            cards_rev: 0,
            github: Fetch::default(),
            dry_run: Fetch::default(),
            dry_of: None,
            beside: Beside::default(),
            ports: Vec::new(),
            set: settings::Known::default(),
            open: None,
            columns: Columns::default(),
            asides: HashMap::new(),
            askers: HashMap::new(),
            parked: false,
            paged: false,
            started: None,
            folder_app: None,
            back: Vec::new(),
            forward: Vec::new(),
            filter: Filter::All,
            focus: None,
            narrow: false,
            narrowed: false,
            glances: Glances::new(),
            twins: tree::Twinned::default(),
            goings: tree::Goings::default(),
            talks: BTreeMap::new(),
            turns: 0,
            asides_to_come: HashSet::new(),
            overview: true,
            fell_at: None,
            local: false,
            page: PAGE,
            connection: 0,
            link: None,
            opening: None,
            seq: Seq::new(),
            asked: HashMap::new(),
            count: 0,
            last_write: 0,
            aside: false,
            missed: HashSet::new(),
            of_window: None,
        }
    }
}

#[derive(Debug)]
pub enum Event {
    /// Use this connection: the window's first turn, another one picked, or the same one again after it was refused.
    Connect(usize),
    /// Where the connection is now. Sent every turn, after what arrived in it, so a link that broke and came back between two turns is not missed.
    Link(Link),
    /// Start the Host of this connection, which is not running.
    OpenHost,
    Open(String),
    /// This conversation in a tab of its own, beside the active one.
    Beside(String),
    /// The same, at this place among the tabs.
    PutAt(String, usize),
    /// A tab at this place with nothing in it yet, for a page. The page of a pane is about this conversation.
    PageAt(usize, Option<String>),
    /// The active tab is about this conversation from now on, which may be in a tab of its own: the page of a pane comes next.
    About(String),
    /// The page of the active tab was left, and it has no conversation in sight.
    LeavePane,
    /// The tab with this key is the active one from now on.
    Column(String),
    CloseColumn(String),
    OnlyColumn,
    /// The active column goes one place to the right, or to the left.
    MoveColumn(bool),
    /// The columns the last run ended with.
    BringColumns(Columns),
    /// To the conversation open before this one, and to the one that was left that way.
    Back,
    Forward,
    Filter(Filter),
    /// An icon of the group column was pressed.
    /// The list is of this project from now on, or of all of them.
    Focus(Option<String>),
    /// Opens or closes the row with this key.
    Fold(String),
    /// Opens what has to be open for this session to be in the list.
    Reveal(String),
    RevealProject(String),
    /// What is typed in the search, after each letter. Empty when it closes.
    Find(String),
    /// What is typed in the search of the open conversation, after each letter. Empty when it closes.
    FindHere(String),
    /// What is looked for in the map of the symbols, after each letter, and of what kind.
    LookInMap(String, Option<SymbolKind>),
    /// To the next place with those words, or back to the one before.
    Step(bool),
    /// The person is about to be asked whether the conversation goes back to this message: whether its files were kept is read again.
    Copy(usize),
    /// Shows this item of the open conversation.
    Seek(usize),
    /// The log of this run is about to be read; `None` when it closes.
    Output(Option<String>),
    /// This picture is about to be shown, and may be far from the rows on screen.
    Show(Picture),
    View(TranscriptView),
    /// Something this computer did, with no Host in it.
    Did(&'static str),
    /// The summary of this session is about to be read.
    Peek(String),
    /// The pointer or the keyboard rests on this project.
    Look(String),
    /// This write could not even be asked for, and why.
    Failed(&'static str, String),
    /// A page of the browser saved this file in Downloads, or did not get to.
    Downloaded(String, bool),
    /// The board of this project on GitHub is about to be read.
    Github(String),
    /// The pages that are open now.
    LiveViews(Vec<ViewInfo>),
    /// A program made this view.
    ViewServed {
        view: u16,
        title: String,
    },
    /// Shows the board of this project.
    Board(String),
    /// This card is about to be read in full; `None` when it closes.
    Card(Option<i64>),
    /// The page of an issue has its parts, or not.
    IssueParts(bool),
    /// The file of the open issue whose lines are read; `None` closes it.
    CardFile(Option<String>),
    /// The test of a round whose log is shown.
    TestLog(Option<(i64, String)>),
    /// Sends what is in the box of the open conversation, to wait for the end of the turn when `true`.
    Submit(bool),
    /// Says this in the open conversation, with nothing of what is in its box.
    Say(String),
    /// Answers what the agent of the open conversation asks, or fills its form.
    Reply(ask::Reply),
    /// The menu of the machines opens: where the project's tasks may run is read again.
    Places,
    /// The panel of the context opens: what it says is read again.
    Context,
    /// Takes back the last message that waits, or interrupts the turn.
    Halt,
    /// Sends a command that changes something. The only way one leaves.
    Write(Command),
    /// Takes back what this notice says was done.
    Undo(u64),
    Dismiss(u64),
    /// The pointer or the keyboard came to the notices, or left them.
    Hold(bool),
    /// Opens or closes a part of the open conversation.
    Mark(Mark),
    /// Shows the screen of a new app, in the place of what is there.
    Create,
    /// The new app goes in this folder.
    CreateIn(String),
    /// Back from the plan to the idea.
    EditIdea,
    /// Ask again: the retry button, or the reload button.
    Again(Read),
    /// The request for `attempt` left with this id.
    Sent {
        id: RequestId,
        read: Read,
        attempt: Attempt,
    },
    /// The write left with this id.
    Wrote {
        id: RequestId,
        write: u64,
    },
    /// Something the message `write` carries left with this id.
    Uploads {
        id: RequestId,
        write: u64,
    },
    Arrived(Envelope),
    /// Another machine is in use from now on, or this one is again. Nothing that was read goes.
    Leave,
    TakeUp,
    /// Time passed.
    Tick,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Close the client in use and make the one of this connection.
    Connect(usize),
    /// The Moes that are opened through the first connection are others.
    Peers,
    OpenHost,
    Ask {
        read: Read,
        attempt: Attempt,
    },
    Write {
        write: u64,
        command: Command,
    },
    /// Sends something that the message `write` carries, which goes after it.
    Upload {
        write: u64,
        command: Command,
    },
    /// This picture is here: make it ready to be drawn.
    Decode(Picture, Img),
    /// Puts this in the clipboard.
    Copy(String),
    /// Brings the row that starts at this item to the middle.
    Reach(usize),
    /// The delivered file came, or why it did not.
    Keep(Picture, Result<Vec<u8>, String>),
    /// What a plugin asks this window for, after one of its buttons.
    Plugin(PluginEffect),
    /// This change would stop what is named here, one a line: the person says whether it does.
    Stops(Command, String),
    /// The file that was sent is on the disk.
    Saved(Command),
    /// The open file changed before it was saved: it is on its way, and then it is saved again.
    SaveAgain,
    /// What is on screen changed.
    Redraw,
}

impl Model {
    pub fn conversation(&self) -> Option<(&str, &Fetch<Conversation>)> {
        let key = self.open.as_deref()?;
        Some((key, self.conversations.get(key)?))
    }

    /// The agent of the open conversation is at work.
    pub fn running(&self) -> bool {
        self.here().is_some_and(Of::running)
    }

    /// The agent works and nothing else on screen says so ([`Of::works_in_silence`]).
    pub fn works_in_silence(&self) -> bool {
        self.here().is_some_and(Of::works_in_silence)
    }

    /// True when the word for "thinking" changed.
    fn next_verb(&mut self, now: f64) -> bool {
        let due = self.verb_at.is_some_and(|at| now >= at);
        if !self.works_in_silence() {
            (self.verb, self.verb_at) = (0, None);
            return false;
        }
        if due || self.verb_at.is_none() {
            self.verb += u64::from(due);
            self.verb_at = Some(now + VERB_AFTER);
        }
        due
    }

    /// For how long the agent of the open conversation has been in its turn ([`Of::turn_secs`]).
    pub fn turn_secs(&self) -> Option<u64> {
        self.here()?.turn_secs()
    }

    /// The same when it is long enough to be said.
    pub fn turn_said(&self) -> Option<u64> {
        self.turn_secs().filter(|secs| *secs >= TURN_SAID)
    }

    /// The clock, for what is only of the conversation that is open. True when the screen changes.
    pub(crate) fn tick_talk(&mut self, now: f64) -> bool {
        let open = self.open.as_ref();
        let open = open.and_then(|k| self.conversations.get_mut(k));
        open.is_some_and(|f| f.tick(now))
            | self.found.as_mut().is_some_and(|f| f.hits.tick(now))
            | self.output.as_mut().is_some_and(|(_, o)| o.tick(now))
            | self.panes.tick(now)
            | self.next_verb(now)
            | self.next_turn_time(now)
    }

    /// True when the line that says the time of the turn has another one to say.
    fn next_turn_time(&mut self, now: f64) -> bool {
        let Some(secs) = self.turn_secs() else {
            self.turn_at = None;
            return false;
        };
        if self.turn_at.is_some_and(|at| now < at) {
            return false;
        }
        self.turn_at.replace(now + TURN_AFTER).is_some() && secs >= TURN_SAID
    }

    /// Whether the files can go back with the conversation to this message.
    pub fn copy_at(&self, at: usize) -> FilesCopy {
        let open = self.conversation();
        let info = open.and_then(|(key, _)| self.session(key));
        // A Host that tells of the copies also tells, since the same version, when a session that has messages was last used.
        let tells = info.and_then(|i| i.place.as_ref()?.last_activity).is_some();
        let c = open.and_then(|(_, f)| f.load.shown());
        match c.and_then(|c| c.copy_at(at)) {
            _ if !tells => FilesCopy::Untold,
            Some(true) => FilesCopy::Kept,
            Some(false) => FilesCopy::Missing,
            None => FilesCopy::Asked,
        }
    }

    /// Whether this part of the open conversation is open ([`Of::is_open`]).
    pub fn is_open(&self, mark: Mark, item: Option<&Item>) -> bool {
        self.here().is_some_and(|c| c.is_open(mark, item))
    }

    /// Every session, in the order it is shown in.
    pub fn listed(&self) -> &[SessionInfo] {
        let confirmed = || self.sessions.load.shown().map(Vec::as_slice);
        match &self.ahead {
            Some((_, sessions)) => sessions,
            None => confirmed().unwrap_or_default(),
        }
    }

    pub fn session(&self, id: &str) -> Option<&SessionInfo> {
        self.listed().iter().find(|s| s.session_id == id)
    }

    /// `None` until the Host said its projects.
    pub fn grouped(&self) -> Option<&ProjectsReply> {
        let confirmed = self.projects.load.shown()?;
        Some(self.ahead.as_ref().map_or(confirmed, |(p, _)| p))
    }

    /// The conversations opened in this window, the last one first and each once, without the one that is open.
    pub fn recent(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for id in self.forward.iter().chain(&self.back).rev() {
            if self.open.as_ref() != Some(id) && !out.contains(&id.as_str()) {
                out.push(id);
            }
        }
        out
    }

    /// The link is known to be down. A client that has none to lose never says so.
    pub fn cut_off(&self) -> bool {
        !matches!(self.link, None | Some(Link::Connected { .. }))
    }

    /// The write on its way for the row with this key.
    pub fn saving(&self, row: &str) -> Option<&Pending> {
        let about = |p: &&Pending| writes::is_about(&p.command, row);
        self.pending.iter().rfind(about)
    }

    /// The settings that rule this window: the ones of the Moe of its own computer.
    pub fn own(&self) -> Option<std::borrow::Cow<'_, Preferences>> {
        let of_window = self.of_window.as_ref().map(std::borrow::Cow::Borrowed);
        self.preferences().filter(|_| self.local).or(of_window)
    }

    /// The style of the chat the person picked; none is the default.
    pub fn chat_style(&self) -> String {
        self.own()
            .map_or_else(String::new, |p| p.chat_style.clone())
    }

    /// That style has a row for each step.
    pub(crate) fn steps_apart(&self) -> bool {
        self.own()
            .is_some_and(|p| moe_kit::steps_apart(&p.chat_style))
    }

    /// The tabs of the Terminal whose steps are on screen, in the style that shows them.
    pub(crate) fn tabs_seen(&self) -> Vec<String> {
        if !self.steps_apart() {
            return Vec::new();
        }
        let of = |key: &String| {
            let here = self.of(key);
            let Some(c) = here.shown() else {
                return Vec::new();
            };
            let rows = c.rows().get(here.seen().clone()).unwrap_or_default();
            let items = rows.iter().flat_map(|(from, to)| *from..*to);
            items.filter_map(|at| c.tab_at(at)).collect()
        };
        let all = self.open.iter().chain(self.asides.keys());
        all.flat_map(of).collect()
    }

    /// The conversations are cut in the rows of the style, whatever it was that changed: the settings, a page, a write that was refused.
    fn cut_by_style(&mut self) {
        let apart = self.steps_apart();
        let all = self.conversations.values_mut();
        for c in all.filter_map(|f| f.load.shown_mut()) {
            c.set_apart(apart);
        }
    }

    /// The project the list is of; `None` while it is of all of them.
    pub fn focused(&self) -> Option<&str> {
        let focus = self.focus.as_ref()?;
        let listed = &self.grouped()?.projects;
        listed.contains(focus).then_some(focus.as_str())
    }

    /// Whether this folder is a project of its list.
    pub(crate) fn lists(&self, path: &str) -> bool {
        let all = self.grouped();
        all.is_some_and(|p| p.projects.iter().any(|p| p == path))
    }

    /// A list of one project goes after what is on screen, which may be of another.
    pub(crate) fn follow(&mut self, project: Option<String>) {
        if self.focus.is_none() && !self.narrow {
            return;
        }
        self.focus = project.or(self.focus.take());
    }

    /// The window lists one project, or all of them: this one does the same when it is put in use.
    pub(crate) fn narrow_as(&mut self, one: bool) {
        if !one {
            self.focus = None;
        }
        self.narrow |= one;
        self.narrowed = !one || self.focus.is_some();
    }

    /// Whether a picture that was decoded is still of something here.
    pub(crate) fn keeps(&self, picture: &Picture) -> bool {
        matches!(picture, Picture::Content(sha) if self.logos.contains_key(sha))
            || self.pictures.contains_key(picture)
            || self.beside.has_picture(picture)
            || self.pictures_beside().any(|p| p == picture)
    }

    /// Once, when the projects came: the list is of the one on screen, or of the first.
    fn start_narrow(&mut self) {
        if !self.narrow || self.narrowed || self.aside {
            return;
        }
        let Some(all) = self.grouped().map(|p| p.projects.clone()) else {
            return;
        };
        self.narrowed = true;
        if self.focus.is_none() {
            let here = self.project_here();
            self.focus = here.or_else(|| all.into_iter().next());
        }
    }

    fn look(&self) -> Look<'_> {
        Look {
            projects: self.grouped(),
            sessions: self.listed(),
            cards: self.cards.shown(),
            filter: self.filter,
            folds: &self.folds,
            finished: &self.finished,
            // The list of one project is of the machine in use; of the others all is seen.
            focus: self.focused().filter(|_| !self.aside),
            waits: self.focused().map_or(0, |p| self.glance(p).waits.len()),
            overview: self.overview,
            live: &self.live_views,
            saved: self.saved_views(),
            twins: &self.twins,
            goings: &self.goings,
        }
    }

    /// Which conversations a move holds here. True when that changed.
    pub(crate) fn goes(&mut self, now: tree::Goings) -> bool {
        let other = self.goings != now;
        if other {
            self.goings = now;
            self.refresh();
        }
        other
    }

    /// What a move does to this one. While it does anything, nobody answers in it here.
    pub fn going(&self, session: &str) -> Option<&tree::Going> {
        self.goings.get(session)
    }

    pub(crate) fn mark_of(&self, s: &SessionInfo) -> tree::Mark {
        let mark = tree::mark(s, self.cards.shown(), &self.finished);
        tree::mark_going(mark, self.going(&s.session_id))
    }

    /// Which projects another machine has too. True when that changed.
    pub(crate) fn twinned(&mut self, now: tree::Twinned) -> bool {
        let other = self.twins != now;
        if other {
            self.twins = now;
            self.refresh();
        }
        other
    }

    /// The conversation that the last write starts is not gone to when it is there: the person is at something else. The number of that write.
    pub(crate) fn starts_aside(&mut self) -> u64 {
        self.asides_to_come.insert(self.last_write);
        self.last_write
    }

    /// This write is known not to have been done, or nobody knows.
    pub(crate) fn did_not(&self, write: u64) -> bool {
        let of = |n: &&Notice| n.write == write;
        let mut all = self.notices.iter().filter(of);
        all.any(|n| matches!(n.end, End::Refused(_) | End::NotSent | End::Unknown))
    }

    /// The row of this project is in the list of another machine.
    pub(crate) fn is_away(&self, project: &str) -> bool {
        self.twins.of.get(project).is_some_and(|t| t.away)
    }

    /// What the agents of the project of the list saved, the newest first.
    pub fn saved_views(&self) -> &[SavedView] {
        let here = self.saved.of.is_some() && self.saved.of.as_deref() == self.focused();
        let all = self.saved.all.load.shown().filter(|_| here);
        all.map_or(&[], Vec::as_slice)
    }

    /// The steps of this one, once they are here.
    pub fn saved_steps(&self, id: i64) -> Option<&Load<Vec<SavedStep>>> {
        let one = self.saved.one.as_ref();
        one.filter(|o| o.0 == id).map(|o| &o.1.load)
    }

    /// A program made a view: it is said once.
    fn tell_served(&mut self, now: f64, view: u16, title: String) {
        self.notices
            .retain(|n| !matches!(n.end, End::Served { .. }));
        let end = End::Served { view, title };
        self.tell(0, Some(now + UNDO_AFTER), writes::SERVED, end);
    }

    /// Asks for them when the list is of another project, or its conversations have another number of them. Nothing else tells.
    pub(crate) fn look_for_views(&mut self, now: f64) -> Effects<Effect> {
        let Some(project) = self.focused().map(String::from) else {
            return Effects::none();
        };
        let has = |s: &&SessionInfo| s.place.as_ref().is_some_and(|p| p.views > 0);
        let all = self.listed().iter().filter(has);
        let all = all.filter(|s| tree::project_of(s, self.grouped()) == project);
        let n = all.filter_map(|s| Some(s.place.as_ref()?.views)).sum();
        let same = self.saved.of.as_ref() == Some(&project);
        if self.cut_off() || same && self.saved.count == Some(n) {
            return Effects::none();
        }
        if !same {
            // One that is open already waits for its steps.
            let one = self.saved.one.take();
            self.saved = Saved {
                one,
                ..Saved::default()
            };
        }
        (self.saved.of, self.saved.count) = (Some(project.clone()), Some(n));
        self.ask(now, Read::SavedViews(project))
    }

    /// After anything that may change the lists. The rows keep their `Arc` when they are the same.
    fn refresh(&mut self) {
        self.turns += 1;
        self.ahead = None;
        if !self.pending.is_empty() {
            let mut projects = self
                .projects
                .load
                .shown()
                .cloned()
                .unwrap_or_else(|| NOTHING.clone());
            let mut sessions = self.sessions.load.shown().cloned().unwrap_or_default();
            for p in &self.pending {
                writes::apply(&p.command, p.what, &mut projects, &mut sessions);
            }
            self.ahead = Some((projects, sessions));
        }
        self.refresh_board();
        if self.parked {
            return;
        }
        self.start_narrow();
        let talks = self.listed().iter();
        let talks = talks.filter_map(|s| {
            let going = self.goings.get(&s.session_id);
            glance::Talk::listed(s, self.grouped(), going)
        });
        let issues = self.board_cards().into_iter().flat_map(|c| c.values());
        let issues = issues.filter_map(glance::Issue::listed);
        self.glances = glance::by_project(&talks.collect::<Vec<_>>(), &issues.collect::<Vec<_>>());
        let (rows, talks) = (tree::build(&self.look()), tree::talks(&self.look()));
        if *self.rows != rows || self.talks != talks {
            (self.rows, self.talks) = (Arc::new(rows), talks);
            self.rows_rev += 1;
        }
    }

    /// What goes on in this project now.
    pub(crate) fn glance(&self, project: &str) -> &Glance {
        static QUIET: LazyLock<Glance> = LazyLock::new(Glance::default);
        self.glances.get(&Some(project.into())).unwrap_or(&QUIET)
    }

    /// The overview of a project is in its list, or is not. True when that changed.
    pub(crate) fn has_overview(&mut self, is: bool) -> bool {
        let other = self.overview != is;
        if other {
            self.overview = is;
            self.refresh();
        }
        other
    }

    /// What goes on in each project, without the conversations that are of none.
    pub(crate) fn in_projects(&self) -> impl Iterator<Item = &Glance> {
        let all = self.glances.iter();
        all.filter(|(of, _)| of.is_some()).map(|(_, g)| g)
    }

    /// The cards as the person sees them: with what is on its way to the Host.
    pub fn board_cards(&self) -> Option<&Cards> {
        self.cards_ahead.as_ref().or(self.cards.shown())
    }

    pub fn card_of(&self, id: i64) -> Option<&cards::Card> {
        self.board_cards()?.get(&id)
    }

    fn refresh_board(&mut self) {
        self.cards_ahead = None;
        let about = |p: &&Pending| writes::card_of(&p.command).is_some();
        if let Some(cards) = self.cards.shown()
            && self.pending.iter().any(|p| about(&p))
        {
            let mut ahead = cards.clone();
            for p in self.pending.iter().filter(about) {
                writes::apply_card(&p.command, Arc::make_mut(&mut ahead));
            }
            self.cards_ahead = Some(ahead);
        }
        let of = |project: Option<&str>| {
            let of = project.zip(self.board_cards());
            of.map_or_else(Lanes::default, |(project, cards)| {
                board::lanes(project, cards)
            })
        };
        let lanes = of(self.board.as_deref());
        let beside = self.asides.iter().filter(|(_, a)| a.board.is_some());
        let beside = beside.map(|(key, a)| (key.clone(), of(a.board.as_deref())));
        for (key, lanes) in beside.collect::<Vec<_>>() {
            if let Some(a) = self.asides.get_mut(&key).filter(|a| *a.lanes != lanes) {
                a.lanes = Arc::new(lanes);
            }
        }
        if *self.lanes != lanes {
            self.lanes = Arc::new(lanes);
        }
        // A card may say something else in the same place, and a session at work moves its plan.
        self.lanes_rev += 1;
    }

    /// When the screen has to look at the clock again. `None` when nothing is awaited, so a still window asks for no frame.
    pub fn due(&self) -> Option<f64> {
        if self.aside {
            return self.due_aside();
        }
        let open = self.conversation().and_then(|(_, f)| f.due());
        let opening = self.opening.map(|since| since + OPEN_AGAIN_AFTER);
        let search = self.search.as_ref().and_then(|s| s.at.or(s.hits.due()));
        let one = [
            self.group_due(),
            self.hub_due(),
            self.create_due(),
            self.sessions.due(),
            self.projects.due(),
            open,
            opening,
            search,
            self.told.due(),
            self.progress_due(),
            self.peers_due(),
            self.github.due(),
            self.dry_run.due(),
            self.cards.due().filter(|_| self.board.is_some()),
            self.settings.due(),
            self.sheets.due(),
            self.sheets.map_at.filter(|_| !self.cut_off()),
            self.frames.as_ref().and_then(|f| f.1.due()),
            self.card.as_ref().and_then(|c| c.full.due()),
            self.card.as_ref().and_then(|c| c.log.due()),
            self.card.as_ref().and_then(|c| c.talk.due()),
            self.boxes.names.as_ref().and_then(Names::due),
            self.boxes.map.as_ref().and_then(|m| m.1.due()),
            self.tasks_at.filter(|_| self.may_ask_tasks()),
            self.queue_at.filter(|_| self.may_ask_queue()),
            self.found.as_ref().and_then(|f| f.at.or(f.hits.due())),
            self.output.as_ref().and_then(|(_, o)| o.due()),
            self.output_at.filter(|_| !self.cut_off()),
            self.panes.due().filter(|_| !self.cut_off()),
            self.verb_at,
            self.conversation()
                .and_then(|(_, f)| f.load.shown()?.rests_until()),
            self.turn_at,
            self.clock_at,
            self.beside_due(),
            self.columns_due(),
            self.set.due(),
        ];
        let branches = self.branches.values().map(Fetch::due);
        one.into_iter()
            .chain(branches)
            .flatten()
            .chain(self.writes_due())
            .min_by(f64::total_cmp)
    }

    fn writes_due(&self) -> impl Iterator<Item = f64> {
        let writes = self.pending.iter().map(|p| due_at(p.patience, p.since));
        let notices = self.notices.iter().map(|n| n.until.filter(|_| !self.held));
        writes.chain(notices).flatten()
    }

    fn due_aside(&self) -> Option<f64> {
        let search = self.search.as_ref().and_then(|s| s.at.or(s.hits.due()));
        let lists = [
            self.sessions.due(),
            self.projects.due(),
            self.peers_due(),
            self.clock_at,
            search,
        ];
        let all = lists.into_iter().flatten().chain(self.writes_due());
        all.min_by(f64::total_cmp)
    }

    /// What the page of a tab waits for. True when it says something else.
    pub(crate) fn tick_page(&mut self, now: f64) -> bool {
        let mut changed = self.settings.tick(now) | self.sheets.tick(now);
        changed |= self.frames.as_mut().is_some_and(|f| f.1.tick(now));
        if let Some(c) = &mut self.card {
            changed |= c.full.tick(now) | c.log.tick(now) | c.talk.tick(now) | c.pr.tick(now);
        }
        changed
    }

    /// The same as [`Event::Tick`] while another machine is in use: only what the lists show.
    fn tick_aside(&mut self, now: f64) -> Effects<Effect> {
        let mut changed = self.sessions.tick(now) | self.projects.tick(now);
        changed |= self.tick_writes(now);
        let mut effects = Effects::none();
        if let Some(s) = &mut self.search {
            changed |= s.hits.tick(now);
            if s.at.is_some_and(|at| now >= at) {
                let words = s.words.clone();
                effects.extend(self.ask(now, Read::Search(words)));
            }
        }
        changed |= self.clock(now);
        effects.extend(self.ask_peers(now));
        if changed {
            effects.push(Effect::Redraw);
        }
        effects
    }

    /// The waits of the writes grow, and the notices that were seen leave.
    fn tick_writes(&mut self, now: f64) -> bool {
        let mut changed = false;
        for p in &mut self.pending {
            changed |= grow(&mut p.patience, now - p.since);
        }
        if !self.held {
            let before = self.notices.len();
            self.notices.retain(|n| n.until.is_none_or(|at| now < at));
            changed |= self.notices.len() != before;
        }
        changed
    }

    /// It is in use again: what it did not ask for is asked for now, and what was read stays as it is.
    fn take_up(&mut self, now: f64) -> Effects<Effect> {
        self.aside = false;
        let mut effects = Effects::one(Effect::Redraw);
        if !self.cut_off() {
            effects.extend(self.ask_lost(now));
        }
        let on_screen: Vec<String> = self
            .open
            .clone()
            .into_iter()
            .chain(self.talks_beside())
            .collect();
        for key in &on_screen {
            self.finished.remove(key);
        }
        for read in std::mem::take(&mut self.missed) {
            match &read {
                // Opening it reads it again.
                Read::Conversation(key) if !on_screen.contains(key) => {
                    self.conversations.remove(key);
                }
                _ => effects.extend(self.ask(now, read)),
            }
        }
        self.look_at_tasks(now);
        self.look_at_queue(now);
        effects
    }

    pub(crate) fn ask(&mut self, now: f64, read: Read) -> Effects<Effect> {
        if self.aside && !read.is_of_lists() {
            self.missed.extend(read.for_later());
            return Effects::none();
        }
        let attempt = self.seq.next();
        if read.is_of_tab() {
            self.askers.insert(attempt, self.columns.now);
        }
        match &read {
            // The list is the window's own structure: its loader is there from the first frame.
            Read::Sessions => self.sessions.begin(attempt, now, Patience::Waiting),
            Read::Group(key) => self.begin_group(key, attempt, now),
            Read::Bots => self.chat.bots.begin(attempt, now, Patience::Quiet),
            Read::Plan(idea, _) => self.begin_plan(idea, attempt, now),
            Read::Setup(_) => self.begin_setup(attempt, now),
            Read::Projects => self.projects.begin(attempt, now, Patience::Waiting),
            Read::Digest(key) => self.digests.entry(key.clone()).or_default().begin(attempt),
            Read::Search(words) => match &mut self.search {
                Some(s) if s.words == *words => {
                    s.at = None;
                    s.hits.begin(attempt, now, Patience::Waiting);
                }
                _ => return Effects::none(),
            },
            Read::Symbols(of, words) => match self.code_of(of, words) {
                Some(code) => code.begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::Conversation(key) => self.conversations.entry(key.clone()).or_default().begin(
                attempt,
                now,
                Patience::Quiet,
            ),
            Read::Older(key, _) => self.older.entry(key.clone()).or_default().begin(attempt),
            Read::Details(..) => return Effects::one(Effect::Ask { read, attempt }),
            Read::Picture(p) => self.pictures.entry(p.clone()).or_default().begin(attempt),
            Read::Logo(sha) => self.logos.entry(sha.clone()).or_default().begin(attempt),
            Read::File(_) => {}
            Read::Found(key, words) => match &mut self.found {
                Some(f) if f.words == *words && self.open.as_ref() == Some(key) => {
                    f.at = None;
                    f.hits.begin(attempt, now, Patience::Quiet);
                }
                _ => return Effects::none(),
            },
            Read::Output(key, task) => match &mut self.output {
                Some((id, load)) if id == task && self.open.as_ref() == Some(key) => {
                    self.output_at = None;
                    load.begin(attempt, now, Patience::Quiet);
                }
                _ => return Effects::none(),
            },
            Read::Panel(of) => {
                let new = self.panes.begin(of, attempt, now);
                let ask = Effect::Ask { read, attempt };
                return if new {
                    Effects::two(ask, Effect::Redraw)
                } else {
                    Effects::one(ask)
                };
            }
            Read::Tasks(_) => {
                self.tasks_at = None;
                let again = self.tasks.shown().is_some();
                self.tasks.begin(attempt);
                if again {
                    return Effects::one(Effect::Ask { read, attempt });
                }
            }
            // Nobody waits for it: it is read again and again, and only what it brings changes the screen.
            Read::Queue(_) => {
                self.queue_at = None;
                self.queue.begin(attempt);
                for (_, asked) in &mut self.landing {
                    asked.get_or_insert(attempt);
                }
                return Effects::one(Effect::Ask { read, attempt });
            }
            Read::Branches(project) => self.branches.entry(project.clone()).or_default().begin(
                attempt,
                now,
                Patience::Quiet,
            ),
            Read::Places(project) => {
                let of = self.places.entry(project.clone()).or_default();
                of.begin(attempt, now, Patience::Quiet);
            }
            Read::Names(key, query) => {
                let of = Names::begin(&mut self.boxes.names, key, query);
                of.begin(attempt, now, Patience::Quiet);
            }
            Read::Map(key) => {
                let mut of = Fetch::default();
                of.begin(attempt, now, Patience::Quiet);
                self.boxes.map = Some((key.clone(), of));
            }
            Read::Notices => self.told.begin(attempt, now, Patience::Quiet),
            // Only what it brings changes the screen.
            Read::Progress => {
                self.progress_news = false;
                self.progress.begin(attempt, now, Patience::Quiet);
                return Effects::one(Effect::Ask { read, attempt });
            }
            Read::Peers => {
                self.peers.begin(attempt, now, Patience::Quiet);
                return Effects::one(Effect::Ask { read, attempt });
            }
            Read::Cards => self.cards.begin(attempt, now, Patience::Quiet),
            Read::Card(id) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => c.full.begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::CardLog(id) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => c.log.begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::CardTalk(id) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => c.talk.begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::CardReviews(id) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => c.pr.reviews.begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::CardChanges(id) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => c.pr.changes.begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::CardDiff(id, path) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => c.pr.diff_of(path).begin(attempt, now, Patience::Quiet),
                None => return Effects::none(),
            },
            Read::TestLog(id, round, test) => match self.card.as_mut().filter(|c| c.id == *id) {
                Some(c) => {
                    c.pr.log_of(*round, test)
                        .begin(attempt, now, Patience::Quiet)
                }
                None => return Effects::none(),
            },
            Read::Board(_) => self.settings.begin(attempt, now, Patience::Quiet),
            Read::Frames(project) => {
                let mut of = self.frames.take().filter(|f| f.0 == *project);
                let (_, frames) = of.get_or_insert_with(|| (project.clone(), Fetch::default()));
                frames.begin(attempt, now, Patience::Quiet);
                self.frames = of;
            }
            Read::Watchers(_)
            | Read::Council(_)
            | Read::Files(..)
            | Read::Trees(_)
            | Read::Source(..)
            | Read::CodeMap(..)
            | Read::Symbol(..)
            | Read::Rules(_)
            | Read::Diary(_)
            | Read::Machines
            | Read::Engines => self.sheets.begin(&read, attempt, now),
            Read::SavedViews(_) => self.saved.all.begin(attempt, now, Patience::Quiet),
            Read::SavedView(_, id) => {
                let (_, steps) = self.saved.one.insert((*id, Fetch::default()));
                steps.begin(attempt, now, Patience::Quiet);
            }
            Read::Github(_) => self.github.begin(attempt, now, Patience::Quiet),
            Read::DryRun(_) => self.dry_run.begin(attempt, now, Patience::Waiting),
            Read::Beside(ask) => {
                if !self.beside.begin(now, ask, attempt) {
                    return Effects::one(Effect::Ask { read, attempt });
                }
            }
            Read::Settings(ask) => self.set.begin(ask, attempt, now),
        }
        Effects::two(Effect::Ask { read, attempt }, Effect::Redraw)
    }

    /// The two lists the sidebar is made of.
    fn ask_lists(&mut self, now: f64) -> Effects<Effect> {
        self.unsure = false;
        // The answer may have been lost with the rest.
        self.saved.count = None;
        let mut effects = self.ask(now, Read::Sessions);
        effects.extend(self.ask(now, Read::Projects));
        effects
    }

    /// Another connection, or the same one from the start. Nothing read from the old one stays: it may be another Host, and the ids of its
    /// requests start again from 1. The attempts go on counting, so no answer to an old one can fit.
    fn connect(&mut self, now: f64, to: usize) -> Effects<Effect> {
        // Before anything else changes: these are for the boxes of the connection that is left.
        let lost = std::mem::take(&mut self.pending);
        for p in &lost {
            self.give_back(&p.command);
        }
        self.connection = to;
        self.link = None;
        self.opening = None;
        self.open = None;
        self.columns.start_again();
        self.asides.clear();
        self.askers.clear();
        self.started = None;
        self.chat = group::Chat::default();
        self.create = create::Create::default();
        self.back.clear();
        self.forward.clear();
        // What is folded stays: the first connection of a run comes after what the last one kept was read.
        self.finished.clear();
        self.digests.clear();
        self.panes = Panes::default();
        self.search = None;
        self.branches.clear();
        self.places.clear();
        (self.boxes.names, self.boxes.map) = (None, None);
        self.told = Fetch::default();
        self.unsure = false;
        // What was done there cannot be undone from here, and what was not answered never will be.
        let theirs = |n: &Notice| matches!(n.end, End::Done { .. } | End::Served { .. });
        self.notices.retain(|n| !theirs(n));
        for p in lost {
            self.tell(p.id, None, p.what, End::Unknown);
        }
        self.projects = Fetch::default();
        self.sessions = Fetch::default();
        self.conversations.clear();
        self.older.clear();
        self.marks.clear();
        self.leave_talk();
        self.cards = Fetch::default();
        self.board = None;
        self.settings = Fetch::default();
        self.sheets = Sheets::default();
        self.frames = None;
        (self.live_views, self.saved) = (Vec::new(), Saved::default());
        self.card = None;
        self.forget_github();
        self.beside = Beside::default();
        self.ports.clear();
        self.set = settings::Known::default();
        self.cards_rev += 1;
        self.asked.clear();
        let mut effects = Effects::one(Effect::Connect(to));
        effects.extend(self.ask_lists(now));
        effects
    }

    /// What is only of the conversation that was open.
    fn leave_talk(&mut self) {
        self.pictures.clear();
        self.tasks = Load::default();
        self.tasks_at = None;
        self.queue = Load::default();
        self.queue_at = None;
        self.landing.clear();
        (self.found, self.seek, self.back_to_item) = (None, None, None);
        (self.output, self.output_at) = (None, None);
        self.about = None;
        (self.hub_line, self.hub_marked) = (None, 0);
        (self.seen, self.near_top, self.at_end) = (0..0, false, true);
    }

    /// The notices that go to the title bar, the oldest first: progress with nothing to press (ADR 0059), while the setting is on.
    pub fn in_progress(&self) -> Vec<&HostNotice> {
        if !self.own().is_some_and(|p| p.progress_in_header) {
            return Vec::new();
        }
        let all = self.progress.shown().into_iter().flatten().rev();
        let runs = |n: &&HostNotice| {
            n.open && n.notice.progress != Progress::None && n.notice.buttons.is_empty()
        };
        all.filter(runs).collect()
    }

    /// The ones for the corner: all but those that go to the title bar.
    pub fn in_the_corner(&self) -> impl Iterator<Item = &HostNotice> {
        let bar = self.own().is_some_and(|p| p.progress_in_header);
        let runs =
            |n: &HostNotice| n.notice.progress != Progress::None && n.notice.buttons.is_empty();
        let all = self.of_host.iter().filter(move |n| !(bar && runs(n)));
        all.rev().take(NOTICES)
    }

    fn progress_due(&self) -> Option<f64> {
        let asks = !self.cut_off()
            && self.progress.load.waiting_for().is_none()
            && self.own().is_some_and(|p| p.progress_in_header)
            && (self.progress_news || !self.in_progress().is_empty());
        asks.then(|| self.progress_at.unwrap_or(0.0))
    }

    fn ask_progress(&mut self, now: f64) -> Effects<Effect> {
        match self.progress_due() {
            Some(at) if now >= at => self.ask(now, Read::Progress),
            _ => Effects::none(),
        }
    }

    fn peers_due(&self) -> Option<f64> {
        let asks = self.goes_through
            && self.connection == 0
            && !self.cut_off()
            && self.peers.load.waiting_for().is_none();
        asks.then(|| self.peers_at.unwrap_or(0.0))
    }

    fn ask_peers(&mut self, now: f64) -> Effects<Effect> {
        match self.peers_due() {
            Some(at) if now >= at => self.ask(now, Read::Peers),
            _ => Effects::none(),
        }
    }

    fn may_ask_tasks(&self) -> bool {
        !self.cut_off() && self.tasks.waiting_for().is_none()
    }

    /// A run started, or the conversation was read again: the runs are asked for when there is one whose end it does not tell.
    fn look_at_tasks(&mut self, now: f64) {
        let open = self.conversation().and_then(|(_, f)| f.load.shown());
        // The chip under the box of the conversation on screen tells of runs too.
        let asks = |c: &Conversation| !c.runs().is_empty() || self.panes.need.session.is_some();
        self.tasks_at = open.is_some_and(asks).then_some(now);
    }

    fn may_ask_queue(&self) -> bool {
        !self.cut_off() && self.queue.waiting_for().is_none()
    }

    /// Something happened to the open session: its queue may be another. A Host that refused it is not asked again: this device only reads.
    fn look_at_queue(&mut self, now: f64) {
        let refused = self.queue.error().is_some() && !self.queue.is_offline();
        if self.open.is_some() && !refused {
            self.queue_at = Some(now);
        }
    }

    /// The queue came: whether it is another one.
    fn queue_came(
        &mut self,
        now: f64,
        attempt: Attempt,
        queue: Result<Vec<QueuedMessage>, LoadError>,
    ) -> bool {
        let before = self.queue.shown().cloned().unwrap_or_default();
        if !self.queue.finish(attempt, queue) {
            return false;
        }
        let waited = self.landing.len();
        self.landing.retain(|(_, asked)| *asked != Some(attempt));
        let landed = self.landing.len() != waited;
        let some = self.queue.shown().is_some_and(|q| !q.is_empty());
        // What asked for it while it was on its way still counts.
        if self.queue.error().is_none() && some {
            self.queue_at.get_or_insert(now + QUEUE_AFTER);
        } else if self.queue.error().is_none() && !self.watches().is_empty() {
            self.queue_at.get_or_insert(now + WATCH_AFTER);
        }
        landed || self.queue.shown().map_or(&[][..], Vec::as_slice) != before
    }

    /// The person asked for something to be done to this message of the queue, and it was not answered yet.
    pub fn acting_on(&self, message: u64) -> bool {
        let mut all = self.pending.iter();
        all.any(|p| matches!(p.command, Command::ActOnQueued { message: m, .. } if m == message))
    }

    /// The suggestion at this place, or the answer to the plan there, is on its way to the agent.
    pub fn sending(&self, key: &str, at: usize) -> bool {
        let mut all = self.pending.iter();
        all.any(|p| {
            matches!(p.command, Command::SendSuggestion { ref session_id, index, .. } | Command::AnswerPlan { ref session_id, index, .. } if index == at && session_id == key)
        })
    }

    /// The runs came. They are asked for again only while one of this conversation goes on.
    fn tasks_came(&mut self, now: f64) {
        let open = self.conversation().and_then(|(_, f)| f.load.shown());
        let (Some(c), Load::Ready(tasks)) = (open, &self.tasks) else {
            self.tasks_at = None;
            return;
        };
        let live = |run: &moe_core::tasks::card::Run| {
            let mut mine = tasks.mine.iter();
            mine.any(|t| t.id == run.id && !t.state.ended())
        };
        // The pane of the tasks and the chip under the box have runs the words do not tell of.
        let need = &self.panes.need;
        let mine = || tasks.mine.iter().any(|t| !t.state.ended());
        let after = if c.runs().iter().any(live) || need.runs {
            Some(TASKS_AFTER)
        } else if need.session.is_some() {
            Some(if mine() { TASKS_AFTER } else { CHIP_AFTER })
        } else {
            None
        };
        self.tasks_at = after.map(|after| now + after);
    }

    /// Whether the rows on screen need something nobody asked for yet.
    pub fn wants(&self) -> bool {
        let missing = |key: &str, c: &Conversation| {
            let mut all = c.pictures(key, &self.seen);
            all.any(|(p, _)| self.pictures.get(&p).is_none_or(Load::is_idle))
        };
        let open = self.conversation();
        let shown = open.and_then(|(key, f)| Some((key, f.load.shown()?)));
        shown.is_some_and(|(key, c)| self.wants_older(key, c) || missing(key, c))
    }

    /// This run of the open conversation has not ended, as far as the Host said.
    pub fn goes_on(&self, run: &str) -> bool {
        let mut mine = self.tasks.shown().into_iter().flat_map(|t| &t.mine);
        mine.any(|t| t.id == run && !t.state.ended())
    }

    /// The pull requests the open session waits for.
    pub fn watches(&self) -> &[Watch] {
        self.here().map_or(&[], Of::watches)
    }

    /// This command is on its way.
    pub fn is_sending(&self, command: &Command) -> bool {
        self.pending.iter().any(|p| p.command == *command)
    }

    /// Goes to the item the person asked for once its row is here.
    fn reach(&mut self) -> Option<usize> {
        let at = self.seek?;
        let c = self.conversation()?.1.load.shown()?;
        // An item with no row of its own is told by the row before it.
        let row = c.rows().iter().rfind(|(from, _)| *from <= at).map(|r| r.0);
        if row.is_some() || !c.has_older() {
            self.seek = None;
        }
        row
    }

    /// The items with the words came: the first one is shown, or the one the person was at when they came again.
    fn seek_found(&mut self) {
        let Some(f) = &mut self.found else { return };
        f.place = f.place.min(f.all().len().saturating_sub(1));
        self.seek = f.all().get(f.place).copied();
    }

    /// The first row is about to show and there is a page above it. One that did not come waits for the person to ask again.
    fn wants_older(&self, key: &str, c: &Conversation) -> bool {
        let idle = !matches!(
            self.older.get(key),
            Some(Load::Loading { .. } | Load::Refreshing { .. } | Load::Failed { .. })
        );
        let asked = self.seek.is_some() || self.back_to_item.is_some();
        (self.near_top || asked) && c.has_older() && idle
    }

    /// What the rows on screen need and nobody asked for yet.
    pub(crate) fn ask_for_seen(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        if self.cut_off() {
            return effects;
        }
        let Some(key) = self.open.clone() else {
            return effects;
        };
        if self.tasks_at.is_some_and(|at| now >= at) && self.may_ask_tasks() {
            effects.extend(self.ask(now, Read::Tasks(key.clone())));
        }
        if self.queue_at.is_some_and(|at| now >= at) && self.may_ask_queue() {
            effects.extend(self.ask(now, Read::Queue(key.clone())));
        }
        if let Some(f) = self
            .found
            .as_ref()
            .filter(|f| f.at.is_some_and(|at| now >= at))
        {
            let words = f.words.clone();
            effects.extend(self.ask(now, Read::Found(key.clone(), words)));
        }
        if let Some((run, _)) = self
            .output
            .as_ref()
            .filter(|_| self.output_at.is_some_and(|at| now >= at))
        {
            let run = run.clone();
            effects.extend(self.ask(now, Read::Output(key.clone(), run)));
        }
        if let Some(row) = self.reach() {
            effects.push(Effect::Reach(row));
            effects.push(Effect::Redraw);
        }
        let Some(c) = self.conversations.get(&key).and_then(|f| f.load.shown()) else {
            return effects;
        };
        let idle = |p: &Picture| self.pictures.get(p).is_none_or(Load::is_idle);
        let mut wanted: Vec<(Picture, Option<Img>)> = Vec::new();
        for (picture, img) in c.pictures(&key, &self.seen) {
            if idle(&picture) && !wanted.iter().any(|(p, _)| *p == picture) {
                wanted.push((picture, img));
            }
        }
        // The ones of the messages that wait are in no row yet.
        let waits = self.queue.shown().into_iter().flatten();
        for img in waits.flat_map(|m| &m.pictures) {
            let picture = Picture::of(img);
            if idle(&picture) && !wanted.iter().any(|(p, _)| *p == picture) {
                wanted.push((picture, None));
            }
        }
        let before = self.wants_older(&key, c).then_some(c.base);
        for (picture, img) in wanted {
            match img {
                // It came with its item.
                Some(img) => {
                    self.pictures
                        .insert(picture.clone(), Load::Ready(img.clone()));
                    effects.push(Effect::Decode(picture, img));
                }
                None => effects.extend(self.ask(now, Read::Picture(picture))),
            }
        }
        if let Some(before) = before {
            effects.extend(self.ask(now, Read::Older(key, before)));
        }
        effects
    }

    /// The thought at the end of this conversation is about to be finished. Who is reading further back goes on reading it: it only closes
    /// by itself under someone who follows the end.
    fn settle(&mut self, key: &str) {
        let open = self.open.as_deref() == Some(key);
        let shown = self.conversations.get(key).and_then(|f| f.load.shown());
        let Some((c, Some(Item::Thought { .. }))) = shown.map(|c| (c, c.items.last())) else {
            return;
        };
        let mark = Mark::Item(c.end() - 1);
        // In the other views it stays open whether it is being written or not, so the mark says the same before and after.
        if !open || !self.running() || self.view.thought_is_open(false, false) {
            return;
        }
        let marks = self.marks.entry(key.to_string()).or_default();
        // Being written, the mark says that the person closed it; finished, that it is open.
        let was_open = !marks.remove(&mark);
        if was_open && !self.at_end {
            marks.insert(mark);
        }
    }

    /// The connection is back: what the open conversation lost with it is asked for again, or by the next tick when what needs it is still on
    /// screen.
    fn relink_talk(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        if let Some((key, fetch)) = self.conversation()
            && fetch.load.is_offline()
        {
            let read = Read::Conversation(key.to_string());
            effects.extend(self.ask(now, read));
        }
        self.pictures.retain(|_, p| !p.is_offline());
        if self.tasks.is_offline() {
            self.tasks = Load::default();
            self.look_at_tasks(now);
        }
        if self.queue.is_offline() {
            self.look_at_queue(now);
        }
        if let Some(f) = self.found.as_mut().filter(|f| f.hits.load.is_offline()) {
            f.at = Some(now);
        }
        if self
            .output
            .as_ref()
            .is_some_and(|(_, o)| o.load.is_offline())
        {
            self.output_at = Some(now);
        }
        effects
    }

    fn forget_github(&mut self) {
        (self.github, self.dry_run, self.dry_of) = (Fetch::default(), Fetch::default(), None);
    }

    fn linked(&mut self, now: f64, link: Link) -> Effects<Effect> {
        let up = matches!(link, Link::Connected { .. });
        let mut effects = Effects::none();
        if self.link.as_ref() != Some(&link) {
            tracing::info!(?link, "the connection changed");
            self.fell_at = (!up).then(|| self.fell_at.unwrap_or_else(tree::unix_now));
            self.link = Some(link);
            effects.push(Effect::Redraw);
        }
        if !up {
            self.panes.cut();
            return effects;
        }
        self.opening = None;
        self.beside.linked(now);
        // Only reads are asked again by themselves (ADR 0138 item 6).
        if self.unsure {
            effects.extend(self.ask_lists(now));
        }
        if self.sessions.load.is_offline() {
            effects.extend(self.ask(now, Read::Sessions));
        } else if self.cards.load.is_offline() {
            effects.extend(self.ask(now, Read::Cards));
        }
        if self.projects.load.is_offline() {
            effects.extend(self.ask(now, Read::Projects));
        }
        let lost = self.logos.iter().filter(|(_, l)| l.is_offline());
        for sha in lost.map(|(s, _)| s.clone()).collect::<Vec<_>>() {
            effects.extend(self.ask(now, Read::Logo(sha)));
        }
        if let Some(s) = self.search.as_ref().filter(|s| s.hits.load.is_offline()) {
            let read = Read::Search(s.words.clone());
            effects.extend(self.ask(now, read));
        }
        // One that is not in use has these asked for when it is ([`Model::take_up`]).
        if !self.aside {
            effects.extend(self.ask_lost(now));
        }
        effects
    }

    /// What the screen needs and the connection took with it.
    fn ask_lost(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        if self.told.load.is_offline() {
            effects.extend(self.ask(now, Read::Notices));
        }
        effects.extend(self.relink_page(now));
        let lost = self.branches.iter().filter(|(_, f)| f.load.is_offline());
        for project in lost.map(|(p, _)| p.clone()).collect::<Vec<_>>() {
            effects.extend(self.ask(now, Read::Branches(project)));
        }
        let lost = self.places.iter().filter(|(_, f)| f.load.is_offline());
        for project in lost.map(|(p, _)| p.clone()).collect::<Vec<_>>() {
            effects.extend(self.ask(now, Read::Places(project)));
        }
        effects.extend(self.relink_talk(now));
        for key in self.beside_open() {
            effects.extend(
                self.as_open(&key, |m| {
                    let mut effects = m.relink_page(now);
                    effects.extend(m.relink_talk(now));
                    effects
                })
                .into_iter()
                .flatten(),
            );
        }
        for ask in self.set.lost() {
            effects.extend(self.ask(now, Read::Settings(ask)));
        }
        // These are asked for by the next tick, when what needs them is still on screen.
        self.older.retain(|_, o| !o.is_offline());
        effects.extend(self.relink_group_and_create(now));
        effects
    }

    /// The same of the page of a tab.
    fn relink_page(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        if let Some(project) = self
            .board
            .clone()
            .filter(|_| self.settings.load.is_offline())
        {
            effects.extend(self.ask(now, Read::Board(project)));
        }
        for read in self.sheets.lost() {
            effects.extend(self.ask(now, read));
        }
        let lost = self.frames.as_ref().filter(|f| f.1.load.is_offline());
        if let Some(project) = lost.map(|f| f.0.clone()) {
            effects.extend(self.ask(now, Read::Frames(project)));
        }
        if let Some(c) = &self.card {
            let (id, full, log) = (c.id, c.full.load.is_offline(), c.log.load.is_offline());
            let lost = c.pr.reviews.load.is_offline() || c.pr.changes.load.is_offline();
            if c.talk.load.is_offline() {
                effects.extend(self.ask(now, Read::CardTalk(id)));
            }
            if lost {
                effects.extend(self.ask_review(now, id));
            }
            if full {
                effects.extend(self.ask(now, Read::Card(id)));
            }
            if log {
                effects.extend(self.ask(now, Read::CardLog(id)));
            }
        }
        effects
    }

    fn answered(
        &mut self,
        now: f64,
        id: RequestId,
        seq: u64,
        answer: Result<Reply, ProtoError>,
    ) -> Effects<Effect> {
        let (read, attempt) = match self.asked.remove(&id) {
            Some(Asked::Read(read, attempt)) => (read, attempt),
            Some(Asked::Write(write)) => {
                let mut effects = self.written(now, write, seq, answer);
                effects.extend(self.release());
                return effects;
            }
            Some(Asked::Upload(write)) => return self.uploaded(now, write, seq, answer),
            None => return Effects::none(),
        };
        let answer = answer.map_err(|e| refused(seq, e));
        match self.asker(&read, attempt) {
            Some(key) => self
                .as_open(&key, |m| m.taken(now, id, &read, attempt, answer))
                .unwrap_or_else(Effects::none),
            None => self.taken(now, id, &read, attempt, answer),
        }
    }

    /// The answer to a question, as the one of the open conversation when it is about a conversation.
    fn taken(
        &mut self,
        now: f64,
        id: RequestId,
        read: &Read,
        attempt: Attempt,
        answer: Result<Reply, LoadError>,
    ) -> Effects<Effect> {
        let taken = match read {
            Read::Beside(ask) => return self.beside_came(now, ask, attempt, answer),
            Read::Group(key) => {
                self.group_came(now, key, attempt, answer.and_then(decode::<Group>))
            }
            Read::Bots => {
                let bots = answer.and_then(decode::<Preferences>).map(|p| p.bots);
                self.chat.bots.load.finish(attempt, bots)
            }
            Read::Plan(..) => {
                let plan = answer.and_then(decode::<ProjectPlan>);
                self.create.plan.load.finish(attempt, plan)
            }
            Read::Setup(_) => {
                let setup = answer.and_then(decode::<ProjectSetup>);
                self.setup_came(now, attempt, setup)
            }
            Read::Sessions => {
                let list = answer.and_then(decode::<SessionsReply>).map(|r| r.sessions);
                self.sessions.load.finish(attempt, list)
            }
            Read::Projects => {
                let list = answer.and_then(decode::<ProjectsReply>);
                self.projects.load.finish(attempt, list)
            }
            Read::Digest(key) => {
                let digest = answer.and_then(decode::<SessionDigest>);
                self.digests
                    .get_mut(key)
                    .is_some_and(|d| d.finish(attempt, digest))
            }
            Read::Search(words) => {
                let hits = answer.and_then(decode::<SearchHits>).map(|r| r.hits);
                let search = self.search.as_mut().filter(|s| s.words == *words);
                search.is_some_and(|s| s.hits.load.finish(attempt, hits))
            }
            Read::Symbols(of, words) => {
                let found = answer.and_then(decode::<moe_proto::Symbols>);
                let code = self.code_of(of, words);
                code.is_some_and(|c| c.load.finish(attempt, found))
            }
            Read::Conversation(key) => {
                let scripts = self.view == TranscriptView::Scripts;
                let apart = self.steps_apart();
                let page = answer.and_then(decode::<TranscriptPage>).map(|page| {
                    let mut c = Conversation::of_page(page);
                    c.show_scripts(scripts);
                    c.set_apart(apart);
                    c
                });
                let taken = self.conversations.get_mut(key).is_some_and(|f| {
                    let waits = f.load.waiting_for() == Some(attempt);
                    let page = page.map(|new| match f.load.shown_mut().filter(|_| waits) {
                        Some(old) => std::mem::take(old).renewed(new),
                        None => new,
                    });
                    f.load.finish(attempt, page)
                });
                if taken && self.open.as_ref() == Some(key) {
                    self.look_at_tasks(now);
                    self.look_at_queue(now);
                    // The places may be others now.
                    if let Some(f) = &mut self.found {
                        f.at = Some(now);
                    }
                }
                taken
            }
            Read::Older(key, _) => {
                let page = answer
                    .and_then(decode::<TranscriptPage>)
                    .map(Conversation::of_page);
                let older = self.older.entry(key.clone()).or_default();
                if older.waiting_for() == Some(attempt)
                    && let Ok(page) = &page
                {
                    let shown = self
                        .conversations
                        .get_mut(key)
                        .and_then(|f| f.load.shown_mut());
                    let fits = shown.is_some_and(|c| c.put_older(page.clone()));
                    tracing::debug!(%key, fits, items = page.items.len(), "an older page came");
                    // Nothing before it, whatever the numbers said: asking again would go on for ever.
                    if page.items.is_empty() {
                        self.seek = None;
                        let error = Err(LoadError::Unreadable("an empty page".into()));
                        older.finish(attempt, error);
                        return Effects::one(Effect::Redraw);
                    }
                }
                if matches!(page, Err(LoadError::Refused(_) | LoadError::Unreadable(_))) {
                    self.seek = None;
                }
                older.finish(attempt, page.map(|_| ()))
            }
            Read::Details(key, _) => {
                let page = answer.and_then(decode::<TranscriptPage>);
                if let Err(error) = &page {
                    tracing::info!(%key, ?error, "nothing more is known of an item");
                }
                let held = self.conversations.get_mut(key);
                let held = held.and_then(|f| f.load.shown_mut()).zip(page.ok());
                held.is_some_and(|(c, page)| c.learn(&page))
            }
            Read::Picture(picture) => {
                let img = answer.and_then(decode::<BlobData>).and_then(|b| {
                    let img = Img::from_b64(&b.mime, &b.data);
                    img.ok_or_else(|| LoadError::Unreadable("not a picture".into()))
                });
                if let Err(error) = &img {
                    tracing::info!(?picture, ?error, "a picture did not come");
                }
                let came = img.clone().ok();
                let load = self.pictures.get_mut(picture);
                let taken = load.is_some_and(|p| p.finish(attempt, img));
                if let (true, Some(img)) = (taken, came) {
                    return Effects::two(Effect::Decode(picture.clone(), img), Effect::Redraw);
                }
                taken
            }
            Read::Logo(sha) => {
                let img = answer.and_then(decode::<BlobData>).and_then(|b| {
                    let img = Img::from_b64(&b.mime, &b.data);
                    img.ok_or_else(|| LoadError::Unreadable("not a picture".into()))
                });
                if let Err(error) = &img {
                    tracing::info!(%sha, ?error, "a logo did not come: the initial stays");
                }
                let came = img.clone().ok();
                let load = self.logos.get_mut(sha);
                let taken = load.is_some_and(|l| l.finish(attempt, img));
                if let (true, Some(img)) = (taken, came) {
                    let picture = Picture::Content(sha.clone());
                    return Effects::two(Effect::Decode(picture, img), Effect::Redraw);
                }
                taken
            }
            Read::File(file) => {
                let bytes = answer.and_then(decode::<BlobData>).and_then(|b| {
                    let bytes = Img::from_b64(&b.mime, &b.data).map(|i| i.bytes.to_vec());
                    bytes.ok_or_else(|| LoadError::Unreadable("not a file".into()))
                });
                let kept = bytes.map_err(|e| match e {
                    LoadError::Refused(why) | LoadError::Unreadable(why) => why,
                    LoadError::Offline => String::new(),
                });
                return Effects::two(Effect::Keep(file.clone(), kept), Effect::Redraw);
            }
            Read::Found(_, words) => {
                let hits = answer.and_then(decode::<FoundItems>).map(|f| f.indexes);
                let found = self.found.as_mut().filter(|f| f.words == *words);
                let before = found.as_ref().map(|f| f.all().to_vec());
                let taken = found.is_some_and(|f| f.hits.load.finish(attempt, hits));
                // The same places again: whoever is reading elsewhere by now stays there.
                if taken && self.found.as_ref().map(|f| f.all().to_vec()) != before {
                    self.seek_found();
                }
                taken
            }
            Read::Output(_, run) => {
                let said = answer.and_then(decode::<TaskOutput>);
                let output = self.output.as_mut().filter(|(id, _)| id == run);
                let taken = output.is_some_and(|(_, o)| o.load.finish(attempt, said));
                if taken && self.goes_on(run) {
                    self.output_at = Some(now + TASKS_AFTER);
                }
                taken
            }
            Read::Peers => {
                let said = answer.and_then(decode::<Peers>);
                let mut named = false;
                if let Ok(said) = &said {
                    self.runs_on.clone_from(&said.here);
                    named = self.machine_names != said.names;
                    self.machine_names.clone_from(&said.names);
                }
                let peers = said.map(|p| p.peers);
                // A Moe from before the mesh does not know the question.
                self.goes_through &= !matches!(peers, Err(LoadError::Refused(_)));
                let was = self.peers.shown().cloned();
                let taken = self.peers.load.finish(attempt, peers);
                self.peers_at = Some(now + PEERS_AFTER);
                return if taken && (named || was.as_ref() != self.peers.shown()) {
                    Effects::two(Effect::Peers, Effect::Redraw)
                } else {
                    Effects::none()
                };
            }
            Read::Panel(ask) => {
                let changed = self.panes.finish(now, ask, attempt, answer);
                return if changed {
                    Effects::one(Effect::Redraw)
                } else {
                    Effects::none()
                };
            }
            Read::Tasks(_) => {
                let was = self.tasks.shown().cloned();
                let taken = self
                    .tasks
                    .finish(attempt, answer.and_then(decode::<TasksReply>));
                if taken {
                    // Refused, their cards say only what the conversation does.
                    self.tasks_came(now);
                }
                let same = was.is_some() && was.as_ref() == self.tasks.shown();
                if same && self.tasks.error().is_none() {
                    return Effects::none();
                }
                taken
            }
            Read::Queue(_) => {
                let mut about = answer.and_then(decode::<Composer>);
                let queue = about.as_mut().map_err(|e| e.clone()).map(|c| {
                    let all = std::mem::take(&mut c.queued);
                    all.into_iter().filter(|m| m.system.is_none()).collect()
                });
                let waits = self.queue.waiting_for() == Some(attempt);
                let about = about.ok().filter(|_| waits);
                let other = about.is_some() && self.about != about;
                if other {
                    self.about = about;
                }
                return if self.queue_came(now, attempt, queue) || other {
                    Effects::one(Effect::Redraw)
                } else {
                    Effects::none()
                };
            }
            Read::Branches(project) => {
                let branches = answer.and_then(decode::<BranchesReply>);
                let asked = self.branches.get_mut(project);
                asked.is_some_and(|f| f.load.finish(attempt, branches))
            }
            Read::Places(project) => {
                let places = answer.and_then(decode::<Places>);
                let asked = self.places.get_mut(project);
                asked.is_some_and(|f| f.load.finish(attempt, places))
            }
            Read::Names(..) => {
                let names = answer.and_then(decode::<Mentions>).map(|m| m.items);
                let asked = self.boxes.names.as_mut();
                asked.is_some_and(|n| n.finish(attempt, names))
            }
            Read::Map(_) => {
                let map = answer.and_then(decode::<Markdown>).map(|m| m.markdown);
                let asked = self.boxes.map.as_mut();
                asked.is_some_and(|m| m.1.load.finish(attempt, map))
            }
            Read::Notices => {
                let told = answer.and_then(decode::<NoticesReply>).map(|r| r.notices);
                self.told.load.finish(attempt, told)
            }
            Read::Progress => {
                let told = answer.and_then(decode::<NoticesReply>).map(|r| r.notices);
                let was = self.progress.shown().cloned();
                if self.progress.load.finish(attempt, told) {
                    self.progress_at = Some(now + NOTICES_AFTER);
                }
                was.as_ref() != self.progress.shown()
            }
            Read::Github(_) => {
                let status = answer.and_then(decode::<GithubStatus>);
                self.github.load.finish(attempt, status)
            }
            Read::DryRun(_) => {
                let run = answer.and_then(decode::<GithubPreview>);
                self.dry_run.load.finish(attempt, run)
            }
            Read::Settings(ask) => self.set.finish(now, ask, attempt, answer),
            Read::Cards => {
                let cards = answer.and_then(decode::<BoardSnapshotReply>).map(|r| {
                    Arc::new(
                        r.cards
                            .into_iter()
                            .map(|c| (c.id, cards::known(c)))
                            .collect(),
                    )
                });
                if let Err(error) = &cards {
                    tracing::info!(?error, "no cards: their codes stay plain words");
                }
                self.cards_rev += 1;
                self.cards.load.finish(attempt, cards)
            }
            Read::Card(id) => {
                let card = answer.and_then(decode::<CardView>).map(cards::known);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                open.is_some_and(|c| c.full.load.finish(attempt, card))
            }
            Read::CardLog(id) => {
                let log = answer.and_then(decode::<CardLog>).map(|l| l.entries);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                open.is_some_and(|c| c.log.load.finish(attempt, log))
            }
            Read::CardTalk(id) => {
                let talk = answer.and_then(decode::<CardTalk>);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                open.is_some_and(|c| c.talk.load.finish(attempt, talk))
            }
            Read::CardReviews(id) => {
                let reviews = answer.and_then(decode::<CardReviews>);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                open.is_some_and(|c| c.pr.reviews.load.finish(attempt, reviews))
            }
            Read::CardChanges(id) => {
                let changes = answer.and_then(decode::<CardChanges>);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                open.is_some_and(|c| c.pr.changes.load.finish(attempt, changes))
            }
            Read::CardDiff(id, path) => {
                // Parsed once, here: a large one is not parsed again at each frame.
                let lines = answer
                    .and_then(decode::<FileDiff>)
                    .map(crate::pr::Diff::new);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                let asked = open.and_then(|c| c.pr.diff_asked(path));
                asked.is_some_and(|of| of.load.finish(attempt, lines))
            }
            Read::TestLog(id, round, test) => {
                let log = answer.and_then(decode::<TestLog>);
                let open = self.card.as_mut().filter(|c| c.id == *id);
                let asked = open.and_then(|c| c.pr.log_asked(*round, test));
                asked.is_some_and(|of| of.load.finish(attempt, log))
            }
            Read::Board(_) => {
                let settings = answer.and_then(decode::<BoardSettings>);
                self.settings.load.finish(attempt, settings)
            }
            Read::Watchers(_)
            | Read::Council(_)
            | Read::Files(..)
            | Read::Trees(_)
            | Read::Source(..)
            | Read::Symbol(..)
            | Read::Rules(_)
            | Read::Diary(_)
            | Read::Machines
            | Read::Engines => self.sheets.finish(read, attempt, answer),
            Read::CodeMap(..) => {
                let came = self.sheets.finish(read, attempt, answer);
                self.sheets.map_came(now);
                came
            }
            Read::SavedViews(_) => {
                let views = answer.and_then(decode::<SavedViews>).map(|v| v.views);
                self.saved.all.load.finish(attempt, views)
            }
            Read::SavedView(_, id) => {
                let steps = answer.and_then(decode::<SavedSteps>).map(|v| v.steps);
                let one = self.saved.one.as_mut().filter(|o| o.0 == *id);
                one.is_some_and(|o| o.1.load.finish(attempt, steps))
            }
            Read::Frames(project) => {
                let frames = answer.and_then(decode::<DesignFrames>);
                let of = self.frames.as_mut().filter(|f| f.0 == *project);
                of.is_some_and(|f| f.1.load.finish(attempt, frames))
            }
        };
        if !taken {
            tracing::debug!(%id, ?read, ?attempt, "late answer dropped");
            return Effects::none();
        }
        let mut effects = Effects::one(Effect::Redraw);
        if *read == Read::Projects {
            effects.extend(self.ask_for_logos(now));
        }
        // The cards come after the list, the first thing a person waits for, and again whenever it is read again.
        if *read == Read::Sessions && matches!(self.sessions.load, Load::Ready(_)) {
            self.gone_columns();
            effects.extend(self.ask(now, Read::Cards));
        }
        effects
    }

    /// What the panes in sight lack.
    pub(crate) fn ask_for_panes(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        if self.cut_off() {
            return effects;
        }
        let (asks, does) = self.panes.next(now, &self.pending);
        for ask in asks {
            effects.extend(self.ask(now, Read::Panel(ask)));
        }
        for command in does {
            effects.extend(self.write(now, command, false));
        }
        effects
    }

    /// The logos the Host named that were never asked for.
    fn ask_for_logos(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        let Some(projects) = self.projects.load.shown() else {
            return effects;
        };
        let photo = projects.account.as_ref().and_then(|a| a.photo.as_ref());
        let new: HashSet<&String> = projects
            .icons
            .values()
            .chain(photo)
            .filter(|sha| !self.logos.contains_key(*sha))
            .collect();
        for sha in new.into_iter().cloned().collect::<Vec<_>>() {
            effects.extend(self.ask(now, Read::Logo(sha)));
        }
        effects
    }

    /// True when the times the rows say have to be said again.
    fn clock(&mut self, now: f64) -> bool {
        let says = self.rows.iter().any(|row| match row {
            Row::Session { times, .. } | Row::Project { times, .. } => {
                times.last.is_some() || times.asleep_until.is_some()
            }
            _ => false,
        });
        if !says {
            self.clock_at = None;
            return false;
        }
        if self.clock_at.is_some_and(|at| now < at) {
            return false;
        }
        let due = self.clock_at.replace(now + CLOCK_EVERY).is_some();
        if due {
            // The list draws again what it keeps; a row whose words did not change is taken as it was.
            self.rows_rev += 1;
        }
        due
    }

    /// The last run of the app ended by itself. It stays until the person closes it.
    pub(crate) fn fell(&mut self, at: String) {
        self.tell(0, None, "app-fell", End::Fell(at));
    }

    /// A conversation that was to go to another computer did not, and the person looks at something else by now.
    pub(crate) fn not_moved(&mut self, error: ProtoError) {
        self.tell(0, None, "write-move-to", End::Refused(error));
    }

    /// One of them went; or it came back, and this folder stays there because somebody changed it.
    pub(crate) fn moved(&mut self, folder: Option<String>) {
        match folder {
            None => self.tell(0, None, "write-move-to", End::Done { undo: None }),
            Some(name) => {
                let end = End::Downloaded { name, done: true };
                self.tell(0, None, "write-move-back", end);
            }
        }
    }

    fn tell(&mut self, write: u64, until: Option<f64>, what: &'static str, end: End) {
        self.count += 1;
        // One thing at a time can be undone: the last. What cannot be undone does not take that away.
        if let End::Done { undo } = &end {
            let stays = |n: &Notice| match &n.end {
                End::Done { undo: old } => undo.is_none() && old.is_some(),
                _ => true,
            };
            self.notices.retain(stays);
        }
        self.notices.push(Notice {
            id: self.count,
            write,
            what,
            end,
            until,
            count: None,
        });
        if self.notices.len() > NOTICES {
            let undoes = |n: &Notice| matches!(n.end, End::Done { undo: Some(_) });
            let oldest = self.notices.iter().position(|n| !undoes(n));
            self.notices.remove(oldest.unwrap_or(0));
        }
    }

    /// `back`: whether it can be undone.
    pub(crate) fn write(&mut self, now: f64, command: Command, back: bool) -> Effects<Effect> {
        let what = writes::what(&command, self.listed());
        self.count += 1;
        let write = self.count;
        self.last_write = write;
        if self.cut_off() {
            self.refuse(&command);
            self.tell(write, None, what, End::NotSent);
            return Effects::one(Effect::Redraw);
        }
        let grouped = self.grouped().unwrap_or(&NOTHING);
        let undo = writes::undo(&command, grouped, self.listed())
            .or_else(|| {
                let full = self.card.as_ref().and_then(|c| c.full.shown());
                writes::undo_card(&command, self.board_cards()?, full)
            })
            .or_else(|| self.undo_setting(&command))
            .filter(|_| back);
        if let Command::EditSidebar {
            edit: LayoutOp::MoveGroup(..) | LayoutOp::DeleteGroup(_),
        } = &command
        {
            // These are kept by place, and another group is there now.
            self.folds.retain(|key, _| !key.starts_with("section-"));
            // The same for what takes back an earlier one, told already or still on its way.
            let told = self.notices.iter_mut().filter_map(|n| match &mut n.end {
                End::Done { undo } => Some(undo),
                _ => None,
            });
            for undo in told.chain(self.pending.iter_mut().map(|p| &mut p.undo)) {
                undo.take_if(|u| writes::is_by_place(u));
            }
        }
        self.set.leaves(&command);
        let (from, before) = self.said_before(&command);
        let uploads = self.uploads(&command, write);
        tracing::info!(
            kind = command.kind(),
            write,
            uploads = uploads.len(),
            "a write leaves"
        );
        self.pending.push(Pending {
            id: write,
            command,
            what,
            undo,
            since: now,
            patience: Patience::Quiet,
            waits: uploads.len(),
            left: false,
            from,
            before,
        });
        let uploads = uploads.into_iter();
        let mut effects = Effects::none();
        for command in uploads {
            effects.push(Effect::Upload { write, command });
        }
        effects.extend(self.release());
        effects.push(Effect::Redraw);
        effects
    }

    /// Sends the writes that wait for nothing more. A message also waits for the ones written before it in its conversation, which may still be
    /// uploading what they carry.
    fn release(&mut self) -> Effects<Effect> {
        let (mut effects, mut held) = (Effects::none(), HashSet::new());
        for p in self.pending.iter_mut().filter(|p| !p.left) {
            if let Command::Send { session_id, .. } = &p.command
                && (held.contains(session_id) || p.waits > 0)
            {
                held.insert(session_id.clone());
                continue;
            }
            p.left = true;
            let (write, command) = (p.id, p.command.clone());
            effects.push(Effect::Write { write, command });
        }
        self.let_go();
        effects
    }

    /// Something that a message carries arrived at the Host. One that did not stops the message, which comes back whole.
    fn uploaded(
        &mut self,
        now: f64,
        write: u64,
        seq: u64,
        answer: Result<Reply, ProtoError>,
    ) -> Effects<Effect> {
        let mut effects = Effects::none();
        if let Err(error) = answer {
            effects.extend(self.written(now, write, seq, Err(error)));
        } else if let Some(p) = self.pending.iter_mut().find(|p| p.id == write) {
            p.waits = p.waits.saturating_sub(1);
        }
        effects.extend(self.release());
        effects
    }

    /// What only this window remembers of a write that was not done.
    fn refuse(&mut self, command: &Command) {
        self.give_back(command);
        if let Command::EditSidebar {
            edit: LayoutOp::SetOpened(path, _),
        } = command
        {
            self.folds.remove(&tree::project_key(path));
        }
    }

    /// Where what left the box of this conversation waits to be seen, while it is on screen.
    fn landing_in(&mut self, session: &str) -> Option<&mut Vec<(Pending, Option<Attempt>)>> {
        if let Some(a) = self.asides.get_mut(session) {
            return Some(&mut a.landing);
        }
        (self.open.as_deref() == Some(session)).then_some(&mut self.landing)
    }

    /// Does this to the conversation the command was about, which may be in a column that is not the active one by now.
    pub(crate) fn about(&mut self, command: &Command, does: impl Fn(&mut Self)) {
        let of = writes::about(command).first().cloned();
        if of.and_then(|key| self.as_open(&key, &does)).is_none() {
            does(self);
        }
    }

    /// The answer to a write. Refused or lost, its layer goes and the lists are again as the Host confirmed them.
    fn written(
        &mut self,
        now: f64,
        write: u64,
        seq: u64,
        answer: Result<Reply, ProtoError>,
    ) -> Effects<Effect> {
        let Some(at) = self.pending.iter().position(|p| p.id == write) else {
            return Effects::none();
        };
        let pending = self.pending.remove(at);
        // Taken, it is on the screen as it was until the queue or the conversation shows it, which comes a moment later.
        if let Command::Send { session_id, .. } = &pending.command
            && answer.is_ok()
            && let Some(landing) = self.landing_in(session_id)
        {
            landing.push((pending.clone(), None));
        }
        // A mark of what was read is not news, taken or refused (a device that only reads).
        if matches!(pending.command, Command::MarkHubSeen { .. }) {
            return Effects::one(Effect::Redraw);
        }
        let Pending {
            command,
            what,
            undo,
            left,
            ..
        } = pending;
        match command {
            Command::ActOnQueued { .. }
            | Command::Send { .. }
            | Command::Cancel { .. }
            | Command::SetSessionModel { .. }
            | Command::SetPermMode { .. }
            | Command::MigrateSession { .. }
            | Command::WakeSession { .. }
            | Command::ClearSession { .. }
            | Command::CancelWatch { .. } => self.about(&command, |m| m.look_at_queue(now)),
            Command::CancelTask { .. } => self.about(&command, |m| m.look_at_tasks(now)),
            _ => {}
        }
        let error = match answer {
            Ok(reply) => return self.done(now, write, command, what, undo, reply),
            Err(error) => error,
        };
        tracing::info!(write, ?error, "a write was not done");
        self.refuse(&command);
        if let Command::SaveDesignFile { path, .. } = &command
            && matches!(error.reason, Some(Reason::DesignChanged | Reason::AppNewer))
        {
            self.panes.design_copy = Some(path.clone());
        }
        if !is_offline(seq, &error) {
            if let Command::ActOnQueued {
                message,
                action: QueuedAction::Edit,
                ..
            } = &command
            {
                self.boxes.kept = Some(*message);
            }
            // What is in the file now is put together with what the person wrote. One that is not open any more is only told of.
            if error.reason == Some(Reason::FileChanged)
                && let Some(read) = self.sheets.open_file(&command)
            {
                let mut effects = Effects::one(Effect::SaveAgain);
                effects.extend(self.ask(now, read));
                return effects;
            }
            if error.reason == Some(Reason::WorkInBackground) {
                return Effects::one(Effect::Stops(command, error.message));
            }
            self.tell(write, None, what, End::Refused(error));
            if settings::changes_refused(&command) {
                return self.ask_settings(now, settings::changes(&command, None));
            }
        } else if !left || writes::leaves_no_trace(&command) {
            self.tell(write, None, what, End::NotSent);
        } else {
            // It may have arrived before the connection fell: only the lists can tell, and nothing sends it twice.
            self.unsure = true;
            self.set.doubt(&command);
            if let Command::SwitchBranch { project, .. } = &command {
                self.branches.remove(project);
            }
            self.tell(write, None, what, End::Unknown);
        }
        Effects::one(Effect::Redraw)
    }

    fn done(
        &mut self,
        now: f64,
        write: u64,
        command: Command,
        what: &'static str,
        undo: Option<Command>,
        reply: Reply,
    ) -> Effects<Effect> {
        self.ahead = None;
        // The Host says nothing of a new order to who asked for it, so it is done here with the function it uses itself.
        let mut nobody = Vec::new();
        let sessions = self.sessions.load.shown_mut().unwrap_or(&mut nobody);
        let mut nothing = NOTHING.clone();
        let projects = self.projects.load.shown_mut().unwrap_or(&mut nothing);
        writes::apply(&command, what, projects, sessions);
        let mut effects = Effects::one(Effect::Redraw);
        if let Some(id) = writes::card_of(&command) {
            // The Host tells the change as well, before or after this.
            if let Some(cards) = self.cards.load.shown_mut() {
                writes::apply_card(&command, Arc::make_mut(cards));
                self.cards_rev += 1;
            }
            if self.card.as_ref().is_some_and(|c| c.id == id) {
                effects.extend(self.ask_card(now, id));
            }
        }
        self.chosen(&command);
        let form = matches!(
            command,
            Command::CommitChanges { .. }
                | Command::ReviewChanges { .. }
                | Command::SetProjectTasks { .. }
        );
        if form {
            self.panes.done.push(command.clone());
        }
        let again = self.set.done(now, &command, &reply);
        effects.extend(self.ask_settings(now, again));
        for read in self.sheets.done(&command) {
            effects.extend(self.ask(now, read));
        }
        if let (Some(of), Some(b)) = (&self.board, self.settings.load.shown_mut())
            && sheets::apply(&command, of, b)
        {
            let read = Read::Board(of.clone());
            effects.extend(self.ask(now, read));
        }
        match command {
            Command::NewSession { .. } if self.asides_to_come.remove(&write) => return effects,
            Command::CreateProject { .. } => {
                match decode::<ProjectCreated>(reply) {
                    Ok(made) => effects.extend(self.created(now, made)),
                    Err(error) => tracing::warn!(?error, "a project was made without its name"),
                }
                return effects;
            }
            Command::NewSession { .. }
            | Command::StartChat { .. }
            | Command::ForkSession { .. }
            | Command::ForkSessionAt { .. }
            | Command::NewProject { .. }
            | Command::StartOrchestrator { .. } => {
                if matches!(command, Command::NewProject { .. }) {
                    effects.extend(self.ask(now, Read::Projects));
                }
                match decode::<SessionStarted>(reply) {
                    Ok(new) => effects.extend(self.enter(now, new.session_id)),
                    Err(error) => tracing::warn!(?error, "a session started without its name"),
                }
                return effects;
            }
            Command::ExportSession { .. } => match decode::<Markdown>(reply) {
                Ok(copy) => effects.push(Effect::Copy(copy.markdown)),
                Err(error) => {
                    tracing::warn!(?error, "a conversation came back unreadable");
                    let error = ProtoError::new(ErrorCode::Internal, "unreadable answer");
                    self.tell(write, None, what, End::Refused(error));
                    return effects;
                }
            },
            Command::RewindSession { ref session_id, .. }
            | Command::EditMessage { ref session_id, .. } => match decode::<Draft>(reply) {
                Ok(draft) => self.fill(session_id, draft),
                Err(error) => tracing::warn!(?error, "a message came back unreadable"),
            },
            // The file says it: its dot is gone.
            Command::SaveSourceFile { .. } => {
                self.sheets.saved(&command);
                for aside in self.asides.values_mut() {
                    aside.sheets.saved(&command);
                }
                effects.push(Effect::Saved(command));
                return effects;
            }
            Command::DeleteSessions { ref session_ids } => self.forget(session_ids),
            // Where it ended is only in the answer: it may wait in line, or for somebody to accept the consequences.
            Command::StartCard { .. } | Command::QueueCard { .. } => {
                let state = decode::<CardStart>(reply).map(|c| c.state);
                let said = match state {
                    Ok(StartState::Held) => Some(writes::CARD_HELD),
                    Ok(StartState::Queued) if undo.is_none() => Some(writes::CARD_QUEUED),
                    _ => None,
                };
                if let Some(what) = said {
                    self.tell(
                        write,
                        Some(now + UNDO_AFTER),
                        what,
                        End::Done { undo: None },
                    );
                    return effects;
                }
            }
            // What was saved is what the next answers are about.
            Command::SetGithubBoard {
                ref project,
                ref board,
            } => {
                effects.extend(self.ask(now, Read::Github(project.clone())));
                self.dry_run = Fetch::default();
                self.dry_of = (!board.on).then(|| board.clone());
                if self.dry_of.is_some() {
                    effects.extend(self.ask(now, Read::DryRun(project.clone())));
                }
            }
            // Nobody waits any more for what the agent gave back.
            Command::ActOnQueued {
                ref session_id,
                action: QueuedAction::Edit,
                ..
            } => match decode::<Draft>(reply) {
                Ok(draft) => self.fill(session_id, draft),
                Err(error) => tracing::warn!(?error, "a message came back unreadable"),
            },
            Command::OpenFolder { ref app, .. } => self.folder_app.clone_from(app),
            // The Host may write the folder in its own way, and gives it a code.
            Command::AddProject { ref path } => {
                effects.extend(turn(self, now, Event::RevealProject(path.clone())));
                effects.extend(self.ask(now, Read::Projects));
            }
            Command::SwitchBranch {
                ref project,
                ref branch,
            } => {
                let known = self.branches.get_mut(project);
                if let Some(b) = known.and_then(|f| f.load.shown_mut()) {
                    b.current = Some(branch.clone());
                }
            }
            Command::DismissNotice { .. } | Command::ActNotice { .. } => {
                (self.progress_news, self.progress_at) = (true, None);
                effects.extend(self.ask(now, Read::Notices));
            }
            Command::TermOpen {
                session_id: Some(ref session_id),
                ..
            }
            | Command::OpenTaskTerminal { ref session_id, .. } => {
                self.panes.look_at_tabs(now);
                let title = match &command {
                    Command::TermOpen { title, .. } => title.as_deref(),
                    _ => None,
                };
                match decode::<TermOpened>(reply) {
                    Ok(new) => {
                        if let Some(command) = self.step_opened(title, &new.tab) {
                            effects.extend(self.write(now, command, false));
                        }
                        self.panes.pick(session_id.clone(), new.tab);
                    }
                    Err(error) => tracing::warn!(?error, "a tab opened without its name"),
                }
                return effects;
            }
            Command::TermClose { .. } => self.panes.look_at_tabs(now),
            Command::OpenDesignFile { .. } => {
                match decode::<DesignOpened>(reply) {
                    Ok(opened) => self.panes.design_page = Some(opened),
                    Err(error) => tracing::warn!(?error, "a design came back unreadable"),
                }
                return effects;
            }
            Command::GetPullRequestPage { .. } => {
                match decode::<PullRequestPage>(reply) {
                    Ok(page) => self.panes.page = Some(page.url),
                    Err(error) => tracing::warn!(?error, "a page came back unreadable"),
                }
                return effects;
            }
            Command::StageChanges { .. }
            | Command::CommitChanges { .. }
            | Command::PushChanges { .. } => self.panes.look_at_changes(now),
            Command::SetBlastRadius { .. } => self.panes.look_at_blast(now),
            Command::SetProjectTasks { .. } => self.panes.look_at_tasks(now),
            Command::RunTask { .. } => self.tasks_at = Some(now),
            Command::RemoveSavedView { id, .. } => {
                if let Some(all) = self.saved.all.load.shown_mut() {
                    all.retain(|v| v.id != id);
                }
            }
            // How many of them ended is only in the answer.
            Command::EndProcess { .. } => {
                let ended = decode::<ProcessEnded>(reply).ok();
                self.beside_did(now, &command, Reply::Ack);
                let end = End::Done { undo: None };
                self.tell(write, Some(now + UNDO_AFTER), what, end);
                if let Some(n) = self.notices.last_mut() {
                    n.count = ended.map(|e| (e.ended, e.of));
                }
                return effects;
            }
            _ => effects.extend(self.beside_did(now, &command, reply)),
        }
        // Sent from the board: no conversation on the screen shows it.
        let unseen = matches!(command, Command::Send { .. }) && self.board.is_some();
        if undo.is_some() || unseen || writes::is_told(&command) {
            self.tell(write, Some(now + UNDO_AFTER), what, End::Done { undo });
        }
        effects
    }

    fn ask_settings(&mut self, now: f64, all: Vec<settings::Ask>) -> Effects<Effect> {
        let mut effects = Effects::one(Effect::Redraw);
        for ask in all {
            effects.extend(self.ask(now, Read::Settings(ask)));
        }
        effects
    }

    /// Opens a session that was just started from here, and shows it in the list as soon as it is there.
    fn enter(&mut self, now: f64, id: String) -> Effects<Effect> {
        let mut effects = Effects::none();
        if self.session(&id).is_some() {
            effects.extend(turn(self, now, Event::Reveal(id.clone())));
        } else {
            self.started = Some(id.clone());
        }
        effects.extend(turn(self, now, Event::Open(id)));
        effects
    }

    /// Nothing leads to these sessions any more.
    fn forget(&mut self, ids: &[String]) {
        let stays = |id: &String| !ids.contains(id);
        self.forget_columns(ids);
        self.open.take_if(|id| !stays(id));
        self.back.retain(stays);
        self.forward.retain(stays);
        self.notices.retain(|n| match &n.end {
            End::Done { undo: Some(undo) } => {
                let about = writes::about(undo);
                about.is_empty() || about.iter().any(stays)
            }
            _ => true,
        });
        for id in ids {
            self.conversations.remove(id);
            self.older.remove(id);
            self.marks.remove(id);
            self.digests.remove(id);
            self.finished.remove(id);
            self.boxes.forget(self.connection, id);
        }
    }

    /// What is folded or opened in the list, by the key of its row.
    pub(crate) fn folds(&self) -> std::collections::BTreeMap<&String, &bool> {
        self.folds.iter().collect()
    }

    pub(crate) fn fold_as(&mut self, folds: HashMap<String, bool>) {
        self.folds = folds;
    }

    /// The project the search looks for code in: the one of the list, of the board or of the open conversation.
    fn of_code(&self) -> Option<String> {
        let open = || {
            let open = self.session(self.open.as_deref()?)?;
            (!tree::in_chats(open)).then(|| tree::project_of(open, self.grouped()))
        };
        let board = self.board.clone();
        self.focused().map(String::from).or(board).or_else(open)
    }

    fn code_of(&mut self, of: &str, words: &str) -> Option<&mut Fetch<moe_proto::Symbols>> {
        let search = self.search.as_mut().filter(|s| s.words == words)?;
        let code = search.code.as_mut().filter(|c| c.0 == of)?;
        Some(&mut code.1)
    }

    fn fold(&mut self, now: f64, key: String) -> Effects<Effect> {
        let row = self.rows.iter().find(|r| r.key() == key).cloned();
        let Some((row, folded)) = row.and_then(|r| r.folded().map(|f| (r, f))) else {
            return Effects::none();
        };
        let layout = self.grouped().and_then(|p| p.layout.clone());
        let layout = layout.unwrap_or_default();
        let saved = self.local && !self.cut_off();
        let edit = match row {
            Row::Section {
                slot: Some(slot), ..
            } if saved => {
                self.folds.remove(&key);
                let sections = layout.sections(&self.grouped().unwrap_or(&NOTHING).projects);
                let is = sections.iter().any(|s| s.slot == slot && s.folded);
                (is == folded).then_some(LayoutOp::ToggleFold(slot))
            }
            Row::Project {
                path,
                slot: Some(_),
                ..
            } if saved => {
                self.folds.remove(&key);
                let said = if folded {
                    layout.is_opened(&path)
                } else {
                    layout.is_closed(&path)
                };
                (!said).then_some(LayoutOp::SetOpened(path, folded))
            }
            _ => {
                self.folds.insert(key, !folded);
                None
            }
        };
        match edit {
            Some(edit) => self.write(now, Command::EditSidebar { edit }, false),
            None => Effects::one(Effect::Redraw),
        }
    }

    fn reveal(&mut self, way: Vec<String>) {
        for key in way {
            self.folds.insert(key, false);
        }
        if self.filter != Filter::All {
            self.filter = Filter::All;
        }
    }

    fn ask_card(&mut self, now: f64, id: i64) -> Effects<Effect> {
        let mut effects = self.ask(now, Read::Card(id));
        effects.extend(self.ask(now, Read::CardLog(id)));
        effects.extend(self.ask(now, Read::CardTalk(id)));
        effects.extend(self.ask_review(now, id));
        effects
    }

    /// The Host said the card of the open issue. A comment changes nothing of the card itself, and it is said to say there is one;
    /// the same of a verdict, and of the start of an integration.
    fn card_said(&mut self, now: f64, id: i64, changed: bool) -> Effects<Effect> {
        if changed {
            return self.ask_card(now, id);
        }
        let mut effects = self.ask(now, Read::CardTalk(id));
        if self.issue_parts {
            effects.extend(self.ask(now, Read::CardLog(id)));
            effects.extend(self.ask_review(now, id));
        }
        effects
    }

    /// What the page of an issue in parts is made of. With the parts off, none of it is asked for.
    fn ask_review(&mut self, now: f64, id: i64) -> Effects<Effect> {
        if !self.issue_parts {
            return Effects::none();
        }
        let mut effects = self.ask(now, Read::CardReviews(id));
        effects.extend(self.ask(now, Read::CardChanges(id)));
        let open = self.card.as_ref().filter(|c| c.id == id);
        if let Some(path) = open.and_then(|c| c.pr.open_file()) {
            effects.extend(self.ask(now, Read::CardDiff(id, path)));
        }
        effects
    }

    /// Shows the board of this project in the place of the conversation, which is then the one to go back to.
    fn show_board(&mut self, now: f64, project: String) -> Effects<Effect> {
        self.land();
        self.put_away();
        self.leave_create();
        self.name_tab(None);
        self.follow(Some(project.clone()));
        self.board = Some(project.clone());
        self.settings = Fetch::default();
        let mut effects = self.ask(now, Read::Board(project));
        // A card that waits says which limit holds it.
        effects.extend(self.ask(now, Read::Machines));
        effects
    }

    /// Leaves the conversation or the board, for a screen that takes their place.
    pub(crate) fn put_away(&mut self) {
        if let Some(left) = self.open.take() {
            self.back.push(left);
            self.forward.clear();
            self.leave_talk();
        }
        self.board = None;
    }

    /// Shows this conversation, without a word about how it was reached.
    pub(crate) fn show(&mut self, now: f64, id: String) -> Effects<Effect> {
        self.finished.remove(&id);
        self.leave_talk();
        self.board = None;
        self.leave_create();
        self.open = Some(id.clone());
        // It takes the place of what was in the active tab.
        self.name_tab(Some(&id));
        self.follow_open();
        self.hub_opened();
        // Its box is there from now on, empty or as it was left.
        self.draft_mut();
        let mut effects = self.ask(now, Read::Conversation(id));
        effects.extend(self.look_at_places(now, false));
        effects
    }

    /// The list is of the project of what is open.
    pub(crate) fn follow_open(&mut self) {
        let open = self.open.as_deref().and_then(|id| self.session(id));
        if let Some(s) = open {
            let of = (!tree::in_chats(s)).then(|| tree::project_of(s, self.grouped()));
            self.follow(of);
        }
    }

    fn status(&mut self, id: &str, was: SessionStatus, is: SessionStatus) {
        let works = |s| matches!(s, SessionStatus::Running | SessionStatus::Connecting);
        if works(is) {
            self.finished.remove(id);
        } else if was == SessionStatus::Running && (self.aside || self.open.as_deref() != Some(id))
        {
            self.finished.insert(id.to_string());
        }
    }

    /// An item at `index`: it goes in when it fits the window; a gap means events were lost, and the page is asked again.
    fn item(
        &mut self,
        now: f64,
        key: String,
        index: usize,
        item: Item,
        appended: bool,
    ) -> Effects<Effect> {
        if appended {
            self.settle(&key);
        }
        let open = self.open.as_deref() == Some(key.as_str());
        let Some(load) = self.conversations.get_mut(&key).map(|f| &mut f.load) else {
            return Effects::none();
        };
        let waiting = load.waiting_for().is_some();
        let Some(c) = load.shown_mut() else {
            return Effects::none();
        };
        let about_a_run = open && talk::is_about_a_run(&item);
        let lacks = open && c.lacks(index, &item);
        let ends = c.is_end(index, &item);
        match c.put(index, item, appended) {
            Put::Taken if ends => c.rest(index, now + REST_AFTER),
            Put::Taken => {}
            // While a page is on its way nothing is asked: it was cut after this item, and asking again would drop it, forever in a busy session.
            Put::Gap if !waiting => {
                tracing::info!(%key, index, "items were lost; asking for the page again");
                return self.ask(now, Read::Conversation(key));
            }
            Put::Gap | Put::Old => return Effects::none(),
        }
        // The one tool of a row was open and another joins it: the row stays open, with both.
        if let Some((from, to)) = c.rows().last().copied()
            && to - from == 2
            && index + 1 == to
            && let Some(marks) = self.marks.get_mut(&key)
            && marks.contains(&Mark::Item(from))
            && matches!(c.window().get(from), Some(Item::Tool(_)))
            // There every row of tools is open already, and the mark would close it.
            && self.view != TranscriptView::Verbose
        {
            marks.insert(Mark::Group(from));
        }
        if about_a_run {
            self.look_at_tasks(now);
        }
        // A message of the queue that was sent is an item now.
        if open && appended {
            self.look_at_queue(now);
        }
        let mut effects = Effects::one(Effect::Redraw);
        if lacks {
            effects.extend(self.ask(now, Read::Details(key, index)));
        }
        effects
    }

    fn upserted(&mut self, now: f64, session: SessionInfo) -> Effects<Effect> {
        let Some(list) = self.sessions.load.shown_mut() else {
            return Effects::none();
        };
        let old = list.iter_mut().find(|s| s.session_id == session.session_id);
        if let Some(old) = old {
            if *old == session {
                return Effects::none();
            }
            let (id, is) = (session.session_id.clone(), session.status);
            if is != SessionStatus::Running {
                self.settle(&id);
            }
            let Some(old) = self
                .sessions
                .load
                .shown_mut()
                .and_then(|l| l.iter_mut().find(|s| s.session_id == id))
            else {
                return Effects::none();
            };
            let was = std::mem::replace(old, session).status;
            self.status(&id, was, is);
            if self.open.as_ref() == Some(&id) {
                self.look_at_queue(now);
            }
            return Effects::one(Effect::Redraw);
        }
        // No event says that there is a new project. The first session of one does.
        let listed = self.projects.load.shown();
        let project = tree::project_of(&session, listed);
        let known = tree::in_chats(&session)
            || tree::hidden(&session)
            || listed.is_none_or(|p| p.projects.contains(&project));
        let new = session.session_id.clone();
        list.push(session);
        if self.started.take_if(|id| *id == new).is_some() {
            // It is not in what is ahead of the Host's list, which is made again after this.
            self.ahead = None;
            turn(self, now, Event::Reveal(new));
        }
        if known || self.projects.load.waiting_for().is_some() {
            return Effects::one(Effect::Redraw);
        }
        self.ask(now, Read::Projects)
    }

    /// The same about a column that is not the active one. One that ends its work there is told of as the ones of the list are: it is in sight,
    /// and the person was looking at another.
    fn arrived_beside(&mut self, now: f64, key: &str, env: Envelope) -> Effects<Effect> {
        let works = |m: &Self| m.of(key).running();
        let worked = works(self);
        let effects = self.as_open(key, |m| m.arrived(now, env));
        if worked && !works(self) {
            self.finished.insert(key.to_string());
        }
        effects.unwrap_or_else(Effects::none)
    }

    fn arrived(&mut self, now: f64, env: Envelope) -> Effects<Effect> {
        let redraw = |changed: bool| {
            if changed {
                Effects::one(Effect::Redraw)
            } else {
                Effects::none()
            }
        };
        if !matches!(env.event, Wire::Reply { .. } | Wire::Error { .. }) {
            self.progress_news = true;
        }
        let about = match &env.event {
            Wire::SessionUpserted { session } => Some(&session.session_id),
            Wire::StatusChanged { session_id, .. }
            | Wire::ItemAppended { session_id, .. }
            | Wire::ItemUpdated { session_id, .. }
            | Wire::TranscriptReset { session_id, .. } => Some(session_id),
            _ => None,
        };
        if let Some(key) = about.filter(|k| self.asides.contains_key(*k)).cloned() {
            return self.arrived_beside(now, &key, env);
        }
        match env.event {
            Wire::Reply { id, reply } => self.answered(now, id, env.seq, Ok(reply)),
            Wire::Error {
                id: Some(id),
                error,
            } => self.answered(now, id, env.seq, Err(error)),
            Wire::SessionUpserted { session } => {
                self.group_changed(now);
                self.upserted(now, session)
            }
            Wire::StatusChanged { session_id, status } => {
                self.group_changed(now);
                if status != SessionStatus::Running {
                    self.settle(&session_id);
                }
                let list = self.sessions.load.shown_mut();
                let s = list.and_then(|l| l.iter_mut().find(|s| s.session_id == session_id));
                let was = s.map(|s| std::mem::replace(&mut s.status, status));
                if let Some(was) = was {
                    self.status(&session_id, was, status);
                    if self.open.as_ref() == Some(&session_id) {
                        self.look_at_queue(now);
                    }
                }
                redraw(was.is_some_and(|was| was != status))
            }
            Wire::ItemAppended {
                session_id,
                index,
                item,
            } => {
                if self.open.as_ref() == Some(&session_id) {
                    self.group_changed(now);
                }
                self.item(now, session_id, index, item, true)
            }
            Wire::ItemUpdated {
                session_id,
                index,
                item,
            } => self.item(now, session_id, index, item, false),
            Wire::TranscriptReset { session_id, .. }
                if self.conversations.contains_key(&session_id) =>
            {
                // The places of its items are others now.
                self.marks.remove(&session_id);
                if self.open.as_ref() == Some(&session_id) {
                    self.seek = None;
                }
                self.older.remove(&session_id);
                let held = self.conversations.get_mut(&session_id);
                if let Some(c) = held.and_then(|f| f.load.shown_mut()) {
                    c.went_stale();
                }
                self.ask(now, Read::Conversation(session_id))
            }
            Wire::CardChanged { card } => {
                let (id, card) = (card.id, cards::known(card));
                let new = self
                    .cards
                    .load
                    .shown_mut()
                    .filter(|cards| cards.get(&id) != Some(&card));
                let changed = new.is_some();
                let has = |c: &Option<OpenCard>| c.as_ref().is_some_and(|c| c.id == id);
                let beside = self.asides.iter().filter(|(_, a)| has(&a.card));
                let beside: Vec<_> = beside.map(|(key, _)| key.clone()).collect();
                let at = |c: &cards::Card| (c.lane, c.worker.is_some());
                let moved = new
                    .as_ref()
                    .is_some_and(|all| all.get(&id).map(at) != Some(at(&card)));
                if let Some(cards) = new {
                    Arc::make_mut(cards).insert(id, card);
                    self.cards_rev += 1;
                }
                // What it says in full, and what happened to it, are others now.
                let mut effects = redraw(changed);
                if has(&self.card) {
                    effects.extend(self.card_said(now, id, changed));
                }
                // The same of the ones beside: an issue next to a conversation is read as it goes.
                for key in &beside {
                    let asked = self.as_open(key, |m| m.card_said(now, id, changed));
                    effects.extend(asked.into_iter().flatten());
                }
                // A place was taken or left, here or in another project.
                if moved && self.board.is_some() {
                    effects.extend(self.ask(now, Read::Machines));
                }
                effects
            }
            Wire::Resync { .. } => {
                // Events were lost for good. Conversations that are not on screen are forgotten; opening one asks for it again.
                let open = self.open.clone().into_iter().chain(self.talks_beside());
                let open: Vec<String> = open.collect();
                self.conversations.retain(|k, _| open.contains(k));
                let mut effects = self.ask_lists(now);
                for key in open {
                    effects.extend(self.ask(now, Read::Conversation(key)));
                }
                effects
            }
            Wire::PortDetected { port, process, .. } => {
                self.ports.retain(|p| p.0 != port);
                self.ports.push((port, process.unwrap_or_default()));
                Effects::one(Effect::Redraw)
            }
            Wire::SettingsChanged { project, values } => {
                let mut effects = redraw(self.settings_changed(project.as_deref(), &values));
                // Another window or an agent changed one.
                if self.set.has_prefs() {
                    effects.extend(self.ask_settings(now, vec![settings::Ask::Preferences]));
                }
                // The council that was picked before comes back with the Autopilot, and only the settings say so.
                let here = self.board.clone().filter(|b| Some(b) == project.as_ref());
                if let Some(of) = here.filter(|_| values.autopilot.is_some()) {
                    effects.extend(self.ask(now, Read::Board(of)));
                }
                effects
            }
            Wire::AccountChanged => self.ask(now, Read::Projects),
            // The board's version, terminals and streams have no screen here yet; an unknown event comes from a newer Host.
            _ => Effects::none(),
        }
    }
}

/// A client that could not carry a request answers it itself, with `not_available` and no place in the Host's sequence (ADR 0087 item 2).
fn is_offline(seq: u64, error: &ProtoError) -> bool {
    seq == 0 && error.code == ErrorCode::NotAvailable
}

fn refused(seq: u64, error: ProtoError) -> LoadError {
    if is_offline(seq, &error) {
        LoadError::Offline
    } else {
        LoadError::Refused(error.message)
    }
}

pub(crate) fn decode<T: Response>(reply: Reply) -> Result<T, LoadError> {
    reply
        .into_response()
        .map_err(|e| LoadError::Unreadable(e.message))
}

pub fn step(m: &mut Model, now: f64, event: Event) -> Effects<Effect> {
    // The words of a conversation change many times a second and nothing in the lists comes from them.
    let words = matches!(
        &event,
        Event::Arrived(Envelope {
            event: Wire::ItemAppended { .. } | Wire::ItemUpdated { .. },
            ..
        })
    );
    let effects = turn(m, now, event);
    if !words {
        m.cut_by_style();
        if !effects.is_empty() {
            m.refresh();
        }
    }
    effects
}

fn turn(m: &mut Model, now: f64, event: Event) -> Effects<Effect> {
    match event {
        Event::Connect(to) => {
            let refused = matches!(m.link, Some(Link::Refused(_)));
            if to == m.connection && !m.sessions.load.is_idle() && !refused {
                return Effects::none();
            }
            m.connect(now, to)
        }
        Event::Link(link) => m.linked(now, link),
        Event::OpenHost => {
            if m.opening.is_some() || m.link != Some(Link::Absent) {
                return Effects::none();
            }
            m.opening = Some(now);
            Effects::two(Effect::OpenHost, Effect::Redraw)
        }
        Event::Open(key) => {
            if m.tab_key() == Some(key.as_str()) && m.open.is_some() {
                return Effects::none();
            }
            if m.columns.has(&key) && m.tab_key() != Some(key.as_str()) {
                return m.enter_column(now, &key);
            }
            // The page of one of its panes is what the tab shows.
            if m.open.as_ref() == Some(&key) {
                return m.leave_pane(now);
            }
            let hub = m.session(&key).is_some_and(crate::hub::is);
            m.make_way(hub);
            if m.tab_key() == Some(key.as_str()) && m.open.is_some() {
                return Effects::one(Effect::Redraw);
            }
            m.back.extend(m.open.take());
            m.forward.clear();
            m.show(now, key)
        }
        Event::Beside(key) if m.open.is_none() && m.board.is_none() => {
            turn(m, now, Event::Open(key))
        }
        Event::Beside(key) => m.open_beside(now, key),
        Event::PutAt(key, at) => m.open_at(now, key, at),
        Event::PageAt(at, under) => m.open_page(now, at, under),
        Event::About(key) => m.be_about(key),
        Event::LeavePane => m.leave_pane(now),
        Event::Column(key) if m.tab_key() == Some(&key) && m.open.is_some() => Effects::none(),
        Event::Column(key) => m.enter_column(now, &key),
        Event::CloseColumn(key) => m.close_column(&key),
        Event::OnlyColumn => m.only_column(),
        Event::MoveColumn(right) => m.move_column(right),
        Event::BringColumns(kept) => m.bring_columns(now, kept),
        Event::Back | Event::Forward => {
            let back = matches!(event, Event::Back);
            if back && m.columns.away && m.back.is_empty() {
                m.land();
                return Effects::one(Effect::Redraw);
            }
            let (from, to) = if back {
                (&mut m.back, &mut m.forward)
            } else {
                (&mut m.forward, &mut m.back)
            };
            let Some(key) = from.pop() else {
                return Effects::none();
            };
            to.extend(m.open.clone());
            if m.columns.has(&key) && m.tab_key() != Some(key.as_str()) {
                return m.enter_column(now, &key);
            }
            m.open = None;
            m.show(now, key)
        }
        Event::Filter(filter) => {
            m.filter = filter;
            Effects::one(Effect::Redraw)
        }
        Event::Focus(to) => {
            m.focus.clone_from(&to);
            let mut effects = Effects::one(Effect::Redraw);
            let Some(project) = to else { return effects };
            effects.extend(m.ask(now, Read::Machines));
            // What is on screen stays when it is of this project; a board gives its place to the board of this one.
            if let Some(board) = &m.board {
                if *board != project {
                    effects.extend(m.show_board(now, project));
                }
                return effects;
            }
            let of =
                |s: &SessionInfo| !tree::in_chats(s) && tree::project_of(s, m.grouped()) == project;
            let here = m
                .open
                .as_deref()
                .and_then(|id| m.session(id))
                .is_some_and(of);
            let runs = |s: &&SessionInfo| writes::orchestrates(s) && s.cwd == project;
            let to = m.listed().iter().find(runs).map(|s| s.session_id.clone());
            if let Some(id) = to.filter(|_| !here) {
                effects.extend(turn(m, now, Event::Open(id)));
            }
            effects
        }
        Event::Fold(key) => m.fold(now, key),
        Event::ViewServed { view, title } => {
            m.tell_served(now, view, title);
            Effects::one(Effect::Redraw)
        }
        Event::LiveViews(views) => {
            m.live_views = views;
            Effects::one(Effect::Redraw)
        }
        Event::Reveal(id) => {
            let Some(s) = m.session(&id) else {
                return Effects::none();
            };
            let old = tree::archived(s);
            let way = tree::way_to(s, m.grouped());
            m.reveal(way);
            if old {
                m.filter = Filter::Archived;
            }
            Effects::one(Effect::Redraw)
        }
        Event::RevealProject(path) => {
            let slot = m.grouped().map(|p| {
                let layout = p.layout.as_ref();
                layout.map_or(moe_proto::Slot::Ungrouped, |l| l.slot_of(&path))
            });
            m.reveal(vec![tree::section_key(slot), tree::project_key(&path)]);
            Effects::one(Effect::Redraw)
        }
        Event::Find(words) => {
            let words = words.trim().to_string();
            if m.search.as_ref().map_or("", |s| &s.words) == words {
                return Effects::none();
            }
            // What was found for other words is not shown under these.
            m.search = (words.chars().count() >= LETTERS).then(|| Search {
                words,
                at: Some(now + SEARCH_AFTER),
                hits: Fetch::default(),
                code: m.of_code().map(|of| (of, Fetch::default())),
            });
            Effects::one(Effect::Redraw)
        }
        Event::LookInMap(words, kind) => {
            m.sheets.look(words, kind, now + SEARCH_AFTER);
            Effects::none()
        }
        Event::FindHere(words) => {
            let words = words.trim().to_string();
            if m.found.as_ref().map_or("", |f| &f.words) == words {
                return Effects::none();
            }
            m.seek = None;
            m.found = (!words.is_empty()).then(|| Found {
                words,
                at: Some(now + SEARCH_AFTER),
                hits: Fetch::default(),
                place: 0,
            });
            Effects::one(Effect::Redraw)
        }
        Event::Step(forward) => {
            let Some(f) = &mut m.found else {
                return Effects::none();
            };
            let all = f.all().len();
            if all == 0 {
                // It may have been said since.
                f.at = Some(now);
                return Effects::one(Effect::Redraw);
            }
            f.place = (f.place + if forward { 1 } else { all - 1 }) % all;
            m.seek_found();
            Effects::one(Effect::Redraw)
        }
        Event::Copy(at) => match m.open.clone() {
            Some(key) if !m.cut_off() => m.ask(now, Read::Details(key, at)),
            _ => Effects::none(),
        },
        Event::Seek(at) => {
            m.seek = Some(at);
            Effects::one(Effect::Redraw)
        }
        Event::Output(run) => {
            (m.output, m.output_at) = (None, None);
            let (Some(run), Some(key)) = (run, m.open.clone()) else {
                return Effects::one(Effect::Redraw);
            };
            m.output = Some((run.clone(), Fetch::default()));
            m.ask(now, Read::Output(key, run))
        }
        Event::Show(picture) => {
            if !m.pictures.get(&picture).is_none_or(Load::is_idle) || m.cut_off() {
                return Effects::none();
            }
            let open = m.conversation();
            let shown = open.and_then(|(key, f)| Some((key, f.load.shown()?)));
            let here = shown.and_then(|(key, c)| {
                let mut all = c.pictures(key, &(0..c.rows().len()));
                all.find(|(p, _)| *p == picture)?.1
            });
            match here {
                Some(img) => {
                    m.pictures.insert(picture.clone(), Load::Ready(img.clone()));
                    Effects::two(Effect::Decode(picture, img), Effect::Redraw)
                }
                None => m.ask(now, Read::Picture(picture)),
            }
        }
        Event::View(view) => {
            m.view = view;
            for c in m
                .conversations
                .values_mut()
                .filter_map(|f| f.load.shown_mut())
            {
                c.show_scripts(view == TranscriptView::Scripts);
            }
            Effects::one(Effect::Redraw)
        }
        Event::Did(what) => {
            m.tell(0, Some(now + UNDO_AFTER), what, End::Done { undo: None });
            Effects::one(Effect::Redraw)
        }
        Event::Peek(id) => {
            let out = m.digests.get(&id).and_then(Load::waiting_for);
            if out.is_some() || m.cut_off() {
                return Effects::none();
            }
            m.ask(now, Read::Digest(id))
        }
        Event::Look(project) => {
            if m.branches.contains_key(&project) || m.cut_off() {
                return Effects::none();
            }
            m.ask(now, Read::Branches(project))
        }
        Event::Failed(what, why) => {
            let error = ProtoError::new(ErrorCode::Internal, why);
            m.tell(0, None, what, End::Refused(error));
            Effects::one(Effect::Redraw)
        }
        Event::Downloaded(name, done) => {
            let until = done.then_some(now + UNDO_AFTER);
            m.tell(0, until, writes::DOWNLOAD, End::Downloaded { name, done });
            Effects::one(Effect::Redraw)
        }
        Event::Github(project) => {
            m.forget_github();
            m.ask(now, Read::Github(project))
        }
        Event::Board(project) => {
            if m.board.as_ref() == Some(&project) {
                return Effects::none();
            }
            m.show_board(now, project)
        }
        Event::Card(None) => {
            m.card = None;
            Effects::one(Effect::Redraw)
        }
        Event::Card(Some(id)) => {
            m.card = Some(OpenCard::new(id));
            m.ask_card(now, id)
        }
        Event::IssueParts(on) => {
            m.issue_parts = on;
            let mut effects = Effects::one(Effect::Redraw);
            if let Some(id) = m.card.as_ref().map(|c| c.id) {
                effects.extend(m.ask_review(now, id));
            }
            effects
        }
        Event::CardFile(path) => match (m.card.as_mut(), path) {
            (Some(c), Some(path)) => {
                let id = c.id;
                c.pr.diff_of(&path);
                m.ask(now, Read::CardDiff(id, path))
            }
            (Some(c), None) => {
                c.pr.diff = None;
                Effects::one(Effect::Redraw)
            }
            (None, _) => Effects::none(),
        },
        Event::TestLog(of) => match (m.card.as_mut(), of) {
            (Some(c), Some((round, test))) => {
                let id = c.id;
                c.pr.log_of(round, &test);
                m.ask(now, Read::TestLog(id, round, test))
            }
            (Some(c), None) => {
                c.pr.log = None;
                Effects::one(Effect::Redraw)
            }
            (None, _) => Effects::none(),
        },
        Event::Submit(later) => m.submit(now, later),
        Event::Say(message) => m.say(now, message),
        Event::Create => m.show_create(),
        Event::CreateIn(parent) => m.create_in(now, parent),
        Event::EditIdea => {
            m.create.plan = Fetch::default();
            Effects::one(Effect::Redraw)
        }
        Event::Halt => m.halt(now),
        Event::Reply(with) => m.reply(now, with),
        Event::Places => {
            let mut effects = m.look_at_places(now, true);
            // Who works there is told of before the place changes.
            effects.extend(m.ask(now, Read::Machines));
            effects
        }
        Event::Context => {
            m.look_at_queue(now);
            Effects::none()
        }
        Event::Write(command) => m.write(now, command, true),
        Event::Undo(id) => {
            let Some(at) = m.notices.iter().position(|n| n.id == id) else {
                return Effects::none();
            };
            match m.notices.remove(at).end {
                End::Done { undo: Some(undo) } => m.write(now, undo, false),
                _ => Effects::one(Effect::Redraw),
            }
        }
        Event::Dismiss(id) => {
            m.notices.retain(|n| n.id != id);
            // It leaves from under the pointer, which then says nothing.
            m.held = false;
            Effects::one(Effect::Redraw)
        }
        Event::Hold(held) => {
            m.held = held;
            if !held {
                for until in m.notices.iter_mut().filter_map(|n| n.until.as_mut()) {
                    *until = until.max(now + UNDO_AFTER);
                }
            }
            Effects::none()
        }
        Event::Mark(mark) => {
            if let Some(key) = m.open.clone() {
                let marks = m.marks.entry(key).or_default();
                if !marks.remove(&mark) {
                    marks.insert(mark);
                }
            }
            Effects::one(Effect::Redraw)
        }
        Event::Again(Read::Sessions) => m.ask_lists(now),
        Event::Again(read) => m.ask(now, read),
        Event::Sent { id, read, attempt } => {
            m.asked.insert(id, Asked::Read(read, attempt));
            Effects::none()
        }
        Event::Wrote { id, write } => {
            m.asked.insert(id, Asked::Write(write));
            Effects::none()
        }
        Event::Uploads { id, write } => {
            m.asked.insert(id, Asked::Upload(write));
            Effects::none()
        }
        Event::Arrived(env) => m.arrived(now, env),
        Event::Leave => {
            m.aside = true;
            // The pointer is not on a notice of it any more, as far as anybody tells it.
            m.held = false;
            // The page it made known is not one of the machine in use.
            m.notices.retain(|n| !matches!(n.end, End::Served { .. }));
            Effects::one(Effect::Redraw)
        }
        Event::TakeUp => m.take_up(now),
        Event::Tick if m.aside => m.tick_aside(now),
        Event::Tick => {
            let open = m.tick_talk(now);
            let gave_up = m
                .opening
                .is_some_and(|since| now >= since + OPEN_AGAIN_AFTER);
            if gave_up {
                m.opening = None;
            }
            let mut changed = m.sessions.tick(now) | m.projects.tick(now) | open | gave_up;
            changed |= m.told.tick(now);
            for f in m.branches.values_mut() {
                changed |= f.tick(now);
            }
            changed |= m.boxes.names.as_mut().is_some_and(|n| n.tick(now));
            changed |= m.boxes.map.as_mut().is_some_and(|f| f.1.tick(now));
            changed |= m.github.tick(now) | m.dry_run.tick(now);
            changed |= m.cards.tick(now) && m.board.is_some();
            changed |= m.tick_page(now);
            let (moved, again) = m.set.tick(now, !m.cut_off());
            changed |= moved;
            changed |= m.chat.bots.tick(now) | m.create.plan.tick(now) | m.create.setup.tick(now);
            changed |= m.chat.members.as_mut().is_some_and(|g| g.1.tick(now));
            changed |= m.tick_writes(now);
            let mut words = None;
            if let Some(s) = &mut m.search {
                changed |= s.hits.tick(now);
                words = s.at.filter(|at| now >= *at).map(|_| s.words.clone());
            }
            changed |= m.tick_beside(now);
            for (key, f) in &mut m.conversations {
                let folded = f.load.shown_mut().is_some_and(|c| c.tick(now));
                changed |= folded && (m.open.as_ref() == Some(key) || m.asides.contains_key(key));
            }
            let due = m.clock(now);
            changed |= due;
            let (moved, asked) = m.tick_columns(now);
            changed |= moved;
            let machines = due && m.focused().is_some();
            let mut effects = asked;
            effects.extend(m.ask_for_seen(now));
            effects.extend(m.ask_for_panes(now));
            effects.extend(m.look_beside(now));
            // The conversation may have opened before the projects were known.
            effects.extend(m.look_at_places(now, false));
            effects.extend(m.look_for_names(now));
            effects.extend(m.look_at_attached(now));
            effects.extend(m.ask_group(now));
            effects.extend(m.look_for_views(now));
            effects.extend(m.see_hub(now));
            effects.extend(m.ask_setup(now));
            effects.extend(m.ask_progress(now));
            effects.extend(m.ask_peers(now));
            if machines {
                effects.extend(m.ask(now, Read::Machines));
            }
            if let Some(read) = m.sheets.map_again(now).filter(|_| !m.cut_off()) {
                effects.extend(m.ask(now, read));
            }
            if let Some(words) = words {
                let code = m.search.as_ref().and_then(|s| s.code.as_ref());
                if let Some(of) = code.map(|c| c.0.clone()) {
                    effects.extend(m.ask(now, Read::Symbols(of, words.clone())));
                }
                effects.extend(m.ask(now, Read::Search(words)));
            }
            for ask in again {
                effects.extend(m.ask(now, Read::Settings(ask)));
            }
            if changed {
                effects.push(Effect::Redraw);
            }
            effects
        }
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "talk_tests.rs"]
mod talk_tests;
