//! What the page calls to start.

use std::cell::Cell;

use moe_i18n::Lang;
use moe_ui::app::{Connect, Connection, State, app};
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

/// What the person asked of a machine that is off, and where each project runs, are kept in this browser: nothing else is, and a page that
/// closes would lose what was written (card MOE-1609).
fn keeps(state: &mut State, url: &str) {
    let Some(store) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
        return;
    };
    let key = format!("moe-waits {url}");
    let was = store.get_item(&key).ok().flatten();
    if let Some(was) = &was {
        moe_ui::twins::back(state, was);
    }
    let was = std::cell::RefCell::new(was);
    state.watch = Some(Box::new(move |seen| {
        if seen.twins.is_some() && *was.borrow() != seen.twins {
            was.replace(seen.twins.clone());
            if let Err(e) = store.set_item(&key, seen.twins.as_deref().unwrap_or_default()) {
                tracing::warn!(error = ?e, "the browser did not keep what waits");
            }
        }
    }));
}

/// What the page asks the server of the account for, with the session of the person (`central/page/door.js`): it answers later, or refuses with a
/// word.
fn door(asks: js_sys::Function) -> moe_ui::account::Door {
    Box::new(move |what, path, body, told| {
        let body = body.map_or(JsValue::NULL, JsValue::from_str);
        let asked = asks.call3(&JsValue::NULL, &what.into(), &path.into(), &body);
        wasm_bindgen_futures::spawn_local(async move {
            let answer = match asked {
                Ok(later) => {
                    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&later)).await
                }
                Err(e) => Err(e),
            };
            told(match answer {
                Ok(is) => is.as_string().ok_or_else(|| "broken".into()),
                Err(e) => {
                    tracing::warn!(error = ?e, "the account refused");
                    let no = js_sys::Reflect::get(&e, &"message".into()).ok();
                    Err(no.and_then(|no| no.as_string()).unwrap_or_default())
                }
            });
        });
    })
}

/// Fills the page with the interface, reading the daemon at `url` (`wss://host/v1`). `diagrams`: where the module that draws them is, which comes
/// only when there is one to draw, and `colours`: the same for the one that colours code. `name_said`: of the computer, when the address is not its own (the central server's, card MOE-1378). There `asks`
/// is the way to the account, whose page is the first one shown when the person comes `back` from another site to it.
#[wasm_bindgen]
pub fn start(
    url: String,
    diagrams: String,
    colours: String,
    name_said: Option<String>,
    asks: Option<js_sys::Function>,
    back: Option<bool>,
) {
    moe_ui::app::drawn_by(&diagrams, &colours);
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
        peer: None,
    };
    let language = web_sys::window().and_then(|w| w.navigator().language());
    let lang = match language {
        Some(l) if !l.starts_with("pt") => Lang::En,
        _ => Lang::PtBr,
    };
    let mut state = State::new(lang, vec![here]);
    keeps(&mut state, &url);
    state.goes_through(Box::new(move |id| to(format!("{url}/to/{id}"))));
    if let Some(asks) = asks {
        state.account.by(door(asks));
        state.account.opens = back == Some(true);
        let window = web_sys::window().map(JsValue::from).unwrap_or_default();
        let has = js_sys::Reflect::has(&window, &"PublicKeyCredential".into());
        state.account.finger = has == Ok(true);
    }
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
