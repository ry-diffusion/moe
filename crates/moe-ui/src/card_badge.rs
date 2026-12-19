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

/// The model's short name for a chip (card #745): "claude-opus-5-5" → "Opus 5.5", "opus" → "Opus", "sonnet[1m]" → "Sonnet (1M)"; an id of another
/// engine (`gpt-5`) is shown as it is.
pub fn model_label(id: &str) -> String {
    let (base, ctx) = id.split_once('[').map_or((id, None), |(b, r)| (b, Some(r.trim_end_matches(']').to_uppercase())));
    let Some(base) = base.strip_prefix("claude-").or_else(|| matches!(base, "opus" | "sonnet" | "haiku" | "fable").then_some(base)) else { return id.to_string() };
    let mut parts = base.split('-');
    let family = parts.next().unwrap_or(base);
    let version: Vec<&str> = parts.take_while(|p| p.chars().all(|c| c.is_ascii_digit()) && p.len() <= 2).collect();
    let mut name = family.chars().next().map_or_default(|c| c.to_uppercase().collect::<String>() + &family[c.len_utf8()..]);
    if !version.is_empty() && family != "fable" {
        name = format!("{name} {}", version.join("."));
    }
    ctx.map_or(name.clone(), |c| format!("{name} ({c})"))
}

/// The small chip with the model a worker runs on, in the sidebar row; `None` while the session has no model of its own.
pub fn model_chip(model: Option<&str>, p: &crate::theme::Pal) -> Option<gpui::AnyElement> {
    use gpui::{IntoElement as _, div, prelude::*};

    use crate::scale::{SP_1, SP_2, TXT_SM};
    use crate::theme::z;

    let m = model.filter(|m| !m.is_empty())?;
    Some(div().flex_none().px(z(SP_2)).py(z(SP_1 / 2.)).rounded_full().bg(p.fill).text_size(z(TXT_SM)).text_color(p.subtle).child(model_label(m)).into_any_element())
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


#[cfg(test)]
mod model_label_tests {
    use super::model_label;

    #[test]
    fn a_model_id_becomes_its_short_name() {
        assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_label("opus"), "Opus");
        assert_eq!(model_label("sonnet[1m]"), "Sonnet (1M)");
        assert_eq!(model_label("claude-fable-5-2"), "Fable");
        assert_eq!(model_label("gpt-5"), "gpt-5");
    }
}
