//! Card #481: the cost of one frame with a big sidebar (~700 sessions over three projects, with orchestrators, agents,
//! side chats and chats with children), a long transcript (4000 items, a third of them tools) and an agent band.
//! `cargo test -p moe frame_cost -- --nocapture` prints the median frame. Only touches the in-memory test database.
//! Uses nothing the card added, so the same file runs against the tree before it (numbers in the card's note).

use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::Session;

use super::moe;

const SESSIONS: u64 = 700;
const ITEMS: usize = 4000;
const FRAMES: usize = 30;

fn tool(id: usize, title: &str) -> serde_json::Value {
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": format!("t{id}"), "title": title, "kind": "edit", "status": "completed", "content": [{"type": "diff", "path": format!("/w/f{}.rs", id % 40), "oldText": "a", "newText": "b"}]}})
}

fn band() -> serde_json::Value {
    let text = |t: &str| serde_json::json!({"type": "Text", "props": {}, "children": [t]});
    let btn = |l: &str, h: u64| serde_json::json!({"type": "Button", "props": {}, "press": {"plugin": "p", "handle": h}, "children": [l]});
    let mut kids: Vec<serde_json::Value> = (0..60).map(|i| serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [text(&format!("metric {i}")), text("value")]})).collect();
    kids.push(serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [btn("Open", 1), btn("Dismiss", 2)]}));
    serde_json::json!({"type": "Box", "props": {"flexDirection": "column"}, "children": kids})
}

#[gpui::test]
fn frame_cost_700_sessions_long_transcript(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let projects = ["/fc/a", "/fc/b", "/fc/c"];
    let current = m.update(vcx, |m, _| {
        m.with_host(move |h| h.projects = projects.iter().map(|p| std::path::PathBuf::from(*p)).collect());
        let mut coords = vec![];
        let add = |m: &mut crate::app::Moe, role: &str, cwd: &str, parent: Option<u64>, branch: Option<&str>| {
            let id = m.with_host(move |h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
            let mut s = Session::new(id, AgentKind::Claude, cwd.into(), Level::default());
            s.key = format!("fc-{id}");
            s.role = role.into();
            s.parent = parent;
            s.branch_name = branch.map(str::to_string);
            s.transcript_loaded = true;
            s.t.push_user(format!("hello {id}"), vec![]);
            m.with_host(move |h| h.sessions.push(s));
            id
        };
        for p in projects {
            coords.push(add(m, "coordinator", p, None, None));
        }
        let mut i = 0u64;
        let mut last_chat = 0;
        while (m.with_host(move |h| h.sessions.len() as u64)) < SESSIONS {
            i += 1;
            let pi = (i % 3) as usize;
            match i % 4 {
                0 => {
                    add(m, "worker", projects[pi], Some(coords[pi]), None);
                }
                1 => {
                    last_chat = add(m, "chat", projects[pi], None, [None, Some("main"), Some("feat")][(i % 3) as usize]);
                }
                2 if last_chat != 0 => {
                    add(m, "worker", projects[pi], Some(last_chat), None);
                }
                _ => {
                    add(m, "chat", projects[pi], None, Some("main"));
                }
            }
        }
        let cur = m.with_host(move |h| h.sessions.last().unwrap().id);
        let mut s = m.session_mut(cur).unwrap();
        for i in 0..ITEMS / 3 {
            s.t.push_user(format!("question {i}"), vec![]);
            s.t.items.push(Item::Agent { text: format!("answer {i}: {}", "word ".repeat(30)), images: vec![] });
            s.t.apply(&tool(i, if i % 9 == 0 { "Agent: look" } else { "Edit" }));
        }
        s.t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "plugin_ui", "tree": band()}}));
        drop(s);
        m.with_host(move |h| h.current = Some(cur));
        // The sessions above were built in the Host after the mirror's follower attached, which a real start never does (a stored session
        // loads before the views follow it): the follower starts from scratch at the first frame, as it does at launch.
        cur
    });
    assert!(m.update(vcx, |m, _| m.sessions().get(current).is_some()));
    // The setup above is ~2000 messages to the Host (a push per session, the long transcript); with the session mirror on (the default since
    // card #612) the Host diffs every session for its follower after each of them, and the shell repaints for each. A real start has no such
    // burst, so the burst is drained here, outside the timed frames. Its cost is `setup_drain` in the line below.
    let drain = Instant::now();
    vcx.run_until_parked();
    let drain = drain.elapsed();
    let mut times = vec![];
    for _ in 0..=FRAMES {
        let t = Instant::now();
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        times.push(t.elapsed());
    }
    let first = times.remove(0);
    times.sort();
    let median = times[times.len() / 2];
    println!("frame_cost: {SESSIONS} sessions, {} items: setup_drain {drain:?}, first {first:?}, median of {FRAMES} {median:?}, worst {:?}", ITEMS / 3 * 3, times.last().unwrap());
    // The 700 sessions live in the Host of this test only, but the binary's tests share one process: leave the Host as found, so a later test
    // that reads every session (the mirror's) does not pay for them.
    m.update(vcx, |m, _| m.with_host(|h| h.sessions.retain(|s| !s.key.starts_with("fc-"))));
    vcx.run_until_parked();
    assert!(median < Duration::from_secs(2), "median frame {median:?}");
}
