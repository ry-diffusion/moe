//! The box where a message is written, with the look of the current interface (`moe-ui`: `composer.rs`, `file_chip.rs`): what is over the box, the
//! box and the row under it. The caller brings the words and what each part does.

use rune::{
    Color, Easing, El, Icon, Image, LoopSpec, PointerEvent, Shadow, SurfaceFit, TextStyle, Tx,
    Vec2, col, el, icon, row, text,
};
use rune_kit::{
    Button, HoverCard, IconButton, IconButtonVariant, Kit, Placement, PopupItem, PopupList,
    ProgressCircle, TextArea, TextAreaMetrics,
};

use crate::button::{ROUND, pressable, quiet, springy};
use crate::check::CUT;
use crate::floating::box_surface;
use crate::icons;
use crate::motion::{fade, grow, grow_last, moves};
use crate::values::*;

/// How many lines the box shows before it scrolls.
const LINES: usize = 12;

/// How much of the main colour the ground of the box takes while something goes on, and the least of it that is filled.
const GOING_FILL: f32 = 0.3;
/// The light that passes over it, and the seconds it takes.
const GOING_LIGHT: f32 = 0.35;
const GOING_SECS: f64 = 2.8;
const GOING_LEAST: f32 = 0.03;

/// How a button of the box is dressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dress {
    /// Only its icon until the pointer is on it.
    Quiet,
    /// With a line around it.
    Outlined,
    /// Filled with the main colour of the app: what is pressed most.
    Solid,
}

/// A button inside the box. `off` is why it does nothing now.
pub fn tool(
    k: &Kit,
    key: &str,
    drawn: &'static Icon,
    name: String,
    dress: Dress,
    off: bool,
    act: impl FnOnce(IconButton) -> IconButton,
) -> El {
    let mut own = k.clone();
    if let Some(m) = &mut own.metrics.icon_button {
        let icon = if dress == Dress::Quiet { IC_MD } else { IC_SM };
        for m in [
            &mut m.mini,
            &mut m.small,
            &mut m.regular,
            &mut m.large,
            &mut m.extra_large,
        ] {
            m.icon = icon;
        }
    }
    let c = &k.c;
    let (words, hover, faint) = (c.text_base, c.hover, c.text_faint);
    let (main, on_main) = (roles(k).primary_container, roles(k).on_primary_container);
    let (fill, line) = (c.layer_03, c.border_base);
    let b = IconButton::new(drawn).label(name);
    let b = match dress {
        Dress::Quiet => b.variant(IconButtonVariant::GhostMuted),
        Dress::Outlined => b.variant(IconButtonVariant::Ghost).skin_with(move |mut s| {
            (s.fill, s.hover, s.icon) = (hover, fill, words);
            s.ring = Some((LINE, line));
            s
        }),
        Dress::Solid => b.variant(IconButtonVariant::Ghost).skin_with(move |mut s| {
            (s.fill, s.icon) = if off {
                (hover.alpha(hover.a * OFF_FILL), faint.alpha(OFF_INK))
            } else {
                (main, on_main)
            };
            s.hover = on_main.alpha(SOLID_HOVER);
            s
        }),
    };
    let b = if off { b.aria_disabled(true) } else { act(b) };
    springy(k, key, b.build(&own), ROUND, RAD_SM)
}

/// The field itself: no box of its own, and as tall as its words up to [`LINES`].
pub fn words(k: &Kit, area: TextArea) -> El {
    let mut own = k.clone();
    let style = TextStyle {
        line_height: LEAD_MD,
        ..k.ty.ui
    };
    own.metrics.text_area = Some(TextAreaMetrics {
        padding: 0.0,
        style,
    });
    let area = area.plain().auto_grow(1, LINES).width(None);
    area.scroll_bar(true).build(&own)
}

