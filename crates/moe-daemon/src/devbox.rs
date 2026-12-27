//! "Add a devbox": the client side of ADR 0049 section 6, card #605 (cut 2 of #547). No GPUI.
//!
//! Moe runs the user's own system `ssh` (anything the user's config and ssh-agent resolve; `BatchMode=yes`, so a password prompt can never
//! appear and Moe never sees a password or a key) to: detect the platform, install the verified `moe-daemon` in the user's home, pair
//! this device with a one-time code read from the same SSH session that carries the `-L` forward, switch the listener on
//! (`install --listen`) and open the `ssh -N -L` tunnel the client talks through.
//!
//! The order differs from the card text on purpose: `moe-daemon install --listen` refuses to run with no paired device (ADR 0064 item 4),
//! so pairing comes first.
//!
//! Safety rules, each with a test against a fake `ssh` script:
//! - [`Plan`] lists the exact command lines, and [`Plan::confirm`] is the only way to a [`Confirmed`], which [`run`] requires.
//! - The binary's SHA-256 is checked locally before any byte leaves, and again on the devbox after the upload; a different hash removes
//!   the upload and aborts before anything is installed.
//! - The device token goes to [`moe_host::token_store::TokenStore`] (card #542): the Keychain on macOS, the Secret Service on Linux, a strict
//!   `0600` file when there is none. It is never logged: no type here prints it. A token an older build left in `devboxes/<host>.token` is moved
//!   there on first read ([`saved_token`]) and the file is deleted; [`forget`] deletes it again when the user unpairs.

use std::io::{BufRead as _, BufReader};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use moe_proto::{ClientKind, CommandFrame, Envelope, Event, Hello, HelloFrame, PROTOCOL, ProtoVersion, Reply, RequestId};

use moe_host::token_store::{Migration, TokenStore};
use moe_host::ws_client::Secret;

use crate::secret::sha256_hex;

/// Where the binary goes on the devbox, relative to the home (ssh starts commands there). No root.
pub const REMOTE_BIN_DIR: &str = ".local/share/moe/bin";
pub const REMOTE_BIN: &str = ".local/share/moe/bin/moe-daemon";
const PAIR_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum Error {
    BadHost(String),
    /// The local file's hash is not the expected one: nothing was sent.
    ArtifactHash { expected: String, actual: String },
    /// The signature is missing a valid shape, or does not match the binary under the pinned key: nothing was sent (card #609).
    Signature(String),
    /// The release could not be downloaded (card #609); the local build (`--binary --sha256`) is the way out.
    Download(String),
    /// The devbox received a different file than the one sent (or than expected): the upload was removed, nothing was installed.
    RemoteHash { expected: String, actual: String },
    Unsupported(String),
    Ssh { step: &'static str, detail: String },
    Pair(String),
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadHost(h) => write!(f, "not an SSH host name: {h:?}"),
            Self::ArtifactHash { expected, actual } => write!(f, "the binary's SHA-256 is {actual}, expected {expected}; nothing was sent"),
            Self::Signature(d) => write!(f, "the binary's signature was refused: {d}; nothing was sent"),
            Self::Download(d) => write!(f, "could not download the release: {d}. Fallback: build it locally (see the daemon README) and pass --binary and --sha256"),
            Self::RemoteHash { expected, actual } => write!(f, "the devbox received a file with SHA-256 {actual}, expected {expected}; the upload was removed and nothing was installed"),
            Self::Unsupported(u) => write!(f, "this release installs on Linux x86_64 only; the devbox says {u:?}"),
            Self::Ssh { step, detail } => write!(f, "ssh failed at {step}: {detail}"),
            Self::Pair(d) => write!(f, "pairing failed: {d}"),
            Self::Io(d) => write!(f, "{d}"),
        }
    }
}

impl std::error::Error for Error {}

