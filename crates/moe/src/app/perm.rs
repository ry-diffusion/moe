//! Persistent permission rules (card #66). The rules and their decisions live in `moe_host::perm`
//! (card #453); the shell only finds the session's project, tells the host and repaints.

use gpui::Context;
use moe_core::permrules::{PermRule, Verdict};

use super::Moe;

impl Moe {
    /// Shell side of `AnswerPermission { remember }`: the host stores the rule made from the request and answers it.
    /// The buttons reach it through the client (`answer_with_rule` in `write.rs`).
    pub(super) fn apply_rule_answer(&mut self, sid: u64, idx: usize, verdict: Verdict, cx: &mut Context<Self>) {
        let project = self.project_of(sid).map_or_default(|p| p.display().to_string());
        if self.door_apply_rule_answer(sid, idx, verdict, &project, self.i18n.lang) {
            self.sync_mirror();
            cx.notify();
        }
    }

    pub fn set_perm_rules(&mut self, rules: Vec<PermRule>, cx: &mut Context<Self>) {
        self.door_set_perm_rules(rules);
        self.sync_mirror();
        cx.notify();
    }
}
