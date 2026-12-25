//! The session and board commands mirror the sessions MCP tools (ADR 0049, "Reuse, not
//! reinvention"): one handler serves both transports, so their names and argument shapes must
//! not drift. These tests compare the protocol with `moe_mcp::tools()` and with `session_json`.

use std::collections::BTreeSet;

use moe_proto::*;
use serde_json::Value;

fn tool(name: &str) -> Value {
    moe_mcp::tools().as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("MCP tool {name} is gone: update moe-proto")).clone()
}

fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object().map_or_default(|o| o.keys().cloned().collect())
}

fn strings(v: &Value) -> BTreeSet<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

/// `data` of a command with every optional field set.
fn data(c: &Command) -> Value {
    serde_json::to_value(c).unwrap()["data"].clone()
}

fn s(x: &str) -> String {
    x.to_string()
}

/// (command, the MCP tool it mirrors, fields that exist only on the wire).
fn mirrored() -> Vec<(Command, &'static str, &'static [&'static str])> {
    vec![
        (Command::ListSessions { all: Some(true), status: Some(SessionStatus::Idle), project: Some(s("p")), session_id: Some(s("k")) }, "list_sessions", &[]),
        (Command::GetSession { session_id: s("k"), since_item: Some(0) }, "get_session", &["since_item"]),
        (
            Command::Send { session_id: s("k"), message: s("m"), priority: Some(Delivery::Next), images: vec![ImageRef { mime: s("image/png"), sha256: s("h") }], files: vec![], uploads: vec![] },
            "send_message",
            &["images", "files"],
        ),
        (Command::Stop { session_id: s("k"), end: Some(true), reason: Some(s("r")), lane: Some(Lane::NeedsYou) }, "stop_session", &[]),
        (Command::BoardSnapshot { project: Some(s("p")), card: Some(1), lanes: vec![Lane::Done], all: Some(true) }, "board_list", &[]),
        (Command::GetCard { card: 1, project: Some(s("p")) }, "board_list", &[]),
        // A remote caller has no lease, so `epoch` is deliberately not on the wire.
        (Command::MoveCard { card: 1, lane: Lane::Done, note: Some(s("n")), depends_on: Some(vec![2]), project: Some(s("p")) }, "board_move", &[]),
        (Command::DecideCard { card: 1, text: s("t"), project: Some(s("p")) }, "board_decide", &[]),
    ]
}

#[test]
fn arguments_are_the_mcp_arguments() {
    for (command, name, wire_only) in mirrored() {
        let t = tool(name);
        let props = keys(&t["inputSchema"]["properties"]);
        let required = strings(&t["inputSchema"]["required"].as_array().map_or(Value::Array(vec![]), |_| t["inputSchema"]["required"].clone()));
        let ours = keys(&data(&command));
        let extra: BTreeSet<String> = ours.iter().filter(|k| !props.contains(*k) && !wire_only.contains(&k.as_str())).cloned().collect();
        assert!(extra.is_empty(), "{} has fields {extra:?} that MCP tool {name} does not take (add them to wire_only if intended)", command.kind());
        let missing: BTreeSet<_> = required.difference(&ours).collect();
        assert!(missing.is_empty(), "{} lacks the required MCP arguments {missing:?} of {name}", command.kind());
    }
}

#[test]
fn the_mcp_arguments_we_leave_out_are_deliberate() {
    // Every property of a mirrored tool is on the command, except the ones listed here with the reason.
    // `model` and `agent` (card #745, ADR 0106) are the orchestrator's: a remote caller moves cards, it does not pick a worker's model.
    // `queue_position` is the start queue (card #737): on the wire it is a separate command, not a field of the move.
    let skipped: &[(&str, &[&str])] = &[("board_move", &["epoch", "model", "agent", "queue_position"]), ("board_list", &[])];
    for (command, name, _) in mirrored() {
        let props = keys(&tool(name)["inputSchema"]["properties"]);
        let ours = keys(&data(&command));
        let allowed: BTreeSet<&str> = skipped.iter().filter(|(n, _)| *n == name).flat_map(|(_, f)| f.iter().copied()).collect();
        // GetCard is `board_list` narrowed to one card: it only carries `card` and `project`.
        if matches!(command, Command::GetCard { .. }) {
            continue;
        }
        let left_out: BTreeSet<_> = props.iter().filter(|p| !ours.contains(*p) && !allowed.contains(p.as_str())).collect();
        assert!(left_out.is_empty(), "MCP tool {name} gained {left_out:?}: add to {} or to the skipped list", command.kind());
    }
}

#[test]
fn delivery_is_the_mcp_priority() {
    let mcp = strings(&tool("send_message")["inputSchema"]["properties"]["priority"]["enum"]);
    let ours: BTreeSet<String> = Delivery::ALL.iter().map(|d| serde_json::to_value(d).unwrap().as_str().unwrap().to_string()).collect();
    assert_eq!(ours, mcp);
    assert_eq!(serde_json::to_value(Delivery::default()).unwrap(), "next", "MCP's default priority is next");
}

#[test]
fn lanes_are_the_mcp_lanes() {
    let ours: BTreeSet<String> = Lane::ALL.iter().map(|d| serde_json::to_value(d).unwrap().as_str().unwrap().to_string()).collect();
    assert_eq!(ours, strings(&tool("board_move")["inputSchema"]["properties"]["lane"]["enum"]));
    assert_eq!(ours, strings(&tool("board_list")["inputSchema"]["properties"]["lanes"]["items"]["enum"]));
}

#[test]
fn statuses_are_the_mcp_statuses() {
    let ours: BTreeSet<String> = SessionStatus::ALL.iter().map(|d| serde_json::to_value(d).unwrap().as_str().unwrap().to_string()).collect();
    assert_eq!(ours, strings(&tool("list_sessions")["inputSchema"]["properties"]["status"]["enum"]));
}

/// Since card #345 the host builds `session_json` from [`SessionInfo`] itself (`session_info`), so the
/// two cannot drift in shape. This keeps that true: the app's `session_info` must set every field of
/// `SessionInfo` by name, and `session_json` must serialize it rather than build its own object.
#[test]
fn session_info_is_session_json() {
    let src = include_str!("../../../moe-host/src/mcp.rs");
    let info_at = src.find("fn session_info").expect("session_info moved: update this test");
    let info_body = &src[info_at..src[info_at..].find("\n    }\n").map_or(src.len(), |e| info_at + e)];
    let info = serde_json::to_value(SessionInfo {
        session_id: s("k"),
        title: s("t"),
        agent: s("claude"),
        cwd: s("/w"),
        status: SessionStatus::Idle,
        parent: None,
        plan: vec![],
        last_message: None,
        turns: 0,
        tokens: 0,
        place: None,
    })
    .unwrap();
    for field in keys(&info) {
        assert!(info_body.contains(&format!("{field}:")), "session_info no longer sets `{field}`: SessionInfo is out of sync");
    }
    let json_at = src.find("fn session_json").expect("session_json moved: update this test");
    let json_body = &src[json_at..src[json_at..].find("\n    }\n").map_or(src.len(), |e| json_at + e)];
    assert!(json_body.contains("session_info"), "session_json must serialize SessionInfo, not build its own object");
}
