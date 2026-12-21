//! The Moe section's two pages (card #698): General (look, language, keep awake, notifications) and Work (chat, flow; what is for the curious
//! is on the Advanced page since card #740, [`super::advanced`]). Every row reads a
//! [`SettingKey`] through [`ShellReads`] and writes it through [`ShellActions`].

use gpui::component::setting::{SettingField, SettingItem};
use gpui::component::Icon;
use gpui::{div, prelude::*, px, svg, AnyWindowHandle, App, Entity, SharedString};
use moe_core::ph;

use super::{switch_field, SettingKey};
use crate::chat_look::Style;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

/// The theme as three icon segments (system, light, dark) on the app's segmented switch (`kit::seg_track`/`seg_item`, card #740): the
/// one in use sits on the selected pill, the others stay neutral. The same three values the dropdown had.
fn appearance_segmented(p: Pal, now: String, labels: [String; 3], on_pick: impl Fn(&'static str, &mut App) + Clone + 'static) -> impl IntoElement {
    let modes = [("system", ph!("laptop")), ("light", ph!("sun")), ("dark", ph!("moon"))];
    crate::kit::seg_track("appearance", p).debug_selector(|| "appearance".into()).p(px(2.)).gap(px(2.)).children(modes.into_iter().zip(labels).map(|((mode, icon), label)| {
        let on = now == mode;
        let pick = on_pick.clone();
        crate::kit::seg_item(SharedString::from(format!("appearance-{mode}")), on, p)
            .debug_selector(move || format!("appearance-{mode}"))
            .w(px(36.))
            // The active one's icon carries a marker a test can find inside its segment.
            .child(div().when(on, |d| d.debug_selector(|| "appearance-active".into())).child(svg().path(icon).size(px(15.)).text_color(if on { p.text } else { p.muted })))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(label.clone()).build(window, cx))
            .on_click(move |_, _, cx| pick(mode, cx))
    }))
}

/// The chat's style as a segmented switch (card #756): one segment per [`Style`], the one in use on the pill. The same control as the
/// title bar's Chat | Code (`kit::seg_track`).
fn style_segmented(p: Pal, now: Style, labels: Vec<String>, on_pick: impl Fn(Style, &mut App) + Clone + 'static) -> impl IntoElement {
    crate::kit::seg_track("chat-style", p).debug_selector(|| "chat-style".into()).children(Style::ALL.into_iter().zip(labels).map(|(style, label)| {
        let pick = on_pick.clone();
        let code = style.code();
        crate::kit::seg_item(SharedString::from(format!("chat-style-{code}")), now == style, p)
            .debug_selector(move || format!("chat-style-{code}{}", if now == style { "-on" } else { "" }))
            .px(crate::theme::z(crate::scale::SP_3))
            .text_size(px(13.))
            .child(label)
            .on_click(move |_, _, cx| pick(style, cx))
    }))
}

fn options(v: Vec<(String, String)>) -> Vec<(SharedString, SharedString)> {
    v.into_iter().map(|(a, b)| (SharedString::from(a), SharedString::from(b))).collect()
}

/// A dropdown of `key`: its options now, its value read when drawn, a pick written to the shell (in the window for the keys that need it:
/// deferred, the dialog lives in that window, which is busy dispatching this click).
pub(crate) fn dropdown<V: ShellReads + ShellActions>(main: &Entity<V>, win: AnyWindowHandle, key: SettingKey, cx: &App) -> SettingField<SharedString> {
    let opts = options(main.read(cx).setting_options(&key));
    let (get, set) = (main.clone(), main.clone());
    let (k_get, k_set) = (key.clone(), key);
    SettingField::dropdown(
        opts,
        move |cx| SharedString::from(get.read(cx).setting_text(&k_get)),
        move |v, cx| {
            let (main, key, v) = (set.clone(), k_set.clone(), v.to_string());
            if key.needs_window() {
                cx.defer(move |cx| {
                    let _ = win.update(cx, |_, window, cx| main.update(cx, |m, cx| m.set_setting_text_in(&key, v, window, cx)));
                });
            } else {
                main.update(cx, |m, cx| m.set_setting_text(&key, v, cx));
            }
        },
    )
}

/// A switch of `key` (`name` is the debug selector's suffix).
pub(crate) fn flag<V: ShellReads + ShellActions>(main: &Entity<V>, name: &'static str, key: SettingKey) -> SettingField<SharedString> {
    let (get, set) = (main.clone(), main.clone());
    let k_get = key.clone();
    switch_field(name, move |cx| get.read(cx).setting_flag(&k_get), move |v, cx| set.update(cx, |m, cx| m.set_setting_flag(&key, v, cx)))
}

/// A text input of `key`.
pub(crate) fn input<V: ShellReads + ShellActions>(main: &Entity<V>, key: SettingKey) -> SettingField<SharedString> {
    let (get, set) = (main.clone(), main.clone());
    let k_get = key.clone();
    SettingField::input(move |cx| SharedString::from(get.read(cx).setting_text(&k_get)), move |v, cx| set.update(cx, |m, cx| m.set_setting_text(&key, v.to_string(), cx)))
}

