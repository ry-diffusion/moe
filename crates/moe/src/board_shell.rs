//! The shell's side of the kanban board (card #701): the screen is `moe_ui::board_view`; what is left here reads the Host's settings and
//! sessions into the plain data the screen takes (`BoardHead`, `WorkerFooter`, the menus' `MenuEntry`) and runs the writes it asks for.

use std::path::{Path, PathBuf};

use gpui::component::menu::PopupMenu;
use gpui::Context;
use moe_acp::AgentKind;
use moe_core::Item;
use moe_proto::CardView as Card;
use moe_ui::autopilot_dialog::{AutopilotModel, CouncilDecisionView, CouncilSeat};
use moe_core::text::clean_status_line;
use moe_ui::board::{BoardAct, MenuEntry, OrchStatus};
use moe_ui::board_view::{BoardHead, DesignPickItem, Picker, PickerView, WatcherRowView, WorkerFooter};

use crate::app::Moe;
#[cfg(test)]
use crate::theme::Pal;

/// "Reviewers" label: the engine and model a card's reviewer opens with.
pub(crate) fn reviewer_label(a: AgentKind, m: Option<&str>, models: &[moe_host::session::ModelOpt], t: &str) -> String {
    match m.and_then(|id| models.iter().find(|x| x.id == id)) {
        Some(n) => format!("{t}: {} · {}", a.name(), n.name),
        None => format!("{t}: {}", a.name()),
    }
}

/// Menu items to pick a project's reviewer engine and model (shared by the board header and the sidebar).
pub(crate) fn reviewer_menu(menu: PopupMenu, entity: &gpui::Entity<Moe>, proj: &Path, cur_agent: Option<AgentKind>, eff: (AgentKind, Option<String>), models: Vec<moe_host::session::ModelOpt>, auto: String) -> PopupMenu {
    pick_menu(menu, entity, proj, PickSpec::new("reviewer", &AgentKind::ALL, cur_agent, eff, models).auto(auto).click(ModelClick::PinEngine))
}

/// What choosing an engine stores as the role's model.
#[derive(Clone, Default)]
pub(crate) enum EngineModel {
    /// Cleared: the new engine starts on its default model.
    #[default]
    Clear,
    /// Workers: the new engine's first model unless it is the orchestrator's engine (`worker_default_model`).
    WorkerDefault(AgentKind, std::collections::HashMap<AgentKind, String>),
}

/// What clicking a model stores.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ModelClick {
    /// Only the model; re-clicking the picked one keeps it.
    #[default]
    ModelOnly,
    /// The model, and the engine too: a model id means nothing on another engine if the default moves.
    PinEngine,
    /// Only the model, but re-clicking the picked one clears it (workers on the orchestrator's engine, where "default" exists).
    ToggleOff,
}

/// One engine/model role menu, stored as `<key>_agent` / `<key>_model`.
pub(crate) struct PickSpec<'a> {
    key: &'a str,
    engines: &'a [AgentKind],
    /// The engine shown ticked.
    ticked: Option<AgentKind>,
    /// Effective engine and model: the model ticked, and the engine a pinning click stores.
    eff: (AgentKind, Option<String>),
    models: Vec<moe_host::session::ModelOpt>,
    /// Label of the item that clears both engine and model (none: no such item).
    auto: Option<String>,
    /// Heading above the models, and an item clearing only the model.
    model_label: Option<String>,
    default_item: Option<String>,
    on_engine: EngineModel,
    on_model: ModelClick,
}

impl<'a> PickSpec<'a> {
    pub(crate) fn new(key: &'a str, engines: &'a [AgentKind], ticked: Option<AgentKind>, eff: (AgentKind, Option<String>), models: Vec<moe_host::session::ModelOpt>) -> Self {
        Self { key, engines, ticked, eff, models, auto: None, model_label: None, default_item: None, on_engine: EngineModel::Clear, on_model: ModelClick::ModelOnly }
    }
    pub(crate) fn auto(mut self, label: String) -> Self {
        self.auto = Some(label);
        self
    }
    pub(crate) fn model_label(mut self, label: String) -> Self {
        self.model_label = Some(label);
        self
    }
    pub(crate) fn default_item(mut self, label: String) -> Self {
        self.default_item = Some(label);
        self
    }
    pub(crate) fn engine_model(mut self, m: EngineModel) -> Self {
        self.on_engine = m;
        self
    }
    pub(crate) fn click(mut self, c: ModelClick) -> Self {
        self.on_model = c;
        self
    }
}

