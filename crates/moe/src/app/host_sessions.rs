//! Card #349 (ADR 0049, phase 1.6): agent events and stored transcripts reach a client only as `Item` events and
//! pages. These tests hold the host path to the old one: the #343 fold gives the same items through it, a reattach after
//! a restart gives the same transcript, a long transcript pages instead of going whole, an archived session loads on
//! demand, and a callback of a superseded connection (ADR 0031/0033) is ignored.

use futures::channel::mpsc;
use gpui::TestAppContext;
use moe_acp::Event;
use moe_core::Item;
use moe_proto::Command;
use serde_json::{Value, json};

use super::*;
use crate::app::characterization::{add_session, moe, moe_without_follower};
use crate::client::{Client, FIRST_PAGE};

fn up(u: Value) -> Event {
    Event::Update(json!({"sessionId": "s", "update": u}))
}

fn chunk(kind: &str, text: &str) -> Event {
    up(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
}

/// The recorded turn of the #343 fold test (`moe-core/tests/transcript_fold.rs`), as the holder delivers it.
fn recorded_turn() -> Vec<Event> {
    vec![
        chunk("agent_thought_chunk", "hmm "),
        chunk("agent_thought_chunk", "ok"),
        chunk("agent_message_chunk", "Looking "),
        chunk("agent_message_chunk", "at it."),
        up(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run tests", "kind": "execute", "status": "pending", "rawInput": {"command": "cargo test"}})),
        up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "2 passed"}}]})),
        up(json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Edit a.rs", "kind": "edit", "status": "in_progress"})),
        up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t2", "status": "completed", "content": [{"type": "diff", "path": "a.rs", "oldText": "a", "newText": "b"}]})),
        up(json!({"sessionUpdate": "plan", "entries": [{"content": "fix", "status": "completed"}, {"content": "test", "status": "in_progress"}]})),
        up(json!({"sessionUpdate": "usage_update", "used": 1200, "size": 200_000})),
    ]
}

/// Delivers `events` the way the connection does: each followed by the holder's `Seq`, and the mirror pulled after each.
fn deliver(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, events: Vec<Event>, first_seq: u64) {
    for (n, ev) in events.into_iter().enumerate() {
        let (a, b) = m.update(vcx, |m, cx| (m.on_event(id, ev, cx), m.on_event(id, Event::Seq(first_seq + n as u64), cx)));
        // The Host takes the two in the order they were posted; the shell's half runs when its answer lands.
        crate::app::characterization::finish(m, vcx, a);
        crate::app::characterization::finish(m, vcx, b);
    }
}

fn mirror_items(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, key: &str) -> (usize, Vec<Item>) {
    crate::app::characterization::sync_mirror(m, vcx);
    m.update(vcx, |m, _| {
        let s = m.session_client.as_ref().and_then(|c| c.1.session(key)).expect("the mirror knows the session");
        (s.base, s.items.clone())
    })
}

/// The #343 fold, through the host: agent events become items on the host and the client mirror ends with exactly
/// those items, the same ones the fold alone produces.
#[gpui::test]
fn the_343_fold_gives_identical_items_through_the_host(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h349-fold", "chat", "/tmp/h349");
    crate::app::characterization::sync_mirror(&m, vcx); // the follower attaches and fetches its first page
    m.update(vcx, |m, _| m.session_mut(id).unwrap().t.push_user("fix the bug".into(), vec![]));
    let events = recorded_turn();
    // The reference: the same updates folded into a bare transcript, which is what #343 characterized.
    let mut reference = moe_core::Transcript::default();
    reference.push_user("fix the bug".into(), vec![]);
    for e in &events {
        if let Event::Update(p) = e {
            reference.apply(p);
        }
    }
    deliver(&m, vcx, id, events, 1);
    let (base, got) = mirror_items(&m, vcx, "h349-fold");
    let host = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.to_vec());
    assert_eq!(base, 0);
    assert_eq!(got, reference.items.to_vec(), "the client sees what the fold alone gives");
    assert_eq!(got, host, "and what the host holds");
    assert!(got.len() >= 5, "{got:?}");
    // The facts follow too.
    let seen = m.update(vcx, |m, _| m.session_client.as_ref().unwrap().1.session("h349-fold").unwrap().info.clone());
    assert_eq!(seen.last_message.as_deref(), Some("Looking at it."));
}

