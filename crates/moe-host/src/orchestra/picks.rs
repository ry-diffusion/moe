//! The one place that turns saved engine/model picks into the effective orchestrator and worker choice.
//!
//! The board header, the sidebar's orchestrator menu and the global picks in Settings all read the same keys
//! (`orch_agent`, `orch_model`, `worker_agent`, `worker_model`); they used to each rebuild these rules.

use std::collections::HashMap;

use moe_acp::AgentKind;
use moe_core::grade::{GRADES, NEARLY, spare_of};

use crate::host::Host;

/// The raw saved picks (per project or global), exactly as stored: engine codes and model ids.
#[derive(Clone, Copy, Debug, Default)]
pub struct RawPicks<'a> {
    pub orch_agent: Option<&'a str>,
    pub orch_model: Option<&'a str>,
    pub worker_agent: Option<&'a str>,
    pub worker_model: Option<&'a str>,
}

/// What the pickers show and what a click compares against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleState {
    /// The saved orchestrator engine, else the app's default engine.
    pub orch_agent: AgentKind,
    pub orch_model: Option<String>,
    /// `None` is "auto": workers follow the orchestrator's choice.
    pub worker_agent: Option<AgentKind>,
    /// The worker engine is the orchestrator's: its model may be left at the default (empty).
    pub worker_same_agent: bool,
    /// The saved worker model, else the default for a different engine.
    pub worker_model: Option<String>,
}

/// The model a worker starts with when its engine is picked: the new engine's first model, unless it is the
/// orchestrator's engine (then none: it follows the orchestrator's model). Auto (`None`) has no model.
pub fn worker_default_model(orch: AgentKind, worker: Option<AgentKind>, first_by_agent: &HashMap<AgentKind, String>) -> Option<String> {
    worker.filter(|w| *w != orch).and_then(|w| first_by_agent.get(&w).cloned())
}

/// Resolves the saved picks; unknown engine codes count as unset.
pub fn role_pick_state(raw: RawPicks<'_>, default_agent: AgentKind, first_by_agent: &HashMap<AgentKind, String>) -> RoleState {
    let orch_agent = raw.orch_agent.and_then(AgentKind::from_code).unwrap_or(default_agent);
    let worker_agent = raw.worker_agent.and_then(AgentKind::from_code);
    let worker_same_agent = crate::session::allow_orch_choice_for_worker_model(orch_agent, worker_agent);
    let worker_model = raw.worker_model.map(str::to_string).or_else(|| worker_default_model(orch_agent, worker_agent, first_by_agent));
    RoleState { orch_agent, orch_model: raw.orch_model.map(str::to_string), worker_agent, worker_same_agent, worker_model }
}

/// Picks the engine a role has where a project says nothing (`role` is `orch` or `worker`; `None` is the default) and the model that goes
/// with it: the old one was of another engine. Returns that model.
pub fn set_role_agent(role: &str, agent: Option<AgentKind>, default_agent: AgentKind, first_by_agent: &HashMap<AgentKind, String>) -> Option<String> {
    let model = if role == "worker" {
        let orch = super::global_pick("orch_agent").as_deref().and_then(AgentKind::from_code).unwrap_or(default_agent);
        worker_default_model(orch, agent, first_by_agent)
    } else {
        None
    };
    super::set_global_pick(&format!("{role}_agent"), agent.map(AgentKind::code));
    super::set_global_pick(&format!("{role}_model"), model.as_deref());
    model
}

/// An engine and its model: none is the engine's own choice.
type On = (AgentKind, Option<String>);

/// What is behind `asked` when it is a grade and not a model: what the person chose for it, and the spare one. A grade they chose nothing for is of
/// `asks`, the engine it would be of anyway, with no spare; one of another engine than Claude has Claude for it. `None`: it is no grade.
fn behind(asked: &str, asks: AgentKind) -> Option<(On, Option<On>)> {
    let (name, claude) = GRADES.into_iter().find(|(name, _)| name.eq_ignore_ascii_case(asked.trim()))?;
    let own = |agent| (agent == AgentKind::Claude).then(|| claude.to_string());
    let chose = |key: &str| {
        let agent = super::global_pick(&format!("{key}_agent")).as_deref().and_then(AgentKind::from_code)?;
        Some((agent, super::global_pick(&format!("{key}_model")).or_else(|| own(agent))))
    };
    let first = chose(name);
    let other = first.as_ref().is_some_and(|f| f.0 != AgentKind::Claude);
    let spare = chose(&spare_of(name)).or_else(|| other.then(|| (AgentKind::Claude, own(AgentKind::Claude))));
    Some((first.unwrap_or_else(|| (asks, own(asks))), spare))
}

/// The grade that has this engine and model behind it now, to be read beside an agent: the first one when two have the same. One nobody chose
/// an engine for is Claude's here: on another engine the four would be the same, and none of them would be true.
pub(crate) fn grade_behind(agent: AgentKind, model: Option<&str>) -> Option<&'static str> {
    let same = |on: &On| on.0 == agent && on.1.as_deref() == model;
    let mut names = GRADES.into_iter().map(|(name, _)| name);
    names.find(|name| behind(name, AgentKind::Claude).is_some_and(|(first, spare)| same(&first) || spare.as_ref().is_some_and(same)))
}

/// What one that starts now runs on, and why when it is the spare one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graded {
    pub agent: AgentKind,
    pub model: Option<String>,
    pub why: Option<String>,
}

