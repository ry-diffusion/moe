//! The shell's half of the Design pane (card #704): the conversation with `FigCraft` (ADR 0026). The pane itself is `moe_ui::design`
//! (plain state and drawing, wasm-clean); this file holds the one thing it cannot: the [`Source`] (the app's control socket, or
//! `figcraft-cli` headless) and the blocking reads, run off the UI thread. Each read answers into the matching `Ui::design_*`
//! callback; a late answer (another scope or document since) is dropped here by its epoch, before the source is touched.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Window};
use moe_core::DesignMeta;
use moe_ui::tiles::Pane;
use moe_core::design::{CommentOp, DesignFail, DesignRead};
use moe_figcraft::{Error, Source};
use moe_ui::design::{Key, LayerKey};
use moe_ui::ui::Ui;

const WATCH_IDLE: Duration = Duration::from_secs(30);

use crate::app::Moe;

/// What the pane says of a failed read: the two ways `FigCraft` is not there are told apart, the rest is the connection's message.
pub(crate) fn fail(e: &Error) -> DesignFail {
    match e {
        Error::NoFigcraft => DesignFail::NoFigcraft,
        Error::NoCli => DesignFail::NoCli,
        e => DesignFail::Other(e.to_string()),
    }
}

impl Moe {
    fn fig_epoch(&self) -> u64 {
        self.ui.design.epoch
    }

