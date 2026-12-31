//! Waiting: the loading indicator and progress. These are the only parts that move without being touched, and only while something is going on.

use std::fmt::Write as _;
use std::sync::LazyLock;

use rune::{Beat, Easing, El, Icon, LoopSpec, Sequence, col, el, icon, row, text};
use rune_kit::{Kit, Progress};

use crate::loader_shapes::SHAPES;
use crate::motion::{fade, moves};
use crate::values::{GLYPH_LG, LEAD_SM, LOADING, LOOP_RATE, SP_1, SP_2, SP_3, SP_4, TALK_W};

/// Where something is still coming: Material's loading indicator, in the middle, one for the whole place. What is waited for is said by what is
/// around it.
pub fn loading(k: &Kit) -> El {
    loading_with(k, Vec::new())
}

/// More of what is there already: a line at the end that it comes to, and not a place of its own.
pub fn loading_line(k: &Kit, said: String) -> El {
    let words = text(said.clone()).font(k.ty.text_small);
    let line = row().w_full().padding(SP_4).gap(SP_2).center();
    let line = line.child(loader(k, &said));
    line.child(words.color(k.c.text_faint).a11y_hidden())
}

/// [`loading`] with what there is to say and to do under it. The shape stays where it was without them.
pub fn loading_with(k: &Kit, under: Vec<El>) -> El {
    let shape = morphing(k, LOADING, k.c.text_accent);
    let under = col()
        .w_full()
        .px(SP_4)
        .gap(SP_3)
        .items_center()
        .children(under);
    col()
        .w_full()
        .grow(1.0)
        .items_center()
        .trace_name(crate::check::LOADING)
        .child(el().grow(1.0))
        .child(el().padding(SP_4).a11y_hidden().child(shape))
        .child(under.grow(1.0))
}

/// Four waves of a line, in a square so that icons can carry it.
static WAVE: Icon = Icon {
    name: "moe-wave",
    view: 80.0,
    body: r#"<path d="M-20 40q5 -6 10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0" stroke="currentColor" stroke-width="4" fill="none"/>"#,
};
const TILE: f32 = 80.0;
/// Pieces of wave laid side by side: the widest bar, and one more to slide by.
const TILES: usize = (TALK_W / TILE) as usize + 2;
/// Room for the wave, and the line it is drawn with.
const WAVE_H: f32 = SP_3;
const TRACK: f32 = 4.0;

/// The piece of wave that goes from one side to the other while how much there is to do is not known.
static RUN: Icon = Icon {
    name: "moe-wave-run",
    view: 240.0,
    body: r#"<path d="M10 120q5 -6 10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0" stroke="currentColor" stroke-width="4" stroke-linecap="round" fill="none"/>"#,
};
const RUN_W: f32 = 240.0;

/// How much of it is done, for [`progress`].
pub fn share(done: u64, of: u64) -> f32 {
    (done as f64 / of.max(1) as f64) as f32
}

/// `None` is "how much is unknown". The bar waves while it goes on and is straight when it is done, or always with Reduce Motion.
pub fn progress(k: &Kit, label: &str, value: Option<f32>) -> El {
    let done = value.is_some_and(|v| v >= 1.0);
    let straight = || Progress::new(value).label(label).show_value().build(k);
    let bar = if done || moves(k).reduced {
        el().key("straight").w_full().child(straight())
    } else {
        let said = value.map(|v| format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round()));
        let words = |s: String| text(s).font(k.ty.text_small).color(k.c.text_base);
        let head = row()
            .w_full()
            .justify_between()
            .child(words(label.to_string()))
            .children(said.clone().map(words))
            .a11y_hidden();
        // What is left is a thin line, apart from the wave, with a dot where it ends.
        let line = || row().h(TRACK).radius(TRACK / 2.0).fill(k.c.layer_03);
        let track = if let Some(v) = value {
            let strip = row()
                .absolute(0.0, (WAVE_H - TILE) / 2.0)
                .children((0..TILES).map(|_| icon(&WAVE, TILE).color(k.c.text_accent)))
                // One tile to the right, and the next one is where the first was.
                .looping(
                    LoopSpec::slide(1.6, [-1.0 / TILES as f32, 0.0], [0.0, 0.0])
                        .easing(Easing::LINEAR)
                        .fps(LOOP_RATE),
                );
            let window = row()
                .key("window")
                .h(WAVE_H)
                .w_frac(v.clamp(0.0, 1.0))
                .shrink()
                .motion(moves(k).base())
                .clip_rounded(TRACK / 2.0)
                .child(strip);
            let end = el()
                .size(TRACK, TRACK)
                .radius(TRACK / 2.0)
                .fill(k.c.text_accent);
            row()
                .gap(SP_1)
                .child(window)
                .child(line().grow(1.0).min_w(TRACK).justify_end().child(end))
        } else {
            let run = row()
                .absolute(0.0, (WAVE_H - RUN_W) / 2.0)
                .child(icon(&RUN, RUN_W).color(k.c.text_accent));
            // The line stops where the wave is: this hides it.
            let hole = row()
                .absolute(0.0, 0.0)
                .size(RUN_W, WAVE_H)
                .fill(k.c.bg_base);
            let going = row()
                .absolute(0.0, 0.0)
                .w_full()
                .h(WAVE_H)
                .child(hole)
                .child(run)
                .looping(
                    LoopSpec::slide(2.4, [-RUN_W / TALK_W, 0.0], [1.0, 0.0])
                        .easing(Easing::EASE_IN_OUT)
                        .fps(LOOP_RATE),
                );
            row()
                .clip_rounded(TRACK / 2.0)
                .child(line().w_full())
                .child(going)
        };
        let track = track.w_full().h(WAVE_H).items_center();
        let wave = col()
            .key("wave")
            .w_full()
            .gap(SP_2)
            .role("progressbar")
            .label(label.to_string())
            .child(head)
            .child(track);
        match (value, said) {
            (Some(v), Some(said)) => wave
                .range_value(f64::from(v.clamp(0.0, 1.0)), 0.0, 1.0)
                .a11y_value(said),
            _ => wave,
        }
    };
    row()
        .w_full()
        .max_w(TALK_W)
        .min_h(LEAD_SM)
        .child(bar.transition(fade()))
}

