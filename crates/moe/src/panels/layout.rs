use std::time::{Duration, Instant};

use gpui::{Context, Window};

use crate::app::Moe;
use crate::tiles::{Layout, Pane, Placement};

impl Moe {
    pub fn layout_of(&self, sid: u64) -> Option<&Layout> {
        self.layouts.get(&sid)
    }

    pub(crate) fn layout_mut(&mut self, sid: u64) -> &mut Layout {
        if !self.layouts.contains_key(&sid) {
            let key = self.session_key_of(sid);
            let saved = moe_host::store::read("tiles", |db| db.setting(&format!("tiles:{key}"))).flatten().and_then(|t| serde_json::from_str::<Layout>(&t).ok());
            let mut layout = saved.unwrap_or_default();
            layout.alloc_ids();
            self.layouts.insert(sid, layout);
        }
        self.layouts.get_mut(&sid).expect("inserted above")
    }

    pub(crate) fn save_layout(&mut self, sid: u64, force: bool) {
        if !force && self.panels.last_save.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        self.panels.last_save = Some(Instant::now());
        let key = self.session_key_of(sid);
        if let Some(l) = self.layouts.get(&sid) {
            let json = serde_json::to_string(l).unwrap_or_default();
            moe_host::store::send("tiles", move |db| db.set_setting(&format!("tiles:{key}"), &json));
            if let Some(f) = l.side_flex() {
                moe_host::store::send("pane flex", move |db| db.set_setting("pane_flex", &f.to_string()));
                self.pane_flex = f;
            }
        }
    }

    /// Opens or closes a pane in the current session (Claude's toggleSidePane).
    pub fn toggle_pane(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let flex = self.pane_flex;
        let opened = self.layout_mut(sid).toggle(pane, flex);
        tracing::info!(?pane, opened, "pane toggled");
        if opened {
            *self.ui.dock.opened.entry(pane).or_default() += 1;
        }
        if opened && pane == Pane::Terminal {
            window.focus(&self.panels.term_focus, cx);
        }
        if opened && pane == Pane::Resources && self.layout_mut(sid).is_popup(pane) {
            window.focus(&self.panels.popup_focus, cx);
        }
        if opened && pane == Pane::Side {
            self.panels.side_input.update(cx, |s, cx| s.focus(window, cx));
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    /// Hides or restores the whole dock for the selected session.
    pub fn toggle_side_area(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        layout.toggle_side(flex);
        if !layout.side_open() {
            self.composer.update(cx, |s, cx| s.focus(window, cx));
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    pub fn show_artifact(&mut self, sid: u64, id: String, version: Option<u32>, cx: &mut Context<Self>) {
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        layout.artifact = Some((id, version));
        if !layout.shows(Pane::Artifact) {
            layout.toggle(Pane::Artifact, flex);
            *self.ui.dock.opened.entry(Pane::Artifact).or_default() += 1;
        }
        self.save_layout(sid, true);
        cx.notify();
    }

    /// Moves a pane between dock, tile and popup. The pane's state lives outside the layout, so nothing is rebuilt.
    pub fn place_pane(&mut self, sid: u64, pane: Pane, to: Placement, view: Option<(String, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        if let Some(v) = view {
            layout.plugin_view = Some(v);
        }
        match to {
            Placement::Popup => layout.pop_out(pane),
            Placement::Tile => layout.make_tile(pane, flex),
            Placement::Dock => layout.send_to_dock(pane, flex),
            Placement::Closed => layout.close_pane(pane),
        }
        tracing::info!(?pane, ?to, "pane placement changed");
        *self.ui.dock.opened.entry(pane).or_default() += 1;
        if to == Placement::Popup && !matches!(pane, Pane::Terminal | Pane::Browser) {
            window.focus(&self.panels.popup_focus, cx);
        }
        self.save_layout(sid, true);
        cx.notify();
    }
}