pub fn general_page<V: ShellReads + ShellActions>(main: &Entity<V>, win: AnyWindowHandle, p: Pal, cx: &App) -> super::Page {
    let m = main.read(cx);
    let i = m.i18n();
    let about = m.settings_about();
    let appearance = SettingField::render({
        let (get, set) = (main.clone(), main.clone());
        let labels = [i.t("set-appearance-system"), i.t("set-appearance-light"), i.t("set-appearance-dark")];
        move |_, _, cx| {
            let (set, labels) = (set.clone(), labels.clone());
            let now = get.read(cx).setting_text(&SettingKey::Appearance);
            appearance_segmented(p, now, labels, move |v, cx| {
                // Deferred like the language: re-theme once this click is dispatched.
                let main = set.clone();
                cx.defer(move |cx| {
                    let _ = win.update(cx, |_, window, cx| main.update(cx, |m, cx| m.set_setting_text_in(&SettingKey::Appearance, v.to_string(), window, cx)));
                });
            })
        }
    });
    let style = SettingField::render({
        let (get, set) = (main.clone(), main.clone());
        let labels: Vec<String> = Style::ALL.iter().map(|s| i.t(&format!("set-chat-style-{}", s.code()))).collect();
        move |_, _, cx| {
            let set = set.clone();
            let now = Style::from_setting(Some(&get.read(cx).setting_text(&SettingKey::ChatStyle)));
            style_segmented(p, now, labels.clone(), move |style, cx| set.update(cx, |m, cx| m.set_setting_text(&SettingKey::ChatStyle, style.code().to_string(), cx)))
        }
    });
    super::page(i.t("set-general"))
        .icon(Icon::empty().path(ph!("gear-six")))
        .group(
            super::group()
                .title(i.t("set-grp-look"))
                .item(SettingItem::new(i.t("set-appearance"), appearance))
                .item(SettingItem::new(i.t("set-chat-style"), style).description(i.t("set-chat-style-hint")))
                .item(SettingItem::new(i.t("set-language"), dropdown(main, win, SettingKey::Language, cx)))
                // Card #771: off by default; it applies at once (the sidebar reads it on every frame).
                .item(SettingItem::new(i.t("set-group-column"), flag(main, "set-group-column", SettingKey::GroupColumn)).description(i.t("set-group-column-hint"))),
        )
        .group(
            super::group()
                .title(i.t("set-grp-system"))
                .item(SettingItem::new(i.t("set-keep-awake"), dropdown(main, win, SettingKey::KeepAwake, cx)).description(i.t("set-keep-awake-hint")))
                .item(SettingItem::new(i.t("set-notifications"), flag(main, "set-notifications", SettingKey::Notifications)).description(i.t("set-notifications-hint")))
                .item(SettingItem::new(i.t("set-progress-in-header"), flag(main, "set-progress-in-header", SettingKey::ProgressInHeader)).description(i.t("set-progress-in-header-hint")))
                .item(SettingItem::new(
                    i.t("set-about"),
                    SettingField::render(move |_, _, _| div().text_size(px(12.)).text_color(p.subtle).child(about.clone())),
                )),
        )
}

pub fn work_page<V: ShellReads + ShellActions>(main: &Entity<V>, win: AnyWindowHandle, cx: &App) -> super::Page {
    let m = main.read(cx);
    let i = m.i18n();
    super::page(i.t("set-work"))
        .icon(Icon::empty().path(ph!("list-checks")))
        .group(
            super::group()
                .title(i.t("set-grp-chat"))
                .item(SettingItem::new(i.t("set-thinking-display"), dropdown(main, win, SettingKey::ThinkingDisplay, cx)).description(i.t("set-thinking-display-hint")))
                .item(SettingItem::new(i.t("set-thinking"), flag(main, "set-thinking", SettingKey::Thinking)).description(i.t("set-thinking-hint")))
                // Card #855: off by default (the compact item); it applies at once (the composer reads it on every frame). Here, with
                // the chat's settings, and not in General: a row more there pushed its switches out of the panel's first screen.
                .item(SettingItem::new(i.t("set-tasks-full"), flag(main, "set-tasks-full", SettingKey::TasksFull)).description(i.t("set-tasks-full-hint"))),
        )
        .group(
            super::group()
                .title(i.t("set-grp-flow"))
                .item(SettingItem::new(i.t("set-orchestrator"), dropdown(main, win, SettingKey::Orchestrator, cx)).description(i.t("set-orchestrator-hint")))
                .item(SettingItem::new(i.t("set-auto-archive"), flag(main, "set-auto-archive", SettingKey::AutoArchive)).description(i.t("set-auto-archive-hint"))),
        )
}

pub(crate) use dropdown as dropdown_field;
