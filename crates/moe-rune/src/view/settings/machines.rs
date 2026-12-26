//! The machines: what each one is doing and what holds it, in words, the projects on it, and its limits (card MOE-1233).

use moe_core::machines::{ProjectLoad, Usage, tasks_effect, tasks_line, wait_words};
use moe_i18n::Value;
use moe_kit::button::quiet;
use moe_kit::settings::{command, ends, group, line, said};
use moe_kit::{IC_CARET, SP_1, SP_2, SP_3, SP_4, icons};
use moe_proto::{
    Command, MachineAddress, MachineEdit, MachineInfo, MachineSetup, MachineTask, MachineTest,
    MachineWorkers, MachineWorkersList, Machines, Preference,
};
use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, Kit};

use super::{
    Ask, Sheet, State, To, copies, doubts, faint, form, input, number, press, projects, sends,
    shown, stale, warns,
};
use super::{main_press, picks};
use crate::machines::{self, HERE};
use crate::sheets::PROJECT_MAX;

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
    out.extend(workers.and_then(|w| holding(s, k, w)));
    out.push(here(s, k, of, workers));
    for m in &of.machines {
        out.push(machine(s, k, m, workers));
    }
    out.push(others(s, k, of));
    out
}

/// What holds somebody back now, before everything else: a person who changes a limit starts by the one that matters.
fn holding(s: &State, k: &Kit, of: &MachineWorkersList) -> Option<El> {
    let asks = of.machines.iter().filter(|m| m.load().asks());
    let lines = asks.map(|m| {
        let is = m.load().states().into_iter().next();
        let why = is.map(|is| machines::state(s, &m.machine, &is));
        let title = line(k, title_of(s, &m.machine), None, None);
        let why = why.map(|w| said(k, w, k.c.warning.fg));
        col().w_full().gap(SP_1).child(title).children(why)
    });
    let lines: Vec<El> = lines.collect();
    let title = s.i18n.t("set-machines-holding");
    (!lines.is_empty()).then(|| group(k, "set-holding", title, None, lines))
}

/// The name of a machine as a title.
fn title_of(s: &State, name: &str) -> String {
    let name = machines::called(s, name);
    let mut all = name.chars();
    let first = all.next().map(char::to_uppercase);
    if name == machines::called(s, HERE) {
        first.into_iter().flatten().chain(all).collect()
    } else {
        name
    }
}

/// How the machine is, in words: whether there is room, and how busy it is.
fn state(s: &State, k: &Kit, m: &MachineWorkers) -> El {
    let load = m.load();
    let asks = load.asks();
    let says = load.states().into_iter().enumerate().map(|(n, is)| {
        let ink = if asks { k.c.warning.fg } else { k.c.text_base };
        let font = if n == 0 { k.ty.ui_medium } else { k.ty.ui };
        let words = machines::state(s, &m.machine, &is);
        text(words).font(font).color(ink).wrap().w_full()
    });
    let busy = match m.usage {
        Some(u) => usage(s, &u),
        None => s.i18n.t("set-machines-unmeasured"),
    };
    col()
        .key(format!("set-state-{}", m.machine))
        .role("status")
        .w_full()
        .gap(SP_1)
        .children(says)
        .child(faint(k, busy))
}

