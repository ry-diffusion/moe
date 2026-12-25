//! The plain data of the Task Manager (card #703): who owns which processes and what they cost, and the rules that say a row is hot. No
//! sampling here (that is `moe_host::resources`, over `sysinfo`), so the pane in `moe-ui` reads it on wasm32 too.

use std::collections::HashMap;

/// Over this many bytes of RAM a row is highlighted at once.
pub const HOT_MEM: u64 = 1 << 30;
/// Over this much CPU for `SUSTAIN` samples in a row (2 s apart) a row is highlighted.
pub const HOT_CPU: f32 = 80.;
pub const SUSTAIN: u32 = 3;

/// Whose build a folder of compiled files is (card #1095).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildKind {
    /// The project checkout's `target/`.
    Project,
    /// The integrate gate's private target.
    Integrate,
    /// A worker worktree's `target/`, by card.
    Worktree(i64),
    /// The configured cargo `build-dir`, which several projects may use.
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildFolder {
    pub dir: std::path::PathBuf,
    pub project: std::path::PathBuf,
    pub kind: BuildKind,
}

/// What a folder really holds on disk, by physical blocks (card #1095): `occupied` counts every block it points at once,
/// `freed` only those no other measured folder points at, which is what deleting it gives back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskUse {
    pub occupied: u64,
    pub freed: u64,
}

/// One row of the process table.
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    /// Percent of one core, like `top` (can exceed 100).
    pub cpu: f32,
    /// Bytes: the resident size from sysinfo, replaced by the macOS physical footprint (what
    /// Activity Monitor shows) for the processes the Task Manager lists, see `refine_mem`.
    pub mem: u64,
    pub name: String,
    /// The command line split into arguments; empty when the OS hides it.
    pub argv: Vec<String>,
    /// What the row says (`label_of`); filled in by `build` for the processes it lists.
    pub label: String,
    /// The session key when this is `moe hold --key K ...`.
    pub holder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Moe,
    /// Short-lived children of Moe (builds, gates, plugin programs), apart from the app itself.
    Jobs,
    /// A session's holder tree, by session key.
    Session(String),
    /// A terminal tab: (session id, tab id).
    Term(u64, u32),
    Figcraft,
}

/// An owner's processes, parent before children, with their depth under the owner's root.
#[derive(Clone, Debug)]
pub struct Entry {
    pub owner: Owner,
    pub cpu: f32,
    pub mem: u64,
    pub procs: Vec<(usize, Proc)>,
}

/// `(pid, name)` of the process at `i` and everything below it in `e.procs`, parents first.
pub fn subtree(e: &Entry, i: usize) -> Vec<(u32, String)> {
    let Some((depth, _)) = e.procs.get(i) else { return vec![] };
    let below = e.procs[i + 1..].iter().take_while(|(d, _)| d > depth);
    e.procs[i..=i].iter().chain(below).map(|(_, p)| (p.pid, p.name.clone())).collect()
}

/// Whether the process at `i` may be ended by hand: never an owner's own root (Moe, a session's agent, a tab's shell end their own way),
/// unless it is a `stray`, an agent no session claims any more.
pub fn may_end(e: &Entry, i: usize, stray: bool) -> bool {
    e.procs.get(i).is_some_and(|(depth, _)| *depth > 0 || (stray && i == 0))
}

pub fn totals(entries: &[Entry]) -> (f32, u64) {
    entries.iter().fold((0., 0), |(c, m), e| (c + e.cpu, m + e.mem))
}

/// Counts consecutive samples over `HOT_CPU` per owner; owners that vanished or cooled drop out.
#[allow(clippy::implicit_hasher)] // the pane keeps a plain HashMap
pub fn bump_streaks(streaks: &mut HashMap<Owner, u32>, entries: &[Entry]) {
    let prev = std::mem::take(streaks);
    for e in entries.iter().filter(|e| e.cpu >= HOT_CPU) {
        streaks.insert(e.owner.clone(), prev.get(&e.owner).copied().unwrap_or(0) + 1);
    }
}

pub fn is_hot(mem: u64, streak: u32) -> bool {
    mem >= HOT_MEM || streak >= SUSTAIN
}

