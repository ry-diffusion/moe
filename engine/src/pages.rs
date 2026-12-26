//! The pages: CEF's handlers, what Moe asks for, and the DevTools messages that run scripts and act, all inside the process.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write as _;
use std::os::raw::c_int;

use cef::{args::Args, *};
use moe_engine::wire::{self, Cast, FromEngine, Input, Size, ToEngine, VERSION};
use serde_json::{Value, json};

use crate::nav::Nav;
use crate::platform::{self, Ring};

/// How long a script of an action may run.
const SCRIPT_MS: u64 = 10_000;
/// After Moe is gone, how long CEF has to end by itself.
const LAST: std::time::Duration = std::time::Duration::from_secs(3);
/// Between two pictures of a page somebody looks at (at most 15 a second, ADR 0197). Chromium sends no other until this is answered.
const SHOT_EVERY: std::time::Duration = std::time::Duration::from_millis(66);
/// Two pictures closer than this are of a page that moves: from there on they are light, until none came for `STILL`.
const MOVES: std::time::Duration = std::time::Duration::from_millis(150);
const STILL: i64 = 300;
/// Of the quality of a picture while the page moves, and of its side too while it is scrolled, in percent.
const LIGHT: u32 = 55;

/// How the pictures are made now. A page that only turns a wheel in a corner keeps its size, so that its words stay readable.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    Sharp,
    Moves,
    Scrolls,
}

/// What the answer of a DevTools message is for.
enum Step {
    /// The script of this run, once the page's frame and then the world are known.
    Frame {
        seq: u64,
        body: String,
    },
    World {
        seq: u64,
        body: String,
    },
    Ran {
        seq: u64,
        body: String,
        again: bool,
    },
    /// The answer of `Page.navigate` for this load.
    Navigate {
        load: u64,
    },
    /// The answer of a run, told once the input it asked for went in.
    Told {
        seq: u64,
        said: String,
    },
}

struct Page {
    browser: Browser,
    _devtools: Option<Registration>,
    size: Size,
    load: u64,
    nav: Nav,
    world: Option<i64>,
    steps: HashMap<c_int, Step>,
    next: c_int,
    ring: Ring,
    /// What is asked of the pictures, while somebody looks.
    cast: Option<Cast>,
    pace: Pace,
    /// How many pictures came, when the last did, and when the page was last scrolled and to where.
    shots: u64,
    came: std::time::Instant,
    scrolled: std::time::Instant,
    offset: (f64, f64),
    /// When the last picture was, or will be, answered.
    answered: std::time::Instant,
}

thread_local! {
    // Never held across a call into CEF, which may call back at once.
    static PAGES: RefCell<HashMap<u64, Page>> = RefCell::default();
}

fn with<T>(id: u64, f: impl FnOnce(&mut Page) -> T) -> Option<T> {
    PAGES.with_borrow_mut(|p| p.get_mut(&id).map(f))
}

fn tell(what: &FromEngine) {
    let mut out = std::io::stdout().lock();
    if wire::write(&mut out, what)
        .and_then(|()| out.flush())
        .is_err()
    {
        // Nobody reads any more: the reader of stdin ends us.
    }
}

fn text(s: Option<&CefString>) -> String {
    s.map(ToString::to_string).unwrap_or_default()
}

/// The pages of an agent reach only this computer (ADR 0190).
fn allowed(address: &str) -> bool {
    if ["data:", "blob:", "about:"]
        .iter()
        .any(|s| address.starts_with(s))
    {
        return true;
    }
    let socket = address
        .strip_prefix("ws")
        .filter(|r| r.starts_with("://") || r.starts_with("s://"));
    let address = socket.map_or_else(|| address.to_string(), |rest| format!("http{rest}"));
    (address.starts_with("http://") || address.starts_with("https://"))
        && moe_core::web::agent_address(&address).is_ok()
}

