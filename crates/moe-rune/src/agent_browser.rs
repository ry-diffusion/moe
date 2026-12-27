//! The pages agents drive where the Host has no engine (ADR 0190): one for each session, each a view of this window, apart from the person's own. The page (a web view, or one of the engine of ADR 0194) is what whoever starts the
//! window brings; here are the tools over it. What the page says is untrusted: every answer that quotes it says so first.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use moe_core::agent_page::{
    ABOUT_JS, ACTS, NO_PAGE, TAKEN, UNTRUSTED, acted, condition, console, parsed, request, script,
    tree,
};
use moe_core::web::agent_address;
pub use moe_engine::wire::Input as PageInput;
use moe_kit::{
    AGENT_PAGE, AGENT_PAGE_WAIT as LOAD_WAIT, AGENT_POLL, AGENT_WAIT, AGENT_WAIT_MAX,
    MS_PER_SECOND, OUT_OF_SIGHT,
};
use moe_proto::{ViewDriver, ViewInfo};
use rune::{El, NativeSurface, NativeView, Tx, WakeKey, Waker, el};
use serde_json::{Value, json};

use crate::app::State;
use crate::model::PLACE_AFTER;

/// Apart from the other keys of the app.
const WAKE: WakeKey = WakeKey::new(5);
/// More than these and the oldest goes, one the person did not take over first.
const PAGES: usize = 4;
use moe_core::agent_page::MOST_ASKED;
/// The answer of a tool, called once. Dropping it says that nobody answered.
pub type Answer = Box<dyn FnOnce(Result<String, String>) + Send>;

/// The page of an agent. Dropping it closes it.
pub trait AgentPage {
    fn go(&self, url: &str);
    /// Whether the last load ended.
    fn loaded(&self) -> bool;
    /// The last address it was not let go to.
    fn refused(&self) -> Option<String>;
    /// Runs the body of a function that returns a string; "" when it failed.
    fn run(&self, body: &str, done: Box<dyn FnOnce(String)>);
    /// Level and words, the oldest first.
    fn console(&self) -> Vec<(String, String)>;
    /// Whether the person clicked or typed in it since it was last given back.
    fn taken(&self) -> bool;
    fn give_back(&self);
    /// The frames of a page that is drawn off screen (ADR 0194). `None`: it is a view of its own, shown in its place.
    fn surface(&self) -> Option<NativeSurface> {
        None
    }
    /// Answers what ended since the last frame of the window.
    fn pump(&self) {}
    /// Whether what draws it ended: it can only be made again.
    fn gone(&self) -> bool {
        false
    }
    /// The place it is shown in, in points, and the pixels to a point.
    fn resize(&self, _width: f32, _height: f32, _scale: f32) {}
    /// What the person does in it. Pressing and typing take the page over.
    fn input(&self, _input: PageInput) {}
}

/// Makes a page in this place. `Ok(None)`: the place is not in a window yet.
pub type AgentOpens =
    Rc<dyn Fn(&NativeView, &str, Waker) -> Result<Option<Box<dyn AgentPage>>, String>>;

struct Agent {
    /// Its number among the views.
    no: u16,
    session: String,
    slot: NativeView,
    page: Option<Box<dyn AgentPage>>,
    /// The address to make the page with.
    wanted: String,
    /// The `browser_open` that waits for its load, and until when.
    waiting: Option<(f64, Answer)>,
    /// The `browser_wait` under way.
    wait: Option<Wait>,
    did: Rc<Did>,
    /// As its view last showed it.
    taken: bool,
    gone: bool,
}

struct Wait {
    until: f64,
    /// The script that asks, and what it last said.
    body: String,
    heard: Rc<RefCell<Option<String>>>,
    asking: bool,
    /// Not before this is the page asked again.
    again: f64,
    url: Value,
    answer: Answer,
}

