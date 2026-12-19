//! The sidebar's reference measures (card #709), in one file so the look reverts by editing only this one.
//!
//! Every length here is a design unit: [`crate::theme::z`] multiplies it by the workspace zoom. The "reference" numbers
//! are in logical points, measured from a window of the reference app (see `docs/design/reference-measures.md`); each
//! constant says which reference number it answers. Anything that could not be confirmed is marked "unverified".

use gpui::Hsla;

use crate::theme::{Pal, ZOOM};

/// Reference: a sidebar row is 38 points tall. At zoom 1.2 that is 31.7 units; the scale's list row (32) is the nearest step.
pub const REF_ROW_H: f32 = 38.;
/// Reference: rows are laid out 41 points apart (pitch), so 3 points separate two rows. In units: 2.2 (2.64 points).
pub const ITEM_GAP: f32 = 2.2;
/// Reference: the corner radius of a selected row is 8 points (about 7 units).
pub const ITEM_RADIUS: f32 = 7.;
/// Reference: the selected row sits 10 points from each edge of the column (8 units is 9.6 points).
pub const REF_INSET_X: f32 = 10.;
/// Reference: the divider between the sidebar and the chat is 1 point wide.
pub const REF_DIVIDER: f32 = 1.;
/// Reference: the sidebar was 358 points wide on the measured window. UNVERIFIED as a default: the app lets the user drag it.
/// Moe keeps its own fixed width; this is here for the doc and its test, not applied.
pub const REF_WIDTH: f32 = 358.;
/// Reference: the account footer is 54 points tall, with a 1-point rule on top. Not applied (Moe's footer holds two rows).
pub const REF_FOOTER_H: f32 = 54.;
/// Reference: the title bar is 54 points tall. Not applied here: it belongs to the chrome.
pub const REF_BAR_H: f32 = 54.;

/// Card #735: a project row's icon is 16 points (13.4 units is 16.1 points); the list was drawing it at 24.
pub const PROJECT_ICON: f32 = 13.4;
/// Card #735: a section header ("Pinned", a group's name) is a quiet line, shorter than a row: 24 units, 28.8 points.
pub const SECTION_H: f32 = 24.;

/// Reference: the selected row is the text colour at 16% over the sidebar in the dark theme. Unverified in the light theme:
/// 9% is our estimate, kept so the light selection stays softer than the dark one.
pub fn selected_alpha(dark: bool) -> f32 {
    if dark { 0.16 } else { 0.09 }
}

/// The selected row's fill: the warm text ink at the reference opacity, neutral to the accent so the row reads as "lighter",
/// not "tinted".
pub fn selected_fill(p: Pal) -> Hsla {
    p.text.opacity(selected_alpha(p.dark))
}

/// Points a unit measure takes on screen.
pub fn points(units: f32) -> f32 {
    units * ZOOM
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::{ROW_LIST, SP_2};

    #[test]
    fn the_row_is_as_tall_as_the_reference_and_the_pitch_matches() {
        assert!((points(ROW_LIST) - REF_ROW_H).abs() <= 1., "row {} vs {}", points(ROW_LIST), REF_ROW_H);
        let pitch = points(ROW_LIST + ITEM_GAP);
        assert!((pitch - 41.).abs() <= 1., "pitch {pitch}");
    }

    #[test]
    fn the_project_icon_is_16_points_and_a_section_header_is_shorter_than_a_row() {
        assert!((points(PROJECT_ICON) - 16.).abs() <= 0.5, "icon {}", points(PROJECT_ICON));
        const { assert!(SECTION_H < ROW_LIST) };
    }

    #[test]
    fn the_paddings_and_radius_match_the_reference() {
        assert!((points(SP_2) - REF_INSET_X).abs() <= 1., "inset {}", points(SP_2));
        assert!((points(ITEM_RADIUS) - 8.).abs() <= 1., "radius {}", points(ITEM_RADIUS));
    }

    #[test]
    fn the_selection_is_lighter_than_the_sidebar_in_both_themes() {
        for dark in [false, true] {
            let p = Pal::new(dark);
            let s = selected_fill(p);
            assert!((s.a - selected_alpha(dark)).abs() < 1e-3, "dark={dark}: the fill carries the reference alpha");
            assert!(s.a > p.hover.a, "dark={dark}: a selected row is stronger than a hovered one");
            assert!(selected_alpha(true) > selected_alpha(false), "the dark selection is the verified one and the stronger");
        }
    }

    #[test]
    fn the_reference_width_is_not_the_applied_width() {
        assert!(points(crate::sidebar::SIDEBAR_W) < REF_WIDTH, "the width is documented as unverified and stays Moe's own");
        assert_eq!(REF_FOOTER_H, REF_BAR_H, "the reference footer and title bar are the same height");
        assert_eq!(points(REF_DIVIDER), REF_DIVIDER * ZOOM);
    }
}
