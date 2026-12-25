//! Settings → Machines (card #917): the computers that run tasks over SSH (ADR 0124). The list is the user's private `task-hosts.toml`,
//! read again every [`REFRESH`] while the page is on display, so a change made by hand shows too. Drawing the page touches no network: only
//! "Test connection" does. What runs on a machine comes from the tasks view the composer's item reads.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui::{AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Task, WeakEntity, Window, div, px};
use moe_core::tasks::record::State;
use moe_core::tasks::view::TasksView;
use moe_host::run_task::remote::{self, Hosts, Probe, ProbeError};
use moe_i18n::I18n;

use moe_daemon::machines_file::{self, Change, Machine, WriteError};
use crate::theme::Pal;

const REFRESH: Duration = Duration::from_secs(2);

type ProbeFn = Arc<dyn Fn(&str) -> Result<Probe, ProbeError> + Send + Sync>;

/// What the page reads and asks from outside; a test gives its own.
#[derive(Clone)]
pub struct Source {
    pub path: PathBuf,
    pub tasks: fn() -> TasksView,
    pub probe: ProbeFn,
}

impl Source {
    fn system() -> Self {
        Self { path: remote::hosts_path(), tasks: moe_host::run_task::status::view, probe: Arc::new(|target| remote::probe("ssh", target, remote::PROBE_LIMIT)) }
    }
}

enum Tested {
    Asking,
    Said(Result<Probe, ProbeError>),
}

/// A machine by the name the user reads: the one in their list, or this computer.
pub(crate) fn machine_name(i: &I18n, machine: &str) -> String {
    match machine {
        remote::LOCAL if cfg!(target_os = "macos") => i.t("set-machines-this-mac"),
        remote::LOCAL => i.t("this-computer"),
        _ => machine.to_string(),
    }
}

/// The open form: a new machine, or the one being changed.
struct Form {
    from: Option<Machine>,
}

pub struct MachinesSection {
    i18n: Arc<I18n>,
    pub(crate) source: Source,
    /// How each card is written (`Ui::card_codes`), given by [`item`].
    codes: HashMap<i64, String>,
    /// The projects of the sidebar, given by [`item`].
    projects: Vec<PathBuf>,
    /// The workers building now, by machine, given by [`item`].
    workers: HashMap<String, i64>,
    /// The window, given by [`item`]: a new limit is a change of the board, and Autopilot looks at it.
    app: Option<WeakEntity<crate::app::Moe>>,
    /// The file as last read; None before the first read.
    list: Option<Result<Hosts, String>>,
    form: Option<Form>,
    name: Entity<InputState>,
    address: Entity<InputState>,
    /// The machine whose removal waits for a yes.
    removing: Option<Machine>,
    error: Option<WriteError>,
    saving: bool,
    /// By name, with the address that was tested: a changed address makes the answer old.
    tested: HashMap<String, (String, Tested)>,
    refresh: Option<Task<()>>,
}