/// What the agent did last: the key of the words and what they are about.
#[derive(Default)]
struct Did {
    last: RefCell<Option<(&'static str, String)>>,
    fresh: Cell<bool>,
}

impl Did {
    fn tell(&self, words: &'static str, what: String) {
        *self.last.borrow_mut() = Some((words, what));
        self.fresh.set(true);
    }
}

#[derive(Default)]
pub struct Agents {
    /// `None`: this system has no page for agents.
    pub opens: Option<AgentOpens>,
    pages: Vec<Agent>,
}

impl Agents {
    pub fn listed(&self) -> impl Iterator<Item = ViewInfo> {
        self.pages.iter().map(|a| ViewInfo {
            view: a.no,
            url: a.wanted.clone(),
            title: a.wanted.clone(),
            session_id: Some(a.session.clone()),
            driver: if a.taken {
                ViewDriver::Person
            } else {
                ViewDriver::Agent
            },
            ..ViewInfo::default()
        })
    }
}

/// One call of the tool `browser_*` by the session with this key.
pub fn call(s: &mut State, tx: &mut Tx, session: &str, tool: &str, args: &Value, answer: Answer) {
    if args.to_string().len() > MOST_ASKED {
        return answer(Err(format!(
            "too much text in one call (at most {MOST_ASKED} bytes): nothing was done. Use a shorter text"
        )));
    }
    let now = tx.clock();
    let waker = s.waker.clone();
    let no = s.browser.number();
    let agents = &mut s.browser.agent;
    let at = agents.pages.iter().position(|a| a.session == session);
    let taken = at.is_some_and(|at| agents.pages[at].page.as_ref().is_some_and(|p| p.taken()));
    if taken && ACTS.contains(&tool) {
        return answer(Err(TAKEN.into()));
    }
    if tool == "browser_open" {
        let url = match agent_address(args["url"].as_str().unwrap_or_default()) {
            Ok(url) => url,
            Err(why) => return answer(Err(why)),
        };
        if agents.opens.is_none() {
            return answer(Err("this system has no browser for agents".into()));
        }
        let at = at.unwrap_or_else(|| {
            if agents.pages.len() == PAGES {
                let free = |a: &Agent| !a.page.as_ref().is_some_and(|p| p.taken());
                let oldest = agents.pages.iter().position(free).unwrap_or(0);
                agents.pages.remove(oldest);
            }
            agents.pages.push(Agent {
                no,
                session: session.to_string(),
                slot: NativeView::new(),
                page: None,
                wanted: String::new(),
                waiting: None,
                wait: None,
                did: Rc::default(),
                taken: false,
                gone: false,
            });
            agents.pages.len() - 1
        });
        let a = &mut agents.pages[at];
        match &a.page {
            // What drew it ended: it is made again.
            Some(page) if page.gone() => a.page = None,
            Some(page) => page.go(&url),
            None => {}
        }
        a.did.tell("web-did-open", url.clone());
        a.wanted = url;
        if let Some((_, before)) = a.waiting.replace((now + LOAD_WAIT, answer)) {
            before(Err("a newer browser_open took its place".into()));
        }
        tx.wake_at_key(WAKE, now + PLACE_AFTER);
        return;
    }
    let Some(at) = at else {
        return answer(Err(NO_PAGE.into()));
    };
    let a = &mut agents.pages[at];
    let Some(page) = a.page.as_deref() else {
        return answer(Err(NO_PAGE.into()));
    };
    match tool {
        "browser_snapshot" => {
            let max = args["max_chars"]
                .as_u64()
                .unwrap_or(20_000)
                .clamp(1000, 100_000);
            a.did.tell("web-did-read", String::new());
            let body = script(&json!({ "op": "snapshot", "max": max }));
            page.run(&body, Box::new(move |said| answer(tree(&said))));
        }
        "browser_console" => {
            a.did.tell("web-did-console", String::new());
            answer(Ok(console(page.console(), args["level"].as_str())));
        }
        "browser_click" | "browser_type" | "browser_press" | "browser_select" => {
            let asked = match request(tool, args) {
                Ok(asked) => asked,
                Err(why) => return answer(Err(why)),
            };
            let (did, key) = (a.did.clone(), args["key"].as_str().map(str::to_string));
            let words = match tool {
                "browser_click" => "web-did-click",
                "browser_type" => "web-did-type",
                "browser_press" => "web-did-press",
                _ => "web-did-select",
            };
            page.run(
                &script(&asked),
                Box::new(move |said| {
                    answer(acted(&said).map(|(told, name)| {
                        did.tell(words, key.unwrap_or(name));
                        if let Some(wake) = waker {
                            wake();
                        }
                        told
                    }));
                }),
            );
        }
        "browser_wait" => {
            let mut asked = match condition(args) {
                Ok(asked) => asked,
                Err(why) => return answer(Err(why)),
            };
            asked["op"] = json!("wait");
            let secs = args["timeout_ms"].as_f64().map(|ms| ms / MS_PER_SECOND);
            let until = now + secs.unwrap_or(AGENT_WAIT).clamp(0.0, AGENT_WAIT_MAX);
            a.did.tell("web-did-wait", String::new());
            let before = a.wait.replace(Wait {
                until,
                body: script(&asked),
                heard: Rc::default(),
                asking: false,
                again: now,
                url: Value::Null,
                answer,
            });
            if let Some(before) = before {
                (before.answer)(Err("a newer browser_wait took its place".into()));
            }
            tx.wake_at_key(WAKE, now + PLACE_AFTER);
        }
        _ => answer(Err(format!("unknown tool {tool}"))),
    }
}

/// Before each frame: makes the pages that were asked for, and answers the loads that ended.
pub(crate) fn follow(s: &mut State, tx: &mut Tx) -> bool {
    let waker = s
        .waker
        .clone()
        .unwrap_or_else(|| std::sync::Arc::new(|| {}));
    let now = tx.clock();
    let Some(opens) = s.browser.agent.opens.clone() else {
        return false;
    };
    let (mut changed, mut next) = (false, f64::INFINITY);
    for a in &mut s.browser.agent.pages {
        if a.page.is_none() && !a.wanted.is_empty() {
            match opens(&a.slot, &a.wanted, waker.clone()) {
                Ok(None) => next = next.min(now + PLACE_AFTER),
                Ok(page) => {
                    a.page = page;
                    changed = true;
                }
                Err(why) => {
                    tracing::warn!(%why, "the agent's page did not open");
                    a.wanted.clear();
                    if let Some((_, answer)) = a.waiting.take() {
                        answer(Err(format!("the page did not open: {why}")));
                    }
                }
            }
        }
        if let Some(page) = &a.page {
            page.pump();
        }
        let taken = a.page.as_ref().is_some_and(|p| p.taken());
        changed |= std::mem::replace(&mut a.taken, taken) != taken;
        let gone = a.page.as_ref().is_some_and(|p| p.gone());
        changed |= std::mem::replace(&mut a.gone, gone) != gone;
        changed |= a.did.fresh.replace(false);
        if let Some(w) = waited(a, now) {
            next = next.min(w);
        }
        let Some((until, _)) = a.waiting else {
            continue;
        };
        let loaded = a.page.as_ref().is_some_and(|p| p.loaded());
        if !loaded && now < until {
            next = next.min(until);
            continue;
        }
        let Some((_, answer)) = a.waiting.take() else {
            continue;
        };
        // shortcut: a redirect that is refused is only told when the wait ends; wry does not say which frame it was.
        let refused = a.page.as_ref().and_then(|p| p.refused());
        let refused = refused.map_or_else(String::new, |to| {
            format!("\nrefused (not an address of this computer): {to:?}")
        });
        match &a.page {
            None => answer(Err("the browser has no window: ask the person to open Moe".into())),
            Some(_) if !loaded => answer(Ok(format!(
                "{UNTRUSTED}\nloaded: false (nothing after {LOAD_WAIT} s; is the server running?){refused}"
            ))),
            Some(page) => page.run(
                ABOUT_JS,
                Box::new(move |said| {
                    answer(parsed(&said).map(|v| {
                        format!(
                            "{UNTRUSTED}\nloaded: true\nurl: {}\ntitle: {}\nviewport: {}x{}{refused}",
                            v["url"], v["title"], v["width"], v["height"]
                        )
                    }));
                }),
            ),
        }
    }
    if next.is_finite() {
        tx.wake_at_key(WAKE, next);
    }
    changed
}

/// Moves the `browser_wait` of a page on, and says when to look again.
fn waited(a: &mut Agent, now: f64) -> Option<f64> {
    let w = a.wait.as_mut()?;
    let mut met = false;
    let heard = w.heard.borrow_mut().take();
    if let Some(said) = heard {
        w.asking = false;
        // Nothing comes back while the page goes elsewhere: that is not met yet.
        if let Ok(v) = parsed(&said) {
            met = v["met"] == true;
            w.url = v["url"].clone();
        }
    }
    if met || now >= w.until {
        let w = a.wait.take()?;
        let told = format!("{UNTRUSTED}\nmet: {met}\nurl: {}", w.url);
        (w.answer)(Ok(told));
        return None;
    }
    if !w.asking
        && now >= w.again
        && let Some(page) = &a.page
    {
        w.asking = true;
        w.again = now + AGENT_POLL;
        let heard = w.heard.clone();
        page.run(
            &w.body,
            Box::new(move |said| *heard.borrow_mut() = Some(said)),
        );
    }
    Some(now + AGENT_POLL)
}

/// The page that is on the screen.
pub(crate) struct Shown<'a> {
    pub slot: &'a NativeView,
    pub taken: bool,
    pub last: Option<(&'static str, String)>,
    /// Set for a page that is drawn here.
    pub surface: Option<NativeSurface>,
    pub gone: bool,
}

fn at(s: &State) -> Option<usize> {
    let no = crate::browser::on_screen(s)?;
    s.browser.agent.pages.iter().position(|a| a.no == no)
}

pub(crate) fn shown(s: &State) -> Option<Shown<'_>> {
    let a = &s.browser.agent.pages[at(s)?];
    Some(Shown {
        slot: &a.slot,
        taken: a.page.as_ref().is_some_and(|p| p.taken()),
        last: a.did.last.borrow().clone(),
        surface: a.page.as_ref().and_then(|p| p.surface()),
        gone: a.page.as_ref().is_some_and(|p| p.gone()),
    })
}

