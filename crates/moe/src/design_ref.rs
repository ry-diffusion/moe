//! The shell's half of the composer's design chips (card #704): the chips themselves are `Ui::design_refs` (`moe_ui::design_ref`). A drop
//! starts the read of `FigCraft` here, off the UI thread, and its answer lands in the chip; a send that waits for a chip's preview resumes
//! from here. Without `FigCraft` the dragged thumbnail is used and the details say they are unavailable.

use std::path::Path;
use std::sync::Arc;

use gpui::Context;
use moe_core::Img;
use moe_figcraft::Source;
use moe_ui::design_ref::{DesignDrag, Fetched, cap, render_scale, restore_composer_images};

use crate::app::Moe;

fn fetch(root: &Path, doc: &str, node: i64, scale: f32) -> Fetched {
    let src = match Source::detect(root) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "design ref: FigCraft not available");
            return Fetched::default();
        }
    };
    let png = src.render(doc, node, scale).inspect_err(|e| tracing::warn!(doc, node, scale, error = %e, "design ref: render failed")).ok();
    let facts = src.layer_facts(doc, node).inspect_err(|e| tracing::warn!(doc, node, error = %e, "design ref: facts failed")).unwrap_or_default();
    let context = src.design_brief(doc, node).inspect_err(|e| tracing::debug!(doc, node, error = %e, "design ref: no design context")).map_or_default(|(c, _)| cap(c));
    Fetched { png, facts, context }
}

impl Moe {
    /// A design element was dropped on the composer or the chat.
    pub fn add_design_ref(&mut self, d: &DesignDrag, cx: &mut Context<Self>) {
        let Some((id, key)) = self.ui.design_refs.enqueue(d) else {
            cx.notify();
            return;
        };
        let node = d.node_id();
        let scale = render_scale(d.size.0, d.size.1);
        let root = self.current_id().and_then(|s| self.project_of(s)).unwrap_or_else(|| self.cwd.clone());
        let doc = d.meta.doc.clone();
        cx.spawn(async move |this, cx| {
            let f = Arc::new(cx.background_executor().spawn(async move { fetch(&root, &doc, node, scale) }).await);
            let pending = this
                .update(cx, |this, cx| {
                    this.ui.design_refs.finish_fetch(id, key, f);
                    cx.notify();
                    this.ui.design_refs.take_ready_pending_send()
                })
                .ok()
                .flatten();
            if let Some(pending) = pending {
                let _ = pending.wh.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.current_id() == pending.sid {
                            this.submit_message(window, pending.defer, cx);
                        }
                    });
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// The composer's attachments for sending: pictures plus the ready design chips, as images that
    /// carry their `DesignMeta`. Pending no-preview chips stay in `design_refs`; finished chips
    /// with no image at all (nothing cached, `FigCraft` down) are dropped.
    pub fn take_attachments(&mut self) -> Vec<Img> {
        let mut out = std::mem::take(&mut self.attachments);
        out.extend(self.ui.design_refs.take_ready());
        out
    }

    /// Restores message `images` into the composer, routing design images into `design_refs`.
    pub(crate) fn restore_attachments(&mut self, images: Vec<Img>, replace: bool) {
        restore_composer_images(&mut self.attachments, &mut self.ui.design_refs, images, replace);
    }
}