fn usage(s: &State, u: &Usage) -> String {
    let i = &s.i18n;
    let gb = |bytes: u64| bytes / GIB;
    let args = [
        ("cpu", u.cpu.into()),
        ("free", gb(u.memory_free).into()),
        ("total", gb(u.memory_total).into()),
    ];
    let disk = u.disk_free.map(|free| {
        let args = [("gb", gb(free).into())];
        i.ta("set-machines-usage-disk", &args)
    });
    let all = [Some(i.ta("set-machines-usage", &args)), disk];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// A limit whose hint says what the number that is typed does at once.
fn limit(
    s: &State,
    k: &Kit,
    field: &str,
    words: (String, String),
    now: u32,
    range: (u32, u32),
    does: impl Fn(u32) -> String,
    to: impl Fn(u32) -> Command + Clone + 'static,
) -> El {
    let typed = s.settings.typed(field, &now.to_string());
    let typed = typed.and_then(|t| t.trim().parse().ok());
    let (title, hint) = words;
    let hint = typed.map_or(hint, does);
    number(s, k, field, (title, Some(hint)), now, range, to)
}

fn agents(s: &State, k: &Kit, of: Option<&MachineWorkersList>, name: &str) -> Option<El> {
    let i = &s.i18n;
    let it = on(of, name)?;
    let machine = name.to_string();
    let to = move |limit| Command::SetMachineWorkerLimit {
        machine: machine.clone(),
        limit,
    };
    let field = machines::of_machine(name);
    let words = (i.t("set-workers"), i.t("set-workers-hint"));
    let does = |n| machines::effect(s, name, &it.load().with_limit(n));
    let range = (0, WORKERS);
    Some(limit(s, k, &field, words, it.limit, range, does, to))
}

fn on<'a>(of: Option<&'a MachineWorkersList>, name: &str) -> Option<&'a MachineWorkers> {
    of?.machines.iter().find(|m| m.machine == name)
}

fn here(s: &State, k: &Kit, of: &Machines, workers: Option<&MachineWorkersList>) -> El {
    let i = &s.i18n;
    let this = &of.this_computer;
    let both = |id: &str| (i.t(id), i.t(&format!("{id}-hint")));
    let set = |preference| Command::SetPreference { preference };
    let it = on(workers, HERE);
    let mut lines: Vec<El> = it.map(|m| state(s, k, m)).into_iter().collect();
    lines.extend(it.into_iter().flat_map(|m| busy(s, k, m)));
    lines.extend(agents(s, k, workers, HERE));
    let waits = |why: &str| it.map_or(0, |m| waiting(m, |t| t.wait.as_deref() == Some(why)));
    let (heavy, gates) = (waits("tasks"), waits("checks"));
    lines.push(limit(
        s,
        k,
        "heavy-slots",
        both("set-heavy-slots"),
        this.heavy_slots,
        (1, this.max_heavy_slots),
        |n| tasks_effect(i, heavy, this.heavy_slots, n),
        move |n| set(Preference::HeavySlots(n)),
    ));
    lines.extend(it.and_then(|m| tasks(s, k, m)));
    lines.push(limit(
        s,
        k,
        "gate-slots",
        both("set-gate-slots"),
        this.gate_slots,
        (1, this.max_gate_slots),
        |n| tasks_effect(i, gates, this.gate_slots, n),
        move |n| set(Preference::GateSlots(n)),
    ));
    lines.push(number(
        s,
        k,
        "build-cores",
        (i.t("set-build-cores"), Some(i.t("set-build-cores-hint"))),
        this.build_cores,
        (0, this.cores),
        move |n| set(Preference::BuildCores(n)),
    ));
    lines.extend(it.and_then(|m| rest(s, k, m)));
    let cores = i.ta("set-cores", &[("n", this.cores.into())]);
    let title = title_of(s, HERE);
    group(k, "set-this-computer", title, Some(cores), lines)
}

/// The projects at work on it, or that want to be.
fn busy(s: &State, k: &Kit, m: &MachineWorkers) -> Vec<El> {
    let all = m.projects.iter().flatten().filter(|p| at_work(m, p));
    all.map(|p| brief(s, k, m, Some(p), &p.project)).collect()
}

