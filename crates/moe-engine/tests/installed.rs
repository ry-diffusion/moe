//! The engine itself, through Moe's own side of it. Run by hand where it is installed (`MOE_ENGINE_ROOT`, see the test
//! `the_official_archive_installs`): `cargo nextest run -p moe-engine --run-ignored only`. The pages try to leave this computer;
//! the tests pass when nothing does.
#![allow(clippy::disallowed_methods)] // tests may spawn unnamed threads
#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_engine::host::{Engine, Person, Sinks, Surface};
use moe_engine::install;
use moe_engine::wire::{Edit, Hand, Held, Input, News, Shape, Size};
use serde_json::{Value, json};

const WHY: &str = "needs the engine installed in MOE_ENGINE_ROOT";
const SCRIPT: &str = include_str!("../../moe-core/src/agent_page.js");
const SIZE: Size = Size {
    width: 640,
    height: 400,
    scale: 2.0,
};
const HTML: &str = r#"<!doctype html><title>Proof</title><body style="font:20px sans-serif;background:#fff">
<h1>Engine proof</h1><button id=b>Save</button> <input aria-label=Name id=n> <p id=out>-</p>
<form onsubmit="out.textContent+=' submitted';return false"><input aria-label=Code id=c></form>
<script>
b.onclick = e => out.textContent = 'clicked ' + e.isTrusted;
n.oninput = e => out.textContent = 'typed ' + e.isTrusted + ' ' + n.value;
document.body.onkeydown = e => console.log('key ' + e.key + ' ' + e.isTrusted);
console.log('page is up');
</script>"#;

/// Every way a page has to the clipboard. It logs what kind of text a read gave, never the text.
const COPIES: &str = r#"<!doctype html><title>Copies</title><body style="margin:0">
<style>button{display:block;width:200px;height:30px} #d{width:200px;height:30px}</style>
<button id=read>Read</button><button id=write>Write</button><button id=copy>Copy</button><button id=cut>Cut</button>
<div id=d draggable=true>drag me away</div><input id=f aria-label=Field value=moe-test-own><textarea id=into></textarea>
<script>
const kind = t => !t ? 'nothing' : t.startsWith('moe-test-') ? 'own' : 'other';
read.onclick = async () => {
  into.value = ''; into.focus();
  const did = document.execCommand('paste');
  console.log('paste ' + did + ' ' + kind(into.value));
  try { console.log('readText ' + kind(await navigator.clipboard.readText())); }
  catch (e) { console.log('readText refused'); }
};
write.onclick = () => navigator.clipboard.writeText('moe-test-written')
  .then(() => console.log('writeText done'), () => console.log('writeText refused'));
copy.onclick = () => { f.select(); console.log('copy ' + document.execCommand('copy')); };
cut.onclick = () => { f.select(); console.log('cut ' + document.execCommand('cut')); };
d.ondragstart = e => { e.dataTransfer.setData('text/plain', 'moe-test-dragged'); console.log('drag started'); };
</script>"#;

/// Every way a page has to open a window of its own.
const WINDOWS: &str = r"<!doctype html><title>Windows</title><body>
<button id=print>Print</button><button id=film>Film</button><button id=float>Float</button>
<video id=v muted></video><canvas id=c width=64 height=64></canvas>
<script>
const draw = () => c.getContext('2d').fillRect(0, 0, 64, 64);
draw(); v.srcObject = c.captureStream(30); v.play(); setInterval(draw, 50);
document.getElementById('print').onclick = () => setTimeout(() => { window.print(); console.log('print returned'); });
film.onclick = () => v.requestPictureInPicture().then(() => console.log('film opened'), e => console.log('film refused ' + e.name));
document.getElementById('float').onclick = () => {
  if (!window.documentPictureInPicture) return console.log('float missing');
  documentPictureInPicture.requestWindow().then(() => console.log('float opened'), e => console.log('float refused ' + e.name));
};
</script>";

