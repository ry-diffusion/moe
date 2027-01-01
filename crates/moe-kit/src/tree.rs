//! The rows of the sidebar, with the measures and the colours of the current one (`crates/moe-ui/src/sidebar.rs`), and the summary that shows
//! beside a row.

use rune::{
    Color, Cycle, El, Icon, Image, LoopSpec, SurfaceFit, TextStyle, col, el, icon, row, text,
};
use rune_kit::{HoverCard, Kit, Placement, State};

use crate::button::pressable;
use crate::controls::{Tone, ink};
use crate::icons;
use crate::motion::{fade, grow_last, moves};
use crate::values::{
    CHAT_ICON, DOT_ROW, DROP_LINE, GCOL_DOT, GCOL_GLYPH, GCOL_LOGO, GCOL_RING, GCOL_TILE, GLYPH,
    GLYPH_MD, Hue, IC_CARET, IC_XS, LINE, PAD_AGENT, PAD_MORE, PAD_SESSION, PICK_CHECK,
    PROJECT_ICON, PULSE, PULSE_PERIOD, PULSE_STEPS, RAD_MD, RAD_ROW, RAD_SM, RESET_ICON, REST,
    REST_AWAY, ROW_AGENT, ROW_LIST, ROW_PLACE, SECTION_H, SP_1, SP_2, SP_3, SP_4, SP_5, SUMMARY_W,
    hue, initial_fill, roles,
};

