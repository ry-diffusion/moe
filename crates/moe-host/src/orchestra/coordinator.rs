



/// What a session owes once its idle compaction ends.
#[derive(Debug, PartialEq, Eq)]
pub enum CompactionFollowup {
    /// Coordinator: notices queued during the compaction wait are sent now.
    FlushNotices,
    /// Worker: finished agents are stopped (skipped by the compaction branch of `turn_done`).
    StopFinished,
    Nothing,
}

pub fn compaction_followup(role: &str) -> CompactionFollowup {
    match role {
        "coordinator" => CompactionFollowup::FlushNotices,
        "worker" => CompactionFollowup::StopFinished,
        _ => CompactionFollowup::Nothing,
    }
}


/// A worker turn ended on a card still being built: stop it once the token budget is spent.
pub fn budget_stops_worker(lane: &str, spent: i64, budget: Option<i64>) -> bool {
    lane == "building" && moe_core::budget::over_budget(spent, budget)
}


