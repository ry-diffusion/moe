//! The shell's half of the Design pane (card #704): the conversation with `FigCraft` (ADR 0026). The pane itself is `moe_ui::design`
//! (plain state and drawing, wasm-clean); this file holds the one thing it cannot: the [`Source`] (the app's control socket, or
//! `figcraft-cli` headless) and the blocking reads, run off the UI thread. Each read answers into the matching `Ui::design_*`
//! callback; a late answer (another scope or document since) is dropped here by its epoch, before the source is touched.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Window};
use moe_core::design::{CommentOp, DesignFail, DesignRead};
use moe_figcraft::{Error, Source};
use moe_ui::design::{Key, LayerKey};
use moe_ui::ui::Ui;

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
