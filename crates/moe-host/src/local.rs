//! The local channel between the new app and the process that owns the store (card #1133, ADR 0139): where its socket is, who may be at the
//! other end, and the one stream type the client and the server read, over TCP or over that socket.
//!
//! The server half (who opens it, old sockets) is `moe_daemon::local`; the client half is [`crate::ws_client::WsConfig::local`].

use std::io::{Read, Result, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The socket of the store in `data_dir`, in a folder of its own so that the folder can be 0700.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("local").join("app.sock")
}

/// The socket of this user's own store, for a client that knows nothing of where the data is.
pub fn my_socket() -> PathBuf {
    socket_path(&moe_db::data_dir())
}

/// Whether a Moe of this user answers there. Only a Unix has this channel.
pub fn answers(socket: &Path) -> bool {
    #[cfg(unix)]
    return UnixStream::connect(socket).is_ok();
    #[cfg(not(unix))]
    {
        let _ = socket;
        false
    }
}

/// What a protocol connection runs over.
#[derive(Debug)]
pub enum Stream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
    /// To the central server (`crate::central`).
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Stream {
    pub fn set_read_timeout(&self, wait: Option<Duration>) -> Result<()> {
        match self {
            Self::Tcp(s) => s.set_read_timeout(wait),
            #[cfg(unix)]
            Self::Unix(s) => s.set_read_timeout(wait),
            Self::Tls(s) => s.sock.set_read_timeout(wait),
        }
    }

    pub fn set_write_timeout(&self, wait: Option<Duration>) -> Result<()> {
        match self {
            Self::Tcp(s) => s.set_write_timeout(wait),
            #[cfg(unix)]
            Self::Unix(s) => s.set_write_timeout(wait),
            Self::Tls(s) => s.sock.set_write_timeout(wait),
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        match self {
            Self::Tcp(s) => s.read(buf),
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        match self {
            Self::Tcp(s) => s.write(buf),
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> Result<()> {
        match self {
            Self::Tcp(s) => s.flush(),
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

#[cfg(unix)]
pub use peer::{check_peer, my_uid};

#[cfg(unix)]
#[allow(unsafe_code)]
mod peer {
    use std::io::{Error, Result};
    use std::os::fd::AsRawFd as _;
    use std::os::unix::net::UnixStream;

    pub fn my_uid() -> u32 {
        // SAFETY: geteuid has no preconditions and cannot fail.
        unsafe { libc::geteuid() }
    }

    /// The effective uid of the process at the other end when it connected (or listened), as the kernel recorded it.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn uid_of(s: &UnixStream) -> Result<u32> {
        let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
        let mut len = libc::socklen_t::try_from(size_of::<libc::ucred>()).map_err(Error::other)?;
        // SAFETY: the descriptor is open for as long as `s` is borrowed; `cred` and `len` are valid for writes and `len` is the size of `cred`.
        let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &raw mut len) };
        if r == 0 { Ok(cred.uid) } else { Err(Error::last_os_error()) }
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    fn uid_of(s: &UnixStream) -> Result<u32> {
        let (mut uid, mut gid) = (u32::MAX, u32::MAX);
        // SAFETY: the descriptor is open for as long as `s` is borrowed; both pointers are valid for writes.
        let r = unsafe { libc::getpeereid(s.as_raw_fd(), &raw mut uid, &raw mut gid) };
        if r == 0 { Ok(uid) } else { Err(Error::last_os_error()) }
    }

    /// Refuses a peer that is not `wanted`. A uid the kernel does not tell is a refusal too.
    pub fn check_peer(s: &UnixStream, wanted: u32) -> std::result::Result<(), String> {
        judge(uid_of(s), wanted)
    }

    fn judge(uid: Result<u32>, wanted: u32) -> std::result::Result<(), String> {
        match uid {
            Ok(uid) if uid == wanted => Ok(()),
            Ok(uid) => Err(format!("the other end belongs to uid {uid}, not {wanted}")),
            Err(e) => Err(format!("the uid of the other end is unknown: {e}")),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_our_own_uid_passes_not_even_root_nor_an_unknown_one() {
            let (a, _b) = UnixStream::pair().unwrap();
            assert_eq!(check_peer(&a, my_uid()), Ok(()));
            assert!(check_peer(&a, my_uid() + 1).is_err());
            assert!(judge(Ok(0), 501).is_err() && judge(Ok(502), 501).is_err());
            assert!(judge(Err(Error::other("no answer")), 501).is_err());
        }
    }
}
