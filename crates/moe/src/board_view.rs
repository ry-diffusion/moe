//! The kanban board of a project (orchestrator mode): full-height lanes of cards from
//! SQLite, drag-and-drop between lanes, live worker status, and the project's coordinator.

use moe_ui::status::Status;
use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, FontWeight, Hsla, IntoElement, Render, SharedString, Window, div, img, prelude::*, px};
use gpui::component::ActiveTheme as _;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui::component::{Sizable as _, h_flex, v_flex};
use moe_acp::AgentKind;
use moe_core::Item;
use moe_db::LANES;
use moe_proto::CardView as Card;

/// Most cards drawn in the done lane (#326).
const DONE_LANE_MAX: usize = 30;

/// Cards left out of a lane of `count` cards.
fn lane_older(count: usize) -> usize {
    count.saturating_sub(DONE_LANE_MAX)
}


use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_5, SP_6, RAD_SM, RAD_MD, RAD_LG, ROW_LIST, ROW_MAIN, TXT_SM, TXT_MD, TXT_BASE, TXT_HEAD, LEAD_SM, GLYPH_LG};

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

/// Sets a role's `<key>_agent` and `<key>_model` together. A council role (`council_<role>_...`) goes through the
/// protocol as `SetCouncilPick` (card #351); the orchestrator and worker roles still write the settings directly.
fn set_pick(entity: &gpui::Entity<Moe>, cx: &mut gpui::App, proj: &Path, (ka, km): (&str, &str), agent: Option<&str>, model: Option<&str>) {
    let role = ka.strip_prefix("council_").and_then(|r| r.strip_suffix("_agent")).filter(|r| moe_core::council::ROLES.contains(r));
    if let Some(role) = role {
        let cmd = moe_proto::Command::SetCouncilPick { project: proj.display().to_string(), role: role.to_string(), agent: agent.map(str::to_string), model: model.map(str::to_string) };
        entity.update(cx, |this, cx| this.set_setting_via_client(cmd, cx));
        return;
    }
    moe_host::orchestra::set_project_pick(proj, ka, agent);
    moe_host::orchestra::set_project_pick(proj, km, model);
    entity.update(cx, Moe::board_changed);
}

/// Optional auto item, one item per engine, then the models.
pub(crate) fn pick_menu(mut menu: PopupMenu, entity: &gpui::Entity<Moe>, proj: &Path, spec: PickSpec<'_>) -> PopupMenu {
    let PickSpec { key, engines, ticked, eff, models, auto, model_label, default_item, on_engine, on_model } = spec;
    let (ka, km) = (format!("{key}_agent"), format!("{key}_model"));
    if let Some(auto) = auto {
        let (e0, p0, ka0, km0) = (entity.clone(), proj.to_path_buf(), ka.clone(), km.clone());
        menu = menu.item(PopupMenuItem::new(auto).checked(ticked.is_none()).on_click(move |_, _, cx| {
            set_pick(&e0, cx, &p0, (&ka0, &km0), None, None);
        }));
    }
    for &a in engines {
        let (e, p, ka, km) = (entity.clone(), proj.to_path_buf(), ka.clone(), km.clone());
        let def_m = match &on_engine {
            EngineModel::Clear => None,
            EngineModel::WorkerDefault(orch, first) => moe_host::orchestra::picks::worker_default_model(*orch, Some(a), first),
        };
        menu = menu.item(PopupMenuItem::new(a.name()).checked(ticked == Some(a)).on_click(move |_, _, cx| {
            set_pick(&e, cx, &p, (&ka, &km), Some(a.code()), def_m.as_deref());
        }));
    }
    if !models.is_empty() {
        menu = menu.separator();
        if let Some(l) = model_label {
            menu = menu.label(l);
        }
        if let Some(l) = default_item {
            let (e, p, km) = (entity.clone(), proj.to_path_buf(), km.clone());
            menu = menu.item(PopupMenuItem::new(l).checked(eff.1.is_none()).on_click(move |_, _, cx| {
                moe_host::orchestra::set_project_pick(&p, &km, None);
                e.update(cx, Moe::board_changed);
            }));
        }
        for md in models {
            let (e, p, id, ka, km) = (entity.clone(), proj.to_path_buf(), md.id.clone(), ka.clone(), km.clone());
            let on = eff.1.as_deref() == Some(md.id.as_str());
            let agent = eff.0;
            menu = menu.item(PopupMenuItem::new(md.name).checked(on).on_click(move |_, _, cx| {
                match on_model {
                    ModelClick::PinEngine => {
                        set_pick(&e, cx, &p, (&ka, &km), Some(agent.code()), Some(&id));
                        return;
                    }
                    ModelClick::ModelOnly => moe_host::orchestra::set_project_pick(&p, &km, Some(&id)),
                    ModelClick::ToggleOff => moe_host::orchestra::set_project_pick(&p, &km, if on { None } else { Some(&id) }),
                }
                e.update(cx, Moe::board_changed);
            }));
        }
    }
    menu
}

/// A card being dragged to another lane, and its drag preview.
#[derive(Clone)]
pub struct DragCard {
    id: i64,
    title: String,
}

impl Render for DragCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let mono = cx.theme().mono_font_family.clone();
        v_flex()
            .w(z(248.))
            .px(z(SP_3))
            .py(z(SP_3))
            .gap(z(SP_1))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(p.acc.opacity(0.65))
            .shadow_md()
            .child(div().font_family(mono).text_size(z(TXT_SM)).text_color(p.subtle).child(format!("#{}", self.id)))
            .child(div().text_size(z(TXT_BASE)).font_weight(FontWeight::MEDIUM).text_color(p.text).line_clamp(2).child(self.title.clone()))
    }
}

fn eid(name: &'static str, n: i64) -> gpui::ElementId {
    gpui::ElementId::NamedInteger(name.into(), n as u64)
}

/// Strips raw inline markdown (`**`, `__`, `` ` ``, leading `# `) from a single-line status
/// snippet and detects legacy `Error:` / `Erro:` prefixes so raw `**Error:**` never leaks.
fn clean_status_line(raw: &str) -> (String, bool) {
    let line = raw
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim();
    if line.is_empty() {
        return (String::new(), false);
    }
    let cleaned = line
        .trim_start_matches('#')
        .trim_start()
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    let trimmed = cleaned.trim();
    for prefix in ["Error:", "Erro:", "ERROR:", "ERRO:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (rest.trim().to_string(), true);
        }
    }
    (trimmed.to_string(), false)
}

pub(crate) use moe_ui::status::lane_accent;

