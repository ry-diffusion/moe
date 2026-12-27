//! The task manager: what Moe, its agents and the terminals cost this computer now, and the folders they leave on the disk.

use moe_core::resources::is_hot;
use moe_core::text::fmt_bytes_in;
use moe_i18n::I18n;
use moe_kit::beside::{self as look, Cell, Column, UseRow, note, share, size, use_row};
use moe_kit::button::quiet_icon;
use moe_kit::containers::empty;
use moe_kit::feedback::loading;
use moe_kit::icons;
use moe_proto::{BuildSize, DiskSizes, MachineUse, OwnerKind, OwnerUse, WorktreeInfo};
use rune::{El, Icon, Tx, col};
use rune_kit::{IconButton, Kit};

use crate::account::Loss;
use crate::app::{State, Surface};
use crate::beside::Ask;
use crate::inside::Doubt;
use crate::load::Load;
use crate::manager::{self, count, key_of};
use crate::model::{Patience, Read};
use crate::tree::project_name;
use crate::view::session::{self, question};
use crate::view::{failure, waiting};

const DEEP: u32 = 4;

fn percent(cpu: f32) -> String {
    format!("{cpu:.0}%")
}

fn cell(of: Column, said: String, share: Option<f32>) -> Cell {
    Cell { of, said, share }
}

/// A button of a line. `act` is what it does.
fn does(
    k: &Kit,
    key: String,
    icon: &'static Icon,
    name: String,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let look = IconButton::new(icon).label(name.clone()).on_press(act);
    quiet_icon(k, &key, look).help(name)
}

/// What an owner that has no name of its own is called.
fn name_of(i: &I18n, o: &OwnerUse) -> String {
    match o.kind {
        OwnerKind::Moe => i.t("res-moe"),
        OwnerKind::Jobs => i.t("res-jobs"),
        OwnerKind::Figcraft => i.t("res-figcraft"),
        OwnerKind::Session | OwnerKind::Terminal => o.name.clone(),
        OwnerKind::Stray | OwnerKind::Unknown => {
            let first = o.processes.first();
            let program = first.map_or("", |p| {
                if p.label.is_empty() {
                    &p.name
                } else {
                    &p.label
                }
            });
            let agent = i.t("res-agent");
            if program.is_empty() {
                agent
            } else {
                format!("{agent} · {program}")
            }
        }
    }
}

struct Table<'a> {
    s: &'a State,
    k: &'a Kit,
    used: &'a MachineUse,
    disk: Option<&'a DiskSizes>,
    all: (f64, f64),
}

impl<'a> Table<'a> {
    fn bytes(&self, b: u64) -> String {
        fmt_bytes_in(b, self.s.i18n.lang)
    }

    fn size_of(&self, card: i64) -> Option<u64> {
        let all = &self.disk?.worktrees;
        all.iter().find(|w| w.card == card).map(|w| w.bytes)
    }

    /// The number of the column that sorts.
    fn number(&self, o: &OwnerUse) -> f64 {
        match self.s.inside.manager.by {
            Some(Column::Cpu) => o.cpu.into(),
            Some(Column::Mem) => size(o.mem),
            Some(Column::Disk) | None => 0.0,
        }
    }

    fn sorted(&self, all: impl Iterator<Item = &'a OwnerUse>) -> Vec<(String, &'a OwnerUse)> {
        let i = &self.s.i18n;
        let mut all: Vec<_> = all.map(|o| (name_of(i, o), o)).collect();
        let form = &self.s.inside.manager;
        all.sort_by(|a, b| form.order((&a.0, self.number(a.1)), (&b.0, self.number(b.1))));
        all
    }

    fn of(&self, kind: OwnerKind) -> Vec<(String, &'a OwnerUse)> {
        self.sorted(self.used.owners.iter().filter(move |o| o.kind == kind))
    }

    fn part(&self, name: String, rows: Vec<(String, &OwnerUse)>, to: &mut Vec<El>) {
        if !rows.is_empty() {
            to.push(look::part(self.k, name, None));
        }
        for (name, o) in rows {
            self.owner(name, o, to);
        }
    }

