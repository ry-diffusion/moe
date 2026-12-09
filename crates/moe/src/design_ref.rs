//! Design elements in the chat: a frame or layer dragged from the Design tab lands in the
//! composer as a chip (preview, name, frame › layer). On send the PNG is an image attachment and
//! `DesignMeta::prompt_block` goes into the prompt (moe-core). `FigCraft` is read off the UI thread
//! and cached; without it the dragged thumbnail is used and the details say they are unavailable.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, AnyWindowHandle, Context, ElementId, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px};
use gpui::component::{h_flex, v_flex};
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
    /// Element dimensions in page units `(width, height)`, used to cap the render scale.
    pub size: (f64, f64),
    /// The thumbnail already on screen: the preview when `FigCraft` can't be reached.
    pub preview: Option<Arc<gpui::Image>>,
}

/// Appends every attached design reference's structured `prompt_block` to the user text.
pub(crate) fn prompt_text_with_designs(text: &str, images: &[Img]) -> String {
    images.iter().filter_map(|i| i.design.as_deref()).fold(text.to_string(), |t, d| {
        if t.is_empty() {
            d.prompt_block()
        } else {
            format!("{t}\n\n{}", d.prompt_block())
        }
    })
}

/// Render scale for a dragged design element: 1× by default, never past `MAX_RENDER_SIDE`.
pub(crate) fn render_scale(w: f64, h: f64) -> f32 {
    crate::panels::render_cap(w, h).min(1.)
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

const MAX_CACHE_ENTRIES: usize = 32;
const MAX_CACHE_BYTES: usize = 32 << 20;

struct FetchCache {
    map: HashMap<CacheKey, Arc<Fetched>>,
    order: VecDeque<CacheKey>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl Default for FetchCache {
    fn default() -> Self {
        Self::new(MAX_CACHE_ENTRIES, MAX_CACHE_BYTES)
    }
}

impl FetchCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self { map: HashMap::new(), order: VecDeque::new(), bytes: 0, max_entries, max_bytes }
    }

    fn get(&mut self, key: &CacheKey) -> Option<Arc<Fetched>> {
        let hit = self.map.get(key).cloned()?;
        if let Some(pos) = self.order.iter().position(|k| k == key)
            && let Some(k) = self.order.remove(pos)
        {
            self.order.push_back(k);
        }
        Some(hit)
    }

    fn insert(&mut self, key: CacheKey, value: Arc<Fetched>) {
        if let Some(old) = self.map.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old.bytes());
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
        }
        let size = value.bytes();
        if self.max_entries == 0 || size > self.max_bytes {
            return;
        }
        while self.map.len() >= self.max_entries || self.bytes + size > self.max_bytes {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some(evicted) = self.map.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(evicted.bytes());
            }
        }
        self.bytes += size;
        self.order.push_back(key.clone());
        self.map.insert(key, value);
    }
}

struct PendingSend {
    wh: AnyWindowHandle,
    sid: Option<u64>,
    defer: bool,
}

#[derive(Default)]
pub struct Refs {
    pub list: Vec<DesignRef>,
    seq: u64,
    cache: FetchCache,
    pending_send: Option<PendingSend>,
}

#[derive(Default)]
struct Fetched {
    png: Option<Vec<u8>>,
    facts: String,
    context: String,
}

impl Fetched {
    fn bytes(&self) -> usize {
        self.png.as_ref().map_or(0, Vec::len) + self.facts.len() + self.context.len()
    }
}

/// `inspect.designContext` of a whole frame can be huge; the agent can ask `FigCraft` for more.
const MAX_CONTEXT: usize = 6000;

fn cap(s: String) -> String {
    match s.char_indices().nth(MAX_CONTEXT) {
        Some((i, _)) => format!("{}… (truncated)", &s[..i]),
        None => s,
    }
}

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

impl Refs {
    /// Adds a dropped design element; returns `Some((id, cache_key))` when a background fetch is needed.
    fn enqueue(&mut self, d: &DesignDrag) -> Option<(u64, CacheKey)> {
        if self.list.iter().any(|r| same_target(&r.meta, &d.meta)) {
            return None;
        }
        self.seq += 1;
        let id = self.seq;
        let key = (d.meta.doc.clone(), d.node_id(), d.revision);
        let mut r = DesignRef { id, meta: d.meta.clone(), img: d.preview.as_ref().map(|i| Img::new("image/png", i.bytes.clone())), loading: true };
        if let Some(f) = self.cache.get(&key) {
            r.apply(&f);
            self.list.push(r);
            return None;
        }
        self.list.push(r);
        Some((id, key))
    }

