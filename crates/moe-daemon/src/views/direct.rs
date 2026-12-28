//! A guest's browser and this computer with nothing between them (card MOE-1406, ADR 0208): a WebRTC data channel. The line of the central server
//! stays: it is how the two find each other, and what everything goes back to when the channel does not open or falls.
//!
//! What goes over it is what goes over the line, word for word. Who may be in, and what they may do, is decided where it was (`shares.rs`).

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs as _, UdpSocket};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use str0m::change::SdpOffer;
use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};
use tungstenite::Message;

use super::lock;
use crate::links::{Ws, heard};

/// Says to each side by which address the internet sees it. It is told nothing else, and only when a guest comes in.
const STUN: &str = "stun.cloudflare.com:3478";
const STUN_WAIT: Duration = Duration::from_millis(300);
const STUN_TRIES: u8 = 2;
/// A network that lets the two meet does so well within this.
const OPENS_WITHIN: Duration = Duration::from_secs(15);
/// The page says it is there every two seconds, and may be busy with a large page meanwhile.
const SILENCE: Duration = Duration::from_secs(10);
/// Of one message of the channel, and its first byte: whether more of the same comes after it, and whether it is text.
const PIECE: usize = 60 * 1024;
const MORE: u8 = 1;
const TEXT: u8 = 2;
/// What waits to go out. More than this and the rest is not made yet.
const ROOM: usize = 512 * 1024;
/// In flight at once: what a home line sends in the time it takes to be answered.
const FLIGHT: usize = 1 << 20;
const OFFER_MOST: usize = 32 * 1024;
/// How long the thread sleeps with nothing to do: something to send may come meanwhile.
const TICK: Duration = Duration::from_millis(4);
const DATAGRAM: usize = 2048;
/// While the channel is what is listened to, the line is only looked at.
const GLANCE: Duration = Duration::from_millis(1);
const LISTEN: Duration = Duration::from_millis(12);
const LINE_LOOK: Duration = Duration::from_millis(20);

const TRIES: u8 = 0;
const OPEN: u8 = 1;
const GONE: u8 = 2;

enum Said {
    /// For the guest's browser, by the line.
    Answer(String),
    Words(String),
}

#[derive(Default)]
struct Shared {
    out: Mutex<VecDeque<Message>>,
    waits: AtomicUsize,
    state: AtomicU8,
}

/// One try. Dropping it ends it.
struct Direct {
    shared: Arc<Shared>,
    said: Receiver<Said>,
    /// This side told the guest that all that comes after goes over the channel, and the guest told this side the same.
    moved: bool,
    theirs: bool,
}

impl Drop for Direct {
    fn drop(&mut self) {
        self.shared.state.store(GONE, Ordering::Release);
    }
}

impl Direct {
    fn start(offer: String) -> Option<Self> {
        let (tell, said) = channel();
        let shared = Arc::new(Shared::default());
        let of = shared.clone();
        let work = move || {
            if let Err(why) = run(&offer, &of, &tell) {
                tracing::info!(%why, "a guest stays on the line of the central server");
            }
            of.state.store(GONE, Ordering::Release);
        };
        std::thread::Builder::new().name("moe-direct".into()).spawn(work).inspect_err(|e| tracing::error!(error = %e, "no thread for a direct line")).ok()?;
        Some(Self { shared, said, moved: false, theirs: false })
    }

    fn is(&self, state: u8) -> bool {
        self.shared.state.load(Ordering::Acquire) == state
    }
}

/// The way to one guest: the line of the central server and, when it opens, the channel.
pub(super) struct Line<'a> {
    ws: &'a mut Ws,
    direct: Option<Direct>,
    /// It went back to the line: what was on its way is lost.
    fell: bool,
}

impl<'a> Line<'a> {
    pub(super) fn new(ws: &'a mut Ws) -> Self {
        Self { ws, direct: None, fell: false }
    }

    /// The guest's browser offers a channel, or gives up the one there is.
    pub(super) fn offered(&mut self, offer: Option<String>) {
        self.leaves();
        self.direct = offer.filter(|o| o.len() <= OFFER_MOST).and_then(Direct::start);
    }

    /// The guest says that what they say from now on goes over the channel.
    pub(super) fn theirs(&mut self) {
        self.direct.iter_mut().for_each(|d| d.theirs = true);
    }

