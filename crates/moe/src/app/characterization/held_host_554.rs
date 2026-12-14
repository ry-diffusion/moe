//! Card #554: an edit and a create with the Host held in a channel never make the UI wait. The actor is held by a message that blocks on a
//! channel (no sleeps); each action returns with the actor held and `blocking_calls` did not move. After the release and a `settle` the effects
//! are in the Host, in the order the actions were made.

use gpui::TestAppContext;
use moe_acp::AgentKind;

use super::{add_session, moe, settle};

#[gpui::test]
fn an_edit_and_a_create_do_not_wait_with_the_host_held(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "s554-held", "chat", "/tmp/s554-held");
    settle(&m, vcx);
    let (release, held) = std::sync::mpsc::channel::<()>();
    m.update(vcx, |m, _| {
        m.hpost("test: held host", move |_| {
            held.recv().ok();
        });
    });
    let waits = moe_host::actor::blocking_calls();
    let new = m.update(vcx, |m, cx| {
        // The posted edit, the awaited ones (clear, a suggestion; the idle compaction runs on the Host since #563) and the create, all with the Host busy.
        m.post_edit(id, moe_host::edit::SessionEdit::ToggleQueueCollapsed);
        m.clear_session(id, cx);
        m.send_suggestion(id, 0, cx);
        let new = m.create_session(AgentKind::Claude, "/tmp/s554-held".into(), None, cx);
        // The create shows at once, over the snapshot the Host has not yet replaced.
        assert!(m.sessions().get(new).is_some());
        new
    });
    assert_eq!(moe_host::actor::blocking_calls(), waits, "no action waited for the mailbox");
    release.send(()).unwrap();
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert!(m.snap.session(new).is_some(), "the Host adopted the new session");
        assert!(m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).is_some_and(|s| s.queue_collapsed)), "the posted toggle ran");
    });
}
