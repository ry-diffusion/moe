//! Card MOE-1312 (ADR 0196): a project's `.figcraft` in FigCraft's web page. FigCraft itself is stood in for: its page by a few files, its
//! server by a script that answers `files add` and `links create` as it does and by a socket of this test on the server's port. Nothing is
//! downloaded and no real Moe is opened.

#![allow(clippy::disallowed_methods)] // tests may spawn unnamed threads
#![allow(clippy::result_large_err)] // tungstenite's own refusal

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_daemon::auth::{Actor, Auth, AuthConfig, system_clock};
use moe_daemon::design::install::{SERVER, VERSION, WEB_FILES};
use moe_daemon::policy::Scope;
use moe_daemon::remote::Remote;
use moe_host::hub::Hub;
use moe_proto::{ClientKind, Command, CommandFrame, DesignOpened, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, ProtoError, Reason, Reply, RequestId, WelcomeFrame};
use moe_tmp::TempPath;
use tungstenite::client::IntoClientRequest as _;
use tungstenite::{Message, WebSocket};

const INDEX: &str = "<html><head><script type=\"module\">start()</script></head><body></body></html>";
const BEFORE: &[u8] = b"the person's design";
const AFTER: &str = "the design as the editor has it";

pub(crate) struct Rig {
    pub remote: Arc<Remote>,
    auth: Arc<Auth>,
    pub tmp: TempPath,
    /// The devices: one that controls, one that reads.
    pub control: (String, String),
    read: (String, String),
}

fn script(at: &Path, text: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, format!("#!/bin/sh\n{text}")).unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The server's end of a socket, as far as the daemon cares: it upgrades and sends back what it gets.
fn echo(listener: TcpListener) {
    for stream in listener.incoming().map_while(Result::ok) {
        std::thread::spawn(move || {
            let Ok(mut ws) = tungstenite::accept(stream) else { return };
            while let Ok(m) = ws.read() {
                if (m.is_binary() || m.is_text()) && ws.send(m).is_err() {
                    break;
                }
            }
        });
    }
}

impl Rig {
    pub fn new(tag: &str) -> Self {
        let tmp = TempPath::dir(&format!("moe-design-{tag}"));
        let project = tmp.path().join("project");
        std::fs::create_dir_all(project.join("design")).unwrap();
        std::fs::write(project.join("design/app.figcraft"), BEFORE).unwrap();
        std::fs::write(tmp.path().join("outside.figcraft"), "not of the project").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("outside.figcraft"), project.join("out.figcraft")).unwrap();
        std::os::unix::fs::symlink(tmp.path(), project.join("up")).unwrap();
        std::fs::write(project.join("notes.txt"), "x").unwrap();

