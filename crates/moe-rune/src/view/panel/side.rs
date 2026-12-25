//! The chat beside the open conversation, with a box of its own.

use moe_kit::beside::{self as look, box_of};
use moe_kit::composer::{Dress, tool, words};
use moe_kit::feedback::skeleton;
use moe_kit::icons;
use rune::{El, Tx, col};
use rune_kit::{Kit, TextArea};

use crate::app::State;
use crate::beside::Ask;
use crate::inside::Words;
use crate::load::Load;
use crate::model::{Patience, Read};
use crate::side;
use crate::view::talk::{Known, brief::brief};
use crate::view::{failure, waiting};

/// What was said, or what there is in its place.
fn said(s: &State, k: &Kit, key: &str) -> El {
    let i = &s.i18n;
    let ask = Ask::Side(key.into());
    let beside = s.model.beside.side(key);
    let read = beside.map_or_else(
        || Read::Beside(ask.clone()),
        |id| Read::Conversation(id.into()),
    );
    let link = s.model.beside.get(&ask);
    let link = link.map(|f| (f.load.error(), f.patience, f.shown().is_some()));
    let talk = beside.and_then(|id| s.model.conversations.get(id));
    let talk = talk.map(|f| (f.load.error(), f.patience, f.load.shown().is_some()));
    let state = if beside.is_some() { talk } else { link };
    let (error, patience, here) = state.unwrap_or((None, Patience::Quiet, false));
    let trouble = error.map(|e| failure(s, k, "side-failed", "side-failed", e, read.clone()));
    let words = match beside {
        Some(id) if here => brief(s, k, &Known::new(s, id), id, side::works(s, key)),
        None if here => Some(look::hint(k, i.t("side-empty"))),
        _ if trouble.is_some() => None,
        _ => Some(match patience {
            Patience::Quiet => col(),
            Patience::Waiting => skeleton(k, 3),
            Patience::Slow => waiting(s, k, "side-slow", "side-slow", read),
        }),
    };
    look::parts(trouble.into_iter().chain(words).collect())
}

pub(super) fn body(s: &State, k: &Kit, _: &mut Vec<El>, key: &str) -> El {
    let i = &s.i18n;
    let empty = rune::TextEdit::default();
    let edit = s.inside.side.words(key).map_or(&empty, |w: &Words| &w.edit);
    let many = edit.text.contains('\n');
    let field = TextArea::new(edit)
        .label(i.t("act-panel-side"))
        .placeholder(i.t("side-placeholder"))
        .on_edit_opt(side::edit)
        .on_submit(|s: &mut State, tx: &mut Tx| side::send(s, tx.clock()));
    let field = words(k, field).key(format!("side-text-{key}"));
    let why = side::blocked(s, key);
    let name = i.t("u-send");
    let send = tool(
        k,
        "side-send",
        &icons::ARROW_UP,
        name.clone(),
        Dress::Solid,
        why.is_some(),
        |b| b.on_press(|s: &mut State, tx: &mut Tx| side::send(s, tx.clock())),
    );
    let send = send.help(why.filter(|w| !w.is_empty()).map_or(name, |w| i.t(w)));
    let place = format!("side-talk-{key}");
    look::talk(
        place,
        said(s, k, key),
        box_of(k, "side-box", many, field, send),
    )
}