impl MachinesSection {
    pub fn new(i18n: Arc<I18n>, source: Source, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("devbox-1"));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("user@example.com"));
        for input in [&name, &address] {
            cx.subscribe(input, |this, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.submit(cx);
                }
            })
            .detach();
        }
        Self { i18n, source, codes: HashMap::new(), projects: vec![], workers: HashMap::new(), app: None, list: None, form: None, name, address, removing: None, error: None, saving: false, tested: HashMap::new(), refresh: None }
    }

    /// Reads the file off the UI thread, then waits; the next draw starts it again, so it stops with the page.
    fn keep_fresh(&mut self, cx: &mut Context<Self>) {
        if self.refresh.is_some() {
            return;
        }
        let path = self.source.path.clone();
        self.refresh = Some(cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async move { remote::hosts_in(&path) }).await;
            let _ = this.update(cx, |s, cx| {
                if s.list.as_ref() != Some(&list) {
                    s.list = Some(list);
                    cx.notify();
                }
            });
            cx.background_executor().timer(REFRESH).await;
            let _ = this.update(cx, |s, cx| {
                s.refresh = None;
                cx.notify();
            });
        }));
    }

    fn open_form(&mut self, from: Option<Machine>, window: &mut Window, cx: &mut Context<Self>) {
        let (name, target) = from.clone().map_or_else(Default::default, |m| (m.name, m.target));
        self.name.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        self.address.update(cx, |s, cx| s.set_value(target, window, cx));
        (self.form, self.removing, self.error) = (Some(Form { from }), None, None);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        (self.form, self.removing, self.error) = (None, None, None);
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.form else { return };
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let to = Machine { name: text(&self.name), target: text(&self.address) };
        let change = match form.from.clone() {
            Some(from) => Change::Edit { from, to },
            None => Change::Add(to),
        };
        self.write(change, cx);
    }

    fn write(&mut self, change: Change, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        let path = self.source.path.clone();
        let renamed = if let Change::Edit { from, to } = &change { Some((from.name.clone(), to.name.clone())) } else { None };
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { machines_file::save(&path, &change) }).await;
            let _ = this.update(cx, |s, cx| {
                s.saving = false;
                // A read that began before the change would show the old list.
                s.refresh = None;
                match done {
                    Ok(list) => {
                        if let Some((from, to)) = renamed {
                            moe_host::orchestra::machine_wip::rename_machine_limit(&from, &to);
                        }
                        s.list = Some(Ok(list));
                        s.close(cx);
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "the list of machines was not changed");
                        s.error = Some(e);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn test(&mut self, m: Machine, cx: &mut Context<Self>) {
        let (probe, target) = (self.source.probe.clone(), m.target.clone());
        self.tested.insert(m.name.clone(), (m.target.clone(), Tested::Asking));
        // A thread of its own: the answer may take the whole time limit.
        let (tx, rx) = futures::channel::oneshot::channel();
        let _ = std::thread::Builder::new().name("moe-ssh-test".into()).spawn(move || {
            let _ = tx.send(probe(&target));
        });
        cx.spawn(async move |this, cx| {
            let said = rx.await.unwrap_or_else(|_| Err(ProbeError::Other("ssh".into())));
            tracing::info!(ok = said.is_ok(), "a machine that runs tasks was tested");
            let _ = this.update(cx, |s, cx| {
                // Edited or tested again meanwhile: this answer is about another address.
                if let Some((target, tested)) = s.tested.get_mut(&m.name)
                    && *target == m.target
                {
                    *tested = Tested::Said(said);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn error_text(&self, e: &WriteError) -> String {
        let i = &self.i18n;
        match e {
            WriteError::Broken(_) => self.broken_text(),
            WriteError::Name => i.t("set-machines-bad-name"),
            WriteError::Address => i.t("set-machines-bad-address"),
            WriteError::Taken => i.t("set-machines-taken"),
            WriteError::Changed => i.t("set-machines-changed"),
            WriteError::Io(why) => i.ta("set-machines-io", &[("why", why.clone().into())]),
        }
    }

    fn broken_text(&self) -> String {
        self.i18n.ta("set-machines-broken", &[("path", self.source.path.display().to_string().into())])
    }

    /// What a test said, a sentence each, and whether it is good news.
    fn said(&self, r: &Result<Probe, ProbeError>) -> (String, bool) {
        let i = &self.i18n;
        let e = match r {
            Ok(p) => {
                let mut words = vec![i.t("set-machines-ok")];
                if p.git && p.cargo {
                    words.push(i.t("set-machines-tools"));
                }
                if !p.git {
                    words.push(i.t("set-machines-no-git"));
                }
                if !p.cargo {
                    words.push(i.t("set-machines-no-cargo"));
                }
                if let Some(free) = p.free {
                    words.push(i.ta("set-machines-free", &[("gb", (free / 1_000_000_000).to_string().into())]));
                }
                return (words.join(" "), p.git && p.cargo);
            }
            Err(e) => e,
        };
        let text = match e {
            ProbeError::Login => i.t("set-machines-fail-login"),
            ProbeError::NewHost => i.t("set-machines-fail-new"),
            ProbeError::HostChanged => i.t("set-machines-fail-changed"),
            ProbeError::Address => i.t("set-machines-fail-address"),
            ProbeError::Unreachable => i.t("set-machines-fail-unreachable"),
            ProbeError::TimedOut => i.t("set-machines-fail-timeout"),
            ProbeError::Shell => i.t("set-machines-fail-shell"),
            ProbeError::NoSsh(why) => i.ta("set-machines-fail-ssh", &[("why", why.clone().into())]),
            ProbeError::Other(why) => i.ta("set-machines-fail-other", &[("why", why.clone().into())]),
        };
        (text, false)
    }

    /// The tasks on a machine now: the ones running, then the ones waiting for it.
    fn tasks_on(&self, name: &str, view: &TasksView) -> Vec<String> {
        let mut lines = Vec::new();
        for (state, key) in [(State::Running, "set-machines-running"), (State::Queued, "set-machines-queued")] {
            for t in view.items.iter().filter(|t| t.state == state && t.runs_on(name)) {
                // The label ends in the machine's name, which is this row's title.
                let label = t.label.strip_suffix(name).and_then(|l| l.strip_suffix(" · ")).unwrap_or(&t.label);
                let task = t.card.map_or_else(|| label.to_string(), |c| format!("{label} {}", self.codes.get(&c).cloned().unwrap_or_else(|| moe_core::code::write(None, c))));
                lines.push(self.i18n.ta(key, &[("task", task.into())]));
            }
        }
        lines
    }

    /// How many tasks of `project` run at once on `machine`, with a button on each side of the number.
    fn slots(&self, machine: &str, project: &Path, p: Pal, cx: &mut Context<Self>) -> gpui::Div {
        let n = remote::slots(project, machine);
        let name = project.file_name().map_or_else(|| project.display().to_string(), |f| f.to_string_lossy().into_owned());
        let id = |what: &str| format!("machine-slots-{what}-{machine}-{}", moe_host::run_task::slug(project));
        let to = |n: usize| {
            let (machine, project) = (machine.to_string(), project.to_path_buf());
            (1..=remote::MAX_SLOTS).contains(&n).then_some(move |_: &mut Self, _: &mut Context<Self>| remote::set_slots(&project, &machine, n))
        };
        let label = self.i18n.ta("set-machines-slots", &[("project", name.into())]);
        stepper(label, n.to_string(), (id("less"), to(n - 1)), (id("more"), to(n + 1)), p, cx)
    }

    /// How many workers build on `machine` at once, over every project there, and how many do now; 0 is no limit.
    fn worker_limit(&self, machine: &str, p: Pal, cx: &mut Context<Self>) -> gpui::Div {
        use moe_host::orchestra::machine_wip::{MACHINE_WIP_MAX, machine_limit, set_machine_limit};
        let n = machine_limit(machine).unwrap_or(0);
        let id = |what: &str| format!("machine-workers-{what}-{machine}");
        let to = |n: i64| {
            let machine = machine.to_string();
            (0..=MACHINE_WIP_MAX).contains(&n).then_some(move |s: &mut Self, cx: &mut Context<Self>| {
                set_machine_limit(&machine, n);
                if let Some(app) = &s.app {
                    let _ = app.update(cx, |m, cx| m.board_changed(cx));
                }
            })
        };
        let running = self.workers.get(machine).copied().unwrap_or(0);
        let label = self.i18n.ta("set-machines-workers", &[("n", running.into())]);
        let value = if n == 0 { self.i18n.t("set-machines-no-limit") } else { n.to_string() };
        stepper(label, value, (id("less"), to(n - 1)), (id("more"), to(n + 1)), p, cx)
    }

    /// This computer: it is in no list and has nothing to edit or test, only its worker limit.
    fn here(&self, p: Pal, cx: &mut Context<Self>) -> gpui::Div {
        v_flex()
            .debug_selector(|| "machine-row-local".into())
            .w_full()
            .gap(px(6.))
            .pb(px(12.))
            .border_b_1()
            .border_color(p.border)
            .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(machine_name(&self.i18n, remote::LOCAL)))
            .child(self.worker_limit(remote::LOCAL, p, cx))
    }

    fn row(&self, m: Machine, view: &TasksView, p: Pal, cx: &mut Context<Self>) -> gpui::Div {
        let i = &self.i18n;
        let sel = |what: &str| {
            let s = format!("machine-{what}-{}", m.name);
            move || s
        };
        let id = |what: &str| gpui::SharedString::from(format!("machine-{what}-{}", m.name));
        let tested = self.tested.get(&m.name).filter(|(target, _)| *target == m.target).map(|(_, t)| t);
        let asking = matches!(tested, Some(Tested::Asking));
        let (to_test, to_edit, to_remove) = (m.clone(), m.clone(), m.clone());
        let mut col = v_flex().debug_selector(sel("row")).w_full().gap(px(6.)).pb(px(12.)).border_b_1().border_color(p.border).child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(m.name.clone()))
                        .child(div().truncate().text_size(px(12.)).text_color(p.muted).child(m.target.clone())),
                )
                .child(div().flex_none().debug_selector(sel("test")).child(
                    Button::new(id("test")).small().label(i.t("set-machines-test")).disabled(asking).on_click(cx.listener(move |s, _, _, cx| s.test(to_test.clone(), cx))),
                ))
                .child(div().flex_none().debug_selector(sel("edit")).child(
                    Button::new(id("edit")).small().ghost().label(i.t("set-machines-edit")).on_click(cx.listener(move |s, _, window, cx| s.open_form(Some(to_edit.clone()), window, cx))),
                ))
                .child(div().flex_none().debug_selector(sel("remove")).child(Button::new(id("remove")).small().ghost().label(i.t("set-machines-remove")).on_click(cx.listener(
                    move |s, _, _, cx| {
                        (s.form, s.error, s.removing) = (None, None, Some(to_remove.clone()));
                        cx.notify();
                    },
                )))),
        );
        col = col.child(self.worker_limit(&m.name, p, cx));
        for project in self.projects.iter().filter(|q| moe_host::orchestra::environment(q).as_deref() == Some(m.name.as_str())) {
            col = col.child(self.slots(&m.name, project, p, cx));
        }
        for line in self.tasks_on(&m.name, view) {
            col = col.child(small(line, p.amber).debug_selector(sel("task")));
        }
        match tested {
            Some(Tested::Asking) => col = col.child(small(i.t("set-machines-testing"), p.muted).debug_selector(sel("result"))),
            Some(Tested::Said(r)) => {
                let (text, good) = self.said(r);
                let color = if good { p.green } else if r.is_ok() { p.amber } else { p.red };
                col = col.child(small(text, color).debug_selector(sel("result")));
            }
            None => {}
        }
        if self.removing.as_ref() == Some(&m) {
            let ask = i.ta("set-machines-remove-ask", &[("name", m.name.clone().into())]);
            col = col.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(small(ask, p.text).flex_1().min_w_0())
                    .child(self.cancel(cx))
                    .child(div().flex_none().debug_selector(|| "machines-remove-yes".into()).child(
                        Button::new("machines-remove-yes").small().danger().label(i.t("set-machines-remove")).disabled(self.saving).on_click(cx.listener(move |s, _, _, cx| s.write(Change::Remove(m.clone()), cx))),
                    )),
            );
        }
        col
    }

    fn cancel(&self, cx: &mut Context<Self>) -> gpui::Div {
        div().flex_none().debug_selector(|| "machines-cancel".into()).child(Button::new("machines-cancel").small().ghost().label(self.i18n.t("set-machines-cancel")).on_click(cx.listener(|s, _, _, cx| s.close(cx))))
    }

    fn form(&self, p: Pal, cx: &mut Context<Self>) -> gpui::Div {
        let i = &self.i18n;
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_start()
                    .child(labelled(i.t("set-machines-name"), &self.name, p).debug_selector(|| "machines-name".into()))
                    .child(labelled(i.t("set-machines-address"), &self.address, p).debug_selector(|| "machines-address".into())),
            )
            .child(
                h_flex().gap(px(8.)).justify_end().child(self.cancel(cx)).child(
                    div()
                        .debug_selector(|| "machines-save".into())
                        .child(Button::new("machines-save").small().primary().label(i.t("set-machines-save")).disabled(self.saving).on_click(cx.listener(|s, _, _, cx| s.submit(cx)))),
                ),
            )
    }
}

/// A number with a button on each side of it. A side with no action is off: the number stops there.
fn stepper<F: Fn(&mut MachinesSection, &mut Context<MachinesSection>) + 'static>(label: String, value: String, less: (String, Option<F>), more: (String, Option<F>), p: Pal, cx: &mut Context<MachinesSection>) -> gpui::Div {
    let button = |(id, act): (String, Option<F>), label: &'static str| {
        let sel = id.clone();
        let b = Button::new(gpui::SharedString::from(id)).xsmall().label(label).disabled(act.is_none());
        let b = match act {
            Some(act) => b.on_click(cx.listener(move |s, _, _, cx| {
                act(s, cx);
                cx.notify();
            })),
            None => b,
        };
        div().flex_none().debug_selector(move || sel).child(b)
    };
    let (less, more) = (button(less, "−"), button(more, "+"));
    h_flex().gap(px(8.)).items_center().child(small(label, p.muted).flex_1().min_w_0().truncate()).child(less).child(small(value, p.text)).child(more)
}

