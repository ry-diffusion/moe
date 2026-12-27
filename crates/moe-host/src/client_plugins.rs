//! What plugins draw, for a client, and the presses that go back (card MOE-1105, ADR 0005 and 0015). A press must be of something on the screen
//! now, so a client can only do what a click could.

use std::sync::PoisonError;

use moe_plugins::{Shared, wit_ui as wit};
use moe_proto::{Command, ErrorCode, PluginActed, PluginBadge, PluginBand, PluginBlock, PluginButton, PluginButtonStyle, PluginChip, PluginColor, PluginEffect, PluginFact, PluginItem, PluginNotice, PluginPanel, PluginRow, PluginSection, PluginStat, PluginUi, PluginView, PluginViewInfo, ProtoError, Reason, Reply};
use serde_json::Value;

use crate::actor::HostHandle;
use crate::client_board::on;
use crate::client_write::{Answer, refuse};
use crate::plugin_glue::wit_session;

/// The text of a screen and its rows, inside a frame of the connection (ADR 0104).
const TEXT_MAX: usize = 384 * 1024;
const ROWS_MAX: usize = 1_000;

pub(crate) async fn plugin_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::GetPluginUi { session_id } => {
            on(h, move |h| {
                let sid = session_id.map(|k| h.sid(&k)).transpose()?;
                let agent_band = sid.and_then(|id| h.session(id)).and_then(|s| s.t.above_prompt.as_deref()).map(Value::to_string);
                // Only a window on this computer asks (`policy.rs`), so what it asks about is what the person has open.
                // shortcut: two windows on two conversations tell each in turn; keep one per client when Moe has more than one window.
                if sid.is_some() && sid != h.plugin_focus {
                    h.plugin_focus = sid;
                    if let Some(s) = sid.and_then(|id| h.session(id)) {
                        h.plugins.emit(moe_plugins::wit::Event::Focus(wit_session(s)));
                    }
                }
                let sh = h.plugins.shared.lock().unwrap_or_else(PoisonError::into_inner);
                let mut busy: Vec<String> = sh.busy.iter().cloned().collect();
                busy.sort();
                Ok(PluginUi {
                    revision: sh.version,
                    bands: sh.bands.iter().filter(|((_, id), _)| is_of(id, sid)).map(|((p, id), b)| band(p, id, b)).collect(),
                    panels: sh.panels.iter().map(|((p, id), x)| panel(p, id, x)).collect(),
                    views: sh.views.iter().map(|((p, id), v)| info(p, id, v)).collect(),
                    busy,
                    icons: sh.plugins.iter().filter(|m| m.enabled).filter_map(|m| Some((m.name.clone(), m.icon.clone()?))).collect(),
                    agent_band,
                }
                .into())
            })
            .await
        }
        Command::GetPluginView { plugin, id } => {
            on(h, move |h| {
                let sh = h.plugins.shared.lock().unwrap_or_else(PoisonError::into_inner);
                let key = (plugin, id);
                let v = sh.views.get(&key).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ViewNotFound, "no plugin draws this screen"))?;
                let mut left = Left { text: TEXT_MAX, rows: ROWS_MAX, cut: false };
                let sections = v.sections.iter().map(|s| PluginSection { title: s.title.clone(), meta: s.meta.clone(), blocks: s.blocks.iter().map(|b| block(b, &mut left)).collect() }).collect();
                Ok(PluginView { info: info(&key.0, &key.1, v), subtitle: v.subtitle.clone(), header_actions: buttons(&v.header_actions), sections, truncated: left.cut }.into())
            })
            .await
        }
        Command::RunPluginAction { session_id, plugin, action } => {
            let end = on(h, move |h| {
                let sid = session_id.map(|k| h.sid(&k)).transpose()?;
                {
                    let sh = h.plugins.shared.lock().unwrap_or_else(PoisonError::into_inner);
                    if !sh.plugins.iter().any(|m| m.name == plugin && m.enabled && m.error.is_none()) {
                        return Err(stopped());
                    }
                    if !drawn(&sh, &plugin, sid).contains(&action) {
                        return Err(gone());
                    }
                }
                tracing::info!(plugin, action, "a client pressed what a plugin drew");
                Ok(h.plugins.ask_action(&plugin, action, sid.and_then(|id| h.session(id)).map(wit_session)))
            })
            .await?;
            // The plugin's own budget ends it.
            let asked = smol::unblock(move || end.recv()).await.ok().flatten().ok_or_else(stopped)?;
            let effect = |c| match c {
                moe_plugins::Command::Copy(text) => Some(PluginEffect::Copy { text }),
                moe_plugins::Command::Open(target) => Some(PluginEffect::Open { target }),
                moe_plugins::Command::OpenView { plugin, id } => Some(PluginEffect::ShowView { plugin, id }),
                // The Host sends it (card #562).
                moe_plugins::Command::Send { .. } => None,
            };
            Ok(PluginActed { effects: asked.into_iter().filter_map(effect).collect() }.into())
        }
        Command::PressAgentBand { session_id, plugin, handle } => {
            on(h, move |h| {
                let sid = h.sid(&session_id)?;
                let s = h.session(sid).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session"))?;
                if !s.t.above_prompt.as_deref().is_some_and(|tree| has_press(tree, &plugin, handle)) {
                    return Err(gone());
                }
                if s.press_agent_band(&plugin, handle) { Ok(Reply::Ack) } else { Err(refuse(ErrorCode::Conflict, Reason::AgentStopped, "the agent is not running")) }
            })
            .await
        }
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a plugin command", other.kind()))),
    }
}

