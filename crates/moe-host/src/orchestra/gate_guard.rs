//! Gates never outlive their owner (ADR 0088, card #629): a card that leaves validating loses its gate (running or queued),
//! and a gate left behind by a Moe that died (restart, crash) is killed at the next start,
//! unless it is a card gate with a record ([`super::gate_holder`], MOE-1314), which is followed again. The timeout of a gate lives in the
//! thread that waits for it, so with that thread gone nothing would ever stop it (seen 2026-12-14: 52 min on a 1200 s limit).

use std::collections::HashMap;
use std::sync::Mutex;

/// One row of the process table, as far as gates care.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    /// The last argument of the command line: the shell script of a gate ends with the marker (`resources::gate_marker`).
    pub script: String,
}

/// A gate shell found in the process table; `card` None is an integrate gate (it runs in the project checkout).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateProc {
    pub pid: u32,
    pub ppid: u32,
    pub card: Option<i64>,
}

const MARK: &str = "# moe-gate";

/// The gate shells in `table` (the process group leaders; their children die with the group).
pub fn gate_shells(table: &[Proc]) -> Vec<GateProc> {
    table
        .iter()
        .filter_map(|p| {
            let rest = p.script.rsplit_once(MARK)?.1.trim();
            let card = match rest {
                "" => None,
                r => Some(r.strip_prefix('#')?.parse::<i64>().ok()?),
            };
            Some(GateProc { pid: p.pid, ppid: p.ppid, card })
        })
        .collect()
}

/// Pids of the gate shells of `card`.
pub fn card_gate_pids(table: &[Proc], card: i64) -> Vec<u32> {
    gate_shells(table).into_iter().filter(|g| g.card == Some(card)).map(|g| g.pid).collect()
}

/// Gate shells whose parent died (reparented to init): nobody waits for them or enforces their timeout.
pub fn orphan_gate_pids(table: &[Proc]) -> Vec<u32> {
    gate_shells(table).into_iter().filter(|g| g.ppid == 1).map(|g| g.pid).collect()
}

fn process_table() -> Vec<Proc> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, sysinfo::ProcessRefreshKind::new().with_cmd(sysinfo::UpdateKind::Always));
    sys.processes().values().map(|p| Proc { pid: p.pid().as_u32(), ppid: p.parent().map_or(0, sysinfo::Pid::as_u32), script: p.cmd().last().map_or_default(|a| a.to_string_lossy().into_owned()) }).collect()
}

/// SIGKILL to each pid's process group (a gate shell leads its own group, see the process-group runner).
#[allow(unsafe_code)]
fn kill_groups(pids: &[u32]) {
    #[cfg(unix)]
    for &pid in pids {
        if let Ok(pid) = i32::try_from(pid) {
            // SAFETY: a plain libc call with no pointers; the pid is a gate shell that leads its own group.
            unsafe { libc::killpg(pid, libc::SIGKILL) };
        }
    }
    #[cfg(not(unix))]
    let _ = pids;
}

/// Gate generation per card: a result carries the generation its run started in; a cancel bumps it so the old result is dropped.
static GENERATION: Mutex<Option<HashMap<i64, u64>>> = Mutex::new(None);

fn generations() -> std::sync::MutexGuard<'static, Option<HashMap<i64, u64>>> {
    GENERATION.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The generation a run of `card` belongs to.
pub fn generation(card: i64) -> u64 {
    generations().as_ref().and_then(|m| m.get(&card)).copied().unwrap_or(0)
}

pub fn is_current(card: i64, generation_of_run: u64) -> bool {
    generation(card) == generation_of_run
}

/// The card left validating: its gate result no longer counts and a queued run will not start. Synchronous, so a run
/// started right after reads the new generation. Pair it with [`kill_card_gates`].
pub fn bump(card: i64) {
    *generations().get_or_insert_with(HashMap::new).entry(card).or_insert(0) += 1;
}