/// The box: what is attached, and under it the row with the field between its buttons. With `many` lines the buttons stay beside the last one.
/// `over`: files are being dragged over it. `going`: something the conversation waits for goes on, and how far it is when that is known.
pub fn frame(
    k: &Kit,
    over: bool,
    going: Option<Option<f32>>,
    many: bool,
    attached: Option<El>,
    before: Option<El>,
    field: El,
    after: Vec<El>,
) -> El {
    let c = &k.c;
    let line = row()
        .w_full()
        .min_w(0.0)
        .gap(SP_3)
        .padding(SP_3)
        .children(before)
        .child(row().grow(1.0).min_w(0.0).child(field.w_full()))
        .child(row().gap(SP_1).items_center().children(after));
    let line = if many {
        line.items_end()
    } else {
        line.items_center()
    };
    let look = chat_look(k);
    let drop = k.elevation.raised.first().copied();
    let drop = drop.map(|s| match look.composer_shadow {
        Some((y, blur, alpha)) => Shadow {
            y,
            blur,
            color: Color::srgb(0x000000).alpha(alpha),
            ..s
        },
        None => s,
    });
    let frame = col()
        .w_full()
        .radius(look.composer_radius)
        .motion(moves(k).fast());
    let frame = if over {
        let base = look.composer_fill.unwrap_or(c.layer_01);
        let fill = rune_kit::over(c.text_accent.alpha(OVER_FILL), base);
        frame.border(LINE, c.text_accent).fill(fill)
    } else {
        box_surface(k, frame.border(LINE, c.border_base))
    };
    let frame = frame
        .children(going.map(|of| filled(k, of, look.composer_radius)))
        .children(attached.map(|a| a.px(SP_3).pt(SP_3).pb(SP_1)))
        .child(line);
    match drop {
        Some(s) => frame.shadow(s.y, s.blur, s.color),
        None => frame,
    }
}

/// The ground of the box as a progress bar: filled up to where the work is, or all of it when nobody knows how far that is, with a light that
/// passes over it while the work goes on.
fn filled(k: &Kit, of: Option<f32>, radius: f32) -> El {
    let ink = roles(k).primary_container;
    let light = ink.alpha(GOING_LIGHT);
    let along = std::f32::consts::FRAC_PI_2;
    let passes = (!moves(k).reduced).then(|| {
        el().key("passes")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .linear_gradient(
                along,
                [(0.0, ink.alpha(0.0)), (0.5, light), (1.0, ink.alpha(0.0))],
            )
            .looping(
                LoopSpec::slide(GOING_SECS, [-1.0, 0.0], [1.0, 0.0])
                    .easing(Easing::EASE_IN_OUT)
                    .fps(LOOP_RATE),
            )
    });
    // It comes up to its colour little by little: the end is where the eye goes.
    let ground = [
        (0.0, ink.alpha(GOING_FILL / 2.0)),
        (1.0, ink.alpha(GOING_FILL)),
    ];
    let far = row()
        .key("far")
        .h_full()
        .w_frac(of.map_or(1.0, |of| of.clamp(GOING_LEAST, 1.0)))
        .clip_rounded(radius)
        .linear_gradient(along, ground)
        .motion(moves(k).slow())
        .children(passes);
    row()
        .key("composer-going")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_rounded(radius)
        .transition(fade())
        .inert()
        .a11y_hidden()
        .child(far)
}

/// What is attached, over the words: the pictures and then the files.
pub fn attached(pieces: Vec<El>) -> El {
    row()
        .key("composer-attached")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .gap(SP_2)
        .items_center()
        .children(pieces)
}

