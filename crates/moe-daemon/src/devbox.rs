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
//! - The device token is stored in a `0600` file under a `0700` directory (no #542 store exists yet) and is never logged: no type here
//!   prints it.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use moe_proto::{ClientKind, CommandFrame, Envelope, Event, Hello, HelloFrame, PROTOCOL, ProtoVersion, Reply, RequestId};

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
    /// Where the token file goes (`<state_dir>/devboxes/<host>.token`).
    pub state_dir: PathBuf,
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
            state_dir,
            device_name: device_name.to_string(),
            listen_port: crate::service::DEFAULT_LISTEN_PORT,
            pair_local_port: None,
            tunnel_local_port: None,
            pair_remote_port: None,
        })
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

/// What a successful setup leaves: the token file and the open tunnel.
pub struct Added {
    pub token_file: PathBuf,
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
    let token_file = store_token(&setup.state_dir, &setup.host, &token)?;

    // 4. the listener
    ssh_output(setup, "install --listen", &format!("{REMOTE_BIN} install --listen {}", setup.listen_port), None)?;

    // 5. the tunnel, and the projects through it
    let local_port = match setup.tunnel_local_port {
        Some(p) => p,
        None => free_port()?,
    };
    let child = Command::new(&setup.ssh)
        .args(setup.tunnel_args(local_port, setup.listen_port, None))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Ssh { step: "tunnel", detail: e.to_string() })?;
    let tunnel = Tunnel { child, local_port };
    let projects = list_projects(local_port, &token, Duration::from_secs(10)).unwrap_or_else(|e| {
        tracing::warn!(host = %setup.host, error = %e, "the devbox paired but did not list its projects through the tunnel");
        Vec::new()
    });
    Ok(Added { token_file, scope, tunnel, projects })
}

fn pair(setup: &Setup) -> Result<(String, String), Error> {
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
        // The code is the one indented bare word of the `pair` output.
        if let Some(c) = line.strip_prefix("    ").map(str::trim).filter(|c| !c.is_empty() && !c.contains(' ') && c.is_ascii()) {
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

/// The token in a `0600` file inside a `0700` directory; replaced atomically. The value is never logged.
pub fn store_token(state_dir: &Path, host: &str, token: &str) -> Result<PathBuf, Error> {
    let dir = state_dir.join("devboxes");
    private_dir(&dir)?;
    let name: String = host.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    let file = dir.join(format!("{name}.token"));
    let tmp = dir.join(format!("{name}.token.tmp"));
    let _ = std::fs::remove_file(&tmp);
    let mut f = create_private_file(&tmp)?;
    f.write_all(token.as_bytes()).map_err(io)?;
    f.sync_all().map_err(io)?;
    std::fs::rename(&tmp, &file).map_err(io)?;
    Ok(file)
}

/// A `0700` directory on Unix. On Windows there are no mode bits: the directory lives under the user's profile, whose ACL already keeps
/// other users out (ADR 0021), so it is just created.
#[cfg(unix)]
fn private_dir(dir: &Path) -> Result<(), Error> {
    use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(io)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(io)
}

#[cfg(not(unix))]
fn private_dir(dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(io)
}

/// A new `0600` file on Unix; on Windows a new file inheriting the profile directory's ACL (see [`private_dir`]).
#[cfg(unix)]
fn create_private_file(path: &Path) -> Result<std::fs::File, Error> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(io)
}

#[cfg(not(unix))]
fn create_private_file(path: &Path) -> Result<std::fs::File, Error> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(io)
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
On this Mac delete `<Moe data dir>/devboxes/<host>.token` and stop the tunnel (`ssh -N -L` process).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_that_could_be_options_or_several_words_are_refused() {
        for bad in ["", "-oProxyCommand=x", "a b", "a;b", "a$(b)", "a\nb"] {
            assert!(check_host(bad).is_err(), "{bad:?}");
        }
        for good in ["devbox", "me@devbox.example.com", "10.0.0.5", "[::1]"] {
            assert!(check_host(good).is_ok(), "{good}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_token_file_is_0600_in_a_0700_directory() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = moe_tmp::TempPath::dir("devbox-token");
        let f = store_token(dir.path(), "me@box", "TOK").unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(f.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "TOK");
        store_token(dir.path(), "me@box", "TOK2").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "TOK2");
    }
}
