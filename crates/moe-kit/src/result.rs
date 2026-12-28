//! What a test or an agent tried and kept, by itself (card MOE-1402): how it went, then the step that matters, and all of them in a list.

use rune::{El, col, el, icon, row, text};
use rune_kit::Kit;

use crate::button::pressable;
use crate::controls::{Tone, ink};
use crate::icons;
use crate::motion::moves;
use crate::values::*;

fn tone(ok: Option<bool>) -> Tone {
    match ok {
        Some(true) => Tone::Success,
        Some(false) => Tone::Danger,
        None => Tone::Neutral,
    }
}

/// How it went, in words and in a mark, who says so, and what can be done with it. `None`: nothing in it was a check.
pub fn verdict(k: &Kit, ok: Option<bool>, said: String, by: String, ends: Vec<El>) -> El {
    let of = ink(k, tone(ok));
    let mark = match ok {
        Some(true) => &icons::CHECK,
        Some(false) => &icons::X,
        None => &icons::EYE,
    };
    let mark = row()
        .size(ROW_MAIN, ROW_MAIN)
        .center()
        .radius(ROW_MAIN / 2.0)
        .fill(of.alpha(HOT_FILL))
        .child(icon(mark, IC_MD).color(of))
        .a11y_hidden();
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(ISSUE_WORDS)
        .child(
            crate::board::title(k, said)
                .wrap()
                .role("heading")
                .key("result-verdict"),
        )
        .child(text(by).font(k.ty.small).color(k.c.text_muted).wrap());
    let head = row().grow(1.0).shrink().min_w(ISSUE_WORDS).gap(SP_3);
    let head = head.items_center().child(mark).child(words);
    let ends = row().gap(SP_2).items_center().children(ends);
    let line = row().w_full().flex_wrap().gap(SP_3).items_center();
    line.child(head).child(ends)
}

/// One line of the list of steps.
pub struct Step {
    pub n: usize,
    pub label: String,
    /// Whether it passed, and the word for it.
    pub ok: Option<(bool, String)>,
    pub took: Option<String>,
    pub on: bool,
}

/// Add `on_press`. Only the one that is picked takes the keyboard: the arrows go from one to the next.
pub fn step(k: &Kit, s: Step) -> El {
    let key = format!("step-{}", s.n);
    let failed = s.ok.as_ref().is_some_and(|(ok, _)| !ok);
    let quiet = |said: String| {
        let said = text(said).font(k.ty.small).color(k.c.text_faint);
        said.nowrap()
    };
    let mark = s.ok.as_ref().map(|(ok, _)| {
        let drawn = if *ok { &icons::CHECK } else { &icons::X };
        icon(drawn, IC_SM).color(ink(k, tone(Some(*ok))))
    });
    let picked = s.on.then(|| {
        el_mark(k)
            .matched("steps-mark")
            .matched_in_place()
            .matched_motion(moves(k).fast())
    });
    let name = [
        Some(s.n.to_string()),
        Some(s.label.clone()),
        s.ok.map(|o| o.1),
    ];
    let name = name.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let words = text(s.label.clone()).font(if s.on { k.ty.ui_medium } else { k.ty.ui });
    let words = words
        .color(if failed { k.c.danger.fg } else { k.c.text_base })
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let line = row()
        .key(key.clone())
        .w_full()
        .h(ROW_LIST)
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .radius(RAD_ROW)
        .role("option")
        .a11y_selected(s.on)
        .label(name)
        .hover_fill(k.c.hover)
        .children(picked)
        .child(quiet(s.n.to_string()).min_w(SP_5))
        .child(words)
        .children(mark)
        .children(s.took.map(quiet));
    let line = if s.on {
        line.focusable(true).press_on_return()
    } else {
        line
    };
    pressable(&key, k.focus_ring(line, LINE, 0.0)).help(s.label)
}

fn el_mark(k: &Kit) -> El {
    el().key("mark")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RAD_ROW)
        .fill(roles(k).secondary_container)
        .a11y_hidden()
}

/// The step that is looked at: its picture, or why there is none, then which one it is and what it says.
pub fn stage(picture: El, at: El, words: Vec<El>) -> El {
    col()
        .key("result-stage")
        .w_full()
        .max_w(TALK_W)
        .min_w(0.0)
        .gap(SP_3)
        .child(picture)
        .child(at)
        .children(words)
}

/// Which step it is, between the ways to the one before and the one after, and how it went.
pub fn turn(k: &Kit, before: El, said: String, after: El, chips: Vec<El>) -> El {
    let said = text(said).font(k.ty.ui_medium).color(k.c.text_base);
    row()
        .w_full()
        .flex_wrap()
        .gap(SP_2)
        .items_center()
        .child(before)
        .child(said.nowrap())
        .child(after)
        .children(chips)
}

/// What was done in the step.
pub fn done(k: &Kit, said: String) -> El {
    text(said)
        .font(k.ty.ui)
        .color(k.c.text_base)
        .selectable(true)
        .selection_color(k.selection())
        .wrap()
        .wrap_anywhere()
        .w_full()
}

/// Why it failed, as the test says it, and where. `copy` is at its corner.
pub fn why(k: &Kit, name: String, said: String, at: Option<String>, copy: El) -> El {
    let of = k.c.danger.fg;
    let said = text(said)
        .font(k.ty.mono)
        .color(k.c.text_base)
        .selectable(true)
        .selection_color(k.selection())
        .wrap()
        .wrap_anywhere()
        .w_full();
    let name = text(name).font(k.ty.small_medium).color(of).grow(1.0);
    let head = row().w_full().items_center().child(name).child(copy);
    let at = at.map(|at| {
        let at = text(at).font(k.ty.small).color(k.c.text_muted);
        at.selectable(true).wrap_anywhere().w_full()
    });
    col()
        .key("result-why")
        .w_full()
        .min_w(0.0)
        .px(SP_3)
        .py(SP_2)
        .gap(SP_1)
        .radius(RAD_MD)
        .fill(of.alpha(HOT_FILL))
        .child(head)
        .child(said)
        .children(at)
}

/// Nothing to look at in this step.
pub fn blank(k: &Kit, said: String) -> El {
    row()
        .w_full()
        .h(PICTURE_H)
        .center()
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .child(text(said).font(k.ty.small).color(k.c.text_faint))
}
