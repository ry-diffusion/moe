//! A text the person answers (MOE-1589): its words with the choices between them, the box for what they say of it, and how it stands with what
//! can still be answered. The plan beside a conversation (`talk/artifact.rs`) and the page of an issue (`card.rs`) are both drawn with these.
//! `key` is how the names of what is pressed start.

use moe_core::artifact::{Piece, PlanAnswer, pieces};
use moe_i18n::I18n;
use moe_kit::beside;
use moe_kit::button::{button, quiet};
use moe_kit::composer::{Dress, tool, words as in_box};
use moe_kit::{SP_1, SP_3, icons};
use rune::{El, TextEdit, Tx, col};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use crate::app::State;

/// The words, drawn by `said`, and the choices where they are written: `on` has what is chosen in each, and `pick` is `None` when nothing can be
/// picked any more.
pub(super) fn text<P>(
    k: &Kit,
    i18n: &I18n,
    key: &str,
    content: &str,
    on: &[Option<usize>],
    mut said: impl FnMut(usize, &str) -> El,
    pick: Option<P>,
) -> Vec<El>
where
    P: Fn(&mut State, usize, usize) + Clone + 'static,
{
    let (mut out, mut n) = (Vec::new(), 0);
    for (part, piece) in pieces(content).into_iter().enumerate() {
        match piece {
            Piece::Words(words) => out.push(said(part, words)),
            Piece::Ask(ask) => {
                let of = on.get(n).copied().flatten();
                let mut all = vec![said(part, &ask.asks)];
                for (o, option) in ask.options.into_iter().enumerate() {
                    let best = ask.recommended == Some(o);
                    let best = best.then(|| i18n.t("art-plan-recommended"));
                    let name = format!("{key}-pick-{n}-{o}");
                    let row = beside::option(k, &name, option, best, of == Some(o));
                    all.push(match pick.clone() {
                        Some(pick) => row.on_press(move |s: &mut State| pick(s, n, o)),
                        None => row,
                    });
                }
                out.push(beside::choice(all));
                n += 1;
            }
        }
    }
    out
}

/// The box where something is said of it, with what sends it. Under it goes how it stands, as under the box of a conversation.
pub(super) fn answers(
    k: &Kit,
    i18n: &I18n,
    key: &str,
    (name, edit, off): (String, &TextEdit, bool),
    on_edit: impl Fn(&mut State) -> Option<&mut TextEdit> + 'static,
    send: impl Fn(&mut State, &mut Tx) + Clone + 'static,
    under: El,
) -> El {
    let submit = send.clone();
    let field = TextArea::new(edit)
        .label(name.clone())
        .placeholder(name)
        .on_edit_opt(on_edit)
        .on_submit(submit);
    let field = in_box(k, field).key(format!("{key}-note"));
    let name = i18n.t("art-note-send");
    let send = tool(
        k,
        &format!("{key}-note-send"),
        &icons::ARROW_UP,
        name.clone(),
        Dress::Solid,
        off || edit.text.trim().is_empty(),
        |b| b.on_press(send),
    );
    let many = edit.text.contains('\n');
    let said = beside::box_of(k, &format!("{key}-note-box"), many, field, send.help(name));
    // What is not writing is not in the box.
    let all = col().w_full().padding(SP_3).gap(SP_1);
    all.child(said).child(under)
}

/// How it stands, in words, with what can still be answered. `newer` opens what took its place, when something did.
pub(super) fn stands(
    k: &Kit,
    i18n: &I18n,
    key: &str,
    code: Option<&str>,
    (answer, off, newer): (Option<&PlanAnswer>, bool, Option<El>),
    settle: impl Fn(&mut State, &mut Tx, bool) + Clone + 'static,
) -> El {
    let start = || {
        let settle = settle.clone();
        let name = match code {
            Some(code) => i18n.ta("art-plan-start-issue", &[("code", code.into())]),
            None => i18n.t("art-plan-start"),
        };
        let b = Button::new(name).variant(ButtonVariant::Submit);
        let b = b
            .disabled(off)
            .on_press(move |s: &mut State, tx: &mut Tx| settle(s, tx, true));
        button(k, &format!("{key}-start"), b).help(i18n.t("art-plan-start-help"))
    };
    let (said, acts) = match (answer, newer) {
        (Some(was), newer) => {
            let id = match (was.go, was.said.is_some()) {
                (true, false) => "art-plan-was-approved",
                (true, true) => "art-plan-was-approved-said",
                (false, false) => "art-plan-was-later",
                (false, true) => "art-plan-was-later-said",
            };
            let time = moe_core::sleep::clock(i64::try_from(was.at).unwrap_or_default(), None);
            let words = was.said.clone().unwrap_or_default();
            let said = i18n.ta(id, &[("time", time.into()), ("said", words.into())]);
            let again = !was.go && newer.is_none();
            (said, again.then(start).into_iter().collect())
        }
        (None, Some(newer)) => (i18n.t("art-plan-newer"), vec![newer]),
        (None, None) => {
            let settle = settle.clone();
            let no = Button::new(i18n.t("art-plan-no")).disabled(off);
            let no = no.on_press(move |s: &mut State, tx: &mut Tx| settle(s, tx, false));
            let no = quiet(k, &format!("{key}-no"), no).help(i18n.t("art-plan-no-help"));
            (i18n.t("art-plan-nothing-yet"), vec![no, start()])
        }
    };
    beside::stands(k, said, acts)
}
