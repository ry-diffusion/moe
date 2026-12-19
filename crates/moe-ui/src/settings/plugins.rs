//! The Plugins page (card #698): a card per plugin with its switch and deduplicated capability pills, and the footer that opens the folder.

use std::collections::BTreeMap;

use gpui::component::ActiveTheme as _;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::setting::{SettingItem, SettingPage};
use gpui::component::switch::Switch;
use gpui::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui::{div, prelude::*, px, svg, App, ClipboardItem, Entity, FontWeight, SharedString};
use moe_core::ph;
use moe_i18n::I18n;

use super::{badge, PluginCard};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

fn plugin_icon(name: &str) -> &'static str {
    match name {
        "backboard" => ph!("columns"),
        "scm" => ph!("git-merge"),
        "stats-band" => ph!("list-checks"),
        _ => ph!("wrench"),
    }
}

/// Groups & deduplicates raw plugin permissions (e.g. `read:/a`, `read:/b`, `open:/App`, `open:/App`)
/// into concise capability buckets `(kind, icon, label, targets)` so cards stay clean and scannable.
pub fn group_permissions(perms: &[String], i: &I18n) -> Vec<(String, &'static str, String, Vec<String>)> {
    let mut order: Vec<String> = vec![];
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for raw in perms {
        let (kind, target) = raw.split_once(':').map_or((raw.as_str(), None), |(k, v)| (k, Some(v)));
        if !map.contains_key(kind) {
            order.push(kind.to_string());
        }
        let entry = map.entry(kind.to_string()).or_default();
        if let Some(t) = target
            && !entry.iter().any(|x| x == t)
        {
            entry.push(t.to_string());
        }
    }
    order
        .into_iter()
        .map(|kind| {
            let targets = map.remove(&kind).unwrap_or_default();
            let (ic, key) = match kind.as_str() {
                "ui" => (ph!("columns"), "set-perm-ui"),
                "board" => (ph!("list-checks"), "set-perm-board"),
                "copy" => (ph!("copy-simple"), "set-perm-copy"),
                "read" => (ph!("folder-simple"), "set-perm-read"),
                "mcp" => (ph!("tree-structure"), "set-perm-mcp"),
                "open" => (ph!("globe-simple"), "set-perm-open"),
                "exec" => (ph!("terminal-window"), "set-perm-exec"),
                _ => (ph!("shield"), ""),
            };
            let label = if key.is_empty() { kind.clone() } else { i.t(key) };
            (kind, ic, label, targets)
        })
        .collect()
}

fn card<V: ShellReads + ShellActions>(main: &Entity<V>, pl: &PluginCard, i: &I18n, p: Pal, mono: SharedString) -> SettingItem {
    let (main, pl) = (main.clone(), pl.clone());
    let (builtin_t, err_t) = (i.t("set-builtin"), i.t("set-plugin-error"));
    let grouped = group_permissions(&pl.permissions, i);
    SettingItem::render(move |_, _, _| {
        let (main, name, grouped, mono) = (main.clone(), pl.name.clone(), grouped.clone(), mono.clone());
        let on = pl.enabled;
        let ic_bg = if on { p.sel } else { p.fill };
        let ic_fg = if on { p.acc } else { p.subtle };
        v_flex()
            .w_full()
            .text_sm()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(if on { p.border } else { p.line })
            .bg(p.card)
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(12.))
                    .child(div().size(px(34.)).flex_none().rounded(px(9.)).bg(ic_bg).flex().items_center().justify_center().child(svg().path(plugin_icon(&pl.name)).size(px(18.)).text_color(ic_fg)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .gap(px(7.))
                                    .items_center()
                                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(pl.name.clone()))
                                    .child(div().font_family(mono.clone()).text_size(px(11.5)).text_color(p.subtle).child(format!("v{}", pl.version)))
                                    .when(pl.builtin, |d| d.child(badge(builtin_t.clone(), p.fill, p.muted))),
                            )
                            .child(div().text_size(px(13.)).line_height(px(19.)).text_color(p.muted).child(pl.description.clone())),
                    )
                    .child(div().pt(px(2.)).flex_none().child(Switch::new(SharedString::from(format!("plugin-{name}"))).checked(on).on_click(move |checked: &bool, _, cx| {
                        let checked = *checked;
                        main.update(cx, |m, cx| m.settings_plugin_enabled(&name, checked, cx));
                    }))),
            )
            .when(!grouped.is_empty(), |d| {
                let pl_name = pl.name.clone();
                d.child(h_flex().w_full().pl(px(46.)).gap(px(6.)).flex_wrap().children(grouped.into_iter().map(move |(kind, ic, label, targets)| {
                    let count = targets.len();
                    let text = if count > 1 {
                        format!("{label} · {count}")
                    } else if count == 1 {
                        let short = targets[0].rsplit(['/', '\\']).next().unwrap_or(&targets[0]);
                        format!("{label}: {short}")
                    } else {
                        label
                    };
                    let tip = (!targets.is_empty()).then(|| targets.join("\n"));
                    h_flex()
                        .id(SharedString::from(format!("perm-{pl_name}-{kind}")))
                        .gap(px(5.))
                        .items_center()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(p.line)
                        .bg(p.hover)
                        .text_size(px(11.5))
                        .text_color(p.muted)
                        .child(svg().path(ic).size(px(13.)).flex_none().text_color(p.subtle))
                        .child(text)
                        .when_some(tip, |el, t| el.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(t.clone()).build(window, cx)))
                })))
            })
            .when_some(pl.error.clone(), |d, e| {
                d.child(
                    h_flex()
                        .ml(px(46.))
                        .gap(px(6.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.red.opacity(0.3))
                        .bg(p.red.opacity(0.08))
                        .text_size(px(12.))
                        .text_color(p.red)
                        .child(svg().path(ph!("warning-circle")).size(px(14.)).flex_none().text_color(p.red))
                        .child(format!("{err_t}: {e}")),
                )
            })
    })
}

