use std::path::Path;

use gpui::Context;
use moe_host::orchestra::integrate::{IntegrateOutcome, Sweep};

use crate::app::Moe;
use moe_host::orchestra::{clean_integrate_target, remove_worktree};

impl Moe {
    /// An integrate ended: the host applies it ([`moe_host::orchestra::integrate::IntegrateOutcome`]); the shell moves
    /// the card, tells the coordinator and runs the cleanups off the UI thread.
    pub(super) fn integrated(&mut self, id: i64, project: &Path, r: Result<String, String>, cx: &mut Context<Self>) {
        let outcome = self.door_integrated(id, project, r);
        // Success or failure, the checkout is free again: commit the ADRs that waited.
        for (p, card, commit) in self.door_take_adr_commits() {
            super::spawn_adr_commit(p, card, commit, cx);
        }
        match outcome {
            IntegrateOutcome::Landed { .. } => {
                self.autopilot_landed(id, project);
                let _ = self.move_card(id, "done", Some("merged and gates pass on the whole"), cx);
                if let Some(Sweep { project, worktree, branch }) = self.door_integrated_cleanup(id, project) {
                    cx.background_executor().spawn(async move {
                        let _ = remove_worktree(&project, &worktree, &branch, id);
                    }).detach();
                }
            }
            IntegrateOutcome::RefreshReport => {
                if let Some(card) = self.cached_card(id) {
                    self.consequences_before_integrate(&card, false, cx);
                }
            }
            IntegrateOutcome::NoSpace { note } => {
                // The private target is the biggest thing Moe owns here: drop it so the room comes back (ADR 0041).
                let p = project.to_path_buf();
                cx.background_executor().spawn(async move { clean_integrate_target(&p) }).detach();
                self.notify_coordinator(project, format!("[moe] {note}"), false, cx);
            }
            IntegrateOutcome::SendBack { note } => {
                let _ = self.move_card(id, "building", Some(&note), cx);
            }
        }
        cx.notify();
    }
}
