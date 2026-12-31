//! Where the app starts: what waits for the person and what goes on in every project, and the ways into each. It takes the place of an empty
//! conversation.

use moe_kit::board::{chip, notice, part};
use moe_kit::button::{button, quiet, small};
use moe_kit::controls::Tone;
use moe_kit::home as look;
use moe_kit::{BAR_H, SP_1, SP_2, SP_5, Width, above, icons, width};
use moe_proto::{Lane, SessionInfo};
use rune::{El, ScrollSpec, Tx, col, row};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::conversation::{bar_of, framed};
use super::inbox::{Waits, waits};
use super::sidebar::logo_of;
use crate::actions;
use crate::app::{State, Surface};
use crate::commands::action_button;
use crate::model::{Event, Read};
use crate::project;
use crate::tree::{folder, in_chats, project_of, unix_now};

/// The lines of one part, before the list of the project says the rest.
const LINES: usize = 6;

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    if crate::welcome::is_open(s) {
        return super::welcome::page(s, k, layer);
    }
    let i = &s.i18n;
    // It moves the window, and a phone has none to move.
    let bar = width(k) != Width::Compact;
    let bar = bar.then(|| bar_of(s, k, layer, Vec::new(), Vec::new()));
    let all = waits(s, None);
    // As they call themselves in their account, or else at the computer.
    let person = s.model.grouped().and_then(|p| {
        let account = p.account.as_ref();
        let first = account.map(|a| crate::commands::first_of(&a.name).into());
        first.or(p.person.clone())
    });
    let hello = match person {
        Some(name) => i.ta(hour(), &[("name", name.into())]),
        None => i.t("home-hello"),
    };
    let calls = all.asks.len() + all.cards.len();
    // Before the first answer nobody knows whether something waits, and when it does not come nobody will.
    let list = &s.model.sessions;
    let known = s.model.grouped().is_some() && list.load.shown().is_some();
    let lost = list.load.error().filter(|_| !known);
    let said = if known {
        i.ta(
            "home-now",
            &[("waits", calls.into()), ("works", all.works.len().into())],
        )
    } else if lost.is_some() {
        i.t("home-unknown")
    } else {
        i.t("home-looking")
    };
    // With a list beside it, that says it.
    let lost = lost.filter(|_| super::alone(s, k)).map(|why| {
        let words = "ui-failed-sessions";
        super::failure(s, k, "home-failed", words, why, Read::Sessions)
    });
    let hello = look::hello(k, hello, said, calls > 0).grow(1.0).shrink();
    // With no list beside it, the settings are at the top, as in any app of a phone.
    let gear = width(k) == Width::Compact;
    let gear = gear.then(|| action_button(s, k, "settings", &icons::GEAR_SIX));
    let gear = gear.flatten();
    // The list beside it has them behind an icon: at a computer that is not the person's own, which one is open comes first.
    let computers = width(k) == Width::Compact || !s.model.local;
    let computers = computers
        .then(|| crate::connection::computers(s, k))
        .flatten();
    // With no project there is nothing to work on: the ways to the first one are here, and not only in a menu.
    let none = known && s.model.grouped().is_some_and(|p| p.projects.is_empty());
    let ways = [
        ("session-new", !none),
        ("board-orchestrator", false),
        ("search", false),
        ("views", false),
    ];
    let first = [("project-add", true), ("create-app", false)];
    let first = first
        .into_iter()
        .filter_map(|(id, main)| way(s, k, id, main));
    let first: Vec<El> = first.filter(|_| none).collect();
    let first = (!first.is_empty()).then(|| {
        let why = moe_kit::settings::said(k, i.t("home-first-why"), k.c.text_muted);
        let ways = row().w_full().flex_wrap().gap(SP_2).children(first);
        part(k, "home-first", i.t("home-first"), [why, ways])
    });
    let ways = ways
        .into_iter()
        .filter_map(|(id, main)| way(s, k, id, main));
    let body = col()
        .key("home-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_5)
        .pt(if width(k) == Width::Compact {
            above(k)
        } else if super::alone(s, k) {
            BAR_H
        } else {
            // Nothing is at the start of the bar while the list is there.
            SP_2
        })
        .pb(SP_5)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            look::column()
                .child(row().w_full().items_start().child(hello).children(gear))
                .children(computers)
                .children(super::first_wait(s, k))
                .children(lost)
                .children(first)
                .children(asks(s, k))
                .child(row().w_full().flex_wrap().gap(SP_2).children(ways))
                .children(calling(s, k, &all))
                .children(projects(s, k))
                .children(works(s, k, &all))
                .children(ended(s, k, &all)),
        );
    framed(s, k, "home", bar.unwrap_or_else(col), body)
}

