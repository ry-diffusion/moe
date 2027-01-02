//! Everything a person can do in this window, once. The menus, the buttons, the search, the shortcuts and the help are read from [`ACTIONS`];
//! none of them has words or a shortcut of its own. A new action is one entry here and its two messages, `act-<id>` and `act-<id>-help`, in each
//! language; `tests/it/actions.rs` refuses one without words, with a shortcut already taken, or that is not where its `path` says.

use moe_core::say::TranscriptView;
use moe_core::tiles::{Pane, Placement};
use moe_i18n::I18n;
use moe_kit::{PANE_SHARE, icons};
use moe_proto::client::Link;
use moe_proto::{BoardSettings, Command, Lane, SessionInfo};
use rune::{Icon, KeyPlatform, Keybind, Tx};
use rune_kit::search::Fold;

use crate::acts;
use crate::app::{State, Surface};
use crate::artifacts;
use crate::attach;
use crate::board::{self, Section};
use crate::cards::Card;
use crate::changes;
use crate::columns;
use crate::machines;
use crate::model::{Event, Read};
use crate::panel;
use crate::project;
use crate::session;
use crate::settings::{Page, form};
use crate::sheets;
use crate::tasks;
use crate::term;
use crate::tree::{Filter, Row, archived, project_of, running, step_to};
use crate::view::talk_key;
use crate::writes::{self, End};
use crate::{create, group};

/// Another computer for a conversation. Nothing says it while the switch of moves is off.
pub const MOVE_TO: &str = "session-move-to";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Sessions,
    /// What is done to a session: the menu of a row and the one of the open conversation have the same.
    Session,
    /// What is done to a project or a group: the ⋯ of its row and a right click on it have the same.
    Project,
    /// The board, and what is done to a card: its ⋯, a right click on it and the open card have the same.
    Board,
    Conversation,
    /// The panes beside the conversation.
    Panel,
    Connection,
    Window,
}

impl Group {
    pub const ALL: [Group; 8] = [
        Group::Sessions,
        Group::Session,
        Group::Project,
        Group::Board,
        Group::Conversation,
        Group::Panel,
        Group::Connection,
        Group::Window,
    ];

    pub fn name(self, i: &I18n) -> String {
        i.t(match self {
            Group::Sessions => "ui-sessions",
            Group::Session => "act-group-session",
            Group::Project => "act-group-project",
            Group::Board => "act-group-board",
            Group::Conversation => "act-group-conversation",
            Group::Panel => "act-group-panel",
            Group::Connection => "act-group-connection",
            Group::Window => "act-group-window",
        })
    }
}

/// Something an action needs, and the message that says it is missing.
pub struct Need {
    met: fn(&State) -> bool,
    pub why: &'static str,
    /// While it is missing the action is still in its menu, dimmed and with the reason. Otherwise the menu leaves it out.
    shown: bool,
}

const LISTED: Need = Need {
    met: |s| !s.model.listed().is_empty(),
    why: "act-no-session",
    shown: false,
};
const GROUP_CHAT: Need = Need {
    met: |s| {
        let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
        open.is_some_and(crate::view::is_group)
    },
    why: "act-no-group-chat",
    shown: false,
};
const HUB_THERE: Need = Need {
    met: |s| crate::hub::mark(s).is_some(),
    why: "act-no-session",
    shown: false,
};
const IN_ACCOUNT: Need = Need {
    met: |s| account(s).is_some(),
    why: "act-no-account",
    shown: false,
};
const NO_ACCOUNT: Need = Need {
    met: |s| account(s).is_none(),
    why: "act-has-account",
    shown: false,
};
/// Only who is at the computer puts it in an account and takes it out.
const AT_IT: Need = Need {
    met: |s| s.model.local,
    why: "act-account-not-here",
    shown: false,
};
const HUB: Need = Need {
    met: crate::hub::is_open,
    why: "act-no-group-chat",
    shown: false,
};
// A bot is called about the project on screen; a new conversation about none is not started any more (ADR 0198).
const PROJECT_TALK: Need = Need {
    met: |s| group::place(s).is_some(),
    why: "act-no-project",
    shown: false,
};
const CONVERSATION: Need = Need {
    met: |s| s.model.open.is_some(),
    why: "act-no-conversation",
    shown: false,
};
/// A conversation, or a file of the code, has words to look for.
const CAN_SAVE: Need = Need {
    met: crate::code::can_save,
    why: "act-no-unsaved",
    shown: false,
};
const HAS_WORDS: Need = Need {
    met: |s| s.model.open.is_some() || crate::code::has_text(s),
    why: "act-no-conversation",
    shown: false,
};
const PROJECT: Need = Need {
    met: |s| project(s).is_some(),
    why: "act-no-project",
    shown: true,
};
const OVERVIEW: Need = Need {
    met: |s| crate::overview::here(s).is_some(),
    why: "act-no-overview",
    shown: false,
};
const GITHUB_HERE: Need = Need {
    met: |s| s.model.local,
    why: "act-github-not-here",
    shown: true,
};
const BEFORE: Need = Need {
    met: |s| {
        !s.model.back.is_empty()
            || s.model.columns.away
            || s.crosses(true)
            || s.inbox
            || s.home
            || s.views.page
            || s.files.shelf.is_some()
            || panel::page(s).is_some()
            || board::page(s).is_some()
    },
    why: "act-no-back",
    shown: false,
};
const AFTER: Need = Need {
    met: |s| !s.model.forward.is_empty() || s.crosses(false),
    why: "act-no-forward",
    shown: false,
};
const HERE: Need = Need {
    met: |s| s.model.local,
    why: "act-not-here",
    shown: false,
};
const CAN_FOLD: Need = Need {
    met: |s| row(s).is_some_and(|r| r.folded().is_some()),
    why: "act-no-fold",
    shown: false,
};
const CAN_GO_UP: Need = Need {
    met: |s| moved(s, false).is_some(),
    why: "act-no-up",
    shown: false,
};
const CAN_GO_DOWN: Need = Need {
    met: |s| moved(s, true).is_some(),
    why: "act-no-down",
    shown: false,
};
const DONE: Need = Need {
    met: |s| last_done(s).is_some(),
    why: "act-nothing-done",
    shown: false,
};
const AWAY: Need = Need {
    met: |s| !s.at_end,
    why: "act-at-end",
    shown: false,
};
const REFUSED: Need = Need {
    met: |s| matches!(s.model.link, Some(Link::Refused(_))),
    why: "act-not-refused",
    shown: false,
};
const NOT_OPENING: Need = Need {
    met: |s| s.model.opening.is_none(),
    why: "ui-opening-moe",
    shown: false,
};
const CLOSED_HOST: Need = Need {
    met: |s| {
        let host = s.connections.get(s.model.connection);
        s.model.link == Some(Link::Absent) && host.is_some_and(|c| c.open_host.is_some())
    },
    why: "act-not-closed",
    shown: false,
};

const NOT_STARTING: Need = Need {
    met: |s| {
        let new = |p: &crate::writes::Pending| matches!(p.command, Command::NewSession { .. });
        !s.model.pending.iter().any(new)
    },
    why: "act-starting",
    shown: true,
};
const ABOUT: Need = Need {
    met: |s| !session::subject(s).is_empty(),
    why: "act-no-conversation",
    shown: false,
};
const ONE: Need = Need {
    met: |s| session::subject(s).len() < 2,
    why: "act-only-one",
    shown: false,
};
const CHAT: Need = Need {
    met: |s| {
        let role = |i: &SessionInfo| i.place.as_ref().is_some_and(|p| p.role == "chat");
        session::subject(s).iter().all(|i| role(i))
    },
    why: "why-not-a-chat",
    shown: false,
};
/// Another computer has the same project, and conversations may move.
const ELSEWHERE: Need = Need {
    met: |s| !around(s).is_empty(),
    why: "act-one-machine",
    shown: false,
};
const ONE_IS_ON: Need = Need {
    met: |s| {
        let off = Some(crate::moving::Barred::Away);
        around(s).iter().any(|p| p.barred != off)
    },
    why: "act-move-off",
    shown: true,
};
const ONE_LETS: Need = Need {
    met: |s| around(s).iter().any(|p| p.barred.is_none()),
    why: "act-move-barred",
    shown: true,
};

fn around(s: &State) -> Vec<crate::moving::Place> {
    let one = session::one(s);
    one.map_or_else(Vec::new, |id| crate::moving::around_of(s, s.in_use(), &id))
}

const AT_WORK: Need = Need {
    met: |s| session::subject(s).iter().any(|i| running(i)),
    why: "act-not-working",
    shown: false,
};
const IN_LIST: Need = Need {
    met: |s| session::subject(s).iter().any(|i| !archived(i)),
    why: "act-archived",
    shown: false,
};
const ARCHIVED: Need = Need {
    met: |s| session::subject(s).iter().all(|i| archived(i)),
    why: "act-not-archived",
    shown: false,
};
const PICKED: Need = Need {
    met: |s| !session::picked(s).is_empty(),
    why: "act-no-selection",
    shown: false,
};
/// It changes this computer, so it can be asked only from here.
const THIS_COMPUTER: Need = Need {
    met: |s| s.model.local,
    why: "act-only-here",
    shown: true,
};

