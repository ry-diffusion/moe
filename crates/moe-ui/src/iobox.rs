//! The Input/Output blocks of an expanded tool row: language choice, compaction, the scroll box
//! that keeps the wheel to itself, and the reusable full-screen dialog (title + body + close).

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{AnyElement, App, ClipboardItem, ElementId, IntoElement, ScrollHandle, Window, div, prelude::*};
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::text::{TextView, TextViewStyle};
use gpui::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui::{img, ObjectFit};
use moe_core::{Img, Tool};
use moe_i18n::I18n;
use std::sync::Arc;

use moe_core::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, RAD_MD, RAD_SM, TXT_BASE, TXT_SM};
use crate::kit::eid;
use crate::ui::Ui;

/// Lines of Input shown in the row before it is cut with "…".
pub const INPUT_LINES: usize = 3;

/// The extension of the file a Read/Edit/Write title names (its last word), if any.
fn path_ext(title: &str) -> Option<&str> {
    let (_, ext) = title.split_whitespace().last()?.rsplit_once('.')?;
    (!ext.is_empty() && ext.len() <= 6 && ext.chars().all(|c| c.is_ascii_alphanumeric())).then_some(ext)
}

fn looks_like_diff(text: &str) -> bool {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    text.lines().any(|l| l.starts_with("@@ ")) || (lines.clone().count() >= 2 && lines.any(|l| l.starts_with("+++ ") || l.starts_with("--- ")))
}

/// The fence language a tool's text is highlighted with ("" = plain). `input`: the Input box, not the Output.
pub fn lang_for(t: &Tool, text: &str, input: bool) -> String {
    let by_ext = || {
        path_ext(&t.title).map(|e| match e.to_ascii_lowercase().as_str() {
            "rs" => "rust".into(),
            "ts" => "typescript".into(),
            "py" => "python".into(),
            "zsh" => "bash".into(),
            "yml" => "yaml".into(),
            e => e.to_string(),
        })
    };
    if !input && looks_like_diff(text) {
        return "diff".into();
    }
    if t.command.is_some() || t.kind == "execute" {
        return if input { "bash".into() } else { String::new() };
    }
    if t.server.is_some() || t.input.is_some() {
        let s = text.trim_start();
        return if s.starts_with('{') || s.starts_with('[') { "json".into() } else { String::new() };
    }
    by_ext().unwrap_or_default()
}

/// The Input text of a tool: its shell command, or an MCP call's arguments as pretty JSON.
pub fn input_text(t: &Tool) -> Option<String> {
    t.command.as_deref().map(moe_core::text::display_command).or_else(|| t.server.as_ref().and(t.input.as_ref()).and_then(moe_core::ToolInput::pretty))
}

/// At most `max` lines; when cut, the shown lines plus a "…" line.
pub fn compact(text: &str, max: usize) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return (text.to_string(), false);
    }
    (format!("{}\n…", lines[..max].join("\n")), true)
}

/// A fenced block whose fence outgrows any backtick run inside the text.
pub fn fence(text: &str, lang: &str) -> String {
    let run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let f = "`".repeat((run + 1).max(3));
    format!("{f}{lang}\n{text}\n{f}")
}

/// Highlighted, selectable mono text (the markdown renderer's fenced-code highlighting).
pub fn code(id: ElementId, text: &str, lang: &str) -> TextView {
    let clean = moe_core::ansi::strip_ansi(text);
    let block = gpui::StyleRefinement::default().rounded(z(RAD_MD));
    TextView::markdown(id, fence(&clean, lang)).style(TextViewStyle::default().code_block(block)).selectable(true)
}

/// Highlighted, selectable mono text with no inner card/border/language badge — for inline
/// command inputs that already live inside a card alongside a `$ ` prompt prefix.
pub fn code_inline(id: ElementId, text: &str, lang: &str) -> TextView {
    let block = gpui::StyleRefinement::default()
        .bg(gpui::transparent_black())
        .border_0()
        .p_0()
        .m_0()
        .rounded_none();
    TextView::markdown(id, fence(text, lang))
        .style(TextViewStyle::default().code_block(block))
        .code_block_actions(|_, _, _| gpui::Empty)
        .selectable(true)
}

thread_local! { static HANDLES: RefCell<HashMap<String, ScrollHandle>> = RefCell::default(); }

