//! What is in progress, in the title bar (`moe-ui`: `progress_chip.rs`): one chip for one notice, a count for several, and their list under it.

use moe_core::notice::{APP, Color as Ink, Progress, readable};
use moe_kit::composer::{full_line, share};
use moe_kit::dialog::notice_close;
use moe_kit::talk::{Going, going};
use moe_kit::{IC_SM, PROGRESS_CHIP_W, PROGRESS_LIST_W, SP_1, SP_2, SP_3};
use moe_proto::{Command, Notice};
use rune::{Color, El, Tx, col, row, text};
use rune_kit::{HoverCard, Kit, Placement};

use crate::app::{State, Surface};
use crate::model::Event;

const CHIP: &str = "tb-progress";

/// An accent notice is just running: the quiet colour. The others keep their meaning.
fn ink(k: &Kit, of: Ink) -> Color {
    match of {
        Ink::Accent | Ink::Muted => k.c.text_muted,
        Ink::Red => k.c.danger.fg,
        Ink::Amber => k.c.warning.fg,
        Ink::Green => k.c.success.fg,
    }
}

/// The line under a notice whose share done is known.
fn bar(k: &Kit, of: &Notice) -> Option<El> {
    match of.notice.progress {
        Progress::Fraction(done) => Some(share(k, done, ink(k, of.notice.color))),
        _ => None,
    }
}

pub(super) fn chip(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let all = s.model.in_progress();
    let first = *all.first()?;
    let i = &s.i18n;
    let n = all.len();
    let words = match n {
        1 => first.notice.title.clone(),
        _ => i.ta("progress-many", &[("n", n.into())]),
    };
    let name = match n {
        1 => i.ta("progress-one", &[("title", words.as_str().into())]),
        _ => words.clone(),
    };
    let spinner = going(k, Going::Running, IC_SM);
    let line = full_line(k, CHIP, name, vec![(Some(spinner), words)]);
    let line = line.on_press(|s: &mut State, _: &mut Tx| s.toggle(Surface::Progress));
    if s.surface == Some(Surface::Progress) {
        list(s, k, layer, &all);
    }
    let one = (n == 1).then(|| bar(k, first)).flatten();
    Some(
        col()
            .max_w(PROGRESS_CHIP_W)
            .min_w(0.0)
            .shrink()
            .child(line)
            .children(one),
    )
}

fn list(s: &State, k: &Kit, layer: &mut Vec<El>, all: &[&Notice]) {
    let i = &s.i18n;
    let rows = all.iter().map(|n| {
        let owner = match n.owner.as_str() {
            APP | "" => None,
            "scm" => Some(i.t("owner-scm")),
            "backboard" => Some("Backboard".into()),
            other => Some(readable(other)),
        };
        let small = |said: String, ink| text(said).font(k.ty.small).color(ink).wrap();
        let title = text(n.notice.title.clone())
            .font(k.ty.text_small_medium)
            .color(k.c.text_base)
            .wrap();
        let said = col()
            .grow(1.0)
            .min_w(0.0)
            .shrink()
            .children(owner.map(|o| small(o, k.c.text_faint)))
            .child(title)
            .children(n.notice.body.clone().map(|b| small(b, k.c.text_muted)));
        let dismiss = Command::DismissNotice {
            owner: n.owner.clone(),
            id: n.id.clone(),
        };
        let key = format!("tb-progress-x-{}-{}", n.owner, n.id);
        let close = notice_close(k, &key, i.t("progress-close"));
        let close = close.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Write(dismiss.clone()));
        });
        col()
            .w_full()
            .gap(SP_1)
            .child(
                row()
                    .w_full()
                    .gap(SP_2)
                    .items_start()
                    .child(said)
                    .child(close),
            )
            .children(bar(k, n))
    });
    let body = col()
        .key("tb-progress-list")
        .w_full()
        .padding(SP_2)
        .gap(SP_3)
        .children(rows);
    HoverCard::new("tb-progress-list-card")
        .anchor_key(CHIP)
        .placement(Placement::BottomEnd)
        .width(PROGRESS_LIST_W)
        .open(true)
        .label(i.ta("progress-many", &[("n", all.len().into())]))
        .on_escape(|s: &mut State, _| s.surface = None)
        .child(body)
        .build_overlay(k, layer);
}
