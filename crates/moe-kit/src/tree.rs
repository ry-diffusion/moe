//! The rows of the sidebar, with the measures and the colours of the current one (`crates/moe-ui/src/sidebar.rs`), and the summary that shows
//! beside a row.

use rune::{Color, El, TextStyle, col, el, icon, row, text};
use rune_kit::{HoverCard, Kit, Placement, State};

use crate::button::pressable;
use crate::controls::{Tone, ink};
use crate::icons;
use crate::motion::{fade, grow_last, moves};
use crate::values::{
    AVATAR, AVATAR_RADIUS, AVATAR_TEXT, CHAT_ICON, DOT_ROW, DROP_LINE, GLYPH, GLYPH_MD, IC_CARET,
    IC_XS, LINE, MARK_LEFT, MARK_W, PAD_AGENT, PAD_MORE, PAD_SESSION, PICK_CHECK, PROJECT_ICON,
    RAD_MD, RAD_ROW, RAD_SM, REST, REST_AWAY, ROW_AGENT, ROW_LIST, SECTION_H, SP_1, SP_2, SP_3,
    SP_4, SP_5, SUMMARY_W, initial_fill,
};

/// What a row says at a glance. It is never moving: a still window asks for no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Dot(Tone),
    Check,
}

/// Where what is dragged over a row would go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drop {
    Before,
    After,
    Into,
}

/// What the row is of: how high it is, where it starts and what is before its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    /// The name of a part of the list, not of a thing in it.
    Section,
    /// The project in the folder with this name.
    Project(String),
    /// A conversation about no project.
    Chat,
    /// A session under its project, on the engine with this code.
    Session(String),
    /// The same, for the agent of a card: it has a second line.
    Agent(String),
    /// What shows the agents that are left out.
    More,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TreeRow {
    pub of: Of,
    pub title: String,
    /// For a row that opens: whether it is closed.
    pub folded: Option<bool>,
    pub sign: Option<Sign>,
    /// A few words at the end, in the colour of what waits for the person.
    pub calls: Option<String>,
    /// Quiet words at the end; an agent's are on its second line.
    pub note: Option<String>,
    pub selected: bool,
    /// It is one of the ones selected to do something to all of them.
    pub picked: bool,
    /// It changed here and the Host was not heard yet.
    pub saving: bool,
    pub drop: Option<Drop>,
    /// Its menu is open, so what is at its end shows with the pointer elsewhere.
    pub held: bool,
    /// All of it in words, for who does not see it.
    pub said: String,
}

impl TreeRow {
    pub fn new(of: Of, title: String) -> Self {
        Self {
            said: title.clone(),
            of,
            title,
            folded: None,
            sign: None,
            calls: None,
            note: None,
            selected: false,
            picked: false,
            saving: false,
            drop: None,
            held: false,
        }
    }
}

/// The small dot that says how something is going.
pub fn dot(k: &Kit, tone: Tone) -> El {
    el().size(DOT_ROW, DOT_ROW)
        .radius(DOT_ROW / 2.0)
        .fill(ink(k, tone))
        .a11y_hidden()
}

fn sign(k: &Kit, s: Sign) -> El {
    match s {
        Sign::Dot(tone) => dot(k, tone),
        Sign::Check => icon(&icons::CHECK, IC_XS)
            .color(k.c.success.fg)
            .a11y_hidden(),
    }
    .key("sign")
}

/// A square with letters on it.
fn letters(size: f32, radius: f32, words: String, font: TextStyle, on: Color, fill: Color) -> El {
    row()
        .size(size, size)
        .center()
        .radius(radius)
        .fill(fill)
        .child(text(words).font(font).color(on).nowrap())
        .a11y_hidden()
}

/// `sidebar_list.rs`, `project_icon_sized`: the folder's initial. shortcut: the logo of a project is not in what the Host says yet.
fn initial(k: &Kit, folder: &str) -> El {
    let first = folder.chars().next().map(|c| c.to_uppercase().to_string());
    let font = TextStyle::new(PROJECT_ICON * 0.6, 700.0).lh(PROJECT_ICON);
    letters(
        PROJECT_ICON,
        PROJECT_ICON * 0.28,
        first.unwrap_or_default(),
        font,
        Color::WHITE,
        initial_fill(k.dark, folder),
    )
}

/// The person's plain avatar: the first letters of the name (`sidebar_footer.rs`, `initials`).
pub fn avatar(k: &Kit, name: &str) -> El {
    let words: Vec<&str> = name.split_whitespace().collect();
    let letters_of: String = match words.as_slice() {
        [one] => one.chars().take(2).collect(),
        all => all
            .iter()
            .take(2)
            .filter_map(|w| w.chars().next())
            .collect(),
    };
    letters(
        AVATAR,
        AVATAR_RADIUS,
        letters_of.to_uppercase(),
        TextStyle::new(AVATAR_TEXT, 600.0).lh(AVATAR),
        k.c.text_base,
        k.c.layer_03,
    )
}

