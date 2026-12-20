//! The small drawing helpers every screen shares (card #659): a phosphor icon, a named element id, a stable per-row key. They used to sit in
//! the shell's `view` module; the screens that moved to `moe-ui` need them there.

use std::time::Duration;

use gpui::{Animation, AnimationExt as _, AnyElement, Div, ElementId, FontWeight, Hsla, IntoElement, Stateful, Styled as _, div, prelude::*, svg};

use crate::theme::{Pal, GLYPH_LG, RAD_SM, SP_1, SP_2, SP_4};

use crate::theme::z;

/// An icon (a path from `moe_core::ph!`) at `size` logical pixels, zoomed with the app's scale.
pub fn icon(path: &'static str, size: f32, color: Hsla) -> gpui::Svg {
    svg().path(path).size(z(size)).flex_none().text_color(color)
}

/// An element id from a name and a number.
pub fn eid(name: &'static str, n: u64) -> ElementId {
    ElementId::NamedInteger(name.into(), n)
}

/// Stable per-row key across sessions.
pub fn key(sid: u64, idx: usize) -> u64 {
    sid * 1_000_000 + idx as u64
}

pub fn secs_text(s: u64) -> String {
    if s >= 3600 { format!("{}h{:02}m", s / 3600, s / 60 % 60) } else if s >= 60 { format!("{}m{:02}s", s / 60, s % 60) } else { format!("{s}s") }
}

pub fn tokens_text(n: u64) -> String {
    if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else if n >= 1000 { format!("{:.1}k", n as f64 / 1e3) } else { n.to_string() }
}

pub fn thinking_glyph(id: ElementId, color: Hsla) -> impl IntoElement {
    div().w(z(SP_4)).flex().justify_center().text_color(color).font_weight(FontWeight::BOLD).with_animation(id, Animation::new(Duration::from_millis(GLYPH_CYCLE_MS)).repeat_synced().with_steps(GLYPH_FRAMES.len()), |el, v| el.child(glyph_frame(v)))
}

/// Steps in one cycle of the rotating "thinking" verbs (~44 min before the sequence repeats).
pub const VERB_STEPS: usize = 1024;

/// The live "thinking" word: a gerund from the whole list, a new one every 2.6 s, the same sequence for the same `seed` (a turn).
pub fn thinking_verb_label(id: ElementId, lang: moe_i18n::Lang, seed: u64, highlight: Hsla) -> AnyElement {
    div()
        .with_animation(id, verbs_animation(VERB_STEPS), move |el, v| {
            let n = ((v * VERB_STEPS as f32) as u64).min(VERB_STEPS as u64 - 1);
            el.child(crate::shimmer::ShimmerText::new(format!("{}…", lang.thinking_verb(seed, n))).id("working").highlight_color(highlight).duration(Duration::from_millis(moe_i18n::THINKING_VERB_MS)))
        })
        .into_any_element()
}

/// The rotating "thinking" verbs: one step per verb of a 2500 ms-per-verb (20 shimmer steps of the shared 125 ms grid, card #776) cycle (card #332).
pub fn verbs_animation(len: usize) -> Animation {
    Animation::new(Duration::from_millis(moe_i18n::THINKING_VERB_MS * len as u64)).repeat().with_steps(len)
}

pub const GLYPH_FRAMES: [&str; 10] = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];
pub const GLYPH_CYCLE_MS: u64 = 1250;

/// The glyph drawn at animation progress `v` (0..1).
pub fn glyph_frame(v: f32) -> &'static str {
    GLYPH_FRAMES[((v * GLYPH_FRAMES.len() as f32) as usize).min(GLYPH_FRAMES.len() - 1)]
}

/// Claude Desktop-sized ghost icon button (32px control, 20px md icon).
pub fn cds_icon_btn(
    id: impl Into<ElementId>,
    ic: &'static str,
    ic_size: f32,
    active: bool,
    enabled: bool,
    tip: String,
    p: Pal,
) -> Stateful<Div> {
    let fg = if !enabled {
        p.subtle.opacity(0.45)
    } else if active {
        p.text
    } else {
        p.muted
    };
    div()
        .id(id)
        .size(z(GLYPH_LG))
        .flex_none()
        .rounded(z(RAD_SM))
        .flex()
        .items_center()
        .justify_center()
        .when(active, |d| d.bg(p.fill))
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |st| st.bg(p.hover).text_color(p.text))
        })
        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .child(icon(ic, ic_size, fg))
}

