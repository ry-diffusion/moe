//! The protocol half of the browser's transport (ADR 0099), with no browser in it: the hello/welcome handshake, command ids, the resume
//! point and the framing, over bytes. `socket` (wasm only) moves the bytes through a `WebSocket`; the tests move them by hand.

use std::cell::RefCell;
use std::rc::Rc;

use moe_proto::client::Client;
use moe_proto::wire::Frame;
use moe_proto::{ClientKind, Command, CommandFrame, Envelope, Hello, HelloFrame, PROTOCOL, RequestId, WelcomeFrame};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The socket is not open yet.
    Connecting,
    /// Hello sent, the welcome is awaited.
    Hello,
    Ready,
    /// The daemon speaks no protocol this client does, or the socket closed. Nothing more is sent.
    Closed,
}

pub struct Link {
    state: State,
    next_id: u64,
    last_seq: Option<u64>,
    /// Commands asked for before the welcome: sent, in order, once it arrives.
    held: Vec<Vec<u8>>,
    /// Frames the glue must put on the socket.
    out: Vec<Vec<u8>>,
    inbox: Vec<Envelope>,
    why_closed: Option<String>,
    scope: Option<String>,
}

impl Default for Link {
    fn default() -> Self {
        Self { state: State::Connecting, next_id: 0, last_seq: None, held: Vec::new(), out: Vec::new(), inbox: Vec::new(), why_closed: None, scope: None }
    }
}

impl Link {
    pub fn state(&self) -> State {
        self.state
    }

    /// The device's scope from the welcome.
    pub fn scope(&self) -> Option<&str> {
        self.scope.as_deref()
    }

    pub fn why_closed(&self) -> Option<&str> {
        self.why_closed.as_deref()
    }

    /// The socket opened: say hello (a client of kind web, resuming after the last `seq` seen).
    pub fn opened(&mut self) {
        if self.state != State::Connecting {
            return;
        }
        let hello = HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Web, resume_from: self.last_seq } };
        match hello.to_wire() {
            Ok(b) => {
                self.out.push(b);
                self.state = State::Hello;
            }
            Err(e) => self.close(format!("hello did not encode: {e:?}")),
        }
    }

    pub fn closed(&mut self, why: impl Into<String>) {
        self.close(why.into());
    }

    fn close(&mut self, why: String) {
        self.state = State::Closed;
        self.why_closed = Some(why);
    }

    /// One binary message from the daemon.
    pub fn received(&mut self, bytes: &[u8]) {
        match Frame::parse(bytes) {
            Ok(Frame::Message(_)) => {}
            // Streams (terminal, forwarded ports) are not part of the read-only client.
            Ok(Frame::Stream(_)) => return,
            Err(e) => {
                tracing::warn!(error = ?e, "a frame of the daemon did not parse");
                return;
            }
        }
        match self.state {
            State::Hello => match WelcomeFrame::from_wire(bytes) {
                Ok(w) if w.welcome.protocol_min <= PROTOCOL && PROTOCOL <= w.welcome.protocol_max => {
                    self.state = State::Ready;
                    self.scope.clone_from(&w.welcome.scope);
                    self.out.append(&mut self.held);
                }
                Ok(w) => self.close(format!("the daemon speaks protocol {}..={}, this client {}", w.welcome.protocol_min.0, w.welcome.protocol_max.0, PROTOCOL.0)),
                Err(e) => self.close(format!("the welcome did not decode: {e:?}")),
            },
            State::Ready => match Envelope::from_wire(bytes) {
                Ok(env) => {
                    self.last_seq = Some(env.seq);
                    self.inbox.push(env);
                }
                Err(e) => tracing::warn!(error = ?e, "an event did not decode"),
            },
            State::Connecting | State::Closed => {}
        }
    }

    /// What the glue puts on the socket now.
    pub fn take_out(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.out)
    }

    fn command(&mut self, cmd: Command) -> RequestId {
        self.next_id += 1;
        let id = RequestId(self.next_id);
        match (CommandFrame { v: PROTOCOL, id, command: cmd }).to_wire() {
            Ok(b) if self.state == State::Ready => self.out.push(b),
            Ok(b) if self.state != State::Closed => self.held.push(b),
            Ok(_) => {}
            Err(e) => tracing::error!(error = ?e, "a command did not encode"),
        }
        id
    }
}

/// The [`Client`] the shell holds: a handle on a [`Link`] the socket glue also holds.
#[derive(Clone, Default)]
pub struct LinkClient {
    pub link: Rc<RefCell<Link>>,
    /// Called when something arrived or must go out, so the shell pumps and the glue flushes.
    wake: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    /// Called on every `send`, before the wake: the socket glue writes what the link queued.
    flush: Rc<RefCell<Option<Box<dyn Fn()>>>>,
}

impl LinkClient {
    pub fn on_wake(&self, f: impl Fn() + 'static) {
        *self.wake.borrow_mut() = Some(Box::new(f));
    }

    pub fn on_flush(&self, f: impl Fn() + 'static) {
        *self.flush.borrow_mut() = Some(Box::new(f));
    }

    pub fn wake(&self) {
        if let Some(f) = self.wake.borrow().as_ref() {
            f();
        }
    }
}

impl Client for LinkClient {
    fn send(&mut self, cmd: Command) -> RequestId {
        let id = self.link.borrow_mut().command(cmd);
        if let Some(f) = self.flush.borrow().as_ref() {
            f();
        }
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        std::mem::take(&mut self.link.borrow_mut().inbox)
    }

    fn scope(&self) -> Option<String> {
        self.link.borrow().scope().map(str::to_string)
    }
}

/// The WebSocket subprotocol that carries the CSRF token: `moe.csrf.<value of the moe_csrf cookie>`, from a `document.cookie` string.
/// `None` when the cookie is absent or not hex (the daemon would refuse it anyway).
pub fn csrf_subprotocol(cookies: &str) -> Option<String> {
    let v = cookies.split(';').filter_map(|p| p.trim().split_once('=')).find(|(k, _)| *k == "moe_csrf")?.1;
    (!v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("moe.csrf.{v}"))
}

#[cfg(test)]
mod csrf_tests {
    use super::csrf_subprotocol;

    #[test]
    fn the_csrf_cookie_becomes_the_subprotocol() {
        assert_eq!(csrf_subprotocol("a=1; moe_csrf=0f1e; b=2").as_deref(), Some("moe.csrf.0f1e"));
        assert_eq!(csrf_subprotocol("xmoe_csrf=0f"), None);
        assert_eq!(csrf_subprotocol("moe_csrf=not hex!"), None);
        assert_eq!(csrf_subprotocol("moe_token=abc"), None, "the token cookie is HttpOnly and never read here");
        assert_eq!(csrf_subprotocol(""), None);
    }
}
