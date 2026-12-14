//! Settings → Agents → Bots (card #616, ADR 0083): the two built-in bots (read only) and the user's own, each with a name, an avatar, an
//! engine and account, instructions and the board tools switch. Every bot says which engine and account its replies spend. The list is
//! stored by the Host (`moe_host::bots`, the setting `bots`); this file is the fields and the little logic behind them.

use gpui::component::button::Button;
use gpui::component::setting::{SettingField, SettingGroup, SettingItem};
use gpui::component::{Disableable as _, Sizable as _, h_flex};
use gpui::{App, Context, Entity, ParentElement as _, SharedString, Styled as _, div, px};
use moe_acp::AgentKind;
use moe_host::bots::{Bot, BotTools, MAX_CUSTOM};
use moe_i18n::I18n;

use crate::app::Moe;
use crate::theme::Pal;

const OWN: &str = "own";
const DEFAULT: &str = "default";

impl Moe {
    /// The bots the user made, as the Host published them.
    fn bots_custom(&self) -> Vec<Bot> {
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
                    this.notify_simple("bots", text, None, moe_plugins::wit_ui::Color::Red, cx);
                })
                .ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// The engine and account a bot's replies spend, in words (`own` when it follows the conversation).
    fn bot_cost(&self, b: &Bot) -> String {
        let Some(agent) = b.agent.as_deref().and_then(AgentKind::from_code) else { return self.i18n.t("set-bot-cost-own") };
        let account = b.profile_id.as_deref().and_then(|id| self.agent_profiles().iter().find(|p| p.id == id && p.agent == agent.code())).map_or_else(|| self.i18n.t("set-bot-account-default"), |p| p.label.clone());
        self.i18n.ta("set-bot-cost", &[("engine", agent.name().into()), ("account", account.into())])
    }
}

/// The first `BotN` no bot has yet.
fn new_name(taken: &[Bot]) -> String {
    (1..=MAX_CUSTOM + 3).map(|n| format!("Bot{n}")).find(|c| !taken.iter().any(|b| b.name.eq_ignore_ascii_case(c)) && !moe_host::bots::builtin().iter().any(|b| b.name.eq_ignore_ascii_case(c))).unwrap_or_default()
}

