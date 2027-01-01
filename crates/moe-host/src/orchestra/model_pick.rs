//! What a worker is asked to run as (card #745, ADR 0106, as amended by MOE-1587): the effort, a grade, or a model by its name.
//!
//! Order: the `spawn_worker` argument, the card's `model`, hard for a design card with none, then normal. A model of a grade is that grade
//! (`picks::grade_behind`, before this). A model's own name still goes to its engine, and is refused for another.

use moe_acp::AgentKind;

use super::picks::grade_named;

pub use moe_core::grade::{DESIGN as DESIGN_GRADE, USUAL as USUAL_GRADE, is_design_card};

/// What is asked of the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Grade(&'static str),
    Model(String),
}

/// Where it came from, for the log and the card's event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSource {
    SpawnArg,
    Card,
    DesignDefault,
    Usual,
}

impl ModelSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::SpawnArg => "spawn_worker argument",
            Self::Card => "the issue",
            Self::DesignDefault => "design default",
            Self::Usual => "no effort on the issue",
        }
    }
}

/// The refusal for a model named for another engine than the worker's.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WorkerModelError {
    #[error("model_engine_mismatch: model {model:?} is named for {model_agent}, but the worker runs on {worker_agent}; pass a {worker_agent} model, or set agent={model_agent} too")]
    OtherAgent { model: String, model_agent: &'static str, worker_agent: &'static str },
}

/// The inputs of the choice; every model is `None` when unset (an empty string counts as unset).
#[derive(Clone, Copy, Debug, Default)]
pub struct ModelInputs<'a> {
    pub spawn_arg: Option<&'a str>,
    pub card_model: Option<&'a str>,
    pub design: bool,
}

/// What the worker starts as, and why.
pub fn choose_worker_model(i: ModelInputs<'_>) -> (Asked, ModelSource) {
    let said = |m: Option<&str>| {
        let m = m.map(str::trim).filter(|m| !m.is_empty())?;
        Some(grade_named(m).map_or_else(|| Asked::Model(m.into()), Asked::Grade))
    };
    if let Some(asked) = said(i.spawn_arg) {
        return (asked, ModelSource::SpawnArg);
    }
    if let Some(asked) = said(i.card_model) {
        return (asked, ModelSource::Card);
    }
    if i.design { (Asked::Grade(DESIGN_GRADE), ModelSource::DesignDefault) } else { (Asked::Grade(USUAL_GRADE), ModelSource::Usual) }
}

/// An explicit model (argument or card) only counts for the engine it is named for: `named_for` is the engine the caller declared, else the
/// orchestrator's (ADR 0051's rule, `allow_orch_choice_for_worker_model`). A grade has a model on every engine and is not checked.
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
        ModelInputs { spawn_arg: Some("lite"), card_model: Some("Extreme"), design: true }
    }

    #[test]
    fn the_order_is_spawn_argument_card_design_usual() {
        let mut i = inputs();
        assert_eq!(choose_worker_model(i), (Asked::Grade("lite"), ModelSource::SpawnArg));
        i.spawn_arg = None;
        assert_eq!(choose_worker_model(i), (Asked::Grade("extreme"), ModelSource::Card));
        i.card_model = None;
        assert_eq!(choose_worker_model(i), (Asked::Grade("hard"), ModelSource::DesignDefault));
        i.design = false;
        assert_eq!(choose_worker_model(i), (Asked::Grade("normal"), ModelSource::Usual));
        i.card_model = Some("some-model");
        assert_eq!(choose_worker_model(i), (Asked::Model("some-model".into()), ModelSource::Card));
    }

    #[test]
    fn blank_values_count_as_unset() {
        let i = ModelInputs { spawn_arg: Some(" "), card_model: Some(""), ..inputs() };
        assert_eq!(choose_worker_model(i).1, ModelSource::DesignDefault);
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
        assert!(check_model_engine(ModelSource::Usual, Some("m"), AgentKind::Codex, AgentKind::Claude).is_ok());
        assert!(check_model_engine(ModelSource::SpawnArg, None, AgentKind::Codex, AgentKind::Claude).is_ok());
    }
}
