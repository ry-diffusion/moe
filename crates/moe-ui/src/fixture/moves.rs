//! The scenes of a conversation that goes from one computer to another (MOE-1610): this one, a "Notebook" with the same project, and an "Oficina"
//! that has it too and is off.

use moe_proto::{ErrorCode, MoveSide, MoveState, MoveWait, ProtoError, Reason, SecretText};

use super::moving::{Trouble, side};
use super::{PROJECTS, Scenario, TestHost, scene_on, session_key};
use crate::app::State;
use crate::moving;

const SHOP: &str = "exemplo.test/ana/loja";
/// The conversation that goes: its agent rests.
const TALK: usize = 1;

/// What each scene is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Show {
    /// The question before it goes, and with the names of what stays.
    Ask,
    Names,
    Waits,
    Account,
    NoEngine,
    Refused,
    /// The other computer fell after it was asked.
    Gone,
    NoProject,
    /// On its way, done, and stopped.
    Goes,
    Went,
    Away,
    Left,
    Closed,
    Came,
    /// It came, and its agent is not on this computer.
    Lacks,
    /// The switch is on and nothing is asked: the menus.
    Menu,
}

fn host(id: &str, as_: &str) -> TestHost {
    let host = TestHost::new(Scenario::Ready).with_first(5);
    // The conversations of this computer keep the names every scene knows.
    let host = if id.is_empty() { host } else { host.of(id) };
    host.of_repository(PROJECTS[0], SHOP).moves_as(as_)
}

fn half(id: &str, out: bool, state: MoveState) -> MoveSide {
    MoveSide {
        out,
        mine: true,
        to: if out { "bbbb".into() } else { String::new() },
        ..side(id, state, session_key(TALK))
    }
}

pub(crate) fn scene(s: &mut State, show: Show) {
    let here = host("", "aaaa");
    here.on_the_line(&[("d-1", "Notebook"), ("d-2", "Oficina")]);
    let there = host("d-1", "bbbb");
    here.says_of_moves(|asked, _| {
        asked.bytes = 50_331_648;
        asked.stays = [".env", "node_modules", "fotos/"].map(String::from).into();
        match show {
            Show::Names => {
                asked.stays = (1..=5_000)
                    .map(|n| format!("fotos/vitrine-{n:04}.png"))
                    .collect();
            }
            Show::Waits => {
                use MoveWait::{Question, Task, Terminal, Turn};
                asked.waits = vec![Turn, Task, Terminal, Question];
            }
            _ => {}
        }
    });
    there.says_of_moves(|_, look| match show {
        Show::Account => look.account = Some(SecretText("ACCOUNT-loja".into())),
        Show::NoEngine => look.engine = false,
        Show::NoProject => look.projects.clear(),
        _ => {}
    });
    let refused = |reason| Trouble::Refuses(ProtoError::because(ErrorCode::Conflict, reason, "no"));
    match show {
        Show::Gone => there.trouble("look_move", Trouble::FallsAfter),
        Show::Refused => here.trouble("leave_move", refused(Reason::MoveFolder)),
        // The first one only asks how much is there.
        Show::Goes => there.trouble_after("put_move", 2, Trouble::Holds),
        Show::Away => there.trouble_after("put_move", 2, Trouble::FallsBefore),
        Show::Left => here.has_move(half("m-1", true, MoveState::Packed)),
        Show::Closed => {
            here.has_move(half("m-1", true, MoveState::Moved));
            there.has_move(MoveSide {
                session_id: format!("d-1-{}", session_key(TALK)),
                ..half("m-1", false, MoveState::Waiting)
            });
        }
        Show::Came => {
            here.has_move(half("m-1", false, MoveState::Waiting));
            here.led_by_another("m-1", true);
        }
        Show::Lacks => {
            here.has_move(half("m-1", false, MoveState::Open));
            here.engine("claude", false, false);
        }
        _ => {}
    }
    scene_on(s, &here, false);
    s.open_first = Some(session_key(TALK));
    s.goes_through(Box::new(move |id| {
        if id == "d-1" {
            return there.clone().named("").connect;
        }
        // It was read, and then it was turned off.
        let far = TestHost::new(Scenario::FallsListed).with_first(5).of(id);
        far.of_repository(PROJECTS[0], SHOP).named("").connect
    }));
    s.once_listed = match show {
        Show::Ask | Show::Names | Show::Waits | Show::NoProject | Show::Gone => Some(asks),
        Show::Account | Show::NoEngine => Some(asks_how),
        Show::Refused | Show::Goes | Show::Went | Show::Away => Some(goes),
        _ => None,
    };
    s.moving.unfolded = show == Show::Names;
}

/// Each of these is done again until both computers said what it needs.
fn asks(s: &mut State, now: f64) {
    let open = s.moving.unfolded;
    moving::ask(s, now, session_key(TALK));
    s.moving.unfolded = open;
    if s.moving.before.is_none() {
        s.once_listed = Some(asks);
    }
}

fn asks_how(s: &mut State, now: f64) {
    if s.moving.before.is_none() {
        asks(s, now);
        s.once_listed = Some(asks_how);
        return;
    }
    s.moving.sure = true;
}

fn goes(s: &mut State, now: f64) {
    if s.moving.before.is_none() {
        asks(s, now);
    }
    if !moving::go(s, None) {
        s.once_listed = Some(goes);
    }
}