/// A round button of something attached. The one that takes a picture out is on its corner, and dark, to be seen over any picture.
pub fn round(
    k: &Kit,
    key: &str,
    drawn: &'static Icon,
    name: String,
    on_picture: bool,
    act: impl FnOnce(IconButton) -> IconButton,
) -> El {
    let mut own = k.clone();
    if let Some(m) = &mut own.metrics.icon_button {
        for m in [
            &mut m.mini,
            &mut m.small,
            &mut m.regular,
            &mut m.large,
            &mut m.extra_large,
        ] {
            (m.size, m.icon) = (GLYPH_MD, IC_XS);
        }
    }
    let (words, page) = (k.c.text_base, k.c.bg_base);
    let b = IconButton::new(drawn).label(name.clone());
    let b = b.variant(IconButtonVariant::GhostMuted);
    let b = if on_picture {
        b.skin_with(move |mut s| {
            (s.fill, s.icon, s.hover) = (words, page, page.alpha(SOLID_HOVER));
            s
        })
    } else {
        b
    };
    let half = GLYPH_MD / 2.0;
    springy(k, key, act(b).build(&own), half, half).help(name)
}

/// How a piece comes in, and goes to where another one was.
fn comes(k: &Kit, e: El) -> El {
    e.motion(moves(k).fast())
        .transition(grow(k, 0.9, Vec2::new(0.5, 1.0)))
}

/// A picture that is attached, whole; a square while it is not ready. `opens` makes it a button, to be seen large.
pub fn picture(
    k: &Kit,
    key: &str,
    name: String,
    image: Option<&Image>,
    opens: impl FnOnce(El) -> El,
    detach: El,
) -> El {
    let ready = image.filter(|i| i.is_ready());
    let size = ready.and_then(|i| {
        i.intrinsic_size()
            .or(i.size().map(|[w, h]| [w as f32, h as f32]))
    });
    let size = size.filter(|[w, h]| *w > 0.0 && *h > 0.0);
    let [w, h] = size.unwrap_or([PIECE_H, PIECE_H]).map(|side| side * ZOOM);
    let fit = (PIECE_H / w).min(PIECE_H / h).min(1.0);
    // Never so small that the button covers it.
    let cell = el()
        .role("img")
        .label(name)
        .size((w * fit).max(GLYPH_LG), (h * fit).max(GLYPH_LG))
        .radius(RAD_MD)
        .border(LINE, k.c.border_base)
        .fill(k.c.layer_03);
    let cell = match ready {
        Some(i) => cell.pixels_fit(i.pixels(), SurfaceFit::Fit),
        None => cell,
    };
    let corner = (w * fit).max(GLYPH_LG) - GLYPH_MD + SP_2;
    let piece = el().key(key).child(opens(cell));
    comes(k, piece.child(detach.absolute(corner, -SP_2)))
}

/// A file that is attached.
pub struct Pill {
    pub icon: &'static Icon,
    pub name: String,
    pub about: String,
    /// All that the pointer on it says.
    pub tip: String,
    /// The agent may not reach it.
    pub warns: bool,
}

/// `open` is what a press on it does, when it can be opened here; `after` are its buttons.
pub fn pill(
    k: &Kit,
    key: &str,
    p: Pill,
    open: Option<impl FnOnce(Button) -> Button>,
    after: Vec<El>,
) -> El {
    let c = &k.c;
    let (ink, line) = if p.warns {
        (c.warning.fg, c.warning.fg)
    } else {
        (c.text_faint, c.border_base)
    };
    let (drawn, warns) = (p.icon, p.warns);
    let (words, faint, amber) = (c.text_base, c.text_faint, c.warning.fg);
    let (small, tiny) = (k.ty.small, k.ty.text_small);
    let name = p.name.clone();
    let about = p.about;
    let face = move || {
        let lines = col()
            .min_w(0.0)
            .shrink()
            .child(text(name.clone()).font(small).color(words).truncate())
            .child(text(about.clone()).font(tiny).color(faint).truncate());
        let warning = warns.then(|| icon(&icons::WARNING_CIRCLE, IC_MD).color(amber));
        row()
            .min_w(0.0)
            .shrink()
            .gap(SP_2)
            .items_center()
            .trace_name(CUT)
            .child(icon(drawn, PILL_ICON).color(ink).a11y_hidden())
            .child(lines)
            .children(warning.map(El::a11y_hidden))
    };
    let face = match open {
        Some(open) => {
            let b = Button::new(p.name).label_with(move |_, _| face());
            quiet(k, &format!("{key}-open"), open(b))
                .h(LEAD_MD + LEAD_SM)
                .px(0.0)
                .min_w(0.0)
                .shrink()
        }
        None => face(),
    };
    let pill = row()
        .key(key)
        .max_w(PILL_W)
        .gap(SP_2)
        .pl(SP_3)
        .pr(SP_2)
        .py(SP_2)
        .items_center()
        .radius((LEAD_MD + LEAD_SM) / 2.0 + SP_2)
        .border(LINE, line)
        .fill(c.hover.alpha(c.hover.a * PILL_FILL))
        .child(face.help(p.tip))
        .children(after);
    comes(k, pill)
}

