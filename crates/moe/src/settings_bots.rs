//! Settings → Agents → Bots (card #616, ADR 0083): the two built-in bots (read only) and the user's own, each with a name, an avatar, an
//! engine and account, instructions and the board tools switch. Every bot says which engine and account its replies spend. The list is
//! stored by the Host (`moe_host::bots`, the setting `bots`); this file is the shell's half (the page is `moe_ui::settings::bots`).

use gpui::Context;
use moe_acp::AgentKind;
use moe_host::bots::{Bot, MAX_CUSTOM};

use crate::app::Moe;

impl Moe {
    /// The bots the user made, as the Host published them.
    pub(crate) fn bots_custom(&self) -> Vec<Bot> {
        self.door_bots().iter().filter(|b| !b.builtin).cloned().collect()
    }

    /// Applies `f` to the user's bots and hands the list to the Host, which checks it (unique names, the cap); a refusal is shown.
    pub(crate) fn edit_bots(&mut self, f: impl FnOnce(&mut Vec<Bot>), cx: &mut Context<Self>) {
        let mut list = self.bots_custom();
        f(&mut list);
        let reply = self.door_set_bots(list);
        cx.spawn(async move |this, cx| {
            if let Some(Err(why)) = reply.await {
                this.update(cx, |this, cx| {
                    let text = this.i18n.ta("set-bot-error", &[("why", why.into())]);
                    this.notify_simple("bots", text, None, moe_core::notice::Color::Red, cx);
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// The engine and account a bot's replies spend, in words (`own` when it follows the conversation).
    pub(crate) fn bot_cost(&self, b: &Bot) -> String {
        let Some(agent) = b.agent.as_deref().and_then(AgentKind::from_code) else { return self.i18n.t("set-bot-cost-own") };
        let account = b.profile_id.as_deref().and_then(|id| self.agent_profiles().iter().find(|p| p.id == id && p.agent == agent.code())).map_or_else(|| self.i18n.t("set-bot-account-default"), |p| p.label.clone());
        self.i18n.ta("set-bot-cost", &[("engine", agent.name().into()), ("account", account.into())])
    }
}

/// The first `BotN` no bot has yet.
pub(crate) fn new_name(taken: &[Bot]) -> String {
    (1..=MAX_CUSTOM + 3).map(|n| format!("Bot{n}")).find(|c| !taken.iter().any(|b| b.name.eq_ignore_ascii_case(c)) && !moe_host::bots::builtin().iter().any(|b| b.name.eq_ignore_ascii_case(c))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_host::bots::BotTools;

    fn bot(name: &str) -> Bot {
        Bot { id: String::new(), name: name.into(), avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: BotTools::None, builtin: false }
    }

    #[test]
    fn a_new_bot_gets_the_first_free_name() {
        assert_eq!(new_name(&[]), "Bot1");
        assert_eq!(new_name(&[bot("Bot1"), bot("bot2")]), "Bot3");
        assert_eq!(new_name(&[bot("Bot2")]), "Bot1");
    }
}
