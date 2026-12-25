//! The "/" popup of the composer: which commands it lists and how a choice is inserted.
//! The pure parts (trigger, filter, completion) are `moe_core::slash`; `Ui` holds the popup state; the shell wires it to the composer.

use moe_core::Cmd;
pub use moe_core::slash::{MOE_COMMANDS, MoeCmd, complete, filter, group_query, moe_command, popup, trigger, with_builtin};
use moe_i18n::I18n;

use crate::ui::Ui;

/// The commands the "/" popup lists for `text` (the whole composer) and the typed prefix `q`: Moe's own first (only when "/" starts the
/// input), then the agent's, filtered.
pub fn commands(text: &str, q: &str, agent: &[Cmd], i18n: &I18n) -> Vec<Cmd> {
    // /clear, /remember, and /map work on the whole composer input, so they are offered when "/" starts it.
    let own = if text.starts_with('/') {
        moe_core::slash::own(|key| i18n.t(key))
    } else {
        vec![]
    };
    let all = with_builtin(own, agent);
    filter(&all, q).into_iter().cloned().collect()
}

impl Ui {
    /// Moves the highlighted row by `d` over `n` rows, wrapping. True when it moved (there is something to move over).
    pub fn slash_move(&mut self, d: isize, n: usize) -> bool {
        if n == 0 {
            return false;
        }
        self.slash_sel = (self.slash_sel as isize + d).rem_euclid(n as isize) as usize;
        true
    }

    /// The popup closes (a row was chosen, or the composer lost the "/").
    pub fn slash_close(&mut self) {
        self.slash_open = false;
    }
}
