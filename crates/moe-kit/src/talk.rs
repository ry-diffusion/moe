//! The parts a conversation is made of, with the look of the current interface (`moe-ui`: `chat.rs`, `chat_look.rs`, `items.rs`, `tools.rs`,
//! `iobox.rs`, `task_card.rs`). They take words and give back an element: what an item says is decided by who calls them.

use rune::{
    Align, Beat, Color, Easing, El, Icon, Image, LoopSpec, ScrollSpec, Sequence, Span, SurfaceFit,
    TextStyle, col, el, icon, rich, row, text,
};
use rune_kit::{Kit, Markdown, MarkdownStyle};

use crate::button::pressable;
use crate::check::CUT;
use crate::containers;
use crate::controls::{Tone, ink};
use crate::diff::{Inked, Sort};
use crate::icons;
use crate::motion::{fade, moves};
use crate::nav::{Room, bar_h};
use crate::values::*;

mod chart;
pub mod group;
pub mod step;

pub use chart::{Plot, chart};

/// The look of an agent's words: the sizes and the room around them are the ones of `gpui-base` 0.13 (`text/node.rs`), which the current
/// interface draws them with.
pub fn words(k: &Kit) -> MarkdownStyle {
    const BELOW: f32 = 0.35;
    let c = &k.c;
    let mut style = MarkdownStyle::from_kit(k)
        .body_font(k.ty.ui)
        .paragraph_margin(0.0, PARAGRAPH_GAP)
        .code_margin(0.0, PARAGRAPH_GAP)
        .strong_weight(700.0)
        .inline_code_bg(c.layer_03)
        .inline_code_font(1.0, 400.0)
        .shortcut_keycaps(false)
        .code_block(c.hover, c.border_base)
        .code_block_font(TextStyle {
            line_height: TXT_MD * 1.6,
            ..k.ty.mono
        })
        .code_block_padding(SP_4, CODE_PAD)
        .code_block_radius(RAD_BASE)
        .table_radius(RAD_BASE)
        .quote(c.border_base, 3.0, SP_3, c.text_muted)
        .rule(c.border_base);
    // (size, line, room above), in the body's size.
    let levels = [
        (1.8, 1.25, 1.1),
        (4.0 / 3.0, 1.35, 1.6),
        (17.0 / 15.0, 1.35, 1.4),
        (1.0, 1.35, 1.4),
        (14.0 / 15.0, 1.35, 1.4),
        (13.0 / 15.0, 1.35, 1.4),
    ];
    for (level, (size, line, above)) in (1..).zip(levels) {
        let size = k.ty.ui.size * size;
        let font = TextStyle {
            size,
            line_height: size * line,
            weight: 600.0,
            ..k.ty.ui
        };
        style = style
            .heading_font(level, font)
            .heading_level_color(level, if level < 6 { c.text_base } else { c.text_muted })
            .heading_margin(level, size * above, size * BELOW);
    }
    style
}

/// The words of an agent, of which a piece can be picked; the ones that just came show softly while `live`.
pub fn said(k: &Kit, words_in: Markdown, live: bool) -> El {
    let words_in = words_in.selectable(true);
    let words_in = words_in.streaming(live).streaming_motion(false);
    let words_in = if live && !moves(k).reduced {
        words_in.reveal(WORD_FADE)
    } else {
        words_in
    };
    words_in.render(&words(k)).w_full()
}

/// The same words, quieter: a thought, the message of a plugin.
pub fn quieter(k: &Kit) -> Kit {
    let mut k = k.clone();
    k.c.text_base = k.c.text_muted;
    k
}

/// Words that say something goes on: a light goes over them. Still with Reduce Motion.
pub fn shimmer(k: &Kit, said: String, font: TextStyle, ink: Color) -> El {
    let line = |ink| text(said.clone()).font(font).color(ink).truncate();
    let sweep = |from: f32| {
        LoopSpec::slide(SHIMMER, [from, 0.0], [-from, 0.0])
            .easing(Easing::LINEAR)
            .fps(LOOP_RATE)
    };
    // The window goes one way and the words in it go back as much, so only the light moves.
    let light = (!moves(k).reduced).then(|| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .clip_rounded(0.0)
            .a11y_hidden()
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .clip_rounded(0.0)
                    .mask_fade_x(0.5, 0.5)
                    .looping(sweep(-1.0))
                    .child(line(k.c.text_base).w_full().looping(sweep(1.0))),
            )
    });
    el().min_w(0.0).shrink().child(line(ink)).children(light)
}

/// `kit.rs`, `GLYPH_FRAMES`: · ✢ ✳ ✶ ✻ ✽ ✻ ✶ ✳ ✢, an eighth of a second each.
const FRAMES: usize = 10;
const GLYPHS: [&str; 6] = ["·", "✢", "✳", "✶", "✻", "✽"];
static TURNS: [[Beat; FRAMES + 1]; GLYPHS.len()] =
    [turn(0), turn(1), turn(2), turn(3), turn(4), turn(5)];

/// Glyph `n` is seen on the way up and again on the way down.
const fn turn(n: usize) -> [Beat; FRAMES + 1] {
    let mut beats = [Beat::new(0.0); FRAMES + 1];
    let mut at = 0;
    while at <= FRAMES {
        let seen = at % FRAMES == n || FRAMES - at == n;
        beats[at] = Beat::new(at as f64 * 0.125).opacity(if seen { 1.0 } else { 0.0 });
        at += 1;
    }
    beats
}

/// The mark beside "Thinking…".
pub fn thinking_mark(k: &Kit) -> El {
    let drawn = |glyph: &str| {
        text(glyph.to_string())
            .font(TextStyle {
                weight: 700.0,
                ..k.ty.ui
            })
            .color(k.c.text_accent)
            .align(Align::Center)
            .w(SP_4)
    };
    let mark = el().size(SP_4, LEAD_BASE).a11y_hidden();
    if moves(k).reduced {
        return mark.child(drawn("✻"));
    }
    mark.children(GLYPHS.iter().zip(&TURNS).map(|(glyph, beats)| {
        drawn(glyph)
            .absolute(0.0, 0.0)
            .looping(LoopSpec::sequence(Sequence::new(beats).repeating()).fps(LOOP_RATE))
    }))
}

/// `spinner.rs`, after iSpinner (MIT, `assets/ispinner`): eight blades that stay where they are, and a light that goes round them.
macro_rules! blade {
    ($turn:literal) => {
        Icon {
            name: concat!("moe-blade-", $turn),
            view: 20.0,
            body: concat!(
                r#"<rect x="8.75" y="0.25" width="2.5" height="6.5" rx="1.25" fill="currentColor" transform="rotate("#,
                $turn,
                r#" 10 10)"/>"#
            ),
        }
    };
}
const STEPS: usize = 8;
static BLADES: [Icon; STEPS] = [
    blade!("0"),
    blade!("45"),
    blade!("90"),
    blade!("135"),
    blade!("180"),
    blade!("225"),
    blade!("270"),
    blade!("315"),
];
static LIGHTS: [[Beat; STEPS + 1]; STEPS] = [
    light(0),
    light(1),
    light(2),
    light(3),
    light(4),
    light(5),
    light(6),
    light(7),
];

