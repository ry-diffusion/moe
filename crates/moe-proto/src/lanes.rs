//! The board's rules that need only its cards: the order of a lane, which cards a lane draws, what a drop asks and the groups of the plain
//! summary. The board of `moe-ui` and the one of `moe-rune` read them here, so there is no second copy (card MOE-1104). What needs no
//! `CardView` lives in `moe_core::bundle` and `moe_core::text`.

use std::collections::HashSet;

use moe_core::bundle::join_refusal;

use crate::{CardView, Lane};

/// Most cards drawn in the done lane (#326).
pub const DONE_LANE_MAX: usize = 30;

/// Cards left out of a lane of `count` cards.
pub fn lane_older(count: usize) -> usize {
    count.saturating_sub(DONE_LANE_MAX)
}

/// The inbox lane in queue order: cards with a place first, by place; the rest keep their order after them.
pub fn queue_sorted(mut cards: Vec<&CardView>) -> Vec<&CardView> {
    cards.sort_by_key(|c| c.queue_place.unwrap_or(u32::MAX));
    cards
}

/// The order a drag in the inbox asks for: `dragged` goes right before `target` (or to the end when `target` is `None`); only cards with a place
/// count, in the order shown. `None` when nothing changes.
pub fn queue_drop(shown: &[i64], dragged: i64, target: Option<i64>) -> Option<Vec<i64>> {
    if Some(dragged) == target || !shown.contains(&dragged) {
        return None;
    }
    let mut order: Vec<i64> = shown.iter().copied().filter(|id| *id != dragged).collect();
    let at = target
        .and_then(|t| order.iter().position(|id| *id == t))
        .unwrap_or(order.len());
    order.insert(at, dragged);
    (order != shown).then_some(order)
}

/// What the board asks of a bundle: the three gestures (the "Bundle" menu, a card dropped on a bundle, a member dragged out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleOp {
    Create { title: String, cards: Vec<i64> },
    Add { pack: i64, cards: Vec<i64> },
    Remove { pack: i64, card: i64 },
}

/// The cards of `picked` plus `card` that may join a new bundle (inbox, no worker, no bundle), by id.
pub fn joinable_selection<S: std::hash::BuildHasher>(
    cards: &[CardView],
    picked: &HashSet<i64, S>,
    card: &CardView,
) -> Vec<i64> {
    let mut ids: Vec<i64> = cards
        .iter()
        .filter(|c| {
            (picked.contains(&c.id) || c.id == card.id)
                && join_refusal(*c, &card.project, 0).is_none()
        })
        .map(|c| c.id)
        .collect();
    ids.sort_unstable();
    ids
}

/// The bundles the board really draws: every bundle, except the done ones the done lane leaves out (it draws only the newest
/// [`DONE_LANE_MAX`]). Only members of these are hidden, so a member of a bundle that is not drawn stays in its lane.
pub fn drawn_bundles(cards: &[CardView]) -> HashSet<i64> {
    let mut done: Vec<i64> = cards
        .iter()
        .filter(|c| c.lane == Lane::Done && c.pack_id.is_none())
        .map(|c| c.id)
        .collect();
    done.sort_unstable_by_key(|id| std::cmp::Reverse(*id));
    let cut = done.get(DONE_LANE_MAX.saturating_sub(1)).copied();
    cards
        .iter()
        .filter(|c| c.bundle && (c.lane != Lane::Done || cut.is_none_or(|cut| c.id >= cut)))
        .map(|c| c.id)
        .collect()
}

/// The cards the lane `lane` draws: its own, less the members drawn inside their bundle's card. A member whose bundle is not among `cards`
/// stays in its lane, so hiding members never loses a card.
pub fn lane_cards<'a, S: std::hash::BuildHasher>(
    cards: &'a [CardView],
    lane: &str,
    packs: &HashSet<i64, S>,
) -> Vec<&'a CardView> {
    cards
        .iter()
        .filter(|c| c.lane.code() == lane && !moe_core::bundle::is_hidden_member(*c, packs))
        .collect()
}

/// What a drop needs to know of the card being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dragged {
    pub id: i64,
    /// The bundle the card is dragged out of (it is a member shown inside that bundle's card); `None` for a card of a lane.
    pub pack: Option<i64>,
    /// The card may join a bundle now (`moe_core::bundle::join_refusal` found nothing): a bundle in the inbox accepts the drop.
    pub free: bool,
}

impl From<&CardView> for Dragged {
    fn from(c: &CardView) -> Self {
        Self {
            id: c.id,
            pack: c.pack_id,
            free: join_refusal(c, &c.project, 0).is_none(),
        }
    }
}

