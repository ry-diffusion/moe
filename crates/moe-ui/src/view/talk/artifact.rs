//! An artifact the agent made (`moe-ui`, `artifacts.rs`): its card among the items, and what is in it, which a press on the card opens in its pane.

use moe_core::artifact::{Piece, Plan, pieces};
use moe_core::steps::fence;
use moe_core::tiles::Pane;
use moe_core::{Artifact, parse_chart};
use moe_kit::beside;
use moe_kit::button::{button, quiet};
use moe_kit::composer::{Dress, picker, tool, words};
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::talk as look;
use moe_kit::{ARTIFACT_DRAWING_H, IC_SM, MENU_MODE_W, SP_1, SP_3, SP_4, icons};
use rune::{El, Icon, TextEdit, Tx, col, row, text};
use rune_kit::{Button, Kit, TextArea};

use super::words::{Known, chart_of, copy, markdown, picture};
use super::{Talk, acts};
use crate::app::{State, Surface};
use crate::artifacts::{
    all, answer, newest, note, pick, picks, plan, settle, show, shown, versions,
};
use crate::panel::is_visible;
use crate::talk::{Picture, drawing};

pub(in crate::view) fn icon_of(kind: &str) -> &'static Icon {
    match kind {
        "chart" => &icons::DATABASE,
        "svg" | "mermaid" => &icons::TREE_STRUCTURE,
        "diff" => &icons::GIT_MERGE,
        "code" | "html" => &icons::TERMINAL_WINDOW,
        _ => &icons::FILE_TEXT,
    }
}

/// "Gráfico · v2", or how a plan stands: "Plano · Espera por você · v2". A kind of a newer Host has no name here.
fn kind(s: &State, at: usize, a: &Artifact) -> String {
    let i = &s.i18n;
    if let Some(plan) = plan(s, at) {
        let stands = match &plan.answer {
            Some(a) if a.go => "art-plan-approved",
            _ if is_old(s, a) => "art-plan-replaced",
            Some(_) => "art-plan-later",
            None => "art-plan-waits",
        };
        return format!("{} · {} · v{}", i.t("art-plan"), i.t(stands), a.version);
    }
    if moe_core::artifact::KINDS.contains(&a.kind.as_str()) {
        format!("{} · v{}", i.t(&format!("art-{}", a.kind)), a.version)
    } else {
        format!("v{}", a.version)
    }
}

/// Another version of it came after this one.
fn is_old(s: &State, a: &Artifact) -> bool {
    let mut all = all(s).into_iter().rev();
    all.any(|(_, b)| b.id == a.id && b.version > a.version)
}

pub(super) fn card(t: Talk<'_>, at: usize, id: &str, version: u32) -> El {
    let Some(a) = t.c.artifact(id, version) else {
        // An older Host tells only that it is there.
        let open = acts::of_artifact(t, at, &icons::ARROW_SQUARE_OUT);
        let version = format!("v{version}");
        let open = open.into_iter().collect();
        return look::file(t.k, &icons::FILE_TEXT, id.to_string(), version, open);
    };
    let now = is_visible(t.s, Pane::Artifact)
        .then(|| shown(t.s))
        .flatten();
    let on = now.is_some_and(|(_, b)| (&b.id, b.version) == (&a.id, a.version));
    let waits = plan(t.s, at).is_some_and(|p| p.answer.is_none()) && !is_old(t.s, a);
    let of = id.to_string();
    look::artifact(
        t.k,
        format!("artifact-{at}"),
        icon_of(&a.kind),
        a.title.clone(),
        (kind(t.s, at, a), waits),
        on,
    )
    .on_press(move |s: &mut State| show(s, of.clone(), Some(version)))
}

/// The pane: which artifact it is, with the menus of the others and of its versions, and what is in it.
pub(in crate::view) fn pane(s: &State, k: &Kit, layer: &mut Vec<El>, key: &str) -> El {
    let known = Known::new(s, key);
    let place = format!("artifact-body-{key}");
    let open = Talk::new(s, k, &known).zip(shown(s));
    let Some((t, (at, a))) = open else {
        return beside::scrolls(&place, beside::hint(k, s.i18n.t("art-none")));
    };
    let browser = a.opens_in_browser();
    let browser = browser.then(|| acts::of_artifact(t, at, &icons::GLOBE_SIMPLE));
    let what = a.content.as_str().into();
    let copy = copy(t, "copy-artifact", "act-copy-content", what);
    let name = beside::said(k, format!("{} · {}", a.title, kind(s, at, a)));
    let head = [name];
    let head = head.into_iter().chain(others(s, k, layer, a));
    let head = head.chain(versions_of(s, k, layer, a));
    let head = head.chain(browser.flatten()).chain([copy]);
    let head = beside::bar("artifact-bar", head.collect());
    // Another artifact starts at its top.
    let place = format!("{place}-{}-{}", a.id, a.version);
    let body = beside::lines(inside_of(t, at, a)).px(SP_4);
    let page = row().w_full().min_h(0.0).grow(1.0).shrink();
    let whole = col().w_full().h_full().min_h(0.0).child(head);
    let whole = whole.child(page.child(beside::scrolls(&place, body)));
    whole.child(answers(s, k, at, a))
}

