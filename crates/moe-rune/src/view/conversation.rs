//! One conversation: its head, its words and the way back to its end.

use std::borrow::Cow;

use moe_core::code;
use moe_kit::button::button;
use moe_kit::containers::empty;
use moe_kit::feedback::skeleton;
use moe_kit::floating::{Glass, floating};
use moe_kit::motion::still;
use moe_kit::{
    BAR_H, BAR_PROJECT_W, BUBBLE_W, FLOAT_STRIP, LINE, MESSAGE_H, RAD_LG, SP_2, SP_3, SP_4, TALK_W,
    code_pill, icons,
};
use moe_proto::Item;
use rune::{El, GrowthSpec, Link, PillStyle, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, Kit, Markdown};

use super::{failure, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::cards::{self, Card, Cards};
use crate::commands::menu_button;
use crate::load::{Load, LoadError};
use crate::model::{Patience, Read};
use crate::tree::{in_chats, project_name, project_of};

const LATEST: &str = "latest";

/// The window's bar over the conversation, as in `moe-ui` (`chrome.rs`): the project, the title and the menu beside it. It starts with what the
/// sidebar's part of the bar has when that is hidden.
fn bar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let info = s.model.open.as_deref().and_then(|id| s.model.session(id));
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let of = s.model.grouped();
    let project = info.filter(|i| !in_chats(i)).map(|i| {
        let name = project_name(&project_of(i, of), of);
        [
            words(name, k.c.text_muted).max_w(BAR_PROJECT_W),
            words("/".into(), k.c.text_faint),
        ]
    });
    let title = info.map(|i| {
        super::session::title_field(s, k).unwrap_or_else(|| {
            words(i.title.clone(), k.c.text_base)
                .key("title")
                .shrink()
                .on_double_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(a) = actions::find("session-rename") {
                        a.press(s, tx);
                    }
                })
        })
    });
    let said = row()
        .grow(1.0)
        .min_w(0.0)
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .children(project.into_iter().flatten())
        .children(title)
        .children(talk_menu(s, k, layer));
    row()
        .key("bar")
        .w_full()
        .h(BAR_H)
        .items_center()
        .window_drag()
        .border_sides([0.0, 0.0, LINE, 0.0], k.c.border_muted)
        .children(
            s.sidebar_hidden
                .then(|| super::sidebar::controls(s, k, layer)),
        )
        .child(said)
        .children(super::session::folder(s, k, layer))
}

pub(super) fn conversation(s: &State, k: &Kit, layer: &mut Vec<El>, glass: Glass) -> El {
    // With no sidebar to say it, the trouble with the connection is said here.
    let trouble = s.sidebar_hidden.then(|| crate::connection::bar(s, k));
    let trouble = trouble.flatten().map(|t| t.pt(SP_2));
    let area = col()
        .key("conversation")
        .grow(1.0)
        .shrink()
        .h_full()
        .min_h(0.0)
        .child(bar(s, k, layer))
        .children(trouble);
    let Some((key, fetch)) = s.model.conversation() else {
        return area.child(nothing(k, "conversation-none", s.i18n.t("rune-pick")));
    };
    let read = Read::Conversation(key.to_string());
    // Over the words, or where they will be.
    let column = |said: El| row().w_full().justify_center().child(said.max_w(TALK_W));
    let wait = |area: El| {
        area.child(column(waiting(
            s,
            k,
            "conversation-waiting",
            "rune-wait-conversation",
            read.clone(),
        )))
    };
    let talk = |area: El| {
        area.child(transcript(s, k, key))
            .child(to_latest(s, k, glass))
    };
    match (&fetch.load, fetch.patience) {
        // Under 120 ms the area stays empty: a skeleton that flashes is worse than none.
        (Load::Idle, _) | (Load::Loading { .. }, Patience::Quiet) => area,
        (Load::Loading { .. }, Patience::Waiting) => area.child(skeleton_talk(k)),
        (Load::Loading { .. }, Patience::Slow) => wait(area),
        (Load::Ready(_), _) | (Load::Refreshing { .. }, Patience::Quiet | Patience::Waiting) => {
            talk(area)
        }
        (Load::Refreshing { .. }, Patience::Slow) => talk(wait(area)),
        // The connection says so itself, once; this waits for it without a word.
        (
            Load::Failed {
                error: LoadError::Offline,
                shown,
            },
            _,
        ) => {
            if shown.is_some() {
                talk(area)
            } else {
                area.child(skeleton_talk(&still(k)))
            }
        }
        (Load::Failed { error, shown }, _) => {
            let area = area.child(column(failure(
                s,
                k,
                "conversation-failed",
                "rune-failed-conversation",
                error,
                read.clone(),
            )));
            if shown.is_some() { talk(area) } else { area }
        }
    }
}

