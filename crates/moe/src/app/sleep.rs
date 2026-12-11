//! Session sleeping (card #151): a plan limit pauses every session of that agent account
//! and wakes them when the quota resets. The decisions live in `moe_core::sleep`.


use gpui::Context;
use moe_core::sleep::{self, Wake};

use super::Moe;

pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Moe {
    /// When the agent account of session `sid` wakes up, if it sleeps.
    pub fn sleeping_until(&self, sid: u64) -> Option<i64> {
        self.door_sleep_until(sid)
    }

    /// "13:00" for the badges, in the system timezone.
    pub fn sleep_clock(until: i64) -> String {
        sleep::clock(until, None)
    }

    /// Marks the sessions a previous run left cut (called once after the sessions load).
    pub(super) fn restore_cuts(&mut self) {
        self.door_restore_saved_cuts();
    }

    /// A turn failed with `msg`: the Host decides (a plan limit puts the agent to sleep; any other failure of a sleeping agent's session
    /// marks the turn as cut so it continues on wake) and parks what the shell shows.
    pub(super) fn turn_failed(&mut self, sid: u64, msg: &str, reported_at: Option<i64>, _cx: &mut Context<Self>) {
        self.door_turn_failed(sid, msg.to_owned(), reported_at);
    }

    /// A rejected `rate_limit_event` saw `(agent, profile)` blocked.
    pub(super) fn quota_hit(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, _cx: &mut Context<Self>) {
        self.door_quota_hit(agent, profile.map(str::to_owned));
    }

    /// The "Wake now" action of a sleeping session's agent.
    pub fn wake_now(&mut self, sid: u64, cx: &mut Context<Self>) {
        self.door_wake_now(sid);
        cx.notify();
    }

    /// Every minute (leases tick): the Host wakes the agents whose reset has passed, after checking the limits off the actor.
    pub fn wake_due(&mut self, _cx: &mut Context<Self>) {
        self.door_wake_due();
    }

    /// What the Host did to the sleeps (card #509): the shell shows the toast, tells the orchestrators and sends what a woken session sends.
    pub(super) fn apply_sleep_effect(&mut self, e: moe_host::sleep_host::SleepEffect, cx: &mut Context<Self>) {
        use moe_host::sleep_host::SleepEffect;
        match e {
            SleepEffect::SuggestMigration { agent, profile } => self.suggest_quota_migration_from(agent, profile.as_deref(), cx),
            SleepEffect::Asleep { agent, until, sessions, first, projects } => {
                self.toasts.dismiss(crate::toast::APP, &format!("quota-{}", agent.code()));
                if first {
                    let note = format!("{} is out of quota until {}; {sessions} sessions sleeping, they resume on their own.", agent.name(), Self::sleep_clock(until));
                    for p in projects {
                        self.notify_coordinator(&p, note.clone(), false, cx);
                    }
                }
                cx.notify();
            }
            SleepEffect::Send { sid, wake: Wake::Queued } => self.send_queued(sid, cx),
            SleepEffect::Send { sid, wake: Wake::Continue } => self.send_user(sid, "continue".into(), vec![], cx),
            SleepEffect::Send { wake: Wake::Idle, .. } => {}
        }
    }

    /// A limits poll landed on the Host (card #509): takes the idle-compaction flag and repaints.
    pub(super) fn apply_limits_polled(&mut self, p: moe_host::sleep_host::LimitsPolled, cx: &mut Context<Self>) {
        let changed = p.changed || self.idle_compaction_enabled != p.idle_compaction;
        self.idle_compaction_enabled = p.idle_compaction;
        if changed {
            cx.notify();
        }
    }
}