/// The steps of one change of shape, each as how far it is on its way: it passes the next shape a little and comes back, as the spring of
/// `LoadingIndicator.kt` (androidx) does. The last one stays until the next change.
const WAY: [f32; 6] = [0.12, 0.42, 0.78, 1.04, 1.02, 1.0];
/// Seconds of one step, and of one change with its rest.
const STEP: f64 = 0.05;
const CHANGE: f64 = 0.65;
/// Seconds of a whole turn.
const TURN: f64 = 2.4;

/// Every step of every change, made once.
static STEPS: LazyLock<Vec<(Icon, Vec<Beat>)>> = LazyLock::new(|| {
    let whole = CHANGE * SHAPES.len() as f64;
    let step = |(n, w): (usize, usize)| {
        let (from, to) = (&SHAPES[n], &SHAPES[(n + 1) % SHAPES.len()]);
        let mut d = String::new();
        for (i, (a, b)) in from.iter().zip(to).enumerate() {
            let at = |c: usize| {
                let (a, b) = (f32::from(a[c]), f32::from(b[c]));
                (a + (b - a) * WAY[w]) / 10.0
            };
            let _ = write!(
                d,
                "{}{:.1} {:.1}",
                if i == 0 { "M" } else { "L" },
                at(0),
                at(1)
            );
        }
        let named = Icon {
            name: Box::leak(format!("moe-loader-{n}-{w}").into_boxed_str()),
            view: 48.0,
            body: Box::leak(format!(r#"<path d="{d}Z" fill="currentColor"/>"#).into_boxed_str()),
        };
        let from = CHANGE * n as f64 + STEP * w as f64;
        let to = if w + 1 == WAY.len() {
            CHANGE * (n + 1) as f64
        } else {
            from + STEP
        };
        // It is there from one moment to the other, and nowhere else.
        let mut beats = Vec::new();
        if from > 0.0 {
            beats.push(Beat::new(0.0).opacity(0.0));
            beats.push(Beat::new(from - EDGE).opacity(0.0));
        }
        beats.push(Beat::new(from));
        beats.push(Beat::new(to - EDGE));
        if to < whole {
            beats.push(Beat::new(to).opacity(0.0));
            beats.push(Beat::new(whole).opacity(0.0));
        }
        (named, beats)
    };
    let all = (0..SHAPES.len()).flat_map(|n| (0..WAY.len()).map(move |w| (n, w)));
    all.map(step).collect()
});
/// So short that no frame falls in it.
const EDGE: f64 = 0.001;

/// A shape that turns and becomes another. `label` says what is being waited for.
pub fn loader(k: &Kit, label: &str) -> El {
    let size = GLYPH_LG;
    morphing(k, size, k.c.text_accent)
        .role("progressbar")
        .label(label.to_string())
}

/// One of the shapes of Material, still: what stands behind an icon that has a page for itself. The same name has always the same one.
pub(crate) fn shape_of(name: &str) -> &'static Icon {
    let n = name
        .bytes()
        .fold(0usize, |n, b| n.wrapping_mul(31) ^ usize::from(b));
    &STEPS[(n % SHAPES.len()) * WAY.len() + WAY.len() - 1].0
}

/// The shape alone, for beside words that say what goes on.
pub(crate) fn morphing(k: &Kit, size: f32, ink: rune::Color) -> El {
    let shapes = if moves(k).reduced {
        el().child(icon(&STEPS[WAY.len() - 1].0, size).color(ink))
    } else {
        let one = |(i, beats): &'static (Icon, Vec<Beat>)| {
            let loops = LoopSpec::sequence(Sequence::new(beats).repeating());
            icon(i, size)
                .color(ink)
                .absolute(0.0, 0.0)
                .looping(loops.fps(LOOP_RATE))
        };
        el().children(STEPS.iter().map(one))
            .looping(LoopSpec::rotation(TURN).fps(LOOP_RATE))
    };
    el().size(size, size)
        .child(shapes.size(size, size).a11y_hidden())
}
