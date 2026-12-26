//! The open card: what is asked, what was noted and decided, who it affects, and how its checks went.

use moe_core::consequences::{AXES, Report};
use moe_kit::board as look;
use moe_kit::button::{button, quiet, small};
use moe_kit::containers::{ListRow, list_row};
use moe_kit::controls::{Tone, field};
use moe_kit::dialog::dialog;
use moe_kit::feedback::skeleton;
use moe_kit::talk::said;
use moe_kit::{DECISION_LINES, DIALOG_CARD_W, SP_1, SP_2, SP_4, SPEC_LINES, icons};
use moe_proto::{CardLogEntry, DesignRef, Lane};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Markdown, TextArea, TextInput};

use super::board::{about, chips, lane_name, members, worker_of};
use super::project::{ago, ends, of_read};
use super::session::{Ask, question};
use super::{failure, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::cards::Card;
use crate::load::{Load, LoadError};
use crate::model::{Fetch, Patience, Read};
use crate::talk::agent_name;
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
    edit(s, k, layer, window);
    frames(s, k, layer, window);
    questions(s, k, layer, window);
}

/// Where the keyboard goes when a question or the form closes.
fn back(s: &State) -> String {
    s.board.at.map_or_else(String::new, crate::board::key)
}

fn questions(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let Some(c) = crate::board::card(s) else {
        return;
    };
    let of = [("code", c.code.as_str().into())];
    let yes = |s: &mut State, tx: &mut Tx| crate::board::yes(s, tx.clock());
    let to = s.board.to.unwrap_or(Lane::Inbox);
    let ask = |surface, key, name: &str, lost, danger| Ask {
        surface,
        key,
        title: i.ta(&format!("ask-card-{name}"), &of),
        lost,
        yes: i.t(&format!("act-card-{name}")),
        act: yes,
        danger,
    };
    let all = [
        ask(
            Surface::CardAccept,
            "card-accept",
            "accept",
            i.t("ask-card-accept-lost"),
            false,
        ),
        ask(
            Surface::CardStop,
            "card-stop",
            "stop",
            i.ta("ask-card-stop-lost", &[("lane", lane_name(s, to).into())]),
            true,
        ),
        ask(
            Surface::CardIntegrate,
            "card-integrate",
            "integrate",
            i.t("ask-card-integrate-lost"),
            false,
        ),
    ];
    for ask in all {
        question(s, k, layer, window, ask, true, back(s));
    }
}