/// How lit a blade is when the light is at `step`: it fades for half a turn, then rests.
const fn lit(blade: usize, step: usize) -> f32 {
    match (step + STEPS - blade) % STEPS {
        0 => 0.85,
        1 => 0.7,
        2 => 0.55,
        3 => 0.4,
        _ => 0.25,
    }
}

const fn light(blade: usize) -> [Beat; STEPS + 1] {
    let mut beats = [Beat::new(0.0); STEPS + 1];
    let mut at = 0;
    while at <= STEPS {
        beats[at] = Beat::new(at as f64 / STEPS as f64).opacity(lit(blade, at));
        at += 1;
    }
    beats
}

fn spinner(k: &Kit, size: f32) -> El {
    let still = moves(k).reduced;
    let blades = BLADES
        .iter()
        .zip(&LIGHTS)
        .enumerate()
        .map(|(n, (i, beats))| {
            let ink = k.c.text_muted;
            let blade = icon(i, size).color(ink).absolute(0.0, 0.0);
            if still {
                blade.color(ink.alpha(ink.a * lit(n, 0)))
            } else {
                // One blade at a time.
                blade
                    .looping(LoopSpec::sequence(Sequence::new(beats).repeating()).fps(STEPS as f32))
            }
        });
    el().size(size, size).a11y_hidden().children(blades)
}

/// How a thing in flight is going, as in `status.rs`: the same mark and colour everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Going {
    Running,
    /// Waiting its turn.
    Queued,
    Done,
    Failed,
    Stopped,
    /// Not started.
    Pending,
}

pub fn going(k: &Kit, is: Going, size: f32) -> El {
    let c = &k.c;
    let drawn = |i, ink| icon(i, size).color(ink).a11y_hidden();
    match is {
        Going::Running => spinner(k, size),
        Going::Queued => drawn(&icons::CLOCK, c.text_faint),
        Going::Done => drawn(&icons::CHECK_CIRCLE, c.success.fg),
        Going::Failed => drawn(&icons::WARNING_CIRCLE, c.danger.fg),
        Going::Stopped => drawn(&icons::SLASH_CIRCLE, c.text_faint),
        Going::Pending => el()
            .size(size, size)
            .radius(size / 2.0)
            .border(LINE, c.text_faint),
    }
}

/// The same for a run, whose end is a bare mark (`task_card.rs`).
pub fn run_mark(k: &Kit, is: Going) -> El {
    let size = if chat_look(k).apart { IC_SM } else { GLYPH };
    let drawn = |i, ink| icon(i, size).color(ink).a11y_hidden();
    match is {
        Going::Done => drawn(&icons::CHECK, k.c.success.fg),
        Going::Failed => drawn(&icons::X, k.c.danger.fg),
        _ => going(k, is, size),
    }
}

pub fn ink_icon(i: &'static Icon, ink: Color) -> El {
    icon(i, IC_SM).color(ink).a11y_hidden()
}

pub fn small_icon(k: &Kit, i: &'static Icon) -> El {
    ink_icon(i, k.c.text_faint)
}

/// Points right when what is under the line is closed, down when it is open.
fn caret(k: &Kit, open: bool) -> El {
    let i = if open {
        &icons::CARET_DOWN
    } else {
        &icons::CARET_RIGHT
    };
    small_icon(k, i)
}

/// A piece of a line that opens. The quiet ones light up with the line.
#[derive(Clone, Debug)]
pub enum Word {
    Quiet(String),
    Strong(String),
    Live(String),
    /// It gives up its room first.
    Long(String),
    /// Words in one run, the ones that are `true` strong.
    Mixed(Vec<(String, bool)>),
    Added(usize),
    Removed(usize),
    Failed(String),
    /// What a step did and to what ("Read a.rs"): nearer to each other than the rest of the line.
    Step(Box<Word>, Box<Word>),
}

fn word(k: &Kit, w: Word) -> El {
    let c = &k.c;
    let said = |s: String, ink| text(s).font(k.ty.ui).color(ink);
    let count = |s: String, ink| {
        text(s)
            .font(TextStyle {
                size: TXT_SM,
                ..k.ty.mono
            })
            .color(ink)
    };
    match w {
        Word::Quiet(s) => said(s, c.text_faint).group_color(c.text_muted),
        Word::Strong(s) => said(s, c.text_base).truncate().min_w(0.0).shrink(),
        Word::Live(s) => shimmer(k, s, k.ty.ui, c.text_muted),
        Word::Long(s) => said(s, c.text_faint)
            .group_color(c.text_muted)
            .truncate()
            .min_w(0.0)
            .shrink(),
        Word::Mixed(parts) => {
            let (mut all, mut strong) = (String::new(), Vec::new());
            for (part, is_strong) in parts {
                let from = all.len();
                all.push_str(&part);
                if is_strong {
                    strong.push(Span::new(from, all.len()).color(c.text_base));
                }
            }
            said(all, c.text_faint)
                .group_color(c.text_muted)
                .spans(strong)
                .truncate()
                .min_w(0.0)
                .shrink()
        }
        Word::Step(verb, what) => row()
            .gap(SP_1)
            .items_center()
            .min_w(0.0)
            .shrink()
            // Only what follows the verb gives room: a live one, alone in its line, does too.
            .child(row().child(word(k, *verb)))
            .child(word(k, *what)),
        Word::Added(n) => count(format!("+{n}"), c.success.fg),
        Word::Removed(n) => count(format!("−{n}"), c.danger.fg),
        Word::Failed(s) => row()
            .gap(SP_1)
            .items_center()
            .child(icon(&icons::WARNING_CIRCLE, IC_SM).color(c.danger.fg))
            .child(said(s, c.danger.fg)),
    }
}

/// A line that opens what is under it: its words, the arrow right after them and, at the far end, what the line brought. The caller adds
/// `on_press`; `open` is `None` for a line with nothing under it.
pub fn line(
    k: &Kit,
    key: String,
    open: Option<bool>,
    before: Option<El>,
    words: impl IntoIterator<Item = Word>,
    after: Option<El>,
) -> El {
    let line = row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .min_h(LEAD_BASE)
        .gap(SP_2)
        .items_center()
        .children(before)
        .children(words.into_iter().map(|w| word(k, w)))
        .children(open.map(|open| caret(k, open)));
    let line = match after {
        Some(after) => line.child(el().grow(1.0)).child(after),
        None => line,
    };
    match open {
        Some(open) => k.focus_ring(
            line.hover_group()
                .role("button")
                .expanded(open)
                .focusable(true)
                .press_on_return(),
            LINE,
            0.0,
        ),
        None => line,
    }
}