/// A line of what "/" or "@" lists: its name as it is written, and what it is.
pub struct Offer {
    pub name: String,
    pub about: String,
}

/// The list over the box, with the line `at` lit and kept in sight. The keyboard stays in the box, so the caller moves `at`. With no line it says
/// `none`. A line is keyed `offered-option-<place>`; both `on_active` and `on_choose` get the place.
pub fn offered<S: 'static>(
    k: &Kit,
    label: String,
    none: String,
    lines: Vec<Offer>,
    at: usize,
    on_active: impl Fn(&mut S, usize) + 'static,
    on_choose: impl Fn(&mut S, usize, &mut Tx) + 'static,
    on_close: impl Fn(&mut S) + 'static,
) -> El {
    let c = &k.c;
    let lines = lines.into_iter().enumerate().map(|(n, line)| {
        let name = text(line.name.clone()).font(k.ty.ui).color(c.text_base);
        let about = text(line.about).font(k.ty.text_small).color(c.text_faint);
        let drawn = row()
            .w_full()
            .min_w(0.0)
            .gap(SP_3)
            .items_center()
            .trace_name(CUT)
            .child(row().shrink().min_w(0.0).child(name.truncate()))
            .child(row().grow(1.0).min_w(0.0).child(about.truncate()));
        PopupItem::new(n.to_string(), line.name)
            .label_with(drawn)
            .height(ROW_LIST)
    });
    let list = PopupList::new("offered", "")
        .items(lines)
        .active(Some(at))
        .max_height(OFFERED_H)
        .label(label)
        .empty_message(none)
        .on_active(on_active)
        .on_choose(move |s: &mut S, id: &str, tx: &mut Tx| {
            if let Ok(n) = id.parse() {
                on_choose(s, n, tx);
            }
        })
        .build_list(k);
    let card = col()
        .key("composer-offered")
        .w_full()
        .padding(SP_1)
        .radius(RAD_LG)
        .border(LINE, c.border_base)
        .preserve_focus_on_press(true)
        // A press anywhere else closes it, and does what it does there too.
        .on_any_press(move |s: &mut S, _, p: PointerEvent, _: &mut Tx| {
            if p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h {
                on_close(s);
            }
        })
        .child(list);
    let card = box_surface(k, card);
    let card = match k.elevation.raised.first() {
        Some(s) => card.shadow(s.y, s.blur, s.color),
        None => card,
    };
    // It comes from the box under it.
    above(k, card).transition(grow(k, 0.96, Vec2::new(0.5, 1.0)))
}

/// What is pinned over the box. Between the two there is the page, and not the slice of a line that passes under them: up to behind the corners of
/// both.
pub fn above(k: &Kit, e: El) -> El {
    let corner = chat_look(k).composer_radius;
    let ground = el()
        .pin(Some(0.0), None, Some(0.0), Some(-corner))
        .h(RAD_LG + SP_2 + corner)
        .fill(k.c.bg_base);
    col().w_full().pb(SP_2).child(ground).child(e)
}

