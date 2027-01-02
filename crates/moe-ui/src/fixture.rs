//! A Host of made-up data that answers, answers late, fails, never answers or loses the link. Every test and image uses it; no real
//! conversation comes near them.

use std::sync::{Arc, Mutex, PoisonError};

use moe_core::attach::Attached;
use moe_core::{Cmd, FileRef, ToolStatus, mention};
use moe_i18n::Lang;
use moe_proto::client::{Client, Link};
use moe_proto::{
    BoardSnapshotReply, BranchesReply, CardView, CodeAt, Command, Composer, Delivered, Draft,
    Envelope, ErrorCode, Event, FoundItems, GithubBoard, GithubPreview, GithubStatus, GroupMember,
    HubMark, IndexedItem, Item, Lane, LayoutOp, Markdown, Mentions, MessageReply, Notice,
    NoticesReply, PROTOCOL, Peer, Peers, Places, PlanStatus, PlanStep, Preference, ProjectsReply,
    ProtoError, QueuedAction, QueuedMessage, Reason, Reply, RequestId, ReviewFile, SearchHit,
    SearchHits, SessionDigest, SessionInfo, SessionPlace, SessionStarted, SessionStatus,
    SessionsReply, SidebarLayout, TaskOutput, TranscriptPage, Watch,
};
use rune::Waker;

use crate::app::{Connection, State};
use crate::talk::Mark;

mod app;
pub mod beside;
pub mod board;
mod code_map;
pub(crate) mod kinds;
pub(crate) mod moves;
pub mod moving;
pub mod overview;
mod panels;
pub(crate) mod pr;
pub mod settings;
pub use kinds::{asks_a_form, run, run_ended, tool, wants_to_run};

/// The length of the made-up conversation, and what the scrolling is measured on.
pub const ITEMS: usize = 5_000;
pub const SESSIONS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Ready,
    /// Three that are seen side by side, of two projects: one works, one asks and one ended.
    Columns,
    NoAnswer,
    Fails,
    ConversationNoAnswer,
    ConversationFails,
    /// There is no session.
    Empty,
    /// Nobody used it yet, and of the engines one works, one has nobody signed in and one is not there.
    New,
    ConversationEmpty,
    /// It answers the conversation, and then the link is gone.
    LosesLink,
    /// The same, once its lists were read.
    FallsListed,
    ProjectsFail,
    /// It takes no write.
    Refuses,
    /// It never answers a write.
    HoldsWrites,
    SearchNoAnswer,
    SearchFails,
    /// What "@" may be is refused.
    NamesFail,
    /// 500 sessions in 20 projects.
    Many,
    /// A short conversation with each kind of step, of card, and of everything else; and one where the agent has just been asked.
    Steps,
    /// One turn with each step the style "moe" shows: two commands run; they ended well; one and a reading failed; and the agent went away
    /// while one ran.
    InSight,
    InSightEnded,
    InSightFailed,
    InSightLost,
    /// One whose agent typed in the Terminal, and wrote a long line.
    InSightTyped,
    Cards,
    /// A script of the agent started three others: one works, one asks and one ended.
    Helpers,
    Things,
    Thinking,
    /// The agent has been at several steps for an hour.
    Working,
    /// It has been thinking for as long.
    ThinkingLong,
    /// An artifact of each kind.
    Artifacts,
    /// A plan that was approved and one that waits.
    Plan,
    /// A recording with a step that failed and one without a picture.
    Views,
    /// The agent failed, and the error is not in what is here of the conversation.
    Broken,
    /// The pictures never come.
    PicturesNoAnswer,
    /// [`Scenario::Things`] and [`Scenario::Queue`] on a Host from before MOE-1179: it tells nothing of the items besides them.
    OldThings,
    OldQueue,
    /// The agent of a conversation that ended with an answer is starting again.
    Starting,
    /// The one where it was asked, with messages that wait for the agent; and a chat with several participants.
    Queue,
    Group,
    /// [`Scenario::Group`] where its members and the bots are refused, or never come.
    GroupFails,
    GroupNoAnswer,
    /// [`Scenario::Group`] with no bot made yet, and with no project called in it.
    NoBots,
    GroupAlone,
    /// The Hub with nothing in it, with news read in part, and with what waits for the person.
    HubEmpty,
    Hub,
    HubWaits,
    /// The Hub with two projects talking.
    HubTalk,
    /// The plan of a new app is refused, or never comes; and the same for the steps left after it was made.
    PlanFails,
    PlanNoAnswer,
    SetupFails,
    SetupNoAnswer,
    /// The agent waits for a permission, or for the answers of a form.
    Permission,
    Form,
    /// The account of its agent sleeps.
    Asleep,
    /// The page above the first one never comes, or is refused.
    OlderNoAnswer,
    OlderFails,
    /// A board with each kind of card, one with hundreds of them done, one with none, and one that never comes or fails.
    Board,
    BoardLong,
    BoardEmpty,
    BoardNoAnswer,
    BoardFails,
    /// What the panes beside a conversation read does not come, fails, is nothing, or is long.
    PanelsNoAnswer,
    PanelsFail,
    PanelsEmpty,
    PanelsLong,
    /// The connection falls after the pane was read, or before.
    PanelsLoseLink,
    PanelsNeverUp,
    /// The panels beside the conversation, with a plugin that draws; with nothing in them; and when they never come or fail.
    Beside,
    BesideEmpty,
    BesideNoAnswer,
    BesideFails,
    /// Settings with nothing in their lists, ones that never come, and ones that fail.
    SettingsEmpty,
    SettingsNoAnswer,
    SettingsFail,
    /// [`Scenario::Board`] where what its sheets show never comes, fails, or has nothing in it.
    SheetsNoAnswer,
    SheetsFail,
    SheetsEmpty,
    /// [`Scenario::Board`] where no machine has anything to do; where the other machine has every project and is full, and nobody uses this
    /// one; and where a project is at its own limit on a machine with room.
    MachinesFree,
    MachinesFull,
    MachinesProjectFull,
    /// [`Scenario::Board`] with what waits for the person's yes: one with parts, and one they put off.
    Drafts,
}

/// The conversation of a scenario.
pub fn transcript(scenario: Scenario) -> Vec<Item> {
    match scenario {
        Scenario::ConversationEmpty => Vec::new(),
        Scenario::Steps => kinds::steps(),
        Scenario::InSight | Scenario::InSightLost => kinds::in_sight(kinds::Ends::Runs),
        Scenario::InSightEnded => kinds::in_sight(kinds::Ends::Well),
        Scenario::InSightFailed => kinds::in_sight(kinds::Ends::Badly),
        Scenario::InSightTyped => kinds::typed(),
        Scenario::Cards => kinds::cards(),
        Scenario::Helpers => kinds::helpers(),
        Scenario::Things | Scenario::OldThings => kinds::things(),
        Scenario::Working => kinds::working(),
        Scenario::Artifacts => kinds::artifacts(),
        Scenario::Plan => kinds::plans(),
        Scenario::Views => kinds::views(),
        Scenario::PicturesNoAnswer => kinds::pictures(),
        Scenario::Thinking => kinds::thinking_after_steps(),
        Scenario::ThinkingLong | Scenario::Queue | Scenario::OldQueue | Scenario::Broken => {
            kinds::thinking()
        }
        Scenario::Permission => [kinds::thinking(), vec![kinds::wants_to_run()]].concat(),
        Scenario::Form => [kinds::thinking(), vec![kinds::asks_a_form()]].concat(),
        Scenario::Starting => kinds::thinking().drain(..3).collect(),
        Scenario::Group
        | Scenario::GroupFails
        | Scenario::GroupNoAnswer
        | Scenario::NoBots
        | Scenario::GroupAlone => kinds::group(),
        Scenario::HubEmpty => Vec::new(),
        Scenario::Hub => kinds::hub(false),
        Scenario::HubWaits => kinds::hub(true),
        Scenario::HubTalk => kinds::hub_talk(),
        // As a Host leaves it: a turn that ended draws no row of its own.
        Scenario::Asleep => {
            let ended = Item::TurnEnd {
                secs: 75,
                stop: "end_turn".into(),
            };
            (0..ITEMS).map(item).chain([ended]).collect()
        }
        _ => (0..ITEMS).map(item).collect(),
    }
}

/// The ones of [`Scenario::Columns`]: it works, it asks, it ended.
pub const SIDE_BY_SIDE: [usize; 3] = [0, 2, 9];

fn transcript_of(session: &str, scenario: Scenario) -> Vec<Item> {
    let at = SIDE_BY_SIDE.iter().position(|i| session_key(*i) == session);
    match (scenario, at) {
        // A plan waits for the person there.
        (Scenario::Columns, None) if session == session_key(1) => transcript(Scenario::Plan),
        (Scenario::Columns, Some(0)) => transcript(Scenario::InSight),
        (Scenario::Columns, Some(1)) => transcript(Scenario::Permission),
        (Scenario::Columns, Some(2)) => transcript(Scenario::InSightEnded),
        _ => transcript(scenario),
    }
}

/// So many of them side by side, with the first one active.
pub(crate) fn columns(s: &mut State, many: fn(&mut State, f64)) {
    set_to(s, Scenario::Columns, |h| {
        h.kept.prefs.chat_style = "moe".into()
    });
    s.once_listed = Some(many);
}

/// The orchestrator of a project, its issues and a file of its code, each in a tab; the code is the active one.
pub(crate) fn tabs(s: &mut State) {
    let host = TestHost::new(Scenario::Board);
    host.with(|h| {
        let place = h.sessions[1].place.get_or_insert_default();
        place.role = "coordinator".into();
    });
    scene_on(s, &host, false);
    s.once_listed = Some(in_tabs);
}

fn in_tabs(s: &mut State, now: f64) {
    use crate::model::Event;
    let of = PROJECTS[0].to_string();
    s.send(now, Event::Open(session_key(1)));
    s.send(now, Event::Focus(Some(of.clone())));
    s.send(now, Event::PageAt(1, None));
    s.model.focus = Some(of.clone());
    crate::board::open(s, now, of.clone());
    s.send(now, Event::PageAt(2, None));
    s.model.focus = Some(of);
    crate::files::open(s, now, crate::files::Shelf::Source);
    crate::files::read(s, now, "src/loja.rs".into());
}

/// The same with one more, which asks what to open.
pub(crate) fn tab_new(s: &mut State) {
    tabs(s);
    s.once_listed = Some(|s, now| {
        in_tabs(s, now);
        s.send(now, crate::model::Event::PageAt(3, None));
        s.asks = true;
    });
}

pub(crate) fn beside_first(s: &mut State, now: f64, many: usize) {
    for i in SIDE_BY_SIDE.iter().take(many).skip(1) {
        s.send(now, crate::model::Event::Beside(session_key(*i)));
    }
    s.send(now, crate::model::Event::Column(session_key(0)));
}

const PROJECTS: [&str; 4] = [
    "/exemplo/proj-a",
    "/exemplo/proj-b",
    "/exemplo/proj-c",
    "/exemplo/proj-d",
];

const BRANCHES: [&str; 3] = ["main", "ajuste/lista", "teste-de-rolagem"];

/// Two notices: one can still be answered, and one is over.
fn notices() -> Vec<Notice> {
    use moe_core::notice::{Button, Color as Ink, Notification, Progress};
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs();
    let now = i64::try_from(now).unwrap_or_default();
    let one = |id: &str, title: &str, body: &str, color, open| Notice {
        owner: "Moe".into(),
        id: id.into(),
        notice: Notification {
            title: title.into(),
            body: Some(body.into()),
            color,
            progress: Progress::None,
            sticky: open,
            buttons: vec![Button {
                label: "Continuar".into(),
                action: "go".into(),
            }],
        },
        at: now - if open { 600 } else { 9_000 },
        open,
    };
    vec![
        one(
            "over",
            "A tradução terminou",
            "Dois arquivos mudaram.",
            Ink::Green,
            false,
        ),
        one(
            "asks",
            "O limite de uso está perto",
            "Falta pouco para a pausa.",
            Ink::Amber,
            true,
        ),
    ]
}