pub fn run() {
    let Some(loaded) = platform::load() else {
        std::process::exit(1)
    };
    let args = Args::new();
    let argv: Vec<String> = std::env::args().collect();
    let option = |name: &str| {
        argv.iter()
            .find_map(|a| a.strip_prefix(name).map(str::to_owned))
    };
    let Some(profile) = option("--profile=") else {
        std::process::exit(2)
    };
    platform::frames_to(option("--frames="));
    let mut settings = Settings {
        windowless_rendering_enabled: 1,
        no_sandbox: 0,
        command_line_args_disabled: 1,
        // cache_path stays empty: nothing of a page is kept.
        root_cache_path: CefString::from(profile.as_str()),
        log_file: CefString::from(format!("{profile}/cef.log").as_str()),
        ..Default::default()
    };
    platform::settings(&mut settings);
    let mut app = EngineApp::new(0);
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) != 1
    {
        std::process::exit(1);
    }
    run_message_loop();
    PAGES.with_borrow_mut(HashMap::clear);
    shutdown();
    drop(loaded);
    // Moe removes it too, but not when it was killed.
    let _ = std::fs::remove_dir_all(profile);
}

wrap_app! {
    struct EngineApp { unused: u8 }
    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let Some(line) = command_line else { return };
            if !text(process_type).is_empty() {
                return;
            }
            platform::switches(line);
            // Nothing of Chromium's own goes to the network.
            for switch in ["disable-background-networking", "disable-component-update", "disable-sync", "no-first-run"] {
                line.append_switch(Some(&CefString::from(switch)));
            }
            // The request handler never sees WebRTC, DNS, WebSockets or Chromium's own requests: the network itself must refuse.
            // Each of the three has its test in moe-engine (ADR 0194).
            for (name, value) in [
                ("host-resolver-rules", "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE *.localhost, EXCLUDE 127.0.0.1, EXCLUDE [::1]"),
                ("proxy-server", "http://127.0.0.1:1"),
                // Chromium's own list of what does not go to the proxy has the link-local addresses: only this computer is left in it.
                ("proxy-bypass-list", "<-loopback>;localhost;*.localhost;127.0.0.1;[::1]"),
            ] {
                line.append_switch_with_value(Some(&CefString::from(name)), Some(&CefString::from(value)));
            }
        }
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Ready::new(0))
        }
    }
}

wrap_browser_process_handler! {
    struct Ready { unused: u8 }
    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            // The switch of the command line does not hold WebRTC (measured): the preference does, and every context takes it from the
            // global one. Without the other, `window.print()` opens a dialog on the screen. An engine that cannot set them opens nothing.
            if !request_context_get_global_context().as_ref().is_some_and(keeps_to_itself) {
                std::process::exit(1);
            }
            tell(&FromEngine::Ready { version: VERSION });
            std::thread::spawn(|| {
                let mut from = std::io::stdin().lock();
                while let Some(said) = wire::read::<ToEngine>(&mut from) {
                    let quit = matches!(said, ToEngine::Quit);
                    post_task(ThreadId::UI, Some(&mut Asked::new(RefCell::new(Some(said)))));
                    if quit {
                        break;
                    }
                }
                // Moe went away: nothing of the engine may stay.
                post_task(ThreadId::UI, Some(&mut Asked::new(RefCell::new(Some(ToEngine::Quit)))));
                std::thread::sleep(LAST);
                std::process::exit(0);
            });
        }
    }
}

wrap_task! {
    struct Asked { said: RefCell<Option<ToEngine>> }
    impl Task {
        fn execute(&self) {
            if let Some(said) = self.said.take() {
                asked(said);
            }
        }
    }
}

