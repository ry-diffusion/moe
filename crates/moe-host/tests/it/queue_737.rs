//! Card #737 (ADR 0107): the start queue. With the project's flag on and the worker slots full, `spawn_worker` answers with a place in line
//! (`end`, `next`) or pauses the lowest-priority building worker (`now`), whose card is first in line and comes back in the very same session.
//! Gates, urgent cards and workers waiting on the user are never paused; Autopilot takes the first of the line; a reorder is in the database.

use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::orchestra::autopilot::TickReads;
use moe_host::orchestra::project_key;
use moe_host::orchestra::queue::{set_queue_enabled, QueueMode};
use moe_host::orchestra::spawn::SpawnRequest;
use std::path::{Path, PathBuf};

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repo on `main`, a project of Moe with a worker limit of 1 and the queue on.
fn project(tag: &str, queue: bool) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-737-queue-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a"), "a").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&d, "main");
    moe_host::orchestra::set_wip_limit(&d, 1);
    set_queue_enabled(&d, queue);
    moe_host::store::flush();
    d
}

/// An inbox card with its consequences report on file (the gate does not depend on the claude CLI).
fn inbox_card(project: &Path, title: &str) -> i64 {
    new_card(project, title, false)
}

fn new_card(project: &Path, title: &str, urgent: bool) -> i64 {
    let id = moe_host::store::with("test: add card", move |db| db.add_card(&moe_db::NewCard { project: project_key(project), title: title.into(), spec: "do it".into(), urgent, ..Default::default() })).expect("card added");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
    id
}

fn card(id: i64) -> moe_db::Card {
    moe_host::store::flush();
    moe_host::store::with("test: card", move |db| db.card(id)).unwrap()
}

/// Reloads the Host's cards cache from the database (what the board refresh does).
fn load(h: &HostHandle, p: &Path) {
    moe_host::store::flush();
    let key = project_key(p);
    let cards: Vec<moe_db::Card> = moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    h.test_call("load cards", move |host| {
        host.cards_by_id = std::sync::Arc::new(cards.iter().map(|c| (c.id, c.clone())).collect());
        host.cards_sorted = std::sync::Arc::new(cards);
    })
    .unwrap();
}

/// A card in `building` held by a real worker session of the Host, as a spawn leaves it. Returns the card and the session's key.
fn building(host: &mut Host, p: &Path, title: &str, urgent: bool) -> (i64, String) {
    let id = new_card(p, title, urgent);
    let sid = host.insert_session(moe_acp::AgentKind::Claude, p.to_path_buf(), None, Some(format!("moe/card-{id}")), moe_core::Level::Off, "default");
    let key = host.session(sid).unwrap().key.clone();
    {
        let s = host.session_mut(sid).unwrap();
        s.role = "worker".into();
        s.card_id = Some(id);
    }
    let k = key.clone();
    moe_host::store::with("test: lease", move |db| {
        db.lease(id, &k, Some(&format!("moe/card-{id}")), Some("/nowhere"), std::time::Duration::from_secs(600))
    })
    .unwrap();
    (id, key)
}

fn request(p: &Path, card: i64, queue: Option<QueueMode>) -> SpawnRequest {
    SpawnRequest { project: p.to_path_buf(), card, brief: "make it so".into(), acknowledged: false, agent: None, model: None, from: None, free: None, queue, contract: None }
}

fn spawn(h: &HostHandle, req: SpawnRequest) -> Result<serde_json::Value, String> {
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    futures::executor::block_on(rx).expect("the Host answers").map(|r| serde_json::from_str(&r).expect("a JSON reply"))
}

fn queue(h: &HostHandle, p: &Path) -> Vec<i64> {
    let p = p.to_path_buf();
    h.test_read("queue", move |host| host.queue_ready(&p)).unwrap()
}