/// Four projects: one pinned, one in a group, one with a name and one with nothing in it.
pub fn projects() -> ProjectsReply {
    let paths = |of: &[usize]| {
        of.iter()
            .map(|i| PROJECTS[*i].to_string())
            .collect::<Vec<_>>()
    };
    ProjectsReply {
        projects: paths(&[0, 1, 2, 3]),
        layout: Some(SidebarLayout {
            pinned: paths(&[0]),
            groups: vec![moe_core::sidebar_layout::ProjectGroup {
                name: "Loja".into(),
                projects: paths(&[1]),
                folded: false,
            }],
            ..SidebarLayout::default()
        }),
        names: [(PROJECTS[2].to_string(), "Pessoal".to_string())].into(),
        codes: [(PROJECTS[0], "EXA"), (PROJECTS[1], "PRB")]
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .into(),
        person: Some("Eu".into()),
        icons: [(
            PROJECTS[0].to_string(),
            crate::talk::drawing(LOGO).sha256().to_string(),
        )]
        .into(),
        account: None,
        repositories: Default::default(),
        chosen: Default::default(),
    }
}

/// The computer is in the account of somebody.
pub(crate) fn in_account(s: &mut State) {
    let host = TestHost::new(Scenario::Ready).in_account();
    scene_on(s, &host, true);
}

/// The logo of the first project.
const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" fill="#2a753e"/><path d="M16 44 32 16 48 44Z" fill="#ffffff"/></svg>"##;

/// What this Host has of projects and sessions.
fn lists(scenario: Scenario) -> (ProjectsReply, Vec<SessionInfo>) {
    match scenario {
        Scenario::Empty | Scenario::New => (ProjectsReply::default(), Vec::new()),
        Scenario::Many => {
            let path = |i: usize| format!("/exemplo/proj-{i:02}");
            let projects = ProjectsReply {
                projects: (0..20).map(path).collect(),
                layout: None,
                icons: Default::default(),
                ..projects()
            };
            let one = |i: usize| SessionInfo {
                cwd: path(i % 20),
                place: Some(SessionPlace {
                    role: "chat".into(),
                    ..SessionPlace::default()
                }),
                ..session(i)
            };
            (projects, (0..500).map(one).collect())
        }
        Scenario::Working | Scenario::ThinkingLong => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            sessions[0].place.get_or_insert_default().turn_started = Some(ago(61));
            (projects(), sessions)
        }
        Scenario::InSightEnded | Scenario::InSightFailed | Scenario::InSightLost => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            sessions[0].status = SessionStatus::Idle;
            sessions[0].place.get_or_insert_default().turn_started = None;
            (projects(), sessions)
        }
        Scenario::Broken => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            sessions[0].status = SessionStatus::Idle;
            let place = sessions[0].place.get_or_insert_default();
            place.failed = true;
            place.failure = Some("the agent exited".into());
            place.turn_started = None;
            (projects(), sessions)
        }
        Scenario::OldThings | Scenario::OldQueue => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            for place in sessions.iter_mut().filter_map(|s| s.place.as_mut()) {
                (place.last_activity, place.asleep_until) = (None, None);
                (place.failed, place.failure) = (false, None);
                (place.turn_started, place.model) = (None, None);
            }
            (projects(), sessions)
        }
        Scenario::Starting => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            sessions[0].status = SessionStatus::Connecting;
            sessions[0].place.get_or_insert_default().turn_started = Some(ago(61));
            (projects(), sessions)
        }
        Scenario::Group
        | Scenario::GroupFails
        | Scenario::GroupNoAnswer
        | Scenario::NoBots
        | Scenario::GroupAlone => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            sessions[0].place = Some(SessionPlace {
                role: "chat".into(),
                in_chats: true,
                ..SessionPlace::default()
            });
            sessions[0].status = SessionStatus::Idle;
            // The orchestrator of the project that takes part.
            sessions[1].place = Some(SessionPlace {
                role: "coordinator".into(),
                ..SessionPlace::default()
            });
            (projects(), sessions)
        }
        Scenario::HubEmpty | Scenario::Hub | Scenario::HubWaits | Scenario::HubTalk => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            let items = transcript(scenario);
            let waits = items
                .iter()
                .filter(|i| matches!(i, Item::BotReply { post: Some(p), .. } if p.done.is_none()))
                .count();
            let seen = items
                .len()
                .saturating_sub(if scenario == Scenario::Hub { 2 } else { 0 });
            sessions[0].title = "Hub".into();
            sessions[0].status = SessionStatus::Idle;
            sessions[0].place = Some(SessionPlace {
                role: "chat".into(),
                in_chats: true,
                hub: Some(HubMark {
                    seen,
                    new: items.len() - seen,
                    waits,
                }),
                ..SessionPlace::default()
            });
            (projects(), sessions)
        }
        Scenario::Helpers => {
            let mut sessions: Vec<_> = (0..SESSIONS).map(session).collect();
            let helper = |n: usize, name: &str, task: &str, works: bool| SessionInfo {
                session_id: format!("h{n}"),
                title: format!("{name} · {task}"),
                parent: Some("s0".into()),
                status: match works {
                    true => SessionStatus::Running,
                    false => SessionStatus::Idle,
                },
                place: Some(SessionPlace {
                    role: moe_core::HELPER.into(),
                    project: Some(PROJECTS[0].into()),
                    waiting: n == 1,
                    turn_started: works.then(|| ago(2)),
                    doing: works.then(|| "Procura quem usa o preço".into()),
                    grade: Some("lite".into()),
                    code: works.then(|| code_at(None, "src/loja/pedido.rs", (47, 52), false)),
                    contract: Some(moe_core::contract::Contract {
                        files: match n {
                            0 => vec!["src/loja".into(), "docs/specs/carrinho.md".into()],
                            _ => Vec::new(),
                        },
                        never: vec!["Bash(git push*)".into()],
                    }),
                    ..SessionPlace::default()
                }),
                ..session(0)
            };
            sessions.push(helper(0, "Davi", kinds::HELPERS[0], true));
            sessions.push(helper(1, "Yara", kinds::HELPERS[1], true));
            sessions.push(helper(2, "Otto", kinds::HELPERS[2], false));
            (projects(), sessions)
        }
        _ => (projects(), (0..SESSIONS).map(session).collect()),
    }
}

pub fn session_key(i: usize) -> String {
    format!("s{i}")
}

pub(crate) fn scene(s: &mut State, scenario: Scenario, open: bool) {
    scene_on(s, &TestHost::new(scenario), open);
}

/// A short conversation with these parts open.
pub(crate) fn talk(s: &mut State, scenario: Scenario, then: fn(&mut State, f64)) {
    scene(s, scenario, true);
    s.once_listed = Some(then);
}

/// Opens the artifact whose card is at this place of the open conversation.
pub(crate) fn artifact(s: &mut State, at: usize) {
    let all = crate::artifacts::all(s);
    let of = all.iter().find(|(n, _)| *n == at);
    let of = of.map(|(_, a)| (a.id.clone(), a.version));
    if let Some((id, version)) = of {
        crate::artifacts::show(s, id, Some(version));
    }
}

/// Types this in the box of the open conversation.
pub(crate) fn types(s: &mut State, words: &str) {
    if let Some(draft) = s.model.draft_mut() {
        draft.text.replace_text(words);
        draft.text.set_caret(words.len());
    }
}

/// An answer to what a project said, being written.
pub(crate) fn replies(s: &mut State) {
    types(s, "Pode manter.");
    if let Some(draft) = s.model.draft_mut() {
        draft.quote = Some(moe_core::group_chat::Quote {
            name: "proj-a".into(),
            snippet: "Fui eu: troquei a cor do botão.".into(),
        });
    }
}

/// A picture, a file, one the agent may not reach and one still being read, attached to the open conversation.
pub(crate) fn attaches(s: &mut State) {
    let Some(session) = s.model.open.clone() else {
        return;
    };
    let of = (s.model.connection, session);
    let far = FileRef {
        unreachable: true,
        ..kinds::file(
            "um-nome-muito-comprido-que-nao-cabe-na-linha.pdf",
            1_200_000,
        )
    };
    let all = [
        Attached::Image(kinds::picture()),
        Attached::Path(kinds::file("notas.md", 2_048)),
        Attached::Path(far),
    ];
    for one in all {
        let id = s.model.wait_for(String::new()).unwrap_or_default();
        let _ = s.model.attach(&of, id, Ok(one));
    }
    s.model.wait_for("planilha.csv".into());
}

/// What "@" finds, by the rules of the real Host.
fn names(scenario: Scenario, query: &str) -> Vec<Cmd> {
    if scenario == Scenario::Group {
        let all = [
            ("Loja", "Projeto"),
            ("proj a", "Projeto"),
            ("Fujoshi", "Companhia do chat"),
        ];
        let fit = all.iter().filter(|n| {
            let name = n.0.to_lowercase();
            name.starts_with(&query.to_lowercase())
        });
        let cmd = |n: &(&str, &str)| Cmd {
            name: n.0.into(),
            description: n.1.into(),
            hint: String::new(),
        };
        return fit.map(cmd).collect();
    }
    let files = ["src/main.rs", "src/pedido/mapa.rs", "docs/manual.md"];
    let files = mention::with_dirs(files.map(String::from).into());
    mention::items(&[], &files, query, "Bot")
}

/// Opens every step and card of the conversation.
pub(crate) fn open_all(s: &mut State, now: f64) {
    for at in 0..64 {
        for mark in [Mark::Item(at), Mark::Group(at)] {
            s.send(now, crate::model::Event::Mark(mark));
        }
    }
}

/// A conversation whose first page is small, with the reader at its start.
pub(crate) fn from_the_middle(s: &mut State, scenario: Scenario) {
    scene(s, scenario, true);
    s.model.page = 3;
}

/// Nothing was read yet and there is no connection.
pub(crate) fn offline(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    host.link(reconnecting());
    scene_on(s, &host, true);
}

/// The connection falls after what was read.
pub(crate) fn drops(s: &mut State, now: f64) {
    s.send(now, crate::model::Event::Link(reconnecting()));
}

/// A project was moved to the group, and the Host did it or not.
pub(crate) fn moves(s: &mut State, scenario: Scenario) {
    scene(s, scenario, true);
    s.once_listed = Some(|s, now| {
        let write = crate::model::Event::Write(Command::EditSidebar {
            edit: moe_proto::LayoutOp::MoveProject {
                project: PROJECTS[2].into(),
                to: moe_proto::Slot::Group(0),
                before: None,
            },
        });
        s.send(now, write);
    });
}

/// The page of an issue with something said on it: `none`, `thinking`, `answered`, `failed`, `many`, or `offline`.
pub(crate) fn comments(s: &mut State, state: &str) {
    // Nothing was said on a draft that nobody talked about: the log of the others has comments from before there were comments.
    let none = state == "none";
    let host = TestHost::new(match none {
        true => Scenario::Drafts,
        false => Scenario::Board,
    });
    if !none {
        let state = if state == "offline" {
            "answered"
        } else {
            state
        };
        host.talk_is(board::talk_of(TALKED, state));
    }
    host.with(|h| h.falls_on_talk = state == "offline");
    scene_on(s, &host, true);
    s.once_listed = Some(match none {
        true => |s, now| board::issue(s, now, 81),
        false => |s, now| board::issue(s, now, TALKED),
    });
}

/// The page in parts of the made-up issue, as this state leaves it, at this part. Not `here`: on a computer that is not the one of the
/// Host.
pub(crate) fn review(s: &mut State, state: &str, part: crate::pr::Part) {
    issue_page(s, state, part);
}

