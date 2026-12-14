//! One vocabulary for "how is it going", everywhere (card #622): CI, checks, gates, watchers,
//! workers, plan steps. The same icon, colour and word for each state, so a glance reads the same
//! on every screen. Only presentation: callers keep their own state names and map them here.

use gpui::{AnyElement, ElementId, Hsla, IntoElement};

use crate::kit::icon;
use crate::theme::Pal;

/// The four things a thing in flight can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Working now. Drawn with the spinner, in a quiet colour: most rows are running most of the time.
    Running,
    /// Finished fine.
    Ok,
    /// Finished badly, or needs a fix.
    Failed,
    /// Not started, or blocked on something outside (a queue, a person, a check).
    Waiting,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Running, Status::Ok, Status::Failed, Status::Waiting];

    /// Icon and text colour. Every value passes WCAG AA (4.5:1) on the content, card and chrome
    /// surfaces in both modes; `status::tests` fails if the palette drifts.
    pub fn color(self, p: &Pal) -> Hsla {
        match self {
            Status::Running => p.muted,
            Status::Ok => p.green,
            Status::Failed => p.red,
            Status::Waiting => p.amber,
        }
    }

    /// Phosphor icon, or `None` for `Running`, which is the spinner (`spinner::ispinner`).
    pub fn icon(self) -> Option<&'static str> {
        match self {
            Status::Running => None,
            Status::Ok => Some(moe_core::ph!("check-circle")),
            Status::Failed => Some(moe_core::ph!("warning-circle")),
            Status::Waiting => Some(moe_core::ph!("clock")),
        }
    }

    /// Fluent key of the one word for this state.
    pub fn label_key(self) -> &'static str {
        match self {
            Status::Running => "status-running",
            Status::Ok => "status-ok",
            Status::Failed => "status-failed",
            Status::Waiting => "status-waiting",
        }
    }
}

/// WCAG 2.x contrast ratio of two opaque colours.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    fn lum(c: Hsla) -> f32 {
        let c = gpui::Rgba::from(c);
        let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The shared status glyph (card #622): the spinner while running, otherwise the state's icon, all in the state's colour.
pub fn status_icon(id: impl Into<ElementId>, size: f32, st: Status, p: &Pal) -> AnyElement {
    let color = st.color(p);
    match st.icon() {
        // The spinner takes raw pixels, the icons are zoomed: scale it so a row does not shift when it finishes.
        None => crate::spinner::ispinner(id, size * crate::theme::ZOOM, color).into_any_element(),
        Some(path) => icon(path, size, color).into_any_element(),
    }
}

/// Status icon of a subagent step: spinner while running, failure or done icon after.
pub fn step_status_icon(id: impl Into<ElementId>, size: f32, st: &moe_core::SubagentStep, p: &Pal) -> AnyElement {
    status_icon(id, size, if !st.done { Status::Running } else if st.failed { Status::Failed } else { Status::Ok }, p)
}

/// The colour of a board lane: its text, icons and chips.
pub fn lane_accent(lane: &str, p: &Pal) -> Hsla {
    match lane {
        "building" => p.acc,
        // Opaque: these colour text and icons, and a faded colour fails WCAG AA (card #622).
        "validating" => p.acc,
        "needs_you" => Status::Waiting.color(p),
        "ready" | "done" => Status::Ok.color(p),
        _ => p.subtle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_matches_the_wcag_reference() {
        let (black, white) = (gpui::black(), gpui::white());
        assert!((contrast(black, white) - 21.0).abs() < 0.01);
        assert!((contrast(white, white) - 1.0).abs() < 0.001);
    }

    #[test]
    fn every_state_has_a_distinct_look() {
        for (i, a) in Status::ALL.iter().enumerate() {
            for b in &Status::ALL[i + 1..] {
                assert_ne!(a.label_key(), b.label_key());
                assert!(a.icon() != b.icon(), "{a:?} and {b:?} share an icon");
            }
        }
    }

    /// WCAG AA, 4.5:1, for every state colour and the three text greys on every surface, light and dark.
    #[test]
    fn palette_passes_wcag_aa_in_light_and_dark() {
        let mut failures = vec![];
        for dark in [false, true] {
            let p = Pal::new(dark);
            for (surface_name, surface) in [("content", p.content), ("card", p.card), ("chrome", p.chrome)] {
                let mut inks: Vec<(String, Hsla)> = Status::ALL.iter().map(|s| (format!("{s:?}"), s.color(&p))).collect();
                inks.extend([("text".into(), p.text), ("muted".into(), p.muted), ("subtle".into(), p.subtle), ("acc".into(), p.acc)]);
                for (name, ink) in inks {
                    let ratio = contrast(ink, surface);
                    if ratio < 4.5 {
                        failures.push(format!("{name} on {surface_name} ({}): {ratio:.2}", if dark { "dark" } else { "light" }));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "below AA 4.5:1: {failures:#?}");
    }
}
