//! The plugin view pane (card #703): a plugin's dedicated side-pane UI (sections of chips, banners, stats, buttons, rows, key-values, code, text
//! and empty states), drawn from plain data. `plugin_view_panel` is `impl Ui`. The data model here mirrors the `view` record of the plugin
//! WIT (`wit/moe-plugin.wit`); the shell converts what the wasmtime host holds into it (`Moe::plugin_views_snapshot`), so this crate never
//! names `moe-plugins` and builds for wasm32, where the views come from the Host over the wire and the sandbox stays on the Host (ADR 0005).
//! A click only names `(plugin, action)` and goes out through [`ShellActions::plugin_action`]: what a plugin may then run is decided by the
//! plugin host's permissions (`exec:` prefixes approved by enabling the plugin, ADR 0010 and 0015), never by the pane.

use gpui::component::{h_flex, v_flex, ActiveTheme as _};
use gpui::{div, prelude::*, AnyElement, Context, FontWeight, Hsla, SharedString};
use moe_core::ph;

use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_4, SP_5, SP_6, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

const IC_SM: f32 = 14.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Accent,
    Red,
    Amber,
    Green,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub text: String,
    pub color: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewButton {
    pub label: String,
    pub action: String,
    pub style: ButtonStyle,
    pub icon: Option<String>,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    pub on: bool,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub title: String,
    pub subtitle: Option<String>,
    pub meta: Option<String>,
    pub badge: Option<Badge>,
    pub dot: Option<Color>,
    pub selected: bool,
    pub action: Option<String>,
    pub actions: Vec<ViewButton>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub label: String,
    pub value: String,
    pub sub: Option<String>,
    pub color: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub title: String,
    pub detail: Option<String>,
    pub color: Color,
    pub buttons: Vec<ViewButton>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kv {
    pub key: String,
    pub value: String,
    pub mono: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeBlock {
    pub title: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmptyState {
    pub icon: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub status: Option<String>,
    pub actions: Vec<ViewButton>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Chips(Vec<Chip>),
    Banner(Banner),
    Stats(Vec<Stat>),
    Actions(Vec<ViewButton>),
    Rows(Vec<Row>),
    Kvs(Vec<Kv>),
    Code(CodeBlock),
    Text(String),
    Empty(EmptyState),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: Option<String>,
    pub meta: Option<String>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: String,
    pub subtitle: Option<String>,
    /// Phosphor icon name (e.g. "globe-simple").
    pub icon: Option<String>,
    pub badge: Option<Badge>,
    pub header_actions: Vec<ViewButton>,
    pub sections: Vec<Section>,
}

/// A plugin's view with its key: `((plugin, view id), view)`.
pub type PluginViewEntry = ((String, String), View);

pub fn color_of(p: &Pal, c: Color) -> Hsla {
    match c {
        Color::Accent => p.acc,
        Color::Red => p.red,
        Color::Amber => p.amber,
        Color::Green => p.green,
        Color::Muted => p.subtle,
    }
}

/// The view the pane shows for `sid`: the one its layout asks for, else the first live one (a stale pick, after a plugin reload, falls back).
pub fn active_plugin_view<'a>(layout: Option<&crate::tiles::Layout>, views: &'a [PluginViewEntry]) -> Option<&'a PluginViewEntry> {
    let wanted = layout.and_then(|l| l.plugin_view.as_ref());
    wanted.and_then(|k| views.iter().find(|(vk, _)| vk == k)).or_else(|| views.first())
}

pub fn plugin_icon_path(name: Option<&str>) -> &'static str {
    match name.unwrap_or("lightning") {
        "arrow-clockwise" => ph!("arrow-clockwise"),
        "arrow-down" => ph!("arrow-down"),
        "arrow-up" => ph!("arrow-up"),
        "bookmark-simple" => ph!("bookmark-simple"),
        "chat-circle" => ph!("chat-circle"),
        "check-circle" => ph!("check-circle"),
        "check" => ph!("check"),
        "clock" => ph!("clock"),
        "columns" => ph!("columns"),
        "copy-simple" => ph!("copy-simple"),
        "database" => ph!("database"),
        "file-text" => ph!("file-text"),
        "folder-simple" => ph!("folder-simple"),
        "gear-six" => ph!("gear-six"),
        "git-branch" => ph!("git-branch"),
        "git-fork" => ph!("git-fork"),
        "git-merge" => ph!("git-merge"),
        "github-logo" => ph!("github-logo"),
        "gitlab-logo" => ph!("gitlab-logo"),
        "globe-simple" => ph!("globe-simple"),
        "house" => ph!("house"),
        "laptop" => ph!("laptop"),
        "list-checks" => ph!("list-checks"),
        "paper-plane-tilt" => ph!("paper-plane-tilt"),
        "pencil-simple" => ph!("pencil-simple"),
        "plus" => ph!("plus"),
        "shield" => ph!("shield"),
        "stop" => ph!("stop"),
        "terminal-window" => ph!("terminal-window"),
        "tree-structure" => ph!("tree-structure"),
        "warning-circle" => ph!("warning-circle"),
        "wrench" => ph!("wrench"),
        "x" => ph!("x"),
        _ => ph!("lightning"),
    }
}

