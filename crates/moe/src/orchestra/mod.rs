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


use crate::app::Moe;

mod autopilot;
mod cards;
mod consequences;
mod council;
mod integrate;
mod coordinator;

pub(crate) mod leases;




impl Moe {
    /// The project's coordinator session, if the orchestrator is on.
    pub fn coordinator(&self, project: &Path) -> Option<u64> {
        self.door_coordinator(project)
    }

    /// The project a session works for: its card's, or its folder.
    pub(crate) fn project_of(&self, sid: u64) -> Option<PathBuf> {
        self.door_project_of(sid)
    }

}