impl Moe {
    /// Sets a role's `<key>_agent` and `<key>_model` together. A council role (`council_<role>_...`) goes through the
    /// protocol as `SetCouncilPick` (card #351); the orchestrator and worker roles still write the settings directly.
    fn set_pick(&mut self, proj: &Path, (ka, km): (&str, &str), agent: Option<&str>, model: Option<&str>, cx: &mut Context<Self>) {
        let role = ka.strip_prefix("council_").and_then(|r| r.strip_suffix("_agent")).filter(|r| moe_core::council::ROLES.contains(r));
        if let Some(role) = role {
            let cmd = moe_proto::Command::SetCouncilPick { project: proj.display().to_string(), role: role.to_string(), agent: agent.map(str::to_string), model: model.map(str::to_string) };
            self.set_setting_via_client(cmd, cx);
            return;
        }
        moe_host::orchestra::set_project_pick(proj, ka, agent);
        moe_host::orchestra::set_project_pick(proj, km, model);
        self.board_changed(cx);
    }

    /// The board menu's "Start now", "Next" and "End of the line" (card #737).
    fn run_queue_start(&mut self, project: &Path, card: i64, mode: moe_ui::board::QueueWhere) {
        use moe_host::orchestra::queue::QueueMode;
        use moe_ui::board::QueueWhere;
        let mode = match mode {
            QueueWhere::End => QueueMode::End,
            QueueWhere::Next => QueueMode::Next,
            QueueWhere::Now => QueueMode::Now,
        };
        let project = project.to_path_buf();
        self.hpost("queue_start", move |h| h.queue_start(project, card, mode));
    }

    /// What a click in a board menu does (the menus carry [`BoardAct`] as data; card #701).
    pub(crate) fn run_board_act(&mut self, project: &Path, act: BoardAct, cx: &mut Context<Self>) {
        match act {
            BoardAct::Pick { key, agent, model } => self.set_pick(project, (&format!("{key}_agent"), &format!("{key}_model")), agent.as_deref(), model.as_deref(), cx),
            BoardAct::PickModel { key, model } => {
                moe_host::orchestra::set_project_pick(project, &format!("{key}_model"), model.as_deref());
                self.board_changed(cx);
            }
            BoardAct::Lean(on) => {
                moe_host::orchestra::set_project_pick(project, "lean", Some(if on { "1" } else { "0" }));
                self.board_changed(cx);
            }
            BoardAct::WipLimit(n) => {
                moe_host::orchestra::set_wip_limit(project, n);
                self.board_changed(cx);
            }
            BoardAct::RestartOrchestrator => {
                self.stop_orchestrator(project, cx);
                self.start_orchestrator(project.to_path_buf(), cx);
            }
            BoardAct::Bundle(op) => self.run_bundle_op(project, op, cx),
            BoardAct::StartQueue(on) => {
                moe_host::orchestra::queue::set_queue_enabled(project, on);
                self.board_changed(cx);
                // The cards' places appear or go: the board is rebuilt.
                self.hpost("queue_flag", |h| {
                    h.board_dirty();
                });
            }
            BoardAct::Queue { card, mode } => self.run_queue_start(project, card, mode),
            BoardAct::QueueReorder(ids) => {
                let project = project.to_path_buf();
                self.hpost("queue_reorder", move |h| {
                    h.queue_reorder(&project, ids);
                });
            }
            BoardAct::BundleDetail(pack) => self.open_bundle_detail(pack, cx),
            BoardAct::PublicSpec { card, on } => {
                let answer = moe_ui::shell::ShellActions::host_request(self, moe_proto::Command::SetCardPublic { card, public: on }, cx);
                cx.spawn(async move |_, _| {
                    if let Err(e) = answer.await {
                        tracing::warn!(card, on, message = %e.message, "the spec's place on GitHub did not change");
                    }
                })
                .detach();
            }
        }
    }
}