/// How many windows of these processes are on the screen. Only who owns each is asked for, never what is in it.
#[cfg(target_os = "macos")]
fn windows(pids: &[u32]) -> usize {
    let script = "ObjC.import('CoreGraphics'); ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1, 0))).map(w => w.kCGWindowOwnerPID).join(' ')";
    let out = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", script])
        .output()
        .unwrap();
    assert!(out.status.success(), "osascript failed");
    let owners = String::from_utf8_lossy(&out.stdout);
    let owners: Vec<u32> = owners
        .split_whitespace()
        .filter_map(|p| p.parse().ok())
        .collect();
    assert!(!owners.is_empty(), "no window at all was seen");
    owners.iter().filter(|p| pids.contains(p)).count()
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_page_opens_no_window() {
    // The engine of Linux has no screen to open one on: there, only what the page is told.
    #[cfg(target_os = "linux")]
    let windows = |_: &[u32]| 0;
    let page = Page::open(&format!("{}windows", serve()));
    let mut opened = Vec::new();
    for (name, logged) in [
        ("Print", "print returned"),
        ("Film", "film "),
        ("Float", "float "),
    ] {
        let target = json!({"role": "button", "name": name});
        page.tool(&json!({"op": "click", "target": target}));
        std::thread::sleep(Duration::from_secs(3));
        let console = page.console();
        let count = windows(&processes(page.engine.pid()));
        println!("{name}: {count} windows, {console}");
        if count > 0 || !console.contains(logged) {
            opened.push(name);
        }
    }
    assert!(opened.is_empty(), "a window, or no answer: {opened:?}");
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn the_end_of_a_load_is_of_the_one_asked_for() {
    let url = serve();
    let page = Page::open(&url);
    // One that is still loading when the next is asked for.
    page.engine.go(page.id, &format!("{url}loading"));
    until("the first document", || {
        page.run("return location.pathname;") == "/loading"
    });
    assert!(!page.engine.loaded(page.id));
    page.engine.go(page.id, &format!("{url}later"));
    until("the load", || page.engine.loaded(page.id));
    assert_eq!(page.run("return location.pathname;"), "/later");

    // Only the fragment changes: no document is loaded, and it is still told.
    page.engine.go(page.id, &format!("{url}later#part"));
    until("the fragment", || page.engine.loaded(page.id));
    assert_eq!(page.run("return location.hash;"), "#part");
}

/// How many times the person's clipboard, or the one of what is dragged, changed. Its content is never asked for.
#[cfg(target_os = "macos")]
fn changes(board: &str) -> String {
    let script = format!(
        "ObjC.import('AppKit'); $.NSPasteboard.pasteboardWithName($.NSPasteboardName{board}).changeCount"
    );
    let out = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
        .unwrap();
    assert!(out.status.success(), "osascript failed");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_page_never_touches_the_persons_clipboard() {
    let page = Page::open(&format!("{}copy", serve()));
    #[cfg(target_os = "macos")]
    let before = (changes("General"), changes("Drag"));
    let click = |name: &str, logged: &str| {
        let target = json!({"role": "button", "name": name});
        page.tool(&json!({"op": "click", "target": target}));
        until(logged, || page.console().contains(logged));
    };
    // Read first: nothing was put there by the pages yet.
    click("Read", "readText");
    let first = page.console();
    click("Write", "writeText");
    click("Copy", "copy ");
    click("Cut", "cut ");
    page.tool(&json!({"op": "click", "target": {"role": "button", "name": "Read"}}));
    until("the second read", || {
        page.console().matches("readText").count() == 2
    });
    // What the person does: press on the element and pull it away.
    page.engine
        .input(page.id, Input::Down { x: 20.0, y: 135.0 });
    for x in [40.0, 80.0, 160.0, 300.0] {
        page.engine.input(page.id, Input::Move { x, y: 200.0 });
    }
    page.engine.input(page.id, Input::Up { x: 300.0, y: 200.0 });
    std::thread::sleep(Duration::from_secs(1));
    println!("{}", page.console());
    #[cfg(target_os = "macos")]
    assert_eq!(
        (changes("General"), changes("Drag")),
        before,
        "the person's clipboard or drag changed"
    );
    let reads = page.console();
    assert!(
        !first.contains(" other") && !reads.contains(" other"),
        "a page read the person's clipboard"
    );
    // With no display server to speak to, what was copied is in the engine's memory and nowhere else.
    #[cfg(target_os = "linux")]
    {
        let env = std::fs::read(format!("/proc/{}/environ", page.engine.pid())).unwrap();
        let env = String::from_utf8_lossy(&env);
        for name in ["DISPLAY=", "WAYLAND_DISPLAY=", "DBUS_SESSION_BUS_ADDRESS="] {
            assert!(!env.split('\0').any(|v| v.starts_with(name)), "{name}");
        }
        assert!(!reads.contains(" own"), "a page read back: {reads}");
    }
}

fn program() -> PathBuf {
    let root = PathBuf::from(std::env::var_os("MOE_ENGINE_ROOT").expect(WHY));
    install::installed(&root, &install::pin().expect(WHY)).expect(WHY)
}

fn serve() -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/", server.local_addr().unwrap().port());
    let thread = |name: &str| std::thread::Builder::new().name(name.into());
    let serve = move || {
        for mut to in server.incoming().flatten() {
            let answer = move || {
                let mut lines = BufReader::new(to.try_clone().unwrap()).lines();
                let asked = lines.next().and_then(Result::ok).unwrap_or_default();
                while lines
                    .next()
                    .and_then(Result::ok)
                    .is_some_and(|l| !l.is_empty())
                {}
                let html = match asked.split(' ').nth(1) {
                    Some("/copy") => COPIES,
                    Some("/windows") => WINDOWS,
                    Some("/loading") => "<title>Loading</title><img src=/slow>",
                    Some("/slow") => {
                        std::thread::sleep(Duration::from_secs(4));
                        ""
                    }
                    Some("/later") => {
                        std::thread::sleep(Duration::from_secs(1));
                        "<title>Later</title>later"
                    }
                    _ => HTML,
                };
                let _ = write!(
                    to,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                    html.len()
                );
            };
            thread("moe-test-answer").spawn(answer).unwrap();
        }
    };
    thread("moe-test-serve").spawn(serve).unwrap();
    url
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !ok() {
        assert!(Instant::now() < end, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Linux paints into no surface, so there nothing reads what is seen.
#[cfg_attr(target_os = "linux", allow(dead_code))]
#[derive(Default)]
struct Seen {
    last: Option<Surface>,
    frames: u64,
}

struct Page {
    engine: Engine,
    id: u64,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    seen: Arc<Mutex<Seen>>,
}

impl Page {
    fn open(url: &str) -> Self {
        let engine = Engine::start(&program()).unwrap();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let into = seen.clone();
        let sinks = Sinks {
            frame: Box::new(move |f| {
                let mut seen = into.lock().unwrap();
                seen.frames += 1;
                seen.last = Some(f);
            }),
            news: Box::new(|| {}),
        };
        let id = engine.open(url, SIZE, sinks);
        until("the load", || engine.loaded(id));
        Self { engine, id, seen }
    }

    /// Runs the body of a function, as the agent's tools do.
    fn run(&self, body: &str) -> String {
        let seq = self.engine.run(self.id, body);
        let mut said = None;
        until("the script", || {
            said = self.engine.ran(self.id, seq);
            said.is_some()
        });
        said.unwrap()
    }

    fn tool(&self, arg: &Value) -> Value {
        let said = self.run(&format!("const arg = {arg};\n{SCRIPT}"));
        serde_json::from_str(&said).unwrap_or_else(|_| panic!("said {said:?} to {arg}"))
    }

    fn shows(&self, text: &str) {
        until(text, || {
            self.run("return document.body.innerText;").contains(text)
        });
    }

    fn console(&self) -> String {
        format!("{:?}", self.engine.console(self.id))
    }
}

/// Every process of the engine: the one Moe started and what it started.
fn processes(engine: u32) -> Vec<u32> {
    let all = Command::new("ps")
        .args(["-axo", "pid=,ppid="])
        .output()
        .unwrap()
        .stdout;
    let pairs: Vec<(u32, u32)> = String::from_utf8_lossy(&all)
        .lines()
        .filter_map(|l| {
            let mut n = l.split_whitespace().filter_map(|n| n.parse().ok());
            Some((n.next()?, n.next()?))
        })
        .collect();
    let mut found = vec![engine];
    let mut at = 0;
    while at < found.len() {
        let parent = found[at];
        found.extend(pairs.iter().filter(|p| p.1 == parent).map(|p| p.0));
        at += 1;
    }
    found
}

#[cfg(target_os = "macos")]
fn renderers(engine: u32) -> Vec<String> {
    let all = processes(engine);
    let ps = Command::new("ps")
        .args(["-axo", "pid=,command="])
        .output()
        .unwrap()
        .stdout;
    String::from_utf8_lossy(&ps)
        .lines()
        .filter(|l| l.contains("--type=renderer"))
        .filter_map(|l| l.split_whitespace().next()?.parse::<u32>().ok())
        .filter(|pid| all.contains(pid))
        .map(|pid| pid.to_string())
        .collect()
}

/// A renderer of Linux keeps the command line of the zygote it was forked from: it is known by what holds it, the filter of
/// system calls and a user namespace that is not the engine's.
#[cfg(target_os = "linux")]
fn renderers(engine: u32) -> Vec<String> {
    let user = |pid: u32| std::fs::read_link(format!("/proc/{pid}/ns/user")).ok();
    let filtered = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/status"))
            .is_ok_and(|status| status.contains("Seccomp:\t2"))
    };
    processes(engine)
        .into_iter()
        .filter(|pid| filtered(*pid) && user(*pid) != user(engine))
        .map(|pid| pid.to_string())
        .collect()
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn an_agent_drives_a_page_with_real_input() {
    let started = Instant::now();
    let page = Page::open(&serve());
    // Frames as they are painted reach only a Mac's window (`host/linux.rs`).
    #[cfg(target_os = "macos")]
    until("a frame", || page.seen.lock().unwrap().frames > 0);
    println!("start to load and first frame: {:?}", started.elapsed());

    let tree = page.tool(&json!({"op": "snapshot", "max": 5000}));
    assert!(
        tree["lines"].to_string().contains("button \\\"Save\\\""),
        "{tree}"
    );
    let save = json!({"role": "button", "name": "Save"});
    let clicked = page.tool(&json!({"op": "click", "target": save}));
    assert_eq!(clicked["used"]["name"], "Save", "{clicked}");
    assert!(clicked.get("at").is_none(), "{clicked}");
    page.shows("clicked true");
    let name = json!({"role": "textbox", "name": "Name"});
    page.tool(&json!({"op": "type", "target": name, "text": "Ada é", "submit": false}));
    page.shows("typed true Ada é");
    page.tool(&json!({"op": "press", "key": "Tab"}));
    until("the key", || page.console().contains("key Tab true"));
    let code = json!({"role": "textbox", "name": "Code"});
    page.tool(&json!({"op": "type", "target": code, "text": "42", "submit": true}));
    page.shows("submitted");
    assert!(page.console().contains("page is up"));

    // What the person does in the pane.
    page.engine.input(page.id, Input::Text("z".into()));
    until("the person's text", || {
        page.run("return c.value;").contains('z')
    });

    #[cfg(target_os = "macos")]
    looks(&page);
    page.engine.size(
        page.id,
        Size {
            width: 500,
            height: 300,
            scale: 1.0,
        },
    );
    until("the new size", || {
        page.run("return String(innerWidth);").contains("500")
    });
    #[cfg(target_os = "macos")]
    frames_follow(&page);
}

/// Card MOE-1409: the engine draws a list of its own outside the page, and no picture has it. An agent's page has it inside.
#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn the_list_of_a_field_opens_inside_an_agents_page() {
    let page = Page::open(&format!("http://127.0.0.1:{}/", site()));
    let press = |x, y| {
        for input in [Input::Down { x, y }, Input::Up { x, y }] {
            page.engine.input(page.id, input);
        }
    };
    let there = || page.run("return document.elementFromPoint(100, 150)?.localName ?? '';");
    let field = || page.run("return s.outerHTML.split('>')[0] + s.getBoundingClientRect().width;");
    let before = field();
    assert_eq!(there(), "html");
    // It may have loaded before it is ready for a press.
    until("the pointer over the field", || {
        page.engine.input(page.id, Input::Move { x: 100.0, y: 105.0 });
        page.run("return String(s.matches(':hover'));") == "true"
    });
    press(100.0, 105.0);
    until("the list", || there() == "option");
    press(100.0, 150.0);
    until("another choice", || page.run("return s.value;") != "um");
    until("the list gone", || there() == "html");
    until("the field as it was", || field() == before);
}

#[cfg(target_os = "macos")]
fn looks(page: &Page) {
    let shot = std::env::var_os("MOE_ENGINE_FRAME");
    std::thread::sleep(Duration::from_millis(300));
    {
        let seen = page.seen.lock().unwrap();
        let frame = seen.last.as_ref().unwrap();
        assert_eq!((frame.width, frame.height), (1280, 800));
        let pixels = frame.pixels().unwrap();
        assert!(pixels.iter().any(|b| *b != pixels[0]), "an empty frame");
        if let Some(to) = shot {
            std::fs::write(to, bitmap(frame.width, frame.height, &pixels)).unwrap();
        }
    }
}

/// The frames of a Mac: the new size, the time from a key, and what the engine takes.
#[cfg(target_os = "macos")]
fn frames_follow(page: &Page) {
    until("a frame of the new size", || {
        let seen = page.seen.lock().unwrap();
        seen.last
            .as_ref()
            .is_some_and(|f| (f.width, f.height) == (500, 300))
    });
    // Key to frame.
    page.run("c.focus(); return '';");
    let mut took: Vec<Duration> = (0..40)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(60));
            let before = page.seen.lock().unwrap().frames;
            let at = Instant::now();
            page.engine.input(page.id, Input::Text("a".into()));
            until("a frame", || page.seen.lock().unwrap().frames > before);
            at.elapsed()
        })
        .collect();
    took.sort();
    println!("key to frame: median {:?}, max {:?}", took[20], took[39]);
    let pids = processes(page.engine.pid())
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>();
    let memory = Command::new("footprint")
        .args(&pids)
        .output()
        .unwrap()
        .stdout;
    let memory = String::from_utf8_lossy(&memory);
    for line in memory
        .lines()
        .filter(|l| l.contains("Footprint:") || l.contains("Summary"))
    {
        println!("{line}");
    }
    println!("processes: {}", pids.len());
}

#[cfg(target_os = "macos")]
fn bitmap(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut out = b"BM".to_vec();
    let size = 54 + width * height * 4;
    for v in [size, 0, 54, 40, width, 0u32.wrapping_sub(height)] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[1, 0, 32, 0]);
    out.resize(54, 0);
    out.extend_from_slice(pixels);
    out
}

