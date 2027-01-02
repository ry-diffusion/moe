//! Card #605: the "add a devbox" flow against a fake `ssh` script (tests/fake/ssh) and a real pairing server and listener on loopback.
//! Nothing here touches a real host, the user's HOME or the user's ssh configuration.
// The fakes are `#!/bin/sh` scripts made executable with unix modes: unix only.
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::devbox::{self, Artifact, Error, Setup};
use moe_daemon::net::{self, Config, Role};
use moe_daemon::policy::Scope;
use moe_host::hub::Hub;

struct Rig {
    dir: moe_tmp::TempPath,
    setup: Setup,
    _pair: net::Server,
    _main: net::Server,
    sha: String,
}

fn rig(stem: &str, uname: &str, fake_hash: Option<&str>, expected: Option<&str>) -> Rig {
    let dir = moe_tmp::TempPath::dir(&format!("devbox-605-{stem}"));
    let d = dir.path();
    let bin = d.join("moe-daemon");
    std::fs::write(&bin, b"pretend this is an ELF").unwrap();
    let sha = moe_daemon::secret::sha256_hex(b"pretend this is an ELF");
    let remote = d.join("remote");
    std::fs::create_dir_all(&remote).unwrap();

    let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
    let (code, _) = auth.issue_code(Scope::Control).unwrap();
    std::fs::write(d.join("code"), code.expose()).unwrap();
    let pair_srv = net::start(Hub::default(), 0, Config::new(auth.clone(), Role::Pairing)).unwrap();
    let mut cfg = Config::new(auth, Role::Main);
    cfg.project_roots = Some(Arc::new(|| vec!["/home/dev/app".into()]));
    // The devbox Host's part: answer ListProjects.
    let hub = Hub::default();
    let (wake, woken) = std::sync::mpsc::channel();
    hub.set_waker(move || {
        let _ = wake.send(());
    });
    let h = hub.clone();
    std::thread::Builder::new()
        .name("moe-test-devbox-host".into())
        .spawn(move || {
        while woken.recv().is_ok() {
            for (cid, id, _) in h.take_commands() {
                h.reply(cid, id, Ok(moe_proto::ProjectsReply { projects: vec!["/home/dev/app".into()], layout: None, names: Default::default(), codes: Default::default(), person: None, icons: Default::default(), account: None, repositories: Default::default(), chosen: Default::default() }.into()), 1);
            }
        }
    })
    .unwrap();
    let main_srv = net::start(hub, 0, cfg).unwrap();
    let (lp, tp) = (pair_srv.addr().port(), main_srv.addr().port());

    let mut setup = Setup::new("me@devbox", Artifact { path: bin, sha256: expected.map_or(sha.clone(), String::from), signature: None }, d.join("state"), "test mac").unwrap();
    // Never the real Keychain: a file store inside the test's own directory.
    setup.tokens = std::sync::Arc::new(moe_host::token_store::TokenStore::file_only(d.join("state").join("secrets")));
    setup.pair_local_port = Some(lp);
    setup.tunnel_local_port = Some(tp);
    setup.pair_remote_port = Some(23456);
    // A wrapper per test carries the fake's knobs, so no test touches the process environment.
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake/ssh");
    let hash = fake_hash.map_or(String::new(), |h| format!("export FAKE_HASH='{h}'\n"));
    let wrapper = format!(
        "#!/bin/sh\nexport FAKE_LOG='{}' FAKE_DIR='{}' FAKE_UNAME='{uname}' FAKE_CODE_FILE='{}'\n{hash}exec '{}' \"$@\"\n",
        d.join("log").display(),
        remote.display(),
        d.join("code").display(),
        fake.display()
    );
    let ssh = d.join("ssh");
    std::fs::write(&ssh, wrapper).unwrap();
    std::fs::set_permissions(&ssh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    setup.ssh = ssh;
    Rig { dir, setup, _pair: pair_srv, _main: main_srv, sha }
}

fn log(r: &Rig) -> String {
    std::fs::read_to_string(r.dir.path().join("log")).unwrap_or_default()
}

#[test]
fn the_whole_flow_installs_pairs_stores_the_token_and_lists_the_projects() {
    let r = rig("t1", "Linux x86_64", None, None);
    let plan = devbox::plan(&r.setup);
    assert_eq!(plan.commands.len(), 7);
    assert!(plan.commands[0].line.starts_with("ssh -o BatchMode=yes -- me@devbox "), "{}", plan.commands[0].line);
    assert!(plan.commands.iter().all(|c| c.line.starts_with("ssh ")));
    let mut added = devbox::run(&r.setup, &plan.confirm()).expect("setup");
    // the upload landed, byte for byte
    let installed = std::fs::read(r.dir.path().join("remote/installed")).unwrap();
    assert_eq!(moe_daemon::secret::sha256_hex(&installed), r.sha);
    // the order: pair before install --listen (ADR 0064 item 4)
    let l = log(&r);
    assert!(l.find("pair --port").unwrap() < l.find("install --listen").unwrap(), "{l}");
    assert!(l.contains("BatchMode=yes"));
    // the token: in the store (the 0600 file here), no copy in the log, none in the old plain place
    assert_eq!(added.stored_in, "file");
    let token = r.setup.tokens.get("me@devbox").unwrap().unwrap().expose().to_string();
    assert_eq!(token.len(), 43);
    assert!(!l.contains(&token));
    assert!(!r.dir.path().join("state/devboxes").exists(), "nothing in the old token file place");
    devbox::forget(&r.setup.tokens, &r.setup.state_dir, "me@devbox").unwrap();
    assert!(r.setup.tokens.get("me@devbox").unwrap().is_none(), "unpairing deletes the local token");
    assert_eq!(added.scope, "control");
    assert_eq!(added.projects, vec!["/home/dev/app".to_string()]);
    assert!(added.tunnel.is_running());
    // a second run finds the same binary installed and uploads nothing
    drop(added);
}

#[test]
fn an_already_installed_binary_is_not_uploaded_again() {
    let r = rig("t2", "Linux x86_64", None, None);
    std::fs::copy(&r.setup.artifact.path, r.dir.path().join("remote/installed")).unwrap();
    devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()).expect("setup");
    assert!(!log(&r).contains("mkdir -p"), "{}", log(&r));
}