/// A restart: the transcript is saved with its replay point, a new process loads it, reattaches and gets the events after
/// that point replayed. A client that subscribes afterwards reads the same transcript an uninterrupted run has.
#[gpui::test]
fn a_reattach_after_a_restart_gives_the_same_transcript(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h349-restart", "chat", "/tmp/h349");
    m.update(vcx, |m, _| m.session_mut(id).unwrap().t.push_user("go".into(), vec![]));
    let mut events = recorded_turn();
    // The uninterrupted run, for reference.
    let mut reference = moe_core::Transcript::default();
    reference.push_user("go".into(), vec![]);
    // The user's line carries the second it was typed at; the reference is built a moment later, maybe across a second boundary: it is the same line.
    let typed = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items[0].clone());
    reference.items[0] = typed;
    for e in &events {
        if let Event::Update(p) = e {
            reference.apply(p);
        }
    }
    let tail = events.split_off(events.len() / 2);
    let saved_at = events.len() as u64;
    deliver(&m, vcx, id, events, 1);
    // Saved with the replay point, then the process goes away.
    m.update(vcx, |m, _| moe_host::store::save_full(&m.session_mut(id).unwrap(), None));
    moe_host::store::flush();
    let row = moe_host::store::read("saved row", moe_db::Db::sessions).unwrap().into_iter().find(|r| r.key == "h349-restart").expect("saved");
    assert_eq!(row.last_seq, i64::try_from(saved_at).unwrap(), "the replay point is saved with the transcript");
    // The new process: the session is back from the store, its transcript read, and nobody follows yet.
    m.update(vcx, |m, _| {
        m.session_client = None;
        let mut fresh = Session::new(id, moe_acp::AgentKind::Claude, "/tmp/h349".into(), moe_core::Level::default());
        fresh.key = "h349-restart".into();
        fresh.role = "chat".into();
        fresh.transcript_loaded = false;
        fresh.last_seq = u64::try_from(row.last_seq).unwrap();
        *m.session_mut(id).unwrap() = fresh;
    });
    let loaded = moe_host::store::read("load", |db| moe_host::store::load_transcripts(db, &["h349-restart".to_string()])).unwrap().remove(0);
    m.update(vcx, |m, _| assert!(m.session_mut(id).unwrap().apply_transcript(loaded.t)));
    // The client subscribes, then the holder replays what came after `last_seq`.
    crate::app::characterization::sync_mirror(&m, vcx);
    deliver(&m, vcx, id, tail, saved_at + 1);
    let (base, got) = mirror_items(&m, vcx, "h349-restart");
    assert_eq!((base, &got), (0, &reference.items.to_vec()), "the same transcript as a run nobody restarted");
    let host = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.to_vec());
    assert_eq!(host, reference.items.to_vec());
    // A resync (the host lost track of what followers know) refetches and lands on the same items.
    m.update(vcx, |m, _| m.hub.resync_sessions(0));
    assert_eq!(mirror_items(&m, vcx, "h349-restart").1, reference.items.to_vec());
}

