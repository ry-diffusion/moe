//! The Engines page (card #698): which engine and model each role uses, what to do at a usage limit, the project notices, the signature in
//! commits and PRs, and the status of each CLI with its accounts. The CLIs and accounts are read off the UI thread by the shell
//! ([`ShellReads::settings_cli`]); a device without them draws that group disabled, with a warning.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui::component::{h_flex, Icon, Sizable as _};
use gpui::{div, prelude::*, px, AnyWindowHandle, App, Entity, SharedString};
use moe_core::ph;

use super::general::{dropdown_field, input};
use super::{badge, native_only_item, SettingKey};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

fn project_name(proj: &std::path::Path) -> String {
    proj.file_name().map_or_else(|| proj.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn roles_group<V: ShellReads + ShellActions>(main: &Entity<V>, win: AnyWindowHandle, cx: &App) -> SettingGroup {
    let m = main.read(cx);
    let i = m.i18n();
    let mut g = SettingGroup::new()
        .title(i.t("set-role-engines"))
        .description(i.t("set-role-engines-hint"))
        .item(SettingItem::new(i.t("set-default-engine"), dropdown_field(main, win, SettingKey::DefaultEngine, cx)).description(i.t("set-default-engine-hint")))
        .item(SettingItem::new(i.t("orch-agent"), dropdown_field(main, win, SettingKey::OrchAgent, cx)))
        .item(SettingItem::new(format!("{} · {}", i.t("orch-agent"), i.t("pick-model")), dropdown_field(main, win, SettingKey::OrchModel, cx)))
        .item(SettingItem::new(i.t("orch-workers"), dropdown_field(main, win, SettingKey::WorkerAgent, cx)));
    if m.settings_worker_model_shown() {
        g = g.item(SettingItem::new(format!("{} · {}", i.t("orch-workers"), i.t("pick-model")), dropdown_field(main, win, SettingKey::WorkerModel, cx)));
    }
    g
}

fn notices_group<V: ShellReads + ShellActions>(main: &Entity<V>, cx: &App) -> SettingGroup {
    let m = main.read(cx);
    let i = m.i18n();
    // Per project: batch routine [moe] notices into a digest (on) or wake the orchestrator for each (off).
    let mut g = SettingGroup::new().title(i.t("set-notices")).description(i.t("set-notices-hint"));
    for proj in m.settings_notice_projects() {
        let key = SettingKey::Notices(proj.clone());
        let (get, set, k_get) = (main.clone(), main.clone(), key.clone());
        g = g.item(SettingItem::new(
            project_name(&proj),
            SettingField::switch(move |cx| get.read(cx).setting_flag(&k_get), move |v, cx| set.update(cx, |m, cx| m.set_setting_flag(&key, v, cx))),
        ));
    }
    g
}

fn signature_group<V: ShellReads + ShellActions>(main: &Entity<V>, win: AnyWindowHandle, cx: &App) -> SettingGroup {
    let m = main.read(cx);
    let i = m.i18n();
    let mut g = SettingGroup::new().title(i.t("set-sign-title")).description(i.t("set-sign-hint"));
    g = g.item(SettingItem::new(i.t("set-sign-mode"), dropdown_field(main, win, SettingKey::SignMode(None), cx)));
    g = g.item(SettingItem::new(i.t("set-sign-commit"), input(main, SettingKey::SignCommit)).description(i.t("set-sign-commit-hint")));
    g = g.item(SettingItem::new(i.t("set-sign-pr"), input(main, SettingKey::SignPr)).description(i.t("set-sign-pr-hint")));
    // Said in the UI because it is true: only some engines have a control.
    if m.settings_signature_limited() {
        g = g.item(SettingItem::render({
            let text = SharedString::from(i.t("set-sign-limit"));
            move |_, _, _| div().text_sm().child(text.clone())
        }));
    }
    for proj in m.settings_projects() {
        let title = i.ta("set-sign-project", &[("project", project_name(&proj).into())]);
        g = g.item(SettingItem::new(title, dropdown_field(main, win, SettingKey::SignMode(Some(proj)), cx)));
    }
    g
}

fn cli_group<V: ShellReads + ShellActions>(main: &Entity<V>, p: Pal, cx: &App) -> SettingGroup {
    use gpui::component::ActiveTheme as _;
    let m = main.read(cx);
    let i = m.i18n();
    let mut g = SettingGroup::new().title(i.t("set-cli-status")).description(i.t("set-agents-hint"));
    if !m.settings_native() {
        return g.item(native_only_item(i.t("set-cli-status"), i.t("set-agents-hint"), i.t("set-native-only"), p));
    }
    let probe = m.settings_cli();
    let mono = cx.theme().mono_font_family.clone();
    let (found_t, missing_t, no_acc_t, add_acc_t, signin_t, remove_t) =
        (i.t("set-cli-found"), i.t("set-cli-missing"), i.t("set-account-none"), i.t("set-account-add"), i.t("set-account-signin"), i.t("set-account-remove"));
    for row in &probe.rows {
        let loaded = probe.loaded;
        let (path, code, name) = (row.path.clone(), row.code.clone(), row.name.clone());
        let (ft, mt, add_t, mono_cli) = (found_t.clone(), missing_t.clone(), add_acc_t.clone(), mono.clone());
        let supports = row.supports_profiles;
        let desc = match (loaded, &row.path, &row.account) {
            (false, _, _) => "…".to_string(),
            (true, Some(_), Some(acc)) => acc.clone(),
            (true, Some(_), None) => no_acc_t.clone(),
            (true, None, _) => String::new(),
        };
        let add_main = main.clone();
        let item = SettingItem::new(
            name,
            SettingField::render(move |_, _, _| {
                let ok = path.is_some();
                let (main, code) = (add_main.clone(), code.clone());
                h_flex()
                    .debug_selector({
                        let code = code.clone();
                        move || format!("cli-{code}")
                    })
                    .gap(px(8.))
                    .items_center()
                    .when_some(path.clone(), |d, bp| d.child(div().font_family(mono_cli.clone()).text_size(px(12.)).text_color(p.subtle).child(bp)))
                    .child({
                        let (label, bg, fg) = if !loaded {
                            (SharedString::from("…"), p.fill, p.subtle)
                        } else if ok {
                            (SharedString::from(ft.clone()), p.green.opacity(if p.dark { 0.16 } else { 0.12 }), p.green)
                        } else {
                            (SharedString::from(mt.clone()), p.fill, p.subtle)
                        };
                        badge(label, bg, fg)
                    })
                    .when(loaded && ok && supports, |d| {
                        let id = SharedString::from(format!("add-acc-{code}"));
                        d.child(Button::new(id).ghost().xsmall().label(add_t.clone()).on_click(move |_, _, cx| main.update(cx, |m, cx| m.settings_add_profile(&code, cx))))
                    })
            }),
        );
        g = g.item(if desc.is_empty() { item } else { item.description(desc) });

        for prof in &row.profiles {
            let acc = if loaded { prof.account.clone().unwrap_or_else(|| no_acc_t.clone()) } else { "…".to_string() };
            let (id, si_t, rm_t) = (prof.id.clone(), signin_t.clone(), remove_t.clone());
            let main = main.clone();
            g = g.item(
                SettingItem::new(
                    format!("{} · {}", row.name, prof.label),
                    SettingField::render(move |_, _, _| {
                        let (pid, sign_main, rm_main, sign_id, rm_id) = (id.clone(), main.clone(), main.clone(), id.clone(), id.clone());
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(Button::new(SharedString::from(format!("signin-{pid}"))).ghost().xsmall().label(si_t.clone()).on_click(move |_, _, cx| {
                                sign_main.update(cx, |m, _| m.settings_sign_in(&sign_id));
                            }))
                            .child(Button::new(SharedString::from(format!("rm-prof-{pid}"))).ghost().xsmall().label(rm_t.clone()).on_click(move |_, _, cx| {
                                rm_main.update(cx, |m, cx| m.settings_remove_profile(&rm_id, cx));
                            }))
                    }),
                )
                .description(acc),
            );
        }
    }
    g
}

pub fn engines_page<V: ShellReads + ShellActions>(main: &Entity<V>, win: AnyWindowHandle, p: Pal, cx: &App) -> SettingPage {
    let m = main.read(cx);
    let i = m.i18n();
    let limit = SettingGroup::new()
        .title(i.t("set-limit-title"))
        .item(SettingItem::new(i.t("set-limit-mode"), dropdown_field(main, win, SettingKey::LimitMode, cx)).description(i.t("set-limit-hint")));
    SettingPage::new(i.t("set-engines"))
        .icon(Icon::empty().path(ph!("terminal-window")))
        .groups(vec![roles_group(main, win, cx), limit, notices_group(main, cx), signature_group(main, win, cx), cli_group(main, p, cx)])
}