/// Optional auto item, one item per engine, then the models: the entries of one role's menu.
pub(crate) fn pick_entries(spec: PickSpec<'_>) -> Vec<MenuEntry> {
    let PickSpec { key, engines, ticked, eff, models, auto, model_label, default_item, on_engine, on_model } = spec;
    let mut out = Vec::new();
    let pick = |agent: Option<&str>, model: Option<&str>| BoardAct::Pick { key: key.to_string(), agent: agent.map(str::to_string), model: model.map(str::to_string) };
    if let Some(auto) = auto {
        out.push(MenuEntry::item(auto, ticked.is_none(), pick(None, None)));
    }
    for &a in engines {
        let def_m = match &on_engine {
            EngineModel::Clear => None,
            EngineModel::WorkerDefault(orch, first) => moe_host::orchestra::picks::worker_default_model(*orch, Some(a), first),
        };
        out.push(MenuEntry::item(a.name(), ticked == Some(a), pick(Some(a.code()), def_m.as_deref())));
    }
    if !models.is_empty() {
        out.push(MenuEntry::Separator);
        if let Some(l) = model_label {
            out.push(MenuEntry::Label(l));
        }
        if let Some(l) = default_item {
            out.push(MenuEntry::item(l, eff.1.is_none(), BoardAct::PickModel { key: key.to_string(), model: None }));
        }
        for md in models {
            let on = eff.1.as_deref() == Some(md.id.as_str());
            let act = match on_model {
                ModelClick::PinEngine => pick(Some(eff.0.code()), Some(&md.id)),
                ModelClick::ModelOnly => BoardAct::PickModel { key: key.to_string(), model: Some(md.id.clone()) },
                ModelClick::ToggleOff => BoardAct::PickModel { key: key.to_string(), model: if on { None } else { Some(md.id.clone()) } },
            };
            out.push(MenuEntry::item(md.name, on, act));
        }
    }
    out
}

/// The same entries in a popup menu (the sidebar's menus and the board's pickers).
pub(crate) fn pick_menu(menu: PopupMenu, entity: &gpui::Entity<Moe>, proj: &Path, spec: PickSpec<'_>) -> PopupMenu {
    moe_ui::board::fill_menu(menu, entity, proj, pick_entries(spec))
}

impl Moe {
    pub fn open_board(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        self.navigate(moe_ui::nav::Screen::Board(project), cx);
    }

    /// Shows a board without touching the back/forward history (`navigate` and `go` call it).
    pub(crate) fn show_board(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        tracing::info!(project = %project.display(), "board opened");
        self.board = Some(project);
        self.create = None;
        self.deselect();
        // Read off the UI thread; the loop applies it on the Host, asks for the reports and repaints.
        self.refresh_board_async(cx);
        self.refresh_watchers(cx);
        cx.notify();
    }

    /// The engines and models of the project's three roles, as the Host's picks and the installed models give them.
    fn board_roles(&self, project: &Path) -> BoardRoles {
        let prefs = self.board_prefs(project);
        let first_by_agent = self.first_model_by_agent();
        let moe_host::orchestra::picks::RoleState { orch_agent, orch_model, worker_agent, worker_same_agent, worker_model } = moe_host::orchestra::picks::role_pick_state(
            moe_host::orchestra::picks::RawPicks {
                orch_agent: prefs.orch_agent.as_deref(),
                orch_model: prefs.orch_model.as_deref(),
                worker_agent: prefs.worker_agent.as_deref(),
                worker_model: prefs.worker_model.as_deref(),
            },
            self.agent,
            &first_by_agent,
        );
        let (rev_agent, rev_model) = moe_host::orchestra::cards::reviewer_pick(prefs.reviewer_agent.as_deref(), prefs.reviewer_model.clone(), orch_agent);
        BoardRoles { prefs, first_by_agent, orch_agent, orch_model, worker_agent, worker_same_agent, worker_model, rev_agent, rev_model }
    }

