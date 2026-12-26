//! The one surface of what floats over the conversation (ADR 0176): it blurs what passes under it, or is solid. Which one it is travels in the
//! [`Kit`], so the parts of the box take no argument for it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Mutex, PoisonError};

use rune::{BackdropBlur, Color, ColorMatrix, El, el, row};
use rune_kit::{Kit, KitExt, PopupBackdrop, legible_on_all, over};

use crate::values::{ASK_H, BAR_GAP, GLYPH_LG, LINE, RAD_LG, SP_1, chat_look, roles};
use crate::{lens, motion};

const BLUR: f32 = 14.0;
/// How much of the conversation's own colour covers what is blurred. The words on it are held to 4.5:1 with the worst that can pass under it
/// ([`on_glass`]), so with less of it they all end up as strong as each other.
const FROSTED_FILL: f32 = 0.82;
/// The same for a menu.
const MENU_FILL: f32 = 0.9;
/// The same for a toolbar, whose words are few and large.
const TOOLBAR_FILL: f32 = 0.88;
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

/// The same for the box, which in some styles of the chat has a colour of its own.
fn frosted_box(k: &Kit) -> Color {
    let own = chat_look(k).composer_fill;
    own.map_or(frosted(k), |fill| fill.alpha(FROSTED_FILL))
}

/// The surfaces with the worst for the words under them: white in the dark theme, black in the light one; and the same under a part that is lit.
fn worst(k: &Kit) -> [Color; 4] {
    let under = Color::srgb(if k.dark { 0xffffff } else { 0x000000 });
    let (plain, own) = (over(frosted(k), under), over(frosted_box(k), under));
    [plain, over(k.c.hover, plain), own, over(k.c.hover, own)]
}

/// The kits of [`on_glass`] by the colours they come from, one for each theme and style of the chat: finding them takes milliseconds, and a
/// scroll asks for them in every frame.
static HELD: Mutex<Vec<(u64, Kit)>> = Mutex::new(Vec::new());

fn colours_of(k: &Kit) -> u64 {
    let mut all = DefaultHasher::new();
    (k.dark, k.c, chat_look(k).composer_fill).hash(&mut all);
    all.finish()
}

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

/// The surface of what floats over a page. It travels in the kit of the window, for each page to make its bar of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Over(pub Glass);

impl KitExt for Over {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

/// The kit of a bar over a page.
pub fn over_page(k: &Kit) -> Kit {
    on_glass(&floats(k, k.ext::<Over>().0))
}

/// The kit of what is drawn on the surface: its words are readable whatever passes under it, and the menus and lists it opens are of the same
/// surface.
pub fn on_glass(k: &Kit) -> Kit {
    let mut on = k.clone();
    if is_solid(k) {
        return on;
    }
    let from = colours_of(k);
    let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let at = all.iter().position(|(of, _)| *of == from);
    let at = at.unwrap_or_else(|| {
        all.push((from, held(k)));
        all.len() - 1
    });
    (on.c, on.roles) = (all[at].1.c, all[at].1.roles);
    drop(all);
    // A menu covers what is under it, so it has a tone of its own and lets little through: the inks above are for more than that.
    let menu = k.metrics.menu.and_then(|m| m.fill).unwrap_or(k.c.layer_01);
    on.metrics.popup_backdrop = Some(PopupBackdrop::tinted(BLUR, menu.alpha(MENU_FILL)));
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

/// [`surface`] for the box where a message is written, in the colour the style of the chat gives it.
pub(crate) fn box_surface(k: &Kit, e: El) -> El {
    match chat_look(k).composer_fill {
        Some(fill) if is_solid(k) => e.fill(fill),
        Some(_) => e.backdrop_blur(blur(k)).fill(frosted_box(k)),
        None => surface(k, e),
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

/// What passes under the bar of a page goes into the page's own colour on its way up, instead of being cut in the middle of a line by the pieces
/// of the bar.
pub fn edge(page: Color, bar: El) -> El {
    bar.gradient(page, page.alpha(0.0))
}

/// The page under what floats at its foot, `foot` over the edge: up to the middle of it, so that no slice of a line is seen below.
pub fn footed(k: &Kit, foot: f32) -> El {
    el().pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(foot + ASK_H / 2.0)
        .fill(k.c.bg_base)
}

/// What is pressed at the top of a page, together on one pill: the floating toolbar of Material 3 Expressive. The page passes under it.
pub fn toolbar(k: &Kit, key: &str, name: String, all: Vec<El>) -> El {
    let high = GLYPH_LG + SP_1;
    let look = row()
        .key(key.to_string())
        .role("toolbar")
        .label(name)
        .h(high)
        .px(SP_1 / 2.0)
        .gap(BAR_GAP)
        .items_center()
        .radius(high / 2.0)
        .children(all);
    let fill = roles(k).container_high;
    if is_solid(k) {
        look.fill(fill)
    } else {
        look.backdrop_blur(blur(k)).fill(fill.alpha(TOOLBAR_FILL))
    }
}

/// Something small that floats alone over the words, as the extended button of Material 3: solid and in a colour of its own, with an edge and
/// a shadow. On the glass it was taken for the words it covers (card MOE-1299).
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
        Glass::Frosted | Glass::Solid => {
            let own = base.fill(roles(k).primary_container);
            k.elevate(own, &k.elevation.floating)
                .border(LINE, k.c.border_strong)
        }
    };
    base.child(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::Moves;
    use crate::values::chat_kit;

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

    /// Its edge is told from the page, and its words from it, also with the pointer on them.
    #[test]
    fn what_floats_alone_is_not_taken_for_the_page() {
        for dark in [false, true] {
            let k = crate::kit(dark, Moves::default());
            let fill = roles(&k).primary_container;
            let edge = over(k.c.border_strong, fill);
            assert!(contrast(edge, k.c.bg_base) >= 3.0, "dark {dark}: the edge");
            for under in [fill, over(k.c.hover, fill)] {
                assert!(contrast(k.c.text_base, under) >= READABLE, "dark {dark}");
            }
        }
    }

    /// Whatever is under it (a picture, code, pale words) is between black and white, and a blur never leaves what it blurs.
    #[test]
    fn the_words_on_the_glass_are_readable_over_anything() {
        for (dark, style) in [
            (false, "claude"),
            (true, "claude"),
            (false, "antigravity"),
            (true, "antigravity"),
        ] {
            let k = chat_kit(&crate::kit(dark, Moves::default()), style);
            let k = floats(&k, Glass::Frosted);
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
                let mut lowest = f32::MAX;
                for under in [0x000000, 0x808080, 0xffffff].map(Color::srgb) {
                    for fill in [frosted(&k), frosted_box(&k)] {
                        let glass = over(fill, under);
                        let is = contrast(ink, glass).min(contrast(ink, over(c.hover, glass)));
                        lowest = lowest.min(is);
                    }
                }
                println!("{style}, dark {dark}, {name}: {lowest:.2}");
                assert!(
                    lowest >= READABLE,
                    "{style}, dark {dark}, {name}: {lowest:.2}"
                );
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
