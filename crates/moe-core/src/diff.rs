//! Unified-diff parsing and the review prompt for line comments in the Changes panel (the current app's and the Host's, card MOE-1105).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Header,
    Hunk,
    Add,
    Del,
    Ctx,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DLine {
    pub kind: Kind,
    /// New-file number for added/context lines, old-file number for removed ones; 0 for headers.
    pub no: u32,
    /// The raw line, prefix included.
    pub text: String,
}

impl DLine {
    pub fn commentable(&self) -> bool {
        matches!(self.kind, Kind::Add | Kind::Del | Kind::Ctx)
    }
}

/// A pending review comment, anchored to a diff line of `file`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub file: String,
    pub kind: Kind,
    pub no: u32,
    pub line: String,
    pub body: String,
}

impl Comment {
    pub fn at(&self, file: &str, l: &DLine) -> bool {
        self.file == file && self.kind == l.kind && self.no == l.no
    }
}

/// Parses `git diff` output into numbered lines; text outside hunks is kept as headers.
pub fn parse(out: &str) -> Vec<DLine> {
    let (mut old, mut new, mut in_hunk) = (0u32, 0u32, false);
    let mut v = Vec::new();
    for t in out.lines() {
        let (kind, no) = if let Some(rest) = t.strip_prefix("@@ ") {
            let num = |sign: char| rest.split(' ').find_map(|w| w.strip_prefix(sign)).and_then(|w| w.split(',').next()?.parse().ok()).unwrap_or(0);
            (old, new, in_hunk) = (num('-'), num('+'), true);
            (Kind::Hunk, 0)
        } else if t.starts_with("diff --git") {
            in_hunk = false;
            (Kind::Header, 0)
        } else if !in_hunk {
            (Kind::Header, 0)
        } else if t.starts_with('+') {
            new += 1;
            (Kind::Add, new - 1)
        } else if t.starts_with('-') {
            old += 1;
            (Kind::Del, old - 1)
        } else if t.starts_with('\\') {
            (Kind::Header, 0) // "\ No newline at end of file"
        } else {
            old += 1;
            new += 1;
            (Kind::Ctx, new - 1)
        };
        v.push(DLine { kind, no, text: t.to_string() });
    }
    v
}

/// More changes than this between two texts are told as one: all of the old lines, then all of the new ones.
const MOST: usize = 1000;

/// The lines of both texts in order, by the fewest changes (Myers): each is only in the old one, only in the new one or in both, and has its
/// place in the two, from 0.
pub fn between(old: &[&str], new: &[&str]) -> Vec<(Kind, usize, usize)> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut all: Vec<_> = (0..tail).map(|n| (Kind::Ctx, old.len() - 1 - n, new.len() - 1 - n)).collect();
    let (mut x, mut y) = (a.len(), b.len());
    // How far each diagonal got with one change less: the diagonals of `n` changes are `-n..=n`.
    let from = |rows: &[Vec<usize>], n: usize, k: isize| {
        let row = n.checked_sub(1).and_then(|n| rows.get(n));
        let at = |k: isize| row.and_then(|r| r.get(usize::try_from(k + n.cast_signed() - 1).ok()?).copied());
        (at(k + 1), at(k - 1).map(|x| x + 1))
    };
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let found = !a.is_empty() && !b.is_empty() && (0..=MOST.min(a.len() + b.len())).any(|n| {
        let mut row = vec![0; 2 * n + 1];
        let mut end = false;
        for k in (0..=2 * n).step_by(2) {
            let way = k.cast_signed() - n.cast_signed();
            let (down, right) = from(&rows, n, way);
            let mut x = down.max(right).unwrap_or(0);
            while let (Some(l), Some(r)) = (a.get(x), b.get(x.wrapping_add_signed(-way)))
                && l == r
            {
                x += 1;
            }
            row[k] = x;
            end |= x == a.len() && x.wrapping_add_signed(-way) == b.len();
        }
        rows.push(row);
        end
    });
    for n in (0..rows.len()).rev().filter(|_| found) {
        let (down, right) = from(&rows, n, x.cast_signed() - y.cast_signed());
        let start = down.max(right).unwrap_or(0);
        while x > start {
            (x, y) = (x - 1, y - 1);
            all.push((Kind::Ctx, head + x, head + y));
        }
        if n > 0 && down == Some(start) {
            y -= 1;
            all.push((Kind::Add, head + x, head + y));
        } else if n > 0 {
            x -= 1;
            all.push((Kind::Del, head + x, head + y));
        }
    }
    all.extend((0..y).rev().map(|y| (Kind::Add, head + x, head + y)));
    all.extend((0..x).rev().map(|x| (Kind::Del, head + x, head)));
    all.extend((0..head).rev().map(|n| (Kind::Ctx, n, n)));
    all.reverse();
    all
}

/// A place where two texts differ: its lines in each, some of them the same in both, and the number of the first one in each.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    pub old: String,
    pub new: String,
    pub at: (u32, u32),
}

