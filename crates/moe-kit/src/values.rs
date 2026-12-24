//! Today's colours, measures and letters (`crates/moe-ui/src/theme.rs`, `scale.rs` and `sidebar_measures.rs`), copied, not imported: this
//! crate must not bring the old interface along. A test here compares the numbers with those files while they exist.

use rune::{Color, PillStyle, Shadow, TextStyle};
use rune_kit::{
    BadgeMetrics, ButtonMetrics, BySize, DialogMetrics, FieldMetrics, IconButtonMetrics,
    KeybindMetrics, Kit, PopupRowMetrics, ProgressMetrics, SegmentedLook, SegmentedMetrics,
    StateColors, SwitchLook, SwitchMetrics, over,
};

use crate::icons;
use crate::motion::{Moves, colour_fast};

/// Today's design units are drawn 1.2 times larger; every measure below is already in points.
pub const ZOOM: f32 = 1.2;

const fn z(units: f32) -> f32 {
    units * ZOOM
}

pub const SP_1: f32 = z(4.0);
pub const SP_2: f32 = z(8.0);
pub const SP_3: f32 = z(12.0);
pub const SP_4: f32 = z(16.0);
pub const SP_5: f32 = z(24.0);
pub const SP_6: f32 = z(32.0);

pub const RAD_SM: f32 = z(6.0);
pub const RAD_ROW: f32 = z(7.0);
pub const RAD_BASE: f32 = z(8.0);
pub const RAD_MD: f32 = z(10.0);
pub const RAD_LG: f32 = z(14.0);

pub const ROW_LIST: f32 = z(32.0);
pub const ROW_MAIN: f32 = z(36.0);
/// A row of the sidebar's tree: lower than the others, because it is the list with the most rows.
pub const ROW_TREE: f32 = z(28.0);
/// A row with a title and a detail: their two lines and the space around them.
pub const ROW_TWO: f32 = LEAD_BASE + LEAD_SM + SP_2;
pub const ROW_GAP: f32 = z(2.2);

pub const TXT_SM: f32 = z(12.0);
pub const TXT_MD: f32 = z(13.0);
pub const TXT_BASE: f32 = z(14.0);
pub const TXT_TITLE: f32 = z(16.0);
pub const TXT_HEAD: f32 = z(20.0);

pub const LEAD_SM: f32 = z(18.0);
pub const LEAD_MD: f32 = z(20.0);
pub const LEAD_BASE: f32 = z(21.0);
pub const LEAD_TITLE: f32 = z(24.0);

pub const TAB_PAD: f32 = SP_3;
pub const TAB_GAP: f32 = z(2.0);

pub const GLYPH: f32 = z(16.0);
pub const GLYPH_MD: f32 = z(20.0);
pub const GLYPH_LG: f32 = z(28.0);
pub const DOT: f32 = z(8.0);
pub const LINE: f32 = 1.0;

pub const SIDEBAR_W: f32 = z(248.0);
/// What stays of the sidebar when it is hidden: its buttons, one under the other.
pub const RAIL_W: f32 = ROW_LIST + 2.0 * SP_1;
/// How much further in a row is than the one it is under.
pub const INDENT: f32 = SP_3;
/// The line that shows where a row that is dragged will go.
pub const DROP_LINE: f32 = z(2.0);
/// The summary of a row, beside it.
pub const SUMMARY_W: f32 = z(280.0);
/// The pointer rests this long on a row before its summary shows, and is this long away before it goes.
pub const REST: std::time::Duration = std::time::Duration::from_millis(450);
pub const REST_AWAY: std::time::Duration = std::time::Duration::from_millis(120);
pub const TALK_W: f32 = z(600.0);
/// Your message's bubble is at most this wide.
pub const BUBBLE_W: f32 = z(512.0);
/// A guess for a row not measured yet; Rune corrects it when the row is laid out.
pub const MESSAGE_H: f32 = z(60.0);
/// The strip kept free under a conversation, where the floating surface shows up without covering a word.
pub const FLOAT_STRIP: f32 = ROW_LIST + 2.0 * SP_1 + 2.0 * SP_2;
pub const DIALOG_W: f32 = z(400.0);
/// The search of commands and the help: a row fits its explanation. The search keeps its height while the list changes.
pub const PALETTE_W: f32 = z(520.0);
/// Part of one more row shows at its end, so it is seen that the list goes on.
pub const PALETTE_H: f32 = z(420.0);

