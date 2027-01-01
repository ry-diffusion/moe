//! Who does the work: the one place that turns what the person saved into an engine and a model (MOE-1587, ADR 0226 as amended). The screens
//! and whatever starts an agent ask the same functions, so what a screen says is what runs.
//!
//! The settings are `{what}` for every project and `{what}:{project}` for one. A role (`orch`, `worker`, `reviewer`) has `_agent` and
//! `_grade`; `_model` is what an older Moe saved. A grade has who comes first (`{grade}_agent`), the spare one (`{grade}-spare_agent`) and a
//! model for each engine (`{grade}_model_{engine}`). Nothing an older Moe saved is deleted by reading it.

use std::path::Path;

use moe_acp::AgentKind;
use moe_core::grade::{GRADES, NEARLY, spare_of};

use super::{global_pick, project_pick, set_global_pick};
use crate::host::Host;

/// A grade's model saved as "the engine's own", which is not the same as nothing saved: nothing reads what an older Moe saved.
const OWN: &str = "-";
/// What an engine that did not say its models yet lists: its own.
const LISTED_OWN: &str = "default";
/// The grade a reviewer has while the person chose none.
pub const REVIEWS: &str = "normal";

/// A role with no next one to name, only an engine that may not be installed.
pub fn engine_only(agent: AgentKind) -> moe_proto::Next {
    moe_proto::Next { agent: agent.code().into(), missing: moe_acp::which(agent.code()).is_none(), ..Default::default() }
}

/// The grade called `name`, as it is written.
pub fn grade_named(name: &str) -> Option<&'static str> {
    GRADES.into_iter().map(|(g, _)| g).find(|g| g.eq_ignore_ascii_case(name.trim()))
}

/// What `asked` of an engine is as an effort: a grade's name, or the grade that has this model there; else the model as it was said.
pub fn as_effort(asked: &str, agent: AgentKind) -> &str {
    let asked = asked.trim();
    grade_named(asked).or_else(|| grade_behind(agent, Some(asked))).unwrap_or(asked)
}

/// The model of a grade on an engine while nobody said one: Claude's by name, and the engine's own on the others.
fn usual(grade: &str, agent: AgentKind) -> Option<String> {
    let claude = GRADES.into_iter().find(|(g, _)| *g == grade)?.1;
    (agent == AgentKind::Claude).then(|| claude.to_string())
}

fn engine_of(key: &str) -> Option<AgentKind> {
    global_pick(&format!("{key}_agent")).as_deref().and_then(AgentKind::from_code)
}

fn cell_key(grade: &str, agent: AgentKind) -> String {
    format!("{grade}_model_{}", agent.code())
}

/// The model a grade is on an engine: the person's, else what an older Moe saved with that engine, else the usual one.
pub fn profile_model(grade: &str, agent: AgentKind) -> Option<String> {
    if let Some(saved) = global_pick(&cell_key(grade, agent)) {
        return if saved == OWN { usual(grade, agent) } else { Some(saved) };
    }
    let older = [grade.to_string(), spare_of(grade)].into_iter().find(|key| engine_of(key) == Some(agent));
    older.and_then(|key| global_pick(&format!("{key}_model"))).filter(|m| m != LISTED_OWN).or_else(|| usual(grade, agent))
}

/// Says the model of a grade on an engine; `None` is the usual one.
pub fn set_profile_model(grade: &str, agent: AgentKind, model: Option<&str>) {
    set_global_pick(&cell_key(grade, agent), Some(model.filter(|m| *m != LISTED_OWN).unwrap_or(OWN)));
}

/// Who comes first for a grade, or its spare one, and the model that engine has for it: an older screen says all of it at once.
pub fn set_grade(grade: &str, spare: bool, agent: Option<AgentKind>, model: Option<&str>) {
    let key = if spare { spare_of(grade) } else { grade.to_string() };
    set_global_pick(&format!("{key}_agent"), agent.map(AgentKind::code));
    set_global_pick(&format!("{key}_model"), model);
    if let Some(agent) = agent {
        set_global_pick(&cell_key(grade, agent), model);
    }
}