        let data = tmp.path().join("figcraft");
        for name in WEB_FILES {
            let at = data.join(VERSION).join("web").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, if name == "index.html" { INDEX } else { "js" }).unwrap();
        }
        let calls = tmp.path().join("calls");
        // Each link has a number of its own, so a test sees which one was revoked.
        script(
            &data.join(VERSION).join(SERVER),
            &format!(
                r#"echo "$*" >> {calls}
n=$(wc -l < {calls} | tr -d ' ')
case "$1 $2" in
"serve --listen") exec sleep 600 ;;
"files add") printf 'Added file f%s (app)\nNew edit link p1 for file f%s:\n  ws://x/?file=f&token=pub1\nNew view link p2 for file f%s:\n  ws://x/?file=f&token=pub2\n' "$n" "$n" "$n" ;;
"links create") printf 'New %s link l%s for file %s:\n  ws://x/?file=%s&token=t%s\n' "$6" "$n" "$3" "$3" "$n" ;;
esac
"#,
                calls = calls.display()
            ),
        );
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || echo(listener));

        let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig { max_connections_per_device: 8, ..AuthConfig::default() }, None);
        let root = project.clone();
        let prompt = Arc::new(Silent);
        let remote = Remote::new(auth.clone(), Hub::default(), Arc::new(move || vec![root.clone()]), 0, prompt, true);
        remote.designs().set_up(data, port, Duration::from_secs(1), tmp.path().join("Info.plist"));
        let pair = |scope, name: &str| {
            let (code, _) = auth.issue_code(scope).unwrap();
            let p = auth.pair(Ipv4Addr::LOCALHOST.into(), code.expose(), name).unwrap();
            (p.device_id, p.token.expose().to_string())
        };
        let (control, read) = (pair(Scope::Control, "tablet"), pair(Scope::Read, "phone"));
        remote.listen(0, moe_daemon::streams::StreamsConfig::default(), None).unwrap();
        Self { remote, auth, tmp, control, read }
    }

    fn addr(&self) -> SocketAddr {
        self.remote.addr().unwrap()
    }

    pub fn project(&self) -> String {
        self.tmp.path().join("project").display().to_string()
    }

    pub fn file(&self) -> PathBuf {
        self.tmp.path().join("project/design/app.figcraft")
    }

    pub fn calls(&self) -> String {
        std::fs::read_to_string(self.tmp.path().join("calls")).unwrap_or_default()
    }

    pub fn open(&self, token: &str, path: &str, edit: bool) -> Result<DesignOpened, ProtoError> {
        match ask(self.addr(), token, Command::OpenDesignFile { project: self.project(), path: path.into(), edit, view: false })? {
            Reply::DesignOpened(o) => Ok(o),
            other => panic!("{other:?}"),
        }
    }

    pub fn save(&self, token: &str, copy: bool) -> Result<String, ProtoError> {
        match ask(self.addr(), token, Command::SaveDesignFile { project: self.project(), path: "design/app.figcraft".into(), copy })? {
            Reply::Message(m) => Ok(m.message),
            other => panic!("{other:?}"),
        }
    }

    fn log(&self, kind: &str) -> Vec<(Option<String>, Option<String>, String)> {
        self.auth.audit_lines(200).into_iter().filter(|r| r.kind == kind).map(|r| (r.device_name, r.target, r.result)).collect()
    }

    /// The page's socket, as a browser opens it from a sandboxed page: no token, no cookie, `Origin: null`.
    fn socket(&self, path: &str, origin: Option<&str>) -> Result<WebSocket<TcpStream>, u16> {
        let tcp = TcpStream::connect(self.addr()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut req = format!("ws://{}{path}", self.addr()).into_client_request().unwrap();
        if let Some(o) = origin {
            req.headers_mut().insert("Origin", o.parse().unwrap());
        }
        tungstenite::client(req, tcp).map(|(ws, _)| ws).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => r.status().as_u16(),
            other => panic!("{other}"),
        })
    }

    fn http(&self, request: &str) -> (u16, String) {
        let mut s = TcpStream::connect(self.addr()).unwrap();
        write!(s, "{request} HTTP/1.1\r\nHost: moe.test\r\n\r\n").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        (answer.split(' ').nth(1).unwrap().parse().unwrap(), answer)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.remote.stop();
    }
}

struct Silent;

impl moe_daemon::remote::LocalAuth for Silent {
    fn confirm(&self, _: &str) -> moe_daemon::remote::LocalAuthResult {
        moe_daemon::remote::LocalAuthResult::Approved
    }
}

