//! The diary of a project (MOE-1548): what its cards went through, its decisions and its log book, and what of it is on the screen. What it
//! looks like is in `view/diary.rs`.

use std::collections::BTreeMap;

use moe_proto::{Diary, DiaryEntry};

use crate::app::State;
use crate::cards::Card;

/// Of those who did something, this many are there to choose from. The search finds the others.
const NAMES: usize = 8;

/// One thing that happened, with the card it was about.
pub(crate) struct Moment<'a> {
    pub of: &'a DiaryEntry,
    pub card: Option<&'a Card>,
    /// Who works on the card. Nobody wrote down who decided or who put it aside.
    pub who: Option<String>,
}

impl Moment<'_> {
    pub fn title(&self) -> String {
        match self.card {
            Some(c) if self.of.path.is_none() => format!("{} · {}", c.code, c.title),
            _ => self.of.text.clone(),
        }
    }

    /// What was said, when the title is not that already.
    pub fn said(&self) -> &str {
        let is_title = self.of.path.is_some() || self.card.is_none();
        if is_title { "" } else { &self.of.text }
    }
}

/// All of it. What happened to a card that is not there any more is left out.
pub(crate) fn all<'a>(s: &'a State, diary: &'a Diary) -> Vec<Moment<'a>> {
    let one = |of: &'a DiaryEntry| {
        let card = of.card.and_then(|id| s.model.card_of(id));
        let did = matches!(of.kind.as_str(), "started" | "done" | "waits");
        let who = card.filter(|_| did);
        let who = who.and_then(|c| crate::board::who(s, c));
        (card.is_some() || of.path.is_some()).then_some(Moment { of, card, who })
    };
    diary.entries.iter().filter_map(one).collect()
}

/// What has the words and is of the kind and of the person that were chosen.
pub(crate) fn chosen<'m, 'a>(s: &State, all: &'m [Moment<'a>]) -> Vec<&'m Moment<'a>> {
    let finds = crate::actions::has_words(&s.files.query.text);
    let (who, what) = (s.files.who.as_deref(), s.files.what.as_deref());
    let is = |m: &&Moment| {
        let words = [
            m.title().as_str(),
            m.said(),
            m.who.as_deref().unwrap_or_default(),
        ]
        .join(" ");
        who.is_none_or(|w| m.who.as_deref() == Some(w))
            && what.is_none_or(|w| m.of.kind == w)
            && finds(&words)
    };
    all.iter().filter(is).collect()
}

/// The kinds and the people there are, with how many times each: the kinds in their order, and who did the most first.
pub(crate) fn counts<'m>(
    all: &'m [Moment],
    chosen: Option<&'m str>,
) -> (Vec<(&'m str, usize)>, Vec<(&'m str, usize)>) {
    fn count<'m>(of: impl Iterator<Item = &'m str>) -> BTreeMap<&'m str, usize> {
        of.fold(BTreeMap::new(), |mut n, one| {
            *n.entry(one).or_default() += 1;
            n
        })
    }
    let order = |kind: &str| KINDS.iter().position(|k| *k == kind);
    let mut kinds: Vec<_> = count(all.iter().map(|m| m.of.kind.as_str()))
        .into_iter()
        .collect();
    kinds.sort_by_key(|(kind, _)| order(kind).unwrap_or(KINDS.len()));
    let mut who: Vec<_> = count(all.iter().filter_map(|m| m.who.as_deref()))
        .into_iter()
        .collect();
    who.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    // The one that was chosen stays, however little they did.
    let rest = who.split_off(NAMES.min(who.len()));
    who.extend(rest.into_iter().filter(|w| Some(w.0) == chosen));
    (kinds, who)
}

/// Something else is looked for: the list is there again, from its start.
pub(crate) fn look(s: &mut State) {
    (s.files.path, s.files.pages) = (None, 0);
}

/// The kinds that have a name here.
pub(crate) const KINDS: [&str; 6] = ["done", "started", "waits", "paused", "decision", "record"];
