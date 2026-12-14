//! The project's default view in plain words (card #624): what is being done, what is ready to test and what needs the user, by card
//! title. Lanes, gates, workers and branches stay behind "Details".

use moe_proto::{CardView, Lane};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Summary {
    pub doing: Vec<String>,
    pub ready: Vec<String>,
    pub need_you: Vec<String>,
    pub done: usize,
}

pub(crate) fn summary(cards: &[CardView]) -> Summary {
    let mut s = Summary::default();
    for c in cards {
        let t = c.title.trim().to_string();
        match c.lane {
            Lane::Building | Lane::Validating => s.doing.push(t),
            Lane::Ready => s.ready.push(t),
            Lane::NeedsYou => s.need_you.push(t),
            Lane::Done => s.done += 1,
            Lane::Inbox => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, lane: Lane) -> CardView {
        serde_json::from_value(serde_json::json!({"id": 1, "title": title, "lane": lane})).unwrap()
    }

    #[test]
    fn lanes_become_plain_groups() {
        let s = summary(&[card("a loja", Lane::Building), card("o placar", Lane::Validating), card("o menu", Lane::Ready), card("abrir o Studio", Lane::NeedsYou), card("x", Lane::Done), card("depois", Lane::Inbox)]);
        assert_eq!(s, Summary { doing: vec!["a loja".into(), "o placar".into()], ready: vec!["o menu".into()], need_you: vec!["abrir o Studio".into()], done: 1 });
    }
}
