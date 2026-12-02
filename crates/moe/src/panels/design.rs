//! Design: the `FigCraft` document next to the chat (ADR 0026). A thumbnail strip of the page's
//! top-level frames, the selected one large, and the document's comments. Every read of
//! `FigCraft` runs on the background executor; render only looks things up in the cache.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ObjectFit, SharedString, Window, div, img};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use moe_figcraft::{Comment, DocInfo, Error, Outline, Source, cache_key};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::tiles::Pane;
use super::*;

const POLL: Duration = Duration::from_secs(5);
/// Renders in flight at once: `FigCraft` draws on its UI thread, so more only queue up there.
const IN_FLIGHT: usize = 3;
/// shortcut: only the first 40 frames of a page get a thumbnail, pages with hundreds of
/// components would flood the app; upgrade to load by scroll position when that bites.
const MAX_THUMBS: usize = 40;

type Key = (String, i64, u64, u32);

#[derive(Default)]
pub(super) struct State {
    scope: Option<(u64, PathBuf)>,
    /// Bumped on every scope change so late answers and the event loop of the old scope stop.
    epoch: u64,
    source: Option<Arc<Source>>,
    error: Option<String>,
    busy: bool,
    last: Option<Instant>,
    docs: Vec<DocInfo>,
    doc: Option<String>,
    outline: Option<Outline>,
    page: Option<i64>,
    frame: Option<i64>,
    comments: Vec<Comment>,
    images: HashMap<Key, Arc<gpui::Image>>,
    loading: HashSet<Key>,
    failed: HashSet<Key>,
    ticking: bool,
    events_on: bool,
}

/// Height of a strip thumbnail; its width follows the frame.
const THUMB_H: f32 = 96.;

fn thumb_scale(w: f64, h: f64) -> f32 {
    let side = w.max(h);
    if side <= 0. { 0.2 } else { (150. / side).clamp(0.02, 1.) as f32 }
}

/// Fit to width: about 1400 px wide, never magnified past 2x.
fn large_scale(w: f64) -> f32 {
    if w <= 0. { 1. } else { (1400. / w).clamp(0.05, 2.) as f32 }
}