/// The same, with the Host that answers it, for a test to drive.
pub fn issue_page(s: &mut State, state: &str, part: crate::pr::Part) -> TestHost {
    let host = TestHost::new(Scenario::Board);
    let made = pr::made(state);
    host.with(|h| {
        if let Some(c) = h.cards.iter_mut().find(|c| c.id == pr::CARD) {
            pr::dress(c, &made);
        }
        // What is written on it is kept with what was said, as on any other.
        h.talks.set(made.talk.clone());
        h.review = Some(Box::new(made));
    });
    scene_on(s, &host, true);
    if state == "remote" {
        s.connections[0].open_host = None;
    }
    s.model.issue_parts = true;
    s.pr.part.insert(pr::CARD, part);
    s.once_listed = Some(|s, now| board::issue(s, now, pr::CARD));
    host
}

/// The same with its code, and the conversation as the active column.
pub(crate) fn review_beside_talking(s: &mut State) {
    review_beside(s);
    s.pr.part.insert(pr::CARD, crate::pr::Part::Code);
    s.once_listed = Some(|s, now| {
        issue_beside_talk(s, now);
        crate::columns::enter(s, now, &session_key(0));
    });
}

/// The issue in a narrow column, with the conversation of who makes it beside.
pub(crate) fn review_beside(s: &mut State) {
    issue_page_beside(s, "waiting");
}

/// The same in this state, with the Host that answers it, for a test to drive.
pub fn issue_page_beside(s: &mut State, state: &str) -> TestHost {
    let host = issue_page(s, state, crate::pr::Part::Review);
    s.once_listed = Some(issue_beside_talk);
    host
}

fn issue_beside_talk(s: &mut State, now: f64) {
    use crate::model::Event;
    let of = PROJECTS[0].to_string();
    s.send(now, Event::Open(session_key(0)));
    s.send(now, Event::Focus(Some(of.clone())));
    s.send(now, Event::PageAt(1, None));
    s.model.focus = Some(of.clone());
    crate::board::open(s, now, of);
    crate::board::go_to(s, pr::CARD);
}

/// The same page with one of its boxes for writing open.
pub(crate) fn review_writing(s: &mut State, on: &str) {
    // A change is asked of an issue nobody is changing already.
    let (state, part) = match on {
        "line" => ("waiting", crate::pr::Part::Code),
        "change" => ("ready", crate::pr::Part::Review),
        _ => ("waiting", crate::pr::Part::Review),
    };
    review(s, state, part);
    match on {
        "line" => {
            s.pr.line = Some(crate::pr::Spot {
                card: pr::CARD,
                file: pr::FILE.into(),
                line: 14,
                quote: String::new(),
            });
            s.pr.words = rune::TextEdit::new("Falta o caso do frete zero.");
        }
        "change" => {
            s.pr.asking = Some(pr::CARD);
            s.pr.note = rune::TextEdit::new("O mínimo é sobre os produtos.");
        }
        // Opening the issue closes what is over the page: the question comes after it.
        _ => {
            s.once_listed = Some(|s, now| {
                board::issue(s, now, pr::CARD);
                s.surface = Some(crate::app::Surface::CardRefuse);
            });
        }
    }
}

/// The issue whose talk the images show.
const TALKED: i64 = 12;

/// Words that no name has and some conversations do.
pub(crate) fn searches(s: &mut State, scenario: Scenario) {
    const WORDS: &str = "guarda-chuva";
    scene(s, scenario, true);
    s.surface = Some(crate::app::Surface::Search);
    s.query = rune::TextEdit::new(WORDS);
    s.once_listed = Some(|s, now| {
        s.send(now, crate::model::Event::Find(WORDS.into()));
    });
}

/// What a Host tells every window.
pub(crate) fn told(event: Event) -> Envelope {
    Envelope {
        v: PROTOCOL,
        seq: 1,
        ts: 0,
        event,
    }
}

/// Something was done to a session by the person, over an open conversation. On a remote Host when not `here`.
pub(crate) fn act(s: &mut State, here: bool, then: fn(&mut State, f64)) {
    let host = TestHost::new(Scenario::Ready);
    host.with(|h| {
        // One project has its orchestrator already.
        let place = h.sessions[1].place.get_or_insert_default();
        place.role = "coordinator".into();
    });
    scene_on(s, &host, true);
    if !here {
        s.connections[0].open_host = None;
    }
    s.once_listed = Some(then);
}

/// The dialog that calls a bot, over a group chat.
pub(crate) fn bot(s: &mut State, scenario: Scenario) {
    talk(s, scenario, |s, now| {
        s.surface = Some(crate::app::Surface::Bot);
        s.bot.message = rune::TextEdit::new("@Moe arrume a vitrine");
        s.send(now, crate::model::Event::Again(crate::model::Read::Bots));
    });
}

const IDEA: &str = "um jogo no Roblox onde se constrói uma IA";

/// The screen of a new app, and then what is done there.
pub(crate) fn new_app(s: &mut State, scenario: Scenario, then: fn(&mut State, f64)) {
    scene(s, scenario, true);
    s.create.idea = rune::TextEdit::new(IDEA);
    s.once_listed = Some(then);
}

pub(crate) fn planned(s: &mut State, now: f64) {
    s.send(now, crate::model::Event::Create);
    let read = crate::model::Read::Plan(IDEA.into(), None);
    s.send(now, crate::model::Event::Again(read));
}

/// A plan is on screen and the one asked after it was refused.
pub(crate) fn plan_again_failed(s: &mut State, now: f64) {
    s.send(now, crate::model::Event::Create);
    s.model.create.of = IDEA.into();
    s.model.create.plan.load = crate::load::Load::Failed {
        error: crate::load::LoadError::Refused("falha de exemplo".into()),
        shown: Some(app::plan(IDEA, None)),
    };
}

/// The plan was said yes to.
pub(crate) fn confirmed(s: &mut State, now: f64) {
    planned(s, now);
    let command = Command::CreateProject {
        idea: IDEA.into(),
        parent: "/exemplo".into(),
        name: "jogo-de-ia".into(),
    };
    s.send(now, crate::model::Event::Write(command));
}

/// The project was made, and its steps are read.
pub(crate) fn made(s: &mut State, now: f64) {
    let project = "/exemplo/jogo-de-ia".to_string();
    s.send(now, crate::model::Event::Create);
    s.model.create.done = Some(app::created(project.clone()));
    let read = crate::model::Read::Setup(project);
    s.send(now, crate::model::Event::Again(read));
}

/// The words are searched for in the open conversation.
pub(crate) fn finds(s: &mut State, now: f64, words: &str) {
    s.finding = Some((session_key(0), rune::TextEdit::new(words)));
    s.send(now, crate::model::Event::FindHere(words.into()));
}

/// The picture the agent delivered is over the window.
pub(crate) fn shows_picture(s: &mut State, now: f64) {
    let all = crate::acts::gallery(s).into_iter();
    let mut delivered = all.filter(|(_, name)| name.as_deref() == Some("tela.svg"));
    if let Some((picture, _)) = delivered.next() {
        s.viewing = Some(picture.clone());
        s.surface = Some(crate::app::Surface::Picture);
        s.send(now, crate::model::Event::Show(picture));
    }
}

/// These panes one over the other beside the conversation. What each reads is its own.
pub(crate) fn shows_panes(s: &mut State, _: f64, panes: &[moe_core::tiles::Pane]) {
    for pane in panes {
        crate::panel::show(s, *pane);
    }
    let l = crate::panel::layout_mut(s).filter(|_| panes.len() > 1);
    if let Some(l) = l {
        l.toggle_side_split();
    }
}

/// One pane beside the conversation, with a Host of this kind.
pub(crate) fn pane(s: &mut State, scenario: Scenario, pane: moe_core::tiles::Pane) {
    use moe_core::tiles::Pane;
    talk(
        s,
        scenario,
        match pane {
            Pane::Changes => |s, now| shows_panes(s, now, &[Pane::Changes]),
            Pane::Tasks => |s, now| shows_panes(s, now, &[Pane::Tasks]),
            Pane::Activity => |s, now| shows_panes(s, now, &[Pane::Activity]),
            _ => |s, now| shows_panes(s, now, &[Pane::Terminal]),
        },
    );
}

/// The lines of the first changed file, with a comment on one of them.
pub(crate) fn reads_change(s: &mut State) {
    const PATH: &str = "src/loja/vitrine.rs";
    crate::changes::open_file(s, Some(PATH.into()));
    let comment = moe_core::diff::Comment {
        file: PATH.into(),
        kind: moe_core::diff::Kind::Add,
        no: 2,
        line: "let item_0 = vitrine.item(0);".into(),
        body: "Falta tratar a vitrine vazia.".into(),
    };
    crate::changes::draft_mut(s).comments.push(comment);
}

/// The file of the tasks with something written in it, which somebody else changed meanwhile.
pub(crate) fn writes_tasks(s: &mut State) {
    let draft = s.tasks.files.entry(PROJECTS[0].into()).or_default();
    draft.text.replace_text("[[task]]\nname = \"loja\"\n");
    draft.was = "antes".into();
}

/// The menu of the project or the group on this row.
pub(crate) fn menu_of(s: &mut State, row: &str) {
    crate::project::ask(s, row, None);
}

/// A sheet or a dialog about the first project.
pub(crate) fn shows(s: &mut State, now: f64, surface: crate::app::Surface) {
    s.at_row = Some(crate::tree::project_key(PROJECTS[0]));
    crate::project::show(s, now, surface);
}

/// The menu of a row, or a question about it.
pub(crate) fn asks(s: &mut State, surface: crate::app::Surface, of: &[usize]) {
    s.about = of.iter().map(|i| session_key(*i)).collect();
    s.at_row = of
        .first()
        .map(|i| crate::tree::session_key(&session_key(*i)));
    let (width, height) = moe_kit::WINDOW;
    s.menu_at = (
        width - moe_kit::DIALOG_W - moe_kit::DIALOG_W,
        height - moe_kit::DIALOG_W - moe_kit::BAR_H,
    );
    s.surface = Some(surface);
}

/// What an agent left running in the background.
const LEFT: &str = "Esperar a verificação do GitHub\nServidor de testes na porta 4000";

/// The question before that stops.
pub(crate) fn stops(s: &mut State) {
    let command = Command::SetSessionModel {
        session_id: session_key(0),
        agent: None,
        model: None,
        effort: None,
        script: Some(true),
        stop: false,
    };
    s.stops = Some((command, LEFT.into()));
    s.surface = Some(crate::app::Surface::Stops);
}

fn reconnecting() -> Link {
    Link::Reconnecting {
        attempt: 3,
        reason: "gone".into(),
    }
}

fn scene_on(s: &mut State, host: &TestHost, open: bool) {
    let glass = s.glass;
    *s = window(vec![host.named("Exemplo")]);
    s.glass = glass;
    s.open_first = open.then(|| session_key(0));
}

/// A Moe with two others on its line: one that is there, with conversations of its own, and one that is not.
pub(crate) fn computers(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    let host = host.with_first(5);
    host.on_the_line(&[("d-1", "Notebook"), ("d-2", "Oficina")]);
    host.away("d-2", true);
    scene_on(s, &host, false);
    s.goes_through(through_others(Scenario::Ready));
}

/// Each of the others is a Moe of its own, with the same projects as the first and other conversations.
fn through_others(scenario: Scenario) -> crate::app::Through {
    Box::new(move |id| {
        let host = TestHost::new(scenario).with_first(5).of(id);
        host.named("").connect
    })
}

/// The same after one of them was read and then fell: what is known of it stays, and it says so.
pub(crate) fn computer_fell(s: &mut State) {
    let host = TestHost::new(Scenario::Ready).with_first(5);
    host.on_the_line(&[("d-1", "Notebook")]);
    scene_on(s, &host, false);
    s.goes_through(through_others(Scenario::FallsListed));
}

/// Two computers with the first project in both. `there`: its new conversations start on the other one.
pub(crate) fn twins(s: &mut State, there: bool) {
    const SHOP: &str = "exemplo.test/ana/loja";
    let host = TestHost::new(Scenario::Ready).with_first(5);
    let host = host.of_repository(PROJECTS[0], SHOP);
    host.on_the_line(&[("d-1", "Notebook")]);
    scene_on(s, &host, false);
    s.goes_through(Box::new(move |id| {
        let far = TestHost::new(Scenario::Ready).with_first(5).of(id);
        let far = far.of_repository(PROJECTS[0], SHOP);
        if there {
            let chosen = (PROJECTS[0].to_string(), 1);
            far.with(|h| h.projects.chosen.extend([chosen]));
        }
        far.named("").connect
    }));
}