    fn owner(&self, name: String, o: &OwnerUse, to: &mut Vec<El>) {
        let (s, k, i) = (self.s, self.k, &self.s.i18n);
        let key = key_of(o);
        let open = s.inside.manager.open.contains(&key);
        let ends = match o.kind {
            OwnerKind::Session => {
                let of = o.clone();
                Some(does(
                    k,
                    format!("use-stop-{key}"),
                    &icons::STOP,
                    i.t("res-stop"),
                    move |s: &mut State, _: &mut Tx| manager::stop(s, &of),
                ))
            }
            OwnerKind::Stray => o.processes.first().filter(|p| p.can_end).map(|p| {
                let (p, name, many) = (p.clone(), name.clone(), o.processes.len());
                does(
                    k,
                    format!("use-end-{}", p.pid),
                    &icons::X,
                    i.t("res-kill"),
                    move |s: &mut State, _: &mut Tx| manager::end(s, &p, name.clone(), many),
                )
            }),
            _ => None,
        };
        let line = UseRow {
            name,
            open: Some(open),
            hot: is_hot(o.mem, s.model.beside.streak(&key)),
            cells: vec![
                cell(
                    Column::Cpu,
                    percent(o.cpu),
                    Some(share(o.cpu.into(), self.all.0)),
                ),
                cell(
                    Column::Mem,
                    self.bytes(o.mem),
                    Some(share(size(o.mem), self.all.1)),
                ),
                cell(Column::Disk, String::new(), None),
            ],
            ends: ends.into_iter().collect(),
            ..UseRow::default()
        };
        let row = use_row(k, format!("use-{key}"), line);
        let turned = key.clone();
        to.push(row.on_press(move |s: &mut State| s.inside.manager.turn(&turned)));
        if open {
            self.processes(o, to);
        }
    }

    fn processes(&self, o: &OwnerUse, to: &mut Vec<El>) {
        let (k, i) = (self.k, &self.s.i18n);
        for (n, p) in o.processes.iter().enumerate() {
            // A stray one ends from its own line.
            let can = p.can_end && !(n == 0 && o.kind == OwnerKind::Stray);
            let end = can.then(|| {
                let (of, many) = (p.clone(), count(&o.processes, n));
                does(
                    k,
                    format!("use-end-{}", p.pid),
                    &icons::X,
                    i.t("res-kill"),
                    move |s: &mut State, _: &mut Tx| manager::end(s, &of, of.name.clone(), many),
                )
            });
            let name = if p.label.is_empty() {
                &p.name
            } else {
                &p.label
            };
            let name = if p.depth > DEEP {
                format!("↳ {} {name}", p.depth)
            } else {
                name.clone()
            };
            let line = UseRow {
                name,
                depth: 1 + usize::try_from(p.depth.min(DEEP)).unwrap_or_default(),
                small: true,
                cells: vec![
                    cell(Column::Cpu, percent(p.cpu), None),
                    cell(Column::Mem, self.bytes(p.mem), None),
                    cell(Column::Disk, String::new(), None),
                ],
                help: Some(format!("{} · pid {}", p.name, p.pid)),
                ends: end.into_iter().collect(),
                ..UseRow::default()
            };
            to.push(use_row(k, format!("process-{}", p.pid), line));
        }
    }

    /// The sessions under their projects, whose place follows the order as well.
    fn sessions(&self, to: &mut Vec<El>) {
        let mut projects: Vec<(String, Vec<&OwnerUse>)> = Vec::new();
        for o in &self.used.owners {
            if o.kind != OwnerKind::Session {
                continue;
            }
            let path = o.project.as_deref().unwrap_or_default();
            let name = project_name(path, self.s.model.grouped());
            match projects.iter_mut().find(|p| p.0 == name) {
                Some(p) => p.1.push(o),
                None => projects.push((name, vec![o])),
            }
        }
        let whole = |all: &[&OwnerUse]| all.iter().map(|o| self.number(o)).sum::<f64>();
        let form = &self.s.inside.manager;
        projects.sort_by(|a, b| form.order((&a.0, whole(&a.1)), (&b.0, whole(&b.1))));
        for (name, all) in projects {
            self.part(name, self.sorted(all.into_iter()), to);
        }
    }

    fn worktrees(&self, to: &mut Vec<El>) {
        let (s, k, i) = (self.s, self.k, &self.s.i18n);
        let form = &s.inside.manager;
        let name = |w: &WorktreeInfo| format!("{} · {}", w.code, w.branch);
        let weight = |w: &WorktreeInfo| size(self.size_of(w.card).unwrap_or_default());
        let mut all: Vec<_> = self.used.worktrees.iter().collect();
        all.sort_by(|a, b| form.order((&name(a), weight(a)), (&name(b), weight(b))));
        if all.is_empty() {
            return;
        }
        to.push(look::part(k, i.t("res-worktrees"), None));
        to.push(note(k, i.t("res-apparent")));
        for w in all {
            let why = i.t(if w.done {
                "res-remove"
            } else {
                "res-remove-open"
            });
            let of = w.clone();
            let remove = IconButton::new(&icons::X)
                .label(i.t("res-remove"))
                .disabled(!w.done)
                .on_press(move |s: &mut State| manager::remove(s, &of));
            let remove = quiet_icon(k, &format!("use-remove-{}", w.card), remove).help(why);
            let bytes = self
                .size_of(w.card)
                .map_or_else(String::new, |b| self.bytes(b));
            let line = UseRow {
                name: name(w),
                cells: vec![cell(Column::Disk, bytes, None)],
                ends: vec![remove],
                ..UseRow::default()
            };
            to.push(use_row(k, format!("worktree-{}", w.card), line));
        }
    }