/// The Consequences section of a card: who is affected, the five axes with their reasons, mitigations.
/// Every row wraps inside the lane (`min_w_0`).
fn consequences_section(r: &moe_core::consequences::Report, i: &moe_i18n::I18n, p: &Pal) -> gpui::Div {
    let line = |label: String, text: String, color: Hsla| {
        div().w_full().min_w_0().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).child(div().child(format!("{label} {text}")).text_color(color))
    };
    let head = |key: &str| div().w_full().min_w_0().pt(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.subtle).child(i.t(key));
    let mut d = v_flex().w_full().min_w_0().gap(z(SP_1)).p(z(SP_2)).rounded(z(RAD_MD)).bg(p.fill).child(head("consequences-title"));
    if r.irreversible {
        d = d.child(div().w_full().min_w_0().text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.red).child(i.t("consequences-irreversible")));
    }
    if !r.affected.is_empty() {
        d = d.child(head("consequences-affected"));
        for a in &r.affected {
            d = d.child(line(format!("{}:", a.who), a.how.clone(), p.muted));
        }
    }
    d = d.child(head("consequences-friction"));
    for (name, a) in moe_core::consequences::AXES.iter().zip(&r.axes) {
        let color = if a.score >= 4 { p.red } else if a.score >= 2 { p.amber } else { p.muted };
        d = d.child(line(format!("{} {}/5", i.t(&format!("consequences-axis-{name}")), a.score), a.reason.clone(), color));
    }
    if !r.mitigations.is_empty() {
        d = d.child(head("consequences-mitigations"));
        for m in &r.mitigations {
            d = d.child(line("•".into(), m.clone(), p.muted));
        }
    }
    d
}

