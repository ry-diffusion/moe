//! Design: the `FigCraft` document next to the chat (ADR 0026). A thumbnail strip of the page's
//! top-level frames, the selected one large, and the document's comments. Every read of
//! `FigCraft` runs on the background executor; render only looks things up in the cache.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, IntoElement, ObjectFit, SharedString, Window, div, img};
use gpui::component::{WindowExt as _, h_flex, v_flex};
use gpui::{MouseButton, Point};
use gpui::component::input::{Input, InputEvent};
use moe_figcraft::{Comment, DocInfo, Error, Layer, Outline, Source, ZOOM_MAX_REAL, cache_key, clamp_pan, clamp_zoom, fractions, hit, to_page, to_view, zoom_at};

use crate::app::Moe;
use crate::design_ref::DesignDrag;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_5, RAD_SM, RAD_MD, TXT_SM, GLYPH_MD};
use crate::tiles::Pane;
use moe_core::DesignMeta;
use super::*;

const WATCH_IDLE: Duration = Duration::from_secs(30);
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
    /// A layer to pick once the frame's boxes load (opened from a chip).
    want: Option<i64>,
    /// Style facts of the picked layer; arrive after the click.
    facts: Option<String>,
    comment_mode: bool,
    /// Page coordinates of the pending comment.
    pin: Option<(f64, f64)>,
    error: Option<String>,
    /// 1.0 fits the window; the image is panned by `pan` (logical px, <= 0) when zoomed.
    zoom: f32,
    pan: (f32, f32),
    /// Fitted size in logical px and the frame's width in page units (for the render scale).
    size: (f32, f32),
    frame_w: f64,
    frame_h: f64,
    /// The comment whose popover is open.
    open_comment: Option<i64>,
    /// Resolved threads show as pins too when on.
    show_resolved: bool,
    /// Reply box of the open popover.
    reply: gpui::Entity<InputState>,
    /// Takes the ⌘+ / ⌘- / ⌘0 keys.
    focus: gpui::FocusHandle,
    input: gpui::Entity<InputState>,
    /// Where the image is drawn (measured while painting), to map the mouse onto the frame.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    _subs: [gpui::Subscription; 2],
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
    layers: HashMap<LayerKey, Arc<Vec<Layer>>>,
    layers_loading: HashSet<LayerKey>,
    /// Frames whose layer boxes could not be read (their comment pins cannot be placed).
    layers_failed: HashSet<LayerKey>,
    /// A chat chip whose document needs to load before its lightbox can open.
    pending_ref: Option<DesignMeta>,
    lb: Option<Lightbox>,
}

const THUMB_H: f32 = 96.;
const THUMB_RANGE: (f32, f32) = (64., 320.);

/// Thumbnails render in steps of this many logical px of height, so resizing re-renders once per
/// step instead of on every wheel tick.
const THUMB_STEP: f32 = 32.;

/// Render scale of a thumbnail `thumb_h` tall (rounded up to a step): about 1.6 device px per logical px.
fn thumb_scale(w: f64, h: f64, thumb_h: f32) -> f32 {
    let side = w.max(h);
    let th = (thumb_h / THUMB_STEP).ceil() * THUMB_STEP;
    if side <= 0. { 0.2 } else { (f64::from(th) * 1.6 / side).clamp(0.02, 2.) as f32 }
}

/// The best cached render of a frame at any scale (the sharpest), to draw while the wanted one loads.
fn any_scale<'a, V>(images: &'a HashMap<Key, V>, doc: &str, id: i64, rev: u64) -> Option<&'a V> {
    images.iter().filter(|(k, _)| k.0 == doc && k.1 == id && k.2 == rev).max_by_key(|(k, _)| k.3).map(|(_, v)| v)
}

/// The longest side of a render, in px: keeps a tall page under the GPU texture limit (16384) and
/// a PNG of a few hundred MB at most.
pub(crate) const MAX_RENDER_SIDE: f64 = 8192.;

/// The most a frame of `w`×`h` is rendered at.
pub(crate) fn render_cap(w: f64, h: f64) -> f32 {
    let side = w.max(h);
    if side <= 0. { 4. } else { (MAX_RENDER_SIDE / side).min(4.) as f32 }
}

/// The lightbox render: the fit scale times the zoom rounded up (so it re-renders in steps, not
/// on every wheel tick), never past 4x or `MAX_RENDER_SIDE`.
fn lb_scale(w: f64, h: f64, zoom: f32) -> f32 {
    (large_scale(w, h) * zoom.ceil().max(1.)).min(render_cap(w, h))
}

/// Fit to width: about 1400 px wide, never magnified past 2x, and within `MAX_RENDER_SIDE`.
fn large_scale(w: f64, h: f64) -> f32 {
    let fit = if w <= 0. { 1. } else { (1400. / w).clamp(0.05, 2.) as f32 };
    fit.min(render_cap(w, h))
}

/// What dragging a frame (or one of its layers) from the Design tab carries; None if stale.
fn drag_payload(d: &State, frame: i64, layer: Option<&Layer>, preview: Option<Arc<gpui::Image>>) -> Option<DesignDrag> {
    let o = d.outline.as_ref()?;
    let doc = d.doc.clone()?;
    let f = o.pages.iter().flat_map(|p| p.frames.iter()).find(|f| f.id == frame)?;
    let doc_name = d.docs.iter().find(|x| x.id == doc).map_or_else(String::new, |x| x.name.clone());
    let meta = DesignMeta { doc, doc_name, frame, frame_name: f.name.clone(), layer: layer.map(|l| (l.id, l.name.clone())), ..Default::default() };
    let size = layer.map_or((f.width, f.height), |l| (l.w, l.h));
    Some(DesignDrag { meta, revision: o.revision, size, preview })
}

/// "3 min ago" for `FigCraft`'s `created` (seconds since 1970; milliseconds are told apart by size).
fn ago_secs(created: i64) -> String {
    if created <= 0 {
        return String::new();
    }
    let secs = if created > 100_000_000_000 { created / 1000 } else { created };
    moe_host::session::ago(std::time::UNIX_EPOCH + Duration::from_secs(secs.unsigned_abs()))
}