pub const WINDOW: (f32, f32) = (1200.0, 800.0);
pub const WINDOW_MIN: (f32, f32) = (720.0, 480.0);

/// Today's palette (`Pal`), by its names there.
#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub chrome: Color,
    pub content: Color,
    pub card: Color,
    pub text: Color,
    pub muted: Color,
    pub subtle: Color,
    pub acc: Color,
    pub ink: Color,
    pub red: Color,
    pub amber: Color,
    pub green: Color,
    pub bubble: Color,
    pub button_ink: Color,
}

pub fn colours(dark: bool) -> Colours {
    let c = |d: u32, l: u32| Color::srgb(if dark { d } else { l });
    Colours {
        chrome: c(0x262626, 0xEBEBEB),
        content: c(0x191919, 0xFAFAFA),
        card: c(0x303030, 0xFFFFFF),
        text: c(0xF0F0F0, 0x1A1A1A),
        muted: c(0x9C9C9C, 0x5C5C5C),
        subtle: c(0x999999, 0x666666),
        acc: c(0x6AABF1, 0x2A62BC),
        ink: c(0xFFFFFF, 0x000000),
        red: c(0xF0827A, 0xB3362D),
        amber: c(0xF0A94A, 0x8A5A00),
        green: c(0x6CC47A, 0x2A753E),
        bubble: c(0x303030, 0xEDEDED),
        button_ink: c(0x10151C, 0xFFFFFF),
    }
}

/// The colours a project may have: the code of its cards is written in one. (dark, light)
const INKS: [(u32, u32); PROJECT_INKS] = [
    (0x8ABDF5, 0x2559AB),
    (0x7FD08C, 0x246338),
    (0xF0A94A, 0x7A4E00),
    (0xD3AFF6, 0x6B3FA8),
    (0xF5A5C8, 0xA12C67),
    (0x68CFCF, 0x0F6262),
    (0xF5A19A, 0xA32E25),
    (0xBCC965, 0x545C12),
];
pub const PROJECT_INKS: usize = 8;

/// The chip a card's code is drawn as in running text. `i` is one of [`PROJECT_INKS`].
pub fn code_pill(dark: bool, i: usize) -> PillStyle {
    let (d, l) = INKS[i % PROJECT_INKS];
    let ink = Color::srgb(if dark { d } else { l });
    PillStyle::new()
        .bg(ink.alpha(if dark { 0.16 } else { 0.12 }))
        .fg(ink)
        .radius(RAD_SM)
        .pad_x(SP_1)
}