const ON_PROJECT: Need = Need {
    met: |s| project::project(s).is_some(),
    why: "act-no-listed",
    shown: false,
};
const ON_MORE: Need = Need {
    met: |s| {
        let of = project::project(s);
        of.is_some_and(|p| !crate::twins::places(s, s.in_use(), &p).is_empty())
    },
    why: "act-one-machine",
    shown: false,
};
const GROUP: Need = Need {
    met: |s| project::group(s).is_some(),
    why: "act-no-group",
    shown: false,
};
const GROUP_UP: Need = Need {
    met: |s| project::can_go(s, false),
    why: "act-first-group",
    shown: false,
};
const GROUP_DOWN: Need = Need {
    met: |s| project::can_go(s, true),
    why: "act-last-group",
    shown: false,
};
const ORCHESTRATED: Need = Need {
    met: |s| project::project(s).is_some_and(|p| project::orchestrator(s, &p).is_some()),
    why: "act-no-orchestrator",
    shown: false,
};

const BOARD: Need = Need {
    met: |s| s.model.board.is_some(),
    why: "act-no-board",
    shown: false,
};
const CARD: Need = Need {
    met: |s| board::card(s).is_some(),
    why: "act-no-card",
    shown: false,
};
const CARD_SESSION: Need = Need {
    met: |s| board::session(s).is_some(),
    why: "act-card-no-session",
    shown: false,
};

/// Of a card: whether it can be done to the one the action is about.
macro_rules! card_need {
    ($name:ident, $why:literal, $met:expr) => {
        const $name: Need = Need {
            met: |s| {
                let met: fn(&State, &Card) -> bool = $met;
                board::card(s).is_some_and(|c| met(s, c))
            },
            why: $why,
            shown: false,
        };
    };
}
card_need!(CARD_APPROVED, "why-card-draft", |_, c| !c.draft);
card_need!(CARD_STARTS, "act-card-no-start", board::starts);
card_need!(CARD_HELD, "act-card-not-held", |s, c| machines::holds(s, c)
    .is_some());
card_need!(CARD_READY, "act-card-not-ready", board::integrates);
card_need!(CARD_RETRIES, "act-card-no-retry", board::retries);
card_need!(CARD_REVIEWED, "act-card-no-review", crate::pr::reviewable);
card_need!(
    CARD_LACKS_REVIEW,
    "act-card-no-approve",
    crate::pr::approvable
);
card_need!(CARD_STOPS, "why-card-no-worker", |_, c| board::stops(c));
card_need!(CARD_WAITS, "act-card-accepted", |_, c| board::waits_accept(
    c
));
card_need!(CARD_OPEN, "act-card-done", |_, c| c.lane != Lane::Done);
card_need!(CARD_ALONE, "why-card-bundled", |s, c| !board::is_inside(
    s, c
));
card_need!(CARD_IN_LINE, "act-card-not-in-line", |_, c| c
    .queue_place
    .is_some_and(|n| n > 1));
card_need!(CARD_INBOX, "act-card-not-inbox", |_, c| c.lane
    == Lane::Inbox
    && c.person.is_none());
card_need!(CARD_ISSUE, "act-card-no-issue", |_, c| c.issue.is_some());
card_need!(CARD_JOINS, "act-card-no-join", |_, c| board::joins(c));
card_need!(CARD_TAKES, "act-card-no-bundle", |_, c| c.bundle
    && c.lane == Lane::Inbox);
card_need!(CARD_MEMBER, "act-card-no-member", board::is_inside);
card_need!(CARD_STEP, "act-card-no-step", |s, c| board::steps(s, c)
    .is_some());
const STEP_UP: Need = Need {
    met: |s| step(s).is_some_and(|(_, at)| at > 0),
    why: "act-card-step-first",
    shown: true,
};
const STEP_DOWN: Need = Need {
    met: |s| step(s).is_some_and(|(of, at)| at + 1 < of),
    why: "act-card-step-last",
    shown: true,
};
card_need!(CARD_FRAMED, "why-no-design", |_, c| !c.frames.is_empty());
const CARDS_PICKED: Need = Need {
    met: |s| !board::picked(s).is_empty(),
    why: "act-card-none-picked",
    shown: true,
};
const CARDS_FIT: Need = Need {
    met: board::fits,
    why: "act-card-bundle-full",
    shown: true,
};
const QUEUE_ON: Need = Need {
    met: |s| s.model.board_settings().is_none_or(|b| b.queue),
    why: "why-queue-off",
    shown: true,
};
const SETTINGS: Need = Need {
    met: |s| s.model.settings.shown().is_some(),
    why: "act-no-settings",
    shown: true,
};
const AUTOPILOT_ON: Need = Need {
    met: |s| is(s, |b| b.autopilot),
    why: "fsd-toast-needs-autopilot",
    shown: true,
};
const BOARD_ORCHESTRATED: Need = Need {
    met: |s| {
        let board = s.model.board.as_deref();
        board.is_some_and(|p| project::orchestrator(s, p).is_some())
    },
    why: "act-no-orchestrator",
    shown: true,
};

/// Its words are on screen, so there is a beside.
const TALK: Need = Need {
    met: |s| s.model.open.is_some() && s.model.board.is_none(),
    why: "act-no-conversation",
    shown: false,
};
const SIDE: Need = Need {
    met: |s| panel::layout(s).is_some_and(|l| !l.side_panes().is_empty()),
    why: "act-no-panel",
    shown: false,
};
const PANEL: Need = Need {
    met: |s| panel::subject(s).is_some(),
    why: "act-no-panel",
    shown: false,
};
const TERMINAL: Need = Need {
    met: |s| panel::is_visible(s, Pane::Terminal) && s.model.panes.tab().is_some(),
    why: "act-no-terminal",
    shown: false,
};
const TERM_WORDS: Need = Need {
    met: |s| term::text(s).is_some(),
    why: "act-no-term-words",
    shown: false,
};
const CHANGES: Need = Need {
    met: |s| panel::is_visible(s, Pane::Changes) && changes::shown(s).is_some(),
    why: "act-no-changes-pane",
    shown: false,
};
const CHANGED: Need = Need {
    met: |s| !changes::files(s).is_empty(),
    why: "changes-none",
    shown: false,
};
const GIT_FREE: Need = Need {
    met: |s| !changes::busy(s),
    why: "act-changes-busy",
    shown: false,
};
const ON_BRANCH: Need = Need {
    met: |s| changes::shown(s).is_some_and(|c| !c.branch.is_empty()),
    why: "act-no-git-branch",
    shown: false,
};
const HAS_SITE: Need = Need {
    met: |s| changes::shown(s).is_some_and(|c| c.site.is_some()),
    why: "act-no-git-site",
    shown: false,
};
const DIFF: Need = Need {
    met: |s| s.model.panes.diff.shown().is_some(),
    why: "act-no-diff",
    shown: false,
};
const BLAST: Need = Need {
    met: |s| s.model.panes.blast_open && s.model.panes.blast.shown().is_some(),
    why: "act-no-blast",
    shown: false,
};
const PROJECT_TASKS: Need = Need {
    met: |s| panel::is_visible(s, Pane::Tasks) && s.model.panes.tasks.shown().is_some(),
    why: "act-no-project-tasks",
    shown: false,
};
/// What only the person at the computer of Moe changes.
const ONLY_HERE: Need = Need {
    met: |s| s.model.local,
    why: "act-only-here",
    shown: true,
};
const PANELS: Need = Need {
    met: |s| panel::layout(s).is_some_and(|l| l.side_panes().len() > 1),
    why: "act-one-panel",
    shown: true,
};

const MESSAGE: Need = Need {
    met: |s| acts::message(s).is_some(),
    why: "act-no-message",
    shown: false,
};
const NOT_AT_WORK: Need = Need {
    met: |s| !s.model.running(),
    why: "why-turn-running",
    shown: true,
};
/// Another agent made it, and said what it may change.
const HAS_CONTRACT: Need = Need {
    met: |s| crate::contract::open(s).is_some(),
    why: "act-no-contract",
    shown: false,
};
/// Its agent runs since before this Moe.
const OLD_AGENT: Need = Need {
    met: |s| {
        let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
        let place = open.and_then(|i| i.place.as_ref());
        script(s).is_some() && place.is_some_and(|p| p.agent_from.is_some())
    },
    why: "act-agent-is-new",
    shown: false,
};
const SCRIPT: Need = Need {
    met: |s| script(s).is_some() && !(GROUP_CHAT.met)(s),
    why: "act-only-claude",
    shown: false,
};
const LIVE_RUN: Need = Need {
    met: |s| acts::run(s, true).is_some(),
    why: "act-no-live-run",
    shown: false,
};
const RUN: Need = Need {
    met: |s| acts::run(s, false).is_some(),
    why: "act-no-run",
    shown: false,
};
const PLAN: Need = Need {
    met: |s| !acts::steps(s).is_empty() || !acts::chapters(s).is_empty(),
    why: "act-no-plan",
    shown: true,
};
const ARTIFACT: Need = Need {
    met: |s| acts::artifact(s).is_some(),
    why: "act-no-artifact",
    shown: false,
};
const ARTIFACTS: Need = Need {
    met: |s| !artifacts::all(s).is_empty(),
    why: "art-none",
    shown: true,
};
const PICTURE: Need = Need {
    met: |s| acts::picture(s).is_some(),
    why: "act-no-picture",
    shown: false,
};
/// Its bytes are here too.
const PICTURE_READ: Need = Need {
    met: |s| acts::bytes(s).is_some(),
    why: "act-picture-waits",
    shown: true,
};
const FILE: Need = Need {
    met: |s| !acts::files(s).is_empty(),
    why: "act-no-file",
    shown: false,
};
const WATCH: Need = Need {
    met: |s| acts::watch(s).is_some(),
    why: "act-no-watch",
    shown: false,
};

/// How many steps the plan of the card has, and the place of this one.
fn step(s: &State) -> Option<(usize, usize)> {
    let (_, all, at) = board::steps(s, board::card(s)?)?;
    Some((all.len(), at))
}