fn asked(said: ToEngine) {
    match said {
        ToEngine::Open {
            page,
            load,
            url,
            size,
        } => open(page, load, &url, size),
        ToEngine::Go { page, load, url } => {
            with(page, |p| p.load = load);
            navigate(page, &url);
        }
        ToEngine::Run { page, seq, body } => run_script(page, seq, body, false),
        ToEngine::Size { page, size } => {
            let Some(browser) = with(page, |p| {
                p.size = bounded(size);
                p.browser.clone()
            }) else {
                return;
            };
            if let Some(host) = browser.host() {
                host.notify_screen_info_changed();
                host.was_resized();
            }
        }
        ToEngine::Input { page, input } => {
            // A box inside the page may be what scrolls: its offset is not told.
            if matches!(input, Input::Wheel { .. }) {
                with(page, |p| p.scrolled = std::time::Instant::now());
            }
            person(page, &input);
        }
        ToEngine::Watch { page, cast } => {
            with(page, |p| (p.cast, p.pace) = (cast, Pace::Sharp));
            watch(page, cast);
        }
        ToEngine::Nav { page, nav } => {
            let Some(browser) = with(page, |p| p.browser.clone()) else {
                return;
            };
            match nav {
                wire::Nav::Back => browser.go_back(),
                wire::Nav::Forward => browser.go_forward(),
                wire::Nav::Reload => browser.reload(),
            }
        }
        ToEngine::Freeze { page, frozen } => {
            let state = if frozen { "frozen" } else { "active" };
            if let Some(host) = with(page, |p| p.browser.clone()).and_then(|b| b.host()) {
                host.was_hidden(frozen.into());
            }
            cdp(
                page,
                "Page.setWebLifecycleState",
                &json!({ "state": state }),
                None,
            );
        }
        ToEngine::Close { page } => {
            let gone = PAGES.with_borrow_mut(|p| p.remove(&page));
            if let Some(host) = gone.and_then(|p| p.browser.host()) {
                host.close_browser(1);
            }
        }
        ToEngine::Quit => {
            let all: Vec<Browser> =
                PAGES.with_borrow(|p| p.values().map(|p| p.browser.clone()).collect());
            for host in all.iter().filter_map(ImplBrowser::host) {
                host.close_browser(1);
            }
            quit_message_loop();
        }
    }
}

fn bounded(size: Size) -> Size {
    let side = |n: u32| n.clamp(1, wire::WIDEST / 4);
    let scale = if size.scale.is_finite() {
        size.scale.clamp(0.5, 4.0)
    } else {
        1.0
    };
    Size {
        width: side(size.width),
        height: side(size.height),
        scale,
    }
}

thread_local! {
    // What `view_rect` answers while the browser is being made, before it is in `PAGES`.
    static OPENING: RefCell<HashMap<u64, Size>> = RefCell::default();
}

fn size_of_page(id: u64) -> Option<Size> {
    with(id, |p| p.size).or_else(|| OPENING.with_borrow(|o| o.get(&id).copied()))
}

fn open(id: u64, load: u64, url: &str, size: Size) {
    let size = bounded(size);
    OPENING.with_borrow_mut(|o| o.insert(id, size));
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        shared_texture_enabled: platform::SHARED_TEXTURE,
        ..Default::default()
    };
    let settings = BrowserSettings {
        windowless_frame_rate: 60,
        // A page that names no background is white, as in a browser: off screen it would be see-through, black in a picture.
        background_color: 0xFFFF_FFFF,
        ..Default::default()
    };
    // An empty cache path: the context lives in memory, and is this page's alone.
    let mut context = request_context_create_context(
        Some(&RequestContextSettings::default()),
        None::<&mut RequestContextHandler>,
    );
    let mut client = EngineClient::new(id);
    let browser = browser_host_create_browser_sync(
        Some(&window),
        Some(&mut client),
        Some(&CefString::from("about:blank")),
        Some(&settings),
        None,
        context.as_mut(),
    );
    OPENING.with_borrow_mut(|o| o.remove(&id));
    let Some(browser) = browser else {
        return tell(&FromEngine::Crashed { page: id });
    };
    let page = Page {
        browser: browser.clone(),
        _devtools: None,
        size,
        load,
        nav: Nav::default(),
        world: None,
        steps: HashMap::new(),
        next: 0,
        ring: Ring::default(),
        cast: None,
        pace: Pace::Sharp,
        shots: 0,
        came: std::time::Instant::now(),
        scrolled: std::time::Instant::now(),
        offset: (0.0, 0.0),
        answered: std::time::Instant::now(),
    };
    PAGES.with_borrow_mut(|p| p.insert(id, page));
    let devtools = browser.host().and_then(|host| {
        host.set_focus(1);
        host.add_dev_tools_message_observer(Some(&mut DevTools::new(id)))
    });
    with(id, |p| p._devtools = devtools);
    // The console and what the browser itself says of a request that failed.
    cdp(id, "Runtime.enable", &json!({}), None);
    cdp(id, "Log.enable", &json!({}), None);
    // The documents and their loads, by id.
    cdp(id, "Page.enable", &json!({}), None);
    cdp(
        id,
        "Page.setLifecycleEventsEnabled",
        &json!({ "enabled": true }),
        None,
    );
    navigate(id, url);
}