    fn finish_fetch(&mut self, id: u64, key: CacheKey, f: Arc<Fetched>) {
        // A failed read isn't cached: dragging it again retries.
        if f.png.is_some() || !f.facts.is_empty() {
            self.cache.insert(key, f.clone());
        }
        if let Some(r) = self.list.iter_mut().find(|r| r.id == id) {
            r.apply(&f);
        }
    }

    /// True while any chip has no preview yet and is still waiting for its `FigCraft` fetch.
    pub fn has_pending_no_preview(&self) -> bool {
        self.list.iter().any(|r| r.loading && r.img.is_none())
    }

    /// Remembers a submit requested while a no-preview fetch is still in flight.
    pub fn defer_send(&mut self, wh: AnyWindowHandle, sid: Option<u64>, defer: bool) {
        self.pending_send = Some(PendingSend { wh, sid, defer });
    }

    fn take_ready_pending_send(&mut self) -> Option<PendingSend> {
        if self.has_pending_no_preview() { None } else { self.pending_send.take() }
    }

    pub fn remove(&mut self, id: u64) {
        self.list.retain(|r| r.id != id);
        self.pending_send = None;
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.pending_send = None;
    }

    /// Restores a design attachment taken back from the queue or transcript into the composer chip strip.
    pub fn restore_img(&mut self, mut im: Img) {
        let Some(meta) = im.design.take() else { return };
        if self.list.iter().any(|r| same_target(&r.meta, &meta)) {
            return;
        }
        self.seq += 1;
        self.list.push(DesignRef { id: self.seq, meta: (*meta).clone(), img: Some(im), loading: false });
    }

    /// Takes ready design chips as `Img`s carrying their `DesignMeta`.
    /// A chip whose fetch is still pending without a preview is retained instead of dropped;
    /// a finished chip with no image at all (`FigCraft` unreachable, nothing cached) is dropped.
    pub fn take_ready(&mut self) -> Vec<Img> {
        let mut out = Vec::new();
        let mut kept = Vec::new();
        for r in self.list.drain(..) {
            if r.loading && r.img.is_none() {
                kept.push(r);
            } else if let Some(mut im) = r.img {
                im.design = Some(Arc::new(r.meta));
                out.push(im);
            } else {
                tracing::warn!(name = r.meta.name(), "design ref dropped: no preview");
            }
        }
        self.list = kept;
        out
    }
}

/// Splits message `images` into plain `attachments` and `design_refs` chips.
/// When `replace` is true (edit/rewind), prior composer attachments and design chips are cleared
/// first; when false (taking back a queued message), plain images are prepended ahead of the draft.
pub(crate) fn restore_composer_images(attachments: &mut Vec<Img>, design_refs: &mut Refs, images: Vec<Img>, replace: bool) {
    if replace {
        attachments.clear();
        design_refs.clear();
    }
    let mut plain = Vec::new();
    for im in images {
        if im.design.is_some() {
            design_refs.restore_img(im);
        } else {
            plain.push(im);
        }
    }
    attachments.splice(..0, plain);
}