/// One command of a device over `/v1`, on a connection of its own.
fn ask(addr: SocketAddr, token: &str, command: Command) -> Result<Reply, ProtoError> {
    let tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
    let mut req = format!("ws://{addr}/v1").into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (mut ws, _) = tungstenite::client(req, tcp).unwrap();
    let hello = HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Desktop, resume_from: None } };
    ws.send(Message::Binary(hello.to_wire().unwrap().into())).unwrap();
    let mut frame = || loop {
        if let Message::Binary(b) = ws.read().unwrap() {
            break b.to_vec();
        }
    };
    WelcomeFrame::from_wire(&frame()).unwrap();
    ws.send(Message::Binary(CommandFrame { v: PROTOCOL, id: RequestId(1), command }.to_wire().unwrap().into())).unwrap();
    let mut frame = || loop {
        if let Message::Binary(b) = ws.read().unwrap() {
            break b.to_vec();
        }
    };
    loop {
        match Envelope::from_wire(&frame()).unwrap().event {
            Event::Reply { id, reply } if id.0 == 1 => return Ok(reply),
            Event::Error { id: Some(id), error } if id.0 == 1 => return Err(error),
            _ => {}
        }
    }
}

/// Whether the other end closes the socket within `limit`.
fn closes(ws: &mut WebSocket<TcpStream>, limit: Duration) -> bool {
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let end = Instant::now() + limit;
    while Instant::now() < end {
        match ws.read() {
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return true,
            Ok(m) if m.is_close() => return true,
            Ok(_) => {}
        }
    }
    false
}

pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Seen on 2027-01-01: the server of a Moe that had closed held the store, and the next one could not draw.
#[test]
fn a_server_left_behind_ends_before_another_starts() {
    let rig = Rig::new("orphan");
    let data = rig.tmp.path().join("figcraft");
    let spawn = |args: &[&str]| std::process::Command::new("sh").args(["-c", "while :; do sleep 0.1; done"]).args(args).spawn().unwrap();
    let mut orphan = spawn(&[data.join(VERSION).join(SERVER).to_str().unwrap()]);
    std::fs::write(data.join("server.pid"), orphan.id().to_string()).unwrap();
    rig.open(&rig.control.1, "design/app.figcraft", true).unwrap();
    assert!(!orphan.wait().unwrap().success(), "it was ended");
    let kept = std::fs::read_to_string(data.join("server.pid")).unwrap();
    assert_ne!(kept, orphan.id().to_string());
    // A number that is another program's by now is left alone.
    let other = Rig::new("not-ours");
    let mut alive = spawn(&[]);
    std::fs::write(other.tmp.path().join("figcraft/server.pid"), alive.id().to_string()).unwrap();
    other.open(&other.control.1, "design/app.figcraft", true).unwrap();
    assert!(alive.try_wait().unwrap().is_none());
    alive.kill().unwrap();
    alive.wait().unwrap();
}

#[test]
fn a_ticket_opens_the_socket_once_and_only_from_the_sandboxed_page() {
    let rig = Rig::new("ticket");
    let o = rig.open(&rig.control.1, "design/app.figcraft", true).unwrap();
    assert!(o.edit && o.page == "/view/design/?control" && o.socket.starts_with("/view/s/") && o.local.is_none(), "{o:?}");
    for origin in [None, Some("https://evil.example"), Some("http://127.0.0.1")] {
        assert_eq!(rig.socket(&o.socket, origin).err(), Some(403), "{origin:?}");
    }
    let mut ws = rig.socket(&o.socket, Some("null")).unwrap();
    ws.send(Message::Binary(vec![1, 2, 3].into())).unwrap();
    assert_eq!(ws.read().unwrap().into_data().as_ref(), [1, 2, 3], "bytes go to the server and back");
    assert_eq!(rig.socket(&o.socket, Some("null")).err(), Some(401), "a ticket works once");
    assert_eq!(rig.socket("/view/s/nothing/", Some("null")).err(), Some(401));
    // The page's origin opens nothing else.
    for path in ["/v1", "/v1/link", "/v1/pair", "/view/design/"] {
        assert!(matches!(rig.socket(path, Some("null")).err(), Some(403 | 404)), "{path}");
    }
    let target = format!("project:{} file:design/app.figcraft", rig.project());
    assert!(rig.log("open_design_file").contains(&(Some("tablet".into()), Some(target.clone()), "ok".into())));
    assert!(rig.log("design_socket").contains(&(Some("tablet".into()), Some(format!("{target} edit open")), "ok".into())));
    assert!(!format!("{:?}", rig.auth.audit_lines(200)).contains(o.socket.split('/').nth(3).unwrap()), "no ticket in the log");
    drop(ws);
    // The link made for this ticket ends with its socket.
    let link = format!("l{}", o.socket.rsplit_once("token=t").unwrap().1);
    until("the link is revoked", || rig.calls().contains(&format!("links revoke {} {link}", o.socket.split_once("file=").unwrap().1.split('&').next().unwrap())));
    // Nobody uses the server: it stops.
    until("the server stops", || !rig.remote.designs().is_running());
}

