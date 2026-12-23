//! The machine-wide worker limit (card #822). Each project keeps its own WIP (ADR 0092), but with 3 or 4 projects active that is 9 or more
//! cargo builds at once and the Mac drowns (load 489 on 10 cores, Slow I/O). This is the cap on the sum over every project: when it is full a card
//! stays in the inbox (the start queue of ADR 0107 shows its place; Autopilot waits) instead of starting. Gates keep their own slot (ADR 0092).
//!
//! The setting `global_wip` is machine-wide: unset is [`GLOBAL_WIP_DEFAULT`], `0` turns the cap off, `1..=MAX` sets it.

use moe_db::Card;

use super::store;

/// Workers compiling at once, summed over every project, when the user set nothing.
pub const GLOBAL_WIP_DEFAULT: i64 = 4;
/// The highest value the setting takes (above it the cap is as good as off).
pub const GLOBAL_WIP_MAX: i64 = 64;

/// The cap on workers over every project; `None` when it is turned off (`global_wip` = 0).
pub fn global_wip_limit() -> Option<i64> {
    limit_from(store::setting("global_wip").as_deref())
}

fn limit_from(setting: Option<&str>) -> Option<i64> {
    match setting.and_then(|v| v.trim().parse::<i64>().ok()) {
        Some(0) => None,
        Some(n) if (1..=GLOBAL_WIP_MAX).contains(&n) => Some(n),
        _ => Some(GLOBAL_WIP_DEFAULT),
    }
}

/// Sets the cap (`0` turns it off).
pub fn set_global_wip_limit(n: i64) {
    tracing::info!(n, "global worker limit set");
    store::set_setting("global wip", "global_wip", &n.clamp(0, GLOBAL_WIP_MAX).to_string());
}

/// Workers that can be compiling right now, over every project: building cards with a worker. A `needs_you` card keeps its lease for the
/// per-project WIP (ADR 0092), but it waits for the user and builds nothing, so it holds no machine-wide slot (parked cards filled the cap
/// with closed sessions on 2026-12-20). A card the orchestrator does itself holds none either (card #1032).
pub fn global_wip_running(cards: &[Card]) -> i64 {
    cards.iter().filter(|c| c.lane == "building" && c.in_wip()).count() as i64
}

/// Whether the machine-wide cap is full for `cards` (every card of every project).
pub fn global_wip_full(cards: &[Card]) -> bool {
    global_wip_limit().is_some_and(|l| global_wip_running(cards) >= l)
}

static WAITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Projects whose next worker waited for the machine-wide cap at the last Autopilot tick (the board header shows it).
pub fn global_wip_waiting() -> usize {
    WAITING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Records how many projects the last tick held back for the machine-wide cap.
pub fn set_global_wip_waiting(n: usize) {
    WAITING.store(n, std::sync::atomic::Ordering::Relaxed);
}

/// The spawn refusal when the machine-wide cap is full and the project does not use the start queue.
pub fn global_wip_refusal(running: i64, limit: i64) -> Option<String> {
    (running >= limit).then(|| format!("Global worker limit reached (workers {running}/{limit} across all projects). Wait for one to finish; Autopilot starts the card when a slot opens."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker(id: i64, project: &str, lane: &str) -> Card {
        Card { id, project: project.into(), lane: lane.into(), session_key: Some(format!("s{id}")), lease_until: Some(1), ..Default::default() }
    }

    #[test]
    fn unset_is_four_zero_is_off_and_garbage_falls_back_to_the_default() {
        assert_eq!(limit_from(None), Some(4));
        assert_eq!(limit_from(Some("0")), None);
        assert_eq!(limit_from(Some("2")), Some(2));
        assert_eq!(limit_from(Some(" 6 ")), Some(6));
        assert_eq!(limit_from(Some("-1")), Some(4));
        assert_eq!(limit_from(Some("65")), Some(4));
        assert_eq!(limit_from(Some("x")), Some(4));
    }

    #[test]
    fn the_total_counts_building_workers_of_every_project_only() {
        let cards = [worker(1, "/a", "building"), worker(2, "/b", "needs_you"), worker(3, "/c", "validating"), worker(4, "/c", "ready"), Card { id: 5, lane: "building".into(), ..Default::default() }, worker(6, "/b", "building"), Card { lease_until: None, ..worker(7, "/a", "building") }];
        assert_eq!(global_wip_running(&cards), 2, "parked (needs_you), gates (validating) a building card with no worker and one the orchestrator holds do not count");
    }

    #[test]
    fn the_refusal_names_both_numbers() {
        assert!(global_wip_refusal(3, 4).is_none());
        assert_eq!(global_wip_refusal(4, 4).unwrap(), "Global worker limit reached (workers 4/4 across all projects). Wait for one to finish; Autopilot starts the card when a slot opens.");
    }
}
