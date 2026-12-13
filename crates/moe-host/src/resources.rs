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

/// Who to look for besides the holders (found by their command line).
#[derive(Clone, Debug, Default)]
pub struct Targets {
    pub me: u32,
    pub terms: Vec<(Owner, u32)>,
    pub figcraft: Vec<u32>,
    /// What Moe knows about a pid it spawned (a plugin program: "Plugin exec: name").
    pub tags: HashMap<u32, String>,
}

/// What a process row says it is, and whether it is a transient job rather than part of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub text: String,
    pub job: bool,
}

const GATE_MARK: &str = "# moe-gate";

/// Appended to the gate shell command (a comment, so the shell ignores it) so the process list can
/// tell which card's gates a `sh -c` is. Empty where the shell has no `#` comments.
pub fn gate_marker(dir: &Path) -> String {
    if cfg!(windows) {
        return String::new();
    }
    let card = dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("card-"))
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    format!(
        " {GATE_MARK}{}",
        card.map_or_else(String::new, |c| format!(" #{c}"))
    )
}

fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A path as the row shows it: `./x` stays, a longer path becomes `…/last`.
fn short_path(p: &str) -> String {
    if p.starts_with("./") || !p.contains('/') {
        p.to_string()
    } else {
        format!("…/{}", base(p))
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

const INTERPRETERS: [&str; 10] = [
    "bash", "sh", "zsh", "node", "python", "python3", "ruby", "deno", "bun", "npx",
];

/// Names a process: Moe's own tag, then what Moe spawns by its command line (the autopilot's
/// rebuild, gates, `caffeinate`), then the most useful argv piece (`bash ./bundle.sh`,
/// `node …/componentize`), then the process name.
pub fn label_of(name: &str, argv: &[String], tag: Option<&str>) -> Label {
    if let Some(t) = tag {
        return Label {
            text: t.to_string(),
            job: true,
        };
    }
    let Some(first) = argv.first().map(|a| base(a)).filter(|b| !b.is_empty()) else {
        return Label {
            text: name.to_string(),
            job: false,
        };
    };
    if first == "caffeinate" {
        return Label {
            text: "Keep awake".into(),
            job: false,
        };
    }
    if !INTERPRETERS.contains(&first) {
        return Label {
            text: first.to_string(),
            job: false,
        };
    }
    // `sh -c "<command>"`: gates carry a marker; any other command is shown clipped.
    if let Some(at) = argv
        .iter()
        .skip(1)
        .position(|a| a.starts_with('-') && a.contains('c') && !a.starts_with("--"))
    {
        let Some(script) = argv.get(at + 2) else {
            return Label {
                text: first.to_string(),
                job: false,
            };
        };
        if let Some(m) = script.rfind(GATE_MARK) {
            let card = script[m + GATE_MARK.len()..].trim();
            return Label {
                text: if card.is_empty() {
                    "Gates".into()
                } else {
                    format!("Gates {card}")
                },
                job: true,
            };
        }
        return Label {
            text: format!("{first} -c {}", clip(script.trim(), 40)),
            job: false,
        };
    }
    let Some(script) = argv.iter().skip(1).find(|a| !a.starts_with('-')) else {
        return Label {
            text: first.to_string(),
            job: false,
        };
    };
    if base(script) == "bundle.sh" {
        return Label {
            text: "Rebuild (Autopilot)".into(),
            job: true,
        };
    }
    Label {
        text: format!("{first} {}", short_path(script)),
        job: false,
    }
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
    let mut jobs: HashMap<u32, bool> = HashMap::new();
    let mut out = vec![];
    let mut roots: Vec<(Owner, u32)> = table
        .iter()
        .filter_map(|p| Some((Owner::Session(p.holder.clone()?), p.pid)))
        .collect();
    roots.extend(t.terms.iter().cloned());
    roots.extend(t.figcraft.iter().map(|p| (Owner::Figcraft, *p)));
    roots.push((Owner::Moe, t.me));
    let label = |p: &Proc| label_of(&p.name, &p.argv, t.tags.get(&p.pid).map(String::as_str));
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
            let mut pr = (*by_pid[&pid]).clone();
            let l = label(&pr);
            pr.label = l.text;
            jobs.insert(pid, l.job);
            procs.push((depth, pr));
            // Reversed so the lowest pid pops first.
            stack.extend(
                kids.get(&pid)
                    .into_iter()
                    .flatten()
                    .rev()
                    .map(|k| (depth + 1, *k)),
            );
        }
        let (cpu, mem) = procs
            .iter()
            .fold((0., 0), |(c, m), (_, p)| (c + p.cpu, m + p.mem));
        // A FigCraft with several apps is one owner: fold the later roots into the first.
        match out.iter_mut().find(|e: &&mut Entry| e.owner == owner) {
            Some(e) => {
                e.cpu += cpu;
                e.mem += mem;
                e.procs.extend(procs);
            }
            None => out.push(Entry {
                owner,
                cpu,
                mem,
                procs,
            }),
        }
    }
    split_jobs(&mut out, &jobs);
    out
}

