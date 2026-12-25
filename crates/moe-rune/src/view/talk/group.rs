//! The messages of a chat with several participants (`moe-ui`: `group_view.rs`). Who wrote each, and which ones run together, is decided in
//! `moe_core::group_chat`, for both interfaces.

use moe_core::group_chat::{
    Kind, Quote, Who, continues, hue_of, named, snippet, split_quote, who_of,
};
use moe_core::say;
use moe_kit::button::quiet_icon;
use moe_kit::composer::round;
use moe_kit::talk::group::{self as look, Author, Voice};
use moe_kit::{SP_5, icons};
use moe_proto::Item;
use rune::{El, Tx, el};
use rune_kit::{IconButton, Kit};

use super::words::{Sent, copy, markdown, with_sent};
use super::{Goes, Talk};
use crate::app::State;
use crate::view::composer::focus_box;

fn you(t: Talk<'_>) -> String {
    t.i().t("sb-account-fallback")
}

fn author(who: &Who) -> Author {
    Author {
        name: who.name.clone(),
        voice: match &who.kind {
            Kind::You => Voice::You,
            Kind::Fujoshi => Voice::Fujoshi,
            Kind::Project(path) => {
                Voice::Project(crate::tree::folder(&path.to_string_lossy()).to_string())
            }
            Kind::Other => Voice::Other,
        },
        hue: hue_of(&who.id),
    }
}

/// What the message being written answers, over the box, with the × that drops it.
pub(in crate::view) fn replying(s: &State, k: &Kit, quote: &Quote) -> El {
    let i = &s.i18n;
    let talk = s.model.conversation().and_then(|(_, f)| f.load.shown());
    let items = talk.into_iter().flat_map(|c| c.items.iter());
    let who = named(&quote.name, &i.t("sb-account-fallback"), items);
    let out = round(
        k,
        "reply-cancel",
        &icons::X,
        i.t("rune-reply-drop"),
        false,
        |b| {
            b.on_press(|s: &mut State, _: &mut Tx| {
                if let Some(draft) = s.model.draft_mut() {
                    draft.quote = None;
                }
            })
        },
    );
    let label = i.t("group-replying");
    look::replying(k, label, &author(&who), quote.snippet.clone(), out)
}

/// Whether the message at `at` goes on with what the one before it was saying.
pub(super) fn goes_on(t: Talk<'_>, at: usize) -> bool {
    let (all, you) = (t.c.window(), you(t));
    let of = |at: usize| all.get(at).and_then(|item| who_of(item, &you));
    let before = at.checked_sub(1).and_then(of);
    let before = before.as_ref().map(|(who, at)| (who.id.as_str(), *at));
    of(at).is_some_and(|(who, when)| continues(before, &who.id, when))
}

pub(super) fn message(t: Talk<'_>, at: usize, item: &Item) -> El {
    let (k, i, you) = (t.k, t.i(), you(t));
    if let Item::Error { text } = item {
        return look::failed(k, text.clone());
    }
    let Some((who, when)) = who_of(item, &you) else {
        debug_assert!(false, "{item:?} is no message of a group");
        return el();
    };
    // The orchestrator of a project that takes part: where its answers come from.
    let goes = match &who.kind {
        Kind::Project(path) => crate::project::orchestrator(t.s, &path.to_string_lossy()),
        _ => None,
    };
    let goes = goes.map(|s| Goes::Session(s.session_id.clone()));
    let mut parts = Vec::new();
    let said = match item {
        Item::User {
            text,
            images,
            files,
            ..
        } => {
            let (quote, said) = split_quote(text);
            parts.extend(quote.map(|q| {
                let of = named(&q.name, &you, t.c.items.iter());
                look::quote(k, &author(&of), q.snippet)
            }));
            let sent = Sent {
                text: said,
                images,
                files,
                at: when,
            };
            parts.extend(with_sent(t, at, &sent));
            said
        }
        Item::BotReply { text, .. } => text,
        _ => "",
    };
    parts.push(markdown(t, k, format!("group-md-{at}"), said, false));
    if let Item::BotReply { tools, .. } = item
        && *tools > 0
    {
        let used = i.ta("group-tools", &[("n", u64::from(*tools).into())]);
        let line = look::used(k, format!("group-tools-{at}"), used, goes.is_some());
        parts.push(match goes.clone() {
            Some(goes) => line.on_press(move |s: &mut State, tx: &mut Tx| goes.go(s, tx)),
            None => line,
        });
    }
    let mut bar = vec![copy(
        t,
        &format!("group-copy-{at}"),
        "group-copy",
        said.into(),
    )];
    let quote = Quote {
        name: who.name.clone(),
        snippet: snippet(said),
    };
    let name = i.t("group-reply");
    let reply = IconButton::new(&icons::CHAT_CIRCLE)
        .label(name.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(draft) = s.model.draft_mut() {
                draft.quote = Some(quote.clone());
            }
            focus_box(s, tx);
        });
    let reply = quiet_icon(k, &format!("group-reply-{at}"), reply);
    bar.push(reply.size(SP_5, SP_5).help(name));
    bar.extend(goes.map(|goes| {
        let name = i.t("group-open-code");
        let open = IconButton::new(&icons::ARROW_SQUARE_OUT)
            .label(name.clone())
            .on_press(move |s: &mut State, tx: &mut Tx| goes.go(s, tx));
        quiet_icon(k, &format!("group-open-{at}"), open)
            .size(SP_5, SP_5)
            .help(name)
    }));
    let key = format!("group-{at}");
    let hour = say::hour_now(when);
    look::message(k, key, &author(&who), hour, goes_on(t, at), parts, bar)
}