    pub(crate) fn fig_refresh(&mut self, root: std::path::PathBuf, want: Option<String>, epoch: u64, cx: &mut Context<Self>) {
        let source = self.panels.design_source.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let source = match source {
                        Some(s) => s,
                        None => Arc::new(Source::detect(&root)?),
                    };
                    let docs = source.docs()?;
                    let doc = want.filter(|w| docs.iter().any(|x| &x.id == w)).or_else(|| docs.iter().find(|x| x.active).or(docs.first()).map(|x| x.id.clone())).ok_or(Error::NoFigcraft)?;
                    let outline = source.outline(&doc)?;
                    let comments = source.comments(&doc).unwrap_or_default();
                    Ok::<_, Error>((source, docs, doc, outline, comments))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.fig_epoch() != epoch {
                    return;
                }
                let res = match res {
                    Ok((source, docs, doc, outline, comments)) => {
                        let is_app = source.is_app();
                        this.panels.design_source = Some(source);
                        Ok(DesignRead { docs, doc, outline, comments, is_app })
                    }
                    Err(e) => {
                        this.panels.design_source = None;
                        Err(fail(&e))
                    }
                };
                Ui::design_refreshed(this, epoch, res, cx);
            });
        })
        .detach();
    }

    pub(crate) fn fig_render(&mut self, key: Key, node: i64, scale: f32, epoch: u64, cx: &mut Context<Self>) {
        let Some(source) = self.panels.design_source.clone() else { return };
        let doc = key.0.clone();
        cx.spawn(async move |this, cx| {
            let png = cx.background_executor().spawn(async move { source.render(&doc, node, scale) }).await;
            let _ = this.update(cx, |this, cx| Ui::design_rendered(this, epoch, key, node, png.map_err(|e| fail(&e)), cx));
        })
        .detach();
    }

    pub(crate) fn fig_layers(&mut self, key: LayerKey, epoch: u64, cx: &mut Context<Self>) {
        let Some(source) = self.panels.design_source.clone() else { return };
        cx.spawn(async move |this, cx| {
            let k = key.clone();
            let res = cx.background_executor().spawn(async move { source.layers(&k.0, k.1) }).await;
            let _ = this.update(cx, |this, cx| Ui::design_layers_loaded(this, epoch, key, res.map_err(|e| fail(&e)), cx));
        })
        .detach();
    }

    pub(crate) fn fig_pick(&mut self, doc: String, layer: i64, epoch: u64, cx: &mut Context<Self>) {
        let Some(source) = self.panels.design_source.clone() else { return };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    source.select(&doc, layer)?;
                    source.layer_facts(&doc, layer)
                })
                .await;
            let _ = this.update(cx, |this, cx| Ui::design_picked(this, epoch, layer, res.map_err(|e| fail(&e)), cx));
        })
        .detach();
    }

    /// Runs a comment command off the UI thread, then re-reads the comments.
    pub(crate) fn fig_comment(&mut self, op: CommentOp, doc: String, epoch: u64, cx: &mut Context<Self>) {
        let Some(source) = self.panels.design_source.clone() else { return };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match &op {
                        CommentOp::Reply { id, text } => source.reply_comment(&doc, *id, text, None)?,
                        CommentOp::Resolve { id, resolved } => source.resolve_comment(&doc, *id, *resolved, None)?,
                        CommentOp::Add { page, frame, x, y, text } => source.add_comment(&doc, *page, *frame, *x, *y, text, None)?,
                    }
                    source.comments(&doc)
                })
                .await;
            let _ = this.update(cx, |this, cx| Ui::design_commented(this, epoch, res.map_err(|e| fail(&e)), cx));
        })
        .detach();
    }

    pub(crate) fn fig_preview(&mut self, doc: String, epoch: u64, cx: &mut Context<Self>) {
        let Some(source) = self.panels.design_source.clone() else { return };
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { source.preview(&doc) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = res {
                    Ui::design_preview_failed(this, epoch, &fail(&e), cx);
                }
            });
        })
        .detach();
    }

    /// Keeps the grid's thumbnail height and saves it once the scrolling stops, not on every tick.
    pub(crate) fn fig_set_thumb_h(&mut self, h: f32, cx: &mut Context<Self>) {
        self.design_thumb_h = Some(h);
        self.design_thumb_gen = self.design_thumb_gen.wrapping_add(1);
        let gen_ = self.design_thumb_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |this, _| {
                if this.design_thumb_gen == gen_ {
                    this.save_settings();
                }
            });
        })
        .detach();
    }

    /// Appends a line to the composer and focuses it.
    pub(crate) fn fig_to_composer(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| {
            let cur = s.value().to_string();
            s.set_value(if cur.trim().is_empty() { line } else { format!("{}\n{line}", cur.trim_end()) }, window, cx);
            s.focus(window, cx);
        });
    }

    /// The one `FigCraft` events loop (comment events on their own connection: the app holds the poll
    /// up to 20 s), running for the whole app, not just while the Design tab shows. Each wake-up
    /// runs [`moe_host::design_link::sync`] (comment notes, "design changed", ready-for-dev proposals)
    /// and hands the Design tab its document's comments, so the tab and the cards share one cursor.
    pub fn start_design_watch(&mut self, cx: &mut Context<Self>) {
        // Tests never connect to the user's running FigCraft (card #343).
        if cfg!(test) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut after = None;
            let mut source: Option<Arc<Source>> = None;
            loop {
                let started = Instant::now();
                if source.is_none() {
                    let found = cx.background_executor().spawn(async { Source::detect(std::path::Path::new("")).ok().filter(Source::is_app).map(Arc::new) }).await;
                    source = found;
                    after = None;
                }
                let Some(src) = source.clone() else {
                    cx.background_executor().timer(WATCH_IDLE).await;
                    continue;
                };
                let Ok((projects, panel_doc)) = this.update(cx, |this, _| (this.projects().to_vec(), this.ui.design.doc.clone())) else { return };
                let first = after.is_none();
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let (cursor, events) = src.wait_events(after)?;
                        let synced = moe_host::design_link::sync(&src, &projects, events || first, panel_doc.as_deref())?;
                        Ok::<_, Error>((cursor, panel_doc, synced))
                    })
                    .await;
                match res {
                    Ok((cursor, panel_doc, synced)) => {
                        after = Some(cursor);
                        let applied = this.update(cx, |this, cx| this.design_synced(panel_doc, synced, cx));
                        if applied.is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        tracing::debug!(error = %e, "design events failed");
                        source = None;
                        cx.background_executor().timer(WATCH_IDLE).await;
                    }
                }
                // A poll that answers at once must not spin.
                if started.elapsed() < Duration::from_secs(1) {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                }
            }
        })
        .detach();
    }

    fn design_synced(&mut self, panel_doc: Option<String>, s: moe_host::design_link::Synced, cx: &mut Context<Self>) {
        if let Some(c) = s.panel
            && self.ui.design.doc == panel_doc
        {
            self.ui.design.comments = c;
        }
        for (project, text) in s.notes {
            self.notify_coordinator(std::path::Path::new(&project), text, false, cx);
        }
        self.design_changed = s.changed;
        if s.touched {
            self.board_changed(cx);
        }
        cx.notify();
    }

    /// Opens the lightbox on a card's linked frame: shows the Design tab, switches to the frame's
    /// document and waits for it to load (a few seconds at most).
    pub fn compare_design(&mut self, doc: String, frame: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sid) = self.current_id()
            && !self.design_visible(sid)
        {
            self.toggle_pane(Pane::Design, window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..50 {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                match this.update_in(cx, |this, window, cx| Ui::design_open_frame(this, &doc, frame, window, cx)) {
                    Ok(false) => {}
                    _ => return,
                }
            }
            tracing::warn!(doc, frame, "compare: the design document did not load");
        })
        .detach();
    }

    fn design_visible(&self, sid: u64) -> bool {
        self.layout_of(sid).is_some_and(|l| l.visible(Pane::Design))
    }

    /// Open the Design pane on a chat reference, loading its document first when needed. The pane's state is `moe_ui::design`; the layout
    /// (showing the pane, saving it) is the shell's.
    pub fn design_open_ref(&mut self, m: &DesignMeta, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let root = self.project_of(sid).unwrap_or_else(|| self.cwd.clone());
        Ui::design_aim_at_ref(self, (sid, root), m);

        let pane_flex = self.pane_flex;
        let layout = self.layout_mut(sid);
        let changed = if layout.visible(Pane::Design) {
            false
        } else if layout.has(Pane::Design) {
            layout.focus_tab(Pane::Design);
            true
        } else {
            layout.toggle(Pane::Design, pane_flex);
            true
        };
        if changed {
            self.save_layout(sid, true);
        }
        Ui::design_open_ref_ready(self, m, changed, window, cx);
    }
}

