//! The protocol over a socket, with no socket in it: the greeting, the ids of the commands, where to resume, and the frames. `socket` moves the
//! bytes; the tests move them by hand.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use moe_proto::client::{Client, Link as Shown, Refusal};
use moe_proto::wire::{Frame, StreamFrame};
use moe_proto::{
    ClientKind, Command, CommandFrame, Envelope, Hello, HelloFrame, PROTOCOL, RequestId,
    WelcomeFrame,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The socket is not open yet.
    #[default]
    Connecting,
    /// The greeting was sent, and the welcome is awaited.
    Hello,
    Ready,
    /// The socket closed. What is asked for meanwhile waits for the next one.
    Closed,
    /// The daemon speaks no protocol this client does: another socket would not help.
    Refused,
}

#[derive(Default)]
pub struct Link {
    state: State,
    next_id: u64,
    last_seq: Option<u64>,
    /// Commands asked for before the welcome: sent, in order, once it arrives.
    held: Vec<Vec<u8>>,
    /// Frames for the socket.
    out: Vec<Vec<u8>>,
    inbox: Vec<Envelope>,
    frames: Vec<StreamFrame>,
    why_closed: Option<String>,
    scope: Option<String>,
    /// The sockets that closed since one was welcomed.
    attempt: u32,
}

impl Link {
    pub fn state(&self) -> State {
        self.state
    }

    /// How many sockets closed since one was welcomed.
    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    /// A socket opened: the greeting goes first, and says after what to resume.
    pub fn opened(&mut self) {
        if self.state == State::Refused {
            return;
        }
        let hello = Hello {
            protocol: PROTOCOL,
            client: ClientKind::Web,
            resume_from: self.last_seq,
        };
        match (HelloFrame { hello }).to_wire() {
            Ok(b) => {
                self.out = vec![b];
                (self.state, self.why_closed) = (State::Hello, None);
            }
            Err(e) => self.refuse(format!("the greeting did not encode: {e:?}")),
        }
    }

    pub fn closed(&mut self, why: impl Into<String>) {
        if self.state != State::Refused {
            (self.state, self.why_closed) = (State::Closed, Some(why.into()));
            self.attempt += 1;
        }
        self.out.clear();
    }

    fn refuse(&mut self, why: String) {
        (self.state, self.why_closed) = (State::Refused, Some(why));
    }

    /// One binary message of the daemon.
    pub fn received(&mut self, bytes: &[u8]) {
        match Frame::parse(bytes) {
            Ok(Frame::Message(_)) => {}
            Ok(Frame::Stream(frame)) => return self.frames.push(frame),
            Err(e) => {
                tracing::warn!(error = ?e, "a frame of the daemon did not parse");
                return;
            }
        }
        match self.state {
            State::Hello => match WelcomeFrame::from_wire(bytes) {
                Ok(w) if (w.welcome.protocol_min..=w.welcome.protocol_max).contains(&PROTOCOL) => {
                    (self.state, self.attempt) = (State::Ready, 0);
                    self.scope = w.welcome.scope;
                    self.out.append(&mut self.held);
                }
                Ok(w) => {
                    let (min, max) = (w.welcome.protocol_min.0, w.welcome.protocol_max.0);
                    self.refuse(format!(
                        "the daemon speaks {min} to {max}, and this {PROTOCOL:?}"
                    ));
                }
                Err(e) => self.refuse(format!("the welcome did not decode: {e:?}")),
            },
            State::Ready => match Envelope::from_wire(bytes) {
                Ok(env) => {
                    self.last_seq = Some(env.seq);
                    self.inbox.push(env);
                }
                Err(e) => tracing::warn!(error = ?e, "an event did not decode"),
            },
            State::Connecting | State::Closed | State::Refused => {}
        }
    }

    pub fn take_out(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.out)
    }

    fn command(&mut self, command: Command) -> RequestId {
        self.next_id += 1;
        let (v, id) = (PROTOCOL, RequestId(self.next_id));
        match (CommandFrame { v, id, command }).to_wire() {
            Ok(b) if self.state == State::Ready => self.out.push(b),
            Ok(b) => self.held.push(b),
            Err(e) => tracing::error!(error = ?e, "a command did not encode"),
        }
        id
    }
}

/// The client the interface holds. The socket has the same link.
#[derive(Clone, Default)]
pub struct LinkClient(Arc<Mutex<Link>>);

impl LinkClient {
    pub fn link(&self) -> MutexGuard<'_, Link> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Client for LinkClient {
    fn send(&mut self, cmd: Command) -> RequestId {
        let id = self.link().command(cmd);
        #[cfg(target_family = "wasm")]
        crate::socket::flush();
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        std::mem::take(&mut self.link().inbox)
    }

