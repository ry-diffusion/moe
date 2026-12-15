use gpui::Context;
use moe_ui::plugin as ui;

use crate::app::Moe;
use crate::tiles::Pane;

pub use moe_ui::plugin::plugin_icon_path;

fn color(c: moe_plugins::wit_ui::Color) -> ui::Color {
    use moe_plugins::wit_ui::Color;
    match c {
        Color::Accent => ui::Color::Accent,
        Color::Red => ui::Color::Red,
        Color::Amber => ui::Color::Amber,
        Color::Green => ui::Color::Green,
        Color::Muted => ui::Color::Muted,
    }
}

fn badge(b: &moe_plugins::wit_ui::Badge) -> ui::Badge {
    ui::Badge { text: b.text.clone(), color: color(b.color) }
}

fn button(b: &moe_plugins::wit_ui::ViewButton) -> ui::ViewButton {
    use moe_plugins::wit_ui::ButtonStyle;
    ui::ViewButton {
        label: b.label.clone(),
        action: b.action.clone(),
        style: match b.style {
            ButtonStyle::Primary => ui::ButtonStyle::Primary,
            ButtonStyle::Secondary => ui::ButtonStyle::Secondary,
            ButtonStyle::Danger => ui::ButtonStyle::Danger,
            ButtonStyle::Ghost => ui::ButtonStyle::Ghost,
        },
        icon: b.icon.clone(),
        disabled: b.disabled,
    }
}

fn buttons(v: &[moe_plugins::wit_ui::ViewButton]) -> Vec<ui::ViewButton> {
    v.iter().map(button).collect()
}

fn block(b: &moe_plugins::wit_ui::Block) -> ui::Block {
    use moe_plugins::wit_ui::Block;
    match b {
        Block::Chips(v) => ui::Block::Chips(v.iter().map(|c| ui::Chip { label: c.label.clone(), on: c.on, action: c.action.clone() }).collect()),
        Block::Banner(x) => ui::Block::Banner(ui::Banner { title: x.title.clone(), detail: x.detail.clone(), color: color(x.color), buttons: buttons(&x.buttons) }),
        Block::Stats(v) => ui::Block::Stats(v.iter().map(|s| ui::Stat { label: s.label.clone(), value: s.value.clone(), sub: s.sub.clone(), color: s.color.map(color) }).collect()),
        Block::Actions(v) => ui::Block::Actions(buttons(v)),
        Block::Rows(v) => ui::Block::Rows(
            v.iter()
                .map(|r| ui::Row { title: r.title.clone(), subtitle: r.subtitle.clone(), meta: r.meta.clone(), badge: r.badge.as_ref().map(badge), dot: r.dot.map(color), selected: r.selected, action: r.action.clone(), actions: buttons(&r.actions) })
                .collect(),
        ),
        Block::Kvs(v) => ui::Block::Kvs(v.iter().map(|k| ui::Kv { key: k.key.clone(), value: k.value.clone(), mono: k.mono }).collect()),
        Block::Code(c) => ui::Block::Code(ui::CodeBlock { title: c.title.clone(), text: c.text.clone() }),
        Block::Text(t) => ui::Block::Text(t.clone()),
        Block::Empty(e) => ui::Block::Empty(ui::EmptyState { icon: e.icon.clone(), title: e.title.clone(), body: e.body.clone(), status: e.status.clone(), actions: buttons(&e.actions) }),
    }
}

/// What the plugin host holds for a view, as the pane draws it.
pub(crate) fn view_of(v: &moe_plugins::wit_ui::View) -> ui::View {
    ui::View {
        title: v.title.clone(),
        subtitle: v.subtitle.clone(),
        icon: v.icon.clone(),
        badge: v.badge.as_ref().map(badge),
        header_actions: buttons(&v.header_actions),
        sections: v.sections.iter().map(|s| ui::Section { title: s.title.clone(), meta: s.meta.clone(), blocks: s.blocks.iter().map(block).collect() }).collect(),
    }
}

impl Moe {
    pub fn show_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>) {
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        layout.plugin_view = Some((plugin, id));
        if !layout.shows(Pane::Plugin) {
            layout.toggle(Pane::Plugin, flex);
            *self.panels.opened.entry(Pane::Plugin).or_default() += 1;
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    pub fn toggle_plugin_view(&mut self, sid: u64, plugin: String, id: String, cx: &mut Context<Self>) {
        let views = self.plugin_views_snapshot();
        let already_active = self.shown_plugin_key(sid, &views).is_some_and(|(p, v)| p == plugin && v == id);
        if already_active {
            let flex = self.pane_flex;
            self.layout_mut(sid).toggle(Pane::Plugin, flex);
            self.save_layout(sid, true);
            cx.notify();
        } else {
            self.show_plugin_view(sid, plugin, id, cx);
        }
    }

    pub(crate) fn plugin_views_snapshot(&self) -> Vec<ui::PluginViewEntry> {
        self.with_plugin_shared(|sh| sh.views.iter().map(|(k, v)| (k.clone(), view_of(v))).collect())
    }

    pub(super) fn active_plugin_view<'a>(
        &self,
        sid: u64,
        views: &'a [ui::PluginViewEntry],
    ) -> Option<&'a ui::PluginViewEntry> {
        ui::active_plugin_view(self.layout_of(sid), views)
    }

    /// Key of the plugin view the toolbar and pane show right now: `None` while the plugin pane
    /// is closed. Resolved through `active_plugin_view`, so a stale `layout.plugin_view` (after a
    /// plugin reload) falls back to the first live view instead of matching nothing.
    pub(crate) fn shown_plugin_key(
        &self,
        sid: u64,
        views: &[ui::PluginViewEntry],
    ) -> Option<(String, String)> {
        if !self.layout_of(sid).is_some_and(|l| l.shows(Pane::Plugin)) {
            return None;
        }
        self.active_plugin_view(sid, views).map(|(k, _)| k.clone())
    }
}