/// A line of tools in a style that draws it as a pill. `draw` is given the kit its words are written with.
pub fn pilled(k: &Kit, draw: impl FnOnce(&Kit) -> El) -> El {
    let Some(pill) = chat_look(k).tool_pill else {
        return draw(k);
    };
    let mut own = k.clone();
    own.ty.ui.size = pill.txt;
    let fill = if k.dark { pill.fill.0 } else { pill.fill.1 };
    let inside = row()
        .min_w(0.0)
        .shrink()
        .min_h(pill.h)
        .px(pill.px)
        .items_center()
        .radius(pill.h / 2.0)
        .fill(k.c.text_base.alpha(fill))
        .child(draw(&own));
    row().w_full().min_w(0.0).child(inside)
}

/// The steps of an open group: a card in the style that has one, else beside a rule.
pub fn steps_under(k: &Kit, body: El) -> El {
    match chat_look(k).steps_card {
        Some(card) => outlined(k, card, body),
        None => under(k, LINE, body),
    }
}

/// The steps of the open plan, as [`steps_under`].
pub fn plan_under(k: &Kit, rule: f32, body: El) -> El {
    match chat_look(k).plan_card {
        Some(card) => outlined(k, card, body),
        None => under(k, rule, body),
    }
}

fn outlined(k: &Kit, card: Outlined, body: El) -> El {
    let body = body
        .padding(card.pad)
        .radius(card.radius)
        .border(LINE, k.c.border_muted);
    opened(col().w_full().min_w(0.0).pt(SP_1).child(body))
}

/// What just opened shows with a short fade and takes its place at once: what is above never moves.
pub fn opened(body: El) -> El {
    body.transition(fade())
}

/// What opens under a line, beside a rule.
pub fn under(k: &Kit, rule: f32, body: El) -> El {
    let body = body
        .pl(SP_3)
        .border_sides([0.0, 0.0, 0.0, rule], k.c.border_muted);
    opened(col().w_full().min_w(0.0).pt(SP_1).child(body))
}

/// An open thought: a long one scrolls inside.
pub fn thought_body(k: &Kit, key: String, said: El) -> El {
    let body = col()
        .key(key)
        .w_full()
        .max_h(THOUGHT_H)
        .scroll(ScrollSpec::default())
        .child(said);
    under(k, RULE, body).pl(SP_1)
}

/// The name of a part of an open step ("Input").
pub fn part_name(k: &Kit, said: String) -> El {
    text(said)
        .font(TextStyle {
            weight: 600.0,
            ..k.ty.ui
        })
        .color(k.c.text_base)
}

fn boxed(k: &Kit) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .radius(RAD_MD)
        .border(LINE, k.c.border_base)
}

/// A box that scrolls inside when what it holds is taller than `high`.
pub fn scroll_box(k: &Kit, key: String, high: f32, body: El) -> El {
    boxed(k).fill(k.c.hover).child(
        col()
            .key(key)
            .w_full()
            .max_h(high)
            .px(SP_3)
            .py(SP_2)
            .scroll(ScrollSpec::default())
            .child(body),
    )
}

/// The same for words that go on coming: it stays at their end.
pub fn log_box(k: &Kit, key: String, high: f32, body: El) -> El {
    let words = col().key(key).w_full().max_h(high).px(SP_3).py(SP_2);
    let words = words.scroll(ScrollSpec::stick_bottom()).child(body);
    boxed(k).fill(k.c.hover).child(words)
}

/// Fixed-width words as they came. They come between the fences of Markdown, with the language that says how to colour them.
pub fn code(k: &Kit, fenced: &str) -> El {
    let none = Color::TRANSPARENT;
    let style = words(k)
        .code_block(none, none)
        .code_block_padding(0.0, 0.0)
        .code_margin(0.0, 0.0);
    Markdown::new(fenced)
        .selectable(true)
        .wrap_code(true)
        .render(&style)
        .w_full()
}

/// The command of a step, in its box. A long one is cut; the step in full has all of it.
pub fn input_box(k: &Kit, fenced: &str) -> El {
    boxed(k).px(SP_3).py(SP_2).child(
        col()
            .w_full()
            .max_h(INPUT_H)
            .clip_rounded(0.0)
            .trace_name(CUT)
            .child(code(k, fenced)),
    )
}

/// What a step changed and the pictures it brought, one under the other in a box.
pub fn brought(k: &Kit, parts: Vec<El>) -> El {
    boxed(k).clip_rounded(RAD_MD).children(parts)
}

/// How many lines of a change a step shows.
const DIFF_LINES: usize = 100;

/// A place of a changed file: the file's path when `named`, and its lines in the colours of its language, each with its number in the file
/// when that is known.
pub fn diff(k: &Kit, path: String, named: bool, lines: &[(Sort, Option<u32>, &str)]) -> El {
    let more = lines.len().saturating_sub(DIFF_LINES);
    let rest = text(format!("… +{more}"))
        .font(k.ty.mono)
        .color(k.c.text_faint);
    let rest = (more > 0).then(|| rest.px(SP_3).py(SP_1));
    diff_lines(k, path, named, &lines[..lines.len() - more]).children(rest)
}

/// The same with every line it is given.
pub fn diff_lines(k: &Kit, path: String, named: bool, lines: &[(Sort, Option<u32>, &str)]) -> El {
    let inked = Inked::new(k, &path, lines.iter().map(|l| l.2));
    let widest = lines.iter().filter_map(|l| l.1).max().unwrap_or(0);
    let wide = widest.to_string().len();
    let quiet = |s: String| text(s).font(k.ty.mono).color(k.c.text_faint);
    let one = |(n, (is, number, l)): (usize, &(Sort, Option<u32>, &str))| {
        let (sign, ink) = match is {
            Sort::Added => ('+', Some(k.c.success.fg)),
            Sort::Removed => ('-', Some(k.c.danger.fg)),
            Sort::Place | Sort::Other => (' ', None),
        };
        // Apart from the words: a blank before a long one is where a line breaks, and it left the first row empty.
        let mark = text(format!("{sign}\u{a0}"))
            .font(k.ty.mono)
            .color(ink.unwrap_or(k.c.text_faint))
            .nowrap()
            .a11y_hidden();
        let spans = inked.spans(n, 0, k.c.text_base);
        let words = rich(l.to_string(), spans)
            .font(k.ty.mono)
            .color(k.c.text_base)
            .wrap()
            // A line with no blank in it would go out of the box.
            .wrap_anywhere()
            .grow(1.0)
            .min_w(0.0)
            .shrink()
            .selectable(true)
            .selection_color(k.selection());
        // Who hears it has both as one.
        let words = match ink {
            Some(_) => words.label(format!("{sign} {l}")),
            None => words,
        };
        row()
            .w_full()
            .px(SP_3)
            .gap(SP_3)
            .fill(ink.map_or(Color::TRANSPARENT, |ink| ink.alpha(0.10)))
            .children(number.map(|no| quiet(format!("{no:>wide$}")).a11y_hidden()))
            .child(row().grow(1.0).min_w(0.0).shrink().child(mark).child(words))
    };
    let drawn = lines.iter().enumerate().map(one).collect::<Vec<_>>();
    col()
        .w_full()
        .border_sides([LINE, 0.0, 0.0, 0.0], k.c.border_muted)
        .children(named.then(|| quiet(path).truncate().px(SP_3).py(SP_2)))
        .children(drawn)
}