#[test]
fn a_revoke_or_a_change_of_scope_closes_the_socket() {
    let rig = Rig::new("revoke");
    let open = || rig.socket(&rig.open(&rig.control.1, "design/app.figcraft", true).unwrap().socket, Some("null")).unwrap();
    let mut ws = open();
    assert!(!closes(&mut ws, Duration::from_millis(300)));
    rig.auth.grant(&rig.control.0, "read", &Actor::Host).unwrap();
    assert!(closes(&mut ws, Duration::from_secs(3)), "a downgrade ends an edit socket");
    rig.auth.grant(&rig.control.0, "control", &Actor::Host).unwrap();
    let mut ws = open();
    let unused = rig.open(&rig.control.1, "design/app.figcraft", true).unwrap();
    rig.auth.revoke(&rig.control.0, &Actor::Host).unwrap();
    assert!(closes(&mut ws, Duration::from_secs(1)), "a revoke ends it at once");
    assert_eq!(rig.socket(&unused.socket, Some("null")).err(), Some(401), "and a ticket not yet used");
}

#[test]
fn a_device_that_only_reads_never_gets_a_way_to_edit() {
    let rig = Rig::new("read");
    for asked in [true, false] {
        let o = rig.open(&rig.read.1, "design/app.figcraft", asked).unwrap();
        assert!(!o.edit, "{asked}");
        assert_eq!(o.page, if asked { "/view/design/?control" } else { "/view/design/embed?control" });
    }
    let access: Vec<String> = rig.calls().lines().filter_map(|l| l.strip_prefix("links create ")).map(|l| l.split(' ').nth(2).unwrap().to_owned()).collect();
    assert_eq!(access, ["view", "view"], "the server never made an edit link for it");
    assert_eq!(rig.save(&rig.read.1, false).unwrap_err().code, ErrorCode::Forbidden);
    assert_eq!(rig.save(&rig.read.1, true).unwrap_err().code, ErrorCode::Forbidden);
    let err = ask(rig.addr(), &rig.read.1, Command::InstallDesignEditor).unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
}

#[test]
fn only_a_figcraft_file_inside_a_known_project_opens() {
    let rig = Rig::new("path");
    let token = &rig.control.1;
    for path in ["../outside.figcraft", "out.figcraft", "up/outside.figcraft", "notes.txt", "/etc/hosts", "design/../design/app.figcraft", "design", ""] {
        assert_eq!(rig.open(token, path, true).unwrap_err().code, ErrorCode::NotFound, "{path:?}");
    }
    let elsewhere = Command::OpenDesignFile { project: rig.tmp.path().display().to_string(), path: "outside.figcraft".into(), edit: true, view: false };
    assert_eq!(ask(rig.addr(), token, elsewhere).unwrap_err().reason, Some(Reason::ProjectNotFound));
    let big = rig.tmp.path().join("project/big.figcraft");
    std::fs::File::create(&big).unwrap().set_len(moe_daemon::design::MAX_FILE + 1).unwrap();
    assert_eq!(rig.open(token, "big.figcraft", true).unwrap_err().code, ErrorCode::BadRequest);
    assert!(!rig.calls().contains("files add"), "nothing reached the server");
    // The list has no link and nothing outside.
    let Reply::DesignFiles(list) = ask(rig.addr(), &rig.read.1, Command::ListDesignFiles { project: rig.project() }).unwrap() else { panic!() };
    let paths: Vec<&str> = list.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["big.figcraft", "design/app.figcraft"]);
}

