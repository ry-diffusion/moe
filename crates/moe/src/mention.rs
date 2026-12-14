//! The "@" popup of the composer: the project's files and folders, listed in the background and cached per folder.
//! Reuses slash.rs's popup (trigger, completion, keys); the pure parts (list, directories, ranking) are tested below.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::Context;

use crate::app::Moe;

pub const MAX: usize = 50;
const WALK_CAP: usize = 20_000;
const STALE: Duration = Duration::from_secs(5);

/// Every file of `dir` plus the directories above them (those end in "/"), relative paths.
/// Git repos: tracked + untracked-not-ignored; anything else: a capped walk.
pub fn list(dir: &Path) -> Vec<String> {
    let files = git_files(dir).unwrap_or_else(|| walk(dir));
    with_dirs(files)
}

fn git_files(dir: &Path) -> Option<Vec<String>> {
    let out = Command::new("git").arg("-C").arg(dir).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect())
}

/// shortcut: stops at `WALK_CAP` entries (breadth is by directory order), upgrade when a big non-git folder matters.
fn walk(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if out.len() >= WALK_CAP {
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ty) = e.file_type() else { continue };
            if ty.is_dir() {
                if !matches!(name.as_str(), ".git" | "node_modules" | "target") {
                    stack.push(e.path());
                }
            } else if let Ok(rel) = e.path().strip_prefix(dir) {
                let s = rel.to_string_lossy();
                #[cfg(windows)]
                let s = s.replace('\\', "/");
                #[cfg(not(windows))]
                let s = s.into_owned();
                out.push(s);
            }
        }
    }
    out
}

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

/// What the "@" popup lists for the typed prefix `q`: the bots whose name starts with it first (Moe, the default, leads), then the
/// project's files (`filter`). `badge` is the bots' description column. No bot matches a file prefix, so then the list is the files' alone,
/// exactly as before bots existed (card #616).
pub fn items(bots: &[moe_host::bots::Bot], files: &[String], q: &str, badge: &str) -> Vec<moe_core::Cmd> {
    let mut out: Vec<moe_core::Cmd> = moe_host::bots::matching(bots, q).into_iter().map(|b| moe_core::Cmd { name: b.name.clone(), description: badge.to_string(), hint: String::new() }).collect();
    out.extend(filter(files, q).into_iter().map(|p| moe_core::Cmd { name: p.clone(), ..moe_core::Cmd::default() }));
    out
}

impl Moe {
    /// The folder "@" lists: the current session's, else the app's.
    pub fn mention_dir(&self) -> std::path::PathBuf {
        self.cur().map_or_else(|| self.cwd.clone(), |s| s.cwd.clone())
    }

    /// Lists the folder in the background unless the cache is under 5 s old or a listing is running.
    pub fn mention_refresh(&mut self, cx: &mut Context<Self>) {
        let dir = self.mention_dir();
        if self.mention_loading.contains(&dir) || self.mention_cache.get(&dir).is_some_and(|(t, _)| t.elapsed() < STALE) {
            return;
        }
        self.mention_loading.insert(dir.clone());
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let files = cx.background_executor().spawn(async move { list(&d) }).await;
            this.update(cx, |t, cx| {
                tracing::debug!(dir = %dir.display(), n = files.len(), "listed files for @");
                t.mention_loading.remove(&dir);
                t.mention_cache.insert(dir, (Instant::now(), Arc::new(files)));
                cx.notify();
            })
            .ok();
        })
        .detach();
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

    fn bots() -> Vec<moe_host::bots::Bot> {
        moe_host::bots::all(&[])
    }

    #[test]
    fn the_popup_lists_bots_first_then_files() {
        let files = s(&["src/main.rs", "foo.rs", "Fixme.md"]);
        let names = |q: &str| items(&bots(), &files, q, "bot").into_iter().map(|c| (c.name, c.description)).collect::<Vec<_>>();
        assert_eq!(names("")[..2], [("Moe".to_string(), "bot".to_string()), ("Fujoshi".to_string(), "bot".to_string())], "Moe is the default, first");
        let f = names("f");
        assert_eq!(f[0], ("Fujoshi".to_string(), "bot".to_string()), "the bot whose name starts with f leads the files");
        assert!(f[1..].iter().all(|(_, d)| d.is_empty()) && f.len() > 1);
    }

    #[test]
    fn a_bot_made_in_settings_shows_in_the_popup_after_the_built_in_ones() {
        let mut mine = moe_host::bots::Bot { id: "zeca".into(), name: "Zeca".into(), avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: moe_host::bots::BotTools::None, builtin: false };
        mine.id = moe_host::bots::slug(&mine.name);
        let all = moe_host::bots::all(&[mine]);
        let got: Vec<String> = items(&all, &s(&["zz.rs"]), "", "bot").into_iter().map(|c| c.name).collect();
        assert_eq!(got, ["Moe", "Fujoshi", "Zeca", "zz.rs"]);
        let got: Vec<String> = items(&all, &[], "ze", "bot").into_iter().map(|c| c.name).collect();
        assert_eq!(got, ["Zeca"]);
    }

    #[test]
    fn the_file_results_do_not_change_when_no_bot_matches() {
        let files = s(&["src/main.rs", "src/lib.rs", "docs/a.md", "main.rs"]);
        for q in ["src/ma", "main", "zzz", "docs/"] {
            let with: Vec<String> = items(&bots(), &files, q, "bot").into_iter().map(|c| c.name).collect();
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