#[test]
fn a_full_house_queues_the_card_at_the_end_and_answers_with_its_place() {
    let p = project("end", true);
    let mut host = Host::new();
    let (_a, _) = building(&mut host, &p, "running", false);
    let b = inbox_card(&p, "b");
    let h = HostActor::start(host);
    let h = h.handle();
    load(&h, &p);
    let first = spawn(&h, request(&p, b, None)).expect("never an error");
    assert_eq!((first["queued"].clone(), first["position"].clone()), (true.into(), 1.into()), "{first}");
    let c = inbox_card(&p, "c");
    load(&h, &p);
    let second = spawn(&h, request(&p, c, Some(QueueMode::End))).unwrap();
    assert_eq!(second["position"], 2);
    assert_eq!(queue(&h, &p), vec![b, c]);
    moe_host::store::flush();
    assert_eq!(card(b).lane, "inbox", "still waiting, no worker");
    assert!(card(b).queue_pos.is_some(), "the place is saved");
}

#[test]
fn next_goes_to_the_top_of_the_line() {
    let p = project("next", true);
    let mut host = Host::new();
    building(&mut host, &p, "running", false);
    let (b, c, d) = (inbox_card(&p, "b"), inbox_card(&p, "c"), inbox_card(&p, "d"));
    let h = HostActor::start(host);
    let h = h.handle();
    load(&h, &p);
    spawn(&h, request(&p, b, None)).unwrap();
    spawn(&h, request(&p, c, None)).unwrap();
    let r = spawn(&h, request(&p, d, Some(QueueMode::Next))).unwrap();
    assert_eq!(r["position"], 1);
    assert_eq!(queue(&h, &p), vec![d, b, c]);
}

#[test]
fn with_the_flag_off_the_wip_refusal_is_still_the_answer() {
    let p = project("off", false);
    let mut host = Host::new();
    building(&mut host, &p, "running", false);
    let b = inbox_card(&p, "b");
    let h = HostActor::start(host);
    let h = h.handle();
    load(&h, &p);
    let e = spawn(&h, request(&p, b, Some(QueueMode::Now))).unwrap_err();
    assert!(e.starts_with("WIP limit reached"), "{e}");
}

#[test]
fn now_pauses_the_lowest_priority_worker_and_it_is_the_next_to_come_back_in_the_same_session() {
    let p = project("now", true);
    let mut host = Host::new();
    let (a, a_key) = building(&mut host, &p, "running", false);
    let (b, c) = (inbox_card(&p, "urgent job"), inbox_card(&p, "waiting"));
    let h = HostActor::start(host);
    let h = h.handle();
    load(&h, &p);
    spawn(&h, request(&p, c, None)).unwrap();
    let started = spawn(&h, request(&p, b, Some(QueueMode::Now))).expect("started");
    assert_eq!(started["paused"], a, "{started}");
    assert!(started["message"].as_str().unwrap().contains(&format!("{a_code} was paused", a_code = moe_host::store::code_of(a))));
    // The paused card is first in line, ahead of the one that queued earlier, with its session remembered and the pause in its log.
    assert_eq!(queue(&h, &p), vec![a, c]);
    let paused = card(a);
    assert_eq!((paused.lane.as_str(), paused.session_key.clone(), paused.paused_session.clone()), ("inbox", None, Some(a_key.clone())));
    assert!(moe_host::store::with("test: events", move |db| db.events(a)).unwrap().iter().any(|e| e.kind == "paused" && e.text.contains(&format!("paused for {b_code}", b_code = moe_host::store::code_of(b)))));
    assert_eq!(card(b).lane, "building");
    // The session is intact: still there, not archived, still the worker of its card.
    let key = a_key.clone();
    let kept = h.test_read("session", move |host| host.sessions.iter().find(|s| s.key == key).map(|s| (s.archived, s.card_id))).unwrap();
    assert_eq!(kept, Some((false, Some(a))));
    // Autopilot picks the first of the line: the paused card, not the one that queued before the pause.
    let cards: Vec<moe_db::Card> = moe_host::store::with("test: cards", |db| db.cards(None)).unwrap();
    let briefs = [(a, "old brief".to_string()), (c, "brief c".to_string())].into_iter().collect();
    let reads = TickReads { cards: cards.into_iter().filter(|x| x.project == project_key(&p)).collect(), briefs, ..TickReads::default() };
    let pick = h.test_call("pick", move |host| host.spawn_pass(&reads.cards.clone(), &reads, false).pick).unwrap();
    assert_eq!(pick.map(|(id, _)| id), Some(a));
    // The slot opens (the other worker leaves building); the spawn for the paused card resumes ITS session.
    moe_host::store::with("test: validating", move |db| db.move_card(b, "validating", None, None)).unwrap();
    load(&h, &p);
    let back = spawn(&h, request(&p, a, None)).expect("resumed");
    assert_eq!((back["session_id"].as_str(), back["resumed"].clone()), (Some(a_key.as_str()), true.into()), "{back}");
    assert_eq!(card(a).paused_session, None, "the pause is over");
    let key = a_key.clone();
    let told = h
        .test_read("transcript", move |host| host.sessions.iter().find(|s| s.key == key).map(|s| s.t.items.len() + s.queue.len()))
        .unwrap()
        .unwrap_or(0);
    assert!(told > 0, "the same session was told to continue");
    assert_eq!(h.test_read("sessions", move |host| host.sessions.iter().filter(|s| s.card_id == Some(a)).count()).unwrap(), 1, "no second session for the card");
}

