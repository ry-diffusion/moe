use moe_proto::client::Link;
use moe_proto::{Command, Envelope, ErrorCode, Event as Wire, PROTOCOL, ProtoError, RequestId};

use super::*;
use crate::fixture::{Scenario, TestHost};
use crate::model::{Event, step};

/// A model over the made-up Host, with no window.
struct Desk {
    model: Model,
    client: Box<dyn moe_proto::client::Client + Send>,
    now: f64,
}

impl Desk {
    fn new(host: &TestHost) -> Self {
        Self {
            model: Model::default(),
            client: (host.named("a").connect)(std::sync::Arc::new(|| {})),
            now: 0.0,
        }
    }

    /// Sends what `event` asks for, and gives the answers that are there to the model. How many times the screen changed.
    fn turn(&mut self, event: Event) -> usize {
        let mut effects: Vec<Effect> = step(&mut self.model, self.now, event).into_iter().collect();
        let mut drawn = 0;
        loop {
            for effect in std::mem::take(&mut effects) {
                match effect {
                    Effect::Ask { read, attempt } => {
                        let id = self.client.send(read.command(10));
                        step(&mut self.model, self.now, Event::Sent { id, read, attempt });
                    }
                    Effect::Write { write, command } => {
                        let id = self.client.send(command);
                        step(&mut self.model, self.now, Event::Wrote { id, write });
                    }
                    Effect::Redraw => drawn += 1,
                    _ => {}
                }
            }
            let came = self.client.poll();
            if came.is_empty() {
                return drawn;
            }
            for env in came {
                effects.extend(step(&mut self.model, self.now, Event::Arrived(env)));
            }
        }
    }

    fn show(&mut self, asks: &[Ask]) {
        self.model.beside.show(self.now, asks.to_vec());
        self.turn(Event::Tick);
    }

    fn later(&mut self, secs: f64) -> usize {
        self.now += secs;
        self.turn(Event::Tick)
    }
}

fn of(frame: i64) -> Of {
    Of {
        project: "/exemplo/proj-a".into(),
        doc: "loja".into(),
        frame,
        revision: 3,
    }
}

#[test]
fn what_is_on_screen_is_asked_for_and_asked_again_and_nothing_else_is() {
    let mut d = Desk::new(&TestHost::new(Scenario::Beside));
    assert_eq!(d.model.due(), None);
    d.show(&[Ask::Use]);
    assert_eq!(d.model.beside.used().unwrap().worktrees.len(), 2);
    assert_eq!(d.model.due(), Some(USE_AFTER));
    assert_eq!(d.later(USE_AFTER), 0, "the same answer draws nothing");
    assert_eq!(d.model.due(), Some(2.0 * USE_AFTER));
    d.show(&[]);
    assert_eq!(d.model.due(), None, "nobody looks: nothing is asked");
    assert!(
        d.model.beside.used().is_some(),
        "it is there on the way back"
    );
}

#[test]
fn a_refusal_stays_until_the_person_asks_and_a_lost_link_asks_by_itself() {
    let host = TestHost::new(Scenario::BesideFails);
    let mut d = Desk::new(&host);
    d.show(&[Ask::Use]);
    let error = |d: &Desk| d.model.beside.get(&Ask::Use).unwrap().load.error().cloned();
    assert!(matches!(error(&d), Some(LoadError::Refused(_))));
    assert_eq!(d.model.due(), None);
    host.set(Scenario::Beside);
    d.turn(Event::Again(Read::Beside(Ask::Use)));
    assert_eq!(error(&d), None);

    let down = Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    };
    host.link(down.clone());
    d.turn(Event::Link(down));
    d.later(USE_AFTER);
    assert_eq!(d.model.due(), None, "nothing is asked with no link");
    let up = Link::Connected { head_seq: 0 };
    host.link(up.clone());
    d.turn(Event::Link(up));
    d.later(0.0);
    assert_eq!(error(&d), None);
    assert!(d.model.due().is_some());
}

#[test]
fn a_wait_is_said_after_a_moment() {
    let mut d = Desk::new(&TestHost::new(Scenario::BesideNoAnswer));
    d.show(&[Ask::Use]);
    let patience = |d: &Desk| d.model.beside.get(&Ask::Use).unwrap().patience;
    assert_eq!(patience(&d), Patience::Quiet);
    assert!(d.later(0.2) > 0);
    assert_eq!(patience(&d), Patience::Waiting);
    d.later(10.0);
    assert_eq!(patience(&d), Patience::Slow);
}

