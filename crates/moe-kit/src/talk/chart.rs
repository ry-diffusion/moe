//! The four charts an agent may write (`artifacts.rs`, `chart_view`). `rune-kit` has the bars and the line; the area and the pie are drawn here.

use rune::{Color, El, LineCap, Path, Shape, col, el, row, text};
use rune_kit::{BarChart, Kit, LineChart};

use super::boxed;
use crate::values::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plot {
    Bars,
    Line,
    Area,
    Pie,
}

/// More names than this under an area would run into each other.
const NAMES: usize = 8;
/// How strong the area is under its line.
const UNDER: f32 = 0.4;
/// A slice thinner than this has no name: half a degree.
const THIN: f32 = std::f32::consts::PI / 360.0;

pub fn chart(
    k: &Kit,
    key: String,
    title: Option<String>,
    points: &[(String, f64)],
    plot: Plot,
) -> El {
    let named = title.clone().unwrap_or_default();
    let ink = k.c.text_accent;
    let drawn = match plot {
        Plot::Bars => BarChart::new(key)
            .label(named)
            .bars(points.iter().map(|(name, v)| (name.clone(), *v as f32)))
            .color(ink)
            .height(CHART_H)
            .build(k),
        Plot::Line => LineChart::new(key)
            .label(named.clone())
            .labels(points.iter().map(|p| p.0.clone()))
            .series_colored(
                named,
                points.iter().map(|p| p.1 as f32).collect::<Vec<f32>>(),
                ink,
            )
            .height(CHART_H)
            .build(k),
        Plot::Area => said(area(k, points), key, &named, points),
        Plot::Pie => said(pie(k, points), key, &named, points),
    };
    let title = title.map(|t| text(t).font(k.ty.ui_medium).color(k.c.text_base).wrap());
    boxed(k)
        .padding(SP_4)
        .gap(SP_2)
        .radius(RAD_LG)
        .fill(k.c.layer_01)
        .children(title)
        .child(drawn)
}

/// A drawing says nothing by itself: its name and its values go to who does not see it.
fn said(drawn: El, key: String, title: &str, points: &[(String, f64)]) -> El {
    let values = points.iter().map(|(name, v)| format!("{name}: {v}"));
    let all: Vec<String> = (!title.is_empty())
        .then(|| title.to_string())
        .into_iter()
        .chain(values)
        .collect();
    drawn.key(key).role("img").label(all.join(", "))
}

fn area(k: &Kit, points: &[(String, f64)]) -> El {
    let (ink, floor) = (k.c.text_accent, k.c.border_muted);
    let values: Vec<f32> = points.iter().map(|p| p.1 as f32).collect();
    let drawing = el().w_full().grow(1.0).shape_with(move |[w, h], _| {
        let base = Shape::new().line([0.0, h], [w, h], LINE, LineCap::Butt, floor);
        let line = heights(&values, w, h);
        let ([first, ..], [.., last]) = (line.as_slice(), line.as_slice()) else {
            return base;
        };
        let edge = line
            .iter()
            .skip(1)
            .fold(Path::new().move_to(*first), |p, at| p.line_to(*at));
        let under = edge
            .clone()
            .line_to([last[0], h])
            .line_to([first[0], h])
            .close();
        base.fill_path(&under, ink.alpha(UNDER))
            .stroke_path(&edge, RULE, LineCap::Round, ink)
    });
    let every = points.len().div_ceil(NAMES).max(1);
    let names = points.iter().step_by(every).map(|(name, _)| {
        text(name.clone())
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate()
            .min_w(0.0)
            .shrink()
    });
    let names = row().w_full().gap(SP_2).justify_between().children(names);
    col()
        .w_full()
        .h(CHART_H)
        .gap(SP_1)
        .child(drawing)
        .child(names)
}

/// Where each value is in a box `w` by `h`, from zero (or the lowest one under it) up.
fn heights(values: &[f32], w: f32, h: f32) -> Vec<[f32; 2]> {
    let low = values.iter().copied().fold(0.0, f32::min);
    let high = values.iter().copied().fold(0.0, f32::max);
    let (room, tall) = (h - SP_2, (high - low).max(f32::EPSILON));
    let step = w / values.len().saturating_sub(1).max(1) as f32;
    let all = values.iter().enumerate();
    all.map(|(n, v)| [n as f32 * step, h - (v - low) / tall * room])
        .collect()
}

/// One slice: where it starts and ends, clockwise from the top.
fn slices(points: &[(String, f64)]) -> Vec<(f32, f32)> {
    let worth = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let all: f64 = points.iter().map(|p| worth(p.1)).sum();
    let mut from = 0.0;
    let share = |v: f64| (worth(v) / all.max(f64::MIN_POSITIVE)) as f32 * std::f32::consts::TAU;
    let one = |p: &(String, f64)| {
        let start = from;
        from += share(p.1);
        (start, from)
    };
    points.iter().map(one).collect()
}