/// The form of a card. What a worker already reads is only shown.
fn edit(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let card = crate::board::card(s);
    let open = s.surface == Some(Surface::CardEdit) && card.is_some();
    let title = i.t("act-card-edit");
    let title = title.trim_end_matches('…');
    dialog(k, layer, window, "edit-card", title, open, |d| {
        let e = &s.board.edit;
        let shut = |s: &mut State| crate::board::shut(s);
        let save = |s: &mut State, tx: &mut Tx| crate::board::save(s, tx.clock());
        let wrong = crate::board::wrong(s);
        let unread = e.was.is_none();
        let off = unread || wrong.iter().any(Option::is_some);
        let say = |of: Option<&str>| of.map(|id| i.t(id));
        let fixed = card.is_some_and(|c| !crate::board::rewrites(c));
        let small = |said: String| {
            text(said)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full()
        };
        let open = s.model.card.as_ref();
        let slow = open.filter(|_| unread).and_then(|o| {
            let keys = ("card-failed", "card-waiting");
            let words = ("rune-failed-card", "rune-wait-card");
            trouble(s, k, &o.full, keys, words, Read::Card(o.id))
        });
        let name = TextInput::new(&e.title)
            .read_only(fixed || unread)
            .on_edit(|s: &mut State| &mut s.board.edit.title)
            .on_submit(save);
        let spec = TextArea::new(&e.spec)
            .label(i.t("card-spec"))
            .read_only(fixed || unread)
            .auto_grow(3, SPEC_LINES)
            .width(None)
            .on_edit(|s: &mut State| &mut s.board.edit.spec);
        let on = TextInput::new(&e.on)
            .placeholder("EXA-12, EXA-13")
            .read_only(unread)
            .on_edit(|s: &mut State| &mut s.board.edit.on)
            .on_submit(save);
        let model = TextInput::new(&e.model)
            .placeholder(i.t("card-default"))
            .read_only(unread)
            .on_edit(|s: &mut State| &mut s.board.edit.model)
            .on_submit(save);
        let strong = |id| text(i.t(id)).font(k.ty.ui_medium).color(k.c.text_base);
        let agents = ENGINES.iter().map(|code| {
            let name = match *code {
                "" => i.t("card-default"),
                code => agent_name(code).to_string(),
            };
            let look = ListRow {
                title: name,
                selected: e.agent == *code,
                ..ListRow::default()
            };
            let key = format!("agent-{}", if code.is_empty() { "none" } else { code });
            list_row(k, "agent", &key, look)
                .on_press(move |s: &mut State| s.board.edit.agent = (*code).into())
        });
        let line = |key: &str, e: El| row().key(key.to_string()).w_full().child(e);
        let body = col()
            .w_full()
            .gap(SP_4)
            .children(slow)
            .children(fixed.then(|| small(i.t("card-edit-fixed")).key("card-edit-fixed")))
            .child(line(
                "card-title",
                field(k, &i.t("card-title"), name, say(wrong[0])),
            ))
            .child(
                col()
                    .w_full()
                    .gap(SP_1)
                    .child(strong("card-spec"))
                    .child(spec.build(k).key("card-spec-text").w_full()),
            )
            .child(line(
                "card-on",
                field(k, &i.t("card-depends"), on, say(wrong[1])),
            ))
            .child(
                col()
                    .w_full()
                    .gap(SP_1)
                    .child(strong("card-agent"))
                    .child(col().w_full().children(agents)),
            )
            .child(line(
                "card-model",
                field(k, &i.t("card-model"), model, say(wrong[2])),
            ));
        d.width(DIALOG_CARD_W)
            .description(card.map(|c| c.code.clone()).unwrap_or_default())
            .body_padded(true)
            .body_scrollable(true)
            .child(body)
            .footer(ends(s, k, "card-edit", off, save))
            .focus_return(back(s))
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// The frames that can be linked to the card. The ones that are linked are marked.
fn frames(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let card = crate::board::card(s);
    let open = s.surface == Some(Surface::CardDesign) && card.is_some();
    let code = card.map_or("", |c| c.code.as_str());
    let title = i.ta("card-link-design-title", &[("id", code.into())]);
    dialog(k, layer, window, "design-sheet", &title, open, |d| {
        let asked = s.model.frames.as_ref();
        let body = card.map(|c| {
            let words = ("rune-frames-failed", "rune-frames-wait");
            let read = Read::Frames(c.project.clone());
            let of = asked.filter(|f| f.0 == c.project).map(|f| &f.1);
            of_read(s, k, of, words, read, |all| {
                let rows = all.frames.iter().map(|f| {
                    let linked = |l: &moe_proto::FrameRef| l.doc == f.doc && l.frame == f.frame;
                    let look = ListRow {
                        title: f.name.clone(),
                        detail: Some(f.page.clone()),
                        selected: c.frames.iter().any(linked),
                        ..ListRow::default()
                    };
                    let to = DesignRef {
                        doc: f.doc.clone(),
                        frame: f.frame,
                    };
                    list_row(k, "frames", &format!("frame-{}", f.frame), look).on_press(
                        move |s: &mut State, tx: &mut Tx| {
                            crate::board::link(s, tx.clock(), to.clone());
                        },
                    )
                });
                col().w_full().children(rows)
            })
        });
        d.body_padded(true)
            .body_scrollable(true)
            .child(col().w_full().children(body))
            .focus_return(back(s))
            .close_label(i.t("act-close"))
            .on_close(|s: &mut State| crate::board::shut(s))
    });
}

/// Where the card can go: what dragging it does, without the pointer.
fn lanes(s: &State, k: &Kit, c: &Card) -> El {
    let i = &s.i18n;
    let others = Lane::ALL.into_iter().filter(|l| *l != c.lane);
    let to = others.map(|lane| {
        let look = Button::new(lane_name(s, lane)).on_press(move |s: &mut State, tx: &mut Tx| {
            crate::board::go(s, tx.clock(), lane);
        });
        quiet(k, &format!("lane-to-{}", lane.code()), look)
    });
    let body = if crate::board::is_inside(s, c) {
        let said = text(i.t("why-card-bundled")).font(k.ty.small);
        said.color(k.c.text_faint).wrap().w_full()
    } else {
        row().w_full().flex_wrap().gap(SP_1).children(to)
    };
    look::part(k, "card-lanes", i.t("card-move"), [body])
}

/// The box of a decision.
fn decision(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let area = TextArea::new(&s.board.decision)
        .label(i.t("act-card-decide"))
        .placeholder(i.t("card-decide-hint"))
        .auto_grow(1, DECISION_LINES)
        .width(None)
        .on_edit(|s: &mut State| &mut s.board.decision)
        .on_submit(|s: &mut State, tx: &mut Tx| crate::board::decide(s, tx));
    let area = if s.board.deciding {
        area.autofocus()
    } else {
        area
    };
    row()
        .w_full()
        .gap(SP_2)
        .items_end()
        .child(
            area.build(k)
                .key(crate::board::DECISION)
                .grow(1.0)
                .min_w(0.0),
        )
        .children(act(s, k, "card-decide"))
}

/// What the open card can do that has no part of its own.
const ACTS: [&str; 12] = [
    "card-session",
    "card-start",
    "card-integrate",
    "card-next",
    "card-last",
    "card-urgent",
    "card-edit",
    "card-public",
    "card-bundle",
    "card-join",
    "card-take-out",
    "card-stop",
];

/// The engines a card can ask for; the first is what its project uses.
const ENGINES: [&str; 4] = ["", "claude", "codex", "agy"];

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
    let on = a.on.is_some_and(|on| on(s));
    let look = Button::new(a.name(&s.i18n))
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::default()
        })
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
    let acts: Vec<El> = ACTS.iter().filter_map(|id| act(s, k, id)).collect();
    if !acts.is_empty() {
        out.push(row().w_full().flex_wrap().gap(SP_2).children(acts));
    }
    if let Some(held) = super::board::held(s, lean) {
        out.push(quiet(held).key("card-held"));
    }
    if let Some(info) = worker_of(s, lean) {
        out.push(quiet(super::state_of(s, info)).key("card-worker"));
    }

    out.push(lanes(s, k, lean));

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
    let design = ["card-compare", "card-design", "card-design-seen"];
    let design: Vec<El> = design.iter().filter_map(|id| act(s, k, id)).collect();
    if !design.is_empty() {
        let names = lean.frames.iter().enumerate();
        let names = names.map(|(n, f)| {
            let name = format!("{} · {}", f.page, f.name);
            let open = small(k, &format!("design-of-{n}"), name, |b| {
                b.on_press(move |s: &mut State| crate::board::compare(s, n))
            });
            row().child(open)
        });
        let body = names.chain([row().w_full().flex_wrap().gap(SP_2).children(design)]);
        out.push(look::part(k, "card-frames", i.t("panel-design"), body));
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
    body.extend(act(s, k, "card-accept").map(|b| row().child(b)));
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
    (Part::Decisions, "card-decisions", "card-no-decisions"),
    (Part::Checks, "card-checks", "card-no-checks"),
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
    let council = s.model.sheets.council.shown().into_iter().flatten();
    let council: Vec<_> = council.filter(|d| d.card == Some(id)).collect();
    let parts = PARTS.map(|(part, name, none)| {
        // The last thing that happened is the one that is looked for.
        let lines: Vec<El> = all
            .iter()
            .rev()
            .filter(|e| part_of(e) == Some(part))
            // The council's own are whole, and can be overturned.
            .filter(|e| council.is_empty() || e.kind != "council")
            .map(|e| {
                let failed = e.kind == "error" || e.text.contains("failed");
                let failed = part == Part::Checks && failed;
                look::logged(k, ago(s, e.at), kind(e), e.text.clone(), failed)
            })
            .collect();
        let whole = council.iter().filter(|_| part == Part::Decisions);
        let whole = whole.map(|d| super::sheets::decided(s, k, d));
        let lines: Vec<El> = whole.chain(lines).collect();
        let none = lines.is_empty().then(|| {
            let none = text(i.t(none)).font(k.ty.small);
            none.color(k.c.text_faint).wrap().w_full()
        });
        // What answers a part is with it.
        let answer = match part {
            Part::Checks => act(s, k, "card-retry").map(|b| row().child(b)),
            Part::Decisions => Some(decision(s, k)),
            Part::History => None,
        };
        look::part(k, name, i.t(name), lines)
            .children(none)
            .children(answer)
    });
    slow.into_iter().chain(parts).collect()
}
