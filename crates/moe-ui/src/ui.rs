//! The screen state (`Ui`) the views read and write, split from the shell's `Moe` (the host handle, plugins, window), card #613 (cut C of
//! #355). Fields move here group by group; the shell holds one `Ui` and the screens become `impl Ui`, which reach the shell only through
//! the inputs they are given (and, later, a trait of actions). No `gpui` entity in here: it stays plain data a test builds with `default()`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default)]
pub struct Ui {
    /// The "/" or "@" popup of the composer is showing.
    pub slash_open: bool,
    /// The highlighted row of that popup.
    pub slash_sel: usize,
    /// The "@" popup's file listings, per folder, with when each was taken.
    pub mention_cache: HashMap<PathBuf, (Instant, Arc<Vec<String>>)>,
    /// Folders whose listing runs now.
    pub mention_loading: HashSet<PathBuf>,
}
