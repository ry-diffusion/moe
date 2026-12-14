//! The client's half of the stream multiplexer (ADR 0049 section 6, ADR 0078): credit-based flow control per stream, with no I/O, so the
//! native client, a test and a wasm client drive the same code over whatever socket they have.
//!
//! The daemon's half is `moe_daemon::streams`. A stream carries bytes in [`StreamFrame`]s (ADR 0063). Each direction has its own credit:
//!
//! * **Daemon to client.** The daemon may send a stream's payload only while it holds credit. The client grants a [`DEFAULT_CREDIT_WINDOW`]
//!   when the stream opens and grants more as the application *reads* what arrived, never as it arrives: an application that stops
//!   reading stops the stream, with at most one window buffered, and no other stream and no command or event is held up by it.
//! * **Client to daemon.** [`StreamOpened::window`](crate::StreamOpened) is the first credit; the daemon sends [`Event::StreamCredit`] as
//!   its backend consumes what was sent. [`ClientMux::write`] queues bytes and [`ClientMux::take_out`] releases them as credit allows.
//!
//! Use: send the `OpenStream` command, and on its reply call [`ClientMux::opened`]; feed every stream frame to [`ClientMux::on_frame`] and
//! every event to [`ClientMux::on_event`]; call [`ClientMux::take_out`] after each of those and after each `read` or `write`, and put
//! what it returns on the socket.

use std::collections::{BTreeMap, VecDeque};

use crate::wire::StreamFrame;
use crate::{Command, Event};

/// The credit each side gives the other when a stream opens, in payload bytes. Also the most a stream holds buffered in either direction.
pub const DEFAULT_CREDIT_WINDOW: u32 = 64 * 1024;
/// The most payload bytes one stream frame carries (well under the 1 MiB frame cap, so one stream's frame never delays the others by much).
pub const MAX_STREAM_CHUNK: usize = 16 * 1024;
/// Credit never grows past this, so a peer cannot overflow the counter by granting forever.
const MAX_CREDIT: u64 = 16 * 1024 * 1024;

/// The stream kind of a remote terminal (card #608): raw bytes in, raw bytes out, and the control scope (ADR 0078).
pub const TERM_KIND: &str = "term";
/// A terminal's columns and rows are at least this and at most [`MAX_TERM_DIM`]; the daemon refuses a resize outside it.
pub const MIN_TERM_DIM: u16 = 1;
pub const MAX_TERM_DIM: u16 = 1000;

/// The `OpenStream` command that opens a remote terminal (`port` is not used by this kind).
pub fn term_open() -> Command {
    Command::OpenStream { port: 0, kind: Some(TERM_KIND.into()) }
}

/// The name a terminal stream goes by in `TermResize` (whose `tab` is a string): `stream:<id>`.
pub fn term_tab(stream: u32) -> String {
    format!("stream:{stream}")
}

/// The stream id a `TermResize` tab names, or `None` for a tab of the Host's own (a local terminal).
pub fn term_stream_of(tab: &str) -> Option<u32> {
    tab.strip_prefix("stream:")?.parse().ok()
}

/// What the caller puts on the socket.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// A stream frame (binary frame, kind `0x02`).
    Frame(StreamFrame),
    /// A command to send as a message frame, with an id of the caller's choosing.
    Command(Command),
}

/// Why the multiplexer refused something. None of these is fatal to the connection; the stream concerned is closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MuxError {
    /// A frame or an operation for a stream that is not open.
    UnknownStream(u32),
    /// The daemon sent more than the credit it held.
    Overrun(u32),
    /// A frame whose sequence number is not the next one.
    OutOfOrder { stream: u32, want: u32, got: u32 },
    /// A terminal size outside [`MIN_TERM_DIM`]..=[`MAX_TERM_DIM`].
    BadSize { cols: u16, rows: u16 },
}