impl Moe {
    /// A design element was dropped on the composer or the chat.
    pub fn add_design_ref(&mut self, d: &DesignDrag, cx: &mut Context<Self>) {
        let Some((id, key)) = self.design_refs.enqueue(d) else {
            cx.notify();
            return;
        };
        let node = d.node_id();
        let scale = render_scale(d.size.0, d.size.1);
        let root = self.host.current.and_then(|s| self.project_of(s)).unwrap_or_else(|| self.cwd.clone());
        let doc = d.meta.doc.clone();
        cx.spawn(async move |this, cx| {
            let f = Arc::new(cx.background_executor().spawn(async move { fetch(&root, &doc, node, scale) }).await);
            let pending = this
                .update(cx, |this, cx| {
                    this.design_refs.finish_fetch(id, key, f);
                    cx.notify();
                    this.design_refs.take_ready_pending_send()
                })
                .ok()
                .flatten();
            if let Some(pending) = pending {
                let _ = pending.wh.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.host.current == pending.sid {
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
        out.extend(self.design_refs.take_ready());
        out
    }

    /// Restores message `images` into the composer, routing design images into `design_refs`.
    pub(crate) fn restore_attachments(&mut self, images: Vec<Img>, replace: bool) {
        restore_composer_images(&mut self.attachments, &mut self.design_refs, images, replace);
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
                        this.design_refs.remove(id);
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
        let mut drag = DesignDrag { meta: meta("doc", 10, None), revision: 4, size: (400., 800.), preview: None };
        assert_eq!(drag.node_id(), 10);
        drag.meta.layer = Some((20, "button".into()));
        assert_eq!(drag.node_id(), 20);
    }

    #[test]
    fn take_ready_retains_pending_no_preview_ref_until_fetch_completes() {
        let mut refs = Refs::default();
        let drag = DesignDrag { meta: meta("doc", 10, None), revision: 4, size: (400., 800.), preview: None };
        let (id, key) = refs.enqueue(&drag).expect("uncached ref starts fetch");
        assert!(refs.has_pending_no_preview());

        // Sending while the fetch is still in flight must NOT drop the no-preview ref.
        assert_eq!(refs.take_ready().len(), 0);
        assert_eq!(refs.list.len(), 1);
        assert!(refs.has_pending_no_preview());

        // Once the fetch finishes, the retained ref receives its PNG + metadata and can be taken.
        refs.finish_fetch(
            id,
            key,
            Arc::new(Fetched {
                png: Some(vec![0x89, b'P', b'N', b'G']),
                facts: "400×800 fill #fff".into(),
                context: "{\"frame\":\"Checkout\"}".into(),
            }),
        );
        assert!(!refs.has_pending_no_preview());

        let taken = refs.take_ready();
        assert_eq!(taken.len(), 1);
        assert!(refs.list.is_empty());
        let d = taken[0].design.as_deref().expect("design metadata attached");
        assert_eq!(d.facts, "400×800 fill #fff");
        assert_eq!(d.context, "{\"frame\":\"Checkout\"}");
        assert_eq!(&*taken[0].bytes, &[0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn take_ready_drops_no_preview_ref_only_after_failed_fetch() {
        let mut refs = Refs::default();
        let drag = DesignDrag { meta: meta("doc", 10, None), revision: 4, size: (400., 800.), preview: None };
        let (id, key) = refs.enqueue(&drag).expect("uncached ref starts fetch");

        // Failed fetch completes with no PNG and no facts.
        refs.finish_fetch(id, key, Arc::new(Fetched::default()));
        assert!(!refs.has_pending_no_preview());
        assert_eq!(refs.take_ready().len(), 0);
        assert!(refs.list.is_empty());

        // A failed fetch is not cached: dragging again triggers a fresh fetch.
        assert!(refs.enqueue(&drag).is_some());
    }

    #[test]
    fn take_ready_takes_ready_refs_while_retaining_pending_no_preview_ref() {
        let mut refs = Refs::default();
        let ready = DesignDrag {
            meta: meta("doc", 1, None),
            revision: 1,
            size: (200., 100.),
            preview: Some(Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]))),
        };
        let pending = DesignDrag { meta: meta("doc", 2, None), revision: 1, size: (200., 100.), preview: None };
        refs.enqueue(&ready);
        refs.enqueue(&pending);

        let taken = refs.take_ready();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].design.as_deref().map(|d| d.frame), Some(1));
        assert_eq!(refs.list.len(), 1);
        assert_eq!(refs.list[0].meta.frame, 2);
        assert!(refs.has_pending_no_preview());
    }

    #[test]
    fn render_scale_applies_render_cap_to_tall_elements() {
        assert_eq!(render_scale(1440., 900.), 1.0);
        assert_eq!(render_scale(0., 0.), 1.0);
        for (w, h) in [(1440., 16000.), (390., 40000.), (20000., 1000.)] {
            let sc = render_scale(w, h);
            assert!(sc < 1.0, "{w}x{h} should be scaled down, got {sc}");
            assert!(f64::from(sc) * w.max(h) <= crate::panels::MAX_RENDER_SIDE + 1., "{w}x{h} -> {sc}");
        }
    }

    #[test]
    fn fetch_cache_bounds_entries_bytes_and_evicts_lru() {
        let fetched = |n: usize| Arc::new(Fetched { png: Some(vec![0u8; n]), facts: String::new(), context: String::new() });
        let mut cache = FetchCache::new(2, 100);
        let k1 = ("doc".into(), 1, 1);
        let k2 = ("doc".into(), 2, 1);
        let k3 = ("doc".into(), 3, 1);

        cache.insert(k1.clone(), fetched(40));
        cache.insert(k2.clone(), fetched(40));
        // Touch k1 so k2 becomes least-recently-used.
        assert!(cache.get(&k1).is_some());

        // Inserting k3 hits the entry cap (2) and evicts k2, keeping k1 and k3.
        cache.insert(k3.clone(), fetched(40));
        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k2).is_none());
        assert!(cache.get(&k3).is_some());
        assert_eq!(cache.bytes, 80);

        // Byte cap (100): inserting a 70-byte entry evicts the LRU entry (k1) so total stays <= 100.
        let k4 = ("doc".into(), 4, 1);
        cache.insert(k4.clone(), fetched(70));
        assert!(cache.get(&k1).is_none());
        assert!(cache.get(&k3).is_none()); // 40 + 70 > 100 so k3 also evicted
        assert!(cache.get(&k4).is_some());
        assert_eq!(cache.bytes, 70);

        // An entry larger than max_bytes is skipped without wiping existing entries.
        let huge = ("doc".into(), 5, 1);
        cache.insert(huge.clone(), fetched(101));
        assert!(cache.get(&huge).is_none());
        assert!(cache.get(&k4).is_some());
        assert_eq!(cache.bytes, 70);
    }

