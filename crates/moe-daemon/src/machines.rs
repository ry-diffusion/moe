//! The machines that run tasks (`task-hosts.toml`, ADR 0124), for a client (card MOE-1224): reading and changing the list, how many tasks a
//! project may have on one, testing one, and what is missing to have a Moe there. Setting a machine up is the person's: this names the
//! commands and says which are done, and runs none of them.
//!
//! The list is written here and not in the Host, whose tools the agents call. An address was read by the list's own rule before it reaches
//! `ssh`: letters, digits and `@._-`, never starting with `-`, so it is no option and no shell word.

use moe_host::orchestra::{gates, heavy};
use moe_host::run_task::remote::{self, PROBE_LIMIT, ProbeError};
use moe_host::{jobserver, store, task_queue};
use moe_proto::{Command, ErrorCode, MachineAddress, MachineEdit, MachineInfo, MachineSetup, MachineTest, Machines, ProtoError, Reason, Reply, SetupStep, ThisComputer};

use crate::devbox::REMOTE_BIN;
use crate::machines_file::{self, Change, Machine, WriteError};
use crate::remote::Remote;
use crate::service::{DEFAULT_LISTEN_PORT, UNIT_NAME};

pub(crate) fn is_machine_command(cmd: &Command) -> bool {
    matches!(cmd, Command::ListMachines | Command::EditMachines { .. } | Command::SetMachineSlots { .. } | Command::TestMachine { .. } | Command::GetMachineSetup { .. })
}

fn refuse(code: ErrorCode, reason: Reason, message: impl Into<String>) -> ProtoError {
    ProtoError::because(code, reason, message)
}

/// Runs one of the commands of [`is_machine_command`], and waits for it.
pub(crate) fn answer(remote: &Remote, cmd: &Command) -> Result<Reply, ProtoError> {
    match cmd {
        Command::ListMachines => Ok(list(remote).into()),
        Command::EditMachines { edit } => {
            let m = |a: &MachineAddress| Machine { name: a.name.trim().into(), target: a.address.trim().into() };
            // The name is for people (card MOE-1415). What the tasks, the limits and each project know a machine by stays as it was.
            let (edit, named) = match edit.clone() {
                MachineEdit::Edit { from, mut to } => {
                    let name = std::mem::replace(&mut to.name, from.name.clone());
                    (MachineEdit::Edit { from, to }, Some(name))
                }
                MachineEdit::Add { mut machine } => {
                    let place = moe_core::machines::place_of(&machine.name);
                    let name = std::mem::replace(&mut machine.name, place);
                    (MachineEdit::Add { machine }, Some(name))
                }
                other => (other, None),
            };
            let named = named.map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "));
            if named.as_ref().is_some_and(|name| name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control)) {
                return Err(refuse(ErrorCode::BadRequest, Reason::NameInvalid, "a name of up to 60 letters"));
            }
            let change = match &edit {
                MachineEdit::Add { machine } => Change::Add(m(machine)),
                MachineEdit::Edit { from, to } => Change::Edit { from: m(from), to: m(to) },
                MachineEdit::Remove { machine } => Change::Remove(m(machine)),
            };
            machines_file::save(&remote::hosts_path(), &change).map_err(|e| {
                let (code, reason) = match &e {
                    WriteError::Broken(_) => (ErrorCode::Conflict, Reason::FileUnreadable),
                    WriteError::Name => (ErrorCode::BadRequest, Reason::NameInvalid),
                    WriteError::Address => (ErrorCode::BadRequest, Reason::AddressInvalid),
                    WriteError::Taken => (ErrorCode::Conflict, Reason::NameTaken),
                    WriteError::Changed => (ErrorCode::Conflict, Reason::FileChanged),
                    WriteError::Io(_) => (ErrorCode::Internal, Reason::SystemFailed),
                };
                refuse(code, reason, e.to_string())
            })?;
            let place = match &change {
                Change::Add(m) | Change::Edit { to: m, .. } => &m.name,
                Change::Remove(_) => return Ok(Reply::Ack),
            };
            if let Some(name) = named.filter(|name| *name != remote::called(place)) {
                match remote::in_account(place) {
                    Some(of) => remote.name(&of.id, &name).map_err(|e| refuse(ErrorCode::NotAvailable, Reason::Unreachable, e))?,
                    None => remote::call(place, &name).map_err(|e| refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string()))?,
                }
            }
            Ok(Reply::Ack)
        }
        Command::SetMachineSlots { project, machine, slots } => {
            address(machine)?;
            let project = (remote.roots())().into_iter().find(|p| p.as_os_str() == project.as_str()).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ProjectNotFound, "no such project"))?;
            let n = usize::try_from(*slots).unwrap_or(usize::MAX);
            if !(1..=remote::MAX_SLOTS).contains(&n) {
                return Err(refuse(ErrorCode::BadRequest, Reason::LimitInvalid, format!("from 1 to {} tasks", remote::MAX_SLOTS)));
            }
            remote::set_slots(&project, machine, n);
            Ok(Reply::Ack)
        }
        Command::TestMachine { machine } => {
            let p = remote::probe(&remote.ssh(), &address(machine)?, PROBE_LIMIT).map_err(no_answer)?;
            Ok(MachineTest { git: p.git, cargo: p.cargo, free: p.free }.into())
        }
        Command::GetMachineSetup { machine } => {
            let to = address(machine)?;
            let check = format!(
                r#"echo "moe-system $(uname -sm)"
test -x "$HOME/{REMOTE_BIN}" && echo moe-install
systemctl --user is-active --quiet {UNIT_NAME} 2>/dev/null && echo moe-service
test "$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null)" = yes && echo moe-linger
true"#
            );
            let out = remote::ask(&remote.ssh(), &to, &check, PROBE_LIMIT).map_err(no_answer)?;
            let step = |step: &str, command: String| SetupStep { step: step.into(), done: out.lines().any(|l| l.strip_prefix("moe-") == Some(step)), command };
            let steps = vec![
                step("install", format!("moe-daemon devbox add {to}")),
                step("service", format!("ssh -- {to} {REMOTE_BIN} install --listen {DEFAULT_LISTEN_PORT}")),
                step("linger", format!("ssh -- {to} loginctl enable-linger")),
            ];
            Ok(MachineSetup { system: out.lines().find_map(|l| l.strip_prefix("moe-system ")).unwrap_or_default().chars().filter(|c| !c.is_control()).take(80).collect(), steps }.into())
        }
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not about machines", other.kind()))),
    }
}