fn stopped() -> ProtoError {
    refuse(ErrorCode::NotAvailable, Reason::PluginStopped, "the plugin is off, or stopped after an error")
}

fn gone() -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::PluginActionGone, "this button is not on the screen any more")
}

/// Whether a node of the agent's band has this press.
fn has_press(node: &Value, plugin: &str, handle: u64) -> bool {
    match node {
        Value::Object(m) => node["press"]["plugin"] == plugin && node["press"]["handle"] == handle || m.values().any(|v| has_press(v, plugin, handle)),
        Value::Array(v) => v.iter().any(|v| has_press(v, plugin, handle)),
        _ => false,
    }
}

/// Whether a band is drawn in this conversation: one named `session:<id>` is of that one only.
fn is_of(band: &str, sid: Option<u64>) -> bool {
    band.strip_prefix("session:").is_none_or(|of| sid.is_some_and(|s| of == s.to_string()))
}

/// Every action `plugin` has on the screen; a disabled button has none.
fn drawn(sh: &Shared, plugin: &str, sid: Option<u64>) -> Vec<String> {
    fn press(out: &mut Vec<String>, v: &[wit::ViewButton]) {
        out.extend(v.iter().filter(|b| !b.disabled).map(|b| b.action.clone()));
    }
    let mut out = vec![];
    for (_, b) in sh.bands.iter().filter(|((p, id), _)| p == plugin && is_of(id, sid)) {
        out.extend(b.chips.iter().map(|c| c.action.clone()));
        out.extend(b.buttons.iter().chain(b.notice.iter().flat_map(|n| &n.buttons)).map(|b| b.action.clone()));
    }
    for (_, x) in sh.panels.iter().filter(|((p, _), _)| p == plugin) {
        out.extend(x.action.iter().chain(x.items.iter().filter_map(|i| i.action.as_ref())).cloned());
    }
    for (_, v) in sh.views.iter().filter(|((p, _), _)| p == plugin) {
        press(&mut out, &v.header_actions);
        for b in v.sections.iter().flat_map(|s| &s.blocks) {
            match b {
                wit::Block::Chips(c) => out.extend(c.iter().map(|c| c.action.clone())),
                wit::Block::Banner(x) => press(&mut out, &x.buttons),
                wit::Block::Actions(x) => press(&mut out, x),
                wit::Block::Empty(x) => press(&mut out, &x.actions),
                wit::Block::Rows(rows) => {
                    for r in rows {
                        out.extend(r.action.clone());
                        press(&mut out, &r.actions);
                    }
                }
                wit::Block::Stats(_) | wit::Block::Kvs(_) | wit::Block::Code(_) | wit::Block::Text(_) => {}
            }
        }
    }
    out
}

// ---- the plugin host's types, as the protocol has them ----

/// What still fits in the answer.
struct Left {
    text: usize,
    rows: usize,
    cut: bool,
}

impl Left {
    fn text(&mut self, t: &str) -> String {
        let end = t.floor_char_boundary(self.text.min(t.len()));
        self.cut |= end < t.len();
        self.text -= end;
        t[..end].to_string()
    }

    fn rows<'a, T>(&mut self, v: &'a [T]) -> &'a [T] {
        let n = self.rows.min(v.len());
        self.cut |= n < v.len();
        self.rows -= n;
        &v[..n]
    }
}