#[test]
fn a_save_is_what_the_page_has_and_never_goes_over_a_file_that_changed() {
    let rig = Rig::new("save");
    let pages = Arc::new(Pages::default());
    let views = moe_daemon::views::Views::new(Box::new(Browser(Some(pages.clone()))));
    rig.remote.set_views(views.clone());
    let token = &rig.control.1;
    assert_eq!(rig.save(token, false).unwrap_err().reason, Some(Reason::NothingToChange), "never opened");
    // Nobody looked at it yet: its page opens to be asked.
    as_view(&rig, token);
    assert_eq!(std::fs::read(rig.file()).unwrap(), BEFORE, "opening writes nothing");
    assert_eq!(rig.save(token, false).unwrap(), "design/app.figcraft");
    assert_eq!(std::fs::read_to_string(rig.file()).unwrap(), AFTER);
    // What was just written is what the server has: it is not imported again, and saves again.
    rig.open(token, "design/app.figcraft", true).unwrap();
    assert_eq!(rig.calls().matches("files add").count(), 1);
    rig.save(token, false).unwrap();

    std::fs::write(rig.file(), "pulled from somewhere else").unwrap();
    assert_eq!(rig.save(token, false).unwrap_err().reason, Some(Reason::DesignChanged));
    assert_eq!(std::fs::read_to_string(rig.file()).unwrap(), "pulled from somewhere else");
    assert_eq!(rig.save(token, true).unwrap(), "design/app (Moe).figcraft");
    assert_eq!(rig.save(token, true).unwrap(), "design/app (Moe 2).figcraft", "a copy is never written over either");
    assert_eq!(std::fs::read_dir(rig.tmp.path().join("project/design")).unwrap().count(), 3, "no temporary file stays");
    // The changed file is taken in again when it is opened.
    rig.open(token, "design/app.figcraft", true).unwrap();
    assert_eq!(rig.calls().matches("files add").count(), 2);
    // The View has not seen it: it is still in the copy from before (MOE-1585).
    assert_eq!(rig.save(token, false).unwrap_err().reason, Some(Reason::DesignChanged));
    views.close(views.list()[0].view);
    as_view(&rig, token);

    let plist = "<key>CFBundleShortVersionString</key>\n<string>99.0.0</string>";
    std::fs::write(rig.tmp.path().join("Info.plist"), plist).unwrap();
    assert_eq!(rig.save(token, false).unwrap_err().reason, Some(Reason::AppNewer));

    let target = format!("project:{} file:design/app.figcraft", rig.project());
    let saves = rig.log("save_design_file");
    assert!(saves.contains(&(Some("tablet".into()), Some(target.clone()), "ok".into())), "{saves:?}");
    assert!(saves.contains(&(Some("tablet".into()), Some(target), "error".into())), "{saves:?}");
}

#[test]
fn the_page_is_sandboxed_and_is_a_closed_set() {
    let rig = Rig::new("page");
    for path in ["/view/design/", "/view/design/embed", "/view/design/figcraft-web-46858eec654a3805.js"] {
        let (status, answer) = rig.http(&format!("GET {path}"));
        assert_eq!(status, 200, "{path}");
        let csp = answer.lines().find(|l| l.starts_with("Content-Security-Policy")).unwrap();
        assert!(csp.contains("sandbox allow-scripts allow-downloads;") && !csp.contains("allow-same-origin") && csp.contains("frame-ancestors 'self'"), "{csp}");
        assert!(!answer.contains("Set-Cookie"), "{path}");
    }
    assert!(rig.http("GET /view/design/").1.contains("href=\"/\""), "a way back to Moe");
    for path in ["/view/design/../files.json", "/view/design/nothing", "/view/design/%2e%2e/files.json", "/view/", "/view/other/"] {
        assert_eq!(rig.http(&format!("GET {path}")).0, 404, "{path}");
    }
    assert_eq!(rig.http("POST /view/design/").0, 404);
}

