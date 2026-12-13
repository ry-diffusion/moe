//! The backlog's Watcher panel (card #571, ADR 0070): "Vigiar Pull Request", the list of watchers with pause and remove. The Host decides
//! everything (`check_watches.rs`); this only reads the rows, posts the commands and shows the answer.

use std::path::Path;

use gpui::Context;
use moe_host::watchers::Trigger;

use super::Moe;

/// The panel's view state.
pub struct WatcherPanel {
    /// Which of [`Trigger::ALL`] are ticked.
    pub triggers: [bool; 4],
    pub error: Option<String>,
}

impl Default for WatcherPanel {
    fn default() -> Self {
        // The same default as `watch_pr`: checks finished and closed.
        Self { triggers: [true, false, false, true], error: None }
    }
}

impl Moe {
    /// Reads the watchers from the Host (off the UI thread) and repaints.
    pub(crate) fn refresh_watchers(&self, cx: &mut Context<Self>) {
        let rows = self.hcall_async("watchers_view_all", |host| host.watchers_view_all());
        cx.spawn(async move |this, cx| {
            let Some(rows) = rows.await else { return };
            this.update(cx, |this, cx| {
                if this.watcher_rows != rows {
                    this.watcher_rows = rows;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn toggle_watcher_panel(&mut self, cx: &mut Context<Self>) {
        self.watcher_panel = if self.watcher_panel.is_some() { None } else { Some(WatcherPanel::default()) };
        self.refresh_watchers(cx);
        cx.notify();
    }

    /// "Vigiar": registers the pasted target for the project's board with the ticked triggers.
    pub(crate) fn add_watcher(&mut self, project: &Path, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let text = self.watcher_input.read(cx).value().to_string();
        let ticked: Vec<Trigger> = self.watcher_panel.as_ref().map(|p| Trigger::ALL.iter().zip(p.triggers).filter_map(|(t, on)| on.then_some(*t)).collect()).unwrap_or_default();
        let project = moe_host::orchestra::project_key(project);
        let answer = self.hcall_async("watcher_add_for_board", move |host| host.watcher_add_for_board(&project, &text, &ticked).map(|_| ()));
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or_else(|| Err("Moe is closing".into()));
            this.update_in(cx, |this, window, cx| {
                if let Some(panel) = this.watcher_panel.as_mut() {
                    panel.error = answer.clone().err();
                }
                if answer.is_ok() {
                    this.watcher_input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                this.refresh_watchers(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn pause_watcher(&mut self, id: String, paused: bool, cx: &mut Context<Self>) {
        let answer = self.hcall_async("watcher_set_paused", move |host| host.watcher_set_paused(&id, paused));
        self.watcher_done(answer, cx);
    }

    pub(crate) fn remove_watcher(&mut self, id: String, cx: &mut Context<Self>) {
        let answer = self.hcall_async("watcher_remove", move |host| host.watcher_remove(&id));
        self.watcher_done(answer, cx);
    }

    fn watcher_done(&mut self, answer: impl std::future::Future<Output = Option<Result<(), String>>> + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                if let Some(Err(error)) = answer {
                    tracing::warn!(%error, "watcher change refused");
                }
                this.refresh_watchers(cx);
            })
            .ok();
        })
        .detach();
    }
}
