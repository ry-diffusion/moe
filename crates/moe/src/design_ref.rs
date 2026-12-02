//! Design elements in the chat: a frame or layer dragged from the Design tab lands in the
//! composer as a chip (preview, name, frame › layer). On send the PNG is an image attachment and
//! `DesignMeta::prompt_block` goes into the prompt (moe-core). `FigCraft` is read off the UI thread
//! and cached; without it the dragged thumbnail is used and the details say they are unavailable.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, Context, ElementId, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px};
use gpui_component::{h_flex, v_flex};
use moe_core::{DesignMeta, Img};
use moe_figcraft::Source;

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::view::icon;

/// What a drag from the Design tab carries.
#[derive(Clone)]
pub struct DesignDrag {
    pub meta: DesignMeta,
    /// Document revision when dragged: the cache key of the fetched details.
    pub revision: u64,
    /// The thumbnail already on screen: the preview when `FigCraft` can't be reached.
    pub preview: Option<Arc<gpui::Image>>,
}

impl DesignDrag {
    fn node_id(&self) -> i64 {
        self.meta.layer.as_ref().map_or(self.meta.frame, |l| l.0)
    }
}

fn same_target(a: &DesignMeta, b: &DesignMeta) -> bool {
    a.doc == b.doc && a.frame == b.frame && a.layer.as_ref().map(|l| l.0) == b.layer.as_ref().map(|l| l.0)
}

fn element_id(meta: &DesignMeta) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    meta.doc.hash(&mut h);
    meta.frame.hash(&mut h);
    meta.layer.as_ref().map(|l| l.0).hash(&mut h);
    h.finish()
}

impl Render for DesignDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        h_flex()
            .gap(z(8.))
            .p(z(6.))
            .pr(z(12.))
            .items_center()
            .rounded(z(10.))
            .bg(p.card)
            .border_1()
            .border_color(p.acc.opacity(0.65))
            .shadow_md()
            .when_some(self.preview.clone(), |d, im| d.child(img(im).h(z(32.)).max_w(z(56.)).rounded(z(5.))))
            .child(div().text_size(z(13.)).text_color(p.text).child(self.meta.name().to_string()))
    }
}

/// A chip in the composer.
pub struct DesignRef {
    id: u64,
    pub meta: DesignMeta,
    pub img: Option<Img>,
    loading: bool,
}

type CacheKey = (String, i64, u64);

#[derive(Default)]
pub struct Refs {
    pub list: Vec<DesignRef>,
    seq: u64,
    cache: HashMap<CacheKey, Arc<Fetched>>,
}

#[derive(Default)]
struct Fetched {
    png: Option<Vec<u8>>,
    facts: String,
    context: String,
}

/// `inspect.designContext` of a whole frame can be huge; the agent can ask `FigCraft` for more.
const MAX_CONTEXT: usize = 6000;

fn cap(s: String) -> String {
    match s.char_indices().nth(MAX_CONTEXT) {
        Some((i, _)) => format!("{}… (truncated)", &s[..i]),
        None => s,
    }
}

fn fetch(root: &Path, doc: &str, node: i64) -> Fetched {
    let src = match Source::detect(root) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "design ref: FigCraft not available");
            return Fetched::default();
        }
    };
    let png = src.render(doc, node, 1.0).inspect_err(|e| tracing::warn!(doc, node, error = %e, "design ref: render failed")).ok();
    let facts = src.layer_facts(doc, node).inspect_err(|e| tracing::warn!(doc, node, error = %e, "design ref: facts failed")).unwrap_or_default();
    let context = src.design_brief(doc, node).inspect_err(|e| tracing::debug!(doc, node, error = %e, "design ref: no design context")).map(|(c, _)| cap(c)).unwrap_or_default();
    Fetched { png, facts, context }
}

impl DesignRef {
    fn apply(&mut self, f: &Fetched) {
        if let Some(png) = &f.png {
            self.img = Some(Img::new("image/png", png.clone()));
        }
        self.meta.facts.clone_from(&f.facts);
        self.meta.context.clone_from(&f.context);
        self.loading = false;
    }
}

