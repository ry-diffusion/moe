//! Card #680 (C-1): what the composer does today, written before it moved to `moe_ui`: the send button, Enter and ⌘Enter, the stop button,
//! the "/" list and its keys, the sleep band, the chin with its pickers, and the × of an attachment. The shapes the test reads are the
//! debug selectors of the composer (`composer-*`), which the new composer keeps. Sends go through the same `Command::Send` the queue
//! tests read (`queued_648`, `send`), so a change of where the box is drawn cannot change where a message goes.

use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::session::Session;

use super::{moe, settle};
use crate::app::Moe;

pub(super) fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

/// A session on screen: Agy (cannot steer, so what is sent while it runs waits in the queue), running or not.
pub(super) fn setup<'a>(cx: &'a mut gpui::TestAppContext, key: &str, running: bool) -> (Entity<Moe>, &'a mut VisualTestContext, u64) {
    let (m, vcx) = moe(cx);
    // Another test may have left the Chat tab open (the tab is saved with the last view): these are the Code tab's composer. The tab
    // first: switching it picks the session on screen.
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    let key = key.to_string();
    let id = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Agy, "/c680".into(), Level::default());
        s.key = format!("{key}-{id}");
        s.transcript_loaded = true;
        s.running = running;
        s.t.push_user("first question".into(), vec![]);
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    // The shell reads the sessions from the snapshot the Host publishes: wait for the one that has this session, running or not.
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| m.sessions().get(id).map(moe_proto::SessionRead::turn_active)), Some(running), "the shell sees the session as the test made it");
    let skey = m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..60 {
        super::sync_mirror_of(&m, vcx, &[skey.as_str()]);
        frame(vcx);
        if vcx.debug_bounds("composer-box").is_some() {
            break;
        }
        settle(&m, vcx);
    }
    (m, vcx, id)
}

fn type_text(m: &Entity<Moe>, vcx: &mut VisualTestContext, text: &str) {
    let text = text.to_string();
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.set_value(text, w, cx))));
    vcx.run_until_parked();
    frame(vcx);
}

/// The "/" the user types: the box has it and the popup is open (the box's change handler does the latter on a real keystroke).
fn open_slash(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    type_text(m, vcx, "/");
    m.update(vcx, |m, cx| {
        m.ui.slash_open = true;
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
}

fn value(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> String {
    m.update(vcx, |m, cx| m.composer.read(cx).value().to_string())
}

fn state(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> String {
    let v = value(m, vcx);
    m.update(vcx, |m, _| format!("host={:?} shell(turn_active,can_send)={:?} value={v:?}", m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map(|s| (s.running, s.connecting, s.queued.len(), s.t.items.len(), s.transcript_loaded))), m.sessions().get(id).map(|s| (s.turn_active(), s.can_send()))))
}

fn queued(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> Vec<String> {
    m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.queued.iter().map(|q| q.text.clone()).collect())))
}

pub(super) fn click(m: &Entity<Moe>, vcx: &mut VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    settle(m, vcx);
    frame(vcx);
}

pub(super) fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

/// The send button of a busy agent that cannot steer: the message waits in the queue, the box empties, and the stop button is drawn too.
#[gpui::test]
fn the_send_button_queues_while_the_agent_runs_and_empties_the_box(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-busy", true);
    type_text(&m, vcx, "do it next");
    assert!(drawn(vcx, "composer-send") && drawn(vcx, "composer-stop"), "running with text: both buttons");
    click(&m, vcx, "composer-send");
    let why = state(&m, vcx, id);
    assert_eq!(queued(&m, vcx, id), ["do it next"], "{why}");
    assert_eq!(value(&m, vcx), "", "the box is empty after a send");
}

/// An idle session: the send goes to the Host and shows as the user's message; nothing waits in the queue.
#[gpui::test]
fn the_send_button_sends_to_an_idle_session(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-idle", false);
    assert!(drawn(vcx, "composer-send") && !drawn(vcx, "composer-stop"), "idle: send only");
    type_text(&m, vcx, "hello there");
    click(&m, vcx, "composer-send");
    assert_eq!(value(&m, vcx), "");
    assert!(queued(&m, vcx, id).is_empty(), "an idle session does not queue");
    let sent = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).is_some_and(|s| s.t.items.iter().any(|i| matches!(i, moe_core::Item::User { text, .. } if text == "hello there")))));
    assert!(sent, "the message reached the session's transcript");
}

