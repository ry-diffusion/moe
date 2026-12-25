//! The open card: what is asked, what was noted and decided, who it affects, and how its checks went.

use moe_core::consequences::{AXES, Report};
use moe_kit::board::{self as look};
use moe_kit::button::button;
use moe_kit::controls::Tone;
use moe_kit::dialog::dialog;
use moe_kit::feedback::skeleton;
use moe_kit::talk::said;
use moe_kit::{DIALOG_CARD_W, SP_1, SP_2, SP_4, icons};
use moe_proto::CardLogEntry;
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, Kit, Markdown};

use super::board::{about, chips, lane_name, members, worker_of};
use super::project::ago;
use super::{failure, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::cards::Card;
use crate::load::{Load, LoadError};
use crate::model::{Fetch, Patience, Read};
use crate::tree::folder;

pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let id = match s.surface {
        Some(Surface::Card(id)) => Some(id),
        _ => None,
    };
    let card = id.and_then(|id| s.model.card_of(id));
    let title = card.map_or("", |c| c.title.as_str());
    dialog(k, layer, window, "card", title, card.is_some(), |d| {
        let shut = |s: &mut State| s.surface = None;
        let shut_label = s.i18n.t("act-close");
        let close = Button::new(shut_label.clone()).on_press(shut);
        let line = card.map(|c| {
            let who = c.person.as_deref().map(|who| {
                let who = s.i18n.ta("card-person", &[("who", who.into())]);
                format!(" · {who}")
            });
            let (who, lane) = (who.unwrap_or_default(), lane_name(s, c.lane));
            format!("{} · {lane}{who} · {}", c.code, folder(&c.project))
        });
        let back = id.map_or_else(String::new, crate::board::key);
        d.width(DIALOG_CARD_W)
            .description(line.unwrap_or_default())
            .body_padded(true)
            .body_scrollable(true)
            .child(
                col()
                    .w_full()
                    .gap(SP_4)
                    .children(card.map(|c| body(s, k, c)).into_iter().flatten()),
            )
            .footer(button(k, "card-close", close))
            .focus_return(back)
            .close_label(shut_label)
            .on_close(shut)
    });
}

/// The same button as in a menu, inside the open card, which stays open.
fn act(s: &State, k: &Kit, id: &'static str) -> Option<El> {
    let a = actions::find(id)?;
    if !a.is_listed(s) {
        return None;
    }
    let off = a.blocked(s);
    let press = |s: &mut State, tx: &mut Tx| {
        s.from_keys = false;
        a.press_over(s, tx);
    };
    let look = Button::new(a.name(&s.i18n))
        .disabled(off.is_some())
        .on_press(press);
    let help = off.unwrap_or_else(|| a.help(&s.i18n));
    Some(button(k, &format!("open-{id}"), look).help(help))
}

/// What there is to say about this read under what it shows: that it failed, or that it takes long.
fn trouble<T>(
    s: &State,
    k: &Kit,
    of: &Fetch<T>,
    keys: (&'static str, &'static str),
    words: (&str, &str),
    read: Read,
) -> Option<El> {
    match (&of.load, of.patience) {
        (
            Load::Failed {
                error: LoadError::Offline,
                ..
            },
            _,
        ) => None,
        (Load::Failed { error, .. }, _) => Some(failure(s, k, keys.0, words.0, error, read)),
        (Load::Loading { .. } | Load::Refreshing { .. }, Patience::Slow) => {
            Some(waiting(s, k, keys.1, words.1, read))
        }
        _ => None,
    }
}

fn body(s: &State, k: &Kit, lean: &Card) -> Vec<El> {
    let i = &s.i18n;
    let open = s.model.card.as_ref().filter(|o| o.id == lean.id);
    let full = open.and_then(|o| o.full.shown());
    let quiet = |said: String| {
        text(said)
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full()
    };
    let mut out = Vec::new();
    let signs: Vec<El> = chips(s, k, lean)
        .into_iter()
        .chain(about(s, k, lean))
        .collect();
    if !signs.is_empty() {
        out.push(row().w_full().flex_wrap().gap(SP_1).children(signs));
    }
    let acts: Vec<El> = ["card-session"]
        .iter()
        .filter_map(|id| act(s, k, id))
        .collect();
    if !acts.is_empty() {
        out.push(row().w_full().flex_wrap().gap(SP_2).children(acts));
    }
    if let Some(info) = worker_of(s, lean) {
        out.push(quiet(super::state_of(s, info)).key("card-worker"));
    }

    // The list has only the start of the words. They are shown while the rest comes.
    let spec = full.map_or(&lean.spec, |c| &c.spec);
    let asked = if spec.trim().is_empty() {
        quiet(i.t("card-no-spec"))
    } else {
        said(k, Markdown::new(spec.clone()), false)
    };
    let slow = open.and_then(|o| {
        let keys = ("card-failed", "card-waiting");
        let words = ("rune-failed-card", "rune-wait-card");
        trouble(s, k, &o.full, keys, words, Read::Card(lean.id))
    });
    out.push(look::part(k, "card-spec", i.t("card-spec"), [asked]).children(slow));

    let note = full.map_or(&lean.note, |c| &c.note);
    if !note.trim().is_empty() {
        let note = said(k, Markdown::new(note.clone()), false);
        out.push(look::part(k, "card-note", i.t("card-note"), [note]));
    }
    if lean.bundle {
        let all = members(s, k, lean);
        out.push(look::part(k, "card-members", i.t("bundle-label"), all));
    }
    if let Some(r) = &lean.consequences {
        out.push(consequences(s, k, r));
    }
    if let Some(open) = open {
        out.extend(log(s, k, lean.id, &open.log));
    }
    out
}