    /// What the board's header says: the counts, the three pickers' labels, the Autopilot button and the orchestrator's strip.
    pub(crate) fn board_head_of(&self, project: &Path, cards: &[Card]) -> BoardHead {
        let i = &self.i18n;
        let r = self.board_roles(project);
        let coord = self.coordinator(project).and_then(|c| self.sessions().get(c));
        let wip = cards.iter().filter(|c| c.in_wip()).count();
        let waiting = cards.iter().filter(|c| c.in_wip() && c.lane == moe_proto::Lane::NeedsYou).count();

        // The orchestrator's state and sanitized preview line.
        let (state, line, is_error) = match coord {
            None => (i.t("orch-off"), i.t("orch-off-hint"), false),
            Some(c) if c.connecting() => (i.t("orch-starting"), String::new(), false),
            Some(c) => {
                let latest = self.items_of(c).iter().rev().find_map(|item| match item {
                    Item::Error { text: err } if !err.trim().is_empty() => Some((err.as_str(), true)),
                    Item::Agent { text, .. } if !text.trim().is_empty() => Some((text.as_str(), false)),
                    _ => None,
                });
                let (raw, item_err) = latest.unwrap_or(("", false));
                let (clean, text_err) = clean_status_line(raw);
                let has_err = !c.running() && (c.failed() || item_err || text_err);
                let label = if c.running() {
                    i.t("orch-working")
                } else if has_err {
                    i.t("orch-error")
                } else {
                    i.t("orch-idle")
                };
                (label, clean, has_err)
            }
        };

        let orch_models = self.models_for(r.orch_agent);
        let orch_engine_label = match r.orch_model.as_deref().and_then(|id| orch_models.iter().find(|m| m.id == id)) {
            Some(m) => format!("{} · {}", r.orch_agent.name(), m.name),
            None => r.orch_agent.name().to_string(),
        };
        let worker_models = r.worker_agent.map_or_default(|a| self.models_for(a));
        let worker_model_name = r.worker_model.as_deref().and_then(|id| worker_models.iter().find(|m| m.id == id)).map(|m| m.name.clone());
        let worker_engine_label = match (r.worker_agent, &worker_model_name) {
            (Some(a), Some(m)) => format!("{}: {} · {m}", i.t("orch-workers"), a.name()),
            (Some(a), None) => format!("{}: {}", i.t("orch-workers"), a.name()),
            (None, _) => format!("{}: {}", i.t("orch-workers"), i.t("orch-workers-auto")),
        };
        let rev_models = self.models_for(r.rev_agent);
        let reviewer_label_s = reviewer_label(r.rev_agent, r.rev_model.as_deref(), &rev_models, &i.t("orch-reviewers"));

        let fsd_on = moe_host::orchestra::fsd_enabled(project, coord.is_some());
        let gate_on = moe_host::orchestra::gate_enabled();
        BoardHead {
            name: self.project_name(project),
            icon_file: self.project_icon_file(project),
            wip,
            wip_max: r.prefs.wip_max,
            waiting,
            gates: moe_host::orchestra::gates_running(),
            gates_max: moe_host::orchestra::gate_slots(),
            machine: {
                // Memory only: a background thread reads the queue's directory (card #822).
                let snap = moe_host::orchestra::heavy::snapshot();
                moe_ui::board_view::MachineHead { held: snap.status.held, cap: snap.status.cap, waiting: snap.status.waiting }
            },
            machine_workers: {
                let load = moe_host::orchestra::MachineLoad::of(&self.door_cards_sorted(), project);
                let waiting = moe_host::orchestra::machine_waiting(&load.machine);
                load.limit.filter(|_| load.running > 0 || waiting > 0).map(|limit| moe_ui::board_view::MachineWorkersHead { name: crate::settings_machines::machine_name(i, &load.machine), running: load.running, limit, waiting })
            },
            orchestrator: PickerView { icon: Some(r.orch_agent.code().to_string()), label: orch_engine_label },
            workers: PickerView { icon: r.worker_agent.map(|a| a.code().to_string()), label: worker_engine_label },
            reviewers: PickerView { icon: Some(r.rev_agent.code().to_string()), label: reviewer_label_s },
            auto_on: moe_host::orchestra::autopilot_enabled(project, coord.is_some()),
            extras_on: fsd_on || gate_on,
            status: OrchStatus { state, line, is_error, busy: coord.is_some_and(moe_proto::SessionRead::working), running: coord.is_some() },
        }
    }

