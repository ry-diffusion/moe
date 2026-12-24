//! Card #816: `snapshot_ui` through the sessions MCP's own path (`mcp_prepare` then `serve_prepared`, as the app and the daemon call it).
//! The renderer here is a stand-in script in the calling worker's worktree (`target/debug/moe-snapshot`): it checks the tool finds it there,
//! hands it the scene's command line and answers with the path of the PNG it wrote, in the temp folder. `mode: "window"` is refused without `user_asked` (card #817 has its own test).

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::{Value, json};

fn start(cwd: &std::path::Path) -> (HostActor, HostHandle) {
    let mut host = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, cwd.to_path_buf(), Level::Off);
    s.key = "snap-key".into();
    s.role = "worker".into();
    host.sessions.push(s);
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h)
}

fn snapshot(h: &HostHandle, args: Value) -> Result<String, String> {
    let a = args.clone();
    let prep = h.test_call("prepare", move |host| host.mcp_prepare("snapshot_ui", &a, Some("snap-key"), None)).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), "snapshot_ui".into(), args, prep)).expect("snapshot_ui is served").text
}

#[cfg(unix)]
#[test]
fn snapshot_ui_answers_with_the_png_path_from_the_worktree_renderer() {
    use std::os::unix::fs::PermissionsExt as _;
    // The variable would win over the worktree; this test is about the worktree.
    // SAFETY: nextest runs each test in its own process, and nothing else in it reads the environment concurrently.
    #[allow(unsafe_code)]
    unsafe {
        std::env::remove_var("MOE_SNAPSHOT_BIN");
    }
    let wt = std::env::temp_dir().join(format!("moe-snap816-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wt);
    let (_actor, h) = start(&wt);

    // Nothing built yet: the answer says how to build it, and nothing ran cargo.
    std::fs::create_dir_all(wt.join("target/debug")).unwrap();
    let e = snapshot(&h, json!({})).unwrap_err();
    assert!(e.contains("cargo build -p moe-snapshot --features snapshot"), "{e}");

    // A stand-in renderer: records its arguments and writes a PNG signature to the path after --out.
    let bin = wt.join("target/debug/moe-snapshot");
    let log = wt.join("args.txt");
    std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" > '{}'\nfor a; do last=$a; done\nmkdir -p \"$(dirname \"$last\")\"\nprintf '\\211PNG' > \"$last\"\n", log.display())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let said = snapshot(&h, json!({"screen": "settings/engines", "theme": "dark", "size": "1280x800"})).unwrap();
    let v: Value = serde_json::from_str(&said).unwrap();
    let path = std::path::PathBuf::from(v["path"].as_str().unwrap());
    assert!(path.starts_with(std::env::temp_dir().join("moe-snapshots")), "{}", path.display());
    assert!(!path.starts_with(&wt), "the picture is not written into the worktree");
    assert_eq!(&std::fs::read(&path).unwrap()[1..4], b"PNG");
    assert_eq!((v["screen"].as_str(), v["theme"].as_str(), v["width"].as_u64(), v["height"].as_u64()), (Some("settings/engines"), Some("dark"), Some(1280), Some(800)));
    let args = std::fs::read_to_string(&log).unwrap();
    assert!(args.starts_with("--screen settings/engines --size 1280x800 --scale 1 --theme dark --tab code --out "), "{args}");

    // The real window needs the user's ask (card #817), and a bad screen is refused before anything runs.
    assert!(snapshot(&h, json!({"mode": "window"})).unwrap_err().contains("user_asked"));
    std::fs::remove_file(&log).unwrap();
    assert!(snapshot(&h, json!({"screen": "desktop"})).is_err());
    assert!(!log.exists(), "a refused call starts no renderer");

    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_dir_all(&wt);
}
