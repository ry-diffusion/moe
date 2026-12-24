//! The one floating surface. It is solid; when glass is asked for (only to measure it, for now) it is the plan's lens or its frosted fallback.

use rune::{El, row};
use rune_kit::Kit;

use crate::values::{LINE, RAD_LG, SP_1};
use crate::{lens, motion};

const BLUR: f32 = 14.0;
/// How much of the surface's own colour covers the frosted content.
const FROSTED_FILL: f32 = 0.72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glass {
    /// Bends what is behind it. Needs a graphics card.
    Lens,
    /// Only blurs it: Linux, Windows, the browser and weak machines.
    Frosted,
    /// The default, and always when "Reduce transparency" is on.
    Solid,
}

impl Glass {
    /// Reduce transparency wins over everything: Rune applies it to the blur by itself, but not to a custom effect.
    pub fn pick(reduced_transparency: bool, asked: bool, macos: bool) -> Self {
        match (asked && !reduced_transparency, macos) {
            (false, _) => Glass::Solid,
            (true, true) => Glass::Lens,
            (true, false) => Glass::Frosted,
        }
    }
}

pub fn floating(k: &Kit, glass: Glass, content: El) -> El {
    let solid = k.c.layer_01;
    let base = row()
        .radius(RAD_LG + SP_1)
        .padding(SP_1)
        .transition(motion::fade());
    let surface = match glass {
        // Drawn by `lens::LensCompositor`; the fallback is what a renderer with no graphics card paints in its place.
        Glass::Lens => base
            .effect(lens::MARK)
            .effect_backdrop(true)
            .effect_applies_opacity(true)
            .effect_bleed(lens::BLEED)
            .effect_data([f32::from(u8::from(k.dark)), 0.0, 0.0, 0.0])
            .effect_fallback(solid)
            .effect_fallback_border(LINE, k.c.border_base),
        Glass::Frosted => base
            .backdrop_blur(BLUR)
            .fill(solid.alpha(FROSTED_FILL))
            .border(LINE, k.c.border_base),
        Glass::Solid => k.elevate(base.fill(solid), &k.elevation.floating),
    };
    surface.child(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_only_when_asked_for_and_never_with_reduced_transparency() {
        assert_eq!(Glass::pick(false, false, true), Glass::Solid);
        assert_eq!(Glass::pick(true, true, true), Glass::Solid);
        assert_eq!(Glass::pick(false, true, true), Glass::Lens);
        assert_eq!(Glass::pick(false, true, false), Glass::Frosted);
    }
}