    /// The entries of one engine menu, read when it opens.
    pub(crate) fn board_picker_entries_of(&self, project: &Path, which: Picker) -> Vec<MenuEntry> {
        let i = &self.i18n;
        let r = self.board_roles(project);
        let mut out = Vec::new();
        match which {
            Picker::Orchestrator => {
                out.push(MenuEntry::Label(i.t("orch-agent")));
                let spec = PickSpec::new("orch", &AgentKind::ALL, Some(r.orch_agent), (r.orch_agent, r.orch_model.clone()), self.models_for(r.orch_agent)).model_label(i.t("pick-model")).default_item(i.t("model-default"));
                out.extend(pick_entries(spec));
                if self.coordinator(project).is_some() {
                    out.push(MenuEntry::Separator);
                    out.push(MenuEntry::item(i.t("orch-restart"), false, BoardAct::RestartOrchestrator));
                    out.push(MenuEntry::note(i.t("orch-agent-next")));
                }
            }
            Picker::Workers => {
                out.push(MenuEntry::Label(i.t("orch-workers")));
                let worker_models = r.worker_agent.map_or_default(|a| self.models_for(a));
                let mut spec = PickSpec::new("worker", &AgentKind::ALL, r.worker_agent, (r.orch_agent, r.worker_model.clone()), worker_models)
                    .auto(i.t("orch-workers-auto"))
                    .model_label(i.t("pick-model"))
                    .engine_model(EngineModel::WorkerDefault(r.orch_agent, r.first_by_agent.clone()));
                if r.worker_same_agent {
                    spec = spec.default_item(i.t("model-default")).click(ModelClick::ToggleOff);
                }
                out.extend(pick_entries(spec));
                let lean = moe_host::orchestra::lean_agents(project);
                out.push(MenuEntry::Separator);
                out.push(MenuEntry::Item { label: i.t("orch-lean"), checked: lean, disabled: false, act: Some(BoardAct::Lean(!lean)) });
                out.push(MenuEntry::Separator);
                out.push(MenuEntry::Label(i.t("orch-wip")));
                for n in 1..=6_i64 {
                    out.push(MenuEntry::item(n.to_string(), n == r.prefs.wip_max, BoardAct::WipLimit(n)));
                }
                let queue = moe_host::orchestra::queue::queue_enabled(project);
                out.push(MenuEntry::Separator);
                out.push(MenuEntry::Item { label: i.t("orch-queue"), checked: queue, disabled: false, act: Some(BoardAct::StartQueue(!queue)) });
            }
            Picker::Reviewers => {
                out.push(MenuEntry::Label(i.t("orch-reviewers")));
                let cur = r.prefs.reviewer_agent.as_deref().and_then(AgentKind::from_code);
                out.extend(pick_entries(PickSpec::new("reviewer", &AgentKind::ALL, cur, (r.rev_agent, r.rev_model.clone()), self.models_for(r.rev_agent)).auto(i.t("orch-reviewers-auto")).click(ModelClick::PinEngine)));
            }
            Picker::Council(role) => {
                let Some(member) = moe_host::orchestra::council_roster(project).into_iter().find(|m| m.role == role) else { return out };
                let engine = match member.engine {
                    moe_core::council::Engine::Claude => AgentKind::Claude,
                    moe_core::council::Engine::Codex => AgentKind::Codex,
                };
                let key = format!("council_{role}");
                let cur = moe_host::orchestra::project_pick(project, &format!("{key}_agent")).as_deref().and_then(AgentKind::from_code);
                let model = (!member.model.is_empty()).then(|| member.model.clone());
                out.extend(pick_entries(PickSpec::new(&key, &[AgentKind::Claude, AgentKind::Codex], cur, (engine, model), self.models_for(engine)).auto(i.t("orch-reviewers-auto")).click(ModelClick::PinEngine)));
            }
        }
        out
    }