/// A box scrolling on its own: the wheel is consumed here while the box can still move that way,
/// so the virtualized transcript under it stays put (gpui's list runs its handler after children's).
pub fn scroll_box(key: String, max_h: f32, child: impl IntoElement) -> AnyElement {
    let handle = HANDLES.with(|h| h.borrow_mut().entry(key.clone()).or_default().clone());
    let probe = handle.clone();
    div()
        .id(ElementId::Name(key.into()))
        .max_h(z(max_h))
        .overflow_y_scroll()
        .track_scroll(&handle)
        .on_scroll(move |ev, window, cx| {
            let (off, max) = (probe.offset().y, probe.max_offset().y);
            let up = ev.delta.pixel_delta(window.line_height()).y > gpui::px(0.);
            // The box's own handler has already moved it: the tick that reaches an edge is still its.
            if max > gpui::px(0.) && if up { off < gpui::px(0.) } else { off > -max } {
                cx.stop_propagation();
            }
        })
        .child(child)
        .into_any_element()
}

/// A modal with a title, a body and the standard close (×, Esc, click outside). Card #71's image
/// viewer reuses it.
pub fn open_dialog(window: &mut Window, cx: &mut App, title: String, w: f32, body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) {
    let bg = Pal::of(cx).content;
    // Solid: the theme background is transparent so the window blur shows behind the sidebar.
    open_dialog_with(window, cx, move |d, window, cx| d.bg(bg).title(title.clone()).w(z(w)).child(dialog_body(body(window, cx), cx)));
}

/// Every plain dialog opens through here (card #620): it enters and leaves with the library's fade + settle, whose curve
/// and distance come from `crate::motion` (see `apply_tokens`). Under Reduce motion the surface is instant and only
/// the body fades (see [`dialog_body`]).
pub fn open_dialog_with(window: &mut Window, cx: &mut App, build: impl Fn(gpui::component::dialog::Dialog, &mut Window, &mut App) -> gpui::component::dialog::Dialog + 'static) {
    use gpui::component::dialog::DialogEntrance;
    window.open_dialog(cx, move |d, w, cx| {
        let entrance = if crate::motion::Motion::reduce(cx) { DialogEntrance::None } else { DialogEntrance::FadeSlide };
        build(d, w, cx).entrance(entrance)
    });
}

/// The body of a dialog: under Reduce motion it fades in over [`crate::motion::REDUCED_FADE`]; otherwise untouched
/// (the surface carries the motion).
pub fn dialog_body(body: impl IntoElement, cx: &App) -> AnyElement {
    if crate::motion::Motion::reduce(cx) {
        crate::motion::enter(div().child(body.into_any_element()), "dialog-body", crate::motion::Kind::Crossfade, cx)
    } else {
        body.into_any_element()
    }
}

/// Suggested filename for downloading an image (`moe-YYYYMMDD-HHMMSS.<ext>`).
pub fn suggested_image_name(mime: &str, unix_secs: u64) -> String {
    let ext = match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant's civil_from_days (UTC).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("moe-{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}.{ext}")
}