/// A popover card anchored at the viewport point `at`, opening to the left on the right half of
/// the image, kept inside the `size` viewport.
fn pop_card(p: &Pal, id: (&'static str, usize), at: (f32, f32), left: bool, size: (f32, f32)) -> gpui::Stateful<gpui::Div> {
    let x = if left { at.0 - 250. } else { at.0 + 14. };
    v_flex()
        .id(id)
        .absolute()
        .left(z(x.max(4.)))
        .top(z((at.1 - 9.).clamp(4., (size.1 - 90.).max(4.))))
        .w(z(236.))
        .max_h(z((size.1 - 8.).max(60.)))
        .overflow_y_scroll()
        .gap(z(SP_2))
        .p(z(SP_2))
        .rounded(z(RAD_MD))
        .border_1()
        .border_color(p.line)
        .bg(p.content)
        .text_size(z(TXT_SM))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl Moe {
    pub(crate) fn design_panel(&mut self, sid: u64, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        let root = self.project_of(sid).unwrap_or_else(|| self.cwd.clone());
        let scope = (sid, root.clone());
        if self.panels.design.scope.as_ref() != Some(&scope) {
            let epoch = self.panels.design.epoch + 1;
            self.panels.design = State { scope: Some(scope), epoch, ..State::default() };
        }
        if !self.panels.design.busy && self.panels.design.last.is_none_or(|t| t.elapsed() >= POLL) {
            self.design_refresh(root, cx);
        }
        self.design_open_pending_ref(window, cx);
        self.design_load_images(cx);
        let i = &self.i18n;
        let th_ = self.design_thumb_h.unwrap_or(THUMB_H);
        let d = &self.panels.design;

        let chip = |id: SharedString, label: String, on: bool| {
            let sel = id.to_string();
            div()
                .id(id)
                .debug_selector(move || sel.clone())
                .px(z(SP_2))
                .h(z(SP_5))
                .flex()
                .items_center()
                .rounded(z(RAD_SM))
                .cursor_pointer()
                .text_size(z(TXT_SM))
                .text_color(if on { p.text } else { p.subtle })
                .when(on, |d| d.bg(p.sel))
                .hover(move |s| s.bg(p.hover))
                .child(label)
        };
        let mut bar = h_flex().w_full().flex_wrap().gap(z(SP_1)).px(z(SP_2)).py(z(SP_2)).items_center();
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
        for pg in outline.map_or_default(|o| o.pages.as_slice()) {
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
            gpui::component::button::Button::new(id).ghost().small().icon(gpui::component::Icon::empty().path(ic)).tooltip(tip)
        };
        bar = bar
            .child(div().flex_1())
            .child(action("dz-thumb-smaller", ph!("arrow-down"), i.t("design-thumb-smaller")).on_click(cx.listener(|this, _, _, cx| this.design_thumb_step(0.8, cx))))
            .child(action("dz-thumb-bigger", ph!("arrow-up"), i.t("design-thumb-bigger")).on_click(cx.listener(|this, _, _, cx| this.design_thumb_step(1.25, cx))))
            .child(action("dz-refresh", ph!("arrow-clockwise"), i.t("design-refresh")).on_click(cx.listener(|this, _, _, cx| {
                let d = &mut this.panels.design;
                d.images.clear();
                d.failed.clear();
                d.last = None;
                cx.notify();
            })))
            .when(d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).is_some_and(|x| x.path.is_some()), |b| {
                b.child(action("dz-open", ph!("arrow-square-out"), i.t("design-open")).on_click(cx.listener(|this, _, _, cx| {
                    let d = &this.panels.design;
                    if let Some(path) = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).and_then(|x| x.path.clone())
                        && let Err(e) = moe_ui::platform::platform(cx).open_path(path.as_os_str())
                    {
                        tracing::warn!(error = %e, "could not open the design file");
                    }
                })))
            })
            .when(is_app, |b| b.child(action("dz-preview", ph!("play"), i.t("design-preview")).on_click(cx.listener(|this, _, _, cx| this.design_preview(cx)))))
            .when(d.frame.is_some(), |b| b.child(action("dz-send", ph!("paper-plane-tilt"), i.t("design-send")).on_click(cx.listener(|this, _, window, cx| this.design_send(None, window, cx)))));

        let frames = outline.zip(d.page).and_then(|(o, pg)| o.pages.iter().find(|x| x.id == pg)).map_or_default(|x| x.frames.clone());
        let (doc, rev) = (d.doc.clone().unwrap_or_default(), outline.map_or(0, |o| o.revision));
        let th = th_;
        let mut strip = h_flex().flex_wrap().gap(z(SP_3)).p(z(SP_2)).items_start();
        for f in frames.iter().take(MAX_THUMBS) {
            let key = cache_key(&doc, f.id, rev, thumb_scale(f.width, f.height, th));
            let on = d.frame == Some(f.id);
            let fid = f.id;
            // Fixed height, width from the frame's proportions: the border hugs the image.
            let ratio = if f.height > 0. && f.width > 0. { (f.width / f.height) as f32 } else { 16. / 9. };
            let tw = (th * ratio).clamp(th * 0.5, th * 3.);
            let open_n = d.comments.iter().filter(|c| c.frame == Some(f.id) && !c.resolved).count();
            let thumb_im = d.images.get(&key).or_else(|| any_scale(&d.images, &doc, f.id, rev)).cloned();
            let drag = drag_payload(d, fid, None, thumb_im.clone());
            let thumb = match &thumb_im {
                Some(im) => img(im.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                None => div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("design-loading")).into_any_element(),
            };
            strip = strip.child(
                v_flex()
                    .id(SharedString::from(format!("dz-th-{fid}")))
                    .debug_selector(move || format!("dz-th-{fid}"))
                    .w(z(tw))
                    .flex_none()
                    .gap(z(SP_1))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.design_lightbox(fid, window, cx);
                        cx.notify();
                    }))
                    .when_some(drag, |t, dr| t.on_drag(dr, |dr, _, _, cx| cx.new(|_| dr.clone())))
                    .child(
                        div()
                            .w(z(tw))
                            .h(z(th))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(z(RAD_SM))
                            .overflow_hidden()
                            .border_1()
                            .border_color(if on { p.acc } else { p.line })
                            .when(on, gpui::Styled::border_2)
                            .child(thumb)
                            .when(open_n > 0, |c| {
                                c.relative().child(
                                    div().absolute().top(z(SP_1)).right(z(SP_1)).min_w(z(GLYPH_MD)).h(z(GLYPH_MD)).px(z(SP_1)).flex().items_center().justify_center().rounded_full().bg(p.acc).text_size(z(TXT_SM)).text_color(gpui::white()).child(open_n.to_string()),
                                )
                            }),
                    )
                    .child(div().w_full().truncate().text_size(z(TXT_SM)).text_color(if on { p.text } else { p.muted }).child(f.name.clone())),
            );
        }
        // Open threads that have no pin to show: no frame or position, or a frame whose boxes failed to load.
        let unpinned: Vec<(Option<i64>, String)> = d
            .comments
            .iter()
            .filter(|c| !c.resolved && (c.frame.is_none() || c.pos.is_none() || c.frame.is_some_and(|f| d.layers_failed.contains(&(doc.clone(), f, rev)))))
            .map(|c| (c.frame, format!("{}: {}", c.author, moe_core::one_line(&c.text))))
            .collect();
        v_flex()
            .size_full()
            .child(bar)
            .when_some(d.error.clone(), |c, e| c.child(div().px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_SM)).text_color(p.amber).child(e)))
            .child(
                // The screens as a grid that scrolls; a click opens one in the lightbox.
                v_flex()
                    .id("dz-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                        // ⌘/Ctrl + wheel over the grid resizes the thumbnails.
                        if ev.modifiers.platform || ev.modifiers.control {
                            this.design_thumb_step((f32::from(ev.delta.pixel_delta(gpui::px(16.)).y) / 200.).exp(), cx);
                            cx.stop_propagation();
                        }
                    }))
                    .when(!frames.is_empty(), |c| c.child(strip))
                    .when(!unpinned.is_empty(), |c| {
                        let mut col = v_flex().gap(z(SP_1)).px(z(SP_3)).py(z(SP_2)).border_t_1().border_color(p.line).child(
                            div().text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.muted).child(format!("{} ({})", i.t("design-comments"), unpinned.len())),
                        );
                        for (n, (frame, text)) in unpinned.iter().take(8).enumerate() {
                            let frame = *frame;
                            col = col.child(
                                div()
                                    .id(("dz-unpinned", n))
                                    .debug_selector(move || format!("dz-unpinned-{n}"))
                                    .truncate()
                                    .text_size(z(TXT_SM))
                                    .text_color(p.text)
                                    .when(frame.is_some(), gpui::Styled::cursor_pointer)
                                    .child(text.clone())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(f) = frame {
                                            this.design_lightbox(f, window, cx);
                                        }
                                    })),
                            );
                        }
                        c.child(col)
                    })
                    .when(outline.is_some() && frames.is_empty(), |c| c.child(div().p(z(SP_3)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("design-empty-page")))),
            )
            .into_any_element()
    }

    /// Grows or shrinks the grid thumbnails by `factor`, within `THUMB_RANGE`.
    fn design_thumb_step(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.design_thumb_h = Some((self.design_thumb_h.unwrap_or(THUMB_H) * factor).clamp(THUMB_RANGE.0, THUMB_RANGE.1));
        // Saved once the scrolling stops, not on every tick.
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
        cx.notify();
    }

    /// A screen in a lightbox over the window: the whole frame at its own proportions, zoomable
    /// (wheel with ⌘/Ctrl, the buttons) and pannable (wheel). Hovering outlines the layer under the
    /// pointer, a click picks it (and selects it in `FigCraft`), comment mode pins a comment, and
    /// the frame's comments show as pins that open a popover. The render and layer boxes load while it is open.
    fn design_lightbox(&mut self, frame: i64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let d = &mut self.panels.design;
        let Some((page, f)) = d.outline.as_ref().and_then(|o| o.pages.iter().find_map(|p| p.frames.iter().find(|f| f.id == frame).map(|f| (p.id, f.clone())))) else { return false };
        let (doc, rev) = (d.doc.clone().unwrap_or_default(), d.outline.as_ref().map_or(0, |o| o.revision));
        (d.page, d.frame) = (Some(page), Some(frame));
        let lkey: LayerKey = (doc.clone(), frame, rev);
        let ratio = if f.height > 0. && f.width > 0. { (f.width / f.height) as f32 } else { 16. / 9. };
        let ph = self.i18n.t("design-comment-ph");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(ph));
        let _sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.lb_submit(window, cx);
            }
        });

        let vp = window.viewport_size();
        let zoom = f32::from(z(SP_1));
        let (max_w, max_h) = (f32::from(vp.width) / zoom * 0.86, f32::from(vp.height) / zoom * 0.72);
        // Fit the frame inside the window, keeping its proportions; the border hugs it.
        let (w, h) = if max_w / ratio <= max_h { (max_w, max_w / ratio) } else { (max_h * ratio, max_h) };
        let reply_ph = self.i18n.t("design-comment-reply-ph");
        let reply = cx.new(|cx| InputState::new(window, cx).placeholder(reply_ph));
        let _sub2 = cx.subscribe_in(&reply, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.lb_reply(window, cx);
            }
        });
        let focus = cx.focus_handle();
        let focus_after = focus.clone();
        self.panels.design.lb = Some(Lightbox {
            frame, key: lkey.clone(), hover: None, picked: None, want: None, facts: None, comment_mode: false, pin: None, error: None, zoom: 1., pan: (0., 0.), size: (w, h), frame_w: f.width, frame_h: f.height, open_comment: None, show_resolved: false, reply, focus, input, bounds: Rc::default(), _subs: [_sub, _sub2],
        });
        self.design_load_layers(lkey.clone(), cx);

        let base = cache_key(&doc, frame, rev, large_scale(f.width, f.height));
        let entity = cx.entity();
        let i = &self.i18n;
        let (loading, open_l, send_l, cmt_l, add_l, hint_l) = (i.t("design-loading"), i.t("design-open"), i.t("design-send"), i.t("design-comment-mode"), i.t("design-comment-add"), i.t("design-comment-hint"));
        let fit_l = i.t("design-zoom-fit-label");
        let (zin_l, zout_l, zfit_l, z100_l) = (i.t("design-zoom-in"), i.t("design-zoom-out"), i.t("design-zoom-fit"), i.t("design-zoom-100"));
        let (reply_l, resolve_l, reopen_l, showres_l) = (i.t("design-comment-reply"), i.t("design-comment-resolve"), i.t("design-comment-reopen"), i.t("design-comment-show-resolved"));
        crate::view::open_dialog(window, cx, f.name.clone(), w + 48., move |_, cx| {
            let p = Pal::of(cx);
            let me = entity.read(cx);
            let d = &me.panels.design;
            let Some(lb) = d.lb.as_ref().filter(|l| l.frame == frame) else { return div().into_any_element() };
            let (zoom, pan, lb_w) = (lb.zoom, lb.pan, lb.frame_w);
            let (zw, zh) = (w * zoom, h * zoom);
            let pic = d.images.get(&cache_key(&doc, frame, rev, lb_scale(lb.frame_w, lb.frame_h, zoom))).or_else(|| d.images.get(&base)).cloned();
            let has_path = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).is_some_and(|x| x.path.is_some());
            let layers = d.layers.get(&lkey).cloned().unwrap_or_default();
            let root = layers.first().filter(|l| l.id == frame).cloned();
            let (hover, picked, comment_mode, pin, error, open_comment, show_resolved) = (lb.hover, lb.picked.clone(), lb.comment_mode, lb.pin, lb.error.clone(), lb.open_comment, lb.show_resolved);
            let (reply_in, focus) = (lb.reply.clone(), lb.focus.clone());
            let (input, bounds) = (lb.input.clone(), lb.bounds.clone());
            let can_pick = root.is_some();
            let (e_open, e_send, e_move, e_down, e_cmt, e_add, e_wheel, e_zin, e_zout, e_zfit, e_z100, e_key, e_res) =
                (entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone(), entity.clone());
            // A box (fractions of the frame) as an absolute-positioned outline over the image.
            let boxed = |l: &Layer, color: gpui::Hsla| {
                let (fx, fy, fw, fh) = fractions(root.as_ref().expect("only with a root"), l);
                div().absolute().left(z(fx as f32 * zw)).top(z(fy as f32 * zh)).w(z(fw as f32 * zw)).h(z(fh as f32 * zh)).border_1().border_color(color)
            };
            // Fraction of the frame a page point falls at.
            let at = |r: &Layer, (x, y): (f64, f64)| {
                let (fx, fy, _, _) = fractions(r, &Layer { x, y, w: 0., h: 0., ..r.clone() });
                (fx as f32, fy as f32)
            };
            let mut shot = div()
                .debug_selector(|| "dz-lb-image".into())
                .absolute()
                .left(z(pan.0))
                .top(z(pan.1))
                .w(z(zw))
                .h(z(zh))
                .flex()
                .items_center()
                .justify_center()
                .child(match pic {
                    Some(im) => img(im).size_full().object_fit(ObjectFit::Fill).into_any_element(),
                    None => div().text_size(z(TXT_SM)).text_color(p.subtle).child(loading.clone()).into_any_element(),
                })
                .child(gpui::canvas(move |bb, _, _| bounds.set(bb), |_, (), _, _| {}).absolute().size_full());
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
                shot = shot.child(boxed(l, p.acc).child(div().absolute().top_0().left_0().px(z(SP_1)).bg(p.acc).text_size(z(TXT_SM)).text_color(gpui::white()).child(l.name.clone())));
            }
            if let (Some(pt), Some(r)) = (pin, root.as_ref()) {
                let (fx, fy) = at(r, pt);
                shot = shot.child(div().absolute().left(z(fx * zw - 6.)).top(z(fy * zh - 6.)).size(z(SP_3)).rounded_full().bg(p.acc).border_2().border_color(gpui::white()));
            }
            let e_pinch = entity.clone();
            let mut view = div()
                .relative()
                .w(z(w))
                .h(z(h))
                .rounded(z(RAD_MD))
                .overflow_hidden()
                .border_1()
                .border_color(p.line)
                .bg(p.fill)
                .child(shot)
                .on_scroll(move |ev, _, cx| {
                    e_wheel.update(cx, |m, cx| m.lb_wheel(ev, cx));
                })
                .on_pinch(move |ev, _, cx| {
                    e_pinch.update(cx, |m, cx| m.lb_zoom_by(1. + ev.delta, Some(ev.position), cx));
                });
            // The frame's comments as numbered pins, outside `shot` so they keep their size when zoomed.
            let threads: Vec<&Comment> = d.comments.iter().filter(|c| c.frame == Some(frame)).collect();
            let mut popover: Option<gpui::AnyElement> = None;
            for (n, c) in threads.iter().enumerate() {
                let (Some(pt), Some(r)) = (c.pos, root.as_ref()) else { continue };
                if c.resolved && !show_resolved && open_comment != Some(c.id) {
                    continue;
                }
                let (fx, fy) = at(r, pt);
                let (px_, py_) = to_view((fx, fy), pan, (w, h), zoom);
                if !(0. ..=w).contains(&px_) || !(0. ..=h).contains(&py_) {
                    continue;
                }
                let (e_pin, cid) = (entity.clone(), c.id);
                view = view.child(
                    div()
                        .id(("dz-pin", n))
                        .debug_selector(move || format!("dz-pin-{n}"))
                        .absolute()
                        .left(z(px_ - 9.))
                        .top(z(py_ - 9.))
                        .size(z(GLYPH_MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .bg(if c.resolved { p.subtle } else { p.acc })
                        .border_1()
                        .border_color(gpui::white())
                        .text_size(z(TXT_SM))
                        .text_color(gpui::white())
                        .child((n + 1).to_string())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, _, cx| {
                            e_pin.update(cx, |m, cx| m.lb_toggle_popover(cid, cx));
                        }),
                );
                if open_comment == Some(c.id) {
                    let mut card = pop_card(&p, ("dz-pop", n), (px_, py_), fx > 0.55, (w, h)).child(
                        h_flex().gap(z(SP_2)).child(div().flex_1().truncate().font_weight(FontWeight::MEDIUM).text_color(p.text).child(c.author.clone())).child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(ago_secs(c.created))),
                    );
                    card = card.child(div().text_color(p.text).child(c.text.clone()));
                    for r in &c.replies {
                        card = card.child(
                            v_flex()
                                .pl(z(SP_2))
                                .border_l_1()
                                .border_color(p.line)
                                .child(h_flex().gap(z(SP_2)).child(div().flex_1().truncate().text_size(z(TXT_SM)).text_color(p.muted).child(r.author.clone())).child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(ago_secs(r.created))))
                                .child(div().text_color(p.text).child(r.text.clone())),
                        );
                    }
                    let (e_rep, e_res) = (entity.clone(), entity.clone());
                    let resolved = c.resolved;
                    popover = Some(
                        card.child(div().child(Input::new(&reply_in).small()))
                            .child(
                                h_flex()
                                    .gap(z(SP_2))
                                    .child(gpui::component::button::Button::new("dz-reply").primary().small().label(reply_l.clone()).on_click(move |_, window, cx| {
                                        e_rep.update(cx, |m, cx| m.lb_reply(window, cx));
                                    }))
                                    .child(gpui::component::button::Button::new("dz-resolve").outline().small().label(if resolved { reopen_l.clone() } else { resolve_l.clone() }).on_click(move |_, _, cx| {
                                        e_res.update(cx, |m, cx| m.lb_resolve(cid, !resolved, cx));
                                    })),
                            )
                            .into_any_element(),
                    );
                }
            }
            // The new comment's popover, at the clicked point.
            if let (Some(pt), Some(r)) = (pin, root.as_ref()) {
                let (fx, fy) = at(r, pt);
                let (px_, py_) = to_view((fx, fy), pan, (w, h), zoom);
                let e_add = e_add.clone();
                popover = Some(
                    pop_card(&p, ("dz-pop-new", 0), (px_, py_), fx > 0.55, (w, h))
                        .child(div().child(Input::new(&input).small()))
                        .child(gpui::component::button::Button::new("dz-lb-add").primary().small().label(add_l.clone()).on_click(move |_, window, cx| {
                            e_add.update(cx, |m, cx| m.lb_submit(window, cx));
                        }))
                        .into_any_element(),
                );
            }
            if let Some(pop) = popover {
                view = view.child(pop);
            }
            let status = match (&error, &picked, comment_mode) {
                (Some(e), _, _) => div().truncate().text_size(z(TXT_SM)).text_color(p.amber).child(e.clone()).into_any_element(),
                (None, _, true) => div().truncate().text_size(z(TXT_SM)).text_color(p.subtle).child(hint_l.clone()).into_any_element(),
                (None, Some(l), false) => {
                    let preview = d.doc.as_deref().and_then(|doc| any_scale(&d.images, doc, frame, d.outline.as_ref()?.revision)).cloned();
                    let drag = drag_payload(d, frame, Some(l), preview);
                    div()
                        .id("dz-lb-layer")
                        .debug_selector(|| "dz-lb-layer".into())
                        .truncate()
                        .text_size(z(TXT_SM))
                        .text_color(p.muted)
                        .child(l.name.clone())
                        .when_some(drag, |t, dr| {
                            t.cursor_grab().on_drag(dr, |dr, _, window, cx| {
                                window.close_dialog(cx);
                                cx.new(|_| dr.clone())
                            })
                        })
                        .into_any_element()
                }
                _ => div().into_any_element(),
            };
            let zicon = |id: &'static str, ic: &'static str, tip: String| gpui::component::button::Button::new(id).ghost().small().icon(gpui::component::Icon::empty().path(ic)).tooltip(tip);
            let zlabel = |id: &'static str, label: String, tip: String| gpui::component::button::Button::new(id).ghost().small().label(label).tooltip(tip);
            let fit = zoom <= 1.0001;
            let pct = format!("{:.0}%", zoom * w / (lb_w as f32).max(1.) * 100.);
            v_flex()
                .gap(z(SP_3))
                .track_focus(&focus)
                .on_key_down(move |ev, _, cx| {
                    e_key.update(cx, |m, cx| m.lb_key(ev, cx));
                })
                .child(view)
                .child(
                    h_flex()
                        .w_full()
                        .gap(z(SP_2))
                        .child(div().flex_1().min_w_0().child(status))
                        .child(zicon("dz-lb-zout", ph!("magnifying-glass-minus"), zout_l.clone()).on_click(move |_, _, cx| {
                            e_zout.update(cx, |m, cx| m.lb_zoom_by(1. / 1.5, None, cx));
                        }))
                        .child(zlabel("dz-lb-zfit", if fit { fit_l.clone() } else { pct.clone() }, zfit_l.clone()).on_click(move |_, _, cx| {
                            e_zfit.update(cx, |m, cx| m.lb_zoom_by(0., None, cx));
                        }))
                        .child(zicon("dz-lb-zin", ph!("magnifying-glass-plus"), zin_l.clone()).on_click(move |_, _, cx| {
                            e_zin.update(cx, |m, cx| m.lb_zoom_by(1.5, None, cx));
                        }))
                        .child(zlabel("dz-lb-z100", "100%".into(), z100_l.clone()).on_click(move |_, _, cx| {
                            e_z100.update(cx, |m, cx| m.lb_zoom_reset(true, cx));
                        }))
                        .child({ let b = gpui::component::button::Button::new("dz-lb-showres").small().label(showres_l.clone()); if show_resolved { b.outline() } else { b.ghost() } }.on_click(move |_, _, cx| {
                            e_res.update(cx, Moe::lb_show_resolved);
                        }))
                        .when(can_pick, |r| {
                            let b = gpui::component::button::Button::new("dz-lb-comment").small().icon(gpui::component::Icon::empty().path(ph!("chat-circle"))).label(cmt_l.clone());
                            r.child(if comment_mode { b.primary() } else { b.outline() }.on_click(move |_, _, cx| {
                                e_cmt.update(cx, Moe::lb_toggle_comment);
                            }))
                        })
                        .when(has_path, |r| {
                            r.child(gpui::component::button::Button::new("dz-lb-open").outline().small().icon(gpui::component::Icon::empty().path(ph!("arrow-square-out"))).label(open_l.clone()).on_click(move |_, _, cx| {
                                let me = e_open.read(cx);
                                let d = &me.panels.design;
                                if let Some(path) = d.doc.as_ref().and_then(|id| d.docs.iter().find(|x| &x.id == id)).and_then(|x| x.path.clone())
                                    && let Err(e) = moe_ui::platform::platform(cx).open_path(path.as_os_str())
                                {
                                    tracing::warn!(error = %e, "could not open the design file");
                                }
                            }))
                        })
                        .child(gpui::component::button::Button::new("dz-lb-send").primary().small().icon(gpui::component::Icon::empty().path(ph!("paper-plane-tilt"))).label(send_l.clone()).on_click(move |_, window, cx| {
                            e_send.update(cx, |m, cx| {
                                let pick = m.panels.design.lb.as_ref().and_then(|lb| lb.picked.clone().map(|l| (l, lb.facts.clone().unwrap_or_default())));
                                m.design_send(pick, window, cx);
                            });
                            window.close_dialog(cx);
                        })),
                )
                .into_any_element()
        });
        // After open_dialog: it focuses the dialog's own handle, which would leave the zoom keys
        // off the focus path. Deferred so the lightbox is in the tree when focus lands on it.
        window.defer(cx, move |window, cx| focus_after.focus(window, cx));
        true
    }

    fn lb_toggle_popover(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(lb) = self.panels.design.lb.as_mut() {
            lb.open_comment = if lb.open_comment == Some(id) { None } else { Some(id) };
            lb.pin = None;
            cx.notify();
        }
    }

    fn lb_show_resolved(&mut self, cx: &mut Context<Self>) {
        if let Some(lb) = self.panels.design.lb.as_mut() {
            lb.show_resolved = !lb.show_resolved;
            cx.notify();
        }
    }

    /// Replies to the open thread as the user, then reloads the comments.
    fn lb_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.panels.design.lb.as_ref().and_then(|l| l.open_comment) else { return };
        let Some(lb) = self.panels.design.lb.as_ref() else { return };
        let text = lb.reply.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        lb.reply.update(cx, |s, cx| s.set_value("", window, cx));
        self.lb_comment_op(move |src, doc| src.reply_comment(doc, id, &text, None), cx);
    }

    fn lb_resolve(&mut self, id: i64, resolved: bool, cx: &mut Context<Self>) {
        self.lb_comment_op(move |src, doc| src.resolve_comment(doc, id, resolved, None), cx);
    }

    /// Runs a comment command off the UI thread, then re-reads the comments (errors show in the lightbox).
    fn lb_comment_op(&mut self, op: impl FnOnce(&Source, &str) -> Result<(), Error> + Send + 'static, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        let (Some(source), Some(doc)) = (d.source.clone(), d.doc.clone()) else { return };
        let epoch = d.epoch;
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { op(&source, &doc)?; source.comments(&doc) }).await;
            let _ = this.update(cx, |this, cx| this.design_comment_result(epoch, res, cx));
        })
        .detach();
    }

    fn design_comment_result(&mut self, epoch: u64, res: Result<Vec<Comment>, Error>, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        if d.epoch != epoch {
            return;
        }
        match res {
            Ok(c) => d.comments = c,
            Err(e) => {
                tracing::warn!(error = %e, "design comment failed");
                let msg = self.i18n.ta("design-error", &[("error", e.to_string().into())]);
                if let Some(lb) = self.panels.design.lb.as_mut() {
                    lb.error = Some(msg);
                }
            }
        }
        cx.notify();
    }

    /// The largest zoom (fit = 1) that shows the frame at 800% of its real size.
    fn lb_zoom_max(lb: &Lightbox) -> f32 {
        (ZOOM_MAX_REAL * lb.frame_w as f32 / lb.size.0.max(1.)).max(1.)
    }

    /// Zooms to `zoom` (clamped) keeping the point under `at` (window px; the view's centre when
    /// None) where it is; the pan stays inside the image.
    fn lb_zoom_to(&mut self, zoom: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(lb) = self.panels.design.lb.as_mut() else { return };
        let (size, old) = (lb.size, lb.zoom);
        let new = clamp_zoom(zoom, Self::lb_zoom_max(lb));
        // Viewport coordinates: the image's box origin is the viewport origin + pan.
        let at = match at {
            Some(pos) => {
                let b = lb.bounds.get();
                let k = f32::from(z(SP_1));
                (f32::from(pos.x - b.origin.x) / k + lb.pan.0, f32::from(pos.y - b.origin.y) / k + lb.pan.1)
            }
            None => (size.0 / 2., size.1 / 2.),
        };
        lb.pan = zoom_at(lb.pan, size, old, new, at);
        lb.zoom = new;
        cx.notify();
    }

    fn lb_zoom_by(&mut self, factor: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if let Some(z0) = self.panels.design.lb.as_ref().map(|l| l.zoom) {
            self.lb_zoom_to(z0 * factor, at, cx);
        }
    }

    /// Back to fit (`zoom` 1), or to 100%: one image pixel per logical pixel.
    fn lb_zoom_reset(&mut self, actual: bool, cx: &mut Context<Self>) {
        let z1 = self.panels.design.lb.as_ref().map_or(1., |l| if actual { l.frame_w as f32 / l.size.0.max(1.) } else { 1. });
        self.lb_zoom_to(z1, None, cx);
    }

    /// ⌘/Ctrl + wheel zooms under the pointer, the plain wheel (two-finger drag) pans.
    fn lb_wheel(&mut self, ev: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        let delta = ev.delta.pixel_delta(gpui::px(16.));
        if ev.modifiers.platform || ev.modifiers.control {
            self.lb_zoom_by((f32::from(delta.y) / 120.).exp(), Some(ev.position), cx);
        } else if let Some(lb) = self.panels.design.lb.as_mut() {
            let k = f32::from(z(SP_1));
            lb.pan = clamp_pan((lb.pan.0 + f32::from(delta.x) / k, lb.pan.1 + f32::from(delta.y) / k), lb.size, lb.zoom);
            cx.notify();
        }
    }

    fn lb_key(&mut self, ev: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        if !(ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control) {
            return;
        }
        match ev.keystroke.key.as_str() {
            "=" | "+" => self.lb_zoom_by(1.25, None, cx),
            "-" => self.lb_zoom_by(0.8, None, cx),
            "0" => self.lb_zoom_reset(false, cx),
            _ => {}
        }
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
        (lb.error, lb.open_comment) = (None, None);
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

    /// Creates the pending comment as the user, then reloads the tab's comment list.
    fn lb_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        let (Some(lb), Some(page)) = (d.lb.as_mut(), d.page) else { return };
        let text = lb.input.read(cx).value().trim().to_string();
        let Some((x, y)) = lb.pin.filter(|_| !text.is_empty()) else { return };
        lb.pin = None;
        lb.input.update(cx, |s, cx| s.set_value("", window, cx));
        let frame = lb.frame;
        cx.notify();
        self.lb_comment_op(move |src, doc| src.add_comment(doc, page, frame, x, y, &text, None), cx);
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
                        let picked = d.lb.as_mut().filter(|lb| lb.key == key).and_then(|lb| lb.want.take()).and_then(|id| l.iter().find(|layer| layer.id == id).cloned());
                        if let Some(picked) = picked
                            && let Some(lb) = d.lb.as_mut().filter(|lb| lb.key == key)
                        {
                            lb.picked = Some(picked);
                        }
                        d.layers.insert(key, Arc::new(l));
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "design layers failed");
                        d.layers_failed.insert(key);
                    }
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
    fn design_refresh(&mut self, root: PathBuf, cx: &mut Context<Self>) {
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
                this.design_refreshed(res, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn design_refreshed(&mut self, res: Result<(Arc<Source>, Vec<DocInfo>, String, Outline, Vec<Comment>), Error>, cx: &mut Context<Self>) {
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
                let frames = outline.pages.iter().find(|p| Some(p.id) == d.page).map_or_default(|p| p.frames.as_slice());
                d.frame = d.frame.filter(|f| frames.iter().any(|x| x.id == *f)).or(frames.first().map(|f| f.id));
                d.source = Some(source);
                d.docs = docs;
                d.doc = Some(doc);
                d.outline = Some(outline);
                d.comments = comments;
            }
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
                let Ok((projects, panel_doc)) = this.update(cx, |this, _| (this.projects().to_vec(), this.panels.design.doc.clone())) else { return };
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
            && self.panels.design.doc == panel_doc
        {
            self.panels.design.comments = c;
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
                match this.update_in(cx, |this, window, cx| this.design_open_frame(&doc, frame, window, cx)) {
                    Ok(false) => {}
                    _ => return,
                }
            }
            tracing::warn!(doc, frame, "compare: the design document did not load");
        })
        .detach();
    }

    /// One step of [`Self::compare_design`]; true when it is over (opened, or the frame is gone).
    fn design_open_frame(&mut self, doc: &str, frame: i64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let d = &mut self.panels.design;
        let Some(id) = d.docs.iter().find(|x| x.id == doc || x.path.as_ref().is_some_and(|p| p.to_string_lossy() == doc)).map(|x| x.id.clone()) else { return false };
        if d.doc.as_ref() != Some(&id) {
            *d = State { scope: d.scope.take(), epoch: d.epoch + 1, source: d.source.take(), docs: std::mem::take(&mut d.docs), doc: Some(id), ..State::default() };
            cx.notify();
            return false;
        }
        if d.outline.is_none() {
            return false;
        }
        let shown = self.design_lightbox(frame, window, cx);
        cx.notify();
        shown || self.panels.design.outline.is_some()
    }

    /// Starts the renders the view needs and the cache lacks: the large frame first, then thumbnails.
    fn design_load_images(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.panels.design;
        let (Some(source), Some(outline), Some(doc)) = (d.source.clone(), d.outline.as_ref(), d.doc.clone()) else { return };
        let Some(page) = outline.pages.iter().find(|p| Some(p.id) == d.page) else { return };
        let th = self.design_thumb_h.unwrap_or(THUMB_H);
        let big = page.frames.iter().find(|f| d.frame == Some(f.id)).map(|f| (f.id, large_scale(f.width, f.height)));
        // The open lightbox's frame at the zoomed scale too, so zooming in sharpens the picture.
        let zoomed = d.lb.as_ref().map(|l| (l.frame, lb_scale(l.frame_w, l.frame_h, l.zoom)));
        let thumbs = page.frames.iter().take(MAX_THUMBS).map(|f| (f.id, thumb_scale(f.width, f.height, th)));
        let wanted: Vec<(i64, f32)> = big.into_iter().chain(zoomed).chain(thumbs).collect();
        // Drop renders nobody wants any more, but only for frames whose thumbnail is loaded: until
        // then an old scale is what the grid draws.
        let keep: HashSet<Key> = wanted.iter().map(|&(id, sc)| cache_key(&doc, id, outline.revision, sc)).collect();
        let ready: HashSet<i64> = page.frames.iter().take(MAX_THUMBS).filter(|f| d.images.contains_key(&cache_key(&doc, f.id, outline.revision, thumb_scale(f.width, f.height, th)))).map(|f| f.id).collect();
        d.images.retain(|k, _| keep.contains(k) || !ready.contains(&k.1));
        let mut want = Vec::new();
        for (id, scale) in wanted {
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

    /// Open the Design pane on a chat reference, loading its document first when needed.
    pub fn design_open_ref(&mut self, m: &DesignMeta, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let root = self.project_of(sid).unwrap_or_else(|| self.cwd.clone());
        let scope = (sid, root);
        if self.panels.design.scope.as_ref() != Some(&scope) {
            let epoch = self.panels.design.epoch.wrapping_add(1);
            self.panels.design = State { scope: Some(scope), epoch, doc: Some(m.doc.clone()), pending_ref: Some(m.clone()), ..State::default() };
        }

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

        let d = &self.panels.design;
        if !d.docs.is_empty() && !d.docs.iter().any(|doc| doc.id == m.doc) {
            tracing::info!(doc = %m.doc, frame = m.frame, "design chip: document is not available in the open FigCraft source");
            if changed {
                cx.notify();
            }
            return;
        }
        let ready = d.doc.as_deref() == Some(&m.doc)
            && d.outline.as_ref().is_some_and(|o| o.pages.iter().any(|p| p.frames.iter().any(|f| f.id == m.frame)));
        if ready {
            self.panels.design.pending_ref = None;
            if self.design_open_ref_now(m, window, cx) {
                return;
            }
        }

        reset_for_ref(&mut self.panels.design, m);
        cx.notify();
    }

    fn design_open_pending_ref(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.panels.design.pending_ref.clone() else { return };
        if self.panels.design.busy {
            return;
        }
        let ready = self.panels.design.doc.as_deref() == Some(&m.doc)
            && self.panels.design.outline.as_ref().is_some_and(|o| o.pages.iter().any(|p| p.frames.iter().any(|f| f.id == m.frame)));
        if ready {
            self.panels.design.pending_ref = None;
            if !self.design_open_ref_now(&m, window, cx) {
                tracing::info!(doc = %m.doc, frame = m.frame, "design chip: frame is no longer available");
            }
        } else if self.panels.design.last.is_some() {
            self.panels.design.pending_ref = None;
            tracing::info!(doc = %m.doc, frame = m.frame, "design chip: frame is not available in FigCraft");
        }
    }

    fn design_open_ref_now(&mut self, m: &DesignMeta, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.panels.design.doc.as_deref() != Some(&m.doc) || !self.design_lightbox(m.frame, window, cx) {
            return false;
        }
        if let Some(id) = m.layer.as_ref().map(|l| l.0) {
            let d = &mut self.panels.design;
            let cached = d.lb.as_ref().and_then(|lb| d.layers.get(&lb.key)).and_then(|ls| ls.iter().find(|x| x.id == id).cloned());
            if let Some(lb) = d.lb.as_mut() {
                (lb.picked, lb.want) = if cached.is_some() { (cached, None) } else { (None, Some(id)) };
            }
        }
        cx.notify();
        true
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

/// Resets `Design` state for loading another document/ref while preserving scope, source, and
/// known docs, clearing `ticking`, `loading`, and `layers_loading` so the poll loop and renders restart.
fn reset_for_ref(d: &mut State, m: &DesignMeta) {
    *d = State {
        scope: d.scope.take(),
        epoch: d.epoch.wrapping_add(1),
        source: d.source.take(),
        docs: std::mem::take(&mut d.docs),
        doc: Some(m.doc.clone()),
        pending_ref: Some(m.clone()),
        ..State::default()
    };
}

/// What the characterization tests (card #704) read of the panel's state; plain values, so they stay valid when the state moves.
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

/// A document to seed into the panel, as `FigCraft` would have answered.
#[cfg(test)]
pub(crate) struct SeedDoc {
    pub docs: Vec<DocInfo>,
    pub doc: String,
    pub outline: Outline,
    pub comments: Vec<Comment>,
    /// Layer boxes per frame (the first is the frame's own).
    pub layers: Vec<(i64, Vec<Layer>)>,
}

#[cfg(test)]
impl Moe {
    /// Puts a read of `FigCraft` in the panel for `sid` as if the first refresh had just answered (no source: nothing is fetched).
    pub(crate) fn design_seed(&mut self, sid: u64, seed: SeedDoc) {
        let root = self.project_of(sid).unwrap_or_else(|| self.cwd.clone());
        let rev = seed.outline.revision;
        let page = seed.outline.pages.first().map(|p| p.id);
        let frame = seed.outline.pages.first().and_then(|p| p.frames.first()).map(|f| f.id);
        let layers = seed.layers.into_iter().map(|(f, l)| ((seed.doc.clone(), f, rev), Arc::new(l))).collect();
        self.panels.design = State {
            scope: Some((sid, root)),
            epoch: 1,
            last: Some(Instant::now()),
            docs: seed.docs,
            doc: Some(seed.doc),
            outline: Some(seed.outline),
            page,
            frame,
            comments: seed.comments,
            layers,
            ..State::default()
        };
    }

    /// Keeps the seeded read fresh (a refresh waits for 5 s after `last`).
    pub(crate) fn design_touch(&mut self) {
        self.panels.design.last = Some(Instant::now());
    }

    pub(crate) fn design_snap(&self) -> DesignSnap {
        let d = &self.panels.design;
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
    fn thumb_scale_moves_in_steps_not_per_pixel() {
        let a = thumb_scale(1000., 800., 97.);
        assert_eq!(a, thumb_scale(1000., 800., 128.));
        assert!(thumb_scale(1000., 800., 129.) > a);
    }

    #[test]
    fn a_tall_frame_never_renders_past_the_side_cap() {
        for (w, h, zoom) in [(1440., 10000., 1.), (1440., 10000., 8.), (390., 40000., 3.), (100., 100., 8.)] {
            for sc in [lb_scale(w, h, zoom), large_scale(w, h)] {
                assert!(f64::from(sc) * w.max(h) <= MAX_RENDER_SIDE + 1., "{w}x{h} z{zoom} -> {sc}");
            }
        }
        // A normal frame keeps today's behaviour.
        assert_eq!(large_scale(1400., 900.), 1.);
        assert_eq!(lb_scale(1400., 900., 2.), 2.);
    }

    #[test]
    fn any_scale_draws_the_sharpest_cached_render() {
        let mut m: HashMap<Key, &str> = HashMap::new();
        m.insert(cache_key("d", 1, 5, 0.1), "small");
        m.insert(cache_key("d", 1, 5, 0.4), "big");
        m.insert(cache_key("d", 1, 6, 0.9), "other revision");
        m.insert(cache_key("d", 2, 5, 0.9), "other frame");
        assert_eq!(any_scale(&m, "d", 1, 5), Some(&"big"));
        assert_eq!(any_scale(&m, "d", 3, 5), None);
    }

    #[test]
    fn drag_payload_captures_frame_and_picked_layer_identity() {
        let state = State {
            doc: Some("doc-1".into()),
            docs: vec![DocInfo { id: "doc-1".into(), name: "Prototype".into(), path: None, active: true }],
            outline: Some(Outline {
                pages: vec![moe_figcraft::Page { id: 4, name: "Page".into(), frames: vec![moe_figcraft::Frame { id: 9, name: "Checkout".into(), width: 400., height: 800. }] }],
                current_page: Some(4),
                revision: 12,
            }),
            ..State::default()
        };
        let layer = Layer { id: 15, name: "Pay button".into(), kind: "button".into(), x: 0., y: 0., w: 10., h: 10. };

        let frame_drag = drag_payload(&state, 9, None, None).expect("frame in outline");
        assert_eq!((frame_drag.meta.doc.as_str(), frame_drag.meta.doc_name.as_str(), frame_drag.meta.frame, frame_drag.meta.frame_name.as_str()), ("doc-1", "Prototype", 9, "Checkout"));
        assert_eq!(frame_drag.revision, 12);
        assert_eq!(frame_drag.size, (400., 800.));
        assert_eq!(frame_drag.meta.layer, None);

        let layer_drag = drag_payload(&state, 9, Some(&layer), None).expect("layer in frame");
        assert_eq!(layer_drag.meta.layer, Some((15, "Pay button".into())));
        assert_eq!(layer_drag.size, (10., 10.));
        assert!(drag_payload(&state, 99, None, None).is_none());
    }

    #[test]
    fn reset_for_ref_clears_ticking_and_in_flight_slots() {
        let mut state = State {
            scope: Some((1, PathBuf::from("/tmp/repo"))),
            epoch: 3,
            docs: vec![DocInfo { id: "doc-2".into(), name: "Mobile".into(), path: None, active: false }],
            doc: Some("doc-1".into()),
            ticking: true,
            busy: true,
            last: Some(Instant::now()),
            loading: HashSet::from([cache_key("doc-1", 1, 1, 1.0)]),
            layers_loading: HashSet::from([("doc-1".into(), 1, 1)]),
            ..State::default()
        };
        let target = DesignMeta { doc: "doc-2".into(), frame: 7, frame_name: "Home".into(), ..Default::default() };

        reset_for_ref(&mut state, &target);

        assert_eq!(state.epoch, 4);
        assert_eq!(state.scope, Some((1, PathBuf::from("/tmp/repo"))));
        assert_eq!(state.docs.len(), 1);
        assert_eq!(state.doc.as_deref(), Some("doc-2"));
        assert_eq!(state.pending_ref, Some(target));
        assert!(!state.ticking);
        assert!(!state.busy);
        assert!(state.last.is_none());
        assert_eq!(state.loading.len(), 0);
        assert_eq!(state.layers_loading.len(), 0);
    }
}
