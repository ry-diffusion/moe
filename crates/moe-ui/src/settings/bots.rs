//! The Bots page (card #698, ADR 0083): the two built-in bots (read only) and the user's own, each with a name, an avatar, an engine and
//! account, instructions and the board tools switch. The list lives in the Host; this page reads it as [`BotsModel`] and every edit goes
//! to the shell as a [`SettingKey::Bot`] write.

use gpui::component::button::Button;
use gpui::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui::component::{h_flex, Disableable as _, Icon, Sizable as _};
use gpui::{div, prelude::*, px, App, Entity, SharedString};
use moe_core::ph;

use super::general::input;
use super::{BotField, SettingKey};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

const DEFAULT: &str = "default";

fn text_dropdown<V: ShellReads + ShellActions>(main: &Entity<V>, key: SettingKey, options: Vec<(SharedString, SharedString)>) -> SettingField<SharedString> {
    let (get, set, k_get) = (main.clone(), main.clone(), key.clone());
    SettingField::dropdown(options, move |cx| SharedString::from(get.read(cx).setting_text(&k_get)), move |v, cx| set.update(cx, |m, cx| m.set_setting_text(&key, v.to_string(), cx)))
}

pub fn bots_page<V: ShellReads + ShellActions>(main: &Entity<V>, p: Pal, cx: &App) -> SettingPage {
    let m = main.read(cx);
    let i = m.i18n();
    let model = m.settings_bots();
    let mut out = Vec::with_capacity(model.builtin.len() + model.custom.len() + 1);

    let at_cap = model.custom.len() >= model.max;
    let (add_t, cap_t) = (i.t("set-bot-add"), i.ta("set-bot-cap", &[("n", (model.custom.len() as i64).into()), ("max", (model.max as i64).into())]));
    let (add_main, next_name) = (main.clone(), model.next_name.clone());
    out.push(SettingGroup::new().title(i.t("set-bots-title")).description(i.t("set-bots-hint")).item(SettingItem::render(move |_, _, _| {
        let (main, name) = (add_main.clone(), next_name.clone());
        h_flex()
            .gap(px(10.))
            .items_center()
            .child(div().debug_selector(|| "bot-add".into()).child(Button::new("bot-add").small().label(add_t.clone()).disabled(at_cap).on_click(move |_, _, cx| main.update(cx, |m, cx| m.settings_bot_add(name.clone(), cx)))))
            .child(div().text_size(px(12.)).text_color(p.subtle).child(cap_t.clone()))
    })));

    for b in &model.builtin {
        let text = format!("{}\n{}", b.about, b.cost);
        out.push(SettingGroup::new().title(b.title.clone()).item(SettingItem::render(move |_, _, _| div().text_sm().child(text.clone()))));
    }

    for (n, b) in model.custom.iter().enumerate() {
        let mut g = SettingGroup::new().title(b.title.clone());
        g = g.item(SettingItem::new(i.t("set-bot-name"), input(main, SettingKey::Bot(n, BotField::Name))).description(i.t("set-bot-name-hint")));
        g = g.item(SettingItem::new(i.t("set-bot-avatar"), input(main, SettingKey::Bot(n, BotField::Avatar))).description(i.t("set-bot-avatar-hint")));
        let engines = m.setting_options(&SettingKey::Bot(n, BotField::Engine));
        g = g.item(SettingItem::new(i.t("set-bot-engine"), text_dropdown(main, SettingKey::Bot(n, BotField::Engine), engines.into_iter().map(|(a, b)| (a.into(), b.into())).collect())));
        if b.has_engine {
            let accounts = std::iter::once((SharedString::from(DEFAULT), SharedString::from(i.t("set-bot-account-default")))).chain(b.accounts.iter().map(|(id, label)| (SharedString::from(id.clone()), SharedString::from(label.clone())))).collect();
            g = g.item(SettingItem::new(i.t("set-bot-account"), text_dropdown(main, SettingKey::Bot(n, BotField::Account), accounts)));
        }
        let cost = b.cost.clone();
        g = g.item(SettingItem::render(move |_, _, _| div().text_size(px(12.)).text_color(p.subtle).child(cost.clone())));
        g = g.item(SettingItem::new(i.t("set-bot-instructions"), input(main, SettingKey::Bot(n, BotField::Instructions))));
        let (tools_get, tools_set) = (main.clone(), main.clone());
        g = g.item(
            SettingItem::new(
                i.t("set-bot-board"),
                SettingField::switch(move |cx| tools_get.read(cx).setting_flag(&SettingKey::Bot(n, BotField::Board)), move |on, cx| tools_set.update(cx, |m, cx| m.set_setting_flag(&SettingKey::Bot(n, BotField::Board), on, cx))),
            )
            .description(i.t("set-bot-board-hint")),
        );
        let (del_main, del_t) = (main.clone(), i.t("set-bot-delete"));
        g = g.item(SettingItem::render(move |_, _, _| {
            let main = del_main.clone();
            Button::new(SharedString::from(format!("bot-del-{n}"))).small().label(del_t.clone()).on_click(move |_, _, cx| main.update(cx, |m, cx| m.settings_bot_delete(n, cx)))
        }));
        out.push(g);
    }
    SettingPage::new(i.t("set-bots-page")).icon(Icon::empty().path(ph!("chat-circle"))).groups(out)
}