/// Whether this setting of the board is on.
fn is(s: &State, on: fn(&BoardSettings) -> bool) -> bool {
    s.model.board_settings().is_some_and(|b| on(&b))
}

/// The project of the open conversation, when it is one of the Host's.
fn project(s: &State) -> Option<String> {
    let all = s.model.grouped()?;
    let path = project_of(s.model.session(s.model.open.as_deref()?)?, Some(all));
    all.projects.contains(&path).then_some(path)
}

/// The row the keyboard was on last, while it is in the list.
fn row(s: &State) -> Option<&Row> {
    let key = s.at_row.as_ref()?;
    s.model.rows.iter().find(|r| r.key() == *key)
}

fn moved(s: &State, down: bool) -> Option<Command> {
    let key = s.at_row.as_ref()?;
    step_to(&s.model.rows, s.model.listed(), key, down)
}

fn last_done(s: &State) -> Option<u64> {
    let done = |n: &&crate::writes::Notice| matches!(n.end, End::Done { undo: Some(_) });
    s.model.notices.iter().find(done).map(|n| n.id)
}

/// Puts the pane the action is about there.
fn place(s: &mut State, to: Placement) {
    if let Some(pane) = panel::subject(s) {
        panel::place(s, pane, to);
    }
}

/// The row goes, and stays in sight and under the keyboard.
fn go(s: &mut State, tx: &mut Tx, down: bool) {
    if let Some(cmd) = moved(s, down) {
        if let Command::EditSidebar { edit } = &cmd {
            project::follow(s, edit);
        }
        s.send(tx.clock(), Event::Write(cmd));
    }
    if let Some(key) = &s.at_row {
        tx.scroll_into_view(key.clone());
        tx.focus(key.clone(), true);
    }
}

/// Whether `script` is the only tool of the open conversation; `None` when its engine has none.
fn script(s: &State) -> Option<bool> {
    s.model.offers()?.script
}

/// Whose account the Host's computer is in.
fn account(s: &State) -> Option<&moe_proto::AccountOf> {
    s.model.grouped()?.account.as_ref()
}

fn look_for(s: &mut State, tx: &mut Tx, only_sessions: bool) {
    s.query.replace_text("");
    s.send(tx.clock(), Event::Find(String::new()));
    s.pointed = None;
    s.only_sessions = only_sessions;
    s.surface = Some(Surface::Search);
}

pub struct Action {
    pub id: &'static str,
    pub group: Group,
    /// As [`Keybind::new`] reads it: `mod` is Cmd on a Mac and Ctrl elsewhere. Empty: no shortcut.
    pub keys: &'static str,
    /// The keys of what is clicked to get there, at most two. With two, the first opens a menu, and the action is in it because it says so here.
    /// Of a menu that each row has, and of a button that each item of a conversation has, this is the start of the key: `project-more-<folder>`,
    /// `group-more-<place>`, `message-fork-<item>`.
    pub path: &'static [&'static str],
    pub needs: &'static [Need],
    /// For a choice: whether it is the one in use.
    pub on: Option<fn(&State) -> bool>,
    /// The part of its menu it is in. There is a line between two parts.
    pub part: u8,
    run: fn(&mut State, &mut Tx),
}

impl Action {
    /// What is before its name in a menu: the same as at the place it goes to, where that has one.
    pub fn icon(&self) -> Option<&'static Icon> {
        if let Some(pane) = crate::panel::icon_of(self.id) {
            return Some(pane);
        }
        Some(match self.id {
            "filter-all" => &icons::COLUMNS,
            "filter-waiting" | "card-urgent" => &icons::WARNING_CIRCLE,
            "filter-running" | "host-open" => &icons::PLAY,
            "filter-idle" => &icons::CLOCK,
            "filter-archived" | "session-archive" => &icons::ARCHIVE,
            "hub-open" | "session-new" | "card-session" | "detail-normal" => &icons::CHAT_CIRCLE,
            "hub-old-chats" => &icons::CLOCK_COUNTER_CLOCKWISE,
            "row-fold" => &icons::CARET_DOWN,
            "row-up" | "group-up" | "card-last" => &icons::ARROW_UP,
            "row-down" | "group-down" | "card-next" | "conversation-latest" => &icons::ARROW_DOWN,
            "sessions-reload" | "conversation-reload" | "connection-retry" | "card-retry" => {
                &icons::ARROW_CLOCKWISE
            }
            "chat-bot" => &icons::ROBOT,
            "session-rename" | "project-edit" | "group-rename" | "card-edit" => {
                &icons::PENCIL_SIMPLE
            }
            "session-fork" => &icons::GIT_FORK,
            "session-copy" => &icons::COPY_SIMPLE,
            "session-orchestrator" | "project-orchestrator" => &icons::TREE_STRUCTURE,
            "session-stop" | "project-stop" | "card-stop" => &icons::STOP,
            "session-select" | "card-pick" => &icons::CHECK_CIRCLE,
            "session-unarchive" | "undo" => &icons::ARROW_COUNTER_CLOCKWISE,
            "session-delete" | "group-delete" => &icons::TRASH,
            "project-new" => &icons::FOLDER_PLUS,
            "create-app" | "detail-thinking" => &icons::LIGHTBULB,
            "project-add" | "folder-files" => &icons::FOLDER_SIMPLE,
            "group-new" | "project-move" => &icons::FOLDERS,
            "project-runs-on" | MOVE_TO => &icons::LAPTOP,
            "project-branch" => &icons::GIT_BRANCH,
            "project-migrate" | "card-move" => &icons::ARROWS_LEFT_RIGHT,
            "project-remove" => &icons::X,
            "card-decide" => &icons::BOOKMARK_SIMPLE,
            "card-public" | "views" => &icons::GLOBE_SIMPLE,
            "column-left" => &icons::CARET_LEFT,
            "column-right" => &icons::CARET_RIGHT,
            "column-move-left" | "column-move-right" => &icons::ARROWS_LEFT_RIGHT,
            "column-hidden" => &icons::EYE,
            "column-only" => &icons::ARROWS_OUT,
            "column-even"
            | "card-compare"
            | "panel-tile"
            | "session-beside"
            | "project-beside"
            | "card-beside"
            | "card-tab"
            | "panel-terminal-beside"
            | "panel-changes-beside"
            | "panel-tasks-beside" => &icons::COLUMNS,
            "card-design-seen" | "overview" => &icons::EYE,
            "card-bundle" => &icons::PACKAGE,
            "card-join" => &icons::GIT_MERGE,
            "tab-new" => &icons::PLUS,
            "tab-back" => &icons::ARROW_COUNTER_CLOCKWISE,
            "card-take-out" | "card-step-out" | "panel-popup" => &icons::ARROW_SQUARE_OUT,
            "card-step-up" => &icons::CARET_UP,
            "card-step-down" => &icons::CARET_DOWN,
            "card-accept" | "card-approve" => &icons::CHECK,
            "card-ask-change" => &icons::CHAT_CIRCLE,
            "card-refuse" => &icons::X,
            "issue-parts" => &icons::COLUMNS,
            "conversation-summary" => &icons::FILE_TEXT,
            "conversation-github" => &icons::GITHUB_LOGO,
            "conversation-script" => &icons::CODE,
            "conversation-renew" => &icons::ARROW_CLOCKWISE,
            "conversation-contract" => &icons::SHIELD,
            "panel-hide" => &icons::MINUS,
            "panel-dock" => &icons::SIDEBAR_RIGHT,
            "panel-split" => &icons::PLUS,
            "detail-verbose" => &icons::LIST_CHECKS,
            "folder-terminal" => &icons::TERMINAL_WINDOW,
            "folder-zed" | "folder-code" | "folder-cursor" | "detail-scripts" => &icons::CODE,
            "notices" => &icons::BELL,
            "settings" => &icons::GEAR_SIX,
            "devices" => &icons::DEVICE_MOBILE,
            "help" => &icons::QUESTION,
            "welcome" => &icons::PLAY,
            "account-page" | "account-join" => &icons::USER,
            "account-leave" => &icons::SIGN_OUT,
            _ => return None,
        })
    }
}

const fn act(
    id: &'static str,
    group: Group,
    keys: &'static str,
    path: &'static [&'static str],
    needs: &'static [Need],
    run: fn(&mut State, &mut Tx),
) -> Action {
    Action {
        id,
        group,
        keys,
        path,
        needs,
        on: None,
        part: 0,
        run,
    }
}

impl Action {
    const fn on(mut self, on: fn(&State) -> bool) -> Self {
        self.on = Some(on);
        self
    }

    const fn part(mut self, part: u8) -> Self {
        self.part = part;
        self
    }

    pub fn name(&self, i: &I18n) -> String {
        i.t(&format!("act-{}", self.id))
    }

    pub fn help(&self, i: &I18n) -> String {
        i.t(&format!("act-{}-help", self.id))
    }

    pub fn keybind(&self) -> Keybind {
        Keybind::new(self.keys)
    }

    /// The shortcut, one label for each key: `⌘` `K` or `Ctrl` `K`.
    pub fn keycaps(&self, on: KeyPlatform) -> Vec<String> {
        let keys = self.keybind();
        keys.chords_on(on)
            .first()
            .map(|c| c.keycaps_on(on))
            .unwrap_or_default()
    }

    /// Why it cannot be done now; `None` when it can.
    pub fn blocked(&self, s: &State) -> Option<String> {
        let missing = self.needs.iter().find(|n| !(n.met)(s))?;
        Some(s.i18n.t(missing.why))
    }

