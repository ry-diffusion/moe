//! A stepped text shimmer (card #332).
//!
//! gpui-component's `ShimmerText` re-renders every display frame (60-120 Hz), which relays out the whole
//! window while an agent works. This is the same effect with `Animation::with_steps`, so the owning view
//! re-renders about 10 times a second. The painting code below is adapted from gpui-component 0.13
//! `shimmer.rs` (Apache-2.0, <https://github.com/longbridge/gpui-component>): spread is fixed to the
//! default 0.3 and only the options Moe uses (`id`, `highlight_color`, `duration`) are kept.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, Bounds, ContentMask, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, LineLayout, ParentElement as _, Pixels, Point, RenderOnce, SharedString,
    Styled as _, StyledText, TextAlign, Window, WrapBoundary, div, point, px, size,
};
use gpui::component::{ActiveTheme as _, Colorize as _};

const SHIMMER_LAYER_COUNT: usize = 12;
/// Highlight half-width as a fraction of the text width (gpui-component's default).
const SPREAD: f32 = 0.3;
/// Lightness difference below which a highlight would be indistinguishable from the text.
const MIN_HIGHLIGHT_LIGHTNESS_GAP: f32 = 0.1;
/// One re-render every 125 ms (8 fps): the same grid as the spinner, the pulse and the glyph (card #776), so the steps of a running
/// session land on the same frames and the window renders 8 times a second, not at the union of three clocks.
const STEP_MS: u128 = 125;

/// Animated text with a highlight sweeping left to right once per `duration`, drawn at 10 fps.
#[derive(IntoElement)]
pub struct ShimmerText {
    text: SharedString,
    highlight_color: Option<Hsla>,
    duration: Duration,
    id: Option<ElementId>,
}

impl ShimmerText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), highlight_color: None, duration: Duration::from_secs(2), id: None }
    }

    /// Set an explicit animation identity when sibling labels are identical.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn highlight_color(mut self, color: impl Into<Hsla>) -> Self {
        self.highlight_color = Some(color.into());
        self
    }

    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration.max(Duration::from_millis(1));
        self
    }
}

/// Steps in one sweep: a step every 100 ms, at least 1.
fn steps_for(duration: Duration) -> usize {
    ((duration.as_millis() / STEP_MS) as usize).max(1)
}

impl RenderOnce for ShimmerText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.unwrap_or_else(|| self.text.clone().into());
        let container = div().min_w_0();
        if cx.reduce_motion() {
            return container.child(StyledText::new(self.text)).into_any_element();
        }
        let tokens = cx.theme().semantic_tokens();
        let shimmer = ShimmerGlyphs {
            text: StyledText::new(self.text),
            highlight_color: self.highlight_color,
            background: tokens.colors.background,
            foreground: tokens.colors.foreground,
            dark: cx.theme().is_dark(),
            phase: 0.,
        }
        .with_animation(id, Animation::new(self.duration).repeat_synced().with_steps(steps_for(self.duration)), |mut this, phase| {
            this.phase = phase;
            this
        });
        container.child(shimmer).into_any_element()
    }
}

struct ShimmerGlyphs {
    text: StyledText,
    highlight_color: Option<Hsla>,
    background: Hsla,
    foreground: Hsla,
    dark: bool,

    phase: f32,
}

impl ShimmerGlyphs {
    fn paint_highlight(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let masks = std::array::from_fn::<_, SHIMMER_LAYER_COUNT, _>(|layer| {
            shimmer_band_bounds(bounds, self.phase, layer)
                .map(|bounds| ContentMask { bounds })
        });

        if masks.iter().all(Option::is_none) {
            return;
        }

        let color = shimmer_highlight_color(
            window.text_style().color,
            self.background,
            self.foreground,
            self.dark,
            self.highlight_color,
        );
        let layout = self.text.layout();
        let line_height = layout.line_height();
        let text_align = window.text_style().text_align;
        let mut line_origin = bounds.origin;

        let paint = |window: &mut Window| {
            for wrapped_line in layout.line_layouts() {
                let line = &wrapped_line.unwrapped_layout;
                let baseline_offset = point(
                    px(0.),
                    (line_height - line.ascent - line.descent) / 2. + line.ascent,
                );
                let mut wraps = wrapped_line.wrap_boundaries.iter().peekable();
                let mut glyph_origin = point(
                    shimmer_aligned_origin_x(
                        line_origin,
                        bounds.size.width,
                        px(0.),
                        text_align,
                        line,
                        wraps.peek().copied(),
                    ),
                    line_origin.y,
                );
                let mut previous_glyph_position = Point::default();

                for (run_index, run) in line.runs.iter().enumerate() {
                    let glyph_size = cx
                        .text_system()
                        .bounding_box(run.font_id, line.font_size)
                        .size;

                    for (glyph_index, glyph) in run.glyphs.iter().enumerate() {
                        glyph_origin.x += glyph.position.x - previous_glyph_position.x;

                        if wraps.peek().is_some_and(|wrap| {
                            wrap.run_ix == run_index && wrap.glyph_ix == glyph_index
                        }) {
                            wraps.next();
                            glyph_origin.x = shimmer_aligned_origin_x(
                                line_origin,
                                bounds.size.width,
                                glyph.position.x,
                                text_align,
                                line,
                                wraps.peek().copied(),
                            );
                            glyph_origin.y += line_height;
                        }

                        previous_glyph_position = glyph.position;

                        if glyph.is_emoji {
                            continue;
                        }

                        let glyph_bounds = Bounds::new(glyph_origin, glyph_size);
                        let paint_origin =
                            glyph_origin + baseline_offset + point(px(0.), glyph.position.y);

                        for mask in masks.iter().flatten() {
                            if !glyph_bounds.intersects(&mask.bounds) {
                                continue;
                            }

                            window.with_content_mask(Some(*mask), |window| {
                                let _ = window.paint_glyph(
                                    paint_origin,
                                    run.font_id,
                                    glyph.id,
                                    line.font_size,
                                    color,
                                );
                            });
                        }
                    }
                }

                line_origin.y += wrapped_line.size(line_height).height;
            }
        };
        window.paint_layer(paint);
    }
}

