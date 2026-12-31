//! The interface over the real transport and a server that is late, refuses, never answers or hangs up: no frame ever waits for it.

#![allow(clippy::disallowed_methods)] // tests may spawn unnamed threads
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use moe_host::ws_client::{Secret, WsConfig};
use moe_i18n::Lang;
use moe_proto::{
    CommandFrame, Envelope, Event, HelloFrame, PROTOCOL, ProtoVersion, Welcome, WelcomeFrame,
};
use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, answer};
use moe_rune_app::connection;
use rune::{Env, Runtime};
use tungstenite::{Message, WebSocket};

/// How long a closed [`Gate`] keeps an answer before the server gives up on the test.
const HOLD: Duration = Duration::from_secs(60);
/// Far above a frame on a stalled machine (5.5 s was seen with the Mac at a load of 60, on 2026-12-31), and under every wait there is here:
/// [`HOLD`] and the 10 s of a handshake. A frame that waits for a server is over it.
const LIMIT: Duration = Duration::from_secs(9);

/// The late server answers only while the test holds this open: how late it is depends on no clock.
#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);

impl Gate {
    fn set(&self, open: bool) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = open;
        self.1.notify_all();
    }

    fn pass(&self) {
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.1.wait_timeout_while(open, HOLD, |open| !*open));
    }
}

#[derive(Clone, Copy)]
enum Server {
    Answers,
    /// Answers each command when its gate is open.
    Late(&'static Gate),
    Refuses,
    /// Says welcome and then nothing.
    NeverAnswers,
    /// Takes the connection and never even finishes the handshake.
    NeverWelcomes,
    /// Hangs up on the first command of the first connection; takes the next ones when its gate is open, and answers them.
    HangsUpOnce(&'static Gate),
}

fn serve(how: Server) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for (round, tcp) in listener.incoming().flatten().enumerate() {
            std::thread::spawn(move || talk(how, round, tcp));
        }
    });
    addr
}

/// Ends when the client leaves.
fn talk(how: Server, round: usize, tcp: TcpStream) -> Option<()> {
    if matches!(how, Server::NeverWelcomes) {
        std::thread::sleep(Duration::from_secs(60));
        return None;
    }
    if let Server::HangsUpOnce(gate) = how
        && round > 0
    {
        gate.pass();
    }
    let mut ws = tungstenite::accept(tcp).ok()?;
    HelloFrame::from_wire(&binary(&mut ws)?).ok()?;
    let welcome = Welcome {
        protocol_min: ProtoVersion(1),
        protocol_max: ProtoVersion(1),
        head_seq: 0,
        scope: Some("read".into()),
    };
    let welcome = WelcomeFrame { welcome }.to_wire().ok()?;
    ws.send(Message::Binary(welcome.into())).ok()?;
    let mut seq = 0;
    loop {
        let CommandFrame { id, command, .. } = CommandFrame::from_wire(&binary(&mut ws)?).ok()?;
        let scenario = match how {
            Server::HangsUpOnce(_) if round == 0 => return None,
            Server::NeverAnswers => continue,
            Server::Refuses => Scenario::Fails,
            Server::Late(gate) => {
                gate.pass();
                Scenario::Ready
            }
            Server::Answers | Server::HangsUpOnce(_) | Server::NeverWelcomes => Scenario::Ready,
        };
        seq += 1;
        let event = match answer(&command, scenario) {
            Ok(reply) => Event::Reply { id, reply },
            Err(error) => Event::Error {
                id: Some(id),
                error,
            },
        };
        let env = Envelope {
            v: PROTOCOL,
            seq,
            ts: 0,
            event,
        };
        ws.send(Message::Binary(env.to_wire().ok()?.into())).ok()?;
    }
}

fn binary(ws: &mut WebSocket<TcpStream>) -> Option<Vec<u8>> {
    loop {
        if let Message::Binary(b) = ws.read().ok()? {
            return Some(b.to_vec());
        }
    }
}

/// A window whose every frame is timed.
struct Timed(Runtime<State>);

impl Timed {
    fn over(servers: &[Server]) -> Self {
        let connections = servers
            .iter()
            .map(|s| connection(WsConfig::new(serve(*s).to_string(), Secret::new("made-up"))))
            .collect();
        let start = Instant::now();
        let app = app(State::new(Lang::PtBr, connections));
        let mut timed = Self(app.headless_runtime((1200.0, 800.0), Env::new(false, 1.0)));
        assert!(start.elapsed() < LIMIT, "the window waited to open");
        timed.frame(0.0);
        timed
    }

    fn frame(&mut self, dt: f64) {
        let start = Instant::now();
        self.0.frame(dt);
        let took = start.elapsed();
        assert!(took < LIMIT, "a frame waited {took:?}");
    }

    fn click(&mut self, key: &str) {
        let start = Instant::now();
        self.0.click(key);
        assert!(start.elapsed() < LIMIT, "a click waited");
        self.frame(0.0);
    }

    fn sees(&self, what: &str) -> bool {
        self.0.elements().iter().any(|e| {
            !e.exiting
                && (e.key.as_deref().is_some_and(|k| k.contains(what))
                    || e.text.as_deref().is_some_and(|t| t.contains(what)))
        })
    }

    /// Frames in real time until `what` is on screen; how long that took.
    fn until(&mut self, what: &str) -> Duration {
        let start = Instant::now();
        while !self.sees(what) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{what} never came"
            );
            std::thread::sleep(Duration::from_millis(10));
            self.frame(0.01);
        }
        start.elapsed()
    }
}

#[test]
fn a_late_answer_holds_no_frame() {
    let gate: &'static Gate = Box::leak(Box::default());
    let mut w = Timed::over(&[Server::Late(gate)]);
    // Frames go on while the answer is held: one that waited for it would last [`HOLD`].
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        w.frame(0.01);
    }
    assert!(w.sees("sessions-loading") && !w.sees("session-s0"));
    gate.set(true);
    w.until("session-s0");
    gate.set(false);
    w.click("session-s0");
    w.until("conversation-loading");
    assert!(!w.sees("item-"));
    gate.set(true);
    w.until("item-");
}

#[test]
fn a_refusal_is_said_in_its_place() {
    let mut w = Timed::over(&[Server::Refuses]);
    w.until("falha de exemplo");
    assert!(w.sees("sessions-failed") && w.sees("sessions-retry"));
}

#[test]
fn a_server_that_never_answers_holds_no_frame_nor_the_change_to_another() {
    for silent in [Server::NeverAnswers, Server::NeverWelcomes] {
        let mut w = Timed::over(&[silent, Server::Answers]);
        // Long enough for the connection's thread to be in the middle of its wait.
        std::thread::sleep(Duration::from_millis(300));
        w.frame(0.3);
        assert!(w.sees("sessions-loading"));
        w.frame(10.0);
        assert!(w.sees("sessions-waiting") && w.sees("sessions-retry"));
        w.click("computers");
        w.frame(0.3);
        w.click("connection-1");
        w.until("session-s0");
        let start = Instant::now();
        drop(w);
        assert!(start.elapsed() < LIMIT, "closing the window waited");
    }
}

#[test]
fn a_connection_that_breaks_comes_back_by_itself_with_what_was_asked() {
    // The trouble is on screen only until the link is back, a quarter of a second later: a stalled machine draws no frame in between.
    let gate: &'static Gate = Box::leak(Box::default());
    let mut w = Timed::over(&[Server::HangsUpOnce(gate)]);
    w.until("connection-trouble");
    gate.set(true);
    w.until("session-s0");
    assert!(!w.sees("connection-trouble") && !w.sees("sessions-failed"));
}
