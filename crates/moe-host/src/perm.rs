//! Persistent permission rules (card #66): stored in the database settings, applied to every
//! permission request before the user sees it, and created from the permission card. The decisions
//! are sync `impl Host` methods; the shell repaints (card #453, ADR 0053).

use std::path::Path;

use moe_core::Item;
use moe_core::permrules::{PermRule, Verdict, auto_verdict, rule_from_request};
use moe_i18n::I18n;

use crate::host::Host;
use crate::session::Session;

const KEY: &str = "perm_rules";

/// The settings key a Host made now keeps its rules under: `perm_rules`, or one per scenario in a test (card #713).
pub fn rules_key() -> String {
    crate::store::scoped_key(KEY)
}

pub fn load_rules() -> Vec<PermRule> {
    load_rules_of(&rules_key())
}

pub fn load_rules_of(key: &str) -> Vec<PermRule> {
    let key = key.to_string();
    let text = crate::store::read("load permission rules", move |db| db.setting(&key)).flatten();
    text.and_then(|t| serde_json::from_str(&t).map_err(|e| tracing::warn!(error = %e, "permission rules unreadable")).ok()).unwrap_or_default()
}

pub fn save_rules(rules: &[PermRule]) {
    save_rules_to(&rules_key(), rules);
}

pub fn save_rules_to(key: &str, rules: &[PermRule]) {
    let json = serde_json::to_string(rules).unwrap_or_else(|_| "[]".into());
    let key = key.to_string();
    crate::store::send("save permission rules", move |db| db.set_setting(&key, &json));
}

/// Answers permission `idx` with the first option of `verdict`'s kind; returns whether it was answered.
fn answer_verdict(s: &mut Session, idx: usize, verdict: Verdict, note: impl FnOnce() -> String) -> bool {
    let client = s.client.clone();
    let Some(Item::Permission(p)) = s.t.items.get_mut(idx) else { return false };
    let (once, any) = if verdict == Verdict::Allow { ("allow_once", "allow") } else { ("reject_once", "reject") };
    let Some(o) = p.options.iter().find(|o| o.kind == once).or_else(|| p.options.iter().find(|o| o.kind.starts_with(any))) else { return false };
    if let Some(c) = client {
        c.respond(p.rpc_id.to_json(), moe_acp::permission_selected(&o.id));
    }
    p.answer = Some(note());
    true
}

/// Answers permission `idx` from a matching rule, or from the session's "Always allow"; true when answered.
pub fn rule_answer(s: &mut Session, idx: usize, rules: &[PermRule], project: &str, i: &I18n) -> bool {
    let cwd = s.cwd.display().to_string();
    let Some(Item::Permission(p)) = s.t.items.get(idx) else { return false };
    let Some(tool) = p.tool.as_deref().filter(|_| p.answer.is_none() && p.questions.is_empty()) else { return false };
    let Some((verdict, rule)) = auto_verdict(rules, project, &cwd, tool, p.target.as_deref(), p.session_always) else { return false };
    let rule = rule.cloned();
    tracing::info!(sid = s.id, rule = ?rule.as_ref().map(PermRule::label), ?verdict, "permission answered automatically");
    let note = || match (&rule, verdict) {
        (Some(r), Verdict::Allow) => i.ta("perm-by-rule-allow", &[("rule", r.label().into())]),
        (Some(r), Verdict::Deny) => i.ta("perm-by-rule-deny", &[("rule", r.label().into())]),
        (None, _) => i.t("perm-session-always"),
    };
    answer_verdict(s, idx, verdict, note)
}

/// Answers permission item `idx` when the session's mode allows it without asking:
/// bypass allows everything once, accept-edits allows file edits. Returns true if answered.
pub fn auto_answer(s: &mut Session, idx: usize) -> bool {
    let mode = s.perm_mode.clone();
    let client = s.client.clone();
    let Some(Item::Permission(p)) = s.t.items.get_mut(idx) else { return false };
    // Questions are for the user, whatever the mode.
    if p.answer.is_some() || !p.questions.is_empty() {
        return false;
    }
    let edit = p.command.is_none() && (p.title.starts_with("Edit") || p.title.starts_with("Write") || p.title.starts_with("MultiEdit"));
    let allowed = mode == "bypassPermissions" || (mode == "acceptEdits" && edit);
    // "auto": Claude already decided; a prompt that still arrives is one it judged risky, so the user answers it.
    if !allowed {
        return false;
    }
    let Some(o) = p.options.iter().find(|o| o.kind == "allow_once").or_else(|| p.options.iter().find(|o| o.kind.starts_with("allow"))) else { return false };
    tracing::info!(sid = s.id, %mode, title = %p.title, "permission auto-approved by mode");
    if let Some(c) = client {
        c.respond(p.rpc_id.to_json(), moe_acp::permission_selected(&o.id));
    }
    p.answer = Some(o.name.clone());
    true
}

/// The council's answer to a tool-permission prompt: allow once or reject once.
pub fn answer_permission_by_council(s: &mut Session, idx: usize, allow: bool, note: String) {
    answer_verdict(s, idx, if allow { Verdict::Allow } else { Verdict::Deny }, || note);
}

/// Display name of a rule's scope: the project folder.
pub fn scope_name(project: &str) -> String {
    Path::new(project).file_name().map_or_else(|| project.to_string(), |n| n.to_string_lossy().into_owned())
}