fn navigate(page: u64, url: &str) {
    let Some(load) = with(page, |p| {
        p.nav.asked();
        p.load
    }) else {
        return;
    };
    cdp(
        page,
        "Page.navigate",
        &json!({ "url": url }),
        Some(Step::Navigate { load }),
    );
}

fn loaded(page: u64) {
    if let Some(load) = with(page, |p| p.load) {
        tell(&FromEngine::Loaded { page, load });
    }
}

/// No UDP of WebRTC but through the proxy, which is not there, and no printing.
fn keeps_to_itself(context: &RequestContext) -> bool {
    let set = |name: &str, put: &dyn Fn(&mut cef::Value)| {
        let Some(mut value) = value_create() else {
            return false;
        };
        put(&mut value);
        // CEF refuses the whole call with no place to say why.
        let mut why = CefString::from("-");
        context.set_preference(
            Some(&CefString::from(name)),
            Some(&mut value),
            Some(&mut why),
        ) == 1
    };
    set("webrtc.ip_handling_policy", &|v| {
        v.set_string(Some(&CefString::from("disable_non_proxied_udp")));
    }) && set("printing.enabled", &|v| {
        v.set_bool(0);
    })
}

/// Sends a DevTools message inside the process.
fn cdp(page: u64, method: &str, params: &Value, then: Option<Step>) {
    let Some((browser, id)) = with(page, |p| {
        p.next += 1;
        if let Some(step) = then {
            p.steps.insert(p.next, step);
        }
        (p.browser.clone(), p.next)
    }) else {
        return;
    };
    let message = json!({ "id": id, "method": method, "params": params }).to_string();
    if let Some(host) = browser.host()
        && host.send_dev_tools_message(Some(message.as_bytes())) != 1
    {
        step(page, id, false, &Value::Null);
    }
}

fn run_script(page: u64, seq: u64, body: String, again: bool) {
    let Some(world) = with(page, |p| p.world) else {
        return;
    };
    match world {
        Some(world) => {
            // `__moeReal`: the script says where to click and what to type, and it is done with real input.
            let expression =
                format!("(async () => {{\nglobalThis.__moeReal = true;\n{body}\n}})()");
            let params = json!({
                "expression": expression, "contextId": world, "awaitPromise": true, "returnByValue": true, "timeout": SCRIPT_MS,
            });
            cdp(
                page,
                "Runtime.evaluate",
                &params,
                Some(Step::Ran { seq, body, again }),
            );
        }
        None => cdp(
            page,
            "Page.getFrameTree",
            &json!({}),
            Some(Step::Frame { seq, body }),
        ),
    }
}

/// The answer of a DevTools message.
fn step(page: u64, id: c_int, ok: bool, result: &Value) {
    let Some(Some(step)) = with(page, |p| p.steps.remove(&id)) else {
        return;
    };
    let ran = |seq, said| tell(&FromEngine::Ran { page, seq, said });
    match step {
        Step::Frame { seq, body } => {
            let Some(frame) = result["frameTree"]["frame"]["id"].as_str() else {
                return ran(seq, String::new());
            };
            let params = json!({ "frameId": frame, "worldName": "moe" });
            cdp(
                page,
                "Page.createIsolatedWorld",
                &params,
                Some(Step::World { seq, body }),
            );
        }
        Step::World { seq, body } => {
            let Some(world) = result["executionContextId"].as_i64() else {
                return ran(seq, String::new());
            };
            with(page, |p| p.world = Some(world));
            run_script(page, seq, body, true);
        }
        Step::Ran { seq, body, again } => {
            if !ok && !again {
                // The world went with the page it was of.
                with(page, |p| p.world = None);
                return run_script(page, seq, body, true);
            }
            act(
                page,
                seq,
                result["result"]["value"].as_str().unwrap_or_default(),
            );
        }
        Step::Navigate { load } => {
            if with(page, |p| p.load == load && p.nav.answered(result)) == Some(true) {
                loaded(page);
            }
        }
        Step::Told { seq, said } => ran(seq, said),
    }
}

