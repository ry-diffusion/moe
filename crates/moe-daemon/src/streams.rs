//! The daemon's half of the stream multiplexer (ADR 0049 section 6, ADR 0078, card #606).
//!
//! A connection owns a [`Mux`]. A stream is a [`Backend`] (what the bytes are: a terminal, a forwarded port, in tests an echo) plus its
//! credit in each direction. Nothing here touches a socket: [`crate::net`] feeds the frames, commands and the clock tick in and writes
//! what comes out, so every rule below is a unit test.
//!
//! * **Credit.** The daemon sends a stream's bytes only while the client has granted credit; the client sends only within the window the
//!   daemon granted, and the daemon grants more as its backend *consumes*. A client that stops reading stops that stream alone: its
//!   output waits in the backend, bounded by the window, and every other stream and the command channel go on.
//! * **Scope.** Each kind names the scope it needs ([`Kinds::need`]). It is checked at open and again by [`Mux::enforce`] and on every
//!   frame, credit and close: a stream whose kind needs more than the device has now is closed.
//! * **Cap.** [`MAX_STREAMS_PER_DEVICE`] open streams per device across all its connections ([`Registry`]); the excess is `busy`.
//! * **Bounds.** A frame over [`MAX_STREAM_CHUNK`] or over the credit, or out of sequence, closes its stream; a frame for an id that is
//!   not open is refused and counted ([`Mux::strays`]), so a buggy client cannot make the daemon do work per frame for nothing.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use moe_engine::wire::VIEW_KIND;
use moe_proto::exec::{EXEC_KIND, EXEC_ON, EXEC_WINDOW};
use moe_proto::wire::StreamFrame;
use moe_proto::{ErrorCode, Event, ProtoError, StreamOpened};

pub use moe_proto::mux::{DEFAULT_CREDIT_WINDOW, MAX_STREAM_CHUNK, TERM_KIND};

use crate::policy::Scope;
use crate::views::{Viewing, Views};

/// Open streams per device, across all its connections (ADR 0049 section 6: a cap on concurrent streams per device).
pub const MAX_STREAMS_PER_DEVICE: usize = 16;
/// Chunks one stream may send in one [`Mux::pump`], so a stream with much to say does not starve the others of the tick.
pub const PUMP_CHUNKS: usize = 4;
/// Frames for streams that are not open that a connection may send before it is closed.
pub const MAX_STRAY_FRAMES: u32 = 16;

/// What a stream's bytes are. Called from the connection's thread only, never blocking.
pub trait Backend: Send {
    /// Bytes from the client.
    fn write(&mut self, data: &[u8]);
    /// Up to `max` bytes for the client, or why there are none.
    fn read(&mut self, max: usize) -> Read;
    /// How many of the bytes written have now been dealt with (the client may send that many more).
    fn consumed(&mut self) -> usize;
    /// Whether the device may control, as it is before each [`Self::write`]: for a kind that needs only `read` to open and takes
    /// input that needs more (a view).
    fn may_control(&mut self, may: bool) {
        let _ = may;
    }
    /// Resizes the terminal behind the stream (kinds that are not a terminal refuse).
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), ProtoError> {
        let _ = (cols, rows);
        Err(ProtoError::new(ErrorCode::BadRequest, "this stream is not a terminal"))
    }
}

/// What a backend has for the client.
pub enum Read {
    Data(Vec<u8>),
    /// Nothing now.
    Idle,
    /// The stream ended (with a reason, if any); nothing is left to read.
    Done(Option<String>),
}

/// The stream kinds a daemon serves and what each needs.
pub trait Kinds: Send + Sync {
    /// The scope a kind of stream needs, or `None` when the kind is not served here.
    fn need(&self, kind: &str) -> Option<Scope>;
    /// Starts one (`port` is the one the client named, for kinds that have one).
    fn open(&self, kind: &str, port: u16) -> Result<Box<dyn Backend>, ProtoError>;
    /// Like [`Self::open`], for kinds that start in one of the Host's project folders (`roots`): the terminal (#608).
    fn open_in(&self, kind: &str, port: u16, roots: &[PathBuf]) -> Result<Box<dyn Backend>, ProtoError> {
        let _ = roots;
        self.open(kind, port)
    }
}