    fn frames(&mut self) -> Vec<StreamFrame> {
        std::mem::take(&mut self.link().frames)
    }

    fn send_frame(&mut self, frame: StreamFrame) {
        let mut link = self.link();
        if link.state == State::Ready {
            link.out.push(frame.encode());
        }
        drop(link);
        #[cfg(target_family = "wasm")]
        crate::socket::flush();
    }

    fn scope(&self) -> Option<String> {
        self.link().scope.clone()
    }

    fn link(&self) -> Option<Shown> {
        let link = Self::link(self);
        let reason = link.why_closed.clone().unwrap_or_default();
        Some(match link.state {
            State::Connecting | State::Hello if link.attempt == 0 => Shown::Connecting,
            State::Ready => Shown::Connected {
                head_seq: link.last_seq.unwrap_or_default(),
            },
            State::Refused => Shown::Refused(Refusal::Protocol(reason)),
            _ => Shown::Reconnecting {
                attempt: link.attempt,
                reason,
            },
        })
    }
}

/// The subprotocol that carries the page's proof that it is the daemon's own (ADR 0101): `moe.csrf.<the moe_csrf cookie>`. `None` when it is not
/// there or not hex: the daemon would refuse it anyway.
pub fn csrf_subprotocol(cookies: &str) -> Option<String> {
    let mut all = cookies.split(';').filter_map(|p| p.trim().split_once('='));
    let v = all.find(|(k, _)| *k == "moe_csrf")?.1;
    let hex = !v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| format!("moe.csrf.{v}"))
}

/// How much of the keyboard of this phone is nothing ([`moe_kit::KEYBOARD_AIR`]), by what its browser says it is.
pub fn keyboard_air(agent: &str) -> f32 {
    let of = agent.split_once("Version/").map(|(_, of)| of);
    let version = of.and_then(|of| of.split(['.', ' ']).next()?.parse::<u32>().ok());
    if agent.contains("iPhone") && version.is_some_and(|v| v >= 26) {
        moe_kit::KEYBOARD_AIR
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use moe_proto::{ProtoVersion, Welcome};

    use super::*;

    #[test]
    fn only_the_bar_of_glass_has_nothing_over_it() {
        let phone = |of: &str| {
            format!(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) {of}"
            )
        };
        assert!(keyboard_air(&phone("Version/27.3.1 Mobile/15E148 Safari/604.1")) > 0.0);
        assert!(keyboard_air(&phone("Version/26.0 Mobile/15E148 Safari/604.1")) > 0.0);
        for other in [
            phone("Version/18.6 Mobile/15E148 Safari/604.1"),
            phone("CriOS/140.0 Mobile/15E148"),
            "Mozilla/5.0 (Macintosh) Version/27.3 Safari/605.1.15".into(),
            "Mozilla/5.0 (Linux; Android 16) Version/27 Chrome/140".into(),
        ] {
            assert_eq!(keyboard_air(&other), 0.0, "{other}");
        }
    }

    fn welcome(link: &mut Link, version: ProtoVersion) {
        let welcome = Welcome {
            protocol_min: version,
            protocol_max: version,
            head_seq: 0,
            scope: None,
        };
        link.received(&WelcomeFrame { welcome }.to_wire().unwrap());
    }

    #[test]
    fn what_is_asked_before_the_welcome_goes_after_it_and_again_on_a_new_socket() {
        let mut client = LinkClient::default();
        client.send(Command::Ping);
        client.link().opened();
        assert_eq!(client.link().take_out().len(), 1, "only the greeting");
        welcome(&mut client.link(), PROTOCOL);
        assert_eq!(client.link().state(), State::Ready);
        assert_eq!(client.link().take_out().len(), 1, "the command");
        client.link().closed("gone");
        client.send(Command::Ping);
        assert!(client.link().take_out().is_empty(), "it waits");
        client.link().opened();
        welcome(&mut client.link(), PROTOCOL);
        assert_eq!(
            client.link().take_out().len(),
            2,
            "the greeting and what waited"
        );
    }

    #[test]
    fn another_protocol_is_refused_for_good() {
        let mut link = Link::default();
        link.opened();
        welcome(&mut link, ProtoVersion(PROTOCOL.0 + 1));
        assert_eq!(link.state(), State::Refused);
        link.opened();
        assert_eq!(link.state(), State::Refused, "another socket does not help");
    }

    #[test]
    fn the_csrf_cookie_becomes_the_subprotocol() {
        let of = |s: &str| csrf_subprotocol(s);
        assert_eq!(
            of("a=1; moe_csrf=0f1e; b=2").as_deref(),
            Some("moe.csrf.0f1e")
        );
        for no in ["xmoe_csrf=0f", "moe_csrf=not hex!", "moe_token=abc", ""] {
            assert_eq!(of(no), None, "{no}");
        }
    }
}