#[test]
fn a_hash_that_does_not_match_on_the_devbox_removes_the_upload_and_installs_nothing() {
    let r = rig("t3", "Linux x86_64", Some(&"0".repeat(64)), None);
    let Err(e) = devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()) else { panic!("must refuse") };
    assert!(matches!(e, Error::RemoteHash { .. }), "{e}");
    let l = log(&r);
    assert!(l.contains("rm -f"), "the upload is removed: {l}");
    assert!(!l.contains("chmod") && !l.contains("pair --port") && !l.contains("install --listen"), "nothing after the refusal ran: {l}");
    assert!(!r.dir.path().join("remote/installed").exists());
    assert!(!r.dir.path().join("state").exists(), "no token was stored");
}

#[test]
fn a_local_file_that_does_not_match_the_expected_hash_sends_nothing() {
    let r = rig("t4", "Linux x86_64", None, Some(&"f".repeat(64)));
    let Err(e) = devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()) else { panic!("must refuse") };
    assert!(matches!(e, Error::ArtifactHash { .. }), "{e}");
    assert_eq!(log(&r), "", "not even uname ran");
}

#[test]
fn another_platform_is_refused_before_any_upload() {
    let r = rig("t5", "Darwin arm64", None, None);
    let Err(e) = devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()) else { panic!("must refuse") };
    assert!(matches!(e, Error::Unsupported(_)), "{e}");
    assert!(!log(&r).contains("mkdir -p"));
}

#[test]
fn the_plan_shows_the_exact_commands_and_an_option_looking_host_cannot_be_built() {
    let r = rig("t6", "Linux x86_64", None, None);
    let text: Vec<String> = devbox::plan(&r.setup).commands.into_iter().map(|c| c.line).collect();
    assert!(text.iter().any(|l| l.contains("uname -sm")));
    assert!(text.iter().any(|l| l.contains("sha256sum") && l.contains("moe-daemon.new")));
    assert!(text.iter().any(|l| l.contains("install --listen 47421")));
    assert!(text.iter().any(|l| l.contains("-L ") && l.contains("-N")));
    assert!(Setup::new("-oProxyCommand=evil", r.setup.artifact.clone(), r.dir.path().into(), "x").is_err());
}

/// Card #609: a CI release carries a signature; a bad one is refused before the first ssh command.
fn signed(stem: &str, sign_bytes: &[u8], key_seed: u8) -> Rig {
    use base64::Engine as _;
    use ed25519_dalek::{Signer as _, SigningKey};
    let mut r = rig(stem, "Linux x86_64", None, None);
    let signer = SigningKey::from_bytes(&[key_seed; 32]);
    r.setup.artifact.signature = Some(base64::engine::general_purpose::STANDARD.encode(signer.sign(sign_bytes).to_bytes()));
    r.setup.verify_key = Some(SigningKey::from_bytes(&[1; 32]).verifying_key());
    r
}

#[test]
fn a_binary_signed_with_the_right_key_installs() {
    let r = signed("t7", b"pretend this is an ELF", 1);
    devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()).expect("a valid signature installs");
}

#[test]
fn a_tampered_binary_is_refused_before_anything_is_sent() {
    let r = signed("t8", b"a different binary", 1);
    let Err(e) = devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()) else { panic!("must refuse") };
    assert!(matches!(e, Error::Signature(_)), "{e}");
    assert_eq!(log(&r), "", "not even uname ran");
    assert!(!r.dir.path().join("state").exists());
}

#[test]
fn a_signature_from_another_key_or_garbage_is_refused() {
    let r = signed("t9", b"pretend this is an ELF", 2);
    assert!(matches!(devbox::run(&r.setup, &devbox::plan(&r.setup).confirm()), Err(Error::Signature(_))));
    let mut g = signed("t10", b"pretend this is an ELF", 1);
    g.setup.artifact.signature = Some("not a signature".into());
    assert!(matches!(devbox::run(&g.setup, &devbox::plan(&g.setup).confirm()), Err(Error::Signature(_))));
    assert_eq!(log(&r), "");
    assert_eq!(log(&g), "");
}

#[test]
fn download_failure_points_at_the_local_build_fallback() {
    let d = moe_tmp::TempPath::dir("devbox-609-dl");
    let curl = d.path().join("curl");
    std::fs::write(&curl, "#!/bin/sh\necho 404 >&2\nexit 22\n").unwrap();
    std::fs::set_permissions(&curl, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let key = moe_daemon::release::pinned_key().unwrap();
    let Err(e) = moe_daemon::release::download(&curl, Some("v0"), "moe-daemon-x86_64-linux", d.path(), &key) else { panic!("must fail") };
    assert!(matches!(e, Error::Download(_)) && e.to_string().contains("--binary"), "{e}");
}