fn consequences(s: &State, k: &Kit, r: &Report) -> El {
    let i = &s.i18n;
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink).wrap().w_full();
    let strong = |id: &str| text(i.t(id)).font(k.ty.small_medium).color(k.c.text_muted);
    let mut body = Vec::new();
    if r.irreversible {
        let said = i.t("consequences-irreversible");
        let chip = look::chip(k, Some(&icons::WARNING_CIRCLE), said, Tone::Danger);
        body.push(row().child(chip));
    }
    if !r.affected.is_empty() {
        body.push(strong("consequences-affected"));
        let who = r.affected.iter();
        body.extend(who.map(|a| small(format!("{}: {}", a.who, a.how), k.c.text_base)));
    }
    body.push(strong("consequences-friction"));
    body.extend(AXES.iter().zip(&r.axes).map(|(name, a)| {
        let name = i.t(&format!("consequences-axis-{name}"));
        look::axis(k, name, a.score, a.reason.clone())
    }));
    if !r.mitigations.is_empty() {
        body.push(strong("consequences-mitigations"));
        let all = r.mitigations.iter();
        body.extend(all.map(|m| small(format!("· {m}"), k.c.text_base)));
    }
    look::part(k, "card-consequences", i.t("consequences-title"), body)
}

/// Which part of the card a line of its log is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Checks,
    Decisions,
    History,
}

const PARTS: [(Part, &str, &str); 3] = [
    (Part::Checks, "card-checks", "card-no-checks"),
    (Part::Decisions, "card-decisions", "card-no-decisions"),
    (Part::History, "card-history", "card-no-history"),
];

/// The instructions a worker got (`brief`) are not something that happened to the card.
fn part_of(e: &CardLogEntry) -> Option<Part> {
    match e.kind.as_str() {
        "gate" | "pass" | "error" => Some(Part::Checks),
        "decision" | "council" | "ack" => Some(Part::Decisions),
        "brief" => None,
        _ => Some(Part::History),
    }
}

fn log(s: &State, k: &Kit, id: i64, of: &Fetch<Vec<CardLogEntry>>) -> Vec<El> {
    let i = &s.i18n;
    let keys = ("card-log-failed", "card-log-waiting");
    let words = ("rune-failed-card-log", "rune-wait-card-log");
    let slow = trouble(s, k, of, keys, words, Read::CardLog(id));
    let Some(all) = of.shown() else {
        let bones = slow.is_none() && of.patience != Patience::Quiet;
        let bones = bones.then(|| {
            let bars = skeleton(k, 3);
            col()
                .key("card-log-skeleton")
                .busy(true)
                .w_full()
                .child(bars)
        });
        return slow.into_iter().chain(bones).collect();
    };
    let kind = |e: &CardLogEntry| {
        let known = [
            "gate", "decision", "council", "ack", "move", "note", "wait", "pass", "error",
        ];
        let known = known.contains(&e.kind.as_str());
        i.t(&format!(
            "card-log-{}",
            if known { &e.kind } else { "note" }
        ))
    };
    let parts = PARTS.map(|(part, name, none)| {
        // The last thing that happened is the one that is looked for.
        let lines: Vec<El> = all
            .iter()
            .rev()
            .filter(|e| part_of(e) == Some(part))
            .map(|e| {
                let failed = e.kind == "error" || e.text.contains("failed");
                let failed = part == Part::Checks && failed;
                look::logged(k, ago(s, e.at), kind(e), e.text.clone(), failed)
            })
            .collect();
        let none = lines.is_empty().then(|| {
            let none = text(i.t(none)).font(k.ty.small);
            none.color(k.c.text_faint).wrap().w_full()
        });
        look::part(k, name, i.t(name), lines).children(none)
    });
    slow.into_iter().chain(parts).collect()
}