/// Opens an image in-app with the picture fitted to the dialog plus Open (system app) and
/// Download (native save dialog) buttons (card #71).
pub fn open_image_dialog(
    window: &mut Window,
    cx: &mut App,
    trigger: &str,
    texture: std::sync::Arc<gpui::Image>,
    image: moe_core::Img,
    title: String,
    open_label: String,
    download_label: String,
) {
    let bg = Pal::of(cx).content;
    let aspect = imagesize::blob_size(&image.bytes).ok().map(|s| (s.width as f32, s.height as f32));
    let kind = crate::morph::Kind::Image { texture: texture.clone(), aspect };
    crate::morph::open(window, cx, trigger, kind, move |d, _, cx, probe| {
        let p = Pal::of(cx);
        let (im_open, im_dl) = (image.clone(), image.clone());
        let (open_l, dl_l) = (open_label.clone(), download_label.clone());
        // The picture's box is sized from the content width measured at the last layout (a first
        // guess before it), keeps the aspect and never exceeds the natural size: nothing is
        // cropped and the box is exactly the image, so it is also the morph target.
        let max_h = f32::from(z(560.));
        let picture: AnyElement = match aspect {
            Some(nat) => {
                let (w, h) = crate::morph::fit_size(nat, (probe.avail_w(780.), max_h));
                div()
                    .relative()
                    .debug_selector(|| "morph-picture".to_string())
                    .w(gpui::px(w))
                    .h(gpui::px(h))
                    .rounded(z(RAD_MD))
                    .overflow_hidden()
                    .bg(p.fill)
                    .child(gpui::img(texture.clone()).size_full().object_fit(gpui::ObjectFit::Contain))
                    .child(probe.mark_box())
                    .into_any_element()
            }
            None => div()
                .relative()
                .debug_selector(|| "morph-picture".to_string())
                .max_h(gpui::px(max_h))
                .rounded(z(RAD_MD))
                .overflow_hidden()
                .child(gpui::img(texture.clone()).max_w_full().max_h(gpui::px(max_h)).object_fit(gpui::ObjectFit::Contain))
                .child(probe.mark_box())
                .into_any_element(),
        };
        let body = v_flex()
            .gap(z(SP_3))
            .items_center()
            .child(div().relative().w_full().flex().justify_center().child(probe.mark_avail()).child(picture))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(z(SP_2))
                    .child(
                        Button::new("img-dlg-open")
                            .outline()
                            .small()
                            .icon(Icon::empty().path(ph!("arrow-square-out")))
                            .label(open_l)
                            .on_click(move |_, _, cx| crate::artifacts::open_image(&im_open, cx)),
                    )
                    .child(
                        Button::new("img-dlg-dl")
                            .small()
                            .icon(Icon::empty().path(ph!("download-simple")))
                            .label(dl_l)
                            .on_click(move |_, _, cx| {
                                let bytes = im_dl.bytes.clone();
                                let now = crate::time::SystemTime::now().duration_since(crate::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                                let name = suggested_image_name(&im_dl.mime, now);
                                let platform = crate::platform::platform(cx);
                                let rx = platform.pick_new_path(cx, &platform.downloads_dir(), Some(&name));
                                cx.spawn(async move |_| {
                                    if let Some(dest) = rx.await
                                        && let Err(e) = std::fs::write(&dest, &*bytes)
                                    {
                                        tracing::warn!(path = %dest.display(), error = %e, "could not save image");
                                    }
                                })
                                .detach();
                            }),
                    ),
            )
            .into_any_element();
        d.bg(bg).title(title.clone()).w(z(860.)).child(body)
    });
}

/// What a click on a picture opens (card #738): the viewer over the whole window with the conversation's gallery, or the old dialog
/// with `MOE_LIGHTBOX=0`.
pub struct ImageClick {
    pub trigger: String,
    pub tex: Arc<gpui::Image>,
    pub image: Img,
    pub gallery: std::rc::Rc<Vec<crate::lightbox::Pic>>,
    pub labels: crate::lightbox::Labels,
    pub title: String,
    pub open_label: String,
    pub download_label: String,
}

impl ImageClick {
    fn new(ui: &Ui, i: &I18n, trigger: String, tex: Arc<gpui::Image>, image: Img) -> Self {
        Self {
            trigger,
            tex,
            image,
            gallery: ui.gallery_pics(),
            labels: crate::lightbox::labels(i),
            title: i.t("img-dialog-title"),
            open_label: i.t("img-open"),
            download_label: i.t("img-download"),
        }
    }

    pub fn open(&self, window: &mut Window, cx: &mut App) {
        if crate::lightbox::enabled() {
            let req = crate::lightbox::Request {
                pics: self.gallery.clone(),
                img: self.image.clone(),
                tex: self.tex.clone(),
                name: self.title.clone().into(),
                trigger: self.trigger.clone(),
                labels: self.labels.clone(),
            };
            crate::lightbox::open(window, cx, req);
        } else {
            open_image_dialog(window, cx, &self.trigger, self.tex.clone(), self.image.clone(), self.title.clone(), self.open_label.clone(), self.download_label.clone());
        }
    }
}

/// The tool's full Input and Output, each scrollable, selectable and copyable.
pub fn open_tool_dialog(window: &mut Window, cx: &mut App, title: String, sections: Vec<(String, String, String)>, k: u64) {
    open_dialog(window, cx, title, 900., move |_, cx| {
        let p = Pal::of(cx);
        v_flex().gap(z(SP_3)).children(sections.iter().enumerate().map(|(n, (label, text, lang))| {
            let copy = text.clone();
            v_flex().gap(z(SP_2))
                .child(h_flex().justify_between().items_center()
                    .child(div().text_size(z(TXT_BASE)).text_color(p.text).child(label.clone()))
                    .child(Button::new(("io-copy", k * 4 + n as u64)).ghost().xsmall().icon(Icon::empty().path(ph!("copy-simple")))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))))
                .child(scroll_box(format!("io-dlg-{k}-{n}"), 360., code(ElementId::Name(format!("io-dlg-t-{k}-{n}").into()), text, lang)))
        })).into_any_element()
    });
}

