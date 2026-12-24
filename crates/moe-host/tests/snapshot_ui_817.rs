//! Card #817: `snapshot_ui` mode `window` draws the open window's state (screen, size, scale, theme), only when the user asked, and the
//! tool is not a remote command. The renderer is a stand-in script that records its command line.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::{Value, json};

fn snapshot(h: &HostHandle, args: Value) -> Result<String, String> {
    let a = args.clone();
    let prep = h.test_call("prepare", move |host| host.mcp_prepare("snapshot_ui", &a, Some("snap-key"), None)).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), "snapshot_ui".into(), args, prep)).expect("snapshot_ui is served").text
}

#[cfg(unix)]
#[test]
fn window_mode_draws_the_published_state_only_when_the_user_asked() {
    use std::os::unix::fs::PermissionsExt as _;
    let wt = std::env::temp_dir().join(format!("moe-snap817-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wt);
    std::fs::create_dir_all(wt.join("target/debug")).unwrap();
    let state = wt.join("state.json");
    // SAFETY: nextest runs each test in its own process, and nothing else in it reads the environment concurrently.
    #[allow(unsafe_code)]
    unsafe {
        std::env::remove_var("MOE_SNAPSHOT_BIN");
        std::env::set_var(moe_host::window_state::PATH_ENV, &state);
    }
    let mut host = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, wt.clone(), Level::Off);
    s.key = "snap-key".into();
    s.role = "worker".into();
    host.sessions.push(s);
    let actor = HostActor::start(host);
    let h = actor.handle();

    let bin = wt.join("target/debug/moe-snapshot");
    let log = wt.join("args.txt");
    std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" > '{}'\nfor a; do last=$a; done\nmkdir -p \"$(dirname \"$last\")\"\nprintf '\\211PNG' > \"$last\"\n", log.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Without the user's ask nothing is read or run.
    assert!(snapshot(&h, json!({"mode": "window"})).unwrap_err().contains("user_asked"));
    assert!(!log.exists());
    // Asked, but no window published its state.
    assert!(snapshot(&h, json!({"mode": "window", "user_asked": true})).unwrap_err().contains("no Moe window"));
    // A state whose process is gone is not used (pid 0 is never a live window).
    std::fs::write(&state, r#"{"pid":0,"screen":"board","size":"1000x700","scale":1,"theme":"dark"}"#).unwrap();
    assert!(snapshot(&h, json!({"mode": "window", "user_asked": true})).is_err());
    assert!(!log.exists());

    // The window of a live process (this one): its screen, size and theme reach the renderer, whatever the call says about them.
    moe_host::window_state::publish(&moe_snapshot::scene::Spec { screen: moe_snapshot::scene::Screen::Board, width: 1111, height: 777, scale: 1, theme: moe_snapshot::scene::Theme::Dark, tab: moe_snapshot::scene::Tab::Chat });
    let said = snapshot(&h, json!({"mode": "window", "user_asked": true, "screen": "chat", "theme": "light"})).unwrap();
    let v: Value = serde_json::from_str(&said).unwrap();
    assert_eq!((v["mode"].as_str(), v["screen"].as_str(), v["theme"].as_str(), v["width"].as_u64()), (Some("window"), Some("board"), Some("dark"), Some(1111)));
    let path = std::path::PathBuf::from(v["path"].as_str().unwrap());
    assert!(path.starts_with(std::env::temp_dir().join("moe-snapshots")) && !path.starts_with(&wt));
    assert!(std::fs::read_to_string(&log).unwrap().starts_with("--screen board --size 1111x777 --scale 1 --theme dark --tab chat --out "));

    // The window closing removes its file.
    moe_host::window_state::clear();
    assert!(!state.exists());
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_dir_all(&wt);
}

/// ADR 0064 and 0077: a paired device's commands are `moe_proto::Command`; the picture tool is not one of them, and the daemon's remote
/// listener (`net`, `web`) never reaches the sessions MCP's handler.
#[test]
fn the_picture_tool_is_not_reachable_from_the_remote_listener() {
    assert!(!moe_proto::Command::KINDS.iter().any(|k| *k == "snapshot_ui" || k.contains("window")), "{:?}", moe_proto::Command::KINDS);
    let daemon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../moe-daemon/src");
    for f in ["net.rs", "web.rs", "streams.rs", "remote.rs", "browser.rs"] {
        let src = std::fs::read_to_string(daemon.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        assert!(!src.contains("mcp_serve") && !src.contains("snapshot_ui"), "{f} must not reach the sessions MCP");
    }
}