/// Nothing typed, nothing attached: the button is drawn but dead (nothing goes out, nothing is queued).
#[gpui::test]
fn an_empty_composer_sends_nothing(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-empty", true);
    // Running and empty: the stop button shows and the send button is not drawn at all.
    assert!(drawn(vcx, "composer-stop") && !drawn(vcx, "composer-send"));
    // Spaces are not a message either: still no send button while it runs.
    type_text(&m, vcx, "   ");
    assert!(!drawn(vcx, "composer-send"), "spaces count as empty");
    assert_eq!(queued(&m, vcx, id).len(), 0);
    // Idle and empty: the button is drawn but dead.
    let (m2, vcx2, id2) = (m.clone(), &mut *vcx, id);
    m2.update(vcx2, |m, _| m.with_host(move |h| h.sessions.iter_mut().find(|s| s.id == id2).unwrap().running = false));
    m2.update(vcx2, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    type_text(&m2, vcx2, "");
    assert!(drawn(vcx2, "composer-send") && !drawn(vcx2, "composer-stop"));
    let before = m2.update(vcx2, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id2).unwrap().t.items.len()));
    click(&m2, vcx2, "composer-send");
    let after = m2.update(vcx2, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id2).unwrap().t.items.len()));
    assert_eq!((before, queued(&m2, vcx2, id2).len()), (after, 0), "nothing went out");
}

/// The stop button cancels the running turn (the Host marks it `user_stopped`).
#[gpui::test]
fn the_stop_button_cancels_the_turn(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-stop", true);
    let stopped = |m: &Entity<Moe>, vcx: &mut VisualTestContext| m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().user_stopped));
    assert!(!stopped(&m, vcx));
    click(&m, vcx, "composer-stop");
    assert!(stopped(&m, vcx));
}

/// Enter sends, ⌘Enter sends as "later" (the Host's `Later` priority is what `queue_message(defer)` writes); both clear the box.
#[gpui::test]
fn enter_sends_and_cmd_enter_defers(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-keys", true);
    type_text(&m, vcx, "first");
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.focus(w, cx))));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    settle(&m, vcx);
    let why = state(&m, vcx, id);
    assert_eq!(queued(&m, vcx, id), ["first"], "Enter in the box sends: {why}");
    assert_eq!(value(&m, vcx), "");
    type_text(&m, vcx, "second");
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.focus(w, cx))));
    vcx.simulate_keystrokes("secondary-enter"); // ⌘ on macOS, Ctrl on Windows and Linux
    vcx.run_until_parked();
    settle(&m, vcx);
    assert_eq!(queued(&m, vcx, id), ["first", "second"], "⌘Enter sends too, behind the first");
    // Shift+Enter is a new line, not a send.
    type_text(&m, vcx, "third");
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.focus(w, cx))));
    vcx.simulate_keystrokes("shift-enter");
    vcx.run_until_parked();
    settle(&m, vcx);
    assert_eq!(queued(&m, vcx, id).len(), 2, "Shift+Enter does not send");
}

/// "/" opens the command list over the box; Down moves, Esc closes it (and keeps the text), Enter picks a row instead of sending.
#[gpui::test]
fn the_slash_list_takes_down_escape_and_enter(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-slash", false);
    open_slash(&m, vcx);
    assert!(drawn(vcx, "slash-list"), "the list opens on '/'");
    assert!(drawn(vcx, "slash-0"));
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.focus(w, cx))));
    let sel = |m: &Entity<Moe>, vcx: &mut VisualTestContext| m.update(vcx, |m, _| m.ui.slash_sel);
    assert_eq!(sel(&m, vcx), 0);
    vcx.simulate_keystrokes("down");
    assert_eq!(sel(&m, vcx), 1, "Down moves the highlight");
    vcx.simulate_keystrokes("up");
    assert_eq!(sel(&m, vcx), 0);
    vcx.simulate_keystrokes("escape");
    assert!(m.update(vcx, |m, _| !m.ui.slash_open), "Esc closes it");
    assert_eq!(value(&m, vcx), "/", "and leaves the text");
    // A click on a row picks it: the row's command is in the box and nothing was sent.
    type_text(&m, vcx, "");
    open_slash(&m, vcx);
    assert!(drawn(vcx, "slash-0"));
    click(&m, vcx, "slash-0");
    assert!(value(&m, vcx).starts_with('/') && value(&m, vcx).len() > 1, "the picked command fills the box: {:?}", value(&m, vcx));
    assert_eq!(queued(&m, vcx, id).len(), 0);
}