/// A long transcript reaches the client by pages: the newest first, older ones on request, never more than the cap.
#[gpui::test]
fn a_long_transcript_pages_correctly(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h349-long", "chat", "/tmp/h349");
    let n = 2 * FIRST_PAGE + 57;
    m.update(vcx, |m, _| {
        let t = &mut m.session_mut(id).unwrap().t;
        for i in 0..n {
            t.push_user(format!("m{i}"), vec![]);
        }
    });
    let want = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.to_vec());
    let (base, first) = mirror_items(&m, vcx, "h349-long");
    assert_eq!((base, first.len()), (n - FIRST_PAGE, FIRST_PAGE), "the first fetch is the newest page only, not the whole transcript");
    assert_eq!(first, want[n - FIRST_PAGE..]);
    // Events after the page extend the window at its end.
    m.update(vcx, |m, _| m.session_mut(id).unwrap().t.push_user("last".into(), vec![]));
    let (_, grown) = mirror_items(&m, vcx, "h349-long");
    assert_eq!(grown.len(), FIRST_PAGE + 1);
    // Scrolling up: older pages prepend until the window is the whole transcript.
    let mut rounds = 0;
    loop {
        let ask = m.update(vcx, |m, _| m.session_client.as_ref().unwrap().1.older("h349-long", FIRST_PAGE));
        let Some(cmd) = ask else { break };
        m.update(vcx, |m, _| {
            let (client, mirror) = m.session_client.as_mut().unwrap();
            let id = client.send(cmd);
            mirror.sent("h349-long", id);
        });
        crate::app::characterization::sync_mirror(&m, vcx);
        rounds += 1;
        assert!(rounds <= 4, "paging must end");
    }
    assert_eq!(rounds, 2, "157 items behind the first page, in pages of 100: two more fetches");
    let (base, all) = mirror_items(&m, vcx, "h349-long");
    let want = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.to_vec());
    assert_eq!((base, all), (0, want));
    // The host never answers with more than its cap, whatever the client asks for.
    let task = m.update(vcx, |m, cx| m.read_command(&Command::GetTranscriptPage { session_id: "h349-long".into(), before: None, limit: 100_000 }, None, cx));
    let page = crate::app::characterization::finish(&m, vcx, task).unwrap();
    let page = page.into_response::<moe_proto::TranscriptPage>().unwrap();
    assert_eq!(page.items.len(), 200);
    assert!(page.has_more);
}

/// Card #612: a fake agent writing, chunk by chunk, through a long answer and tool calls. After every chunk the chat reads the same rows
/// and the same items through the mirror as through the session's own transcript, and the streaming item grows in the window.
#[gpui::test]
fn a_streaming_agent_shows_the_same_through_the_mirror(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h612-stream", "chat", "/tmp/h612");
    crate::app::characterization::sync_mirror(&m, vcx);
    m.update(vcx, |m, _| m.session_mut(id).unwrap().t.push_user("write it".into(), vec![]));
    let mut events = vec![];
    for i in 0..12 {
        events.push(chunk("agent_message_chunk", &format!("word{i} ")));
        if i == 5 {
            events.push(up(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run tests", "kind": "execute", "status": "pending"})));
            events.push(up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"})));
        }
    }
    for (n, ev) in events.into_iter().enumerate() {
        deliver(&m, vcx, id, vec![ev], n as u64 + 1);
        crate::app::characterization::sync_mirror(&m, vcx);
        m.update(vcx, |m, _| {
            let s = m.sessions().get(id).unwrap();
            let win = m.items_of(s);
            assert!(m.items_rev(s).0, "the chat reads the mirror");
            let old: Vec<Item> = s.transcript().items.to_vec();
            assert_eq!(win.iter().cloned().collect::<Vec<_>>(), old, "same items after every chunk");
            assert_eq!(m.chat_rows(s).as_slice(), crate::view::transcript_rows(&s.transcript().items).as_slice(), "same rows");
        });
    }
    let text = m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        m.items_of(s).iter().filter_map(|it| if let Item::Agent { text, .. } = it { Some(text.clone()) } else { None }).collect::<String>()
    });
    assert!((0..12).all(|i| text.contains(&format!("word{i} "))), "{text}");
}

/// Card #645: chunks, a tool, a steer and more chunks land between two mirror pulls; the mirror ends with the host's items.
#[gpui::test]
fn chunks_a_tool_and_a_steer_between_two_pulls_reach_the_mirror_whole(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h645", "chat", "/tmp/h645");
    crate::app::characterization::sync_mirror(&m, vcx);
    m.update(vcx, |m, _| m.session_mut(id).unwrap().t.push_user("go".into(), vec![]));
    deliver(&m, vcx, id, vec![chunk("agent_message_chunk", "O mascote ")], 1);
    crate::app::characterization::sync_mirror(&m, vcx);
    deliver(&m, vcx, id, vec![chunk("agent_message_chunk", "ficou bom. "), chunk("agent_message_chunk", "Moe e Fujoshi ")], 2);
    m.update(vcx, |m, _| m.session_mut(id).unwrap().t.push_user("steer".into(), vec![]));
    deliver(&m, vcx, id, vec![chunk("agent_message_chunk", "agora são bolinhas.")], 4);
    deliver(&m, vcx, id, vec![up(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "x", "kind": "execute", "status": "completed"})), chunk("agent_message_chunk", "Aceitei "), chunk("agent_message_chunk", "as consequências.")], 5);
    crate::app::characterization::sync_mirror(&m, vcx);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let win: Vec<Item> = m.items_of(s).iter().cloned().collect();
        assert_eq!(win, s.transcript().items.to_vec());
    });
}