/// What was asked of the other one while it was off, in the list, and its form with `asks`. It is off since before the window opened.
pub(crate) fn twin_off(s: &mut State, asks: bool) {
    const SHOP: &str = "exemplo.test/ana/loja";
    let host = TestHost::new(Scenario::Ready).with_first(5);
    let host = host.of_repository(PROJECTS[0], SHOP);
    host.on_the_line(&[("d-1", "Notebook")]);
    host.away("d-1", true);
    scene_on(s, &host, false);
    s.goes_through(through_others(Scenario::Ready));
    let words = "Arruma o cálculo do frete para o Norte e roda os testes da loja";
    let kept = serde_json::json!({
        "waits": [{"machine": "d-1", "project": PROJECTS[0], "words": words}],
        "chosen": {SHOP: {"machine": "d-1", "project": PROJECTS[0], "at": 1}},
    });
    crate::twins::read(s, &kept);
    if asks {
        s.twins.form = Some(crate::twins::Form {
            n: 1,
            project: PROJECTS[0].into(),
            words: rune::TextEdit::new(words),
            of: None,
        });
        s.surface = Some(crate::app::Surface::Waits);
    }
}

/// The menu of the computers with two of them, both on, and the tasks on the other one.
pub(crate) fn two_computers(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    host.on_the_line(&[("d-2", "oficina"), ("d-3", "sala")]);
    host.away("d-3", true);
    host.tasks_at("oficina");
    scene_on(s, &host, true);
    s.goes_through(through_others(Scenario::Ready));
    s.once_listed = Some(|s, _| s.surface = Some(crate::app::Surface::Machine));
}

/// Somebody whose photo is a drawing the Host has.
fn ana(projects: &moe_proto::ProjectsReply) -> moe_proto::AccountOf {
    moe_proto::AccountOf {
        name: "Ana Clara Moreira".into(),
        at: "https://moe.example.com".into(),
        photo: projects.icons.values().next().cloned(),
    }
}

/// The names of a person and of a project that are longer than the sidebar.
pub(crate) fn long_names(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    host.with(|h| {
        h.projects.account = Some(moe_proto::AccountOf {
            name: "Maria Eduarda Albuquerque de Vasconcelos Figueiredo".into(),
            at: "https://moe.example.com".into(),
            photo: None,
        });
        let long = "Plataforma de atendimento e cobrança recorrente".to_string();
        h.projects.names.insert(PROJECTS[0].to_string(), long);
    });
    scene_on(s, &host, true);
}

/// A conversation with these settings on.
fn set_to(s: &mut State, scenario: Scenario, set: impl FnOnce(&mut Inner)) {
    let host = TestHost::new(scenario);
    host.with(set);
    scene_on(s, &host, true);
}

/// The list narrowed to the first project, with who works on it beside.
pub(crate) fn one_project(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    scene_on(s, &host, true);
    s.once_listed = Some(|s, now| {
        s.send(now, crate::model::Event::Focus(Some(PROJECTS[0].into())));
    });
}

pub(crate) fn tasks_full(s: &mut State) {
    set_to(s, Scenario::Cards, |h| h.kept.prefs.tasks_full = true);
}

/// Two works that report how far they got, and their list open under the chip.
pub(crate) fn progress(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    host.tells("Traduzindo a documentação para o inglês", "0.4");
    host.tells("Baixando o modelo", "0.8");
    scene_on(s, &host, true);
    s.once_listed = Some(|s, _| s.surface = Some(crate::app::Surface::Progress));
}

pub(crate) fn antigravity(s: &mut State) {
    set_to(s, Scenario::Steps, |h| {
        h.kept.prefs.chat_style = "antigravity".into();
    });
}

/// A conversation in the style "moe".
pub(crate) fn in_sight(s: &mut State, scenario: Scenario) {
    set_to(s, scenario, |h| h.kept.prefs.chat_style = "moe".into());
}

pub(crate) fn antigravity_asks(s: &mut State) {
    set_to(s, Scenario::Form, |h| {
        h.kept.prefs.chat_style = "antigravity".into();
    });
}

pub fn state(scenario: Scenario) -> State {
    window(vec![TestHost::new(scenario).named("Exemplo")])
}

/// A window over these test Hosts, on the first one.
pub fn window(connections: Vec<Connection>) -> State {
    let mut s = State::new(Lang::PtBr, connections);
    // The Host's page is smaller; here the whole conversation comes at once, to scroll all of it.
    s.model.page = ITEMS;
    s
}

/// The Host a test drives while the window is open: it answers, fails, holds the answers back until [`TestHost::release`] (late, or never),
/// sends live events and loses the link. Clones are the same Host.
#[derive(Clone)]
pub struct TestHost(Arc<Mutex<Inner>>);

struct Inner {
    scenario: Scenario,
    waker: Option<Waker>,
    link: Option<Link>,
    /// Requests that wait for [`TestHost::release`].
    held: Vec<(RequestId, Command)>,
    out: Vec<Envelope>,
    /// How many times a window connected.
    connected: usize,
    /// How many times a window asked for it to be opened.
    opened: usize,
    projects: ProjectsReply,
    sessions: Vec<SessionInfo>,
    /// The branch every folder is on.
    branch: String,
    notices: Vec<Notice>,
    /// What waits for the agent of every session.
    queue: Vec<QueuedMessage>,
    /// What the box of every session offers, and where the tasks of every project run.
    composer: Composer,
    machine: Option<String>,
    /// The pull requests every session waits for.
    watches: Vec<Watch>,
    peers: Vec<Peer>,
    /// What the machines are called.
    names: std::collections::BTreeMap<String, String>,
    /// The last thing an agent asked, and where.
    asked: Option<(usize, Item)>,
    cards: Vec<CardView>,
    talks: board::Talks,
    side: panels::Side,
    /// How many times the window looked for answers since a pane was read.
    looks: Option<u32>,
    /// The link is gone once the talk of an issue was read.
    falls_on_talk: bool,
    /// The made-up review of the issue of the scenes of its page in parts.
    review: Option<Box<pr::Made>>,
    beside: beside::Held,
    kept: settings::Kept,
    sheets: board::Sheets,
    moving: moving::Side,
    /// The writes that arrived.
    wrote: Vec<Command>,
    /// All that was asked for, in order.
    sent: Vec<Command>,
}

fn is_write(cmd: &Command) -> bool {
    panels::is_write(cmd)
        || board::is_setting(cmd)
        || beside::is_write(cmd)
        || crate::settings::what(cmd).is_some()
        || matches!(
            cmd,
            Command::EditSidebar { .. }
                | Command::ReplyInGroup { .. }
                | Command::MarkHubSeen { .. }
                | Command::MoveSession { .. }
                | Command::NewSession { .. }
                | Command::ForkSession { .. }
                | Command::ExportSession { .. }
                | Command::RenameSession { .. }
                | Command::Archive { .. }
                | Command::DeleteSessions { .. }
                | Command::PromoteOrchestrator { .. }
                | Command::Stop { .. }
                | Command::OpenFolder { .. }
                | Command::AddProject { .. }
                | Command::NewProject { .. }
                | Command::StartOrchestrator { .. }
                | Command::EditProject { .. }
                | Command::RemoveProject { .. }
                | Command::SwitchBranch { .. }
                | Command::DismissNotice { .. }
                | Command::ActNotice { .. }
                | Command::SetGithubBoard { .. }
                | Command::SendSuggestion { .. }
                | Command::AnswerPlan { .. }
                | Command::ActOnQueued { .. }
                | Command::ForkSessionAt { .. }
                | Command::RewindSession { .. }
                | Command::RetryMessage { .. }
                | Command::EditMessage { .. }
                | Command::OpenArtifact { .. }
                | Command::CancelTask { .. }
                | Command::CancelWatch { .. }
                | Command::Send { .. }
                | Command::AnswerPermission { .. }
                | Command::Cancel { .. }
                | Command::SetSessionModel { .. }
                | Command::SetPermMode { .. }
                | Command::SetContract { .. }
                | Command::MigrateSession { .. }
                | Command::SetTaskPlace { .. }
                | Command::RunProjectHere { .. }
                | Command::WakeSession { .. }
                | Command::ClearSession { .. }
                | Command::RememberRule { .. }
                | Command::UploadBlob { .. }
                | Command::UploadFile { .. }
                | Command::UploadChunk { .. }
                | Command::UploadFinish { .. }
                | Command::MoveCard { .. }
                | Command::StartCard { .. }
                | Command::QueueCard { .. }
                | Command::StopCard { .. }
                | Command::EditCard { .. }
                | Command::DecideCard { .. }
                | Command::CommentCard { .. }
                | Command::RetryComment { .. }
                | Command::MarkCardMember { .. }
                | Command::RefuseCard { .. }
                | Command::AcknowledgeConsequences { .. }
                | Command::AnswerDraft { .. }
                | Command::EditParts { .. }
                | Command::IntegrateCard { .. }
                | Command::SetCardPublic { .. }
                | Command::LinkDesign { .. }
                | Command::MarkDesignSeen { .. }
                | Command::CreateBundle { .. }
                | Command::EditBundle { .. }
                | Command::MigrateSessions { .. }
                | Command::StartChat { .. }
                | Command::CreateProject { .. }
        )
}

impl TestHost {
    pub fn new(scenario: Scenario) -> Self {
        let (mut projects, sessions) = lists(scenario);
        if scenario == Scenario::HubTalk {
            projects.account = Some(ana(&projects));
        }
        Self(Arc::new(Mutex::new(Inner {
            projects,
            sessions,
            branch: BRANCHES[0].into(),
            notices: notices(),
            queue: if matches!(scenario, Scenario::Queue | Scenario::OldQueue) {
                kinds::queue()
            } else {
                Vec::new()
            },
            composer: kinds::composer(scenario == Scenario::Asleep),
            machine: None,
            peers: Vec::new(),
            names: std::collections::BTreeMap::new(),
            watches: if scenario == Scenario::Cards {
                vec![Watch {
                    id: "w1".into(),
                    target: "exemplo/proj-a#7".into(),
                    state: "watching".into(),
                }]
            } else {
                Vec::new()
            },
            asked: {
                let all = transcript(scenario).into_iter().enumerate();
                all.rev()
                    .find(|(_, i)| matches!(i, Item::Permission(p) if p.answer.is_none()))
            },
            cards: match scenario {
                Scenario::Board
                | Scenario::BoardLong
                | Scenario::SheetsNoAnswer
                | Scenario::SheetsFail
                | Scenario::SheetsEmpty
                | Scenario::MachinesFree
                | Scenario::MachinesFull
                | Scenario::MachinesProjectFull => board::all(scenario == Scenario::BoardLong),
                Scenario::BoardEmpty => Vec::new(),
                Scenario::Drafts => {
                    let mut all = board::all(false);
                    all.extend(board::drafts());
                    all
                }
                _ => cards(),
            },
            talks: board::Talks::default(),
            side: panels::Side::new(scenario),
            looks: None,
            falls_on_talk: false,
            review: None,
            beside: beside::Held::new(
                scenario == Scenario::BesideEmpty,
                scenario == Scenario::Beside,
            ),
            kept: match scenario {
                Scenario::SettingsEmpty => settings::Kept::bare(),
                Scenario::New => settings::Kept::fresh(),
                _ => settings::Kept::new(),
            },
            sheets: board::Sheets::new(scenario),
            moving: moving::Side::default(),
            wrote: Vec::new(),
            sent: Vec::new(),
            scenario,
            waker: None,
            link: None,
            held: Vec::new(),
            out: Vec::new(),
            connected: 0,
            opened: 0,
        })))
    }

    /// Its computer is in the account of somebody, whose photo is the drawing this Host has.
    pub fn in_account(self) -> Self {
        self.with(|h| {
            h.projects.account = Some(ana(&h.projects));
        });
        self
    }

