//! Moe's own "/" commands and how they join the agent's: one rule for the current app and for the Host that answers a client.

use crate::Cmd;

/// Moe's own slash commands: they never reach the agent. One table feeds the popup, `moe_command` and the Host's list, so a new command
/// is one row here and one `MoeCmd` arm in `submit_message`. Name, Fluent key of the description, hint of the argument.
pub const MOE_COMMANDS: [(&str, &str, &str); 3] = [
    ("clear", "cmd-clear", ""),
    ("remember", "cmd-remember", "[rule]"),
    ("map", "cmd-map", ""),
];

/// Moe's own commands, described by `t` (a Fluent key to its text).
pub fn own(t: impl Fn(&str) -> String) -> Vec<Cmd> {
    MOE_COMMANDS.iter().map(|&(name, key, hint)| Cmd { name: name.into(), description: t(key), hint: hint.into() }).collect()
}

/// Moe's own commands first, then the agent's without the ones Moe already has.
pub fn with_builtin(own: Vec<Cmd>, agent: &[Cmd]) -> Vec<Cmd> {
    let mut all = own;
    for c in agent {
        if !all.iter().any(|o| o.name == c.name) {
            all.push(c.clone());
        }
    }
    all
}
