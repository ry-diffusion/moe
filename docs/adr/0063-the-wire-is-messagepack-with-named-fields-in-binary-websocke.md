# The wire is MessagePack with named fields in binary WebSocket frames, and streams carry raw bytes (amends ADR 0049 section 3)

Status: accepted
Date: 2026-12-12
Supersedes: ADR 0000
Card: #488

## Context

ADR 0049 section 3 describes the protocol as an envelope `{v, seq, ts, type, data}` of JSON. Card #488 puts it on the network (WebSocket `/v1` in `moe-daemon`), and the orchestrator decided (card #488 log, 2026-12-11, after the gRPC question) that JSON is not what travels: terminal output, port forwarding and blobs would be base64 inside JSON (+33% and a decode on both sides), and a negotiated encoding would be a second protocol to keep in step. The protocol types are plain serde types in `moe-proto` (no I/O, builds for wasm32, no `serde_json::Value` since ADR 0058), so the encoding is a choice of serde format. Requirements: self-describing (a client reads a frame of a newer daemon and ignores what it does not know), additive changes stay compatible within v1 (new optional fields, new event kinds), pure serde with no code generation and no second type system, and wasm-safe on both ends.

## Decision

1. Every WebSocket frame is binary. Text frames are a protocol error (`bad_request`, the connection closes). There is no encoding negotiation and no JSON on the wire.
2. A frame starts with one kind byte. `0x01` is a message: the rest is MessagePack with named fields (maps, never positional arrays; `rmp-serde` with `with_struct_map`) holding, by direction and order, a `HelloFrame`, a `WelcomeFrame`, a `CommandFrame` or an `Envelope` (`{v, seq, ts, type, data}`, the same serde types as before). `0x02` is a stream frame: `stream: u32 BE`, `seq: u32 BE`, then the raw payload to the end of the frame. Terminal output, forwarded ports and blobs use stream frames and are never base64.
3. Decoding is lenient exactly as the JSON rules were: unknown fields are ignored, an event `type` this version does not know is `Event::Unknown` (its `v`, `seq` and `ts` kept), a `result` of an unknown `kind` carries `Reply::Unknown`, an unknown command `type` is answered `unknown_command` with the client's id. A known `type` with a bad body is an error. Implemented in `moe_proto::wire` with serde probes, not with a `Value`.
4. The handshake is the first message: `Hello {protocol, client, resume_from}`. The daemon answers `Welcome {protocol_min, protocol_max, head_seq}`; a protocol outside its range gets an `error` envelope with `unsupported_protocol` and a close frame (policy violation, reason `unsupported_protocol`). The envelope and handshake version is frozen at `v = 1`: later changes are additive.
5. `seq` is one counter per daemon run (replies and errors take a place in it). The hub keeps a ring of the latest events for `resume_from`; a client whose point is older than the ring, or ahead of this run, gets `Resync {head_seq}` and refetches snapshots. A new `error` code, `not_available`, is the typed answer for a command the daemon knows but does not serve yet (additive in v1: an older client reads it as `unknown`).
6. The JSON golden fixtures under `tests/golden/v1/` stay as they are: they describe the serde shape. `tests/golden/v1-msgpack/` adds, for each, the bytes and a `Debug` snapshot of the decoded value. `moe-daemon proto dump <file>` prints any frame as `Debug` text for debugging; the daemon serves no JSON.

## Options considered

- postcard: compact, but positional and not self-describing: a new optional field or a new event kind breaks an older reader, which is the opposite of the additive rule. Discarded.
- bincode: same problem as postcard (positional, schema in the code), and its serde support is a poor fit for `flatten` and tagged enums that the envelope uses. Discarded.
- protobuf (prost/tonic, gRPC): a second type system next to `moe-proto`, code generation, and gRPC in the browser needs gRPC-Web and a proxy and loses bidirectional streaming. Discarded.
- CBOR: self-describing and a fine fit; equal to MessagePack for this purpose. MessagePack won on the smaller, older and more widely deployed Rust implementation (`rmp-serde`, pure Rust, no `std` I/O requirement) and on its browser support; CBOR stays a possible later swap because both are serde formats behind `moe_proto::wire`.
- JSON with base64 streams, or a negotiated encoding (the first decision on the card): 33% overhead on every byte stream, and two encodings to test and keep in step. Discarded by the orchestrator.

## Consequences

Easier: one encoding to reason about; streams cost their own length plus nine bytes; fixtures are real bytes, so a change to the wire shows in review; a client in the browser (wasm) uses the same crate. Harder: a frame is not readable in a browser's network tab or with `wscat`; `moe-daemon proto dump` is the replacement. The network server of card #488 is a client of the same in-process hub as the desktop, so there is one handler; it exists only in test builds (feature `test-listener`) until authentication (card #489) lands, bound to 127.0.0.1 in code. New dependencies: `rmp-serde` (and `rmp`) in `moe-proto`, `tungstenite` (with `sha1`, `data-encoding`) behind the daemon's test feature. Next: card #489 (auth) and the async server of the authenticated phase, which replaces the 20 ms poll of the first server with a wake-up; terminals and port forwarding (#540/#541) become stream frames.