    /// This project is of this repository, as another Host may say of one of its own.
    pub fn of_repository(self, project: &str, repository: &str) -> Self {
        self.with(|h| {
            let all = &mut h.projects.repositories;
            all.insert(project.into(), repository.into());
        });
        self
    }

    /// The same Host with nothing at work, so that no dot breathes.
    pub fn at_rest(self) -> Self {
        self.with(|h| {
            for s in &mut h.sessions {
                s.status = SessionStatus::Idle;
                s.plan.clear();
            }
        });
        self
    }

    /// The same Host with conversations of its own: their keys start with this, and their names end with it.
    pub fn of(self, name: &str) -> Self {
        self.with(|h| {
            for s in &mut h.sessions {
                s.session_id = format!("{name}-{}", s.session_id);
                s.title = format!("{} {name}", s.title);
                s.parent = s.parent.take().map(|p| format!("{name}-{p}"));
            }
            for c in &mut h.cards {
                c.worker = c.worker.take().map(|w| format!("{name}-{w}"));
            }
        });
        self
    }

    /// The same Host with no more conversations than this.
    pub fn with_first(self, many: usize) -> Self {
        self.with(|h| h.sessions.truncate(many));
        self
    }

    /// Moes on the line of this one, each with its id and its name.
    pub fn on_the_line(&self, all: &[(&str, &str)]) {
        let peer = |(id, name): &(&str, &str)| Peer {
            id: (*id).into(),
            name: (*name).into(),
            since: 0,
            away: false,
            kind: Some(if *id == "d-1" { "mac" } else { "server" }.into()),
        };
        self.with(|h| h.peers = all.iter().map(peer).collect());
    }

    /// The one of this id is not on the line for now, or is again.
    pub fn away(&self, id: &str, away: bool) {
        self.with(|h| {
            let peer = h.peers.iter_mut().find(|p| p.id == id);
            peer.expect("it was on the line").away = away;
        });
    }

    /// The files were read again for the map, and `total` has one user less.
    pub fn map_reads_again(&self) {
        self.with(|h| h.sheets.map_reads_again());
    }

    /// Every file of the code ends with this from now on.
    pub fn code_ends(&self, text: &str) {
        self.with(|h| h.sheets.wrote = text.into());
    }

    /// The map of the symbols of this project is so from now on.
    pub fn map_is(&self, project: &str, state: moe_proto::MapState) {
        self.with(|h| h.sheets.map_is(project, state));
    }

    pub fn named(&self, name: &str) -> Connection {
        let (host, closed) = (self.clone(), self.clone());
        Connection {
            name: name.into(),
            connect: Box::new(move |waker| {
                host.with(|h| {
                    h.waker = Some(waker);
                    h.connected += 1;
                    h.moving.client += 1;
                    // What an older client was still owed is not for this one.
                    h.held.clear();
                    h.out.clear();
                });
                Box::new(TestClient {
                    host: host.clone(),
                    next: 1,
                })
            }),
            open_host: Some(Box::new(move || closed.with(|h| h.opened += 1))),
            peer: None,
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let done = f(&mut inner);
        if let Some(wake) = inner.waker.clone().filter(|_| !inner.out.is_empty()) {
            wake();
        }
        done
    }

    /// An engine was installed on its computer, or somebody signed in.
    pub fn engine(&self, agent: &str, there: bool, signed: bool) {
        self.with(|h| h.kept.engine(agent, there, signed));
    }

    /// How it treats the requests from now on.
    pub fn set(&self, scenario: Scenario) {
        self.with(|h| h.scenario = scenario);
    }

    /// Answers the requests it holds, the last one first when `newest_first`.
    pub fn release(&self, newest_first: bool) {
        self.with(|h| {
            let mut held = std::mem::take(&mut h.held);
            if newest_first {
                held.reverse();
            }
            for (id, cmd) in held {
                h.reply(id, &cmd);
            }
        });
    }

    /// Another window changed something.
    pub fn write(&self, cmd: &Command) {
        let done = self.with(|h| h.write(cmd));
        debug_assert!(done.is_ok(), "{cmd:?}");
    }

    /// What is said on an issue is this from now on, and whoever has it open is told.
    pub fn talk_is(&self, talk: moe_proto::CardTalk) {
        self.with(|h| {
            let of = h.cards.iter().find(|c| c.id == talk.card).cloned();
            h.talks.set(talk);
            if let Some(card) = of {
                h.push(1, Event::CardChanged { card });
            }
        });
    }

    /// Who the open round still waits for gives this verdict, and the card is said, unchanged, as the Host does.
    pub fn verdict_of_issue(&self, verdict: &str) {
        self.with(|h| {
            let Some(made) = h.review.as_mut() else {
                return;
            };
            let id = made.reviews.card;
            let last = made.reviews.rounds.last_mut();
            let mut waiting = last.into_iter().flat_map(|r| &mut r.reviews);
            if let Some(one) = waiting.find(|v| v.verdict.is_empty()) {
                one.verdict = verdict.into();
            }
            if let Some(card) = h.cards.iter().find(|c| c.id == id).cloned() {
                h.push(1, Event::CardChanged { card });
            }
        });
    }

    /// The shell of this tab says one more line, or ends.
    pub fn says(&self, tab: &str, line: &str) {
        self.with(|h| {
            h.side.says(tab, line.into());
            h.tell_screens();
        });
    }

    pub fn ends(&self, tab: &str) {
        self.with(|h| {
            h.side.ends(tab);
            h.tell_screens();
        });
    }

    /// The agent rewrites the lines it had added, as many as they were.
    pub fn rewrites(&self, calls: &str) {
        self.with(|h| h.side.calls(calls));
    }

    /// Somebody else writes the file of the tasks.
    pub fn writes_tasks(&self, text: &str) {
        let project = PROJECTS[0].into();
        let text = text.into();
        let write = Command::SetProjectTasks { project, text };
        self.with(|h| h.side.write(&write).unwrap().unwrap());
    }

    /// The folder of every session is on its base branch.
    pub fn on_base(self) -> Self {
        self.with(|h| h.side.on_base());
        self
    }

    /// The person gave the machine that the tasks know as `place` this name.
    pub fn calls(&self, place: &str, name: &str) {
        self.with(|h| h.names.insert(place.into(), name.into()));
    }

    /// The tasks of the projects run on this machine.
    pub fn tasks_at(&self, machine: &str) {
        self.with(|h| h.machine = Some(machine.into()));
    }

    /// All that arrived, in order.
    pub fn sent(&self) -> Vec<Command> {
        self.with(|h| h.sent.clone())
    }

    /// The writes that arrived, in order.
    pub fn wrote(&self) -> Vec<Command> {
        self.with(|h| h.wrote.clone())
    }

    /// A session of its list changes, and it tells.
    pub fn change(&self, session: SessionInfo) {
        self.with(|h| {
            let old = |s: &&mut SessionInfo| s.session_id == session.session_id;
            if let Some(old) = h.sessions.iter_mut().find(old) {
                *old = session.clone();
            }
            h.push(1, Event::SessionUpserted { session });
        });
    }

    /// A device uses the pairing code.
    pub fn pairs(&self) {
        self.with(|h| h.kept.pair());
    }

    /// A device uses the code of the other machine, which this one only hears of.
    pub fn pairs_there(&self, name: &str) {
        self.with(|h| h.kept.pair_there(name));
    }

    /// These are the tasks on the other machine now: the name of each, and whether it waits.
    pub fn tasks(&self, all: &[(&str, bool)]) {
        self.with(|h| h.sheets.run(all));
    }

    /// Something reports how far it got: a notice with a bar and no buttons.
    pub fn tells(&self, title: &str, done: &str) {
        self.with(|h| {
            let mut told = notices().swap_remove(0);
            told.id = title.into();
            told.notice.title = title.into();
            told.notice.progress =
                moe_core::notice::Progress::Fraction(done.parse().unwrap_or_default());
            told.notice.buttons = Vec::new();
            told.open = true;
            h.notices.push(told);
        });
    }

    /// Somebody else changes the first file of rules.
    pub fn touches_rules(&self) {
        self.with(|h| h.kept.touch());
    }

    /// A live event.
    pub fn emit(&self, event: Event) {
        self.with(|h| {
            if let Event::ItemAppended { index, item, .. } | Event::ItemUpdated { index, item, .. } =
                &event
                && matches!(item, Item::Permission(_))
            {
                h.asked = Some((*index, item.clone()));
            }
            h.push(1, event);
        });
    }

    pub fn connected(&self) -> usize {
        self.with(|h| h.connected)
    }

    pub fn opened(&self) -> usize {
        self.with(|h| h.opened)
    }

    /// The link changes. When it is not up, what was in flight fails the way `WsClient` fails it: `not_available`, outside the sequence.
    pub fn link(&self, link: Link) {
        self.with(|h| {
            h.link = Some(link);
            if h.down() {
                for (id, _) in std::mem::take(&mut h.held) {
                    h.lose(id);
                }
            }
            if let Some(wake) = &h.waker {
                wake();
            }
        });
    }
}

impl Inner {
    /// Something may have changed on a screen somebody waits for.
    fn tell_screens(&mut self) {
        let screen = |c: &Command| matches!(c, Command::ReadTerm { .. });
        let side = &self.side;
        let ready = |(_, c): &mut (RequestId, Command)| screen(c) && !side.waits(c);
        let ready: Vec<_> = self.held.extract_if(.., ready).collect();
        for (id, cmd) in ready {
            self.reply(id, &cmd);
        }
    }

    fn down(&self) -> bool {
        matches!(
            self.link,
            Some(Link::Reconnecting { .. } | Link::Absent | Link::Refused(_))
        )
    }

    fn push(&mut self, seq: u64, event: Event) {
        self.out.push(Envelope { seq, ..told(event) });
    }

    fn lose(&mut self, id: RequestId) {
        let error = ProtoError::new(ErrorCode::NotAvailable, "not connected");
        self.push(
            0,
            Event::Error {
                id: Some(id),
                error,
            },
        );
    }

    /// Does what the command says, as the real one: a list that is asked for afterwards has the change.
    fn reply(&mut self, id: RequestId, cmd: &Command) {
        if moving::is_step(cmd) {
            return self.step_of_move(id, cmd);
        }
        let done = match cmd {
            _ if is_write(cmd) => {
                self.wrote.push(cmd.clone());
                if self.scenario == Scenario::Refuses {
                    Err(refusal(cmd))
                } else {
                    self.write(cmd)
                }
            }
            Command::ListSessions { .. } if self.scenario != Scenario::Fails => Ok(SessionsReply {
                note: None,
                sessions: self.sessions.clone(),
            }
            .into()),
            Command::ListProjects if self.scenario != Scenario::ProjectsFail => {
                Ok(self.projects.clone().into())
            }
            Command::ListBranches { .. } | Command::ListNotices
                if self.scenario == Scenario::Fails =>
            {
                Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"))
            }
            Command::ListBranches { .. } => Ok(BranchesReply {
                current: Some(self.branch.clone()),
                branches: BRANCHES.map(String::from).into(),
            }
            .into()),
            Command::ListNotices => Ok(NoticesReply {
                notices: self.notices.clone(),
            }
            .into()),
            Command::ListPeers => Ok(Peers {
                peers: self.peers.clone(),
                here: Some("server".into()),
                names: self.names.clone(),
            }
            .into()),
            Command::GetComposer { .. } => Ok(Composer {
                queued: self.queue.clone(),
                watches: self.watches.clone(),
                ..self.composer.clone()
            }
            .into()),
            Command::BoardSnapshot { .. } if self.scenario != Scenario::BoardFails => {
                Ok(BoardSnapshotReply {
                    version: 1,
                    cards: self.cards.clone(),
                }
                .into())
            }
            _ if let Some(made) = self.review.as_deref().and_then(|m| m.answer(cmd)) => Ok(made),
            Command::GetCardTalk { card } => Ok(self.talks.of(*card).into()),
            Command::GetCardReviews { card } => Ok(moe_proto::CardReviews {
                card: *card,
                ..Default::default()
            }
            .into()),
            Command::GetCardChanges { card } => Ok(moe_proto::CardChanges {
                card: *card,
                ..Default::default()
            }
            .into()),
            Command::GetCard { .. }
            | Command::GetCardLog { .. }
            | Command::ListDesignFrames { .. } => board::answer(cmd, &self.cards),
            _ if board::is_of_sheets(cmd) && self.scenario == Scenario::SheetsFail => {
                Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"))
            }
            _ if board::is_of_sheets(cmd) => self.sheets.answer(cmd),
            Command::ListPlaces { .. } => Ok(Places {
                system: "linux".into(),
                machines: vec!["oficina".into()],
                task_machine: self.machine.clone(),
            }
            .into()),
            _ if beside::is_read(cmd) => {
                if self.scenario == Scenario::BesideFails {
                    Err(beside::refusal(cmd))
                } else {
                    beside::answer(cmd, &mut self.beside)
                }
            }
            Command::GetTranscriptPage { session_id, .. } if session_id == beside::SIDE => {
                Ok(page(beside::talk()).into())
            }
            _ if self.scenario == Scenario::SettingsFail && settings_read(self, cmd) => {
                Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"))
            }
            // The bots of the box, which these scenes are about.
            Command::GetPreferences
                if matches!(self.scenario, Scenario::NoBots | Scenario::GroupFails) =>
            {
                answer(cmd, self.scenario)
            }
            _ => {
                let of_panes = self.side.answer(cmd, self.scenario);
                let known = of_panes.or_else(|| self.kept.answer(cmd));
                known.unwrap_or_else(|| answer(cmd, self.scenario))
            }
        };
        self.answer(id, done);
    }