/// One call of a subagent.
pub fn sub_step(k: &Kit, is: Going, name: String, detail: Option<String>) -> El {
    let ink = if is == Going::Failed {
        k.c.danger.fg
    } else {
        k.c.text_base
    };
    row()
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .items_center()
        .child(going(k, is, IC_XS))
        .child(text(name).font(k.ty.small).color(ink))
        .children(detail.map(|d| {
            text(d)
                .font(TextStyle {
                    size: TXT_SM,
                    ..k.ty.mono
                })
                .color(k.c.text_faint)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
        }))
}

/// An agent a step started, under that step for as long as it is here: its name, its task and what it does now. Add `on_press` to what this
/// returns.
pub fn helper(k: &Kit, key: &str, is: Going, said: [String; 3]) -> El {
    let [name, task, now] = said;
    let word = |s: String, ink| text(s).font(k.ty.small).color(ink).truncate();
    let look = row()
        .w_full()
        .min_w(0.0)
        .min_h(ROW_LIST)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_MD)
        .role("button")
        .label(format!("{name} · {task}"))
        .focusable(true)
        .press_on_return()
        .hover_fill(k.c.hover)
        .child(going(k, is, IC_SM))
        .child(word(name, k.c.text_base))
        .child(word(task, k.c.text_muted).shrink().min_w(0.0))
        .child(word(now, k.c.text_faint).grow(1.0).shrink().min_w(0.0));
    pressable(key, look).grow(1.0).shrink().min_w(0.0)
}

/// A person's words. The caller gives the words with their links; `more` is the way to the rest of a long message, and `cut` hides it.
/// Give it to [`yours`], which puts it on its side.
pub fn bubble(k: &Kit, said: El, cut: bool, more: Option<El>) -> El {
    let said = said.font(k.ty.ui).color(k.c.text_base);
    let said = said.wrap().wrap_anywhere();
    let said = if cut {
        // The last lines sink in the bubble: the words fade, and its colour is behind them.
        el().w_full()
            .h(CUT_H)
            .trace_name(CUT)
            .clip_rounded(0.0)
            .mask_fade_y(0.0, CUT_FADE / CUT_H)
            .child(said.w_full())
    } else {
        said
    };
    let look = chat_look(k);
    col()
        .max_w(BUBBLE_W)
        .px(look.bubble_px)
        .py(look.bubble_py)
        // The corner at its end is where it comes from.
        .corners([
            look.bubble_radius,
            look.bubble_radius,
            RAD_XS,
            look.bubble_radius,
        ])
        .fill(roles(k).said)
        .child(said)
        .children(more.map(|m| m.pt(SP_3)))
}

/// The pictures a person sent, on the colour of their words: one with a white ground would have no edge on the page, and would look as if the
/// agent had sent it.
pub fn matte(k: &Kit, pictures: El) -> El {
    let look = chat_look(k);
    col()
        .max_w(BUBBLE_W)
        .padding(SP_1)
        .radius(look.bubble_radius)
        .clip_rounded(look.bubble_radius)
        .fill(roles(k).said)
        .child(pictures)
}

/// Something of the person's, at the right. `beside` is at its left, so what only shows under the pointer keeps no line of its own.
pub fn yours(it: El, beside: Option<El>) -> El {
    // Only a row shrinks it when the window is narrower than it.
    row()
        .w_full()
        .gap(SP_2)
        .justify_end()
        .items_end()
        .children(beside)
        .child(it.min_w(0.0).shrink())
}

/// Seen while the pointer or the keyboard is on the group; the room is always there, so nothing moves.
pub fn on_hover(e: El) -> El {
    e.group_opacity(0.0, 1.0)
}

/// Words that are pressed inside a bubble or a card.
pub fn quiet_link(k: &Kit, key: String, said: String) -> El {
    let link = row()
        .key(key)
        .role("button")
        .hover_group()
        .focusable(true)
        .press_on_return()
        .child(
            text(said)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .group_color(k.c.text_muted),
        );
    k.focus_ring(link, LINE, 0.0)
}

/// A break in the conversation: a rule with words in the middle.
pub fn divider(k: &Kit, i: Option<&'static Icon>, said: String, strong: bool) -> El {
    let rule = || el().grow(1.0).h(LINE).fill(k.c.border_muted);
    let font = if strong {
        TextStyle {
            weight: 600.0,
            ..k.ty.small
        }
    } else {
        k.ty.text_small
    };
    row()
        .w_full()
        .gap(SP_2)
        .py(SP_1)
        .items_center()
        .child(rule())
        .children(i.map(|i| small_icon(k, i)))
        .child(text(said).font(font).color(k.c.text_faint).wrap().shrink())
        .child(rule())
}

/// An icon and one line, both in `ink`.
pub fn remark(k: &Kit, i: Option<El>, said: String, ink: Color) -> El {
    row().w_full().gap(SP_2).items_center().children(i).child(
        text(said)
            .font(k.ty.text_small)
            .color(ink)
            .truncate()
            .min_w(0.0)
            .shrink(),
    )
}

/// What went wrong: the headline, what was said and its notes, with what can be done at the end.
pub fn trouble(
    k: &Kit,
    i: &'static Icon,
    passes: bool,
    headline: String,
    said: String,
    notes: Vec<String>,
    actions: El,
) -> El {
    let tone = if passes {
        k.c.warning.fg
    } else {
        k.c.danger.fg
    };
    // An address or a path has no space to break at, and none of them leaves the column.
    let note = |s| {
        let note = text(s).font(k.ty.small).color(k.c.text_faint);
        note.wrap().wrap_anywhere().max_w_full()
    };
    let notes = (!notes.is_empty()).then(|| {
        row()
            .pt(SP_1)
            .gap(SP_2)
            .flex_wrap()
            .children(notes.into_iter().map(note))
    });
    row()
        .role("alert")
        .w_full()
        .gap(SP_2)
        .items_start()
        .child(
            row()
                .h(LEAD_BASE)
                .items_center()
                .child(icon(i, IC_SM).color(tone).a11y_hidden()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .gap(SP_1)
                .child(text(headline).font(k.ty.ui_medium).color(tone).wrap())
                .child(
                    text(said)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true)
                        .selection_color(k.selection()),
                )
                .children(notes),
        )
        .child(actions)
}