fn small(text: String, color: gpui::Hsla) -> gpui::Div {
    div().text_size(px(12.)).text_color(color).child(text)
}

/// A field with its name above it.
pub(crate) fn labelled(label: String, input: &Entity<InputState>, p: Pal) -> gpui::Div {
    v_flex().flex_1().min_w_0().gap(px(6.)).child(div().text_size(px(12.)).text_color(p.muted).child(label)).child(Input::new(input).small())
}

impl Render for MachinesSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_fresh(cx);
        let p = Pal::of(cx);
        let mut col = v_flex().debug_selector(|| "machines-card".into()).w_full().gap(px(12.)).p(px(16.)).rounded(px(10.)).border_1().border_color(p.border).bg(p.card).child(self.here(p, cx));
        match &self.list {
            None => return col,
            // Nothing to change until the file reads again: a write would lose what is in it.
            Some(Err(why)) => {
                return col.child(small(self.broken_text(), p.red).debug_selector(|| "machines-broken".into())).child(small(why.clone(), p.muted));
            }
            Some(Ok(hosts)) if hosts.is_empty() => col = col.child(small(self.i18n.t("set-machines-none"), p.muted).debug_selector(|| "machines-none".into())),
            Some(Ok(hosts)) => {
                let view = (self.source.tasks)();
                for (name, target) in hosts.clone() {
                    col = col.child(self.row(Machine { name, target }, &view, p, cx));
                }
            }
        }
        if let Some(e) = &self.error {
            col = col.child(small(self.error_text(e), p.red).debug_selector(|| "machines-error".into()));
        }
        if self.form.is_some() {
            return col.child(self.form(p, cx));
        }
        col.child(h_flex().child(
            div()
                .debug_selector(|| "machines-add".into())
                .child(Button::new("machines-add").small().label(self.i18n.t("set-machines-add")).on_click(cx.listener(|s, _, window, cx| s.open_form(None, window, cx)))),
        ))
    }
}

