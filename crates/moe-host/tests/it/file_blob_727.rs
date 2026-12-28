//! `GetBlob` for a presented file (card #727, ADR 0102): the host re-checks the path on every request, caps the size before reading,
//! and never answers with a path of its own.

use base64::Engine as _;
use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::host::Host;
use moe_host::session::Session;
use moe_host::write::{BLOB_MAX_BYTES, FILE_BLOB_MAX_PER_WINDOW};
use moe_proto::{Command, ErrorCode, Reply};

fn setup(tag: &str) -> (Host, std::path::PathBuf, std::path::PathBuf) {
    let base = std::env::temp_dir().join(format!("moe-fb727-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, outside) = (base.join("work"), base.join("elsewhere"));
    std::fs::create_dir_all(root.join("out")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let mut host = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, root.clone(), Level::Off);
    s.key = "fb-key".into();
    host.sessions.push(s);
    (host, root, outside)
}

/// Puts what the agent would have presented in the session's transcript.
fn present(h: &mut Host, root: &std::path::Path, names: &[&str]) {
    let files = moe_core::present::describe_all(root, &names.iter().map(ToString::to_string).collect::<Vec<_>>()).unwrap();
    h.session_mut(1).unwrap().t.items.push(moe_core::Item::Files { caption: String::new(), files });
}

fn ask(h: &Host, path: &str) -> Result<moe_proto::BlobData, moe_proto::ProtoError> {
    match h.read_command(&Command::GetBlob { sha256: String::new(), session_id: Some("fb-key".into()), path: Some(path.into()) }, None, 0) {
        Ok(Reply::Blob(b)) => Ok(b),
        Ok(other) => panic!("not a blob: {other:?}"),
        Err(e) => Err(e),
    }
}

#[test]
fn a_file_inside_the_folder_comes_back_as_bytes_and_a_type_and_nothing_of_the_host() {
    let (mut h, root, _) = setup("ok");
    std::fs::write(root.join("out/model.3mf"), b"3mf!").unwrap();
    std::fs::write(root.join("out/pic.svg"), b"<svg/>").unwrap();
    present(&mut h, &root, &["out/model.3mf", "out/pic.svg"]);
    let b = ask(&h, "out/model.3mf").unwrap();
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(&b.data).unwrap(), b"3mf!");
    assert_eq!(b.mime, "application/octet-stream");
    assert_eq!(ask(&h, root.join("out/pic.svg").to_str().unwrap()).unwrap().mime, "image/svg+xml");
    assert!(!format!("{b:?}").contains(root.to_str().unwrap()));
}

// Windows lets no ordinary user make a link.
#[cfg(unix)]
#[test]
fn a_path_outside_the_folder_is_refused_without_telling_where_the_folder_is() {
    let (h, root, outside) = setup("out");
    std::fs::write(outside.join("secret.txt"), b"s").unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("out/link.txt")).unwrap();
    let abs = outside.join("secret.txt");
    for p in [abs.to_str().unwrap(), "out/../out/link.txt", "../elsewhere/secret.txt", "out/link.txt", "out/missing.txt", "out"] {
        let e = ask(&h, p).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound, "{p}");
        assert!(!e.message.contains(root.to_str().unwrap()), "{p}: {}", e.message);
    }
}

// Windows lets no ordinary user make a link.
#[cfg(unix)]
#[test]
fn the_path_is_checked_again_on_every_request() {
    let (mut h, root, outside) = setup("again");
    std::fs::write(outside.join("secret.txt"), b"s").unwrap();
    let f = root.join("out/a.txt");
    std::fs::write(&f, b"fine").unwrap();
    present(&mut h, &root, &["out/a.txt"]);
    assert!(ask(&h, "out/a.txt").is_ok());
    // Swapped for a symlink that leaves the folder after it was presented.
    std::fs::remove_file(&f).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), &f).unwrap();
    assert_eq!(ask(&h, "out/a.txt").unwrap_err().code, ErrorCode::NotFound);
}

#[test]
fn a_file_above_the_limit_is_refused_before_it_is_read() {
    let (mut h, root, _) = setup("big");
    let f = std::fs::File::create(root.join("out/big.bin")).unwrap();
    f.set_len(BLOB_MAX_BYTES as u64 + 1).unwrap();
    present(&mut h, &root, &["out/big.bin"]);
    let e = ask(&h, "out/big.bin").unwrap_err();
    assert_eq!(e.code, ErrorCode::BadRequest);
    assert!(e.message.contains("larger than"), "{}", e.message);
    f.set_len(BLOB_MAX_BYTES as u64).unwrap();
    assert!(ask(&h, "out/big.bin").is_ok(), "exactly the limit passes");
}

#[test]
fn too_many_requests_in_a_window_are_refused_and_the_forms_do_not_mix() {
    let (mut h, root, _) = setup("rate");
    std::fs::write(root.join("out/a.txt"), b"a").unwrap();
    present(&mut h, &root, &["out/a.txt"]);
    for _ in 0..FILE_BLOB_MAX_PER_WINDOW {
        ask(&h, "out/a.txt").unwrap();
    }
    assert_eq!(ask(&h, "out/a.txt").unwrap_err().code, ErrorCode::BadRequest);
    for cmd in [
        Command::GetBlob { sha256: "0".repeat(64), session_id: Some("fb-key".into()), path: Some("out/a.txt".into()) },
        Command::GetBlob { sha256: String::new(), session_id: None, path: Some("out/a.txt".into()) },
        Command::GetBlob { sha256: String::new(), session_id: Some("fb-key".into()), path: None },
    ] {
        assert_eq!(h.read_command(&cmd, None, 0).unwrap_err().code, ErrorCode::BadRequest, "{cmd:?}");
    }
    assert_eq!(ask_other(&h).code, ErrorCode::NotFound);
}

fn ask_other(h: &Host) -> moe_proto::ProtoError {
    h.read_command(&Command::GetBlob { sha256: String::new(), session_id: Some("nobody".into()), path: Some("x".into()) }, None, 0).unwrap_err()
}

#[test]
fn a_valid_path_in_the_folder_that_was_never_presented_is_refused_like_a_missing_one() {
    let (mut h, root, _) = setup("unpresented");
    std::fs::write(root.join("out/shown.txt"), b"yes").unwrap();
    std::fs::write(root.join("out/hidden.txt"), b"no").unwrap();
    present(&mut h, &root, &["out/shown.txt"]);
    assert!(ask(&h, "out/shown.txt").is_ok());
    let hidden = ask(&h, "out/hidden.txt").unwrap_err();
    let missing = ask(&h, "out/nothing.txt").unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);
    assert_eq!(hidden.code, missing.code);
    assert_eq!(hidden.message.replace("hidden", "x"), missing.message.replace("nothing", "x"), "the two cannot be told apart");
}