/// What has to be seen, in lines right over the box, on one surface: the conversation passes under it.
pub fn strip(k: &Kit, lines: Vec<El>) -> El {
    let strip = col()
        .key("composer-strip")
        .w_full()
        .py(SP_1)
        .radius(RAD_LG)
        .border(LINE, k.c.border_base)
        .children(lines);
    above(k, box_surface(k, strip))
}

/// The row under the box, always one line: the facts of where the conversation is, the buttons beside them, and at the end what runs it. What
/// does not fit is cut: the first two before the last, and never a button to less than its icon.
pub fn chin(facts: Vec<El>, buttons: Vec<El>, right: Vec<El>) -> El {
    // A button has room of its own around its words.
    let facts = facts.into_iter().map(|e| e.mr(SP_3 - SP_1));
    let buttons = buttons.into_iter();
    let buttons = buttons.map(|e| e.min_w(GLYPH_LG).shrink_by(GIVES_WAY));
    row()
        .key("composer-chin")
        .w_full()
        .h(GLYPH_LG)
        .mt(SP_2)
        .px(SP_1)
        .gap(SP_1)
        .items_center()
        .children(facts)
        .children(buttons)
        .child(el().grow(1.0))
        .children(right)
}

/// A fact of that row. `faint` is the second one; its words are cut when there is no room. `short`: only the icon, and the words are its help.
pub fn fact(
    k: &Kit,
    key: &str,
    drawn: &'static Icon,
    words: String,
    (faint, short): (bool, bool),
) -> El {
    let c = &k.c;
    let ink = if faint { c.text_faint } else { c.text_muted };
    if short {
        let alone = icon(drawn, IC_SM).color(ink).label(words.clone());
        return row().key(key).child(alone).help(words);
    }
    let said = text(words.clone())
        .font(k.ty.text_small)
        .color(ink)
        .truncate();
    let line = row()
        .key(key)
        .min_w(0.0)
        .shrink_by(GIVES_WAY)
        .gap(SP_1)
        .items_center()
        .trace_name(CUT)
        .child(icon(drawn, IC_SM).color(ink).a11y_hidden())
        .child(row().min_w(0.0).shrink().child(said))
        .help(words);
    if faint {
        line.max_w(CHIN_BRANCH_W)
    } else {
        line
    }
}