pub fn plugins_page<V: ShellReads + ShellActions>(main: &Entity<V>, p: Pal, cx: &App) -> SettingPage {
    let m = main.read(cx);
    let i = m.i18n();
    let mono = cx.theme().mono_font_family.clone();
    let mut group = super::group().description(i.t("set-plugins-hint"));
    for pl in &m.settings_plugins() {
        group = group.item(card(main, pl, i, p, mono.clone()));
    }
    let (open_t, copy_tip) = (i.t("set-open-plugins"), i.t("set-copy-cmd"));
    let main = main.clone();
    group = group.item(SettingItem::render(move |_, _, _| {
        let (main, mono, copy_tip) = (main.clone(), mono.clone(), copy_tip.clone());
        h_flex()
            .w_full()
            .text_sm()
            .pt(px(4.))
            .items_center()
            .justify_between()
            .gap(px(10.))
            .flex_wrap()
            .child(div().debug_selector(|| "open-plugins".into()).child(
                Button::new("open-plugins")
                    .small()
                    .outline()
                    .icon(Icon::empty().path(ph!("folder-simple")))
                    .label(open_t.clone())
                    .on_click(move |_, _, cx| main.update(cx, ShellActions::settings_open_plugins_dir)),
            ))
            .child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.card)
                    .child(div().font_family(mono).text_size(px(11.5)).text_color(p.muted).child("npx moe-plugin new <name>"))
                    .child(
                        Button::new("copy-plugin-cmd")
                            .ghost()
                            .xsmall()
                            .icon(Icon::empty().path(ph!("copy-simple")))
                            .tooltip(copy_tip)
                            .on_click(|_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string("npx moe-plugin new ".into()))),
                    ),
            )
    }));
    super::page(i.t("set-plugins")).icon(Icon::empty().path(ph!("wrench"))).group(group)
}

#[cfg(test)]
mod tests {
    use super::group_permissions;
    use moe_i18n::{I18n, Lang};

    #[test]
    fn group_permissions_deduplicates_and_preserves_order() {
        let perms = vec![
            "ui".into(),
            "read:~/a".into(),
            "read:~/b".into(),
            "open:/Applications/Backboard.app".into(),
            "open:/Applications/Backboard.app".into(),
            "open:~/git/backboard".into(),
        ];
        let grouped = group_permissions(&perms, &I18n::new(Lang::En));
        assert_eq!(grouped.len(), 3);
        assert_eq!((grouped[0].0.as_str(), grouped[0].3.len()), ("ui", 0));
        assert_eq!((grouped[1].0.as_str(), grouped[1].3.len()), ("read", 2));
        assert_eq!((grouped[2].0.as_str(), grouped[2].3.len()), ("open", 2));
    }
}