    /// The live footer of a card whose worker has a session: agent icon, state, plan progress and the sanitized last line.
    pub(crate) fn worker_footer(&self, c: &Card) -> Option<WorkerFooter> {
        let i = &self.i18n;
        let w = c.worker.as_deref().and_then(|k| self.sessions().by_key(k))?;
        let asleep = self.sleeping_until(w.id());
        let state = if let Some(until) = asleep {
            i.ta("sleep-badge", &[("at", Self::sleep_clock(until).into())])
        } else if w.connecting() {
            i.t("worker-starting")
        } else if w.running() {
            let mins = w.turn_started().map_or(0, |t| t.elapsed().as_secs() / 60);
            if mins > 0 { i.ta("worker-working-for", &[("m", mins.into())]) } else { i.t("worker-working") }
        } else {
            i.t("worker-idle")
        };
        // The worker's persona (ADR 0046): its name leads the state, its character and lesson count are the tooltip.
        let persona = c.persona.clone();
        let persona_tip = persona.as_ref().map(|pv| i.ta("persona-tip", &[("name", pv.name.clone().into()), ("character", pv.character.clone().into()), ("n", pv.lessons.into())]));
        let state = persona.as_ref().map_or_else(|| state.clone(), |pv| format!("{} · {state}", pv.name));
        let plan = w.transcript().plan().map(|pl| (pl.iter().filter(|s| matches!(s.status, moe_core::StepStatus::Done)).count(), pl.len()));
        let (last, last_err) = clean_status_line(w.transcript().last_agent_text().unwrap_or_default());
        Some(WorkerFooter { agent: w.agent_code().to_string(), state, active: w.working(), asleep: asleep.is_some(), persona_tip, plan, last, last_err })
    }

    /// The project's watchers as the board lists them.
    pub(crate) fn watcher_rows_view(&self, project: &Path) -> Vec<WatcherRowView> {
        let key = moe_host::orchestra::project_key(project);
        self.watcher_rows.iter().filter(|(proj, _)| *proj == key).map(|(_, w)| WatcherRowView { id: w.id.clone(), target: w.target.clone(), state: w.state.to_string() }).collect()
    }

    /// What the Autopilot dialog shows for `project`.
    pub(crate) fn autopilot_model_of(&self, project: &Path) -> AutopilotModel {
        let i = &self.i18n;
        let has_orch = self.coordinator(project).is_some();
        let seats = moe_host::orchestra::council_roster(project)
            .into_iter()
            .map(|member| {
                let engine = match member.engine {
                    moe_core::council::Engine::Claude => AgentKind::Claude,
                    moe_core::council::Engine::Codex => AgentKind::Codex,
                };
                let label = if member.model.is_empty() { engine.name().to_string() } else { format!("{} · {}", engine.name(), member.model) };
                CouncilSeat { role: member.role, role_name: i.t(&format!("council-role-{}", member.role)), label }
            })
            .collect();
        let decisions = self
            .council_decisions(&project.display().to_string())
            .into_iter()
            .map(|d| CouncilDecisionView { id: d.id, code: self.door_card_code(d.card_id), choice: d.choice, overturned: d.overturned })
            .collect();
        AutopilotModel {
            auto_on: moe_host::orchestra::autopilot_enabled(project, has_orch),
            gate_on: moe_host::orchestra::gate_enabled(),
            fsd_on: moe_host::orchestra::fsd_enabled(project, has_orch),
            seats,
            decisions,
        }
    }