/// Who comes first for a grade, or its spare one, and nothing about models.
pub fn set_grade_engine(grade: &str, spare: bool, agent: Option<AgentKind>) {
    let key = if spare { spare_of(grade) } else { grade.to_string() };
    // The model an older Moe saved beside the engine that leaves moves to that engine's own place: it is not the next one's.
    if let Some(was) = engine_of(&key) {
        if let Some(model) = global_pick(&format!("{key}_model")) {
            if global_pick(&cell_key(grade, was)).is_none() {
                set_global_pick(&cell_key(grade, was), Some(&model));
            }
            set_global_pick(&format!("{key}_model"), None);
        }
    }
    set_global_pick(&format!("{key}_agent"), agent.map(AgentKind::code));
}

/// An engine and its model: none is the engine's own choice.
type On = (AgentKind, Option<String>);

/// Who comes first for a grade and who is its spare one, for one who would be of `asks`. With nobody chosen to come first it is of `asks`, with
/// no spare; a first of another engine than Claude has Claude for it.
fn behind(grade: &str, asks: AgentKind) -> (On, Option<On>) {
    let on = |agent| (agent, profile_model(grade, agent));
    let first = engine_of(grade);
    let other = first.is_some_and(|f| f != AgentKind::Claude);
    let spare = engine_of(&spare_of(grade)).or_else(|| other.then_some(AgentKind::Claude));
    (on(first.unwrap_or(asks)), spare.map(on))
}

/// The grade that has this engine and model behind it now: the first one when two have the same. One nobody said anything about is Claude's
/// here: on another engine the four would be the same, and none of them would be true.
pub(crate) fn grade_behind(agent: AgentKind, model: Option<&str>) -> Option<&'static str> {
    let told = |g: &str| {
        agent == AgentKind::Claude || global_pick(&cell_key(g, agent)).is_some() || [g.to_string(), spare_of(g)].iter().any(|k| engine_of(k) == Some(agent))
    };
    GRADES.into_iter().map(|(g, _)| g).find(|g| told(g) && profile_model(g, agent).as_deref() == model)
}

/// Saves the grade that the model of a role of every project is, before that model goes.
pub(crate) fn keep_grade(key: &str) {
    let grade_key = format!("{key}_grade");
    let (Some(engine), Some(model)) = (engine_of(key), global_pick(&format!("{key}_model"))) else { return };
    if global_pick(&grade_key).is_none() {
        if let Some(grade) = grade_behind(engine, Some(&model)) {
            set_global_pick(&grade_key, Some(grade));
        }
    }
}

/// The model an older Moe saved for the executors, of the project or of every project, while the person has not read that it is gone.
pub fn dropped_model(project: Option<&Path>) -> Option<String> {
    const SEEN: &str = "worker_model_seen";
    let (model, seen) = match project {
        Some(p) => (super::role_pick(p, "worker").1, project_pick(p, SEEN).or_else(|| global_pick(SEEN))),
        None => (global_pick("worker_model"), global_pick(SEEN)),
    };
    model.filter(|m| m != LISTED_OWN && seen.as_ref() != Some(m))
}

/// The person read it: what is saved stays.
pub fn dropped_model_seen(project: Option<&Path>) {
    let Some(model) = dropped_model(project) else { return };
    match project {
        Some(p) => super::set_project_pick(p, "worker_model_seen", Some(&model)),
        None => set_global_pick("worker_model_seen", Some(&model)),
    }
}

/// What one that starts now runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runs {
    pub agent: AgentKind,
    pub model: Option<String>,
    pub grade: Option<&'static str>,
    /// Who takes over while nobody chose the engine and the first plan is nearly spent.
    pub reserve: Option<AgentKind>,
    /// The first one and how much of its plan is used, when it is the spare one that runs.
    pub spent: Option<(AgentKind, u8)>,
}

impl Runs {
    /// Why it is not the first one, for the log.
    pub fn why(&self) -> Option<String> {
        self.spent.map(|(agent, used)| format!("{} is at {used}% of its plan", agent.name()))
    }
}

/// A role the person gives an engine and a grade. The executors have no grade of their own: each issue says its effort.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Orchestrator,
    Reviewer,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Self::Orchestrator => "orch",
            Self::Reviewer => "reviewer",
        }
    }
}

/// What the person saved for a role, of the project when there is one.
struct Saved {
    engine: Option<AgentKind>,
    grade: Option<&'static str>,
    model: Option<String>,
}