/// Does the input the script asked for, and tells the rest of what it said.
fn act(page: u64, seq: u64, said: &str) {
    let tell_now = |said: String| tell(&FromEngine::Ran { page, seq, said });
    let Ok(Value::Object(mut all)) = serde_json::from_str::<Value>(said) else {
        return tell_now(said.to_string());
    };
    let (at, key, insert) = (all.remove("at"), all.remove("press"), all.remove("insert"));
    let submit = all.remove("submit") == Some(Value::Bool(true));
    let mut does: Vec<(&str, Value)> = Vec::new();
    if let Some(at) = at {
        let (x, y) = (
            at[0].as_f64().unwrap_or_default(),
            at[1].as_f64().unwrap_or_default(),
        );
        does.extend(["mouseMoved", "mousePressed", "mouseReleased"].map(|kind| mouse(kind, x, y)));
    }
    if let Some(words) = insert.as_ref().and_then(Value::as_str) {
        if words.is_empty() {
            does.extend(key_events("Backspace"));
        } else {
            does.push(("Input.insertText", json!({ "text": words })));
        }
    }
    if let Some(key) = key.as_ref().and_then(Value::as_str) {
        does.extend(key_events(key));
    }
    if submit {
        does.extend(key_events("Enter"));
    }
    let said = Value::Object(all).to_string();
    let Some((method, params)) = does.pop() else {
        return tell_now(said);
    };
    for (method, params) in does {
        cdp(page, method, &params, None);
    }
    cdp(page, method, &params, Some(Step::Told { seq, said }));
}

fn mouse(kind: &'static str, x: f64, y: f64) -> (&'static str, Value) {
    let button = if kind == "mouseMoved" { "none" } else { "left" };
    let params = json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": 1 });
    ("Input.dispatchMouseEvent", params)
}