pub fn plugin_badge(b: &Badge, p: &Pal) -> AnyElement {
    let c = color_of(p, b.color);
    div()
        .flex_none()
        .px(z(SP_2))
        .py(z(SP_1))
        .rounded_full()
        .bg(c.opacity(if p.dark { 0.16 } else { 0.12 }))
        .text_size(z(TXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c)
        .child(b.text.clone())
        .into_any_element()
}

/// A debug selector's closure for `key`.
fn selector(key: &str) -> impl Fn() -> String + 'static {
    let key = key.to_string();
    move || key.clone()
}

/// Centered spinner over a loading caption.
fn loading_block(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, p: &Pal) -> gpui::Div {
    v_flex()
        .items_center()
        .gap(z(SP_3))
        .child(crate::spinner::ispinner(id, 22., p.muted))
        .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(label.into()))
}

fn plugin_view_btn<V: ShellActions>(
    plugin: &str,
    id: String,
    bt: &ViewButton,
    compact: bool,
    p: &Pal,
    cx: &mut Context<V>,
) -> AnyElement {
    let p = *p;
    let pl = plugin.to_string();
    let act = bt.action.clone();
    let disabled = bt.disabled;
    let (bg, hover_bg, fg, border) = match bt.style {
        ButtonStyle::Primary => (
            p.acc,
            p.acc.opacity(0.88),
            p.on_acc(),
            p.acc,
        ),
        ButtonStyle::Danger => (
            p.red.opacity(if p.dark { 0.16 } else { 0.11 }),
            p.red.opacity(if p.dark { 0.25 } else { 0.18 }),
            p.red,
            p.red.opacity(0.35),
        ),
        ButtonStyle::Secondary => (p.chrome, p.hover, p.text, p.border),
        ButtonStyle::Ghost => (gpui::transparent_black(), p.hover, p.muted, gpui::transparent_black()),
    };
    let sel_id = id.clone();
    let mut el = h_flex()
        .id(SharedString::from(id))
        .debug_selector(move || sel_id.clone())
        .flex_none()
        .h(z(if compact { SP_5 } else { GLYPH_LG }))
        .px(z(if compact { SP_2 } else { SP_3 }))
        .gap(z(SP_1))
        .items_center()
        .rounded(z(RAD_SM))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(z(TXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| d.cursor_pointer().hover(move |st| st.bg(hover_bg)))
        .when_some(bt.icon.as_deref(), |d, ic| {
            d.child(crate::kit::icon(plugin_icon_path(Some(ic)), if compact { 12. } else { IC_SM }, fg))
        })
        .child(bt.label.clone());

    if !disabled {
        el = el.on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.plugin_action(&pl, act.clone());
        }));
    }
    el.into_any_element()
}

impl Ui {
    pub fn plugin_view_panel<V: ShellActions + ShellReads>(shell: &V, sid: u64, plugin_views: &[PluginViewEntry], p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let mono = cx.theme().mono_font_family.clone();
        let Some(((plugin, view_id), view)) = active_plugin_view(shell.layout_of(sid), plugin_views) else {
            let busy = shell.plugins_busy();
            return div()
                .id("plugin-view-empty")
                .debug_selector(|| "plugin-view-empty".into())
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(z(SP_5))
                .child(if busy {
                    loading_block("plugin-view-loading", shell.i18n().t("panel-plugin-loading"), &p)
                } else {
                    v_flex()
                        .items_center()
                        .gap(z(SP_2))
                        .child(crate::kit::icon(ph!("lightning"), 26., p.subtle))
                        .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(shell.i18n().t("panel-plugin-empty")))
                })
                .into_any_element();
        };

