//! The messages of a chat with several participants (`moe-ui`: `group_view.rs`). Who wrote each, and which ones run together, is decided in
//! `moe_core::group_chat`, for both interfaces.

use moe_core::group_chat::{
    Kind, Quote, Who, continues, hue_of, named, project_of, snippet, split_quote, who_of,
};
use moe_core::{Post, Wait, code, say};
use moe_kit::button::{quiet_icon, small};
use moe_kit::composer::round;
use moe_kit::talk::group::{self as look, Author, Voice};
use moe_kit::{SP_4, SP_5, icons};
use moe_proto::{Command, Item};
use rune::{El, Tx, col, el};
use rune_kit::{ButtonVariant, IconButton, Kit};

use super::words::{Sent, copy, markdown, with_sent};
use super::{Goes, Talk};
use crate::app::{State, Surface};
use crate::model::Event;
use crate::talk::Mark;
use crate::view::composer::focus_box;

fn you(t: Talk<'_>) -> String {
    t.i().t("sb-account-fallback")
}

fn author(s: &State, who: &Who) -> Author {
    let logo = match &who.kind {
        Kind::Project(path) => crate::view::sidebar::logo_of(s, &path.to_string_lossy()).cloned(),
        _ => None,
    };
    Author {
        logo,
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
    look::replying(k, label, &author(s, &who), quote.snippet.clone(), out)
}

/// Whether the message at `at` goes on with what the one before it was saying.
pub(super) fn goes_on(t: Talk<'_>, at: usize) -> bool {
    let (all, you) = (t.c.window(), you(t));
    let of = |at: usize| all.get(at).and_then(|item| who_of(item, &you));
    let before = at.checked_sub(1).and_then(of);
    let before = before.as_ref().map(|(who, at)| (who.id.as_str(), *at));
    of(at).is_some_and(|(who, when)| continues(before, &who.id, when))
}

/// The two projects of a message between agents, in no order.
fn between(item: &Item) -> Option<[&str; 2]> {
    let Item::BotReply {
        name,
        post: Some(post),
        ..
    } = item
    else {
        return None;
    };
    let mut two = [name.as_str(), post.to.as_deref()?];
    two.sort_unstable();
    Some(two)
}

/// How many messages in a row between the same two projects show all of them.
const SHOWN: usize = 3;

/// Of a longer run, only the first and the last show, and a line between them: what the row at `at` is, when it is one of the middle. `None`:
/// it is drawn as any other.
pub(super) fn folded(t: Talk<'_>, at: usize) -> Option<El> {
    let all = t.c.window();
    let two = between(all.get(at)?)?;
    let same = |i: &usize| all.get(*i).and_then(between) == Some(two);
    let from = (0..at).rev().take_while(same).last().unwrap_or(at);
    let to = (at + 1..t.c.end()).take_while(same).last().unwrap_or(at) + 1;
    let mark = Mark::Item(from + 1);
    let middle = at > from && at + 1 < to;
    if to - from <= SHOWN || !middle || t.s.model.is_open(mark, None) {
        return None;
    }
    if at > from + 1 {
        return Some(el());
    }
    let n = (to - from - 2) as u64;
    let said = t.i().ta("hub-more", &[("n", n.into())]);
    let line = small(t.k, &format!("hub-more-{from}"), said, |b| {
        b.variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::Mark(mark));
            })
    });
    Some(col().w_full().px(SP_4).items_start().child(line))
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
                look::quote(k, &author(t.s, &of), q.snippet)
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
        // What one agent told another: to whom, and what it answers.
        Item::BotReply {
            text,
            post: Some(post),
            ..
        } if post.to.is_some() => {
            parts.extend(
                post.to
                    .as_ref()
                    .map(|to| look::addressed(k, format!("@{to}"))),
            );
            let (quote, said) = split_quote(text);
            parts.extend(quote.map(|q| {
                let of = named(&q.name, &you, t.c.items.iter());
                look::quote(k, &author(t.s, &of), q.snippet)
            }));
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
    if let Item::BotReply {
        post: Some(post), ..
    } = item
    {
        parts.push(posted(t, at, post));
    }
    let key = format!("group-{at}");
    let hour = say::hour_now(when);
    let new = t.s.model.hub_line == Some(at) && crate::hub::is_open(t.s);
    let about = match item {
        Item::BotReply {
            bot,
            post: Some(post),
            ..
        } => post.card.as_ref().map(|card| {
            let (id, key) = (card.id, format!("post-card-{at}"));
            let of = project_of(bot).map(|p| p.to_string_lossy().into_owned());
            let ink = code::colour_of(&of.unwrap_or_default(), moe_kit::PROJECT_INKS);
            look::card_chip(k, &key, card.code.clone(), ink)
                .on_press(move |s: &mut State| s.surface = Some(Surface::Card(id)))
        }),
        _ => None,
    };
    // A card is said on the line of the name, so its message has one.
    let goes_on = !new && about.is_none() && goes_on(t, at);
    let message = look::message(k, key, &author(t.s, &who), hour, about, goes_on, parts, bar);
    if new {
        let line = look::unread(k, i.t("hub-new"));
        col().w_full().child(line).child(message)
    } else {
        message
    }
}

/// How the post stands and its buttons.
fn posted(t: Talk<'_>, at: usize, post: &Post) -> El {
    let (k, i) = (t.k, t.i());
    let mut ways = Vec::new();
    let open = post.done.is_none();
    if open {
        let answering =
            t.s.model
                .pending
                .iter()
                .any(|p| matches!(&p.command, Command::ReplyInGroup { index, .. } if *index == at));
        ways.extend(post.options.iter().enumerate().map(|(n, option)| {
            let (session, said) = (t.key.to_string(), option.clone());
            let key = format!("post-option-{at}-{n}");
            small(k, &key, option.clone(), |b| {
                b.disabled(answering)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::hub::answer(s, tx, &session, at, &said);
                    })
            })
        }));
    }
    // Where the request waits, or where the whole of a cut message is.
    let talk = match &post.wait {
        Some(Wait::Ask { session, .. }) => Some(session).filter(|_| open),
        _ => post.open.as_ref(),
    };
    if let Some(session) = talk {
        let (to, key) = (session.clone(), format!("post-open-{at}"));
        ways.push(small(k, &key, i.t("hub-open-talk"), |b| {
            b.on_press(move |s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::Open(to.clone()));
            })
        }));
    }
    let state = match &post.done {
        Some(answer) if answer.is_empty() => Some((i.t("hub-settled"), false)),
        Some(answer) => {
            let said = i.ta("hub-answered", &[("answer", answer.as_str().into())]);
            Some((said, false))
        }
        None => post.wait.is_some().then(|| (i.t("hub-waits"), true)),
    };
    look::post(k, state, ways)
}
