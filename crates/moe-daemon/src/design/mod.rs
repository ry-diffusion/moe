//! A project's `.figcraft` file in `FigCraft`'s web page, from any device (ADR 0196).
//!
//! **The page is not Moe.** It is served with a CSP `sandbox` without `allow-same-origin`, so its origin is opaque: no cookie, no storage,
//! and `/v1` refuses its `Origin: null`. Its socket is let in by a ticket alone ([`socket`]): made over `/v1` for one device, one file and
//! one right, good once and for two minutes. Behind the ticket is a `figcraft-server` on loopback, started when a design opens and stopped
//! when nobody uses it, with a share link of its own for each ticket, revoked when the socket ends.
//!
//! The server keeps its own copy of a file and never writes the project's: saving is [`Designs::save`], a command of its own.

pub mod agent;
mod commands;
pub mod install;

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_proto::{Command, DesignFile, DesignFiles, DesignOpened, ErrorCode, ProtoError, Reason, Reply};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::audit::AuditResult;
use crate::auth::{Actor, Session};
use crate::net::{self, Config, Role};
use crate::policy::Scope;
use crate::remote::Remote;
use crate::secret::sha256_hex;
use crate::views::Opened;
use crate::web::{self, Head, Response};
use install::{SERVER, VERSION, WEB_FILES};

/// The page and its files.
pub const PAGE_PATH: &str = "/view/design/";
/// The page's socket: a ticket follows.
pub const SOCKET_PATH: &str = "/view/s/";

/// The largest file opened or saved: what the server takes by default.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// The page is 15 MB to fetch and then asks for one tap before it opens its socket.
const TICKET_LIFE: Duration = Duration::from_secs(120);
const MAX_TICKETS: usize = 64;
/// How long the server stays with nobody using it.
const IDLE: Duration = Duration::from_secs(60);
const TOOL: Duration = Duration::from_secs(30);
/// Which process the server is, in its folder.
const PID: &str = "server.pid";
const LOOK: Duration = Duration::from_millis(200);
const EXTENSION: &str = "figcraft";
const MOST_FILES: usize = 200;
const MOST_ENTRIES: usize = 20_000;
const DEEPEST: usize = 6;
const SKIPPED: [&str; 4] = ["node_modules", "target", "deps", "_build"];

/// Moe's own typeface, which the page has no other way to draw (ADR 0230): in no folder of the release, and never downloaded.
const LETTERS: [(&str, &[u8]); 4] = [
    ("moe/Regular.ttf", include_bytes!("../../../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf")),
    ("moe/Medium.ttf", include_bytes!("../../../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf")),
    ("moe/SemiBold.ttf", include_bytes!("../../../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf")),
    ("moe/Bold.ttf", include_bytes!("../../../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf")),
];

/// Gives the page Moe's typeface. Before it goes into a file: after that, each would be a step of undo and would fit everybody's text again.
const LETTERS_IN: &str = r#"
const again = () => new Promise((r) => setTimeout(r, 50));
while (!window.figcraft) await again();
for (const weight of ["Regular", "Medium", "SemiBold", "Bold"]) {
  try {
    const letters = await (await fetch(`/view/design/moe/${weight}.ttf`)).blob();
    const data = await new Promise((done, failed) => {
      const reader = new FileReader();
      reader.onload = () => done(reader.result);
      reader.onerror = () => failed(reader.error);
      reader.readAsDataURL(letters);
    });
    await figcraft.execute("text.loadFont", { data });
  } catch (e) {
    console.warn("Moe's typeface was not loaded", e);
  }
}
"#;