/// Why `AnswerPermission { remember }` cannot make a rule from a request.
#[derive(Debug, PartialEq, Eq)]
pub enum RuleRefusal {
    NoTool,
    /// An argument tool without its argument would make a rule for the whole tool.
    NoArgument,
}

impl Host {
    /// Whether permission `idx` of session `sid` can be answered with a remembered rule.
    pub fn rule_check(&self, sid: u64, idx: usize) -> Result<(), RuleRefusal> {
        let Some(Item::Permission(p)) = self.session(sid).and_then(|s| s.t.items.get(idx)) else { return Err(RuleRefusal::NoTool) };
        let Some(tool) = &p.tool else { return Err(RuleRefusal::NoTool) };
        if p.target.is_none() && moe_core::permrules::takes_argument(tool) {
            return Err(RuleRefusal::NoArgument);
        }
        Ok(())
    }

    /// Host side of `AnswerPermission { remember }`: stores the rule made from the request (once) and
    /// answers it. `project` is the session's project path; false when there was nothing to answer.
    pub fn apply_rule_answer(&mut self, sid: u64, idx: usize, verdict: Verdict, project: &str, i: &I18n) -> bool {
        let key = if verdict == Verdict::Allow { "perm-by-rule-allow" } else { "perm-by-rule-deny" };
        let Some(s) = self.session_mut(sid) else { return false };
        let Some(Item::Permission(p)) = s.t.items.get(idx) else { return false };
        let (Some(tool), None) = (p.tool.clone(), &p.answer) else { return false };
        if p.target.is_none() && moe_core::permrules::takes_argument(&tool) {
            return false;
        }
        let rule = rule_from_request(verdict, &tool, p.target.as_deref(), project, &s.cwd.display().to_string());
        let note = i.ta(key, &[("rule", rule.label().into())]);
        answer_verdict(s, idx, verdict, || note);
        if !self.perm_rules.contains(&rule) {
            self.perm_rules.push(rule);
            save_rules_to(&self.perm_key, &self.perm_rules);
        }
        true
    }

    /// Replaces the rule list (the settings window edits it) and saves it.
    pub fn set_perm_rules(&mut self, rules: Vec<PermRule>) {
        self.perm_rules = rules;
        save_rules_to(&self.perm_key, &self.perm_rules);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Handoff test (card #449, card #66): the saved permission rules reload identical, in order, with their scope.
    #[test]
    fn permission_rules_save_reload_compare() {
        let _one = crate::host::tests::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let rules = vec![
            PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("cargo test*".into()), project: Some("/p/a".into()) },
            PermRule { verdict: Verdict::Deny, tool: "Bash".into(), pattern: Some("rm -rf*".into()), project: None },
            PermRule { verdict: Verdict::Allow, tool: "Read".into(), pattern: None, project: None },
        ];
        save_rules(&rules);
        crate::store::flush();
        assert_eq!(load_rules(), rules);
        save_rules(&[]);
        crate::store::flush();
        assert_eq!(load_rules(), Vec::<PermRule>::new());
    }

    /// Card #713, the cause of the flaky `answers_and_remember_are_answered_through_the_client` ("expected 1 rule"): the test store is one
    /// database per process and `perm_rules` is one whole-list row in it, so a Host left over from another scenario that saves its rules
    /// replaces (or adds to) the ones the running scenario reads. A row per scenario keeps them apart. (#710 was another cause, a gate slot.)
    #[test]
    fn two_hosts_on_one_key_overwrite_each_other_and_scenario_keys_keep_them_apart() {
        let _one = crate::host::tests::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let rule = |t: &str| PermRule { verdict: Verdict::Deny, tool: t.into(), pattern: None, project: None };
        assert_eq!(rules_key(), "perm_rules", "no scenario: production's key");
        let hosts = |ka: &str, kb: &str| {
            let (mut a, mut b) = (Host::new(), Host::new());
            (a.perm_key, b.perm_key) = (ka.into(), kb.into());
            (a, b)
        };
        // One key: the leftover's later save is what the next boot loads, and the running test's rule is gone.
        let (mut running, mut leftover) = hosts("perm_rules", "perm_rules");
        running.set_perm_rules(vec![rule("Bash")]);
        leftover.set_perm_rules(vec![rule("Read"), rule("Write")]);
        crate::store::flush();
        assert_eq!(load_rules_of("perm_rules"), vec![rule("Read"), rule("Write")]);
        // A key each: both keep what they saved.
        let (mut running, mut leftover) = hosts("perm_rules#a", "perm_rules#b");
        running.set_perm_rules(vec![rule("Bash")]);
        leftover.set_perm_rules(vec![rule("Read"), rule("Write")]);
        crate::store::flush();
        assert_eq!(load_rules_of("perm_rules#a"), vec![rule("Bash")]);
        assert_eq!(load_rules_of("perm_rules#b"), vec![rule("Read"), rule("Write")]);
        for k in ["perm_rules", "perm_rules#a", "perm_rules#b"] {
            save_rules_to(k, &[]);
        }
        crate::store::flush();
    }

    #[test]
    fn a_scope_is_named_by_its_folder() {
        assert_eq!(scope_name("/a/b/moe"), "moe");
        assert_eq!(scope_name("/"), "/");
    }
}