#[test]
fn now_never_pauses_a_gate_an_urgent_card_or_a_worker_waiting_on_the_user() {
    let p = project("never", true);
    let mut host = Host::new();
    let (urgent, _) = building(&mut host, &p, "urgent one", true);
    let b = inbox_card(&p, "b");
    let h = HostActor::start(host);
    let h = h.handle();
    load(&h, &p);
    let r = spawn(&h, request(&p, b, Some(QueueMode::Now))).expect("queued, not an error");
    assert_eq!(r["queued"], true, "{r}");
    assert_eq!(card(urgent).lane, "building", "the urgent worker kept its slot");
    assert_eq!(queue(&h, &p), vec![b], "the card took the top of the line");
    // A worker waiting on the user holds a slot too, and is not touched either.
    let p2 = project("never2", true);
    let mut host = Host::new();
    let (parked, _) = building(&mut host, &p2, "parked", false);
    moe_host::store::with("test: needs_you", move |db| db.move_card(parked, "needs_you", None, Some("question"))).unwrap();
    let b2 = inbox_card(&p2, "b");
    let h2 = HostActor::start(host);
    let h2 = h2.handle();
    load(&h2, &p2);
    assert_eq!(spawn(&h2, request(&p2, b2, Some(QueueMode::Now))).unwrap()["queued"], true);
    assert_eq!(card(parked).lane, "needs_you");
}

#[test]
fn a_reorder_is_kept_after_the_host_restarts() {
    let p = project("reorder", true);
    let (a, b, c) = (inbox_card(&p, "a"), inbox_card(&p, "b"), inbox_card(&p, "c"));
    let first = HostActor::start(Host::new());
    let h = first.handle();
    load(&h, &p);
    let p2 = p.clone();
    let order = h.test_call("reorder", move |host| host.queue_reorder(&p2, vec![c, a])).unwrap();
    assert_eq!(order, vec![c, a, b]);
    moe_host::store::flush();
    drop(first);
    // A new Host reads the database: the order is what was saved.
    let second = HostActor::start(Host::new());
    let h = second.handle();
    load(&h, &p);
    assert_eq!(queue(&h, &p), vec![c, a, b]);
}

#[test]
fn board_list_shows_the_place_in_line_and_queue_position_reorders() {
    let p = project("mcp", true);
    let (a, b, c) = (inbox_card(&p, "a"), inbox_card(&p, "b"), inbox_card(&p, "c"));
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    load(&h, &p);
    let said = h.test_call("move to", move |host| host.queue_move_to(c, 1)).unwrap().unwrap();
    assert_eq!(said, format!("card {c_code} is number 1 in line", c_code = moe_host::store::code_of(c)));
    assert_eq!(queue(&h, &p), vec![c, a, b]);
    assert!(h.test_call("beyond", move |host| host.queue_move_to(c, 99)).unwrap().unwrap().ends_with("number 3 in line"), "a place past the end is the end");
    moe_host::store::flush();
    let key = project_key(&p);
    let cards: Vec<moe_db::Card> = moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    let view = moe_host::orchestra::prompts::cards_view(&cards, &moe_host::kept::Sessions::default(), &moe_host::orchestra::BoardQuery::default());
    let place = |id: i64| view.as_array().unwrap().iter().find(|v| v["card"] == id).map(|v| v["queue_position"].clone());
    assert_eq!((place(a), place(b), place(c)), (Some(1.into()), Some(2.into()), Some(3.into())));
    // A card that is not in the inbox has no place; with the flag off nobody does.
    let off = project("mcp-off", false);
    let x = inbox_card(&off, "x");
    let key = project_key(&off);
    let cards: Vec<moe_db::Card> = moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    let view = moe_host::orchestra::prompts::cards_view(&cards, &moe_host::kept::Sessions::default(), &moe_host::orchestra::BoardQuery::default());
    assert!(view.as_array().unwrap().iter().find(|v| v["card"] == x).unwrap().get("queue_position").is_none());
}