    /// Whether its menu has it now, even if it cannot be done.
    pub fn is_listed(&self, s: &State) -> bool {
        self.needs.iter().all(|n| n.shown || (n.met)(s))
    }

    /// It is of something the person did not turn on, so nothing says that it is there.
    pub fn is_hidden(&self, s: &State) -> bool {
        self.id == MOVE_TO && !crate::moving::is_allowed(s, s.in_use())
    }

    /// The same from the large picture, which stays open.
    pub(crate) fn press_over(&self, s: &mut State, tx: &mut Tx) {
        if self.blocked(s).is_none() {
            tracing::debug!(id = self.id, "action");
            (self.run)(s, tx);
        }
    }

    /// Does it, when it can be done. Whatever menu or dialog is open closes; asking for the one that is open only closes it.
    pub fn press(&self, s: &mut State, tx: &mut Tx) {
        if self.blocked(s).is_some() {
            return;
        }
        tracing::debug!(id = self.id, "action");
        // What it is about depends on the menu it was picked in, so that stays until it is done.
        let was = s.surface;
        (self.run)(s, tx);
        if s.surface == was {
            s.surface = None;
        }
    }
}

/// Columns are for a window wider than a phone.
const WIDE: Need = Need {
    met: |s| !s.phone.get(),
    why: "act-columns-phone",
    shown: false,
};
/// A conversation that is not the active one.
const ANOTHER: Need = Need {
    met: |s| session::one(s).is_some_and(|id| s.model.open.as_ref() != Some(&id)),
    why: "act-columns-this",
    shown: false,
};
const CLOSED_TAB: Need = Need {
    met: |s| !s.closed.is_empty(),
    why: "act-tab-none-closed",
    shown: true,
};
const COLUMNS: Need = Need {
    met: crate::tabs::has_tabs,
    why: "act-columns-none",
    shown: false,
};
const AT_LEFT: Need = Need {
    met: |s| s.model.next_to(false).is_some(),
    why: "act-columns-left",
    shown: true,
};
const AT_RIGHT: Need = Need {
    met: |s| s.model.next_to(true).is_some(),
    why: "act-columns-right",
    shown: true,
};
const HIDDEN: Need = Need {
    met: |s| columns::hidden(s) > 0,
    why: "act-columns-shown",
    shown: false,
};

/// The conversation of the orchestrator of the project whose menu is open.
fn project_talk(s: &State) -> Option<String> {
    let of = project::project(s)?;
    project::orchestrator(s, &of).map(|i| i.session_id.clone())
}

