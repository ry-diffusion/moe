//! The bytes on the wire (ADR 0063, which amends ADR 0049 section 3): every WebSocket frame is binary and starts with one kind byte.
//!
//! * [`KIND_MESSAGE`] (`0x01`): the rest is `MessagePack` with named fields (`rmp-serde`, maps and not arrays): a [`crate::HelloFrame`],
//!   a [`crate::WelcomeFrame`], a [`crate::CommandFrame`] or an [`crate::Envelope`]. Which one is fixed by the direction and the
//!   order (hello first, then welcome, then commands up and envelopes down).
//! * [`KIND_STREAM`] (`0x02`): raw bytes of a stream (terminal output, a forwarded port, a blob), with a short header, never base64:
//!   `stream: u32 BE`, `seq: u32 BE`, then the payload to the end of the frame. See [`StreamFrame`].
//!
//! The serde types are the same ones the in-process client uses and the golden JSON fixtures describe; only the encoding differs.
//! Decoding is as lenient as the JSON path: unknown fields are ignored, an event `type` this version does not know is
//! [`Event::Unknown`] and a `result` of an unknown `kind` carries [`Reply::Unknown`]. No `serde_json::Value` is involved.

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};

use crate::{Command, CommandFrame, Envelope, ErrorCode, Event, HelloFrame, ProtoError, ProtoVersion, Reply, RequestId, WelcomeFrame};

/// First byte of a control or event frame.
pub const KIND_MESSAGE: u8 = 0x01;
/// First byte of a stream frame.
pub const KIND_STREAM: u8 = 0x02;
/// Bytes before a stream's payload: the kind, the stream id and the sequence number.
pub const STREAM_HEADER: usize = 9;

/// Why bytes are not a frame of this protocol.
#[derive(Debug, PartialEq, Eq)]
pub enum WireError {
    /// No bytes at all.
    Empty,
    /// The first byte is neither [`KIND_MESSAGE`] nor [`KIND_STREAM`].
    UnknownKind(u8),
    /// A stream frame shorter than its header.
    ShortStream,
    /// A message frame where a stream frame was expected, or the other way round.
    WrongKind { want: u8, got: u8 },
    /// The `MessagePack` did not decode as the expected type.
    Decode(String),
    Encode(String),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::Empty => write!(f, "empty frame"),
            WireError::UnknownKind(k) => write!(f, "unknown frame kind byte {k:#04x}"),
            WireError::ShortStream => write!(f, "stream frame shorter than its {STREAM_HEADER}-byte header"),
            WireError::WrongKind { want, got } => write!(f, "frame kind {got:#04x} where {want:#04x} was expected"),
            WireError::Decode(e) => write!(f, "decode: {e}"),
            WireError::Encode(e) => write!(f, "encode: {e}"),
        }
    }
}

impl std::error::Error for WireError {}

/// A stream's bytes: raw, with the id of the stream and a per-stream sequence number so a receiver can order and detect loss.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamFrame {
    pub stream: u32,
    pub seq: u32,
    pub data: Vec<u8>,
}

/// A parsed frame, borrowing the bytes of a message.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame<'a> {
    /// The `MessagePack` after the kind byte.
    Message(&'a [u8]),
    Stream(StreamFrame),
}

impl<'a> Frame<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, WireError> {
        match bytes.first() {
            None => Err(WireError::Empty),
            Some(&KIND_MESSAGE) => Ok(Frame::Message(&bytes[1..])),
            Some(&KIND_STREAM) => StreamFrame::decode(bytes).map(Frame::Stream),
            Some(&k) => Err(WireError::UnknownKind(k)),
        }
    }
}