/// The engine as far as a view of a design goes: what it was told to open, and what its page answers when it is asked for the file.
#[derive(Default)]
struct Pages(std::sync::Mutex<Vec<String>>, std::sync::Mutex<Option<String>>);

impl moe_daemon::views::Engine for Pages {
    fn gone(&self) -> bool {
        false
    }
    fn open(&self, url: &str, _: moe_engine::wire::Size, _: moe_daemon::views::Slot) -> u64 {
        let mut all = self.0.lock().unwrap();
        all.push(url.into());
        all.len() as u64
    }
    fn at(&self, _: u64) -> Option<(String, String)> {
        Some(("http://127.0.0.1/the-address".into(), "FigCraft".into()))
    }
    fn run(&self, _: u64, body: &str) -> u64 {
        let file = base64::engine::general_purpose::STANDARD.encode(AFTER);
        let said = match body.split_once(".slice(") {
            None => format!("[{},\"\"]", file.len()),
            Some((_, part)) => {
                let (from, to) = part.trim_end_matches(");").split_once(", ").unwrap();
                file[from.parse().unwrap()..to.parse::<usize>().unwrap().min(file.len())].into()
            }
        };
        *self.1.lock().unwrap() = Some(said);
        1
    }
    fn ran(&self, _: u64, _: u64) -> Option<String> {
        self.1.lock().unwrap().take()
    }
    fn size(&self, _: u64, _: moe_engine::wire::Size) {}
    fn input(&self, _: u64, _: moe_engine::wire::Input) {}
    fn watch(&self, _: u64, _: Option<moe_engine::wire::Cast>) {}
    fn shot(&self, _: u64, _: u64) -> Option<(u64, Arc<str>)> {
        None
    }
}

/// `None`: the browser is not on this computer.
struct Browser(Option<Arc<Pages>>);

impl moe_daemon::views::Source for Browser {
    fn ready(&self) -> bool {
        self.0.is_some()
    }
    fn start(&self) -> Result<Arc<dyn moe_daemon::views::Engine>, String> {
        self.0.clone().map(|p| p as _).ok_or_else(|| "no engine".into())
    }
}

pub(crate) fn as_view(rig: &Rig, token: &str) -> DesignOpened {
    let asked = Command::OpenDesignFile { project: rig.project(), path: "design/app.figcraft".into(), edit: true, view: true };
    match ask(rig.addr(), token, asked).unwrap() {
        Reply::DesignOpened(o) => o,
        other => panic!("{other:?}"),
    }
}

/// The host and what comes after it, and the socket that the fragment names.
pub(crate) fn parts_of(url: &str) -> (SocketAddr, String, String) {
    let (page, join) = url.strip_prefix("http://").unwrap().split_once("?control#to=").unwrap();
    let (host, path) = page.split_once('/').unwrap();
    let socket = join.replace("%3A", ":").replace("%2F", "/").replace("%3F", "?").replace("%3D", "=").replace("%26", "&");
    let socket = socket.strip_prefix(&format!("ws://{host}")).expect("the socket is at the same door").to_owned();
    (host.parse().unwrap(), format!("/{path}"), socket)
}

