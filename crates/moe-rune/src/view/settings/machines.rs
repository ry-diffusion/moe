//! What this computer runs at once, and the other ones that run tasks for it.

use moe_kit::settings::{command, ends, group, line};
use moe_kit::{SP_2, SP_3};
use moe_proto::{
    Command, MachineAddress, MachineEdit, MachineInfo, MachineSetup, MachineTest,
    MachineWorkersList, Machines, Preference,
};
use rune::{El, col, row};
use rune_kit::Kit;

use super::{
    Ask, State, copies, doubts, faint, form, input, number, press, projects, sends, shown, stale,
    warns,
};

/// The name the Host's own computer has in the list of limits.
const HERE: &str = "local";
/// The most workers of a machine (`SetMachineWorkerLimit`), and the most cores a build is told to use.
const WORKERS: u32 = 64;
const GIB: u64 = 1 << 30;

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let set = &s.model.set;
    let of = match shown(s, k, &set.machines, Ask::Machines) {
        Ok(of) => of,
        Err(until) => return until,
    };
    // The limits are beside the list, and it is there without them.
    let workers = set.workers.shown();
    let stale = stale(s, k, &set.machines, Ask::Machines);
    let lost = set.workers.load.error().is_some() && workers.is_none();
    let lost = lost.then(|| {
        let failed = shown(s, k, &set.workers, Ask::Workers);
        failed.err().unwrap_or_default()
    });
    let mut out: Vec<El> = stale
        .into_iter()
        .chain(lost.into_iter().flatten())
        .collect();
    out.push(here(s, k, of, workers));
    out.push(others(s, k, of));
    let each = of.machines.iter().map(|m| machine(s, k, of, m, workers));
    out.extend(each);
    out
}

fn limit(s: &State, k: &Kit, of: Option<&MachineWorkersList>, name: &str) -> Option<El> {
    let i = &s.i18n;
    let it = of?.machines.iter().find(|m| m.machine == name)?;
    let running = i.ta("set-machines-workers", &[("n", it.running.into())]);
    let machine = name.to_string();
    let to = move |limit| Command::SetMachineWorkerLimit {
        machine: machine.clone(),
        limit,
    };
    let words = (running, Some(i.t("set-workers-hint")));
    let field = format!("workers-{name}/");
    Some(number(s, k, &field, words, it.limit, (0, WORKERS), to))
}

fn here(s: &State, k: &Kit, of: &Machines, workers: Option<&MachineWorkersList>) -> El {
    let i = &s.i18n;
    let this = &of.this_computer;
    let words = |id: &str| (i.t(id), Some(i.t(&format!("{id}-hint"))));
    let set = |preference| Command::SetPreference { preference };
    let lines = [
        number(
            s,
            k,
            "heavy-slots",
            words("set-heavy-slots"),
            this.heavy_slots,
            (1, this.max_heavy_slots),
            move |n| set(Preference::HeavySlots(n)),
        ),
        number(
            s,
            k,
            "gate-slots",
            words("set-gate-slots"),
            this.gate_slots,
            (1, this.max_gate_slots),
            move |n| set(Preference::GateSlots(n)),
        ),
        number(
            s,
            k,
            "build-cores",
            words("set-build-cores"),
            this.build_cores,
            (0, this.cores),
            move |n| set(Preference::BuildCores(n)),
        ),
    ];
    let lines = limit(s, k, workers, HERE).into_iter().chain(lines);
    let cores = i.ta("set-cores", &[("n", this.cores.into())]);
    group(
        k,
        "set-this-computer",
        i.t("this-computer"),
        Some(cores),
        lines.collect(),
    )
}

fn others(s: &State, k: &Kit, of: &Machines) -> El {
    let i = &s.i18n;
    let start = form::machine(None);
    let is_open = s.settings.open.as_ref() == Some(&start);
    let mut lines = Vec::new();
    if let Some(path) = &of.problem {
        // What cannot be read is not written over.
        let words = i.ta("set-machines-broken", &[("path", path.as_str().into())]);
        lines.push(warns(k, words).key("set-machines-broken"));
    } else if of.machines.is_empty() {
        lines.push(faint(k, i.t("set-machines-none")).key("set-machines-none"));
    }
    if is_open {
        lines.push(fields(s, k, None));
    } else {
        let off = of.problem.is_some();
        let add = press(
            s,
            k,
            "set-machines-add",
            i.t("set-machines-add"),
            off,
            move |s, _| s.settings.open = Some(start.clone()),
        );
        lines.push(ends([add]));
    }
    let hint = Some(i.t("set-machines-hint"));
    group(k, "set-machines", i.t("set-machines"), hint, lines)
}

/// The name and the address of a machine: a new one, or `from`.
fn fields(s: &State, k: &Kit, from: Option<&MachineAddress>) -> El {
    let i = &s.i18n;
    let start = form::machine(from.map(|m| m.name.as_str()));
    let (name, address) = from.map_or(("", ""), |m| (&m.name, &m.address));
    let at = |field: &str| format!("{start}{field}");
    let blank = |field: &str, had: &str| s.settings.now(&at(field), had).trim().is_empty();
    let leaves = |c: &Command| matches!(c, Command::EditMachines { .. });
    let off = blank("name", name) || blank("address", address) || s.model.any_leaves(leaves);
    let old = from.cloned();
    let keep = press(
        s,
        k,
        &format!("set-save-{start}"),
        i.t("set-machines-save"),
        off,
        move |s, tx| form::save_machine(s, tx.clock(), old.clone()),
    );
    let of = start.clone();
    let leave = press(
        s,
        k,
        &format!("set-leave-{start}"),
        i.t("set-machines-cancel"),
        false,
        move |s, _| s.settings.give_up(&of),
    );
    let called = i.t("set-machines-name");
    let ssh = i.t("set-machines-address");
    col()
        .w_full()
        .gap(SP_3)
        .child(input(s, k, &at("name"), &called, name, |t| t))
        .child(input(s, k, &at("address"), &ssh, address, |t| {
            t.placeholder("ana@example.com")
        }))
        .child(ends([keep, leave]))
}