/// The caret after a name that opens a menu, or before one that opens a list.
pub fn caret(k: &Kit, folded: bool) -> El {
    let turn = if folded {
        0.0
    } else {
        std::f32::consts::FRAC_PI_2
    };
    icon(&icons::CARET_RIGHT, IC_CARET)
        .color(k.c.text_faint)
        .rotate(turn)
        .motion(moves(k).fast())
        .a11y_hidden()
}

/// The caret as a button of its own, for a row that opens something else. Give it to [`tree_row`] and add `on_press`. The keyboard has the arrows
/// on the row.
pub fn caret_button(k: &Kit, key: &str, folded: bool, name: String) -> El {
    let e = row()
        .w(SP_3)
        .h(GLYPH_MD)
        .center()
        .radius(RAD_SM)
        .role("button")
        .label(name)
        .child(caret(k, folded));
    pressable(key, k.overlay_state(e, State::Rest, false, true))
}

/// The square of a selected session, in the place of its engine.
fn check(k: &Kit) -> El {
    let drawn = icon(&icons::CHECK, PICK_CHECK).color(k.c.text_contrast);
    row()
        .key("picked")
        .size(SP_4, SP_4)
        .center()
        .radius(RAD_SM)
        .fill(k.c.text_accent)
        .child(drawn)
        .a11y_hidden()
}

/// What can be done to the selected ones, under the list: how many they are, and the buttons.
pub fn selection_bar(k: &Kit, words: String, ends: impl IntoIterator<Item = El>) -> El {
    let words = text(words)
        .font(k.ty.text_small_medium)
        .color(k.c.text_base)
        .truncate();
    row()
        .key("selection")
        .w_full()
        .px(SP_3)
        .py(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_MD)
        .border(LINE, k.c.text_accent.alpha(0.35))
        .fill(k.c.layer_01)
        .transition(fade())
        .child(words.grow(1.0).shrink())
        .children(ends)
}