impl StreamFrame {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(STREAM_HEADER + self.data.len());
        out.push(KIND_STREAM);
        out.extend_from_slice(&self.stream.to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&self.data);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        match bytes.first() {
            None => return Err(WireError::Empty),
            Some(&KIND_STREAM) => {}
            Some(&got) => return Err(WireError::WrongKind { want: KIND_STREAM, got }),
        }
        let header = bytes.get(..STREAM_HEADER).ok_or(WireError::ShortStream)?;
        let word = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
        Ok(Self { stream: word(1), seq: word(5), data: bytes[STREAM_HEADER..].to_vec() })
    }
}

/// `value` as a message frame: the kind byte and `MessagePack` with named fields.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, WireError> {
    let mut out = vec![KIND_MESSAGE];
    value.serialize(&mut rmp_serde::Serializer::new(&mut out).with_struct_map()).map_err(|e| WireError::Encode(e.to_string()))?;
    Ok(out)
}

/// The `MessagePack` of a message frame, with the kind byte checked and removed.
fn body(bytes: &[u8]) -> Result<&[u8], WireError> {
    match Frame::parse(bytes)? {
        Frame::Message(b) => Ok(b),
        Frame::Stream(_) => Err(WireError::WrongKind { want: KIND_MESSAGE, got: KIND_STREAM }),
    }
}

/// Strict decoding of a message frame (handshake frames, and anything whose shape has no lenient rule).
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, WireError> {
    rmp_serde::from_slice(body(bytes)?).map_err(|e| WireError::Decode(e.to_string()))
}

/// What is read before the whole frame, to be lenient about what is not known yet.
#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    v: Option<ProtoVersion>,
    #[serde(default)]
    seq: Option<u64>,
    #[serde(default)]
    ts: Option<u64>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct ResultProbe {
    data: ResultData,
}

#[derive(Deserialize)]
struct ResultData {
    id: RequestId,
    #[serde(default)]
    kind: Option<String>,
}

/// An [`Envelope`] with the strict `Event` underneath: what a known `type` decodes through.
#[derive(Deserialize)]
struct StrictEnvelope {
    v: ProtoVersion,
    seq: u64,
    ts: u64,
    #[serde(flatten)]
    event: Event,
}

impl Envelope {
    /// The wire form of this envelope (a message frame).
    pub fn to_wire(&self) -> Result<Vec<u8>, WireError> {
        encode(self)
    }

    /// Decodes a message frame holding an envelope, leniently: an unknown `type` is [`Event::Unknown`] (its `v`, `seq` and `ts` are
    /// kept), a `result` of an unknown `kind` is `Reply::Unknown`; a known `type` with a bad `data` is an error.
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        let b = body(bytes)?;
        let bad = |e: rmp_serde::decode::Error| WireError::Decode(e.to_string());
        let probe: Probe = rmp_serde::from_slice(b).map_err(bad)?;
        let (Some(v), Some(seq), Some(ts)) = (probe.v, probe.seq, probe.ts) else {
            return Err(WireError::Decode("an envelope needs v, seq and ts".into()));
        };
        let known = probe.kind.as_deref().is_some_and(|k| Event::KINDS.contains(&k));
        if !known {
            return Ok(Envelope { v, seq, ts, event: Event::Unknown });
        }
        if probe.kind.as_deref() == Some("result") {
            let r: ResultProbe = rmp_serde::from_slice(b).map_err(bad)?;
            if !r.data.kind.as_deref().is_some_and(|k| Reply::KINDS.contains(&k)) {
                return Ok(Envelope { v, seq, ts, event: Event::Reply { id: r.data.id, reply: Reply::Unknown } });
            }
        }
        let e: StrictEnvelope = rmp_serde::from_slice(b).map_err(bad)?;
        Ok(Envelope { v: e.v, seq: e.seq, ts: e.ts, event: e.event })
    }
}

#[derive(Deserialize)]
struct CommandProbe {
    #[serde(default)]
    id: Option<RequestId>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

impl CommandFrame {
    pub fn to_wire(&self) -> Result<Vec<u8>, WireError> {
        encode(self)
    }

