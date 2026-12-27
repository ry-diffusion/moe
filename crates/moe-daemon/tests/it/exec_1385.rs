//! Card MOE-1385 (ADR 0206): a command of this computer runs on another one of the person's, over the line the two Moes have. Two Moes, each a
//! store and a server of its own, and what a task's script starts in the place of `ssh`.

use std::path::Path;
use std::time::{Duration, Instant};

use moe_daemon::local::open_with;
use moe_daemon::policy::Scope;
use moe_daemon::ports::Ports;
use moe_host::orchestra::set_environment;
use moe_host::ownership::{Owner, acquire};
use moe_host::run_task::line::{Came, Line};
use moe_host::ws_client::{Secret, WsConfig};
use moe_proto::exec::{Part, Parts};

use crate::links_1293::{Moe, until};

/// It listens only once some device is of it.
fn desk_can_reach(vps: &Moe) {
    vps.pair(Scope::Control, "Phone");
    vps.remote.enable().unwrap();
}

/// Says all of this, and hears it out: the output, the errors, and the code or why there is none.
pub fn hear(line: &mut Line, parts: &[Part]) -> (Vec<u8>, Vec<u8>, Result<i32, String>) {
    for part in parts {
        line.write(&part.encode());
    }
    let (mut came, mut out, mut err) = (Parts::default(), Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        assert!(Instant::now() < end, "it did not end: {} bytes", out.len());
        match line.read(64 * 1024) {
            Came::Data(bytes) => came.push(&bytes),
            Came::Nothing => std::thread::sleep(Duration::from_millis(1)),
            Came::Over(why) => return (out, err, Err(why.unwrap_or_default())),
        }
        while let Some(part) = came.next().unwrap() {
            match part {
                Part::Out(b) => out.extend(b),
                Part::Err(b) => err.extend(b),
                Part::Ends(code) => return (out, err, Ok(code)),
                other => panic!("{other:?}"),
            }
        }
    }
}

#[test]
fn a_command_runs_on_the_other_computer_when_the_person_gave_it_a_project() {
    let (desk, vps) = (Moe::new("/desk-1385"), Moe::new("/vps-1385"));
    desk_can_reach(&vps);
    desk.joins(&vps, "desk");
    let dir = moe_tmp::TempPath::dir("exec-1385");
    let owner = acquire(dir.path(), Owner::Desktop).unwrap();
    let here = open_with(&owner, &desk.remote, Ports::off()).unwrap();
    let there = || Line::open(WsConfig::local(here.path().to_path_buf()), "exec:hub");
    let run = |line: &str| Part::Run(line.into());

    let (_, _, no) = hear(&mut there(), &[run("true")]);
    assert!(no.unwrap_err().contains("no project runs its tasks on hub"));

    set_environment(Path::new("/desk-1385"), Some("hub"));
    // Bytes of every value, more than a window each way, with something else beside them.
    let all: Vec<u8> = (0..=255).cycle().take(3 * 1024 * 1024).collect();
    let mut parts = vec![run("cat; echo beside >&2; exit 3")];
    parts.extend(all.chunks(16 * 1024).map(|c| Part::In(c.to_vec())));
    parts.push(Part::InEnds);
    let (out, err, code) = hear(&mut there(), &parts);
    assert_eq!((String::from_utf8_lossy(&err), code), ("beside\n".into(), Ok(3)), "{} of {} bytes", out.len(), all.len());
    assert!(out == all, "{} of {} bytes", out.len(), all.len());

    // The run is cancelled: what it started there ends too.
    let mark = dir.path().join("mark");
    let mut line = there();
    line.write(&run(&format!("echo up; cat >/dev/null; echo ended > '{}'", mark.display())).encode());
    until("it is up", || matches!(line.read(1024), Came::Data(_)));
    assert!(!mark.exists());
    drop(line);
    until("it ended", || mark.exists());

    let (_, _, no) = hear(&mut Line::open(WsConfig::local(here.path().to_path_buf()), "exec:nobody"), &[run("true")]);
    assert!(no.unwrap_err().contains("not in the account"));
    set_environment(Path::new("/desk-1385"), None);
}