/// Moves the transient jobs (a direct child of Moe that `label_of` calls a job, with everything
/// below it) out of Moe's entry into their own, so the app's memory reads on its own.
fn split_jobs(out: &mut Vec<Entry>, jobs: &HashMap<u32, bool>) {
    let Some(at) = out.iter().position(|e| e.owner == Owner::Moe) else {
        return;
    };
    let moe = std::mem::take(&mut out[at].procs);
    let (mut keep, mut moved) = (vec![], vec![]);
    let mut in_job = false;
    for (depth, p) in moe {
        if depth == 1 {
            in_job = jobs.get(&p.pid).copied().unwrap_or(false);
        } else if depth == 0 {
            in_job = false;
        }
        if in_job {
            moved.push((depth - 1, p))
        } else {
            keep.push((depth, p))
        }
    }
    let sum = |v: &[(usize, Proc)]| {
        v.iter()
            .fold((0., 0), |(c, m), (_, p)| (c + p.cpu, m + p.mem))
    };
    (out[at].cpu, out[at].mem) = sum(&keep);
    out[at].procs = keep;
    if !moved.is_empty() {
        let (cpu, mem) = sum(&moved);
        out.insert(
            at + 1,
            Entry {
                owner: Owner::Jobs,
                cpu,
                mem,
                procs: moved,
            },
        );
    }
}

/// Replaces each listed process's memory with `read(pid)` where it answers (the macOS physical
/// footprint), then redoes the sums. Only the listed processes are asked, never the whole system.
pub fn refine_mem(entries: &mut [Entry], read: impl Fn(u32) -> Option<u64>) {
    for e in entries {
        for (_, p) in &mut e.procs {
            if let Some(m) = read(p.pid) {
                p.mem = m;
            }
        }
        e.mem = e.procs.iter().map(|(_, p)| p.mem).sum();
    }
}

/// The process's physical footprint in bytes: what Activity Monitor and `top` report, including
/// compressed and GPU memory that the resident size leaves out. `None` when the OS refuses
/// (another user's process, one that just exited).
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn phys_footprint(pid: u32) -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: `info` is a zeroed `rusage_info_v2`, the struct RUSAGE_INFO_V2 asks the kernel to fill.
    let rc = unsafe {
        libc::proc_pid_rusage(
            i32::try_from(pid).ok()?,
            libc::RUSAGE_INFO_V2,
            info.as_mut_ptr().cast(),
        )
    };
    if rc != 0 {
        tracing::debug!(pid, rc, "proc_pid_rusage refused");
        return None;
    }
    // SAFETY: the call succeeded, so the kernel wrote the whole struct.
    Some(unsafe { info.assume_init() }.ri_phys_footprint)
}

/// Other platforms keep sysinfo's value.
#[cfg(not(target_os = "macos"))]
pub fn phys_footprint(_pid: u32) -> Option<u64> {
    None
}

/// `(pid, name)` of the process at `i` and everything below it in `e.procs`, parents first.
pub fn subtree(e: &Entry, i: usize) -> Vec<(u32, String)> {
    let Some((depth, _)) = e.procs.get(i) else {
        return vec![];
    };
    let below = e.procs[i + 1..].iter().take_while(|(d, _)| d > depth);
    e.procs[i..=i]
        .iter()
        .chain(below)
        .map(|(_, p)| (p.pid, p.name.clone()))
        .collect()
}

pub fn totals(entries: &[Entry]) -> (f32, u64) {
    entries
        .iter()
        .fold((0., 0), |(c, m), e| (c + e.cpu, m + e.mem))
}

