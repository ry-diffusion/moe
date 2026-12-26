//! What the page calls to start.

use moe_i18n::Lang;
use moe_rune::app::{Connection, State, app};
use wasm_bindgen::prelude::*;

/// Fills the page with the interface, reading the daemon at `url` (`wss://host/v1`).
#[wasm_bindgen]
pub fn start(url: String) {
    let name = url.split('/').nth(2).unwrap_or("Moe").to_string();
    let connect = move |waker| {
        let client = crate::socket::connect(url.clone(), waker);
        Box::new(client) as Box<dyn moe_proto::client::Client + Send>
    };
    let here = Connection {
        name,
        connect: Box::new(connect),
        open_host: None,
    };
    let language = web_sys::window().and_then(|w| w.navigator().language());
    let lang = match language {
        Some(l) if !l.starts_with("pt") => Lang::En,
        _ => Lang::PtBr,
    };
    app(State::new(lang, vec![here])).run();
}