/// `rune-kit`'s values, all replaced by ours.
pub fn kit(dark: bool, moves: Moves) -> Kit {
    let p = colours(dark);
    let a = |d: f32, l: f32| if dark { d } else { l };
    let border = p.ink.alpha(a(0.12, 0.16));
    // Today's border is a hint; around a button it is the only thing that says "button", so it keeps 3:1 with the surface (WCAG 1.4.11).
    let button_border = p.ink.alpha(a(0.40, 0.45));
    let shadow = Color::srgb(0x000000).alpha(a(0.36, 0.10));
    let fill = p.ink.alpha(a(0.10, 0.07));
    let raised = over(fill, p.content);
    let mut k = Kit::neutral(dark);

    let c = &mut k.c;
    (c.page, c.bg_base, c.bg_deep) = (p.content, p.content, p.chrome);
    // The third is see-through: a skeleton stands out on the sidebar as it does on the conversation.
    (c.layer_01, c.layer_02, c.layer_03) = (p.card, p.bubble, fill);
    c.layer_04 = over(p.ink.alpha(a(0.28, 0.30)), p.content);
    (c.bg_inverse, c.bg_contrast, c.bg_icon_button_contrast) = (p.text, p.acc, p.acc);
    (c.bg_button_neutral, c.bg_accent) = (raised, p.acc);
    // A flat button, as today's: no light on its upper half.
    c.submit_highlight = Color::TRANSPARENT;
    (c.submit_fg, c.submit_icon) = (p.button_ink, p.button_ink);
    (c.text_base, c.text_strong, c.std_text) = (p.text, p.text, p.text);
    (c.text_muted, c.text_weak, c.text_faint) = (p.muted, p.muted, p.subtle);
    (c.text_inverse, c.text_invert_strong) = (p.content, p.content);
    (c.text_contrast, c.text_accent) = (p.button_ink, p.acc);
    (c.icon_base, c.icon_muted, c.icon_faint) = (p.text, p.muted, p.subtle);
    (c.icon_inverse, c.icon_contrast, c.icon_accent) = (p.content, p.button_ink, p.acc);
    (c.icon_weaker, c.std_icon, c.std_icon_strong) = (p.muted, p.muted, p.text);
    c.std_icon_invert = p.content;
    (c.border_base, c.border_muted, c.border_strong) = (border, border, button_border);
    (c.border_weak, c.std_border, c.border_disabled) = (border, border, border);
    (c.border_hover, c.border_active, c.border_focus) = (button_border, p.acc, p.acc);
    c.hover = p.ink.alpha(a(0.08, 0.05));
    c.pressed = p.text.alpha(a(0.16, 0.09));
    (c.surface_base, c.surface_weak, c.surface_disabled) = (raised, raised, raised);
    (c.surface_raised, c.surface_raised_base, c.surface_float) = (p.card, p.card, p.text);
    (c.surface_hover, c.surface_raised_hover) = (c.hover, c.hover);
    let status = |s: Color| StateColors {
        bg: s.alpha(a(0.16, 0.12)),
        fg: s,
        border: s.alpha(a(0.40, 0.40)),
        icon: s,
    };
    (c.success, c.warning) = (status(p.green), status(p.amber));
    (c.danger, c.info) = (status(p.red), status(p.acc));

    let drop = Shadow {
        y: z(3.0),
        blur: z(12.0),
        color: shadow,
        ..Shadow::default()
    };
    let ring = |color| Shadow {
        spread: LINE,
        color,
        ..Shadow::default()
    };
    k.elevation.raised = vec![drop, ring(border)];
    k.elevation.floating = vec![drop, ring(border)];
    k.elevation.overlay = vec![drop, ring(border)];
    k.elevation.md = vec![drop, ring(border)];
    k.elevation.button_neutral = vec![ring(button_border)];
    k.elevation.button_contrast = vec![];

    let letter = |size: f32, lead: f32, weight: f32| TextStyle::new(size, weight).lh(lead);
    let (base, medium) = (
        letter(TXT_BASE, LEAD_BASE, 400.0),
        letter(TXT_BASE, LEAD_BASE, 500.0),
    );
    (k.ty.ui, k.ty.body, k.ty.ui_compact) = (base, base, letter(TXT_BASE, LEAD_SM, 400.0));
    (k.ty.ui_medium, k.ty.body_medium) = (medium, medium);
    (k.ty.text_small, k.ty.text_small_medium) = (
        letter(TXT_MD, LEAD_MD, 400.0),
        letter(TXT_MD, LEAD_MD, 500.0),
    );
    (k.ty.small, k.ty.text_xsmall) = (
        letter(TXT_SM, LEAD_SM, 400.0),
        letter(TXT_SM, LEAD_SM, 400.0),
    );
    (k.ty.small_medium, k.ty.text_xsmall_medium) = (
        letter(TXT_SM, LEAD_SM, 500.0),
        letter(TXT_SM, LEAD_SM, 500.0),
    );
    k.ty.mono = letter(TXT_MD, LEAD_MD, 400.0).mono();

    (k.radius.xs, k.radius.sm, k.radius.md) = (RAD_SM, RAD_SM, RAD_BASE);
    (k.radius.lg, k.radius.xl) = (RAD_MD, RAD_LG);
    k.glyph = icons::glyphs();
    k.segments_fit_labels = true;

    k.motion.control = moves.fast();
    k.motion.overlay = moves.base();
    k.motion.disclosure = moves.base();
    let quick = (colour_fast().into(), colour_fast().into());
    k.motion.hover = Some(quick);

    // One size of each control, whatever size a `rune-kit` part asks for.
    let m = &mut k.metrics;
    m.button = Some(every(ButtonMetrics {
        height: ROW_LIST,
        padding_x: SP_3,
        radius: RAD_LG,
        icon: GLYPH,
    }));
    m.icon_button = Some(every(IconButtonMetrics {
        size: ROW_LIST,
        radius: RAD_LG,
        icon: GLYPH,
    }));
    m.switch = Some(every(SwitchMetrics {
        track_width: z(36.0),
        track_height: z(20.0),
        knob_width: z(16.0),
        knob_height: z(16.0),
        inset: z(2.0),
    }));
    m.switch_look = Some(SwitchLook {
        sheen: false,
        knob_depth: false,
        track_border: 0.0,
        track_border_off: border,
        track_border_on: border,
    });
    m.field = Some(FieldMetrics {
        height: ROW_LIST,
        large_height: ROW_MAIN,
        padding_x: SP_3,
        radius: RAD_BASE,
        focus_width: 2.0,
        focus_offset: 0.0,
    });
    m.segmented = Some(SegmentedMetrics {
        height: ROW_LIST,
        padding_x: TAB_PAD,
        radius: RAD_MD,
        inset: TAB_GAP,
        gap: TAB_GAP,
    });
    m.segmented_look = Some(SegmentedLook {
        track_fill: fill,
        track_border_width: 0.0,
        track_border_color: border,
        indicator_fill: if dark { p.text.alpha(0.20) } else { p.card },
        indicator_border_width: 0.0,
        indicator_border_color: border,
        active_ink: p.text,
        inactive_ink: p.muted,
        flat: true,
    });
    m.progress = Some(ProgressMetrics {
        height: z(4.0),
        border_width: 0.0,
        track_radius: z(2.0),
        fill_radius: z(2.0),
    });
    m.badge = Some(BadgeMetrics {
        height: z(20.0),
        padding_x: SP_2,
        radius: z(10.0),
        border_width: 0.0,
    });
    m.dialog = Some(DialogMetrics {
        radius: RAD_LG,
        padding: SP_4,
        title: Some(letter(TXT_TITLE, LEAD_TITLE, 600.0)),
        fill: Some(p.card),
        border_width: LINE,
        border_color: Some(border),
        close_button_size: None,
    });
    m.popup_row = Some(PopupRowMetrics {
        height: ROW_LIST,
        radius: RAD_SM,
        selected_fill: None,
    });
    m.keybind = Some(KeybindMetrics {
        height: LEAD_SM,
        padding_x: SP_1,
        radius: RAD_SM / 2.0,
        border_width: 0.0,
        border_color: border,
        label: letter(TXT_SM, LEAD_SM, 500.0),
        fill: None,
        text_color: None,
    });
    k.set_ext(moves);
    k
}

