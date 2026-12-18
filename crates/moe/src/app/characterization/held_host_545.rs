//! Card #545: with the Host held in a channel (a message that blocks on `recv`, no sleeps) the shell's writes, a new session and a read command
//! never wait and never panic. The UI answers at once; the commands wait their turn in the mailbox's order and take effect, in order, when the
//! Host is released. Nothing of the shell calls `hcall`/`hread` any more (they panicked after 5 s).

use gpui::TestAppContext;
use moe_proto::{Command, Delivery};

use super::{add_session, moe, settle};

#[gpui::test]
fn the_composers_writes_a_new_session_and_a_read_do_not_wait_with_the_host_held(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "h545-held", "chat", "/tmp/h545");
    m.update(vcx, |m, _| m.session_mut(id).unwrap().running = true);
    settle(&m, vcx);
    let (release, held) = std::sync::mpsc::channel::<()>();
    m.update(vcx, |m, _| {
        m.hpost("test: held host", move |_| {
            held.recv().ok();
        });
    });
    let waits = moe_host::actor::blocking_calls();
    let send = |msg: &str, priority| Command::Send { session_id: "h545-held".into(), message: msg.into(), priority, images: vec![], files: vec![], uploads: vec![] };
    let (tasks, new, read) = m.update(vcx, |m, cx| {
        let tasks = vec![
            m.write_command(&send("one", None), None, cx),
            m.write_command(&Command::Steer { session_id: "h545-held".into(), message: "two".into() }, None, cx),
            m.write_command(&send("three", Some(Delivery::Later)), None, cx),
            m.write_command(&Command::Cancel { session_id: "h545-held".into() }, None, cx),
        ];
        // A new session answers at once with its key, over the snapshot the Host has not replaced.
        let new = m.new_session_command(&Command::NewSession { title: Some("held".into()), prompt: None, agent: None, cwd: "/tmp/h545".into(), model: Some("m-545".into()), effort: None, perm_mode: None }, None, cx).expect("a new session starts with the Host held");
        let read = m.read_command(&Command::ListProjects, None, cx);
        cx.notify();
        (tasks, new, read)
    });
    vcx.run_until_parked();
    assert_eq!(moe_host::actor::blocking_calls(), waits, "nothing waited for the mailbox");
    let key = crate::client::payload_json(&new)["session_id"].as_str().unwrap().to_string();
    assert!(m.update(vcx, |m, _| m.sessions().all().any(|s| s.key() == key)), "the new session shows at once");
    // A frame draws with the Host held.
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    assert_eq!(moe_host::actor::blocking_calls(), waits);
    release.send(()).unwrap();
    settle(&m, vcx);
    for t in tasks {
        assert!(super::finish(&m, vcx, t).is_ok());
    }
    assert!(super::finish(&m, vcx, read).is_ok());
    assert!(m.update(vcx, |m, _| m.barrier()));
    let queued = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().queued.iter().map(|q| q.text.clone()).collect::<Vec<_>>()));
    assert_eq!(queued, ["one", "two", "three"], "the commands took effect in the order they were issued");
    assert!(m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().user_stopped)), "the stop reached the session");
    let (rows, model) = m.update(vcx, |m, _| {
        let key = key.clone();
        let rows = m.sessions().all().filter(|s| s.key() == key).count();
        (rows, m.with_host(move |h| h.sessions.iter().find(|s| s.key == key).and_then(|s| s.model.clone())))
    });
    assert_eq!((rows, model.as_deref()), (1, Some("m-545")), "the new session is there once, with its choices");
    m.update(vcx, |m, _| {
        m.session_mut(id).unwrap().queued.clear();
        m.persist_pending();
    });
}