/// A button of that row, which opens a menu: `name` is all it says, `lead` what is drawn before the words, and its size. `leaving`: what it shows was picked
/// and the Host did not take it yet.
pub fn picker(
    k: &Kit,
    key: &str,
    name: String,
    lead: Option<(&'static Icon, f32)>,
    words: String,
    (muted, leaving): (bool, bool),
    act: impl FnOnce(Button) -> Button,
) -> El {
    let c = &k.c;
    let (ink, caret) = (if muted { c.text_muted } else { c.text_base }, c.text_faint);
    let font = k.ty.text_small;
    let said = name.clone();
    let look = Button::new(name).label_with(move |_, _| {
        let caret = muted.then(|| icon(&icons::CARET_DOWN, IC_XS).color(caret));
        row()
            .gap(SP_1)
            .items_center()
            .children(lead.map(|(drawn, size)| {
                let own = icons::is_engine(drawn);
                let drawn = icon(drawn, size).a11y_hidden();
                if own { drawn } else { drawn.color(ink) }
            }))
            .child(
                text(words.clone())
                    .font(font)
                    .color(ink)
                    .truncate()
                    .shrink(),
            )
            .children(caret)
            .min_w(0.0)
            .shrink()
    });
    let button = quiet(k, key, act(look)).h(ASK_BUTTON_H).px(SP_2);
    // What says where it runs gives way to the model and the mode when a pane is beside the conversation; resting on it says it whole.
    let button = if muted {
        button.min_w(GLYPH_LG).shrink().help(said)
    } else {
        button.min_w(GLYPH_LG).shrink()
    }
    .trace_name(CUT);
    if leaving {
        button.opacity(LEAVING)
    } else {
        button
    }
}

/// A button of that row with `lead` before its words, that opens no menu. Add `on_press` to what this returns.
pub fn chip(k: &Kit, key: &str, name: String, lead: El, words: String) -> El {
    let c = &k.c;
    let words = text(words)
        .font(k.ty.text_small)
        .color(c.text_muted)
        .truncate()
        .shrink();
    let look = row()
        .h(ASK_BUTTON_H)
        .min_w(GLYPH_LG)
        .shrink()
        .px(SP_2)
        .gap(SP_1)
        .items_center()
        .radius(RAD_SM)
        .hover_fill(c.hover)
        .role("button")
        .label(name.clone())
        .focusable(true)
        .press_on_return()
        .child(lead)
        .child(words)
        .help(name);
    pressable(key, k.focus_ring(look, LINE, 0.0))
}

/// The tasks of the conversation on one line (`tasks_chip.rs`, the setting "Linha completa"): each piece after its sign, a dot between. It is cut
/// when there is no room. Add `on_press` to what this returns.
pub fn full_line(k: &Kit, key: &str, name: String, parts: Vec<(Option<El>, String)>) -> El {
    let c = &k.c;
    let ink = |words: String, ink| text(words).font(k.ty.text_small).color(ink);
    let pieces = parts
        .into_iter()
        .enumerate()
        .flat_map(|(n, (lead, words))| {
            let dot = (n > 0).then(|| ink("·".into(), c.text_faint));
            let words = ink(words, c.text_muted).truncate().min_w(0.0).shrink();
            [dot, lead, Some(words)]
        });
    let look = row()
        .h(ASK_BUTTON_H)
        .min_w(GLYPH_LG)
        .max_w(TASKS_FULL_W)
        .shrink()
        .px(SP_2)
        .gap(SP_1)
        .items_center()
        .radius(RAD_SM)
        .hover_fill(c.hover)
        .role("button")
        .label(name.clone())
        .focusable(true)
        .press_on_return()
        .trace_name(CUT)
        .children(pieces.flatten())
        .help(name);
    pressable(key, k.focus_ring(look, LINE, 0.0))
}

/// The colour of a share that is used: the ring, its panel and the limits of the plan.
fn use_ink(k: &Kit, share: f32) -> Color {
    let c = &k.c;
    if share > USE_RED {
        c.danger.fg
    } else if share > USE_AMBER {
        c.warning.fg
    } else {
        c.text_accent
    }
}

/// How full the model's window is, from 0 to 1. `turn` is told when the pointer or the keyboard comes and goes: [`usage`] shows meanwhile.
pub fn ring<S: 'static>(
    k: &Kit,
    name: String,
    full: f32,
    turn: impl Fn(&mut S, bool, &mut Tx) + Clone + 'static,
) -> El {
    let ring = ProgressCircle::new(full)
        .size(RING)
        .thickness(RING_LINE)
        .color(use_ink(k, full))
        .label(name)
        .build(k);
    let ring = row()
        .key("composer-ring")
        .size(GLYPH_LG, GLYPH_LG)
        .radius(GLYPH_LG / 2.0)
        .center()
        .focusable(true)
        .on_hover_change(turn.clone())
        .on_focus_change(turn)
        .child(ring);
    k.focus_ring(ring, LINE, 0.0)
}

/// A part of the model's window: `name` is the agent's, which gives its colour, and `label` ours.
pub struct UsePart {
    pub name: String,
    pub label: String,
    pub tokens: String,
    pub share: f32,
    /// "used", "free" or "deferred".
    pub kind: String,
}

/// A limit of the account's plan.
pub struct UseLimit {
    pub label: String,
    pub resets: Option<String>,
    pub share: f32,
}

