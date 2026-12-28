//! What "@" lists in the composer: the bots, and the project's files and folders by how well they match. One rule for the current app and for the
//! Host that answers a client. Listing the files (git, a walk) is I/O and stays in the Host.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::Cmd;

pub const MAX: usize = 50;

/// The files plus each of their parent directories (with a trailing "/"), sorted and unique.
pub fn with_dirs(files: Vec<String>) -> Vec<String> {
    let mut all: BTreeSet<String> = BTreeSet::new();
    for f in &files {
        for (i, _) in f.match_indices('/') {
            all.insert(f[..=i].to_string());
        }
    }
    all.extend(files);
    all.into_iter().collect()
}

/// Paths matching `q`: file name starts with it, then path contains it, then letters in order (fuzzy);
/// shorter paths first within a rank.
pub fn filter<'a>(paths: &'a [String], q: &str) -> Vec<&'a String> {
    let q = q.to_lowercase();
    let rank = |p: &str| {
        let p = p.to_lowercase();
        let name = p.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        if name.starts_with(&q) {
            Some(0)
        } else if p.contains(&q) {
            Some(1)
        } else {
            let mut it = p.chars();
            q.chars().all(|ch| it.any(|x| x == ch)).then_some(2)
        }
    };
    let mut hits: Vec<(u8, &String)> = paths.iter().filter_map(|p| rank(p).map(|r| (r, p))).collect();
    hits.sort_by(|a, b| (a.0, a.1.len(), a.1).cmp(&(b.0, b.1.len(), b.1)));
    hits.into_iter().map(|(_, p)| p).take(MAX).collect()
}

/// What the "@" popup lists: the bots (`bot_names`, already matched against the typed prefix `q` by the host's `bots::matching`, Moe
/// first) with `badge` as their description column, then the project's files (`filter`). No bot matches a file prefix, so then the list
/// is the files' alone, exactly as before bots existed (card #616).
pub fn items(bot_names: &[&str], files: &[String], q: &str, badge: &str) -> Vec<Cmd> {
    let mut out: Vec<Cmd> = bot_names.iter().map(|n| Cmd { name: (*n).to_string(), description: badge.to_string(), hint: String::new() }).collect();
    out.extend(filter(files, q).into_iter().map(|p| Cmd { name: p.clone(), ..Cmd::default() }));
    out
}

/// Where `text` calls one of `names`: which one, and "@Name" in it. One rule for who the Host asks and for what a client draws. The "@" is at the
/// start or after whitespace, the longest name wins ("Projeto A2" over "Projeto A"), and whitespace, punctuation or the end comes after it.
pub fn calls(text: &str, names: &[&str]) -> Vec<(usize, Range<usize>)> {
    let mut found: Vec<(usize, Range<usize>)> = Vec::new();
    for (at, _) in text.match_indices('@') {
        let inside = found.last().is_some_and(|(_, last)| at < last.end);
        if inside || text[..at].chars().next_back().is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let rest = &text[at + 1..];
        let called = |name: &str| {
            // As long as the name is, letter by letter: a lowercase letter may take other bytes than its capital.
            let mut left = rest.chars();
            let same = name.chars().all(|c| left.next().is_some_and(|l| l == c || l.to_lowercase().eq(c.to_lowercase())));
            let ends = left.clone().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
            (same && ends && !name.is_empty()).then(|| rest.len() - left.as_str().len())
        };
        let longest = names.iter().enumerate().filter_map(|(i, name)| Some((i, called(name.trim())?))).max_by_key(|(i, len)| (*len, std::cmp::Reverse(*i)));
        if let Some((i, len)) = longest {
            found.push((i, at..at + 1 + len));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_called_after_an_at_sign_and_the_longest_one_wins() {
        let names = ["Projeto A", "Projeto A2", "Fujoshi", "Loja É"];
        let found = |text: &str| calls(text, &names).into_iter().map(|(i, at)| (names[i], text[at].to_string())).collect::<Vec<_>>();
        let two = found("@projeto a2, veja com o @Fujoshi.\n@Projeto A!");
        assert_eq!(two, [("Projeto A2", "@projeto a2".to_string()), ("Fujoshi", "@Fujoshi".into()), ("Projeto A", "@Projeto A".into())]);
        assert_eq!(found("ok @loja é"), [("Loja É", "@loja é".to_string())]);
        for none in ["eu@Fujoshi", "@Fujoshi2", "@Projeto", "@", "@Projeto A-b", "@@Fujoshi"] {
            assert!(found(none).is_empty(), "{none}");
        }
        assert!(calls("@", &[""]).is_empty());
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn directories_are_derived_from_file_paths() {
        assert_eq!(with_dirs(s(&["a/b/c.rs", "a/d.rs", "e.rs"])), s(&["a/", "a/b/", "a/b/c.rs", "a/d.rs", "e.rs"]));
    }

    #[test]
    fn ranks_name_prefix_then_contains_then_fuzzy_shorter_first() {
        let p = s(&["src/main.rs", "main.rs", "docs/domain/x.md", "src/m/a/i/n.rs", "src/"]);
        let got: Vec<&str> = filter(&p, "main").into_iter().map(String::as_str).collect();
        assert_eq!(got, ["main.rs", "src/main.rs", "docs/domain/x.md", "src/m/a/i/n.rs"]);
        let got: Vec<&str> = filter(&p, "dom").into_iter().map(String::as_str).collect();
        assert_eq!(got, ["docs/domain/x.md"]);
    }

    #[test]
    fn the_popup_lists_bots_first_then_files() {
        let files = s(&["src/main.rs", "foo.rs", "Fixme.md"]);
        let got = items(&["Fujoshi"], &files, "f", "bot");
        assert_eq!((got[0].name.as_str(), got[0].description.as_str()), ("Fujoshi", "bot"));
        assert!(got[1..].iter().all(|c| c.description.is_empty()) && got.len() > 1);
    }

    #[test]
    fn the_file_results_do_not_change_when_no_bot_matches() {
        let files = s(&["src/main.rs", "src/lib.rs", "docs/a.md", "main.rs"]);
        for q in ["src/ma", "main", "zzz", "docs/"] {
            let with: Vec<String> = items(&[], &files, q, "bot").into_iter().map(|c| c.name).collect();
            let only: Vec<String> = filter(&files, q).into_iter().cloned().collect();
            assert_eq!(with, only, "q = {q:?}");
        }
    }

    #[test]
    fn empty_query_lists_shortest_first_and_caps() {
        let p: Vec<String> = (0..100).map(|i| format!("f{i}")).collect();
        let got = filter(&p, "");
        assert_eq!(got.len(), MAX);
        assert_eq!(got[0], "f0");
    }

    #[test]
    fn folder_name_counts_without_its_slash() {
        let p = s(&["src/", "a/src.txt"]);
        let got: Vec<&str> = filter(&p, "src").into_iter().map(String::as_str).collect();
        assert_eq!(got, ["src/", "a/src.txt"]);
    }
}
