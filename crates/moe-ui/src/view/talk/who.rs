//! Who speaks, in the style that says it over the words (`moe_kit::ChatLook::named`): once for all that the same one says in a row.

use moe_core::say;
use moe_kit::talk::step::{MARK, indent, speaker};
use moe_kit::{SP_1, SP_2, SP_4, chat_look, icons, tree};
use moe_proto::Item;
use rune::{El, col};

use super::{Talk, boxes};
use crate::commands::{own_names, own_photo};
use crate::talk::agent_name;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Who<'a> {
    Person,
    Agent,
    Bot(&'a str),
}

/// Who says the item at `at`. Nobody: a break, a note of Moe, and what draws nothing.
fn who<'a>(t: Talk<'a>, at: usize, item: &'a Item) -> Option<Who<'a>> {
    match item {
        Item::User { system: None, .. } => Some(Who::Person),
        Item::BotReply { name, .. } => Some(Who::Bot(name)),
        Item::Thought { text, .. } if text.trim().is_empty() => {
            t.s.model.is_thinking(at).then_some(Who::Agent)
        }
        Item::Permission(p) if p.answer.is_none() && p.questions.is_empty() => None,
        Item::Agent { .. }
        | Item::Tool(_)
        | Item::Thought { .. }
        | Item::Plan(_)
        | Item::Permission(_)
        | Item::Artifact { .. }
        | Item::Files { .. }
        | Item::View { .. } => Some(Who::Agent),
        _ => None,
    }
}

/// Who spoke last before `at`. `Err` when what is here of the conversation does not tell.
fn before(t: Talk<'_>, at: usize) -> Result<Option<Who<'_>>, ()> {
    let all = t.c.window();
    let mut items = (t.c.base..at)
        .rev()
        .filter_map(|at| Some((at, all.get(at)?)));
    match items.find_map(|(at, item)| who(t, at, item)) {
        None if t.c.has_older() => Err(()),
        found => Ok(found),
    }
}

/// When what is said from `at` on was said, in seconds: a message and a thought know it, and a turn began with what woke it.
fn when(t: Talk<'_>, at: usize) -> u64 {
    let all = t.c.window();
    if let Some(Item::Thought { at, .. }) = all.get(at)
        && *at > 0
    {
        return *at / 1000;
    }
    let mut items = (t.c.base..=at.min(t.c.end().saturating_sub(1))).rev();
    let asked = items.find_map(|at| match all.get(at) {
        Some(Item::User { at, .. }) => Some(*at),
        _ => None,
    });
    asked.unwrap_or(0)
}

fn named(t: Talk<'_>, who: Who<'_>) -> (El, String) {
    match who {
        Who::Person => {
            let you = || t.i().t("sb-account-fallback");
            let name = own_names(t.s).pop().unwrap_or_else(you);
            (
                tree::portrait(t.k, &name, own_photo(t.s).as_ref(), MARK),
                name,
            )
        }
        Who::Bot(name) => (tree::engine_mark(t.k, None, MARK), name.to_string()),
        Who::Agent => {
            let code = t.info.map_or("", |i| i.agent.as_str());
            // "Davi · Reads the ADRs", of an agent and of a conversation that began with a name.
            let own = t.info.and_then(|i| match crate::tree::helper(i) {
                true => Some(i.title.split_once(" · ")?.0),
                false => moe_core::persona::named(&i.title),
            });
            let name = own.unwrap_or_else(|| agent_name(code)).to_string();
            (tree::engine_mark(t.k, icons::engine(code), MARK), name)
        }
    }
}

fn head(t: Talk<'_>, who: Who<'_>, at: usize, acts: Vec<El>) -> El {
    let time = say::sent_now(t.i(), when(t, at));
    speaker(t.k, Some(named(t, who)), time, acts)
}

/// The row at `at` under the name of who speaks, when it is another one than before.
pub(super) fn under_name(t: Talk<'_>, at: usize, item: &Item, body: El) -> El {
    let body = col().w_full().min_w(0.0).pl(indent(t.k)).child(body);
    let Some(now) = who(t, at, item) else {
        return body;
    };
    let same = match before(t, at) {
        Ok(before) => before == Some(now),
        // It may have begun above what is here.
        Err(()) => now == Who::Agent,
    };
    let acts = match item {
        Item::User {
            text, system: None, ..
        } => boxes::of_message(t, at, text),
        _ => Vec::new(),
    };
    let line = match now {
        _ if !same => Some(head(t, now, at, acts)),
        Who::Person => {
            let time = say::sent_now(t.i(), when(t, at));
            Some(speaker(t.k, None, time, acts).pl(indent(t.k)))
        }
        _ => None,
    };
    col()
        .w_full()
        .min_w(0.0)
        .gap(SP_1)
        .children(line)
        .child(body)
}

/// What is under the last row, when the agent did not say anything yet since the person did.
pub(super) fn under_the_end(t: Talk<'_>, body: El) -> El {
    let silent = !matches!(before(t, t.c.end()), Ok(Some(Who::Agent)) | Err(()));
    let works = t.s.model.running() || t.s.model.starts();
    let line = (silent && works).then(|| {
        let line = head(t, Who::Agent, t.c.end(), Vec::new());
        line.pt(SP_2)
    });
    let body = col().w_full().min_w(0.0).pl(indent(t.k)).child(body);
    col().w_full().min_w(0.0).children(line).child(body)
}

/// A message of the person that waits, in the same column.
pub(super) fn theirs(t: Talk<'_>, message: El) -> El {
    col().w_full().min_w(0.0).pl(indent(t.k)).child(message)
}

/// The room over the row at `at`: steps are near each other, and who speaks next is apart from who did.
pub(super) fn above(t: Talk<'_>, at: usize, item: &Item) -> f32 {
    let usual = chat_look(t.k).row_gap;
    if at == t.c.base {
        return usual;
    }
    if who(t, at, item).is_some_and(|now| before(t, at) != Ok(Some(now)) && before(t, at).is_ok()) {
        return usual + SP_2;
    }
    let after_step = t.c.window().get(at - 1).is_some_and(boxes::is_box);
    if after_step && boxes::is_box(item) {
        return SP_1;
    }
    usual.min(SP_4)
}