        let is_busy = shell.plugin_is_busy(plugin);
        let mut body = v_flex().w_full().min_w_0().p(z(SP_3)).gap(z(SP_4));

        if is_busy && view.sections.is_empty() {
            return div()
                .id(SharedString::from(format!("pv-loading-{plugin}-{view_id}")))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(z(SP_5))
                .child(loading_block(SharedString::from(format!("pv-sp-{plugin}-{view_id}")), shell.i18n().t("panel-plugin-loading"), &p))
                .into_any_element();
        }

        if is_busy {
            body = body.child(
                h_flex()
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded(z(RAD_SM))
                    .bg(p.fill)
                    .child(crate::spinner::ispinner(SharedString::from(format!("pv-busy-{plugin}-{view_id}")), 13., p.muted))
                    .child(div().text_size(z(TXT_SM)).text_color(p.muted).child(shell.i18n().t("panel-plugin-updating"))),
            );
        }

        if let Some(sub) = &view.subtitle {
            body = body.child(
                div()
                    .px(z(SP_1))
                    .text_size(z(TXT_SM))
                    .text_color(p.subtle)
                    .child(sub.clone()),
            );
        }

        for (si, section) in view.sections.iter().enumerate() {
            let mut sec_el = v_flex().w_full().min_w_0().gap(z(SP_2));
            if section.title.is_some() || section.meta.is_some() {
                sec_el = sec_el.child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .px(z(SP_1))
                        .gap(z(SP_2))
                        .items_center()
                        .when_some(section.title.clone(), |d, t| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(z(TXT_SM))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.subtle)
                                    .child(t),
                            )
                        })
                        .when_some(section.meta.clone(), |d, m| {
                            d.child(
                                div()
                                    .flex_none()
                                    .font_family(mono.clone())
                                    .text_size(z(TXT_SM))
                                    .text_color(p.subtle)
                                    .child(m),
                            )
                        }),
                );
            }

            for (bi, block) in section.blocks.iter().enumerate() {
                let bkey = format!("pv-{plugin}-{view_id}-s{si}-b{bi}");
                sec_el = sec_el.child(Self::plugin_view_block(plugin, &bkey, block, &p, &mono, cx));
            }
            body = body.child(sec_el);
        }

        div()
            .id(SharedString::from(format!("plugin-view-{plugin}-{view_id}")))
            .debug_selector({
                let k = format!("plugin-view-{plugin}-{view_id}");
                move || k.clone()
            })
            .size_full()
            .min_w_0()
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }

    fn plugin_view_block<V: ShellActions>(
        plugin: &str,
        bkey: &str,
        block: &Block,
        p: &Pal,
        mono: &SharedString,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let p = *p;
        match block {
            Block::Chips(chips) => h_flex()
                .debug_selector(selector(bkey))
                .flex_wrap()
                .gap(z(SP_2))
                .children(chips.iter().enumerate().map(|(ci, ch)| {
                    let pl = plugin.to_string();
                    let act = ch.action.clone();
                    let on = ch.on;
                    div()
                        .id(SharedString::from(format!("{bkey}-ch{ci}")))
                        .debug_selector(selector(&format!("{bkey}-ch{ci}")))
                        .px(z(SP_3))
                        .py(z(SP_1))
                        .rounded(z(RAD_SM))
                        .border_1()
                        .cursor_pointer()
                        .text_size(z(TXT_SM))
                        .font_weight(if on { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                        .when(on, |d| d.bg(p.sel).border_color(p.acc.opacity(0.45)).text_color(p.acc))
                        .when(!on, |d| {
                            d.bg(p.chrome)
                                .border_color(p.line)
                                .text_color(p.muted)
                                .hover(move |st| st.bg(p.hover).text_color(p.text))
                        })
                        .child(ch.label.clone())
                        .on_click(cx.listener(move |this, _, _, _| this.plugin_action(&pl, act.clone())))
                }))
                .into_any_element(),

            Block::Banner(bn) => {
                let c = color_of(&p, bn.color);
                v_flex()
                    .debug_selector(selector(bkey))
                    .w_full()
                    .min_w_0()
                    .p(z(SP_3))
                    .gap(z(SP_2))
                    .rounded(z(RAD_MD))
                    .bg(c.opacity(if p.dark { 0.11 } else { 0.08 }))
                    .border_1()
                    .border_color(c.opacity(if p.dark { 0.34 } else { 0.28 }))
                    .child(
                        h_flex()
                            .items_start()
                            .gap(z(SP_2))
                            .child(div().mt(z(SP_1)).size(z(SP_2)).flex_none().rounded_full().bg(c))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(z(SP_1))
                                    .child(
                                        div()
                                            .text_size(z(TXT_MD))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.text)
                                            .child(bn.title.clone()),
                                    )
                                    .when_some(bn.detail.clone(), |d, det| {
                                        d.child(div().text_size(z(TXT_SM)).text_color(p.muted).child(det))
                                    }),
                            ),
                    )
                    .when(!bn.buttons.is_empty(), |d| {
                        d.child(
                            h_flex()
                                .flex_wrap()
                                .gap(z(SP_2))
                                .pl(z(SP_4))
                                .children(bn.buttons.iter().enumerate().map(|(bi, bt)| {
                                    plugin_view_btn(plugin, format!("{bkey}-bb{bi}"), bt, false, &p, cx)
                                })),
                        )
                    })
                    .into_any_element()
            }

            Block::Stats(stats) => {
                let mut grid = v_flex().debug_selector(selector(bkey)).w_full().min_w_0().gap(z(SP_2));
                for pair in stats.chunks(2) {
                    let mut row = h_flex().w_full().min_w_0().gap(z(SP_2));
                    for st in pair {
                        let val_color = st.color.map_or(p.text, |c| color_of(&p, c));
                        row = row.child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .px(z(SP_3))
                                .py(z(SP_2))
                                .gap(z(SP_1))
                                .rounded(z(RAD_MD))
                                .bg(p.chrome)
                                .border_1()
                                .border_color(p.line)
                                .child(
                                    div()
                                        .text_size(z(TXT_SM))
                                        .text_color(p.subtle)
                                        .truncate()
                                        .child(st.label.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(z(TXT_MD))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(val_color)
                                        .truncate()
                                        .child(st.value.clone()),
                                )
                                .when_some(st.sub.clone(), |d, sub| {
                                    d.child(div().text_size(z(TXT_SM)).text_color(p.muted).truncate().child(sub))
                                }),
                        );
                    }
                    grid = grid.child(row);
                }
                grid.into_any_element()
            }

            Block::Actions(buttons) => h_flex()
                .debug_selector(selector(bkey))
                .flex_wrap()
                .gap(z(SP_2))
                .children(buttons.iter().enumerate().map(|(bi, bt)| {
                    plugin_view_btn(plugin, format!("{bkey}-ab{bi}"), bt, false, &p, cx)
                }))
                .into_any_element(),

            Block::Rows(rows) => v_flex()
                .debug_selector(selector(bkey))
                .w_full()
                .min_w_0()
                .gap(z(SP_1))
                .children(rows.iter().enumerate().map(|(ri, r)| {
                    let pl = plugin.to_string();
                    let act = r.action.clone();
                    let clickable = act.is_some();
                    let sel = r.selected;
                    let mut card = h_flex()
                        .id(SharedString::from(format!("{bkey}-r{ri}")))
                        .debug_selector(selector(&format!("{bkey}-r{ri}")))
                        .w_full()
                        .min_w_0()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .gap(z(SP_2))
                        .items_center()
                        .rounded(z(RAD_MD))
                        .border_1()
                        .when(sel, |d| d.bg(p.sel).border_color(p.acc.opacity(0.45)))
                        .when(!sel, |d| d.bg(p.chrome).border_color(p.line))
                        .when(clickable, |d| {
                            d.cursor_pointer().when(!sel, |d| d.hover(move |st| st.bg(p.hover).border_color(p.border)))
                        })
                        .when_some(r.dot, |d, c| {
                            d.child(div().size(z(SP_2)).flex_none().rounded_full().bg(color_of(&p, c)))
                        })
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(z(SP_1))
                                .child(
                                    div()
                                        .text_size(z(TXT_MD))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.text)
                                        .truncate()
                                        .child(r.title.clone()),
                                )
                                .when_some(r.subtitle.clone(), |d, sub| {
                                    d.child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_size(z(TXT_SM))
                                            .text_color(p.muted)
                                            .truncate()
                                            .child(sub),
                                    )
                                }),
                        )
                        .when_some(r.meta.clone(), |d, m| {
                            d.child(
                                div()
                                    .flex_none()
                                    .font_family(mono.clone())
                                    .text_size(z(TXT_SM))
                                    .text_color(p.subtle)
                                    .child(m),
                            )
                        })
                        .when_some(r.badge.as_ref(), |d, b| d.child(plugin_badge(b, &p)))
                        .when(!r.actions.is_empty(), |d| {
                            d.child(
                                h_flex()
                                    .flex_none()
                                    .gap(z(SP_1))
                                    .children(r.actions.iter().enumerate().map(|(ai, bt)| {
                                        plugin_view_btn(plugin, format!("{bkey}-r{ri}-a{ai}"), bt, true, &p, cx)
                                    })),
                            )
                        });
                    if let Some(a) = act {
                        card = card.on_click(cx.listener(move |this, _, _, _| this.plugin_action(&pl, a.clone())));
                    }
                    card
                }))
                .into_any_element(),

            Block::Kvs(kvs) => v_flex()
                .debug_selector(selector(bkey))
                .w_full()
                .min_w_0()
                .rounded(z(RAD_MD))
                .bg(p.chrome)
                .border_1()
                .border_color(p.line)
                .overflow_hidden()
                .children(kvs.iter().enumerate().map(|(ki, kv)| {
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .gap(z(SP_3))
                        .items_center()
                        .when(ki > 0, |d| d.border_t_1().border_color(p.line))
                        .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(kv.key.clone()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_right()
                                .truncate()
                                .text_size(z(TXT_SM))
                                .text_color(p.text)
                                .when(kv.mono, |d| d.font_family(mono.clone()))
                                .child(kv.value.clone()),
                        )
                }))
                .into_any_element(),

            Block::Code(cb) => v_flex()
                .debug_selector(selector(bkey))
                .w_full()
                .min_w_0()
                .rounded(z(RAD_MD))
                .bg(p.code_bg)
                .border_1()
                .border_color(p.line)
                .overflow_hidden()
                .when_some(cb.title.clone(), |d, t| {
                    d.child(
                        div()
                            .px(z(SP_3))
                            .py(z(SP_1))
                            .border_b_1()
                            .border_color(p.line)
                            .text_size(z(TXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.subtle)
                            .child(t),
                    )
                })
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .gap(z(SP_1))
                        .font_family(mono.clone())
                        .text_size(z(TXT_SM))
                        .text_color(p.text)
                        .children(cb.text.lines().map(|line| {
                            let color = if line.starts_with("retagged") || line.starts_with('+') {
                                p.green
                            } else if line.starts_with("changed") || line.starts_with('~') {
                                p.amber
                            } else if line.starts_with("removed") || line.starts_with('-') {
                                p.red
                            } else {
                                p.text
                            };
                            div().w_full().min_w_0().text_color(color).child(line.to_string())
                        })),
                )
                .into_any_element(),

            Block::Text(t) => div()
                .debug_selector(selector(bkey))
                .w_full()
                .min_w_0()
                .px(z(SP_1))
                .text_size(z(TXT_MD))
                .text_color(p.muted)
                .child(t.clone())
                .into_any_element(),

            Block::Empty(em) => v_flex()
                .debug_selector(selector(bkey))
                .w_full()
                .py(z(SP_6))
                .px(z(SP_4))
                .items_center()
                .justify_center()
                .gap(z(SP_2))
                .when_some(em.icon.as_deref(), |d, ic| {
                    d.child(crate::kit::icon(plugin_icon_path(Some(ic)), 28., p.subtle))
                })
                .child(
                    div()
                        .text_size(z(TXT_BASE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .text_center()
                        .child(em.title.clone()),
                )
                .when_some(em.body.clone(), |d, b| {
                    d.child(
                        div()
                            .max_w(z(280.))
                            .text_size(z(TXT_MD))
                            .text_color(p.muted)
                            .text_center()
                            .child(b),
                    )
                })
                .when_some(em.status.clone(), |d, st| {
                    d.child(
                        h_flex()
                            .mt(z(SP_1))
                            .gap(z(SP_2))
                            .items_center()
                            .child(div().size(z(SP_2)).rounded_full().bg(p.subtle))
                            .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(st)),
                    )
                })
                .when(!em.actions.is_empty(), |d| {
                    d.child(
                        h_flex()
                            .mt(z(SP_2))
                            .flex_wrap()
                            .justify_center()
                            .gap(z(SP_2))
                            .children(em.actions.iter().enumerate().map(|(ai, bt)| {
                                plugin_view_btn(plugin, format!("{bkey}-ea{ai}"), bt, false, &p, cx)
                            })),
                    )
                })
                .into_any_element(),
        }
    }
}
