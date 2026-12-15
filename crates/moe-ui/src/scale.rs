//! The one scale of space, radius, height and type for the whole UI (card #642).
//!
//! Every length drawn through [`crate::theme::z`] is a name from here, not a loose number: `z(SP_2)`, `z(RAD_MD)`, `z(ROW_LIST)`.
//! The values are design units; `z` applies the workspace zoom on top, so the scale moves as one. The test
//! `crates/moe/tests/scale_642.rs` fails when a `z(<number>)` outside the scale shows up in the UI files.
//!
//! The base is comfortable: Sonoma, Claude and Linear sit here, neither tight nor inflated.

/// Space: gaps and paddings. 4 · 8 · 12 · 16 · 24 · 32.
pub const SP_1: f32 = 4.;
pub const SP_2: f32 = 8.;
pub const SP_3: f32 = 12.;
pub const SP_4: f32 = 16.;
pub const SP_5: f32 = 24.;
pub const SP_6: f32 = 32.;

/// Radius: small (chips, rows), medium (cards, menus), large (popovers, dialogs). 6 · 10 · 14.
pub const RAD_SM: f32 = 6.;
pub const RAD_MD: f32 = 10.;
pub const RAD_LG: f32 = 14.;

/// Height of a clickable row: a list row (conversation, menu item, @ and / entry) and a main item (project, tab, primary button).
pub const ROW_LIST: f32 = 32.;
pub const ROW_MAIN: f32 = 36.;

/// Text: small, medium and the base. 12 · 13 · 14.
pub const TXT_SM: f32 = 12.;
pub const TXT_MD: f32 = 13.;
pub const TXT_BASE: f32 = 14.;
/// Headings above the base (a title, a big number). Kept short on purpose: 16 · 20.
pub const TXT_TITLE: f32 = 16.;
pub const TXT_HEAD: f32 = 20.;

/// Line heights that go with the text sizes (about 1.5): small, medium, base, title.
pub const LEAD_SM: f32 = 18.;
pub const LEAD_MD: f32 = 20.;
/// 21, as Claude Desktop's answer prose (card #678). The face beside an answer is centred in a box this tall.
pub const LEAD_BASE: f32 = 21.;
pub const LEAD_TITLE: f32 = 24.;

/// The space between two chat rows: half an answer line (10.5), as Claude Desktop (card #678).
pub const ROW_GAP: f32 = LEAD_BASE / 2.;

/// Icons, avatars and dots between the space steps. 16 and 24 are `SP_4` and `SP_5`; these are the two in the gaps.
pub const GLYPH_MD: f32 = 20.;
pub const GLYPH_LG: f32 = 28.;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_small_and_ordered() {
        let space = [SP_1, SP_2, SP_3, SP_4, SP_5, SP_6];
        assert!(space.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(space, [4., 8., 12., 16., 24., 32.]);
        assert_eq!([RAD_SM, RAD_MD, RAD_LG], [6., 10., 14.]);
        assert_eq!([ROW_LIST, ROW_MAIN], [32., 36.]);
        assert_eq!([TXT_SM, TXT_MD, TXT_BASE], [12., 13., 14.]);
        assert_eq!(LEAD_BASE, 21.);
        assert_eq!(ROW_GAP * 2., LEAD_BASE, "the rhythm is half a line");
    }
}