/// After [`LETTERS_IN`]. Goes into the file by the page's own channel (`?control`, `window.figcraft`), and puts away the empty document the page
/// starts with. Asked by [`crate::views::Views::saved`], it leaves the file as it is now where the engine's scripts, which do not see the
/// page's, can read it. Asked by an agent's call (`moe-ask`, ADR 0230), it gives the channel one request and leaves the answer there.
const IN: &str = r##"
const [link, as] = location.hash.slice("#to=".length).split("&as=").map(decodeURIComponent);
const inside = (async () => {
  if (as) await figcraft.execute("pref.userName", { name: as });
  await figcraft.execute("collab.join", { link });
  // Until the file is here, what would be saved is an empty document.
  while ((await figcraft.execute("collab.peers", {})).status !== "live") await again();
  await figcraft.execute("file.close", { index: 0, force: true });
})();
// A change that the server refuses is undone, and nobody but the page's own list of notices is told.
const undone = async () => {
  const { notices } = await figcraft.request("ui.inspect", {});
  return (notices?.items ?? []).map((n) => n.text).filter((t) => /couldn't (be (applied|kept)|undo|redo)/i.test(t));
};
let heard = 0;
// What was drawn is the server's when it says so, and not before.
const settled = async () => {
  for (let n = 0; n < 400; n++) {
    const { status, reason, upload } = await figcraft.execute("collab.peers", {});
    if (status !== "live") throw new Error(`the live session of the design is ${status}${reason ? `: ${reason}` : ""}`);
    if (upload?.stage === "saved") {
      const all = await undone();
      const news = all.length - heard;
      heard = all.length;
      if (news > 0) throw new Error(all[0]);
      return true;
    }
    await again();
  }
  throw new Error("the server did not take the last changes yet");
};
document.addEventListener("moe-ask", async () => {
  const said = document.documentElement.dataset;
  const asked = said.moeAsked;
  const { method, params } = JSON.parse(asked);
  let answer;
  try {
    await inside;
    const own = { commands: () => figcraft.commands(), settled };
    answer = [true, (await (own[method] ?? (() => figcraft.request(method, params)))()) ?? null];
  } catch (e) {
    answer = [false, String(e?.message ?? e)];
  }
  // It is read in pieces, which would cut a letter in two.
  const plain = JSON.stringify(answer).replace(/[\u0080-\uffff]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
  if (said.moeAsked === asked) said.moeSaid = plain;
});
document.documentElement.dataset.moeReady = "";
document.addEventListener("moe-save", async () => {
  const said = document.documentElement.dataset;
  try {
    await inside;
    said.moeSaved = (await figcraft.execute("file.saveAs", { data: true })).data;
  } catch (e) {
    said.moeFailed = String(e?.message ?? e);
  }
});
"##;

/// The way back to Moe, over the page.
const BACK: &str = "<a href=\"/\" style=\"position:fixed;left:max(8px,env(safe-area-inset-left));bottom:max(8px,env(safe-area-inset-bottom));z-index:9;padding:12px 16px;border-radius:24px;background:#222;color:#fff;font:14px system-ui,sans-serif;text-decoration:none\">&#8592; Moe</a>\n</body>";

/// The script of a page that the engine opens.
fn joins() -> String {
    format!("{LETTERS_IN}{IN}")
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn is_design_command(cmd: &Command) -> bool {
    matches!(cmd, Command::ListDesignFiles { .. } | Command::InstallDesignEditor | Command::OpenDesignFile { .. } | Command::SaveDesignFile { .. })
}

fn failed(e: impl std::fmt::Display) -> ProtoError {
    ProtoError::because(ErrorCode::Internal, Reason::SystemFailed, e.to_string())
}

fn refuse(code: ErrorCode, message: &str) -> ProtoError {
    ProtoError::new(code, message)
}

fn missing() -> ProtoError {
    ProtoError::because(ErrorCode::NotAvailable, Reason::EditorMissing, "the design editor is not downloaded, or FigCraft has no server for this system")
}

/// What one ticket lets in.
struct Ticket {
    actor: Actor,
    scope: Scope,
    edit: bool,
    target: String,
    file: String,
    link: String,
    until: Instant,
}

struct Running {
    child: Child,
    port: u16,
}

/// What the server knows of a file of a project.
struct Known {
    id: String,
    /// Of the file when it was last read or written here.
    sha: String,
}

pub struct Designs {
    /// `<data>/figcraft`.
    root: Mutex<PathBuf>,
    /// A test's: the server's port and how long it stays idle.
    port: Mutex<Option<u16>>,
    idle: Mutex<Duration>,
    /// Where the installed app says its version.
    app: Mutex<PathBuf>,
    server: Mutex<Option<Running>>,
    /// This Moe is closing: a server started now would be left behind, and the next Moe could not start its own.
    ended: AtomicBool,
    tickets: Mutex<HashMap<String, Ticket>>,
    /// Sockets and commands using the server now, and when the last one let go.
    busy: AtomicUsize,
    used: Mutex<Instant>,
    /// Held while a file is imported or saved, so two do not cross.
    work: Mutex<()>,
    installing: Mutex<()>,
    pages: Mutex<Option<Arc<Pages>>>,
    /// Where this computer's own engine gets the page of a view.
    door: Mutex<Option<net::Server>>,
}

/// Keeps the server up.
struct Busy<'a>(&'a Designs);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        *hold(&self.0.used) = Instant::now();
        self.0.busy.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Designs {
    pub(crate) fn new(data: &Path) -> Arc<Self> {
        Arc::new(Self {
            root: Mutex::new(data.join("figcraft")),
            port: Mutex::new(None),
            idle: Mutex::new(IDLE),
            app: Mutex::new("/Applications/FigCraft.app/Contents/Info.plist".into()),
            server: Mutex::new(None),
            ended: AtomicBool::new(false),
            tickets: Mutex::default(),
            busy: AtomicUsize::new(0),
            used: Mutex::new(Instant::now()),
            work: Mutex::new(()),
            installing: Mutex::new(()),
            pages: Mutex::new(None),
            door: Mutex::new(None),
        })
    }

    /// For a test: its own folder, a server on a known port that is gone after `idle`, and where the installed app's version is read.
    pub fn set_up(&self, root: PathBuf, port: u16, idle: Duration, app: PathBuf) {
        *hold(&self.root) = root;
        *hold(&self.port) = Some(port);
        *hold(&self.idle) = idle;
        *hold(&self.app) = app;
    }

    pub fn is_running(&self) -> bool {
        hold(&self.server).is_some()
    }

    fn root(&self) -> PathBuf {
        hold(&self.root).clone()
    }

    fn web(&self) -> PathBuf {
        self.root().join(VERSION).join("web")
    }

    fn server_program(&self) -> PathBuf {
        self.root().join(VERSION).join(SERVER)
    }

    fn installed(&self) -> bool {
        WEB_FILES.iter().all(|f| self.web().join(f).is_file()) && self.server_program().is_file()
    }

    fn download(&self) -> u64 {
        let version = self.root().join(VERSION);
        let pins = [(Some(&install::WEB), version.join("web")), (install::SERVER_PIN.as_ref(), version.join(SERVER))];
        pins.iter().filter(|(_, at)| !at.exists()).filter_map(|(pin, _)| pin.map(|p| p.bytes)).sum()
    }

    fn busy(&self) -> Busy<'_> {
        self.busy.fetch_add(1, Ordering::AcqRel);
        Busy(self)
    }

    // ---- the server -----------------------------------------------------------------------------------------------------------

    fn url(port: u16) -> String {
        format!("ws://127.0.0.1:{port}/")
    }

    /// The server's port, starting it when it is not up. The caller holds a [`Busy`].
    fn serve(self: &Arc<Self>) -> Result<u16, ProtoError> {
        let mut server = hold(&self.server);
        if let Some(running) = server.as_mut() {
            if running.child.try_wait().map_err(failed)?.is_none() {
                return Ok(running.port);
            }
            *server = None;
        }
        if self.ended.load(Ordering::Acquire) {
            return Err(failed("Moe is closing"));
        }
        self.end_orphan();
        let port = match *hold(&self.port) {
            Some(port) => port,
            None => TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| l.local_addr()).map_err(failed)?.port(),
        };
        let data = self.root().join("server");
        private_dir(&data).map_err(failed)?;
        let log = fs::File::create(self.root().join("server.log")).map_err(failed)?;
        let mut child = tool(&self.server_program())
            .args(["serve", "--listen", &format!("127.0.0.1:{port}"), "--public-url", &Self::url(port), "--data"])
            .arg(&data)
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .map_err(failed)?;
        let end = Instant::now() + TOOL;
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
            if child.try_wait().map_err(failed)?.is_some() || Instant::now() > end {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("the design server did not start; see server.log"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid = child.id();
        if let Err(e) = fs::write(self.root().join(PID), pid.to_string()) {
            tracing::warn!(error = %e, "which process the design server is was not kept");
        }
        *server = Some(Running { child, port });
        let weak = Arc::downgrade(self);
        std::thread::Builder::new().name("moe-design".into()).spawn(move || reap(&weak, pid)).map_err(failed)?;
        tracing::info!(port, "design server started");
        Ok(port)
    }

    /// The server of a Moe that crashed goes on holding the store, and no other starts beside it: it ends first.
    fn end_orphan(&self) {
        let Some(pid) = fs::read_to_string(self.root().join(PID)).ok().and_then(|t| t.trim().parse::<u32>().ok()) else { return };
        let (pid, program) = (pid.to_string(), self.server_program().display().to_string());
        // The number may be another program's by now.
        let there = || Process::new("ps").args(["-o", "command=", "-p", &pid]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&program));
        if !there() {
            return;
        }
        tracing::warn!(pid, "a design server was left behind: it ends");
        let _ = Process::new("kill").args(["-TERM", &pid]).status();
        let end = Instant::now() + TOOL;
        while there() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Ends the server and every ticket, for good: what still comes is refused.
    pub(crate) fn stop(&self) {
        self.ended.store(true, Ordering::Release);
        hold(&self.tickets).clear();
        if let Some(mut running) = hold(&self.server).take() {
            let _ = running.child.kill();
            let _ = running.child.wait();
        }
    }

    /// One command of the server's about its own store, which it takes while it serves.
    fn files(&self, port: u16, args: &[&str]) -> Result<String, ProtoError> {
        let mut program = tool(&self.server_program());
        program.args(args).arg("--data").arg(self.root().join("server")).args(["--public-url", &Self::url(port)]);
        run(program).map_err(failed)
    }

    /// A new share link of `file`: its id and its token.
    fn link(&self, port: u16, file: &str, edit: bool) -> Result<(String, String), ProtoError> {
        let out = self.files(port, &["links", "create", file, "--access", if edit { "edit" } else { "view" }, "--label", "moe"])?;
        let id = word_after(&out, " link ").ok_or_else(|| failed("the design server made no link"))?;
        let token = out.split_once("&token=").and_then(|(_, t)| t.split_whitespace().next()).ok_or_else(|| failed("the design server gave no token"))?;
        Ok((id.into(), token.into()))
    }

    fn revoke(&self, port: u16, file: &str, link: &str) {
        if let Err(error) = self.files(port, &["links", "revoke", file, link]) {
            tracing::warn!(?error, "a design link was not revoked");
        }
    }

    // ---- the files ------------------------------------------------------------------------------------------------------------

    fn index(&self) -> PathBuf {
        self.root().join("files.json")
    }

    fn known(&self, path: &Path) -> Option<Known> {
        let all: Value = serde_json::from_slice(&fs::read(self.index()).ok()?).ok()?;
        let it = all.get(path.to_str()?)?;
        Some(Known { id: it.get("id")?.as_str()?.into(), sha: it.get("sha")?.as_str()?.into() })
    }

    fn keep(&self, path: &Path, known: &Known) -> io::Result<()> {
        let mut all: serde_json::Map<String, Value> = fs::read(self.index()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        all.insert(path.to_string_lossy().into_owned(), json!({"id": known.id, "sha": known.sha}));
        let new = self.index().with_extension("new");
        fs::write(&new, Value::Object(all).to_string())?;
        fs::rename(new, self.index())
    }

    /// The server's copy of the file as it is on the disk now: the one already there, or a new one when the file changed since.
    fn import(&self, port: u16, path: &Path) -> Result<String, ProtoError> {
        let bytes = read_bounded(path)?;
        let sha = sha256_hex(&bytes);
        if let Some(known) = self.known(path).filter(|k| k.sha == sha) {
            return Ok(known.id);
        }
        // The bytes that were hashed are the ones published, whatever happens to the file meanwhile.
        let dir = Scratch::new(&self.root()).map_err(failed)?;
        let copy = dir.0.join("design.figcraft");
        fs::write(&copy, &bytes).map_err(failed)?;
        let name = path.file_stem().map(|s| s.to_string_lossy().trim_start_matches('-').to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "design".into());
        let out = self.files(port, &["files", "add", &copy.to_string_lossy(), "--name", &name])?;
        let id = word_after(&out, "Added file ").ok_or_else(|| failed("the design server did not take the file"))?.to_owned();
        // The two links it comes with are nobody's.
        for part in out.split("New ").skip(1) {
            if let Some(link) = word_after(part, " link ") {
                self.revoke(port, &id, link);
            }
        }
        self.keep(path, &Known { id: id.clone(), sha }).map_err(failed)?;
        Ok(id)
    }

    // ---- the commands ---------------------------------------------------------------------------------------------------------

    fn list(&self, project: &Path) -> DesignFiles {
        let mut files = Vec::new();
        let mut looked = 0;
        walk(project, project, 0, &mut looked, &mut files);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let unsupported = install::SERVER_PIN.is_none();
        DesignFiles { files, download: if unsupported { 0 } else { self.download() }, unsupported }
    }

    fn open(self: &Arc<Self>, actor: &Actor, scope: Scope, project: &Path, rel: &str, asked: bool, local: Option<String>) -> Result<(DesignOpened, String), ProtoError> {
        if !self.installed() {
            return Err(missing());
        }
        let path = inside(project, rel)?;
        let _busy = self.busy();
        let (file, port) = {
            let _work = hold(&self.work);
            let port = self.serve()?;
            (self.import(port, &path)?, port)
        };
        let edit = asked && scope == Scope::Control;
        let (link, token) = self.link(port, &file, edit)?;
        let mut raw = [0; 32];
        getrandom::fill(&mut raw).map_err(failed)?;
        let ticket = hex(&raw);
        let mut tickets = hold(&self.tickets);
        if tickets.len() >= MAX_TICKETS {
            drop(tickets);
            self.revoke(port, &file, &link);
            return Err(refuse(ErrorCode::Busy, "too many designs are being opened"));
        }
        let target = format!("project:{} file:{rel}", project.display());
        let socket = format!("{SOCKET_PATH}{ticket}/?file={file}&token={token}");
        tickets.insert(ticket, Ticket { actor: actor.clone(), scope, edit, target, file: file.clone(), link, until: Instant::now() + TICKET_LIFE });
        // `edit: false` asked is a phone, which gets the canvas alone. `?control`: for Moe's own script in the page, and no page of another
        // origin reaches it.
        let page = format!("{PAGE_PATH}{}?control", if asked { "" } else { "embed" });
        Ok((DesignOpened { page, socket, local, edit, view: None }, file))
    }

    /// The address of a design for this computer's own engine, good once, and the server's copy it is of. `name`: who the others in the file see.
    fn address(self: &Arc<Self>, remote: &Arc<Remote>, project: &Path, rel: &str, name: Option<&str>) -> Result<Opened, ProtoError> {
        let (opened, copy) = self.open(&Actor::Local, Scope::Control, project, rel, true, None)?;
        let mut door = hold(&self.door);
        if door.is_none() {
            let cfg = Config { role: Role::Design, ..crate::remote::config(remote) };
            *door = Some(net::start(remote.hub().clone(), 0, cfg).map_err(failed)?);
        }
        let addr = door.as_ref().map(net::Server::addr).ok_or_else(|| failed("no door"))?;
        // `#join=` asks before it goes in, which is right for a link that anybody may send. This one is Moe's own: see `IN`.
        let mut url = opened.address(&format!("http://{addr}")).replacen("#join=", "#to=", 1);
        if let Some(name) = name {
            url.push_str("&as=");
            name.bytes().for_each(|b| url.push_str(&format!("%{b:02X}")));
        }
        Ok(Opened { url, copy })
    }

    /// Writes the server's copy over the project's file, or beside it with `copy`. Over it only while the file is the one last read or
    /// written here. Returns the file written, from the project's folder.
    /// `edited` has the file as the editor has it now, and the server's copy it is of.
    pub(crate) fn save(self: &Arc<Self>, project: &Path, rel: &str, copy: bool, edited: impl FnOnce() -> Result<(Vec<u8>, String), ProtoError>) -> Result<String, ProtoError> {
        let path = inside(project, rel)?;
        // Before the work is held: a page that slept takes it to open.
        let (bytes, of) = edited()?;
        let _work = hold(&self.work);
        let Some(mut known) = self.known(&path) else { return Err(ProtoError::because(ErrorCode::NotFound, Reason::NothingToChange, "this design was not opened here")) };
        let changed = || ProtoError::because(ErrorCode::Busy, Reason::DesignChanged, "the file changed on the disk since the editor opened it; nothing was written");
        if !copy {
            // A page in an older copy has not seen what another one read since.
            if of != known.id || sha256_hex(&read_bounded(&path)?) != known.sha {
                return Err(changed());
            }
            if app_is_newer(&hold(&self.app).clone()) {
                return Err(ProtoError::because(ErrorCode::NotAvailable, Reason::AppNewer, "the FigCraft installed here is newer than the editor; save a copy"));
            }
        }
        if bytes.is_empty() {
            return Err(failed("the editor wrote an empty file; nothing was saved"));
        }
        let written = if copy {
            write_beside(&path, &bytes).map_err(failed)?
        } else {
            write_over(&path, &bytes, &known.sha).map_err(failed)?.ok_or_else(changed)?;
            known.sha = sha256_hex(&bytes);
            self.keep(&path, &known).map_err(failed)?;
            path
        };
        let root = project.canonicalize().map_err(failed)?;
        Ok(written.strip_prefix(&root).unwrap_or(&written).to_string_lossy().into_owned())
    }

    // ---- the page -------------------------------------------------------------------------------------------------------------

    fn pages(&self) -> Option<Arc<Pages>> {
        let mut pages = hold(&self.pages);
        if pages.is_none() {
            *pages = Pages::load(&self.web()).inspect_err(|e| tracing::debug!(error = %e, "no design page")).ok().map(Arc::new);
        }
        pages.clone()
    }

    /// `back`: for a tab of a browser, with the way back to Moe. A view has that around it, and goes into its file by itself.
    pub(crate) fn respond(&self, head: &Head, back: bool) -> Response {
        let get = head.method == "GET";
        let name = head.path.strip_prefix(PAGE_PATH).unwrap_or_default();
        let name = if name.is_empty() || name == "embed" { "index.html" } else { name };
        let pages = self.pages().filter(|_| get || head.method == "HEAD");
        let found = pages.as_ref().and_then(|p| Some((p, p.files.get(name)?)));
        let mut r = web::base(if found.is_some() { 200 } else { 404 }, "no-cache");
        r.head_only = !get;
        let Some((pages, (content_type, body))) = found else { return r };
        for (name, value) in &mut r.headers {
            match *name {
                "Content-Security-Policy" => value.clone_from(&pages.csp),
                // The page's origin is opaque, so its own script and wasm are fetches of another origin.
                "Cross-Origin-Resource-Policy" => *value = "cross-origin".into(),
                _ => {}
            }
        }
        r.headers.push(("Access-Control-Allow-Origin", "*".into()));
        r.headers.push(("Content-Type", (*content_type).into()));
        r.body.clone_from(body);
        if name == "index.html" {
            let script = |text: &str| format!("<script type=\"module\">{text}</script>");
            let more = if back { script(LETTERS_IN) + BACK } else { script(&joins()) + "</body>" };
            r.body = String::from_utf8_lossy(body).replacen("</body>", &more, 1).into_bytes();
        }
        r
    }
}

impl Drop for Designs {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Answers one command of [`is_design_command`].
pub(crate) fn answer(remote: &Arc<Remote>, by: &Actor, cmd: &Command) -> Result<Reply, ProtoError> {
    let designs = remote.designs();
    let scope = match by {
        // Its page and socket are on this Moe, and the device is on another.
        Actor::Device { id, .. } if id.starts_with("through-") => return Err(ProtoError::because(ErrorCode::NotAvailable, Reason::NotThroughAnother, "designs do not open through another computer yet")),
        Actor::Device { id, .. } => remote.devices().into_iter().find(|d| d.id == *id).map(|d| d.scope).ok_or_else(|| refuse(ErrorCode::Unauthorized, "this device is gone"))?,
        Actor::Local | Actor::Host => Scope::Control,
    };
    let project = |name: &str| {
        let found = (remote.roots())().into_iter().find(|r| r == Path::new(name));
        found.ok_or_else(|| ProtoError::because(ErrorCode::NotFound, Reason::ProjectNotFound, "not a project of this Moe"))
    };
    match cmd {
        Command::ListDesignFiles { project: p } => Ok(designs.list(&project(p)?).into()),
        Command::InstallDesignEditor => {
            let _one = designs.installing.try_lock().map_err(|_| refuse(ErrorCode::Busy, "the download is already running"))?;
            install::install(&designs.root()).map_err(failed)?;
            *hold(&designs.pages) = None;
            Ok(Reply::Ack)
        }
        Command::OpenDesignFile { project: p, path, view: true, .. } if scope == Scope::Control && remote.views().is_some() => {
            let view = as_view(remote, p, project(p)?, path)?;
            Ok(DesignOpened { page: String::new(), socket: String::new(), local: None, edit: true, view: Some(view) }.into())
        }
        Command::OpenDesignFile { project: p, path, edit, .. } => {
            // A window on this computer has no address of its own to go by.
            let local = matches!(by, Actor::Local).then(|| remote.addr().map(|a: SocketAddr| a.to_string())).flatten();
            designs.open(by, scope, &project(p)?, path, *edit, local).map(|(opened, _)| opened.into())
        }
        Command::SaveDesignFile { project: p, path, copy } => {
            let views = remote.views().ok_or_else(missing)?;
            let edited = || match views.saved(p, path) {
                Some(bytes) => bytes.map_err(failed),
                None => Err(ProtoError::because(ErrorCode::NotFound, Reason::NothingToChange, "this design is not open here")),
            };
            let written = designs.save(&project(p)?, path, *copy, edited)?;
            Ok(moe_proto::MessageReply { message: written }.into())
        }
        _ => Err(refuse(ErrorCode::BadRequest, "not a command about designs")),
    }
}

/// The View of a design. It is this computer's engine that opens it, whoever asked, and it opens when somebody looks: the browser may not be
/// here yet.
fn as_view(remote: &Arc<Remote>, name: &str, project: PathBuf, path: &str) -> Result<u16, ProtoError> {
    if !remote.designs().installed() {
        return Err(missing());
    }
    inside(&project, path)?;
    let (rel, weak) = (path.to_owned(), Arc::downgrade(remote));
    let door = move || {
        let remote = weak.upgrade().ok_or("Moe is closing")?;
        remote.designs().address(&remote, &project, &rel, None).map_err(|e| e.message)
    };
    let views = remote.views().ok_or_else(|| failed("no views"))?;
    views.design(name, path, Box::new(door)).map_err(|why| refuse(ErrorCode::Busy, &why))
}

/// `design_open` of an agent whose work is at `at`: the same View the person opens from the list of designs. The agent draws in a page of
/// its own ([`agent`]).
/// `save`: what the person reads on the button that writes the file.
pub fn open_for_agent(remote: &Arc<Remote>, at: &Path, path: &str, save: &str) -> Result<String, String> {
    let roots = (remote.roots())();
    let root = roots.into_iter().filter(|r| at.starts_with(r)).max_by_key(|r| r.as_os_str().len()).ok_or("your folder is not in a project of this Moe")?;
    let full = at.join(path);
    let not_here = || format!("not a .figcraft file of this project ({}): give its path there. A file of a worktree opens after it lands", root.display());
    let rel: PathBuf = full.strip_prefix(&root).map_err(|_| not_here())?.components().collect();
    let (name, rel) = (root.display().to_string(), rel.to_string_lossy().into_owned());
    let views = remote.views().ok_or("Moe has no Views here")?;
    let there = views.list().iter().any(|v| v.project.as_ref() == Some(&name) && v.design.as_ref() == Some(&rel));
    let no = as_view(remote, &name, root.clone(), &rel).map_err(|e| match e.reason {
        Some(Reason::EditorMissing) => "the FigCraft editor is not downloaded on this computer: ask the person to download it in the project's list of design files".into(),
        _ if e.code == ErrorCode::NotFound => not_here(),
        _ => e.message,
    })?;
    let before = if there { "\nIt was open already, and still shows the file as it was then: if you changed the file since, ask the person to close this View before you open it again (what they did not save is lost)." } else { "" };
    Ok(format!("view: {no}\nThe person now has {rel} in Moe's Views, in FigCraft's own editor, and can change it there. Their changes reach the file when they press \"{save}\"; read the file again before you change it.{before}"))
}

/// `rel` of `project`, when it is a design there: a plain relative name, and still inside after every link is followed.
fn inside(project: &Path, rel: &str) -> Result<PathBuf, ProtoError> {
    let no = || refuse(ErrorCode::NotFound, "not a design of this project");
    let is_design = |p: &Path| p.extension().is_some_and(|e| e == EXTENSION);
    let plain = Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)));
    if !plain || !is_design(Path::new(rel)) {
        return Err(no());
    }
    let root = project.canonicalize().map_err(|_| no())?;
    let path = root.join(rel).canonicalize().map_err(|_| no())?;
    if !path.starts_with(&root) || !is_design(&path) || !path.is_file() {
        return Err(no());
    }
    Ok(path)
}

fn walk(root: &Path, dir: &Path, depth: usize, looked: &mut usize, found: &mut Vec<DesignFile>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        *looked += 1;
        if *looked > MOST_ENTRIES || found.len() >= MOST_FILES {
            return;
        }
        let (name, path) = (entry.file_name(), entry.path());
        let name = name.to_string_lossy();
        // A link is not followed: what it points to may be outside.
        let Ok(kind) = entry.file_type() else { continue };
        if name.starts_with('.') {
            continue;
        }
        if kind.is_dir() && depth < DEEPEST && !SKIPPED.contains(&&*name) {
            walk(root, &path, depth + 1, looked, found);
        } else if kind.is_file()
            && path.extension().is_some_and(|e| e == EXTENSION)
            && let Ok(rel) = path.strip_prefix(root)
        {
            found.push(DesignFile { path: rel.to_string_lossy().replace('\\', "/"), bytes: entry.metadata().map_or(0, |m| m.len()) });
        }
    }
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, ProtoError> {
    let mut bytes = Vec::new();
    fs::File::open(path).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes)).map_err(failed)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(refuse(ErrorCode::BadRequest, "the design is larger than the editor takes"));
    }
    Ok(bytes)
}

