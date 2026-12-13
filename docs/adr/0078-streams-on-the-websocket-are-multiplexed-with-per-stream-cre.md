# Streams on the WebSocket are multiplexed with per-stream credit, a per-device cap and a scope per stream kind (amends ADR 0049 section 6 and ADR 0063)

Status: accepted
Date: 2026-12-13
Card: #606

## Context

ADR 0049 section 6 says terminals, port forwards and other byte streams are multiplexed over the one authenticated WebSocket with credit-based flow control, and ADR 0063 gives stream frames (kind 0x02: stream u32, seq u32, raw payload). Neither says how a stream is opened, how credit travels, what bounds the number of streams, or which scope a stream needs. Card #606 (D3) builds the multiplexer before terminals (#608) and forwards (#607), which will be stream kinds on top of it. The connection is one TCP socket served by one thread per connection, so a slow consumer of one stream must not hold back the other streams or the Command/Event channel.

## Decision

1. Opening: OpenStream { port, kind? } (kind absent = a forwarded port) is answered by Reply::StreamOpened { stream, window }, with ids the daemon picks per connection from 1. CloseStream { stream } closes; the daemon closes with Event::StreamClosed { stream, reason }.
2. Credit is per stream and per direction, in payload bytes. The daemon sends a stream's bytes only while it holds credit the client granted with the StreamCredit command; the client grants DEFAULT_CREDIT_WINDOW (64 KiB) at open and more as the application reads, not as bytes arrive. The client sends only within StreamOpened.window and the Event::StreamCredit the daemon sends as its backend consumes input. StreamCredit has no success reply (an error replies). A frame carries at most MAX_STREAM_CHUNK (16 KiB). A stream whose peer overruns its credit, sends a frame out of sequence or too large is closed; a frame for an id that is not open is refused and counted, and the connection closes after a few of them.
3. The cap is MAX_STREAMS_PER_DEVICE (16) open streams across all connections of a device; the excess is refused with ErrorCode::Busy.
4. Each stream kind names the scope it needs (the terminal and forwards: control; a kind without a port: its own). OpenStream is checked against the kind's scope at open, and every later frame, credit and close is checked against the device's current scope: a stream whose kind needs more than the device has is closed. OpenStream, frames and credits go through the same token, rate limit (a separate, larger bucket for frames and credits) and audit as commands. A revoked device's connection closes at once and every stream with it.
5. The frame decoder is unchanged; everything above is additive (new commands, one event, optional fields). The test kinds (echo, echo-control, firehose) exist only in test builds (feature test-streams); a build without a kind refuses OpenStream with not_available.
6. The client half is sans I/O in moe_proto::mux (ClientMux), so the native client, tests and wasm share it.

## Options considered

Credit as a stream-frame flag (rejected: changes the frame decoder, which must stay as is). A window per connection (rejected: one slow stream would stall all). Per-stream OS threads in the daemon (rejected: the cap and credit already bound the work and one thread per connection is the existing model). Acknowledging every StreamCredit (rejected: it doubles the control traffic and fills the resume ring).

## Consequences

Easier: terminals and forwards are only a stream kind each, with scope, cap, rate limit, audit and revoke already in place; a slow reader costs one window of buffer. Harder: the connection thread polls streams every tick (1 ms while data flows, 20 ms idle) until the hub has a wake-up; a stuck socket is cut by a write timeout. Next: #607 and #608 register kinds; #604 uses ClientMux.
