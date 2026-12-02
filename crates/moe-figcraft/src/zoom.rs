//! Zoom and pan of the lightbox image. `size` is the fitted (zoom 1) size in logical px, `pan` the
//! image's offset inside the viewport (<= 0 once zoomed).

/// The most the image is shown at, as a multiple of its real size (800%).
pub const ZOOM_MAX_REAL: f32 = 8.;

/// Keeps a zoomed image covering its viewport.
pub fn clamp_pan(pan: (f32, f32), (w, h): (f32, f32), zoom: f32) -> (f32, f32) {
    (pan.0.clamp(-(w * zoom - w).max(0.), 0.), pan.1.clamp(-(h * zoom - h).max(0.), 0.))
}

/// `zoom` within fit (1) and `max` (never below fit, even for a tiny max).
pub fn clamp_zoom(z: f32, max: f32) -> f32 {
    if z.is_finite() { z.clamp(1., max.max(1.)) } else { 1. }
}

/// The new pan after zooming `old` → `new` so the image point under `at` (viewport px) stays put.
pub fn zoom_at(pan: (f32, f32), size: (f32, f32), old: f32, new: f32, at: (f32, f32)) -> (f32, f32) {
    let k = new / old;
    clamp_pan((at.0 - (at.0 - pan.0) * k, at.1 - (at.1 - pan.1) * k), size, new)
}

/// Where a point at fractions `frac` of the frame sits in the viewport.
pub fn to_view(frac: (f32, f32), pan: (f32, f32), size: (f32, f32), zoom: f32) -> (f32, f32) {
    (pan.0 + frac.0 * size.0 * zoom, pan.1 + frac.1 * size.1 * zoom)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (400., 300.);

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let at = (100., 50.);
        let pan = zoom_at((0., 0.), SIZE, 1., 2., at);
        // The image point at (100,50) at zoom 1 is now at the same viewport spot.
        assert_eq!(to_view((0.25, 50. / 300.), pan, SIZE, 2.), at);
        let again = zoom_at(pan, SIZE, 2., 4., at);
        let (x, y) = to_view((0.25, 50. / 300.), again, SIZE, 4.);
        assert!((x - 100.).abs() < 1e-3 && (y - 50.).abs() < 1e-3);
    }

    #[test]
    fn pan_stays_inside_the_image_and_fit_resets_it() {
        assert_eq!(clamp_pan((50., 50.), SIZE, 2.), (0., 0.));
        assert_eq!(clamp_pan((-900., -900.), SIZE, 2.), (-400., -300.));
        assert_eq!(clamp_pan((-10., -10.), SIZE, 1.), (0., 0.));
        // Zooming out to fit pulls the pan back to the origin.
        assert_eq!(zoom_at((-400., -300.), SIZE, 2., 1., (200., 150.)), (0., 0.));
    }

    #[test]
    fn zoom_is_clamped() {
        assert_eq!((clamp_zoom(0.2, 8.), clamp_zoom(99., 8.), clamp_zoom(f32::NAN, 8.), clamp_zoom(3., 8.), clamp_zoom(3., 0.5)), (1., 8., 1., 3., 1.));
    }

    #[test]
    fn pins_follow_zoom_and_pan() {
        assert_eq!(to_view((0.5, 0.5), (0., 0.), SIZE, 1.), (200., 150.));
        assert_eq!(to_view((0.5, 0.5), (-200., -150.), SIZE, 2.), (200., 150.));
        assert_eq!(to_view((0., 1.), (-10., -20.), SIZE, 3.), (-10., 880.));
    }
}