fn pie(k: &Kit, points: &[(String, f64)]) -> El {
    // `gpui-component`, `pie_chart.rs`: two fifths of the height, and the names a little away from it.
    let (round, away) = (CHART_H * 0.4, CHART_H * 0.4 + PIE_GAP);
    let (wide, mid) = (2.0 * away, CHART_H / 2.0);
    let palette = [
        k.c.text_accent,
        k.c.success.fg,
        k.c.warning.fg,
        k.c.danger.fg,
        hsl(0.6, 0.55, 0.55),
        hsl(0.75, 0.45, 0.6),
    ];
    let at = |turn: f32, far: f32| [away + far * turn.sin(), mid - far * turn.cos()];
    let all = slices(points);
    // The same name has the same colour, as today.
    let ink = |n: usize| {
        let first = points.iter().position(|p| p.0 == points[n].0);
        palette[first.unwrap_or(n) % palette.len()]
    };
    let mut names: Vec<Name> = (all.iter().enumerate())
        .filter(|(_, (from, to))| to - from >= THIN)
        .map(|(n, (from, to))| {
            let middle = (from + to) / 2.0;
            Name {
                n,
                from: at(middle, round),
                y: at(middle, away)[1],
                right: middle.sin() >= 0.0,
            }
        })
        .collect();
    for right in [true, false] {
        spread(names.iter_mut().filter(|n| n.right == right).collect());
    }
    let paints: Vec<(f32, f32, Color)> = (all.iter().enumerate())
        .map(|(n, (from, to))| (*from, *to, ink(n)))
        .collect();
    let leads: Vec<[[f32; 2]; 2]> = (names.iter())
        .map(|n| [n.from, [if n.right { wide } else { 0.0 }, n.y]])
        .collect();
    let lead = k.c.border_base;
    let drawing = el().size(wide, CHART_H).shape_with(move |_, _| {
        let shape = Shape::new();
        let shape = leads.iter().fold(shape, |s, [from, to]| {
            s.line(*from, *to, LINE, LineCap::Butt, lead)
        });
        paints.iter().fold(shape, |s, (from, to, ink)| {
            // From the right, as an arc is measured.
            let quarter = std::f32::consts::FRAC_PI_2;
            let mut turn = *from;
            let mut edge = Path::new().move_to([away, mid]);
            while turn < *to {
                edge = edge.line_to(point([away, mid], round, turn - quarter));
                turn += ARC;
            }
            let edge = edge.line_to(point([away, mid], round, to - quarter));
            s.fill_path(&edge.close(), *ink)
        })
    });
    let words = names.iter().map(|n| {
        let (top, beside) = (Some(n.y - LEAD_SM / 2.0), Some(wide + SP_1));
        let name = text(points[n.n].0.clone())
            .font(k.ty.small)
            .color(k.c.text_base)
            .max_w(PIE_NAME_W)
            .truncate();
        if n.right {
            name.pin(beside, top, None, None)
        } else {
            name.pin(None, top, beside, None)
        }
    });
    let whole = el().size(wide, CHART_H).child(drawing).children(words);
    row().w_full().h(CHART_H).justify_center().child(whole)
}

/// Small enough for its corners not to be seen.
const ARC: f32 = 0.04;

fn point([x, y]: [f32; 2], far: f32, turn: f32) -> [f32; 2] {
    [x + far * turn.cos(), y + far * turn.sin()]
}

/// The name of a slice: the edge its line starts on, its height, and its side.
struct Name {
    n: usize,
    from: [f32; 2],
    y: f32,
    right: bool,
}

/// Names on the same side keep a line between them, and all of them stay in the chart.
fn spread(mut names: Vec<&mut Name>) {
    names.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut top = LEAD_SM / 2.0;
    for n in &mut names {
        n.y = n.y.max(top);
        top = n.y + LEAD_SM;
    }
    let mut bottom = CHART_H - LEAD_SM / 2.0;
    for n in names.iter_mut().rev() {
        n.y = n.y.min(bottom);
        bottom = n.y - LEAD_SM;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(all: &[f64]) -> Vec<(String, f64)> {
        let one = |(n, v): (usize, &f64)| (format!("p{n}"), *v);
        all.iter().enumerate().map(one).collect()
    }

    #[test]
    fn a_pie_is_whole_and_each_slice_is_its_share() {
        let all = slices(&points(&[1.0, 1.0, 2.0]));
        let turn = std::f32::consts::TAU;
        for ((from, to), (a, b)) in all.iter().zip([(0.0, 0.25), (0.25, 0.5), (0.5, 1.0)]) {
            assert!((from - a * turn).abs() < 1e-4 && (to - b * turn).abs() < 1e-4);
        }
        // Nothing to share, or a value that is no share, takes no room and breaks nothing.
        assert!(
            slices(&points(&[0.0, -3.0, f64::NAN]))
                .iter()
                .all(|(a, b)| a == b)
        );
    }

    #[test]
    fn an_area_goes_from_the_floor_to_near_the_top() {
        let all = heights(&[0.0, 5.0, 10.0], 200.0, 100.0);
        assert_eq!(all[0], [0.0, 100.0]);
        assert!(
            all[2][0] == 200.0 && (all[2][1] - SP_2).abs() < 0.001,
            "{all:?}"
        );
        assert_eq!(heights(&[4.0], 200.0, 100.0).len(), 1);
        assert_eq!(heights(&[0.0, 0.0], 200.0, 100.0)[1], [200.0, 100.0]);
    }

    #[test]
    fn the_names_of_a_side_do_not_cover_each_other() {
        let name = |n| Name {
            n,
            from: [0.0; 2],
            y: 10.0,
            right: true,
        };
        let mut all: Vec<Name> = (0..5).map(name).collect();
        spread(all.iter_mut().collect());
        let mut ys: Vec<f32> = all.iter().map(|n| n.y).collect();
        ys.sort_by(f32::total_cmp);
        assert!(
            ys.windows(2).all(|w| w[1] - w[0] >= LEAD_SM - 0.01),
            "{ys:?}"
        );
    }
}
