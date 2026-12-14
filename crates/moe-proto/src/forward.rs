//! The client's half of a port forward (ADR 0049 section 6, card #607): a listener on `127.0.0.1` whose every accepted connection is
//! piped through one stream of the multiplexer ([`ClientMux`]) to the allowed port on the daemon's machine.
//!
//! Like [`crate::mux`] it does no waiting: the caller owns the socket to the daemon and calls [`Forward::poll`] on its own tick.
//!
//! * The listener is bound to `127.0.0.1` and nothing else, ever: there is no address parameter. It prefers the same port number as the
//!   remote one and takes a free one when that is taken.
//! * A connection is accepted, `poll` returns an `OpenStream` command for it, and [`Forward::on_event`] (fed every event of the connection)
//!   attaches the stream when the reply comes, or drops the connection when the daemon refuses (no allow, the cap).
//! * Bytes move only as the multiplexer's credit allows: a local program that stops reading stops that stream alone.
//!
//! Not for wasm: a browser cannot bind a port.

use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};

use crate::mux::{ClientMux, MAX_STREAM_CHUNK};
use crate::{Command, Event, Reply, RequestId};

/// Bytes held for a local program that is slow to read, before the stream is not read any more.
const MAX_TO_LOCAL: usize = 64 * 1024;
/// Connections accepted and not yet answered, or open, at most: the daemon's cap per device is far lower, this only bounds a local loop.
const MAX_LOCAL: usize = 64;

enum State {
    Opening(RequestId),
    Open(u32),
}

struct Local {
    tcp: TcpStream,
    state: State,
    /// Read from the local program, not yet taken by the multiplexer.
    up: Vec<u8>,
    /// From the daemon, not yet written to the local program.
    down: VecDeque<u8>,
}

/// One forwarded port on this machine.
pub struct Forward {
    remote_port: u16,
    listener: TcpListener,
    locals: HashMap<u64, Local>,
    next_local: u64,
}

impl Forward {
    /// Binds `127.0.0.1:<preferred>` (the remote port number when `preferred` is `None`), or any free port there when that is taken.
    pub fn bind(remote_port: u16, preferred: Option<u16>) -> std::io::Result<Self> {
        let want = preferred.unwrap_or(remote_port);
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, want)))
            .or_else(|_| TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            remote_port,
            listener,
            locals: HashMap::new(),
            next_local: 1,
        })
    }

    /// The local port programs connect to.
    pub fn local_port(&self) -> u16 {
        self.listener.local_addr().map_or(0, |a| a.port())
    }

    /// Where the listener is: always on `127.0.0.1`.
    pub fn local_addr(&self) -> SocketAddr {
        self.listener
            .local_addr()
            .unwrap_or_else(|_| SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
    }

    pub fn remote_port(&self) -> u16 {
        self.remote_port
    }

    /// Local connections now (opening or open).
    pub fn connections(&self) -> usize {
        self.locals.len()
    }

    /// An event of the daemon connection: the answer to an `OpenStream` this forward sent attaches the stream (or ends the connection).
    pub fn on_event(&mut self, mux: &mut ClientMux, e: &Event) {
        match e {
            Event::Reply {
                id,
                reply: Reply::StreamOpened(o),
            } => {
                if let Some(l) = self
                    .locals
                    .values_mut()
                    .find(|l| matches!(l.state, State::Opening(r) if r == *id))
                {
                    mux.opened(o.stream, o.window);
                    l.state = State::Open(o.stream);
                }
            }
            Event::Error { id: Some(id), .. } => self
                .locals
                .retain(|_, l| !matches!(l.state, State::Opening(r) if r == *id)),
            _ => {}
        }
    }

    /// Accepts new local connections and moves bytes both ways within the multiplexer's credit. Returns the `OpenStream` commands to send
    /// (with the ids from `next_id`). Call [`ClientMux::take_out`] after it.
    pub fn poll(
        &mut self,
        mux: &mut ClientMux,
        next_id: &mut dyn FnMut() -> RequestId,
    ) -> Vec<(RequestId, Command)> {
        let mut opens = Vec::new();
        while self.locals.len() < MAX_LOCAL {
            match self.listener.accept() {
                Ok((tcp, _)) => {
                    if tcp.set_nonblocking(true).is_err() {
                        continue;
                    }
                    let _ = tcp.set_nodelay(true);
                    let id = next_id();
                    opens.push((
                        id,
                        Command::OpenStream {
                            port: self.remote_port,
                            kind: None,
                        },
                    ));
                    self.locals.insert(
                        self.next_local,
                        Local {
                            tcp,
                            state: State::Opening(id),
                            up: Vec::new(),
                            down: VecDeque::new(),
                        },
                    );
                    self.next_local += 1;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        self.locals.retain(|_, l| match l.state {
            State::Opening(_) => true,
            State::Open(stream) => pump(mux, stream, l),
        });
        opens
    }

    /// Ends every local connection and closes their streams (the forward is stopped).
    pub fn close_all(&mut self, mux: &mut ClientMux) {
        for (_, l) in self.locals.drain() {
            if let State::Open(stream) = l.state {
                mux.close(stream);
            }
            let _ = l.tcp.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// Moves bytes for one open connection; `false` when it is over.
fn pump(mux: &mut ClientMux, stream: u32, l: &mut Local) -> bool {
    // Daemon to local program: read the stream only while the local side keeps up, so the credit stops the daemon.
    if l.down.len() < MAX_TO_LOCAL {
        l.down.extend(mux.read(stream, MAX_STREAM_CHUNK));
    }
    while !l.down.is_empty() {
        let (head, _) = l.down.as_slices();
        match l.tcp.write(head) {
            Ok(0) => break,
            Ok(n) => {
                l.down.drain(..n);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {
                break;
            }
            Err(_) => return end(mux, stream, l),
        }
    }
    if !mux.is_open(stream) && mux.readable(stream) == 0 && l.down.is_empty() {
        // The daemon closed it (the process went, the allow ended, the server hung up) and everything it sent has been delivered.
        let _ = l.tcp.shutdown(std::net::Shutdown::Both);
        return false;
    }
    // Local program to daemon.
    if l.up.is_empty() {
        let mut buf = vec![0; MAX_STREAM_CHUNK];
        match l.tcp.read(&mut buf) {
            Ok(0) => return end(mux, stream, l),
            Ok(n) => l.up.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return end(mux, stream, l),
        }
    }
    if !l.up.is_empty() {
        match mux.write(stream, &l.up) {
            Ok(n) => {
                l.up.drain(..n);
            }
            Err(_) => return false,
        }
    }
    true
}

fn end(mux: &mut ClientMux, stream: u32, l: &Local) -> bool {
    mux.close(stream);
    let _ = l.tcp.shutdown(std::net::Shutdown::Both);
    false
}
