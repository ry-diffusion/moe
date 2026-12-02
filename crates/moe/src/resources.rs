//! What Moe and its agents cost the machine (the Task Manager pane): a process table is
//! split into owners (Moe itself, each session's holder tree, each terminal tab, `FigCraft`) by
//! pure functions, so the grouping is tested without a window; sampling uses `sysinfo`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Over this many bytes of RAM a row is highlighted at once.
pub const HOT_MEM: u64 = 1 << 30;
/// Over this much CPU for `SUSTAIN` samples in a row (2 s apart) a row is highlighted.
pub const HOT_CPU: f32 = 80.;
pub const SUSTAIN: u32 = 3;

/// One row of the process table.
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    /// Percent of one core, like `top` (can exceed 100).
    pub cpu: f32,
    /// Resident bytes (shared pages are counted per process, so sums run high).
    pub mem: u64,
    pub name: String,
    /// The full command line (for the Task Manager's tooltip); empty when the OS hides it.
    pub cmd: String,
    /// The session key when this is `moe hold --key K ...`.
    pub holder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Moe,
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

/// Who to look for besides the holders (found by their command line).
#[derive(Clone, Debug, Default)]
pub struct Targets {
    pub me: u32,
    pub terms: Vec<(Owner, u32)>,
    pub figcraft: Vec<u32>,
}

/// `K` of an argv shaped like `moe hold --key K --cwd ...`.
pub fn holder_key(cmd: &[String]) -> Option<&str> {
    let at = cmd.iter().position(|a| a == "hold")?;
    let rest = &cmd[at + 1..];
    let key = rest.iter().position(|a| a == "--key")?;
    rest.get(key + 1).map(String::as_str)
}

/// The owners' entries. Each root claims its whole subtree (a process belongs to the first
/// owner reaching it: sessions, terminals, `FigCraft`); Moe gets what is left under its own pid.
pub fn build(table: &[Proc], t: &Targets) -> Vec<Entry> {
    let by_pid: HashMap<u32, &Proc> = table.iter().map(|p| (p.pid, p)).collect();
    let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in table {
        if p.ppid != p.pid {
            kids.entry(p.ppid).or_default().push(p.pid);
        }
    }
    for v in kids.values_mut() {
        v.sort_unstable();
    }
    let mut claimed: HashSet<u32> = HashSet::new();
    let mut out = vec![];
    let mut roots: Vec<(Owner, u32)> = table.iter().filter_map(|p| Some((Owner::Session(p.holder.clone()?), p.pid))).collect();
    roots.extend(t.terms.iter().cloned());
    roots.extend(t.figcraft.iter().map(|p| (Owner::Figcraft, *p)));
    roots.push((Owner::Moe, t.me));
    for (owner, root) in roots {
        if !by_pid.contains_key(&root) || claimed.contains(&root) {
            continue;
        }
        let mut procs = vec![];
        let mut stack = vec![(0usize, root)];
        while let Some((depth, pid)) = stack.pop() {
            if !claimed.insert(pid) {
                continue;
            }
            procs.push((depth, (*by_pid[&pid]).clone()));
            // Reversed so the lowest pid pops first.
            stack.extend(kids.get(&pid).into_iter().flatten().rev().map(|k| (depth + 1, *k)));
        }
        let (cpu, mem) = procs.iter().fold((0., 0), |(c, m), (_, p)| (c + p.cpu, m + p.mem));
        // A FigCraft with several apps is one owner: fold the later roots into the first.
        match out.iter_mut().find(|e: &&mut Entry| e.owner == owner) {
            Some(e) => {
                e.cpu += cpu;
                e.mem += mem;
                e.procs.extend(procs);
            }
            None => out.push(Entry { owner, cpu, mem, procs }),
        }
    }
    out
}

/// `(pid, name)` of the process at `i` and everything below it in `e.procs`, parents first.
pub fn subtree(e: &Entry, i: usize) -> Vec<(u32, String)> {
    let Some((depth, _)) = e.procs.get(i) else { return vec![] };
    let below = e.procs[i + 1..].iter().take_while(|(d, _)| d > depth);
    e.procs[i..=i].iter().chain(below).map(|(_, p)| (p.pid, p.name.clone())).collect()
}