impl std::fmt::Display for MuxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MuxError::UnknownStream(s) => write!(f, "stream {s} is not open"),
            MuxError::Overrun(s) => write!(f, "stream {s}: the peer sent more than its credit"),
            MuxError::OutOfOrder { stream, want, got } => write!(f, "stream {stream}: frame {got} where {want} was expected"),
            MuxError::BadSize { cols, rows } => write!(f, "a terminal of {cols}x{rows} is outside {MIN_TERM_DIM}..={MAX_TERM_DIM}"),
        }
    }
}

impl std::error::Error for MuxError {}

#[derive(Default)]
struct Stream {
    /// Received and not yet read by the application.
    rx: VecDeque<u8>,
    /// What the daemon may still send: granted and not yet used.
    rx_credit: u64,
    /// Read by the application and not yet granted back.
    ungranted: u64,
    next_rx_seq: u32,
    /// Written by the application and not yet sent.
    tx: VecDeque<u8>,
    /// What the client may still send.
    tx_credit: u64,
    next_tx_seq: u32,
    /// The daemon closed it (the bytes already received can still be read).
    closed: bool,
}

/// The state of every open stream of one connection.
pub struct ClientMux {
    window: u32,
    streams: BTreeMap<u32, Stream>,
    /// Why the daemon closed the streams it did, newest last (the last [`MAX_ENDED`]).
    ended: VecDeque<(u32, Option<String>)>,
    out: Vec<Out>,
}

/// How many closed streams' reasons are remembered.
const MAX_ENDED: usize = 256;

impl Default for ClientMux {
    fn default() -> Self {
        Self::new(DEFAULT_CREDIT_WINDOW)
    }
}

impl ClientMux {
    /// `window` is the credit granted to the daemon at open and the most an application may have queued to write.
    pub fn new(window: u32) -> Self {
        Self { window: window.max(1), streams: BTreeMap::new(), ended: VecDeque::new(), out: Vec::new() }
    }

    /// The daemon opened `stream` (the reply to `OpenStream`): `daemon_window` is what it lets the client send at once. The client's
    /// first grant is queued for [`Self::take_out`].
    pub fn opened(&mut self, stream: u32, daemon_window: Option<u32>) {
        let s = Stream { rx_credit: u64::from(self.window), tx_credit: u64::from(daemon_window.unwrap_or(0)), ..Stream::default() };
        self.streams.insert(stream, s);
        self.out.push(Out::Command(Command::StreamCredit { stream, bytes: self.window }));
    }

    /// Whether `stream` is open here (not closed by either side).
    pub fn is_open(&self, stream: u32) -> bool {
        self.streams.get(&stream).is_some_and(|s| !s.closed)
    }

    /// `Some(reason)` when the daemon closed `stream` (the reason may be absent); `None` while it is open or if this side closed it.
    pub fn closed_reason(&self, stream: u32) -> Option<Option<&str>> {
        self.ended.iter().rev().find(|(id, _)| *id == stream).map(|(_, r)| r.as_deref())
    }

    /// Bytes received and not yet read.
    pub fn readable(&self, stream: u32) -> usize {
        self.streams.get(&stream).map_or(0, |s| s.rx.len())
    }

    /// A stream frame from the daemon. On an error the stream is closed (and the command to close it queued); an unknown stream is
    /// only reported.
    pub fn on_frame(&mut self, f: StreamFrame) -> Result<(), MuxError> {
        let Some(s) = self.streams.get_mut(&f.stream).filter(|s| !s.closed) else { return Err(MuxError::UnknownStream(f.stream)) };
        let fault = if f.seq != s.next_rx_seq {
            Some(MuxError::OutOfOrder { stream: f.stream, want: s.next_rx_seq, got: f.seq })
        } else if f.data.len() as u64 > s.rx_credit {
            Some(MuxError::Overrun(f.stream))
        } else {
            None
        };
        if let Some(e) = fault {
            self.close(f.stream);
            return Err(e);
        }
        s.next_rx_seq = s.next_rx_seq.wrapping_add(1);
        s.rx_credit -= f.data.len() as u64;
        s.rx.extend(f.data);
        Ok(())
    }