/// The box of a run or of something done to a card: a line and what goes under it.
pub fn card_box(k: &Kit) -> El {
    boxed(k)
        .fill(roles(k).container_low)
        .gap(SP_1)
        .px(SP_3)
        .py(SP_2)
}

/// A state of a card on the board, as a chip.
pub fn chip(k: &Kit, said: String, ink: Color) -> El {
    text(said)
        .font(k.ty.small)
        .color(ink)
        .px(SP_2)
        .radius(LEAD_SM / 2.0)
        .fill(ink.alpha(if k.dark { 0.16 } else { 0.12 }))
}

/// The title of a card gives all its room before the chips beside it take a second line. So large that what the chips lose is less than
/// an `f32` can tell: a hair less than they need already breaks their line.
const TITLE_FIRST: f32 = 1e12;

/// Something done to a card or a session: what, its title, and the chips of where it went.
pub struct Done {
    pub icon: El,
    pub headline: String,
    pub live: bool,
    pub failed: bool,
    pub title: Option<String>,
    pub chips: Vec<El>,
    /// A press goes somewhere.
    pub leads: bool,
}

pub fn done_line(k: &Kit, key: String, d: Done) -> El {
    let ink = if d.failed {
        k.c.danger.fg
    } else {
        k.c.text_base
    };
    let (first, rest) = if chat_look(k).apart {
        (step::strong(k), k.ty.small)
    } else {
        (k.ty.ui, k.ty.ui)
    };
    let headline = if d.live {
        shimmer(k, d.headline, first, k.c.text_muted)
    } else {
        text(d.headline).font(first).color(ink)
    };
    let arrow = |n| (n > 0).then(|| small_icon(k, &icons::CARET_RIGHT));
    let chips = d
        .chips
        .into_iter()
        .enumerate()
        .flat_map(|(n, chip)| [arrow(n), Some(chip)])
        .flatten()
        .collect::<Vec<_>>();
    let chips = (!chips.is_empty()).then(|| {
        row()
            .shrink()
            .flex_wrap()
            .gap(SP_2)
            .items_center()
            .children(chips)
    });
    let line = row()
        .key(key)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(LEAD_MD)
        .gap(SP_2)
        .items_center()
        .child(d.icon)
        .child(headline)
        .children(d.title.map(|t| {
            text(t)
                .font(rest)
                .color(k.c.text_muted)
                .truncate()
                .shrink_by(TITLE_FIRST)
        }))
        .children(chips);
    if !d.leads {
        return line;
    }
    let line = line.role("link").focusable(true).press_on_return();
    k.focus_ring(line, LINE, 0.0)
}

/// The arrow of a card, which opens the rest of it: a button of its own, because the card's line leads somewhere.
pub fn fold(k: &Kit, key: String, open: bool, label: String) -> El {
    let arrow = caret(k, open)
        .key(key)
        .role("button")
        .label(label)
        .expanded(open)
        .focusable(true)
        .press_on_return();
    k.focus_ring(arrow, LINE, 0.0)
}

/// Where the words under the head of a card start: under its name, or at the edge in the box of a step.
fn lead(k: &Kit) -> f32 {
    if chat_look(k).apart {
        0.0
    } else {
        GLYPH + SP_2
    }
}

/// A line under the head of a card, where its words start.
pub fn card_note(k: &Kit, said: String, lines: Option<usize>) -> El {
    let note = text(said)
        .font(TextStyle {
            line_height: LEAD_SM,
            ..k.ty.text_small
        })
        .color(k.c.text_faint)
        .wrap()
        .w_full();
    let note = match lines {
        Some(n) => note.max_lines(n),
        None => note,
    };
    note.pl(lead(k))
}

/// Where the head of a run that ended is, with nothing around it.
pub fn run_line() -> El {
    col().w_full()
}