/// MOE-1391: an agent gives the person the same View they open themselves, and only of a design of its project.
#[test]
fn an_agent_opens_a_design_for_the_person() {
    let rig = Rig::new("agent");
    let views = moe_daemon::views::Views::new(Box::new(Browser(Some(Arc::new(Pages::default())))));
    rig.remote.set_views(views.clone());
    let project = PathBuf::from(rig.project());
    let open = |at: &Path, path: &str| moe_daemon::design::open_for_agent(&rig.remote, at, path, "Salvar no projeto");
    let said = open(&project, "./design/app.figcraft").unwrap();
    let view = views.list().remove(0);
    assert!(said.starts_with(&format!("view: {}\n", view.view)) && said.contains("\"Salvar no projeto\"") && !said.contains("open already") && !said.contains("http"), "{said}");
    assert_eq!(as_view(&rig, &rig.control.1).view, Some(view.view), "it is the person's own");
    let again = open(&project.join("design"), &rig.file().display().to_string()).unwrap();
    assert!(again.contains("open already") && views.list().len() == 1, "{again}");
    for path in ["notes.txt", "out.figcraft", "up/outside.figcraft", "../outside.figcraft", "/etc/hosts", "no.figcraft", ""] {
        assert!(open(&project, path).unwrap_err().contains("not a .figcraft file of this project"), "{path}");
    }
    assert!(open(rig.tmp.path(), "outside.figcraft").unwrap_err().contains("not in a project"));
    assert_eq!(views.list().len(), 1);
    std::fs::remove_dir_all(rig.tmp.path().join("figcraft").join(VERSION)).unwrap();
    assert!(open(&project, "design/app.figcraft").unwrap_err().contains("not downloaded"));
}

#[test]
fn a_design_is_a_view_that_opens_by_itself_when_somebody_looks() {
    let rig = Rig::new("view");
    let pages = Arc::new(Pages::default());
    let views = moe_daemon::views::Views::new(Box::new(Browser(Some(pages.clone()))));
    rig.remote.set_views(views.clone());
    let o = as_view(&rig, &rig.control.1);
    assert!(o.page.is_empty() && o.socket.is_empty() && o.view.is_some(), "{o:?}");
    assert_eq!(as_view(&rig, &rig.control.1).view, o.view, "one file is one view");
    let told = |blocked| {
        let info = views.list().remove(0);
        assert_eq!((info.title.as_str(), info.url.as_str(), info.kind), ("app", "", moe_proto::ViewKind::App), "its address is nobody's to see");
        assert_eq!((info.project, info.design.as_deref(), info.blocked), (Some(rig.project()), Some("design/app.figcraft"), blocked));
    };
    told(false);
    assert!(pages.0.lock().unwrap().is_empty() && !rig.remote.designs().is_running(), "nobody looks at it yet");

    let mut look = views.look(o.view.unwrap()).unwrap();
    look.say(moe_engine::wire::Viewer::Room(moe_engine::wire::Size { width: 900, height: 700, scale: 1.0 }), true);
    until("the page opens", || !pages.0.lock().unwrap().is_empty());
    let url = pages.0.lock().unwrap()[0].clone();
    let (door, page, socket) = parts_of(&url);
    assert_ne!(door, rig.addr(), "a door of its own, which is there with remote access off too");
    let get = |path: &str| {
        let mut s = TcpStream::connect(door).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        (answer.split(' ').nth(1).unwrap().parse::<u16>().unwrap(), answer)
    };
    let (status, html) = get(&page);
    assert!(status == 200 && html.contains("start()") && html.contains("sandbox allow-scripts") && html.contains("collab.join") && !html.contains("Moe</a>"), "{html}");
    assert!(rig.http("GET /view/design/").1.contains("Moe</a>"), "a tab of a browser has the way back");
    for path in ["/", "/assets/x.js", "/pair", "/v1"] {
        assert_eq!(get(path).0, 404, "{path}");
    }
    let join = |path: &str| {
        let mut req = format!("ws://{door}{path}").into_client_request().unwrap();
        req.headers_mut().insert("Origin", "null".parse().unwrap());
        tungstenite::client(req, TcpStream::connect(door).unwrap()).map(|(ws, _)| ws).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => r.status().as_u16(),
            other => panic!("{other}"),
        })
    };
    assert_eq!(join("/v1").err(), Some(404), "it is no way into Moe");
    let mut ws = join(&socket).unwrap();
    ws.send(Message::Binary(vec![7].into())).unwrap();
    assert_eq!(ws.read().unwrap().into_data().as_ref(), [7]);
    assert_eq!(join(&socket).err(), Some(401), "once");
    std::thread::sleep(Duration::from_millis(400));
    told(false);
    assert!(views.close(o.view.unwrap()));
}

