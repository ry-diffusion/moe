//! Golden bytes for protocol v1 on the wire (ADR 0063): one `.msgpack` fixture per JSON fixture of `tests/golden/v1/`, plus a `.debug`
//! snapshot, the `Debug` of the decoded value, so a reviewer reads what the bytes mean without a tool.
//!
//! The JSON fixtures stay the contract of the serde shape; these files lock the encoding of the same values (named fields, the kind
//! byte). After an intended change, regenerate with `MOE_PROTO_BLESS=1 cargo test -p moe-proto --test it golden_msgpack::`.
//! Fixtures are public: no hostnames, company names or real paths.

use std::fs;
use std::path::PathBuf;

use moe_proto::wire::{self, Frame, StreamFrame};
use moe_proto::*;
use serde_json::json;

fn json_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/v1")
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/v1-msgpack")
}

fn bless() -> bool {
    std::env::var_os("MOE_PROTO_BLESS").is_some()
}

/// Checks `bytes` against the fixture `name`, its decoded `Debug` against the snapshot, and that `dump` reads it.
fn check(name: &str, bytes: &[u8], debug: &str) {
    fs::create_dir_all(dir()).unwrap();
    let (bin, snap) = (dir().join(format!("{name}.msgpack")), dir().join(format!("{name}.debug")));
    if bless() {
        // Only what changed: to write over all of them again takes the disk a minute.
        for (file, new) in [(&bin, bytes), (&snap, format!("{debug}\n").as_bytes())] {
            if !fs::read(file).is_ok_and(|old| old == new) {
                fs::write(file, new).unwrap();
            }
        }
    }
    let want = fs::read(&bin).unwrap_or_else(|e| panic!("missing fixture {}: {e} (run with MOE_PROTO_BLESS=1)", bin.display()));
    assert_eq!(bytes, want, "wire bytes of {name} changed: review the fixture diff, bump the protocol if it is breaking");
    let snapshot = fs::read_to_string(&snap).unwrap_or_else(|e| panic!("missing snapshot {}: {e}", snap.display()));
    assert_eq!(format!("{debug}\n"), snapshot, "decoded value of {name} changed");
    assert_eq!(wire::dump(&want).unwrap(), debug, "`dump` of {name} differs from the Debug snapshot");
}

/// The JSON fixtures that are values of a type, by name. Forward-compatibility inputs (`event_unknown_*`, `event_result_untyped`) have no
/// typed value to encode; they get hand-built `MessagePack` below.
fn json_fixtures() -> Vec<(String, serde_json::Value)> {
    let mut out: Vec<_> = fs::read_dir(json_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap()))
        .filter(|(n, _)| !n.starts_with("event_unknown_") && n != "event_result_untyped" && n != "error_codes")
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn every_json_fixture_has_msgpack_bytes_that_decode_back() {
    let mut seen = 0;
    for (name, json) in json_fixtures() {
        let (bytes, debug) = if name.starts_with("command_") {
            let v: CommandFrame = serde_json::from_value(json).unwrap();
            let back = CommandFrame::from_wire(&v.to_wire().unwrap()).unwrap();
            assert_eq!(back, v, "{name} does not decode back");
            (v.to_wire().unwrap(), format!("{v:#?}"))
        } else if name.starts_with("event_") || name.starts_with("reply_") {
            let v: Envelope = serde_json::from_value(json).unwrap();
            assert_eq!(Envelope::from_wire(&v.to_wire().unwrap()).unwrap(), v, "{name} does not decode back");
            (v.to_wire().unwrap(), format!("{v:#?}"))
        } else if name.starts_with("hello") {
            let v: HelloFrame = serde_json::from_value(json).unwrap();
            assert_eq!(HelloFrame::from_wire(&v.to_wire().unwrap()).unwrap(), v);
            (v.to_wire().unwrap(), format!("{v:#?}"))
        } else if name == "welcome" {
            let v: WelcomeFrame = serde_json::from_value(json).unwrap();
            assert_eq!(WelcomeFrame::from_wire(&v.to_wire().unwrap()).unwrap(), v);
            (v.to_wire().unwrap(), format!("{v:#?}"))
        } else {
            panic!("fixture {name} has no wire type: add it to this test");
        };
        check(&name, &bytes, &debug);
        seen += 1;
    }
    assert!(seen > 60, "the fixtures were not found ({seen})");
}