/// What a row says at a glance. Only the dot of what is at work moves, so a still window asks for no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Dot(Tone),
    /// The dot of what is at work, which breathes.
    Working,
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
    /// A place of the open project, with the icon of this file name.
    Place(&'static str),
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
    /// The model of a card's agent, first on its second line.
    pub model: Option<String>,
    /// When the usage limit that holds its work ends.
    pub reset: Option<String>,
    /// How long ago something happened in it.
    pub ago: Option<String>,
    /// A project whose orchestrator failed: a red dot before what it says.
    pub failed: bool,
    pub selected: bool,
    /// It is one of the ones selected to do something to all of them.
    pub picked: bool,
    /// It changed here and the Host was not heard yet.
    pub saving: bool,
    pub drop: Option<Drop>,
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
            model: None,
            reset: None,
            ago: None,
            failed: false,
            selected: false,
            picked: false,
            saving: false,
            drop: None,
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

/// A dot that breathes while what it is of goes on; still, and at full strength, with Reduce Motion.
pub fn working_dot(k: &Kit) -> El {
    let dot = dot(k, Tone::Accent);
    if moves(k).reduced {
        return dot;
    }
    dot.looping(LoopSpec::cycle(Cycle {
        period: PULSE_PERIOD,
        phase: 0.0,
        stops: &PULSE,
        still: 1.0,
        fps: PULSE_STEPS / PULSE_PERIOD,
    }))
}

fn sign(k: &Kit, s: Sign) -> El {
    match s {
        Sign::Dot(tone) => dot(k, tone),
        Sign::Working => working_dot(k),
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

/// `sidebar_list.rs`, `project_icon_sized`: a project's logo, in the square of its initial.
pub fn logo(image: &Image, size: f32) -> El {
    el().size(size, size)
        .radius(size * 0.28)
        .pixels_fit(image.pixels(), SurfaceFit::Fit)
        .a11y_hidden()
}

/// `sidebar_list.rs`, `project_icon_sized`: the folder's initial, for a project without a logo.
pub(crate) fn initial(k: &Kit, folder: &str, size: f32) -> El {
    let first = folder.chars().next().map(|c| c.to_uppercase().to_string());
    let font = TextStyle::new(size * 0.6, 700.0).lh(size);
    letters(
        size,
        size * 0.28,
        first.unwrap_or_default(),
        font,
        Color::WHITE,
        initial_fill(k.dark, folder),
    )
}

/// The logo of a project, or the initial of its folder while it has none.
pub fn project_mark(k: &Kit, folder: &str, image: Option<&Image>, size: f32) -> El {
    image
        .filter(|i| i.is_ready())
        .map_or_else(|| initial(k, folder, size), |i| logo(i, size))
}

/// The person of the account, round: their photo, or the first letter of their name until it is here. With no name it is a guest.
pub fn face(k: &Kit, name: Option<&str>, photo: Option<&Image>, size: f32) -> El {
    if let Some(photo) = photo.filter(|i| i.is_ready()) {
        return el()
            .size(size, size)
            .radius(size / 2.0)
            .pixels_fit(photo.pixels(), SurfaceFit::Fill)
            .a11y_hidden();
    }
    let Some(name) = name else {
        return row()
            .size(size, size)
            .center()
            .radius(size / 2.0)
            .fill(k.c.layer_03)
            .child(icon(&icons::USER, size * 0.55).color(k.c.icon_base))
            .a11y_hidden();
    };
    let first = name.chars().next().map(|c| c.to_uppercase().to_string());
    letters(
        size,
        size / 2.0,
        first.unwrap_or_default(),
        TextStyle::new(size * 0.45, 600.0).lh(size),
        k.c.submit_fg,
        k.c.bg_accent,
    )
}

/// The same person in the square of a mark, where the ones beside it are marks of engines.
pub fn portrait(k: &Kit, name: &str, photo: Option<&Image>, size: f32) -> El {
    if let Some(photo) = photo.filter(|i| i.is_ready()) {
        return el()
            .size(size, size)
            .radius(size * 0.28)
            .pixels_fit(photo.pixels(), SurfaceFit::Fill)
            .a11y_hidden();
    }
    let first = name.chars().next().map(|c| c.to_uppercase().to_string());
    letters(
        size,
        size * 0.28,
        first.unwrap_or_default(),
        TextStyle::new(size * 0.5, 600.0).lh(size),
        roles(k).on_secondary_container,
        roles(k).secondary_container,
    )
}

/// The mark of who speaks when it is no person: the one of its engine, in its own colours.
pub fn engine_mark(k: &Kit, drawn: Option<&'static Icon>, size: f32) -> El {
    let mark = match drawn {
        Some(own) => icon(own, size * 0.66),
        None => icon(&icons::ROBOT, size * 0.66).color(k.c.icon_muted),
    };
    row()
        .size(size, size)
        .center()
        .radius(size * 0.28)
        .fill(roles(k).container_high)
        .child(mark)
        .a11y_hidden()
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

/// A part of a row that shows only while the pointer or the keyboard is on the row.
pub fn on_hover(e: El) -> El {
    e.group_opacity(0.0, 1.0)
}

/// The part that gives its place to them: it leaves while the pointer is on the row.
pub fn off_hover(e: El) -> El {
    e.group_opacity(1.0, 0.0)
}

fn of_icon(file: &str) -> Hue {
    match file {
        "git-branch" => Hue::Pink,
        "git-fork" => Hue::Teal,
        "terminal-window" => Hue::Green,
        "globe-simple" => Hue::Teal,
        "laptop" => Hue::Yellow,
        "tree-structure" | "code" | "arrows-left-right" => Hue::Purple,
        "bookmark-simple" => Hue::Pink,
        "folder-simple" => Hue::Orange,
        "lightning" => Hue::Yellow,
        "clock" | "archive" => Hue::Purple,
        _ => Hue::Red,
    }
}

/// `list` names the tree, for the mark of the open row to slide. `end` goes after the words, a card's code for one; what can give
/// way to the title is a part of its own there. `fold` is a project's
/// [`caret_button`]. Add `on_press` to what this returns.
pub fn tree_row(
    k: &Kit,
    list: &str,
    key: &str,
    r: &TreeRow,
    fold: Option<El>,
    image: Option<&Image>,
    end: Vec<El>,
) -> El {
    let section = r.of == Of::Section;
    let mark = (r.selected && !r.picked).then(|| {
        el().key("mark")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RAD_ROW)
            .fill(roles(k).secondary_container)
            .matched(format!("{list}-mark"))
            .matched_in_place()
            .matched_motion(moves(k).fast())
            .a11y_hidden()
    });
    // How it is at rest, and with the pointer on the row.
    let (font, rest, lit) = match r.of {
        Of::Section => {
            let ink = hue(k.dark, Hue::Orange);
            (k.ty.small_medium, ink, ink)
        }
        Of::Project(_) => (k.ty.ui, k.c.text_base, k.c.text_base),
        Of::More => (k.ty.ui, k.c.text_faint, k.c.text_base),
        _ if r.selected || r.picked => {
            let on = roles(k).on_secondary_container;
            (k.ty.ui_medium, on, on)
        }
        _ => (k.ty.ui, k.c.text_muted, k.c.text_base),
    };
    let slot = |e: El| row().size(GLYPH_MD, GLYPH_MD).center().child(e);
    let (height, start, before) = match &r.of {
        Of::Section => (SECTION_H, SP_2, None),
        Of::Project(folder) => (
            ROW_LIST,
            SP_2,
            Some(project_mark(k, folder, image, PROJECT_ICON)),
        ),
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
        Of::Place(file) => {
            let drawn = icons::ALL.iter().find(|(name, _)| name == file);
            let drawn = drawn.map(|(_, i)| {
                icon(i, GLYPH)
                    .color(hue(k.dark, of_icon(file)))
                    .a11y_hidden()
            });
            (ROW_PLACE, SP_2, drawn.map(slot))
        }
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
    // A card's agent that failed says so in the colour of its dot.
    let called = if r.failed && matches!(r.of, Of::Agent(_)) {
        k.c.danger.fg
    } else {
        k.c.warning.fg
    };
    let calls = r.calls.as_ref().map(|s| small(s, called));
    let note = r.note.as_ref().map(|s| small(s, k.c.text_faint));
    let sign = r.sign.map(|s| sign(k, s));
    let faint = if r.selected || r.picked {
        k.c.text_muted
    } else {
        k.c.text_faint
    };
    let ago = r.ago.as_ref().map(|s| small(s, faint));
    let model = r.model.as_ref().map(|s| small(s, faint));
    let reset = r.reset.as_ref().map(|s| {
        let clock = icon(&icons::CLOCK, RESET_ICON)
            .color(k.c.warning.fg)
            .a11y_hidden();
        let words = small(s, k.c.warning.fg);
        row().gap(SP_1).items_center().child(clock).child(words)
    });
    let failed = r.failed.then(|| dot(k, Tone::Danger).key("failed"));
    let line = || row().w_full().min_w(0.0).gap(SP_2).items_center();
    let inside = match r.of {
        Of::Section => line()
            .gap(SP_1)
            .child(title)
            .children(r.folded.map(|f| caret(k, f)))
            .child(el().grow(1.0))
            .children(note)
            .children(sign)
            .children(end),
        Of::Project(_) => {
            let place = row().w(SP_3).justify_center();
            line()
                .child(place.children(fold.or(r.folded.map(|f| caret(k, f)))))
                .children(before)
                // The title counts with all its width, so what is after it gives way first. `grow` would count it as nothing.
                .child(title)
                .child(el().grow(1.0).ml(-SP_2))
                .children(note)
                .children(reset)
                .children(failed)
                .children(sign)
                .children(end)
        }
        Of::Agent(_) => {
            // No word of this line is ever cut: what does not fit leaves whole. The model gives way to words that call and to the
            // limit, and the limit gives way to the words.
            let model = model.filter(|_| calls.is_none() && reset.is_none());
            let reset = reset.filter(|_| calls.is_none());
            let about = row()
                .grow(1.0)
                .gap(SP_2)
                .items_center()
                .children(model)
                .children(end)
                .children(reset);
            let under = line().child(about).children(calls).children(ago);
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
            .children(reset)
            .children(ago)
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
        Of::Section | Of::Project(_) | Of::Chat | Of::Place(_) => 1,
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
        base.fill(roles(k).secondary_container)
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

/// An icon of the column of projects: a tile with an icon or the mark of a project, inverted while the list is of it, with a dot for what goes on in
/// it. `waits` is the colour of the dot: what waits for the person wins over what is at work.
pub struct Tile<'a> {
    pub name: String,
    pub glyph: Glyph<'a>,
    pub on: bool,
    pub waits: Option<bool>,
}

pub enum Glyph<'a> {
    Icon(&'static Icon),
    /// The folder of a project, and its logo.
    Project(&'a str, Option<&'a Image>),
}

/// `press` puts on the tile what a press of it does: the dot beside it is not part of what is pressed.
pub fn group_tile(k: &Kit, key: &str, t: Tile, press: impl FnOnce(El) -> El) -> El {
    let c = &k.c;
    let ink = if t.on {
        roles(k).on_primary_container
    } else {
        c.text_muted
    };
    let glyph = match t.glyph {
        Glyph::Icon(drawn) => icon(drawn, GCOL_GLYPH).color(ink).a11y_hidden(),
        Glyph::Project(folder, image) => project_mark(k, folder, image, GCOL_LOGO),
    };
    let look = row()
        .size(GCOL_TILE, GCOL_TILE)
        .radius(GCOL_TILE / 2.0)
        .motion(moves(k).fast())
        .items_center()
        .justify_center()
        .role("button")
        .label(t.name.clone())
        .a11y_selected(t.on)
        .focusable(true)
        .press_on_return()
        .child(glyph);
    let look = if t.on {
        look.fill(roles(k).primary_container)
    } else {
        look.fill(c.layer_03).hover_fill(c.pressed)
    };
    let look = k.focus_ring(look, LINE, 0.0).help(t.name);
    let dot = t.waits.map(|waits| {
        let ink = if waits { c.warning.fg } else { c.info.fg };
        let off = (GCOL_DOT - GCOL_RING) / 2.0 - LINE;
        row()
            .pin(None, Some(off), Some(off), None)
            .size(GCOL_RING, GCOL_RING)
            .radius(GCOL_RING / 2.0)
            .fill(c.bg_deep)
            .items_center()
            .justify_center()
            .a11y_hidden()
            .child(
                el().size(GCOL_DOT, GCOL_DOT)
                    .radius(GCOL_DOT / 2.0)
                    .fill(ink),
            )
    });
    // The dot goes over the corner, outside of what is pressed.
    el().key(format!("{key}-box"))
        .size(GCOL_TILE, GCOL_TILE)
        .child(press(crate::button::pressable(key, look)))
        .children(dot)
}