    /// Back to the line, if it was not there.
    pub(super) fn leaves(&mut self) {
        if self.direct.take().is_some_and(|d| d.moved) {
            self.fell = true;
            let _ = self.ws.send(Message::text(r#"{"direct":false}"#));
        }
    }

    /// Whether what is said goes over the channel.
    pub(super) fn is_direct(&self) -> bool {
        self.direct.as_ref().is_some_and(|d| d.moved)
    }

    /// Whether all that was sent may be lost since this was last asked.
    pub(super) fn fell(&mut self) -> bool {
        std::mem::take(&mut self.fell)
    }

    /// Whether there is room for more: a slow guest is not sent what they cannot take yet.
    pub(super) fn has_room(&self) -> bool {
        self.direct.as_ref().is_none_or(|d| !d.moved || d.shared.waits.load(Ordering::Acquire) < ROOM)
    }

    pub(super) fn send(&mut self, message: Message) -> Result<(), ()> {
        match &self.direct {
            Some(d) if d.moved => {
                d.shared.waits.fetch_add(message.len(), Ordering::AcqRel);
                lock(&d.shared.out).push_back(message);
                Ok(())
            }
            _ => self.ws.send(message).map_err(drop),
        }
    }

    /// What the guest said, by either way. `Err`: they left.
    pub(super) fn heard(&mut self) -> Result<Option<String>, ()> {
        self.follows()?;
        let over = self.direct.as_ref().filter(|d| d.theirs);
        if let Some(Ok(Said::Words(words))) = over.map(|d| d.said.recv_timeout(LISTEN)) {
            return Ok(Some(words));
        }
        let _ = self.ws.get_ref().set_read_timeout(Some(if over.is_some() { GLANCE } else { LINE_LOOK }));
        match heard(self.ws) {
            Err(()) | Ok(Some(Message::Close(_))) => Err(()),
            Ok(Some(Message::Text(said))) => Ok(Some(said.to_string())),
            // Something of the line itself: they are there.
            Ok(Some(_)) => Ok(Some(String::new())),
            Ok(None) => Ok(None),
        }
    }

    /// Takes the channel as it is now: its answer goes to the guest, and everything over it once it is open.
    fn follows(&mut self) -> Result<(), ()> {
        let Some(d) = &mut self.direct else { return Ok(()) };
        if !d.moved
            && let Ok(Said::Answer(answer)) = d.said.try_recv()
        {
            self.ws.send(Message::text(serde_json::json!({ "direct": answer }).to_string())).map_err(drop)?;
        }
        if d.is(GONE) {
            self.leaves();
        } else if d.is(OPEN) && !d.moved {
            // The last thing by the line: what comes by the channel waits for it there.
            self.ws.send(Message::text(r#"{"direct":true}"#)).map_err(drop)?;
            d.moved = true;
        }
        Ok(())
    }
}

/// The address this computer goes out by, in each of the two worlds. Nothing is sent.
fn goes_out() -> (Option<IpAddr>, Option<IpAddr>) {
    let by = |bind: IpAddr, to: IpAddr| {
        let socket = UdpSocket::bind((bind, 0)).ok()?;
        socket.connect((to, 9)).ok()?;
        socket.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
    };
    let four = by(Ipv4Addr::UNSPECIFIED.into(), Ipv4Addr::new(1, 1, 1, 1).into());
    let six = by(Ipv6Addr::UNSPECIFIED.into(), Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111).into());
    (four, six)
}

/// One socket for both worlds, where the system has the two. Whether it is of the second.
/// shortcut: Windows keeps the second for itself (`IPV6_V6ONLY`, which std cannot turn off), so there it is only of the first; two sockets when somebody has only the second.
fn socket() -> std::io::Result<(UdpSocket, bool)> {
    match UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)) {
        Ok(both) if !cfg!(windows) => Ok((both, true)),
        _ => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map(|four| (four, false)),
    }
}

/// `to` as a socket of the second world writes it.
fn written(to: SocketAddr, both: bool) -> SocketAddr {
    match to.ip() {
        IpAddr::V4(four) if both => (four.to_ipv6_mapped(), to.port()).into(),
        _ => to,
    }
}

fn read(from: SocketAddr) -> SocketAddr {
    (from.ip().to_canonical(), from.port()).into()
}

const MAGIC: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

fn question(id: [u8; 12]) -> [u8; 20] {
    let mut all = [0; 20];
    all[1] = 1;
    all[4..8].copy_from_slice(&MAGIC);
    all[8..].copy_from_slice(&id);
    all
}

/// The address in the answer to [`question`] (RFC 8489, XOR-MAPPED-ADDRESS of the first world: in the second there is no translation).
fn seen_as(answer: &[u8], id: [u8; 12]) -> Option<SocketAddr> {
    if answer.get(..2)? != [1, 1] || answer.get(4..8)? != MAGIC || answer.get(8..20)? != id {
        return None;
    }
    let mut rest = &answer[20..];
    while let [a, b, c, d, more @ ..] = rest {
        let (kind, len) = (u16::from_be_bytes([*a, *b]), usize::from(u16::from_be_bytes([*c, *d])));
        let value = more.get(..len)?;
        if let (0x0020, [_, 1, p, q, ip @ ..]) = (kind, value)
            && let Ok(ip) = <[u8; 4]>::try_from(ip)
        {
            let port = u16::from_be_bytes([p ^ MAGIC[0], q ^ MAGIC[1]]);
            let ip: [u8; 4] = std::array::from_fn(|i| ip[i] ^ MAGIC[i]);
            return Some((ip, port).into());
        }
        rest = more.get(len.next_multiple_of(4)..)?;
    }
    None
}

/// How the internet sees this socket. `None`: nobody said, and then only who is near finds it.
fn seen(socket: &UdpSocket, both: bool) -> Option<SocketAddr> {
    let server = STUN.to_socket_addrs().ok()?.find(SocketAddr::is_ipv4)?;
    let id = crate::secret::random_bytes::<12>().ok()?;
    let mut answer = [0; DATAGRAM];
    socket.set_read_timeout(Some(STUN_WAIT)).ok()?;
    for _ in 0..STUN_TRIES {
        socket.send_to(&question(id), written(server, both)).ok()?;
        if let Ok((n, _)) = socket.recv_from(&mut answer)
            && let Some(seen) = seen_as(&answer[..n], id)
        {
            return Some(seen);
        }
    }
    None
}

fn run(offer: &str, shared: &Shared, tell: &Sender<Said>) -> Result<(), String> {
    let said = |e: &dyn std::fmt::Display| e.to_string();
    let offer = SdpOffer::from_sdp_string(offer).map_err(|e| said(&e))?;
    let (socket, both) = socket().map_err(|e| said(&e))?;
    let port = socket.local_addr().map_err(|e| said(&e))?.port();
    let (four, six) = goes_out();
    let six = six.filter(|_| both);
    let mut rtc = RtcConfig::new().clear_codecs().set_sctp_max_buffered_amount(FLIGHT).build(Instant::now());
    for ip in [four, six].into_iter().flatten() {
        rtc.add_local_candidate(Candidate::host((ip, port).into(), "udp").map_err(|e| said(&e))?);
    }
    if let Some(four) = four
        && let Some(seen) = seen(&socket, both)
    {
        rtc.add_local_candidate(Candidate::server_reflexive(seen, (four, port).into(), "udp").map_err(|e| said(&e))?);
    }
    let answer = rtc.sdp_api().accept_offer(offer).map_err(|e| said(&e))?;
    let _ = tell.send(Said::Answer(answer.to_sdp_string()));
    carry(rtc, &socket, (both, four, six), shared, tell)
}

/// Moves what there is to move until one of the two goes.
fn carry(mut rtc: Rtc, socket: &UdpSocket, (both, four, six): (bool, Option<IpAddr>, Option<IpAddr>), shared: &Shared, tell: &Sender<Said>) -> Result<(), String> {
    let port = socket.local_addr().map_err(|e| e.to_string())?.port();
    let (began, mut heard) = (Instant::now(), Instant::now());
    let mut open: Option<ChannelId> = None;
    let mut going: Option<(Message, usize)> = None;
    let mut datagram = [0; DATAGRAM];
    loop {
        if shared.state.load(Ordering::Acquire) == GONE {
            return Ok(());
        }
        let until = loop {
            match rtc.poll_output().map_err(|e| e.to_string())? {
                Output::Timeout(until) => break until,
                // One that the system has no room for is lost, as any of them may be.
                Output::Transmit(t) => drop(socket.send_to(&t.contents, written(t.destination, both))),
                Output::Event(Event::ChannelOpen(id, _)) => {
                    (open, heard) = (Some(id), Instant::now());
                    // Not over an end that came meanwhile.
                    let _ = shared.state.compare_exchange(TRIES, OPEN, Ordering::AcqRel, Ordering::Acquire);
                }
                Output::Event(Event::ChannelData(data)) => {
                    heard = Instant::now();
                    let words = String::from_utf8(data.data).map_err(|_| "it said what is no text")?;
                    if tell.send(Said::Words(words)).is_err() {
                        return Ok(());
                    }
                }
                Output::Event(Event::ChannelClose(_) | Event::IceConnectionStateChange(IceConnectionState::Disconnected)) => return Err("the channel fell".into()),
                Output::Event(_) => {}
            }
        };
        match open {
            Some(id) if heard.elapsed() < SILENCE => sends(&mut rtc, id, shared, &mut going)?,
            Some(_) => return Err("the channel went silent".into()),
            None if began.elapsed() > OPENS_WITHIN => return Err("the two networks do not meet".into()),
            None => {}
        }
        let wait = until.saturating_duration_since(Instant::now()).min(TICK);
        let now = if wait.is_zero() {
            Input::Timeout(Instant::now())
        } else {
            socket.set_read_timeout(Some(wait)).map_err(|e| e.to_string())?;
            match socket.recv_from(&mut datagram) {
                Ok((n, from)) => {
                    let source = read(from);
                    let ip = if source.is_ipv4() { four } else { six };
                    let (Some(ip), Ok(contents)) = (ip, datagram[..n].try_into()) else { continue };
                    let destination = (ip, port).into();
                    Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination, contents })
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused) => {
                    Input::Timeout(Instant::now())
                }
                Err(e) => return Err(e.to_string()),
            }
        };
        rtc.handle_input(now).map_err(|e| e.to_string())?;
    }
}

