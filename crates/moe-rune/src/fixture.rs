//! A Host of made-up data that answers, fails or never answers. Every test and image uses it; no real conversation comes near them.

use moe_core::{Tool, ToolStatus};
use moe_i18n::Lang;
use moe_proto::client::Client;
use moe_proto::{
    Command, Envelope, ErrorCode, Event, IndexedItem, Item, PROTOCOL, ProtoError, RequestId,
    SessionInfo, SessionStatus, SessionsReply, TranscriptPage,
};
use rune::Waker;

use crate::app::State;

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
}

pub fn session_key(i: usize) -> String {
    format!("s{i}")
}

pub(crate) fn scene(s: &mut State, scenario: Scenario, open: bool) {
    let lens = s.lens;
    *s = state(scenario);
    s.lens = lens;
    s.open_first = open.then(|| session_key(0));
}

pub fn state(scenario: Scenario) -> State {
    let mut s = State::new(
        Lang::PtBr,
        Box::new(move |waker| Box::new(FixtureHost::new(scenario, waker))),
    );
    // The Host's page is smaller; here the whole conversation comes at once, to scroll all of it.
    s.model.page = ITEMS;
    s
}

struct FixtureHost {
    scenario: Scenario,
    waker: Waker,
    next: u64,
    out: Vec<Envelope>,
}

impl FixtureHost {
    fn new(scenario: Scenario, waker: Waker) -> Self {
        Self {
            scenario,
            waker,
            next: 1,
            out: Vec::new(),
        }
    }
}

impl Client for FixtureHost {
    fn send(&mut self, cmd: Command) -> RequestId {
        let id = RequestId(self.next);
        self.next += 1;
        let refused = || Err(ProtoError::new(ErrorCode::Internal, "falha de exemplo"));
        let answer = match (&cmd, self.scenario) {
            (Command::ListSessions { .. }, Scenario::NoAnswer)
            | (Command::GetTranscriptPage { .. }, Scenario::ConversationNoAnswer) => None,
            (Command::ListSessions { .. }, Scenario::Fails)
            | (Command::GetTranscriptPage { .. }, Scenario::ConversationFails) => Some(refused()),
            (Command::ListSessions { .. }, _) => Some(Ok(SessionsReply {
                note: None,
                sessions: (0..SESSIONS).map(session).collect(),
            }
            .into())),
            (Command::GetTranscriptPage { limit, .. }, _) => {
                let items = (ITEMS.saturating_sub(*limit)..ITEMS)
                    .map(|index| IndexedItem {
                        index,
                        item: item(index),
                    })
                    .collect::<Vec<_>>();
                let has_more = items.len() < ITEMS;
                Some(Ok(TranscriptPage {
                    items,
                    total: ITEMS,
                    has_more,
                    loaded: true,
                }
                .into()))
            }
            // Anything else would be a write, or a read this interface does not make.
            _ => Some(Err(ProtoError::new(ErrorCode::Forbidden, "read only"))),
        };
        if let Some(answer) = answer {
            let event = match answer {
                Ok(reply) => Event::Reply { id, reply },
                Err(error) => Event::Error {
                    id: Some(id),
                    error,
                },
            };
            self.out.push(Envelope {
                v: PROTOCOL,
                seq: id.0,
                ts: 0,
                event,
            });
            (self.waker)();
        }
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        std::mem::take(&mut self.out)
    }
}

fn session(i: usize) -> SessionInfo {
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
    match i % 5 {
        0 => Item::User {
            text: format!(
                "Pedido {i}: a janela abre na hora? Não esqueça os acentos: ação, você, à, ü."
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
