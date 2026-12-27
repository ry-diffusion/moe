//! What the page calls to start.

use std::cell::Cell;

use moe_i18n::Lang;
use moe_rune::app::{Connect, Connection, State, app};
use wasm_bindgen::JsCast;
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

/// Paints what is around the canvas in the window's own colour: the strip of the clock, and what shows while the page bounces. The theme is the
/// one chosen in Moe, which may not be the system's. `framed`: at the edge there is the frame of the window, and not a page.
fn paint_around(dark: bool, framed: bool) {
    let Some(page) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let colour = moe_kit::ground(dark, framed);
    if let Ok(all) = page.query_selector_all("meta[name=theme-color]") {
        for meta in (0..all.length()).filter_map(|n| all.item(n)) {
            if let Ok(meta) = meta.dyn_into::<web_sys::Element>() {
                let _ = meta.set_attribute("content", colour);
            }
        }
    }
    let root = page.document_element().and_then(|e| e.dyn_into().ok());
    for part in [root, page.body()].into_iter().flatten() {
        let _ = part.style().set_property("background", colour);
    }
}

/// Fills the page with the interface, reading the daemon at `url` (`wss://host/v1`). `diagrams`: where the module that draws them is, which comes
/// only when there is one to draw. `name_said`: of the computer, when the address is not its own (the central server's, card MOE-1378).
#[wasm_bindgen]
pub fn start(url: String, diagrams: String, name_said: Option<String>) {
    moe_rune::app::diagrams_from(&diagrams);
    // `dev` of `dev.example.com`; an address of numbers is said whole.
    let host = url.split('/').nth(2).unwrap_or("Moe");
    let first = host.split(['.', ':']).next().unwrap_or(host);
    let name = if first.parse::<u8>().is_ok() {
        host
    } else {
        first
    };
    let name = name_said.unwrap_or_else(|| name.to_string());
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
    let agent = web_sys::window().and_then(|w| w.navigator().user_agent().ok());
    state.keyboard_air = crate::link::keyboard_air(&agent.unwrap_or_default());
    let painted = Cell::new(None);
    state.tells_theme(Box::new(move |dark, framed| {
        let now = Some((dark, framed));
        if painted.replace(now) != now {
            paint_around(dark, framed);
        }
    }));
    if let Some(location) = web_sys::window().map(|w| w.location())
        && let Ok(origin) = location.origin()
    {
        state.opens_pages(
            origin,
            Box::new(move |address| {
                let _ = location.assign(address);
            }),
        );
    }
    app(state).run();
}
