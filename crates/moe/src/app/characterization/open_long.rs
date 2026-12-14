//! Card #460: opening a long session is no slower once the views read sessions through `Moe::sessions()`.
//! `cargo test -p moe open_long -- --nocapture` prints the time of the first frame of a 4000-item session and of the next
//! frames (debug build, in-memory database, no HOME touched). The numbers are for the card's before/after budget; the
//! test itself only asserts the chat really rendered.

use std::time::Instant;

use moe_core::Item;

use super::{add_session, moe};

const ITEMS: usize = 4000;

#[gpui::test]
fn open_long_session_first_frame(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "open-long", "chat", "/tmp/open-long");
    m.update(vcx, |m, _| {
        let mut s = m.session_mut(id).unwrap();
        for i in 0..ITEMS / 2 {
            s.t.push_user(format!("question {i}"), vec![]);
            s.t.items.push(Item::Agent { text: format!("answer {i}: {}", "word ".repeat(40)), images: vec![] });
        }
        s.transcript_loaded = true;
        drop(s);
        m.with_host(move |h| h.current = Some(id));
    });
    let first = Instant::now();
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    let first = first.elapsed();
    let rendered = m.update(vcx, |m, _| m.ui.list_key.is_some());
    assert!(rendered, "the chat rendered");
    let again = Instant::now();
    for _ in 0..20 {
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
    }
    let next = again.elapsed();
    println!("open_long: first frame {first:?}, next 20 frames {next:?}");
    // Budget: about 10x what a debug build takes on a quiet machine (first frame ~10ms, 20 frames ~50ms). A regression
    // that makes opening a long session really slower trips it; machine noise does not.
    assert!(first < std::time::Duration::from_millis(500), "first frame {first:?} is over the 500ms budget");
    assert!(next < std::time::Duration::from_millis(2000), "20 frames {next:?} are over the 2s budget");
}
