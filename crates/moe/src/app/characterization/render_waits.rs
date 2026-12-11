//! Card #502: nothing a frame reads waits for the Host's mailbox. The Host lives on its own thread; a render that asked it
//! something would freeze the window whenever the actor is busy (the user suffered that in #481). The views read the
//! snapshot the actor published; `moe_host::actor::render_waits` counts the calls that waited inside a frame and must stay 0.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::session::Session;
use moe_ui::tiles::Pane;

use super::{add_session, moe, new_card};

#[gpui::test]
fn a_frame_never_waits_for_the_host(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/render-waits";
    let boss = add_session(&m, vcx, "rw-boss", "coordinator", cwd);
    let kid = add_session(&m, vcx, "rw-kid", "worker", cwd);
    let chat = add_session(&m, vcx, "rw-chat", "chat", cwd);
    let card = new_card(cwd, "a card on the board");
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
                s.t.push_user(format!("hello {}", s.id), vec![]);
                if s.id == kid {
                    s.parent = Some(boss);
                    s.card_id = Some(card);
                    s.running = true;
                }
            }
            let mut s = Session::new(99_000, AgentKind::Claude, cwd.into(), Level::default());
            s.key = "rw-extra".into();
            s.transcript_loaded = true;
            h.sessions.push(s);
        });
    });
    super::adopt_card(&m, vcx, card);
    let before = moe_host::actor::render_waits();
    // The chat screen, a worker's screen, the board and back: each repaint is a render.
    for id in [Some(chat), Some(kid), None, Some(boss)] {
        m.update(vcx, |m, cx| {
            m.with_host(move |h| h.current = id);
            cx.notify();
        });
        vcx.run_until_parked();
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
    }
    // The other screens and panes a frame can draw: the inspector, the board of a project and every pane of
    // the dock for the worker's session (resources, tasks, changes, side chat and the rest).
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.current = Some(kid));
    });
    m.update(vcx, super::super::Moe::toggle_inspector);
    vcx.run_until_parked();
    for pane in [Pane::Changes, Pane::Terminal, Pane::Side, Pane::Tasks, Pane::Design, Pane::Resources, Pane::Browser, Pane::Plugin] {
        m.update_in(vcx, |m, w, cx| m.toggle_pane(pane, w, cx));
        vcx.run_until_parked();
    }
    m.update(vcx, |m, cx| m.open_board(std::path::PathBuf::from(cwd), cx));
    vcx.run_until_parked();
    m.update(vcx, |m, cx| {
        m.toggle_inspector(cx);
        cx.notify();
    });
    vcx.run_until_parked();
    assert_eq!(moe_host::actor::render_waits(), before, "a render waited for the Host (read a snapshot or a mirror instead): {:?}", moe_host::actor::render_wait_names());
}
