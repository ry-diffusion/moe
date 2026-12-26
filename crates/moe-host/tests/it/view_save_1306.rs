//! MOE-1306: `view_save` on the Host. It takes pictures of the session's folder into the item and refuses the rest.

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::{Value, json};

fn start(cwd: &std::path::Path, role: &str) -> (HostActor, HostHandle) {
    let mut host = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, cwd.to_path_buf(), Level::Off);
    s.key = "view-key".into();
    s.role = role.into();
    host.sessions.push(s);
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h)
}

fn save(h: &HostHandle, token: &str, args: Value) -> Result<String, String> {
    let (a, key) = (args.clone(), token.to_string());
    let prep = h.test_call("prepare", move |host| host.mcp_prepare("view_save", &a, Some(&key), None)).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), "view_save".into(), args, prep)).expect("view_save is served").text
}

fn items(h: &HostHandle) -> Vec<Item> {
    h.test_read("items", |host| host.session(1).unwrap().t.items.to_vec()).unwrap()
}

#[test]
fn view_save_puts_a_view_in_the_chat_and_refuses_who_it_cannot_prove() {
    let root = std::env::temp_dir().join(format!("moe-view1306-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.png"), b"png").unwrap();
    let call = json!({"title": "Login", "steps": [{"label": "open", "picture": "a.png", "ok": true}, {"label": "type"}]});

    let (_actor, h) = start(&root, "worker");
    assert_eq!(save(&h, "view-key", call.clone()).unwrap(), "View saved and shown in the chat: 2 steps.");
    let e = save(&h, "view-key", json!({"title": "t", "steps": [{"label": "l", "picture": "/etc/hosts"}]})).unwrap_err();
    assert!(e.starts_with("step 1:") && e.contains("outside the session's folder"), "{e}");
    assert!(save(&h, "nobody", call.clone()).is_err());
    let got = items(&h);
    let [Item::View { title, by, at, steps }] = got.as_slice() else { panic!("one View: {got:?}") };
    assert_eq!((title.as_str(), by.as_str(), steps.len()), ("Login", "Claude Code", 2));
    assert!(*at > 0);
    assert_eq!(steps[0].picture.as_ref().map(|p| p.mime.as_str()), Some("image/png"));

    let (_bot, h) = start(&root, "bot");
    assert!(save(&h, "view-key", call).unwrap_err().contains("cannot record a View"));
    assert!(items(&h).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
