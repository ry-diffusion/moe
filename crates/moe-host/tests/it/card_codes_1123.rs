//! Card #1123: a tool of the sessions MCP takes a card in any of the four written forms, refuses another project's code, and answers with the
//! code. Through the path of a real call: `mcp_prepare`, then `serve_prepared`.

use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp::number_cards;
use moe_host::mcp_serve::serve_prepared;
use serde_json::{Value, json};

fn card(project: &str, title: &str) -> i64 {
    moe_host::store::with("test: card", |db| db.add_card(&moe_db::NewCard { project: project.into(), title: title.into(), ..Default::default() })).unwrap()
}

fn call(h: &HostHandle, tool: &'static str, args: Value) -> Result<String, String> {
    let a = args.clone();
    let prep = h.test_call("prepare", move |host| host.mcp_prepare(tool, &a, Some("codes-1"), None)).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), tool.into(), args, prep)).expect("the tool is served").text
}

#[test]
fn a_tool_takes_the_four_forms_and_refuses_the_code_of_another_project() {
    let (a, b) = (card("/tmp/1123/zed", "one"), card("/tmp/1123/lanterna", "two"));
    let mut host = Host::new();
    let sid = host.insert_session(moe_acp::AgentKind::Claude, "/tmp/1123/zed".into(), None, None, moe_core::Level::Off, "default");
    let s = host.session_mut(sid).unwrap();
    (s.key, s.role) = ("codes-1".into(), "coordinator".into());
    let actor = HostActor::start(host);
    let h = actor.handle();

    for form in [json!(a), json!(format!("{a}")), json!(format!("#{a}")), json!(format!("ZED-{a}")), json!(format!("zed-{a}"))] {
        let said = call(&h, "board_decide", json!({"card": form, "text": "use X"}));
        assert_eq!(said, Ok(format!("decision logged on card ZED-{a}")), "{form}");
        let list: Value = serde_json::from_str(&call(&h, "board_list", json!({"card": form})).unwrap()).unwrap();
        assert_eq!((&list["cards"][0]["card"], &list["cards"][0]["code"]), (&json!(a), &json!(format!("ZED-{a}"))), "{form}");
    }
    let wrong = call(&h, "board_decide", json!({"card": format!("ZED-{b}"), "text": "x"})).unwrap_err();
    assert!(wrong.contains(&format!("ZED-{b}")) && wrong.contains(&format!("LAN-{b}")), "{wrong}");
    moe_host::store::flush();
    assert!(moe_host::store::read("test: events", move |db| db.events(b)).unwrap().iter().all(|e| e.kind != "decision"), "nothing was written on the other card");
    let said = moe_host::store::read("test: events", move |db| db.events(a)).unwrap();
    assert!(said.iter().filter(|e| e.kind == "decision").all(|e| e.who == "orchestrator"), "each says who took it");
    assert!(call(&h, "board_move", json!({"card": "ZED", "lane": "building"})).unwrap_err().contains("is not a card"));
}

#[test]
fn every_argument_that_names_cards_is_a_number_after_it() {
    let a = card("/tmp/1123/zed", "one");
    let code = moe_host::store::code_of(a);
    let mut args = json!({"card": code, "bundle": format!("#{a}"), "cards": [code, a], "add": [format!("{a}")], "remove": [], "depends_on": [code.to_lowercase()], "title": code});
    number_cards(&mut args).unwrap();
    assert_eq!(args, json!({"card": a, "bundle": a, "cards": [a, a], "add": [a], "remove": [], "depends_on": [a], "title": code}));
    assert!(number_cards(&mut json!({"depends_on": [a, "nope"]})).is_err());
}