/// The head of a run: how it goes, its name, what it was asked and for how long.
pub fn run_head(
    k: &Kit,
    is: Going,
    name: String,
    args: Option<String>,
    time: Option<String>,
) -> El {
    let ink = if is == Going::Failed {
        k.c.danger.fg
    } else {
        k.c.text_base
    };
    let (named, asked) = if chat_look(k).apart {
        (step::strong(k), mono_small(k))
    } else {
        (k.ty.ui_medium, k.ty.mono)
    };
    row()
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .items_center()
        .child(run_mark(k, is))
        .child(text(name).font(named).color(ink))
        .child(
            text(args.unwrap_or_default())
                .font(asked)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        // On a phone it gives way before the buttons after it do.
        .children(time.map(|t| {
            let time = text(t).font(k.ty.small).color(k.c.text_faint);
            time.truncate().min_w(0.0).shrink()
        }))
}

/// What a run is doing and how far it is. `done` is `None` when nobody knows: a piece crosses the bar.
pub fn run_progress(k: &Kit, phase: String, count: Option<String>, done: Option<f32>) -> El {
    let piece = |w: f32| {
        el().h_full()
            .w_frac(w)
            .radius(BAR / 2.0)
            .fill(k.c.text_muted)
    };
    let bar = match done {
        Some(done) => piece(done.clamp(0.0, 1.0)).motion(moves(k).base()),
        None if moves(k).reduced => piece(PIECE),
        // Its own width is the unit: it starts one before the bar and ends one after it.
        None => piece(PIECE).looping(
            LoopSpec::slide(2.0, [-1.0, 0.0], [1.0 / PIECE, 0.0])
                .easing(Easing::LINEAR)
                .fps(LOOP_RATE),
        ),
    };
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(
            text(phase)
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .children(count.map(|n| text(n).font(k.ty.small).color(k.c.text_faint)));
    col().w_full().gap(SP_1).pl(lead(k)).child(head).child(
        row()
            .w_full()
            .h(BAR)
            .radius(BAR / 2.0)
            .fill(k.c.layer_03)
            .clip_rounded(BAR / 2.0)
            .child(bar),
    )
}

/// A place in a queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Mine,
    Others,
    Free,
}

/// The places of a queue and how many wait for one.
pub fn places(k: &Kit, all: &[Place], waiting: usize) -> El {
    let one = |p: &Place| {
        let e = el().size(SQUARE, SQUARE).radius(BAR);
        match p {
            Place::Mine => e.fill(k.c.text_accent),
            Place::Others => e.fill(k.c.text_accent.alpha(0.4)),
            Place::Free => e.border(LINE, k.c.text_muted.alpha(0.55)),
        }
    };
    let more = (waiting > 0).then(|| {
        text(format!("+{waiting}"))
            .font(k.ty.small)
            .color(k.c.text_faint)
    });
    row()
        .gap(SP_1)
        .items_center()
        .a11y_hidden()
        .child(row().gap(BAR).children(all.iter().map(one)))
        .children(more)
}

/// Why a run waits, with the places it waits for.
pub fn run_waits(k: &Kit, why: String, queues: Vec<El>) -> El {
    row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .pl(lead(k))
        .child(
            text(why)
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .children(queues)
}

/// The fixed-width letters of small lines.
pub(crate) fn mono_small(k: &Kit) -> TextStyle {
    TextStyle {
        size: TXT_SM,
        line_height: LEAD_SM,
        ..k.ty.mono
    }
}

/// The first lines of what went wrong in a run.
pub fn run_errors(k: &Kit, lines: Vec<String>, more: Option<String>) -> El {
    let mono = mono_small(k);
    let line = |s, ink| text(s).font(mono).color(ink).truncate();
    col()
        .w_full()
        .min_w(0.0)
        .pl(lead(k))
        .children(lines.into_iter().map(|l| line(l, k.c.text_muted)))
        .children(more.map(|m| line(m, k.c.text_faint)))
}

/// Where the agent is in its plan.
/// `done` is how many steps are and how many there are. While it is `worked` on, a light crosses the bar.
pub fn plan_line(
    k: &Kit,
    key: String,
    open: bool,
    now: String,
    count: String,
    done: (usize, usize),
    worked: bool,
) -> El {
    // Its own width is the unit: it starts one before the bar and ends where the bar does.
    let band = (worked && !moves(k).reduced).then(|| {
        el().pin(Some(0.0), Some(0.0), None, Some(0.0))
            .w_frac(PIECE)
            .radius(SP_1 / 2.0)
            .fill(k.c.text_accent.alpha(BAND_INK))
            .a11y_hidden()
            .looping(
                LoopSpec::slide(BAND, [-1.0, 0.0], [1.0 / PIECE, 0.0])
                    .easing(Easing::EASE_IN_OUT)
                    .fps(LOOP_RATE),
            )
    });
    let done = done.0 as f32 / done.1.max(1) as f32;
    let track = row()
        .w(PLAN_W)
        .h(SP_1)
        .radius(SP_1 / 2.0)
        .fill(k.c.layer_03)
        .clip_rounded(SP_1 / 2.0)
        .child(
            el().h_full()
                .w_frac(done.clamp(0.0, 1.0))
                .fill(k.c.success.fg)
                .motion(moves(k).base()),
        )
        .children(band);
    let line = row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .py(SP_1)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .hover_fill(k.c.hover)
        .role("button")
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .child(small_icon(k, &icons::LIST_CHECKS))
        .child(
            text(now)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .child(text(count).font(k.ty.ui).color(k.c.text_faint))
        .child(track)
        .child(caret(k, open));
    k.focus_ring(line, LINE, 0.0)
}

pub fn plan_step(k: &Kit, is: Going, said: String) -> El {
    let (font, ink) = match is {
        Going::Done => (k.ty.ui, k.c.text_faint),
        Going::Running => (k.ty.ui_medium, k.c.text_base),
        _ => (k.ty.ui, k.c.text_base),
    };
    let end = said.len();
    let words = text(said).font(font).color(ink).wrap().shrink();
    let words = if is == Going::Done {
        words.strike(0, end, None)
    } else {
        words
    };
    row()
        .w_full()
        .min_h(GLYPH_LG)
        .gap(SP_2)
        .items_center()
        .child(row().w(SP_4).justify_center().child(going(k, is, IC_SM)))
        .child(words)
}

/// How wide a picture of this size is drawn, whole, never larger than it is nor taller than `high`, and its proportions.
fn fit([w, h]: [f32; 2], high: f32) -> (f32, f32) {
    let (w, h) = (w * ZOOM, h * ZOOM);
    (w * (high / h).min(TALK_W / w).min(1.0), w / h)
}

/// It has more pixels than a conversation ever draws of a picture.
pub fn outgrows(size: [u32; 2]) -> bool {
    let most = PICTURE_MOST.map(|side| (side * PICTURE_SHARP).ceil());
    points(size)
        .iter()
        .zip(most)
        .any(|(side, most)| *side > most)
}

/// A picture, whole and never larger than it is, or the room kept for it with why it is not there. `room` is its size when that is known
/// before it comes: the room is then exactly what the picture takes, so nothing moves when it lands.
pub fn picture(
    k: &Kit,
    name: &str,
    image: Option<&Image>,
    room: Option<[u32; 2]>,
    high: f32,
    why: String,
    waits: bool,
) -> El {
    let frame = |e: El| e.radius(RAD_SM).border(LINE, k.c.border_base);
    let there = |[w, h]: &[f32; 2]| *w > 0.0 && *h > 0.0;
    let of = |(wide, ratio): (f32, f32)| frame(row()).w(wide).max_w_full().aspect_ratio(ratio);
    let ready = image.filter(|i| i.is_ready());
    let size = ready.and_then(|i| Some((i, i.intrinsic_size().or(i.size().map(points))?)));
    if let Some((image, size)) = size.filter(|(_, size)| there(size)) {
        return of(fit(size, high))
            .role("img")
            .label(name.to_string())
            .pixels_fit(image.pixels(), SurfaceFit::Fit);
    }
    let said = if waits {
        crate::feedback::loader(k, &why)
    } else {
        let said = text(why.clone()).font(k.ty.small);
        said.color(k.c.text_muted).px(SP_2)
    };
    let known = room.map(points).filter(there).map(|size| fit(size, high));
    let (room, fits) = match known {
        // In the room of a small picture the words would be cut: only a screen reader says them there.
        Some((wide, ratio)) => (
            of((wide, ratio)),
            wide >= PICTURE_W && wide / ratio >= LEAD_SM,
        ),
        None => (frame(row()).size(PICTURE_W, PICTURE_H.min(high)), true),
    };
    room.role("img")
        .label(why)
        .fill(k.c.layer_03)
        .items_center()
        .justify_center()
        .children(fits.then_some(said))
}

fn points([w, h]: [u32; 2]) -> [f32; 2] {
    [w as f32, h as f32]
}

/// Several pictures side by side; the ones that do not fit are reached by scrolling.
pub fn strip(key: String, pictures: Vec<El>) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .items_start()
        .scroll_x()
        .children(pictures)
}

/// The same, all in sight: as many side by side as fit.
pub fn wrapped(pictures: Vec<El>) -> El {
    let all = row().w_full().min_w(0.0).flex_wrap().items_start();
    all.gap(SP_4).children(pictures)
}

/// A recording of what was tried: its title, how the checks went, who says so, and the steps.
pub fn view(k: &Kit, title: String, chips: Vec<El>, said: String, steps: El) -> El {
    let title = text(title)
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .w_full();
    let chips = row().w_full().flex_wrap().gap(SP_1).children(chips);
    let said = text(said)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full();
    let parts = col().w_full().min_w(0.0).gap(SP_2).child(title);
    containers::card(k, parts.child(chips).child(said).child(steps)).min_w(0.0)
}

/// One step of a [`view`]: its picture, what was done, and whether it passed, in a mark that a screen reader says as `ok.1`.
pub fn view_step(k: &Kit, picture: Option<El>, label: String, ok: Option<(bool, String)>) -> El {
    let mark = ok.map(|(passed, said)| {
        let (drawn, tone) = if passed {
            (&icons::CHECK, Tone::Success)
        } else {
            (&icons::X, Tone::Danger)
        };
        icon(drawn, IC_SM).color(ink(k, tone)).label(said)
    });
    let words = text(label)
        .font(k.ty.small)
        .color(k.c.text_base)
        .wrap()
        .grow(1.0)
        .min_w(0.0);
    col()
        .w(PICTURE_W)
        .min_w(PICTURE_W)
        .gap(SP_1)
        .children(picture)
        .child(row().gap(SP_1).items_start().children(mark).child(words))
}

/// A picture that is pressed to be seen large. The caller adds `on_press`.
pub fn opens(k: &Kit, key: String, picture: El) -> El {
    let picture = picture.key(key).role("button").focusable(true);
    k.focus_ring(picture.press_on_return(), LINE, 0.0)
}

/// A line that goes somewhere. The caller adds `on_press`.
pub fn pressed(k: &Kit, line: El, name: String) -> El {
    let line = line.hover_group().role("button").label(name);
    k.focus_ring(line.focusable(true).press_on_return(), LINE, 0.0)
}

/// The search in a conversation (`chat.rs`), over the end of its first line: the words, how many there are, its buttons, and what went wrong.
pub fn find_bar(k: &Kit, field: El, count: String, ends: Vec<El>, trouble: Option<El>) -> El {
    let count = text(count).font(k.ty.small).color(k.c.text_faint).nowrap();
    let line = row().w_full().gap(SP_1).items_center();
    let line = line
        .child(field.grow(1.0).min_w(0.0).shrink())
        .child(count)
        .children(ends);
    let bar = col()
        .key("find-bar")
        .role("search")
        .w(FIND_W.min(k.ext::<Room>().0 - 2.0 * SP_4))
        .px(SP_2)
        .py(SP_1)
        .gap(SP_1)
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .child(line)
        .children(trouble);
    k.elevate(bar, &k.elevation.floating)
        // Under the bar, whose pieces float over the first lines.
        .pin(None, Some(bar_h(k) + SP_2), Some(SP_4), None)
        .transition(fade())
}

/// A row with the words that were searched for; `here` when the person is at it.
pub fn found(k: &Kit, body: El, here: bool) -> El {
    let which = usize::from(!here);
    let ink = k.c.warning.fg;
    col()
        .w_full()
        .radius(RAD_MD)
        .fill(ink.alpha(FOUND_FILL[which]))
        .border(LINE, ink.alpha(FOUND_LINE[which]))
        .child(body)
}

/// A small picture at the end of a line.
pub fn thumb(k: &Kit, image: Option<&Image>) -> El {
    let ready = image.filter(|i| i.is_ready());
    let ratio = ready
        .and_then(|i| i.size())
        .filter(|[_, h]| *h > 0)
        .map_or(1.0, |[w, h]| w as f32 / h as f32);
    let cell = el()
        .size((THUMB_H * ratio).clamp(THUMB_H, THUMB_W), THUMB_H)
        .radius(chat_look(k).thumb_radius)
        .fill(k.c.layer_03)
        .border(LINE, k.c.border_muted);
    match ready {
        Some(i) => cell.pixels_fit(i.pixels(), SurfaceFit::Fill),
        None => cell,
    }
}

pub fn thumbs(k: &Kit, cells: Vec<El>, more: usize) -> El {
    let more = (more > 0).then(|| {
        text(format!("+{more}"))
            .font(k.ty.small)
            .color(k.c.text_faint)
    });
    row()
        .gap(SP_1)
        .items_center()
        .children(cells)
        .children(more)
}

/// What a turn changed, right under its answer: how much, and the way to look at it.
pub fn changed(k: &Kit, said: String, counts: El, look: El) -> El {
    row()
        .key("changed")
        .w_full()
        .gap(SP_2)
        .pl(SP_4)
        .pr(SP_2)
        .py(SP_2)
        .items_center()
        .radius(RAD_LG)
        .fill(roles(k).container_low)
        .child(
            icon(&icons::GIT_MERGE, IC_SM)
                .color(k.c.icon_muted)
                .a11y_hidden(),
        )
        .child(
            text(said)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        )
        .child(counts)
        .child(el().grow(1.0))
        .child(look)
}

/// A file: attached by the person, or delivered by the agent, with what can be done to it.
pub fn file(k: &Kit, i: &'static Icon, name: String, about: String, acts: Vec<El>) -> El {
    let slot = row()
        .size(FILE_ICON, FILE_ICON)
        .radius(RAD_SM)
        .fill(k.c.layer_03)
        .items_center()
        .justify_center()
        .child(icon(i, GLYPH).color(k.c.text_faint).a11y_hidden());
    row()
        .w_full()
        .max_w(FILE_W)
        .gap(SP_3)
        .px(SP_3)
        .py(SP_2)
        .items_center()
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .child(slot)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    text(name)
                        .font(k.ty.text_small)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(about)
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .truncate(),
                ),
        )
        .children(acts)
}

