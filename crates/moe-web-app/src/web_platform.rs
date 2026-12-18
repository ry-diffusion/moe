//! The browser's half of `moe_ui::platform::Platform` (card #724, ADR 0049 section 2): the async clipboard, `<input type=file>` and a
//! download by blob link. Wasm only, and only thin glue: what to do with the bytes (upload, size and type limits, the user's scope) is in
//! `compose`, which a native test drives with a fake platform.
//!
//! Every entry that the browser gates on a user gesture takes a [`Gesture`], and starts its browser call *before* it returns, in the
//! handler's own turn, so the browser still sees the transient activation. Nothing here touches a host path: there is none in a page.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use gpui::{App, ClipboardEntry, ClipboardItem, Task};
use js_sys::{Array, Promise, Reflect, Uint8Array};
use moe_ui::platform::{Gesture, PickPaths, PickedFile, Platform};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

pub struct WebPlatform;

fn unsupported(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, format!("{what} is not available in a browser"))
}

fn image_format(mime: &str) -> Option<gpui::ImageFormat> {
    match mime {
        "image/png" => Some(gpui::ImageFormat::Png),
        "image/jpeg" => Some(gpui::ImageFormat::Jpeg),
        "image/gif" => Some(gpui::ImageFormat::Gif),
        "image/webp" => Some(gpui::ImageFormat::Webp),
        _ => None,
    }
}

async fn bytes_of(blob: &web_sys::Blob) -> Option<Vec<u8>> {
    let buf = JsFuture::from(blob.array_buffer()).await.ok()?;
    Some(Uint8Array::new(&buf).to_vec())
}

/// `navigator.clipboard.read()` started now (a `Promise`), called through `Reflect` because web-sys keeps the Clipboard API behind an unstable flag.
fn clipboard_read_promise() -> Option<Promise> {
    let nav = web_sys::window()?.navigator();
    let clipboard = Reflect::get(&nav, &"clipboard".into()).ok().filter(|c| !c.is_undefined())?;
    let read = Reflect::get(&clipboard, &"read".into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
    read.call0(&clipboard).ok()?.dyn_into::<Promise>().ok()
}

async fn clipboard_entries(items: JsValue) -> Vec<ClipboardEntry> {
    let mut out = Vec::new();
    for item in Array::from(&items).iter() {
        let types = Reflect::get(&item, &"types".into()).map_or_else(|_| Array::new(), |t| Array::from(&t));
        for t in types.iter().filter_map(|t| t.as_string()) {
            let Ok(get_type) = Reflect::get(&item, &"getType".into()).and_then(JsCast::dyn_into::<js_sys::Function>) else { continue };
            let Some(p) = get_type.call1(&item, &t.clone().into()).ok().and_then(|p| p.dyn_into::<Promise>().ok()) else { continue };
            let Some(blob) = JsFuture::from(p).await.ok().and_then(|b| b.dyn_into::<web_sys::Blob>().ok()) else { continue };
            if t == "text/plain" {
                if let Some(text) = JsFuture::from(blob.text()).await.ok().and_then(|v| v.as_string()) {
                    out.push(ClipboardEntry::String(gpui::ClipboardString::new(text)));
                }
            } else if let (Some(format), Some(bytes)) = (image_format(&t), bytes_of(&blob).await) {
                out.push(ClipboardEntry::Image(gpui::Image::from_bytes(format, bytes)));
            }
        }
    }
    out
}

impl Platform for WebPlatform {
    fn pick_paths(&self, cx: &mut App, _: PickPaths) -> Task<Option<Vec<PathBuf>>> {
        cx.spawn(async move |_| None)
    }

    fn pick_new_path(&self, cx: &mut App, _: &Path, _: Option<&str>) -> Task<Option<PathBuf>> {
        cx.spawn(async move |_| None)
    }

    /// The web has no synchronous read (spike, ADR 0049 section 5).
    fn read_clipboard(&self, _: &App) -> Option<ClipboardItem> {
        None
    }

    fn read_clipboard_in(&self, cx: &mut App, _: &Gesture) -> Task<Option<ClipboardItem>> {
        let started = clipboard_read_promise();
        cx.spawn(async move |_| {
            let items = JsFuture::from(started?).await.ok()?;
            let entries = clipboard_entries(items).await;
            (!entries.is_empty()).then(|| ClipboardItem { entries })
        })
    }

    fn pick_files(&self, cx: &mut App, _: &Gesture, images_only: bool) -> Task<Vec<PickedFile>> {
        let (tx, rx) = futures::channel::oneshot::channel::<Vec<web_sys::File>>();
        let tx = std::rc::Rc::new(std::cell::RefCell::new(Some(tx)));
        let input = web_sys::window().and_then(|w| w.document()).and_then(|d| d.create_element("input").ok()).and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok());
        let Some(input) = input else { return cx.spawn(async move |_| Vec::new()) };
        input.set_type("file");
        input.set_multiple(true);
        if images_only {
            input.set_accept("image/png,image/jpeg,image/gif,image/webp");
        }
        let (done, cancelled) = (tx.clone(), tx);
        let el = input.clone();
        let on_change = Closure::once_into_js(move || {
            let files: Vec<web_sys::File> = el.files().map_or_else(Vec::new, |l| (0..l.length()).filter_map(|i| l.get(i)).collect());
            if let Some(tx) = done.borrow_mut().take() {
                let _ = tx.send(files);
            }
        });
        let on_cancel = Closure::once_into_js(move || {
            if let Some(tx) = cancelled.borrow_mut().take() {
                let _ = tx.send(Vec::new());
            }
        });
        let _ = input.add_event_listener_with_callback("change", on_change.unchecked_ref());
        let _ = input.add_event_listener_with_callback("cancel", on_cancel.unchecked_ref());
        // Inside the handler's turn: the browser opens the picker only for this click.
        input.click();
        cx.spawn(async move |_| {
            let mut out = Vec::new();
            for file in rx.await.unwrap_or_default() {
                if let Some(bytes) = bytes_of(&file).await {
                    out.push(PickedFile { name: file.name(), mime: file.type_(), bytes });
                }
            }
            out
        })
    }

    fn save_bytes(&self, cx: &mut App, name: &str, mime: &str, bytes: Vec<u8>) -> Task<bool> {
        let name = name.to_string();
        let mime = mime.to_string();
        cx.spawn(async move |_| {
            let part = Uint8Array::from(bytes.as_slice());
            let parts = Array::of1(&part);
            let opts = web_sys::BlobPropertyBag::new();
            opts.set_type(&mime);
            let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else { return false };
            let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return false };
            let anchor = web_sys::window().and_then(|w| w.document()).and_then(|d| d.create_element("a").ok()).and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok());
            let ok = anchor.is_some_and(|a| {
                a.set_href(&url);
                a.set_download(&name);
                a.click();
                true
            });
            let _ = web_sys::Url::revoke_object_url(&url);
            ok
        })
    }

    fn open_path(&self, _: &OsStr) -> io::Result<()> {
        Err(unsupported("opening a path"))
    }

    fn open_in_app(&self, _: &Path, _: Option<&str>) -> io::Result<()> {
        Err(unsupported("opening an app"))
    }

    fn installed_editors(&self) -> Vec<&'static str> {
        Vec::new()
    }
}