/// The project folders of the Host, read when a stream opens.
pub type Roots = Arc<dyn Fn() -> Vec<PathBuf> + Send + Sync>;

/// The kinds of a normal build: the terminal (#608; forwards, #607, register here too). Test builds add the test kinds.
#[derive(Default)]
pub struct Builtin;

impl Kinds for Builtin {
    fn need(&self, kind: &str) -> Option<Scope> {
        if kind == TERM_KIND || (cfg!(unix) && kind == EXEC_KIND) {
            return Some(Scope::Control);
        }
        #[cfg(any(test, feature = "test-streams"))]
        return test_kinds::need(kind);
        #[cfg(not(any(test, feature = "test-streams")))]
        None
    }

    fn open(&self, kind: &str, port: u16) -> Result<Box<dyn Backend>, ProtoError> {
        let _ = port;
        #[cfg(any(test, feature = "test-streams"))]
        if let Some(b) = test_kinds::open(kind) {
            return Ok(b);
        }
        Err(ProtoError::new(ErrorCode::NotAvailable, format!("stream kind {kind:?} is not served by this daemon")))
    }

    fn open_in(&self, kind: &str, port: u16, roots: &[PathBuf]) -> Result<Box<dyn Backend>, ProtoError> {
        if kind == TERM_KIND {
            return crate::term_stream::open(roots);
        }
        #[cfg(unix)]
        if kind == EXEC_KIND {
            return Ok(Box::new(crate::exec_stream::Exec::default()));
        }
        self.open(kind, port)
    }
}

/// What a server needs to serve streams.
#[derive(Clone)]
pub struct StreamsConfig {
    pub kinds: Arc<dyn Kinds>,
    pub max_per_device: usize,
    /// The credit granted to the client at open and replenished as the backend consumes.
    pub window: u32,
    /// Forwarded ports (kind absent): off unless the daemon was started with `--forward-ports` (card #607).
    pub ports: Arc<crate::ports::Ports>,
}

impl Default for StreamsConfig {
    fn default() -> Self {
        Self { kinds: Arc::new(Builtin), max_per_device: MAX_STREAMS_PER_DEVICE, window: DEFAULT_CREDIT_WINDOW, ports: crate::ports::Ports::off() }
    }
}

/// Open streams per device, shared by the connections of a server.
#[derive(Default)]
pub struct Registry {
    open: Mutex<HashMap<String, usize>>,
}

impl Registry {
    fn acquire(self: &Arc<Self>, device: &str, cap: usize) -> Option<Permit> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let n = open.entry(device.to_string()).or_default();
        if *n >= cap {
            return None;
        }
        *n += 1;
        Some(Permit { registry: self.clone(), device: device.to_string() })
    }

    /// How many streams `device` has open right now.
    pub fn open_for(&self, device: &str) -> usize {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).get(device).copied().unwrap_or(0)
    }
}

/// One open stream's place under the cap; dropping it frees the place.
struct Permit {
    registry: Arc<Registry>,
    device: String,
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut open = self.registry.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = open.get_mut(&self.device) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                open.remove(&self.device);
            }
        }
    }
}

/// Why a frame or a credit was not accepted.
#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    /// No such open stream (counted in [`Mux::strays`]).
    Unknown(u32),
    /// The stream broke a rule and was closed.
    Closed { stream: u32, reason: &'static str },
}

struct Open {
    kind: String,
    need: Scope,
    backend: Box<dyn Backend>,
    /// What the client may still send: granted and not yet used.
    in_left: u64,
    /// Consumed by the backend and not yet granted back.
    to_grant: u64,
    next_in_seq: u32,
    /// What the daemon may still send: the client's grants not yet used.
    out_credit: u64,
    next_out_seq: u32,
    /// The credit its client has when it is all given back.
    window: u32,
    _permit: Permit,
}

/// What one tick produced for the connection to write.
#[derive(Default)]
pub struct Pumped {
    /// Stream frames to send as binary frames.
    pub frames: Vec<StreamFrame>,
    /// `StreamCredit` and `StreamClosed` events, to queue for this client.
    pub events: Vec<Event>,
    /// A stream sent something and may have more: come back soon.
    pub busy: bool,
    /// The kinds of the streams that ended on their own this tick (for the audit).
    pub ended: Vec<String>,
}

