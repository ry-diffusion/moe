//! Where the app starts: what waits for the person and what goes on in every project, and the ways into each. It takes the place of an empty
//! conversation.

use moe_kit::board::{chip, notice, part};
use moe_kit::button::{button, quiet};
use moe_kit::controls::Tone;
use moe_kit::hub as look;
use moe_kit::{SP_2, SP_5};
use moe_proto::{Lane, SessionInfo};
use rune::{El, ScrollSpec, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Kit};

use super::conversation::bar_of;
use super::inbox::{Waits, waits};
use super::sidebar::logo_of;
use crate::actions;
use crate::app::{State, Surface};
use crate::model::Event;
use crate::project;
use crate::tree::{Tab, archived, folder, hidden, in_chats, project_of, unix_now};

/// The last conversations about no project that are listed.
const CHATS: usize = 5;
/// The lines of one part, before the list of the project says the rest.
const LINES: usize = 6;

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let i = &s.i18n;
    let bar = bar_of(s, k, layer, Vec::new(), Vec::new());
    let all = waits(s, None);
    let person = s.model.grouped().and_then(|p| p.person.clone());
    let hello = match person {
        Some(name) => i.ta(hour(), &[("name", name.into())]),
        None => i.t("hub-hello"),
    };
    let calls = all.asks.len() + all.cards.len();
    let said = i.ta(
        "hub-now",
        &[("waits", calls.into()), ("works", all.works.len().into())],
    );
    let ways = [
        ("session-new", true),
        ("board-orchestrator", false),
        ("search", false),
    ];
    let ways = ways
        .into_iter()
        .filter_map(|(id, main)| way(s, k, id, main));
    let body = col()
        .key("hub-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_5)
        .pb(SP_5)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            look::column()
                .child(look::hello(k, hello, said, calls > 0))
                .child(row().w_full().flex_wrap().gap(SP_2).children(ways))
                .children(calling(s, k, &all))
                .children(projects(s, k))
                .children(works(s, k, &all))
                .children(ended(s, k, &all))
                .children(chats(s, k)),
        );
    col()
        .key("hub")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(bar)
        .children(
            super::alone(s, k)
                .then(|| crate::connection::bar(s, k))
                .flatten(),
        )
        .child(body)
}

/// The greeting of this time of the day.
fn hour() -> &'static str {
    let clock = moe_core::sleep::clock(unix_now(), None);
    let hour = clock.split(':').next().and_then(|h| h.parse::<u8>().ok());
    match hour {
        Some(5..12) => "hub-morning",
        Some(12..18) => "hub-afternoon",
        _ => "hub-evening",
    }
}

fn way(s: &State, k: &Kit, id: &'static str, main: bool) -> Option<El> {
    let a = actions::find(id)?;
    if a.blocked(s).is_some() {
        return None;
    }
    let look = Button::new(a.name(&s.i18n)).on_press(|s: &mut State, tx: &mut Tx| {
        s.from_keys = false;
        a.press(s, tx);
    });
    let key = format!("hub-{id}");
    Some(if main {
        button(k, &key, look.variant(ButtonVariant::Submit))
    } else {
        quiet(k, &key, look)
    })
}

fn talk(s: &State, k: &Kit, info: &SessionInfo, tone: Tone, why: &str) -> El {
    let id = info.session_id.clone();
    let last = info.last_message.as_deref().unwrap_or_default();
    let last = moe_core::text::clean_status_line(last).0;
    let of = if in_chats(info) {
        s.i18n.t("tab-chat")
    } else {
        project::name(s, &project_of(info, s.model.grouped()))
    };
    let title = format!("{of} · {}", info.title);
    let why = chip(k, None, s.i18n.t(why), tone);
    notice(k, &format!("hub-talk-{id}"), title, last, why).on_press(
        move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Open(id.clone()));
        },
    )
}

/// A part of the page with its first lines, or nothing.
fn lines(s: &State, k: &Kit, id: &str, all: Vec<El>) -> Option<El> {
    (!all.is_empty()).then(|| part(k, id, s.i18n.t(id), all))
}