/// What dropping `dragged` on bundle `pack` asks: add it, when it is free to join and the bundle has not started. `None` otherwise (a member
/// dropped on a bundle, even its own, changes nothing: take it out first).
pub fn drop_on_bundle(pack: &CardView, dragged: Dragged) -> Option<BundleOp> {
    (pack.bundle
        && pack.lane == Lane::Inbox
        && dragged.pack.is_none()
        && dragged.free
        && dragged.id != pack.id)
        .then(|| BundleOp::Add {
            pack: pack.id,
            cards: vec![dragged.id],
        })
}

/// What dropping a member of a bundle on bundle `pack` asks: the same `Add` a free card sends, so the host refuses it with the rule's reason
/// (card #719: the board says it in a toast). `None` for a drop on anything that is not an inbox bundle, or on the member's own card.
pub fn drop_member_on_bundle(pack: &CardView, dragged: Dragged) -> Option<BundleOp> {
    (pack.bundle && pack.lane == Lane::Inbox && dragged.pack.is_some() && dragged.id != pack.id)
        .then(|| BundleOp::Add {
            pack: pack.id,
            cards: vec![dragged.id],
        })
}

/// What dropping a member dragged out of its bundle on lane `lane` asks: taking it out, when it is dropped on the inbox, outside the bundle's card.
/// A drop on another lane changes nothing (a member does not run alone).
pub fn drop_out_on_lane(dragged: Dragged, lane: &str) -> Option<BundleOp> {
    let pack = dragged.pack?;
    (lane == "inbox").then_some(BundleOp::Remove {
        pack,
        card: dragged.id,
    })
}

/// The project in plain words (card #624): what is being done, what is ready to test and what needs the user, by card title.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub doing: Vec<String>,
    pub ready: Vec<String>,
    pub need_you: Vec<String>,
    pub done: usize,
}