/// A segmented switch's measures (card #732, reference measures): the track is 33.5 points tall with a 10-point radius, an
/// icon-only segment is 43 points wide and the pill under the selected one has a 9.5-point radius. In design units.
pub const SEG_H: f32 = 28.;
pub const SEG_ICON_W: f32 = 36.;
pub const SEG_RADIUS: f32 = 8.;

/// The track of a segmented switch: the segments go in as children.
pub fn seg_track(id: impl Into<ElementId>, p: Pal) -> Stateful<Div> {
    div().id(id).flex().flex_row().flex_none().items_center().h(z(SEG_H)).rounded(z(SEG_RADIUS)).bg(p.fill)
}

/// The fill of a segment over its track: the pill for the selected one, nothing for the others (card #740: the selected one must
/// read as selected in both themes; the track is `fill`).
pub fn seg_fill(on: bool, p: Pal) -> Option<gpui::Hsla> {
    on.then(|| p.pill())
}

/// One segment: the selected one sits on the pill, the others only answer the pointer.
pub fn seg_item(id: impl Into<ElementId>, on: bool, p: Pal) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .h_full()
        .items_center()
        .justify_center()
        .rounded(z(SEG_RADIUS))
        .cursor_pointer()
        .text_color(if on { p.text } else { p.muted })
        .when_some(seg_fill(on, p), gpui::Styled::bg)
        .when(!on, |d| d.hover(move |st| st.bg(p.hover).text_color(p.text)))
        .active(move |st| st.bg(p.fill))
}

/// Expanded content at its full height, fading and sliding in as it opens. A measured
/// height reveal clipped text that grew after it was measured (streamed, selectable).
pub fn reveal(id: ElementId, open: bool, content: impl IntoElement) -> AnyElement {
    if !open {
        return div().into_any_element();
    }
    div()
        .w_full()
        .child(content)
        .with_animation(id, crate::motion::timed(crate::motion::STEP_IN), |el, v| el.opacity(v).mt(z(-SP_2) * (1. - v)))
        .into_any_element()
}

/// Claude's step-in: 220 ms ease-out, 4 px rise.
pub fn step_in(el: impl IntoElement, id: ElementId) -> impl IntoElement {
    div().relative().w_full().child(el).with_animation(id, crate::motion::timed(crate::motion::STEP_IN), |el, v| el.opacity(v).top(z(SP_1) * (1. - v)))
}

/// Badge geometry for a busy icon: (spinner size, disc size, offset past the icon's corner), all in
/// unzoomed units and derived from the icon size so the layout box never changes.
pub fn busy_badge_metrics(icon_size: f32) -> (f32, f32, f32) {
    let spinner = icon_size * 0.55;
    let disc = icon_size * 0.72;
    (spinner, disc, -(disc - icon_size * 0.5).max(0.) * 0.35)
}

/// The icon at its normal size; while `busy` a small spinner badge sits over its bottom-right corner
/// on a `bg` disc. The badge is absolute, so toggling `busy` never changes the box.
pub fn icon_busy(id: impl Into<ElementId>, path: &'static str, size: f32, color: Hsla, busy: bool, bg: Hsla) -> gpui::Div {
    let el = div().relative().size(z(size)).flex_none().child(icon(path, size, color));
    if busy { el.child(busy_badge(id, size, color, bg)) } else { el }
}

/// The spinner badge itself: absolute, bottom-right of a `size` icon box, on a `bg` disc.
pub fn busy_badge(id: impl Into<ElementId>, size: f32, color: Hsla, bg: Hsla) -> gpui::Div {
    let (sp, disc, off) = busy_badge_metrics(size);
    div()
        .absolute()
        .bottom(z(off))
        .right(z(off))
        .size(z(disc))
        .rounded_full()
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .child(crate::spinner::ispinner(id, f32::from(z(sp)), color))
}

// Claude Desktop (CDS) icon scale calibrated for Moe's ZOOM (1.2): md = 20px, sm = 16px, xs = 12-13px on screen.
pub const IC_XS: f32 = 11.5;
pub const IC_SM: f32 = 14.;
pub const IC_MD: f32 = 17.;

/// A stable hash of a string (FNV-1a): ids for rows that have no number.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ u64::from(b)).wrapping_mul(1099511628211))
}

/// Fixed 18×18 centered slot so leading sidebar icons and labels share one vertical grid.
pub fn icon_slot(el: impl IntoElement) -> Div {
    div().size(z(crate::theme::GLYPH_MD)).flex_none().flex().items_center().justify_center().child(el)
}