    /// An event of the connection; only the stream ones matter here and the rest are ignored.
    pub fn on_event(&mut self, e: &Event) {
        match e {
            Event::StreamCredit { stream, bytes } => {
                if let Some(s) = self.streams.get_mut(stream) {
                    s.tx_credit = (s.tx_credit + u64::from(*bytes)).min(MAX_CREDIT);
                }
            }
            Event::StreamClosed { stream, reason } => {
                if let Some(s) = self.streams.get_mut(stream) {
                    s.closed = true;
                    s.tx.clear();
                    if s.rx.is_empty() {
                        self.streams.remove(stream);
                    }
                    if self.ended.len() >= MAX_ENDED {
                        self.ended.pop_front();
                    }
                    self.ended.push_back((*stream, reason.clone()));
                }
            }
            _ => {}
        }
    }

    /// Up to `max` bytes the daemon sent, oldest first. Reading is what grants the daemon more credit.
    pub fn read(&mut self, stream: u32, max: usize) -> Vec<u8> {
        let Some(s) = self.streams.get_mut(&stream) else { return Vec::new() };
        let n = max.min(s.rx.len());
        let data: Vec<u8> = s.rx.drain(..n).collect();
        s.ungranted += n as u64;
        // Granting in halves keeps the commands few: one per half window read, not one per read.
        if !s.closed && s.ungranted >= u64::from(self.window / 2).max(1) {
            let bytes = u32::try_from(s.ungranted).unwrap_or(u32::MAX);
            s.rx_credit += s.ungranted;
            s.ungranted = 0;
            self.out.push(Out::Command(Command::StreamCredit { stream, bytes }));
        }
        if s.closed && s.rx.is_empty() {
            self.streams.remove(&stream);
        }
        data
    }

    /// Queues bytes to send, up to one window per stream; returns how many were taken (0 means wait: the daemon's credit has not come
    /// back). The bytes leave through [`Self::take_out`] as credit allows.
    pub fn write(&mut self, stream: u32, data: &[u8]) -> Result<usize, MuxError> {
        let window = self.window as usize;
        let s = self.streams.get_mut(&stream).filter(|s| !s.closed).ok_or(MuxError::UnknownStream(stream))?;
        let n = data.len().min(window.saturating_sub(s.tx.len()));
        s.tx.extend(&data[..n]);
        Ok(n)
    }

    /// Queues a `TermResize` for the terminal `stream`; refused here when the size is outside the range the daemon accepts.
    pub fn resize_term(&mut self, stream: u32, cols: u16, rows: u16) -> Result<(), MuxError> {
        if !self.is_open(stream) {
            return Err(MuxError::UnknownStream(stream));
        }
        let ok = (MIN_TERM_DIM..=MAX_TERM_DIM).contains(&cols) && (MIN_TERM_DIM..=MAX_TERM_DIM).contains(&rows);
        if !ok {
            return Err(MuxError::BadSize { cols, rows });
        }
        self.out.push(Out::Command(Command::TermResize { tab: term_tab(stream), cols, rows }));
        Ok(())
    }

    /// Closes `stream` from this side: forgets it and queues `CloseStream`.
    pub fn close(&mut self, stream: u32) {
        if self.streams.remove(&stream).is_some() {
            self.out.push(Out::Command(Command::CloseStream { stream }));
        }
    }

    /// The connection ended: every stream is gone.
    pub fn close_all(&mut self) {
        self.streams.clear();
        self.out.clear();
    }