/// The agent may act again.
pub(crate) fn give_back(s: &mut State) {
    with_page(s, |p| p.give_back());
}

/// Makes the page again, after what drew it ended.
pub(crate) fn restart(s: &mut State) {
    if let Some(at) = at(s) {
        let a = &mut s.browser.agent.pages[at];
        a.page = None;
        a.wait = None;
    }
}

/// What the person does in the page on the screen, or what its place measures.
pub(crate) fn with_page(s: &State, f: impl FnOnce(&dyn AgentPage)) {
    if let Some(at) = at(s)
        && let Some(page) = &s.browser.agent.pages[at].page
    {
        f(page.as_ref());
    }
}

/// Ends the page with this number.
pub(crate) fn close(s: &mut State, no: u16) {
    let pages = &mut s.browser.agent.pages;
    let Some(at) = pages.iter().position(|a| a.no == no) else {
        return;
    };
    let a = pages.remove(at);
    let why = "the person closed the page";
    if let Some((_, answer)) = a.waiting {
        answer(Err(why.into()));
    }
    if let Some(w) = a.wait {
        (w.answer)(Err(why.into()));
    }
}

/// The pages that are not on the screen: kept in the window, out of sight, so that they can be made and go on working.
pub(crate) fn offstage(s: &State, layer: &mut Vec<El>) {
    let shown = shown(s).map(|a| a.slot);
    // A page that is drawn off screen needs no place in the window.
    for a in &s.browser.agent.pages {
        if shown != Some(&a.slot) && a.page.as_ref().is_none_or(|p| p.surface().is_none()) {
            layer.push(
                el().absolute(OUT_OF_SIGHT, 0.0)
                    .size(AGENT_PAGE.0, AGENT_PAGE.1)
                    .native_view(&a.slot),
            );
        }
    }
}