/// The streams of one connection.
pub struct Mux {
    device: String,
    cfg: StreamsConfig,
    registry: Arc<Registry>,
    streams: BTreeMap<u32, Open>,
    next_id: u32,
    strays: u32,
    roots: Option<Roots>,
    views: Option<Arc<Views>>,
}

/// Why a resize was not done.
#[derive(Debug, PartialEq, Eq)]
pub enum ResizeError {
    Fault(Fault),
    Refused(ProtoError),
}

impl Mux {
    pub fn new(device: &str, cfg: StreamsConfig, registry: Arc<Registry>) -> Self {
        Self { device: device.to_string(), cfg, registry, streams: BTreeMap::new(), next_id: 1, strays: 0, roots: None, views: None }
    }

    /// The Host's project folders, for the kinds that start in one.
    #[must_use]
    pub fn with_roots(mut self, roots: Option<Roots>) -> Self {
        self.roots = roots;
        self
    }

    /// The views of this Host, for the `view` kind.
    #[must_use]
    pub fn with_views(mut self, views: Option<Arc<Views>>) -> Self {
        self.views = views;
        self
    }

    /// Frames for unknown streams so far; the connection closes past [`MAX_STRAY_FRAMES`].
    pub fn strays(&self) -> u32 {
        self.strays
    }

    pub fn len(&self) -> usize {
        self.streams.len()
    }

    pub fn is_empty(&self) -> bool {
        self.streams.is_empty()
    }

    /// Opens a stream. `kind` absent is a forwarded port: control, and only a port the device was allowed ([`crate::ports::Ports::allow`]).
    /// The refusal is the typed error to answer with.
    pub fn open(&mut self, kind: Option<&str>, port: u16, scope: Scope) -> Result<(StreamOpened, String), ProtoError> {
        let (name, need) = match kind {
            Some(VIEW_KIND) if self.views.is_some() => (VIEW_KIND, Scope::Read),
            Some(kind) => {
                let need = self.cfg.kinds.need(kind).ok_or_else(|| ProtoError::new(ErrorCode::NotAvailable, format!("stream kind {kind:?} is not served by this daemon")))?;
                (kind, need)
            }
            None => ("port", Scope::Control),
        };
        if need == Scope::Control && scope != Scope::Control {
            return Err(ProtoError::new(ErrorCode::Forbidden, format!("a {name} stream needs the control scope; this device is read-only")));
        }
        if kind.is_none() && !self.cfg.ports.is_allowed(&self.device, port) {
            return Err(ProtoError::new(ErrorCode::Forbidden, format!("port {port} is not allowed for this device; allow it first (forward_port)")));
        }
        let permit = self
            .registry
            .acquire(&self.device, self.cfg.max_per_device)
            .ok_or_else(|| ProtoError::new(ErrorCode::Busy, format!("this device already has {} streams open", self.cfg.max_per_device)))?;
        let backend: Box<dyn Backend> = match kind {
            Some(VIEW_KIND) if self.views.is_some() => {
                let looking = self.views.as_ref().and_then(|v| v.look(port));
                let looking = looking.ok_or_else(|| ProtoError::new(ErrorCode::NotFound, "there is no such view"))?;
                Box::new(Viewing::new(looking))
            }
            Some(kind) => {
                let roots = self.roots.as_ref().map_or_else(Vec::new, |r| r());
                self.cfg.kinds.open_in(kind, port, &roots)?
            }
            None => self.cfg.ports.open(&self.device, port)?,
        };
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let far = name == EXEC_KIND || name.starts_with(EXEC_ON);
        let window = if far { EXEC_WINDOW } else { self.cfg.window };
        self.streams.insert(
            id,
            Open { kind: name.to_string(), need, backend, in_left: u64::from(window), to_grant: 0, next_in_seq: 0, out_credit: 0, next_out_seq: 0, window, _permit: permit },
        );
        Ok((StreamOpened { stream: id, window: Some(window) }, name.to_string()))
    }

    /// The client closed `stream`. `false` when it was not open.
    pub fn close(&mut self, stream: u32) -> bool {
        self.streams.remove(&stream).is_some()
    }

    /// Closes every stream (the connection is ending, or its device was revoked): their backends are dropped now.
    pub fn close_all(&mut self) {
        self.streams.clear();
    }

