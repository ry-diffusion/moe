//! `rune-kit`'s dialog, growing from what was clicked and going back there.

use rune::{El, Vec2, runtime_slot};
use rune_kit::{Dialog, Kit, Toast};

use crate::button::last_press;
use crate::motion::{fade, grow, moves};
use crate::values::{DIALOG_W, GLYPH, LEAD_TITLE, ROW_LIST};

/// Never smaller than this: from there it reads as growing without the words being squeezed.
const FROM: f32 = 0.9;
/// A stand-in for the height, unknown before the dialog is laid out; it only sets how far the travel starts.
const TALL: f32 = DIALOG_W / 2.0;

/// The dialog open now, and the point it came from: a click inside it must not change where it goes back to.
#[derive(Default)]
struct Opened(Option<(String, Vec2)>);

/// `window` is `Cx::window_size`. `dress` adds the description, the body, the footer and the closing.
pub fn dialog(
    k: &Kit,
    layer: &mut Vec<El>,
    window: (f32, f32),
    key: &str,
    title: &str,
    open: bool,
    dress: impl FnOnce(Dialog) -> Dialog,
) {
    let opened = runtime_slot(Opened::default, None);
    let mut opened = opened.borrow_mut();
    if !open {
        opened.0.take_if(|(k, _)| k == key);
        return;
    }
    let anchor = match &opened.0 {
        Some((k, anchor)) if k == key => *anchor,
        _ => {
            let from = |at: f32, room: f32, size: f32| 0.5 + (at - room / 2.0) / size;
            let anchor = last_press().map_or(Vec2::new(0.5, 0.5), |[x, y]| {
                Vec2::new(from(x, window.0, DIALOG_W), from(y, window.1, TALL))
            });
            opened.0 = Some((key.to_string(), anchor));
            anchor
        }
    };
    dress(Dialog::new(key, title).width(DIALOG_W).fit())
        .open(true)
        .build(k, layer);
    // The last thing it puts in the layer is the box that centres the panel, and the panel is that box's only child.
    if let Some(mut frame) = layer.pop() {
        if let Some(mut panel) = frame.children.pop() {
            align_close(&mut panel);
            frame.children.push(panel.transition(grow(k, FROM, anchor)));
        }
        layer.push(frame);
    }
}

/// `rune-kit` puts the edge of the X's button, which is not drawn, where the footer's button ends. Here the X itself ends there, on the middle of
/// the title's first line.
fn align_close(panel: &mut El) {
    // The header comes first, and in it the title and then the X, when there is one.
    if let Some(header) = panel.children.first_mut()
        && header.children.len() > 1
        && let Some(close) = header.children.pop()
    {
        let close = close
            .mr((GLYPH - ROW_LIST) / 2.0)
            .my((LEAD_TITLE - ROW_LIST) / 2.0);
        header.children.push(close);
    }
}

/// A short message that comes up from the bottom; put it in a `rune_kit::ToastRegion`.
pub fn notice(k: &Kit, t: Toast) -> El {
    let base = moves(k).base();
    let rise = rune::Transition::move_edge(rune::Edge::Bottom)
        .combined(fade())
        .springs(rune::SpringPair::new(base, base));
    t.build(k).transition(rise).motion(base)
}
