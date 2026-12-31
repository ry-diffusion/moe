//! The "Slow I/O" warning of the title bar and its list (`moe-ui`: `chrome.rs`, `popovers.rs`), while its setting is on. What is slow is told by
//! the program that owns the store ([`State::slow_io`]).

use moe_kit::{IC_SM, RAD_SM, SLOW_IO_W, SP_1, SP_2, SP_3};
use moe_kit::{LINE, icons};
use rune::{El, Tx, col, icon, row, text};
use rune_kit::{HoverCard, Kit, Placement};

use crate::app::{State, Surface};

const CHIP: &str = "tb-slow-io";

pub(super) fn chip(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let slowest = s.slowest.as_ref()?;
    if !s.model.own().is_some_and(|p| p.io_warning) {
        return None;
    }
    let said = s.i18n.t("slow-io");
    let amber = k.c.warning.fg;
    let words =
        (!moe_kit::nav::tight(k)).then(|| text(said.clone()).font(k.ty.text_small).color(amber));
    let look = row()
        .key(CHIP)
        .h(moe_kit::ASK_BUTTON_H)
        .px(SP_2)
        .gap(SP_1)
        .items_center()
        .radius(RAD_SM)
        .hover_fill(k.c.hover)
        .role("button")
        .label(said.clone())
        .focusable(true)
        .press_on_return()
        .child(
            icon(&icons::WARNING_CIRCLE, IC_SM)
                .color(amber)
                .a11y_hidden(),
        )
        .children(words)
        .help(said.clone())
        .on_press(|s: &mut State, _: &mut Tx| s.toggle(Surface::SlowIo));
    if s.surface == Some(Surface::SlowIo) {
        list(s, k, layer, slowest);
    }
    Some(k.focus_ring(look, LINE, 0.0))
}

fn list(s: &State, k: &Kit, layer: &mut Vec<El>, slowest: &[(String, u64, usize)]) {
    let i = &s.i18n;
    let small = |said: String, ink| text(said).font(k.ty.text_small).color(ink);
    let rows = slowest.iter().map(|(what, ms, n)| {
        let stat = i.ta("slow-io-row", &[("ms", (*ms).into()), ("n", (*n).into())]);
        row()
            .w_full()
            .justify_between()
            .gap(SP_2)
            .child(
                small(what.clone(), k.c.text_base)
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            )
            .child(small(stat, k.c.text_muted))
    });
    let body = col()
        .key("tb-slow-io-list")
        .w_full()
        .padding(SP_3)
        .gap(SP_2)
        .child(
            text(i.t("slow-io"))
                .font(k.ty.text_small_medium)
                .color(k.c.text_base),
        )
        .child(small(i.t("slow-io-body"), k.c.text_muted).wrap())
        .child(
            text(i.t("slow-io-slowest"))
                .font(k.ty.text_small_medium)
                .color(k.c.text_faint),
        )
        .children(rows);
    HoverCard::new("tb-slow-io-card")
        .anchor_key(CHIP)
        .placement(Placement::BottomEnd)
        .width(SLOW_IO_W)
        .open(true)
        .label(i.t("slow-io"))
        .on_escape(|s: &mut State, _| s.surface = None)
        .child(body)
        .build_overlay(k, layer);
}
