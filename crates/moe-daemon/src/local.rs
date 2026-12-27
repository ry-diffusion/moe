//! The owner's half of the local channel (card #1133, ADR 0139): protocol v1 on a Unix socket for the user's own apps on this computer, with
//! no pairing. Nothing here opens a network socket.
//!
//! Whoever opens it shows the [`Ownership`] of the store, so one process at a time can be at it, and what is found at the path was left by a
//! process that is gone. It is still asked before it is removed.

use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use moe_host::hub::Hub;
use moe_host::local::{my_uid, socket_path};
use moe_host::ownership::Ownership;
use moe_host::run_task::line::{Came, Line};
use moe_proto::exec::{EXEC_KIND, EXEC_ON};
use moe_proto::{ErrorCode, ProtoError};

use crate::auth::{Actor, Auth};
use crate::remote::{Remote, RemoteRef};
use crate::ports::Ports;
use crate::net::{Acceptor, Config, Role, RootsFn, local_connection};
use crate::policy::Scope;
use crate::streams::{Backend, Builtin, Kinds, Read, Registry};

/// The open channel. Dropping it closes every connection and removes the socket.
pub struct LocalServer {
    path: PathBuf,
    /// Device and inode of the socket this one made.
    made: (u64, u64),
    acceptor: Option<Acceptor>,
}

impl LocalServer {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        // First, because it connects to the socket to wake its loop.
        self.acceptor.take();
        if inode(&self.path).is_ok_and(|now| now == self.made) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn inode(path: &Path) -> std::io::Result<(u64, u64)> {
    std::fs::symlink_metadata(path).map(|m| (m.dev(), m.ino()))
}

/// Opens the channel of the store `owner` holds.
pub fn open(owner: &Ownership, hub: &Hub, roots: RootsFn, auth: &Arc<Auth>) -> std::io::Result<LocalServer> {
    open_for(owner, hub, roots, auth, my_uid())
}

/// [`open`] for the owner that answers about its devices and connections too (card MOE-1224), and tells of `ports`: [`Ports::announced`]
/// is the only kind that belongs here.
pub fn open_with(owner: &Ownership, remote: &Arc<Remote>, ports: Arc<Ports>) -> std::io::Result<LocalServer> {
    serve(owner, remote.hub(), remote.roots().clone(), remote.auth(), my_uid(), Arc::downgrade(remote), ports)
}

/// [`open`] for the user `uid`: the tests play another user with it.
#[doc(hidden)]
pub fn open_for(owner: &Ownership, hub: &Hub, roots: RootsFn, auth: &Arc<Auth>, uid: u32) -> std::io::Result<LocalServer> {
    serve(owner, hub, roots, auth, uid, RemoteRef::new(), Ports::off())
}

fn serve(owner: &Ownership, hub: &Hub, roots: RootsFn, auth: &Arc<Auth>, uid: u32, remote: RemoteRef, ports: Arc<Ports>) -> std::io::Result<LocalServer> {
    let path = socket_path(owner.dir());
    if let Some(dir) = path.parent() {
        moe_host::task_queue::ensure_private(dir)?;
    }
    clear_old(&path)?;
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let made = inode(&path)?;

    let mut cfg = Config::new(auth.clone(), Role::Main);
    cfg.project_roots = Some(roots);
    cfg.remote = remote;
    cfg.streams.ports = ports;
    cfg.streams.kinds = Arc::new(Here(cfg.remote.clone()));
    hub.retain_events(cfg.ring);
    let (hub, wake, registry) = (hub.clone(), path.clone(), Arc::new(Registry::default()));
    let acceptor = Acceptor::start(
        "moe-local",
        move || listener.accept().map(|(s, _)| s),
        // Another socket at the path would take the connection and leave our loop asleep.
        move || inode(&wake).is_ok_and(|now| now == made) && UnixStream::connect(&wake).is_ok(),
        move |stream, stop| local_connection(stream, uid, &hub, &cfg, stop, &registry),
    )?;
    tracing::info!(path = %path.display(), "local channel open, for this user only");
    Ok(LocalServer { path, made, acceptor: Some(acceptor) })
}

/// The kinds of the local channel: the ones of every connection, and a command on another computer of the account (ADR 0206).
struct Here(RemoteRef);

impl Kinds for Here {
    fn need(&self, kind: &str) -> Option<Scope> {
        if kind.starts_with(EXEC_ON) { Some(Scope::Control) } else { Builtin.need(kind) }
    }

    fn open(&self, kind: &str, port: u16) -> Result<Box<dyn Backend>, ProtoError> {
        Builtin.open(kind, port)
    }

    fn open_in(&self, kind: &str, port: u16, roots: &[PathBuf]) -> Result<Box<dyn Backend>, ProtoError> {
        let Some(id) = kind.strip_prefix(EXEC_ON) else { return Builtin.open_in(kind, port, roots) };
        let remote = self.0.upgrade();
        let there = remote.as_ref().and_then(|r| r.peers(&Actor::Local).into_iter().find(|p| p.id == id));
        let there = there.ok_or_else(|| ProtoError::new(ErrorCode::NotFound, "that computer is not in the account"))?;
        // Whoever reaches this socket may be an agent: it runs nothing on a computer the person gave to no project.
        if !roots.iter().any(|p| moe_host::orchestra::environment(p).as_ref() == Some(&there.name)) {
            let why = format!("no project runs its tasks on {}: the person chooses it in the project's settings", there.name);
            return Err(ProtoError::new(ErrorCode::Forbidden, why));
        }
        let to = remote.filter(|_| !there.away).and_then(|r| r.way_to(id));
        let to = to.ok_or_else(|| ProtoError::new(ErrorCode::NotAvailable, format!("{} is not on now", there.name)))?;
        Ok(Box::new(There(Line::open(to, EXEC_KIND))))
    }
}

/// The stream of the other computer, passed on.
struct There(Line);

impl Backend for There {
    fn write(&mut self, data: &[u8]) {
        self.0.write(data);
    }

    fn read(&mut self, max: usize) -> Read {
        match self.0.read(max) {
            Came::Data(data) => Read::Data(data),
            Came::Nothing => Read::Idle,
            Came::Over(why) => Read::Done(why),
        }
    }

    fn consumed(&mut self) -> usize {
        self.0.took()
    }
}

/// Removes the socket of a process that is gone. One that answers, or a file that is not a socket, is left alone and is an error.
fn clear_old(path: &Path) -> std::io::Result<()> {
    let found = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !found.file_type().is_socket() {
        return Err(std::io::Error::new(ErrorKind::AlreadyExists, format!("{} is not a socket; not touching it", path.display())));
    }
    match UnixStream::connect(path) {
        Ok(_) => Err(std::io::Error::new(ErrorKind::AddrInUse, format!("another process answers on {}", path.display()))),
        Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
            tracing::info!(path = %path.display(), "removing the socket of a process that is gone");
            std::fs::remove_file(path)
        }
        Err(e) => Err(e),
    }
}