/// The cards of `p` from the database with `briefs` stored, as a tick reads them.
fn reads_of(p: &Path, ids: &[i64]) -> TickReads {
    moe_host::store::flush();
    let key = project_key(p);
    let cards: Vec<moe_db::Card> = moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    TickReads { cards, briefs: ids.iter().map(|id| (*id, format!("brief {id}"))).collect(), ..TickReads::default() }
}

/// The card's ADR 0107 rule in the pick pass: with the flag on the saved order picks, even over an urgent and an older card; off, the old order.
#[test]
fn the_pick_pass_follows_the_queue_with_the_flag_on_and_the_old_order_with_it_off() {
    for (flag, want_first) in [(true, "queued first"), (false, "urgent")] {
        let p = project(&format!("pick-{flag}"), flag);
        let urgent = new_card(&p, "urgent", true);
        let old = inbox_card(&p, "old");
        let first = inbox_card(&p, "queued first");
        let key = project_key(&p);
        moe_host::store::with("test: order", move |db| db.queue_reorder(&key, &[first, old])).unwrap();
        let reads = reads_of(&p, &[urgent, old, first]);
        let mut host = Host::new();
        let cards = reads.cards.clone();
        let pick = host.spawn_pass(&cards, &reads, false).pick.map(|(id, _)| id);
        let title = |id: i64| card(id).title;
        assert_eq!(pick.map(title).as_deref(), Some(want_first), "flag {flag}");
    }
}

/// ADR 0082 amendment: a card a preemption paused is not a `stopped` card, so Autopilot may start it (it is first in line); one the orchestrator
/// ended is still held.
#[test]
fn a_paused_card_is_not_held_as_stopped_but_an_ended_one_still_is() {
    let p = project("not-stopped", true);
    let mut host = Host::new();
    let (paused, _) = building(&mut host, &p, "paused", false);
    let (ended, _) = building(&mut host, &p, "ended", false);
    let waiting = inbox_card(&p, "waiting");
    let h = HostActor::start(host);
    let h = h.handle();
    load(&h, &p);
    h.test_call("pause", move |host| host.pause_worker(paused, waiting)).unwrap().unwrap();
    moe_host::store::with("test: ended", move |db| db.stop_worker_card(ended, "inbox", None, "freed the slot")).unwrap();
    moe_host::store::flush();
    let reads = moe_host::store::with("test: tick", |db| moe_host::orchestra::autopilot::load_tick(&moe_host::orchestra::autopilot::DbSource(db))).unwrap();
    assert!(!reads.stopped.contains(&paused), "a pause is not a stop");
    assert!(reads.stopped.contains(&ended), "an ended worker stays held until a later move or spawn");
    let reads = TickReads { briefs: [(paused, "b".to_string()), (ended, "b".to_string()), (waiting, "b".to_string())].into_iter().collect(), ..reads };
    let cards: Vec<moe_db::Card> = reads.cards.iter().filter(|c| c.project == project_key(&p)).cloned().collect();
    let mut fresh = Host::new();
    assert_eq!(fresh.spawn_pass(&cards, &reads, false).pick.map(|(id, _)| id), Some(paused), "the paused card is first in line and Autopilot takes it");
}

// ---- card #1147: the acknowledgement of a card that joins the line ----