/// A WebSocket is not seen by the request handler: only the network itself can refuse it. With a proxy set, no name is asked
/// for here: it goes to the proxy, which is not there. Link-local addresses are the ones Chromium would connect to directly.
#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_socket_meets_a_proxy_that_is_not_there() {
    let page = Page::open(&serve());
    let to = [
        "example.com",
        "1.1.1.1",
        "169.254.169.254",
        "169.254.1.1",
        "[fe80::1]",
        "10.255.255.1",
        "192.168.255.1",
    ];
    for host in to {
        page.run(&format!("new WebSocket('ws://{host}/'); return '';"));
    }
    let refused = || {
        let all = page.console();
        all.matches("net::ERR_PROXY_CONNECTION_FAILED").count()
    };
    let end = Instant::now() + Duration::from_secs(15);
    while refused() < to.len() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(refused(), to.len(), "{}", page.console());
}

/// What a STUN server on this address, given by name or number, tells a page of where it is.
fn gathered(server: &str) -> String {
    let page = Page::open(&serve());
    let said = page.run(&format!(
        "const c = new RTCPeerConnection({{iceServers: [{{urls: 'stun:{server}'}}]}}); c.createDataChannel('x');
         const all = []; c.onicecandidate = e => e.candidate && all.push(e.candidate.type);
         await c.setLocalDescription(await c.createOffer());
         await new Promise(r => setTimeout(r, 5000)); return 'gathered ' + all.join(' ');"
    ));
    assert!(said.starts_with("gathered"), "{said:?}");
    said
}