    fn write(&mut self, cmd: &Command) -> Result<Reply, ProtoError> {
        // Both have it: the page of the settings and the pane of the changes.
        if let Command::SetBlastRadius { .. } = cmd {
            self.side.write(cmd);
        }
        if let Command::SetPreference {
            preference: Preference::MoveConversations(on),
        } = cmd
        {
            self.moving.put(*on);
            self.push(0, Event::MovesChanged);
        }
        if let Some(done) = self.kept.write(cmd) {
            return done;
        }
        let about = crate::writes::about(cmd);
        // As the real one: one id it does not know, or an empty one, and nothing is done.
        let known = |id: &String| self.sessions.iter().any(|s| s.session_id == *id);
        if !about.iter().all(known) {
            return Err(refusal(cmd));
        }
        if beside::is_write(cmd) {
            if self.scenario == Scenario::BesideFails {
                return Err(beside::refusal(cmd));
            }
            return beside::answer(cmd, &mut self.beside);
        }
        let what = crate::writes::what(cmd, &self.sessions);
        crate::writes::apply(cmd, what, &mut self.projects, &mut self.sessions);
        if let Some(card) = self.talks.write(cmd) {
            let of = self.cards.iter().find(|c| c.id == card).cloned();
            let card = of.ok_or_else(|| refusal(cmd))?;
            self.push(1, Event::CardChanged { card });
            return Ok(Reply::Ack);
        }
        if crate::writes::card_of(cmd).is_some() || matches!(cmd, Command::CreateBundle { .. }) {
            let (reply, changed) = board::write(cmd, &mut self.cards)?;
            for card in changed {
                self.push(1, Event::CardChanged { card });
            }
            return Ok(reply);
        }
        if let Some(done) = self.side.write(cmd) {
            return done;
        }
        if board::is_setting(cmd) {
            return self.sheets.write(cmd);
        }
        let of = self
            .sessions
            .iter()
            .position(|s| about.contains(&s.session_id));
        match cmd {
            Command::NewSession { .. }
            | Command::ForkSession { .. }
            | Command::ForkSessionAt { .. }
            | Command::NewProject { .. }
            | Command::StartOrchestrator { .. } => {
                let old = of.map(|at| self.sessions[at].clone());
                let mut new = old.unwrap_or_else(|| session(self.sessions.len()));
                new.session_id = format!("new{}", self.sessions.len());
                (new.status, new.turns) = (SessionStatus::Idle, 0);
                if let Command::NewSession { cwd, .. } = cmd {
                    (new.title, new.cwd) = ("Nova sessão".into(), cwd.clone());
                    new.place = Some(SessionPlace {
                        role: "chat".into(),
                        ..SessionPlace::default()
                    });
                }
                if let Command::NewProject { path: cwd }
                | Command::StartOrchestrator { project: cwd } = cmd
                {
                    (new.title, new.cwd) = ("Orquestrador".into(), cwd.clone());
                    new.place = Some(SessionPlace {
                        role: "coordinator".into(),
                        ..SessionPlace::default()
                    });
                }
                self.sessions.push(new.clone());
                let session_id = new.session_id.clone();
                self.push(1, Event::SessionUpserted { session: new });
                Ok(SessionStarted {
                    session_id,
                    status: "idle".into(),
                }
                .into())
            }
            // The conversation of a scenario never changes; what the real Host does to it is tested over the real one.
            Command::RewindSession { index, .. } | Command::EditMessage { index, .. } => {
                match transcript(self.scenario).into_iter().nth(*index) {
                    Some(Item::User { text, .. }) => Ok(Draft {
                        text,
                        images: vec![],
                        files: vec![],
                    }
                    .into()),
                    _ => Err(refusal(cmd)),
                }
            }
            Command::StartChat { project, message } => {
                let mut new = session(self.sessions.len());
                new.session_id = format!("new{}", self.sessions.len());
                (new.status, new.turns) = (SessionStatus::Idle, 1);
                new.title.clone_from(message);
                new.cwd = project.clone().unwrap_or_default();
                new.place = Some(SessionPlace {
                    role: "chat".into(),
                    in_chats: project.is_none(),
                    ..SessionPlace::default()
                });
                self.sessions.push(new.clone());
                let session_id = new.session_id.clone();
                self.push(1, Event::SessionUpserted { session: new });
                Ok(SessionStarted {
                    session_id,
                    status: "idle".into(),
                }
                .into())
            }
            Command::CreateProject { parent, name, .. } => {
                let project = format!("{parent}/{name}");
                self.projects.projects.push(project.clone());
                Ok(app::created(project).into())
            }
            Command::CancelWatch { watch, .. } => {
                self.watches.retain(|w| w.id != *watch);
                Ok(Reply::Ack)
            }
            Command::ExportSession { session_id } => Ok(Markdown {
                markdown: format!("# {session_id}\n\nTexto de exemplo.\n"),
            }
            .into()),
            Command::SwitchBranch { branch, .. } => {
                self.branch.clone_from(branch);
                Ok(Reply::Ack)
            }
            Command::DismissNotice { id, .. } | Command::ActNotice { id, .. } => {
                let told = self.notices.iter_mut().filter(|n| n.id == *id);
                told.for_each(|n| n.open = false);
                Ok(Reply::Ack)
            }
            Command::ActOnQueued {
                message, action, ..
            } => {
                let mut reply = Reply::Ack;
                match action {
                    QueuedAction::Edit => {
                        let at = self.queue.iter().position(|m| m.id == *message);
                        let taken = at.map(|at| self.queue.remove(at));
                        reply = Draft {
                            text: taken.map(|m| m.text).unwrap_or_default(),
                            images: vec![],
                            files: vec![],
                        }
                        .into();
                    }
                    QueuedAction::SendNow => {
                        let mut all = self.queue.iter_mut();
                        if let Some(m) = all.find(|m| m.id == *message) {
                            m.steering = true;
                        }
                    }
                    QueuedAction::Remove => {
                        self.queue.retain(|m| m.id != *message);
                    }
                }
                Ok(reply)
            }
            // At work or asleep, the message waits; otherwise it is the next item.
            Command::Send {
                session_id,
                message,
                files,
                images,
                ..
            } => {
                let works = of.is_some_and(|at| crate::tree::running(&self.sessions[at]));
                // A Host holds what is sent while the account sleeps.
                let waits = works || self.composer.asleep_until.is_some();
                let delivery = if waits { "queued" } else { "sent" };
                if waits {
                    self.queue.push(QueuedMessage {
                        id: 100 + self.queue.len() as u64,
                        text: message.clone(),
                        images: images.len(),
                        files: files.len(),
                        system: None,
                        steering: false,
                        changing: false,
                        pictures: Vec::new(),
                    });
                } else {
                    let item = Item::User {
                        text: message.clone(),
                        images: vec![],
                        files: files.clone(),
                        at: 0,
                        system: None,
                    };
                    let index = transcript(self.scenario).len();
                    let session_id = session_id.clone();
                    self.push(
                        1,
                        Event::ItemAppended {
                            session_id,
                            index,
                            item,
                        },
                    );
                }
                Ok(Delivered {
                    delivery: delivery.into(),
                    message: String::new(),
                }
                .into())
            }
            // The real one tells the answer before it says yes.
            Command::AnswerPermission {
                session_id, index, ..
            } => {
                let asked = self.asked.take_if(|(at, _)| at == index);
                if let Some((index, Item::Permission(mut p))) = asked {
                    p.answer = Some("Respondido".into());
                    let (session_id, item) = (session_id.clone(), Item::Permission(p));
                    self.push(
                        1,
                        Event::ItemUpdated {
                            session_id,
                            index,
                            item,
                        },
                    );
                }
                Ok(Reply::Ack)
            }
            Command::SetSessionModel { .. } | Command::SetPermMode { .. } => {
                crate::chin::choose(cmd, &mut self.composer);
                Ok(Reply::Ack)
            }
            Command::SetContract { files, .. } => {
                if let Some(at) = of {
                    let place = self.sessions[at].place.as_mut();
                    if let Some(c) = place.and_then(|p| p.contract.as_mut()) {
                        c.files.clone_from(files);
                    }
                    let session = self.sessions[at].clone();
                    self.push(1, Event::SessionUpserted { session });
                }
                Ok(Reply::Ack)
            }
            Command::MigrateSession { agent, .. } => {
                self.composer.agent.clone_from(agent);
                (self.composer.model, self.composer.effort) = (None, None);
                Ok(Reply::Ack)
            }
            Command::SetTaskPlace { project, machine } => {
                self.machine.clone_from(machine);
                self.sheets.place(project, machine.as_deref());
                Ok(Reply::Ack)
            }
            Command::WakeSession { .. } => {
                self.composer.asleep_until = None;
                Ok(Reply::Ack)
            }
            Command::ClearSession { .. }
            | Command::RememberRule { .. }
            | Command::RunProjectHere { .. } => Ok(Reply::Ack),
            Command::Cancel { .. } => {
                if let Some(at) = of {
                    self.sessions[at].status = SessionStatus::Idle;
                    let session = self.sessions[at].clone();
                    self.push(1, Event::SessionUpserted { session });
                }
                Ok(MessageReply {
                    message: String::new(),
                }
                .into())
            }
            Command::AnswerPlan {
                session_id,
                index,
                go,
                picks,
                ..
            } => {
                let was = transcript_of(session_id, self.scenario)
                    .into_iter()
                    .nth(*index);
                if let Some(Item::Artifact {
                    id,
                    version,
                    plan: Some(plan),
                }) = was
                {
                    let answer = Some(moe_core::artifact::PlanAnswer {
                        go: *go,
                        at: u64::try_from(ago(0)).unwrap_or(0),
                        said: None,
                        picks: picks.clone(),
                    });
                    let plan = Some(moe_core::artifact::Plan { answer, ..plan });
                    let item = Item::Artifact { id, version, plan };
                    self.push(
                        1,
                        Event::ItemUpdated {
                            session_id: session_id.clone(),
                            index: *index,
                            item,
                        },
                    );
                }
                Ok(Reply::Ack)
            }
            Command::SendSuggestion { session_id, index } => {
                if let Some(Item::Orchestrator { decision, .. }) =
                    transcript(self.scenario).into_iter().nth(*index)
                {
                    let item = Item::Orchestrator {
                        decision,
                        sent: true,
                    };
                    self.push(
                        1,
                        Event::ItemUpdated {
                            session_id: session_id.clone(),
                            index: *index,
                            item,
                        },
                    );
                }
                Ok(Reply::Ack)
            }
            // The real one tells what it did to a session before it answers.
            Command::Stop { .. } | Command::Archive { .. } | Command::RenameSession { .. } => {
                if let Some(at) = of {
                    if matches!(cmd, Command::Stop { .. }) {
                        self.sessions[at].status = SessionStatus::Idle;
                    }
                    let session = self.sessions[at].clone();
                    self.push(1, Event::SessionUpserted { session });
                }
                Ok(Reply::Ack)
            }
            _ => Ok(Reply::Ack),
        }
    }