fn saved_role(project: Option<&Path>, role: Role) -> Saved {
    let key = role.key();
    let (agent_key, model_key, grade_key) = (format!("{key}_agent"), format!("{key}_model"), format!("{key}_grade"));
    let (engine, model, grade) = match project {
        None => (global_pick(&agent_key), global_pick(&model_key), global_pick(&grade_key)),
        Some(p) => {
            let own = project_pick(p, &agent_key);
            let model = if own.is_some() { project_pick(p, &model_key) } else { super::effective_pick(p, &model_key) };
            // The project's own model says more than the grade of every project.
            let grade = project_pick(p, &grade_key).or_else(|| global_pick(&grade_key).filter(|_| project_pick(p, &model_key).is_none()));
            (own.or_else(|| global_pick(&agent_key)), model, grade)
        }
    };
    Saved { engine: engine.as_deref().and_then(AgentKind::from_code), grade: grade.as_deref().and_then(grade_named), model: model.filter(|m| m != LISTED_OWN) }
}

impl Host {
    /// How much of the plan behind `on` is used. One that nothing is known of is free.
    fn used(&self, (agent, model): &On, now: i64) -> f32 {
        if self.sleeps.until(&moe_core::sleep::key(agent.code(), None)).is_some_and(|t| t > now) {
            return 1.;
        }
        self.limits_for(*agent, None).map_or(0., |l| l.used(model.as_deref(), now))
    }

    /// One of `grade`: on `engine` when the person chose it, else on who comes first for the grade, or on the spare one while that plan is
    /// nearly spent and the spare one is less so (MOE-1553). `asks` is who it would be of with nobody chosen.
    pub fn runs(&self, engine: Option<AgentKind>, grade: &'static str, asks: AgentKind) -> Runs {
        let runs = |(agent, model): On, reserve, spent| Runs { agent, model, grade: Some(grade), reserve, spent };
        if let Some(agent) = engine {
            return runs((agent, profile_model(grade, agent)), None, None);
        }
        let (first, spare) = behind(grade, asks);
        let now = moe_db::now();
        let used = self.used(&first, now);
        let here = |on: &On| self.limits_for(on.0, None).is_some() || moe_acp::which(on.0.code()).is_some();
        let reserve = spare.as_ref().map(|s| s.0).filter(|a| *a != first.0);
        match spare.filter(|s| used * 100. > f32::from(NEARLY) && self.used(s, now) < used && here(s)) {
            // Between 80 and 100 here, so the number fits.
            Some(spare) => runs(spare, None, Some((first.0, (used * 100.).round().clamp(0., 100.) as u8))),
            None => runs(first, reserve, None),
        }
    }

    /// What the next one of a role runs on, for the project or for every project. `asks` is the engine it would be of with nothing chosen.
    pub fn role_runs(&self, project: Option<&Path>, role: Role, asks: AgentKind) -> Runs {
        let saved = saved_role(project, role);
        let grade = saved.grade.or_else(|| match &saved.model {
            // A model of an older Moe that is a grade's is that grade.
            Some(model) => grade_behind(saved.engine.unwrap_or(asks), Some(model)),
            None => (role == Role::Reviewer).then_some(REVIEWS),
        });
        match grade {
            Some(grade) => self.runs(saved.engine, grade, asks),
            None => Runs { agent: saved.engine.unwrap_or(asks), model: saved.model, grade: None, reserve: None, spent: None },
        }
    }

    /// What the next one runs on, as the screens read it.
    pub fn next_of(runs: Runs) -> moe_proto::Next {
        let code = |a: AgentKind| a.code().to_string();
        moe_proto::Next {
            agent: code(runs.agent),
            model: runs.model,
            grade: runs.grade.map(str::to_string),
            reserve: runs.reserve.map(code),
            spent: runs.spent.map(|(a, _)| code(a)),
            percent: runs.spent.map_or(0, |s| s.1),
            missing: moe_acp::which(runs.agent.code()).is_none(),
        }
    }

    /// The engine and the model of one that was asked for by the grade `asked`, with no engine chosen. `None`: it is no grade.
    pub fn grade(&self, asked: Option<&str>, asks: AgentKind) -> Option<Runs> {
        let runs = self.runs(None, grade_named(asked?)?, asks);
        if let Some(why) = runs.why() {
            tracing::info!(asked, why, "the spare engine of the grade takes it");
        }
        Some(runs)
    }
}