#[test]
fn every_message_is_named_fields_never_positional() {
    // A map header (0x80..=0x8f, 0xde, 0xdf) right after the kind byte, and the field names are in the bytes.
    let bytes = CommandFrame { v: PROTOCOL, id: RequestId(1), command: Command::Ping }.to_wire().unwrap();
    assert_eq!(bytes[0], wire::KIND_MESSAGE);
    assert!(matches!(bytes[1], 0x80..=0x8f | 0xde | 0xdf), "a message is a MessagePack map, got {:#04x}", bytes[1]);
    assert!(bytes.windows(2).any(|w| w == b"id") && bytes.windows(4).any(|w| w == b"type"));
}

fn named(v: serde_json::Value) -> Vec<u8> {
    let mut out = vec![wire::KIND_MESSAGE];
    out.extend(rmp_serde::to_vec_named(&v).unwrap());
    out
}

/// What a newer daemon could send, built by hand: the client survives it (the `MessagePack` twin of `a_client_survives_a_newer_daemon`).
#[test]
fn a_client_survives_a_newer_daemon() {
    let e = Envelope::from_wire(&named(json!({"v":1,"seq":43,"ts":5,"type":"from_the_future","data":{"x":[1,2]},"extra":true}))).unwrap();
    assert_eq!((e.seq, e.event), (43, Event::Unknown));
    let e = Envelope::from_wire(&named(json!({"v":1,"seq":1,"ts":1,"type":"result","data":{"id":"c-2","kind":"from_the_future","data":{"x":1}}}))).unwrap();
    assert_eq!(e.event, Event::Reply { id: RequestId(2), reply: Reply::Unknown });
    let e = Envelope::from_wire(&named(json!({"v":1,"seq":2,"ts":1,"type":"error","data":{"id":"c-2","code":"from_the_future","message":"m"}}))).unwrap();
    assert!(matches!(e.event, Event::Error { error: ProtoError { code: ErrorCode::Unknown, .. }, .. }));
    // A known type with a bad body is an error, not Unknown.
    assert!(Envelope::from_wire(&named(json!({"v":1,"seq":2,"ts":1,"type":"board_version","data":{"version":"x"}}))).is_err());
}

#[test]
fn a_daemon_survives_a_newer_client() {
    let c = CommandFrame::from_wire(&named(json!({"v":1,"id":"c-9","type":"cancel","data":{"session_id":"a","future":1},"extra":true}))).unwrap();
    assert_eq!(c.command, Command::Cancel { session_id: "a".into() });
    let (id, e) = CommandFrame::from_wire(&named(json!({"v":1,"id":"c-9","type":"teleport","data":{}}))).unwrap_err();
    assert_eq!((id, e.code), (Some(RequestId(9)), ErrorCode::UnknownCommand));
    let (id, e) = CommandFrame::from_wire(&named(json!({"v":1,"id":"c-10","type":"cancel","data":{"nope":1}}))).unwrap_err();
    assert_eq!((id, e.code), (Some(RequestId(10)), ErrorCode::BadRequest));
}

#[test]
fn the_stream_frame_has_a_fixture_and_a_dump() {
    let f = StreamFrame { stream: 7, seq: 3, data: vec![0, 255, 10, 13, 27, b'[', b'3', b'1', b'm'] };
    check("stream_frame", &f.encode(), &format!("{f:#?}"));
    assert_eq!(Frame::parse(&f.encode()), Ok(Frame::Stream(f)));
}

/// The wire is v1: frozen, so every later change is additive (card #488).
#[test]
fn the_envelope_and_handshake_version_is_frozen_at_1() {
    assert_eq!(PROTOCOL, ProtoVersion(1));
    let hello = HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Desktop, resume_from: Some(9) } };
    assert!(wire::dump(&hello.to_wire().unwrap()).unwrap().contains("ProtoVersion("));
    assert_eq!(HelloFrame::from_wire(&hello.to_wire().unwrap()).unwrap().hello.protocol, ProtoVersion(1));
}
