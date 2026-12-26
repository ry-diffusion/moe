//! What the page calls to start.

use moe_i18n::Lang;
use moe_rune::app::{Connection, State, app};
use wasm_bindgen::prelude::*;

/// Whether the back of this browser is the gesture of an iPhone or an iPad (which says it is a Mac, with fingers).
fn is_iphone() -> bool {
    let Some(of) = web_sys::window().map(|w| w.navigator()) else {
        return false;
    };
    let agent = of.user_agent().unwrap_or_default();
    let is = |name| agent.contains(name);
    is("iPhone") || is("iPad") || is("iPod") || (is("Macintosh") && of.max_touch_points() > 1)
}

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
    let mut state = State::new(lang, vec![here]);
    state.swipe.history = !is_iphone();
    app(state).run();
}
