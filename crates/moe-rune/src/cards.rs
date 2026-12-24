//! The cards the words of a conversation may name, `EXA-12` or `#12`, and how the ones that exist become links to them (card #1123).

use std::collections::HashMap;
use std::sync::Arc;

use moe_core::code;
use moe_proto::{CardView, Lane, SessionInfo};
use rune_kit::TextLink;

const SCHEME: &str = "card:";

/// What this interface shows of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub code: String,
    pub title: String,
    pub lane: Lane,
    /// The project's folder.
    pub project: String,
    /// Who took it on GitHub: no worker starts on it.
    pub person: Option<String>,
    worker: Option<String>,
}

impl From<CardView> for Card {
    fn from(c: CardView) -> Self {
        Self {
            code: c.code(),
            title: c.title,
            lane: c.lane,
            project: c.project,
            person: c.person,
            worker: c.worker,
        }
    }
}

/// Every card of the Host, by its number.
pub type Cards = Arc<HashMap<i64, Card>>;

/// Whether the folder `cwd` is `project` or is in it.
pub fn inside(project: &str, cwd: &str) -> bool {
    cwd.strip_prefix(project)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

/// The project a conversation is about: its card's, or the one its folder is in. A session that is in none only has whole codes as links.
pub fn project_of(cards: &Cards, s: &SessionInfo) -> Option<String> {
    let own = |c: &&Card| c.worker.as_deref() == Some(s.session_id.as_str());
    let around = |c: &&Card| !c.project.is_empty() && inside(&c.project, &s.cwd);
    cards
        .values()
        .find(own)
        .or_else(|| {
            cards
                .values()
                .filter(around)
                .max_by_key(|c| c.project.len())
        })
        .map(|c| c.project.clone())
}

/// The cards named in `said`. A code has to be the card's own; a number alone is a card of `project`.
pub fn links(cards: &Cards, project: Option<&str>, said: &str) -> Vec<(TextRange, i64)> {
    code::refs(said)
        .into_iter()
        .filter(|(_, r)| {
            cards.get(&r.id).is_some_and(|c| match &r.code {
                Some(written) => c.code == code::write(Some(written), r.id),
                None => project == Some(c.project.as_str()),
            })
        })
        .map(|(at, r)| (at, r.id))
        .collect()
}

pub type TextRange = std::ops::Range<usize>;

pub fn text_links(cards: &Cards, project: Option<&str>, said: &str) -> Vec<TextLink> {
    links(cards, project, said)
        .into_iter()
        .map(|(at, id)| TextLink::new(at, target(id)))
        .collect()
}

pub fn target(id: i64) -> String {
    format!("{SCHEME}{id}")
}

pub fn id_of(target: &str) -> Option<i64> {
    target.strip_prefix(SCHEME)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    fn cards() -> Cards {
        Arc::new(
            fixture::cards()
                .into_iter()
                .map(|c| (c.id, c.into()))
                .collect(),
        )
    }

    fn found(project: Option<&str>, said: &str) -> Vec<(String, i64)> {
        links(&cards(), project, said)
            .into_iter()
            .map(|(at, id)| (said[at].to_string(), id))
            .collect()
    }

    #[test]
    fn only_a_card_that_exists_is_a_link() {
        let here = Some("/exemplo/proj-a");
        assert_eq!(
            found(here, "EXA-12 e PRB-31, #12"),
            [
                ("EXA-12".to_string(), 12),
                ("PRB-31".into(), 31),
                ("#12".into(), 12)
            ]
        );
        // No such card, another project's code or number, and a word.
        assert!(found(here, "EXA-99 #99 PRB-12 #31 exa-12 UTF-8").is_empty());
        assert_eq!(found(None, "#12 EXA-12").len(), 1, "no project, no number");
    }

    #[test]
    fn a_conversation_is_about_its_cards_project_or_the_folder_it_is_in() {
        let of = |id: &str, cwd: &str| {
            let mut s = fixture::session(1);
            (s.session_id, s.cwd) = (id.into(), cwd.into());
            project_of(&cards(), &s)
        };
        let a = Some("/exemplo/proj-a".to_string());
        assert_eq!(of("s0", "/outra/pasta/card-12"), a, "the card's worker");
        assert_eq!(of("s9", "/exemplo/proj-a/crates"), a);
        assert_eq!(of("s9", "/exemplo/proj-abc"), None);
    }
}