/// What the panel over the ring says (`context_ring.rs`).
pub struct Usage {
    pub title: String,
    pub full: f32,
    /// "25% used" and "50.0k / 200.0k"; otherwise what to do to know it.
    pub used: Result<(String, String), String>,
    pub parts: Vec<UsePart>,
    /// The compaction of an idle session: its name, when, and whether that is near.
    pub idle: Option<(String, String, bool)>,
    pub limits_title: String,
    pub limits: Vec<UseLimit>,
    pub stats: String,
}

fn part_ink(k: &Kit, part: &UsePart) -> Color {
    match part.name.as_str() {
        _ if part.kind == "free" => k.c.layer_03,
        "Messages" => k.c.text_accent,
        "MCP tools" => mcp_ink(),
        "System tools" => k.c.success.fg,
        "Skills" => k.c.warning.fg,
        _ => k.c.text_faint,
    }
}

/// A thin bar, filled from its start by these shares.
fn use_bar(k: &Kit, fills: impl IntoIterator<Item = (f32, Color)>) -> El {
    let fill = |(share, ink)| el().h_full().w_frac(share).fill(ink);
    row()
        .w_full()
        .h(SP_1)
        .radius(SP_1 / 2.0)
        .fill(k.c.layer_03)
        .clip_rounded(SP_1 / 2.0)
        .children(fills.into_iter().map(fill))
        .a11y_hidden()
}

/// What fills the model's window, the limits of the plan and the session so far, from the top.
pub fn use_parts(k: &Kit, of: Usage) -> Vec<El> {
    let c = &k.c;
    let (small, medium) = (k.ty.small, k.ty.small_medium);
    let strong = |style: TextStyle| TextStyle {
        weight: 600.0,
        ..style
    };
    let said = |words: String, font: TextStyle, ink: Color| text(words).font(font).color(ink);
    let rule = || el().w_full().h(LINE).fill(c.border_muted);
    let line = || row().w_full().gap(SP_2).items_center();
    let grows = |e: El| row().grow(1.0).min_w(0.0).child(e);
    let ink = use_ink(k, of.full);

    let head = said(of.title.clone(), strong(k.ty.text_small), c.text_base);
    let head = line().justify_between().flex_wrap().child(head);
    let mut all = match of.used {
        Ok((share, tokens)) => {
            let share = said(share, medium, ink);
            let tokens = said(tokens, small, c.text_faint);
            let both = row().gap(SP_2).items_center().child(share).child(tokens);
            let fills: Vec<_> = if of.parts.is_empty() {
                vec![(of.full, ink)]
            } else {
                let used = of.parts.iter().filter(|p| p.kind == "used");
                used.map(|p| (p.share, part_ink(k, p))).collect()
            };
            vec![head.child(both), use_bar(k, fills)]
        }
        Err(hint) => {
            let hint = said(hint, k.ty.text_small, c.text_muted).wrap().w_full();
            vec![head, hint]
        }
    };
    if !of.parts.is_empty() {
        let part = |p: UsePart| {
            let ink = part_ink(k, &p);
            let share = if p.kind == "deferred" {
                "—".to_string()
            } else {
                format!("{:.1}%", p.share * 100.0)
            };
            let share = said(share, small, c.text_faint);
            line()
                .child(el().size(SP_2, SP_2).radius(USE_DOT).fill(ink))
                .child(grows(said(p.label, small, c.text_muted).truncate()))
                .child(said(p.tokens, small, c.text_faint))
                .child(row().w(ROW_MAIN).justify_end().child(share))
        };
        let parts = of.parts.into_iter().map(part);
        all.push(col().w_full().gap(SP_1).pt(SP_1).children(parts));
    }
    if let Some((label, when, near)) = of.idle {
        let ink = if near { c.text_accent } else { c.text_muted };
        let label = grows(said(label, small, c.text_faint).truncate());
        all.push(line().pt(SP_1).child(label).child(said(when, small, ink)));
    }
    if !of.limits.is_empty() {
        let limit = |l: UseLimit| {
            let ink = use_ink(k, l.share);
            let words = line()
                .child(grows(said(l.label, small, c.text_muted).truncate()))
                .children(l.resets.map(|r| said(r, small, c.text_faint)))
                .child(said(format!("{:.0}%", l.share * 100.0), medium, ink));
            let bar = use_bar(k, [(l.share, ink)]);
            col().w_full().gap(SP_1).child(words).child(bar)
        };
        all.push(rule());
        all.push(said(of.limits_title, strong(small), c.text_base));
        let limits = of.limits.into_iter().map(limit);
        all.push(col().w_full().gap(SP_2).children(limits));
    }
    if !of.stats.is_empty() {
        all.push(rule());
        all.push(said(of.stats, small, c.text_faint).wrap().w_full());
    }
    all
}