/// As much of what waits as the channel takes now, in pieces.
fn sends(rtc: &mut Rtc, id: ChannelId, shared: &Shared, going: &mut Option<(Message, usize)>) -> Result<(), String> {
    loop {
        if going.is_none() {
            *going = lock(&shared.out).pop_front().map(|m| (m, 0));
        }
        let Some((message, at)) = going else { return Ok(()) };
        let (text, all): (_, &[u8]) = match message {
            Message::Text(words) => (TEXT, words.as_bytes()),
            Message::Binary(bytes) => (0, bytes),
            _ => (0, &[]),
        };
        let end = all.len().min(*at + PIECE);
        let mut piece = Vec::with_capacity(1 + end - *at);
        piece.push(text | if end < all.len() { MORE } else { 0 });
        piece.extend_from_slice(&all[*at..end]);
        let Some(mut channel) = rtc.channel(id) else { return Err("the channel is closed".into()) };
        if !channel.write(true, &piece).map_err(|e| e.to_string())? {
            return Ok(());
        }
        if end < all.len() {
            *at = end;
        } else {
            shared.waits.fetch_sub(message.len(), Ordering::AcqRel);
            *going = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream};

    use moe_host::local::Stream;
    use tungstenite::WebSocket;
    use tungstenite::protocol::Role;

    use super::*;

    #[test]
    fn the_address_that_the_internet_sees_is_read_from_its_answer() {
        let id = [7; 12];
        let mut answer = vec![1, 1, 0, 20];
        answer.extend(MAGIC);
        answer.extend(id);
        // One that is not asked for, with what fills it up to four; then 203.0.113.9:51000.
        answer.extend([0x80, 0x22, 0, 3, b'c', b'f', b'!', 0]);
        answer.extend([0, 0x20, 0, 8, 0, 1, 0xc7 ^ 0x21, 0x38 ^ 0x12, 203 ^ 0x21, 0x12, 113 ^ 0xa4, 9 ^ 0x42]);
        assert_eq!(seen_as(&answer, id), Some("203.0.113.9:51000".parse().unwrap()));
        assert_eq!(seen_as(&answer, [8; 12]), None);
        for cut in 0..answer.len() {
            assert_eq!(seen_as(&answer[..cut], id), None, "{cut}");
        }
    }

    /// The browser's end.
    struct Guest {
        rtc: Rtc,
        socket: UdpSocket,
        at: SocketAddr,
        parts: Vec<u8>,
        came: Vec<(bool, Vec<u8>)>,
    }

    impl Guest {
        fn turn(&mut self) {
            let until = loop {
                match self.rtc.poll_output().unwrap() {
                    Output::Timeout(until) => break until,
                    Output::Transmit(t) => drop(self.socket.send_to(&t.contents, t.destination)),
                    Output::Event(Event::ChannelData(d)) => {
                        self.parts.extend(&d.data[1..]);
                        if d.data[0] & MORE == 0 {
                            self.came.push((d.data[0] & TEXT != 0, std::mem::take(&mut self.parts)));
                        }
                    }
                    Output::Event(_) => {}
                }
            };
            let wait = until.saturating_duration_since(Instant::now()).clamp(Duration::from_micros(1), Duration::from_millis(1));
            self.socket.set_read_timeout(Some(wait)).unwrap();
            let mut datagram = [0; DATAGRAM];
            let input = match self.socket.recv_from(&mut datagram) {
                Ok((n, source)) => {
                    Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: self.at, contents: datagram[..n].try_into().unwrap() })
                }
                Err(_) => Input::Timeout(Instant::now()),
            };
            self.rtc.handle_input(input).unwrap();
        }
    }

    fn until(what: &str, mut is: impl FnMut() -> bool) {
        let began = Instant::now();
        while !is() {
            assert!(began.elapsed() < Duration::from_secs(20), "never: {what}");
        }
    }

    #[test]
    fn a_guest_and_this_computer_speak_with_nothing_between_and_go_back_to_the_line() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let there = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        there.set_read_timeout(Some(Duration::from_millis(2))).unwrap();
        let mut page = WebSocket::from_raw_socket(there, Role::Client, None);
        let mut ws = WebSocket::from_raw_socket(Stream::Tcp(door.accept().unwrap().0), Role::Server, None);
        let mut line = Line::new(&mut ws);
        let mut told = move || match page.read() {
            Ok(Message::Text(t)) => Some(serde_json::from_str::<serde_json::Value>(&t).unwrap()),
            _ => None,
        };

        let ip = goes_out().0.expect("a network");
        let socket = UdpSocket::bind((ip, 0)).unwrap();
        let at = socket.local_addr().unwrap();
        let mut rtc = Rtc::new(Instant::now());
        rtc.add_local_candidate(Candidate::host(at, "udp").unwrap());
        let mut asks = rtc.sdp_api();
        let channel = asks.add_channel("moe".into());
        let (offer, pending) = asks.apply().unwrap();
        let mut guest = Guest { rtc, socket, at, parts: vec![], came: vec![] };

        // What is no offer changes nothing.
        line.offered(Some("v=0".into()));
        until("it gives that one up", || line.heard().is_ok() && line.direct.is_none());
        assert!(!line.fell() && told().is_none());

        line.offered(Some(offer.to_sdp_string()));
        let mut answer = None;
        until("an answer", || {
            line.heard().unwrap();
            answer = told();
            answer.is_some()
        });
        let answer = str0m::change::SdpAnswer::from_sdp_string(answer.unwrap()["direct"].as_str().unwrap()).unwrap();
        guest.rtc.sdp_api().accept_answer(pending, answer).unwrap();
        until("it is open", || {
            guest.turn();
            line.heard().unwrap();
            told().is_some_and(|t| t["direct"] == true)
        });
        assert!(line.is_direct() && line.has_room());

        // As large as a page is, and in the order it was said.
        let large: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
        line.send(Message::binary(large.clone())).unwrap();
        line.send(Message::text("depois")).unwrap();
        assert!(!line.has_room());
        until("all of it came", || {
            guest.turn();
            guest.came.len() == 2
        });
        assert!(guest.came == [(false, large), (true, b"depois".to_vec())] && line.has_room());

        line.theirs();
        assert!(guest.rtc.channel(channel).unwrap().write(false, b"\"Here\"").unwrap());
        until("their word", || {
            guest.turn();
            line.heard().unwrap().as_deref() == Some("\"Here\"")
        });

        guest.rtc.direct_api().close_data_channel(channel);
        until("it fell", || {
            guest.turn();
            line.heard().unwrap();
            told().is_some_and(|t| t["direct"] == false)
        });
        assert!(line.fell() && !line.fell() && !line.is_direct());
        line.send(Message::text(r#"{"by":"the line"}"#)).unwrap();
        until("the line carries again", || told().is_some_and(|t| t["by"] == "the line"));
    }
}
