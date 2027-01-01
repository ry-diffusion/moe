//! Which model a worker starts on (card #745, ADR 0106, amends ADR 0051 and 0052). One pure function holds the order, one constant holds
//! the design default, so both change in one place.
//!
//! Order: the `spawn_worker` argument, the card's `model`, the design default (a design card with no model of its own), the project's
//! `worker_model`, then none (the engine's own default). A model named for another engine than the worker's is refused.

use moe_acp::AgentKind;

/// What a design card runs on when nothing names a model (the owner asked for it on 2026-12-18: "o Agente de Design tem que ser Opus").
/// The Claude picker's alias; only Claude workers get it.
pub const DESIGN_MODEL: &str = "opus";

/// Where the chosen model came from, for the log and the card's event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSource {
    SpawnArg,
    Card,
    DesignDefault,
    Project,
    /// The card or the argument named a grade.
    Grade,
    EngineDefault,
}

impl ModelSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::SpawnArg => "spawn_worker argument",
            Self::Card => "card model",
            Self::DesignDefault => "design default",
            Self::Project => "project worker_model",
            Self::Grade => "grade",
            Self::EngineDefault => "engine default",
        }
    }
}

/// The refusal for a model named for another engine than the worker's.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WorkerModelError {
    #[error("model_engine_mismatch: model {model:?} is named for {model_agent}, but the worker runs on {worker_agent}; pass a {worker_agent} model, or set agent={model_agent} too")]
    OtherAgent { model: String, model_agent: &'static str, worker_agent: &'static str },
}

/// A card is a design card when it has `FigCraft` frames linked or its title starts with "Design" (any case).
pub fn is_design_card(title: &str, has_frames: bool) -> bool {
    has_frames || title.trim_start().get(..6).is_some_and(|p| p.eq_ignore_ascii_case("design"))
}

/// The inputs of the choice; every model is `None` when unset (an empty string counts as unset).
#[derive(Clone, Copy, Debug, Default)]
pub struct ModelInputs<'a> {
    pub spawn_arg: Option<&'a str>,
    pub card_model: Option<&'a str>,
    /// The project's `worker_model`, already limited to the worker's engine (`role_pick`'s rule).
    pub project_model: Option<&'a str>,
    pub design: bool,
    pub worker: Option<AgentKind>,
}

/// The model the worker starts with, and why. `None` leaves the engine's default.
pub fn choose_worker_model(i: ModelInputs<'_>) -> (Option<String>, ModelSource) {
    fn set(m: Option<&str>) -> Option<&str> {
        m.map(str::trim).filter(|m| !m.is_empty())
    }
    if let Some(m) = set(i.spawn_arg) {
        return (Some(m.into()), ModelSource::SpawnArg);
    }
    if let Some(m) = set(i.card_model) {
        return (Some(m.into()), ModelSource::Card);
    }
    if i.design && i.worker == Some(AgentKind::Claude) {
        return (Some(DESIGN_MODEL.into()), ModelSource::DesignDefault);
    }
    match set(i.project_model) {
        Some(m) => (Some(m.into()), ModelSource::Project),
        None => (None, ModelSource::EngineDefault),
    }
}

/// An explicit model (argument or card) only counts for the engine it is named for: `named_for` is the engine the caller declared, else the
/// orchestrator's (ADR 0051's rule, `allow_orch_choice_for_worker_model`). Design defaults and project picks are not checked here.
pub fn check_model_engine(source: ModelSource, model: Option<&str>, named_for: AgentKind, worker: AgentKind) -> Result<(), WorkerModelError> {
    match (source, model) {
        (ModelSource::SpawnArg | ModelSource::Card, Some(m)) if !crate::session::allow_orch_choice_for_worker_model(named_for, Some(worker)) => {
            Err(WorkerModelError::OtherAgent { model: m.into(), model_agent: named_for.code(), worker_agent: worker.code() })
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs<'a>() -> ModelInputs<'a> {
        ModelInputs { spawn_arg: Some("haiku"), card_model: Some("sonnet"), project_model: Some("proj"), design: true, worker: Some(AgentKind::Claude) }
    }

    #[test]
    fn the_order_is_spawn_argument_card_design_project_engine() {
        let mut i = inputs();
        assert_eq!(choose_worker_model(i), (Some("haiku".into()), ModelSource::SpawnArg));
        i.spawn_arg = None;
        assert_eq!(choose_worker_model(i), (Some("sonnet".into()), ModelSource::Card));
        i.card_model = None;
        assert_eq!(choose_worker_model(i), (Some(DESIGN_MODEL.into()), ModelSource::DesignDefault));
        i.design = false;
        assert_eq!(choose_worker_model(i), (Some("proj".into()), ModelSource::Project));
        i.project_model = None;
        assert_eq!(choose_worker_model(i), (None, ModelSource::EngineDefault));
    }

    #[test]
    fn blank_values_count_as_unset() {
        let i = ModelInputs { spawn_arg: Some(" "), card_model: Some(""), ..inputs() };
        assert_eq!(choose_worker_model(i).1, ModelSource::DesignDefault);
    }

    #[test]
    fn the_design_default_is_opus_and_only_for_claude() {
        assert_eq!(DESIGN_MODEL, "opus");
        let design = ModelInputs { design: true, worker: Some(AgentKind::Claude), ..Default::default() };
        assert_eq!(choose_worker_model(design).0.as_deref(), Some("opus"));
        for other in [Some(AgentKind::Codex), Some(AgentKind::Agy), None] {
            assert_eq!(choose_worker_model(ModelInputs { worker: other, ..design }), (None, ModelSource::EngineDefault));
        }
        let plain = ModelInputs { design: false, ..design };
        assert_eq!(choose_worker_model(plain).0, None, "a card that is not design keeps the engine default");
    }

    #[test]
    fn a_design_card_is_one_with_frames_or_a_design_title() {
        assert!(is_design_card("Design: nova barra", false));
        assert!(is_design_card("  design da home", false));
        assert!(is_design_card("DESIGN", false));
        assert!(is_design_card("Botão novo", true));
        assert!(!is_design_card("Botão novo", false));
        assert!(!is_design_card("Redesign da barra", false));
        assert!(!is_design_card("Des", false));
        assert!(!is_design_card("Désigné é", false), "multi-byte prefixes never panic");
    }

    #[test]
    fn a_model_of_another_engine_is_refused_with_a_typed_error() {
        let err = check_model_engine(ModelSource::SpawnArg, Some("claude-opus-5-5"), AgentKind::Claude, AgentKind::Codex).unwrap_err();
        assert_eq!(err, WorkerModelError::OtherAgent { model: "claude-opus-5-5".into(), model_agent: "claude", worker_agent: "codex" });
        assert!(err.to_string().starts_with("model_engine_mismatch"), "{err}");
        assert!(check_model_engine(ModelSource::Card, Some("m"), AgentKind::Claude, AgentKind::Agy).is_err());
    }

    #[test]
    fn the_same_engine_and_the_unchecked_sources_pass() {
        assert!(check_model_engine(ModelSource::SpawnArg, Some("m"), AgentKind::Claude, AgentKind::Claude).is_ok());
        assert!(check_model_engine(ModelSource::DesignDefault, Some("opus"), AgentKind::Codex, AgentKind::Claude).is_ok());
        assert!(check_model_engine(ModelSource::Project, Some("m"), AgentKind::Codex, AgentKind::Claude).is_ok());
        assert!(check_model_engine(ModelSource::SpawnArg, None, AgentKind::Codex, AgentKind::Claude).is_ok());
    }
}
