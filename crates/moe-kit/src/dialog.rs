//! `rune-kit`'s dialog, growing from what was clicked and going back there.

use rune::{El, Vec2, runtime_slot};
use rune_kit::{Dialog, Kit, Toast, ToastRegion};

use crate::button::{forget_press, last_press};
use crate::motion::{fade, grow, moves};
use crate::values::{DIALOG_W, GLYPH, LEAD_TITLE, ROW_LIST, SP_2, SP_4};

/// Never smaller than this: from there it reads as growing without the words being squeezed.
const FROM: f32 = 0.9;

/// The dialog open now, and the point it came from as a fraction of the window: a click inside it must not change where it goes back to.
#[derive(Default)]
struct Opened(Option<(String, Vec2)>);

/// The next dialog was not opened by the last press (a shortcut did it), so it grows from the middle of the window. Call it before [`dialog`].
pub fn from_the_middle() {
    forget_press();
}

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
            let anchor = last_press().map_or(Vec2::new(0.5, 0.5), |[x, y]| {
                Vec2::new(x / window.0, y / window.1)
            });
            opened.0 = Some((key.to_string(), anchor));
            anchor
        }
    };
    dress(Dialog::new(key, title).width(DIALOG_W).fit())
        .open(true)
        .build(k, layer);
    // The last thing it puts in the layer is the box that centres the panel, as large as the window, and the panel is that box's only child.
    // The box carries the motion: it is what leaves the tree, and Rune plays the exit of nothing under it.
    if let Some(mut frame) = layer.pop() {
        if let Some(panel) = frame.children.last_mut() {
            align_close(panel);
        }
        layer.push(frame.transition(grow(k, FROM, anchor)));
    }
}

/// `rune-kit` puts the edge of the X's button, which is not drawn, where the footer's button ends. Here the X itself ends there, on the middle of
/// the title's first line.
fn align_close(panel: &mut El) {
    let header = |c: &&mut El| c.key.as_deref() == Some("header");
    // In it the title comes first, and then the X, when there is one.
    if let Some(header) = panel.children.iter_mut().find(header)
        && header.children.len() > 1
        && let Some(close) = header.children.pop()
    {
        let close = close
            .mr((GLYPH - ROW_LIST) / 2.0)
            .my((LEAD_TITLE - ROW_LIST) / 2.0);
        header.children.push(close);
    }
}

/// The messages, in the corner, the newest one last.
pub fn notices(k: &Kit, layer: &mut Vec<El>, shown: Vec<Toast>) {
    if shown.is_empty() {
        return;
    }
    let region = shown
        .into_iter()
        .fold(ToastRegion::new(), |region, t| region.toast(notice(k, t)));
    layer.push(
        region
            .pin(None, None, Some(SP_4), Some(SP_4))
            .gap(SP_2)
            .build(k),
    );
}

/// A short message that comes up from the bottom; put it in a `rune_kit::ToastRegion`.
pub fn notice(k: &Kit, t: Toast) -> El {
    let base = moves(k).base();
    let rise = rune::Transition::move_edge(rune::Edge::Bottom)
        .combined(fade())
        .springs(rune::SpringPair::new(base, base));
    t.build(k).transition(rise).motion(base)
}
