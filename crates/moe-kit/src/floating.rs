//! The one surface of what floats over the conversation (ADR 0176): it blurs what passes under it, or is solid. Which one it is travels in the
//! [`Kit`], so the parts of the box take no argument for it.

use std::sync::OnceLock;

use rune::{BackdropBlur, Color, ColorMatrix, El, row};
use rune_kit::{Kit, KitExt, PopupBackdrop, legible_on_all, over};

use crate::values::{LINE, RAD_LG, SP_1};
use crate::{lens, motion};

const BLUR: f32 = 14.0;
/// How much of the conversation's own colour covers what is blurred. The words on it are held to 4.5:1 with the worst that can pass under it
/// ([`on_glass`]), so with less of it they all end up as strong as each other.
const FROSTED_FILL: f32 = 0.82;
/// How many times what is blurred is taken away from the conversation's own colour, so that it is seen through that much of the surface. It stops
/// at black and at white, which the words are readable over anyway.
const STRONGER: f32 = 3.0;
/// WCAG AA, for words of any size.
const READABLE: f32 = 4.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Glass {
    /// Bends what is behind it. Needs a graphics card, and is here only to be measured.
    Lens,
    /// Blurs it: the one in use, on every system.
    Frosted,
    /// Where nothing passes under it, and always when "Reduce transparency" is on.
    #[default]
    Solid,
}

impl Glass {
    /// Reduce transparency wins over everything: Rune applies it to the blur by itself, but neither to the fill nor to a custom effect.
    pub fn pick(self, reduced_transparency: bool) -> Self {
        if reduced_transparency {
            Glass::Solid
        } else {
            self
        }
    }
}

impl KitExt for Glass {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

/// The same kit, for what floats with this surface.
pub fn floats(k: &Kit, glass: Glass) -> Kit {
    let mut k = k.clone();
    k.set_ext(glass);
    k
}

fn is_solid(k: &Kit) -> bool {
    *k.ext::<Glass>() == Glass::Solid
}

fn blur(k: &Kit) -> BackdropBlur {
    let page = rune::theme::srgb_encode(k.c.bg_base.r);
    let (by, plus) = (STRONGER, page * (1.0 - STRONGER));
    BackdropBlur::new(BLUR).color_matrix(ColorMatrix::from_rows([
        [by, 0.0, 0.0, 0.0, plus],
        [0.0, by, 0.0, 0.0, plus],
        [0.0, 0.0, by, 0.0, plus],
        [0.0, 0.0, 0.0, 1.0, 0.0],
    ]))
}

fn frosted(k: &Kit) -> Color {
    k.c.bg_base.alpha(FROSTED_FILL)
}

/// The surface with the worst for the words under it: white in the dark theme, black in the light one; and the same under a part that is lit.
fn worst(k: &Kit) -> [Color; 2] {
    let under = Color::srgb(if k.dark { 0xffffff } else { 0x000000 });
    let plain = over(frosted(k), under);
    [plain, over(k.c.hover, plain)]
}

/// The colours of [`on_glass`], for the two themes: finding them takes milliseconds, and a scroll asks for them in every frame.
static HELD: [OnceLock<Kit>; 2] = [const { OnceLock::new() }; 2];

fn held(k: &Kit) -> Kit {
    let worst = worst(k);
    let mut on = k.legible_text_on(&worst);
    let c = &mut on.c;
    for ink in [
        &mut c.text_faint,
        &mut c.success.fg,
        &mut c.warning.fg,
        &mut c.danger.fg,
        &mut c.info.fg,
    ] {
        *ink = legible_on_all(*ink, &worst, READABLE);
    }
    on
}

/// The kit of what is drawn on the surface: its words are readable whatever passes under it, and the menus and lists it opens are of the same
/// surface.
pub fn on_glass(k: &Kit) -> Kit {
    let mut on = k.clone();
    if is_solid(k) {
        return on;
    }
    let held = HELD[usize::from(k.dark)].get_or_init(|| held(k));
    (on.c, on.roles) = (held.c, held.roles);
    on.metrics.popup_backdrop = Some(PopupBackdrop::tinted(BLUR, frosted(k)));
    on
}

/// Gives `e` the surface; its corners and its line are its own.
pub fn surface(k: &Kit, e: El) -> El {
    if is_solid(k) {
        e.fill(k.c.layer_01)
    } else {
        e.backdrop_blur(blur(k)).fill(frosted(k))
    }
}

/// The surface of a menu or a list a `rune-kit` part built with this kit: it takes the fill and the blur from the kit, but not the rest.
pub(crate) fn popup(k: &Kit, e: El) -> El {
    if k.metrics.popup_backdrop.is_some() {
        e.backdrop_blur(blur(k))
    } else {
        e
    }
}

/// Something small that floats alone.
pub fn floating(k: &Kit, content: El) -> El {
    let base = row()
        .radius(RAD_LG + SP_1)
        .padding(SP_1)
        .transition(motion::fade());
    let base = match *k.ext::<Glass>() {
        // Drawn by `lens::LensCompositor`; the fallback is what a renderer with no graphics card paints in its place.
        Glass::Lens => base
            .effect(lens::MARK)
            .effect_backdrop(true)
            .effect_applies_opacity(true)
            .effect_bleed(lens::BLEED)
            .effect_data([f32::from(u8::from(k.dark)), 0.0, 0.0, 0.0])
            .effect_fallback(k.c.layer_01)
            .effect_fallback_border(LINE, k.c.border_base),
        Glass::Frosted => surface(k, base).border(LINE, k.c.border_base),
        Glass::Solid => k.elevate(surface(k, base), &k.elevation.floating),
    };
    base.child(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::Moves;

    #[test]
    fn reduced_transparency_is_always_solid() {
        for glass in [Glass::Lens, Glass::Frosted, Glass::Solid] {
            assert_eq!(glass.pick(true), Glass::Solid);
            assert_eq!(glass.pick(false), glass);
        }
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Whatever is under it (a picture, code, pale words) is between black and white, and a blur never leaves what it blurs.
    #[test]
    fn the_words_on_the_glass_are_readable_over_anything() {
        for dark in [false, true] {
            let k = floats(&crate::kit(dark, Moves::default()), Glass::Frosted);
            let on = on_glass(&k);
            let c = &on.c;
            let inks = [
                ("text", c.text_base),
                ("muted", c.text_muted),
                ("faint", c.text_faint),
                ("accent", c.text_accent),
                ("success", c.success.fg),
                ("warning", c.warning.fg),
                ("danger", c.danger.fg),
            ];
            for (name, ink) in inks {
                for under in [0x000000, 0x808080, 0xffffff].map(Color::srgb) {
                    let glass = over(frosted(&k), under);
                    let is = contrast(ink, glass).min(contrast(ink, over(c.hover, glass)));
                    println!("dark {dark}, {name} over {under:?}: {is:.2}");
                    assert!(is >= READABLE, "dark {dark}, {name}: {is:.2}");
                }
            }
        }
    }

    #[test]
    fn solid_changes_no_colour() {
        let k = crate::kit(true, Moves::default());
        let on = on_glass(&k);
        assert_eq!(on.c.text_faint, k.c.text_faint);
        assert_eq!(on.metrics.popup_backdrop, None);
    }
}