/// One group per bot, after the one that explains them and adds a new one.
pub(crate) fn groups(main: &Entity<Moe>, i: &I18n, p: Pal, cx: &App) -> Vec<SettingGroup> {
    let m = main.read(cx);
    let all: Vec<Bot> = m.door_bots().to_vec();
    let custom: Vec<Bot> = all.iter().filter(|b| !b.builtin).cloned().collect();
    let mut out = Vec::with_capacity(all.len() + 1);

    let (add_t, cap_t, at_cap) = (i.t("set-bot-add"), i.ta("set-bot-cap", &[("n", (custom.len() as i64).into()), ("max", (MAX_CUSTOM as i64).into())]), custom.len() >= MAX_CUSTOM);
    let add_main = main.clone();
    let taken = custom.clone();
    out.push(SettingGroup::new().title(i.t("set-bots-title")).description(i.t("set-bots-hint")).item(SettingItem::render(move |_, _, _| {
        let (main, taken) = (add_main.clone(), taken.clone());
        h_flex()
            .gap(px(10.))
            .items_center()
            .child(Button::new("bot-add").small().label(add_t.clone()).disabled(at_cap).on_click(move |_, _, cx| {
                let name = new_name(&taken);
                main.update(cx, |m, cx| m.edit_bots(|l| l.push(Bot { id: String::new(), name, avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: BotTools::None, builtin: false }), cx));
            }))
            .child(div().text_size(px(12.)).text_color(p.subtle).child(cap_t.clone()))
    })));

    for b in all.iter().filter(|b| b.builtin) {
        let about = i.t(&format!("bot-{}-about", b.id));
        let cost = m.bot_cost(b);
        let title = format!("{} @{} · {}", if b.avatar.is_empty() { b.name.chars().next().map_or_default(String::from) } else { b.avatar.clone() }, b.name, i.t("set-bot-builtin"));
        out.push(SettingGroup::new().title(title).item(SettingItem::render(move |_, _, _| {
            gpui::div().text_sm().child(format!("{about}\n{cost}"))
        })));
    }

    for (n, b) in custom.iter().enumerate() {
        let shown = if b.avatar.is_empty() { b.name.chars().next().map_or_default(String::from) } else { b.avatar.clone() };
        let mut g = SettingGroup::new().title(format!("{shown} @{}", b.name));
        let handle = |f: fn(&mut Bot, String)| {
            let main = main.clone();
            move |v: SharedString, cx: &mut App| main.update(cx, |m, cx| m.edit_bots(|l| if let Some(b) = l.get_mut(n) { f(b, v.to_string()); }, cx))
        };
        let read = |f: fn(&Bot) -> String| {
            let main = main.clone();
            move |cx: &App| SharedString::from(main.read(cx).bots_custom().get(n).map_or_default(f))
        };
        g = g.item(SettingItem::new(i.t("set-bot-name"), SettingField::input(read(|b| b.name.clone()), handle(|b, v| b.name = v))).description(i.t("set-bot-name-hint")));
        g = g.item(SettingItem::new(i.t("set-bot-avatar"), SettingField::input(read(|b| b.avatar.clone()), handle(|b, v| b.avatar = v))).description(i.t("set-bot-avatar-hint")));

        let engines: Vec<(SharedString, SharedString)> = std::iter::once((OWN.into(), i.t("set-bot-engine-own").into())).chain(AgentKind::ALL.into_iter().map(|a| (SharedString::from(a.code()), SharedString::from(a.name())))).collect();
        g = g.item(SettingItem::new(
            i.t("set-bot-engine"),
            SettingField::dropdown(engines, read(|b| b.agent.clone().unwrap_or_else(|| OWN.into())), handle(|b, v| {
                b.agent = (v != OWN).then_some(v);
                // An account belongs to an engine: a new engine starts on its default account.
                b.profile_id = None;
            })),
        ));
        if let Some(agent) = b.agent.as_deref().and_then(AgentKind::from_code) {
            let accounts: Vec<(SharedString, SharedString)> = std::iter::once((DEFAULT.into(), i.t("set-bot-account-default").into()))
                .chain(m.agent_profiles().iter().filter(|p| p.agent == agent.code()).map(|p| (SharedString::from(p.id.clone()), SharedString::from(p.label.clone()))))
                .collect();
            g = g.item(SettingItem::new(i.t("set-bot-account"), SettingField::dropdown(accounts, read(|b| b.profile_id.clone().unwrap_or_else(|| DEFAULT.into())), handle(|b, v| b.profile_id = (v != DEFAULT).then_some(v)))));
        }
        let cost = m.bot_cost(b);
        g = g.item(SettingItem::render(move |_, _, _| gpui::div().text_size(px(12.)).text_color(p.subtle).child(cost.clone())));
        g = g.item(SettingItem::new(i.t("set-bot-instructions"), SettingField::input(read(|b| b.instructions.clone()), handle(|b, v| b.instructions = v))));
        let (tools_get, tools_set) = (main.clone(), main.clone());
        g = g.item(
            SettingItem::new(
                i.t("set-bot-board"),
                SettingField::switch(
                    move |cx| tools_get.read(cx).bots_custom().get(n).is_some_and(|b| b.tools == BotTools::Board),
                    move |on, cx| tools_set.update(cx, |m, cx| m.edit_bots(|l| if let Some(b) = l.get_mut(n) { b.tools = if on { BotTools::Board } else { BotTools::None } }, cx)),
                ),
            )
            .description(i.t("set-bot-board-hint")),
        );
        let (del_main, del_t) = (main.clone(), i.t("set-bot-delete"));
        g = g.item(SettingItem::render(move |_, _, _| {
            let main = del_main.clone();
            Button::new(SharedString::from(format!("bot-del-{n}"))).small().label(del_t.clone()).on_click(move |_, _, cx| main.update(cx, |m, cx| m.edit_bots(|l| if n < l.len() { l.remove(n); }, cx)))
        }));
        out.push(g);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