    fn builds(&self, disk: &DiskSizes, to: &mut Vec<El>) {
        let (s, k, i) = (self.s, self.k, &self.s.i18n);
        to.push(look::part(k, i.t("res-builds"), None));
        to.push(note(k, i.t("res-builds-hint")));
        if disk.builds.is_empty() {
            to.push(note(k, i.t("res-builds-none")));
            return;
        }
        let name = |b: &BuildSize| {
            let project = project_name(&b.project, s.model.grouped());
            let code = b.card.map(|c| {
                let all = &self.used.worktrees;
                let known = all.iter().find(|w| w.card == c).map(|w| w.code.clone());
                known.unwrap_or_else(|| format!("#{c}"))
            });
            match (b.kind.as_str(), code) {
                ("shared", _) => i.t("res-build-shared"),
                ("integrate", _) => format!("{project} · {}", i.t("res-build-integrate")),
                (_, Some(code)) => format!("{project} · {code}"),
                _ => format!("{project} · {}", i.t("res-build-project")),
            }
        };
        let form = &s.inside.manager;
        let mut all: Vec<_> = disk.builds.iter().map(|b| (name(b), b)).collect();
        // What gives most back is first, whatever the column.
        all.sort_by(|a, b| match form.by {
            None => form.order((&a.0, 0.0), (&b.0, 0.0)),
            Some(_) => {
                let most = b.1.freed.cmp(&a.1.freed).then_with(|| a.0.cmp(&b.0));
                if form.flipped { most.reverse() } else { most }
            }
        });
        let line = |name, occupied, freed| UseRow {
            name,
            cells: vec![
                cell(Column::Mem, occupied, None),
                cell(Column::Disk, freed, None),
            ],
            ..UseRow::default()
        };
        let head = UseRow {
            small: true,
            ..line(String::new(), i.t("res-occupied"), i.t("res-freed"))
        };
        to.push(use_row(k, "builds-head".into(), head));
        for (n, (name, b)) in all.into_iter().enumerate() {
            let line = UseRow {
                help: Some(b.dir.clone()),
                ..line(name, self.bytes(b.occupied), self.bytes(b.freed))
            };
            to.push(use_row(k, format!("build-{n}"), line));
        }
        let total = UseRow {
            strong: true,
            ..line(
                i.t("res-builds-total"),
                self.bytes(disk.builds_total),
                String::new(),
            )
        };
        to.push(use_row(k, "builds-total".into(), total));
    }

    fn lines(&self) -> Vec<El> {
        let (s, k, i) = (self.s, self.k, &self.s.i18n);
        let mut to = Vec::new();
        let sizes = self.disk.map(|d| d.worktrees.iter().map(|w| w.bytes).sum());
        let sum = |of: fn(&OwnerUse) -> f32| self.used.owners.iter().map(of).sum::<f32>();
        let total = UseRow {
            name: i.t("res-total"),
            strong: true,
            cells: vec![
                cell(Column::Cpu, percent(sum(|o| o.cpu)), None),
                cell(
                    Column::Mem,
                    self.bytes(self.used.owners.iter().map(|o| o.mem).sum()),
                    None,
                ),
                cell(
                    Column::Disk,
                    sizes.map_or_else(String::new, |b| self.bytes(b)),
                    None,
                ),
            ],
            ..UseRow::default()
        };
        to.push(use_row(k, "use-total".into(), total));
        let form = &s.inside.manager;
        let head = |key, name: &str, by: manager::Sort| {
            let on = (form.by == by).then(|| form.is_down());
            look::sorts(k, key, i.t(name), by, on)
                .on_press(move |s: &mut State| s.inside.manager.sort(by))
        };
        to.push(look::heads(
            k,
            vec![
                head("use-by-name", "res-name", None),
                head("use-by-cpu", "res-cpu", Some(Column::Cpu)),
                head("use-by-mem", "res-ram", Some(Column::Mem)),
                head("use-by-disk", "res-disk", Some(Column::Disk)),
            ],
        ));
        // Moe itself is not work one picks: it stays first.
        for kind in [OwnerKind::Moe, OwnerKind::Jobs] {
            for (name, o) in self.of(kind) {
                self.owner(name, o, &mut to);
            }
        }
        let own = to.len();
        self.sessions(&mut to);
        for (kind, name) in [
            (OwnerKind::Terminal, "res-terminals"),
            (OwnerKind::Figcraft, "res-figcraft"),
            (OwnerKind::Stray, "res-strays"),
        ] {
            self.part(i.t(name), self.of(kind), &mut to);
        }
        if to.len() == own {
            to.push(empty(
                k,
                "use-empty",
                &icons::TREE_STRUCTURE,
                i.t("res-empty"),
                None,
            ));
            to.push(look::hint(k, i.t("res-empty-hint")));
        }
        self.worktrees(&mut to);
        to
    }
}