/// Modal dialog showing text/code/diff with Copy and optional action button (e.g. Symbol Map or Diff).
pub fn open_preview_dialog(
    window: &mut Window,
    cx: &mut App,
    title: String,
    text: String,
    lang: &'static str,
    copy_label: String,
    action: Option<(String, std::sync::Arc<dyn Fn(&mut Window, &mut App) + Send + Sync>)>,
) {
    open_dialog(window, cx, title, 860., move |_, _| {
        let t_copy = text.clone();
        let copy_lbl = copy_label.clone();
        let act = action.clone();
        v_flex()
            .gap(z(SP_3))
            .child(scroll_box("preview-dlg-scroll".into(), 480., code(ElementId::Name("preview-dlg-code".into()), &text, lang)))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(z(SP_2))
                    .child(
                        Button::new("preview-dlg-copy")
                            .outline()
                            .small()
                            .icon(Icon::empty().path(ph!("copy-simple")))
                            .label(copy_lbl)
                            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t_copy.clone()))),
                    )
                    .when_some(act, |d, (label, f)| {
                        d.child(
                            Button::new("preview-dlg-act")
                                .small()
                                .label(label)
                                .on_click(move |_, window, cx| {
                                    f(window, cx);
                                    window.close_dialog(cx);
                                }),
                        )
                    }),
            )
            .into_any_element()
    });
}

impl Ui {
    /// The composer's attachment tile (card C-2 replaces it); conversation images use `image_block`. Hover shows a larger preview, click opens an in-app dialog
    /// with Open (system viewer) and Download (save as).
    /// An image the decoder has no texture for falls back to the "[Image]" text.
    pub fn thumb(&self, i: &I18n, image: &Img, max: f32, p: &Pal) -> AnyElement {
        let Some(t) = self.texture_cached(image) else {
            return div().text_color(p.muted).child(i.ta("queue-images", &[("n", 1u64.into())])).into_any_element();
        };
        let (preview, pal) = (t.clone(), *p);
        let key = (Arc::as_ptr(&image.bytes).cast::<u8>() as u64).wrapping_mul(31).wrapping_add(max as u64);
        let trigger = format!("thumb-{key}");
        let tracker = crate::morph::tracker(trigger.clone());
        let click = ImageClick::new(self, i, trigger, t.clone(), image.clone());
        div().id(eid("thumb", key))
            .relative().flex_none().rounded(z(RAD_MD)).overflow_hidden().border_1().border_color(p.border).cursor_pointer()
            .child(match imagesize::blob_size(&image.bytes) {
                // The box takes the image's own proportions, so the border hugs it.
                Ok(sz) if sz.width > 0 && sz.height > 0 => {
                    let k = (max / sz.width as f32).min(max / sz.height as f32).min(1.);
                    img(t).w(z(sz.width as f32 * k)).h(z(sz.height as f32 * k))
                }
                _ => img(t).max_w(z(max)).max_h(z(max)).object_fit(ObjectFit::Contain),
            })
            .child(tracker)
            .tooltip(move |_, cx| cx.new(|_| crate::artifacts::ImgPreview(preview.clone(), pal)).into())
            .on_click(move |_, window, cx| click.open(window, cx))
            .into_any_element()
    }
}