fn calling(s: &State, k: &Kit, all: &Waits) -> Option<El> {
    let talks = all
        .asks
        .iter()
        .map(|t| talk(s, k, t, Tone::Warning, "inbox-answer"));
    let cards = all.cards.iter().map(|c| {
        let id = c.id;
        let title = format!("{} · {}", c.code, c.title);
        let why = chip(k, None, s.i18n.t("inbox-answer"), Tone::Warning);
        notice(k, &format!("hub-card-{id}"), title, c.note.clone(), why)
            .on_press(move |s: &mut State| s.surface = Some(Surface::Card(id)))
    });
    lines(s, k, "hub-waits", talks.chain(cards).take(LINES).collect())
}

fn works(s: &State, k: &Kit, all: &Waits) -> Option<El> {
    let talks = all.works.iter().take(LINES);
    let talks = talks.map(|t| talk(s, k, t, Tone::Accent, "worker-working"));
    lines(s, k, "hub-works", talks.collect())
}

fn ended(s: &State, k: &Kit, all: &Waits) -> Option<El> {
    let failed = all
        .failed
        .iter()
        .map(|t| talk(s, k, t, Tone::Danger, "rune-failed-mark"));
    let ended = all
        .ended
        .iter()
        .map(|t| talk(s, k, t, Tone::Success, "inbox-read"));
    lines(s, k, "hub-ended", failed.chain(ended).take(LINES).collect())
}

fn chats(s: &State, k: &Kit) -> Option<El> {
    let there = |i: &&SessionInfo| in_chats(i) && !hidden(i) && !archived(i);
    let mut all: Vec<&SessionInfo> = s.model.listed().iter().filter(there).collect();
    all.sort_by_key(|i| std::cmp::Reverse(i.place.as_ref().and_then(|p| p.last_activity)));
    let one = |i: &&SessionInfo| {
        let id = i.session_id.clone();
        let last = i.last_message.as_deref().unwrap_or_default();
        let last = moe_core::text::clean_status_line(last).0;
        notice(
            k,
            &format!("hub-chat-{id}"),
            i.title.clone(),
            last,
            rune::el(),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Tab(Tab::Chats));
            s.send(tx.clock(), Event::Open(id.clone()));
        })
    };
    lines(s, k, "hub-chats", all.iter().take(CHATS).map(one).collect())
}

/// Each project as a card that goes to its issues.
fn projects(s: &State, k: &Kit) -> Option<El> {
    let of = s.model.grouped()?;
    let layout = of.layout.clone().unwrap_or_default();
    let sections = layout.sections(&of.projects);
    let paths: Vec<String> = sections.into_iter().flat_map(|s| s.projects).collect();
    let count = |path: &str, is: &dyn Fn(Lane) -> bool| {
        let all = s.model.cards.shown().into_iter().flat_map(|c| c.values());
        all.filter(|c| c.project == path && is(c.lane)).count()
    };
    let one = |path: &String| {
        let (waits, works) = s.model.activity.get(path).copied().unwrap_or_default();
        let open = count(path, &|l| l != Lane::Done);
        let calls = waits + count(path, &|l| l == Lane::NeedsYou);
        let look = look::Project {
            name: project::name(s, path),
            folder: folder(path),
            logo: logo_of(s, path),
            said: s.i18n.ta("hub-open", &[("n", open.into())]),
            calls: (calls > 0).then(|| s.i18n.ta("hub-calls", &[("n", calls.into())])),
            works,
        };
        let to = path.clone();
        look::project(k, &format!("hub-project-{path}"), look).on_press(
            move |s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::Focus(Some(to.clone())));
                crate::board::open(s, tx.clock(), to.clone());
            },
        )
    };
    let all: Vec<El> = paths.iter().map(one).collect();
    (!all.is_empty()).then(|| {
        part(
            k,
            "hub-projects",
            s.i18n.t("hub-projects"),
            [look::grid(all)],
        )
    })
}