/// An archived session's transcript is read from the store when a client asks for it, off the UI thread: the read
/// waits for the load and then answers with pages, and the load is not a flood of `ItemAppended`.
#[gpui::test]
fn an_unloaded_session_loads_on_demand_and_pages(cx: &mut TestAppContext) {
    let (m, vcx) = moe_without_follower(cx);
    let id = add_session(&m, vcx, "h349-archived", "chat", "/tmp/h349");
    m.update(vcx, |m, _| {
        let mut s = m.session_mut(id).unwrap();
        for i in 0..130 {
            s.t.push_user(format!("old {i}"), vec![]);
        }
    });
    let want = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.to_vec());
    m.update(vcx, |m, _| moe_host::store::save_full(&m.session_mut(id).unwrap(), None));
    moe_host::store::flush();
    // Archived at launch: row only, transcript not read.
    m.update(vcx, |m, _| {
        let mut s = m.session_mut(id).unwrap();
        s.t = moe_core::Transcript::default();
        s.transcript_loaded = false;
    });
    let mut client = m.update(vcx, |m, _| {
        let mut t = m.hub.connect();
        t.follow_sessions();
        t
    });
    let ask = client.send(Command::GetTranscriptPage { session_id: "h349-archived".into(), before: None, limit: 50 });
    // The host has served the command (it parked the read and started the load), the shell has not run its tasks yet.
    crate::app::characterization::served(&m, vcx);
    assert!(client.poll().iter().all(|e| !matches!(&e.event, moe_proto::Event::Reply { id, .. } if *id == ask)), "no answer before the transcript is in");
    vcx.run_until_parked();
    let mut got = vec![];
    for _ in 0..50 {
        crate::app::characterization::settle(&m, vcx);
        got.extend(client.poll());
        if got.iter().any(|e| matches!(&e.event, moe_proto::Event::Reply { id, .. } if *id == ask)) {
            break;
        }
        vcx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let Some(moe_proto::Event::Reply { reply, .. }) = got.iter().map(|e| &e.event).find(|e| matches!(e, moe_proto::Event::Reply { id, .. } if *id == ask)) else { panic!("no reply: {got:?}") };
    let page = reply.clone().into_response::<moe_proto::TranscriptPage>().unwrap();
    assert_eq!((page.total, page.loaded, page.items.len()), (130, true, 50));
    assert_eq!(page.items[0].index, 80);
    let from_store: Vec<Item> = page.items.iter().map(|e| e.item.clone()).collect();
    assert_eq!(from_store, want[80..]);
    assert!(got.iter().all(|e| !matches!(e.event, moe_proto::Event::ItemAppended { .. })), "loading is not an append");
}

/// ADR 0031/0033: a callback of a superseded connection changes nothing. The consumer of an agent's events stops at the first
/// event after a newer connection took over, and the holder lock refuses to run the old generation's work.
#[gpui::test]
fn a_stale_generation_callback_is_ignored(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h349-gen", "chat", "/tmp/h349");
    let generation = m.update(vcx, |m, _| m.session_mut(id).unwrap().connection.advance());
    let (tx, rx) = mpsc::unbounded::<Event>();
    m.update(vcx, |_, cx| {
        cx.spawn(async move |this, cx| super::connect::consume_agent_events(this, id, generation, cx, rx).await).detach();
    });
    let count = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.len());
    tx.unbounded_send(chunk("agent_message_chunk", "current")).unwrap();
    crate::app::characterization::settle(&m, vcx);
    assert_eq!(count(&m, vcx), 1, "the current connection's event is applied");
    // A reconnect or a migration advances the generation: the old consumer's next event is dropped.
    let newer = m.update(vcx, |m, _| m.session_mut(id).unwrap().connection.advance());
    assert!(newer > generation);
    tx.unbounded_send(Event::Update(json!({"update": {"sessionUpdate": "tool_call", "toolCallId": "x", "title": "stale", "status": "pending"}}))).unwrap();
    crate::app::characterization::settle(&m, vcx);
    assert_eq!(count(&m, vcx), 1, "a stale event changes nothing");
    assert!(tx.is_closed(), "and its consumer is gone");
    m.update(vcx, |m, _| {
        assert!(!m.with_host(move |h| moe_host::connect::is_current_connection(&h.sessions, id, generation)) && m.with_host(move |h| moe_host::connect::is_current_connection(&h.sessions, id, newer)));
        let c = m.session_mut(id).unwrap().connection.clone();
        assert_eq!(c.with_holder(generation, || "ran"), None, "stale lifecycle work does not touch the holder");
        assert_eq!(c.with_holder(newer, || "ran"), Some("ran"));
    });
}