/// An artifact the agent made: its kind as an icon, its title and what it is. A press shows what is in it; the caller adds `on_press`. `waits`
/// for the person, and `open` while that is on screen.
pub fn artifact(
    k: &Kit,
    key: String,
    i: &'static Icon,
    title: String,
    (about, waits): (String, bool),
    open: bool,
) -> El {
    let ink = if waits {
        k.c.warning.fg
    } else {
        k.c.text_faint
    };
    let slot = row()
        .size(ROW_LIST, ROW_LIST)
        .radius(RAD_SM)
        .fill(k.c.pressed)
        .items_center()
        .justify_center()
        .child(icon(i, GLYPH).color(k.c.text_accent).a11y_hidden());
    let name = format!("{title}, {about}");
    let line = if open {
        k.c.border_active
    } else {
        k.c.border_base
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        // What it opens has the title whole.
        .trace_name(CUT)
        .child(
            text(title)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate(),
        )
        .child(text(about).font(k.ty.text_small).color(ink).truncate());
    let card = row()
        .key(key)
        .w(ARTIFACT_W)
        .max_w_full()
        .padding(SP_3)
        .gap(SP_3)
        .items_center()
        .radius(RAD_MD)
        .border(LINE, line)
        .fill(k.c.layer_01)
        .hover_fill(k.c.layer_02)
        .child(slot)
        .child(words);
    pressed(k, card, name)
}

/// The lines of a patch as it was written: the ones that came and the ones that left in their colours.
pub fn patch(k: &Kit, said: &str) -> El {
    let line = |l: &str| {
        let ink = if l.starts_with('+') && !l.starts_with("+++") {
            Some(k.c.success.fg)
        } else if l.starts_with('-') && !l.starts_with("---") {
            Some(k.c.danger.fg)
        } else {
            None
        };
        // An empty line is as high as the others.
        let words = if l.is_empty() { " " } else { l };
        let words = text(words.to_string())
            .font(k.ty.mono)
            .wrap()
            .w_full()
            .px(SP_2)
            .selectable(true)
            .selection_color(k.selection());
        match ink {
            Some(ink) => words.color(ink).fill(ink.alpha(0.08)),
            None => words.color(k.c.text_base),
        }
    };
    col().w_full().children(said.lines().map(line))
}

/// A piece of a design: its picture, its name, where it is in the document, and what there is to say of it.
/// Add `on_press` to what this returns.
pub fn design(
    k: &Kit,
    key: &str,
    image: Option<&Image>,
    name: String,
    path: String,
    note: Option<String>,
) -> El {
    let preview = el()
        .size(DESIGN_ICON, DESIGN_ICON)
        .radius(RAD_MD)
        .clip_rounded(RAD_MD)
        .fill(k.c.hover)
        .a11y_hidden();
    let preview = match image.filter(|i| i.is_ready()) {
        Some(i) => preview.pixels_fit(i.pixels(), SurfaceFit::Fit),
        None => preview,
    };
    let line = |said: String, font, ink| text(said).font(font).color(ink).truncate();
    let look = row()
        .role("button")
        .label(format!("{name}, {path}"))
        .focusable(true)
        .press_on_return()
        .max_w(DESIGN_W)
        .min_w(0.0)
        .shrink()
        .gap(SP_3)
        .padding(SP_2)
        .items_center()
        .radius(RAD_MD)
        .border(LINE, k.c.border_base)
        .fill(k.c.hover.alpha(k.c.hover.a * DESIGN_FILL))
        .child(preview)
        .child(
            col()
                .min_w(0.0)
                .shrink()
                .gap(SP_1)
                .child(line(name, k.ty.text_small, k.c.text_base))
                .child(line(path, k.ty.small, k.c.text_muted))
                .children(note.map(|n| line(n, k.ty.small, k.c.text_faint))),
        );
    pressable(key, k.focus_ring_state(look, 2.0, 2.0, false))
}

/// What Moe thinks the agent should do next, with the button that tells it so.
pub fn suggestion(k: &Kit, i: &'static Icon, said: String, ink: Color, send: Option<El>) -> El {
    let words = text(said)
        .font(k.ty.text_small)
        .color(ink)
        .wrap()
        .grow(1.0)
        .min_w(0.0)
        .shrink();
    row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(ink_icon(i, ink))
        .child(words)
        .children(send)
}

/// A message that waits for the agent, where it will land: your bubble, fainter, with what can be done under it. Those show under the pointer
/// or the keyboard; `label` always.
pub fn queued(k: &Kit, key: String, bubble: El, acts: Vec<El>, label: String) -> El {
    let label = text(label).font(k.ty.small).color(k.c.text_muted).pl(SP_1);
    let line = row()
        .gap(SP_1)
        .items_center()
        .child(on_hover(row().gap(SP_1).items_center().children(acts)))
        .child(label);
    col()
        .key(key)
        .w_full()
        .hover_group()
        .items_end()
        .gap(SP_1)
        .child(yours(bubble.opacity(QUEUED_INK), None))
        .child(line)
}

/// One part of a call in full, in the dialog that has the room for it.
pub fn whole_part(k: &Kit, key: String, name: String, copy: El, fenced: &str) -> El {
    let head = row()
        .w_full()
        .justify_between()
        .items_center()
        .child(text(name).font(k.ty.ui).color(k.c.text_base))
        .child(copy);
    col()
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .child(head)
        .child(scroll_box(k, key, WHOLE_H, code(k, fenced)))
}

/// A drawing in a language nothing here draws: its source, under the name of the language.
pub fn source_box(k: &Kit, language: &str, fenced: &str) -> El {
    let name = text(language.to_string())
        .font(k.ty.small)
        .color(k.c.text_faint);
    boxed(k)
        .child(
            row()
                .w_full()
                .px(SP_3)
                .py(SP_2)
                .border_sides([0.0, 0.0, LINE, 0.0], k.c.border_muted)
                .child(name),
        )
        .child(col().w_full().padding(SP_3).child(code(k, fenced)))
}

/// Something in the corner of a block, seen while the pointer or the keyboard is on the block.
pub fn cornered(block: El, corner: El) -> El {
    col().w_full().hover_group().child(block).child(
        corner
            .pin(None, Some(SP_1), Some(SP_1), None)
            .group_opacity(0.0, 1.0),
    )
}

/// Moves are only for what came while the conversation was on screen.
pub fn arrives(e: El) -> El {
    e.transition(fade())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_of_the_spinner_goes_from_blade_to_blade_clockwise_and_leaves_a_tail() {
        for step in 0..=STEPS {
            let now: Vec<f32> = (0..STEPS).map(|blade| lit(blade, step)).collect();
            assert_eq!(now.iter().filter(|o| **o == 0.85).count(), 1);
            assert_eq!(now[step % STEPS], 0.85);
            assert_eq!(now[(step + STEPS - 1) % STEPS], 0.7, "the tail is behind");
        }
    }

    /// The room kept for a picture and the picture itself are both made by [`fit`], from the same numbers.
    #[test]
    fn a_picture_is_whole_never_larger_than_it_is_and_never_taller_than_its_place() {
        let near = |(w, r): (f32, f32), (wide, ratio): (f32, f32)| {
            assert!(
                (w - wide).abs() < 0.01 && (r - ratio).abs() < 0.01,
                "{w} {r}"
            );
        };
        near(fit([100.0, 50.0], IMAGE_H), (100.0 * ZOOM, 2.0));
        near(fit([4000.0, 1000.0], IMAGE_H), (TALK_W, 4.0));
        near(fit([1000.0, 4000.0], IMAGE_H), (IMAGE_H / 4.0, 0.25));
        near(fit([1000.0, 4000.0], STRIP_H), (STRIP_H / 4.0, 0.25));
    }
}
