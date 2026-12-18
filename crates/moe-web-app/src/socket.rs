//! The browser's WebSocket under a [`Link`] (ADR 0099). Only byte moving lives here; the protocol is in `link`.
//!
//! The credential is the `moe_token` cookie (`HttpOnly`: this code cannot read it and the browser attaches it to the upgrade). What the page
//! adds is the CSRF token, read from the `moe_csrf` cookie and sent as the WebSocket subprotocol `moe.csrf.<hex>` (ADR 0101). There is no
//! bearer path: the daemon refuses a token in a subprotocol.

use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

use crate::link::{Link, LinkClient};

/// Opens `url` (`ws://host:port/v1/ws`) and returns the client the shell reads, plus the socket (keep it alive).
pub fn connect(url: &str) -> Result<(LinkClient, WebSocket), JsValue> {
    let cookies = web_sys::window().and_then(|w| w.document()).and_then(|d| d.dyn_into::<web_sys::HtmlDocument>().ok()).and_then(|d| d.cookie().ok()).unwrap_or_default();
    let ws = match crate::link::csrf_subprotocol(&cookies) {
        Some(p) => WebSocket::new_with_str(url, &p)?,
        // Not paired in this browser: the daemon answers 401/403 and the page shows the close.
        None => WebSocket::new(url)?,
    };
    ws.set_binary_type(BinaryType::Arraybuffer);
    let client = LinkClient::default();

    let flush = {
        let (ws, link, client) = (ws.clone(), client.link.clone(), client.clone());
        Rc::new(move || {
            let out = link.borrow_mut().take_out();
            if ws.ready_state() == WebSocket::OPEN {
                for frame in out {
                    if let Err(e) = ws.send_with_u8_array(&frame) {
                        tracing::warn!(error = ?e, "a frame was not sent");
                    }
                }
            }
            let _ = &client;
        })
    };

    {
        let (link, client, flush) = (client.link.clone(), client.clone(), flush.clone());
        let onopen = Closure::<dyn FnMut()>::new(move || {
            link.borrow_mut().opened();
            flush();
            client.wake();
        });
        ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));
        onopen.forget();
    }
    {
        let (link, client, flush) = (client.link.clone(), client.clone(), flush.clone());
        let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
            if let Ok(buf) = ev.data().dyn_into::<js_sys::ArrayBuffer>() {
                link.borrow_mut().received(&js_sys::Uint8Array::new(&buf).to_vec());
                flush();
                client.wake();
            }
        });
        ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
        onmessage.forget();
    }
    {
        let (link, client) = (client.link.clone(), client.clone());
        let onclose = Closure::<dyn FnMut(CloseEvent)>::new(move |ev: CloseEvent| {
            let mut link: std::cell::RefMut<'_, Link> = link.borrow_mut();
            link.closed(format!("closed ({}) {}", ev.code(), ev.reason()));
            drop(link);
            client.wake();
        });
        ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));
        onclose.forget();
    }
    // Commands the shell sends are written by the wake hook the entry installs; it calls this flush through `LinkClient::wake`.
    client.on_flush(move || flush());
    Ok((client, ws))
}
