//! The Advanced page (card #740): the switches most people never touch, out of the everyday pages. The keys are the ones they always had
//! ([`SettingKey`]); only their place and their words changed.

use gpui::component::setting::{SettingItem, SettingPage};
use gpui::component::Icon;
use gpui::{App, Entity};
use moe_core::ph;

use super::general::flag;
use super::SettingKey;
use crate::shell::{ShellActions, ShellReads};

pub fn advanced_page<V: ShellReads + ShellActions>(main: &Entity<V>, cx: &App) -> SettingPage {
    let i = main.read(cx).i18n();
    let tools = super::group()
        .title(i.t("set-grp-tools"))
        .item(SettingItem::new(i.t("set-blast-radius"), flag(main, "set-blast-radius", SettingKey::BlastRadius)).description(i.t("set-blast-radius-hint")))
        .item(SettingItem::new(i.t("set-figcraft"), flag(main, "set-figcraft", SettingKey::Figcraft)).description(i.t("set-figcraft-hint")))
        .item(SettingItem::new(i.t("set-run-task"), flag(main, "set-run-task", SettingKey::RunTask)).description(i.t("set-run-task-hint")));
    let recovery = super::group()
        .title(i.t("set-grp-recovery"))
        .item(SettingItem::new(i.t("set-auto-continue"), flag(main, "set-auto-continue", SettingKey::AutoContinue)).description(i.t("set-auto-continue-hint")))
        .item(SettingItem::new(i.t("set-io-warning"), flag(main, "set-io-warning", SettingKey::IoWarning)).description(i.t("set-io-warning-hint")));
    super::page(i.t("set-advanced")).icon(Icon::empty().path(ph!("code"))).groups([tools, recovery, super::engines::notices_group(main, cx)])
}
