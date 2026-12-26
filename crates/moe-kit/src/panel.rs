//! The panes beside a conversation (`moe-ui`, `dock.rs`): the head with its tabs, the line dragged between two of them, and the pane that floats.
//! The caller brings the words, what is inside and what a press does.

use rune::{Cursor, El, Icon, Tx, col, el, icon, row, text};
use rune_kit::{Kit, SplitAxis, SplitPane};

use crate::button::pressable;
use crate::motion::{fade, moves};
use crate::values::{
    IC_SM, LINE, PANE_H_MIN, PANE_MIN, RAD_LG, RAD_MD, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4,
    SPLIT_HIT, roles,
};

/// A pane: its head, and what it shows under it, on a sheet of its own beside the one of the conversation (the supporting pane of Material).
pub fn pane(k: &Kit, key: String, head: El, body: El) -> El {
    col()
        .key(key)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .radius(RAD_LG)
        .clip_rounded(RAD_LG)
        .fill(roles(k).container_low)
        .transition(fade())
        .child(head)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .child(body.w_full().grow(1.0).shrink().min_h(0.0)),
        )
}

/// The top of a pane: what it is, or the tabs, and what is done to it.
pub fn head(said: El, ends: impl IntoIterator<Item = El>) -> El {
    row()
        .w_full()
        .h(ROW_MAIN + SP_2)
        .pt(SP_2)
        .px(SP_3)
        .gap(SP_1)
        .items_center()
        .child(said.grow(1.0).shrink().min_w(0.0))
        .children(ends)
}

/// The name of the only pane under a head.
pub fn title(k: &Kit, i: &'static Icon, name: String) -> El {
    row()
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .child(icon(i, IC_SM).color(k.c.icon_muted).a11y_hidden())
        .child(
            text(name)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        )
}

/// The tabs of a head. More than fit scroll sideways.
pub fn tabs(key: &str, label: String, all: Vec<El>) -> El {
    row()
        .key(key.to_string())
        .role("tablist")
        .label(label)
        .items_center()
        .scroll_x()
        // Inside of a row that scrolls each would be as wide as the row.
        .child(row().gap(SP_1).items_center().children(all))
        .child(el().grow(1.0))
}

/// One of them. Add `on_press` to what this returns.
pub fn tab(k: &Kit, key: &str, i: Option<&'static Icon>, name: String, on: bool) -> El {
    let ink = if on {
        roles(k).on_secondary_container
    } else {
        k.c.text_muted
    };
    let look = row()
        .h(ROW_LIST)
        .px(SP_3)
        .gap(SP_1)
        .items_center()
        .radius(ROW_LIST / 2.0)
        .role("tab")
        .label(name.clone())
        .a11y_selected(on)
        .focusable(true)
        .press_on_return()
        .children(i.map(|i| icon(i, IC_SM).color(ink).a11y_hidden()))
        .child(text(name).font(k.ty.ui).color(ink));
    let look = if on {
        look.fill(roles(k).secondary_container)
    } else {
        look.hover_fill(k.c.hover)
    };
    pressable(key, look)
}

/// The room around the panes beside a conversation: each is a sheet, and the page shows between them.
pub fn beside(under: f32, panes: El) -> El {
    let room = col().w_full().h_full().min_h(0.0);
    room.pt(under).pr(SP_2).pb(SP_2).child(panes)
}

/// Two parts with a line between them that is dragged, or moved with the arrows. `first` is the share of the first one, and `least` how many
/// panes each side has room for at the least, a conversation being one.
#[expect(
    clippy::too_many_arguments,
    reason = "two parts and what is between them"
)]
pub fn split<S: 'static>(
    k: &Kit,
    key: String,
    stacked: bool,
    share: f32,
    first: El,
    second: El,
    least: [usize; 2],
    label: String,
    moved: Option<Box<dyn Fn(&mut S, f32)>>,
) -> El {
    let (axis, room) = if stacked {
        (SplitAxis::Vertical, PANE_H_MIN)
    } else {
        (SplitAxis::Horizontal, PANE_MIN)
    };
    let [a, b] = least.map(|n| (0..n).map(|_| room).sum());
    let split = SplitPane::new(axis, share, first, second)
        .key(key)
        .min_sizes(a, b)
        .handle_size(SPLIT_HIT)
        // The sheets say where one ends; the line comes with the pointer.
        .divider_color(k.c.border_muted.alpha(0.0))
        .label(label)
        .tab_stop(true)
        .disabled(moved.is_none());
    let split = match moved {
        Some(moved) => split.on_change(moved),
        None => split,
    };
    split.build(k)
}

/// Whether so many panes, a conversation being one, have room beside each other here.
pub fn fits(wide: f32, panes: usize) -> bool {
    (0..panes).map(|_| PANE_MIN).sum::<f32>() <= wide
}

/// Where a floating pane is over the conversation, under the bar of the window: x, y, width and height.
pub type Place = [f32; 4];

/// A pane that floats. `taken` is told where it was when it is taken by its head or, with `true`, by its corner, and how far it went.
pub fn floating<S: 'static>(
    k: &Kit,
    key: String,
    under: f32,
    [x, y, w, h]: Place,
    head: El,
    body: El,
    taken: impl Fn(&mut S, bool, Place, [f32; 2], &mut Tx) + Clone + 'static,
) -> El {
    let drag = |e: El, corner: bool| {
        let taken = taken.clone();
        e.on_drag(move |s: &mut S, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Down {
                d.data_rect = [x, y, w, h];
            }
            taken(s, corner, d.data_rect, [d.dx, d.dy], tx);
        })
    };
    let corner = el()
        .key("corner")
        .pin(None, None, Some(0.0), Some(0.0))
        .size(SP_4, SP_4)
        .cursor(Cursor::ResizeNwse)
        .a11y_hidden();
    let head = drag(head.cursor(Cursor::Grab), false);
    let look = pane(k, key, head, body)
        .absolute(x, under + y)
        .size(w, h)
        .radius(RAD_MD)
        .clip_rounded(RAD_MD)
        .fill(k.c.layer_01)
        .border(LINE, k.c.border_base)
        .motion(moves(k).base())
        .child(drag(corner, true));
    k.elevate(look, &k.elevation.floating).hit()
}