impl Host {
    /// How much of the plan behind `on` is used. One that nothing is known of is free.
    fn used(&self, (agent, model): &On, now: i64) -> f32 {
        if self.sleeps.until(&moe_core::sleep::key(agent.code(), None)).is_some_and(|t| t > now) {
            return 1.;
        }
        self.limits_for(*agent, None).map_or(0., |l| l.used(model.as_deref(), now))
    }

    /// The engine and the model of one that starts now and was asked for by the grade `asked`: the person's choice for it, or the spare one while
    /// that plan is nearly spent and the spare one is less so (MOE-1553). `None`: it is no grade.
    pub fn grade(&self, asked: Option<&str>, asks: AgentKind) -> Option<Graded> {
        let (first, spare) = behind(asked?, asks)?;
        let now = moe_db::now();
        let used = self.used(&first, now);
        let here = |on: &On| self.limits_for(on.0, None).is_some() || moe_acp::which(on.0.code()).is_some();
        let spare = spare.filter(|s| used * 100. > f32::from(NEARLY) && self.used(s, now) < used && here(s));
        let why = spare.is_some().then(|| format!("{} is at {:.0}% of its plan", first.0.name(), used * 100.));
        if let Some(why) = &why {
            tracing::info!(asked, why, "the spare engine of the grade takes it");
        }
        let (agent, model) = spare.unwrap_or(first);
        Some(Graded { agent, model, why })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firsts() -> HashMap<AgentKind, String> {
        HashMap::from([(AgentKind::Claude, "opus".to_string()), (AgentKind::Codex, "gpt-5".to_string())])
    }

    #[test]
    fn default_model_is_the_first_of_a_different_engine() {
        let f = firsts();
        assert_eq!(worker_default_model(AgentKind::Claude, Some(AgentKind::Codex), &f), Some("gpt-5".into()));
        assert_eq!(worker_default_model(AgentKind::Codex, Some(AgentKind::Claude), &f), Some("opus".into()));
    }

    #[test]
    fn default_model_is_none_for_the_same_engine_auto_or_unlisted() {
        let f = firsts();
        assert_eq!(worker_default_model(AgentKind::Claude, Some(AgentKind::Claude), &f), None);
        assert_eq!(worker_default_model(AgentKind::Claude, None, &f), None);
        // A different engine with no models listed has no default either.
        assert_eq!(worker_default_model(AgentKind::Claude, Some(AgentKind::Agy), &f), None);
    }

    #[test]
    fn nothing_saved_follows_the_app_engine_with_auto_workers() {
        let s = role_pick_state(RawPicks::default(), AgentKind::Codex, &firsts());
        assert_eq!(s, RoleState { orch_agent: AgentKind::Codex, orch_model: None, worker_agent: None, worker_same_agent: false, worker_model: None });
    }

    #[test]
    fn worker_on_the_orchestrator_engine_keeps_its_model_unset() {
        let raw = RawPicks { orch_agent: Some("claude"), worker_agent: Some("claude"), ..Default::default() };
        let s = role_pick_state(raw, AgentKind::Codex, &firsts());
        assert!(s.worker_same_agent);
        assert_eq!(s.worker_model, None);
        assert_eq!(s.orch_agent, AgentKind::Claude);
    }

    #[test]
    fn worker_on_another_engine_gets_that_engines_first_model() {
        let raw = RawPicks { orch_agent: Some("claude"), worker_agent: Some("codex"), ..Default::default() };
        let s = role_pick_state(raw, AgentKind::Claude, &firsts());
        assert!(!s.worker_same_agent);
        assert_eq!(s.worker_model, Some("gpt-5".into()));
    }

    #[test]
    fn same_engine_follows_the_app_default_when_orchestrator_is_unset() {
        // Orchestrator unset resolves to the app engine, which decides "same".
        let raw = RawPicks { worker_agent: Some("codex"), ..Default::default() };
        assert!(role_pick_state(raw, AgentKind::Codex, &firsts()).worker_same_agent);
        assert!(!role_pick_state(raw, AgentKind::Claude, &firsts()).worker_same_agent);
    }

    /// Settings saved before this module resolve to the values the three menus used to compute inline.
    #[test]
    fn old_saved_picks_resolve_as_before() {
        let f = firsts();
        for orch in [None, Some("claude"), Some("codex"), Some("bogus")] {
            for worker in [None, Some("claude"), Some("codex"), Some("agy"), Some("bogus")] {
                for wm in [None, Some("m1")] {
                    for om in [None, Some("o1")] {
                        let raw = RawPicks { orch_agent: orch, orch_model: om, worker_agent: worker, worker_model: wm };
                        let s = role_pick_state(raw, AgentKind::Claude, &f);
                        // The previous inline rules, verbatim.
                        let o = orch.and_then(AgentKind::from_code).unwrap_or(AgentKind::Claude);
                        let w = worker.and_then(AgentKind::from_code);
                        let same = w == Some(o);
                        let wmodel = wm.map(str::to_string).or_else(|| (!same).then(|| w.and_then(|a| f.get(&a).cloned())).flatten());
                        assert_eq!((s.orch_agent, s.orch_model.as_deref(), s.worker_agent, s.worker_same_agent, s.worker_model), (o, om, w, same, wmodel));
                    }
                }
            }
        }
    }
}
