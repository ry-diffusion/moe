//! MOE-1588: an issue in draft. Every way that starts a card meets the same no, whoever takes it.

use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::orchestra::autopilot::TickReads;
use moe_host::orchestra::cards::{MoveArgs, move_write};
use moe_host::orchestra::project_key;
use moe_host::orchestra::queue::QueueMode;
use moe_host::store;
use std::path::Path;

use crate::queue_737::{building, card, inbox_card, load, project, queue, request, spawn};

fn draft(p: &Path, title: &str, of: Option<i64>) -> i64 {
    let id = inbox_card(p, title);
    store::with("test: draft", move |db| db.draft_card(id, of)).expect("a draft");
    id
}

/// `spawn_worker` is where the orchestrator, the Start of the board, the line and Autopilot end; the others are the moves and the bundles. The same
/// with a free slot and with a full house, where a start becomes a place in line.
#[test]
fn no_way_that_starts_a_card_starts_a_draft() {
    for full in [false, true] {
        let p = project(&format!("draft-{full}"), true);
        let mut host = Host::new();
        if full {
            building(&mut host, &p, "running", false);
        }
        let d = draft(&p, "d", None);
        let h = HostActor::start(host);
        let h = h.handle();
        load(&h, &p);
        for mode in [None, Some(QueueMode::End), Some(QueueMode::Next), Some(QueueMode::Now)] {
            let e = spawn(&h, request(&p, d, mode)).unwrap_err();
            assert!(e.contains("is a draft") && e.contains("only the user starts it"), "{mode:?}: {e}");
        }
        let q = p.clone();
        assert!(h.test_call("queue", move |host| host.queue_card(&q, d, moe_db::QueuePlace::Next)).unwrap().unwrap_err().contains("is a draft"));
        assert_eq!(queue(&h, &p), Vec::<i64>::new());
        // Autopilot, with a brief on file as if it had been started before.
        let key = project_key(&p);
        let cards = store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
        let reads = TickReads { cards, briefs: [(d, "a brief".to_string())].into_iter().collect(), ..TickReads::default() };
        let pass = h.test_call("pick", move |host| host.spawn_pass(&reads.cards.clone(), &reads, false)).unwrap();
        assert!(pass.pick.is_none(), "{:?}", pass.pick);
        // By the person's hand on the board, and by an agent.
        for lane in ["building", "validating", "ready"] {
            let e = h.test_call("move", move |host| host.move_card_planned(d, lane, None).map(|_| ())).unwrap().unwrap_err();
            assert!(e.contains("is a draft"), "{lane}: {e}");
            let args = MoveArgs { id: d, lane: lane.into(), epoch: None, note: None, deps: None };
            assert!(store::with("test: move", move |db| move_write(db, "coordinator", &args)).unwrap().unwrap_err().contains("is a draft"), "{lane}");
        }
        let key = project_key(&p);
        let bundled = store::with("test: bundle", move |db| Ok(db.create_bundle(&key, "set", "", &[d]).map_err(|e| e.to_string()))).unwrap();
        assert!(bundled.unwrap_err().contains("is a draft"));
        let is = card(d);
        assert_eq!((is.lane.as_str(), is.session_key, is.attempts, is.pack_id, is.draft), ("inbox", None, 0, None, true));
        // Out of the way is not a start.
        h.test_call("move", move |host| host.move_card_planned(d, "paused", Some("later")).map(|_| ())).unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&p);
    }
}

/// What is made of parts is not work of its own: they are what starts.
#[test]
fn an_issue_with_parts_never_starts_itself() {
    let p = project("draft-parts", false);
    let whole = draft(&p, "whole", None);
    let part = draft(&p, "part", Some(whole));
    store::with("test: yes", move |db| db.answer_draft(whole, true, "{}")).unwrap();
    let h = HostActor::start(Host::new());
    let h = h.handle();
    load(&h, &p);
    let e = spawn(&h, request(&p, whole, None)).unwrap_err();
    assert!(e.contains("is made of parts") && e.contains(&store::code_of(part)), "{e}");
    let key = project_key(&p);
    let cards = store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    let briefs = [whole, part].map(|id| (id, "a brief".to_string())).into_iter().collect();
    let reads = TickReads { cards, briefs, ..TickReads::default() };
    let pick = h.test_call("pick", move |host| host.spawn_pass(&reads.cards.clone(), &reads, false).pick).unwrap();
    assert_eq!(pick.map(|(id, _)| id), Some(part));
    let _ = std::fs::remove_dir_all(&p);
}