impl Moe {
    /// A design element was dropped on the composer or the chat.
    pub fn add_design_ref(&mut self, d: &DesignDrag, cx: &mut Context<Self>) {
        let refs = &mut self.design_refs;
        if refs.list.iter().any(|r| same_target(&r.meta, &d.meta)) {
            return;
        }
        refs.seq += 1;
        let id = refs.seq;
        let node = d.node_id();
        let key = (d.meta.doc.clone(), node, d.revision);
        let mut r = DesignRef { id, meta: d.meta.clone(), img: d.preview.as_ref().map(|i| Img::new("image/png", i.bytes.clone())), loading: true };
        if let Some(f) = refs.cache.get(&key) {
            r.apply(f);
            refs.list.push(r);
            cx.notify();
            return;
        }
        refs.list.push(r);
        let root = self.current.and_then(|s| self.project_of(s)).unwrap_or_else(|| self.cwd.clone());
        let doc = d.meta.doc.clone();
        cx.spawn(async move |this, cx| {
            let f = Arc::new(cx.background_executor().spawn(async move { fetch(&root, &doc, node) }).await);
            let _ = this.update(cx, |this, cx| {
                // A failed read isn't cached: dragging it again retries.
                if f.png.is_some() || !f.facts.is_empty() {
                    this.design_refs.cache.insert(key, f.clone());
                }
                if let Some(r) = this.design_refs.list.iter_mut().find(|r| r.id == id) {
                    r.apply(&f);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The composer's attachments for sending: pictures plus the design chips, as images that
    /// carry their `DesignMeta`. A chip with no image at all (nothing cached, `FigCraft` down) is dropped.
    pub fn take_attachments(&mut self) -> Vec<Img> {
        let mut out = std::mem::take(&mut self.attachments);
        for r in self.design_refs.list.drain(..) {
            if let Some(mut im) = r.img {
                im.design = Some(Arc::new(r.meta));
                out.push(im);
            } else {
                tracing::warn!(name = r.meta.name(), "design ref dropped: no preview");
            }
        }
        out
    }

    /// The chips waiting in the composer, with × to remove.
    pub fn design_chips(&self, p: &Pal, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.design_refs
            .list
            .iter()
            .map(|r| {
                let id = r.id;
                let rm = div()
                    .id(ElementId::NamedInteger("dref-rm".into(), id))
                    .size(z(20.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover({
                        let h = p.hover;
                        move |st| st.bg(h)
                    })
                    .child(icon(ph!("x"), 12., p.subtle))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design_refs.list.retain(|r| r.id != id);
                        cx.notify();
                    }));
                self.design_chip(&r.meta, r.img.as_ref(), r.loading, Some(rm.into_any_element()), p, cx)
            })
            .collect()
    }

    /// One chip: preview (click to enlarge), name, frame › layer, and a note while loading or
    /// when `FigCraft`'s details are unavailable.
    pub(crate) fn design_chip(&self, meta: &DesignMeta, im: Option<&Img>, loading: bool, trailing: Option<AnyElement>, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let path = match &meta.layer {
            Some((_, l)) => format!("{} › {l}", meta.frame_name),
            None => meta.frame_name.clone(),
        };
        let note = if loading {
            Some(self.i18n.t("design-chip-loading"))
        } else if meta.facts.is_empty() {
            Some(self.i18n.t("design-chip-unavailable"))
        } else {
            None
        };
        h_flex()
            .gap(z(10.))
            .p(z(6.))
            .items_center()
            .max_w(px(380.))
            .rounded(z(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.hover.opacity(0.4))
            .child({
                let m = meta.clone();
                let preview = im.and_then(|im| self.texture_cached(im));
                div()
                    .id(ElementId::NamedInteger("dchip-preview".into(), element_id(meta)))
                    .size(z(56.))
                    .flex_none()
                    .rounded(z(8.))
                    .overflow_hidden()
                    .cursor_pointer()
                    .bg(p.hover)
                    .when_some(preview, |d, texture| d.child(img(texture).size_full().object_fit(ObjectFit::Contain)))
                    .on_click(cx.listener(move |this, _, window, cx| this.design_open_ref(&m, window, cx)))
                    .into_any_element()
            })
            .child(
                v_flex()
                    .id(ElementId::NamedInteger("dchip-open".into(), element_id(meta)))
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let m = meta.clone();
                        move |this, _, window, cx| this.design_open_ref(&m, window, cx)
                    }))
                    .min_w_0()
                    .gap(z(1.))
                    .child(div().text_size(z(13.)).text_color(p.text).truncate().child(meta.name().to_string()))
                    .child(div().text_size(z(12.)).text_color(p.muted).truncate().child(path))
                    .when_some(note, |d, n| d.child(div().text_size(z(11.)).text_color(p.subtle).child(n))),
            )
            .children(trailing)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(doc: &str, frame: i64, layer: Option<(i64, &str)>) -> DesignMeta {
        DesignMeta {
            doc: doc.into(),
            frame,
            frame_name: "frame".into(),
            layer: layer.map(|(id, name)| (id, name.into())),
            ..Default::default()
        }
    }

    #[test]
    fn duplicate_drops_match_the_same_design_element() {
        let frame = meta("doc", 10, None);
        let layer = meta("doc", 10, Some((20, "button")));
        assert!(same_target(&frame, &meta("doc", 10, None)));
        assert!(same_target(&layer, &meta("doc", 10, Some((20, "renamed")))));
        assert!(!same_target(&frame, &layer));
        assert!(!same_target(&layer, &meta("doc", 10, Some((21, "button")))));
        assert!(!same_target(&frame, &meta("other", 10, None)));
        assert!(!same_target(&frame, &meta("doc", 11, None)));
    }

    #[test]
    fn drag_targets_the_picked_layer_or_its_frame() {
        let mut drag = DesignDrag { meta: meta("doc", 10, None), revision: 4, preview: None };
        assert_eq!(drag.node_id(), 10);
        drag.meta.layer = Some((20, "button".into()));
        assert_eq!(drag.node_id(), 20);
    }
}