impl Ui {
    /// The pictures of a tool line, small, at the line's right edge (card #734): each as tall as the line with its own proportions (at
    /// most [`crate::chat_look::THUMB_MAX_W`] wide, cropped to fill), side by side, at most [`crate::chat_look::THUMB_MAX`] and a
    /// "+N" for the rest. A thumbnail's box has its size before the picture is decoded (the decode runs off the UI thread and the box
    /// is filled when it lands), so the line never moves. A click opens the picture in the viewer.
    pub fn line_thumbs(&self, i: &I18n, images: &[&Img], p: &Pal) -> Option<AnyElement> {
        use crate::chat_look::{THUMB_H, THUMB_MAX, THUMB_MAX_W};
        if images.is_empty() {
            return None;
        }
        let (p, radius) = (*p, self.look().thumb_radius);
        let cells = images.iter().take(THUMB_MAX).enumerate().map(|(n, image)| {
            let w = match imagesize::blob_size(&image.bytes) {
                Ok(sz) if sz.width > 0 && sz.height > 0 => (THUMB_H * sz.width as f32 / sz.height as f32).clamp(THUMB_H, THUMB_MAX_W),
                _ => THUMB_H,
            };
            let key = (Arc::as_ptr(&image.bytes).cast::<u8>() as u64).wrapping_mul(31).wrapping_add(7);
            let cell = div().id(eid("line-thumb", key)).debug_selector(move || format!("line-thumb-{n}")).relative().flex_none().w(z(w)).h(z(THUMB_H)).rounded(z(radius)).overflow_hidden().bg(p.fill);
            // No texture yet (still loading, or the bytes are no picture): the empty box keeps the place.
            let Some(t) = self.texture_cached(image) else { return cell.into_any_element() };
            let trigger = format!("thumb-{key}");
            let click = ImageClick::new(self, i, trigger.clone(), t.clone(), (*image).clone());
            cell.cursor_pointer()
                .child(img(t).size_full().object_fit(ObjectFit::Cover))
                .child(div().absolute().size_full().rounded(z(radius)).border_1().border_color(p.line))
                .child(crate::morph::tracker(trigger.clone()))
                .on_click(move |_, window, cx| {
                    // The line under the thumbnail folds and opens on a click: this one is the picture's.
                    cx.stop_propagation();
                    click.open(window, cx);
                })
                .into_any_element()
        });
        let more = images.len().saturating_sub(THUMB_MAX);
        Some(
            h_flex()
                .debug_selector(|| "line-thumbs".into())
                .flex_none()
                .gap(z(SP_1))
                .items_center()
                .children(cells)
                .when(more > 0, |d| d.child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(format!("+{more}"))))
                .into_any_element(),
        )
    }
}

/// Tallest an image in the conversation grows (logical px, before zoom): Claude's own cap.
pub const IMAGE_MAX_H: f32 = 448.;

/// The box a conversation image takes in a column `col` px wide: aspect kept, never cut, never past
/// [`IMAGE_MAX_H`], never enlarged past its natural size. `None` when the header can't be read.
pub fn image_box(bytes: &[u8], col: f32) -> Option<(f32, f32)> {
    image_box_in(bytes, col, IMAGE_MAX_H)
}

/// Box of a picture that fits `col` x `max_h`, aspect kept, never enlarged.
pub fn image_box_in(bytes: &[u8], col: f32, max_h: f32) -> Option<(f32, f32)> {
    let sz = imagesize::blob_size(bytes).ok().filter(|s| s.width > 0 && s.height > 0)?;
    Some(crate::morph::fit_size((sz.width as f32, sz.height as f32), (col, max_h)))
}

/// Tallest a picture in a strip of several grows, and the empty box of an unreadable one.
pub const STRIP_H: f32 = 240.;
const PLACEHOLDER_W: f32 = 240.;
const PLACEHOLDER_H: f32 = 160.;

impl Ui {
    /// Pictures that come together (card #676, I-2): one picture is the plain `image_block`; several are
    /// one horizontal strip that scrolls sideways (no wrapping), each picture whole in a cell of at most
    /// `col` x [`STRIP_H`], and an optional caption under it. Reverting the layout means calling
    /// `image_block` in a wrapping row again from the three callers.
    pub fn image_strip(&self, i: &I18n, images: &[Img], col: f32, caption: Option<&str>, p: &Pal) -> AnyElement {
        let body = match images {
            [one] => self.image_block(i, one, col, p),
            _ => h_flex().debug_selector(|| "image-strip".to_string()).id("image-strip").w_full().min_w_0().gap(z(SP_2)).items_start().overflow_x_scroll()
                .children(images.iter().map(|im| self.image_cell(i, im, col, STRIP_H, p))).into_any_element(),
        };
        match caption {
            Some(c) => v_flex().w_full().min_w_0().gap(z(SP_1)).child(body).child(div().debug_selector(|| "image-caption".to_string()).text_size(z(TXT_SM)).text_color(p.muted).child(c.to_string())).into_any_element(),
            None => body,
        }
    }