/// The address the user's list has for a machine: only what is on it is ever connected to.
pub(crate) fn address(name: &str) -> Result<String, ProtoError> {
    let hosts = remote::hosts().map_err(|e| refuse(ErrorCode::Conflict, Reason::FileUnreadable, e))?;
    hosts.get(name).cloned().ok_or_else(|| refuse(ErrorCode::NotFound, Reason::MachineNotFound, "no such machine"))
}

fn n(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn list(remote: &Remote) -> Machines {
    let (hosts, problem) = match remote::hosts() {
        Ok(h) => (h, None),
        Err(e) => (Default::default(), Some(e)),
    };
    let projects = (remote.roots())();
    let cores = task_queue::cores();
    let info = |(name, address): (String, String)| MachineInfo {
        slots: projects.iter().map(|p| (p.display().to_string(), n(remote::slots(p, &name)))).filter(|(_, slots)| *slots > 1).collect(),
        name,
        address,
    };
    let of_account = remote::places().unwrap_or_default().into_iter().filter(|(_, target)| remote::id_of(target).is_some());
    Machines {
        of_account: of_account.map(|(name, _)| name).collect(),
        machines: hosts.into_iter().map(info).collect(),
        problem,
        max_slots: n(remote::MAX_SLOTS),
        this_computer: ThisComputer {
            cores: n(cores),
            heavy_slots: n(heavy::heavy_slots()),
            max_heavy_slots: n(heavy::MAX_HEAVY_SLOTS),
            gate_slots: n(gates::gate_slots()),
            max_gate_slots: n(gates::MAX_GATE_SLOTS),
            build_cores: n(jobserver::tokens_from(store::setting(jobserver::TOKENS_KEY).as_deref(), cores).unwrap_or(0)),
        },
    }
}

#[allow(clippy::needless_pass_by_value)] // for map_err
fn no_answer(e: ProbeError) -> ProtoError {
    let (reason, why) = match e {
        ProbeError::Login => (Reason::LoginRefused, "it does not take this computer's key".to_string()),
        ProbeError::NewHost => (Reason::HostKeyNew, "connect to it once in a terminal to accept its key".into()),
        ProbeError::HostChanged => (Reason::HostKeyChanged, "its key is not the one this computer knows".into()),
        ProbeError::Address => (Reason::Unreachable, "no machine has this address".into()),
        ProbeError::Unreachable => (Reason::Unreachable, "nobody answered".into()),
        ProbeError::TimedOut => (Reason::Unreachable, "it took too long to answer".into()),
        ProbeError::Shell => (Reason::ShellMissing, "it answered, but has no bash".into()),
        ProbeError::NoSsh(why) | ProbeError::Other(why) => (Reason::SystemFailed, why),
    };
    refuse(ErrorCode::NotAvailable, reason, why)
}