/// What the person says of it, right under it: a comment, or that the agent may go on. A plan has its own answers.
fn answers(s: &State, k: &Kit, at: usize, a: &Artifact) -> El {
    let i = &s.i18n;
    let plan = plan(s, at);
    let name = i.t(match plan {
        Some(_) => "art-plan-change",
        None => "art-note",
    });
    let empty = TextEdit::default();
    let edit = note(s, &a.id).unwrap_or(&empty);
    let id = a.id.clone();
    let field = TextArea::new(edit)
        .label(name.clone())
        .placeholder(name)
        .on_edit_opt(move |s: &mut State| {
            // Words of another one are not of this.
            if s.inside.note.0 != id {
                s.inside.note = (id.clone(), TextEdit::default());
            }
            Some(&mut s.inside.note.1)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| answer(s, tx.clock(), false));
    let field = words(k, field).key("artifact-note");
    let off = s.model.cut_off();
    let name = i.t("art-note-send");
    let send = tool(
        k,
        "artifact-note-send",
        &icons::ARROW_UP,
        name.clone(),
        Dress::Solid,
        off || edit.text.trim().is_empty(),
        |b| b.on_press(|s: &mut State, tx: &mut Tx| answer(s, tx.clock(), false)),
    );
    let under = match plan {
        Some(plan) => stands(s, k, at, a, plan),
        None => row().w_full().justify_end().child(go(s, k)),
    };
    let many = edit.text.contains('\n');
    let said = beside::box_of(k, "artifact-note-box", many, field, send.help(name));
    // As under the box of the conversation: what is not writing is not in the box.
    let all = col().w_full().padding(SP_3).gap(SP_1);
    all.child(said).child(under)
}

fn go(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let go = Button::new(i.t("art-go"))
        .leading(rune::icon(&icons::CHECK, IC_SM).color(k.c.icon_muted))
        .disabled(s.model.cut_off())
        .on_press(|s: &mut State, tx: &mut Tx| answer(s, tx.clock(), true));
    quiet(k, "artifact-go", go).help(i.t("art-go-help"))
}

/// How the plan stands, in words, with what can still be answered.
fn stands(s: &State, k: &Kit, at: usize, a: &Artifact, plan: &Plan) -> El {
    let i = &s.i18n;
    let off = s.model.cut_off() || s.model.sending(at);
    let start = || {
        let b = Button::new(i.t("art-plan-start")).disabled(off);
        let b = b.on_press(|s: &mut State, tx: &mut Tx| settle(s, tx.clock(), true));
        button(k, "artifact-start", b).help(i.t("art-plan-start-help"))
    };
    let (said, acts) = match &plan.answer {
        Some(was) => {
            let id = match (was.go, was.said.is_some()) {
                (true, false) => "art-plan-was-approved",
                (true, true) => "art-plan-was-approved-said",
                (false, false) => "art-plan-was-later",
                (false, true) => "art-plan-was-later-said",
            };
            let time = moe_core::sleep::clock(i64::try_from(was.at).unwrap_or_default(), None);
            let words = was.said.clone().unwrap_or_default();
            let said = i.ta(id, &[("time", time.into()), ("said", words.into())]);
            let again = !was.go && !is_old(s, a);
            (said, again.then(start).into_iter().collect())
        }
        None if is_old(s, a) => {
            let id = a.id.clone();
            let b = Button::new(i.t("art-plan-newer-open"));
            let b = b.on_press(move |s: &mut State| show(s, id.clone(), None));
            (i.t("art-plan-newer"), vec![button(k, "artifact-newer", b)])
        }
        None => {
            let no = Button::new(i.t("art-plan-no")).disabled(off);
            let no = no.on_press(|s: &mut State, tx: &mut Tx| settle(s, tx.clock(), false));
            let no = quiet(k, "artifact-no", no).help(i.t("art-plan-no-help"));
            (i.t("art-plan-nothing-yet"), vec![no, start()])
        }
    };
    beside::stands(k, said, acts)
}

/// The name of one of the two menus of the pane, and what a choice of it shows.
type Menu<'a> = (Surface, &'a str, &'a str);

fn menu(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    (surface, key, name): Menu<'_>,
    words: String,
    all: Vec<(String, bool, (String, Option<u32>))>,
) -> Option<El> {
    if all.len() < 2 {
        return None;
    }
    let name = s.i18n.t(name);
    let press = move |b: Button| b.on_press(move |s: &mut State| s.toggle(surface));
    let help = name.clone();
    let trigger = picker(k, key, name, None, words, (true, false), press).help(help);
    let mark = match surface {
        Surface::ArtifactVersion => &icons::CLOCK_COUNTER_CLOCKWISE,
        _ => &icons::FILE_TEXT,
    };
    let (choices, to): (Vec<_>, Vec<_>) = all
        .into_iter()
        .enumerate()
        .map(|(n, (label, on, to))| {
            let choice = Choice {
                key: format!("{key}-{n}"),
                label,
                lead: Some(moe_kit::menu::lead(k, mark)),
                on: Some(on),
                ..Choice::default()
            };
            (choice, to)
        })
        .unzip();
    let at = Anchor::Trigger(trigger);
    let open = s.surface == Some(surface);
    Some(pick_one(
        k,
        layer,
        key,
        at,
        MENU_MODE_W,
        open,
        choices,
        move |s: &mut State, n, _: &mut Tx| {
            s.surface = None;
            let (id, version) = to[n].clone();
            show(s, id, version);
        },
        move |s: &mut State| {
            s.surface.take_if(|open| *open == surface);
        },
    ))
}

fn others(s: &State, k: &Kit, layer: &mut Vec<El>, now: &Artifact) -> Option<El> {
    let one = |a: &Artifact| (a.title.clone(), a.id == now.id, (a.id.clone(), None));
    let all = newest(s).into_iter().map(one).collect();
    let menu_of = (Surface::ArtifactSwitch, "artifact-switch", "art-switch");
    menu(s, k, layer, menu_of, s.i18n.t("art-others"), all)
}

fn versions_of(s: &State, k: &Kit, layer: &mut Vec<El>, now: &Artifact) -> Option<El> {
    let name = |v: u32| format!("v{v}");
    let one = |v| (name(v), v == now.version, (now.id.clone(), Some(v)));
    let all = versions(s).into_iter().map(one).collect();
    let menu_of = (Surface::ArtifactVersion, "artifact-version", "art-versions");
    menu(s, k, layer, menu_of, name(now.version), all)
}

/// What is in it. The choices of a plan are to be picked, where they are written.
fn inside_of(t: Talk<'_>, at: usize, a: &Artifact) -> Vec<El> {
    let Some(plan) = plan(t.s, at) else {
        return vec![inside(t, a)];
    };
    let (k, on) = (t.k, picks(t.s, at, a));
    let open = plan.answer.as_ref().is_none_or(|w| !w.go) && !is_old(t.s, a);
    let (mut out, mut n) = (Vec::new(), 0);
    for (part, piece) in pieces(&a.content).into_iter().enumerate() {
        let words = |words: &str| markdown(t, k, format!("artifact-md-{part}"), words, false);
        match piece {
            Piece::Words(said) => out.push(words(said)),
            Piece::Ask(ask) => {
                let of = on.get(n).copied().flatten();
                let mut all = vec![words(&ask.asks)];
                for (o, option) in ask.options.into_iter().enumerate() {
                    let best = ask.recommended == Some(o);
                    let said = best.then(|| t.i().t("art-plan-recommended"));
                    let key = format!("artifact-pick-{n}-{o}");
                    let row = beside::option(k, &key, option, said, of == Some(o));
                    all.push(match open {
                        true => row.on_press(move |s: &mut State| pick(s, n, o)),
                        false => row,
                    });
                }
                out.push(beside::choice(all));
                n += 1;
            }
        }
    }
    out
}

fn inside(t: Talk<'_>, a: &Artifact) -> El {
    let k = t.k;
    match a.kind.as_str() {
        "chart" => match parse_chart(&a.content) {
            Some(chart) => chart_of(k, "artifact-chart".into(), chart),
            None => text(t.i().t("art-bad-chart"))
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        },
        "svg" => {
            let of = Picture::of(&drawing(&a.content));
            picture(t, &of, &a.title, ARTIFACT_DRAWING_H)
        }
        "mermaid" => look::code(k, &fence(&a.content, "mermaid")),
        "diff" => look::patch(k, &a.content),
        "code" | "html" => look::code(k, &fence(&a.content, "")),
        _ => markdown(t, k, "artifact-md".into(), &a.content, false),
    }
}
