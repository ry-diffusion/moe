//! An issue the person answers on its own page (`view/card.rs`, MOE-1589): what they picked in it and wrote of it, kept by issue, and the
//! answer that goes to the Host. The plan beside a conversation is the same text and the same answer (`artifacts.rs`).

use moe_proto::Command;

use crate::app::State;
use crate::artifacts::{answer_said, picked};
use crate::board;
use crate::cards::Card;

/// What the page asks for a yes to, or shows the yes of: a draft, and an approved one that nothing started yet.
pub(crate) fn asks(c: &Card) -> bool {
    let approved = c.answer.as_ref().is_some_and(|a| a.go);
    c.draft || approved && c.lane == moe_proto::Lane::Inbox
}

/// The whole of the open card, once it came: the list has only the start of its words, and a yes is to all of them.
fn read(s: &State, id: i64) -> Option<&Card> {
    let open = s.model.card.as_ref().filter(|o| o.id == id)?;
    open.full.shown()
}

/// The option of each choice of this text of the issue.
pub(crate) fn picks(s: &State, c: &Card, text: &str) -> Vec<Option<usize>> {
    let mine = s.inside.issue_picks.get(&c.id).filter(|m| m.0 == text);
    picked(text, c.answer.as_ref(), mine.map(|m| m.1.as_slice()))
}

pub(crate) fn pick(s: &mut State, id: i64, n: usize, o: usize) {
    let Some((c, text)) = s.model.card_of(id).zip(read(s, id)) else {
        return;
    };
    let (mut all, text) = (picks(s, c, &text.spec), text.spec.clone());
    if let Some(of) = all.get_mut(n) {
        *of = Some(o);
        s.inside.issue_picks.insert(id, (text, all));
    }
}

/// An answer to this one, or what was said of it, is on its way.
pub(crate) fn going(s: &State, id: i64) -> bool {
    let sent = |p: &crate::writes::Pending| matches!(&p.command, Command::AnswerDraft { card, .. } if *card == id);
    s.model.pending.iter().any(sent)
}

/// A yes, a "not now", or with no `go` only what was written, which is nothing when nothing was.
pub(crate) fn answer(s: &mut State, now: f64, id: i64, go: Option<bool>) {
    if s.model.cut_off() || going(s, id) {
        return;
    }
    let Some((c, full)) = s.model.card_of(id).zip(read(s, id)) else {
        return;
    };
    let words = s.inside.issues.get(&id);
    let words = words.map(|w| w.edit.text.trim().to_string());
    let words = words.unwrap_or_default();
    let title = format!("{} {}", c.code, c.title);
    let (message, picks) = match go {
        Some(go) => {
            let picks = picks(s, c, &full.spec);
            let (said, picks) = {
                let what = crate::artifacts::named(Some(&c.code), &c.title);
                answer_said(&s.i18n, go, &what, &words, &full.spec, &picks)
            };
            let steps = go.then(|| board::steps_said(s, id)).unwrap_or_default();
            (said + &steps, picks)
        }
        None if words.is_empty() => return,
        None => {
            let args = [("title", title.into()), ("note", words.into())];
            (s.i18n.ta("art-note-said", &args), Vec::new())
        }
    };
    let command = Command::AnswerDraft {
        card: id,
        project: Some(c.project.clone()),
        read: full.spec.clone(),
        go,
        message,
        picks,
    };
    let write = board::write(s, now, command);
    s.inside.issues.entry(id).or_default().went(write);
}