pub static ACTIONS: &[Action] = &[
    act(
        "session-beside",
        Group::Session,
        "",
        &["talk-more", "session-beside"],
        &[ANOTHER],
        |s, tx| {
            if let Some(id) = session::one(s) {
                columns::beside(s, tx, id);
            }
        },
    ),
    act(
        "session-open",
        Group::Sessions,
        "mod+o",
        &["sessions"],
        &[LISTED],
        |s, tx| look_for(s, tx, true),
    ),
    act(
        "filter-all",
        Group::Sessions,
        "",
        &["filter", "filter-all"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::All));
        },
    )
    .on(|s| s.model.filter == Filter::All),
    act(
        "filter-waiting",
        Group::Sessions,
        "",
        &["filter", "filter-waiting"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Waiting));
        },
    )
    .on(|s| s.model.filter == Filter::Waiting),
    act(
        "filter-running",
        Group::Sessions,
        "",
        &["filter", "filter-running"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Running));
        },
    )
    .on(|s| s.model.filter == Filter::Running),
    act(
        "filter-idle",
        Group::Sessions,
        "",
        &["filter", "filter-idle"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Idle));
        },
    )
    .on(|s| s.model.filter == Filter::Idle),
    act(
        "filter-archived",
        Group::Sessions,
        "",
        &["filter", "filter-archived"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Archived));
        },
    )
    .on(|s| s.model.filter == Filter::Archived),
    act(
        "hub-open",
        Group::Sessions,
        "mod+e",
        &["more", "more-hub"],
        &[HUB_THERE],
        crate::hub::open,
    ),
    act(
        "hub-old-chats",
        Group::Conversation,
        "",
        &["talk-more", "old-chats"],
        &[HUB],
        |s, _| s.surface = Some(Surface::OldChats),
    ),
    act(
        "row-fold",
        Group::Sessions,
        "",
        &["more", "more-fold"],
        &[CAN_FOLD],
        |s, tx| {
            if let Some(key) = s.at_row.clone() {
                s.send(tx.clock(), Event::Fold(key));
            }
        },
    ),
    act(
        "row-up",
        Group::Sessions,
        "alt+up",
        &["more", "more-up"],
        &[HERE, CAN_GO_UP],
        |s, tx| go(s, tx, false),
    ),
    act(
        "row-down",
        Group::Sessions,
        "alt+down",
        &["more", "more-down"],
        &[HERE, CAN_GO_DOWN],
        |s, tx| go(s, tx, true),
    ),
    act(
        "sessions-reload",
        Group::Sessions,
        "mod+r",
        &["more", "more-reload"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Again(Read::Sessions));
        },
    ),
    act(
        "session-new",
        Group::Sessions,
        "mod+n",
        &["new", "new-chat"],
        &[NOT_STARTING],
        |s, tx| session::start(s, tx, None),
    ),
    act(
        "chat-bot",
        Group::Sessions,
        "",
        &["new", "new-bot"],
        &[PROJECT_TALK],
        group::ask_bot,
    ),
    act(
        "group-members",
        Group::Conversation,
        "",
        &["group-members"],
        &[GROUP_CHAT],
        |s, _| s.bot.turned = !s.bot.turned,
    ),
    act(
        "selection-clear",
        Group::Sessions,
        "escape",
        &["bulk-clear"],
        &[PICKED],
        |s, _| s.picked.clear(),
    ),
    act(
        "session-rename",
        Group::Session,
        "f2",
        &["talk-more", "talk-rename"],
        &[ABOUT, ONE],
        session::rename,
    ),
    act(
        "session-fork",
        Group::Session,
        "",
        &["talk-more", "talk-fork"],
        &[ABOUT, ONE],
        |s, tx| session::write_one(s, tx, |session_id| Command::ForkSession { session_id }),
    ),
    act(
        "session-copy",
        Group::Session,
        "",
        &["talk-more", "talk-copy"],
        &[ABOUT, ONE],
        |s, tx| session::write_one(s, tx, |session_id| Command::ExportSession { session_id }),
    ),
    act(
        "session-orchestrator",
        Group::Session,
        "",
        &["talk-more", "talk-orchestrator"],
        &[ABOUT, ONE, CHAT],
        session::promote,
    ),
    act(
        MOVE_TO,
        Group::Session,
        "",
        &["talk-more", "talk-move-to"],
        &[ABOUT, ONE, CHAT, ELSEWHERE, ONE_IS_ON, ONE_LETS],
        |s, tx| {
            if let Some(id) = session::one(s) {
                crate::moving::ask(s, tx.clock(), id);
            }
        },
    ),
    act(
        "session-stop",
        Group::Session,
        "",
        &["talk-more", "talk-stop"],
        &[ABOUT, ONE, AT_WORK],
        |s, tx| {
            session::write_one(s, tx, |session_id| Command::Stop {
                session_id,
                end: None,
                reason: None,
                lane: None,
            })
        },
    ),
    act(
        "session-select",
        Group::Session,
        "",
        &["talk-more", "talk-select"],
        &[ABOUT, ONE],
        |s, _| {
            if let Some(id) = session::one(s) {
                session::pick(s, &id);
            }
        },
    ),
    act(
        "project-new",
        Group::Project,
        "mod+shift+n",
        &["new", "new-project"],
        &[THIS_COMPUTER],
        |s, tx| project::pick_folder(s, tx, true),
    ),
    act(
        "create-app",
        Group::Project,
        "",
        &["new", "new-idea"],
        &[THIS_COMPUTER],
        create::open,
    ),
    act(
        "project-add",
        Group::Project,
        "",
        &["new", "new-folder"],
        &[THIS_COMPUTER],
        |s, tx| project::pick_folder(s, tx, false),
    ),
    act(
        "group-new",
        Group::Project,
        "",
        &["new", "new-group"],
        &[THIS_COMPUTER],
        |s, _| project::name_group(s, true),
    )
    .part(1),
    act(
        "project-move",
        Group::Project,
        "",
        &["project-more", "project-move"],
        &[ON_PROJECT, THIS_COMPUTER],
        |s, tx| project::show(s, tx.clock(), Surface::Move),
    ),
    act(
        "project-runs-on",
        Group::Project,
        "",
        &["project-more", "project-runs-on"],
        &[ON_PROJECT, ON_MORE],
        |s, _| {
            if let Some(of) = project::project(s) {
                crate::twins::ask(s, of);
            }
        },
    ),
    act(
        "project-edit",
        Group::Project,
        "",
        &["project-more", "project-edit"],
        &[ON_PROJECT, THIS_COMPUTER],
        |s, tx| project::show(s, tx.clock(), Surface::EditProject),
    ),
    act(
        "project-branch",
        Group::Project,
        "",
        &["project-more", "project-branch"],
        &[ON_PROJECT],
        |s, tx| project::show(s, tx.clock(), Surface::Branch),
    ),
    act(
        "project-orchestrator",
        Group::Project,
        "",
        &["project-more", "project-open"],
        &[ON_PROJECT],
        |s, tx| {
            if let Some(path) = project::project(s) {
                project::open(s, tx.clock(), &path);
            }
        },
    )
    .part(1),
    act(
        "project-beside",
        Group::Project,
        "",
        &["project-more", "project-beside"],
        &[ON_PROJECT, ORCHESTRATED],
        |s, tx| {
            if let Some(id) = project_talk(s) {
                columns::beside(s, tx, id);
            }
        },
    )
    .part(1),
    act(
        "project-migrate",
        Group::Project,
        "",
        &["project-more", "project-migrate"],
        &[ON_PROJECT, THIS_COMPUTER],
        |s, tx| sheets::ask_migrate(s, tx.clock()),
    )
    .part(1),
    act(
        "project-stop",
        Group::Project,
        "",
        &["project-more", "project-stop"],
        &[ON_PROJECT, ORCHESTRATED],
        |s, tx| project::stop(s, tx.clock()),
    )
    .part(1),
    act(
        "project-remove",
        Group::Project,
        "",
        &["project-more", "project-remove"],
        &[ON_PROJECT, THIS_COMPUTER],
        |s, tx| project::show(s, tx.clock(), Surface::RemoveProject),
    )
    .part(2),
    act(
        "group-rename",
        Group::Project,
        "",
        &["group-more", "group-rename"],
        &[GROUP, THIS_COMPUTER],
        |s, _| project::name_group(s, false),
    ),
    act(
        "group-up",
        Group::Project,
        "",
        &["group-more", "group-up"],
        &[GROUP, GROUP_UP, THIS_COMPUTER],
        |s, tx| project::move_group(s, tx.clock(), false),
    ),
    act(
        "group-down",
        Group::Project,
        "",
        &["group-more", "group-down"],
        &[GROUP, GROUP_DOWN, THIS_COMPUTER],
        |s, tx| project::move_group(s, tx.clock(), true),
    ),
    act(
        "group-delete",
        Group::Project,
        "",
        &["group-more", "group-delete"],
        &[GROUP, THIS_COMPUTER],
        |s, tx| project::delete_group(s, tx.clock()),
    )
    .part(1),
    act(
        "overview",
        Group::Project,
        "mod+g",
        &["go-overview"],
        &[OVERVIEW],
        |s, tx| {
            if let Some(of) = crate::overview::here(s) {
                crate::overview::go_by_keys(s, tx, of);
            }
        },
    ),
    act(
        "board-open",
        Group::Board,
        "mod+shift+b",
        &["board-in"],
        &[ON_PROJECT],
        |s, tx| {
            if let Some(project) = project::project(s) {
                board::open(s, tx.clock(), project);
            }
        },
    ),
    act(
        "board-details",
        Group::Board,
        "",
        &["board-details"],
        &[BOARD],
        |s, _| s.board.details = !s.board.details,
    ),
    act(
        "board-paused",
        Group::Board,
        "",
        &["paused-lane"],
        &[BOARD],
        |s, _| board::fold(s, Lane::Paused),
    ),
    act(
        "board-decisions",
        Group::Board,
        "",
        &["board-queue", "board-decisions"],
        &[BOARD],
        |s, tx| board::turn_settings(s, tx.clock(), Some(Section::Decisions)),
    )
    .on(|s| s.board.settings == Some(Section::Decisions)),
    act(
        "board-queue",
        Group::Board,
        "",
        &["board-queue"],
        &[BOARD],
        |s, tx| {
            let to = s.board.settings.is_none().then_some(Section::Work);
            board::turn_settings(s, tx.clock(), to);
        },
    )
    .on(|s| s.board.settings.is_some()),
    act(
        "board-queue-toggle",
        Group::Board,
        "",
        &["board-queue", "queue-switch"],
        &[BOARD, SETTINGS, THIS_COMPUTER],
        |s, tx| sheets::turn_queue(s, tx.clock()),
    )
    .on(|s| is(s, |b| b.queue)),
    act(
        "board-team",
        Group::Board,
        "",
        &["board-queue", "board-team"],
        &[BOARD],
        |s, tx| board::turn_settings(s, tx.clock(), Some(Section::Team)),
    )
    .on(|s| s.board.settings == Some(Section::Team)),
    act(
        "board-autopilot-toggle",
        Group::Board,
        "",
        &["board-queue", "autopilot-switch"],
        &[BOARD, SETTINGS, THIS_COMPUTER],
        |s, tx| sheets::turn_autopilot(s, tx.clock()),
    )
    .on(|s| is(s, |b| b.autopilot)),
    act(
        "board-gate",
        Group::Board,
        "",
        &["board-queue", "gate-switch"],
        &[BOARD, SETTINGS, THIS_COMPUTER],
        |s, tx| sheets::turn_gate(s, tx.clock()),
    )
    .on(|s| is(s, |b| b.gate)),
    act(
        "board-council",
        Group::Board,
        "",
        &["board-queue", "council-switch"],
        &[BOARD, SETTINGS, THIS_COMPUTER, AUTOPILOT_ON],
        |s, tx| sheets::turn_council(s, tx.clock()),
    )
    .on(|s| is(s, |b| b.fsd)),
    act(
        "board-rules",
        Group::Board,
        "",
        &["board-queue", "board-rules"],
        &[BOARD],
        |s, tx| board::turn_settings(s, tx.clock(), Some(Section::Rules)),
    )
    .on(|s| s.board.settings == Some(Section::Rules)),
    act(
        "board-base",
        Group::Board,
        "",
        &["board-queue", "board-base"],
        &[BOARD],
        |s, tx| board::turn_settings(s, tx.clock(), Some(Section::Base)),
    )
    .on(|s| s.board.settings == Some(Section::Base)),
    act(
        "board-watch",
        Group::Board,
        "",
        &["board-queue", "board-watch"],
        &[BOARD],
        |s, tx| board::turn_settings(s, tx.clock(), Some(Section::Watch)),
    )
    .on(|s| s.board.settings == Some(Section::Watch)),
    act(
        "card-open",
        Group::Board,
        "",
        &["card-at"],
        &[CARD],
        |s, _| s.surface = board::card(s).map(|c| Surface::Card(c.id)),
    ),
    act(
        "card-tab",
        Group::Board,
        "",
        &["card-more", "card-tab"],
        &[CARD],
        |s, tx| {
            if let Some(id) = board::card(s).map(|c| c.id) {
                board::open_in_tab(s, tx, id);
            }
        },
    ),
    act(
        "card-session",
        Group::Board,
        "",
        &["card-more", "card-session"],
        &[CARD, CARD_SESSION],
        |s, tx| {
            if let Some(id) = board::session(s) {
                s.surface = None;
                s.send(tx.clock(), Event::Open(id));
            }
        },
    ),
    act(
        "card-beside",
        Group::Board,
        "",
        &["card-more", "card-beside"],
        &[CARD, CARD_SESSION],
        |s, tx| {
            if let Some(id) = board::session(s) {
                s.surface = None;
                columns::beside(s, tx, id);
            }
        },
    ),
    act(
        "board-orchestrator",
        Group::Board,
        "",
        &["board-orchestrator"],
        &[BOARD],
        |s, tx| {
            if let Some(project) = s.model.board.clone() {
                project::open(s, tx.clock(), &project);
            }
        },
    ),
    act(
        "board-ask",
        Group::Board,
        "",
        &["board-ask"],
        &[BOARD, BOARD_ORCHESTRATED],
        board::ask_orchestrator,
    ),
    act(
        "card-start",
        Group::Board,
        "",
        &["card-start"],
        &[CARD, CARD_APPROVED, CARD_STARTS],
        |s, tx| board::write_one(s, tx.clock(), |c| Command::StartCard { card: c.id }),
    ),
    act(
        "card-limit",
        Group::Board,
        "",
        &["card-limit"],
        &[CARD, CARD_HELD],
        machines::go_to_limit,
    ),
    act(
        "card-integrate",
        Group::Board,
        "",
        &["card-integrate"],
        &[CARD, CARD_READY, THIS_COMPUTER],
        |s, _| board::show(s, Surface::CardIntegrate),
    ),
    act(
        "card-approve",
        Group::Board,
        "",
        &["open-card-approve"],
        &[CARD, CARD_LACKS_REVIEW],
        |s, _| board::show(s, Surface::CardApprove),
    ),
    act(
        "card-ask-change",
        Group::Board,
        "",
        &["open-card-ask-change"],
        &[CARD, CARD_REVIEWED],
        crate::pr::asks_change,
    ),
    act(
        "card-refuse",
        Group::Board,
        "",
        &["open-card-refuse"],
        &[CARD, CARD_REVIEWED],
        |s, _| crate::pr::asks_refusal(s),
    ),
    act(
        "issue-parts",
        Group::Board,
        "",
        &["more", "issue-parts"],
        &[],
        |s, tx| crate::pr::turn(s, tx.clock()),
    )
    .on(|s| s.model.issue_parts),
    act(
        "card-next",
        Group::Board,
        "",
        &["card-more", "card-next"],
        &[CARD, CARD_APPROVED, CARD_IN_LINE, CARD_ALONE, QUEUE_ON],
        |s, tx| {
            board::write_one(s, tx.clock(), |c| Command::QueueCard {
                card: c.id,
                position: Some(1),
            })
        },
    )
    .part(1),
    act(
        "card-last",
        Group::Board,
        "",
        &["card-more", "card-last"],
        &[CARD, CARD_APPROVED, CARD_INBOX, CARD_ALONE, QUEUE_ON],
        |s, tx| {
            board::write_one(s, tx.clock(), |c| Command::QueueCard {
                card: c.id,
                position: None,
            })
        },
    )
    .part(1),
    act(
        "card-urgent",
        Group::Board,
        "",
        &["card-more", "card-urgent"],
        &[CARD, CARD_OPEN],
        |s, tx| board::write_one(s, tx.clock(), |c| writes::urgent(c.id, !c.urgent)),
    )
    .on(|s| board::card(s).is_some_and(|c| c.urgent))
    .part(1),
    act(
        "card-edit",
        Group::Board,
        "",
        &["card-more", "card-edit"],
        &[CARD, CARD_OPEN],
        |s, _| board::show(s, Surface::CardEdit),
    )
    .part(1),
    act(
        "card-decide",
        Group::Board,
        "",
        &["card-more", "card-decide"],
        &[CARD],
        board::decide,
    )
    .part(1),
    act(
        "card-move",
        Group::Board,
        "",
        &["card-more", "card-move"],
        &[CARD, CARD_ALONE],
        |s, _| s.surface = board::card(s).map(|c| Surface::Card(c.id)),
    )
    .part(1),
    act(
        "card-public",
        Group::Board,
        "",
        &["card-at", "open-card-public"],
        &[CARD, CARD_ISSUE],
        |s, tx| {
            board::write_one(s, tx.clock(), |c| Command::SetCardPublic {
                card: c.id,
                public: !c.public_spec,
            })
        },
    )
    .on(|s| board::card(s).is_some_and(|c| c.public_spec))
    .part(1),
    act(
        "card-design",
        Group::Board,
        "",
        &["card-at", "open-card-design"],
        &[CARD, CARD_OPEN],
        |s, tx| board::design(s, tx.clock()),
    )
    .part(1),
    act(
        "card-compare",
        Group::Board,
        "",
        &["card-more", "card-compare"],
        &[CARD, CARD_FRAMED],
        |s, _| board::compare(s, 0),
    )
    .part(1),
    act(
        "card-design-seen",
        Group::Board,
        "",
        &["card-more", "card-design-seen"],
        &[CARD, CARD_OPEN, CARD_FRAMED],
        |s, tx| board::write_one(s, tx.clock(), |c| Command::MarkDesignSeen { card: c.id }),
    )
    .part(1),
    act(
        "card-pick",
        Group::Board,
        "",
        &["card-more", "card-pick"],
        &[CARD, CARD_JOINS],
        |s, _| {
            if let Some(id) = board::card(s).map(|c| c.id) {
                board::pick(s, id);
            }
        },
    )
    .on(|s| board::card(s).is_some_and(|c| s.board.picked.contains(&c.id)))
    .part(2),
    act(
        "card-bundle",
        Group::Board,
        "",
        &["card-more", "card-bundle"],
        &[CARD, CARD_APPROVED, CARD_JOINS, CARDS_FIT],
        |s, tx| board::bundle(s, tx.clock()),
    )
    .part(2),
    act(
        "card-join",
        Group::Board,
        "",
        &["card-more", "card-join"],
        &[CARD, CARD_TAKES, CARDS_PICKED],
        |s, tx| board::join(s, tx.clock()),
    )
    .part(2),
    act(
        "card-take-out",
        Group::Board,
        "",
        &["card-more", "card-take-out"],
        &[CARD, CARD_MEMBER],
        |s, tx| board::take_out(s, tx.clock()),
    )
    .part(2),
    act(
        "card-step-up",
        Group::Board,
        "",
        &["card-more", "card-step-up"],
        &[CARD, CARD_STEP, STEP_UP],
        |s, tx| board::move_step(s, tx.clock(), Some(false)),
    )
    .part(2),
    act(
        "card-step-down",
        Group::Board,
        "",
        &["card-more", "card-step-down"],
        &[CARD, CARD_STEP, STEP_DOWN],
        |s, tx| board::move_step(s, tx.clock(), Some(true)),
    )
    .part(2),
    act(
        "card-step-out",
        Group::Board,
        "",
        &["card-more", "card-step-out"],
        &[CARD, CARD_STEP],
        |s, tx| board::move_step(s, tx.clock(), None),
    )
    .part(2),
    act(
        "card-accept",
        Group::Board,
        "",
        &["card-more", "card-accept"],
        &[CARD, CARD_WAITS],
        |s, _| board::show(s, Surface::CardAccept),
    )
    .part(3),
    act(
        "card-retry",
        Group::Board,
        "",
        &["card-more", "card-again"],
        &[CARD, CARD_RETRIES],
        |s, tx| board::write_one(s, tx.clock(), |c| writes::move_card(c.id, Lane::Validating)),
    )
    .part(3),
    act(
        "card-stop",
        Group::Board,
        "",
        &["card-more", "card-stop"],
        &[CARD, CARD_STOPS],
        |s, tx| board::go(s, tx.clock(), Lane::Inbox),
    )
    .part(3),
    act(
        "attach",
        Group::Conversation,
        "mod+shift+a",
        &["composer-attach"],
        &[CONVERSATION],
        attach::pick,
    ),
    act(
        "conversation-latest",
        Group::Conversation,
        "mod+down",
        &["talk-more", "talk-latest"],
        &[CONVERSATION, AWAY],
        |s, tx| {
            if let Some(key) = &s.model.open {
                tx.scroll_to_bottom(talk_key(key));
            }
        },
    )
    .part(1),
    act(
        "conversation-reload",
        Group::Conversation,
        "mod+shift+r",
        &["talk-more", "talk-reload"],
        &[CONVERSATION],
        |s, tx| {
            if let Some(key) = s.model.open.clone() {
                s.send(tx.clock(), Event::Again(Read::Conversation(key)));
            }
        },
    )
    .part(1),
    act(
        "conversation-summary",
        Group::Conversation,
        "mod+i",
        &["talk-more", "talk-summary"],
        &[CONVERSATION],
        |s, tx| {
            if let Some(key) = s.model.open.clone() {
                s.look_at(tx.clock(), &key, "talk-more".into());
            }
        },
    )
    .part(1),
    act(
        "conversation-github",
        Group::Conversation,
        "",
        &["talk-more", "talk-github"],
        &[CONVERSATION, PROJECT, GITHUB_HERE],
        |s, tx| {
            if let Some(project) = project(s) {
                s.open_github(tx.clock(), project);
            }
        },
    )
    .part(1),
    act(
        "conversation-script",
        Group::Conversation,
        "",
        &["talk-more", "talk-script"],
        &[CONVERSATION, SCRIPT, NOT_AT_WORK],
        |s, tx| {
            let to = script(s).map(|on| !on);
            if let Some(session_id) = s.model.open.clone().filter(|_| to.is_some()) {
                let set = Command::SetSessionModel {
                    session_id,
                    agent: None,
                    model: None,
                    effort: None,
                    script: to,
                    stop: false,
                };
                s.send(tx.clock(), Event::Write(set));
            }
        },
    )
    .on(|s| script(s) == Some(true))
    .part(1),
    act(
        "conversation-contract",
        Group::Conversation,
        "",
        &["talk-more", "talk-contract"],
        &[CONVERSATION, HAS_CONTRACT],
        |s, _| crate::contract::ask(s),
    )
    .part(1),
    act(
        "conversation-renew",
        Group::Conversation,
        "",
        &["talk-more", "talk-renew"],
        &[CONVERSATION, OLD_AGENT, NOT_AT_WORK],
        |s, tx| {
            let same = script(s);
            if let Some(session_id) = s.model.open.clone().filter(|_| same.is_some()) {
                // With the tools it has, it starts again with the ones of this Moe.
                let set = Command::SetSessionModel {
                    session_id,
                    agent: None,
                    model: None,
                    effort: None,
                    script: same,
                    stop: false,
                };
                s.send(tx.clock(), Event::Write(set));
            }
        },
    )
    .part(1),
    act(
        "panel-terminal",
        Group::Panel,
        "mod+j",
        &["panels", "panel-terminal"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Terminal),
    )
    .on(|s| panel::is_visible(s, Pane::Terminal)),
    act(
        "panel-changes",
        Group::Panel,
        "mod+shift+d",
        &["panels", "panel-changes"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Changes),
    )
    .on(|s| panel::is_visible(s, Pane::Changes)),
    act(
        "panel-tasks",
        Group::Panel,
        "",
        &["panels", "panel-tasks"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Tasks),
    )
    .on(|s| panel::is_visible(s, Pane::Tasks)),
    act(
        "panel-activity",
        Group::Panel,
        "mod+alt+i",
        &["panels", "panel-activity"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Activity),
    )
    .on(|s| panel::is_visible(s, Pane::Activity)),
    act(
        "panel-side",
        Group::Panel,
        "mod+;",
        &["panels", "panel-side"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Side),
    )
    .on(|s| panel::is_visible(s, Pane::Side)),
    act(
        "panel-artifact",
        Group::Panel,
        "",
        &["panels", "panel-artifact"],
        &[TALK, ARTIFACTS],
        |s, _| panel::toggle(s, Pane::Artifact),
    )
    .on(|s| panel::is_visible(s, Pane::Artifact)),
    act(
        "panel-design",
        Group::Panel,
        "mod+shift+e",
        &["panels", "panel-design"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Design),
    )
    .on(|s| panel::is_visible(s, Pane::Design)),
    act(
        "panel-plugin",
        Group::Panel,
        "",
        &["panels", "panel-plugin"],
        &[TALK, THIS_COMPUTER],
        |s, _| panel::toggle(s, Pane::Plugin),
    )
    .on(|s| panel::is_visible(s, Pane::Plugin)),
    act(
        "panel-manager",
        Group::Panel,
        "",
        &["panels", "panel-manager"],
        &[TALK],
        |s, _| panel::toggle(s, Pane::Resources),
    )
    .on(|s| panel::is_visible(s, Pane::Resources)),
    act(
        "panel-hide",
        Group::Panel,
        "",
        &["panels", "panel-hide"],
        &[TALK, SIDE],
        |s, _| {
            if let Some(l) = panel::layout_mut(s) {
                l.toggle_side(PANE_SHARE);
            }
        },
    )
    .on(|s| panel::layout(s).is_some_and(|l| !l.side_open()))
    .part(1),
    act(
        "panel-terminal-beside",
        Group::Panel,
        "",
        &["panels", "panel-terminal-beside"],
        &[TALK, WIDE],
        |s, tx| panel::beside(s, tx, Pane::Terminal),
    )
    .part(1),
    act(
        "panel-changes-beside",
        Group::Panel,
        "",
        &["panels", "panel-changes-beside"],
        &[TALK, WIDE],
        |s, tx| panel::beside(s, tx, Pane::Changes),
    )
    .part(1),
    act(
        "panel-tasks-beside",
        Group::Panel,
        "",
        &["panels", "panel-tasks-beside"],
        &[TALK, WIDE],
        |s, tx| panel::beside(s, tx, Pane::Tasks),
    )
    .part(1),
    act(
        "panel-dock",
        Group::Panel,
        "",
        &["panel-place", "panel-dock"],
        &[TALK, PANEL],
        |s, _| place(s, Placement::Dock),
    )
    .on(|s| panel::is_at(s, Placement::Dock)),
    act(
        "panel-tile",
        Group::Panel,
        "",
        &["panel-place", "panel-tile"],
        &[TALK, PANEL],
        |s, _| place(s, Placement::Tile),
    )
    .on(|s| panel::is_at(s, Placement::Tile)),
    act(
        "panel-popup",
        Group::Panel,
        "",
        &["panel-place", "panel-popup"],
        &[TALK, PANEL],
        |s, _| place(s, Placement::Popup),
    )
    .on(|s| panel::is_at(s, Placement::Popup)),
    act(
        "panel-split",
        Group::Panel,
        "",
        &["panel-place", "panel-split"],
        &[TALK, PANELS],
        |s, _| {
            if let Some(l) = panel::layout_mut(s) {
                l.toggle_side_split();
            }
        },
    )
    .on(|s| panel::layout(s).is_some_and(|l| l.side_split))
    .part(1),
    act(
        "panel-close",
        Group::Panel,
        "",
        &["panel-close"],
        &[TALK, PANEL],
        |s, _| place(s, Placement::Closed),
    ),
    act(
        "term-new",
        Group::Panel,
        "",
        &["term-new"],
        &[TALK],
        term::new,
    ),
    act(
        "term-close",
        Group::Panel,
        "",
        &["term-close"],
        &[TALK, TERMINAL],
        term::close,
    ),
    act(
        "term-copy",
        Group::Panel,
        "",
        &["term-copy"],
        &[TALK, TERMINAL, TERM_WORDS],
        term::copy,
    ),
    act(
        "changes-commit",
        Group::Panel,
        "",
        &["changes-commit"],
        &[TALK, CHANGES, CHANGED, GIT_FREE],
        changes::commit,
    ),
    act(
        "changes-suggest",
        Group::Panel,
        "",
        &["changes-suggest"],
        &[TALK, CHANGES, CHANGED],
        changes::suggest,
    ),
    act(
        "changes-stage-all",
        Group::Panel,
        "",
        &["changes-stage-all"],
        &[TALK, CHANGES, CHANGED],
        changes::stage_all,
    )
    .on(|s| !changes::files(s).is_empty() && changes::all_staged(s)),
    act(
        "changes-push",
        Group::Panel,
        "",
        &["changes-push"],
        &[TALK, CHANGES, ON_BRANCH, GIT_FREE],
        changes::push,
    ),
    act(
        "changes-pr",
        Group::Panel,
        "",
        &["changes-pr"],
        &[TALK, CHANGES, ON_BRANCH, HAS_SITE],
        changes::pull_request,
    ),
    act(
        "changes-select",
        Group::Panel,
        "",
        &["changes-select"],
        &[TALK, CHANGES, DIFF],
        |s, _| {
            s.changes.plain = !s.changes.plain;
            s.changes.editing = None;
        },
    )
    .on(|s| s.changes.plain),
    act(
        "changes-copy",
        Group::Panel,
        "",
        &["changes-copy"],
        &[TALK, CHANGES, DIFF],
        changes::copy,
    ),
    act(
        "changes-blast",
        Group::Panel,
        "",
        &["changes-blast"],
        &[TALK, CHANGES],
        |s, _| changes::blast(s),
    )
    .on(|s| s.model.panes.blast_open),
    act(
        "changes-blast-on",
        Group::Panel,
        "",
        &["changes-blast-on"],
        &[TALK, CHANGES, ONLY_HERE],
        changes::turn_blast_on,
    ),
    act(
        "changes-audit",
        Group::Panel,
        "",
        &["changes-audit"],
        &[TALK, CHANGES, BLAST],
        changes::audit,
    ),
    act(
        "tasks-edit",
        Group::Panel,
        "",
        &["tasks-edit"],
        &[TALK, PROJECT_TASKS, ONLY_HERE],
        tasks::edit,
    ),
    act(
        "conversation-find",
        Group::Conversation,
        "mod+f",
        &["conversation-find"],
        &[HAS_WORDS],
        acts::find,
    ),
    act(
        "code-save",
        Group::Conversation,
        "mod+s",
        &["code-save"],
        &[CAN_SAVE],
        |s, tx| crate::code::save(s, tx.clock()),
    ),
    act(
        "conversation-plan",
        Group::Conversation,
        "",
        &["conversation-plan"],
        &[CONVERSATION, PLAN],
        |s, _| s.surface = Some(Surface::Plan),
    ),
    act(
        "detail-normal",
        Group::Conversation,
        "",
        &["detail", "detail-normal"],
        &[CONVERSATION],
        |s, tx| {
            s.send(tx.clock(), Event::View(TranscriptView::Normal));
        },
    )
    .on(|s| s.model.view == TranscriptView::Normal),
    act(
        "detail-thinking",
        Group::Conversation,
        "",
        &["detail", "detail-thinking"],
        &[CONVERSATION],
        |s, tx| {
            s.send(tx.clock(), Event::View(TranscriptView::Thinking));
        },
    )
    .on(|s| s.model.view == TranscriptView::Thinking),
    act(
        "detail-verbose",
        Group::Conversation,
        "",
        &["detail", "detail-verbose"],
        &[CONVERSATION],
        |s, tx| {
            s.send(tx.clock(), Event::View(TranscriptView::Verbose));
        },
    )
    .on(|s| s.model.view == TranscriptView::Verbose),
    act(
        "detail-scripts",
        Group::Conversation,
        "",
        &["detail", "detail-scripts"],
        &[CONVERSATION],
        |s, tx| {
            s.send(tx.clock(), Event::View(TranscriptView::Scripts));
        },
    )
    .on(|s| s.model.view == TranscriptView::Scripts),
    act(
        "message-fork",
        Group::Conversation,
        "",
        &["message-fork"],
        &[CONVERSATION, MESSAGE],
        acts::fork,
    ),
    act(
        "message-rewind",
        Group::Conversation,
        "",
        &["message-rewind"],
        &[CONVERSATION, MESSAGE],
        acts::ask_rewind,
    ),
    act(
        "message-retry",
        Group::Conversation,
        "",
        &["message-retry"],
        &[CONVERSATION, MESSAGE, NOT_AT_WORK],
        acts::retry,
    ),
    act(
        "message-edit",
        Group::Conversation,
        "",
        &["message-edit"],
        &[CONVERSATION, MESSAGE],
        acts::edit,
    ),
    act(
        "run-output",
        Group::Conversation,
        "",
        &["run-output"],
        &[CONVERSATION, RUN],
        acts::read_run,
    ),
    act(
        "run-cancel",
        Group::Conversation,
        "",
        &["run-cancel"],
        &[CONVERSATION, LIVE_RUN],
        acts::cancel_run,
    ),
    act(
        "watch-cancel",
        Group::Conversation,
        "",
        &["watch-cancel"],
        &[CONVERSATION, WATCH],
        acts::cancel_watch,
    ),
    act(
        "artifact-open",
        Group::Conversation,
        "",
        &["artifact", "artifact-open"],
        &[CONVERSATION, ARTIFACT, THIS_COMPUTER],
        acts::open_artifact,
    ),
    act(
        "file-open",
        Group::Conversation,
        "",
        &["file-open"],
        &[CONVERSATION, FILE, THIS_COMPUTER],
        acts::open_file,
    ),
    act(
        "file-save",
        Group::Conversation,
        "",
        &["file-save"],
        &[CONVERSATION, FILE],
        acts::save_file,
    ),
    act(
        "files-save",
        Group::Conversation,
        "",
        &["files-save"],
        &[CONVERSATION, FILE],
        acts::save_files,
    ),
    act(
        "picture-open",
        Group::Conversation,
        "",
        &["picture-open"],
        &[CONVERSATION, PICTURE],
        acts::show_picture,
    ),
    act(
        "picture-copy",
        Group::Conversation,
        "",
        &["picture-open", "picture-copy"],
        &[CONVERSATION, PICTURE, PICTURE_READ],
        acts::copy_picture,
    ),
    act(
        "picture-save",
        Group::Conversation,
        "",
        &["picture-open", "picture-save"],
        &[CONVERSATION, PICTURE, PICTURE_READ],
        acts::save_picture,
    ),
    act(
        "picture-app",
        Group::Conversation,
        "",
        &["picture-open", "picture-app"],
        &[CONVERSATION, PICTURE, PICTURE_READ],
        acts::open_picture,
    ),
    act(
        "session-archive",
        Group::Session,
        "",
        &["talk-more", "talk-archive"],
        &[ABOUT, IN_LIST],
        session::archive,
    )
    .part(2),
    act(
        "session-unarchive",
        Group::Session,
        "",
        &["talk-more", "talk-unarchive"],
        &[ABOUT, ARCHIVED],
        session::archive,
    )
    .part(2),
    act(
        "session-delete",
        Group::Session,
        "",
        &["talk-more", "talk-delete"],
        &[ABOUT, THIS_COMPUTER],
        |s, _| {
            s.about = session::ids(s);
            s.surface = Some(Surface::Delete);
        },
    )
    .part(2),
    act(
        "folder-open",
        Group::Conversation,
        "mod+shift+o",
        &["folder"],
        &[CONVERSATION, THIS_COMPUTER],
        |s, tx| session::open_folder(s, tx, s.model.folder_app.clone()),
    ),
    act(
        "folder-files",
        Group::Conversation,
        "",
        &["open-in", "open-in-files"],
        &[CONVERSATION, THIS_COMPUTER],
        |s, tx| session::open_folder(s, tx, None),
    ),
    act(
        "folder-terminal",
        Group::Conversation,
        "",
        &["open-in", "open-in-terminal"],
        &[CONVERSATION, THIS_COMPUTER],
        |s, tx| session::open_folder(s, tx, Some("Terminal".into())),
    ),
    act(
        "folder-zed",
        Group::Conversation,
        "",
        &["open-in", "open-in-zed"],
        &[CONVERSATION, THIS_COMPUTER],
        |s, tx| session::open_folder(s, tx, Some("Zed".into())),
    )
    .part(1),
    act(
        "folder-code",
        Group::Conversation,
        "",
        &["open-in", "open-in-code"],
        &[CONVERSATION, THIS_COMPUTER],
        |s, tx| session::open_folder(s, tx, Some("Visual Studio Code".into())),
    )
    .part(1),
    act(
        "folder-cursor",
        Group::Conversation,
        "",
        &["open-in", "open-in-cursor"],
        &[CONVERSATION, THIS_COMPUTER],
        |s, tx| session::open_folder(s, tx, Some("Cursor".into())),
    )
    .part(1),
    act(
        "nav-back",
        Group::Conversation,
        "mod+[",
        &["back"],
        &[BEFORE],
        |s, tx| {
            if crate::views::leave(s) {
                return;
            }
            let inbox = std::mem::take(&mut s.inbox) | std::mem::take(&mut s.home);
            if !board::leave(s) && !inbox && !crate::files::leave(s) && !panel::leave_page(s) {
                // What came before may be on another machine.
                if !s.cross_back(tx.clock(), true) {
                    s.send(tx.clock(), Event::Back);
                }
            }
        },
    ),
    act(
        "views",
        Group::Connection,
        "",
        &["more", "more-views"],
        &[],
        |s, _| crate::views::list(s),
    ),
    act(
        "nav-forward",
        Group::Conversation,
        "mod+]",
        &["forward"],
        &[AFTER],
        |s, tx| {
            if !s.cross_back(tx.clock(), false) {
                s.send(tx.clock(), Event::Forward);
            }
        },
    ),
    act(
        "connection-retry",
        Group::Connection,
        "",
        &["more", "more-connection-retry"],
        &[REFUSED],
        |s, tx| {
            s.send(tx.clock(), Event::Connect(s.model.connection));
        },
    ),
    act(
        "host-open",
        Group::Connection,
        "",
        &["more", "more-host-open"],
        &[NOT_OPENING, CLOSED_HOST],
        |s, tx| {
            s.send(tx.clock(), Event::OpenHost);
        },
    ),
    act(
        "search",
        Group::Window,
        "mod+k",
        &["search"],
        &[],
        |s, tx| look_for(s, tx, false),
    ),
    act(
        "sidebar",
        Group::Window,
        "mod+b",
        &["sidebar-toggle"],
        &[],
        |s, _| {
            s.peek = None;
            crate::hub::turn_list(s);
        },
    ),
    act(
        "tab-new",
        Group::Window,
        "mod+t",
        &["new", "tab-new"],
        &[],
        columns::ask_new,
    ),
    act(
        "tab-back",
        Group::Window,
        "mod+shift+t",
        &["columns-menu", "tab-back"],
        &[CLOSED_TAB],
        columns::open_closed,
    ),
    act(
        "column-left",
        Group::Window,
        "mod+alt+left",
        &["columns-menu", "column-left"],
        &[COLUMNS, AT_LEFT],
        |s, tx| columns::go(s, tx, s.model.next_to(false)),
    ),
    act(
        "column-right",
        Group::Window,
        "mod+alt+right",
        &["columns-menu", "column-right"],
        &[COLUMNS, AT_RIGHT],
        |s, tx| columns::go(s, tx, s.model.next_to(true)),
    ),
    act(
        "column-move-left",
        Group::Window,
        "mod+shift+left",
        &["columns-menu", "column-move-left"],
        &[COLUMNS, AT_LEFT],
        |s, tx| {
            s.send(tx.clock(), Event::MoveColumn(false));
        },
    )
    .part(1),
    act(
        "column-move-right",
        Group::Window,
        "mod+shift+right",
        &["columns-menu", "column-move-right"],
        &[COLUMNS, AT_RIGHT],
        |s, tx| {
            s.send(tx.clock(), Event::MoveColumn(true));
        },
    )
    .part(1),
    act(
        "column-even",
        Group::Window,
        "",
        &["columns-menu", "column-even"],
        &[COLUMNS],
        |s, _| s.model.even_columns(),
    )
    .part(1),
    act(
        "column-hidden",
        Group::Window,
        "",
        &["columns-menu", "column-hidden"],
        &[COLUMNS, HIDDEN],
        columns::go_hidden,
    )
    .part(2),
    act(
        "column-only",
        Group::Window,
        "",
        &["columns-menu", "column-only"],
        &[COLUMNS],
        |s, tx| {
            s.send(tx.clock(), Event::OnlyColumn);
        },
    )
    .part(2),
    act(
        "column-close",
        Group::Window,
        "mod+w",
        &["column-close"],
        &[COLUMNS],
        columns::close,
    ),
    act(
        "undo",
        Group::Window,
        "mod+z",
        &["more", "more-undo"],
        &[DONE],
        |s, tx| {
            if let Some(id) = last_done(s) {
                s.send(tx.clock(), Event::Undo(id));
            }
        },
    ),
    act(
        "notices",
        Group::Window,
        "",
        &["more", "more-notices"],
        &[],
        |s, tx| project::show(s, tx.clock(), Surface::Notices),
    ),
    act(
        "settings",
        Group::Window,
        "mod+,",
        &["more", "more-settings"],
        &[],
        |s, tx| form::open(s, tx.clock(), None),
    ),
    act(
        "devices",
        Group::Window,
        "",
        &["more", "more-devices"],
        &[],
        |s, tx| form::open(s, tx.clock(), Some(Page::Devices)),
    ),
    act(
        "welcome",
        Group::Window,
        "",
        &["more", "more-welcome"],
        &[],
        |s, tx| crate::welcome::open(s, tx.clock()),
    ),
    act(
        "help",
        Group::Window,
        "mod+/",
        &["more", "more-help"],
        &[],
        |s, _| s.surface = Some(Surface::Help),
    ),
    act(
        "account-page",
        Group::Window,
        "",
        &["more", "more-account-page"],
        &[IN_ACCOUNT],
        |s, tx| {
            if s.account.is_here() {
                form::open(s, tx.clock(), Some(Page::Account));
                s.settings.inside = true;
            } else if let Some(at) = account(s).map(|a| a.at.clone()) {
                form::browse(tx, &at);
            }
        },
    ),
    act(
        "account-join",
        Group::Window,
        "",
        &["more", "more-account-join"],
        &[NO_ACCOUNT, AT_IT],
        // The page says what to do meanwhile, and what went wrong.
        |s, tx| {
            form::open(s, tx.clock(), Some(Page::Devices));
            form::join_account(s, tx.clock());
        },
    ),
    act(
        "account-leave",
        Group::Window,
        "",
        &["more", "more-account-leave"],
        &[IN_ACCOUNT, AT_IT],
        |s, _| crate::inside::ask(s, crate::inside::Doubt::Leave),
    ),
];

pub fn find(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// The menu whose trigger is keyed `trigger`.
pub fn menu(trigger: &str) -> Vec<&'static Action> {
    let here = |a: &&Action| a.path.len() == 2 && a.path[0] == trigger;
    ACTIONS.iter().filter(here).collect()
}

/// Whether a text has every word of `query`, whatever the accents and the case.
pub fn has_words(query: &str) -> impl Fn(&str) -> bool {
    let query: String = query.chars().map(plain).collect();
    move |text| {
        query
            .split_whitespace()
            .all(|w| Fold::default().contains(text, w))
    }
}

/// The actions with every word of `query` in their name or explanation; the ones with all of them in the name come first.
pub fn search(i: &I18n, query: &str) -> Vec<&'static Action> {
    let all = has_words(query);
    let mut found: Vec<_> = ACTIONS
        .iter()
        .filter(|a| all(&format!("{} {}", a.name(i), a.help(i))))
        .collect();
    found.sort_by_key(|a| !all(&a.name(i)));
    found
}

/// [`Fold`] finds `sessão` for `sessao`, but takes an accent that was typed at its word; here a wrong one must not hide anything. It is enough for
/// the languages of the interface.
fn plain(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    }
}
