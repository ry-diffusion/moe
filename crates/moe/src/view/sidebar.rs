//! The sidebar: drawn by `moe_ui::sidebar` (card #683); what stays here is the lane badge of a card (it uses the board's colours) and the call.

use gpui::{AnyElement, Context, IntoElement, div, prelude::*};
use gpui::component::h_flex;

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, TXT_SM};
use super::icon;

impl Moe {
    pub(super) fn sidebar(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        self.ui.sidebar(self, p, cx)
    }

    /// The card-state badge of a worker or reviewer row: the board's lane label and colour.
    pub(crate) fn badge_for_card(&self, card_id: i64, role: &str, p: &Pal) -> Option<AnyElement> {
        use moe_ui::card_badge::{Badge, badge_kind};
        let (lane_code, back, reviewing, integrating) = self.card_badge_state(card_id)?;
        let kind = badge_kind(role, &lane_code, back, integrating, reviewing)?;
        let lane = |l: &str| (self.i18n.t(&format!("lane-{l}")), crate::board_view::lane_accent(l, p));
        let (ic, (label, color)) = match kind {
            Badge::Building => (ph!("wrench"), lane("building")),
            Badge::Validating => (ph!("list-checks"), lane("validating")),
            Badge::Review => (ph!("shield"), (self.i18n.t("badge-review"), crate::board_view::lane_accent("validating", p))),
            Badge::Ready => (moe_ui::status::Status::Ok.icon().unwrap_or_default(), lane("ready")),
            Badge::NeedsYou => (ph!("chat-circle"), lane("needs_you")),
            Badge::Integrating => (ph!("git-merge"), (self.i18n.t("badge-integrating"), crate::board_view::lane_accent("ready", p))),
            Badge::Failed => (moe_ui::status::Status::Failed.icon().unwrap_or_default(), (self.i18n.t("badge-failed"), moe_ui::status::Status::Failed.color(p))),
        };
        // Icon-sized rows; the hover card carries the full lane label. Review keeps its word.
        Some(
            h_flex()
                .flex_none()
                .gap(z(SP_1))
                .child(icon(ic, 12., color))
                .when(kind == Badge::Review, |d| d.child(div().text_size(z(TXT_SM)).text_color(color).child(label)))
                .into_any_element(),
        )
    }

}