/// Puts `bytes` in the place of `path` if it still is `was`; `None`: it is not.
fn write_over(path: &Path, bytes: &[u8], was: &str) -> io::Result<Option<()>> {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".moe-save");
    let new = path.with_file_name(name);
    let _ = fs::remove_file(&new);
    let done = (|| {
        fs::OpenOptions::new().write(true).create_new(true).open(&new)?.write_all(bytes)?;
        fs::set_permissions(&new, fs::metadata(path)?.permissions())?;
        if sha256_hex(&fs::read(path)?) != was {
            return Ok(None);
        }
        fs::rename(&new, path).map(Some)
    })();
    let _ = fs::remove_file(&new);
    done
}

/// Writes a new file beside `path`, never over one.
fn write_beside(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    for n in 1..100 {
        let n = if n == 1 { String::new() } else { format!(" {n}") };
        let to = path.with_file_name(format!("{stem} (Moe{n}).{EXTENSION}"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut f) => return f.write_all(bytes).map(|()| to),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many copies"))
}

/// Whether the app's `Info.plist` names a version newer than the editor's.
fn app_is_newer(plist: &Path) -> bool {
    let number = |v: &str| v.split('.').map(|n| n.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let Ok(text) = fs::read_to_string(plist) else { return false };
    let version = text.split_once("CFBundleShortVersionString").and_then(|(_, t)| t.split_once("<string>")).and_then(|(_, t)| t.split_once("</string>"));
    version.is_some_and(|(v, _)| number(v.trim()) > number(VERSION))
}

fn private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// A folder for one import or save, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(root: &Path) -> io::Result<Self> {
        let dir = root.join("tmp");
        private_dir(&dir)?;
        let mut raw = [0; 8];
        getrandom::fill(&mut raw).map_err(|e| io::Error::other(e.to_string()))?;
        let dir = dir.join(hex(&raw));
        fs::create_dir(&dir)?;
        Ok(Self(dir.canonicalize()?))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A program of FigCraft, with none of the variables that would change what it serves, and the sizes its server is to hold. It counts the
/// changes it keeps for who reconnects as the file's: with its own 64 MiB of each, a design of 9 MB that an agent drew much in took nothing more
/// (seen on 2027-01-01).
fn tool(program: &Path) -> Process {
    let mut c = Process::new(program);
    c.env_clear().stdin(Stdio::null());
    c.env("FIGCRAFT_SERVER_MAX_FILE_MB", "512").env("FIGCRAFT_SERVER_MAX_LOG_MB", "16");
    for name in ["PATH", "HOME", "TMPDIR"] {
        if let Some(value) = std::env::var_os(name) {
            c.env(name, value);
        }
    }
    c
}

/// What a short command prints, or an error when it fails or takes too long. What it prints has tokens: it is never logged.
fn run(mut program: Process) -> io::Result<String> {
    let mut child = program.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut out = child.stdout.take().ok_or_else(|| io::Error::other("no pipe"))?;
    let reader = std::thread::Builder::new().spawn(move || {
        let mut text = String::new();
        out.read_to_string(&mut text).map(|_| text)
    })?;
    let end = Instant::now() + TOOL;
    loop {
        if let Some(status) = child.try_wait()? {
            let text = reader.join().map_err(|_| io::Error::other("reader"))??;
            return if status.success() { Ok(text) } else { Err(io::Error::other("the design server refused")) };
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("the design server did not answer"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn word_after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    let word = text.split_once(mark)?.1.split_whitespace().next()?;
    word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_').then_some(word)
}

/// Ends the tickets nobody used and, when nobody uses it, the server `pid`.
fn reap(designs: &Weak<Designs>, pid: u32) {
    loop {
        std::thread::sleep(LOOK);
        let Some(d) = designs.upgrade() else { return };
        let port = match hold(&d.server).as_ref() {
            Some(r) if r.child.id() == pid => r.port,
            _ => return,
        };
        let now = Instant::now();
        let unused: Vec<Ticket> = {
            let mut tickets = hold(&d.tickets);
            let gone: Vec<String> = tickets.iter().filter(|(_, t)| t.until < now).map(|(k, _)| k.clone()).collect();
            gone.iter().filter_map(|k| tickets.remove(k)).collect()
        };
        for t in unused {
            d.revoke(port, &t.file, &t.link);
        }
        let idle = *hold(&d.idle);
        let mut server = hold(&d.server);
        if d.busy.load(Ordering::Acquire) == 0 && hold(&d.tickets).is_empty() && hold(&d.used).elapsed() >= idle {
            if let Some(mut running) = server.take_if(|r| r.child.id() == pid) {
                let _ = running.child.kill();
                let _ = running.child.wait();
                tracing::info!("design server stopped: nobody uses it");
            }
            return;
        }
    }
}

// ---- the page and its socket ----------------------------------------------------------------------------------------------------

struct Pages {
    files: HashMap<String, (&'static str, Vec<u8>)>,
    csp: String,
}

impl Pages {
    fn load(dir: &Path) -> io::Result<Self> {
        let mut files = HashMap::new();
        for name in WEB_FILES {
            let content_type = match name.rsplit('.').next() {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                _ => "application/octet-stream",
            };
            files.insert(name.to_owned(), (content_type, fs::read(dir.join(name))?));
        }
        files.extend(LETTERS.map(|(name, letters)| (name.to_owned(), ("font/ttf", letters.to_vec()))));
        let index = files.get("index.html").ok_or_else(|| io::Error::other("no page"))?;
        let html = String::from_utf8(index.1.clone()).map_err(io::Error::other)?;
        // The one inline script of the pinned page is named by its hash, and so is ours; nothing else inline runs.
        let script = html.split_once("<script type=\"module\">").and_then(|(_, t)| t.split_once("</script>")).map_or("", |(s, _)| s);
        let hash = |script: &str| base64::engine::general_purpose::STANDARD.encode(Sha256::digest(script.as_bytes()));
        let (hash, letters, ours) = (hash(script), hash(LETTERS_IN), hash(&joins()));
        let csp = format!(
            "sandbox allow-scripts allow-downloads; default-src 'none'; script-src 'self' 'wasm-unsafe-eval' 'sha256-{hash}' 'sha256-{letters}' 'sha256-{ours}'; style-src 'unsafe-inline'; \
             connect-src 'self' data: blob:; img-src 'self' data: blob:; font-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'; object-src 'none'"
        );
        Ok(Self { files, csp })
    }
}

fn head_value<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.split("\r\n").skip(1).find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
}

fn status(mut stream: &TcpStream, line: &str) {
    let _ = stream.write_all(format!("HTTP/1.1 {line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
}

/// The response head, and not one byte past it.
fn read_head(mut from: &TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        from.read_exact(&mut byte)?;
        head.push(byte[0]);
        if head.len() > web::MAX_HEAD {
            return Err(io::Error::other("a head too large"));
        }
    }
    String::from_utf8(head).map_err(io::Error::other)
}

/// The one route a sandboxed page's socket comes in by: the ticket is its whole credential, so it is good once and checked again for as long
/// as the socket lives. `raw` is the request head, already consumed. What passes after the upgrade is FigCraft's own, carried as it is.
pub(crate) fn socket(stream: &TcpStream, cfg: &Config, head: &Head, raw: &str, stop: &AtomicBool) {
    // Only an opaque origin, which is the sandboxed page's: a page of any real origin has no business here.
    if head.method != "GET" || !head.websocket || head.origin.as_deref() != Some("null") {
        return status(stream, "403 Forbidden");
    }
    let Some(remote) = cfg.remote.upgrade() else { return status(stream, "404 Not Found") };
    let designs = remote.designs();
    let _busy = designs.busy();
    let ticket = head.path.strip_prefix(SOCKET_PATH).map(|t| t.trim_end_matches('/'));
    let ticket = ticket.and_then(|t| hold(&designs.tickets).remove(t)).filter(|t| t.until > Instant::now());
    let Some(ticket) = ticket else { return status(stream, "401 Unauthorized") };
    let port = hold(&designs.server).as_ref().map(|r| r.port);
    let Some(port) = port else { return status(stream, "401 Unauthorized") };
    let session = cfg.auth.view_session(&ticket.actor).filter(|s| s.scope_now() == Ok(ticket.scope));
    match session {
        Some(session) => carry(stream, &session, &ticket, port, raw, cfg, stop),
        None => status(stream, "401 Unauthorized"),
    }
    designs.revoke(port, &ticket.file, &ticket.link);
}

fn carry(device: &TcpStream, session: &Session, ticket: &Ticket, port: u16, raw: &str, cfg: &Config, stop: &AtomicBool) {
    let Some(key) = head_value(raw, "sec-websocket-key") else { return status(device, "400 Bad Request") };
    let upstream = (|| {
        let server = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        server.set_read_timeout(Some(TOOL))?;
        // A request of Moe's own making: nothing of the page's head reaches the server but its key.
        (&server).write_all(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").as_bytes())?;
        let answer = read_head(&server)?;
        if !answer.starts_with("HTTP/1.1 101") {
            return Err(io::Error::other("the design server refused the socket"));
        }
        let mut to = device;
        to.write_all(answer.as_bytes())?;
        Ok::<_, io::Error>(server)
    })();
    let server = match upstream {
        Ok(server) => server,
        Err(error) => {
            tracing::warn!(%error, "a design socket did not open");
            return status(device, "502 Bad Gateway");
        }
    };
    let right = if ticket.edit { "edit" } else { "view" };
    let note = |what: &str| session.auth().audit_for(session, "design_socket", AuditResult::Ok, Some(format!("{} {right} {what}", ticket.target)), None);
    note("open");
    let mut looked = Instant::now();
    crate::links::join(device, &server, || {
        if stop.load(Ordering::Acquire) || session.is_closed() {
            return true;
        }
        if looked.elapsed() < cfg.revalidate {
            return false;
        }
        looked = Instant::now();
        session.scope_now() != Ok(ticket.scope)
    });
    note("close");
}
