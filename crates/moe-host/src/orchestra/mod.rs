//! The orchestrator's state-free half: per-project settings, worktrees, resume planning, personas
//! and the notices (ADR 0006). The pieces that need the GPUI `Moe` entity stay in the shell until
//! card #354 moves them.

use std::path::Path;
use std::time::Duration;

use crate::store;

pub mod adr;
pub mod autopilot;
pub mod bundle;
pub mod cards;
pub mod coordinator;
pub mod fast_lane;
pub mod council;
pub mod launch_resume;
pub mod leases;
pub mod model_pick;
pub mod move_exec;
pub mod consequences;
pub mod gate_disk;
pub mod gate_stuck;
pub mod gate_guard;
pub mod gate_holder;
pub mod gate_plan;
pub mod gates;
pub mod machine_wip;
pub mod heavy;
pub mod batch;
pub mod hold;
pub mod integrate;
pub mod notices;
pub mod personas;
pub mod picks;
pub mod prompts;
pub mod queue;
pub mod resume;
pub mod sccache;
pub mod real_disk;
pub mod spawn;
pub mod state;
pub mod target_sweep;
pub mod tmp_sweep;
pub mod unit_prune;
pub mod worktree;

pub use adr::*;
pub use council::{Subject, council_roster, fsd_enabled};
pub use autopilot::{autopilot_enabled, set_autopilot};
pub use consequences::{Revs, load_revs, gate_enabled, report_json, set_gate_enabled, shown_report, spec_mitigations, acknowledge_consequences, needs_acknowledgement};
pub use gates::*;
pub use machine_wip::{MachineLoad, machine_limit, machine_of, machine_waiting, set_machine_limit, set_machine_waiting};
pub use prompts::*;
pub use worktree::*;

/// The role of an MCP caller that did not prove which session it is.
pub const UNTRUSTED: &str = "untrusted";
/// The MCP role of a bot helper that has no board tools (card #616, ADR 0083): never stored on a session, mapped by `Host::mcp_role_of`.
pub const BOT: &str = "bot";
/// The same, for a bot that may send the orchestrator a request (`send_message`) but not touch the board itself.
pub const BOT_BOARD: &str = "bot-board";

/// Workers at once when the project has no limit of its own.
pub const WIP_LIMIT: i64 = 3;

/// The project's worker limit (right-click the Orquestrador row), from the database.
pub fn wip_limit(project: &Path) -> i64 {
    store::setting(&format!("wip:{}", project_key(project))).and_then(|v| v.parse().ok()).filter(|n| (1..=10).contains(n)).unwrap_or(WIP_LIMIT)
}

/// The branch workers start from and integration merges into (asked once, then kept).
pub fn base_branch(project: &Path) -> Option<String> {
    store::setting(&format!("base:{}", project_key(project))).filter(|b| !b.is_empty())
}

pub fn set_base_branch(project: &Path, branch: &str) {
    tracing::info!(project = %project.display(), branch, "base branch set");
    store::set_setting("base branch", &format!("base:{}", project_key(project)), branch);
}

pub fn set_wip_limit(project: &Path, n: i64) {
    tracing::info!(project = %project.display(), n, "worker limit set");
    store::set_setting("wip limit", &format!("wip:{}", project_key(project)), &n.to_string());
}

/// The machine this project's tasks and gates run on, by its name in the user's list (ADR 0134); None: this computer.
pub fn environment(project: &Path) -> Option<String> {
    store::setting(&format!("env:{}", project_key(project))).filter(|v| !v.is_empty())
}

/// The user's choice in the composer; no agent tool reaches it.
pub fn set_environment(project: &Path, machine: Option<&str>) {
    tracing::info!(project = %project.display(), ?machine, "project environment set");
    store::set_setting("project environment", &format!("env:{}", project_key(project)), machine.unwrap_or_default());
}

/// A per-project orchestrator choice: `orch_agent`, `orch_model`, `worker_agent` or `worker_model`.
pub fn project_pick(project: &Path, what: &str) -> Option<String> {
    store::setting(&format!("{what}:{}", project_key(project))).filter(|v| !v.is_empty())
}

/// "Agentes enxutos" (ADR 0037): workers and reviewers open with only Moe's MCPs. On unless the project turned it off.
pub fn lean_agents(project: &Path) -> bool {
    lean_on(project_pick(project, "lean").as_deref())
}

fn lean_on(setting: Option<&str>) -> bool {
    setting != Some("0")
}

/// MCP servers (names in the user's Claude config) a lean agent keeps: one per line in the project's committed `.moe/lean-keep`.
pub fn lean_keep(project: &Path) -> Vec<String> {
    parse_lean_keep(&std::fs::read_to_string(project.join(".moe/lean-keep")).unwrap_or_default())
}