#[test]
fn a_design_waits_for_the_browser_and_a_reader_still_gets_the_page() {
    let rig = Rig::new("waits");
    let views = moe_daemon::views::Views::new(Box::new(Browser(None)));
    rig.remote.set_views(views.clone());
    let o = as_view(&rig, &rig.control.1);
    assert!(o.view.is_some() && views.list()[0].blocked, "the view is there and says what is missing");
    let mut look = views.look(o.view.unwrap()).unwrap();
    look.say(moe_engine::wire::Viewer::Room(moe_engine::wire::Size { width: 900, height: 700, scale: 1.0 }), true);
    until("whoever looks hears why", || views.list()[0].trouble.as_deref() == Some("no engine"));
    drop(look);
    let o = as_view(&rig, &rig.read.1);
    assert!(o.view.is_none() && !o.edit && o.page == "/view/design/?control", "{o:?}");
}

/// The real editor in the real engine, by hand: MOE_ENGINE_PROGRAM, MOE_FIGCRAFT (a folder as `install` leaves it), MOE_DESIGN (a
/// `.figcraft` file) and MOE_VIEW_OUT, where the pictures go.
#[test]
#[ignore = "needs the engine and FigCraft installed"]
fn a_real_design_is_drawn_in_a_view() {
    use moe_engine::wire::{Input, PICTURE_HEADER, Size, Viewer};
    let var = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
    let rig = Rig::new("real");
    let out = var("MOE_VIEW_OUT");
    std::fs::copy(var("MOE_DESIGN"), rig.file()).unwrap();
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    rig.remote.designs().set_up(var("MOE_FIGCRAFT"), port, Duration::from_secs(60), out.join("none"));
    let views = moe_daemon::views::Views::new(Box::new(moe_daemon::views::Installed::new(&out.join("data"), true)));
    rig.remote.set_views(views.clone());
    let view = as_view(&rig, &rig.control.1).view.unwrap();
    let mut look = views.look(view).unwrap();
    let began = Instant::now();
    look.say(Viewer::Room(Size { width: 1280, height: 800, scale: 1.0 }), true);
    let mut shows = |name: &str, secs: u64| {
        let end = Instant::now() + Duration::from_secs(secs);
        let mut last = Vec::new();
        while Instant::now() < end {
            if let Ok(Some(picture)) = look.picture() {
                println!("{name}: {} ms, {} bytes", began.elapsed().as_millis(), picture.len());
                last = picture;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !last.is_empty() {
            std::fs::write(out.join(format!("{name}.jpg")), &last[PICTURE_HEADER..]).unwrap();
        }
    };
    shows("asks", 6);
    assert_eq!(views.list()[0].trouble, None);
    let mut touch = views.look(view).unwrap();
    if let Some((x, y)) = std::env::var("MOE_TAP").ok().and_then(|at| at.split_once(',').map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))) {
        for said in [Input::Move { x, y }, Input::Down { x, y }, Input::Up { x, y }] {
            touch.say(Viewer::Input(said), true);
        }
    }
    shows("joined", 4);
    // What the page gives is the design: a file of FigCraft's, about as large as the one that was opened.
    let (was, bytes) = (std::fs::metadata(rig.file()).unwrap().len(), views.saved(&rig.project(), "design/app.figcraft").unwrap().unwrap().0);
    println!("saved: {} bytes, of {was}", bytes.len());
    std::fs::write(out.join("saved.figcraft"), &bytes).unwrap();
    assert!(bytes.len() as u64 > was / 2);
    views.shutdown();
}
