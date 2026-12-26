//! What the page calls to start.

use moe_i18n::Lang;
use moe_rune::app::{Connect, Connection, State, app};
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
    // `dev` of `dev.example.com`; an address of numbers is said whole.
    let host = url.split('/').nth(2).unwrap_or("Moe");
    let first = host.split(['.', ':']).next().unwrap_or(host);
    let name = if first.parse::<u8>().is_ok() { host } else { first };
    let name = name.to_string();
    let to = |url: String| -> Connect {
        Box::new(move |waker| Box::new(crate::socket::connect(url.clone(), waker)))
    };
    let here = Connection {
        name,
        connect: to(url.clone()),
        open_host: None,
    };
    let language = web_sys::window().and_then(|w| w.navigator().language());
    let lang = match language {
        Some(l) if !l.starts_with("pt") => Lang::En,
        _ => Lang::PtBr,
    };
    let mut state = State::new(lang, vec![here]);
    state.goes_through(Box::new(move |id| to(format!("{url}/to/{id}"))));
    state.swipe.history = !is_iphone();
    if let Some(location) = web_sys::window().map(|w| w.location())
        && let Ok(origin) = location.origin()
    {
        state.opens_pages(origin, Box::new(move |address| {
            let _ = location.assign(address);
        }));
    }
    app(state).run();
}
