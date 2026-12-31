//! Two people wrote in one file (MOE-1509): what each changed of the text both had. Pure.

use crate::diff::{Kind, between};

/// Whose lines stay where both changed the same ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Mine,
    Theirs,
    /// Mine, and theirs under them.
    Both,
}

/// Lines of the text both had, and what is in their place.
struct Change<'a> {
    from: usize,
    to: usize,
    lines: Vec<&'a str>,
}

fn changes<'a>(base: &[&str], text: &[&'a str]) -> Vec<Change<'a>> {
    let mut all: Vec<Change> = vec![];
    for (kind, was, is) in between(base, text) {
        if kind == Kind::Ctx {
            continue;
        }
        // `was` is where it is in the old text, for a line that came too.
        match all.last_mut().filter(|c| c.to == was) {
            Some(c) => match kind {
                Kind::Del => c.to = was + 1,
                _ => c.lines.push(text[is]),
            },
            None => all.push(match kind {
                Kind::Del => Change { from: was, to: was + 1, lines: vec![] },
                _ => Change { from: was, to: was, lines: vec![text[is]] },
            }),
        }
    }
    all
}

/// What `side` has where `base` has the lines from `from` to `to`.
fn there<'a>(base: &[&'a str], side: &[Change<'a>], from: usize, to: usize) -> Vec<&'a str> {
    let (mut all, mut at) = (vec![], from);
    for c in side {
        all.extend(&base[at..c.from]);
        all.extend(&c.lines);
        at = c.to;
    }
    all.extend(&base[at..to]);
    all
}

/// The text with what both changed of `base`, and in how many places they changed the same lines, or lines with none between them. There
/// `keep` says whose stay; the same change by both is no such place.
pub fn three(base: &str, mine: &str, theirs: &str, keep: Keep) -> (String, usize) {
    // With their ends: a last line without one is another line.
    let (b, m, t): (Vec<&str>, Vec<&str>, Vec<&str>) = (base.split_inclusive('\n').collect(), mine.split_inclusive('\n').collect(), theirs.split_inclusive('\n').collect());
    let (ours, others) = (changes(&b, &m), changes(&b, &t));
    let (mut out, mut at, mut clashes) = (String::new(), 0, 0);
    let (mut i, mut j) = (0, 0);
    while i < ours.len() || j < others.len() {
        let (i0, j0) = (i, j);
        let first = [ours.get(i), others.get(j)].into_iter().flatten().map(|c| c.from).min().unwrap_or(at);
        let mut to = first;
        // All that touches, from both: one of them may bridge two of the other.
        loop {
            let before = (i, j);
            for (n, side) in [(&mut i, &ours), (&mut j, &others)] {
                while let Some(c) = side.get(*n).filter(|c| c.from <= to) {
                    to = to.max(c.to);
                    *n += 1;
                }
            }
            if before == (i, j) {
                break;
            }
        }
        out.extend(b[at..first].iter().copied());
        let (my, their) = (there(&b, &ours[i0..i], first, to), there(&b, &others[j0..j], first, to));
        let said: Vec<&str> = if j == j0 || my == their {
            my
        } else if i == i0 {
            their
        } else {
            clashes += 1;
            match keep {
                Keep::Mine => my,
                Keep::Theirs => their,
                Keep::Both => my.into_iter().chain(their).collect(),
            }
        };
        for l in said {
            // A last line with no end is not joined to the one that came after it.
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(l);
        }
        at = to;
    }
    for l in &b[at..] {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(l);
    }
    (out, clashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "um\ndois\ntres\nquatro\ncinco\n";

    fn both(mine: &str, theirs: &str) -> (String, usize) {
        three(BASE, mine, theirs, Keep::Mine)
    }

    #[test]
    fn what_each_one_changed_far_from_the_other_is_all_there() {
        let (mine, theirs) = ("UM\ndois\ntres\nquatro\ncinco\n", "um\ndois\ntres\nquatro\ncinco\nseis\n");
        assert_eq!(both(mine, theirs), ("UM\ndois\ntres\nquatro\ncinco\nseis\n".into(), 0));
        assert_eq!(both(theirs, mine), ("UM\ndois\ntres\nquatro\ncinco\nseis\n".into(), 0), "whoever is who");
        // Lines that went and lines that came.
        assert_eq!(both("dois\ntres\nquatro\ncinco\n", "um\ndois\ntres\nnovo\nquatro\ncinco\n"), ("dois\ntres\nnovo\nquatro\ncinco\n".into(), 0));
    }

    #[test]
    fn one_that_changed_nothing_takes_the_other_as_it_is() {
        for other in ["", "x", BASE, "um\ncinco", "\n\n", "zero\num\ndois\ntres\nquatro\ncinco\n"] {
            assert_eq!(both(BASE, other), (other.to_string(), 0), "{other:?}");
            assert_eq!(both(other, BASE), (other.to_string(), 0), "{other:?}");
            assert_eq!(both(other, other), (other.to_string(), 0), "the same by both: {other:?}");
        }
    }

    #[test]
    fn the_same_lines_changed_by_both_are_a_choice() {
        let (mine, theirs) = ("um\nDOIS\ntres\nquatro\ncinco\n", "um\ndois!\ntres\nquatro\nCINCO\n");
        let of = |keep| three(BASE, mine, theirs, keep);
        assert_eq!(of(Keep::Mine), ("um\nDOIS\ntres\nquatro\nCINCO\n".into(), 1), "what is far from it comes in all the same");
        assert_eq!(of(Keep::Theirs), ("um\ndois!\ntres\nquatro\nCINCO\n".into(), 1));
        assert_eq!(of(Keep::Both), ("um\nDOIS\ndois!\ntres\nquatro\nCINCO\n".into(), 1));
        // With no line between them they are one place, and so are two that came in the same one.
        assert_eq!(both("um\nDOIS\ntres\nquatro\ncinco\n", "um\ndois\nTRES\nquatro\ncinco\n").1, 1);
        assert_eq!(both("um\na\ndois\ntres\nquatro\ncinco\n", "um\nb\ndois\ntres\nquatro\ncinco\n").1, 1);
        // One of mine over two of theirs.
        assert_eq!(three(BASE, "um\nX\ncinco\n", "um\nDOIS\ntres\nQUATRO\ncinco\n", Keep::Theirs), ("um\nDOIS\ntres\nQUATRO\ncinco\n".into(), 1));
    }

    #[test]
    fn a_last_line_with_no_end_is_never_joined_to_another() {
        assert_eq!(three("a", "a\nb", "a", Keep::Mine), ("a\nb".into(), 0));
        assert_eq!(three("a\nb", "a\nX", "a\nY", Keep::Both), ("a\nX\nY".into(), 1));
        assert_eq!(three("", "x", "y", Keep::Both), ("x\ny".into(), 1));
    }
}
