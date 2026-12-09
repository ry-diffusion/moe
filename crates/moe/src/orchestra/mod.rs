//! Orchestrator mode: Moe as a work engine (see `docs/adr/0006-orchestrator-mode.md`).
//! Each project has a kanban in SQLite (the source of truth) and, when switched on, a
//! coordinator session that triages every demand (urgent:
//! take it now; otherwise plan), decides whether to do it itself or spawn a worker, and
//! integrates finished cards one at a time.
//!
//! Moe enforces the rails, not the agents: at most `WIP_LIMIT` workers per project, spawn
//! depth 1, a lease per card renewed while the worker is active (a silent worker loses
//! its card and its old epoch is fenced off), gates run by Moe itself, serial merges.

use std::path::{Path, PathBuf};

use moe_db::Card;

use crate::app::Moe;
use crate::store;

mod adr;
mod autopilot;
mod cards;
mod consequences;
mod council;
mod coordinator;
mod gates;
mod integrate;
pub(crate) mod leases;
mod prompts;

pub use cards::{reviewer_pick, tool_allowed, UNTRUSTED};
pub(crate) use cards::{moved_message, MoveArgs};
pub(crate) use consequences::acknowledge_consequences;
use integrate::integrate_branch;

pub use adr::*;
pub use consequences::{Consequences, Revs, load_revs, gate_enabled, report_json, set_gate_enabled, shown_report, spec_mitigations};
pub use council::{Council, Subject, council_roster, fsd_enabled};
pub use autopilot::{Autopilot, autopilot_enabled, set_autopilot};
pub use gates::*;
pub use prompts::*;
pub use moe_host::orchestra::*;

impl Moe {
    /// The project's coordinator session, if the orchestrator is on.
    pub fn coordinator(&self, project: &Path) -> Option<u64> {
        self.host.sessions.iter().find(|s| s.role == "coordinator" && s.cwd == project && !s.archived).map(|s| s.id)
    }

    /// The project a session works for: its card's, or its folder.
    pub(crate) fn project_of(&self, sid: u64) -> Option<PathBuf> {
        let s = self.host.sessions.iter().find(|s| s.id == sid)?;
        // The cards cache is rebuilt on every board change; the database is only asked for a card it lacks.
        let card = s.card_id.and_then(|id| self.host.cards_by_id.get(&id).cloned().or_else(|| store::read("card", |db| db.card(id))));
        match card {
            Some(c) => Some(PathBuf::from(c.project)),
            None => Some(s.cwd.clone()),
        }
    }

    pub fn board_cards(project: &Path) -> Vec<Card> {
        store::read("cards", |db| db.cards(Some(&project_key(project)))).unwrap_or_default()
    }
}