/// Files a high-friction report for the card's text as it is now.
fn high_report(id: i64) {
    let card = card(id);
    let mut report = moe_core::consequences::Report::default();
    report.axes[0].score = moe_core::consequences::GATE_AT;
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&report).unwrap());
    moe_host::store::with("test: high report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
}

/// Queues `id` with `acknowledged: true` behind the running card and returns the answer's message.
fn queue_acknowledged(h: &HostHandle, p: &Path, id: i64) -> String {
    let r = spawn(h, SpawnRequest { acknowledged: true, ..request(p, id, None) }).expect("queued");
    assert_eq!(r["queued"], true, "{r}");
    r["message"].as_str().unwrap().to_string()
}

/// The slot of `running` opens and `id` starts the way Autopilot starts it: without `acknowledged`. The raw answer (a hold is plain text).
fn start_from_line(h: &HostHandle, p: &Path, running: i64, id: i64) -> String {
    moe_host::store::with("test: validating", move |db| db.move_card(running, "validating", None, None)).unwrap();
    load(h, p);
    let req = request(p, id, None);
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    futures::executor::block_on(rx).expect("the Host answers").expect("not an error")
}

fn lane_in_cache(h: &HostHandle, id: i64) -> String {
    h.test_read("lane", move |host| host.cached_card(id).unwrap().lane).unwrap()
}

fn acknowledged_on_log(id: i64) -> bool {
    moe_host::orchestra::consequences::ack_stored(&card(id))
}

#[test]
fn an_acknowledged_card_that_waited_in_line_starts_without_asking_again() {
    let p = project("ack", true);
    let mut host = Host::new();
    let (a, _) = building(&mut host, &p, "running", false);
    let b = inbox_card(&p, "b");
    high_report(b);
    let actor = HostActor::start(host);
    let h = actor.handle();
    load(&h, &p);
    let said = queue_acknowledged(&h, &p, b);
    assert!(!said.contains("not recorded"), "{said}");
    assert!(acknowledged_on_log(b));
    let started = start_from_line(&h, &p, a, b);
    assert!(moe_host::orchestra::autopilot::reply_has_session(&started), "{started}");
    assert_eq!(lane_in_cache(&h, b), "building");
}

#[test]
fn a_card_without_a_report_joins_the_line_but_its_acknowledgement_is_not_recorded() {
    let p = project("ack-none", true);
    let mut host = Host::new();
    let (a, _) = building(&mut host, &p, "running", false);
    let key = project_key(&p);
    let b = moe_host::store::with("test: add card", move |db| db.add_card(&moe_db::NewCard { project: key, title: "b".into(), spec: "do it".into(), ..Default::default() })).unwrap();
    let actor = HostActor::start(host);
    let h = actor.handle();
    load(&h, &p);
    let said = queue_acknowledged(&h, &p, b);
    assert!(said.contains("not recorded") && said.contains("no consequences report yet"), "{said}");
    assert!(!acknowledged_on_log(b));
    // The report arrives and it is high: nobody accepted it, so the gate asks.
    high_report(b);
    let held = start_from_line(&h, &p, a, b);
    assert!(held.contains("was not started"), "{held}");
    assert_eq!(lane_in_cache(&h, b), "needs_you");
}

#[test]
fn an_acknowledgement_given_in_line_does_not_cover_a_spec_changed_after_it() {
    let p = project("ack-spec", true);
    let mut host = Host::new();
    let (a, _) = building(&mut host, &p, "running", false);
    // A tracker's card: its spec is edited by syncing it again.
    let new = moe_db::NewCard { project: project_key(&p), title: "b".into(), spec: "do it".into(), external_id: Some("test:1147".into()), ..Default::default() };
    let first = new.clone();
    let b = moe_host::store::with("test: add card", move |db| db.upsert_external(&first)).unwrap();
    high_report(b);
    let actor = HostActor::start(host);
    let h = actor.handle();
    load(&h, &p);
    queue_acknowledged(&h, &p, b);
    assert!(acknowledged_on_log(b));
    moe_host::store::with("test: edit spec", move |db| db.upsert_external(&moe_db::NewCard { spec: "do something else".into(), ..new })).unwrap();
    high_report(b);
    assert!(!acknowledged_on_log(b), "the mark follows the spec text");
    let held = start_from_line(&h, &p, a, b);
    assert!(held.contains("was not started"), "{held}");
    assert_eq!(lane_in_cache(&h, b), "needs_you");
}