/// A host as `ssh` takes it (`name`, `user@name`, a `Host` alias from the user's config). Refuses what could be read as an option or
/// as more than one word.
pub fn check_host(host: &str) -> Result<&str, Error> {
    let ok = !host.is_empty() && !host.starts_with('-') && host.len() <= 255 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._-:[]%".contains(&b));
    if ok { Ok(host) } else { Err(Error::BadHost(host.to_string())) }
}

/// The verified artifact: a file and the SHA-256 it must have, and for a CI release its Ed25519 signature (base64), checked against the
/// pinned key in [`run`]. `None` is the local-build escape hatch (`--binary --sha256`), whose origin is the user's own machine.
#[derive(Clone, Debug)]
pub struct Artifact {
    pub path: PathBuf,
    pub sha256: String,
    pub signature: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Setup {
    /// The `ssh` program; the system's by default, a script in tests.
    pub ssh: PathBuf,
    /// The key a signature must verify under: the pinned release key; a test key in tests.
    pub verify_key: Option<ed25519_dalek::VerifyingKey>,
    pub host: String,
    pub artifact: Artifact,
    /// The data directory: the fallback token file goes under `<state_dir>/secrets`, and an older build's token under `<state_dir>/devboxes`.
    pub state_dir: PathBuf,
    /// Where the device token is kept. The system one by default (OS keychain, then a `0600` file); tests give a file-only store.
    pub tokens: Arc<TokenStore>,
    /// The name this device gives itself on the devbox.
    pub device_name: String,
    /// The port of the devbox daemon's listener (`install --listen`).
    pub listen_port: u16,
    /// Local ports of the pairing forward and of the long-lived tunnel; `None` picks a free one.
    pub pair_local_port: Option<u16>,
    pub tunnel_local_port: Option<u16>,
    /// The pairing listener's port on the devbox; `None` picks one in 20000..60000.
    pub pair_remote_port: Option<u16>,
}

impl Setup {
    pub fn new(host: &str, artifact: Artifact, state_dir: PathBuf, device_name: &str) -> Result<Self, Error> {
        check_host(host)?;
        Ok(Self {
            ssh: PathBuf::from("ssh"),
            verify_key: None,
            host: host.to_string(),
            artifact,
            tokens: Arc::new(system_store(&state_dir)),
            state_dir,
            device_name: device_name.to_string(),
            listen_port: crate::service::DEFAULT_LISTEN_PORT,
            pair_local_port: None,
            tunnel_local_port: None,
            pair_remote_port: None,
        })
    }

    /// To pair with a Moe that is already there and reach it: it installs nothing.
    pub fn to_reach(ssh: &str, host: &str, tokens: Arc<TokenStore>, state_dir: PathBuf) -> Result<Self, Error> {
        let nothing = Artifact { path: PathBuf::new(), sha256: String::new(), signature: None };
        Ok(Self { ssh: ssh.into(), tokens, ..Self::new(host, nothing, state_dir, &this_computer())? })
    }

    fn base(&self) -> Vec<String> {
        ["-o", "BatchMode=yes"].map(String::from).to_vec()
    }

    fn remote_argv(&self, remote: &str) -> Vec<String> {
        let mut v = self.base();
        v.extend(["--".into(), self.host.clone(), remote.into()]);
        v
    }

    fn tunnel_args(&self, local: u16, remote: u16, command: Option<&str>) -> Vec<String> {
        let mut v = self.base();
        v.extend(["-o".into(), "ExitOnForwardFailure=yes".into(), "-o".into(), "ServerAliveInterval=30".into()]);
        v.extend(["-L".into(), format!("{local}:127.0.0.1:{remote}")]);
        if command.is_none() {
            v.push("-N".into());
        }
        v.extend(["--".into(), self.host.clone()]);
        v.extend(command.map(String::from));
        v
    }
}

/// Downloads the CI-signed Linux x86-64 release with the system `curl` and verifies hash and signature (card #609).
pub fn download_release(tag: Option<&str>, dir: &Path, key: &ed25519_dalek::VerifyingKey) -> Result<Artifact, Error> {
    crate::release::download(Path::new("curl"), tag, crate::release::LINUX_X86_64, dir, key)
}

/// One command Moe is going to run, as the user reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedCommand {
    pub why: String,
    pub line: String,
}