/// An account asleep: the band shows over the box with "Wake now"; the click wakes it and the band goes.
#[gpui::test]
fn the_sleep_band_shows_and_wake_now_ends_it(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-sleep", false);
    assert!(!drawn(vcx, "sleep-band"));
    m.update(vcx, |m, _| m.with_host(move |h| h.sleeps.put(&moe_core::sleep::key("agy", None), crate::app::sleep::now_secs() + 3600)));
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    assert!(m.update(vcx, |m, _| m.sleeping_until(id).is_some()), "the snapshot has the sleep");
    assert!(drawn(vcx, "sleep-band"), "the band is over the box");
    super::settle_layout(vcx, &["sleep-band", "composer-box"]);
    let (band, boxb) = (vcx.debug_bounds("sleep-band").unwrap(), vcx.debug_bounds("composer-box").unwrap());
    assert!(band.bottom() <= boxb.top() + gpui::px(1.), "the band sits above the box");
    click(&m, vcx, "wake-now");
    assert_eq!(m.update(vcx, |m, _| m.sleeping_until(id)), None, "wake now clears the sleep");
}

/// The chin under the box: the attach button inside the box at its left, the model and mode pickers and the ring under it at the right.
#[gpui::test]
fn the_box_carries_attach_and_send_and_the_chin_carries_the_pickers(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _id) = setup(cx, "c680-chin", false);
    type_text(&m, vcx, "x");
    super::settle_layout(vcx, &["composer-box", "composer-attach", "composer-send", "composer-chin", "composer-model", "composer-mode", "composer-ring"]);
    let get = |vcx: &mut VisualTestContext, s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
    let (boxb, attach, send, chin) = (get(vcx, "composer-box"), get(vcx, "composer-attach"), get(vcx, "composer-send"), get(vcx, "composer-chin"));
    let (model, mode, ring) = (get(vcx, "composer-model"), get(vcx, "composer-mode"), get(vcx, "composer-ring"));
    assert!(boxb.contains(&attach.center()) && boxb.contains(&send.center()), "attach and send are inside the box");
    assert!(attach.center().x < send.center().x, "attach at the left, send at the right");
    assert!(chin.top() >= boxb.bottom() - gpui::px(1.), "the chin is under the box");
    assert!(model.right() <= mode.left() + gpui::px(1.) && mode.right() <= ring.left() + gpui::px(1.), "model, mode, ring in that order");
    assert!(ring.right() <= chin.right() + gpui::px(1.));
}

/// The × on an attached picture and on a file chip takes it out; the box stays.
#[gpui::test]
fn the_cross_of_an_attachment_and_of_a_chip_removes_it(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _id) = setup(cx, "c680-att", false);
    m.update(vcx, |m, cx| {
        m.attachments.push(moe_core::Img::new("image/png", vec![1, 2, 3]));
        m.files = vec![moe_core::FileRef { path: "/nowhere/a.pdf".into(), name: "a.pdf".into(), size: 3, ..Default::default() }];
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    assert!(drawn(vcx, "att-rm-0") && drawn(vcx, "file-rm-0"));
    click(&m, vcx, "file-rm-0");
    assert_eq!(m.update(vcx, |m, _| (m.attachments.len(), m.files.len())), (1, 0));
    click(&m, vcx, "att-rm-0");
    assert_eq!(m.update(vcx, |m, _| (m.attachments.len(), m.files.len())), (0, 0));
}

/// An attachment alone is a message: the send button works with the box empty.
#[gpui::test]
fn a_file_alone_is_enough_to_send(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "c680-fonly", true);
    m.update(vcx, |m, cx| {
        m.files = vec![moe_core::FileRef { path: "/nowhere/a.pdf".into(), name: "a.pdf".into(), size: 3, ..Default::default() }];
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    click(&m, vcx, "composer-send");
    assert!(m.update(vcx, |m, _| m.files.is_empty()), "the chip left with the message");
    let files = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map_or(0, |s| s.queued.iter().map(|q| q.files.len()).sum::<usize>())));
    assert_eq!(files, 1);
}
