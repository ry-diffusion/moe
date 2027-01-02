//! What is said on an issue (MOE-1590): the comments, each with its answers under it, who of the council is marked on it and what is known of
//! its impact. The log of what happened is in the same list, by the hour ([`super::card`]).

use moe_core::member::{MEMBERS, handle};
use moe_kit::board as look;
use moe_kit::button::small;
use moe_kit::controls::Tone;
use moe_kit::feedback::loading_line;
use moe_kit::talk::said;
use moe_kit::tree::letter;
use moe_kit::{FACE, SP_1, SP_2, SP_5, icons};
use moe_proto::{CardComment, CardTalk};
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Markdown};

use super::project::ago;
use super::sheets::role_icon;
use crate::app::State;
use crate::cards::Card;
use crate::pr::who_said;

/// The comments an issue shows before the person asks for the older ones: whole exchanges, the newest.
const SHOWN: usize = 20;

fn talk(s: &State, card: i64) -> Option<&CardTalk> {
    s.model
        .card
        .as_ref()
        .filter(|o| o.id == card)
        .and_then(|o| o.talk.shown())
}

/// Whether these words are a comment of the issue.
pub(super) fn has(s: &State, card: i64, words: &str) -> bool {
    talk(s, card).is_some_and(|t| t.comments.iter().any(|c| c.text.trim() == words))
}

fn quiet(k: &Kit, key: &str, words: String) -> El {
    text(words)
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap()
        .w_full()
        .key(key.to_string())
}

/// The round mark of who said something: their photo or their letter, and the drawing of the part of who has no name of their own.
pub(super) fn face_of(s: &State, k: &Kit, who: &str, name: &str) -> El {
    match who {
        "person" => {
            let own = crate::commands::own_names(s).into_iter().next();
            let own = own.unwrap_or_else(|| who_said(s, who, name));
            crate::commands::own_face(s, k, &own, FACE)
        }
        "agent" if !name.is_empty() => letter(k, name, FACE),
        "agent" => look::seat(k, &icons::ROBOT),
        "impact" => look::seat(k, &icons::WARNING_CIRCLE),
        "" => look::seat(k, &icons::USER),
        "member" => look::seat(k, role_icon(name)),
        role => look::seat(k, role_icon(role)),
    }
}

/// What was said, in its box, under who said it (`who` and `name` of [`CardComment`]) and when.
pub(super) fn by(s: &State, k: &Kit, at: i64, (who, name): (&str, &str), words: El) -> El {
    let said = who_said(s, who, name);
    look::remark(k, face_of(s, k, who, name), said, ago(s, at), words)
}

/// What a comment has under its name.
fn body(s: &State, k: &Kit, card: i64, c: &CardComment) -> El {
    let i = &s.i18n;
    let key = format!("comment-{}", c.id);
    match c.state.as_str() {
        "thinking" => col()
            .key(key)
            .busy(true)
            .w_full()
            .child(loading_line(k, i.t("comment-thinking")).key("comment-thinking")),
        "failed" => {
            let id = c.id;
            let why = (!c.text.is_empty()).then(|| quiet(k, "comment-why", c.text.clone()));
            let again = small(
                k,
                &format!("comment-retry-{id}"),
                i.t("comment-retry"),
                |b| {
                    b.on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::board::retry(s, tx.clock(), card, Some(id));
                    })
                },
            );
            let failed = text(i.t("comment-failed"))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .w_full();
            col()
                .key(key)
                .w_full()
                .gap(SP_1)
                .child(failed)
                .children(why)
                .child(row().child(again))
        }
        _ => {
            let lacks = (!c.lacks.is_empty()).then(|| {
                let words = i.ta("comment-lacks", &[("skill", c.lacks.clone().into())]);
                quiet(k, "comment-lacks", words)
            });
            let words = said(k, Markdown::new(c.text.clone()), false);
            // Of a comment of a review: where it was made and what became of it.
            let at = (!c.file.is_empty()).then(|| {
                let line = c.line.map_or_default(|n| format!(":{n}"));
                quiet(k, "comment-place", format!("{}{line}", c.file))
            });
            let mark = super::pr::mark(s, c)
                .map(|(said, tone)| row().child(moe_kit::board::chip(k, None, said, tone)));
            col()
                .key(key)
                .w_full()
                .gap(SP_1)
                .children(mark)
                .children(at)
                .child(words)
                .children(lacks)
        }
    }
}

fn line(s: &State, k: &Kit, card: i64, c: &CardComment) -> El {
    by(s, k, c.at, (&c.who, &c.name), body(s, k, card, c))
}

/// The comment everything under it answers, however deep.
fn root<'a>(all: &'a [CardComment], c: &'a CardComment) -> i64 {
    let mut at = c;
    // A comment answers an older one, so this ends.
    while let Some(up) = at
        .reply_to
        .filter(|up| *up < at.id)
        .and_then(|up| all.iter().find(|c| c.id == up))
    {
        at = up;
    }
    at.id
}