fn color(c: wit::Color) -> PluginColor {
    match c {
        wit::Color::Accent => PluginColor::Accent,
        wit::Color::Red => PluginColor::Red,
        wit::Color::Amber => PluginColor::Amber,
        wit::Color::Green => PluginColor::Green,
        wit::Color::Muted => PluginColor::Muted,
    }
}

fn badge(b: &wit::Badge) -> PluginBadge {
    PluginBadge { text: b.text.clone(), color: color(b.color) }
}

fn chips(v: &[wit::Chip]) -> Vec<PluginChip> {
    v.iter().map(|c| PluginChip { label: c.label.clone(), on: c.on, action: c.action.clone() }).collect()
}

fn plain(v: &[wit::Button]) -> Vec<PluginButton> {
    v.iter().map(|b| PluginButton { label: b.label.clone(), action: b.action.clone(), style: PluginButtonStyle::Secondary, icon: None, disabled: false }).collect()
}

fn buttons(v: &[wit::ViewButton]) -> Vec<PluginButton> {
    let style = |s| match s {
        wit::ButtonStyle::Primary => PluginButtonStyle::Primary,
        wit::ButtonStyle::Secondary => PluginButtonStyle::Secondary,
        wit::ButtonStyle::Danger => PluginButtonStyle::Danger,
        wit::ButtonStyle::Ghost => PluginButtonStyle::Ghost,
    };
    v.iter().map(|b| PluginButton { label: b.label.clone(), action: b.action.clone(), style: style(b.style), icon: b.icon.clone(), disabled: b.disabled }).collect()
}

fn band(plugin: &str, id: &str, b: &wit::Band) -> PluginBand {
    PluginBand {
        plugin: plugin.into(),
        id: id.into(),
        chips: chips(&b.chips),
        buttons: plain(&b.buttons),
        metrics: b.metrics.iter().map(|m| PluginStat { label: m.label.clone(), value: m.value.clone(), sub: m.sub.clone(), color: None }).collect(),
        notice: b.notice.as_ref().map(|n| PluginNotice { text: n.text.clone(), buttons: plain(&n.buttons) }),
    }
}

fn panel(plugin: &str, id: &str, x: &wit::Panel) -> PluginPanel {
    let item = |i: &wit::Item| PluginItem { text: i.text.clone(), color: color(i.color), action: i.action.clone() };
    PluginPanel { plugin: plugin.into(), id: id.into(), title: x.title.clone(), items: x.items.iter().map(item).collect(), action: x.action.clone() }
}

fn info(plugin: &str, id: &str, v: &wit::View) -> PluginViewInfo {
    PluginViewInfo { plugin: plugin.into(), id: id.into(), title: v.title.clone(), icon: v.icon.clone(), badge: v.badge.as_ref().map(badge) }
}

fn block(b: &wit::Block, left: &mut Left) -> PluginBlock {
    match b {
        wit::Block::Chips(v) => PluginBlock::Chips(chips(v)),
        wit::Block::Banner(x) => PluginBlock::Banner { title: x.title.clone(), detail: x.detail.as_deref().map(|d| left.text(d)), color: color(x.color), buttons: buttons(&x.buttons) },
        wit::Block::Stats(v) => PluginBlock::Stats(v.iter().map(|s| PluginStat { label: s.label.clone(), value: s.value.clone(), sub: s.sub.clone(), color: s.color.map(color) }).collect()),
        wit::Block::Actions(v) => PluginBlock::Actions(buttons(v)),
        wit::Block::Rows(v) => PluginBlock::Rows(
            left.rows(v)
                .iter()
                .map(|r| PluginRow { title: r.title.clone(), subtitle: r.subtitle.clone(), meta: r.meta.clone(), badge: r.badge.as_ref().map(badge), dot: r.dot.map(color), selected: r.selected, action: r.action.clone(), actions: buttons(&r.actions) })
                .collect(),
        ),
        wit::Block::Kvs(v) => PluginBlock::Facts(left.rows(v).iter().map(|k| PluginFact { key: k.key.clone(), value: k.value.clone(), mono: k.mono }).collect()),
        wit::Block::Code(c) => PluginBlock::Code { title: c.title.clone(), text: left.text(&c.text) },
        wit::Block::Text(t) => PluginBlock::Text(left.text(t)),
        wit::Block::Empty(e) => PluginBlock::Empty { icon: e.icon.clone(), title: e.title.clone(), body: e.body.clone(), status: e.status.clone(), actions: buttons(&e.actions) },
    }
}
