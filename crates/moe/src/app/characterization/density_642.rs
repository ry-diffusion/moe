//! Card #642: the numbers the density change moves. Each scene is drawn headless and the bounds of the named elements are printed
//! (`cargo test -p moe density_642 -- --nocapture`) so the card can quote before and after. The asserts lock only what must hold
//! on any scale: the rows are drawn, and a / and @ entry is `ROW_LIST` tall and the search box `ROW_MAIN`.

use std::time::Duration;

use gpui::{Bounds, Pixels, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::Session;
use moe_ui::tab::MainTab;

use super::{moe, settle};

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(400));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
    vcx.run_until_parked();
}

fn report(vcx: &mut VisualTestContext, scene: &str, names: &[&'static str]) -> Vec<(&'static str, Option<Bounds<Pixels>>)> {
    names.iter().map(|n| {
        let b = vcx.debug_bounds(n);
        match b {
            Some(b) => println!("density {scene} {n}: x={:.1} y={:.1} w={:.1} h={:.1}", b.origin.x.as_f32(), b.origin.y.as_f32(), b.size.width.as_f32(), b.size.height.as_f32()),
            None => println!("density {scene} {n}: -"),
        }
        (*n, b)
    }).collect()
}

#[gpui::test]
fn density_of_the_code_tab_with_a_conversation_and_the_slash_list(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Agy, "/m642".into(), Level::default());
        s.key = format!("m642-{id}");
        s.transcript_loaded = true;
        s.t.push_user("first question".into(), vec![]);
        s.t.items.push(Item::Agent { text: "working on it".into(), images: vec![] });
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
    });
    settle(&m, vcx);
    frame(vcx);
    let top = vcx.debug_bounds("sb-search-wrap").expect("the search box is drawn");
    assert!(top.size.height.as_f32() >= moe_ui::theme::z(moe_ui::scale::ROW_MAIN).as_f32() - 0.5, "the search box is a main row");
    let names = ["tb-wrap", "tb-row", "tb-new", "tb-title", "sb-top", "sb-new", "sb-search", "sb-search-wrap", "sb-footer", "sb-tabs", "ub"];
    report(vcx, "code", &names);
    vcx.update(|w, cx| {
        m.update(cx, |m, cx| {
            m.composer.update(cx, |s, cx| s.set_value("/", w, cx));
            m.ui.slash_open = true;
            cx.notify();
        });
    });
    settle(&m, vcx);
    frame(vcx);
    let got = report(vcx, "slash", &["slash-list", "slash-0", "slash-1"]);
    let row = got[1].1.expect("the first row of the list is drawn");
    let want = moe_ui::theme::z(moe_ui::scale::ROW_LIST).as_f32();
    assert!((row.size.height.as_f32() - want).abs() < 0.5, "a / and @ entry is a list row ({want}px), not {}", row.size.height.as_f32());
}

#[gpui::test]
fn density_of_the_chat_tab(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| {
        m.mirror.projects = vec![std::path::PathBuf::from("/tmp/Projeto 642")].into();
        m.set_tab(MainTab::Chat, cx);
    });
    settle(&m, vcx);
    frame(vcx);
    report(vcx, "chat", &["tb-wrap", "tb-row", "sb-top", "sb-tabs", "sb-footer", "members", "channel-0", "gm-head-0", "gm-row-0", "gm-bar-0", "gm-face-0", "member-0"]);
}
