//! The page of an issue in parts (`moe-ui`, `view/pr.rs`): its top, the lines of its review and of what it lacks to go in.

use rune::{Color, El, col, row, text};
use rune_kit::Kit;

use crate::containers::segment;
use crate::controls::Tone;
use crate::values::{
    CHECK_W, LEAD_SM, RAD_MD, ROW_LIST, ROW_MAIN, SEGMENT_GAP, SP_1, SP_2, SP_3, SP_4, roles,
};

/// The colour of a word of this tone.
pub fn ink(k: &Kit, tone: Tone) -> Color {
    match tone {
        Tone::Neutral => k.c.text_muted,
        Tone::Accent => k.c.text_accent,
        Tone::Success => k.c.success.fg,
        Tone::Warning => k.c.warning.fg,
        Tone::Danger => k.c.danger.fg,
    }
}

/// Quiet words, as long as they are.
pub fn quiet(k: &Kit, said: String) -> El {
    let words = text(said).font(k.ty.small).color(k.c.text_muted);
    words.wrap().min_w(0.0)
}

/// Quiet words that take the room that is left.
pub fn rest(k: &Kit, said: String) -> El {
    quiet(k, said).grow(1.0).shrink()
}

/// A name in a line.
pub fn name(k: &Kit, said: String) -> El {
    let words = text(said).font(k.ty.small_medium).color(k.c.text_base);
    words.wrap().min_w(0.0)
}

/// How something stands, in a word, which takes the same room in every line.
pub fn state(k: &Kit, tone: Tone, said: String) -> El {
    let words = text(said).font(k.ty.small_medium).color(ink(k, tone));
    words.min_w(CHECK_W)
}

/// What somebody says about the whole issue: a sentence that stands out.
pub fn sentence(k: &Kit, said: String) -> El {
    let words = text(said).font(k.ty.ui_medium).color(k.c.text_base);
    words.wrap().min_w(0.0)
}

/// Whose turn it is, where it is not a button.
pub fn turn(k: &Kit, said: String) -> El {
    let words = text(said).font(k.ty.small_medium).color(k.c.text_muted);
    words.min_w(0.0)
}

/// The top of the page: how it stands, what is going on and whose turn it is. `narrow`: the sentence has its own line.
pub fn head(k: &Kit, chips: Vec<El>, said: String, turn: El, narrow: bool) -> El {
    let said = sentence(k, said).key("issue-sentence");
    let chips = row().gap(SP_1).items_center().children(chips);
    if narrow {
        let first = row().w_full().gap(SP_3).items_center();
        let first = first.child(chips).child(turn);
        return col().w_full().gap(SP_1).child(first).child(said.w_full());
    }
    let line = row().w_full().gap(SP_3).items_center();
    line.child(chips).child(said.grow(1.0).shrink()).child(turn)
}

/// The lines of one thing, one after the other as the lines of a list.
pub fn list(lines: Vec<El>) -> El {
    let last = lines.len().saturating_sub(1);
    let lines = lines.into_iter().enumerate();
    let lines = lines.map(|(n, l)| l.corners(segment(n == 0, n == last)));
    col().w_full().gap(SEGMENT_GAP).children(lines)
}

/// One line of a [`list`].
pub fn line(k: &Kit, of: Vec<El>) -> El {
    row()
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_3)
        .py(SP_1)
        .gap(SP_2)
        .items_center()
        .fill(roles(k).container)
        .children(of)
}

/// A line of a [`list`] that is on a [`sheet`], a step above it.
pub fn fact(k: &Kit, of: Vec<El>) -> El {
    line(k, of).fill(roles(k).container_high)
}

/// A line of a [`list`] with more under it.
pub fn tall(k: &Kit, of: Vec<El>) -> El {
    col()
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_3)
        .py(SP_2)
        .gap(SP_1)
        .justify_center()
        .fill(roles(k).container)
        .children(of)
}

/// A line that opens and closes what is under it, as an older round. Add `on_press`.
pub fn fold(k: &Kit, key: &str, label: String, open: bool, of: Vec<El>) -> El {
    let icon = if open {
        &crate::icons::CARET_DOWN
    } else {
        &crate::icons::CARET_RIGHT
    };
    let mark = rune::icon(icon, crate::values::IC_SM)
        .color(k.c.text_muted)
        .a11y_hidden();
    let look = row()
        .w_full()
        .min_h(ROW_LIST)
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .radius(RAD_MD)
        .role("button")
        .label(label)
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .hover_fill(k.c.hover)
        .child(mark)
        .children(of);
    crate::button::pressable(key, look)
}

/// A box of the page: what was asked, a round, a comment on a line.
pub fn sheet(k: &Kit, of: Vec<El>) -> El {
    col()
        .w_full()
        .px(SP_4)
        .py(SP_3)
        .gap(SP_1)
        .radius(RAD_MD)
        .fill(roles(k).container)
        .children(of)
}

/// Words a machine wrote, as the reason a test failed.
pub fn machine(k: &Kit, tone: Tone, said: String) -> El {
    text(said)
        .font(crate::talk::mono_small(k))
        .color(ink(k, tone))
        .wrap()
        .w_full()
        .selectable(true)
        .selection_color(k.selection())
}

/// The title of a part of the review, which is green once all of it is done.
pub fn title(k: &Kit, said: String, done: bool) -> El {
    let ink = if done { k.c.success.fg } else { k.c.text_base };
    let words = text(said).font(k.ty.ui_medium).color(ink);
    words.wrap().w_full().min_h(LEAD_SM)
}

/// What is held at the foot of a phone: it stays, whatever is scrolled.
pub fn held(k: &Kit, of: Vec<El>) -> El {
    col()
        .w_full()
        .px(SP_4)
        .py(SP_3)
        .gap(SP_2)
        .fill(roles(k).container_high)
        .children(of)
}
