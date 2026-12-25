//! The worker limit of each machine (card MOE-1175, which replaced the one limit over every project of card #822). Each project keeps its own
//! WIP (ADR 0092), but the projects that build on one machine share its cores and disk: this caps the sum of their workers. A card takes a
//! slot on the machine of its project's environment (ADR 0134), or on this computer. When the machine is full the card stays in the inbox
//! (the start queue of ADR 0107 shows its place; Autopilot waits). Gates keep their own slot (ADR 0092).
//!
//! The setting is `machine_wip:<machine>`, with [`LOCAL`] for this computer: `0` turns the cap off, `1..=MAX` sets it. A machine with none of
//! its own follows the old `global_wip`, which the boot copies to every machine ([`missing_limits`]).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use moe_db::Card;

use super::{environment, store};
pub use crate::run_task::remote::LOCAL;

/// Workers at once on a machine when the user set nothing.
pub const MACHINE_WIP_DEFAULT: i64 = 4;
/// The highest value the setting takes (above it the cap is as good as off).
pub const MACHINE_WIP_MAX: i64 = 64;

/// The setting before MOE-1175: one number over every project. Read only for a machine with no limit of its own.
const OLD_GLOBAL: &str = "global_wip";

fn limit_key(machine: &str) -> String {
    format!("machine_wip:{machine}")
}

/// A stored limit: 0 is off. None: unset, or not a number the setting takes.
fn stored(setting: Option<&str>) -> Option<i64> {
    setting.and_then(|v| v.trim().parse().ok()).filter(|n| (0..=MACHINE_WIP_MAX).contains(n))
}

/// The number in force, 0 for no limit: the machine's own, else the old global one, else the default.
fn in_force(own: Option<&str>, global: Option<&str>) -> i64 {
    stored(own).or_else(|| stored(global)).unwrap_or(MACHINE_WIP_DEFAULT)
}

/// The cap on the workers of `machine`; None when it is turned off.
pub fn machine_limit(machine: &str) -> Option<i64> {
    let n = in_force(store::setting(&limit_key(machine)).as_deref(), store::setting(OLD_GLOBAL).as_deref());
    (n > 0).then_some(n)
}

/// Sets the cap of one machine (`0` turns it off).
pub fn set_machine_limit(machine: &str, n: i64) {
    tracing::info!(machine, n, "worker limit of a machine set");
    store::set_setting("machine wip", &limit_key(machine), &n.clamp(0, MACHINE_WIP_MAX).to_string());
}

/// The one number an older client sets: every machine takes it, and so does one that is listed later.
pub fn set_every_machine_limit<'a>(machines: impl IntoIterator<Item = &'a str>, n: i64) {
    store::set_setting("global wip", OLD_GLOBAL, &n.clamp(0, MACHINE_WIP_MAX).to_string());
    for m in machines.into_iter().chain([LOCAL]) {
        set_machine_limit(m, n);
    }
}

/// A machine changed its name in the user's list: its limit goes with it.
pub fn rename_machine_limit(from: &str, to: &str) {
    if from != to
        && let Some(n) = stored(store::setting(&limit_key(from)).as_deref())
    {
        set_machine_limit(to, n);
    }
}

/// The limits the boot writes: this computer and every listed machine get the number the global limit had. One that already has a limit
/// keeps it, so a second run has nothing to write. `global_wip` stays where it is, as the fallback. `get` reads the settings just loaded.
pub fn missing_limits<'a>(machines: impl IntoIterator<Item = &'a str>, get: impl Fn(&str) -> Option<String>) -> Vec<(String, i64)> {
    let n = in_force(None, get(OLD_GLOBAL).as_deref());
    machines.into_iter().chain([LOCAL]).filter(|m| stored(get(&limit_key(m)).as_deref()).is_none()).map(|m| (m.to_string(), n)).collect()
}

/// The machine a project's workers count on.
pub fn machine_of(project: &Path) -> String {
    environment(project).unwrap_or_else(|| LOCAL.to_string())
}

/// Workers on each machine that can be compiling right now: building cards with a worker. A `needs_you` card keeps its slot of the project
/// (ADR 0092), but it waits for the user and builds nothing, so it holds none here (parked cards filled the cap with closed sessions on
/// 2026-12-20). A card the orchestrator does itself holds none either (card #1032).
pub fn workers_by_machine(cards: &[Card]) -> HashMap<String, i64> {
    count_by(cards, |p| machine_of(Path::new(p)))
}

fn count_by(cards: &[Card], machine: impl Fn(&str) -> String) -> HashMap<String, i64> {
    let mut n = HashMap::new();
    for c in cards.iter().filter(|c| c.lane == "building" && c.in_wip()) {
        *n.entry(machine(&c.project)).or_default() += 1;
    }
    n
}

/// A machine's workers against its limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineLoad {
    pub machine: String,
    pub running: i64,
    /// None: no limit.
    pub limit: Option<i64>,
}