pub(crate) fn talk_key(key: &str) -> String {
    format!("talk-{key}")
}

fn transcript(s: &State, k: &Kit, key: &str) -> El {
    let Some(c) = s.model.conversation().and_then(|(_, f)| f.load.shown()) else {
        return el();
    };
    if c.items.is_empty() {
        return nothing(k, "conversation-empty", s.i18n.t("rune-empty"));
    }
    let (base, kit) = (c.base, k.clone());
    let known = Known::new(s, key);
    let rows = col()
        .w_full()
        .max_w(TALK_W)
        .growth(GrowthSpec::default())
        .virtual_rows(
            c.items.len(),
            MESSAGE_H,
            move |_: &State, i| Cow::Owned(format!("item-{}", base + i)),
            move |s: &State, i| {
                s.model
                    .conversation()
                    .and_then(|(_, f)| f.load.shown()?.items.get(i))
                    .map_or_else(el, |item| message(&kit, &known, item))
            },
        )
        // The keys are the Host's indices, so new items only ever go at the end; without this every commit asks for all the keys again.
        .virtual_rows_version((key, base))
        .virtual_rows_append_only();
    let older = (base > 0).then(|| {
        note(
            k,
            "conversation-older",
            s.i18n.ta("rune-older", &[("n", base.into())]),
        )
    });
    // Keyed by session: another conversation is another viewport, and opens at its end.
    col()
        .key(talk_key(key))
        .role("log")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .on_at_bottom(|s: &mut State, at| s.at_end = at)
        .children(older)
        .child(rows)
}

/// The cards the words of a conversation may name.
struct Known {
    cards: Cards,
    project: Option<String>,
    rev: u64,
}

impl Known {
    fn new(s: &State, key: &str) -> Self {
        let cards = s.model.cards.shown().cloned().unwrap_or_default();
        let info = s.model.session(key);
        Self {
            project: info.and_then(|i| {
                let own = i.place.as_ref().and_then(|p| p.project.clone());
                own.or_else(|| cards::project_of(&cards, i))
            }),
            cards,
            rev: s.model.cards_rev,
        }
    }
}

pub(super) fn card_pill(k: &Kit, card: &Card) -> PillStyle {
    code_pill(
        k.dark,
        code::colour_of(&card.project, moe_kit::PROJECT_INKS),
    )
}

fn follow(s: &mut State, target: &str, tx: &mut Tx) {
    if let Some(id) = cards::id_of(target) {
        s.surface = Some(Surface::Card(id));
    } else if let Err(error) = tx.open_url(target) {
        tracing::warn!(%error, "a link did not open");
    }
}

/// An agent's words. A card's code is a link drawn as a chip; Rune leaves code and written links alone.
fn markdown(k: &Kit, known: &Known, said: &str) -> El {
    let (cards, project) = (known.cards.clone(), known.project.clone());
    let (named, painted, kit) = (known.cards.clone(), known.cards.clone(), k.clone());
    Markdown::new(said)
        .text_links((known.rev, project.clone()), move |run: &str| {
            cards::text_links(&cards, project.as_deref(), run)
        })
        .link_pill(move |url| {
            let card = painted.get(&cards::id_of(url)?)?;
            Some((card_pill(&kit, card), None))
        })
        .link_pill_key((known.rev, k.dark))
        .link_help(move |url| Some(named.get(&cards::id_of(url)?)?.title.clone()))
        .link_help_key(known.rev)
        .on_link_tx(follow)
        .build(k)
        .w_full()
}