    /// The one conversation image (agent reply, user message, tool result, artifact): a box of the
    /// picture's own proportions in a column `col` px wide, at most 448 px tall, `contain` (never
    /// cropped), a 1 px ring instead of a coloured border and the small corner radius. The box keeps
    /// its ratio while the texture is not there yet, so nothing jumps when it lands. Hover shows a
    /// larger preview (a Moe extra); click opens the dialog with the morph.
    pub fn image_block(&self, i: &I18n, image: &Img, col: f32, p: &Pal) -> AnyElement {
        self.image_cell(i, image, col, IMAGE_MAX_H, p)
    }

    /// `image_block` in a box of at most `col` x `max_h` px (the strip's slide size).
    fn image_cell(&self, i: &I18n, image: &Img, col: f32, max_h: f32, p: &Pal) -> AnyElement {
        let boxed = image_box_in(&image.bytes, col, max_h);
        let Some(t) = self.texture_cached(image) else {
            // Loading, or the bytes are no picture: a box of the picture's proportions (160x240 when the header is unreadable) with a short caption.
            let known = boxed.is_some();
            let (w, h) = boxed.unwrap_or((PLACEHOLDER_W.min(col), PLACEHOLDER_H.min(max_h)));
            let caption = i.t(if known { "image-loading" } else { "image-failed" });
            return div().debug_selector(|| "image-block".to_string()).flex_none().w(z(w)).max_w_full().aspect_ratio(w / h).rounded(z(RAD_SM)).bg(p.fill)
                .border_1().border_color(p.line).flex().items_center().justify_center().overflow_hidden()
                .child(div().px(z(SP_2)).text_size(z(TXT_SM)).text_color(p.muted).child(caption)).into_any_element();
        };
        let (preview, pal) = (t.clone(), *p);
        let key = (Arc::as_ptr(&image.bytes).cast::<u8>() as u64).wrapping_mul(31).wrapping_add(col as u64);
        let trigger = format!("thumb-{key}");
        let tracker = crate::morph::tracker(trigger.clone());
        let click = ImageClick::new(self, i, trigger, t.clone(), image.clone());
        let frame = div().id(eid("thumb", key)).debug_selector(|| "image-block".to_string()).relative().flex_none().rounded(z(RAD_SM)).overflow_hidden().cursor_pointer();
        let frame = match boxed {
            Some((w, h)) => frame.w(z(w)).max_w_full().aspect_ratio(w / h).child(img(t).size_full().object_fit(ObjectFit::Contain)),
            None => frame.child(img(t).max_w(z(col)).max_h(z(max_h)).object_fit(ObjectFit::Contain)),
        };
        frame
            // The ring is painted over the picture: it takes no room and never shifts the box.
            .child(div().absolute().size_full().rounded(z(RAD_SM)).border_1().border_color(p.line))
            .child(tracker)
            .tooltip(move |_, cx| cx.new(|_| crate::artifacts::ImgPreview(preview.clone(), pal)).into())
            .on_click(move |_, window, cx| click.open(window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Render, TestAppContext, px, size};

    /// A PNG header declaring `w`x`h` (enough for `imagesize`; the pixels never decode).
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        b
    }

    fn tool(kind: &str, title: &str) -> Tool {
        Tool { id: String::new(), title: title.into(), kind: kind.into(), status: moe_core::ToolStatus::Done, command: None, output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] }
    }

    #[test]
    fn language_follows_the_tool() {
        assert_eq!(lang_for(&tool("execute", "ls"), "ls -la", true), "bash");
        assert_eq!(lang_for(&tool("execute", "ls"), "total 0", false), "");
        assert_eq!(lang_for(&tool("execute", "git diff"), "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b", false), "diff");
        assert_eq!(lang_for(&tool("read", "Read /w/src/main.rs"), "fn main() {}", false), "rust");
        assert_eq!(lang_for(&tool("read", "Read /w/Makefile"), "all:", false), "");
        let mut mcp = tool("other", "list tasks");
        mcp.server = Some("board".into());
        assert_eq!(lang_for(&mcp, "{\"a\": 1}", true), "json");
        assert_eq!(lang_for(&mcp, "plain words", false), "");
    }