fn parse_lean_keep(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|n| !n.is_empty() && !n.starts_with('#')).map(str::to_string).collect()
}

/// Sets (or, with None, clears back to the default) a per-project orchestrator choice.
pub fn set_project_pick(project: &Path, what: &str, value: Option<&str>) {
    tracing::info!(project = %project.display(), what, ?value, "orchestrator choice set");
    store::set_setting("project pick", &format!("{what}:{}", project_key(project)), value.unwrap_or(""));
}

/// A global default role choice: `orch_agent`, `orch_model`, `worker_agent` or `worker_model`.
pub fn global_pick(what: &str) -> Option<String> {
    store::setting(&format!("role:{what}")).filter(|v| !v.is_empty())
}

/// Sets (or, with None, clears) a global default role choice.
pub fn set_global_pick(what: &str, value: Option<&str>) {
    tracing::info!(what, ?value, "global role choice set");
    store::set_setting("global pick", &format!("role:{what}"), value.unwrap_or(""));
}

/// Effective choice for `project`: per-project override if set, else global role default.
pub fn effective_pick(project: &Path, what: &str) -> Option<String> {
    project_pick(project, what).or_else(|| global_pick(what))
}

/// The agent and model the user picked for a role (`orch` or `worker`): the project's override, else the global
/// default. A project's agent override brings its own model (or none), never the global model of another agent.
pub fn role_pick(project: &Path, role: &str) -> (Option<moe_acp::AgentKind>, Option<String>) {
    let (agent_key, model_key) = (format!("{role}_agent"), format!("{role}_model"));
    let agent = effective_pick(project, &agent_key).and_then(|c| moe_acp::AgentKind::from_code(&c));
    let model = if project_pick(project, &agent_key).is_some() { project_pick(project, &model_key) } else { effective_pick(project, &model_key) };
    (agent, model)
}

/// "#4 (building), #7 (ready)": the open blockers of a card, or None when it is free.
pub fn blockers_list(id: i64) -> Option<String> {
    let blockers = store::read("open blockers", |db| db.open_blockers(id)).unwrap_or_default();
    (!blockers.is_empty()).then(|| blockers.iter().map(|(bid, lane)| format!("{bid_code} ({lane})", bid_code = store::code_of(bid))).collect::<Vec<_>>().join(", "))
}

pub const LEASE: Duration = Duration::from_mins(30);

/// An idle agent (no turn running) is stopped after this; its session resumes it later.
pub const AGENT_TTL: Duration = Duration::from_mins(30);

/// A rule that said no: which one, for a screen, and the words every caller always got (card #1125). It reads as its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub reason: moe_proto::Reason,
    pub text: String,
}

impl Refusal {
    pub fn new(reason: moe_proto::Reason, text: impl Into<String>) -> Self {
        Self { reason, text: text.into() }
    }
}

impl std::ops::Deref for Refusal {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl From<Refusal> for String {
    fn from(r: Refusal) -> String {
        r.text
    }
}

pub fn project_key(p: &Path) -> String {
    p.display().to_string()
}

pub fn short(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).collect();
    if t.len() < s.len() { format!("{t}…") } else { t }
}

#[derive(Debug)]
/// The files of a written ADR and the message of the commit that records them.
pub struct AdrCommit {
    pub touched: Vec<std::path::PathBuf>,
    pub msg: String,
}

/// The project's cards, read from the database.
pub fn board_cards(project: &Path) -> Vec<moe_db::Card> {
    store::read("cards", |db| db.cards(Some(&project_key(project)))).unwrap_or_default()
}

#[cfg(test)]
mod lean_tests {
    use super::*;

    #[test]
    fn lean_is_on_unless_the_project_sets_zero() {
        assert!(lean_on(None));
        assert!(lean_on(Some("1")));
        assert!(!lean_on(Some("0")));
    }

    #[test]
    fn lean_keep_skips_comments_and_blank_lines() {
        assert_eq!(parse_lean_keep("# why\nfigcraft\n\n  repo-db  \n#off\n"), ["figcraft", "repo-db"]);
        assert_eq!(parse_lean_keep(""), Vec::<String>::new());
    }

    #[test]
    fn lean_keep_reads_the_project_file_and_tolerates_none() {
        let d = moe_tmp::TempPath::new("moe-lean-keep", "");
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/lean-keep"), "figcraft\n").unwrap();
        assert_eq!(lean_keep(&d), ["figcraft"]);
        assert_eq!(lean_keep(&d.join("none")), Vec::<String>::new());
    }
}
