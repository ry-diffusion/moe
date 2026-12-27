//! An artifact the agent made (`moe-ui`, `artifacts.rs`): its card among the items, and what is in it, which a press on the card opens in its pane.

use moe_core::steps::fence;
use moe_core::tiles::Pane;
use moe_core::{Artifact, parse_chart};
use moe_i18n::I18n;
use moe_kit::beside;
use moe_kit::button::quiet;
use moe_kit::composer::{Dress, picker, tool, words};
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::talk as look;
use moe_kit::{ARTIFACT_DRAWING_H, IC_SM, MENU_MODE_W, SP_1, SP_3, SP_4, icons};
use rune::{El, Icon, TextEdit, Tx, col, row, text};
use rune_kit::{Button, Kit, TextArea};

use super::words::{Known, chart_of, copy, markdown, picture};
use super::{Talk, acts};
use crate::app::{State, Surface};
use crate::artifacts::{answer, newest, note, show, shown, versions};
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

/// "Gráfico · v2". A kind of a newer Host has no name here.
fn kind(i: &I18n, a: &Artifact) -> String {
    if moe_core::artifact::KINDS.contains(&a.kind.as_str()) {
        format!("{} · v{}", i.t(&format!("art-{}", a.kind)), a.version)
    } else {
        format!("v{}", a.version)
    }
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
    let of = id.to_string();
    look::artifact(
        t.k,
        format!("artifact-{at}"),
        icon_of(&a.kind),
        a.title.clone(),
        kind(t.i(), a),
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
    let name = beside::said(k, format!("{} · {}", a.title, kind(t.i(), a)));
    let head = [name];
    let head = head.into_iter().chain(others(s, k, layer, a));
    let head = head.chain(versions_of(s, k, layer, a));
    let head = head.chain(browser.flatten()).chain([copy]);
    let head = beside::bar("artifact-bar", head.collect());
    // Another artifact starts at its top.
    let place = format!("{place}-{}-{}", a.id, a.version);
    let body = beside::lines(vec![inside(t, a)]).px(SP_4);
    let page = row().w_full().min_h(0.0).grow(1.0).shrink();
    let whole = col().w_full().h_full().min_h(0.0).child(head);
    let whole = whole.child(page.child(beside::scrolls(&place, body)));
    whole.child(answers(s, k, a))
}

/// What the person says of it, right under it: a comment, or that the agent may go on.
fn answers(s: &State, k: &Kit, a: &Artifact) -> El {
    let i = &s.i18n;
    let empty = TextEdit::default();
    let edit = note(s, &a.id).unwrap_or(&empty);
    let id = a.id.clone();
    let field = TextArea::new(edit)
        .label(i.t("art-note"))
        .placeholder(i.t("art-note"))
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
    let go = Button::new(i.t("art-go"))
        .leading(rune::icon(&icons::CHECK, IC_SM).color(k.c.icon_muted))
        .disabled(off)
        .on_press(|s: &mut State, tx: &mut Tx| answer(s, tx.clock(), true));
    let go = quiet(k, "artifact-go", go).help(i.t("art-go-help"));
    let many = edit.text.contains('\n');
    let said = beside::box_of(k, "artifact-note-box", many, field, send.help(name));
    // As under the box of the conversation: what is not writing is not in the box.
    let under = row().w_full().justify_end().child(go);
    let all = col().w_full().padding(SP_3).gap(SP_1);
    all.child(said).child(under)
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
        "mermaid" => look::source_box(k, "mermaid", &fence(&a.content, "")),
        "diff" => look::patch(k, &a.content),
        "code" | "html" => look::code(k, &fence(&a.content, "")),
        _ => markdown(t, k, "artifact-md".into(), &a.content, false),
    }
}