    /// A wide picture takes the column's width, a tall one stops at the cap, a tiny one stays tiny.
    #[test]
    fn image_box_wide_tall_and_tiny() {
        let wide = png(2000, 500);
        assert_eq!(image_box(&wide, 744.), Some((744., 186.)));
        let tall = png(600, 1800);
        let (w, h) = image_box(&tall, 744.).unwrap();
        assert_eq!(h, IMAGE_MAX_H);
        assert!((w / h - 1. / 3.).abs() < 1e-4);
        assert_eq!(image_box(&png(16, 12), 744.), Some((16., 12.)));
        assert_eq!(image_box(b"not an image", 744.), None);
    }

    struct BlockHost {
        ui: Ui,
        image: moe_core::Img,
        col: f32,
    }

    impl Render for BlockHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = Pal::of(cx);
            div().w(z(self.col)).child(self.ui.image_block(&I18n::new(moe_i18n::Lang::En), &self.image, self.col, &p))
        }
    }

    /// Painted, the box is the computed one — in a narrow column too, and the same before and after
    /// the texture lands (no jump).
    #[gpui::test]
    fn image_block_paints_the_computed_box(cx: &mut TestAppContext) {
        cx.update(gpui::component::init);
        for (iw, ih, col) in [(2000, 500, 744.), (600, 1800, 744.), (16, 12, 744.), (2000, 500, 300.)] {
            let bytes = png(iw, ih);
            let want = image_box(&bytes, col).unwrap();
            let image = moe_core::Img::new("image/png", bytes);
            for warm in [false, true] {
                let img = image.clone();
                let (_, vcx) = cx.add_window_view(move |_, _| {
                    let mut ui = Ui::default();
                    if warm {
                        ui.texture(&img);
                    }
                    BlockHost { ui, image: img, col }
                });
                vcx.simulate_resize(size(px(1000.), px(800.)));
                vcx.run_until_parked();
                vcx.update(|w, cx| w.draw(cx).clear(cx));
                let got = vcx.debug_bounds("image-block").expect("block painted");
                let z = f32::from(z(1.));
                let (gw, gh) = (f32::from(got.size.width) / z, f32::from(got.size.height) / z);
                assert!((gw - want.0).abs() < 1. && (gh - want.1).abs() < 1., "{iw}x{ih} in {col} (warm {warm}): {gw}x{gh}, want {want:?}");
            }
        }
    }

    struct StripHost {
        ui: Ui,
        images: Vec<moe_core::Img>,
    }

    impl Render for StripHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = Pal::of(cx);
            div().w(z(600.)).child(self.ui.image_strip(&I18n::new(moe_i18n::Lang::En), &self.images, 600., Some("legenda"), &p))
        }
    }

    /// Paints `images` in a 600 px column; returns (strip bounds, block bounds, caption bounds) in logical px (w, h).
    fn paint_strip(cx: &mut TestAppContext, images: Vec<moe_core::Img>, warm: bool) -> (Option<(f32, f32)>, Option<(f32, f32)>, Option<(f32, f32)>) {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(move |_, _| {
            let mut ui = Ui::default();
            if warm {
                images.iter().for_each(|im| drop(ui.texture(im)));
            }
            StripHost { ui, images }
        });
        vcx.simulate_resize(size(px(1000.), px(800.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let k = f32::from(z(1.));
        let mut get = |sel: &'static str| vcx.debug_bounds(sel).map(|b| (f32::from(b.size.width) / k, f32::from(b.size.height) / k));
        (get("image-strip"), get("image-block"), get("image-caption"))
    }

    fn pics(n: usize) -> Vec<moe_core::Img> {
        // Alternating landscape / portrait / square so every cell shape is met.
        (0..n).map(|k| { let (w, h) = [(2000, 500), (600, 1800), (400, 400)][k % 3]; moe_core::Img::new("image/png", png(w, h)) }).collect()
    }

    /// One picture is the plain block (no strip); the caption slot sits under it.
    #[gpui::test]
    fn strip_of_one_is_the_plain_block(cx: &mut TestAppContext) {
        let (strip, block, cap) = paint_strip(cx, pics(1), true);
        assert!(strip.is_none());
        let (w, h) = block.expect("block");
        assert!((w - 600.).abs() < 1. && (h - 150.).abs() < 1., "{w}x{h}");
        assert!(cap.is_some());
    }

    /// Three and nine pictures stay one row: the strip is as wide as the column and never taller than a
    /// cell (so nothing wrapped); every picture is whole (a cell is its own box, never cut).
    #[gpui::test]
    fn strip_of_three_and_nine_is_one_row(cx: &mut TestAppContext) {
        for n in [3, 9] {
            for warm in [false, true] {
                let (strip, _, cap) = paint_strip(cx, pics(n), warm);
                let (w, h) = strip.unwrap_or_else(|| panic!("{n} images: strip"));
                assert!((w - 600.).abs() < 1., "{n}: strip width {w}");
                assert!(h <= STRIP_H + 1. && h > 100., "{n} (warm {warm}): strip height {h}");
                assert!(cap.is_some());
            }
        }
        // Cell boxes: landscape and portrait both fit the 600 x 240 slide.
        assert_eq!(image_box_in(&png(2000, 500), 600., STRIP_H), Some((600., 150.)));
        let (w, h) = image_box_in(&png(600, 1800), 600., STRIP_H).unwrap();
        assert!((h - STRIP_H).abs() < 1e-3 && (w / h - 1. / 3.).abs() < 1e-4);
    }

    /// A texture that never comes (bytes with no readable header) is a 240 x 160 box with a caption, not nothing.
    #[gpui::test]
    fn failed_texture_is_a_captioned_box(cx: &mut TestAppContext) {
        let bad = moe_core::Img::new("image/png", b"not an image".to_vec());
        let (strip, block, _) = paint_strip(cx, vec![bad], false);
        assert!(strip.is_none());
        let (w, h) = block.expect("placeholder painted");
        assert!((w - PLACEHOLDER_W).abs() < 1. && (h - PLACEHOLDER_H).abs() < 1., "{w}x{h}");
    }

    #[test]
    fn compaction_cuts_to_three_lines() {
        assert_eq!(compact("cargo test", 3), ("cargo test".into(), false));
        assert_eq!(compact("a\nb\nc", 3), ("a\nb\nc".into(), false));
        assert_eq!(compact("a\nb\nc\nd", 3), ("a\nb\nc\n…".into(), true));
    }

    #[test]
    fn fence_outgrows_backticks_in_the_text() {
        assert_eq!(fence("x", "sh"), "```sh\nx\n```");
        assert_eq!(fence("a ```` b", ""), "`````\na ```` b\n`````");
    }

    #[test]
    fn mcp_input_is_pretty_json() {
        let mut t = tool("other", "x");
        t.server = Some("s".into());
        t.input = Some(moe_core::ToolInput::new(serde_json::json!({"a": 1})));
        assert_eq!(input_text(&t).as_deref(), Some("{\n  \"a\": 1\n}"));
        assert_eq!(input_text(&tool("other", "x")), None);
    }

    #[test]
    fn suggested_image_name_formats_date_and_ext() {
        assert_eq!(suggested_image_name("image/png", 0), "moe-19700101-000000.png");
        assert_eq!(suggested_image_name("image/jpeg", 1_764_460_800), "moe-20251130-000000.jpg");
        assert_eq!(suggested_image_name("image/webp", 1_764_464_461), "moe-20251130-010101.webp");
    }
}

#[cfg(test)]
mod morph_tests {
    use super::*;
    use crate::morph::testkit;
    use gpui::{TestAppContext, px, size};

    /// A PNG header declaring `w`x`h` (enough for `imagesize`; the pixels never decode).
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        b
    }

    /// The lightbox's morph ends exactly on the picture the dialog paints, at several window
    /// sizes and aspects (landscape, portrait, small, window shorter than the picture).
    #[gpui::test]
    fn image_morph_lands_on_the_painted_picture(cx: &mut TestAppContext) {
        for (win, (iw, ih)) in [
            (size(px(1200.), px(800.)), (2000, 1000)),
            (size(px(1000.), px(700.)), (600, 1200)),
            (size(px(900.), px(600.)), (120, 80)),
            (size(px(700.), px(420.)), (2000, 1400)),
        ] {
            let bytes = png(iw, ih);
            let vcx = testkit::host(cx, win);
            testkit::open(vcx, |w, cx| {
                let tex = std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.clone()));
                open_image_dialog(w, cx, testkit::TRIGGER, tex, moe_core::Img::new("image/png", bytes.clone()), "t".into(), "o".into(), "d".into());
            });
            let to = testkit::land(vcx).expect("morph target");
            let painted = vcx.debug_bounds("morph-picture").expect("picture painted");
            testkit::assert_close(to, painted, &format!("{win:?} {iw}x{ih}"));
        }
    }
}