    /// What to put on the socket now: queued commands, then each stream's frames as far as its credit goes. A stream with no credit
    /// contributes nothing and holds nobody else back.
    pub fn take_out(&mut self) -> Vec<Out> {
        for (&stream, s) in &mut self.streams {
            while !s.closed && s.tx_credit > 0 && !s.tx.is_empty() {
                let n = s.tx.len().min(MAX_STREAM_CHUNK).min(usize::try_from(s.tx_credit).unwrap_or(usize::MAX));
                let data: Vec<u8> = s.tx.drain(..n).collect();
                s.tx_credit -= n as u64;
                self.out.push(Out::Frame(StreamFrame { stream, seq: s.next_tx_seq, data }));
                s.next_tx_seq = s.next_tx_seq.wrapping_add(1);
            }
        }
        std::mem::take(&mut self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(stream: u32, seq: u32, n: usize) -> StreamFrame {
        StreamFrame { stream, seq, data: vec![7; n] }
    }

    #[test]
    fn open_grants_a_window_and_a_frame_past_the_credit_closes_the_stream() {
        let mut m = ClientMux::new(100);
        m.opened(1, Some(50));
        assert_eq!(m.take_out(), vec![Out::Command(Command::StreamCredit { stream: 1, bytes: 100 })]);
        m.on_frame(frame(1, 0, 100)).unwrap();
        assert_eq!(m.on_frame(frame(1, 1, 1)), Err(MuxError::Overrun(1)), "past the credit");
        assert!(!m.is_open(1), "an overrun closes the stream");
        assert_eq!(m.take_out(), vec![Out::Command(Command::CloseStream { stream: 1 })]);
    }

    #[test]
    fn an_application_that_does_not_read_is_not_granted_more() {
        let mut m = ClientMux::new(100);
        m.opened(1, None);
        m.take_out();
        m.on_frame(frame(1, 0, 100)).unwrap();
        assert_eq!(m.readable(1), 100);
        assert!(m.take_out().is_empty(), "no read, no credit");
        assert_eq!(m.read(1, 40).len(), 40);
        assert!(m.take_out().is_empty(), "less than half a window read");
        assert_eq!(m.read(1, 20).len(), 20);
        assert_eq!(m.take_out(), vec![Out::Command(Command::StreamCredit { stream: 1, bytes: 60 })]);
    }

    #[test]
    fn writes_wait_for_credit_and_split_into_chunks_with_a_sequence() {
        let mut m = ClientMux::new(10 * MAX_STREAM_CHUNK as u32);
        m.opened(3, Some(0));
        m.take_out();
        assert_eq!(m.write(3, &vec![1; MAX_STREAM_CHUNK + 5]).unwrap(), MAX_STREAM_CHUNK + 5);
        assert!(m.take_out().is_empty(), "no credit yet");
        m.on_event(&Event::StreamCredit { stream: 3, bytes: MAX_STREAM_CHUNK as u32 + 2 });
        let out = m.take_out();
        let lens: Vec<_> = out.iter().map(|o| if let Out::Frame(f) = o { (f.seq, f.data.len()) } else { (u32::MAX, 0) }).collect();
        assert_eq!(lens, vec![(0, MAX_STREAM_CHUNK), (1, 2)]);
        m.on_event(&Event::StreamCredit { stream: 3, bytes: 3 });
        assert!(matches!(m.take_out().as_slice(), [Out::Frame(f)] if f.seq == 2 && f.data.len() == 3));
    }

    #[test]
    fn a_closed_stream_can_still_be_read_then_goes() {
        let mut m = ClientMux::new(100);
        m.opened(1, None);
        m.on_frame(frame(1, 0, 10)).unwrap();
        m.on_event(&Event::StreamClosed { stream: 1, reason: Some("done".into()) });
        assert!(!m.is_open(1));
        assert_eq!(m.closed_reason(1), Some(Some("done")));
        assert_eq!(m.read(1, 100).len(), 10);
        assert_eq!(m.readable(1), 0, "read to the end, the stream is forgotten");
        assert_eq!(m.on_frame(frame(1, 1, 1)), Err(MuxError::UnknownStream(1)));
    }
}
