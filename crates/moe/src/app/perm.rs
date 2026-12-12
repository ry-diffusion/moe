//! Persistent permission rules (card #66). The rules and their decisions live in `moe_host::perm`
//! (card #453); the shell only finds the session's project, tells the host and repaints.

use gpui::Context;
use moe_core::permrules::PermRule;

use super::Moe;

impl Moe {
    pub fn set_perm_rules(&mut self, rules: Vec<PermRule>, cx: &mut Context<Self>) {
        self.door_set_perm_rules(rules);
        self.sync_mirror();
        cx.notify();
    }
}