impl Moe {
    pub(super) fn design_panel(&mut self, sid: u64, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let root = self.project_of(sid).unwrap_or_else(|| self.cwd.clone());
        let scope = (sid, root.clone());
        if self.panels.design.scope.as_ref() != Some(&scope) {
            let epoch = self.panels.design.epoch + 1;
            self.panels.design = State { scope: Some(scope), epoch, ..State::default() };
        }
        if !self.panels.design.busy && self.panels.design.last.is_none_or(|t| t.elapsed() >= POLL) {
            self.design_refresh(sid, root, cx);
        }
        self.design_load_images(cx);
        let i = &self.i18n;
        let d = &self.panels.design;

        let chip = |id: SharedString, label: String, on: bool| {
            div()
                .id(id)
                .px(z(8.))
                .h(z(24.))
                .flex()
                .items_center()
                .rounded(z(6.))
                .cursor_pointer()
                .text_size(z(12.))
                .text_color(if on { p.text } else { p.subtle })
                .when(on, |d| d.bg(p.sel))
                .hover(move |s| s.bg(p.hover))
                .child(label)
        };
        let mut bar = h_flex().w_full().flex_wrap().gap(z(4.)).px(z(8.)).py(z(6.)).items_center();
        if d.docs.len() > 1 {
            for doc in &d.docs {
                let id = doc.id.clone();
                bar = bar.child(chip(format!("dz-doc-{id}").into(), doc.name.clone(), d.doc.as_ref() == Some(&id)).on_click(cx.listener(move |this, _, _, cx| {
                    let d = &mut this.panels.design;
                    *d = State { scope: d.scope.take(), epoch: d.epoch + 1, source: d.source.take(), docs: std::mem::take(&mut d.docs), doc: Some(id.clone()), ..State::default() };
                    cx.notify();
                })));
            }
        }
        let outline = d.outline.as_ref();
        for pg in outline.map(|o| o.pages.as_slice()).unwrap_or_default() {
            let id = pg.id;
            bar = bar.child(chip(format!("dz-page-{id}").into(), pg.name.clone(), d.page == Some(id)).on_click(cx.listener(move |this, _, _, cx| {
                let d = &mut this.panels.design;
                d.page = Some(id);
                d.frame = d.outline.as_ref().and_then(|o| o.pages.iter().find(|p| p.id == id)).and_then(|p| p.frames.first().map(|f| f.id));
                cx.notify();
            })));
        }
        let is_app = d.source.as_ref().is_some_and(|s| s.is_app());
        let action = |id: &'static str, ic: &'static str, tip: String| {
            gpui_component::button::Button::new(id).ghost().small().icon(gpui_component::Icon::empty().path(ic)).tooltip(tip)
        };
        bar = bar
            .child(div().flex_1())
            .child(action("dz-refresh", ph!("arrow-clockwise"), i.t("design-refresh")).on_click(cx.listener(|this, _, _, cx| {
                let d = &mut this.panels.design;
                d.images.clear();
                d.failed.clear();
                d.last = None;
                cx.notify();
            })))
            .when(d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).is_some_and(|x| x.path.is_some()), |b| {
                b.child(action("dz-open", ph!("arrow-square-out"), i.t("design-open")).on_click(cx.listener(|this, _, _, _| {
                    let d = &this.panels.design;
                    if let Some(path) = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).and_then(|x| x.path.clone())
                        && let Err(e) = crate::platform::open_path(path.as_os_str())
                    {
                        tracing::warn!(error = %e, "could not open the design file");
                    }
                })))
            })
            .when(is_app, |b| b.child(action("dz-preview", ph!("play"), i.t("design-preview")).on_click(cx.listener(|this, _, _, cx| this.design_preview(cx)))))
            .when(d.frame.is_some(), |b| b.child(action("dz-send", ph!("paper-plane-tilt"), i.t("design-send")).on_click(cx.listener(|this, _, window, cx| this.design_send(window, cx)))));

        let frames = outline.zip(d.page).and_then(|(o, pg)| o.pages.iter().find(|x| x.id == pg)).map(|x| x.frames.clone()).unwrap_or_default();
        let (doc, rev) = (d.doc.clone().unwrap_or_default(), outline.map_or(0, |o| o.revision));
        let mut strip = h_flex().flex_wrap().gap(z(10.)).p(z(8.)).items_start();
        for f in frames.iter().take(MAX_THUMBS) {
            let key = cache_key(&doc, f.id, rev, thumb_scale(f.width, f.height));
            let on = d.frame == Some(f.id);
            let fid = f.id;
            // Fixed height, width from the frame's proportions: the border hugs the image.
            let ratio = if f.height > 0. && f.width > 0. { (f.width / f.height) as f32 } else { 16. / 9. };
            let tw = (THUMB_H * ratio).clamp(THUMB_H * 0.5, THUMB_H * 3.);
            let thumb = match d.images.get(&key) {
                Some(im) => img(im.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                None => div().text_size(z(11.)).text_color(p.subtle).child(i.t("design-loading")).into_any_element(),
            };
            strip = strip.child(
                v_flex()
                    .id(SharedString::from(format!("dz-th-{fid}")))
                    .w(z(tw))
                    .flex_none()
                    .gap(z(4.))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(z(tw))
                            .h(z(THUMB_H))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(z(6.))
                            .overflow_hidden()
                            .border_1()
                            .border_color(if on { p.acc } else { p.line })
                            .when(on, gpui::Styled::border_2)
                            .child(thumb),
                    )
                    .child(div().w_full().truncate().text_size(z(11.)).text_color(if on { p.text } else { p.muted }).child(f.name.clone()))
                    .on_click({
                        let (name, big_key) = (f.name.clone(), cache_key(&doc, f.id, rev, large_scale(f.width)));
                        cx.listener(move |this, _, window, cx| {
                            this.panels.design.frame = Some(fid);
                            this.design_lightbox(name.clone(), big_key.clone(), ratio, window, cx);
                            cx.notify();
                        })
                    }),
            );
        }
        let comments = {
            let open = d.comments.iter().filter(|c| !c.resolved).count();
            let mut col = v_flex().gap(z(2.)).px(z(10.)).py(z(6.)).border_t_1().border_color(p.line).child(
                div().text_size(z(12.)).font_weight(FontWeight::MEDIUM).text_color(p.muted).child(format!("{} ({open}/{})", i.t("design-comments"), d.comments.len())),
            );
            if d.comments.is_empty() {
                col = col.child(div().text_size(z(12.)).text_color(p.subtle).child(i.t("design-no-comments")));
            }
            for c in d.comments.iter().take(5) {
                col = col.child(div().truncate().text_size(z(12.)).text_color(if c.resolved { p.subtle } else { p.text }).child(moe_core::one_line(&c.text)));
            }
            col
        };
        v_flex()
            .size_full()
            .child(bar)
            .when_some(d.error.clone(), |c, e| c.child(div().px(z(10.)).py(z(6.)).text_size(z(12.)).text_color(p.amber).child(e)))
            .child(
                // The screens as a grid that scrolls; a click opens one in the lightbox.
                v_flex()
                    .id("dz-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(!frames.is_empty(), |c| c.child(strip))
                    .when(outline.is_some() && frames.is_empty(), |c| c.child(div().p(z(12.)).text_size(z(12.)).text_color(p.subtle).child(i.t("design-empty-page"))))
                    .when(is_app, |c| c.child(comments)),
            )
            .into_any_element()
    }

    /// A screen in a lightbox over the window: the whole frame at its own proportions, with
    /// Open in `FigCraft` and Send to agent. The large render loads while it is open.
    fn design_lightbox(&mut self, name: String, key: Key, ratio: f32, window: &mut Window, cx: &mut Context<Self>) {
        let vp = window.viewport_size();
        let zoom = f32::from(z(1.));
        let (max_w, max_h) = (f32::from(vp.width) / zoom * 0.86, f32::from(vp.height) / zoom * 0.72);
        // Fit the frame inside the window, keeping its proportions; the border hugs it.
        let (w, h) = if max_w / ratio <= max_h { (max_w, max_w / ratio) } else { (max_h * ratio, max_h) };
        let entity = cx.entity();
        let (loading, open_l, send_l) = (self.i18n.t("design-loading"), self.i18n.t("design-open"), self.i18n.t("design-send"));
        crate::view::open_dialog(window, cx, name, w + 48., move |_, cx| {
            let p = Pal::of(cx);
            let me = entity.read(cx);
            let pic = me.panels.design.images.get(&key).cloned();
            let has_path = me.panels.design.doc.as_ref().and_then(|id| me.panels.design.docs.iter().find(|x| &x.id == id)).is_some_and(|x| x.path.is_some());
            let (e_open, e_send) = (entity.clone(), entity.clone());
            v_flex()
                .gap(z(12.))
                .child(
                    div()
                        .w(z(w))
                        .h(z(h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(z(8.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(p.line)
                        .bg(p.fill)
                        .child(match pic {
                            Some(im) => img(im).size_full().object_fit(ObjectFit::Fill).into_any_element(),
                            None => div().text_size(z(12.)).text_color(p.subtle).child(loading.clone()).into_any_element(),
                        }),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(z(8.))
                        .when(has_path, |r| {
                            r.child(gpui_component::button::Button::new("dz-lb-open").outline().small().icon(gpui_component::Icon::empty().path(ph!("arrow-square-out"))).label(open_l.clone()).on_click(move |_, _, cx| {
                                let me = e_open.read(cx);
                                let d = &me.panels.design;
                                if let Some(path) = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).and_then(|x| x.path.clone())
                                    && let Err(e) = crate::platform::open_path(path.as_os_str())
                                {
                                    tracing::warn!(error = %e, "could not open the design file");
                                }
                            }))
                        })
                        .child(gpui_component::button::Button::new("dz-lb-send").primary().small().icon(gpui_component::Icon::empty().path(ph!("paper-plane-tilt"))).label(send_l.clone()).on_click(move |_, window, cx| {
                            e_send.update(cx, |m, cx| m.design_send(window, cx));
                            window.close_dialog(cx);
                        })),
                )
                .into_any_element()
        });
    }

    fn design_visible(&self, sid: u64) -> bool {
        self.layout_of(sid).is_some_and(|l| l.visible(Pane::Design))
    }

    /// Reads docs, outline and comments in the background (finding or reconnecting to `FigCraft` first).
    fn design_refresh(&mut self, sid: u64, root: PathBuf, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        d.busy = true;
        let (epoch, source, want) = (d.epoch, d.source.clone(), d.doc.clone());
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
                if this.panels.design.epoch != epoch {
                    return;
                }
                this.design_refreshed(sid, res, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn design_refreshed(&mut self, sid: u64, res: Result<(Arc<Source>, Vec<DocInfo>, String, Outline, Vec<Comment>), Error>, cx: &mut Context<Self>) {
        let i = &self.i18n;
        let d = &mut self.panels.design;
        d.busy = false;
        d.last = Some(Instant::now());
        match res {
            Err(e) => {
                tracing::debug!(error = %e, "design refresh failed");
                d.error = Some(match e {
                    Error::NoFigcraft => i.t("design-no-figcraft"),
                    Error::NoCli => i.t("design-no-cli"),
                    e => i.ta("design-error", &[("error", e.to_string().into())]),
                });
                d.source = None;
            }
            Ok((source, docs, doc, outline, comments)) => {
                d.error = None;
                d.images.retain(|k, _| k.0 == doc && k.2 == outline.revision);
                d.failed.retain(|k| k.0 == doc && k.2 == outline.revision);
                d.page = d.page.filter(|p| outline.pages.iter().any(|x| x.id == *p)).or(outline.current_page.filter(|p| outline.pages.iter().any(|x| x.id == *p))).or(outline.pages.first().map(|p| p.id));
                let frames = outline.pages.iter().find(|p| Some(p.id) == d.page).map(|p| p.frames.as_slice()).unwrap_or_default();
                d.frame = d.frame.filter(|f| frames.iter().any(|x| x.id == *f)).or(frames.first().map(|f| f.id));
                d.source = Some(source);
                d.docs = docs;
                d.doc = Some(doc);
                d.outline = Some(outline);
                d.comments = comments;
            }
        }
        if !d.events_on && d.source.as_ref().is_some_and(|s| s.is_app()) {
            d.events_on = true;
            self.design_events(sid, cx);
        }
        // The slow poll: one wake-up per interval; render only refreshes while the tab shows.
        if !self.panels.design.ticking {
            self.panels.design.ticking = true;
            let epoch = self.panels.design.epoch;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(POLL).await;
                let _ = this.update(cx, |this, cx| {
                    if this.panels.design.epoch == epoch {
                        this.panels.design.ticking = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Comment events on their own connection (the app holds the poll up to 20 s); ends when the tab hides.
    fn design_events(&mut self, sid: u64, cx: &mut Context<Self>) {
        let epoch = self.panels.design.epoch;
        cx.spawn(async move |this, cx| {
            let mut after = None;
            loop {
                let Ok(Some((source, doc))) = this.update(cx, |this, _| {
                    let d = &mut this.panels.design;
                    let live = d.epoch == epoch && this.design_visible(sid);
                    let d = &mut this.panels.design;
                    let next = live.then(|| d.source.clone().zip(d.doc.clone())).flatten();
                    // Leaving for any reason (tab hidden, FigCraft gone) lets the next render restart the loop.
                    if next.is_none() && d.epoch == epoch {
                        d.events_on = false;
                    }
                    next
                }) else {
                    return;
                };
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let (cursor, changed) = source.wait_events(after)?;
                        let comments = if changed { Some(source.comments(&doc)?) } else { None };
                        Ok::<_, Error>((cursor, comments))
                    })
                    .await;
                match res {
                    Ok((cursor, comments)) => {
                        after = Some(cursor);
                        if let Some(c) = comments {
                            let _ = this.update(cx, |this, cx| {
                                if this.panels.design.epoch == epoch {
                                    this.panels.design.comments = c;
                                    cx.notify();
                                }
                            });
                        }
                    }
                    Err(e) => {
                        tracing::debug!(error = %e, "design events failed");
                        cx.background_executor().timer(POLL).await;
                    }
                }
            }
        })
        .detach();
    }

    /// Starts the renders the view needs and the cache lacks: the large frame first, then thumbnails.
    fn design_load_images(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        let (Some(source), Some(outline), Some(doc)) = (d.source.clone(), d.outline.as_ref(), d.doc.clone()) else { return };
        let Some(page) = outline.pages.iter().find(|p| Some(p.id) == d.page) else { return };
        let big = page.frames.iter().find(|f| d.frame == Some(f.id)).map(|f| (f.id, large_scale(f.width)));
        let thumbs = page.frames.iter().take(MAX_THUMBS).map(|f| (f.id, thumb_scale(f.width, f.height)));
        let mut want = Vec::new();
        for (id, scale) in big.into_iter().chain(thumbs) {
            let key = cache_key(&doc, id, outline.revision, scale);
            if !d.images.contains_key(&key) && !d.loading.contains(&key) && !d.failed.contains(&key) {
                want.push((key, id, scale));
            }
        }
        let epoch = d.epoch;
        for (key, id, scale) in want {
            let d = &mut self.panels.design;
            if d.loading.len() >= IN_FLIGHT {
                break;
            }
            d.loading.insert(key.clone());
            let (source, doc) = (source.clone(), doc.clone());
            cx.spawn(async move |this, cx| {
                let png = cx.background_executor().spawn(async move { source.render(&doc, id, scale) }).await;
                let _ = this.update(cx, |this, cx| {
                    let d = &mut this.panels.design;
                    if d.epoch != epoch {
                        return;
                    }
                    d.loading.remove(&key);
                    match png {
                        // gpui decodes the PNG on its own asset thread when the image is first drawn.
                        Ok(bytes) => {
                            d.images.insert(key, Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes)));
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, frame = id, "design frame render failed");
                            d.failed.insert(key);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn design_preview(&mut self, cx: &mut Context<Self>) {
        let d = &self.panels.design;
        let (Some(source), Some(doc)) = (d.source.clone(), d.doc.clone()) else { return };
        let epoch = d.epoch;
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { source.preview(&doc) }).await;
            let _ = this.update(cx, |this, cx| {
                if let (Err(e), true) = (res, this.panels.design.epoch == epoch) {
                    this.panels.design.error = Some(this.i18n.ta("design-error", &[("error", e.to_string().into())]));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Puts a short reference to the selected frame in the composer (the detail comes with #111).
    fn design_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = &self.panels.design;
        let Some(frame) = d.outline.as_ref().zip(d.page).and_then(|(o, pg)| o.pages.iter().find(|p| p.id == pg)).and_then(|p| p.frames.iter().find(|f| d.frame == Some(f.id))) else { return };
        let name = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).map_or_else(String::new, |x| x.name.clone());
        let line = self.i18n.ta("design-ref", &[("doc", name.into()), ("frame", frame.name.clone().into()), ("id", frame.id.to_string().into())]);
        self.composer.update(cx, |s, cx| {
            let cur = s.value().to_string();
            s.set_value(if cur.trim().is_empty() { line } else { format!("{}\n{line}", cur.trim_end()) }, window, cx);
            s.focus(window, cx);
        });
    }
}
