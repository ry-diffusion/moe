//! What goes on in a made-up project, for its line and its page (MOE-1584).

use moe_core::artifact::PlanAnswer;
use moe_proto::{CardView, Lane, Now, PersonaRef, SessionInfo, SessionStatus};

use super::{PROJECTS, Scenario, TestHost, ago, board, drops, scene_on, session};
use crate::app::State;
use crate::files::{self, Shelf};
use crate::model::Event;

/// How a project may be when somebody looks at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    /// Agents at work, one with no news, things that wait for the person and a plan under way.
    Busy,
    /// More agents than are shown at first.
    Many,
    /// Nobody works and nothing waits, and something was delivered.
    Quiet,
    /// Nothing ever happened there.
    Empty,
    /// The account of the only agent is at its limit.
    Asleep,
}

/// An agent at work since these minutes ago, which says this.
fn works(i: usize, title: &str, minutes: i64, said: Option<&str>) -> SessionInfo {
    let mut s = session(0);
    s.session_id = super::session_key(i);
    s.title = title.into();
    s.cwd = PROJECTS[0].into();
    s.status = SessionStatus::Running;
    s.plan.clear();
    let place = s.place.get_or_insert_default();
    place.role = "chat".into();
    place.model = Some("claude-sonnet-5".into());
    place.turn_started = Some(ago(minutes));
    place.last_activity = Some(ago(minutes));
    place.now = said.map(|said| Now {
        said: said.into(),
        since: ago(minutes),
    });
    s
}

fn rests(i: usize) -> SessionInfo {
    let mut s = works(i, "Organizar os ícones", 300, None);
    s.status = SessionStatus::Idle;
    s.place.get_or_insert_default().turn_started = None;
    s
}

fn orchestrator(goes: bool) -> SessionInfo {
    let mut s = match goes {
        true => works(1, "Loja", 11, Some("Estou juntando as entregas da vitrine")),
        false => rests(1),
    };
    let place = s.place.get_or_insert_default();
    place.role = "coordinator".into();
    place.model = Some("claude-opus-5-6".into());
    s
}

fn sessions(goes: Goes) -> Vec<SessionInfo> {
    match goes {
        Goes::Busy => {
            let mut lia = works(
                0,
                "Medir a rolagem da lista",
                4,
                Some("Estou medindo a lista na janela menor"),
            );
            let place = lia.place.get_or_insert_default();
            (place.role, place.card) = ("worker".into(), Some(12));
            let mut asks = works(2, "Trocar as fotos da vitrine", 2, None);
            asks.place.get_or_insert_default().waiting = true;
            asks.last_message = Some("Posso apagar as fotos antigas?".into());
            vec![lia, orchestrator(true), asks, rests(4)]
        }
        Goes::Many => {
            let one = |i: usize| {
                let said = format!("Estou testando a tela {i}");
                works(i, &format!("Testar a tela {i}"), i as i64, Some(&said))
            };
            let rest = (2..14).map(one);
            [works(0, "Testar a tela 0", 0, None), orchestrator(true)]
                .into_iter()
                .chain(rest)
                .collect()
        }
        Goes::Quiet => vec![rests(0), orchestrator(false)],
        Goes::Empty => vec![rests(0)],
        Goes::Asleep => {
            let mut s = rests(0);
            s.place.get_or_insert_default().asleep_until = Some(ago(-90));
            vec![s, orchestrator(false)]
        }
    }
}

/// The plan that was approved, with these parts.
fn plan() -> Vec<CardView> {
    let mut all = board::drafts();
    let base = all[0].clone();
    let yes = PlanAnswer {
        go: true,
        at: 1_767_200_000,
        said: None,
        picks: vec![],
    };
    for c in &mut all {
        if c.id == 79 {
            c.lane = Lane::Building;
        }
        if c.id == 81 {
            c.consequences = Some(board::report());
        }
    }
    let part = |id: i64, lane, title: &str| CardView {
        id,
        code: format!("EXA-{id}"),
        title: title.into(),
        lane,
        part_of: Some(79),
        part_pos: Some(id),
        answer: Some(yes.clone()),
        spec: String::new(),
        ..base.clone()
    };
    all.extend([
        part(91, Lane::Done, "Guardar o que foi buscado"),
        part(
            92,
            Lane::Building,
            "Mostrar os resultados enquanto se escreve",
        ),
        part(93, Lane::Inbox, "Buscar pelo teclado"),
        part(94, Lane::Inbox, "Medir a busca com mil produtos"),
    ]);
    all
}

fn cards(goes: Goes) -> Vec<CardView> {
    let mut all = match goes {
        Goes::Empty => return Vec::new(),
        _ => board::all(false),
    };
    for c in &mut all {
        if c.id == 12 {
            c.persona = Some(PersonaRef {
                name: "Lia".into(),
                character: "cuidadosa".into(),
                lessons: 2,
            });
        }
    }
    if goes == Goes::Busy {
        all.extend(plan());
    } else {
        all.retain(|c| c.lane != Lane::NeedsYou);
    }
    all
}

/// The Host of a project that is like this. Its first conversation is `s0`.
pub fn host(goes: Goes) -> TestHost {
    let host = TestHost::new(Scenario::Board);
    host.with(|h| {
        h.sheets.is_new = goes == Goes::Empty;
        h.sessions = sessions(goes);
        h.cards = cards(goes);
    });
    host
}

/// The same with a second project, which has its own conversation (`s9`) and its own delivery.
pub fn host_of_two() -> TestHost {
    let host = host(Goes::Busy);
    host.with(|h| {
        let mut other = rests(9);
        other.title = "Rever os avisos".into();
        other.cwd = PROJECTS[1].into();
        h.sessions.push(other);
        let all = super::cards().into_iter();
        h.cards.extend(all.filter(|c| c.project == PROJECTS[1]));
    });
    host
}

/// Where a scene is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shows {
    /// The conversation, with the line.
    Talk,
    Page,
    /// The page, after the connection fell.
    Lost,
    /// The conversation, after the connection fell.
    LostTalk,
}

pub(crate) fn scene(s: &mut State, goes: Goes, shows: Shows) {
    scene_on(s, &host(goes), true);
    s.once_listed = Some(match shows {
        Shows::Talk => in_project,
        Shows::Page => on_page,
        Shows::Lost => |s, now| {
            on_page(s, now);
            drops(s, now);
            s.model.fell_at = Some(ago(7));
        },
        Shows::LostTalk => |s, now| {
            in_project(s, now);
            drops(s, now);
            s.model.fell_at = Some(ago(7));
        },
    });
}

fn in_project(s: &mut State, now: f64) {
    s.send(now, Event::Focus(Some(PROJECTS[0].into())));
}

fn on_page(s: &mut State, now: f64) {
    in_project(s, now);
    files::open(s, now, Shelf::Overview);
}