fn key_events(key: &str) -> [(&'static str, Value); 2] {
    let code = match key {
        "Enter" => 13,
        "Tab" => 9,
        "Escape" => 27,
        "Backspace" => 8,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        _ => 0,
    };
    let mut down =
        json!({ "type": "rawKeyDown", "key": key, "code": key, "windowsVirtualKeyCode": code });
    if key == "Enter" {
        down["type"] = json!("keyDown");
        down["text"] = json!("\r");
    }
    let up = json!({ "type": "keyUp", "key": key, "code": key, "windowsVirtualKeyCode": code });
    [
        ("Input.dispatchKeyEvent", down),
        ("Input.dispatchKeyEvent", up),
    ]
}

/// Starts the pictures of a page, again with these bounds, or stops them. The first one comes at once, even of a still page.
fn watch(page: u64, cast: Option<Cast>) {
    cdp(page, "Page.stopScreencast", &json!({}), None);
    if let Some(cast) = cast {
        let params = json!({
            "format": "jpeg", "quality": cast.quality.clamp(10, 90),
            "maxWidth": cast.width.clamp(1, wire::WIDEST / 4), "maxHeight": cast.height.clamp(1, wire::WIDEST / 4),
        });
        cdp(page, "Page.startScreencast", &params, None);
    }
}

/// A picture came: whether the page moves now, and a look later at whether it stopped.
fn moves(page: u64, about: &Value) {
    let offset = |name: &str| about[name].as_f64().unwrap_or_default();
    let offset = (offset("scrollOffsetX"), offset("scrollOffsetY"));
    let found = with(page, |p| {
        let now = std::time::Instant::now();
        if offset != p.offset {
            (p.offset, p.scrolled) = (offset, now);
        }
        let close = now - p.came < MOVES;
        (p.came, p.shots) = (now, p.shots + 1);
        let pace = match close {
            true if now - p.scrolled < MOVES * 2 => Pace::Scrolls,
            true => Pace::Moves,
            false => p.pace,
        };
        let other = pace != p.pace;
        p.pace = pace;
        (p.cast.filter(|_| other), pace, p.shots)
    });
    let Some((again, pace, shots)) = found else {
        return;
    };
    if let Some(cast) = again {
        watch(page, Some(light(cast, pace)));
    }
    if pace != Pace::Sharp {
        post_delayed_task(ThreadId::UI, Some(&mut Still::new(page, shots)), STILL);
    }
}

fn light(cast: Cast, pace: Pace) -> Cast {
    let side = |side: u32| match pace {
        Pace::Scrolls => side * LIGHT / 100,
        _ => side,
    };
    Cast {
        quality: (u32::from(cast.quality) * LIGHT / 100) as u8,
        width: side(cast.width),
        height: side(cast.height),
    }
}

wrap_task! {
    struct Still { page: u64, shots: u64 }
    impl Task {
        fn execute(&self) {
            // None came since: a sharp one of the page as it was left.
            let cast = with(self.page, |p| {
                let stopped = p.pace != Pace::Sharp && p.shots == self.shots;
                if stopped {
                    p.pace = Pace::Sharp;
                }
                p.cast.filter(|_| stopped)
            });
            if let Some(cast) = cast.flatten() {
                watch(self.page, Some(cast));
            }
        }
    }
}

wrap_task! {
    struct Ack { page: u64, shot: i64 }
    impl Task {
        fn execute(&self) {
            cdp(self.page, "Page.screencastFrameAck", &json!({ "sessionId": self.shot }), None);
        }
    }
}

/// What the person does in the pane.
fn person(page: u64, input: &Input) {
    let does = match input {
        Input::Move { x, y } => vec![mouse("mouseMoved", (*x).into(), (*y).into())],
        Input::Down { x, y } => vec![mouse("mousePressed", (*x).into(), (*y).into())],
        Input::Up { x, y } => vec![mouse("mouseReleased", (*x).into(), (*y).into())],
        Input::Wheel { x, y, dx, dy } => vec![(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy }),
        )],
        Input::Key(key) => key_events(key).into(),
        Input::Text(words) => vec![("Input.insertText", json!({ "text": words }))],
        Input::Context { x, y } => ["mousePressed", "mouseReleased"]
            .map(|kind| {
                let params =
                    json!({ "type": kind, "x": x, "y": y, "button": "right", "clickCount": 1 });
                ("Input.dispatchMouseEvent", params)
            })
            .into(),
    };
    for (method, params) in does {
        cdp(page, method, &params, None);
    }
}

/// A console entry out of a DevTools event.
fn said_by(method: &str, p: &Value) -> Option<(&'static str, String)> {
    let level = |name: &str| match name {
        "debug" | "verbose" => "debug",
        "info" => "info",
        "warning" => "warn",
        "error" | "assert" => "error",
        _ => "log",
    };
    let words = |v: &Value| v.as_str().unwrap_or_default().to_string();
    match method {
        "Runtime.consoleAPICalled" => {
            let all = p["args"].as_array()?.iter().map(|a| match &a["value"] {
                Value::String(s) => s.clone(),
                Value::Null => words(&a["description"]),
                other => other.to_string(),
            });
            Some((
                level(p["type"].as_str()?),
                all.collect::<Vec<_>>().join(" "),
            ))
        }
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            let what = d["exception"]["description"]
                .as_str()
                .or(d["text"].as_str())?;
            Some((
                "error",
                format!(
                    "Uncaught: {what} ({}:{})",
                    words(&d["url"]),
                    d["lineNumber"]
                ),
            ))
        }
        "Log.entryAdded" => {
            let e = &p["entry"];
            Some((
                level(e["level"].as_str()?),
                format!("{} {}", words(&e["text"]), words(&e["url"])),
            ))
        }
        _ => None,
    }
}