/// Where `new` differs from `old`, with `around` lines before and after. Two places that touch are one.
pub fn places(old: &str, new: &str, around: usize) -> Vec<Place> {
    let (was, is): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let all = between(&was, &is);
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    for (n, _) in all.iter().enumerate().filter(|(_, l)| l.0 != Kind::Ctx) {
        let (from, to) = (n.saturating_sub(around), (n + around + 1).min(all.len()));
        match spans.last_mut().filter(|s| from <= s.end) {
            Some(s) => s.end = to,
            None => spans.push(from..to),
        }
    }
    let number = |n: usize| u32::try_from(n + 1).unwrap_or(u32::MAX);
    let place = |s: std::ops::Range<usize>| {
        let lines = &all[s];
        let of = |not: Kind| lines.iter().filter(move |l| l.0 != not);
        Place {
            old: of(Kind::Add).map(|l| was[l.1]).collect::<Vec<_>>().join("\n"),
            new: of(Kind::Del).map(|l| is[l.2]).collect::<Vec<_>>().join("\n"),
            at: (number(lines[0].1), number(lines[0].2)),
        }
    };
    spans.into_iter().map(place).collect()
}

/// The single prompt that carries every pending comment to the agent.
pub fn review_prompt(comments: &[Comment]) -> String {
    let mut s = String::from("Code review comments on the current changes. Each entry is `path:line`, the line, then the comment.\n");
    for c in comments {
        let side = match c.kind {
            Kind::Del => " (removed line, old-file number)",
            _ => "",
        };
        s.push_str(&format!("\n{}:{}{side}\n```\n{}\n```\n{}\n", c.file, c.no, c.line.get(1..).unwrap_or_default(), c.body.trim()));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -3,3 +3,4 @@ fn x\n a\n-b\n+B\n+C\n c\n\\ No newline at end of file\n";

    #[test]
    fn two_texts_are_told_apart_line_by_line() {
        let told = |old: &str, new: &str| -> String {
            let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
            let all = between(&old, &new);
            let line = |(is, x, y): &(Kind, usize, usize)| match is {
                Kind::Del => format!("-{}", old[*x]),
                Kind::Add => format!("+{}", new[*y]),
                _ => format!("{}{}", if old[*x] == new[*y] { " " } else { "?" }, old[*x]),
            };
            all.iter().map(line).collect::<Vec<_>>().join(",")
        };
        assert_eq!(told("a\nb\nc", "a\nB\nc"), " a,-b,+B, c");
        assert_eq!(told("a\nb\nc\na\nb\nb\na", "c\nb\na\nb\na\nc"), "-a,-b, c,+b, a, b,-b, a,+c");
        assert_eq!((told("", "a\nb"), told("a\nb", ""), told("a", "a")), ("+a,+b".into(), "-a,-b".into(), " a".into()));
        // Too many changes to look for the fewest: still every line of both, once.
        let many = |of: &str| (0..700).map(|n| format!("{of}{n}\n")).collect::<String>();
        let far = told(&many("x"), &many("y"));
        assert_eq!((far.matches("-x").count(), far.matches("+y").count(), far.find("+y") > far.rfind("-x")), (700, 700, true));
    }

    #[test]
    fn a_place_that_changed_knows_its_lines() {
        let old: String = (1..=30).map(|n| format!("l{n}\n")).collect();
        let new = old.replace("l5\n", "l5\nnova\n").replace("l20\n", "").replace("l22\n", "L22\n");
        let all = places(&old, &new, 1);
        assert_eq!(all[0], Place { old: "l5\nl6".into(), new: "l5\nnova\nl6".into(), at: (5, 5) });
        assert_eq!(all[1], Place { old: "l19\nl20\nl21\nl22\nl23".into(), new: "l19\nl21\nL22\nl23".into(), at: (19, 20) });
        assert_eq!((all.len(), places("a\n", "a\n", 3)), (2, vec![]));
    }

    #[test]
    fn numbers_lines_per_side() {
        let l = parse(D);
        let n: Vec<_> = l.iter().filter(|l| l.commentable()).map(|l| (l.kind, l.no)).collect();
        assert_eq!(n, vec![(Kind::Ctx, 3), (Kind::Del, 4), (Kind::Add, 4), (Kind::Add, 5), (Kind::Ctx, 6)]);
        assert_eq!(l[2].kind, Kind::Header); // "--- a/f" is not a removed line
        assert_eq!(l.last().unwrap().kind, Kind::Header);
    }

    #[test]
    fn hunk_without_count_and_second_file() {
        let l = parse("diff --git a/g b/g\n--- a/g\n+++ b/g\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/h b/h\n--- a/h\n+++ b/h\n@@ -9 +9 @@\n+z\n");
        let n: Vec<_> = l.iter().filter(|l| l.commentable()).map(|l| l.no).collect();
        assert_eq!(n, vec![1, 1, 9]);
    }

    #[test]
    fn prompt_lists_path_line_text_comment() {
        let c = |kind, no, line: &str, body: &str| Comment { file: "a.rs".into(), kind, no, line: line.into(), body: body.into() };
        let p = review_prompt(&[c(Kind::Add, 5, "+let x = 1;", " rename x "), c(Kind::Del, 4, "-old()", "why removed?")]);
        assert!(p.contains("a.rs:5\n```\nlet x = 1;\n```\nrename x\n"));
        assert!(p.contains("a.rs:4 (removed line, old-file number)\n```\nold()\n```\nwhy removed?"));
    }
}