/// `list` names the tree, for the mark of the open row to slide. `end` goes after the words, a card's code for one; on a project or a
/// section it shows only while the pointer or the keyboard is there. `fold` is a project's [`caret_button`]. Add `on_press` to what this returns.
pub fn tree_row(
    k: &Kit,
    list: &str,
    key: &str,
    r: &TreeRow,
    fold: Option<El>,
    end: Option<El>,
) -> El {
    let on_hover = |e: El| e.group_opacity(if r.held { 1.0 } else { 0.0 }, 1.0);
    let section = r.of == Of::Section;
    let mark = (r.selected && !r.picked).then(|| {
        let bar = el()
            .pin(Some(MARK_LEFT), Some(SP_2), None, Some(SP_2))
            .w(MARK_W)
            .radius(MARK_W / 2.0)
            .fill(k.c.text_accent);
        el().key("mark")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RAD_ROW)
            .fill(k.c.pressed)
            .matched(format!("{list}-mark"))
            .matched_in_place()
            .matched_motion(moves(k).fast())
            .child(bar)
            .a11y_hidden()
    });
    // How it is at rest, and with the pointer on the row.
    let (font, rest, lit) = match r.of {
        Of::Section => (k.ty.small, k.c.text_faint, k.c.text_muted),
        Of::Project(_) => (k.ty.ui, k.c.text_base, k.c.text_base),
        Of::More => (k.ty.ui, k.c.text_faint, k.c.text_base),
        _ if r.selected || r.picked => (k.ty.ui_medium, k.c.text_base, k.c.text_base),
        _ => (k.ty.ui, k.c.text_muted, k.c.text_base),
    };
    let slot = |e: El| row().size(GLYPH_MD, GLYPH_MD).center().child(e);
    let (height, start, before) = match &r.of {
        Of::Section => (SECTION_H, SP_2, None),
        Of::Project(folder) => (ROW_LIST, SP_2, Some(initial(k, folder))),
        Of::Chat => {
            let faint = if r.selected { lit } else { k.c.text_faint };
            let drawn = icon(&icons::CHAT_CIRCLE, CHAT_ICON).color(faint);
            (ROW_LIST, SP_2, Some(drawn.a11y_hidden()))
        }
        Of::Session(engine) | Of::Agent(engine) => {
            let drawn = icons::engine(engine).unwrap_or(&icons::CHAT_CIRCLE);
            let drawn = icon(drawn, GLYPH).color(k.c.icon_muted).a11y_hidden();
            let (height, start) = match r.of {
                Of::Agent(_) => (ROW_AGENT, PAD_AGENT),
                _ => (ROW_LIST, PAD_SESSION),
            };
            (height, start, Some(slot(drawn)))
        }
        Of::More => (ROW_LIST, PAD_MORE, None),
    };
    let before = if r.picked {
        Some(slot(check(k)))
    } else {
        before
    };
    let small = |s: &String, color| text(s.clone()).font(k.ty.small).color(color).nowrap();
    let title = text(r.title.clone())
        .font(font)
        .color(rest)
        .group_color(lit)
        .truncate()
        .shrink();
    let calls = r.calls.as_ref().map(|s| small(s, k.c.warning.fg));
    let note = r.note.as_ref().map(|s| small(s, k.c.text_faint));
    let sign = r.sign.map(|s| sign(k, s));
    let line = || row().w_full().min_w(0.0).gap(SP_2).items_center();
    let inside = match r.of {
        Of::Section => line()
            .gap(SP_1)
            .child(title)
            .children(r.folded.map(|f| caret(k, f)))
            .child(el().grow(1.0))
            .children(note)
            .children(sign)
            .children(end.map(on_hover)),
        Of::Project(_) => {
            let place = row().w(SP_3).justify_center();
            line()
                .child(place.children(fold.or(r.folded.map(|f| caret(k, f)))))
                .children(before)
                .child(title.grow(1.0))
                .children(note)
                .children(sign)
                .children(end.map(on_hover))
        }
        Of::Agent(_) => {
            let under = line()
                .children(end)
                .child(el().grow(1.0))
                .children(calls)
                .children(note);
            let words = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(SP_1 / 2.0)
                .child(line().child(title.grow(1.0)).children(sign))
                .child(under);
            line().children(before).child(words)
        }
        _ => line()
            .children(before)
            .child(title.grow(1.0))
            .children(calls)
            .children(note)
            .children(end)
            .children(sign),
    };
    let over = r.drop.map(|d| {
        let line = el().key("drop").a11y_hidden();
        match d {
            Drop::Before => line
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(DROP_LINE)
                .fill(k.c.text_accent),
            Drop::After => line
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(DROP_LINE)
                .fill(k.c.text_accent),
            Drop::Into => line
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RAD_ROW)
                .border(DROP_LINE, k.c.text_accent),
        }
    });
    let level = match r.of {
        Of::Section | Of::Project(_) | Of::Chat => 1,
        _ => 2,
    };
    let base = row()
        .w_full()
        .h(height)
        .px(SP_2)
        .pl(start)
        .items_center()
        .radius(if section { RAD_SM } else { RAD_ROW })
        .role("treeitem")
        .level(level)
        .label(r.said.clone())
        .a11y_selected(r.selected || r.picked)
        .busy(r.saving)
        .focusable(true)
        .press_on_return()
        .hover_group();
    let base = match r.folded {
        Some(folded) => base.expanded(!folded),
        None => base,
    };
    let base = k.focus_ring_state(base, 2.0, -2.0, false);
    // A section only gets a darker name under the pointer.
    let base = if section {
        base
    } else {
        k.overlay_state(base, State::Rest, false, true)
    };
    let base = if r.picked {
        base.fill(k.c.pressed)
            .border(LINE, k.c.text_accent.alpha(0.45))
    } else {
        base
    };
    let base = base
        .children(mark)
        .child(k.disabled_dim(inside, r.saving))
        .children(over)
        .hover_delays(REST, REST_AWAY);
    pressable(key, base)
}

/// A line under an open row, or in the whole list, with nothing in it.
pub fn tree_note(k: &Kit, words: String) -> El {
    let words = text(words)
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap()
        .w_full();
    row().w_full().min_h(SECTION_H).pl(SP_5).child(words)
}

/// The summary of the part keyed `anchor`, beside it: a name and lines about it.
pub fn summary<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    anchor: &str,
    title: String,
    lines: Vec<String>,
    close: impl Fn(&mut S) + 'static,
) {
    let before = layer.len();
    let name = text(title.clone())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .w_full();
    let lines = lines.into_iter().map(|l| {
        text(l)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .max_lines(4)
            .w_full()
    });
    HoverCard::new("summary")
        .anchor_key(anchor)
        .placement(Placement::Right)
        .width(SUMMARY_W)
        .open(true)
        .label(title)
        .on_escape(move |s: &mut S, _| close(s))
        .child(
            col()
                .w_full()
                .padding(SP_3)
                .gap(SP_1)
                .child(name)
                .children(lines),
        )
        .build_overlay(k, layer);
    grow_last(k, layer, before, rune::Vec2::new(0.0, 0.0));
}