    #[test]
    fn restore_img_rebuilds_chip_and_deduplicates() {
        let mut refs = Refs::default();
        let mut im = Img::new("image/png", vec![9, 8, 7]);
        im.design = Some(Arc::new(meta("doc", 10, Some((20, "CTA")))));
        refs.restore_img(im.clone());
        refs.restore_img(im);
        assert_eq!(refs.list.len(), 1);
        assert!(!refs.list[0].loading);
        assert_eq!(refs.list[0].meta.layer, Some((20, "CTA".into())));
    }

    #[test]
    fn restore_composer_images_splits_designs_and_clears_stale_on_replace() {
        let mut attachments = vec![Img::new("image/png", vec![1])];
        let mut refs = Refs::default();
        let mut stale = Img::new("image/png", vec![2]);
        stale.design = Some(Arc::new(meta("doc", 99, None)));
        refs.restore_img(stale);

        let plain = Img::new("image/png", vec![3]);
        let mut design = Img::new("image/png", vec![4]);
        design.design = Some(Arc::new(meta("doc", 10, Some((20, "CTA")))));

        // Edit/rewind (`replace = true`) clears stale attachments and stale design chips.
        restore_composer_images(&mut attachments, &mut refs, vec![plain.clone(), design.clone()], true);
        assert_eq!(attachments.len(), 1);
        assert_eq!(&*attachments[0].bytes, &[3]);
        assert!(attachments[0].design.is_none());
        assert_eq!(refs.list.len(), 1);
        assert_eq!(refs.list[0].meta.frame, 10);
        assert_eq!(refs.list[0].meta.layer, Some((20, "CTA".into())));
        assert_eq!(refs.list[0].img.as_ref().map(|i| &*i.bytes), Some(&[4][..]));

        // Queue take-back (`replace = false`) prepends plain images and preserves existing draft chips.
        let earlier_plain = Img::new("image/png", vec![5]);
        let mut other_design = Img::new("image/png", vec![6]);
        other_design.design = Some(Arc::new(meta("doc", 11, None)));
        restore_composer_images(&mut attachments, &mut refs, vec![earlier_plain, design, other_design], false);
        assert_eq!(attachments.len(), 2);
        assert_eq!(&*attachments[0].bytes, &[5]);
        assert_eq!(&*attachments[1].bytes, &[3]);
        assert_eq!(refs.list.len(), 2);
        assert_eq!(refs.list[0].meta.frame, 10);
        assert_eq!(refs.list[1].meta.frame, 11);
    }
}