/// Where anything is asked for: the words, and the project whose orchestrator makes issues of them.
fn asks(s: &State, k: &Kit) -> Option<El> {
    let to = crate::board::asks_of(s)?;
    let i = &s.i18n;
    let name = i.t("home-ask");
    let field = TextInput::new(&s.board.ask)
        .label(name.clone())
        .placeholder(i.t(crate::board::ask_hint(k)))
        .width(None)
        .plain()
        .on_edit(|s: &mut State| &mut s.board.ask)
        .on_submit(crate::board::ask_from_home);
    let empty = s.board.ask.text.trim().is_empty();
    let send = IconButton::new(&icons::PAPER_PLANE_TILT)
        .label(name.clone())
        .disabled(empty)
        .on_press(crate::board::ask_from_home);
    let send = moe_kit::button::send(k, "home-ask-send", send).help(name);
    let field = field.build(k).key("home-ask");
    let line = moe_kit::board::ask(k, "home-ask-line", field, Some(send));
    // The projects show once there is something to send to one of them.
    let chips = crate::board::asked_projects(s).into_iter().map(|path| {
        let on = path == to;
        let look = if on {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::GhostMuted
        };
        let name = project::name(s, &path);
        let key = format!("home-to-{path}");
        small(k, &key, name, |b| {
            b.variant(look)
                .on_press(move |s: &mut State| s.board.home_to = Some(path.clone()))
        })
    });
    let chips = (!empty).then(|| row().w_full().flex_wrap().gap(SP_1).children(chips));
    Some(col().w_full().gap(SP_2).child(line).children(chips))
}

/// The greeting of this time of the day.
fn hour() -> &'static str {
    let clock = moe_core::sleep::clock(unix_now(), None);
    let hour = clock.split(':').next().and_then(|h| h.parse::<u8>().ok());
    match hour {
        Some(5..12) => "home-morning",
        Some(12..18) => "home-afternoon",
        _ => "home-evening",
    }
}

pub(super) fn way(s: &State, k: &Kit, id: &'static str, main: bool) -> Option<El> {
    let a = actions::find(id)?;
    if a.blocked(s).is_some() {
        return None;
    }
    let look = Button::new(a.name(&s.i18n)).on_press(|s: &mut State, tx: &mut Tx| {
        s.from_keys = false;
        a.press(s, tx);
    });
    let key = format!("home-{id}");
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
        s.i18n.t("hub-old-chats")
    } else {
        project::name(s, &project_of(info, s.model.grouped()))
    };
    let title = format!("{of} · {}", info.title);
    let why = chip(k, None, s.i18n.t(why), tone);
    notice(k, &format!("home-talk-{id}"), title, last, why).on_press(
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
        notice(k, &format!("home-card-{id}"), title, c.note.clone(), why)
            .on_press(move |s: &mut State| s.surface = Some(Surface::Card(id)))
    });
    lines(s, k, "home-waits", talks.chain(cards).take(LINES).collect())
}

fn works(s: &State, k: &Kit, all: &Waits) -> Option<El> {
    let talks = all.works.iter().take(LINES);
    let talks = talks.map(|t| talk(s, k, t, Tone::Accent, "worker-working"));
    lines(s, k, "home-works", talks.collect())
}

fn ended(s: &State, k: &Kit, all: &Waits) -> Option<El> {
    let failed = all
        .failed
        .iter()
        .map(|t| talk(s, k, t, Tone::Danger, "ui-failed-mark"));
    let ended = all
        .ended
        .iter()
        .map(|t| talk(s, k, t, Tone::Success, "inbox-read"));
    lines(
        s,
        k,
        "home-ended",
        failed.chain(ended).take(LINES).collect(),
    )
}

fn projects(s: &State, k: &Kit) -> Option<El> {
    let all = cards(s, k, "home-project")?;
    Some(part(k, "home-projects", s.i18n.t("home-projects"), [all]))
}

/// Each project as a card that goes to its issues, and on a phone to its page.
pub(super) fn cards(s: &State, k: &Kit, key: &str) -> Option<El> {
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
            // Before the issues came nobody knows how many there are.
            said: match s.model.cards.shown() {
                Some(_) => s.i18n.ta("home-open", &[("n", open.into())]),
                None => s.i18n.t("home-open-unknown"),
            },
            calls: (calls > 0).then(|| s.i18n.ta("home-calls", &[("n", calls.into())])),
            works,
        };
        let to = path.clone();
        let phone = width(k) == Width::Compact;
        look::project(k, &format!("{key}-{path}"), look).on_press(
            move |s: &mut State, tx: &mut Tx| {
                if phone {
                    return super::phone::enter(s, tx, to.clone());
                }
                s.send(tx.clock(), Event::Focus(Some(to.clone())));
                crate::board::open(s, tx.clock(), to.clone());
            },
        )
    };
    let all: Vec<El> = paths.iter().map(one).collect();
    (!all.is_empty()).then(|| look::grid(all))
}