/// The Settings item: the section as an entity, created once.
pub fn item(w: &mut crate::app::Moe, i: &Arc<I18n>, window: &mut Window, cx: &mut Context<crate::app::Moe>) -> gpui::component::setting::SettingItem {
    use gpui::component::setting::{SettingField, SettingItem};
    let view = if let Some(v) = w.settings_shell.machines_ui.clone() {
        v
    } else {
        let mut source = Source::system();
        if cfg!(test) {
            // A test never reads the user's list and never reaches a machine; one about this page sets its own.
            source.path = std::env::temp_dir().join("moe-test-no-machines").join(remote::HOSTS_FILE);
            source.probe = Arc::new(|_| Err(ProbeError::Other("test".into())));
        }
        let v = cx.new(|cx| MachinesSection::new(i.clone(), source, window, cx));
        w.settings_shell.machines_ui = Some(v.clone());
        v
    };
    let app = cx.entity().downgrade();
    view.update(cx, |s, _| {
        (s.i18n, s.codes, s.projects) = (i.clone(), w.ui.card_codes.clone(), w.projects().to_vec());
        (s.workers, s.app) = (moe_host::orchestra::machine_wip::workers_by_machine(&w.door_cards_sorted()), Some(app));
    });
    SettingItem::new(i.t("set-machines"), SettingField::render(move |_, _, _| div().w_full().child(view.clone()).into_any_element())).description(i.t("set-machines-hint")).layout(gpui::Axis::Vertical)
}