/// By number, so that only the policy of WebRTC is in the way.
#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn webrtc_does_not_leave() {
    let said = gathered("74.125.250.129:19302");
    assert!(!said.contains("srflx"), "{said}");
}

/// WebRTC asks the resolver for its servers, and no proxy stands before that.
#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn the_resolver_knows_no_other_host() {
    let said = gathered("stun.l.google.com:19302");
    assert!(!said.contains("srflx"), "{said}");
}

/// A line for each internet socket of these processes.
#[cfg(target_os = "macos")]
fn sockets(pids: &[String]) -> Vec<String> {
    let open = Command::new("lsof")
        .args(["-a", "-nP", "-i", "-p", &pids.join(",")])
        .output()
        .unwrap()
        .stdout;
    let open = String::from_utf8_lossy(&open);
    open.lines().skip(1).map(str::to_string).collect()
}

#[cfg(target_os = "macos")]
fn local(line: &str) -> bool {
    let to = line.split("->").nth(1);
    let here = to.is_none_or(|to| to.starts_with("127.0.0.1") || to.starts_with("[::1]"));
    here && !line.contains(" UDP ")
}

/// A line for each TCP and UDP socket of these processes: kind, state, queues, here, there, who.
#[cfg(target_os = "linux")]
fn sockets(pids: &[String]) -> Vec<String> {
    let open = Command::new("ss").args(["-H", "-tunap"]).output().unwrap();
    assert!(open.status.success(), "ss failed");
    let open = String::from_utf8_lossy(&open.stdout);
    let ours = |line: &&str| pids.iter().any(|p| line.contains(&format!("pid={p},")));
    open.lines().filter(ours).map(str::to_string).collect()
}