/// A person's words, as they were typed, with the same chips.
fn typed(k: &Kit, known: &Known, said: &str) -> El {
    let named = cards::links(&known.cards, known.project.as_deref(), said);
    let words = text(said.to_string());
    let words = named.into_iter().fold(words, |words, (at, id)| {
        let card = &known.cards[&id];
        let link = Link::new(at.clone(), cards::target(id)).help(card.title.clone());
        words.pill(at, card_pill(k, card)).link(link)
    });
    words.on_link(follow)
}

/// One item of the transcript. Stage 3 draws tools, diffs, images and forms; here they are one line each.
fn message(k: &Kit, known: &Known, item: &Item) -> El {
    let line = |s: &str, color| {
        text(s.to_string())
            .font(k.ty.small)
            .color(color)
            .w_full()
            .truncate()
    };
    let quiet = |s: &str| line(s, k.c.text_muted);
    let markdown = |s: &str| markdown(k, known, s);
    let body = match item {
        Item::User {
            text: said,
            system: None,
            ..
        } => {
            let bubble = typed(k, known, said)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .max_w(BUBBLE_W)
                .px(SP_4)
                .py(SP_2)
                .radius(RAD_LG)
                .fill(k.c.layer_02);
            row().w_full().justify_end().child(bubble)
        }
        Item::User {
            text,
            system: Some(_),
            ..
        }
        | Item::Thought { text, .. } => quiet(text),
        Item::Agent { text, .. } => markdown(text),
        Item::BotReply { name, text, .. } => {
            col().w_full().child(quiet(name)).child(markdown(text))
        }
        Item::Tool(tool) => quiet(&tool.title),
        Item::Chapter { title } => text(title.clone())
            .font(k.ty.ui_medium)
            .color(k.c.text_base),
        Item::Error { text } => line(text, k.c.danger.fg),
        Item::Files { caption, .. } => quiet(caption),
        Item::Migrated { from, to } => quiet(&format!("{from} → {to}")),
        Item::Plan(_)
        | Item::Permission(_)
        | Item::Orchestrator { .. }
        | Item::Artifact { .. }
        | Item::Compact { .. }
        | Item::TurnEnd { .. }
        | Item::Unknown => return el(),
    };
    col().w_full().px(SP_4).py(SP_2).child(body)
}

/// The way back to the end, only while the end is out of sight. Its strip is always there, so it neither covers a word nor moves one.
fn to_latest(s: &State, k: &Kit, glass: Glass) -> El {
    let latest = actions::find("conversation-latest").filter(|a| a.blocked(s).is_none());
    let go = latest.map(|a| {
        let b = Button::new(a.name(&s.i18n))
            .icon(&icons::ARROW_DOWN)
            .on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx));
        floating(k, glass, button(k, LATEST, b)).key("floating")
    });
    row()
        .w_full()
        .h(FLOAT_STRIP)
        .justify_center()
        .items_center()
        .children(go)
}

/// What is done to the conversation is asked for in its own head.
fn talk_menu(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    menu_button(
        s,
        k,
        layer,
        Surface::Talk,
        "talk-more",
        "session-menu",
        &icons::DOTS_THREE,
    )
}

/// The conversation's area with nothing in it: why, in the middle.
fn nothing(k: &Kit, key: &str, words: String) -> El {
    col()
        .w_full()
        .grow(1.0)
        .justify_center()
        .child(empty(k, key, &icons::CHAT_CIRCLE, words, None))
}

fn note(k: &Kit, key: &'static str, words: String) -> El {
    row().key(key).w_full().padding(SP_4).child(
        text(words)
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    )
}

fn skeleton_talk(k: &Kit) -> El {
    col()
        .key("conversation-skeleton")
        .busy(true)
        .w_full()
        .max_w(TALK_W)
        .self_center()
        .padding(SP_4)
        .gap(SP_4)
        .children((0..5).map(|_| skeleton(k, 3)))
}