    /// Resizes the terminal `stream` (the size is range-checked by the backend, so a bad one is refused and the stream goes on).
    pub fn resize(&mut self, scope: Scope, stream: u32, cols: u16, rows: u16) -> Result<(), ResizeError> {
        self.allowed(stream, scope).map_err(ResizeError::Fault)?;
        let Some(s) = self.streams.get_mut(&stream) else { return Err(ResizeError::Fault(self.stray(stream))) };
        s.backend.resize(cols, rows).map_err(ResizeError::Refused)
    }

    /// The fault for a request about a stream that is not open; counts a stray.
    pub fn stray_fault(&mut self, stream: u32) -> Fault {
        self.stray(stream)
    }

    fn stray(&mut self, stream: u32) -> Fault {
        self.strays += 1;
        Fault::Unknown(stream)
    }

    /// Closes `stream` when its kind needs more than `scope` gives now.
    fn allowed(&mut self, stream: u32, scope: Scope) -> Result<(), Fault> {
        let Some(s) = self.streams.get(&stream) else { return Err(self.stray(stream)) };
        if s.need == Scope::Control && scope != Scope::Control {
            self.streams.remove(&stream);
            return Err(Fault::Closed { stream, reason: "forbidden" });
        }
        Ok(())
    }

    /// A stream frame from the client.
    pub fn data(&mut self, scope: Scope, f: StreamFrame) -> Result<(), Fault> {
        self.allowed(f.stream, scope)?;
        let stream = f.stream;
        let Some(s) = self.streams.get_mut(&stream) else { return Err(self.stray(stream)) };
        let fault = if f.seq != s.next_in_seq {
            Some("out_of_order")
        } else if f.data.len() > MAX_STREAM_CHUNK {
            Some("frame_too_large")
        } else if f.data.len() as u64 > s.in_left {
            Some("credit_exceeded")
        } else {
            None
        };
        if let Some(reason) = fault {
            self.streams.remove(&stream);
            return Err(Fault::Closed { stream, reason });
        }
        s.next_in_seq = s.next_in_seq.wrapping_add(1);
        s.in_left -= f.data.len() as u64;
        s.backend.may_control(scope == Scope::Control);
        s.backend.write(&f.data);
        Ok(())
    }

    /// The client grants `bytes` more for `stream`.
    pub fn credit(&mut self, scope: Scope, stream: u32, bytes: u32) -> Result<(), Fault> {
        self.allowed(stream, scope)?;
        let Some(s) = self.streams.get_mut(&stream) else { return Err(self.stray(stream)) };
        s.out_credit = (s.out_credit + u64::from(bytes)).min(MAX_OUT_CREDIT);
        Ok(())
    }

    /// Closes every stream whose kind needs more than `scope` (the device was downgraded): the events to tell the client.
    pub fn enforce(&mut self, scope: Scope) -> Vec<(Event, String)> {
        let gone: Vec<u32> = self.streams.iter().filter(|(_, s)| s.need == Scope::Control && scope != Scope::Control).map(|(&id, _)| id).collect();
        gone.into_iter()
            .filter_map(|id| self.streams.remove(&id).map(|s| (Event::StreamClosed { stream: id, reason: Some("forbidden".into()) }, s.kind)))
            .collect()
    }

    /// One tick: each stream's output within its credit (at most [`PUMP_CHUNKS`] chunks each), the credit to give back for what its
    /// backend consumed, and the streams that ended. A stream without credit costs nothing and delays no other.
    pub fn pump(&mut self) -> Pumped {
        let mut out = Pumped::default();
        let mut ended = Vec::new();
        for (&id, s) in &mut self.streams {
            for _ in 0..PUMP_CHUNKS {
                if s.out_credit == 0 {
                    break;
                }
                let max = usize::try_from(s.out_credit).unwrap_or(usize::MAX).min(MAX_STREAM_CHUNK);
                match s.backend.read(max) {
                    Read::Data(d) if d.is_empty() => break,
                    Read::Data(mut d) => {
                        d.truncate(max);
                        s.out_credit -= d.len() as u64;
                        out.frames.push(StreamFrame { stream: id, seq: s.next_out_seq, data: d });
                        s.next_out_seq = s.next_out_seq.wrapping_add(1);
                        out.busy = true;
                    }
                    Read::Idle => break,
                    Read::Done(reason) => {
                        ended.push((id, reason));
                        break;
                    }
                }
            }
            let window = u64::from(s.window);
            s.to_grant += s.backend.consumed() as u64;
            // In halves, like the client: one credit event per half window consumed, not one per frame.
            if s.to_grant > 0 && (s.to_grant >= (window / 2).max(1) || s.in_left == 0) {
                let bytes = u32::try_from(s.to_grant).unwrap_or(u32::MAX);
                s.in_left += s.to_grant;
                s.to_grant = 0;
                out.events.push(Event::StreamCredit { stream: id, bytes });
            }
        }
        for (id, reason) in ended {
            if let Some(s) = self.streams.remove(&id) {
                out.ended.push(s.kind);
            }
            out.events.push(Event::StreamClosed { stream: id, reason });
        }
        out
    }
}