    /// Decodes a message frame holding a command. The refusal carries the id when it could be read, so the client can match it: an
    /// unknown `type` is `unknown_command`, anything else wrong is `bad_request`.
    pub fn from_wire(bytes: &[u8]) -> Result<Self, (Option<RequestId>, ProtoError)> {
        let b = body(bytes).map_err(|e| (None, ProtoError::new(ErrorCode::BadRequest, e.to_string())))?;
        rmp_serde::from_slice::<CommandFrame>(b).map_err(|e| {
            let probe: Option<CommandProbe> = rmp_serde::from_slice(b).ok();
            let id = probe.as_ref().and_then(|p| p.id);
            match probe.and_then(|p| p.kind) {
                Some(k) if !Command::KINDS.contains(&k.as_str()) => (id, ProtoError::new(ErrorCode::UnknownCommand, format!("unknown command {k:?}"))),
                _ => (id, ProtoError::new(ErrorCode::BadRequest, format!("malformed command: {e}"))),
            }
        })
    }
}

impl HelloFrame {
    pub fn to_wire(&self) -> Result<Vec<u8>, WireError> {
        encode(self)
    }
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        decode(bytes)
    }
}

impl WelcomeFrame {
    pub fn to_wire(&self) -> Result<Vec<u8>, WireError> {
        encode(self)
    }
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        decode(bytes)
    }
}

/// Which frame a message holds, from the keys of its map.
#[derive(Deserialize)]
struct Shape {
    #[serde(default)]
    hello: Option<IgnoredAny>,
    #[serde(default)]
    welcome: Option<IgnoredAny>,
    #[serde(default)]
    seq: Option<IgnoredAny>,
    #[serde(default)]
    id: Option<IgnoredAny>,
}

/// A readable form of any frame, for debugging (`moe-daemon proto dump <file>`): the `Debug` of the decoded value, never JSON.
pub fn dump(bytes: &[u8]) -> Result<String, WireError> {
    let b = match Frame::parse(bytes)? {
        Frame::Stream(s) => return Ok(format!("{s:#?}")),
        Frame::Message(b) => b,
    };
    let shape: Shape = rmp_serde::from_slice(b).map_err(|e| WireError::Decode(e.to_string()))?;
    Ok(if shape.hello.is_some() {
        format!("{:#?}", HelloFrame::from_wire(bytes)?)
    } else if shape.welcome.is_some() {
        format!("{:#?}", WelcomeFrame::from_wire(bytes)?)
    } else if shape.seq.is_some() {
        format!("{:#?}", Envelope::from_wire(bytes)?)
    } else if shape.id.is_some() {
        format!("{:#?}", CommandFrame::from_wire(bytes).map_err(|(_, e)| WireError::Decode(e.to_string()))?)
    } else {
        return Err(WireError::Decode("not a hello, welcome, command or envelope".into()));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_frame_round_trips_with_raw_bytes() {
        let f = StreamFrame { stream: 7, seq: 3, data: vec![0, 255, 10, 13] };
        let bytes = f.encode();
        assert_eq!(&bytes[..STREAM_HEADER], &[2, 0, 0, 0, 7, 0, 0, 0, 3]);
        assert_eq!(&bytes[STREAM_HEADER..], &[0, 255, 10, 13], "the payload is the bytes themselves, not an encoding of them");
        assert_eq!(Frame::parse(&bytes), Ok(Frame::Stream(f)));
    }

    #[test]
    fn bad_frames_are_typed_errors() {
        assert_eq!(Frame::parse(&[]), Err(WireError::Empty));
        assert_eq!(Frame::parse(&[9, 1]), Err(WireError::UnknownKind(9)));
        assert_eq!(Frame::parse(&[2, 0, 0]), Err(WireError::ShortStream));
        assert!(matches!(HelloFrame::from_wire(&StreamFrame { stream: 1, seq: 1, data: vec![] }.encode()), Err(WireError::WrongKind { .. })));
    }
}