pub fn totals(entries: &[Entry]) -> (f32, u64) {
    entries.iter().fold((0., 0), |(c, m), e| (c + e.cpu, m + e.mem))
}

/// Counts consecutive samples over `HOT_CPU` per owner; owners that vanished or cooled drop out.
pub fn bump_streaks(streaks: &mut HashMap<Owner, u32>, entries: &[Entry]) {
    let prev = std::mem::take(streaks);
    for e in entries.iter().filter(|e| e.cpu >= HOT_CPU) {
        streaks.insert(e.owner.clone(), prev.get(&e.owner).copied().unwrap_or(0) + 1);
    }
}

pub fn is_hot(mem: u64, streak: u32) -> bool {
    mem >= HOT_MEM || streak >= SUSTAIN
}

/// One sample of the process table, grouped. `sys` keeps the previous sample: CPU % is the
/// change since then, so the first sample after a pause reads low.
pub fn sample(sys: &mut System, t: &Targets) -> Vec<Entry> {
    let kind = ProcessRefreshKind::new().with_cpu().with_memory().with_cmd(UpdateKind::OnlyIfNotSet);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, kind);
    let table: Vec<Proc> = sys
        .processes()
        .values()
        .map(|p| {
            let cmd: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect();
            Proc {
                pid: p.pid().as_u32(),
                ppid: p.parent().map_or(0, sysinfo::Pid::as_u32),
                cpu: p.cpu_usage(),
                mem: p.memory(),
                name: p.name().to_string_lossy().into_owned(),
                cmd: cmd.join(" "),
                holder: holder_key(&cmd).map(str::to_string),
            }
        })
        .collect();
    build(&table, t)
}

/// Kills the given processes, children first, skipping any whose pid now belongs to something
/// else (same name required). Returns how many were signalled.
pub fn kill_all(sys: &mut System, procs: &[(u32, String)]) -> usize {
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let mut n = 0;
    for (pid, name) in procs.iter().rev() {
        match sys.process(sysinfo::Pid::from_u32(*pid)) {
            Some(p) if p.name().to_string_lossy() == name.as_str() => {
                n += usize::from(p.kill());
            }
            _ => tracing::warn!(pid, name, "process gone or reused before kill"),
        }
    }
    n
}

