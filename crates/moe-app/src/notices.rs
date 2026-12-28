//! The notices Moe raises itself: their words, their buttons and what the buttons do. The current app draws them from its own list; in the new
//! one [`Notices`] is that list, and the window is told of it (ADR 0177).

use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::migrate::BatchScope;
use moe_core::notice::{APP, Button, Color, NoteOp, Notification, Progress};
use moe_host::actor::{HostHandle, Snapshot};
use moe_host::agent_event::UiEffect;
use moe_host::orchestra::autopilot::RESTART_TOAST;
use moe_host::orchestra::short;
use moe_i18n::I18n;

use crate::notify::{Note, Target};

const POSTPONE: &str = "autopilot-postpone";
const DISK_LOW: &str = "autopilot-disk-low";

/// What an effect of the Host becomes for the person.
#[derive(Clone, Debug, PartialEq)]
pub enum Says {
    /// This notice, and a notification of the system when it is worth one.
    Show(&'static str, Notification, Option<Note>),
    /// The notice with this id is over.
    Over(&'static str),
}

fn notice(title: String, body: Option<String>, color: Color, sticky: bool) -> Notification {
    Notification { title, body, color, progress: Progress::None, sticky, buttons: vec![] }
}

/// The notice of `effect`, if it has one. `code` writes a card's number.
pub fn says(effect: &UiEffect, i: &I18n, code: impl Fn(i64) -> String) -> Option<Says> {
    let post = |title: &str, body: &str, card: i64| Some(Note { title: title.into(), body: body.into(), target: Target::Card(card) });
    Some(match effect {
        UiEffect::NeedsYou { text } => Says::Show("needs-you", notice(i.t("needs-you-toast"), Some(text.clone()), Color::Amber, false), None),
        UiEffect::Integrated { card, landed: true, .. } => Says::Show("integrate-ended", notice(i.ta("integrate-landed", &[("n", code(*card).into())]), None, Color::Green, false), None),
        UiEffect::Integrated { card, note, .. } => Says::Show("integrate-ended", notice(i.ta("integrate-failed", &[("n", code(*card).into())]), Some(note.clone()), Color::Amber, false), None),
        UiEffect::AutopilotLanded { cards } => {
            let first = cards.first()?.0;
            let title = i.ta("autopilot-landed", &[("n", (cards.len() as i64).into())]);
            let list = cards.iter().map(|(id, t, _)| format!("{} {t}", code(*id))).collect::<Vec<_>>().join("\n");
            tracing::info!(n = cards.len(), "autopilot: a batch landed");
            let post = post(&title, &short(&list, 300), first);
            Says::Show("autopilot-landed", notice(title, Some(list), Color::Green, false), post)
        }
        UiEffect::AutopilotBuildFailed { error } => {
            let title = i.t("autopilot-build-failed");
            let post = post(&title, error, 0);
            Says::Show("autopilot-build-failed", notice(title, Some(error.clone()), Color::Red, true), post)
        }
        UiEffect::RestartAnnounce { n } => {
            let title = i.ta("autopilot-restart-toast", &[("n", (*n as i64).into())]);
            let buttons = vec![Button { label: i.t("autopilot-postpone"), action: POSTPONE.into() }];
            Says::Show(RESTART_TOAST, Notification { progress: Progress::Indeterminate, buttons, ..notice(title, None, Color::Accent, true) }, None)
        }
        UiEffect::AutopilotDiskLow { free, min, freed } => {
            let (gb, freed_gb) = ((free >> 30) as i64, format!("{:.1}", *freed as f64 / (1u64 << 30) as f64));
            let key = if *freed > 0 { "autopilot-disk-low-body-freed" } else { "autopilot-disk-low-body" };
            let body = i.ta(key, &[("gb", gb.into()), ("need", ((min >> 30) as i64).into()), ("freed", freed_gb.into())]);
            let title = i.t("autopilot-disk-low");
            let post = post(&title, &body, 0);
            Says::Show(DISK_LOW, notice(title, Some(body), Color::Amber, true), post)
        }
        UiEffect::AutopilotDiskBack => Says::Over(DISK_LOW),
        UiEffect::RestartCancelled => Says::Over(RESTART_TOAST),
        _ => return None,
    })
}

/// The lid must stay open for the agents to go on.
pub fn lid(i: &I18n) -> Note {
    Note { title: i.t("lid-warning-title"), body: i.t("lid-warning-body"), target: Target::Lid }
}

/// A queued write that failed: the screen shows the new value, so the person is told it is not on disk.
pub fn write_failed(i: &I18n, what: &str, error: &str) -> (String, Notification) {
    let body = i.ta("write-failed-body", &[("what", what.into()), ("error", error.into())]);
    (format!("write-failed-{what}"), notice(i.t("write-failed"), Some(body), Color::Red, true))
}

/// The id of the notice of [`quota`] when another engine is proposed.
pub fn quota_id(agent: AgentKind) -> String {
    format!("quota-{}", agent.code())
}

/// The sessions of an account that would move.
fn of_account<'a>(snap: &'a Snapshot, agent: AgentKind, profile: Option<&'a str>) -> impl Iterator<Item = &'a moe_host::session::Session> {
    snap.sessions.iter().map(|s| &**s).filter(move |s| !s.archived && !moe_core::is_side(&s.role) && s.agent == agent && s.profile_id.as_deref() == profile)
}

/// Suggests moving the sessions of an account that reached its limit: to another signed-in account of the same engine that is not near its
/// own, else to another engine that is installed (ADR 0018). Not when the limit puts the agent to sleep instead.
pub fn quota(snap: &Snapshot, i: &I18n, from: AgentKind, profile: Option<&str>) -> Option<(String, Notification)> {
    if snap.limit_mode != moe_core::sleep::LimitMode::Migrate {
        return None;
    }
    let count = of_account(snap, from, profile).count();
    if count == 0 {
        return None;
    }
    let free = |p: Option<&str>| snap.limits_for(from, p).is_none_or(|l| !l.near_limit());
    let main = (profile.is_some() && moe_host::accounts::agent_account_in(from, None).is_some() && free(None)).then(|| (None, format!("{} ({})", from.name(), i.t("set-account-default"))));
    let other = || {
        let mine = snap.agent_profiles.iter().filter(|p| p.agent_kind() == Some(from) && profile != Some(p.id.as_str()));
        let mut ready = mine.filter(|p| moe_host::accounts::agent_account_in(from, Some(&p.config_dir)).is_some() && free(Some(&p.id)));
        ready.next().map(|p| (Some(p.id.clone()), format!("{} · {}", from.name(), p.label)))
    };
    let (id, from_name, to_name, action) = if let Some((to, to_name)) = main.or_else(other) {
        let label = profile.and_then(|id| snap.agent_profiles.iter().find(|p| p.id == id && p.agent_kind() == Some(from)));
        let from_name = label.map_or_else(|| from.name().to_string(), |p| format!("{} · {}", from.name(), p.label));
        let (fp, tp) = (profile.unwrap_or("_"), to.as_deref().unwrap_or("_"));
        (format!("quota-{}-{fp}", from.code()), from_name, to_name, format!("migrate-profile:{}:{fp}:{tp}", from.code()))
    } else {
        // Codex is preferred when leaving Claude.
        let others = match from {
            AgentKind::Claude => [AgentKind::Codex, AgentKind::Agy],
            AgentKind::Codex => [AgentKind::Claude, AgentKind::Agy],
            AgentKind::Agy => [AgentKind::Codex, AgentKind::Claude],
        };
        let to = others.into_iter().find(|a| moe_acp::which(a.code()).is_some())?;
        (quota_id(from), from.name().to_string(), to.name().to_string(), format!("migrate:{}:{}", from.code(), to.code()))
    };
    let body = i.ta("migrate-quota-body", &[("n", (count as i64).into()), ("to", to_name.clone().into())]);
    let buttons = vec![Button { label: i.ta("migrate-quota-btn", &[("to", to_name.into())]), action }];
    Some((id, Notification { buttons, ..notice(i.ta("migrate-quota-title", &[("agent", from_name.into())]), Some(body), Color::Amber, true) }))
}

/// What a button of these notices does.
pub fn act(host: &HostHandle, snap: &Snapshot, action: &str) {
    if action == POSTPONE {
        host.post_named("autopilot_postpone", |h| {
            h.autopilot_postpone();
        });
    } else if let Some(rest) = action.strip_prefix("migrate-profile:") {
        let [agent, from, to] = rest.split(':').collect::<Vec<_>>()[..] else { return };
        let Some(agent) = AgentKind::from_code(agent) else { return };
        let named = |p: &str| (p != "_").then(|| p.to_string());
        let (from, to) = (named(from), named(to));
        let moves: Vec<_> = of_account(snap, agent, from.as_deref()).map(|s| (s.id, s.model.clone())).collect();
        host.post_named("migrate", move |h| moves.into_iter().for_each(|(id, model)| h.migrate_session(id, agent, to.clone(), model)));
    } else if let Some((from, to)) = action.strip_prefix("migrate:").and_then(|r| r.split_once(':'))
        && let Some(to) = AgentKind::from_code(to)
    {
        let (scope, model) = (BatchScope::EngineSessions { from_agent: from.to_string() }, snap.models_for(to).into_iter().next().map(|m| m.id));
        host.post_named("migrate_batch", move |h| {
            h.migrate_batch(&scope, to, model.as_deref());
        });
    }
}

/// How long a notice stays that is neither sticky nor about something in progress.
const STAYS: Duration = Duration::from_secs(6);

/// The notices that are open, the oldest first: Moe's own and the plugins'.
#[derive(Default)]
pub struct Notices {
    open: Vec<(String, String, Notification, Instant)>,
}

impl Notices {
    /// Shows it, or changes the one with the same owner and id.
    pub fn set(&mut self, owner: &str, id: &str, n: Notification, now: Instant) {
        match self.open.iter_mut().find(|(o, i, ..)| o == owner && i == id) {
            Some(was) => (was.2, was.3) = (n, now),
            None => self.open.push((owner.into(), id.into(), n, now)),
        }
    }

    pub fn dismiss(&mut self, owner: &str, id: &str) {
        self.open.retain(|(o, i, ..)| !(o == owner && i == id));
    }

    pub fn apply(&mut self, op: NoteOp, now: Instant) {
        match op {
            NoteOp::Set { plugin, id, n } => self.set(&plugin, &id, n, now),
            NoteOp::Dismiss { plugin, id } => self.dismiss(&plugin, &id),
        }
    }

    /// The plugins started again and remember none of theirs.
    pub fn forget_plugins(&mut self) {
        self.open.retain(|(o, ..)| o == APP);
    }

    pub fn expire(&mut self, now: Instant) {
        self.open.retain(|(_, _, n, at)| n.sticky || n.progress != Progress::None || now.saturating_duration_since(*at) < STAYS);
    }

    pub fn shown(&self) -> Vec<(String, String, Notification)> {
        self.open.iter().map(|(o, i, n, _)| (o.clone(), i.clone(), n.clone())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_i18n::Lang;

    fn said(effect: &UiEffect) -> Option<Says> {
        says(effect, &I18n::new(Lang::En), |id| format!("ABC-{id}"))
    }

    #[test]
    fn a_batch_that_landed_is_a_notice_and_a_notification_with_the_cards() {
        let cards = vec![(7, "Uma".into(), true), (8, "Outra".into(), false)];
        let Some(Says::Show(id, n, Some(note))) = said(&UiEffect::AutopilotLanded { cards }) else { panic!("not shown") };
        assert_eq!((id, n.sticky, n.color), ("autopilot-landed", false, Color::Green));
        assert_eq!(n.body.as_deref(), Some("ABC-7 Uma\nABC-8 Outra"));
        assert_eq!((note.body.as_str(), note.target, note.title), ("ABC-7 Uma\nABC-8 Outra", Target::Card(7), n.title));
        assert_eq!(said(&UiEffect::AutopilotLanded { cards: vec![] }), None);
    }

    #[test]
    fn a_restart_can_be_postponed_and_leaves_when_cancelled() {
        let Some(Says::Show(id, n, None)) = said(&UiEffect::RestartAnnounce { n: 2 }) else { panic!("not shown") };
        assert_eq!((n.sticky, n.progress, n.buttons[0].action.as_str()), (true, Progress::Indeterminate, POSTPONE));
        assert_eq!(said(&UiEffect::RestartCancelled), Some(Says::Over(id)));
    }

    #[test]
    fn what_needs_the_person_stays_and_reaches_the_system() {
        for effect in [UiEffect::AutopilotBuildFailed { error: "e".into() }, UiEffect::AutopilotDiskLow { free: 3 << 30, min: 9 << 30, freed: 0 }] {
            assert!(matches!(said(&effect), Some(Says::Show(_, n, Some(_))) if n.sticky), "{effect:?}");
        }
        assert_eq!(said(&UiEffect::AutopilotDiskBack), Some(Says::Over(DISK_LOW)));
        assert!(matches!(said(&UiEffect::Integrated { card: 3, landed: false, note: "n".into() }), Some(Says::Show(_, n, None)) if n.title.contains("ABC-3") && n.body.as_deref() == Some("n")));
    }

    #[test]
    fn only_what_is_neither_sticky_nor_in_progress_leaves_by_itself() {
        let (mut all, t) = (Notices::default(), Instant::now());
        let n = |sticky, progress| Notification { progress, ..notice("t".into(), None, Color::Accent, sticky) };
        all.set(APP, "goes", n(false, Progress::None), t);
        all.set(APP, "stays", n(true, Progress::None), t);
        all.set("scm", "runs", n(false, Progress::Indeterminate), t);
        all.expire(t + STAYS / 2);
        assert_eq!(all.shown().len(), 3);
        all.set(APP, "goes", n(false, Progress::None), t + STAYS / 2);
        all.expire(t + STAYS);
        assert_eq!(all.shown().len(), 3, "a change starts its time again");
        all.expire(t + STAYS * 2);
        let ids = |a: &Notices| a.shown().into_iter().map(|(_, id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(&all), ["stays", "runs"]);
        all.forget_plugins();
        all.dismiss("scm", "stays");
        assert_eq!(ids(&all), ["stays"], "of another owner");
        all.dismiss(APP, "stays");
        assert!(all.shown().is_empty());
    }
}