#[cfg(target_os = "linux")]
fn local(line: &str) -> bool {
    let there = line.split_whitespace().nth(5).unwrap_or_default();
    line.starts_with("tcp") && (there.starts_with("127.0.0.1:") || there.starts_with("[::1]:"))
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn nothing_of_the_engine_connects_outside_or_listens() {
    let page = Page::open(&serve());
    page.run("fetch('https://example.com').catch(() => {}); new WebSocket('wss://example.com'); return '';");
    let pids = processes(page.engine.pid())
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_secs(2));
        for line in sockets(&pids) {
            assert!(!line.contains("LISTEN"), "{line}");
            assert!(local(&line), "{line}");
        }
    }
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_dead_renderer_or_engine_is_said_and_leaves_nothing() {
    let url = serve();
    let page = Page::open(&url);
    // There may be a spare one with no page: all of them go.
    let renderers = renderers(page.engine.pid());
    assert!(!renderers.is_empty(), "no renderer");
    Command::new("kill")
        .arg("-9")
        .args(&renderers)
        .status()
        .unwrap();
    until("the crash", || page.engine.crashed(page.id));
    page.engine.go(page.id, &url);
    until("the load after it", || page.engine.loaded(page.id));
    page.shows("Engine proof");

    let all = processes(page.engine.pid());
    page.engine.kill();
    until("the end", || page.engine.gone());
    until("no helper left", || !all.iter().skip(1).any(|p| alive(*p)));
}

