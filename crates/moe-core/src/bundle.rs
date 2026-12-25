//! The one rule of card bundles (card #697, ADR 0095), shared by the database, the MCP and the board: who may join a bundle, how many
//! members it holds, who its members are and which cards the board draws inside it instead of in a lane. `moe-db` checks a write with
//! [`join_refusal`]; the board of `moe-ui` reads the same function to decide what a drop or a menu may ask. There is no second copy.

use std::collections::HashSet;

use moe_i18n::I18n;

/// The most members a bundle holds, so one review can read it.
pub const MAX_MEMBERS: usize = 6;

/// What the rule needs to know of a card: `moe_db::Card` and `moe_proto::CardView` both say it.
pub trait Packed {
    fn id(&self) -> i64;
    fn project(&self) -> &str;
    /// The lane's code (`inbox`, `building`, ..., `done`).
    fn lane(&self) -> &str;
    /// A worker holds the card.
    fn held(&self) -> bool;
    /// The card is a bundle itself.
    fn is_bundle(&self) -> bool;
    /// The bundle the card belongs to.
    fn pack_id(&self) -> Option<i64>;
}

/// Why a card cannot join a bundle: the typed form of [`join_refusal`]'s text, so a client can say it in its own language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinRefusal {
    OtherProject { id: i64, pack: i64 },
    IsBundle { id: i64, pack: i64 },
    InOtherBundle { id: i64, other: i64 },
    AlreadyMember { id: i64, pack: i64 },
    NotFree { id: i64, pack: i64 },
    /// In `needs_you` with no worker, but for a reason that is not the consequences gate (a question to the user, a failed gate).
    Parked { id: i64, pack: i64 },
}

impl JoinRefusal {
    /// The refusal in words; `code` writes a card (`MOE-1099`).
    pub fn text(&self, code: impl Fn(i64) -> String) -> String {
        let (id, pack, why) = match *self {
            Self::InOtherBundle { id, other } => return format!("card {} is already in bundle {}; take it out of that one first", code(id), code(other)),
            Self::OtherProject { id, pack } => (id, pack, "it is in another project"),
            Self::IsBundle { id, pack } => (id, pack, "it is a bundle itself"),
            Self::AlreadyMember { id, pack } => (id, pack, "it is already a member"),
            Self::NotFree { id, pack } => (id, pack, "only cards in the inbox with no worker join a bundle"),
            Self::Parked { id, pack } => (id, pack, "it waits in needs_you for something other than the consequences gate (a question to the user or a failed gate); answer it or move it to the inbox first"),
        };
        format!("card {} cannot join bundle {}: {why}", code(id), code(pack))
    }
}

/// Why `card` cannot join bundle `pack` (of `project`) now; `None` when it can.
pub fn join_check<C: Packed>(card: &C, project: &str, pack: i64) -> Option<JoinRefusal> {
    join_check_gated(card, project, pack, false)
}

/// [`join_check`] that also lets in a card in `needs_you` with no worker when `gate_parked`: the consequences gate is what holds it there
/// (card #865). The caller proves that; any other `needs_you` card is refused with [`JoinRefusal::Parked`].
pub fn join_check_gated<C: Packed>(card: &C, project: &str, pack: i64, gate_parked: bool) -> Option<JoinRefusal> {
    let id = card.id();
    if card.project() != project {
        Some(JoinRefusal::OtherProject { id, pack })
    } else if card.is_bundle() {
        Some(JoinRefusal::IsBundle { id, pack })
    } else if let Some(other) = card.pack_id().filter(|p| *p != pack) {
        Some(JoinRefusal::InOtherBundle { id, other })
    } else if card.pack_id() == Some(pack) {
        Some(JoinRefusal::AlreadyMember { id, pack })
    } else if card.lane() == "needs_you" && !card.held() {
        (!gate_parked).then_some(JoinRefusal::Parked { id, pack })
    } else if card.lane() != "inbox" || card.held() {
        Some(JoinRefusal::NotFree { id, pack })
    } else {
        None
    }
}

/// [`join_check`] as the text the MCP and the database give.
pub fn join_refusal<C: Packed>(card: &C, project: &str, pack: i64) -> Option<String> {
    join_check(card, project, pack).map(|r| r.text(|id| crate::code::write(None, id)))
}

/// The members of bundle `pack`, in the order of `cards`.
pub fn members_of<C: Packed>(cards: &[C], pack: i64) -> Vec<&C> {
    cards.iter().filter(|c| c.pack_id() == Some(pack)).collect()
}

/// The ids of the bundles among `cards`.
pub fn bundle_ids<C: Packed>(cards: &[C]) -> HashSet<i64> {
    cards.iter().filter(|c| c.is_bundle()).map(Packed::id).collect()
}