fn machine(
    s: &State,
    k: &Kit,
    of: &Machines,
    m: &MachineInfo,
    workers: Option<&MachineWorkersList>,
) -> El {
    let i = &s.i18n;
    let set = &s.model.set;
    let address = MachineAddress {
        name: m.name.clone(),
        address: m.address.clone(),
    };
    let start = form::machine(Some(&m.name));
    let mut lines = Vec::new();
    if s.settings.open.as_ref() == Some(&start) {
        lines.push(fields(s, k, Some(&address)));
    } else {
        lines.push(buttons(s, k, &address));
    }
    let test = Command::TestMachine {
        machine: m.name.clone(),
    };
    if s.model.is_sending(&test) {
        lines.push(faint(k, i.t("set-machines-testing")));
    } else if let Some(found) = set.tests.get(&m.name) {
        lines.push(tested(s, k, found).key(format!("set-tested-{}", m.name)));
    }
    if let Some(found) = set.setups.get(&m.name) {
        lines.push(prepare(s, k, &m.name, found));
    }
    lines.extend(limit(s, k, workers, &m.name));
    lines.extend(tasks(s, k, workers, &m.name));
    for (project, name) in projects(s) {
        let title = i.ta("set-machines-slots", &[("project", name.into())]);
        // One, until somebody says another number.
        let now = m.slots.get(&project).copied().unwrap_or(1);
        let field = format!("slots-{}-{project}/", m.name);
        let to = {
            let machine = m.name.clone();
            move |slots| Command::SetMachineSlots {
                project: project.clone(),
                machine: machine.clone(),
                slots,
            }
        };
        let range = (1, of.max_slots);
        lines.push(number(s, k, &field, (title, None), now, range, to));
    }
    let key = format!("set-machine-{}", m.name);
    let at = Some(m.address.clone());
    group(k, &key, m.name.clone(), at, lines)
}

/// What runs there now and what waits for it, over every project.
fn tasks(s: &State, k: &Kit, of: Option<&MachineWorkersList>, name: &str) -> Option<El> {
    let it = of?.machines.iter().find(|m| m.machine == name)?;
    let all = it.tasks.iter().map(|t| {
        let id = if t.waits {
            "set-machines-queued"
        } else {
            "set-machines-running"
        };
        faint(k, s.i18n.ta(id, &[("task", t.name.as_str().into())]))
    });
    let list = col().key(format!("set-tasks-{name}")).w_full().gap(SP_2);
    (!it.tasks.is_empty()).then(|| list.children(all))
}

fn buttons(s: &State, k: &Kit, m: &MachineAddress) -> El {
    let i = &s.i18n;
    let name = &m.name;
    let key = |what: &str| format!("set-{what}-machine-{name}");
    let test = Command::TestMachine {
        machine: name.clone(),
    };
    let setup = Command::GetMachineSetup {
        machine: name.clone(),
    };
    let edit = MachineEdit::Remove { machine: m.clone() };
    let start = form::machine(Some(name));
    let change = press(
        s,
        k,
        &key("edit"),
        i.t("set-machines-edit"),
        false,
        move |s, _| s.settings.open = Some(start.clone()),
    );
    ends([
        sends(s, k, &key("test"), i.t("set-machines-test"), test),
        sends(s, k, &key("setup"), i.t("set-setup"), setup),
        change,
        doubts(
            s,
            k,
            &key("drop"),
            i.t("set-machines-remove"),
            Command::EditMachines { edit },
        ),
    ])
}

fn tested(s: &State, k: &Kit, found: &MachineTest) -> El {
    let i = &s.i18n;
    let mut good = vec![i.t("set-machines-ok")];
    if found.git && found.cargo {
        good.push(i.t("set-machines-tools"));
    }
    if let Some(free) = found.free {
        let args = [("gb", (free / GIB).into())];
        good.push(i.ta("set-machines-free", &args));
    }
    let lacks = [
        (found.git, "set-machines-no-git"),
        (found.cargo, "set-machines-no-cargo"),
    ];
    let lacks = lacks.into_iter().filter(|(has, _)| !has);
    col()
        .role("status")
        .w_full()
        .gap(SP_2)
        .child(faint(k, good.join(" ")))
        .children(lacks.map(|(_, id)| warns(k, i.t(id))))
}

/// The commands that are missing, to be read and copied. None is run from here.
fn prepare(s: &State, k: &Kit, machine: &str, found: &MachineSetup) -> El {
    let i = &s.i18n;
    let steps = found.steps.iter().enumerate().map(|(n, step)| {
        let known = ["install", "service", "linger"].contains(&step.step.as_str());
        let title = if known {
            i.t(&format!("set-setup-{}", step.step))
        } else {
            step.step.clone()
        };
        if step.done {
            return line(k, title, Some(i.t("set-setup-done")), None);
        }
        let key = format!("set-copy-{machine}-{n}");
        let copy = copies(k, &key, i.t("set-copy-cmd"), step.command.clone());
        let shown = command(k, step.command.clone());
        let both = row().w_full().gap(SP_2).items_center();
        col()
            .w_full()
            .gap(SP_2)
            .child(super::title(k, title))
            .child(both.child(shown).child(copy))
    });
    col()
        .key(format!("set-setup-{machine}"))
        .w_full()
        .gap(SP_3)
        .child(faint(k, i.t("set-setup-hint")))
        .children(steps)
}
