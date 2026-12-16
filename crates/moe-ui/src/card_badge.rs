//! The card state a worker or reviewer session row shows in the sidebar.

/// What a row's badge says; the labels and colours are the board's (lane) ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Building,
    Validating,
    Review,
    Ready,
    NeedsYou,
    Integrating,
    /// Back in building after failed gates, a failed integration or a review.
    Failed,
}

/// Card + session state → badge. `sent_back`: see `moe_host::host::sent_back`; `reviewing`: a reviewer
/// session is open on the card.
pub fn badge_kind(role: &str, lane: &str, sent_back: bool, integrating: bool, reviewing: bool) -> Option<Badge> {
    if role == "reviewer" {
        return Some(Badge::Review);
    }
    if role != "worker" {
        return None;
    }
    Some(match lane {
        "building" if sent_back => Badge::Failed,
        "building" => Badge::Building,
        "validating" if reviewing => Badge::Review,
        "validating" => Badge::Validating,
        "needs_you" => Badge::NeedsYou,
        "ready" if integrating => Badge::Integrating,
        "ready" => Badge::Ready,
        _ => return None,
    })
}

/// The badge of a worker or reviewer row: an icon, and the word "Review" for a review. `None` when the row has none.
pub fn badge_element(reads: &impl crate::shell::ShellReads, card_id: i64, role: &str, p: &crate::theme::Pal) -> Option<gpui::AnyElement> {
    use gpui::{IntoElement as _, div, prelude::*};
    use gpui::component::h_flex;
    use moe_core::ph;

    use crate::scale::{SP_1, TXT_SM};
    use crate::status::{Status, lane_accent};
    use crate::theme::z;

    let (lane_code, back, reviewing, integrating) = reads.card_badge_state(card_id)?;
    let kind = badge_kind(role, &lane_code, back, integrating, reviewing)?;
    let i = reads.i18n();
    let lane = |l: &str| (i.t(&format!("lane-{l}")), lane_accent(l, p));
    let (ic, (label, color)) = match kind {
        Badge::Building => (ph!("wrench"), lane("building")),
        Badge::Validating => (ph!("list-checks"), lane("validating")),
        Badge::Review => (ph!("shield"), (i.t("badge-review"), lane_accent("validating", p))),
        Badge::Ready => (Status::Ok.icon().unwrap_or_default(), lane("ready")),
        Badge::NeedsYou => (ph!("chat-circle"), lane("needs_you")),
        Badge::Integrating => (ph!("git-merge"), (i.t("badge-integrating"), lane_accent("ready", p))),
        Badge::Failed => (Status::Failed.icon().unwrap_or_default(), (i.t("badge-failed"), Status::Failed.color(p))),
    };
    // Icon-sized rows; the hover card carries the full lane label. Review keeps its word.
    Some(
        h_flex()
            .flex_none()
            .gap(z(SP_1))
            .child(crate::kit::icon(ic, 12., color))
            .when(kind == Badge::Review, |d| d.child(div().text_size(z(TXT_SM)).text_color(color).child(label)))
            .into_any_element(),
    )
}

/// The card a session works on: its own card id, else the number its title starts with (`#123 ...`).
pub fn leading_card_id(s: &dyn moe_proto::SessionRead) -> Option<i64> {
    if let Some(id) = s.card_id() {
        return Some(id);
    }
    let rest = s.display_title().trim_start().strip_prefix('#')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { None } else { digits.parse().ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_follows_the_lane() {
        let k = |lane, sb, integ, rev| badge_kind("worker", lane, sb, integ, rev);
        assert_eq!(k("building", false, false, false), Some(Badge::Building));
        assert_eq!(k("building", true, false, false), Some(Badge::Failed));
        assert_eq!(k("validating", false, false, false), Some(Badge::Validating));
        assert_eq!(k("validating", false, false, true), Some(Badge::Review));
        assert_eq!(k("needs_you", false, false, false), Some(Badge::NeedsYou));
        assert_eq!(k("ready", false, false, false), Some(Badge::Ready));
        assert_eq!(k("ready", false, true, false), Some(Badge::Integrating));
        assert_eq!(k("done", false, false, false), None);
        assert_eq!(k("inbox", false, false, false), None);
    }

    #[test]
    fn reviewer_is_always_review_and_chats_have_none() {
        assert_eq!(badge_kind("reviewer", "done", false, false, false), Some(Badge::Review));
        assert_eq!(badge_kind("chat", "building", false, false, false), None);
    }
}

