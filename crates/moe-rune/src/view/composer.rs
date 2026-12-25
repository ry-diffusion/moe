//! Under the conversation: the box where its next message is written (`moe-ui`: `composer.rs`). What becomes of the words is decided in
//! [`crate::composer`].

use moe_core::slash::{MoeCmd, moe_command};
use moe_core::steps as said;
use moe_kit::button::button;
use moe_kit::composer::{self as look, Dress};
use moe_kit::dialog::dialog;
use moe_kit::icons;
use moe_kit::talk::{code, scroll_box};
use moe_kit::{SP_2, SP_6, WHOLE_H, WHOLE_W};
use moe_proto::Draft as Words;
use rune::{El, Key, KeyEvent, Mods, Tx, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use super::talk::{Known, ask, is_group};
use super::{failure, talk_key, waiting};
use crate::app::{State, Surface};
use crate::composer::Draft;
use crate::load::Load;
use crate::model::{Event, Read};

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
    let parts = asked.into_iter().chain(offered(s, k)).chain(sleeps);
    let parts = parts.chain([frame]).chain(chin.flatten()).collect();
    Some(look::place(wide, parts))
}

/// What "/" or "@" lists, or that it is still being looked for, or why it did not come.
fn offered(s: &State, k: &Kit) -> Option<El> {
    let of = s.model.offered()?;
    let i = &s.i18n;
    let none = match &of.failed {
        Some(error) => {
            let why = crate::connection::why(s, error);
            i.ta("rune-names-failed", &[("why", why.into())])
        }
        None => i.t("rune-names-wait"),
    };
    let mark = of.mark;
    let lines = of.rows.into_iter().map(|c| look::Offer {
        name: format!("{mark}{}", c.name),
        about: [c.hint, c.description].join(" ").trim().to_string(),
    });
    let label = i.t(if mark == '/' {
        "rune-offers-commands"
    } else {
        "rune-offers-names"
    });
    Some(look::offered(
        k,
        label,
        none,
        lines.collect(),
        of.at,
        |s: &mut State, at| s.model.point(Some(at)),
        |s: &mut State, at, tx: &mut Tx| {
            s.model.pick(at);
            focus_box(s, tx);
        },
        |s: &mut State| s.model.point(None),
    ))
}

/// What `/map` found, to copy or to put in the box.
pub(super) fn map(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let of = s.model.boxes.map.as_ref();
    let of = of.filter(|_| s.surface == Some(Surface::Map));
    let i = &s.i18n;
    dialog(
        k,
        layer,
        window,
        "map",
        &i.t("map-title"),
        of.is_some(),
        |d| {
            let shut = |s: &mut State| s.surface = None;
            let d = d
                .width(WHOLE_W.min(window.0 - SP_6 - SP_6))
                .body_padded(true)
                .close_label(i.t("act-close"))
                .on_close(shut);
            let Some((session, of)) = of else { return d };
            let read = Read::Map(session.clone());
            let map = match &of.load {
                Load::Failed { error, .. } => {
                    return d.child(failure(s, k, "map-failed", "rune-map-failed", error, read));
                }
                load => match load.shown() {
                    Some(map) => map,
                    None => return d.child(waiting(s, k, "map-waiting", "rune-map-wait", read)),
                },
            };
            if map.trim().is_empty() {
                let none = text(i.t("map-empty")).font(k.ty.ui).color(k.c.text_muted);
                return d.child(none.key("map-empty").wrap().w_full());
            }
            let (copied, put, session) = (map.clone(), map.clone(), session.clone());
            let copy = Button::new(i.t("act-copy-content"))
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copied.clone()));
            let insert = Button::new(i.t("map-insert"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let with = Words {
                        text: format!("[Symbol Map]\n{put}"),
                        images: vec![],
                        files: vec![],
                    };
                    s.model.fill(&session, with);
                    s.surface = None;
                    focus_box(s, tx);
                });
            let buttons = [button(k, "map-copy", copy), button(k, "map-insert", insert)];
            let words = code(k, &said::fence(map, ""));
            d.child(scroll_box(k, "map-words".into(), WHOLE_H, words))
                .footer(row().gap(SP_2).children(buttons))
        },
    );
}

fn placeholder(s: &State, id: &str, wide: bool) -> String {
    let title = s.model.session(id).filter(|_| wide);
    title.map_or_else(
        || {
            let example = s.i18n.t("suggest-example");
            let said = s.model.suggested(&example).map(str::to_string);
            said.unwrap_or_else(|| s.i18n.t("composer-placeholder"))
        },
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
        let asks = s.model.draft().map(|d| moe_command(d.text.text.trim()));
        if asks.flatten() == Some(MoeCmd::Map) {
            s.surface = Some(Surface::Map);
        }
        s.send(tx.clock(), Event::Submit(later));
        if let Some(id) = &s.model.open {
            tx.scroll_to_bottom(talk_key(id));
        }
    }
}

/// Puts in the empty box what it suggests, without sending it.
fn takes_suggestion(s: &mut State) -> bool {
    let example = s.i18n.t("suggest-example");
    let wide = s.model.open.as_deref().and_then(|id| s.model.session(id));
    let said = s.model.suggested(&example).map(str::to_string);
    let said = said.filter(|_| !wide.is_some_and(is_group));
    let empty = |d: &&mut Draft| d.text.text.is_empty();
    let (Some(said), Some(draft)) = (said, s.model.draft_mut().filter(empty)) else {
        return false;
    };
    draft.text.insert(&said);
    true
}

/// The keys the box has before the words do.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods == Mods::default()
        && let Some(of) = s.model.offered()
    {
        let some = !of.rows.is_empty();
        match ev.key {
            Key::Up | Key::Down if some => {
                s.model.point_by(if ev.key == Key::Up { -1 } else { 1 });
                return true;
            }
            Key::Enter | Key::Tab if some => {
                s.model.pick(of.at);
                return true;
            }
            Key::Escape => {
                s.model.point(None);
                return true;
            }
            _ => {}
        }
    }
    match ev.key {
        Key::Tab | Key::Right if ev.mods == Mods::default() => takes_suggestion(s),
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