    fn answer(&mut self, id: RequestId, answer: Result<Reply, ProtoError>) {
        let event = match answer {
            Ok(reply) => Event::Reply { id, reply },
            Err(error) => Event::Error {
                id: Some(id),
                error,
            },
        };
        self.push(1, event);
    }
}

fn settings_read(h: &Inner, cmd: &Command) -> bool {
    h.kept.answer(cmd).is_some()
}

/// What it says when it takes no write.
fn refusal(cmd: &Command) -> ProtoError {
    let (code, reason) = match cmd {
        Command::EditSidebar {
            edit:
                LayoutOp::CreateGroup(_)
                | LayoutOp::RenameGroup(..)
                | LayoutOp::DeleteGroup(_)
                | LayoutOp::MoveGroup(..),
        } => (ErrorCode::NotFound, Reason::GroupNotFound),
        Command::NewProject { .. } => (ErrorCode::BadRequest, Reason::WorkerWorktree),
        Command::AddProject { .. } => (ErrorCode::BadRequest, Reason::FolderMissing),
        Command::StartOrchestrator { .. } | Command::RemoveProject { .. } => {
            (ErrorCode::NotFound, Reason::ProjectNotFound)
        }
        Command::EditProject { .. } => (ErrorCode::Conflict, Reason::CodeTaken),
        Command::SwitchBranch { .. } => (ErrorCode::NotFound, Reason::BranchNotFound),
        Command::DismissNotice { .. } | Command::ActNotice { .. } => {
            (ErrorCode::NotFound, Reason::NoticeGone)
        }
        Command::EditSidebar { .. }
        | Command::MoveSession { .. }
        | Command::SetGithubBoard { .. } => (ErrorCode::NotFound, Reason::ProjectNotFound),
        Command::ActOnQueued { .. } => (ErrorCode::Conflict, Reason::QueuedGone),
        Command::SendSuggestion { .. } => (ErrorCode::NotFound, Reason::SuggestionGone),
        Command::AnswerPlan { .. } | Command::AnswerDraft { .. } => {
            (ErrorCode::Conflict, Reason::PlanGone)
        }
        Command::NewSession { .. } => (ErrorCode::BadRequest, Reason::FolderMissing),
        Command::PromoteOrchestrator { .. } => (ErrorCode::Conflict, Reason::OrchestratorExists),
        Command::OpenFolder { .. } => (ErrorCode::NotFound, Reason::AppMissing),
        Command::RewindSession { files: true, .. } => {
            (ErrorCode::NotFound, Reason::CheckpointMissing)
        }
        Command::RetryMessage { .. } => (ErrorCode::Conflict, Reason::TurnRunning),
        Command::SetSessionModel {
            script: Some(_),
            stop: false,
            ..
        } => {
            return ProtoError::because(ErrorCode::Conflict, Reason::WorkInBackground, LEFT);
        }
        Command::ForkSessionAt { .. }
        | Command::EditMessage { .. }
        | Command::RewindSession { .. } => (ErrorCode::NotFound, Reason::MessageNotFound),
        Command::OpenArtifact { .. } => (ErrorCode::BadRequest, Reason::ArtifactNotOpenable),
        Command::CancelTask { .. } => (ErrorCode::Conflict, Reason::TaskNotCancellable),
        Command::CancelWatch { .. } => (ErrorCode::NotFound, Reason::WatcherNotFound),
        Command::MoveCard { .. } | Command::EditCard { .. } => {
            (ErrorCode::Conflict, Reason::CardWrongLane)
        }
        Command::StartCard { .. } => (ErrorCode::Conflict, Reason::LimitReached),
        Command::IntegrateCard { .. } => (ErrorCode::Conflict, Reason::CheckoutNotReady),
        _ if beside::is_write(cmd) => return beside::refusal(cmd),
        Command::StartChat { .. } => (ErrorCode::BadRequest, Reason::BotNotFound),
        Command::CreateProject { .. } => (ErrorCode::Conflict, Reason::FolderExists),
        Command::WatchPr { .. } => (ErrorCode::BadRequest, Reason::PullRequestInvalid),
        Command::PauseWatcher { .. } | Command::RemoveWatcher { .. } => {
            (ErrorCode::NotFound, Reason::WatcherNotFound)
        }
        Command::SetWorkerLimit { .. } => (ErrorCode::BadRequest, Reason::LimitInvalid),
        Command::SetMachineWorkerLimit { .. } => (ErrorCode::NotFound, Reason::MachineNotFound),
        Command::SetTeamPick { .. } | Command::SetCouncilPick { .. } => {
            (ErrorCode::BadRequest, Reason::RoleUnknown)
        }
        Command::SetBaseBranch { .. } => (ErrorCode::NotFound, Reason::BranchNotFound),
        Command::SetProjectRules { .. } => {
            let why = "linha 2: falta fechar as aspas";
            return ProtoError::because(ErrorCode::BadRequest, Reason::RulesInvalid, why);
        }
        Command::CouncilOverturn { .. } => (ErrorCode::Conflict, Reason::AlreadyOverturned),
        Command::MigrateSessions { .. } => (ErrorCode::NotFound, Reason::ProjectNotFound),
        _ if board::is_setting(cmd) => (ErrorCode::NotFound, Reason::ProjectNotFound),
        _ if crate::writes::card_of(cmd).is_some() => (ErrorCode::NotFound, Reason::CardNotFound),
        _ if let Some(reason) = panels::refusal(cmd) => (ErrorCode::Conflict, reason),
        _ => match settings::refusal(cmd) {
            Some(reason) => (ErrorCode::Conflict, reason),
            None => (ErrorCode::NotFound, Reason::SessionNotFound),
        },
    };
    ProtoError::because(code, reason, "refused by the made-up Host")
}

/// All that a pane shows was read by then: about a second of frames.
const READ_BY: u32 = 30;
/// A whole short conversation.
fn page(all: Vec<Item>) -> TranscriptPage {
    let total = all.len();
    let items = all.into_iter().enumerate();
    TranscriptPage {
        items: items
            .map(|(index, item)| IndexedItem { index, item })
            .collect(),
        total,
        loaded: true,
        ..TranscriptPage::default()
    }
}

struct TestClient {
    host: TestHost,
    next: u64,
}

impl Client for TestClient {
    fn send(&mut self, cmd: Command) -> RequestId {
        let id = RequestId(self.next);
        self.next += 1;
        self.host.with(|h| {
            h.sent.push(cmd.clone());
            let holds = matches!(
                (&cmd, h.scenario),
                (
                    Command::ListSessions { .. }
                        | Command::ListBranches { .. }
                        | Command::ListNotices,
                    Scenario::NoAnswer
                ) | (
                    Command::GetTranscriptPage { .. },
                    Scenario::ConversationNoAnswer
                ) | (Command::SearchSessions { .. }, Scenario::SearchNoAnswer)
                    | (Command::BoardSnapshot { .. }, Scenario::BoardNoAnswer)
                    | (Command::GetBlob { .. }, Scenario::PicturesNoAnswer)
                    | (
                        Command::GetGroup { .. } | Command::GetPreferences,
                        Scenario::GroupNoAnswer
                    )
                    | (Command::PlanProject { .. }, Scenario::PlanNoAnswer)
                    | (Command::GetProjectSetup { .. }, Scenario::SetupNoAnswer)
                    | (
                        Command::GetTranscriptPage {
                            before: Some(_),
                            ..
                        },
                        Scenario::OlderNoAnswer
                    )
            ) || (h.scenario == Scenario::HoldsWrites && is_write(&cmd))
                || (h.scenario == Scenario::PanelsNoAnswer && panels::is_read(&cmd))
                || h.side.waits(&cmd)
                || (h.scenario == Scenario::BesideNoAnswer && beside::is_read(&cmd))
                || (h.scenario == Scenario::SettingsNoAnswer && settings_read(h, &cmd))
                || (h.scenario == Scenario::SheetsNoAnswer && board::is_of_sheets(&cmd));
            if panels::is_of_pane(&cmd) {
                h.looks.get_or_insert(0);
                if h.scenario == Scenario::PanelsNeverUp {
                    h.link = Some(reconnecting());
                }
            }
            if h.down() {
                h.lose(id);
            } else if holds {
                h.held.push((id, cmd));
            } else {
                h.reply(id, &cmd);
                h.tell_screens();
                if h.scenario == Scenario::LosesLink
                    && matches!(cmd, Command::GetTranscriptPage { .. })
                {
                    h.link = Some(reconnecting());
                }
                if h.falls_on_talk && matches!(cmd, Command::GetCardTalk { .. }) {
                    h.link = Some(reconnecting());
                }
                // The cards are the last of the lists.
                if h.scenario == Scenario::FallsListed
                    && matches!(cmd, Command::BoardSnapshot { .. })
                {
                    h.link = Some(reconnecting());
                }
            }
        });
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        self.host.with(|h| {
            if let Some(looks) = &mut h.looks {
                *looks += 1;
                if h.scenario == Scenario::PanelsLoseLink && *looks == READ_BY {
                    h.link = Some(reconnecting());
                }
            }
            std::mem::take(&mut h.out)
        })
    }

