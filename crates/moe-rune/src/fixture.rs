//! A Host of made-up data that answers, answers late, fails, never answers or loses the link. Every test and image uses it; no real
//! conversation comes near them.

use std::sync::{Arc, Mutex, PoisonError};

use moe_core::{Tool, ToolStatus};
use moe_i18n::Lang;
use moe_proto::client::{Client, Link};
use moe_proto::{
    BoardSnapshotReply, CardView, Command, Envelope, ErrorCode, Event, IndexedItem, Item, Lane,
    PROTOCOL, ProtoError, Reply, RequestId, SessionInfo, SessionStatus, SessionsReply,
    TranscriptPage,
};
use rune::Waker;

use crate::app::{Connection, State};

/// The length of the made-up conversation, and what the scrolling is measured on.
pub const ITEMS: usize = 5_000;
pub const SESSIONS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Ready,
    NoAnswer,
    Fails,
    ConversationNoAnswer,
    ConversationFails,
    /// There is no session.
    Empty,
    ConversationEmpty,
    /// It answers the conversation, and then the link is gone.
    LosesLink,
}

pub fn session_key(i: usize) -> String {
    format!("s{i}")
}

pub(crate) fn scene(s: &mut State, scenario: Scenario, open: bool) {
    scene_on(s, &TestHost::new(scenario), open);
}

/// Nothing was read yet and there is no connection.
pub(crate) fn offline(s: &mut State) {
    let host = TestHost::new(Scenario::Ready);
    host.link(reconnecting());
    scene_on(s, &host, true);
}

fn reconnecting() -> Link {
    Link::Reconnecting {
        attempt: 3,
        reason: "gone".into(),
    }
}

fn scene_on(s: &mut State, host: &TestHost, open: bool) {
    let lens = s.lens;
    *s = window(vec![host.named("Exemplo")]);
    s.lens = lens;
    s.open_first = open.then(|| session_key(0));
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
}

impl TestHost {
    pub fn new(scenario: Scenario) -> Self {
        Self(Arc::new(Mutex::new(Inner {
            scenario,
            waker: None,
            link: None,
            held: Vec::new(),
            out: Vec::new(),
            connected: 0,
            opened: 0,
        })))
    }

    pub fn named(&self, name: &str) -> Connection {
        let (host, closed) = (self.clone(), self.clone());
        Connection {
            name: name.into(),
            connect: Box::new(move |waker| {
                host.with(|h| {
                    h.waker = Some(waker);
                    h.connected += 1;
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
                h.answer(id, answer(&cmd, Scenario::Ready));
            }
        });
    }

    /// A live event.
    pub fn emit(&self, event: Event) {
        self.with(|h| h.push(1, event));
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
    fn down(&self) -> bool {
        matches!(
            self.link,
            Some(Link::Reconnecting { .. } | Link::Absent | Link::Refused(_))
        )
    }

    fn push(&mut self, seq: u64, event: Event) {
        self.out.push(Envelope {
            v: PROTOCOL,
            seq,
            ts: 0,
            event,
        });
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

struct TestClient {
    host: TestHost,
    next: u64,
}

impl Client for TestClient {
    fn send(&mut self, cmd: Command) -> RequestId {
        let id = RequestId(self.next);
        self.next += 1;
        self.host.with(|h| {
            let holds = matches!(
                (&cmd, h.scenario),
                (Command::ListSessions { .. }, Scenario::NoAnswer)
                    | (
                        Command::GetTranscriptPage { .. },
                        Scenario::ConversationNoAnswer
                    )
            );
            if h.down() {
                h.lose(id);
            } else if holds {
                h.held.push((id, cmd));
            } else {
                h.answer(id, answer(&cmd, h.scenario));
                if h.scenario == Scenario::LosesLink
                    && matches!(cmd, Command::GetTranscriptPage { .. })
                {
                    h.link = Some(reconnecting());
                }
            }
        });
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        self.host.with(|h| std::mem::take(&mut h.out))
    }

    fn link(&self) -> Option<Link> {
        self.host.with(|h| h.link.clone())
    }
}

/// What the made-up Host says to a command.
pub fn answer(cmd: &Command, scenario: Scenario) -> Result<Reply, ProtoError> {
    match (cmd, scenario) {
        (Command::ListSessions { .. }, Scenario::Fails)
        | (Command::GetTranscriptPage { .. }, Scenario::ConversationFails) => {
            Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"))
        }
        (Command::ListSessions { .. }, _) => {
            let count = if scenario == Scenario::Empty {
                0
            } else {
                SESSIONS
            };
            Ok(SessionsReply {
                note: None,
                sessions: (0..count).map(session).collect(),
            }
            .into())
        }
        (Command::GetTranscriptPage { limit, .. }, _) => {
            let total = if scenario == Scenario::ConversationEmpty {
                0
            } else {
                ITEMS
            };
            let items = (total.saturating_sub(*limit)..total)
                .map(|index| IndexedItem {
                    index,
                    item: item(index),
                })
                .collect::<Vec<_>>();
            let has_more = items.len() < total;
            Ok(TranscriptPage {
                items,
                total,
                has_more,
                loaded: true,
            }
            .into())
        }
        (Command::BoardSnapshot { .. }, _) => Ok(BoardSnapshotReply {
            version: 1,
            cards: cards(),
        }
        .into()),
        // Anything else would be a write, or a read this interface does not make.
        _ => Err(ProtoError::new(ErrorCode::Forbidden, "read only")),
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

pub fn session(i: usize) -> SessionInfo {
    const TITLES: [&str; 6] = [
        "Revisar a navegação",
        "Corrigir a ação de salvar",
        "Traduzir os avisos",
        "Medir a rolagem",
        "Organizar os ícones",
        "Testar a conexão",
    ];
    SessionInfo {
        session_id: session_key(i),
        title: format!("{} {}", TITLES[i % TITLES.len()], i + 1),
        agent: "claude".into(),
        cwd: format!("/exemplo/proj-{}", ["a", "b", "c"][i % 3]),
        status: if i.is_multiple_of(5) {
            SessionStatus::Running
        } else {
            SessionStatus::Idle
        },
        parent: None,
        plan: Vec::new(),
        last_message: None,
        turns: 1,
        tokens: 1_000,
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
        2 => Item::Tool(Tool {
            id: format!("t{i}"),
            title: format!("Ler exemplo-{i}.rs"),
            kind: "read".into(),
            status: ToolStatus::Done,
            command: None,
            output: String::new(),
            diffs: vec![],
            images: vec![],
            server: None,
            name: None,
            input: None,
            activity: None,
            subagent_steps: vec![],
        }),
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