/// Apparent size of everything under `dir` (symlinks counted, not followed). APFS clones share
/// blocks, so this overstates what the disk really holds.
pub fn dir_size(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

pub fn fmt_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024. && i < U.len() - 1 {
        v /= 1024.;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, cpu: f32, mem: u64, name: &str) -> Proc {
        Proc { pid, ppid, cpu, mem, name: name.into(), cmd: String::new(), holder: None }
    }
    fn hold(pid: u32, ppid: u32, key: &str) -> Proc {
        Proc { holder: Some(key.into()), ..p(pid, ppid, 1., 10, "moe") }
    }
    fn of(es: &[Entry], o: &Owner) -> (f32, u64, Vec<u32>) {
        let e = es.iter().find(|e| &e.owner == o).unwrap();
        (e.cpu, e.mem, e.procs.iter().map(|(_, p)| p.pid).collect())
    }

    #[test]
    fn holder_key_reads_the_session_key() {
        let a = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(holder_key(&a("/x/Moe hold --key abc --cwd /w -- /x/Moe acp claude")), Some("abc"));
        assert_eq!(holder_key(&a("/x/Moe acp claude")), None);
        assert_eq!(holder_key(&a("Moe hold --key")), None);
    }

    #[test]
    fn each_owner_gets_its_own_subtree_and_moe_the_rest() {
        let table = [
            p(1, 0, 0., 0, "launchd"),
            p(10, 1, 5., 100, "Moe"),
            p(11, 10, 1., 5, "git"),         // Moe's own child
            hold(20, 10, "k1"),              // holder started by Moe
            p(21, 20, 50., 1000, "claude"),
            p(22, 21, 30., 200, "cargo"),
            p(23, 21, 1., 50, "node"),
            hold(30, 1, "k2"),               // holder of a session Moe lost track of
            p(40, 10, 2., 20, "zsh"),        // a terminal tab
            p(41, 40, 90., 300, "cargo"),
            p(50, 1, 3., 400, "figcraft"),
        ];
        let t = Targets { me: 10, terms: vec![(Owner::Term(7, 1), 40)], figcraft: vec![50] };
        let es = build(&table, &t);
        assert_eq!(of(&es, &Owner::Session("k1".into())), (82., 1260, vec![20, 21, 22, 23]));
        assert_eq!(of(&es, &Owner::Session("k2".into())).2, [30]);
        assert_eq!(of(&es, &Owner::Term(7, 1)), (92., 320, vec![40, 41]));
        assert_eq!(of(&es, &Owner::Figcraft).2, [50]);
        assert_eq!(of(&es, &Owner::Moe), (6., 105, vec![10, 11]));
        // Nothing counted twice, launchd (not under any root) not at all.
        assert_eq!(es.iter().map(|e| e.procs.len()).sum::<usize>(), 11 - 1);
        let (cpu, mem) = totals(&es);
        assert_eq!((cpu, mem), (5. + 1. + 1. + 50. + 30. + 1. + 1. + 2. + 90. + 3., 100 + 5 + 10 + 1000 + 200 + 50 + 10 + 20 + 300 + 400));
    }

    #[test]
    fn depths_follow_the_tree_and_cycles_do_not_loop() {
        let table = [hold(2, 1, "k"), p(3, 2, 0., 0, "a"), p(4, 3, 0., 0, "b"), p(5, 2, 0., 0, "c"), p(1, 3, 0., 0, "loop")];
        let es = build(&table, &Targets { me: 99, ..Targets::default() });
        let e = &es[0];
        assert_eq!(e.procs.iter().map(|(d, p)| (*d, p.pid)).collect::<Vec<_>>(), [(0, 2), (1, 3), (2, 1), (2, 4), (1, 5)]);
    }

    #[test]
    fn subtree_is_the_row_and_what_is_below_it() {
        let table = [hold(2, 1, "k"), p(3, 2, 0., 0, "a"), p(4, 3, 0., 0, "b"), p(5, 2, 0., 0, "c")];
        let es = build(&table, &Targets { me: 99, ..Targets::default() });
        let pids = |i| subtree(&es[0], i).iter().map(|(p, _)| *p).collect::<Vec<_>>();
        assert_eq!((pids(1), pids(2), pids(3), pids(0), pids(9)), (vec![3, 4], vec![4], vec![5], vec![2, 3, 4, 5], vec![]));
    }

    #[test]
    fn sampling_the_real_table_finds_this_process() {
        let mut sys = System::new();
        let es = sample(&mut sys, &Targets { me: std::process::id(), ..Targets::default() });
        // Under a session holder (as in a worker) it belongs to that session, otherwise to Moe.
        let me = std::process::id();
        assert!(es.iter().any(|e| e.mem > 0 && e.procs.iter().any(|(_, p)| p.pid == me)));
    }

    #[test]
    fn a_missing_root_is_skipped() {
        assert!(build(&[p(1, 0, 0., 0, "x")], &Targets { me: 5, terms: vec![(Owner::Term(1, 1), 6)], figcraft: vec![7] }).is_empty());
    }

    #[test]
    fn cpu_must_stay_hot_to_highlight_but_ram_is_immediate() {
        let e = |cpu| Entry { owner: Owner::Moe, cpu, mem: 0, procs: vec![] };
        let mut s = HashMap::new();
        for _ in 0..SUSTAIN {
            assert!(!is_hot(0, s.get(&Owner::Moe).copied().unwrap_or(0)));
            bump_streaks(&mut s, &[e(95.)]);
        }
        assert!(is_hot(0, s[&Owner::Moe]));
        bump_streaks(&mut s, &[e(10.)]);
        assert!(s.is_empty());
        assert!(is_hot(HOT_MEM, 0) && !is_hot(HOT_MEM - 1, 0));
    }

    #[test]
    fn dir_size_sums_files_and_formats() {
        let d = std::env::temp_dir().join(format!("moe-res-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("x"), [0u8; 100]).unwrap();
        std::fs::write(d.join("a/b/y"), [0u8; 50]).unwrap();
        assert_eq!(dir_size(&d), 150);
        assert_eq!(dir_size(&d.join("missing")), 0);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!((fmt_bytes(512).as_str(), fmt_bytes(1536).as_str(), fmt_bytes(3 << 30).as_str()), ("512 B", "1.5 KB", "3.0 GB"));
    }
}
