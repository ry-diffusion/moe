//! `rune-kit`'s dialog, growing from what was clicked and going back there.

use rune::{El, Vec2, col, el, icon, row, runtime_slot, text};
use rune_kit::{Dialog, Kit, State, Toast, ToastRegion};

use crate::button::{forget_press, last_press, pressable};
use crate::check::LINE_OF_LIST;
use crate::controls::{Tone, ink};
use crate::icons;
use crate::motion::{fade, grow, moves};
use crate::nav::{Room, Width, width};
use crate::values::{
    DIALOG_W, GLYPH_LG, HANDLE, HANDLE_INK, IC_MD, LEAD_MD, LEAD_TITLE, RAD_LG, RAD_MD, RAD_SM,
    SP_1, SP_2, SP_3, SP_4, TOAST_BOTTOM, TOAST_INDENT, TOAST_W,
};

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
    let phone = width(k) == Width::Compact;
    let made = dress(Dialog::new(key, title).width(DIALOG_W).fit());
    let made = if phone {
        made.width(window.0).layer_margin(0.0)
    } else {
        made
    };
    made.open(true).build(k, layer);
    // The last thing it puts in the layer is the box that centres the panel, as large as the window, and the panel is that box's only child.
    // The box carries the motion: it is what leaves the tree, and Rune plays the exit of nothing under it.
    if let Some(mut frame) = layer.pop() {
        if let Some(panel) = frame.children.last_mut() {
            align_close(panel);
        }
        layer.push(if phone {
            from_below(k, frame)
        } else {
            frame.transition(grow(k, FROM, anchor))
        });
    }
}

/// On a phone it is a sheet at the foot, where the thumb is (`BottomSheetTokens`, androidx): as wide as the screen, with a handle that says it
/// goes back down.
fn from_below(k: &Kit, mut frame: El) -> El {
    if let Some(mut panel) = frame.children.pop() {
        let handle = el()
            .size(HANDLE.0, HANDLE.1)
            .radius(HANDLE.1 / 2.0)
            .fill(k.c.text_muted.alpha(HANDLE_INK));
        let handle = row()
            .w_full()
            .pt(SP_2)
            .justify_center()
            .a11y_hidden()
            .child(handle);
        panel.children.insert(0, handle);
        let panel = panel.corners([RAD_LG, RAD_LG, 0.0, 0.0]);
        frame.children.push(panel);
    }
    let base = moves(k).base();
    let rise = rune::Transition::move_edge(rune::Edge::Bottom);
    let rise = rise.springs(rune::SpringPair::new(base, base));
    frame.justify_end().transition(rise)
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
            .mr((IC_MD - GLYPH_LG) / 2.0)
            .my((LEAD_TITLE - GLYPH_LG) / 2.0);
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
            .pin(None, None, Some(SP_4), Some(TOAST_BOTTOM))
            .gap(SP_2)
            .build(k),
    );
}

/// What a notice says: a dot and the title, with what can be done on the same line, and one quiet text under it. As `toast.rs`, but a long text
/// wraps instead of being cut: it is the reason of something that did not work.
#[derive(Clone, Debug)]
pub struct Notice {
    pub title: String,
    pub detail: Option<String>,
    pub tone: Tone,
}

/// The notice's body, for `Toast::custom`. `ends` are [`notice_action`] and [`notice_close`].
pub fn notice_body(k: &Kit, n: Notice, ends: impl IntoIterator<Item = El>) -> El {
    let dot = el()
        .size(SP_2, SP_2)
        .radius(SP_2 / 2.0)
        .fill(ink(k, n.tone))
        .a11y_hidden();
    let title = text(n.title)
        .font(k.ty.text_small_medium)
        .color(k.c.text_base)
        .truncate()
        .grow(1.0)
        .shrink();
    let line = row()
        .w_full()
        .h(LEAD_MD)
        .gap(SP_2)
        .items_center()
        .child(dot)
        .child(title)
        .children(ends);
    let detail = n.detail.map(|d| {
        let words = text(d).font(k.ty.small).color(k.c.text_muted);
        row().w_full().pl(TOAST_INDENT).child(words.wrap().w_full())
    });
    let line = col().w_full().trace_name(LINE_OF_LIST).child(line);
    line.children(detail)
}

fn small_button(k: &Kit, key: &str, name: String, content: El) -> El {
    let e = row()
        .radius(RAD_SM)
        .items_center()
        .role("button")
        .label(name)
        .focusable(true)
        .press_on_return()
        .child(content);
    let e = k.focus_ring_state(e, 2.0, 0.0, false);
    pressable(key, k.overlay_state(e, State::Rest, false, true))
}

/// What can be done about it, in the notice's colour. Add `on_press`.
pub fn notice_action(k: &Kit, key: &str, name: String, tone: Tone) -> El {
    let words = text(name.clone())
        .font(k.ty.text_small_medium)
        .color(ink(k, tone))
        .nowrap();
    small_button(k, key, name, words).h_full().px(SP_2)
}

/// The X. Add `on_press`.
pub fn notice_close(k: &Kit, key: &str, name: String) -> El {
    let x = icon(&icons::X, SP_3).color(k.c.text_faint);
    small_button(k, key, name, x).padding(SP_1)
}

/// A short message that comes up from the bottom; put it in a `rune_kit::ToastRegion`.
pub fn notice(k: &Kit, t: Toast) -> El {
    let base = moves(k).base();
    let rise = rune::Transition::move_edge(rune::Edge::Bottom)
        .combined(fade())
        .springs(rune::SpringPair::new(base, base));
    // The same room at both of its sides where there is not enough for all of it.
    t.width(TOAST_W.min(k.ext::<Room>().0 - 2.0 * SP_4))
        .build(k)
        .padding(SP_2)
        .px(SP_3)
        .radius(RAD_MD)
        .transition(rise)
        .motion(base)
}