impl MachineLoad {
    /// The machine `project` runs on; `cards` are the ones of every project.
    pub fn of(cards: &[Card], project: &Path) -> Self {
        let machine = machine_of(project);
        let running = workers_by_machine(cards).get(&machine).copied().unwrap_or(0);
        Self { limit: machine_limit(&machine), machine, running }
    }

    pub fn full(&self) -> bool {
        moe_core::machines::is_full(self.running, self.limit)
    }

    /// `devbox 6/6`, when it is full.
    pub fn full_text(&self) -> Option<String> {
        let name = if self.machine == LOCAL { "this computer" } else { &self.machine };
        self.limit.filter(|_| self.full()).map(|l| format!("{name} {}/{l}", self.running))
    }

    /// The spawn refusal when the machine is full and the project does not use the start queue.
    pub fn refusal(&self) -> Option<String> {
        self.full_text().map(|t| format!("WIP limit reached ({t} workers, over every project on that machine). Wait for one to finish; Autopilot starts the card when a slot opens."))
    }
}

static WAITING: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Mutex::default);

/// Projects whose next worker waited for a slot on `machine` at the last Autopilot tick (the board header shows it).
pub fn machine_waiting(machine: &str) -> usize {
    WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(machine).copied().unwrap_or(0)
}

/// Records how many projects the last tick held back, by machine.
pub fn set_machine_waiting(held: HashMap<String, usize>) {
    *WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = held;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker(id: i64, project: &str, lane: &str) -> Card {
        Card { id, project: project.into(), lane: lane.into(), session_key: Some(format!("s{id}")), lease_until: Some(1), ..Default::default() }
    }

    #[test]
    fn a_machine_follows_its_own_limit_then_the_old_global_then_the_default() {
        assert_eq!(in_force(None, None), 4);
        assert_eq!(in_force(None, Some("8")), 8);
        assert_eq!(in_force(None, Some("0")), 0, "off stays off");
        assert_eq!(in_force(Some(" 6 "), Some("8")), 6);
        assert_eq!(in_force(Some("0"), Some("8")), 0, "0 is a choice, not a missing value");
        for bad in ["-1", "65", "x", ""] {
            assert_eq!((in_force(Some(bad), Some("8")), in_force(None, Some(bad))), (8, 4), "{bad:?}");
        }
    }

    #[test]
    fn the_migration_copies_the_global_to_each_machine_once() {
        let run = |db: &mut HashMap<String, String>| {
            let new = missing_limits(["box", "devbox"], |k| db.get(k).cloned());
            for (m, n) in &new {
                db.insert(limit_key(m), n.to_string());
            }
            new.len()
        };
        for (global, want) in [(Some("8"), "8"), (Some("0"), "0"), (None, "4")] {
            let mut db: HashMap<String, String> = global.map(|g| (OLD_GLOBAL.to_string(), g.to_string())).into_iter().collect();
            assert_eq!(run(&mut db), 3);
            for m in ["box", "devbox", LOCAL] {
                assert_eq!(db[&limit_key(m)], want, "{m}, global {global:?}");
            }
            assert_eq!(db.get(OLD_GLOBAL).map(String::as_str), global, "the old value stays as it was");
            // What the user sets afterwards survives the next boots, 0 too.
            db.insert(limit_key("devbox"), "6".into());
            db.insert(limit_key(LOCAL), "0".into());
            assert_eq!(run(&mut db), 0, "nothing left to write");
            assert_eq!((db[&limit_key("devbox")].as_str(), db[&limit_key(LOCAL)].as_str()), ("6", "0"));
        }
    }

    #[test]
    fn only_building_workers_count_each_on_the_machine_of_its_project() {
        let cards = [
            worker(1, "/a", "building"),
            worker(2, "/b", "needs_you"),
            worker(3, "/c", "validating"),
            worker(4, "/c", "ready"),
            Card { id: 5, lane: "building".into(), ..Default::default() },
            worker(6, "/b", "building"),
            Card { lease_until: None, ..worker(7, "/a", "building") },
            worker(8, "/far", "building"),
        ];
        let n = count_by(&cards, |p| if p == "/far" { "box".into() } else { LOCAL.into() });
        assert_eq!(n, HashMap::from([(LOCAL.to_string(), 2), ("box".to_string(), 1)]), "parked, gates, no worker and the orchestrator's own do not count");
    }

    #[test]
    fn the_refusal_names_the_machine_and_both_numbers() {
        let load = |machine: &str, running, limit| MachineLoad { machine: machine.into(), running, limit };
        assert_eq!(load("devbox", 5, Some(6)).refusal(), None);
        assert_eq!(load("devbox", 60, None).refusal(), None, "no limit");
        assert_eq!(load("devbox", 6, Some(6)).refusal().unwrap(), "WIP limit reached (devbox 6/6 workers, over every project on that machine). Wait for one to finish; Autopilot starts the card when a slot opens.");
        assert_eq!(load(LOCAL, 4, Some(4)).full_text().unwrap(), "this computer 4/4");
    }
}