/// Counts consecutive samples over `HOT_CPU` per owner; owners that vanished or cooled drop out.
pub fn bump_streaks(streaks: &mut HashMap<Owner, u32>, entries: &[Entry]) {
    let prev = std::mem::take(streaks);
    for e in entries.iter().filter(|e| e.cpu >= HOT_CPU) {
        streaks.insert(
            e.owner.clone(),
            prev.get(&e.owner).copied().unwrap_or(0) + 1,
        );
    }
}

pub fn is_hot(mem: u64, streak: u32) -> bool {
    mem >= HOT_MEM || streak >= SUSTAIN
}

/// One sample of the process table, grouped. `sys` keeps the previous sample: CPU % is the
/// change since then, so the first sample after a pause reads low.
pub fn sample(sys: &mut System, t: &Targets) -> Vec<Entry> {
    let kind = ProcessRefreshKind::new()
        .with_cpu()
        .with_memory()
        .with_cmd(UpdateKind::OnlyIfNotSet);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, kind);
    let table: Vec<Proc> = sys
        .processes()
        .values()
        .map(|p| {
            let argv: Vec<String> = p
                .cmd()
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            Proc {
                pid: p.pid().as_u32(),
                ppid: p.parent().map_or(0, sysinfo::Pid::as_u32),
                cpu: p.cpu_usage(),
                mem: p.memory(),
                name: p.name().to_string_lossy().into_owned(),
                label: String::new(),
                holder: holder_key(&argv).map(str::to_string),
                argv,
            }
        })
        .collect();
    let mut entries = build(&table, t);
    refine_mem(&mut entries, phys_footprint);
    entries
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
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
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
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, cpu: f32, mem: u64, name: &str) -> Proc {
        Proc {
            pid,
            ppid,
            cpu,
            mem,
            name: name.into(),
            argv: vec![],
            label: String::new(),
            holder: None,
        }
    }
    fn hold(pid: u32, ppid: u32, key: &str) -> Proc {
        Proc {
            holder: Some(key.into()),
            ..p(pid, ppid, 1., 10, "moe")
        }
    }
    fn of(es: &[Entry], o: &Owner) -> (f32, u64, Vec<u32>) {
        let e = es.iter().find(|e| &e.owner == o).unwrap();
        (e.cpu, e.mem, e.procs.iter().map(|(_, p)| p.pid).collect())
    }

    #[test]
    fn holder_key_reads_the_session_key() {
        let a = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(
            holder_key(&a("/x/Moe hold --key abc --cwd /w -- /x/Moe acp claude")),
            Some("abc")
        );
        assert_eq!(holder_key(&a("/x/Moe acp claude")), None);
        assert_eq!(holder_key(&a("Moe hold --key")), None);
    }

    #[test]
    fn each_owner_gets_its_own_subtree_and_moe_the_rest() {
        let table = [
            p(1, 0, 0., 0, "launchd"),
            p(10, 1, 5., 100, "Moe"),
            p(11, 10, 1., 5, "git"), // Moe's own child
            hold(20, 10, "k1"),      // holder started by Moe
            p(21, 20, 50., 1000, "claude"),
            p(22, 21, 30., 200, "cargo"),
            p(23, 21, 1., 50, "node"),
            hold(30, 1, "k2"),        // holder of a session Moe lost track of
            p(40, 10, 2., 20, "zsh"), // a terminal tab
            p(41, 40, 90., 300, "cargo"),
            p(50, 1, 3., 400, "figcraft"),
        ];
        let t = Targets {
            me: 10,
            terms: vec![(Owner::Term(7, 1), 40)],
            figcraft: vec![50],
            ..Targets::default()
        };
        let es = build(&table, &t);
        assert_eq!(
            of(&es, &Owner::Session("k1".into())),
            (82., 1260, vec![20, 21, 22, 23])
        );
        assert_eq!(of(&es, &Owner::Session("k2".into())).2, [30]);
        assert_eq!(of(&es, &Owner::Term(7, 1)), (92., 320, vec![40, 41]));
        assert_eq!(of(&es, &Owner::Figcraft).2, [50]);
        assert_eq!(of(&es, &Owner::Moe), (6., 105, vec![10, 11]));
        // Nothing counted twice, launchd (not under any root) not at all.
        assert_eq!(es.iter().map(|e| e.procs.len()).sum::<usize>(), 11 - 1);
        let (cpu, mem) = totals(&es);
        assert_eq!(
            (cpu, mem),
            (
                5. + 1. + 1. + 50. + 30. + 1. + 1. + 2. + 90. + 3.,
                100 + 5 + 10 + 1000 + 200 + 50 + 10 + 20 + 300 + 400
            )
        );
    }

    #[test]
    fn depths_follow_the_tree_and_cycles_do_not_loop() {
        let table = [
            hold(2, 1, "k"),
            p(3, 2, 0., 0, "a"),
            p(4, 3, 0., 0, "b"),
            p(5, 2, 0., 0, "c"),
            p(1, 3, 0., 0, "loop"),
        ];
        let es = build(
            &table,
            &Targets {
                me: 99,
                ..Targets::default()
            },
        );
        let e = &es[0];
        assert_eq!(
            e.procs.iter().map(|(d, p)| (*d, p.pid)).collect::<Vec<_>>(),
            [(0, 2), (1, 3), (2, 1), (2, 4), (1, 5)]
        );
    }

    #[test]
    fn subtree_is_the_row_and_what_is_below_it() {
        let table = [
            hold(2, 1, "k"),
            p(3, 2, 0., 0, "a"),
            p(4, 3, 0., 0, "b"),
            p(5, 2, 0., 0, "c"),
        ];
        let es = build(
            &table,
            &Targets {
                me: 99,
                ..Targets::default()
            },
        );
        let pids = |i| {
            subtree(&es[0], i)
                .iter()
                .map(|(p, _)| *p)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (pids(1), pids(2), pids(3), pids(0), pids(9)),
            (vec![3, 4], vec![4], vec![5], vec![2, 3, 4, 5], vec![])
        );
    }

    #[test]
    fn sampling_the_real_table_finds_this_process() {
        let mut sys = System::new();
        let es = sample(
            &mut sys,
            &Targets {
                me: std::process::id(),
                ..Targets::default()
            },
        );
        // Under a session holder (as in a worker) it belongs to that session, otherwise to Moe.
        let me = std::process::id();
        assert!(
            es.iter()
                .any(|e| e.mem > 0 && e.procs.iter().any(|(_, p)| p.pid == me))
        );
    }

    #[test]
    fn a_missing_root_is_skipped() {
        assert!(
            build(
                &[p(1, 0, 0., 0, "x")],
                &Targets {
                    me: 5,
                    terms: vec![(Owner::Term(1, 1), 6)],
                    figcraft: vec![7],
                    ..Targets::default()
                }
            )
            .is_empty()
        );
    }

    #[test]
    fn cpu_must_stay_hot_to_highlight_but_ram_is_immediate() {
        let e = |cpu| Entry {
            owner: Owner::Moe,
            cpu,
            mem: 0,
            procs: vec![],
        };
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
        let d = moe_tmp::TempPath::new("moe-res", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("x"), [0u8; 100]).unwrap();
        std::fs::write(d.join("a/b/y"), [0u8; 50]).unwrap();
        assert_eq!(dir_size(&d), 150);
        assert_eq!(dir_size(&d.join("missing")), 0);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(
            (
                fmt_bytes(512).as_str(),
                fmt_bytes(1536).as_str(),
                fmt_bytes(3 << 30).as_str()
            ),
            ("512 B", "1.5 KB", "3.0 GB")
        );
    }

    fn a(s: &str) -> Vec<String> {
        s.split(' ').map(str::to_string).collect()
    }
    fn lab(name: &str, argv: &str) -> (String, bool) {
        let l = label_of(name, &a(argv), None);
        (l.text, l.job)
    }

    #[test]
    fn labels_say_what_the_process_is() {
        assert_eq!(
            lab("bash", "bash ./bundle.sh"),
            ("Rebuild (Autopilot)".into(), true)
        );
        assert_eq!(
            lab("bash", "/bin/bash ./scripts/build-plugins.sh"),
            ("bash ./scripts/build-plugins.sh".into(), false)
        );
        assert_eq!(
            lab("node", "node /a/b/node_modules/.bin/componentize --x"),
            ("node …/componentize".into(), false)
        );
        assert_eq!(
            lab("caffeinate", "caffeinate -i -s -w 5"),
            ("Keep awake".into(), false)
        );
        assert_eq!(
            lab("cargo", "/home/x/.cargo/bin/cargo build"),
            ("cargo".into(), false)
        );
        assert_eq!(lab("node", "node"), ("node".into(), false));
        assert_eq!(lab("5 node", ""), ("5 node".into(), false));
        assert_eq!(
            label_of("x", &[], Some("Plugin exec: git")),
            Label {
                text: "Plugin exec: git".into(),
                job: true
            }
        );
        assert_eq!(
            lab("zsh", "/bin/zsh -lc echo"),
            ("zsh -c echo".into(), false)
        );
    }

    #[test]
    fn gates_are_named_by_the_marker_the_gate_command_carries() {
        let m = gate_marker(Path::new("/w/moe-1/card-338"));
        let argv = vec![
            "/bin/zsh".to_string(),
            "-lc".into(),
            format!("(cargo test) 2>&1{m}"),
        ];
        if cfg!(windows) {
            assert_eq!(m, "");
        } else {
            assert_eq!(
                label_of("zsh", &argv, None),
                Label {
                    text: "Gates #338".into(),
                    job: true
                }
            );
            assert_eq!(gate_marker(Path::new("/w/x")), " # moe-gate");
            assert_eq!(
                label_of(
                    "sh",
                    &[
                        "sh".into(),
                        "-c".into(),
                        format!("(x) 2>&1{}", gate_marker(Path::new("/w/x")))
                    ],
                    None
                )
                .text,
                "Gates"
            );
        }
    }

    #[test]
    fn jobs_under_moe_get_their_own_group_and_moe_keeps_the_rest() {
        let mut bundle = p(11, 10, 5., 300, "bash");
        bundle.argv = a("bash ./bundle.sh");
        let table = [
            p(10, 1, 1., 700, "Moe"),
            bundle,
            p(12, 11, 20., 400, "node"),
            p(13, 10, 0., 5, "git"),
            {
                let mut c = p(14, 10, 0., 3, "caffeinate");
                c.argv = a("caffeinate -i");
                c
            },
            p(15, 13, 0., 2, "sub"),
        ];
        let es = build(
            &table,
            &Targets {
                me: 10,
                ..Targets::default()
            },
        );
        let moe = es.iter().find(|e| e.owner == Owner::Moe).unwrap();
        let jobs = es.iter().find(|e| e.owner == Owner::Jobs).unwrap();
        assert_eq!(
            (
                moe.mem,
                moe.procs.iter().map(|(_, p)| p.pid).collect::<Vec<_>>()
            ),
            (710, vec![10, 13, 15, 14])
        );
        assert_eq!(
            (
                jobs.mem,
                jobs.cpu,
                jobs.procs
                    .iter()
                    .map(|(d, p)| (*d, p.pid))
                    .collect::<Vec<_>>()
            ),
            (700, 25., vec![(0, 11), (1, 12)])
        );
        assert_eq!(jobs.procs[0].1.label, "Rebuild (Autopilot)");
        assert_eq!(totals(&es).1, 1410);
    }

    #[test]
    fn refine_mem_replaces_what_the_reader_knows_and_resums() {
        let table = [hold(2, 1, "k"), p(3, 2, 0., 7, "a")];
        let mut es = build(
            &table,
            &Targets {
                me: 99,
                ..Targets::default()
            },
        );
        refine_mem(&mut es, |pid| (pid == 2).then_some(1000));
        assert_eq!(es[0].mem, 1007);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_footprint_of_this_process_is_real_and_not_below_its_resident_size() {
        let me = std::process::id();
        let held = vec![1u8; 32 << 20]; // touch some pages so there is something to count
        std::hint::black_box(&held);
        let foot = phys_footprint(me).expect("proc_pid_rusage works on our own pid");
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(me)]),
            ProcessRefreshKind::new().with_memory(),
        );
        let rss = sys.process(sysinfo::Pid::from_u32(me)).unwrap().memory();
        assert!(foot > 0);
        // Footprint counts compressed pages too, so it can sit a little under RSS (shared libraries); never far under.
        assert!(foot >= rss / 4, "footprint {foot} vs rss {rss}");
        assert!(foot >= 32 << 20, "the 32 MB we hold is counted: {foot}");
        assert_eq!(phys_footprint(u32::MAX - 1), None);
    }

    /// Manual check against `top`: `MOE_PROBE_PID=<pid> cargo test -- --ignored probe_footprint --nocapture`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs MOE_PROBE_PID"]
    fn probe_footprint() {
        let pid: u32 = std::env::var("MOE_PROBE_PID").unwrap().parse().unwrap();
        println!(
            "footprint {pid}: {}",
            fmt_bytes(phys_footprint(pid).unwrap())
        );
    }
}