/// Credit from the client never grows past this.
const MAX_OUT_CREDIT: u64 = 16 * 1024 * 1024;

/// Kinds that exist only in tests: an echo that needs `read`, one that needs `control`, and a source that never stops.
#[cfg(any(test, feature = "test-streams"))]
mod test_kinds {
    use std::collections::VecDeque;

    use super::{Backend, Read};
    use crate::policy::Scope;

    pub fn need(kind: &str) -> Option<Scope> {
        match kind {
            "echo" | "firehose" => Some(Scope::Read),
            "echo-control" => Some(Scope::Control),
            _ => None,
        }
    }

    pub fn open(kind: &str) -> Option<Box<dyn Backend>> {
        match kind {
            "echo" | "echo-control" => Some(Box::new(Echo::default())),
            "firehose" => Some(Box::new(Firehose { at: 0 })),
            _ => None,
        }
    }

    /// Sends back what it is sent. What it has not yet sent back is not "consumed": a client that does not read holds its own input.
    #[derive(Default)]
    struct Echo {
        held: VecDeque<u8>,
        consumed: usize,
    }

    impl Backend for Echo {
        fn write(&mut self, data: &[u8]) {
            self.held.extend(data);
        }
        fn read(&mut self, max: usize) -> Read {
            let n = max.min(self.held.len());
            if n == 0 {
                return Read::Idle;
            }
            self.consumed += n;
            Read::Data(self.held.drain(..n).collect())
        }
        fn consumed(&mut self) -> usize {
            std::mem::take(&mut self.consumed)
        }
    }

    /// Bytes `0, 1, 2, ...` (mod 256) for as long as the client has credit.
    struct Firehose {
        at: u64,
    }