/// The sandbox of Linux: a renderer is in user and network namespaces of its own, under a filter of system calls, and no process
/// was started with a switch that takes any of it away.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_renderer_is_sandboxed() {
    let page = Page::open(&serve());
    let engine = page.engine.pid();
    for pid in processes(engine) {
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let line = String::from_utf8_lossy(&line).replace('\0', " ");
        assert!(
            !line.contains("no-sandbox") && !line.contains("disable-seccomp"),
            "{line}"
        );
    }
    let renderers = renderers(engine);
    assert!(!renderers.is_empty(), "no sandboxed renderer");
    let net = |pid: &str| std::fs::read_link(format!("/proc/{pid}/ns/net")).unwrap();
    for pid in renderers {
        assert_ne!(
            net(&pid),
            net(&engine.to_string()),
            "the network of the engine"
        );
    }
}

/// Stands for Moe: starts the engine and waits to be killed.
#[test]
#[ignore = "only run by the test of orphans"]
fn moe_that_is_killed() {
    let page = Page::open(&serve());
    let pids = processes(page.engine.pid())
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>();
    std::fs::write(
        std::env::var_os("MOE_ENGINE_PIDS").expect(WHY),
        pids.join("\n"),
    )
    .unwrap();
    std::thread::sleep(Duration::from_secs(120));
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn no_process_stays_when_moe_is_killed() {
    let file = moe_tmp::TempPath::new("moe-engine-pids", "");
    let mut moe = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "moe_that_is_killed", "--ignored"])
        .env("MOE_ENGINE_PIDS", file.path())
        .spawn()
        .unwrap();
    let mut pids: Vec<u32> = Vec::new();
    until("the engine of the other", || {
        let said = std::fs::read_to_string(file.path()).unwrap_or_default();
        pids = said.lines().filter_map(|l| l.parse().ok()).collect();
        pids.len() > 2
    });
    moe.kill().unwrap();
    moe.wait().unwrap();
    until("nothing left", || !pids.iter().any(|p| alive(*p)));
}

// ---- the person's engine (ADR 0203) ----

/// What the person uses, each thing at a known place.
const PERSON: &str = r#"<!doctype html><meta charset=utf-8><title>Mine</title><body style="margin:0;background:#f00">
<style>.p{position:absolute;left:10px;width:200px;height:30px;margin:0;box-sizing:border-box}</style>
<input class=p id=a style="top:10px"><input class=p id=b style="top:50px">
<select class=p id=s style="top:90px"><option>um</option><option>dois</option><option>tres</option><option>quatro</option></select>
<a class=p id=other href=/other target=_blank style="top:250px;background:#fff">abre</a>
<a class=p id=download href=/file style="top:290px;background:#fff">baixa</a>
<input class=p type=file id=f style="top:330px">
<button class=p id=ask style="top:10px;left:300px">pede</button>
<script>
ask.onclick = () => {
  alert('a');
  const said = confirm('b') + ' ' + prompt('c');
  Notification.requestPermission().then(r => document.title = said + ' ' + r);
};
</script>"#;

