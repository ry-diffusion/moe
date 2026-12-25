//! The "@" popup of the composer: the cache of a folder's files (what is listed and in which order is `moe_core::mention`). Reuses slash.rs's popup
//! (trigger, completion, keys). Listing the files (git, a walk) is I/O and stays on the host side of the shell.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use crate::time::Instant;
use std::time::Duration;

pub use moe_core::mention::{MAX, filter, items, with_dirs};

use crate::ui::Ui;

/// How long a folder's listing is reused before "@" lists it again.
pub const STALE: Duration = Duration::from_secs(5);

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
