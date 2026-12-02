//! Design: the `FigCraft` document next to the chat (ADR 0026). A thumbnail strip of the page's
//! top-level frames, the selected one large, and the document's comments. Every read of
//! `FigCraft` runs on the background executor; render only looks things up in the cache.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ObjectFit, SharedString, Window, div, img};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use gpui::{MouseButton, Point};
use gpui_component::input::{Input, InputEvent};
use moe_figcraft::{Comment, DocInfo, Error, Layer, Outline, Source, cache_key, fractions, hit, to_page};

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
/// A frame's layer boxes are cached by (doc, frame, revision).
type LayerKey = (String, i64, u64);

/// The open lightbox: what the pointer is over, the picked layer and the comment being placed.
struct Lightbox {
    frame: i64,
    key: LayerKey,
    hover: Option<usize>,
    picked: Option<Layer>,
    /// Style facts of the picked layer; arrive after the click.
    facts: Option<String>,
    comment_mode: bool,
    /// Page coordinates of the pending comment.
    pin: Option<(f64, f64)>,
    error: Option<String>,
    input: gpui::Entity<InputState>,
    /// Where the image is drawn (measured while painting), to map the mouse onto the frame.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    _sub: gpui::Subscription,
}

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
    layers: HashMap<LayerKey, Arc<Vec<Layer>>>,
    layers_loading: HashSet<LayerKey>,
    lb: Option<Lightbox>,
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
            .when(d.frame.is_some(), |b| b.child(action("dz-send", ph!("paper-plane-tilt"), i.t("design-send")).on_click(cx.listener(|this, _, window, cx| this.design_send(None, window, cx)))));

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

    /// A screen in a lightbox over the window: the whole frame at its own proportions. Hovering
    /// outlines the layer under the pointer, a click picks it (and selects it in `FigCraft`),
    /// comment mode pins a comment. The large render and the layer boxes load while it is open.
    fn design_lightbox(&mut self, name: String, key: Key, ratio: f32, window: &mut Window, cx: &mut Context<Self>) {
        let d = &self.panels.design;
        let Some(frame) = d.frame else { return };
        let lkey: LayerKey = (d.doc.clone().unwrap_or_default(), frame, d.outline.as_ref().map_or(0, |o| o.revision));
        let ph = self.i18n.t("design-comment-ph");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(ph));
        let _sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.lb_submit(window, cx);
            }
        });
        self.panels.design.lb = Some(Lightbox { frame, key: lkey.clone(), hover: None, picked: None, facts: None, comment_mode: false, pin: None, error: None, input, bounds: Rc::default(), _sub });
        self.design_load_layers(lkey.clone(), cx);

        let vp = window.viewport_size();
        let zoom = f32::from(z(1.));
        let (max_w, max_h) = (f32::from(vp.width) / zoom * 0.86, f32::from(vp.height) / zoom * 0.72);
        // Fit the frame inside the window, keeping its proportions; the border hugs it.
        let (w, h) = if max_w / ratio <= max_h { (max_w, max_w / ratio) } else { (max_h * ratio, max_h) };
        let entity = cx.entity();
        let i = &self.i18n;
        let (loading, open_l, send_l, cmt_l, add_l, hint_l) = (i.t("design-loading"), i.t("design-open"), i.t("design-send"), i.t("design-comment-mode"), i.t("design-comment-add"), i.t("design-comment-hint"));
        crate::view::open_dialog(window, cx, name, w + 48., move |_, cx| {
            let p = Pal::of(cx);
            let me = entity.read(cx);
            let d = &me.panels.design;
            let pic = d.images.get(&key).cloned();
            let has_path = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).is_some_and(|x| x.path.is_some());
            let layers = d.layers.get(&lkey).cloned().unwrap_or_default();
            let root = layers.first().filter(|l| l.id == frame).cloned();
            let lb = d.lb.as_ref();
            let (hover, picked, comment_mode, pin, error) = lb.map_or((None, None, false, None, None), |l| (l.hover, l.picked.clone(), l.comment_mode, l.pin, l.error.clone()));
            let (input, bounds) = lb.map(|l| (l.input.clone(), l.bounds.clone())).unzip();
            let can_pick = root.is_some() && input.is_some();
            let (e_open, e_send, e_move, e_down, e_cmt, e_add) = (entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone());
            // A box (fractions of the frame) as an absolute-positioned outline over the image.
            let boxed = |l: &Layer, color: gpui::Hsla| {
                let (fx, fy, fw, fh) = fractions(root.as_ref().expect("only with a root"), l);
                div().absolute().left(z(fx as f32 * w)).top(z(fy as f32 * h)).w(z(fw as f32 * w)).h(z(fh as f32 * h)).border_1().border_color(color)
            };
            let mut shot = div()
                .relative()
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
                });
            if let Some(b) = bounds {
                shot = shot.child(gpui::canvas(move |bb, _, _| b.set(bb), |_, (), _, _| {}).absolute().size_full());
            }
            if can_pick {
                shot = shot
                    .on_mouse_move(move |ev, _, cx| {
                        e_move.update(cx, |m, cx| m.lb_hover(ev.position, cx));
                    })
                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                        e_down.update(cx, |m, cx| m.lb_click(ev.position, window, cx));
                    });
            }
            if let Some(l) = picked.as_ref().filter(|_| root.is_some()) {
                shot = shot.child(boxed(l, p.acc).border_2());
            }
            if let Some(l) = hover.and_then(|i| layers.get(i)).filter(|_| root.is_some()) {
                shot = shot.child(boxed(l, p.acc).child(div().absolute().top_0().left_0().px(z(4.)).bg(p.acc).text_size(z(10.)).text_color(gpui::white()).child(l.name.clone())));
            }
            if let (Some((px, py)), Some(r)) = (pin, root.as_ref()) {
                let (fx, fy, _, _) = fractions(r, &Layer { x: px, y: py, w: 0., h: 0., ..r.clone() });
                shot = shot.child(div().absolute().left(z(fx as f32 * w - 6.)).top(z(fy as f32 * h - 6.)).size(z(12.)).rounded_full().bg(p.acc).border_2().border_color(gpui::white()));
            }
            let status = match (&error, &picked, comment_mode) {
                (Some(e), _, _) => div().truncate().text_size(z(12.)).text_color(p.amber).child(e.clone()),
                (None, _, true) => div().truncate().text_size(z(12.)).text_color(p.subtle).child(hint_l.clone()),
                (None, Some(l), false) => div().truncate().text_size(z(12.)).text_color(p.muted).child(l.name.clone()),
                _ => div(),
            };
            v_flex()
                .gap(z(12.))
                .child(shot)
                .when_some(input.filter(|_| pin.is_some()), |c, input| {
                    c.child(
                        h_flex().w_full().gap(z(8.)).child(div().flex_1().child(Input::new(&input).small())).child(gpui_component::button::Button::new("dz-lb-add").primary().small().label(add_l.clone()).on_click(move |_, window, cx| {
                            e_add.update(cx, |m, cx| m.lb_submit(window, cx));
                        })),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap(z(8.))
                        .child(status.flex_1().min_w_0())
                        .when(can_pick, |r| {
                            let b = gpui_component::button::Button::new("dz-lb-comment").small().icon(gpui_component::Icon::empty().path(ph!("chat-circle"))).label(cmt_l.clone());
                            r.child(if comment_mode { b.primary() } else { b.outline() }.on_click(move |_, _, cx| {
                                e_cmt.update(cx, Moe::lb_toggle_comment);
                            }))
                        })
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
                            e_send.update(cx, |m, cx| {
                                let pick = m.panels.design.lb.as_ref().and_then(|lb| lb.picked.clone().map(|l| (l, lb.facts.clone().unwrap_or_default())));
                                m.design_send(pick, window, cx);
                            });
                            window.close_dialog(cx);
                        })),
                )
                .into_any_element()
        });
    }

    /// The cached boxes of the open lightbox's frame, when its root is there.
    fn lb_layers(&self) -> Option<Arc<Vec<Layer>>> {
        let d = &self.panels.design;
        let lb = d.lb.as_ref()?;
        let layers = d.layers.get(&lb.key)?;
        layers.first().is_some_and(|l| l.id == lb.frame).then(|| layers.clone())
    }

    /// A window position inside the drawn image as page coordinates.
    fn lb_point(&self, pos: Point<Pixels>) -> Option<(f64, f64)> {
        let layers = self.lb_layers()?;
        let root = layers.first()?;
        let b = self.panels.design.lb.as_ref()?.bounds.get();
        let f = |p: Pixels| f64::from(f32::from(p));
        Some(to_page((root.x, root.y), (root.w, root.h), (f(b.size.width), f(b.size.height)), (f(pos.x - b.origin.x), f(pos.y - b.origin.y))))
    }

    /// Hit-tests the cached boxes only: no I/O while the mouse moves.
    fn lb_hover(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let over = match (self.panels.design.lb.as_ref().is_some_and(|l| !l.comment_mode), self.lb_point(pos), self.lb_layers()) {
            (true, Some((x, y)), Some(layers)) => hit(&layers, x, y),
            _ => None,
        };
        if let Some(lb) = self.panels.design.lb.as_mut().filter(|l| l.hover != over) {
            lb.hover = over;
            cx.notify();
        }
    }

    fn lb_toggle_comment(&mut self, cx: &mut Context<Self>) {
        if let Some(lb) = self.panels.design.lb.as_mut() {
            lb.comment_mode = !lb.comment_mode;
            (lb.hover, lb.pin, lb.error) = (None, None, None);
            cx.notify();
        }
    }

    /// Comment mode pins the point; otherwise the layer under it is picked and selected in `FigCraft`.
    fn lb_click(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((x, y)), Some(layers)) = (self.lb_point(pos), self.lb_layers()) else { return };
        let d = &mut self.panels.design;
        let Some(lb) = d.lb.as_mut() else { return };
        lb.error = None;
        if lb.comment_mode {
            lb.pin = Some((x, y));
            lb.input.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
            return;
        }
        let Some(layer) = hit(&layers, x, y).map(|i| layers[i].clone()) else { return };
        let (id, doc, epoch, source) = (layer.id, lb.key.0.clone(), d.epoch, d.source.clone());
        lb.picked = Some(layer);
        lb.facts = None;
        cx.notify();
        let Some(source) = source else { return };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    source.select(&doc, id)?;
                    source.layer_facts(&doc, id)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let d = &mut this.panels.design;
                if d.epoch != epoch {
                    return;
                }
                let Some(lb) = d.lb.as_mut().filter(|l| l.picked.as_ref().is_some_and(|p| p.id == id)) else { return };
                match res {
                    Ok(f) => lb.facts = Some(f),
                    Err(e) => {
                        tracing::warn!(error = %e, layer = id, "design layer select failed");
                        lb.error = Some(this.i18n.ta("design-error", &[("error", e.to_string().into())]));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Creates the pending comment as the agent "Moe", then reloads the tab's comment list.
    fn lb_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        let (Some(lb), Some(source), Some(page)) = (d.lb.as_mut(), d.source.clone(), d.page) else { return };
        let text = lb.input.read(cx).value().trim().to_string();
        let Some((x, y)) = lb.pin.filter(|_| !text.is_empty()) else { return };
        lb.pin = None;
        lb.input.update(cx, |s, cx| s.set_value("", window, cx));
        let (doc, frame, epoch) = (lb.key.0.clone(), lb.frame, d.epoch);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    source.add_comment(&doc, page, frame, x, y, &text)?;
                    source.comments(&doc)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let d = &mut this.panels.design;
                if d.epoch != epoch {
                    return;
                }
                match res {
                    Ok(c) => d.comments = c,
                    Err(e) => {
                        tracing::warn!(error = %e, "design comment failed");
                        let msg = this.i18n.ta("design-error", &[("error", e.to_string().into())]);
                        if let Some(lb) = this.panels.design.lb.as_mut() {
                            lb.error = Some(msg);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Fetches the frame's layer boxes once per (doc, frame, revision), off the UI thread.
    fn design_load_layers(&mut self, key: LayerKey, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        let Some(source) = d.source.clone().filter(|s| s.is_app()) else { return };
        if d.layers.contains_key(&key) || !d.layers_loading.insert(key.clone()) {
            return;
        }
        let epoch = d.epoch;
        cx.spawn(async move |this, cx| {
            let k = key.clone();
            let res = cx.background_executor().spawn(async move { source.layers(&k.0, k.1) }).await;
            let _ = this.update(cx, |this, cx| {
                let d = &mut this.panels.design;
                if d.epoch != epoch {
                    return;
                }
                d.layers_loading.remove(&key);
                match res {
                    Ok(l) => {
                        d.layers.insert(key, Arc::new(l));
                    }
                    Err(e) => tracing::warn!(error = %e, "design layers failed"),
                }
                cx.notify();
            });
        })
        .detach();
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
                d.layers.retain(|k, _| k.0 == doc && k.2 == outline.revision);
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

    /// Puts a short reference in the composer: the picked layer (with its style facts) when the
    /// lightbox has one, else the selected frame.
    fn design_send(&mut self, layer: Option<(Layer, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let d = &self.panels.design;
        let Some(frame) = d.outline.as_ref().zip(d.page).and_then(|(o, pg)| o.pages.iter().find(|p| p.id == pg)).and_then(|p| p.frames.iter().find(|f| d.frame == Some(f.id))) else { return };
        let name = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).map_or_else(String::new, |x| x.name.clone());
        let line = match layer {
            Some((l, facts)) => {
                let facts = if facts.is_empty() { facts } else { format!(", {facts}") };
                self.i18n.ta("design-ref-layer", &[("doc", name.into()), ("frame", frame.name.clone().into()), ("fid", frame.id.to_string().into()), ("layer", l.name.into()), ("id", l.id.to_string().into()), ("facts", facts.into())])
            }
            None => self.i18n.ta("design-ref", &[("doc", name.into()), ("frame", frame.name.clone().into()), ("id", frame.id.to_string().into())]),
        };
        self.composer.update(cx, |s, cx| {
            let cur = s.value().to_string();
            s.set_value(if cur.trim().is_empty() { line } else { format!("{}\n{line}", cur.trim_end()) }, window, cx);
            s.focus(window, cx);
        });
    }
}