fn every<T: Copy>(m: T) -> BySize<T> {
    BySize {
        mini: m,
        small: m,
        regular: m,
        large: m,
        extra_large: m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(file: &str) -> Option<String> {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../moe-ui/src");
        std::fs::read_to_string(ui.join(file)).ok()
    }

    /// Goes away with the old interface; until then the two must not drift apart.
    #[test]
    fn the_numbers_are_the_ones_of_the_current_interface() {
        let (Some(theme), Some(scale)) = (old("theme.rs"), old("scale.rs")) else {
            return;
        };
        for tuple in [
            "(0x262626, 0x191919, 0x303030, 0xF0F0F0, 0x9C9C9C, 0x999999, 0x6AABF1, 0xFFFFFF)",
            "(0xEBEBEB, 0xFAFAFA, 0xFFFFFF, 0x1A1A1A, 0x5C5C5C, 0x666666, 0x2A62BC, 0x000000)",
            "if dark { 0xF0827A } else { 0xB3362D }",
            "if dark { 0xF0A94A } else { 0x8A5A00 }",
            "if dark { 0x6CC47A } else { 0x2A753E }",
            "if p.dark { 0x10151C } else { 0xFFFFFF }",
            "self.card } else { c(0xEDEDED)",
        ] {
            assert!(theme.contains(tuple), "theme.rs no longer has {tuple}");
        }
        for (name, points) in [
            ("SP_1", SP_1),
            ("SP_2", SP_2),
            ("SP_3", SP_3),
            ("SP_4", SP_4),
            ("SP_5", SP_5),
            ("SP_6", SP_6),
            ("RAD_SM", RAD_SM),
            ("RAD_MD", RAD_MD),
            ("RAD_LG", RAD_LG),
            ("ROW_LIST", ROW_LIST),
            ("ROW_MAIN", ROW_MAIN),
            ("TXT_SM", TXT_SM),
            ("TXT_MD", TXT_MD),
            ("TXT_BASE", TXT_BASE),
            ("TXT_TITLE", TXT_TITLE),
            ("TXT_HEAD", TXT_HEAD),
            ("LEAD_SM", LEAD_SM),
            ("LEAD_MD", LEAD_MD),
            ("LEAD_BASE", LEAD_BASE),
            ("LEAD_TITLE", LEAD_TITLE),
            ("GLYPH_MD", GLYPH_MD),
            ("GLYPH_LG", GLYPH_LG),
        ] {
            let start = format!("pub const {name}: f32 = ");
            let units: f32 = scale
                .lines()
                .find_map(|l| l.strip_prefix(&start)?.trim_end_matches(';').parse().ok())
                .unwrap_or_else(|| panic!("scale.rs has no {name}"));
            assert!((units * ZOOM - points).abs() < 0.001, "{name}: {points}");
        }
    }

    /// WCAG's contrast between two solid colours.
    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_cards_code_is_readable_on_its_chip_in_every_project_colour() {
        for dark in [false, true] {
            let k = kit(dark, Moves::default());
            // The conversation, and a person's bubble in it.
            for surface in [k.c.bg_base, k.c.layer_02] {
                for i in 0..PROJECT_INKS {
                    let pill = code_pill(dark, i);
                    let (ink, chip) = (pill.fg.unwrap(), over(pill.bg.unwrap(), surface));
                    let is = contrast(ink, chip);
                    assert!(is >= 4.5, "dark {dark}, colour {i}: {is}");
                }
            }
        }
    }

    #[test]
    fn words_a_buttons_edge_and_the_idle_dot_stand_out_in_both_themes() {
        for dark in [false, true] {
            let k = kit(dark, Moves::default());
            for surface in [k.c.bg_base, k.c.bg_deep, k.c.layer_01] {
                for ink in [
                    k.c.text_base,
                    k.c.text_muted,
                    k.c.text_faint,
                    k.c.text_accent,
                    k.c.danger.fg,
                    k.c.warning.fg,
                    k.c.success.fg,
                ] {
                    assert!(contrast(ink, surface) >= 4.5, "dark {dark}: {ink:?}");
                }
            }
            for surface in [k.c.bg_base, k.c.bg_deep] {
                let edge = over(k.elevation.button_neutral[0].color, surface);
                assert!(contrast(edge, surface) >= 3.0, "dark {dark}: the edge");
                assert!(contrast(k.c.icon_muted, surface) >= 3.0, "the idle dot");
                let bar = over(k.c.layer_03, surface);
                assert!(contrast(bar, surface) >= 1.1, "dark {dark}: the skeleton");
            }
            assert!(contrast(k.c.text_base, k.c.bg_button_neutral) >= 4.5);
            assert!(contrast(k.c.submit_fg, k.c.bg_accent) >= 4.5);
        }
    }
}
