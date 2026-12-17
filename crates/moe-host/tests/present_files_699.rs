//! Card #699 (ADR 0098): the `present_files` tool on the Host. It accepts a file inside the session's folder and refuses one outside it (an
//! absolute path, a `..`, a symlink that leaves), a file over 50 MB and a call over 20 files; what it accepts is an `Item::Files` that keeps
//! paths and facts. `MOE_NO_PRESENT_FILES` (read once when the Host starts) turns it off.

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::{Value, json};

fn start(cwd: &std::path::Path) -> (HostActor, HostHandle) {
    let mut host = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, cwd.to_path_buf(), Level::Off);
    s.key = "pf-key".into();
    s.role = "worker".into();
    host.sessions.push(s);
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h)
}

fn present(h: &HostHandle, args: Value) -> Result<String, String> {
    let a = args.clone();
    let prep = h.test_call("prepare", move |host| host.mcp_prepare("present_files", &a, Some("pf-key"), None)).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), "present_files".into(), args, prep)).expect("present_files is served").text
}

fn items(h: &HostHandle) -> Vec<Item> {
    h.test_read("items", |host| host.session(1).unwrap().t.items.to_vec()).unwrap()
}

#[test]
fn present_files_takes_a_path_inside_the_folder_and_refuses_the_rest() {
    let base = std::env::temp_dir().join(format!("moe-pf699-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, outside) = (base.join("work"), base.join("elsewhere"));
    std::fs::create_dir_all(root.join("out")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(root.join("out/preview.png"), b"png").unwrap();
    std::fs::write(root.join("out/model.3mf"), b"3mf!").unwrap();
    std::fs::write(outside.join("secret.txt"), b"s").unwrap();
    let (_actor, h) = start(&root);

    // Inside: a relative and an absolute path, with a caption.
    let said = present(&h, json!({"paths": ["out/preview.png", root.join("out/model.3mf").to_str().unwrap()], "caption": "  Here it is  "})).unwrap();
    assert_eq!(said, "2 files shown in the chat.");
    let got = items(&h);
    let Some(Item::Files { caption, files }) = got.last() else { panic!("an Item::Files was pushed: {got:?}") };
    assert_eq!(caption, "Here it is");
    assert_eq!(files.iter().map(|f| (f.name.as_str(), f.size)).collect::<Vec<_>>(), [("preview.png", 3), ("model.3mf", 4)]);
    assert!(files.iter().all(|f| std::path::Path::new(&f.path).is_absolute()));
    let n = got.len();

    // Outside: an absolute path, a `..`, and a symlink that leaves the folder.
    let abs = outside.join("secret.txt");
    let e = present(&h, json!({"paths": [abs.to_str().unwrap()]})).unwrap_err();
    assert!(e.contains("outside the session's folder"), "{e}");
    let e = present(&h, json!({"paths": ["out/../out/preview.png"]})).unwrap_err();
    assert!(e.contains("'..' is not allowed"), "{e}");
    let e = present(&h, json!({"paths": ["../elsewhere/secret.txt"]})).unwrap_err();
    assert!(e.contains("'..' is not allowed"), "{e}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&abs, root.join("out/leak.txt")).unwrap();
        let e = present(&h, json!({"paths": ["out/leak.txt"]})).unwrap_err();
        assert!(e.contains("outside the session's folder"), "{e}");
    }

    // Limits: 50 MB per file, 20 files per call, and at least one.
    let big = std::fs::File::create(root.join("big.bin")).unwrap();
    big.set_len(50 * 1024 * 1024 + 1).unwrap();
    let e = present(&h, json!({"paths": ["big.bin"]})).unwrap_err();
    assert!(e.contains("larger than"), "{e}");
    let many: Vec<String> = (0..21).map(|n| format!("out/preview.png#{n}")).collect();
    let e = present(&h, json!({"paths": many})).unwrap_err();
    assert!(e.contains("too many files"), "{e}");
    assert!(present(&h, json!({"paths": []})).unwrap_err().contains("at least one path"));
    assert!(present(&h, json!({})).unwrap_err().contains("paths is required"));
    assert_eq!(items(&h).len(), n, "a refused call puts nothing in the conversation");

    // The switch: off, the tool refuses and the transcript is as it was.
    h.test_call("off", |host| host.present_files_on = false).unwrap();
    let e = present(&h, json!({"paths": ["out/preview.png"]})).unwrap_err();
    assert_eq!(e, "present_files is turned off in this Moe");
    assert_eq!(items(&h).len(), n);
    h.test_call("on", |host| host.present_files_on = true).unwrap();
    assert!(present(&h, json!({"paths": ["out/preview.png"]})).is_ok(), "and back on");
    let _ = std::fs::remove_dir_all(&base);
}