/// How large the folders are is asked for by the person: it reads all of them.
fn disk(s: &State, t: &Table, to: &mut Vec<El>) {
    let (k, i) = (t.k, &s.i18n);
    let load = s.model.beside.get(&Ask::Disk).map(|f| &f.load);
    let busy = load.is_some_and(|l| l.waiting_for().is_some());
    let measure = || {
        let b = rune_kit::Button::new(i.t("res-measure"))
            .on_press(|s: &mut State, tx: &mut Tx| manager::measure(s, tx.clock()));
        look::parts(vec![look::buttons(vec![moe_kit::button::button(
            k,
            "use-measure",
            b,
        )])])
    };
    if let Some(error) = load.and_then(Load::error) {
        let read = Read::Beside(Ask::Disk);
        to.push(failure(s, k, "disk-failed", "use-disk-failed", error, read));
    }
    if let Some(d) = t.disk {
        t.builds(d, to);
    }
    to.push(if busy {
        look::waits(k, i.t("res-measuring")).key("use-measuring")
    } else {
        measure()
    });
}

pub(super) fn body(s: &State, k: &Kit, _: &mut Vec<El>, key: &str) -> El {
    let read = || Read::Beside(Ask::Use);
    let fetch = s.model.beside.get(&Ask::Use);
    let error = fetch.and_then(|f| f.load.error());
    let slow = fetch.is_some_and(|f| f.patience == Patience::Slow);
    let mut all = Vec::new();
    if let Some(error) = error {
        all.push(failure(s, k, "use-failed", "use-failed", error, read()));
    }
    if let Some(used) = s.model.beside.used() {
        let cpu = used.owners.iter().map(|o| -> f64 { o.cpu.into() }).sum();
        let mem = used.owners.iter().map(|o| size(o.mem)).sum();
        let t = Table {
            s,
            k,
            used,
            disk: s.model.beside.disk(),
            all: (cpu, mem),
        };
        all.extend(t.lines());
        disk(s, &t, &mut all);
    } else if error.is_none() {
        all.push(match fetch.map(|f| f.patience) {
            _ if slow => waiting(s, k, "use-slow", "use-slow", read()),
            Some(Patience::Waiting) => look::parts(vec![loading(k)]),
            _ => col(),
        });
    }
    look::scrolls(&format!("use-{key}"), look::lines(all))
}

/// The question before something ends.
pub(in crate::view) fn doubt(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let (title, lost, yes) = match &s.inside.doubt {
        Some(Doubt::End {
            pid, shown, count, ..
        }) => (
            "res-kill-title",
            i.ta(
                "res-kill-body",
                &[
                    ("name", shown.as_str().into()),
                    ("pid", pid.to_string().into()),
                    ("count", count.to_string().into()),
                ],
            ),
            "res-kill",
        ),
        Some(Doubt::Stop { title, .. }) => (
            "res-stop-title",
            i.ta("res-stop-body", &[("title", title.as_str().into())]),
            "res-stop",
        ),
        Some(Doubt::Remove { code, .. }) => (
            "res-remove-title",
            i.ta("res-remove-body", &[("card", code.as_str().into())]),
            "res-remove",
        ),
        Some(Doubt::Forget { title, .. }) => (
            "view-remove-title",
            i.ta("view-remove-body", &[("title", title.as_str().into())]),
            "view-remove",
        ),
        Some(Doubt::Leave) => (
            "account-leave-title",
            i.t("account-leave-body"),
            "account-leave",
        ),
        Some(Doubt::Account(Loss::Computer { name, .. })) => (
            "own-computer-title",
            i.ta("own-computer-lost", &[("name", name.as_str().into())]),
            "own-remove",
        ),
        Some(Doubt::Account(Loss::Person { name, .. })) => (
            "own-person-title",
            i.ta("own-person-lost", &[("name", name.as_str().into())]),
            "own-person-erase",
        ),
        None => ("res-kill-title", String::new(), "res-kill"),
    };
    let ask = session::Ask {
        surface: Surface::Doubt,
        key: "doubt",
        title: i.t(title),
        lost,
        yes: i.t(yes),
        act: |s, tx| crate::inside::yes(s, tx.clock()),
        danger: true,
    };
    let back = "use-by-name".into();
    question(s, k, layer, window, ask, s.inside.doubt.is_some(), back);
}
