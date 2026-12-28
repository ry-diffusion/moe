//! Card MOE-1224: the commands about the machines that run tasks, over the local channel. The list is in the test's own data folder, `ssh`
//! is a script that writes down what it was called with, and no machine is reached or changed.

use std::os::unix::fs::PermissionsExt as _;

use moe_proto::{Command, ErrorCode, MachineAddress, MachineEdit, MachineSetup, MachineTest, Machines, Reason, Reply};

use crate::devices_1224::{Rig, rig};

fn m(name: &str, address: &str) -> MachineAddress {
    MachineAddress { name: name.into(), address: address.into() }
}

fn add(name: &str, address: &str) -> Command {
    Command::EditMachines { edit: MachineEdit::Add { machine: m(name, address) } }
}

fn list(r: &mut Rig) -> Machines {
    match r.ask(Command::ListMachines) {
        Ok(Reply::Machines(m)) => m,
        other => panic!("{other:?}"),
    }
}

fn test(name: &str) -> Command {
    Command::TestMachine { machine: name.into() }
}

/// `ssh` is a script that notes its arguments, one a line, and then runs `body`; the file with the notes.
fn fake_ssh(r: &Rig, body: &str) -> std::path::PathBuf {
    let (ssh, notes) = (r.dir().join("ssh"), r.dir().join("called"));
    std::fs::write(&ssh, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n{body}\n", notes.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.remote.set_ssh(&ssh.display().to_string());
    notes
}

#[test]
fn the_list_of_machines_is_read_and_changed_one_line_at_a_time() {
    let mut r = rig("1224-machines", false);
    let l = list(&mut r);
    assert!(l.machines.is_empty() && l.problem.is_none() && l.max_slots >= 1 && l.this_computer.cores >= 1 && l.this_computer.max_heavy_slots >= l.this_computer.heavy_slots, "{l:?}");
    r.ok(add("box", "ana@example.com"));
    r.refused(add("box", "other.example.com"), ErrorCode::Conflict, Reason::NameTaken);
    for bad in ["", "local", " \u{7} ", "-x"] {
        r.refused(add(bad, "ana@example.com"), ErrorCode::BadRequest, Reason::NameInvalid);
    }
    for bad in ["", "-oProxyCommand=touch${IFS}x", "a b", "x;touch y", "$(id)", "a\nb = \"c\""] {
        r.refused(add("evil", bad), ErrorCode::BadRequest, Reason::AddressInvalid);
    }
    let edit = |from, to| Command::EditMachines { edit: MachineEdit::Edit { from, to } };
    r.refused(edit(m("box", "stale.example.com"), m("box", "b.example.com")), ErrorCode::Conflict, Reason::FileChanged);
    // Card MOE-1415: a name is written as people write it, and what the tasks and the projects know the machine by stays.
    r.ok(edit(m("box", "ana@example.com"), m("  Caixa   São Paulo ", "b.example.com")));
    r.ok(add("Outra Caixa João", "c.example.com"));
    let l = list(&mut r).machines;
    assert_eq!(l.iter().map(|m| (m.name.as_str(), m.address.as_str())).collect::<Vec<_>>(), [("box", "b.example.com"), ("outra-caixa-joao", "c.example.com")]);
    let Ok(Reply::Peers(peers)) = r.ask(Command::ListPeers) else { panic!() };
    let names = [("box", "Caixa São Paulo"), ("outra-caixa-joao", "Outra Caixa João")];
    assert_eq!(peers.names, names.map(|(place, name)| (place.to_string(), name.to_string())).into());
    r.ok(Command::EditMachines { edit: MachineEdit::Remove { machine: m("outra-caixa-joao", "c.example.com") } });

    let slots = |project: &str, machine: &str, slots| Command::SetMachineSlots { project: project.into(), machine: machine.into(), slots };
    r.ok(slots("/work/demo", "box", 2));
    assert_eq!(list(&mut r).machines[0].slots["/work/demo"], 2);
    for n in [0, 1000] {
        r.refused(slots("/work/demo", "box", n), ErrorCode::BadRequest, Reason::LimitInvalid);
    }
    r.refused(slots("/nowhere", "box", 2), ErrorCode::NotFound, Reason::ProjectNotFound);
    r.refused(slots("/work/demo", "big-box", 2), ErrorCode::NotFound, Reason::MachineNotFound);

    r.ok(Command::EditMachines { edit: MachineEdit::Remove { machine: m("box", "b.example.com") } });
    assert!(list(&mut r).machines.is_empty());
    // A file someone broke by hand is told and left alone.
    let path = moe_host::run_task::remote::hosts_path();
    std::fs::write(&path, "box = [").unwrap();
    assert!(list(&mut r).problem.is_some());
    r.refused(add("box", "ana@example.com"), ErrorCode::Conflict, Reason::FileUnreadable);
    r.refused(test("box"), ErrorCode::Conflict, Reason::FileUnreadable);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "box = [");
}