/// The card is drawn inside its bundle's card, not in a lane: it has a bundle and that bundle is one of `drawn`. A member whose bundle is
/// not drawn stays in its lane, so hiding members never loses a card.
pub fn is_hidden_member<C: Packed, S: std::hash::BuildHasher>(card: &C, drawn: &HashSet<i64, S>) -> bool {
    card.pack_id().is_some_and(|p| drawn.contains(&p))
}

/// What a member shows inside its bundle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberState {
    /// Not done yet: it waits for the bundle's worker.
    Todo,
    /// Done with the bundle.
    Done,
    /// The bundle landed without it: it is in the inbox again.
    Back,
}

impl MemberState {
    pub fn code(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Done => "done",
            Self::Back => "back",
        }
    }
}

/// A member's state, given its lane and its bundle's.
pub fn member_state(member_lane: &str, pack_lane: &str) -> MemberState {
    if member_lane == "done" {
        MemberState::Done
    } else if pack_lane == "done" {
        MemberState::Back
    } else {
        MemberState::Todo
    }
}

/// The title a bundle made from the board gets: the first card's, with how many more joined.
pub fn default_bundle_title(i: &I18n, titles: &[&str]) -> String {
    let first = titles.first().copied().unwrap_or_default();
    let title = i.ta("bundle-default-title", &[("first", first.into())]);
    match titles.len() {
        0 | 1 => title,
        n => i.ta("bundle-default-more", &[("title", title.into()), ("n", (n - 1).into())]),
    }
}

/// How many of the members are done.
pub fn done_count<C: Packed>(members: &[&C]) -> usize {
    members.iter().filter(|m| m.lane() == "done").count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct C {
        id: i64,
        project: &'static str,
        lane: &'static str,
        held: bool,
        bundle: bool,
        pack: Option<i64>,
    }

    impl Packed for C {
        fn id(&self) -> i64 {
            self.id
        }
        fn project(&self) -> &str {
            self.project
        }
        fn lane(&self) -> &str {
            self.lane
        }
        fn held(&self) -> bool {
            self.held
        }
        fn is_bundle(&self) -> bool {
            self.bundle
        }
        fn pack_id(&self) -> Option<i64> {
            self.pack
        }
    }

    fn c(id: i64) -> C {
        C { id, project: "p", lane: "inbox", ..C::default() }
    }

    #[test]
    fn who_may_join() {
        assert_eq!(join_refusal(&c(1), "p", 9), None);
        assert!(join_refusal(&C { project: "q", ..c(1) }, "p", 9).unwrap().contains("another project"));
        assert!(join_refusal(&C { bundle: true, ..c(1) }, "p", 9).unwrap().contains("bundle itself"));
        assert!(join_refusal(&C { pack: Some(9), ..c(1) }, "p", 9).unwrap().contains("already a member"));
        assert!(join_refusal(&C { pack: Some(8), ..c(1) }, "p", 9).unwrap().contains("already in bundle #8"));
        assert!(join_refusal(&C { lane: "building", ..c(1) }, "p", 9).unwrap().contains("inbox with no worker"));
        assert!(join_refusal(&C { held: true, ..c(1) }, "p", 9).unwrap().contains("inbox with no worker"));
        // Card #865: needs_you with no worker joins only when the gate is what holds it.
        let parked = C { lane: "needs_you", ..c(1) };
        assert_eq!(join_check_gated(&parked, "p", 9, true), None);
        assert_eq!(join_check_gated(&parked, "p", 9, false), Some(JoinRefusal::Parked { id: 1, pack: 9 }));
        assert_eq!(join_check(&parked, "p", 9), Some(JoinRefusal::Parked { id: 1, pack: 9 }));
        assert!(join_check_gated(&C { held: true, ..parked }, "p", 9, true).is_some(), "a worker holds it: refused even when the gate parked it");
    }

    #[test]
    fn members_are_the_cards_with_the_pack_id_and_hide_only_under_a_drawn_bundle() {
        let all = [C { bundle: true, ..c(1) }, C { pack: Some(1), ..c(2) }, C { pack: Some(1), lane: "done", ..c(3) }, c(4), C { pack: Some(77), ..c(5) }];
        assert_eq!(members_of(&all, 1).iter().map(|m| m.id).collect::<Vec<_>>(), [2, 3]);
        let drawn = bundle_ids(&all);
        let hidden: Vec<i64> = all.iter().filter(|x| is_hidden_member(*x, &drawn)).map(|x| x.id).collect();
        assert_eq!(hidden, [2, 3], "a member of a bundle that is not on the board stays in its lane");
        assert_eq!(done_count(&members_of(&all, 1)), 1);
    }

    #[test]
    fn a_member_is_todo_done_or_back_in_the_inbox() {
        assert_eq!(member_state("inbox", "building"), MemberState::Todo);
        assert_eq!(member_state("done", "done"), MemberState::Done);
        assert_eq!(member_state("inbox", "done"), MemberState::Back);
        assert_eq!(MemberState::Back.code(), "back");
    }
}
