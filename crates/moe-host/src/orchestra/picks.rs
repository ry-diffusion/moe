//! The one place that turns saved engine/model picks into the effective orchestrator and worker choice.
//!
//! The board header, the sidebar's orchestrator menu and the global picks in Settings all read the same keys
//! (`orch_agent`, `orch_model`, `worker_agent`, `worker_model`); they used to each rebuild these rules.

use std::collections::HashMap;

use moe_acp::AgentKind;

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
pub fn worker_default_model(
    orch: AgentKind,
    worker: Option<AgentKind>,
    first_by_agent: &HashMap<AgentKind, String>,
) -> Option<String> {
    worker
        .filter(|w| *w != orch)
        .and_then(|w| first_by_agent.get(&w).cloned())
}

/// Resolves the saved picks; unknown engine codes count as unset.
pub fn role_pick_state(
    raw: RawPicks<'_>,
    default_agent: AgentKind,
    first_by_agent: &HashMap<AgentKind, String>,
) -> RoleState {
    let orch_agent = raw
        .orch_agent
        .and_then(AgentKind::from_code)
        .unwrap_or(default_agent);
    let worker_agent = raw.worker_agent.and_then(AgentKind::from_code);
    let worker_same_agent =
        crate::session::allow_orch_choice_for_worker_model(orch_agent, worker_agent);
    let worker_model = raw
        .worker_model
        .map(str::to_string)
        .or_else(|| worker_default_model(orch_agent, worker_agent, first_by_agent));
    RoleState {
        orch_agent,
        orch_model: raw.orch_model.map(str::to_string),
        worker_agent,
        worker_same_agent,
        worker_model,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firsts() -> HashMap<AgentKind, String> {
        HashMap::from([
            (AgentKind::Claude, "opus".to_string()),
            (AgentKind::Codex, "gpt-5".to_string()),
        ])
    }

    #[test]
    fn default_model_is_the_first_of_a_different_engine() {
        let f = firsts();
        assert_eq!(
            worker_default_model(AgentKind::Claude, Some(AgentKind::Codex), &f),
            Some("gpt-5".into())
        );
        assert_eq!(
            worker_default_model(AgentKind::Codex, Some(AgentKind::Claude), &f),
            Some("opus".into())
        );
    }

    #[test]
    fn default_model_is_none_for_the_same_engine_auto_or_unlisted() {
        let f = firsts();
        assert_eq!(
            worker_default_model(AgentKind::Claude, Some(AgentKind::Claude), &f),
            None
        );
        assert_eq!(worker_default_model(AgentKind::Claude, None, &f), None);
        // A different engine with no models listed has no default either.
        assert_eq!(
            worker_default_model(AgentKind::Claude, Some(AgentKind::Agy), &f),
            None
        );
    }

    #[test]
    fn nothing_saved_follows_the_app_engine_with_auto_workers() {
        let s = role_pick_state(RawPicks::default(), AgentKind::Codex, &firsts());
        assert_eq!(
            s,
            RoleState {
                orch_agent: AgentKind::Codex,
                orch_model: None,
                worker_agent: None,
                worker_same_agent: false,
                worker_model: None
            }
        );
    }

    #[test]
    fn worker_on_the_orchestrator_engine_keeps_its_model_unset() {
        let raw = RawPicks {
            orch_agent: Some("claude"),
            worker_agent: Some("claude"),
            ..Default::default()
        };
        let s = role_pick_state(raw, AgentKind::Codex, &firsts());
        assert!(s.worker_same_agent);
        assert_eq!(s.worker_model, None);
        assert_eq!(s.orch_agent, AgentKind::Claude);
    }

    #[test]
    fn worker_on_another_engine_gets_that_engines_first_model() {
        let raw = RawPicks {
            orch_agent: Some("claude"),
            worker_agent: Some("codex"),
            ..Default::default()
        };
        let s = role_pick_state(raw, AgentKind::Claude, &firsts());
        assert!(!s.worker_same_agent);
        assert_eq!(s.worker_model, Some("gpt-5".into()));
    }

    #[test]
    fn same_engine_follows_the_app_default_when_orchestrator_is_unset() {
        // Orchestrator unset resolves to the app engine, which decides "same".
        let raw = RawPicks {
            worker_agent: Some("codex"),
            ..Default::default()
        };
        assert!(role_pick_state(raw, AgentKind::Codex, &firsts()).worker_same_agent);
        assert!(!role_pick_state(raw, AgentKind::Claude, &firsts()).worker_same_agent);
    }

    /// Settings saved before this module resolve to the values the three menus used to compute inline.
    #[test]
    fn old_saved_picks_resolve_as_before() {
        let f = firsts();
        for orch in [None, Some("claude"), Some("codex"), Some("bogus")] {
            for worker in [
                None,
                Some("claude"),
                Some("codex"),
                Some("agy"),
                Some("bogus"),
            ] {
                for wm in [None, Some("m1")] {
                    for om in [None, Some("o1")] {
                        let raw = RawPicks {
                            orch_agent: orch,
                            orch_model: om,
                            worker_agent: worker,
                            worker_model: wm,
                        };
                        let s = role_pick_state(raw, AgentKind::Claude, &f);
                        // The previous inline rules, verbatim.
                        let o = orch
                            .and_then(AgentKind::from_code)
                            .unwrap_or(AgentKind::Claude);
                        let w = worker.and_then(AgentKind::from_code);
                        let same = w == Some(o);
                        let wmodel = wm.map(str::to_string).or_else(|| {
                            (!same)
                                .then(|| w.and_then(|a| f.get(&a).cloned()))
                                .flatten()
                        });
                        assert_eq!(
                            (
                                s.orch_agent,
                                s.orch_model.as_deref(),
                                s.worker_agent,
                                s.worker_same_agent,
                                s.worker_model
                            ),
                            (o, om, w, same, wmodel)
                        );
                    }
                }
            }
        }
    }
}