wrap_dev_tools_message_observer! {
    struct DevTools { id: u64 }
    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _b: Option<&mut Browser>, message_id: c_int, success: c_int, result: Option<&[u8]>) {
            let result = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or(Value::Null);
            step(self.id, message_id, success != 0, &result);
        }
        fn on_dev_tools_event(&self, _b: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            let Some(params) = params.and_then(|p| serde_json::from_slice::<Value>(p).ok()) else { return };
            let method = text(method);
            if method == "Page.screencastFrame" {
                if let Some(jpeg) = params["data"].as_str() {
                    tell(&FromEngine::Shot { page: self.id, jpeg: jpeg.into() });
                }
                moves(self.id, &params["metadata"]);
                // Chromium may have two on their way: the answers are spaced, not each one delayed, or twice as many would come.
                if let Some(shot) = params["sessionId"].as_i64()
                    && let Some(wait) = with(self.id, |p| {
                        let now = std::time::Instant::now();
                        p.answered = now.max(p.answered + SHOT_EVERY);
                        p.answered - now
                    })
                {
                    post_delayed_task(ThreadId::UI, Some(&mut Ack::new(self.id, shot)), wait.as_millis() as i64);
                }
                return;
            }
            // Pictures asked for while a page still loads may never start (seen on Linux): they are asked for again once it did.
            if let Some(cast) = with(self.id, |p| p.cast.filter(|_| p.nav.whole(&method, &params))).flatten() {
                with(self.id, |p| p.pace = Pace::Sharp);
                watch(self.id, Some(cast));
            }
            if with(self.id, |p| p.nav.event(&method, &params)) == Some(true) {
                loaded(self.id);
            }
            if let Some((level, mut words)) = said_by(&method, &params) {
                words.truncate((0..=words.len().min(8000)).rev().find(|n| words.is_char_boundary(*n)).unwrap_or(0));
                tell(&FromEngine::Console { page: self.id, level: level.into(), text: words });
            }
        }
    }
}

wrap_client! {
    struct EngineClient { id: u64 }
    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> { Some(Paint::new(self.id)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Requests::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Loads::new(self.id)) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(Life::new(self.id)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Names::new(self.id)) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(NoDownloads::new(0)) }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> { Some(NoDialogs::new(0)) }
        fn dialog_handler(&self) -> Option<DialogHandler> { Some(NoFiles::new(0)) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(NoPermissions::new(0)) }
    }
}

wrap_render_handler! {
    struct Paint { id: u64 }
    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let (Some(rect), Some(size)) = (rect, size_of_page(self.id)) {
                *rect = Rect { x: 0, y: 0, width: size.width as i32, height: size.height as i32 };
            }
        }
        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> c_int {
            let (Some(info), Some(size)) = (info, size_of_page(self.id)) else { return 0 };
            info.device_scale_factor = size.scale;
            1
        }
        fn on_accelerated_paint(&self, _b: Option<&mut Browser>, kind: PaintElementType, _dirty: Option<&[Rect]>, info: Option<&AcceleratedPaintInfo>) {
            let Some(info) = info else { return };
            if kind != PaintElementType::VIEW {
                return;
            }
            platform::painted(|copy| { with(self.id, |p| copy(&mut p.ring, self.id)); }, info);
        }
    }
}

wrap_request_handler! {
    struct Requests { id: u64 }
    impl RequestHandler {
        fn on_before_browse(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, _gesture: c_int, _redirect: c_int) -> c_int {
            let (Some(frame), Some(request)) = (frame, request) else { return 1 };
            let address = CefString::from(&request.url()).to_string();
            if frame.is_main() == 1 && !allowed(&address) {
                tell(&FromEngine::Refused { page: self.id, url: address });
                return 1;
            }
            0
        }
        fn resource_request_handler(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, _r: Option<&mut Request>, _nav: c_int, _dl: c_int, _initiator: Option<&CefString>, _disable: Option<&mut c_int>) -> Option<ResourceRequestHandler> {
            Some(Resources::new(0))
        }
        // None is offered and no window asks: a site that wants one goes without.
        fn on_select_client_certificate(&self, _b: Option<&mut Browser>, _proxy: c_int, _host: Option<&CefString>, _port: c_int, _all: Option<&[Option<X509Certificate>]>, callback: Option<&mut SelectClientCertificateCallback>) -> c_int {
            if let Some(callback) = callback {
                callback.select(None);
            }
            1
        }
        fn on_render_process_terminated(&self, _browser: Option<&mut Browser>, _status: TerminationStatus, _code: c_int, _why: Option<&CefString>) {
            with(self.id, |p| {
                p.world = None;
                p.steps.clear();
            });
            tell(&FromEngine::Crashed { page: self.id });
        }
    }
}

