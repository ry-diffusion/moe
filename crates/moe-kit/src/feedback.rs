//! Waiting: skeleton, progress and loader. These are the only parts that move without being touched, and only while something is going on.

use rune::{Beat, Easing, El, Icon, LoopSpec, Sequence, col, el, icon, row, text};
use rune_kit::{Kit, Progress};

use crate::motion::{fade, moves};
use crate::values::{GLYPH_MD, LEAD_SM, RAD_SM, SP_2, SP_3, TALK_W};

/// Enough for a soft movement, and half the work of a screen's 60.
const RATE: f32 = 30.0;

/// `lines` bars where words will be, the last one shorter. A shine passes over them.
pub fn skeleton(k: &Kit, lines: usize) -> El {
    let bars = (0..lines).map(|i| {
        let bar = row()
            .h(SP_3)
            .radius(RAD_SM)
            .fill(k.c.layer_03)
            .children(shine(k));
        if lines > 1 && i + 1 == lines {
            bar.w_frac(0.6)
        } else {
            bar.w_full()
        }
    });
    let whole = col().w_full().gap(SP_2).a11y_hidden();
    whole.trace_name(crate::check::SKELETON).children(bars)
}

fn shine(k: &Kit) -> Option<El> {
    let clear = k.c.text_base.alpha(0.0);
    let light = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0.0, clear), (0.5, k.c.hover), (1.0, clear)],
        )
        .looping(
            LoopSpec::slide(1.4, [-1.0, 0.0], [1.0, 0.0])
                .easing(Easing::LINEAR)
                .fps(RATE),
        );
    let window = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_rounded(RAD_SM)
        .child(light);
    (!moves(k).reduced).then_some(window)
}

/// Four waves of a line, in a square so that icons can carry it.
static WAVE: Icon = Icon {
    name: "moe-wave",
    view: 80.0,
    body: r#"<path d="M-20 40q5 -6 10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0t10 0" stroke="currentColor" stroke-width="4" fill="none"/>"#,
};
const TILE: f32 = 80.0;
/// Pieces of wave laid side by side: the widest bar, and one more to slide by.
const TILES: usize = 10;
const TRACK_H: f32 = SP_3;

/// `None` is "how much is unknown". The bar waves while it goes on and is straight when it is done, or always with Reduce Motion.
pub fn progress(k: &Kit, label: &str, value: Option<f32>) -> El {
    let done = value.is_some_and(|v| v >= 1.0);
    let straight = || Progress::new(value).label(label).show_value().build(k);
    let bar = if done || moves(k).reduced {
        el().key("straight").w_full().child(straight())
    } else {
        let strip = row()
            .absolute(0.0, (TRACK_H - TILE) / 2.0)
            .children((0..TILES).map(|_| icon(&WAVE, TILE).color(k.c.text_accent)))
            // One tile to the right, and the next one is where the first was.
            .looping(
                LoopSpec::slide(1.6, [-1.0 / TILES as f32, 0.0], [0.0, 0.0])
                    .easing(Easing::LINEAR)
                    .fps(RATE),
            );
        let said = value.map(|v| format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round()));
        let words = |s: String| text(s).font(k.ty.text_small).color(k.c.text_base);
        let head = row()
            .w_full()
            .justify_between()
            .child(words(label.to_string()))
            .children(said.clone().map(words))
            .a11y_hidden();
        let window = row()
            .key("window")
            .h(TRACK_H)
            .w_frac(value.map_or(1.0, |v| v.clamp(0.0, 1.0)))
            .motion(moves(k).base())
            .clip_rounded(RAD_SM)
            .child(strip);
        let track = row()
            .w_full()
            .h(TRACK_H)
            .radius(RAD_SM)
            .fill(k.c.layer_03)
            // The window's own corners are smaller than the track's while it is narrower than two of them.
            .clip_rounded(RAD_SM)
            .child(window);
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

static ROUND: Icon = shape(
    "moe-loader-round",
    r#"<circle cx="20" cy="20" r="15" fill="currentColor"/>"#,
);
static SQUARE: Icon = shape(
    "moe-loader-square",
    r#"<rect x="6" y="6" width="28" height="28" rx="9" fill="currentColor"/>"#,
);
static CLOVER: Icon = shape(
    "moe-loader-clover",
    r#"<path d="M20 9A8.5 8.5 0 0 1 31 20A8.5 8.5 0 0 1 20 31A8.5 8.5 0 0 1 9 20A8.5 8.5 0 0 1 20 9Z" fill="currentColor"/>"#,
);

const fn shape(name: &'static str, body: &'static str) -> Icon {
    Icon {
        name,
        view: 40.0,
        body,
    }
}

const fn there(at: f64) -> Beat {
    Beat::new(at)
}

const fn away(at: f64) -> Beat {
    Beat::new(at).opacity(0.0).scale(0.7)
}

/// Each shape in turn, while the one before it leaves.
const TURNS: [(&Icon, &[Beat]); 3] = [
    (
        &ROUND,
        &[there(0.0), there(0.6), away(0.8), away(2.2), there(2.4)],
    ),
    (
        &SQUARE,
        &[
            away(0.0),
            away(0.6),
            there(0.8),
            there(1.4),
            away(1.6),
            away(2.4),
        ],
    ),
    (
        &CLOVER,
        &[away(0.0), away(1.4), there(1.6), there(2.2), away(2.4)],
    ),
];

/// A shape that turns and becomes another. `label` says what is being waited for.
pub fn loader(k: &Kit, label: &str) -> El {
    let drawn = |i: &'static Icon| icon(i, GLYPH_MD).color(k.c.text_accent);
    let shapes = if moves(k).reduced {
        el().child(drawn(&ROUND))
    } else {
        el().children(TURNS.map(|(i, beats)| {
            drawn(i)
                .absolute(0.0, 0.0)
                .looping(LoopSpec::sequence(Sequence::new(beats).repeating()).fps(RATE))
        }))
        .looping(LoopSpec::rotation(4.8).fps(RATE))
    };
    el().size(GLYPH_MD, GLYPH_MD)
        .role("progressbar")
        .label(label.to_string())
        .child(shapes.size(GLYPH_MD, GLYPH_MD).a11y_hidden())
}