/// Each exchange of the issue as one block, its answers under the question, with the hour it began at. The older ones wait to be asked for.
pub(super) fn exchanges(s: &State, k: &Kit, card: i64) -> (Option<El>, Vec<(i64, El)>) {
    let i = &s.i18n;
    let Some(talk) = talk(s, card) else {
        return (None, Vec::new());
    };
    let all = &talk.comments;
    let mut roots: Vec<(i64, i64, Vec<&CardComment>)> = Vec::new();
    for c in all {
        let of = root(all, c);
        match roots.iter_mut().find(|r| r.0 == of) {
            Some(r) => r.2.push(c),
            None => roots.push((of, c.at, vec![c])),
        }
    }
    let hidden = match s.board.all_talk == Some(card) {
        true => 0,
        false => roots.len().saturating_sub(SHOWN),
    };
    let older = (hidden > 0).then(|| {
        let words = i.ta("comment-older", &[("n", hidden.into())]);
        let open = small(k, "card-talk-older", words, |b| {
            b.on_press(move |s: &mut State| s.board.all_talk = Some(card))
        });
        row().child(open)
    });
    let blocks = roots
        .into_iter()
        .skip(hidden)
        .map(|(of, at, all)| {
            let lines = all.iter().map(|c| {
                let line = line(s, k, card, c);
                match c.id == of {
                    true => line,
                    // An answer is under what it answers, a step in.
                    false => col().w_full().pl(SP_5).child(line),
                }
            });
            let lines: Vec<El> = lines.collect();
            (
                at,
                col()
                    .key(format!("talk-{of}"))
                    .w_full()
                    .gap(SP_2)
                    .children(lines),
            )
        })
        .collect();
    (older, blocks)
}

/// What is said while there is nothing said yet, or while it is not here to be read.
pub(super) fn state(s: &State, k: &Kit, card: i64, said: bool) -> Option<El> {
    let i = &s.i18n;
    if s.model.cut_off() {
        return Some(quiet(k, "card-talk-offline", i.t("comment-offline")));
    }
    let empty = talk(s, card)?.comments.is_empty();
    (empty && !said).then(|| quiet(k, "card-talk-empty", i.t("comment-none")))
}

/// The names that fit what is being typed after an "@": a press writes the whole one.
pub(super) fn calls(s: &State, k: &Kit) -> Option<El> {
    let typed = &s.board.decision.text;
    let word = typed.rsplit(char::is_whitespace).next()?;
    let begun = word.strip_prefix('@')?.to_lowercase();
    let all = std::iter::once("@Conselho".to_string()).chain(MEMBERS.iter().map(|m| handle(m.0)));
    let fit: Vec<String> = all
        .filter(|h| h[1..].to_lowercase().contains(&begun) && h[1..].to_lowercase() != begun)
        .collect();
    let at = typed.len() - word.len();
    let picks = fit.into_iter().enumerate().map(|(n, name)| {
        let words = name.clone();
        small(k, &format!("card-call-{n}"), name, |b| {
            b.on_press(move |s: &mut State, tx: &mut Tx| {
                let mut typed = s.board.decision.text[..at].to_string();
                typed.push_str(&words);
                typed.push(' ');
                s.board.decision = TextEdit::new(&typed);
                tx.focus(crate::board::DECISION, true);
            })
        })
    });
    let picks: Vec<El> = picks.collect();
    (!picks.is_empty()).then(|| {
        row()
            .key("card-calls")
            .w_full()
            .flex_wrap()
            .gap(SP_1)
            .children(picks)
    })
}

/// The members of the council, each pressed when the issue is marked with it.
pub(super) fn marks(s: &State, k: &Kit, c: &Card) -> Option<El> {
    let i = &s.i18n;
    let talk = talk(s, c.id)?;
    let (card, off) = (c.id, s.model.cut_off());
    let all = MEMBERS.iter().map(|(code, _)| {
        let on = talk.members.iter().any(|m| m == code);
        let name = i.t(&format!("council-role-{code}"));
        let help = i.ta("comment-mark-help", &[("role", name.clone().into())]);
        let look = Button::new(name)
            .variant(if on {
                ButtonVariant::Submit
            } else {
                ButtonVariant::default()
            })
            .disabled(off);
        let code = *code;
        let mark = small(
            k,
            &format!("card-mark-{code}"),
            i.t(&format!("council-role-{code}")),
            |_| {
                look.on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::board::mark_member(s, tx.clock(), card, code, !on);
                })
            },
        );
        mark.help(help)
    });
    let all: Vec<El> = all.collect();
    let name = text(i.t("comment-marks"))
        .font(k.ty.small)
        .color(k.c.text_faint);
    let picks = row().w_full().flex_wrap().gap(SP_1).children(all);
    Some(
        col()
            .key("card-marks")
            .w_full()
            .gap(SP_1)
            .child(name)
            .child(picks),
    )
}

/// Under the title, while there is no report: that it is being thought about, never as a failure, or that it could not be.
pub(super) fn impact(s: &State, k: &Kit, c: &Card) -> Option<El> {
    let i = &s.i18n;
    let card = c.id;
    match talk(s, card)?.impact.as_deref()? {
        "thinking" => Some(col().busy(true).w_full().child(look::impact(
            k,
            "card-impact",
            i.t("impact-thinking"),
            Tone::Neutral,
        ))),
        "failed" => {
            let said = look::impact(k, "card-impact", i.t("impact-failed"), Tone::Neutral);
            let again = small(k, "card-impact-retry", i.t("comment-retry"), |b| {
                b.on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::board::retry(s, tx.clock(), card, None);
                })
            });
            Some(
                col()
                    .w_full()
                    .gap(SP_2)
                    .child(said)
                    .child(row().child(again)),
            )
        }
        _ => None,
    }
}