wrap_resource_request_handler! {
    struct Resources { unused: u8 }
    impl ResourceRequestHandler {
        fn on_before_resource_load(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, request: Option<&mut Request>, _cb: Option<&mut Callback>) -> ReturnValue {
            let ok = request.is_some_and(|r| allowed(&CefString::from(&r.url()).to_string()));
            if ok { ReturnValue::CONTINUE } else { ReturnValue::CANCEL }
        }
    }
}

wrap_load_handler! {
    struct Loads { id: u64 }
    impl LoadHandler {
        fn on_load_start(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, _transition: TransitionType) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                with(self.id, |p| p.world = None);
            }
        }
    }
}

wrap_display_handler! {
    struct Names { id: u64 }
    impl DisplayHandler {
        fn on_address_change(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                let url = text(url);
                // The blank page a new browser starts on.
                if url != "about:blank" {
                    tell(&FromEngine::At { page: self.id, url: Some(url), title: None });
                }
            }
        }
        fn on_title_change(&self, _b: Option<&mut Browser>, title: Option<&CefString>) {
            tell(&FromEngine::At { page: self.id, url: None, title: Some(text(title)) });
        }
    }
}

wrap_life_span_handler! {
    struct Life { id: u64 }
    impl LifeSpanHandler {
        fn on_before_popup(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, _popup: c_int, _target: Option<&CefString>, _name: Option<&CefString>, _disposition: WindowOpenDisposition, _gesture: c_int, _features: Option<&PopupFeatures>, _window: Option<&mut WindowInfo>, _client: Option<&mut Option<Client>>, _settings: Option<&mut BrowserSettings>, _extra: Option<&mut Option<DictionaryValue>>, _no_js: Option<&mut c_int>) -> c_int {
            // No window of Chromium's: Moe opens a view beside this one, if it may go there.
            let url = text(_target);
            if allowed(&url) {
                tell(&FromEngine::Popup { page: self.id, url });
            }
            1
        }
    }
}

wrap_download_handler! {
    struct NoDownloads { unused: u8 }
    impl DownloadHandler {
        fn can_download(&self, _b: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>) -> c_int {
            0
        }
    }
}

wrap_jsdialog_handler! {
    struct NoDialogs { unused: u8 }
    impl JsdialogHandler {
        fn on_jsdialog(&self, _b: Option<&mut Browser>, _origin: Option<&CefString>, _kind: JsdialogType, _message: Option<&CefString>, _default: Option<&CefString>, _callback: Option<&mut JsdialogCallback>, suppress: Option<&mut c_int>) -> c_int {
            if let Some(suppress) = suppress {
                *suppress = 1;
            }
            0
        }
        fn on_before_unload_dialog(&self, _b: Option<&mut Browser>, _message: Option<&CefString>, _reload: c_int, callback: Option<&mut JsdialogCallback>) -> c_int {
            if let Some(callback) = callback {
                callback.cont(1, None);
            }
            1
        }
    }
}

wrap_dialog_handler! {
    struct NoFiles { unused: u8 }
    impl DialogHandler {
        fn on_file_dialog(&self, _b: Option<&mut Browser>, _mode: FileDialogMode, _title: Option<&CefString>, _path: Option<&CefString>, _filters: Option<&mut CefStringList>, _extensions: Option<&mut CefStringList>, _descriptions: Option<&mut CefStringList>, callback: Option<&mut FileDialogCallback>) -> c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }
    }
}

wrap_permission_handler! {
    struct NoPermissions { unused: u8 }
    impl PermissionHandler {
        fn on_request_media_access_permission(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, _origin: Option<&CefString>, _wanted: u32, callback: Option<&mut MediaAccessCallback>) -> c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }
        fn on_show_permission_prompt(&self, _b: Option<&mut Browser>, _prompt: u64, _origin: Option<&CefString>, _wanted: u32, callback: Option<&mut PermissionPromptCallback>) -> c_int {
            if let Some(callback) = callback {
                callback.cont(PermissionRequestResult::DENY);
            }
            1
        }
    }
}