pub fn summary(cards: &[CardView]) -> Summary {
    let mut s = Summary::default();
    for c in cards {
        let t = c.title.trim().to_string();
        match c.lane {
            Lane::Building | Lane::Validating => s.doing.push(t),
            Lane::Ready => s.ready.push(t),
            Lane::NeedsYou => s.need_you.push(t),
            Lane::Done => s.done += 1,
            Lane::Inbox | Lane::Paused => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: i64, lane: Lane) -> CardView {
        serde_json::from_value(serde_json::json!({"id": id, "title": format!("card {id}"), "lane": lane, "project": "p"})).unwrap()
    }

    fn titled(title: &str, lane: Lane) -> CardView {
        CardView {
            title: title.into(),
            ..card(1, lane)
        }
    }

    fn pack(id: i64, lane: Lane) -> CardView {
        CardView {
            bundle: true,
            ..card(id, lane)
        }
    }

    fn member(id: i64, of: i64, lane: Lane) -> CardView {
        CardView {
            pack_id: Some(of),
            ..card(id, lane)
        }
    }

    #[test]
    fn done_lane_leaves_out_only_the_oldest() {
        assert_eq!(lane_older(0), 0);
        assert_eq!(lane_older(30), 0);
        assert_eq!(lane_older(31), 1);
        assert_eq!(lane_older(500), 470);
    }

    #[test]
    fn a_free_card_dropped_on_an_inbox_bundle_joins_and_nothing_else_does() {
        let inbox_pack = pack(10, Lane::Inbox);
        assert_eq!(
            drop_on_bundle(&inbox_pack, Dragged::from(&card(1, Lane::Inbox))),
            Some(BundleOp::Add {
                pack: 10,
                cards: vec![1]
            })
        );
        assert_eq!(
            drop_on_bundle(
                &pack(10, Lane::Building),
                Dragged::from(&card(1, Lane::Inbox))
            ),
            None,
            "a bundle that started takes no one"
        );
        assert_eq!(
            drop_on_bundle(&inbox_pack, Dragged::from(&card(1, Lane::Building))),
            None,
            "only inbox cards join"
        );
        assert_eq!(
            drop_on_bundle(&inbox_pack, Dragged::from(&member(1, 10, Lane::Inbox))),
            None,
            "a member dropped on its own bundle changes nothing"
        );
        assert_eq!(
            drop_on_bundle(&inbox_pack, Dragged::from(&member(1, 11, Lane::Inbox))),
            None,
            "nor on another one: take it out first"
        );
        assert_eq!(
            drop_on_bundle(&inbox_pack, Dragged::from(&pack(11, Lane::Inbox))),
            None,
            "a bundle is not a member"
        );
        assert_eq!(
            drop_on_bundle(&card(10, Lane::Inbox), Dragged::from(&card(1, Lane::Inbox))),
            None,
            "a plain card is not a bundle"
        );
    }

    #[test]
    fn hiding_the_members_never_loses_a_card() {
        let all = vec![
            pack(1, Lane::Inbox),
            member(2, 1, Lane::Inbox),
            member(3, 1, Lane::Done),
            card(4, Lane::Building),
            member(5, 99, Lane::Inbox),
            pack(6, Lane::Done),
            member(7, 6, Lane::Done),
        ];
        let packs = moe_core::bundle::bundle_ids(&all);
        let mut drawn: Vec<i64> = Lane::ALL
            .iter()
            .flat_map(|l| lane_cards(&all, l.code(), &packs))
            .map(|c| c.id)
            .collect();
        for p in all.iter().filter(|c| c.bundle) {
            drawn.extend(
                moe_core::bundle::members_of(&all, p.id)
                    .iter()
                    .map(|m| m.id),
            );
        }
        drawn.sort_unstable();
        assert_eq!(
            drawn,
            [1, 2, 3, 4, 5, 6, 7],
            "every card is in a lane or inside the bundle that is in one, exactly once"
        );
        assert_eq!(
            lane_cards(&all, "inbox", &packs)
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [1, 5],
            "the orphan member stays in the inbox lane"
        );
    }

    #[test]
    fn a_member_of_a_bundle_the_done_lane_leaves_out_stays_in_its_lane() {
        let mut all = vec![pack(1, Lane::Done), member(2, 1, Lane::Inbox)];
        all.extend((10..10 + DONE_LANE_MAX as i64).map(|i| card(i, Lane::Done)));
        let drawn = drawn_bundles(&all);
        assert!(!drawn.contains(&1), "the old done bundle is not drawn");
        assert_eq!(
            lane_cards(&all, "inbox", &drawn)
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [2],
            "its member is not lost"
        );
        all.remove(2);
        assert!(
            drawn_bundles(&all).contains(&1),
            "with room in the done lane the bundle is drawn and holds its member"
        );
    }

    #[test]
    fn a_member_dragged_out_leaves_only_on_the_inbox() {
        let m = Dragged::from(&member(4, 2, Lane::Inbox));
        assert_eq!(
            drop_out_on_lane(m, "inbox"),
            Some(BundleOp::Remove { pack: 2, card: 4 })
        );
        for lane in [
            "building",
            "validating",
            "needs_you",
            "paused",
            "ready",
            "done",
        ] {
            assert_eq!(drop_out_on_lane(m, lane), None, "{lane}");
        }
        assert_eq!(
            drop_out_on_lane(Dragged::from(&card(4, Lane::Inbox)), "inbox"),
            None,
            "a card of a lane is not taken out of anything"
        );
    }

    #[test]
    fn a_drag_in_the_inbox_moves_the_card_before_its_target_and_nothing_else() {
        let shown = [1, 2, 3, 4];
        assert_eq!(queue_drop(&shown, 4, Some(2)), Some(vec![1, 4, 2, 3]));
        assert_eq!(
            queue_drop(&shown, 1, None),
            Some(vec![2, 3, 4, 1]),
            "dropped past the last card: the end"
        );
        assert_eq!(
            queue_drop(&shown, 2, Some(3)),
            None,
            "already right before it"
        );
        assert_eq!(queue_drop(&shown, 2, Some(2)), None);
        assert_eq!(
            queue_drop(&shown, 9, Some(2)),
            None,
            "a card that is not in the line is not reordered"
        );
    }

    #[test]
    fn the_inbox_shows_queued_cards_by_place_and_the_rest_after_them() {
        let mk = |id, place: Option<u32>| CardView {
            queue_place: place,
            ..card(id, Lane::Inbox)
        };
        let all = [mk(1, None), mk(2, Some(2)), mk(3, Some(1))];
        let ids: Vec<i64> = queue_sorted(all.iter().collect())
            .iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, vec![3, 2, 1]);
    }

    #[test]
    fn lanes_become_plain_groups() {
        let s = summary(&[
            titled("a loja", Lane::Building),
            titled("o placar", Lane::Validating),
            titled("o menu", Lane::Ready),
            titled("abrir o Studio", Lane::NeedsYou),
            titled("x", Lane::Done),
            titled("depois", Lane::Inbox),
        ]);
        assert_eq!(
            s,
            Summary {
                doing: vec!["a loja".into(), "o placar".into()],
                ready: vec!["o menu".into()],
                need_you: vec!["abrir o Studio".into()],
                done: 1
            }
        );
    }
}