/// What the characterization tests (card #704) read of the pane's state; plain values, so they stay valid wherever the state lives.
#[cfg(test)]
#[derive(Debug, PartialEq)]
pub(crate) struct DesignSnap {
    pub doc: Option<String>,
    pub page: Option<i64>,
    pub frame: Option<i64>,
    pub error: Option<String>,
    pub lightbox: Option<LbSnap>,
}

#[cfg(test)]
#[derive(Debug, PartialEq)]
pub(crate) struct LbSnap {
    pub frame: i64,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub hover: Option<i64>,
    pub picked: Option<i64>,
    pub comment_mode: bool,
    pub pin: Option<(f64, f64)>,
    pub open_comment: Option<i64>,
}

/// A document to seed into the pane, as `FigCraft` would have answered.
#[cfg(test)]
pub(crate) struct SeedDoc {
    pub docs: Vec<moe_core::design::DocInfo>,
    pub doc: String,
    pub outline: moe_core::design::Outline,
    pub comments: Vec<moe_core::design::Comment>,
    /// Layer boxes per frame (the first is the frame's own).
    pub layers: Vec<(i64, Vec<moe_core::design::Layer>)>,
}

#[cfg(test)]
impl Moe {
    /// Puts a read of `FigCraft` in the pane for `sid` as if the first refresh had just answered (no source: nothing is fetched).
    pub(crate) fn design_seed(&mut self, sid: u64, seed: SeedDoc) {
        let root = self.project_of(sid).unwrap_or_else(|| self.cwd.clone());
        let rev = seed.outline.revision;
        let page = seed.outline.pages.first().map(|p| p.id);
        let frame = seed.outline.pages.first().and_then(|p| p.frames.first()).map(|f| f.id);
        let layers = seed.layers.into_iter().map(|(f, l)| ((seed.doc.clone(), f, rev), Arc::new(l))).collect();
        self.ui.design = moe_ui::design::DesignState {
            scope: Some((sid, root)),
            epoch: 1,
            last: Some(moe_ui::time::Instant::now()),
            docs: seed.docs,
            doc: Some(seed.doc),
            outline: Some(seed.outline),
            page,
            frame,
            comments: seed.comments,
            layers,
            ..moe_ui::design::DesignState::default()
        };
    }

    /// Keeps the seeded read fresh (a refresh waits for 5 s after `last`).
    pub(crate) fn design_touch(&mut self) {
        self.ui.design.last = Some(moe_ui::time::Instant::now());
    }

    pub(crate) fn design_snap(&self) -> DesignSnap {
        let d = &self.ui.design;
        DesignSnap {
            doc: d.doc.clone(),
            page: d.page,
            frame: d.frame,
            error: d.error.clone(),
            lightbox: d.lb.as_ref().map(|lb| LbSnap {
                frame: lb.frame,
                zoom: lb.zoom,
                pan: lb.pan,
                hover: lb.hover.and_then(|i| d.layers.get(&lb.key).and_then(|l| l.get(i)).map(|l| l.id)),
                picked: lb.picked.as_ref().map(|l| l.id),
                comment_mode: lb.comment_mode,
                pin: lb.pin,
                open_comment: lb.open_comment,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_read_keeps_the_two_missing_cases_apart() {
        assert_eq!(fail(&Error::NoFigcraft), DesignFail::NoFigcraft);
        assert_eq!(fail(&Error::NoCli), DesignFail::NoCli);
        assert_eq!(fail(&Error::Remote("nope".into())), DesignFail::Other("FigCraft refused: nope".into()));
        // The words a change's failure shows are the ones the connection always said.
        assert_eq!(DesignFail::NoFigcraft.to_string(), Error::NoFigcraft.to_string());
        assert_eq!(DesignFail::NoCli.to_string(), Error::NoCli.to_string());
    }
}