/// Kills the running gate of `card` (blocking: reads the process table).
pub fn kill_card_gates(card: i64) {
    let pids = card_gate_pids(&process_table(), card);
    if !pids.is_empty() {
        tracing::warn!(card, ?pids, "card left validating: killing its gate");
        kill_groups(&pids);
    }
}

/// Kills the gates of `card` whose Moe died (blocking).
pub fn kill_orphan_gates_of(card: i64) {
    let table = process_table();
    let orphans = orphan_gate_pids(&table);
    let pids: Vec<u32> = card_gate_pids(&table, card).into_iter().filter(|p| orphans.contains(p)).collect();
    if !pids.is_empty() {
        tracing::warn!(card, ?pids, "killing the gate an earlier Moe left");
        kill_groups(&pids);
    }
}

/// Both steps at once.
pub fn cancel_card(card: i64) {
    bump(card);
    kill_card_gates(card);
}

/// At start (first call only, off-thread): kills the gates a dead Moe left behind; their cards re-run the gates.
pub fn reap_orphan_gates_once() {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("moe-gate-reap".into()).spawn(|| {
        let held = super::gate_holder::live_pids();
        let pids: Vec<u32> = orphan_gate_pids(&process_table()).into_iter().filter(|p| !held.contains(p)).collect();
        if !pids.is_empty() {
            tracing::warn!(?pids, "killing gate processes left behind by an earlier Moe (their cards re-run the gates)");
            kill_groups(&pids);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, script: &str) -> Proc {
        Proc { pid, ppid, script: script.into() }
    }

    fn table() -> Vec<Proc> {
        vec![
            p(10, 1, "(cargo test) 2>&1 # moe-gate #629"),
            p(11, 500, "(cargo test) 2>&1 # moe-gate #62"),
            p(12, 1, "(cargo test) 2>&1 # moe-gate"),
            p(13, 10, "cargo test"),
            p(14, 500, "echo # moe-gate is a word here but not the end #x"),
            p(15, 1, "(cargo test) 2>&1 # moe-gate #629"),
        ]
    }

    #[test]
    fn only_gate_shells_are_found_and_card_numbers_do_not_prefix_match() {
        let g = gate_shells(&table());
        assert_eq!(g.iter().map(|g| (g.pid, g.card)).collect::<Vec<_>>(), vec![(10, Some(629)), (11, Some(62)), (12, None), (15, Some(629))]);
        assert_eq!(card_gate_pids(&table(), 629), vec![10, 15]);
        assert_eq!(card_gate_pids(&table(), 62), vec![11]);
    }

    #[test]
    fn a_gate_whose_parent_died_is_an_orphan_and_one_with_a_live_parent_is_not() {
        assert_eq!(orphan_gate_pids(&table()), vec![10, 12, 15]);
    }

    #[test]
    fn cancelling_a_card_makes_the_older_run_stale() {
        let card = 990_629;
        let g = generation(card);
        assert!(is_current(card, g));
        cancel_card(card);
        assert!(!is_current(card, g), "the result of the run that started before is dropped");
        assert!(is_current(card, generation(card)), "a run started after is current");
    }

    #[cfg(unix)]
    #[test]
    fn a_real_gate_shell_of_a_card_is_killed_with_its_children_on_cancel() {
        use std::os::unix::process::CommandExt;
        let card = 990_630;
        let script = format!("(sleep 60) 2>&1 # moe-gate #{card}");
        let mut c = std::process::Command::new("/bin/sh");
        c.args(["-c", &script]).process_group(0);
        let mut child = c.spawn().unwrap();
        // On a Mac `sh` becomes another program right after it starts, and for that moment the table has no words of it: more than one try.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let status = loop {
            cancel_card(card);
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            assert!(std::time::Instant::now() < until, "the cancel did not reach the shell");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(!status.success(), "killed by the cancel");
    }
}