/// Open-time numbers (card #349), on a COPY of moe.db only: `MOE_BENCH_DB=/copy/moe.db cargo test -p moe --release bench_open_session -- --ignored --nocapture`
/// (debug works too, and is what the numbers in the card were taken with). For the sessions with the most slices:
/// "before" is what opening one costs today (the store read and parse of its transcript, `ensure_loaded`), "after" is the same
/// plus what the host path adds (the newest page as the host serializes it and the mirror folds it in).
#[test]
#[ignore = "needs MOE_BENCH_DB, a copy of a real moe.db"]
fn bench_open_session() {
    let Ok(path) = std::env::var("MOE_BENCH_DB") else { return };
    let db = moe_db::Db::open_read_only(std::path::Path::new(&path)).unwrap();
    let chunks = db.all_chunks().unwrap();
    let mut keys: Vec<(String, usize)> = chunks.iter().map(|(k, v)| (k.clone(), v.len())).collect();
    keys.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    drop(chunks);
    let median = |mut v: Vec<std::time::Duration>| {
        v.sort();
        v[v.len() / 2]
    };
    for (key, slices) in keys.into_iter().take(5) {
        let (mut before, mut after) = (vec![], vec![]);
        let mut shape = (0, 0, 0);
        for _ in 0..7 {
            let t = std::time::Instant::now();
            let loaded = moe_host::store::load_transcripts(&db, std::slice::from_ref(&key)).unwrap().remove(0).t.unwrap_or_else(|(e, _)| panic!("{e}"));
            before.push(t.elapsed());
            // The host path on top: serialize the newest page, fold it into a mirror.
            let t = std::time::Instant::now();
            let total = loaded.items.len();
            let start = total.saturating_sub(FIRST_PAGE);
            let page: Vec<moe_proto::IndexedItem> = loaded.items.skip_to(start).enumerate().map(|(i, item)| moe_proto::IndexedItem { index: start + i, item: item.clone() }).collect();
            let reply = moe_proto::TranscriptPage { items: page, total, has_more: start > 0, loaded: true, ..Default::default() };
            let bytes = serde_json::to_string(&reply).map_or(0, |s| s.len());
            let mut mirror = crate::client::SessionMirror::default();
            let info = moe_proto::SessionInfo { session_id: key.clone(), title: String::new(), agent: "claude".into(), cwd: String::new(), status: moe_proto::SessionStatus::Idle, parent: None, plan: vec![], last_message: None, turns: 0, tokens: 0, place: None };
            mirror.apply(moe_proto::Envelope { v: moe_proto::PROTOCOL, seq: 1, ts: 0, event: moe_proto::Event::SessionUpserted { session: info } });
            let (_, ask) = mirror.wanted(FIRST_PAGE).remove(0);
            mirror.sent(&key, moe_proto::RequestId(7));
            drop(ask);
            mirror.apply(moe_proto::Envelope { v: moe_proto::PROTOCOL, seq: 2, ts: 0, event: moe_proto::Event::Reply { id: moe_proto::RequestId(7), reply: reply.into() } });
            after.push(before.last().copied().unwrap() + t.elapsed());
            let whole = serde_json::to_string(&loaded.items).map_or(0, |s| s.len());
            shape = (total, bytes, whole);
        }
        println!("{key}: {slices} slices, {} items; page reply {} B vs whole transcript {} B; open today {:?}, open on the host path {:?}", shape.0, shape.1, shape.2, median(before), median(after));
    }
}
