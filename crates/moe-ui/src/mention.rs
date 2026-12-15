//! The "@" popup of the composer: ranking of the project's files and folders and the bots listed before them. Reuses slash.rs's popup
//! (trigger, completion, keys). Listing the files (git, a walk) is I/O and stays on the host side of the shell.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use crate::time::Instant;
use std::time::Duration;

use moe_core::Cmd;

use crate::ui::Ui;

pub const MAX: usize = 50;
/// How long a folder's listing is reused before "@" lists it again.
pub const STALE: Duration = Duration::from_secs(5);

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

impl Ui {
    /// True when "@" has nothing to do for `dir`: a listing runs, or the cached one is under [`STALE`] old.
    pub fn mention_fresh(&self, dir: &Path) -> bool {
        self.mention_loading.contains(dir) || self.mention_cache.get(dir).is_some_and(|(t, _)| t.elapsed() < STALE)
    }

    /// A listing of `dir` starts.
    pub fn mention_begin(&mut self, dir: PathBuf) {
        self.mention_loading.insert(dir);
    }

    /// The listing of `dir` finished.
    pub fn mention_done(&mut self, dir: PathBuf, files: Vec<String>) {
        self.mention_loading.remove(&dir);
        self.mention_cache.insert(dir, (Instant::now(), Arc::new(files)));
    }

    /// The cached files of `dir` (empty until the first listing ends).
    pub fn mention_files(&self, dir: &Path) -> &[String] {
        self.mention_cache.get(dir).map_or(&[][..], |(_, f)| f.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn the_cache_is_fresh_while_listing_or_young() {
        let mut ui = Ui::default();
        let d = PathBuf::from("/p");
        assert!(!ui.mention_fresh(&d));
        ui.mention_begin(d.clone());
        assert!(ui.mention_fresh(&d), "a listing is running");
        ui.mention_done(d.clone(), s(&["a"]));
        assert!(ui.mention_fresh(&d), "just listed");
        assert_eq!(ui.mention_files(&d), ["a"]);
        assert_eq!(ui.mention_files(Path::new("/other")), [] as [String; 0]);
    }
}