/// The panel over [`ring`], with the same.
pub fn usage<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    of: Usage,
    close: impl Fn(&mut S) + 'static,
) {
    let title = of.title.clone();
    let all = use_parts(k, of);
    let before = layer.len();
    // The surface has a padding of its own (`HoverCard`), a third of what the panel has.
    HoverCard::new("usage")
        .anchor_key("composer-ring")
        .placement(Placement::TopEnd)
        .width(USE_W)
        .open(true)
        .label(title)
        .on_escape(move |s: &mut S, _| close(s))
        .child(col().w_full().padding(SP_2).gap(SP_2).children(all))
        .build_overlay(k, layer);
    grow_last(k, layer, before, Vec2::new(1.0, 1.0));
}

/// Over the box while the agent's account sleeps: when it wakes, and the button that wakes it.
pub fn sleeps(k: &Kit, words: String, wake: El) -> El {
    line_over(k, "composer-sleeps", &icons::CLOCK, words, wake)
}

/// Over the box while the computer has not the agent of the conversation: that one is to be chosen, and the button that lists them.
pub fn lacks(k: &Kit, words: String, choose: El) -> El {
    line_over(k, "composer-lacks", &icons::WARNING_CIRCLE, words, choose)
}

fn line_over(k: &Kit, key: &str, sign: &'static Icon, words: String, act: El) -> El {
    let c = &k.c;
    let said = text(words).font(k.ty.text_small).color(c.text_muted);
    row()
        .key(key.to_string())
        .w_full()
        .gap(SP_2)
        .px(SP_3)
        .py(SP_2)
        .items_center()
        .child(icon(sign, IC_CLOCK).color(c.warning.fg).a11y_hidden())
        .child(said.wrap().grow(1.0).min_w(0.0))
        .child(act)
}

/// A thin bar of how much of a work is done, from 0 to 1.
pub fn share(k: &Kit, done: f64, ink: Color) -> El {
    let fill = el().w_frac(done.clamp(0.0, 1.0) as f32).h_full().fill(ink);
    row().w_full().h(LINE * 2.0).fill(k.c.layer_03).child(fill)
}

/// The part under the box, whose height [`place`] is given.
pub const UNDER: &str = "composer-under";

/// The whole of it, over the end of the conversation: as wide as the column of the words, or as the window for a `wide` chat. `over` and the
/// box float; what is `under` the box is words with no surface, so the conversation ends behind the box and does not reach them. `under_h` is
/// the height that part was given by the layout.
pub fn place(k: &Kit, wide: bool, over: Vec<El>, frame: El, under: Vec<El>, under_h: f32) -> El {
    let look = chat_look(k);
    let ground = el()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        // Up to behind the corners of the box, which hides where the conversation is cut.
        .h(under_h + look.composer_radius)
        .fill(k.c.bg_base);
    let inner = col()
        .w_full()
        .children(over)
        .child(ground)
        .child(frame)
        .child(col().key(UNDER).w_full().pb(SP_3).children(under));
    let reach = TALK_W + 2.0 * look.composer_out;
    let inner = if wide { inner } else { inner.max_w(reach) };
    row()
        .w_full()
        .justify_center()
        .px(SP_4)
        .pt(SP_2)
        .child(inner)
}