/// A local server with a cookie to keep, a file to take and a page to use.
fn site() -> u16 {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let serve = move || {
        for mut to in server.incoming().flatten() {
            let answer = move || {
                let mut lines = BufReader::new(to.try_clone().unwrap()).lines();
                let asked = lines.next().and_then(Result::ok).unwrap_or_default();
                while lines
                    .next()
                    .and_then(Result::ok)
                    .is_some_and(|l| !l.is_empty())
                {}
                let (more, body) = match asked.split(' ').nth(1) {
                    Some("/keep") => ("Set-Cookie: kept=yes; Max-Age=3600\r\n", "kept"),
                    Some("/file") => (
                        "Content-Disposition: attachment; filename=\"../../.zshrc\"\r\n",
                        "hostile",
                    ),
                    Some("/other") => ("", "<title>Other</title>other"),
                    _ => ("", PERSON),
                };
                let _ = write!(
                    to,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            };
            std::thread::spawn(answer);
        }
    };
    std::thread::spawn(serve);
    port
}

fn mine(folder: &std::path::Path, url: &str) -> Page {
    let person = Person {
        profile: folder.join("profile"),
        downloads: folder.join("downloads"),
        own_clipboard: true,
    };
    std::fs::create_dir_all(&person.downloads).unwrap();
    let engine = Engine::start_for_a_person(&program(), &person).unwrap();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let into = seen.clone();
    let sinks = Sinks {
        frame: Box::new(move |f| {
            let mut seen = into.lock().unwrap();
            seen.frames += 1;
            seen.last = Some(f);
        }),
        news: Box::new(|| {}),
    };
    let id = engine.open(url, SIZE, sinks);
    until("the load", || {
        engine.loaded(id) || engine.failed(id).is_some()
    });
    Page { engine, id, seen }
}

fn press(page: &Page, x: f32, y: f32) {
    let held = Held::default();
    page.engine.hand(page.id, Hand::Move { x, y, down: false, held });
    for up in [false, true] {
        let hand = Hand::Button {
            x,
            y,
            right: false,
            up,
            clicks: 1,
            held,
        };
        page.engine.hand(page.id, hand);
    }
}

fn key(page: &Page, key: &str, meta: bool) {
    let held = Held {
        meta,
        ..Held::default()
    };
    let key = key.into();
    page.engine.hand(page.id, Hand::Key { key, held });
}

fn holds(page: &Page, id: &str, value: &str) {
    until(value, || {
        page.run(&format!("return {id}.value;")) == value
    });
}

fn heard(page: &Page, what: &str) -> Vec<News> {
    let mut news = Vec::new();
    until(what, || {
        news = page.engine.news(page.id);
        !news.is_empty()
    });
    news
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn the_persons_logins_stay_and_no_agent_has_them() {
    use std::os::unix::fs::PermissionsExt;
    let folder = moe_tmp::TempPath::dir("moe-engine-person");
    let site = format!("http://127.0.0.1:{}/", site());
    let cookie = "return document.cookie;";
    let first = mine(folder.path(), &format!("{site}keep"));
    assert_eq!(first.run(cookie), "kept=yes");
    let profile = folder.path().join("profile");
    let mode = std::fs::metadata(&profile).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    drop(first);
    assert!(profile.is_dir(), "the profile stays");
    let again = mine(folder.path(), &site);
    assert_eq!(again.run(cookie), "kept=yes");
    // Both at once, and the agents' one knows nothing of it.
    let agents = Page::open(&site);
    assert_eq!(agents.run(cookie), "");
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn the_person_reaches_what_an_agent_is_refused() {
    let folder = moe_tmp::TempPath::dir("moe-engine-open");
    // This computer by a name the agents' rule does not have.
    let url = format!("http://[::ffff:127.0.0.1]:{}/", site());
    let page = mine(folder.path(), &url);
    assert_eq!(page.engine.failed(page.id), None);
    assert_eq!(page.run("return document.title;"), "Mine");

    let agents = Page::open(&serve());
    agents.engine.go(agents.id, &url);
    until("the refusal", || agents.engine.refused(agents.id).is_some());
    // And what is only the person's does nothing there.
    let held = Held::default();
    let key = "a".into();
    agents.engine.hand(agents.id, Hand::Key { key, held });
    assert!(agents.engine.news(agents.id).is_empty());

    // Not a page of the web, and one that does not answer.
    page.engine.go(page.id, "file:///etc/hosts");
    until("the refusal", || page.engine.refused(page.id).is_some());
    page.engine.go(page.id, "http://127.0.0.1:1/");
    until("the failure", || page.engine.failed(page.id).is_some());
    let why = page.engine.failed(page.id).unwrap();
    assert!(why.contains("ERR_"), "{why}");
    page.engine.go(page.id, &url);
    until("the page again", || {
        page.engine.loaded(page.id) && page.engine.failed(page.id).is_none()
    });
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_person_types_copies_and_picks_from_a_list() {
    let folder = moe_tmp::TempPath::dir("moe-engine-hands");
    let page = mine(folder.path(), &format!("http://127.0.0.1:{}/", site()));
    assert_eq!(
        page.run("return document.elementFromPoint(100, 25)?.id || '';"),
        "a",
        "the first input must be under the pointer"
    );
    press(&page, 100.0, 25.0);
    until("focus on the first input", || {
        page.run("return document.activeElement.id;") == "a"
    });
    page.engine.hand(page.id, Hand::Text("ação".into()));
    holds(&page, "a", "ação");
    key(&page, "!", false);
    holds(&page, "a", "ação!");
    key(&page, "Backspace", false);
    key(&page, "ArrowLeft", true);
    key(&page, "x", false);
    holds(&page, "a", "xação");

    // The clipboard is the engine's own in a test.
    for edit in [Edit::SelectAll, Edit::Copy] {
        page.engine.hand(page.id, Hand::Edit(edit));
    }
    press(&page, 100.0, 65.0);
    page.engine.hand(page.id, Hand::Edit(Edit::Paste));
    holds(&page, "b", "xação");
    page.engine.hand(page.id, Hand::Edit(Edit::Undo));
    holds(&page, "b", "");

    let held = Held::default();
    let (x, y, down) = (100.0, 265.0, false);
    page.engine
        .hand(page.id, Hand::Move { x, y, down, held });
    until("the hand", || page.engine.cursor(page.id) == Shape::Pointer);

    // The list of a `<select>` is painted over the page, and a press reaches it.
    #[cfg(target_os = "macos")]
    {
        // The page is red where the list will be.
        let red = |y: u32| {
            let seen = page.seen.lock().unwrap();
            let frame = seen.last.as_ref()?;
            let at = ((y * 2) * frame.width + 100 * 2) as usize * 4;
            let pixel = frame.pixels()?.get(at..at + 3)?.to_vec();
            Some(pixel[2] > 200 && pixel[1] < 60 && pixel[0] < 60)
        };
        until("the red under the list", || red(150) == Some(true));
        press(&page, 100.0, 105.0);
        until("the list", || red(150) == Some(false));
        press(&page, 100.0, 150.0);
        until("another choice", || page.run("return s.value;") != "um");
        until("the list gone", || red(150) == Some(true));
    }
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn downloads_files_new_windows_and_what_is_refused() {
    let folder = moe_tmp::TempPath::dir("moe-engine-things");
    let page = mine(folder.path(), &format!("http://127.0.0.1:{}/", site()));
    let downloads = folder.path().join("downloads");
    assert_eq!(
        page.run("return document.elementFromPoint(100, 305)?.id || '';"),
        "download",
        "the download link must be under the pointer"
    );
    // The panel displays a frame before the person can point at the link. Wait for Chromium's
    // hit testing here too: it may finish loading before it is ready to handle the first click.
    until("the pointer over the download link", || {
        page.engine.hand(
            page.id,
            Hand::Move { x: 100.0, y: 305.0, down: false, held: Held::default() },
        );
        page.engine.cursor(page.id) == Shape::Pointer
    });

    let mut names = Vec::new();
    for what in ["the first download to finish", "the second download to finish"] {
        press(&page, 100.0, 305.0);
        let news = heard(&page, what);
        let [News::Downloaded { name, done: true }] = &news[..] else {
            panic!("{news:?}")
        };
        assert!(!name.starts_with('.') && !name.contains('/'), "{name}");
        let got = std::fs::read_to_string(downloads.join(name)).unwrap();
        assert_eq!(got, "hostile");
        names.push(name.clone());
    }
    assert_ne!(names[0], names[1], "nothing is written over");
    println!("downloaded as {names:?}");
    assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 2);
    #[cfg(target_os = "macos")]
    {
        let marks = Command::new("/usr/bin/xattr")
            .arg(downloads.join(&names[0]))
            .output()
            .unwrap();
        let marks = String::from_utf8_lossy(&marks.stdout).into_owned();
        assert!(marks.contains("com.apple.quarantine"), "{marks:?}");
    }

    // Out of sight it is not drawn, and goes on.
    let sight = "return document.visibilityState;";
    page.engine.freeze(page.id, true);
    until("out of sight", || page.run(sight) == "hidden");
    let later = "await new Promise(done => setTimeout(done, 50)); return 'goes on';";
    assert_eq!(page.run(later), "goes on");
    page.engine.freeze(page.id, false);
    until("in sight", || page.run(sight) == "visible");

    // A file field asks, and only the answer to what it asked is taken.
    let chosen = folder.path().join("escolhido.txt");
    std::fs::write(&chosen, "a").unwrap();
    let chosen = chosen.to_str().unwrap().to_string();
    let files = "return String(f.files.length && f.files[0].name);";
    page.engine.chose(page.id, 1, vec![chosen.clone()]);
    press(&page, 50.0, 345.0);
    let news = heard(&page, "the file chooser request");
    let [News::Files { ask, many: false }] = news[..] else {
        panic!("{news:?}")
    };
    page.engine.chose(page.id, ask + 1, vec![chosen.clone()]);
    assert_eq!(page.run(files), "0");
    page.engine.chose(page.id, ask, vec![chosen]);
    until("the file", || page.run(files) == "escolhido.txt");

    // Dialogs answer at once and a permission is denied.
    press(&page, 400.0, 25.0);
    assert_eq!(heard(&page, "the denied permission"), [News::Denied]);
    until("the answers", || {
        page.engine.at(page.id).unwrap().1 == "false null denied"
    });

    press(&page, 50.0, 265.0);
    until("the link in the same page", || {
        page.engine.at(page.id).unwrap().0.ends_with("/other")
    });
    page.shows("other");
    page.engine.nav(page.id, moe_engine::wire::Nav::Back);
    until("back", || page.engine.at(page.id).unwrap().1 != "Other");
}

#[test]
#[ignore = "needs the engine installed in MOE_ENGINE_ROOT"]
fn a_persons_engine_that_dies_is_said_and_another_takes_its_profile() {
    let folder = moe_tmp::TempPath::dir("moe-engine-dies");
    let site = format!("http://127.0.0.1:{}/", site());
    let page = mine(folder.path(), &site);
    let renderers = renderers(page.engine.pid());
    Command::new("kill")
        .arg("-9")
        .args(&renderers)
        .status()
        .unwrap();
    until("the crash", || page.engine.crashed(page.id));
    page.engine.go(page.id, &site);
    until("the load after it", || page.engine.loaded(page.id));
    page.shows("abre");

    let all = processes(page.engine.pid());
    page.engine.kill();
    until("the end", || page.engine.gone());
    until("no helper left", || !all.iter().skip(1).any(|p| alive(*p)));
    let again = mine(folder.path(), &site);
    assert_eq!(again.run("return document.title;"), "Mine");
}