    fn link(&self) -> Option<Link> {
        self.host.with(|h| h.link.clone())
    }
}

/// What the made-up Host says to a command.
pub fn answer(cmd: &Command, scenario: Scenario) -> Result<Reply, ProtoError> {
    match (cmd, scenario) {
        (Command::ListSessions { .. }, Scenario::Fails)
        | (Command::ListProjects, Scenario::ProjectsFail)
        | (Command::SearchSessions { .. }, Scenario::SearchFails)
        | (Command::FindMentions { .. }, Scenario::NamesFail)
        | (Command::BoardSnapshot { .. }, Scenario::BoardFails)
        | (Command::GetTranscriptPage { .. }, Scenario::ConversationFails)
        | (Command::GetGroup { .. } | Command::GetPreferences, Scenario::GroupFails)
        | (Command::PlanProject { .. }, Scenario::PlanFails)
        | (Command::GetProjectSetup { .. }, Scenario::SetupFails) => {
            Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"))
        }
        (Command::ListSessions { .. }, _) => Ok(SessionsReply {
            note: None,
            sessions: lists(scenario).1,
        }
        .into()),
        (Command::ListProjects, _) => Ok(lists(scenario).0.into()),
        (Command::GetGroup { .. }, Scenario::GroupAlone) => {
            let mut group = app::group();
            group.members.truncate(2);
            Ok(group.into())
        }
        // Every project is in the Hub.
        (
            Command::GetGroup { .. },
            Scenario::HubEmpty | Scenario::Hub | Scenario::HubWaits | Scenario::HubTalk,
        ) => {
            let mut group = app::group();
            group.members.truncate(2);
            group
                .members
                .extend(PROJECTS.iter().map(|path| GroupMember {
                    id: format!("project:{path}"),
                    name: crate::tree::folder(path).to_string(),
                    working: false,
                    session_id: None,
                }));
            Ok(group.into())
        }
        (Command::GetGroup { .. }, _) => Ok(app::group().into()),
        (Command::MarkHubSeen { .. }, _) => Ok(Reply::Ack),
        (Command::GetPreferences, Scenario::NoBots) => Ok(moe_proto::Preferences::default().into()),
        (Command::GetPreferences, _) => Ok(app::preferences().into()),
        (Command::PlanProject { idea, parent }, _) => Ok(app::plan(idea, parent.as_deref()).into()),
        (Command::GetProjectSetup { .. }, _) => Ok(app::setup().into()),
        (Command::GetSessionDigest { .. }, _) => Ok(SessionDigest {
            total: ITEMS,
            agent_tools: vec![],
            review_files: ["um.rs", "dois.rs", "tres.rs"].map(file).into(),
            connectors: vec![],
            artifacts: vec![],
        }
        .into()),
        // One of them has the words in its name too.
        (Command::SearchSessions { query, .. }, _) => Ok(SearchHits {
            hits: [3, 9, 30].map(|i| hit(i, query)).into(),
        }
        .into()),
        (
            Command::GetTranscriptPage {
                before: Some(_), ..
            },
            Scenario::OlderFails,
        ) => Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo")),
        (
            Command::GetTranscriptPage {
                session_id,
                before,
                limit,
                ..
            },
            _,
        ) => {
            let all = transcript_of(session_id, scenario);
            let total = all.len();
            let end = before.unwrap_or(total).min(total);
            let start = end.saturating_sub(*limit);
            let items = (start..).zip(all.into_iter().skip(start).take(end - start));
            let items: Vec<_> = items
                .map(|(index, item)| IndexedItem { index, item })
                .collect();
            let told = !matches!(scenario, Scenario::OldThings | Scenario::OldQueue);
            let details = told.then(|| details(&items));
            Ok(TranscriptPage {
                items,
                total,
                has_more: start > 0,
                loaded: true,
                ..details.unwrap_or_default()
            }
            .into())
        }
        // The files the agent gave; one of them is gone.
        (Command::GetBlob { path: Some(p), .. }, _) if p.contains("sumiu") => {
            Err(ProtoError::new(ErrorCode::NotFound, "gone"))
        }
        (Command::GetBlob { sha256, .. }, _) if *sha256 == crate::talk::drawing(LOGO).sha256() => {
            Ok(moe_proto::BlobData {
                mime: "image/svg+xml".into(),
                data: crate::talk::drawing(LOGO).to_block()["data"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
            }
            .into())
        }
        (Command::GetBlob { .. }, _) => Ok(kinds::blob().into()),
        (Command::FindMentions { query, .. }, _) => Ok(Mentions {
            items: names(scenario, query),
        }
        .into()),
        (Command::SymbolMap { .. }, _) => Ok(Markdown {
            markdown: "src/main.rs\n  fn main\n  struct Pedido\n".into(),
        }
        .into()),
        (Command::FindInSession { .. }, Scenario::SearchFails) => {
            Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"))
        }
        (Command::FindInSession { query, .. }, _) => {
            let has = |item: &Item| match item {
                Item::User { text, .. } | Item::Agent { text, .. } => {
                    text.to_lowercase().contains(&query.to_lowercase())
                }
                _ => false,
            };
            let all = transcript(scenario).into_iter().enumerate();
            let indexes = all.filter(|(_, i)| has(i)).map(|(n, _)| n).collect();
            Ok(FoundItems { indexes }.into())
        }
        (Command::ReadTaskOutput { .. }, _) => Ok(TaskOutput {
            text: "   Compiling loja v0.1.0\n     Running tests\ntest vitrine ... ok\n".into(),
            truncated: true,
        }
        .into()),
        (Command::ListTasks { .. }, Scenario::Cards) => Ok(kinds::runs().into()),
        (Command::ListTasks { .. }, _) => Ok(moe_core::tasks::view::SessionTasks::default().into()),
        (Command::BoardSnapshot { .. }, _) => Ok(BoardSnapshotReply {
            version: 1,
            cards: cards(),
        }
        .into()),
        (Command::GetGithubBoard { .. }, _) => Ok(GithubStatus {
            board: GithubBoard {
                repo: "exemplo/proj-a".into(),
                people: vec!["ana".into()],
                ..GithubBoard::default()
            },
            ..GithubStatus::default()
        }
        .into()),
        (Command::PreviewGithubBoard { .. }, _) => Ok(GithubPreview {
            out: vec!["2 cards viram issues".into()],
            back: vec![],
            held: vec!["EXA-12: o título tem um e-mail".into()],
        }
        .into()),
        _ => Err(ProtoError::new(ErrorCode::Forbidden, "not here")),
    }
}

/// What the real one says of these items besides them. The files were kept before every message but the first.
fn details(items: &[IndexedItem]) -> TranscriptPage {
    let made = kinds::made();
    let of = |i: &IndexedItem| match &i.item {
        Item::Artifact { id, version, .. } => made
            .iter()
            .find(|a| a.id == *id && a.version == *version)
            .cloned(),
        _ => None,
    };
    let mine = |i: &&IndexedItem| i.index > 0 && matches!(i.item, Item::User { system: None, .. });
    let sizes = [
        (kinds::picture(), (320, 180)),
        (kinds::tall_picture(), (300, 900)),
        (kinds::small_picture(), (40, 20)),
    ];
    TranscriptPage {
        artifacts: items.iter().filter_map(of).collect(),
        image_sizes: sizes
            .map(|(img, size)| (img.sha256().to_string(), size))
            .into(),
        checkpoints: items.iter().filter(mine).map(|i| i.index).collect(),
        ..TranscriptPage::default()
    }
}

fn file(path: &str) -> ReviewFile {
    ReviewFile {
        path: path.into(),
        added: 1,
        removed: 0,
    }
}

fn hit(i: usize, query: &str) -> SearchHit {
    let s = session(i);
    SearchHit {
        archived: s.place.is_some_and(|p| p.archived),
        session_id: s.session_id,
        title: s.title,
        snippet: Some(format!("trecho com {query}")),
        match_count: 1,
    }
}

/// Two made-up projects with a card each; the first is the project of the first session.
pub fn cards() -> Vec<CardView> {
    let card = |id: i64, code: &str, title: &str, lane, project: &str| CardView {
        id,
        code: format!("{code}-{id}"),
        title: title.into(),
        lane,
        project: project.into(),
        worker: (id == 12).then(|| session_key(0)),
        urgent: false,
        spec: String::new(),
        note: String::new(),
        orchestrator: false,
        branch: None,
        attempts: 0,
        tokens: 0,
        depends_on: vec![],
        consequences: None,
        accepted: false,
        created_at: 0,
        external_id: None,
        blockers: vec![],
        frames: vec![],
        design_checked: false,
        sent_back: false,
        persona: None,
        pack_id: None,
        bundle: false,
        model: None,
        agent: None,
        queue_place: None,
        issue: None,
        person: None,
        public_spec: false,
        draft: false,
        answer: None,
        part_of: None,
        part_pos: None,
    };
    vec![
        card(
            12,
            "EXA",
            "Medir a rolagem da lista",
            Lane::Building,
            "/exemplo/proj-a",
        ),
        card(
            31,
            "PRB",
            "Traduzir os avisos",
            Lane::Done,
            "/exemplo/proj-b",
        ),
    ]
}

/// Unix seconds of this many minutes ago.
fn ago(minutes: i64) -> i64 {
    let since = moe_core::transcript::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0)) - minutes * 60
}

/// The same, and still today: a run soon after midnight has no yesterday in it.
fn today(minutes: i64) -> i64 {
    ago(minutes).max(moe_core::say::day_start(ago(0)))
}

fn code_at(copy: Option<&str>, path: &str, (from, to): (u32, u32), wrote: bool) -> CodeAt {
    CodeAt {
        copy: copy.map(String::from),
        path: path.into(),
        from,
        to,
        wrote,
        writes: u32::from(wrote),
    }
}

pub fn session(i: usize) -> SessionInfo {
    const TITLES: [&str; 6] = [
        "Revisar a navegação",
        "Corrigir a ação de salvar",
        "Traduzir os avisos",
        "Medir a rolagem",
        "Organizar os ícones",
        "Testar a conexão",
    ];
    // Of the first ones: one waits for the person, one is archived, one is a chat about no project and two work on cards.
    let card = match i {
        6 => Some((12, PROJECTS[0])),
        7 => Some((31, PROJECTS[1])),
        _ => None,
    };
    SessionInfo {
        session_id: session_key(i),
        title: format!("{} {}", TITLES[i % TITLES.len()], i + 1),
        agent: "claude".into(),
        cwd: PROJECTS[(i / 8) % 3].into(),
        status: if i.is_multiple_of(5) {
            SessionStatus::Running
        } else {
            SessionStatus::Idle
        },
        parent: None,
        plan: vec![PlanStep {
            content: "Medir de novo".into(),
            status: PlanStatus::Running,
        }],
        last_message: Some("A lista rola sem pular.".into()),
        turns: 1,
        tokens: 1_000,
        place: Some(SessionPlace {
            role: if card.is_some() { "worker" } else { "chat" }.into(),
            card: card.map(|c| c.0),
            project: card.map(|c| c.1.to_string()),
            archived: i == 3,
            waiting: i == 2,
            in_chats: i == 4,
            hub: None,
            // Minutes, hours and days ago; one failed, one waits for its usage limit.
            last_activity: Some(ago([2, 18, 45, 180, 660, 3000, 20, 90][i % 8])),
            asleep_until: (i == 5).then(|| ago(-90)),
            model: card.map(|_| "claude-sonnet-5".into()),
            failed: i == 1,
            failure: (i == 1).then(|| "O agente não respondeu.".into()),
            turn_started: i.is_multiple_of(5).then(|| ago(1)),
            views: if i == 0 { 2 } else { 0 },
            // One writes in its copy and another reads in the project's own files.
            code: match i {
                5 => Some(code_at(None, "src/loja/pedido.rs", (47, 52), false)),
                6 => Some(code_at(Some("card-12"), "src/loja.rs", (2, 3), true)),
                _ => None,
            },
            doing: None,
            now: None,
            grade: card.map(|_| "normal".into()),
            contract: None,
            // It runs since before the Moe of this window.
            agent_from: (i == 1).then(|| "2026.12.305.0".into()),
            edited: (i == 6).then(|| (code_at(Some("card-12"), "src/loja.rs", (2, 3), true), 60)),
        }),
    }
}

/// Rows of different kinds and heights, so the scrolling is not measured on identical ones.
pub fn item(i: usize) -> Item {
    // The end of the conversation names cards, in every place where a code may show up.
    if i == ITEMS - 1 {
        return Item::Agent {
            text: "O EXA-12 espera o PRB-31; no texto antigo ele é #12. Não existem EXA-99 nem PRB-12, e #31 é de outro projeto.\n\nNem em `EXA-12`, nem em https://exemplo.invalid/EXA-12, nem aqui:\n\n```text\nEXA-12\n```".into(),
            images: vec![],
        };
    }
    // The words before are another answer: this one has a row of its own.
    if i == ITEMS - 2 {
        return Item::Chapter {
            title: "Cards citados".into(),
        };
    }
    match i % 5 {
        0 => Item::User {
            text: format!(
                "Pedido {i}: a janela abre na hora? Não esqueça os acentos: ação, você, à, ü.{}",
                if i == ITEMS - 5 {
                    " Veja o PRB-31."
                } else {
                    ""
                }
            ),
            images: vec![],
            files: vec![],
            at: 0,
            system: None,
        },
        1 => Item::Thought {
            text: format!("Pensando no passo {i}"),
            at: 0,
            ms: 0,
        },
        2 => Item::Tool(tool(
            &format!("t{i}"),
            "read",
            &format!("Read exemplo-{i}.rs"),
            ToolStatus::Done,
        )),
        3 => Item::Agent {
            text: format!(
                "Resposta **{i}** com uma lista:\n\n- primeiro ponto, com texto suficiente para passar de uma linha em janelas estreitas\n- segundo ponto\n\n```rust\nfn passo_{i}() -> usize {{\n    {i}\n}}\n```"
            ),
            images: vec![],
        },
        _ => Item::Agent {
            text: format!(
                "Trecho {i}. {}",
                "Texto de exemplo que ocupa algumas linhas. ".repeat(1 + i % 7)
            ),
            images: vec![],
        },
    }
}