    impl Backend for Firehose {
        fn write(&mut self, _: &[u8]) {}
        fn read(&mut self, max: usize) -> Read {
            let d: Vec<u8> = (0..max).map(|i| u8::try_from((self.at + i as u64) % 256).unwrap_or(0)).collect();
            self.at += max as u64;
            Read::Data(d)
        }
        fn consumed(&mut self) -> usize {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mux(cap: usize, window: u32) -> (Mux, Arc<Registry>) {
        let reg = Arc::new(Registry::default());
        let cfg = StreamsConfig { max_per_device: cap, window, ..StreamsConfig::default() };
        (Mux::new("dev", cfg, reg.clone()), reg)
    }

    fn frame(stream: u32, seq: u32, n: usize) -> StreamFrame {
        StreamFrame { stream, seq, data: vec![5; n] }
    }

    #[test]
    fn the_cap_refuses_with_busy_and_closing_frees_a_place() {
        let (mut m, reg) = mux(2, 100);
        let a = m.open(Some("echo"), 0, Scope::Read).unwrap().0.stream;
        m.open(Some("echo"), 0, Scope::Read).unwrap();
        assert_eq!(reg.open_for("dev"), 2);
        assert_eq!(m.open(Some("echo"), 0, Scope::Read).unwrap_err().code, ErrorCode::Busy);
        assert!(m.close(a));
        assert!(m.open(Some("echo"), 0, Scope::Read).is_ok());
        drop(m);
        assert_eq!(reg.open_for("dev"), 0, "a connection's streams free their places when it goes");
    }

    #[test]
    fn a_read_device_is_refused_a_control_kind_and_a_downgrade_closes_it() {
        let (mut m, _) = mux(4, 100);
        assert_eq!(m.open(Some("echo-control"), 0, Scope::Read).unwrap_err().code, ErrorCode::Forbidden);
        assert_eq!(m.open(None, 3000, Scope::Read).unwrap_err().code, ErrorCode::Forbidden);
        assert_eq!(m.open(Some("nope"), 0, Scope::Control).unwrap_err().code, ErrorCode::NotAvailable);
        let c = m.open(Some("echo-control"), 0, Scope::Control).unwrap().0.stream;
        let r = m.open(Some("echo"), 0, Scope::Control).unwrap().0.stream;
        // Every frame is checked against the scope as it is now.
        assert_eq!(m.data(Scope::Read, frame(c, 0, 1)), Err(Fault::Closed { stream: c, reason: "forbidden" }));
        assert_eq!(m.len(), 1);
        assert!(m.data(Scope::Read, frame(r, 0, 1)).is_ok(), "a read kind goes on for a read device");
    }

    #[test]
    fn enforce_closes_control_streams_of_a_downgraded_device() {
        let (mut m, _) = mux(4, 100);
        m.open(Some("echo-control"), 0, Scope::Control).unwrap();
        m.open(Some("echo"), 0, Scope::Control).unwrap();
        let gone = m.enforce(Scope::Read);
        assert_eq!(gone.len(), 1);
        assert!(matches!(gone[0].0, Event::StreamClosed { reason: Some(ref r), .. } if r == "forbidden"));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn frames_that_break_a_rule_close_their_stream_and_unknown_ids_are_counted() {
        let (mut m, _) = mux(8, 100);
        let a = m.open(Some("echo"), 0, Scope::Control).unwrap().0.stream;
        assert_eq!(m.data(Scope::Control, frame(a, 1, 1)), Err(Fault::Closed { stream: a, reason: "out_of_order" }));
        let a = m.open(Some("echo"), 0, Scope::Control).unwrap().0.stream;
        assert_eq!(m.data(Scope::Control, frame(a, 0, 101)), Err(Fault::Closed { stream: a, reason: "credit_exceeded" }));
        let (mut m, _) = mux(8, 4 * MAX_STREAM_CHUNK as u32);
        let a = m.open(Some("echo"), 0, Scope::Control).unwrap().0.stream;
        assert_eq!(m.data(Scope::Control, frame(a, 0, MAX_STREAM_CHUNK + 1)), Err(Fault::Closed { stream: a, reason: "frame_too_large" }));
        assert_eq!(m.data(Scope::Control, frame(99, 0, 1)), Err(Fault::Unknown(99)));
        assert_eq!(m.credit(Scope::Control, 99, 1), Err(Fault::Unknown(99)));
        assert_eq!(m.strays(), 2);
    }

    #[test]
    fn output_waits_for_credit_and_a_stream_without_credit_does_not_hold_another() {
        let (mut m, _) = mux(4, 1000);
        let slow = m.open(Some("firehose"), 0, Scope::Read).unwrap().0.stream;
        let fast = m.open(Some("firehose"), 0, Scope::Read).unwrap().0.stream;
        assert!(m.pump().frames.is_empty(), "no credit, nothing sent");
        m.credit(Scope::Read, fast, 300).unwrap();
        m.credit(Scope::Read, slow, 0).unwrap();
        let p = m.pump();
        assert_eq!(p.frames.iter().map(|f| (f.stream, f.data.len())).collect::<Vec<_>>(), vec![(fast, 300)]);
        assert!(m.pump().frames.is_empty(), "the credit is spent");
        m.credit(Scope::Read, fast, 10).unwrap();
        assert_eq!(m.pump().frames[0].seq, 1, "frames of a stream are numbered");
    }

    #[test]
    fn consumed_input_is_granted_back_in_halves() {
        let (mut m, _) = mux(4, 100);
        let a = m.open(Some("echo"), 0, Scope::Read).unwrap().0.stream;
        m.credit(Scope::Read, a, 1000).unwrap();
        m.data(Scope::Read, frame(a, 0, 40)).unwrap();
        let p = m.pump();
        assert_eq!(p.frames[0].data.len(), 40);
        assert!(p.events.is_empty(), "40 of 100 is under half a window");
        m.data(Scope::Read, frame(a, 1, 20)).unwrap();
        let p = m.pump();
        assert!(matches!(p.events.as_slice(), [Event::StreamCredit { bytes: 60, .. }]));
    }
}