#[test]
fn a_device_that_only_reads_runs_nothing() {
    let vps = Moe::new("/vps-1385-read");
    let token = vps.pair(Scope::Read, "phone");
    vps.remote.enable().unwrap();
    let addr = vps.remote.addr().unwrap().to_string();
    let mut line = Line::open(WsConfig::new(addr, Secret::new(token)), "exec");
    let (out, _, no) = hear(&mut line, &[Part::Run("echo hi".into())]);
    assert!(out.is_empty() && no.unwrap_err().contains("read-only"));
}

/// What the script of a task does (`run_task::remote::script`, `fetch`), with this program where `ssh` would be. On a Mac the socket of a home in
/// the folder of temporary files has a longer name than a socket may.
#[test]
#[cfg(target_os = "linux")]
fn git_and_rsync_go_over_it_as_they_do_over_ssh() {
    let (desk, vps) = (Moe::new("/desk-1385-git"), Moe::new("/vps-1385-git"));
    desk_can_reach(&vps);
    desk.joins(&vps, "desk");
    let dir = moe_tmp::TempPath::dir("exec-1385-git");
    let data = dir.path().join(".local/share/moe");
    std::fs::create_dir_all(&data).unwrap();
    let owner = acquire(&data, Owner::Desktop).unwrap();
    let _here = open_with(&owner, &desk.remote, Ports::off()).unwrap();
    set_environment(Path::new("/desk-1385-git"), Some("hub"));

    let (from, there, back) = (dir.path().join("from"), dir.path().join("there"), dir.path().join("back"));
    std::fs::create_dir_all(&from).unwrap();
    let bytes: Vec<u8> = (0..2_000_000u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    std::fs::write(from.join("large file"), &bytes).unwrap();
    let line = format!("'{}' task-line", env!("CARGO_BIN_EXE_moe-daemon"));
    let target = moe_host::run_task::remote::target_of("hub");
    let run = |script: String| {
        let mut sh = std::process::Command::new("/bin/sh");
        sh.args(["-ec", &script]).current_dir(&from).env("HOME", dir.path()).env_remove("XDG_DATA_HOME").stdin(std::process::Stdio::null());
        for who in ["AUTHOR", "COMMITTER"] {
            sh.env(format!("GIT_{who}_NAME"), "moe").env(format!("GIT_{who}_EMAIL"), "moe@localhost");
        }
        let done = sh.output().unwrap();
        (done.status.code(), format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)))
    };
    let (code, said) = run(format!(
        "git init -q . && git add -A && git commit -qm one
        {line} {target} \"git init -q '{there}'\" </dev/null
        GIT_SSH_VARIANT=simple GIT_SSH_COMMAND=\"{line}\" git push -q --no-verify --force '{target}:{there}' HEAD:refs/moe/run
        {line} -o BatchMode=yes {target} \"cd '{there}' && git checkout -q -f --detach refs/moe/run && ls && exit 9\" || echo \"code $?\"",
        there = there.display()
    ));
    assert_eq!((code, said.as_str()), (Some(0), "large file\ncode 9\n"));
    if std::process::Command::new("rsync").arg("--version").output().is_ok() {
        let (code, said) = run(format!("mkdir -p '{back}' && rsync -rtz -e \"{line}\" '{target}:{there}/' '{back}/'", back = back.display(), there = there.display()));
        assert_eq!((code, said.as_str()), (Some(0), ""));
        assert!(std::fs::read(back.join("large file")).unwrap() == bytes);
    }
    set_environment(Path::new("/desk-1385-git"), None);
    let (code, said) = run(format!("{line} {target} true"));
    assert!(code == Some(255) && said.contains("no project runs its tasks on hub"), "{code:?} {said}");
}
