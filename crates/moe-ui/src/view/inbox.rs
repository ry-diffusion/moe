//! What waits for the person in one project, in one place: the agents that asked something, the cards that need an answer, what went wrong and
//! what ended since it was last read. Each line goes to where its answer is given, with what it is about around it.

use moe_kit::board::{chip, part};
use moe_kit::containers::empty;
use moe_kit::controls::Tone;
use moe_kit::{SP_2, SP_4, SP_5, TALK_W, bar_h, icons};
use moe_proto::SessionInfo;
use rune::{El, ScrollSpec, Tx, col, text};
use rune_kit::Kit;

use super::conversation::{bar_of, framed};
use crate::app::{State, Surface};
use crate::cards::Card;
use crate::glance::{Glance, Wait};
use crate::model::{Event, Model};
use crate::project;
use crate::tree::{Mark, archived, hidden, in_chats, project_of};

/// What waits, by why it does.
#[derive(Default)]
pub(super) struct Waits<'a> {
    pub asks: Vec<&'a SessionInfo>,
    pub cards: Vec<&'a Card>,
    pub failed: Vec<&'a SessionInfo>,
    pub ended: Vec<&'a SessionInfo>,
    pub works: Vec<&'a SessionInfo>,
}

/// `None` is every project, with the conversations that are of none.
pub(super) fn waits<'a>(m: &'a Model, of: Option<&str>) -> Waits<'a> {
    let mut all = Waits::default();
    let here = |i: &&SessionInfo| {
        let there = |of| !in_chats(i) && project_of(i, m.grouped()) == of;
        !hidden(i) && !archived(i) && of.is_none_or(there)
    };
    let now: Vec<&Glance> = match of {
        Some(of) => vec![m.glance(of)],
        None => m.glances.values().collect(),
    };
    let waits = || now.iter().flat_map(|g| &g.waits);
    let asks =
        |i: &SessionInfo| waits().any(|w| matches!(w, Wait::Talk(id) if *id == i.session_id));
    let works = |i: &SessionInfo| now.iter().any(|g| g.works.contains(&i.session_id));
    for i in m.listed().iter().filter(here) {
        if asks(i) {
            all.asks.push(i);
        } else if works(i) {
            all.works.push(i);
        } else {
            match m.mark_of(i) {
                Mark::Finished => all.ended.push(i),
                Mark::Quiet if i.place.as_ref().is_some_and(|p| p.failed) => all.failed.push(i),
                _ => {}
            }
        }
    }
    let cards = waits().filter_map(|w| match w {
        Wait::Issue(id, _) => m.card_of(*id),
        Wait::Talk(_) => None,
    });
    all.cards = cards.collect();
    all.cards
        .sort_unstable_by_key(|c| (!c.urgent, std::cmp::Reverse(c.id)));
    all
}

/// What the person does about one that waits: an answer, or the end of its way to another computer.
pub(super) fn asks_for(m: &Model, info: &SessionInfo) -> &'static str {
    match m.going(&info.session_id) {
        Some(_) => "inbox-move",
        None => "inbox-answer",
    }
}

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>, of: &str) -> El {
    let i = &s.i18n;
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let said = vec![
        words(project::name(s, of), k.c.text_muted).shrink(),
        words("/".into(), k.c.text_faint),
        words(i.t("inbox"), k.c.text_base),
    ];
    let bar = bar_of(s, k, layer, said, Vec::new());
    let all = waits(&s.model, Some(of));
    let talk = |info: &SessionInfo, tone, why: String| {
        let id = info.session_id.clone();
        let last = info.last_message.as_deref().unwrap_or_default();
        let last = moe_core::text::clean_status_line(last).0;
        let key = format!("inbox-talk-{id}");
        let why = chip(k, None, why, tone);
        moe_kit::board::notice(k, &key, info.title.clone(), last, why).on_press(
            move |s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::Open(id.clone()));
            },
        )
    };
    let card = |c: &&Card| {
        let id = c.id;
        let title = format!("{} · {}", c.code, c.title);
        let why = if c.urgent {
            "card-urgent"
        } else {
            "inbox-answer"
        };
        let tone = if c.urgent {
            Tone::Danger
        } else {
            Tone::Warning
        };
        let why = chip(k, None, i.t(why), tone);
        moe_kit::board::notice(k, &format!("inbox-card-{id}"), title, c.note.clone(), why)
            .on_press(move |s: &mut State| s.surface = Some(Surface::Card(id)))
    };
    let asks = all
        .asks
        .iter()
        .map(|t| talk(t, Tone::Warning, i.t(asks_for(&s.model, t))));
    let failed = all
        .failed
        .iter()
        .map(|t| talk(t, Tone::Danger, i.t("ui-failed-mark")));
    let ended = all
        .ended
        .iter()
        .map(|t| talk(t, Tone::Success, i.t("inbox-read")));
    let parts: [(&str, Vec<El>); 4] = [
        ("inbox-asks", asks.collect()),
        ("inbox-cards", all.cards.iter().map(card).collect()),
        ("inbox-failed", failed.collect()),
        ("inbox-ended", ended.collect()),
    ];
    let parts = parts.into_iter().filter(|p| !p.1.is_empty());
    let parts: Vec<El> = parts.map(|(id, all)| part(k, id, i.t(id), all)).collect();
    let none = parts.is_empty().then(|| {
        let hint = text(i.t("inbox-none-hint")).font(k.ty.small);
        let hint = hint.color(k.c.text_faint).wrap().align(rune::Align::Center);
        empty(
            k,
            "inbox-none",
            &icons::CHECK_CIRCLE,
            i.t("inbox-none"),
            Some(hint),
        )
    });
    let body = col()
        .w_full()
        .max_w(TALK_W)
        .gap(SP_5)
        .children(parts)
        .children(none);
    let inside = col()
        .key("inbox-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_5)
        .pt(bar_h(k) + SP_2)
        .scroll_margin(bar_h(k))
        .pb(SP_4)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(body);
    framed(s, k, "inbox", bar, inside)
}