#[test]
fn a_test_connects_once_with_no_password_and_only_to_the_list() {
    let mut r = rig("1224-probe", false);
    r.ok(add("box", "ana@example.com"));
    let notes = fake_ssh(&r, "echo Welcome; echo moe-probe; echo moe-git; echo 'moe-free 2048'");
    r.refused(test("ana@example.com"), ErrorCode::NotFound, Reason::MachineNotFound);
    r.refused(test("-oProxyCommand=id"), ErrorCode::NotFound, Reason::MachineNotFound);
    assert!(!notes.exists(), "only what is on the list is connected to");
    assert_eq!(r.ask(test("box")), Ok(Reply::MachineTest(MachineTest { git: true, cargo: false, free: Some(2048 * 1024) })));
    let called = std::fs::read_to_string(&notes).unwrap();
    let args: Vec<_> = called.lines().collect();
    assert!(args.contains(&"BatchMode=yes") && args.iter().any(|a| a.starts_with("ConnectTimeout=")), "{args:?}");
    let at = args.iter().position(|a| *a == "--").unwrap();
    assert_eq!(args[at + 1], "ana@example.com", "the address is an argument of its own, after the options");

    for (said, reason) in [
        ("Permission denied (publickey).", Reason::LoginRefused),
        ("Host key verification failed.", Reason::HostKeyNew),
        ("REMOTE HOST IDENTIFICATION HAS CHANGED!", Reason::HostKeyChanged),
        ("Connection refused", Reason::Unreachable),
    ] {
        fake_ssh(&r, &format!("echo '{said}' >&2; exit 255"));
        r.refused(test("box"), ErrorCode::NotAvailable, reason);
    }
    fake_ssh(&r, "exit 127");
    r.refused(test("box"), ErrorCode::NotAvailable, Reason::ShellMissing);
}

/// X8: the commands and what is done, and nothing is installed.
#[test]
fn the_setup_of_a_machine_is_shown_and_never_run() {
    let mut r = rig("1224-setup", false);
    r.ok(add("box", "ana@example.com"));
    let notes = fake_ssh(&r, "echo moe-probe; echo 'moe-system Linux x86_64'; echo moe-install");
    let Ok(Reply::MachineSetup(MachineSetup { system, steps })) = r.ask(Command::GetMachineSetup { machine: "box".into() }) else { panic!("the setup") };
    assert_eq!(system, "Linux x86_64");
    assert_eq!(steps.iter().map(|s| (s.step.as_str(), s.done)).collect::<Vec<_>>(), [("install", true), ("service", false), ("linger", false)]);
    assert!(steps.iter().all(|s| s.command.contains("ana@example.com")), "{steps:?}");
    let called = std::fs::read_to_string(notes).unwrap();
    assert_eq!(called.matches("BatchMode=yes").count(), 1, "one connection");
    for never in ["enable-linger", "install --listen", "systemctl --user enable", "chmod", "curl"] {
        assert!(!called.contains(never), "{never} was sent:\n{called}");
    }
    r.refused(Command::GetMachineSetup { machine: "other".into() }, ErrorCode::NotFound, Reason::MachineNotFound);
}

/// ADR 0168: the tools the agents call are in these crates, and what writes the list of machines is in this one, out of their reach.
#[test]
fn the_crates_of_the_agents_tools_do_not_reach_the_writer_of_the_list() {
    for name in ["moe-host", "moe-mcp"] {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name).join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        assert!(!text.contains("moe-daemon"), "{name} depends on moe-daemon");
    }
}
