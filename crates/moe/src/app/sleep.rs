//! Session sleeping (card #151): a plan limit pauses every session of that agent account
//! and wakes them when the quota resets. The decisions live in `moe_core::sleep`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui::Context;
use moe_core::sleep::{self, LimitMode, Sleeper, Wake};

use super::Moe;
use crate::session::Session;
use crate::store;

pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn key_of(s: &Session) -> String {
    sleep::key(s.agent.code(), s.profile_id.as_deref())
}

impl Moe {
    /// When the agent account of session `sid` wakes up, if it sleeps.
    pub fn sleeping_until(&self, sid: u64) -> Option<i64> {
        self.sessions.iter().find(|s| s.id == sid).and_then(|s| self.sleeps.until(&key_of(s)))
    }

    /// "13:00" for the badges, in the system timezone.
    pub fn sleep_clock(until: i64) -> String {
        sleep::clock(until, None)
    }

    fn save_sleeps(&self) {
        store::with("save sleeps", |db| db.set_setting("sleeps", &self.sleeps.to_json()));
    }

    /// The exact reset of the window that is blocking `(agent, profile)`, from the limits API,
    /// the live `rate_limit_event` or Codex's snapshot.
    fn exact_reset(&self, agent: moe_acp::AgentKind, profile: Option<&str>, now: i64) -> Option<i64> {
        let l = self.limits_for(agent, profile)?;
        [&l.five_hour, &l.seven_day, &l.seven_day_opus, &l.seven_day_sonnet]
            .into_iter()
            .flatten()
            .filter(|w| w.status.as_deref() == Some("rejected") || w.utilization >= 0.99)
            .filter_map(|w| w.resets_at)
            .filter(|t| *t > now)
            .max()
    }

    /// A turn failed with `msg`: a plan limit puts the agent to sleep (or raises the migrate
    /// toast, per the setting); any other failure of a sleeping agent's session marks the turn
    /// as cut so it continues on wake.
    pub(super) fn turn_failed(&mut self, sid: u64, msg: &str, cx: &mut Context<Self>) {
        let Some(s) = self.sessions.iter().find(|s| s.id == sid) else { return };
        let (agent, profile) = (s.agent, s.profile_id.clone());
        if moe_core::migrate::is_rate_limit_error(msg) || sleep::is_plan_limit(msg) {
            if self.limit_mode == LimitMode::Migrate {
                self.suggest_quota_migration_from(agent, profile.as_deref(), cx);
                return;
            }
            let now = now_secs();
            if let Some(until) = sleep::sleep_until(msg, self.exact_reset(agent, profile.as_deref(), now), now) {
                self.sleep_agent(agent, profile.as_deref(), until, cx);
            }
        }
        if self.sleeps.until(&sleep::key(agent.code(), profile.as_deref())).is_some()
            && let Some(s) = self.session_mut(sid)
        {
            s.sleep_cut = true;
        }
    }

    /// The limits poll or a rejected `rate_limit_event` saw `(agent, profile)` blocked: sleep until
    /// the window's exact reset, or (migrate mode) raise the toast.
    pub(super) fn quota_hit(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, cx: &mut Context<Self>) {
        if self.limit_mode == LimitMode::Migrate {
            self.suggest_quota_migration_from(agent, profile, cx);
        } else if let Some(until) = self.exact_reset(agent, profile, now_secs()) {
            self.sleep_agent(agent, profile, until, cx);
        }
    }

    /// Puts every session of `(agent, profile)` to sleep until `until`. Nothing is stopped:
    /// the holders stay; running sessions are marked cut and sleep once their turn errors out.
    pub fn sleep_agent(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>, until: i64, cx: &mut Context<Self>) {
        let key = sleep::key(agent.code(), profile);
        let first = self.sleeps.put(&key, until);
        self.save_sleeps();
        let mut projects = BTreeSet::new();
        let mut n = 0;
        for s in self.sessions.iter_mut().filter(|s| !s.archived && s.role != "side" && s.agent == agent && s.profile_id.as_deref() == profile) {
            n += 1;
            s.sleep_cut |= s.running || s.connecting;
            if let Some(c) = s.card_id.and_then(|c| store::with("card", |db| db.card(c)))
                && matches!(s.role.as_str(), "worker" | "reviewer")
            {
                projects.insert(PathBuf::from(c.project));
            }
        }
        tracing::info!(agent = agent.code(), ?profile, until, sessions = n, first, "agent asleep on its plan limit");
        self.toasts.dismiss(crate::toast::APP, &format!("quota-{}", agent.code()));
        if first {
            let note = format!("{} is out of quota until {}; {n} sessions sleeping, they resume on their own.", agent.name(), Self::sleep_clock(until));
            for p in projects {
                self.notify_coordinator(&p, note.clone(), false, cx);
            }
        }
        cx.notify();
    }

    /// Wakes `key` now: sessions leave the sleeping state in wake order; those cut mid-turn get
    /// "continue", those with queued messages send them, in order.
    pub fn wake_agent(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.sleeps.clear(key) {
            return;
        }
        self.save_sleeps();
        let roster: Vec<Sleeper> = self
            .sessions
            .iter()
            .filter(|s| !s.archived)
            .map(|s| Sleeper { id: s.id, key: key_of(s), role: s.role.as_str(), queued: s.queued.len(), cut: s.sleep_cut })
            .collect();
        let plan = sleep::wake_plan(&roster, key);
        tracing::info!(key, sessions = plan.len(), "agent awake; its sessions resume");
        for (sid, action) in plan {
            if let Some(s) = self.session_mut(sid) {
                s.sleep_cut = false;
            }
            match action {
                Wake::Queued => self.send_queued(sid, cx),
                Wake::Continue => self.send_user(sid, "continue".into(), vec![], cx),
                Wake::Idle => {}
            }
        }
        cx.notify();
    }

    /// The "Wake now" action of a sleeping session's agent.
    pub fn wake_now(&mut self, sid: u64, cx: &mut Context<Self>) {
        if let Some(key) = self.sessions.iter().find(|s| s.id == sid).map(key_of) {
            self.wake_agent(&key, cx);
        }
    }

    /// Every minute (leases tick): wakes the agents whose reset has passed.
    pub fn wake_due(&mut self, cx: &mut Context<Self>) {
        for key in self.sleeps.due(now_secs()) {
            self.wake_agent(&key, cx);
        }
    }
}