    /// A bundle gesture of the board (the menu, a drop on a bundle, a member dragged out): the same function the MCP's `board_bundle` calls
    /// writes it (card #697), then the Host re-reads the board so every client sees the new membership. A refusal changes nothing and is
    /// said to the person in a toast, in their language (card #719); an accepted gesture shows nothing.
    pub(crate) fn run_bundle_op(&mut self, project: &Path, op: moe_proto::lanes::BundleOp, cx: &mut Context<Self>) {
        use moe_core::bundle::{JoinRefusal, join_check};
        use moe_host::orchestra::bundle::{BundleEdit, apply_edit};
        use moe_proto::lanes::BundleOp;
        let key = moe_host::orchestra::project_key(project);
        let edit = match op {
            BundleOp::Create { title, cards } => BundleEdit::Create { title, spec: String::new(), cards },
            BundleOp::Add { pack, cards } => BundleEdit::Change { pack, add: cards, remove: vec![], note: None },
            BundleOp::Remove { pack, card } => BundleEdit::Change { pack, add: vec![], remove: vec![card], note: None },
        };
        let written = moe_host::store::call("board bundle", move |db| {
            // The typed reason first, so the toast is not English text: the same `join_check` the write below runs.
            if let BundleEdit::Change { pack, add, .. } = &edit
                && let Some(why) = add.iter().find_map(|id| db.card(*id).ok().and_then(|c| join_check(&c, &key, *pack)))
            {
                return Ok(Err((Some(why), why.text(|id| db.card_code(id)))));
            }
            Ok(apply_edit(db, &key, &edit).map_err(|text| (None::<JoinRefusal>, text)))
        });
        cx.spawn(async move |this, cx| {
            let refused = match written.await {
                Some(Ok(text)) => {
                    tracing::info!(%text, "bundle changed from the board");
                    None
                }
                Some(Err((typed, text))) => {
                    tracing::warn!(error = %text, "bundle change refused");
                    Some((typed, text))
                }
                None => {
                    tracing::warn!("bundle change was not written");
                    None
                }
            };
            this.update(cx, |m, cx| {
                if let Some((typed, text)) = refused {
                    m.bundle_refused(typed, &text);
                }
                m.hpost("bundle_dirty", |h| { h.board_dirty(); });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The toast of a refused bundle gesture: the rule's reason in the app's language (an untyped error shows its own text under the title).
    pub(crate) fn bundle_refused(&mut self, typed: Option<moe_core::bundle::JoinRefusal>, text: &str) {
        use moe_core::bundle::JoinRefusal as R;
        let s = |n: i64| self.door_card_code(n);
        let body = match typed {
            Some(R::InOtherBundle { id, other }) => self.i18n.ta("bundle-refused-other-bundle", &[("id", s(id).into()), ("other", s(other).into())]),
            Some(R::OtherProject { id, pack }) => self.i18n.ta("bundle-refused-other-project", &[("id", s(id).into()), ("pack", s(pack).into())]),
            Some(R::IsBundle { id, pack }) => self.i18n.ta("bundle-refused-is-bundle", &[("id", s(id).into()), ("pack", s(pack).into())]),
            Some(R::AlreadyMember { id, pack }) => self.i18n.ta("bundle-refused-member", &[("id", s(id).into()), ("pack", s(pack).into())]),
            Some(R::NotFree { id, pack }) => self.i18n.ta("bundle-refused-not-free", &[("id", s(id).into()), ("pack", s(pack).into())]),
            Some(R::Parked { id, pack }) => self.i18n.ta("bundle-refused-parked", &[("id", s(id).into()), ("pack", s(pack).into())]),
            None => text.to_string(),
        };
        let n = moe_core::notice::Notification { title: self.i18n.t("bundle-refused"), body: Some(body), color: moe_core::notice::Color::Red, progress: moe_core::notice::Progress::None, sticky: false, buttons: vec![] };
        self.notify("bundle-refused", n);
    }

    /// A bundle's details: its own spec and log and each member's, read off the UI thread.
    pub(crate) fn open_bundle_detail(&mut self, pack: i64, cx: &mut Context<Self>) {
        use moe_ui::board_view::{PackDetail, PackPart};
        self.ui.board.pack_detail = Some(PackDetail { pack, parts: vec![] });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let parts = cx
                .background_executor()
                .spawn(async move {
                    let part = |id: i64, own: bool| {
                        moe_host::store::read("bundle detail", move |db| {
                            let c = db.card(id)?;
                            let log = db.events(id)?.into_iter().map(|e| (e.kind, e.text)).collect();
                            let spec = if own { moe_host::orchestra::bundle::own_spec(&c.spec).to_string() } else { c.spec };
                            Ok(PackPart { id, title: c.title, spec, log })
                        })
                    };
                    let members = moe_host::store::read("bundle members", move |db| Ok(db.bundle_members(pack)?.into_iter().map(|m| m.id).collect::<Vec<_>>())).unwrap_or_default();
                    std::iter::once(part(pack, true)).chain(members.into_iter().map(|m| part(m, false))).flatten().collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |m, cx| {
                if m.ui.board.pack_detail.as_ref().is_some_and(|d| d.pack == pack) {
                    m.ui.board.pack_detail = Some(PackDetail { pack, parts });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the "Link design" popup: lists the frames of the open design document off the UI thread.
    pub fn pick_design_frame(&mut self, card: i64, cx: &mut Context<Self>) {
        let Some(project) = moe_host::store::read("card", |db| db.card(card)).map(|c| PathBuf::from(c.project)) else { return };
        self.ui.board.design_pick = Some((card, Ok(vec![])));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let items = cx.background_executor().spawn(async move { moe_host::design_link::open_doc_frames(&project) }).await;
            this.update(cx, |m, cx| {
                if m.ui.board.design_pick.as_ref().is_some_and(|(c, _)| *c == card) {
                    let items = items.map(|v| v.into_iter().map(|it| DesignPickItem { doc: it.doc, page: it.page, frame: it.frame, name: it.name }).collect());
                    m.ui.board.design_pick = Some((card, items));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// The three roles' engines and models, worked out once per read.
struct BoardRoles {
    prefs: moe_host::host::BoardPrefs,
    first_by_agent: std::collections::HashMap<AgentKind, String>,
    orch_agent: AgentKind,
    orch_model: Option<String>,
    worker_agent: Option<AgentKind>,
    worker_same_agent: bool,
    worker_model: Option<String>,
    rev_agent: AgentKind,
    rev_model: Option<String>,
}

#[cfg(test)]
mod watcher_trigger_tests {
    /// The board draws the triggers in the order of the Host's `Trigger::ALL` by code; the two lists must not drift.
    #[test]
    fn the_panel_lists_the_hosts_triggers_in_order() {
        let host: Vec<&str> = moe_host::watchers::Trigger::ALL.iter().map(|t| t.code()).collect();
        assert_eq!(host, moe_ui::board_view::WATCHER_TRIGGERS);
    }
}

#[cfg(test)]
mod lane_accent_tests {
    use super::*;
    use moe_ui::status::lane_accent;

    /// Card #622: every lane accent is readable (WCAG AA 4.5:1) as text or icon on the board's surfaces, light and dark.
    #[test]
    fn lane_accents_pass_wcag_aa() {
        for dark in [false, true] {
            let p = Pal::new(dark);
            for lane in ["inbox", "building", "validating", "needs_you", "paused", "ready", "done"] {
                for (name, surface) in [("content", p.content), ("card", p.card)] {
                    let r = moe_ui::status::contrast(lane_accent(lane, &p), surface);
                    assert!(r >= 4.5, "{lane} on {name} (dark={dark}): {r:.2}");
                }
            }
        }
    }
}

#[cfg(test)]
mod pick_entries_tests {
    use super::*;

    fn opt(id: &str) -> moe_host::session::ModelOpt {
        moe_host::session::ModelOpt { id: id.into(), name: id.to_uppercase(), efforts: vec![] }
    }

    /// Card #701: the menus carry what a click does as data. A pinning click stores the engine with the model, a plain one only the model,
    /// and a toggling one clears the model that is already picked.
    #[test]
    fn a_model_click_carries_the_act_its_kind_asks_for() {
        let entries = |click| pick_entries(PickSpec::new("worker", &[AgentKind::Claude], Some(AgentKind::Claude), (AgentKind::Claude, Some("a".into())), vec![opt("a"), opt("b")]).click(click));
        let acts = |click| entries(click).into_iter().filter_map(|e| if let MenuEntry::Item { act, .. } = e { act } else { None }).collect::<Vec<_>>();
        let pin = acts(ModelClick::PinEngine);
        assert_eq!(pin[1], BoardAct::Pick { key: "worker".into(), agent: Some("claude".into()), model: Some("a".into()) });
        let only = acts(ModelClick::ModelOnly);
        assert_eq!(only[2], BoardAct::PickModel { key: "worker".into(), model: Some("b".into()) });
        let toggle = acts(ModelClick::ToggleOff);
        assert_eq!(toggle[1], BoardAct::PickModel { key: "worker".into(), model: None }, "the picked model clears");
        assert_eq!(toggle[2], BoardAct::PickModel { key: "worker".into(), model: Some("b".into()) });
        let checked: Vec<bool> = entries(ModelClick::ModelOnly).into_iter().filter_map(|e| if let MenuEntry::Item { checked, .. } = e { Some(checked) } else { None }).collect();
        assert_eq!(checked, vec![true, true, false], "the engine and the picked model are ticked");
    }
}