#[test]
fn a_frame_keeps_its_picture_until_the_sharper_one_is_here() {
    let host = TestHost::new(Scenario::Beside);
    let mut d = Desk::new(&host);
    let small = Ask::shot(of(11), 0.2);
    d.show(std::slice::from_ref(&small));
    assert!(d.model.beside.shot(&of(11), 0.2).is_some());
    host.set(Scenario::BesideNoAnswer);
    d.show(&[Ask::shot(of(11), 2.0)]);
    assert!(
        d.model.beside.shot(&of(11), 2.0).is_some(),
        "the small one meanwhile"
    );
    host.release(false);
    d.later(0.0);
    assert!(d.model.beside.get(&small).is_none(), "then it is let go");
    assert!(d.model.beside.shot(&of(11), 2.0).is_some());
}

#[test]
fn only_some_pictures_are_asked_for_at_once_and_all_of_them_come() {
    let host = TestHost::new(Scenario::BesideNoAnswer);
    let mut d = Desk::new(&host);
    let all: Vec<Ask> = (0..8).map(|n| Ask::shot(of(n), 0.2)).collect();
    d.show(&all);
    let out = |d: &Desk| {
        let waits = |a: &&Ask| d.model.beside.get(a).unwrap().load.waiting_for().is_some();
        all.iter().filter(waits).count()
    };
    assert_eq!(out(&d), 3);
    host.set(Scenario::Beside);
    host.release(false);
    for _ in 0..4 {
        d.later(0.0);
    }
    assert!((0..8).all(|n| d.model.beside.shot(&of(n), 0.2).is_some()));
}

#[test]
fn what_is_done_shows_in_the_panels() {
    let host = TestHost::new(Scenario::Beside);
    let mut d = Desk::new(&host);
    let project = "/exemplo/proj-a".to_string();
    d.show(&[Ask::Use, Ask::Disk, Ask::Design(project.clone(), None)]);
    d.turn(Event::Write(Command::EndProcess {
        pid: 201,
        name: "cargo".into(),
    }));
    let told = d.model.notices.last().unwrap();
    assert_eq!((told.what, told.count), ("write-process-end", Some((2, 2))));
    d.later(0.0);
    let session = &d.model.beside.used().unwrap().owners[1];
    assert_eq!(session.processes.len(), 1);

    d.turn(Event::Write(Command::RemoveWorktree { card: 13 }));
    d.later(0.0);
    assert_eq!(d.model.beside.used().unwrap().worktrees.len(), 1);
    assert_eq!(d.model.beside.disk().unwrap().worktrees.len(), 1);

    d.turn(Event::Write(Command::ReplyDesignComment {
        project: project.clone(),
        doc: "loja".into(),
        comment: 3,
        text: "Está na página 2.".into(),
    }));
    let design = d.model.beside.design(&project, None).unwrap();
    assert_eq!(design.comments[2].replies[0].text, "Está na página 2.");
}

#[test]
fn the_side_chat_starts_with_its_first_message_and_its_words_are_read() {
    let mut d = Desk::new(&TestHost::new(Scenario::Beside));
    // The write is only taken for a session that is there.
    d.show(&[Ask::Side("s0".into())]);
    assert_eq!(d.model.beside.side("s0"), None);
    d.turn(Event::Write(Command::SendSideChat {
        session_id: "s0".into(),
        message: "Por que a lista pula?".into(),
    }));
    let side = d.model.beside.side("s0").unwrap().to_string();
    d.later(0.0);
    let held = &d.model.conversations[&side];
    assert_eq!(held.shown().unwrap().items.len(), 2);
}

#[test]
fn a_late_answer_changes_nothing() {
    let host = TestHost::new(Scenario::BesideNoAnswer);
    let mut d = Desk::new(&host);
    d.show(&[Ask::Use]);
    d.turn(Event::Again(Read::Beside(Ask::Use)));
    let error = ProtoError::new(ErrorCode::Internal, "late");
    let late = Envelope {
        v: PROTOCOL,
        seq: 1,
        ts: 0,
        event: Wire::Error {
            id: Some(RequestId(1)),
            error,
        },
    };
    d.turn(Event::Arrived(late));
    let fetch = d.model.beside.get(&Ask::Use).unwrap();
    assert!(fetch.load.waiting_for().is_some() && fetch.load.error().is_none());
}