/// How many of its tasks are like this.
fn waiting(m: &MachineWorkers, like: impl Fn(&MachineTask) -> bool) -> u32 {
    let n = m.tasks.iter().filter(|t| like(t)).count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn at_work(m: &MachineWorkers, p: &ProjectLoad) -> bool {
    let its = |t: &MachineTask| t.project.as_ref() == Some(&p.project);
    p.is_active() || m.tasks.iter().any(its)
}

/// The other projects, closed until somebody looks: the ones with nothing going on, and the ones of another machine, to be brought here.
fn rest(s: &State, k: &Kit, m: &MachineWorkers) -> Option<El> {
    let here = m.projects.as_ref()?;
    let load = |path: &str| here.iter().find(|p| p.project == path);
    let mut all = projects(s);
    all.retain(|(path, _)| load(path).is_none_or(|p| !at_work(m, p)));
    all.sort_by_key(|(path, _)| load(path).is_none());
    if all.is_empty() {
        return None;
    }
    let args = [("n", all.len().into())];
    // "Others" of a machine nobody uses would say that somebody does.
    let elsewhere = all.iter().all(|(path, _)| load(path).is_none());
    let words = if elsewhere {
        "set-machines-elsewhere"
    } else {
        "set-machines-others"
    };
    let words = s.i18n.ta(words, &args);
    let key = format!("set-others-{}", m.machine);
    let (open, head) = folds(s, k, &key, words);
    let each = all.iter().filter(|_| open).map(|(path, _)| {
        let its = load(path);
        brief(s, k, m, its, path)
    });
    let each: Vec<El> = each.collect();
    Some(col().w_full().gap(SP_4).child(head).children(each))
}

/// A line that opens and closes what is under it.
fn folds(s: &State, k: &Kit, key: &str, words: String) -> (bool, El) {
    let open = s.settings.machines.open.contains(key);
    let caret = if open {
        &icons::CARET_DOWN
    } else {
        &icons::CARET_RIGHT
    };
    let of = key.to_string();
    let look = Button::new(words)
        .leading(icon(caret, IC_CARET).color(k.c.icon_muted))
        .on_press(move |s: &mut State| {
            let all = &mut s.settings.machines.open;
            if !all.remove(&of) {
                all.insert(of.clone());
            }
        });
    (open, row().child(quiet(k, key, look).expanded(open)))
}

/// How many workers a project has on machine `m`, of how many, and what holds it.
fn has(s: &State, m: &MachineWorkers, its: Option<&ProjectLoad>, path: &str) -> Option<String> {
    let i = &s.i18n;
    its.map(|p| {
        let args = [
            ("n", p.taken.into()),
            ("limit", p.limit.into()),
            ("waiting", p.waiting.into()),
        ];
        let count = i.ta("set-project-workers", &args);
        // Who waits is told which limit it is.
        let hold = m.load().hold(path).filter(|_| p.waiting > 0);
        let hold = hold.map(|h| {
            i.ta(
                "machine-waits",
                &[("why", machines::hold(s, &m.machine, &h).into())],
            )
        });
        [Some(count), hold]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(". ")
    })
}

/// A project on the page of a machine: what it has there. Its machine and its limits are its own settings.
fn brief(s: &State, k: &Kit, m: &MachineWorkers, its: Option<&ProjectLoad>, path: &str) -> El {
    let (of, key) = (path.to_string(), format!("{}-{path}", m.machine));
    let set =
        Button::new(s.i18n.t("set-project-open")).on_press(move |s: &mut State, tx: &mut Tx| {
            crate::board::set_up(s, tx.clock(), &of);
        });
    let set = quiet(k, &format!("set-open-{key}"), set);
    let said = has(s, m, its, path);
    let name = crate::project::name(s, path);
    row()
        .key(format!("set-project-{key}"))
        .w_full()
        .child(line(k, name, said, Some(set)))
}

/// Where a project runs and how much of it, on the page of its settings.
pub(in crate::view) fn of_project(s: &State, k: &Kit, layer: &mut Vec<El>, path: &str) -> Vec<El> {
    let set = &s.model.set;
    let read = shown(s, k, &set.machines, Ask::Machines);
    let both = read.and_then(|of| Ok((of, shown(s, k, &set.workers, Ask::Workers)?)));
    let (of, workers) = match both {
        Ok(both) => both,
        Err(until) => return until,
    };
    let load = |m: &MachineWorkers| {
        let mut all = m.projects.iter().flatten();
        all.find(|p| p.project == path).cloned()
    };
    let its = workers.machines.iter().find_map(|m| Some((m, load(m)?)));
    // One with no worker yet is of this computer.
    let here = || workers.machines.first().map(|m| (m, None));
    let its = its.map(|(m, p)| (m, Some(p))).or_else(here);
    let its = its.map(|(m, p)| project(s, k, layer, of, m, p.as_ref(), path));
    its.into_iter().collect()
}

/// The machine of a project, and its limits.
fn project(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    of: &Machines,
    m: &MachineWorkers,
    its: Option<&ProjectLoad>,
    path: &str,
) -> El {
    let i = &s.i18n;
    let said = has(s, m, its, path);
    let picks = place(s, k, layer, of, m, path, &i.t("project-machine"));
    let mut lines = vec![line(k, i.t("project-machine"), said, picks)];
    if let Some(p) = its {
        let to = {
            let project = path.to_string();
            move |limit| Command::SetWorkerLimit {
                project: project.clone(),
                limit,
            }
        };
        let words = (i.t("set-workers"), i.t("set-project-limit-hint"));
        let does = |n| machines::effect(s, &m.machine, &m.load().with_project_limit(path, n));
        let field = machines::of_project(path);
        let range = (1, PROJECT_MAX);
        lines.push(limit(s, k, &field, words, p.limit, range, does, to));
    }
    if let Some(info) = of.machines.iter().find(|i| i.name == m.machine) {
        // One, until somebody says another number.
        let now = info.slots.get(path).copied().unwrap_or(1);
        let field = format!("slots-{}-{path}/", m.machine);
        let (project, machine) = (path.to_string(), m.machine.clone());
        let to = move |slots| Command::SetMachineSlots {
            project: project.clone(),
            machine: machine.clone(),
            slots,
        };
        let words = (i.t("set-heavy-slots"), i.t("set-heavy-slots-hint"));
        let its = |t: &MachineTask| {
            t.project.as_deref() == Some(path) && t.wait.as_deref() == Some("tasks")
        };
        let waits = waiting(m, its);
        let does = |n| tasks_effect(i, waits, now, n);
        let range = (1, of.max_slots);
        lines.push(limit(s, k, &field, words, now, range, does, to));
    }
    col()
        .key(format!("set-project-{}-{path}", m.machine))
        .w_full()
        .gap(SP_3)
        .children(lines)
}

/// Where the project runs, and the menu that changes it. With workers at work it asks first.
fn place(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    of: &Machines,
    m: &MachineWorkers,
    path: &str,
    title: &str,
) -> Option<El> {
    let (now, working) = lives(s, path)?;
    if of.machines.is_empty() {
        return None;
    }
    let names = std::iter::once(HERE).chain(of.machines.iter().map(|m| m.name.as_str()));
    let all = names.map(|n| (n.to_string(), title_of(s, n))).collect();
    let key = format!("set-of-place-{}-{path}", m.machine);
    let to = |machine: String| {
        let asks = working > 0 && machine != now;
        let machine = Some(machine).filter(|m| m != HERE);
        let command = Command::SetTaskPlace {
            project: path.to_string(),
            machine,
        };
        if asks {
            To::Ask(command)
        } else {
            To::Write(command)
        }
    };
    Some(picks(s, k, layer, &key, title, &now, all, to))
}

/// The machine a project is on, and how many workers it has there now.
fn lives(s: &State, path: &str) -> Option<(String, u32)> {
    let all = &s.model.set.workers.shown()?.machines;
    all.iter().find_map(|m| {
        let its = m.projects.iter().flatten().find(|p| p.project == path)?;
        Some((m.machine.clone(), its.running))
    })
}

/// What the question before a project goes to another machine says besides its name.
pub(super) fn moves(s: &State, command: Option<&Command>) -> Vec<(&'static str, Value<'static>)> {
    let Some(Command::SetTaskPlace { project, machine }) = command else {
        return Vec::new();
    };
    let to = machines::called(s, machine.as_deref().unwrap_or(HERE));
    let n = lives(s, project).map_or(0, |l| l.1);
    vec![("machine", to.into()), ("n", n.into())]
}

fn others(s: &State, k: &Kit, of: &Machines) -> El {
    let i = &s.i18n;
    let start = form::machine(None);
    let mut lines = Vec::new();
    if let Some(path) = &of.problem {
        // What cannot be read is not written over.
        let words = i.ta("set-machines-broken", &[("path", path.as_str().into())]);
        lines.push(warns(k, words).key("set-machines-broken"));
    } else if of.machines.is_empty() {
        lines.push(faint(k, i.t("set-machines-none")).key("set-machines-none"));
    }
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
    let hint = Some(i.t("set-machines-hint"));
    group(k, "set-machines", i.t("set-machines"), hint, lines)
}

/// The form that is open: a new machine, or one of the list.
pub(super) fn sheet(s: &State, k: &Kit) -> Option<Sheet> {
    let open = s.settings.open.as_ref()?;
    if *open == form::machine(None) {
        return Some(fields(s, k, None));
    }
    let of = s.model.set.machines.shown()?;
    let m = of.machines.iter();
    let m = m
        .filter(|m| *open == form::machine(Some(&m.name)))
        .next_back()?;
    let from = MachineAddress {
        name: m.name.clone(),
        address: m.address.clone(),
    };
    Some(fields(s, k, Some(&from)))
}

/// The name and the address of a machine: a new one, or `from`.
fn fields(s: &State, k: &Kit, from: Option<&MachineAddress>) -> Sheet {
    let i = &s.i18n;
    let start = form::machine(from.map(|m| m.name.as_str()));
    let (name, address) = from.map_or(("", ""), |m| (&m.name, &m.address));
    let at = |field: &str| format!("{start}{field}");
    let blank = |field: &str, had: &str| s.settings.now(&at(field), had).trim().is_empty();
    let leaves = |c: &Command| matches!(c, Command::EditMachines { .. });
    let off = blank("name", name) || blank("address", address) || s.model.any_leaves(leaves);
    let old = from.cloned();
    let keep = main_press(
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
    let lines = vec![
        input(s, k, &at("name"), &called, name, |t| t),
        input(s, k, &at("address"), &ssh, address, |t| {
            t.placeholder("ana@example.com")
        }),
    ];
    let (title, back) = match from {
        Some(m) => (m.name.clone(), format!("set-edit-machine-{}", m.name)),
        None => (i.t("set-machines-add"), "set-machines-add".into()),
    };
    Sheet {
        start,
        title,
        back,
        lines,
        ends: ends([leave, keep]),
    }
}

fn machine(s: &State, k: &Kit, m: &MachineInfo, workers: Option<&MachineWorkersList>) -> El {
    let i = &s.i18n;
    let set = &s.model.set;
    let address = MachineAddress {
        name: m.name.clone(),
        address: m.address.clone(),
    };
    let it = on(workers, &m.name);
    let mut lines: Vec<El> = it.map(|m| state(s, k, m)).into_iter().collect();
    lines.extend(it.into_iter().flat_map(|m| busy(s, k, m)));
    lines.extend(agents(s, k, workers, &m.name));
    lines.extend(it.and_then(|m| tasks(s, k, m)));
    lines.extend(it.and_then(|m| rest(s, k, m)));
    lines.push(buttons(s, k, &address));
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
    let key = format!("set-machine-{}", m.name);
    let at = Some(m.address.clone());
    group(k, &key, m.name.clone(), at, lines)
}

/// The builds and tests there, in one line that opens into the list: over every project, what runs and then what waits.
fn tasks(s: &State, k: &Kit, m: &MachineWorkers) -> Option<El> {
    let i = &s.i18n;
    let (waits, runs): (Vec<_>, Vec<_>) = m.tasks.iter().partition(|t| t.waits);
    let waits: Vec<&str> = waits
        .iter()
        .map(|t| t.wait.as_deref().unwrap_or_default())
        .collect();
    let count = u32::try_from(runs.len()).unwrap_or(u32::MAX);
    if m.tasks.is_empty() {
        return None;
    }
    let (said, why) = tasks_line(i, count, &waits);
    let args = [("line", said.into())];
    let words = i.ta("set-machines-tasks", &args);
    let key = format!("set-tasks-{}", m.machine);
    let (open, head) = folds(s, k, &key, words);
    let all = m.tasks.iter().filter(|_| open).map(|t| {
        let id = if t.waits {
            "set-machines-queued"
        } else {
            "set-machines-running"
        };
        let said = i.ta(id, &[("task", t.name.as_str().into())]);
        let why = t.wait.as_deref().and_then(|w| wait_words(i, w));
        let said = [Some(said), why].into_iter().flatten();
        faint(k, said.collect::<Vec<_>>().join(" · "))
    });
    let list = col().w_full().gap(SP_2);
    // A button is one line: the reason goes under it, where it can take another.
    let why = why.map(|w| faint(k, w));
    Some(list.child(head).children(why).children(all))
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