impl Element for ShimmerGlyphs {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.text
            .request_layout(global_id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.text
            .prepaint(global_id, inspector_id, bounds, layout, window, cx);
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.paint(
            global_id,
            inspector_id,
            bounds,
            layout,
            prepaint,
            window,
            cx,
        );
        self.paint_highlight(bounds, window, cx);
    }
}


fn shimmer_highlight_color(
    text: Hsla,
    background: Hsla,
    foreground: Hsla,
    dark: bool,
    override_color: Option<Hsla>,
) -> Hsla {
    let highlight = override_color.unwrap_or_else(|| {
        let (target, opposite) = if dark {
            (foreground, background)
        } else {
            (background, foreground)
        };
        // Text already in the target's lightness (e.g. `foreground` text in a dark
        // theme) would get a band in its own color; sweep toward the other end.
        let target = if (target.l - text.l).abs() < MIN_HIGHLIGHT_LIGHTNESS_GAP {
            opposite
        } else {
            target
        };
        text.mix_oklab(target, 0.2)
    });
    let peak_opacity: f32 = if dark { 0.6 } else { 0.75 };
    let layer_opacity = 1. - (1. - peak_opacity).powf(1. / SHIMMER_LAYER_COUNT as f32);

    highlight.opacity(layer_opacity)
}

fn shimmer_band_bounds(
    bounds: Bounds<Pixels>,
    phase: f32,
    layer: usize,
) -> Option<Bounds<Pixels>> {
    let width = bounds.size.width.as_f32();

    if width <= 0. || bounds.size.height <= px(0.) || layer >= SHIMMER_LAYER_COUNT {
        return None;
    }

    let half_width = width * SPREAD;
    let padding = half_width / width + 0.05;
    let center = phase.mul_add(1. + padding * 2., -padding) * width;
    let radius = half_width * (1. - layer as f32 / SHIMMER_LAYER_COUNT as f32);
    let left = (center - radius).max(0.);
    let right = (center + radius).min(width);

    (right > left).then(|| {
        Bounds::new(
            point(bounds.origin.x + px(left), bounds.origin.y),
            size(px(right - left), bounds.size.height),
        )
    })
}

fn shimmer_aligned_origin_x(
    origin: Point<Pixels>,
    align_width: Pixels,
    previous_glyph_x: Pixels,
    align: TextAlign,
    layout: &LineLayout,
    next_wrap: Option<&WrapBoundary>,
) -> Pixels {
    let line_end = next_wrap.map_or(layout.width, |wrap| layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].position.x);
    let line_width = line_end - previous_glyph_x;

    match align {
        TextAlign::Left => origin.x,
        TextAlign::Center => (origin.x * 2. + align_width - line_width) / 2.,
        TextAlign::Right => origin.x + align_width - line_width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_frames_a_second() {
        assert_eq!(steps_for(Duration::from_millis(3000)), 24);
        assert_eq!(steps_for(Duration::from_millis(2500)), 20);
        assert_eq!(steps_for(Duration::from_millis(1)), 1);
    }

    #[test]
    fn band_sweeps_left_to_right_and_is_off_at_the_ends() {
        let b = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(18.)));
        assert!(shimmer_band_bounds(b, 0., 0).is_none());
        assert!(shimmer_band_bounds(b, 1., 0).is_none());
        let early = shimmer_band_bounds(b, 0.35, 0).unwrap();
        let late = shimmer_band_bounds(b, 0.65, 0).unwrap();
        assert!(early.origin.x < late.origin.x);
    }
}
