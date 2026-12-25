//! Under the conversation: the box where its next message is written (`moe-ui`: `composer.rs`). What becomes of the words is decided in
//! [`crate::composer`].

use moe_kit::composer::{self as look, Dress};
use moe_kit::icons;
use rune::{El, Key, KeyEvent, Tx};
use rune_kit::{Kit, TextArea};

use super::talk::{Known, ask, is_group};
use super::talk_key;
use crate::app::State;
use crate::composer::Draft;
use crate::model::Event;

pub(crate) const FIELD: &str = "composer-text";

pub(super) fn composer(s: &State, k: &Kit, layer: &mut Vec<El>, id: &str) -> Option<El> {
    let draft = s.model.draft()?;
    let wide = s.model.session(id).is_some_and(is_group);
    let i = &s.i18n;
    let running = s.model.running();
    let field = TextArea::new(&draft.text)
        .label(i.t("composer-label"))
        .placeholder(placeholder(s, id, wide))
        .on_edit_opt(|s: &mut State| s.model.draft_mut().map(|d: &mut Draft| &mut d.text))
        .on_submit(|s: &mut State, tx: &mut Tx| submit(s, tx, false))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| typed(s, ev, tx));
    // Each conversation has a box of its own: the caret and what can be undone stay with the words.
    let field = look::words(k, field).key(format!("{FIELD}-{id}"));
    let stop = running.then(|| {
        let name = i.t("m-stop");
        let press = |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Halt);
        };
        look::tool(
            k,
            "composer-stop",
            &icons::STOP,
            name.clone(),
            Dress::Outlined,
            false,
            |b| b.on_press(press),
        )
        .help(name)
    });
    let empty = draft.is_empty();
    let send = (!running || !empty).then(|| {
        let name = i.t(if running { "queue-send" } else { "u-send" });
        let press = |s: &mut State, tx: &mut Tx| submit(s, tx, false);
        look::tool(
            k,
            "composer-send",
            &icons::ARROW_UP,
            name.clone(),
            Dress::Solid,
            empty,
            |b| b.on_press(press),
        )
        .help(name)
    });
    let many = draft.text.text.contains('\n');
    let after = stop.into_iter().chain(send).collect();
    let frame = look::frame(k, false, many, None, None, field, after).key("composer");
    let asked = ask::asked(s, k, &Known::new(s, id));
    let asked = asked.map(|card| look::above(card));
    let sleeps = super::chin::sleeps(s, k, id);
    let chin = (!wide).then(|| super::chin::chin(s, k, layer, id));
    let parts = asked.into_iter().chain(sleeps).chain([frame]);
    Some(look::place(wide, parts.chain(chin.flatten()).collect()))
}

fn placeholder(s: &State, id: &str, wide: bool) -> String {
    let title = s.model.session(id).filter(|_| wide);
    title.map_or_else(
        || s.i18n.t("composer-placeholder"),
        |i| {
            let name = i.title.as_str().into();
            s.i18n.ta("group-placeholder", &[("name", name)])
        },
    )
}

/// The keyboard goes to the box of the open conversation.
pub(crate) fn focus_box(s: &State, tx: &mut Tx) {
    if let Some(id) = &s.model.open {
        tx.focus_when_shown(format!("{FIELD}-{id}"), false);
    }
}

pub(crate) fn submit(s: &mut State, tx: &mut Tx, later: bool) {
    if s.model.may_send() {
        s.send(tx.clock(), Event::Submit(later));
        if let Some(id) = &s.model.open {
            tx.scroll_to_bottom(talk_key(id));
        }
    }
}

/// The keys the box has before the words do.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Enter if ev.mods.cmd => {
            submit(s, tx, true);
            true
        }
        Key::Escape if s.surface.is_none() && s.model.running() => {
            s.send(tx.clock(), Event::Halt);
            true
        }
        _ => false,
    }
}