fn board_project_badge(dir: &Path, icon_file: Option<PathBuf>, p: &Pal) -> AnyElement {
    if let Some(f) = icon_file {
        return img(f).size(z(GLYPH_LG)).rounded(z(RAD_SM)).flex_none().into_any_element();
    }
    let initial = dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|s| s.chars().next())
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    div()
        .size(z(GLYPH_LG))
        .rounded(z(RAD_SM))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(p.acc.opacity(if p.dark { 0.18 } else { 0.14 }))
        .border_1()
        .border_color(p.acc.opacity(0.32))
        .text_size(z(TXT_MD))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.acc)
        .child(initial)
        .into_any_element()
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

    pub fn board_view(&mut self, project: &Path, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let p = *p;
        // Read through the in-process client (ADR 0049, phase 1.3), before anything borrows `self`.
        let cards = self.board_cards_via_client(project, cx);
        let i = &self.i18n;
        let mono = cx.theme().mono_font_family.clone();
        let name = self.project_name(project);
        let icon_file = self.project_icon_file(project);
        let wip = cards.iter().filter(|c| c.in_wip()).count();
        let prefs = self.board_prefs(project);
        let wip_max = prefs.wip_max;
        let waiting = cards.iter().filter(|c| c.in_wip() && c.lane == moe_proto::Lane::NeedsYou).count();
        let gates = moe_host::orchestra::gates_running();
        let coord = self.coordinator(project).and_then(|c| self.sessions().get(c));
        let (coord_id, coord_busy) = (coord.map(moe_proto::SessionRead::id), coord.is_some_and(moe_proto::SessionRead::working));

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

        let proj_for_btn = project.to_path_buf();
        let proj_for_strip = project.to_path_buf();
        let proj_for_empty = project.to_path_buf();
        let orch_cta_label = if coord.is_some() { i.t("orch-open") } else { i.t("orch-start") };

        // ---- Per-project Engine & Model pickers (Orchestrator + Workers) ----------------
        let first_model_by_agent = self.first_model_by_agent();
        let moe_host::orchestra::picks::RoleState { orch_agent, orch_model, worker_agent, worker_same_agent, worker_model } = moe_host::orchestra::picks::role_pick_state(
            moe_host::orchestra::picks::RawPicks {
                orch_agent: prefs.orch_agent.as_deref(),
                orch_model: prefs.orch_model.as_deref(),
                worker_agent: prefs.worker_agent.as_deref(),
                worker_model: prefs.worker_model.as_deref(),
            },
            self.agent,
            &first_model_by_agent,
        );
        let orch_models = self.models_for(orch_agent);
        let orch_model_name = orch_model
            .as_deref()
            .and_then(|id| orch_models.iter().find(|m| m.id == id))
            .map(|m| m.name.clone());
        let orch_engine_label = match &orch_model_name {
            Some(m) => format!("{} · {m}", orch_agent.name()),
            None => orch_agent.name().to_string(),
        };

        let worker_models = worker_agent.map_or_default(|a| self.models_for(a));
        let worker_model_name = worker_model
            .as_deref()
            .and_then(|id| worker_models.iter().find(|m| m.id == id))
            .map(|m| m.name.clone());
        let worker_engine_label = match (worker_agent, &worker_model_name) {
            (Some(a), Some(m)) => format!("{}: {} · {m}", i.t("orch-workers"), a.name()),
            (Some(a), None) => format!("{}: {}", i.t("orch-workers"), a.name()),
            (None, _) => format!("{}: {}", i.t("orch-workers"), i.t("orch-workers-auto")),
        };
        let (rev_agent, rev_model) = moe_host::orchestra::cards::reviewer_pick(prefs.reviewer_agent.as_deref(), prefs.reviewer_model.clone(), orch_agent);
        let rev_models = self.models_for(rev_agent);
        let reviewer_label_s = reviewer_label(rev_agent, rev_model.as_deref(), &rev_models, &i.t("orch-reviewers"));

        let entity = cx.entity();
        let proj_o = project.to_path_buf();
        let (tr_agent, tr_model, tr_def, tr_next, tr_restart, tr_workers, tr_auto, tr_wip) = (
            i.t("orch-agent"),
            i.t("pick-model"),
            i.t("model-default"),
            i.t("orch-agent-next"),
            i.t("orch-restart"),
            i.t("orch-workers"),
            i.t("orch-workers-auto"),
            i.t("orch-wip"),
        );
        let coord_running = coord.is_some();
        let orch_picker = Button::new("board-orch-engine")
            .ghost()
            .small()
            .child(
                h_flex()
                    .gap(z(SP_1))
                    .items_center()
                    .child(img(format!("agents/{}.svg", orch_agent.code())).size(z(SP_3)).flex_none())
                    .child(div().text_size(z(TXT_SM)).text_color(p.text).child(orch_engine_label))
                    .child(crate::view::icon(ph!("caret-down"), 11., p.subtle)),
            )
            .dropdown_menu({
                let (e, proj, models, cur_m, tr_a, tr_m, tr_d, tr_n, tr_r) = (
                    entity.clone(),
                    proj_o,
                    orch_models.clone(),
                    orch_model.clone(),
                    tr_agent.clone(),
                    tr_model.clone(),
                    tr_def.clone(),
                    tr_next.clone(),
                    tr_restart.clone(),
                );
                move |mut menu, _, _| {
                    menu = menu.min_w(z(230.)).label(tr_a.clone());
                    let spec = PickSpec::new("orch", &AgentKind::ALL, Some(orch_agent), (orch_agent, cur_m.clone()), models.clone()).model_label(tr_m.clone()).default_item(tr_d.clone());
                    menu = pick_menu(menu, &e, &proj, spec);
                    if coord_running {
                        let (e, proj) = (e.clone(), proj.clone());
                        menu = menu
                            .separator()
                            .item(PopupMenuItem::new(tr_r.clone()).on_click(move |_, _, cx| {
                                e.update(cx, |m, cx| {
                                    m.stop_orchestrator(&proj, cx);
                                    m.start_orchestrator(proj.clone(), cx);
                                });
                            }))
                            .item(PopupMenuItem::new(tr_n.clone()).disabled(true));
                    }
                    menu.max_h(z(420.)).scrollable(true)
                }
            });

        let reviewers_picker = Button::new("board-reviewer-engine")
            .ghost()
            .small()
            .child(
                h_flex()
                    .gap(z(SP_1))
                    .items_center()
                    .child(img(format!("agents/{}.svg", rev_agent.code())).size(z(SP_3)).flex_none())
                    .child(div().text_size(z(TXT_SM)).text_color(p.muted).child(reviewer_label_s))
                    .child(crate::view::icon(ph!("caret-down"), 11., p.subtle)),
            )
            .dropdown_menu({
                let (e, proj, cur, auto, title) = (entity.clone(), project.to_path_buf(), prefs.reviewer_agent.as_deref().and_then(AgentKind::from_code), i.t("orch-reviewers-auto"), i.t("orch-reviewers"));
                move |menu, _, _| reviewer_menu(menu.min_w(z(230.)).label(title.clone()), &e, &proj, cur, (rev_agent, rev_model.clone()), rev_models.clone(), auto.clone())
            });

        let proj_w = project.to_path_buf();
        let workers_picker = Button::new("board-worker-engine")
            .ghost()
            .small()
            .child(
                h_flex()
                    .gap(z(SP_1))
                    .items_center()
                    .when_some(worker_agent, |d, a| d.child(img(format!("agents/{}.svg", a.code())).size(z(SP_3)).flex_none()))
                    .child(div().text_size(z(TXT_SM)).text_color(p.muted).child(worker_engine_label))
                    .child(crate::view::icon(ph!("caret-down"), 11., p.subtle)),
            )
            .dropdown_menu({
                let tr_lean = i.t("orch-lean");
                let (e, proj, models, cur_m, tr_w, tr_au, tr_m, tr_d, tr_wl, first_by_agent) = (
                    entity.clone(),
                    proj_w,
                    worker_models.clone(),
                    worker_model.clone(),
                    tr_workers.clone(),
                    tr_auto.clone(),
                    tr_model.clone(),
                    tr_def.clone(),
                    tr_wip.clone(),
                    first_model_by_agent,
                );
                move |mut menu, _, _| {
                    menu = menu.min_w(z(230.)).label(tr_w.clone());
                    let mut spec = PickSpec::new("worker", &AgentKind::ALL, worker_agent, (orch_agent, cur_m.clone()), models.clone())
                        .auto(tr_au.clone())
                        .model_label(tr_m.clone())
                        .engine_model(EngineModel::WorkerDefault(orch_agent, first_by_agent.clone()));
                    if worker_same_agent {
                        spec = spec.default_item(tr_d.clone()).click(ModelClick::ToggleOff);
                    }
                    menu = pick_menu(menu, &e, &proj, spec);
                    let lean = moe_host::orchestra::lean_agents(&proj);
                    let (e_l, p_l) = (e.clone(), proj.clone());
                    menu = menu.separator().item(PopupMenuItem::new(tr_lean.clone()).checked(lean).on_click(move |_, _, cx| {
                        moe_host::orchestra::set_project_pick(&p_l, "lean", Some(if lean { "0" } else { "1" }));
                        e_l.update(cx, super::app::Moe::board_changed);
                    }));
                    menu = menu.separator().label(tr_wl.clone());
                    for n in 1..=6_i64 {
                        let (e, proj) = (e.clone(), proj.clone());
                        menu = menu.item(PopupMenuItem::new(n.to_string()).checked(n == wip_max).on_click(move |_, _, cx| {
                            moe_host::orchestra::set_wip_limit(&proj, n);
                            e.update(cx, super::app::Moe::board_changed);
                        }));
                    }
                    menu
                }
            });

        // ---- Autopilot button: opens the settings dialog (Autopilot, gate, agent council) ----
        let auto_on = moe_host::orchestra::autopilot_enabled(project, coord.is_some());
        let fsd_on = moe_host::orchestra::fsd_enabled(project, coord.is_some());
        let gate_on = moe_host::orchestra::gate_enabled();
        let extras_on = fsd_on || gate_on;
        let extras_tip = i.t("autopilot-extras");
        let (entity_ap, proj_ap) = (entity.clone(), project.to_path_buf());
        let autopilot_toggle = h_flex()
            .id("board-autopilot")
            .debug_selector(|| "board-autopilot".into())
            .flex_none()
            .h(z(ROW_LIST))
            .px(z(SP_3))
            .gap(z(SP_2))
            .items_center()
            .rounded(z(RAD_MD))
            .cursor_pointer()
            .bg(if auto_on { p.acc.opacity(0.14) } else { p.chrome })
            .border_1()
            .border_color(if auto_on { p.acc.opacity(0.45) } else { p.line })
            .text_size(z(TXT_MD))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if auto_on { p.acc } else { p.muted })
            .hover(move |st| st.bg(p.hover))
            .relative()
            .child(crate::view::morph::tracker(crate::autopilot_dialog::TRIGGER))
            .on_click(move |_, window, cx| crate::autopilot_dialog::open(window, cx, entity_ap.clone(), &proj_ap))
            .child(crate::view::icon(ph!("lightning"), 13., if auto_on { p.acc } else { p.subtle }))
            .child(i.t(if auto_on { "autopilot-on" } else { "autopilot-off" }))
            .when(extras_on, |d| {
                d.child(div().id("board-autopilot-extras").size(z(SP_2)).rounded_full().bg(p.acc).tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(extras_tip.clone()).build(window, cx)))
            });
        // ---- Header ---------------------------------------------------------------------
        let details = self.board_details;
        let plain = crate::board_plain::summary(&cards);
        let wip_label = i.ta("board-wip", &[("n", wip.into()), ("max", wip_max.into()), ("waiting", waiting.into()), ("gates", gates.into())]);
        let header = h_flex()
            .w_full()
            .items_center()
            .gap(z(SP_2))
            .flex_wrap()
            .child(board_project_badge(project, icon_file, &p))
            .child(
                div()
                    .text_size(z(TXT_HEAD))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .truncate()
                    .child(name),
            )
            .child(
                h_flex()
                    .when(!details, gpui::Styled::hidden)
                    .flex_none()
                    .h(z(SP_5))
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded_full()
                    .bg(p.chrome)
                    .border_1()
                    .border_color(if waiting > 0 { p.amber.opacity(0.4) } else { p.line })
                    .child(
                        div()
                            .size(z(SP_2))
                            .rounded_full()
                            .bg(if waiting > 0 { p.amber } else if wip > 0 { p.acc } else { p.subtle }),
                    )
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(z(TXT_SM))
                            .text_color(if waiting > 0 { p.amber } else { p.muted })
                            .child(wip_label),
                    ),
            )
            .child(div().flex_1())
            .child(div().when(!details, gpui::Styled::hidden).child(autopilot_toggle))
            .child(
                h_flex()
                    .when(!details, gpui::Styled::hidden)
                    .flex_none()
                    .gap(z(SP_1))
                    .items_center()
                    .px(z(SP_1))
                    .py(z(SP_1))
                    .rounded(z(RAD_MD))
                    .bg(p.chrome)
                    .border_1()
                    .border_color(p.line)
                    .child(orch_picker)
                    .child(div().w(px(1.)).h(z(SP_4)).bg(p.line))
                    .child(workers_picker)
                    .child(div().w(px(1.)).h(z(SP_4)).bg(p.line))
                    .child(reviewers_picker),
            )
            .child(
                h_flex()
                    .id("board-orch-btn")
                    .flex_none()
                    .h(z(ROW_LIST))
                    .px(z(SP_3))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded(z(RAD_MD))
                    .cursor_pointer()
                    .bg(if coord.is_some() { p.chrome } else { p.acc })
                    .border_1()
                    .border_color(if coord.is_some() { p.border } else { p.acc })
                    .text_size(z(TXT_MD))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if coord.is_some() {
                        p.text
                    } else {
                        p.on_acc()
                    })
                    .hover(move |st| {
                        if coord.is_some() {
                            st.bg(p.hover).border_color(p.acc.opacity(0.5))
                        } else {
                            st.bg(p.acc.opacity(0.88))
                        }
                    })
                    .child(crate::view::icon(
                        ph!("tree-structure"),
                        crate::view::IC_SM,
                        if coord.is_some() {
                            p.acc
                        } else {
                            p.on_acc()
                        },
                    ))
                    .child(orch_cta_label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| match coord_id {
                        Some(id) => this.select(id, cx),
                        None => {
                            this.start_orchestrator(proj_for_btn.clone(), cx);
                        }
                    })),
            );

        // ---- Plain-words strip and the Details switch (card #624) -------------------------
        let plain_line = |key: &str, titles: &[String], color: gpui::Hsla| -> Option<AnyElement> {
            (!titles.is_empty()).then(|| div().text_size(z(TXT_BASE)).text_color(color).child(i.ta(key, &[("what", titles.join(", ").into())])).into_any_element())
        };
        let plain_strip = h_flex()
            .id("board-plain")
            .debug_selector(|| "board-plain".into())
            .w_full()
            .items_start()
            .gap(z(SP_3))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1))
                    .children(plain_line("plain-doing", &plain.doing, p.text))
                    .children(plain_line("plain-ready", &plain.ready, p.green))
                    .children(plain_line("plain-need-you", &plain.need_you, p.amber))
                    .when(plain.doing.is_empty() && plain.ready.is_empty() && plain.need_you.is_empty(), |d| d.child(div().text_size(z(TXT_BASE)).text_color(p.muted).child(i.t("plain-idle"))))
                    .when(plain.done > 0, |d| d.child(div().text_size(z(TXT_MD)).text_color(p.muted).child(i.ta("plain-done", &[("n", plain.done.into())])))),
            )
            .child(
                div()
                    .id("board-details-toggle")
                    .debug_selector(|| "board-details-toggle".into())
                    .flex_none()
                    .px(z(SP_3))
                    .py(z(SP_1))
                    .rounded(z(RAD_MD))
                    .cursor_pointer()
                    .text_size(z(TXT_MD))
                    .text_color(p.muted)
                    .hover(move |s| s.bg(p.hover))
                    .child(i.t(if details { "plain-hide-details" } else { "plain-details" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.board_details = !this.board_details;
                        cx.notify();
                    })),
            );
        // ---- Orchestrator status strip --------------------------------------------------
        let status_bg = if is_error {
            p.red.opacity(if p.dark { 0.10 } else { 0.07 })
        } else if coord_busy {
            p.acc.opacity(if p.dark { 0.10 } else { 0.08 })
        } else {
            p.chrome
        };
        let status_border = if is_error {
            p.red.opacity(0.32)
        } else if coord_busy {
            p.acc.opacity(0.35)
        } else {
            p.line
        };
        let status_icon: AnyElement = if coord_busy {
            crate::view::glyph("orch-glyph", p.acc).into_any_element()
        } else if is_error {
            crate::view::icon(ph!("warning-circle"), crate::view::IC_MD, p.red).into_any_element()
        } else {
            crate::view::icon(ph!("tree-structure"), crate::view::IC_MD, if coord.is_some() { p.muted } else { p.subtle }).into_any_element()
        };
        let state_color = if is_error {
            p.red
        } else if coord_busy {
            p.text
        } else {
            p.muted
        };
        let has_line = !line.is_empty();
        let status = h_flex()
            .id("orch-status")
            .debug_selector(|| "orch-status".into())
            .w_full()
            .min_w_0()
            .gap(z(SP_3))
            .px(z(SP_3))
            .py(z(SP_2))
            .items_center()
            .rounded(z(RAD_MD))
            .bg(status_bg)
            .border_1()
            .border_color(status_border)
            .cursor_pointer()
            .hover(move |st| st.bg(if is_error { p.red.opacity(if p.dark { 0.14 } else { 0.10 }) } else { p.hover }))
            .on_click(cx.listener(move |this, _, _, cx| match coord_id {
                Some(id) => this.select(id, cx),
                None => {
                    this.start_orchestrator(proj_for_strip.clone(), cx);
                }
            }))
            .child(status_icon)
            .child(div().flex_none().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(state_color).child(state))
            .when(has_line, |d| {
                d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle.opacity(0.6)).child("·"))
                    .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(if is_error { p.text.opacity(0.88) } else { p.subtle }).child(line))
            })
            .when(!has_line, |d| d.child(div().flex_1()))
            .child(
                h_flex()
                    .flex_none()
                    .gap(z(SP_1))
                    .items_center()
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_error { p.red } else { p.acc })
                    .child(orch_cta_label)
                    .child(crate::view::icon(ph!("caret-right"), 11., if is_error { p.red } else { p.acc })),
            );

        // ---- Compact empty-board callout (no giant floating void) -----------------------
        let empty_banner = cards.is_empty().then(|| {
            h_flex()
                .w_full()
                .px(z(SP_4))
                .py(z(SP_3))
                .gap(z(SP_3))
                .items_center()
                .rounded(z(RAD_MD))
                .bg(p.card)
                .border_1()
                .border_color(p.line)
                .child(
                    div()
                        .size(z(ROW_LIST))
                        .flex_none()
                        .rounded(z(RAD_MD))
                        .bg(p.acc.opacity(0.12))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::view::icon(ph!("columns"), crate::view::IC_MD, p.acc)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(z(SP_1))
                        .child(div().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i.t("board-empty")))
                        .child(div().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.subtle).child(i.t("board-empty-hint"))),
                )
                .child(
                    h_flex()
                        .id("board-empty-cta")
                        .flex_none()
                        .h(z(GLYPH_LG))
                        .px(z(SP_3))
                        .gap(z(SP_1))
                        .items_center()
                        .rounded(z(RAD_SM))
                        .bg(p.fill)
                        .border_1()
                        .border_color(p.border)
                        .cursor_pointer()
                        .hover(move |st| st.bg(p.hover).border_color(p.acc.opacity(0.5)))
                        .text_size(z(TXT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(if coord.is_some() { i.t("orch-open") } else { i.t("orch-start") })
                        .on_click(cx.listener(move |this, _, _, cx| match coord_id {
                            Some(id) => this.select(id, cx),
                            None => {
                                this.start_orchestrator(proj_for_empty.clone(), cx);
                            }
                        })),
                )
        });

        // ---- Full-height Kanban lanes (min_w 224px so titles never truncate) ------------
        let lanes_scroll = self.board_lanes_scroll.clone();
        let mut lanes = h_flex().id("lanes").debug_selector(|| "lanes".into()).items_stretch().gap(z(SP_3)).w_full().flex_1().min_h_0().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&lanes_scroll);
        for lane in LANES {
            let mut in_lane: Vec<&Card> = cards.iter().filter(|c| c.lane.code() == lane).collect();
            let count = in_lane.len();
            // The done lane only grows: draw the newest cards, not all of them (#326).
            let older = if lane == "done" { lane_older(count) } else { 0 };
            if older > 0 {
                in_lane.sort_unstable_by_key(|a| std::cmp::Reverse(a.id));
                in_lane.truncate(DONE_LANE_MAX);
            }
            let accent = lane_accent(lane, &p);
            let highlight_count = count > 0 && matches!(lane, "needs_you" | "ready" | "building" | "validating");

            let lane_h_scroll = lanes_scroll.clone();
            let mut list = v_flex()
                .id(SharedString::from(format!("lane-list-{lane}")))
                .debug_selector(move || format!("lane-list-{lane}"))
                .flex_1()
                .min_h_0()
                .p(z(SP_2))
                .gap(z(SP_2))
                .overflow_y_scroll()
                .on_scroll(move |ev, window, cx| {
                    let d = ev.delta.pixel_delta(window.line_height());
                    if ev.modifiers.shift || d.x.abs() > d.y.abs() {
                        let dx = if d.x.abs() > d.y.abs() { d.x } else { d.y };
                        let max_x = lane_h_scroll.max_offset().x;
                        if max_x > gpui::px(0.) {
                            let mut off = lane_h_scroll.offset();
                            off.x = (off.x + dx).clamp(-max_x, gpui::px(0.));
                            lane_h_scroll.set_offset(off);
                        }
                    }
                    // Never let plain vertical scroll bubble up to `lanes` (GPUI's
                    // overflow_x_scroll converts vertical wheel deltas into horizontal scroll).
                    cx.stop_propagation();
                });
            if lane == "inbox" {
                for row in self.watcher_row_views(project, &p, cx) {
                    list = list.child(row);
                }
            }
            if in_lane.is_empty() {
                list = list.child(
                    v_flex()
                        .w_full()
                        .px(z(SP_3))
                        .py(z(SP_4))
                        .rounded(z(RAD_MD))
                        .border_1()
                        .border_color(p.line.opacity(0.65))
                        .bg(p.content.opacity(if p.dark { 0.35 } else { 0.45 }))
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_center()
                                .text_size(z(TXT_SM))
                                .line_height(z(LEAD_SM))
                                .text_color(p.subtle.opacity(0.85))
                                .child(i.t(&format!("lane-empty-{lane}"))),
                        ),
                );
            } else {
                for c in &in_lane {
                    list = list.child(self.card_view(c, accent, &p, cx));
                }
                if older > 0 {
                    list = list.child(div().w_full().py(z(SP_2)).text_center().text_size(z(TXT_SM)).text_color(p.subtle).child(i.ta("lane-older", &[("n", older.into())])));
                }
            }

            let lane_indicator: AnyElement = if lane == "done" {
                crate::view::icon(Status::Ok.icon().unwrap_or_default(), 13., accent).into_any_element()
            } else {
                div().flex_none().size(z(SP_2)).rounded_full().bg(accent).into_any_element()
            };

            let lane_header = h_flex()
                .flex_none()
                .h(z(ROW_MAIN))
                .px(z(SP_3))
                .gap(z(SP_2))
                .items_center()
                .border_b_1()
                .border_color(p.line.opacity(0.75))
                .when(lane == "needs_you" && count > 0, |d| d.bg(p.amber.opacity(if p.dark { 0.08 } else { 0.07 })))
                .child(lane_indicator)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(z(TXT_MD))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if count > 0 { p.text } else { p.muted })
                        .child(i.t(&format!("lane-{lane}"))),
                )
                .when(lane == "inbox", |d| {
                    d.child(
                        h_flex()
                            .id("watcher-open")
                            .flex_none()
                            .gap(z(SP_1))
                            .px(z(SP_2))
                            .py(z(SP_1))
                            .items_center()
                            .rounded_full()
                            .cursor_pointer()
                            .bg(p.fill)
                            .hover(move |s| s.bg(p.hover))
                            .child(crate::view::icon(ph!("plus"), 11., p.subtle))
                            .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("watcher-button")))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_watcher_panel(cx))),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .rounded_full()
                        .font_family(mono.clone())
                        .text_size(z(TXT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(if highlight_count { p.tint(accent) } else { p.fill })
                        .text_color(if highlight_count { accent } else { p.subtle })
                        .child(count.to_string()),
                );

            lanes = lanes.child(
                v_flex()
                    .id(SharedString::from(format!("lane-{lane}")))
                    .debug_selector(move || format!("lane-{lane}"))
                    .flex_1()
                    .min_w(z(224.))
                    .h_full()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(z(RAD_LG))
                    .bg(p.chrome.opacity(if p.dark { 0.62 } else { 0.72 }))
                    .border_1()
                    .border_color(if lane == "needs_you" && count > 0 { p.amber.opacity(0.32) } else { p.line })
                    .drag_over::<DragCard>(move |st, _, _, _| st.bg(p.sel).border_color(p.acc.opacity(0.6)))
                    .on_drop(cx.listener(move |this, d: &DragCard, _, cx| {
                        if let Err(e) = this.move_card_via_client(d.id, lane, cx) {
                            tracing::warn!(card = d.id, lane, error = %e, "card not moved");
                        }
                    }))
                    .child(lane_header)
                    .child(list),
            );
        }

        let pick = self.design_pick_view(&p, cx);
        let watcher_panel = self.watcher_panel_view(project, &p, cx);
        v_flex()
            .size_full()
            .relative()
            .min_w_0()
            .min_h_0()
            .pt(z(SP_4))
            .px(z(SP_5))
            .pb(z(SP_4))
            .gap(z(SP_3))
            .child(header)
            .child(plain_strip)
            .child(status)
            .when_some(empty_banner, gpui::ParentElement::child)
            .child(lanes)
            .when_some(pick, gpui::ParentElement::child)
            .when_some(watcher_panel, gpui::ParentElement::child)
            .into_any_element()
    }

    /// The project's watchers as compact rows at the top of the inbox: state dot, target, state, pause/resume and remove (card #571).
    fn watcher_row_views(&self, project: &Path, p: &Pal, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = *p;
        let i = &self.i18n;
        let key = moe_host::orchestra::project_key(project);
        self.watcher_rows
            .iter()
            .filter(|(proj, _)| *proj == key)
            .enumerate()
            .map(|(n, (_, w))| {
                let (id, paused) = (w.id.clone(), w.state == "paused");
                let ended = w.state == "ended";
                let dot = match w.state {
                    "watching" => p.acc,
                    "fired" => p.amber,
                    _ => p.subtle,
                };
                let (pid, rid) = (id.clone(), id);
                h_flex()
                    .id(eid("watcher-row", n as i64))
                    .w_full()
                    .px(z(SP_2))
                    .py(z(SP_2))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded(z(RAD_MD))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.chrome)
                    .child(div().flex_none().size(z(SP_2)).rounded_full().bg(dot))
                    .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(if ended { p.subtle } else { p.text }).child(w.target.clone()))
                    .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t(&format!("watcher-state-{}", w.state))))
                    .when(!ended, |d| {
                        d.child(
                            div()
                                .id(eid("watcher-pause", n as i64))
                                .flex_none()
                                .cursor_pointer()
                                .text_size(z(TXT_SM))
                                .text_color(p.acc)
                                .child(i.t(if paused { "watcher-resume" } else { "watcher-pause" }))
                                .on_click(cx.listener(move |this, _, _, cx| this.pause_watcher(pid.clone(), !paused, cx))),
                        )
                    })
                    .child(
                        div()
                            .id(eid("watcher-remove", n as i64))
                            .flex_none()
                            .cursor_pointer()
                            .child(crate::view::icon(ph!("x"), 12., p.subtle))
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_watcher(rid.clone(), cx))),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The Watcher panel's "Vigiar Pull Request" command: paste a URL or `owner/repo#n`, tick the triggers, and watch (card #571, ADR 0070).
    fn watcher_panel_view(&self, project: &Path, p: &Pal, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = *p;
        let i = &self.i18n;
        let panel = self.watcher_panel.as_ref()?;
        let project = project.to_path_buf();
        let triggers = moe_host::watchers::Trigger::ALL.iter().enumerate().map(|(n, t)| {
            let on = panel.triggers[n];
            h_flex()
                .id(eid("watcher-trigger", n as i64))
                .gap(z(SP_2))
                .items_center()
                .cursor_pointer()
                .child(div().flex_none().size(z(SP_3)).rounded(z(RAD_SM)).border_1().border_color(if on { p.acc } else { p.border }).bg(if on { p.acc } else { p.chrome }))
                .child(div().text_size(z(TXT_SM)).text_color(p.text).child(i.t(&format!("watcher-trigger-{}", t.code()))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(panel) = this.watcher_panel.as_mut() {
                        panel.triggers[n] = !panel.triggers[n];
                    }
                    cx.notify();
                }))
        });
        Some(
            v_flex()
                .absolute()
                .top(z(60.))
                .right(z(SP_5))
                .w(z(360.))
                .rounded(z(RAD_MD))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .occlude()
                .child(
                    h_flex()
                        .w_full()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .items_center()
                        .border_b_1()
                        .border_color(p.line)
                        .child(div().flex_1().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.t("watcher-command")))
                        .child(div().id("watcher-close").cursor_pointer().child(crate::view::icon(ph!("x"), 13., p.subtle)).on_click(cx.listener(|this, _, _, cx| {
                            this.watcher_panel = None;
                            cx.notify();
                        }))),
                )
                .child(
                    v_flex()
                        .p(z(SP_3))
                        .gap(z(SP_2))
                        .child(gpui::component::input::Input::new(&self.watcher_input).small())
                        .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("watcher-triggers")))
                        .child(v_flex().gap(z(SP_1)).children(triggers))
                        .when_some(panel.error.clone(), |d, e| d.child(div().text_size(z(TXT_SM)).text_color(p.red).child(e)))
                        .child(
                            h_flex().justify_end().child(
                                Button::new("watcher-add")
                                    .small()
                                    .label(i.t("watcher-add"))
                                    .on_click(cx.listener(move |this, _, window, cx| this.add_watcher(&project, window, cx))),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn card_view(&self, c: &Card, lane_color: Hsla, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *p;
        let i = &self.i18n;
        let mono = cx.theme().mono_font_family.clone();
        let worker = c.worker.as_deref().and_then(|k| self.sessions().by_key(k));
        let wid = worker.map(moe_proto::SessionRead::id);
        let (id, title) = (c.id, c.title.clone());

        // Top metadata row: #id, urgent pill, attempt badge, external tracker icon.
        // Wraps: the chips (waits for, attempt) must never push the card wider than its lane.
        let mut top_meta = h_flex()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(z(SP_2))
            .child(div().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(format!("#{id}")));
        if c.urgent {
            top_meta = top_meta.child(
                div()
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.tint(p.red))
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.red)
                    .child(i.t("card-urgent")),
            );
        }
        let blockers = &c.blockers;
        if !blockers.is_empty() && c.lane != moe_proto::Lane::Done {
            let refs = blockers.iter().map(|b| format!("#{}", b.id)).collect::<Vec<_>>().join(", ");
            top_meta = top_meta.child(
                div()
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.tint(p.amber))
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.amber)
                    .child(i.ta("card-waits-for", &[("deps", refs.into())])),
            );
        }
        let report = c.consequences.clone();
        let open = self.cq_open.contains(&id);
        if let Some(r) = &report {
            let color = match r.badge() {
                moe_core::consequences::Badge::Low => p.green,
                moe_core::consequences::Badge::Medium => p.amber,
                moe_core::consequences::Badge::High => p.red,
            };
            top_meta = top_meta.child(
                div()
                    .id(eid("consequences", id))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(p.tint(color))
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .tooltip({
                        let tip = i.t("consequences-tip");
                        move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.cq_open.remove(&id) {
                            this.cq_open.insert(id);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(i.t(&format!("consequences-{}", r.badge().code()))),
            );
        }
        top_meta = top_meta.child(div().flex_1());
        if c.attempts > 1 {
            top_meta = top_meta.child(
                div()
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.fill)
                    .text_size(z(TXT_SM))
                    .text_color(p.subtle)
                    .child(i.ta("card-attempt", &[("n", c.attempts.into())])),
            );
        }
        if c.external_id.is_some() {
            top_meta = top_meta.child(crate::view::icon(ph!("bookmark-simple"), 12., p.subtle));
        }

        // The FigCraft frames this card implements, and whether the review checked them (ADR 0028).
        let frames = &c.frames;
        let checked = c.design_checked;
        let changed = self.design_changed.get(&id).cloned();
        let (changed_l, compare_l) = (i.t("card-design-changed"), i.t("card-design-compare"));
        let chips = (!frames.is_empty()).then(|| {
            h_flex()
                .w_full()
                .flex_wrap()
                .gap(z(SP_1))
                .children(frames.iter().map(|f| {
                    h_flex()
                        .max_w_full()
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .gap(z(SP_1))
                        .items_center()
                        .rounded(z(RAD_SM))
                        .bg(p.fill)
                        .child(crate::view::icon(ph!("bookmark-simple"), 11., p.subtle))
                        .child(div().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.muted).child(f.name.clone()))
                }))
                .when_some(changed, |d, (doc, frame)| {
                    d.child(
                        h_flex()
                            .id(eid("design-changed", id))
                            .px(z(SP_2))
                            .py(z(SP_1))
                            .gap(z(SP_1))
                            .items_center()
                            .rounded_full()
                            .bg(p.amber.opacity(0.16))
                            .cursor_pointer()
                            .child(crate::view::icon(ph!("warning-circle"), 11., p.amber))
                            .child(div().text_size(z(TXT_SM)).text_color(p.amber).child(changed_l.clone()))
                            .child(div().text_size(z(TXT_SM)).text_color(p.amber).font_weight(FontWeight::MEDIUM).child(compare_l.clone()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.compare_design(doc.clone(), frame, window, cx);
                            })),
                    )
                })
                .when(checked, |d| {
                    d.child(
                        h_flex()
                            .px(z(SP_2))
                            .py(z(SP_1))
                            .gap(z(SP_1))
                            .items_center()
                            .rounded_full()
                            .bg(p.tint(Status::Ok.color(&p)))
                            .child(crate::view::icon(Status::Ok.icon().unwrap_or_default(), 11., Status::Ok.color(&p)))
                            .child(div().text_size(z(TXT_SM)).text_color(Status::Ok.color(&p)).child(i.t("card-design-checked"))),
                    )
                })
        });

        // Optional branch pill when the card has a worktree branch.
        let branch_pill = c.branch.as_deref().filter(|b| !b.is_empty()).map(|branch| {
            h_flex()
                .max_w_full()
                .px(z(SP_2))
                .py(z(SP_1))
                .gap(z(SP_1))
                .items_center()
                .rounded(z(RAD_SM))
                .bg(p.fill)
                .child(crate::view::icon(ph!("git-branch"), 11., p.subtle))
                .child(div().min_w_0().truncate().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.muted).child(branch.to_string()))
        });

        // Live worker footer: agent icon, state, plan progress bar, and sanitized last line.
        let worker_footer = worker.map(|w| {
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
            let raw_last = w.transcript().last_agent_text().unwrap_or_default();
            let (last, last_err) = clean_status_line(raw_last);
            let active = w.working();

            v_flex()
                .w_full()
                .pt(z(SP_2))
                .mt(z(SP_1))
                .gap(z(SP_1))
                .border_t_1()
                .border_color(p.line)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(z(SP_2))
                        .text_size(z(TXT_SM))
                        .text_color(if active { p.text } else { p.subtle })
                        .child(img(format!("agents/{}.svg", w.agent_code())).size(z(SP_3)).flex_none())
                        .when(active, |d| d.child(div().flex_none().size(z(SP_2)).rounded_full().bg(p.acc)))
                        .when(asleep.is_some(), |d| d.child(crate::view::icon(ph!("clock"), 12., p.amber)))
                        .child(
                            div()
                                .id(eid("card-persona", id))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(state)
                                .when_some(persona_tip, |d, tip| d.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))),
                        )
                        .when_some(plan.filter(|(_, n)| *n > 0), |d, (done, n)| {
                            let ratio = (done as f32 / n as f32).clamp(0., 1.);
                            d.child(
                                h_flex()
                                    .flex_none()
                                    .gap(z(SP_1))
                                    .items_center()
                                    .child(
                                        div()
                                            .w(z(ROW_MAIN))
                                            .h(z(SP_1))
                                            .rounded_full()
                                            .bg(p.fill)
                                            .overflow_hidden()
                                            .child(div().h_full().w(px(f32::from(z(SP_6)) * ratio)).rounded_full().bg(if done == n { p.green } else { p.acc })),
                                    )
                                    .child(div().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(format!("{done}/{n}"))),
                            )
                        }),
                )
                .when(!last.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_size(z(TXT_SM))
                            .text_color(if last_err { p.red } else { p.subtle })
                            .child(last),
                    )
                })
        });

        let lanes_tr: Vec<(&'static str, String)> = LANES.iter().map(|l| (*l, i.t(&format!("lane-{l}")))).collect();
        let move_to = i.t("card-move");
        let link_design = i.t("card-link-design");
        let seen_l = self.design_changed.contains_key(&id).then(|| i.t("card-design-seen"));
        let entity = cx.entity();
        v_flex()
            .id(eid("card", id))
            .debug_selector(move || format!("card-{id}"))
            .w_full()
            .min_w_0()
            // The lane scrolls; a card must keep its height instead of shrinking under the clip.
            .flex_none()
            .gap(z(SP_2))
            .p(z(SP_3))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(if c.urgent { p.red.opacity(0.45) } else { p.border })
            .cursor_pointer()
            .hover(move |st| st.border_color(p.acc.opacity(0.65)).bg(p.card))
            .overflow_hidden()
            .child(top_meta)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(z(TXT_BASE))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(z(LEAD_SM))
                    .text_color(p.text)
                    .line_clamp(3)
                    .child(title.clone()),
            )
            .when_some(Some(c.note.clone()).filter(|n| !n.is_empty()), |d, n| {
                d.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .pl(z(SP_2))
                        .border_l_2()
                        .border_color(lane_color.opacity(0.55))
                        .text_size(z(TXT_SM))
                        .line_height(z(LEAD_SM))
                        .text_color(p.muted)
                        .line_clamp(2)
                        .child(n),
                )
            })
            .when_some(report.filter(|_| open).map(|r| consequences_section(&r, i, &p)), gpui::ParentElement::child)
            .when_some(chips, gpui::ParentElement::child)
            .when_some(branch_pill, gpui::ParentElement::child)
            .when_some(worker_footer, gpui::ParentElement::child)
            .on_drag(DragCard { id, title }, |d, _, _, cx| cx.new(|_| d.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(w) = wid {
                    this.select(w, cx);
                }
            }))
            .context_menu(move |menu, _, _| {
                let mut menu = menu.label(move_to.clone());
                for (lane, label) in &lanes_tr {
                    let (e, lane) = (entity.clone(), *lane);
                    menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| {
                        e.update(cx, |m, cx| {
                            let _ = m.move_card_via_client(id, lane, cx);
                        });
                    }));
                }
                menu = menu.separator().item(PopupMenuItem::new(link_design.clone()).on_click({
                    let e = entity.clone();
                    move |_, _, cx| e.update(cx, |m, cx| m.pick_design_frame(id, cx))
                }));
                if let Some(l) = seen_l.clone() {
                    let e = entity.clone();
                    menu = menu.item(PopupMenuItem::new(l).on_click(move |_, _, cx| e.update(cx, |m, cx| m.design_seen(id, cx))));
                }
                menu
            })
    }

    /// Opens the "Link design" popup: lists the frames of the open design document off the UI thread.
    pub fn pick_design_frame(&mut self, card: i64, cx: &mut Context<Self>) {
        let Some(project) = moe_host::store::read("card", |db| db.card(card)).map(|c| PathBuf::from(c.project)) else { return };
        self.design_pick = Some((card, Ok(vec![])));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let items = cx.background_executor().spawn(async move { moe_host::design_link::open_doc_frames(&project) }).await;
            this.update(cx, |m, cx| {
                if m.design_pick.as_ref().is_some_and(|(c, _)| *c == card) {
                    m.design_pick = Some((card, items));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The popup itself, over the board; None when closed.
    fn design_pick_view(&self, p: &Pal, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = *p;
        let i = &self.i18n;
        let (card, items) = self.design_pick.as_ref()?;
        let card = *card;
        let body = match items {
            Err(e) => div().p(z(SP_3)).text_size(z(TXT_SM)).text_color(p.red).child(e.clone()).into_any_element(),
            Ok(v) if v.is_empty() => div().p(z(SP_3)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("card-link-design-loading")).into_any_element(),
            Ok(v) => v_flex()
                .id("design-pick-list")
                .max_h(z(320.))
                .overflow_y_scroll()
                .children(v.iter().enumerate().map(|(n, it)| {
                    let it = it.clone();
                    h_flex()
                        .id(eid("design-pick", n as i64))
                        .w_full()
                        .px(z(SP_3))
                        .py(z(SP_1))
                        .gap(z(SP_2))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.fill))
                        .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.text).child(it.name.clone()))
                        .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(it.page.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.design_pick = None;
                            this.link_designs(card, vec![moe_host::design_link::DesignRef { doc: it.doc.clone(), frame: it.frame }], cx);
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        };
        Some(
            v_flex()
                .absolute()
                .top(z(60.))
                .right(z(SP_5))
                .w(z(340.))
                .rounded(z(RAD_MD))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .occlude()
                .child(
                    h_flex()
                        .w_full()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .items_center()
                        .border_b_1()
                        .border_color(p.line)
                        .child(div().flex_1().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.ta("card-link-design-title", &[("id", card.into())])))
                        .child(
                            div().id("design-pick-close").cursor_pointer().child(crate::view::icon(ph!("x"), 13., p.subtle)).on_click(cx.listener(|this, _, _, cx| {
                                this.design_pick = None;
                                cx.notify();
                            })),
                        ),
                )
                .child(body)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn done_lane_leaves_out_only_the_oldest() {
        assert_eq!(super::lane_older(0), 0);
        assert_eq!(super::lane_older(30), 0);
        assert_eq!(super::lane_older(31), 1);
        assert_eq!(super::lane_older(500), 470);
    }

    use super::*;

    #[test]
    fn clean_status_line_strips_markdown_and_detects_errors() {
        assert_eq!(
            clean_status_line("**Error:** You've hit your 5-hour limit"),
            ("You've hit your 5-hour limit".into(), true)
        );
        assert_eq!(
            clean_status_line("line 1\n\n### Working on `auth.rs` now"),
            ("Working on auth.rs now".into(), false)
        );
        assert_eq!(clean_status_line("   \n  "), (String::new(), false));
    }
}

#[cfg(test)]
mod lane_accent_tests {
    use super::*;

    /// Card #622: every lane accent is readable (WCAG AA 4.5:1) as text or icon on the board's surfaces, light and dark.
    #[test]
    fn lane_accents_pass_wcag_aa() {
        for dark in [false, true] {
            let p = Pal::new(dark);
            for lane in ["inbox", "building", "validating", "needs_you", "ready", "done"] {
                for (name, surface) in [("content", p.content), ("card", p.card)] {
                    let r = moe_ui::status::contrast(lane_accent(lane, &p), surface);
                    assert!(r >= 4.5, "{lane} on {name} (dark={dark}): {r:.2}");
                }
            }
        }
    }
}