/// Every command of the setup, exactly as they will run. Show it, then [`Plan::confirm`] on the user's yes.
#[derive(Clone, Debug)]
pub struct Plan {
    pub commands: Vec<PlannedCommand>,
}

fn quote(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._-:/=%+,".contains(&b)) { s.to_string() } else { format!("'{}'", s.replace('\'', "'\\''")) }
}

pub fn plan(setup: &Setup) -> Plan {
    let line = |argv: &[String]| format!("ssh {}", argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "));
    let remote = |why: &str, cmd: &str| PlannedCommand { why: why.into(), line: line(&setup.remote_argv(cmd)) };
    let new = format!("{REMOTE_BIN}.new");
    let dir = REMOTE_BIN_DIR;
    let pair_port = setup.pair_remote_port.map_or("<random port>".to_string(), |p| p.to_string());
    let lp = setup.pair_local_port.map_or("<free port>".to_string(), |p| p.to_string());
    let tp = setup.tunnel_local_port.map_or("<free port>".to_string(), |p| p.to_string());
    let verified = if setup.artifact.signature.is_some() { "its signature and SHA-256 were checked here, the SHA-256 is checked again on the devbox" } else { "a local build: its SHA-256 is checked on the devbox" };
    let mut upload = remote(&format!("upload the binary ({verified})"), &format!("mkdir -p {dir} && cat > {new} && sha256sum {new}"));
    upload.line = format!("{} < {}", upload.line, quote(&setup.artifact.path.to_string_lossy()));
    Plan {
        commands: vec![
            remote("detect the platform", "uname -sm"),
            remote("see whether this exact binary is already installed", &format!("sha256sum {REMOTE_BIN} 2>/dev/null || true")),
            upload,
            remote("install it (only after the hash matched)", &format!("chmod 755 {new} && mv -f {new} {REMOTE_BIN}")),
            PlannedCommand {
                why: "pair this device: one SSH session carries the forward and prints the one-time code".into(),
                line: format!("ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -L {lp}:127.0.0.1:{pair_port} -- {} '{REMOTE_BIN} pair --port {pair_port}'", setup.host),
            },
            remote("start the daemon as a user service, listening on 127.0.0.1 only", &format!("{REMOTE_BIN} install --listen {}", setup.listen_port)),
            PlannedCommand {
                why: "the tunnel the client talks through (kept open while the devbox is connected)".into(),
                line: format!("ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -L {tp}:127.0.0.1:{} -N -- {}", setup.listen_port, setup.host),
            },
        ],
    }
}

/// Proof that the user saw the [`Plan`] and said yes.
pub struct Confirmed(());

impl Plan {
    /// Call only from the answer of a person who was shown `self.commands`.
    pub fn confirm(&self) -> Confirmed {
        Confirmed(())
    }
}

/// What a successful setup leaves: where the token was kept ("keychain" or "file") and the open tunnel.
pub struct Added {
    pub stored_in: &'static str,
    pub scope: String,
    pub tunnel: Tunnel,
    /// The projects the devbox listed through the tunnel with the new token.
    pub projects: Vec<String>,
}

/// The `ssh -N -L` subprocess; closed when dropped.
pub struct Tunnel {
    child: Child,
    pub local_port: u16,
}

impl Tunnel {
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn io(e: impl std::fmt::Display) -> Error {
    Error::Io(e.to_string())
}

fn free_port() -> Result<u16, Error> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0").map_err(io)?.local_addr().map_err(io)?.port())
}

fn random_remote_port() -> Result<u16, Error> {
    let b = crate::secret::random_bytes::<2>().map_err(io)?;
    Ok(20_000 + u16::from_le_bytes(b) % 40_000)
}

fn first_word(out: &str) -> String {
    out.split_whitespace().next().unwrap_or("").to_string()
}

fn ssh_output(setup: &Setup, step: &'static str, remote: &str, stdin_file: Option<&Path>) -> Result<String, Error> {
    let mut cmd = Command::new(&setup.ssh);
    cmd.args(setup.remote_argv(remote)).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(match stdin_file {
        Some(f) => Stdio::from(std::fs::File::open(f).map_err(io)?),
        None => Stdio::null(),
    });
    let out = cmd.output().map_err(|e| Error::Ssh { step, detail: e.to_string() })?;
    if !out.status.success() {
        return Err(Error::Ssh { step, detail: String::from_utf8_lossy(&out.stderr).trim().to_string() });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The whole flow. `_confirmed` is the user's yes to [`plan`].
pub fn run(setup: &Setup, _confirmed: &Confirmed) -> Result<Added, Error> {
    check_host(&setup.host)?;
    let bytes = std::fs::read(&setup.artifact.path).map_err(|e| Error::Io(format!("read {}: {e}", setup.artifact.path.display())))?;
    let actual = sha256_hex(&bytes);
    if !actual.eq_ignore_ascii_case(&setup.artifact.sha256) {
        return Err(Error::ArtifactHash { expected: setup.artifact.sha256.clone(), actual });
    }
    if let Some(sig) = &setup.artifact.signature {
        let key = match &setup.verify_key {
            Some(k) => *k,
            None => crate::release::pinned_key()?,
        };
        crate::release::verify(&bytes, sig, &key)?;
    }
    drop(bytes);
    let expected = setup.artifact.sha256.to_ascii_lowercase();

    // 1. platform
    let uname = ssh_output(setup, "uname", "uname -sm", None)?;
    let uname = uname.trim();
    if !(uname.starts_with("Linux ") && uname.ends_with("x86_64")) {
        return Err(Error::Unsupported(uname.to_string()));
    }
    tracing::info!(host = %setup.host, "devbox platform detected");

    // 2. install or update, verified
    let installed = first_word(&ssh_output(setup, "version check", &format!("sha256sum {REMOTE_BIN} 2>/dev/null || true"), None)?);
    if installed == expected {
        tracing::info!(host = %setup.host, "devbox already has this binary");
    } else {
        let new = format!("{REMOTE_BIN}.new");
        let out = ssh_output(setup, "upload", &format!("mkdir -p {REMOTE_BIN_DIR} && cat > {new} && sha256sum {new}"), Some(&setup.artifact.path))?;
        let got = first_word(&out);
        if got != expected {
            let _ = ssh_output(setup, "cleanup", &format!("rm -f {new}"), None);
            return Err(Error::RemoteHash { expected, actual: got });
        }
        ssh_output(setup, "install", &format!("chmod 755 {new} && mv -f {new} {REMOTE_BIN}"), None)?;
    }

    // 3. pair over the one session that also carries the forward
    let (token, scope) = pair(setup)?;
    let stored_in = store_token(setup, &token)?;

    // 4. the listener
    ssh_output(setup, "install --listen", &format!("{REMOTE_BIN} install --listen {}", setup.listen_port), None)?;

    // 5. the tunnel, and the projects through it
    let tunnel = open_tunnel(setup, None)?;
    let projects = list_projects(tunnel.local_port, &token, Duration::from_secs(10)).unwrap_or_else(|e| {
        tracing::warn!(host = %setup.host, error = %e, "the devbox paired but did not list its projects through the tunnel");
        Vec::new()
    });
    Ok(Added { stored_in, scope, tunnel, projects })
}

/// The `ssh` the client talks through. With `held`, a command that ends with its input, it ends with this process however that ends: the
/// input is a pipe this process holds.
pub fn open_tunnel(setup: &Setup, held: Option<&str>) -> Result<Tunnel, Error> {
    let local_port = match setup.tunnel_local_port {
        Some(p) => p,
        None => free_port()?,
    };
    let child = Command::new(&setup.ssh)
        .args(setup.tunnel_args(local_port, setup.listen_port, held))
        .stdin(if held.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Ssh { step: "tunnel", detail: e.to_string() })?;
    Ok(Tunnel { child, local_port })
}

/// The name this Moe has among the devices of another one.
pub(crate) fn this_computer() -> String {
    // On macOS the host name is the computer's own with hyphens for spaces.
    let mut asks = if cfg!(target_os = "macos") { Command::new("/usr/sbin/scutil") } else { Command::new("hostname") };
    if cfg!(target_os = "macos") {
        asks.args(["--get", "ComputerName"]);
    }
    let out = asks.stdin(Stdio::null()).stderr(Stdio::null()).output();
    let name = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().chars().take(60).collect::<String>()).unwrap_or_default();
    if name.is_empty() { "Moe".into() } else { name }
}

/// Pairs this computer with the Moe at the other end: the code comes out of the `ssh` session that carries the forward.
pub fn pair(setup: &Setup) -> Result<(String, String), Error> {
    let remote_port = match setup.pair_remote_port {
        Some(p) => p,
        None => random_remote_port()?,
    };
    let local_port = match setup.pair_local_port {
        Some(p) => p,
        None => free_port()?,
    };
    let cmd = format!("{REMOTE_BIN} pair --port {remote_port}");
    let mut child = Command::new(&setup.ssh)
        .args(setup.tunnel_args(local_port, remote_port, Some(&cmd)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Ssh { step: "pair", detail: e.to_string() })?;
    let result = pair_over(&mut child, local_port, &setup.device_name);
    drop(child.stdin.take());
    // `pair` ends by itself after the code is used; do not wait forever for a broken one.
    let end = Instant::now() + Duration::from_secs(10);
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn pair_over(child: &mut Child, local_port: u16, name: &str) -> Result<(String, String), Error> {
    let out = child.stdout.take().ok_or_else(|| Error::Pair("no output from ssh".into()))?;
    let mut code = None;
    for line in BufReader::new(out).lines() {
        let line = line.map_err(io)?;
        if let Some(c) = code_in(&line) {
            code = Some(c.to_string());
        }
        if line.contains("ws://") {
            break;
        }
    }
    let code = code.ok_or_else(|| Error::Pair("the devbox printed no pairing code (is the binary runnable there?)".into()))?;
    let tcp = connect_retry(local_port, PAIR_WAIT)?;
    let (mut ws, _) = tungstenite::client(format!("ws://127.0.0.1:{local_port}/v1/pair"), tcp).map_err(|e| Error::Pair(e.to_string()))?;
    let frame = PairFrame { pair: PairRequest { code, name: name.to_string() } }.to_wire().map_err(|e| Error::Pair(e.to_string()))?;
    ws.send(tungstenite::Message::Binary(frame.into())).map_err(|e| Error::Pair(e.to_string()))?;
    loop {
        match ws.read().map_err(|e| Error::Pair(e.to_string()))? {
            tungstenite::Message::Binary(b) => {
                let p = PairedFrame::from_wire(&b).map_err(|_| Error::Pair("the devbox refused the code".into()))?.paired;
                return Ok((p.token, p.scope));
            }
            tungstenite::Message::Close(_) => return Err(Error::Pair("the devbox closed the pairing (code expired or already used)".into())),
            _ => {}
        }
    }
}

fn connect_retry(port: u16, within: Duration) -> Result<TcpStream, Error> {
    let end = Instant::now() + within;
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => {
                s.set_read_timeout(Some(PAIR_WAIT)).map_err(io)?;
                return Ok(s);
            }
            Err(e) if Instant::now() >= end => return Err(Error::Pair(format!("cannot reach the forwarded port {port}: {e}"))),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Where the page of a Moe finds its pairing: the port after the one its service listens on.
const PAIR_PORT: u16 = 47_422;
/// How long a machine may take to answer with a code.
const CODE_WITHIN: Duration = Duration::from_secs(25);

/// A code of the Moe of another machine. It is worth something while this lives: the pairing there ends with the `ssh` that holds it.
pub struct CodeThere {
    child: Child,
    code: String,
    paired: Arc<std::sync::Mutex<Option<String>>>,
}

impl CodeThere {
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The name of the device that used it.
    pub fn paired(&self) -> Option<String> {
        self.paired.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

impl Drop for CodeThere {
    fn drop(&mut self) {
        // The end of its input is what tells the other side to stop.
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Asks the Moe at the other end for a code, for a device that enters there. The code is not logged and not kept.
pub fn code_there(setup: &Setup, read: bool) -> Result<CodeThere, Error> {
    let scope = if read { " --read" } else { "" };
    let there = format!("{REMOTE_BIN} pair --port {PAIR_PORT}{scope} 2>&1 & p=$!; cat >/dev/null; kill $p 2>/dev/null");
    let mut args = setup.base();
    args.extend(["-o", "ConnectTimeout=10", "--", &setup.host, &there].map(String::from));
    let mut child = Command::new(&setup.ssh)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Ssh { step: "pair", detail: e.to_string() })?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let paired = Arc::new(std::sync::Mutex::new(None));
    let mut of = CodeThere { child, code: String::new(), paired: paired.clone() };
    let (tell, told) = std::sync::mpsc::channel();
    let reads = move || {
        let mut last = String::new();
        for line in out.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
            if let Some(code) = code_in(&line) {
                let _ = tell.send(Ok(code.to_string()));
            } else if let Some(name) = line.strip_prefix("Paired: ").and_then(|l| l.rsplit_once(" (")) {
                *paired.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(name.0.to_string());
            } else if !line.trim().is_empty() {
                last = line;
            }
        }
        // It ended: with no code before this, these are the words of why.
        let mut why = String::new();
        let _ = err.map(|mut e| std::io::Read::read_to_string(&mut e, &mut why));
        let why = why.lines().last().map(str::to_string).filter(|l| !l.trim().is_empty()).unwrap_or(last);
        let _ = tell.send(Err(why.trim().to_string()));
    };
    std::thread::Builder::new().name("moe-pair-there".into()).spawn(reads).map_err(io)?;
    match told.recv_timeout(CODE_WITHIN) {
        Ok(Ok(code)) => {
            of.code = code;
            Ok(of)
        }
        Ok(Err(detail)) => Err(Error::Ssh { step: "pair", detail }),
        Err(_) => Err(Error::Ssh { step: "pair", detail: "it did not answer in time".into() }),
    }
}

/// The code is the one indented bare word of the `pair` output.
fn code_in(line: &str) -> Option<&str> {
    line.strip_prefix("    ").map(str::trim).filter(|c| !c.is_empty() && !c.contains(' ') && c.is_ascii())
}

/// The store `moe-daemon devbox` uses: the OS keychain, then a `0600` file under `<state_dir>/secrets`.
pub fn system_store(state_dir: &Path) -> TokenStore {
    TokenStore::system(state_dir)
}

/// Keeps the new token and drops a copy an older build may have left in its plain file. Returns where it is kept. The value is never logged.
pub fn store_token(setup: &Setup, token: &str) -> Result<&'static str, Error> {
    let kept = setup.tokens.set(&setup.host, &Secret::new(token)).map_err(io)?;
    let _ = std::fs::remove_file(legacy_token_file(&setup.state_dir, &setup.host));
    Ok(kept)
}

/// Where builds before card #542 kept the token: a plain `0600` file, `<state_dir>/devboxes/<host>.token`.
pub fn legacy_token_file(state_dir: &Path, host: &str) -> PathBuf {
    let name: String = host.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    state_dir.join("devboxes").join(format!("{name}.token"))
}

/// The paired token for `host`, moving it out of an older build's plain file first if that is where it still is. `Migration::PairAgain`
/// means the old token could not be moved: the caller asks the user to pair again (`token-pair-again`).
pub fn saved_token(tokens: &TokenStore, state_dir: &Path, host: &str) -> Result<(Option<Secret>, Migration), Error> {
    tokens.get_or_migrate(host, &legacy_token_file(state_dir, host)).map_err(io)
}

/// Unpair: deletes the local token from every store and the old plain file. The devbox still lists this device until it revokes it
/// (`moe-daemon revoke <device>` there); this Mac can no longer present the token either way.
pub fn forget(tokens: &TokenStore, state_dir: &Path, host: &str) -> Result<(), Error> {
    let old = match std::fs::remove_file(legacy_token_file(state_dir, host)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
        _ => Ok(()),
    };
    tokens.delete(host).map_err(io)?;
    old
}

/// Handshake and `ListProjects` over the tunnel with the device's token: the proof that the devbox answers and its projects appear.
pub fn list_projects(local_port: u16, token: &str, within: Duration) -> Result<Vec<String>, Error> {
    use tungstenite::client::IntoClientRequest as _;
    let end = Instant::now() + within;
    let tcp = loop {
        match TcpStream::connect(("127.0.0.1", local_port)) {
            Ok(s) => break s,
            Err(e) if Instant::now() >= end => return Err(Error::Io(format!("tunnel not reachable: {e}"))),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    tcp.set_read_timeout(Some(within)).map_err(io)?;
    let mut req = format!("ws://127.0.0.1:{local_port}/v1").into_client_request().map_err(io)?;
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().map_err(io)?);
    let (mut ws, _) = tungstenite::client(req, tcp).map_err(|e| Error::Io(format!("connect: {e}")))?;
    let send = |ws: &mut tungstenite::WebSocket<TcpStream>, b: Vec<u8>| ws.send(tungstenite::Message::Binary(b.into())).map_err(io);
    send(&mut ws, HelloFrame { hello: Hello { protocol: ProtoVersion(1), client: ClientKind::Desktop, resume_from: None } }.to_wire().map_err(io)?)?;
    send(&mut ws, CommandFrame { v: PROTOCOL, id: RequestId(1), command: moe_proto::Command::ListProjects }.to_wire().map_err(io)?)?;
    loop {
        if let tungstenite::Message::Binary(b) = ws.read().map_err(io)?
            && let Ok(env) = Envelope::from_wire(&b)
            && let Event::Reply { id: RequestId(1), reply } = env.event
        {
            return match reply {
                Reply::Projects(p) => Ok(p.projects),
                other => Err(Error::Io(format!("unexpected reply {other:?}"))),
            };
        }
    }
}

/// How to undo it, shown with the plan and in the manual note.
pub const UNINSTALL_HELP: &str = "To remove a devbox: on the devbox run `moe-daemon revoke all` (or `revoke <device>`), then `moe-daemon uninstall`, then \
`rm -rf ~/.local/share/moe/bin`; its data (store, audit log) is in `~/.local/share/moe` and is yours to keep or delete. \
On this Mac run `moe-daemon devbox forget <host>` (it deletes the token from the Keychain / Secret Service and any token file) and stop the tunnel (`ssh -N -L` process). The device must pair again after that.";

#[cfg(test)]
mod tests {
    use super::*;

    /// Card MOE-1370, with a program in the place of `ssh` that says what `moe-daemon pair` says there.
    #[cfg(unix)]
    #[test]
    fn a_code_of_another_machine_is_good_while_it_is_held_and_says_who_used_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = moe_tmp::TempPath::new("moe-pair-there", "");
        std::fs::create_dir_all(&dir).unwrap();
        let ssh = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            let tokens = Arc::new(TokenStore::file_only(dir.join("secrets")));
            Setup::to_reach(&path.to_string_lossy(), "ana@example.com", tokens, dir.join("state")).unwrap()
        };
        let over = dir.join("over");
        let body = format!("echo \"$@\" > '{0}.asked'\nprintf 'Pairing code (valid 120 s, works once):\\n\\n    ABCDEF\\n\\n'\necho 'Paired: Phone of Ana (d-1), scope read.'\ncat >/dev/null\ntouch '{0}'\n", over.display());
        let of = code_there(&ssh("good", &body), true).unwrap();
        assert_eq!(of.code(), "ABCDEF");
        let end = Instant::now() + Duration::from_secs(10);
        while of.paired().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(of.paired().as_deref(), Some("Phone of Ana"));
        assert!(!over.exists(), "it is held");
        let asked = std::fs::read_to_string(dir.join("over.asked")).unwrap();
        assert!(asked.contains("-- ana@example.com") && asked.contains("pair --port 47422 --read"), "{asked}");
        drop(of);
        let no = code_there(&ssh("bad", "echo 'ssh: connect to host: timed out' >&2\nexit 255\n"), false);
        assert!(matches!(no, Err(Error::Ssh { detail, .. }) if detail.contains("timed out")));
    }

    #[test]
    fn hosts_that_could_be_options_or_several_words_are_refused() {
        for bad in ["", "-oProxyCommand=x", "a b", "a;b", "a$(b)", "a\nb"] {
            assert!(check_host(bad).is_err(), "{bad:?}");
        }
        for good in ["devbox", "me@devbox.example.com", "10.0.0.5", "[::1]"] {
            assert!(check_host(good).is_ok(), "{good}");
        }
    }

    fn setup_in(dir: &Path) -> Setup {
        let artifact = Artifact { path: dir.join("bin"), sha256: String::new(), signature: None };
        let mut s = Setup::new("me@box", artifact, dir.to_path_buf(), "test mac").unwrap();
        s.tokens = Arc::new(TokenStore::file_only(dir.join("secrets")));
        s
    }

    #[test]
    fn a_new_token_is_kept_in_the_store_and_a_pairing_again_drops_the_old_file() {
        let dir = moe_tmp::TempPath::dir("devbox-store");
        let s = setup_in(dir.path());
        let old = legacy_token_file(dir.path(), "me@box");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "OLD").unwrap();
        assert_eq!(store_token(&s, "TOK").unwrap(), "file");
        assert!(!old.exists(), "no second copy in the old place");
        assert_eq!(s.tokens.get("me@box").unwrap().unwrap().expose(), "TOK");
    }

    #[test]
    fn a_token_from_an_older_build_moves_on_first_read_and_forget_deletes_it() {
        let dir = moe_tmp::TempPath::dir("devbox-migrate");
        let s = setup_in(dir.path());
        let old = legacy_token_file(dir.path(), "me@box");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "TOK").unwrap();
        let (got, m) = saved_token(&s.tokens, dir.path(), "me@box").unwrap();
        assert_eq!((got.unwrap().expose(), m), ("TOK", Migration::Moved));
        assert!(!old.exists());
        forget(&s.tokens, dir.path(), "me@box").unwrap();
        assert_eq!(saved_token(&s.tokens, dir.path(), "me@box").unwrap().0, None);
        // forgetting something that was never saved is fine
        forget(&s.tokens, dir.path(), "me@box").unwrap();
    }

    #[test]
    fn forget_also_removes_a_token_file_that_was_never_migrated() {
        let dir = moe_tmp::TempPath::dir("devbox-forget-old");
        let s = setup_in(dir.path());
        let old = legacy_token_file(dir.path(), "me@box");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "TOK").unwrap();
        forget(&s.tokens, dir.path(), "me@box").unwrap();
        assert!(!old.exists());
    }
}
