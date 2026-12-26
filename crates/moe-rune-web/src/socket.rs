//! The browser's WebSocket under a [`LinkClient`]. The credential is the `moe_token` cookie: `HttpOnly`, so nothing here can read it, and the
//! browser sends it with the upgrade (ADR 0101).

use std::cell::RefCell;
use std::rc::Rc;

use rune::Waker;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

use crate::link::{LinkClient, State};

struct Line {
    url: String,
    client: LinkClient,
    waker: Waker,
    socket: Option<WebSocket>,
}

thread_local! {
    /// There is one page and one socket. What the browser calls back is not `Send`, and the interface asks its client to be.
    static LINE: RefCell<Option<Rc<RefCell<Line>>>> = const { RefCell::new(None) };
}

/// The longest wait before another try, in milliseconds.
const LONGEST: i32 = 15_000;

pub fn connect(url: String, waker: Waker) -> LinkClient {
    let client = LinkClient::default();
    let line = Rc::new(RefCell::new(Line {
        url,
        client: client.clone(),
        waker,
        socket: None,
    }));
    LINE.with(|l| *l.borrow_mut() = Some(line.clone()));
    open(&line);
    client
}

/// Puts on the socket what waits for it. Before it is open there is nothing: the greeting is made when it opens.
pub fn flush() {
    let line = LINE.with(|l| l.borrow().clone());
    let Some(line) = line else { return };
    let line = line.borrow();
    let Some(socket) = line
        .socket
        .as_ref()
        .filter(|s| s.ready_state() == WebSocket::OPEN)
    else {
        return;
    };
    for frame in line.client.link().take_out() {
        if let Err(e) = socket.send_with_u8_array(&frame) {
            tracing::warn!(error = ?e, "a frame was not sent");
        }
    }
}

fn cookies() -> String {
    let page = web_sys::window().and_then(|w| w.document());
    let page = page.and_then(|d| d.dyn_into::<web_sys::HtmlDocument>().ok());
    page.and_then(|d| d.cookie().ok()).unwrap_or_default()
}

fn open(line: &Rc<RefCell<Line>>) {
    let url = line.borrow().url.clone();
    let socket = match crate::link::csrf_subprotocol(&cookies()) {
        Some(proof) => WebSocket::new_with_str(&url, &proof),
        // Not paired in this browser: the daemon refuses it, and the close says so.
        None => WebSocket::new(&url),
    };
    let socket = match socket {
        Ok(socket) => socket,
        Err(e) => return lost(line, format!("{e:?}")),
    };
    socket.set_binary_type(BinaryType::Arraybuffer);
    let (client, waker) = {
        let line = line.borrow();
        (line.client.clone(), line.waker.clone())
    };
    let (of, wake) = (client.clone(), waker.clone());
    let onopen = Closure::<dyn FnMut()>::new(move || {
        of.link().opened();
        flush();
        wake();
    });
    let (of, wake) = (client, waker);
    let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
        if let Ok(bytes) = ev.data().dyn_into::<js_sys::ArrayBuffer>() {
            of.link()
                .received(&js_sys::Uint8Array::new(&bytes).to_vec());
            flush();
            wake();
        }
    });
    let of = line.clone();
    let onclose = Closure::<dyn FnMut(CloseEvent)>::new(move |ev: CloseEvent| {
        lost(&of, format!("{} {}", ev.code(), ev.reason()));
    });
    socket.set_onopen(Some(onopen.as_ref().unchecked_ref()));
    socket.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
    socket.set_onclose(Some(onclose.as_ref().unchecked_ref()));
    // shortcut: what a closed socket called back is never freed, a few hundred bytes for each time the link breaks.
    onopen.forget();
    onmessage.forget();
    onclose.forget();
    line.borrow_mut().socket = Some(socket);
}

/// Says that the link broke, and tries again after a while that doubles.
fn lost(line: &Rc<RefCell<Line>>, why: String) {
    let (state, attempt) = {
        let line = line.borrow();
        line.client.link().closed(why);
        (line.waker)();
        let link = line.client.link();
        (link.state(), link.attempt())
    };
    if state == State::Refused {
        return;
    }
    let wait = LONGEST.min(500 << attempt.min(5));
    let of = line.clone();
    let again = Closure::once_into_js(move || open(&of));
    let window = web_sys::window();
    let asked = window.map(|w| {
        w.set_timeout_with_callback_and_timeout_and_arguments_0(again.unchecked_ref(), wait)
    });
    if !matches!(asked, Some(Ok(_))) {
        tracing::warn!("the browser gave no timer: the link stays closed");
    }
}