// ---- card #1156: the acknowledgement given while the card is still in needs_you ----

/// MOE-1036: the gate parked the card in `needs_you`, the slots filled up, and the user's go-ahead came as a `spawn_worker acknowledged=true`
/// that was refused ("only inbox cards queue"). Returns the project, the Host, the running card and the card, back in the inbox.
fn accepted_in_needs_you(tag: &str) -> (PathBuf, HostActor, i64, i64) {
    let p = project(tag, true);
    let mut host = Host::new();
    let (a, _) = building(&mut host, &p, "running", false);
    let new = moe_db::NewCard { project: project_key(&p), title: "b".into(), spec: "do it".into(), external_id: Some(format!("test:1156-{tag}")), ..Default::default() };
    let b = moe_host::store::with("test: add card", move |db| db.upsert_external(&new)).unwrap();
    high_report(b);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let held = start_from_line(&h, &p, a, b);
    assert!(held.contains("was not started"), "{held}");
    moe_host::store::flush();
    moe_host::store::with("test: building", move |db| db.move_card(a, "building", None, None)).unwrap();
    moe_host::store::with("test: needs_you", move |db| db.move_card(b, "needs_you", None, None)).unwrap();
    load(&h, &p);
    let refused = spawn(&h, SpawnRequest { acknowledged: true, ..request(&p, b, Some(QueueMode::Next)) }).unwrap_err();
    assert!(refused.contains("only inbox cards queue"), "{refused}");
    assert!(acknowledged_on_log(b), "the refusal does not lose the go-ahead");
    moe_host::store::with("test: inbox", move |db| db.move_card(b, "inbox", None, None)).unwrap();
    (p, actor, a, b)
}

#[test]
fn a_card_accepted_in_needs_you_and_sent_back_to_the_inbox_starts_from_the_line() {
    let (p, actor, a, b) = accepted_in_needs_you("ack-parked");
    let h = actor.handle();
    let started = start_from_line(&h, &p, a, b);
    assert!(moe_host::orchestra::autopilot::reply_has_session(&started), "{started}");
    assert_eq!(lane_in_cache(&h, b), "building");
}

#[test]
fn a_card_accepted_in_needs_you_whose_spec_changed_asks_again() {
    let (p, actor, a, b) = accepted_in_needs_you("ack-parked-spec");
    let h = actor.handle();
    let edited = moe_db::NewCard { project: project_key(&p), title: "b".into(), spec: "do something else".into(), external_id: Some("test:1156-ack-parked-spec".into()), ..Default::default() };
    moe_host::store::with("test: edit spec", move |db| db.upsert_external(&edited)).unwrap();
    high_report(b);
    let held = start_from_line(&h, &p, a, b);
    assert!(held.contains("was not started"), "{held}");
    assert_eq!(lane_in_cache(&h, b), "needs_you");
}

/// Any other refusal keeps the go-ahead too, once; with the queue off nothing changes.
#[test]
fn a_refused_spawn_keeps_the_acknowledgement_only_with_the_queue_on() {
    for on in [true, false] {
        let p = project(&format!("ack-refused-{on}"), on);
        let dep = inbox_card(&p, "first");
        let b = inbox_card(&p, "b");
        moe_host::store::with("test: dep", move |db| db.set_card_deps(b, &[dep])).unwrap();
        high_report(b);
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        load(&h, &p);
        for _ in 0..2 {
            let e = spawn(&h, SpawnRequest { acknowledged: true, ..request(&p, b, None) }).unwrap_err();
            assert!(e.contains("is blocked by"), "{e}");
            moe_host::store::flush();
        }
        let marks = moe_host::store::with("test: events", move |db| db.events(b)).unwrap().iter().filter(|e| e.kind == "decision").count();
        assert_eq!(marks, usize::from(on), "queue on: {on}");
    }
}
