//! The kanban board of a project (orchestrator mode), card #701: full-height lanes of cards, drag-and-drop between lanes, the live worker
//! footer, the header with the engine pickers and the Autopilot button, the watchers and the "link design" popup. All of it is `impl Ui`:
//! the cards come from the read model (the caller hands them in), what the header and a card's footer say comes through [`ShellReads`] as
//! plain data ([`BoardHead`], [`WorkerFooter`], [`MenuEntry`]), and every write goes to the Host through [`ShellActions`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::PopupMenuItem;
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui::{div, img, prelude::*, px, AnyElement, Context, ElementId, FontWeight, Hsla, SharedString};
use moe_core::ph;
use moe_proto::{CardView as Card, Lane};

use moe_core::bundle::{done_count, join_refusal, member_state, members_of, MemberState};
use moe_proto::lanes::{drawn_bundles, drop_member_on_bundle, drop_on_bundle, drop_out_on_lane, lane_cards, lane_older, queue_drop, queue_sorted, DONE_LANE_MAX};

use crate::menu::{MoeContextMenuExt as _, MoeDropdown as _};
use crate::board::{consequences_section, fill_menu, join_menu, member_menu, project_badge, BoardAct, DragCard, OrchStatus, QueueWhere};
use crate::kit::icon;
use crate::shell::{ShellActions, ShellReads};
use crate::status::{lane_accent, Status};
use crate::theme::{z, Pal};
use crate::theme::{LEAD_SM, RAD_LG, RAD_MD, RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, SP_5, SP_6, TXT_BASE, TXT_HEAD, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// The folded Paused lane: wide enough for its name and count.
const PAUSED_STRIP_W: f32 = 72.;

/// Which of the header's three engine pickers (and so which menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    Orchestrator,
    Workers,
    Reviewers,
    /// A council role of the Autopilot dialog (`moe_core::council::ROLES`).
    Council(&'static str),
}

/// A header picker's button: the engine's icon (its code), the label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerView {
    pub icon: Option<String>,
    pub label: String,
}

/// The machine-wide heavy queue as the board header shows it (card #822, ADR 0114).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MachineHead {
    /// Heavy slots held now (gates, integrates, the bundle and worker cargo runs of every project).
    pub held: usize,
    pub cap: usize,
    /// Heavy tasks waiting in the line.
    pub waiting: usize,
}

/// The workers of the machine the project runs on, over every project there, against its limit (card MOE-1175).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineWorkersHead {
    pub name: String,
    pub running: i64,
    pub limit: i64,
    /// Projects whose next worker waits for a slot there.
    pub waiting: usize,
}

/// What the board's header says, worked out by the shell from the Host's settings and the coordinator's session.
pub struct BoardHead {
    pub name: String,
    pub icon_file: Option<PathBuf>,
    pub wip: usize,
    pub wip_max: i64,
    pub waiting: usize,
    pub gates: usize,
    /// How many gates may run at once (the gate queue's own limit, not part of the worker WIP).
    pub gates_max: usize,
    /// The machine-wide heavy queue over every project (card #822); all zero hides it.
    pub machine: MachineHead,
    /// None: the machine has no limit, or nothing runs or waits there.
    pub machine_workers: Option<MachineWorkersHead>,
    pub orchestrator: PickerView,
    pub workers: PickerView,
    pub reviewers: PickerView,
    /// The Autopilot is on for the project.
    pub auto_on: bool,
    /// The agent council or the consequence gate is on: the Autopilot button shows a dot.
    pub extras_on: bool,
    pub status: OrchStatus,
}

/// What the live footer of a card with a worker says.
pub struct WorkerFooter {
    pub agent: String,
    pub state: String,
    pub active: bool,
    pub asleep: bool,
    pub persona_tip: Option<String>,
    pub plan: Option<(usize, usize)>,
    pub last: String,
    pub last_err: bool,
}

/// One watcher row of the inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherRowView {
    pub id: String,
    pub target: String,
    /// `watching`, `fired`, `paused`, `ended`...
    pub state: String,
}

/// One frame the "Link design" popup offers.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignPickItem {
    pub doc: String,
    pub page: String,
    pub frame: i64,
    pub name: String,
}

/// The codes of the watcher triggers, in the order the panel lists them (the Host's `Trigger::ALL`; a test in the shell keeps them equal).
pub const WATCHER_TRIGGERS: [&str; 4] = ["checks_finished", "checks_failed", "review", "closed"];

/// The Watcher panel's view state.
pub struct WatcherPanel {
    /// Which of [`WATCHER_TRIGGERS`] are ticked.
    pub triggers: [bool; 4],
    pub error: Option<String>,
}

impl Default for WatcherPanel {
    fn default() -> Self {
        // The same default as `watch_pr`: checks finished and closed.
        Self { triggers: [true, false, false, true], error: None }
    }
}

/// What the board remembers between frames.
#[derive(Default)]
pub struct BoardState {
    /// Cards whose Consequences section is open.
    pub cq_open: HashSet<i64>,
    pub watcher_panel: Option<WatcherPanel>,
    /// The "Link design" popup: the card, and the frames (or why there are none).
    pub design_pick: Option<(i64, Result<Vec<DesignPickItem>, String>)>,
    /// Inbox cards picked with Ctrl/⌘-click, for the "Bundle" menu (card #697).
    pub picked: HashSet<i64>,
    /// Bundles drawn folded (their members hidden); a bundle is open by default.
    pub pack_closed: HashSet<i64>,
    /// The details popup of a bundle (its spec and log, each member's).
    pub pack_detail: Option<PackDetail>,
}

/// A bundle's details: one part for the bundle, then one per member. Empty `parts` while they are read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackDetail {
    pub pack: i64,
    pub parts: Vec<PackPart>,
}

/// One card of [`PackDetail`]: its spec and its log (kind, text).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackPart {
    pub id: i64,
    pub title: String,
    pub spec: String,
    pub log: Vec<(String, String)>,
}

fn eid(name: &'static str, n: i64) -> ElementId {
    ElementId::NamedInteger(name.into(), n as u64)
}

impl Ui {
    /// The board of `project`, drawn from `cards` (the read model's).
    pub fn board_view<V: ShellReads + ShellActions>(&self, shell: &V, project: &Path, cards: &[Card], p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let i = shell.i18n();
        let mono = cx.theme().mono_font_family.clone();
        let head = shell.board_head(project, cards);
        let details = shell.board_details();
        let plain = moe_proto::lanes::summary(cards);
        let running = head.status.running;
        let header = self.board_header(shell, project, &head, details, &p, cx);
        let plain_strip = self.plain_strip(shell, i, &plain, &p, cx);
        let status = self.orch_status_strip(i, project, head.status, &p, cx);
        let empty_banner = cards.is_empty().then(|| self.board_empty_banner(i, project, running, &p, cx));

        let packs = drawn_bundles(cards);
        // ---- Full-height Kanban lanes (min_w 224px so titles never truncate) ------------
        let lanes_scroll = shell.board_lanes_scroll().clone();
        let mut lanes = h_flex().id("lanes").debug_selector(|| "lanes".into()).items_stretch().gap(z(SP_3)).w_full().flex_1().min_h_0().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&lanes_scroll);
        for lane_e in Lane::ALL {
            let lane = lane_e.code();
            // A member is drawn inside its bundle's card, not in a lane; a member whose bundle is not on this board stays in its lane (no card is lost).
            let mut in_lane: Vec<&Card> = lane_cards(cards, lane, &packs);
            let count = in_lane.len();
            // The inbox is the start queue: cards with a place come first, by place (card #737).
            if lane == "inbox" {
                in_lane = queue_sorted(in_lane);
            }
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
                for row in self.watcher_row_views(shell, project, &p, cx) {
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
                        .child(div().text_center().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.subtle.opacity(0.85)).child(i.t(&format!("lane-empty-{lane}")))),
                );
            } else {
                for c in &in_lane {
                    list = list.child(self.board_card(shell, project, cards, c, accent, &p, cx));
                }
                if older > 0 {
                    list = list.child(div().w_full().py(z(SP_2)).text_center().text_size(z(TXT_SM)).text_color(p.subtle).child(i.ta("lane-older", &[("n", older.into())])));
                }
            }

            let lane_indicator: AnyElement = if lane == "done" {
                icon(Status::Ok.icon().unwrap_or_default(), 13., accent).into_any_element()
            } else {
                div().flex_none().size(z(SP_2)).rounded_full().bg(accent).into_any_element()
            };

            // The Paused lane folds to a strip that still takes a dropped card (card #1092).
            let foldable = lane == "paused";
            let folded = foldable && self.paused_folded;
            let lane_header = div()
                .id(SharedString::from(format!("lane-head-{lane}")))
                .debug_selector(move || format!("lane-head-{lane}"))
                .flex()
                .flex_none()
                .map(|d| if folded { d.flex_col().size_full().py(z(SP_3)).px(z(SP_1)) } else { d.h(z(ROW_MAIN)).px(z(SP_3)) })
                .when(foldable, |d| d.cursor_pointer().hover(move |s| s.bg(p.hover)).on_click(cx.listener(|this, _, _, cx| this.toggle_paused_lane(cx))))
                .gap(z(SP_2))
                .items_center()
                .when(!folded, |d| d.border_b_1().border_color(p.line.opacity(0.75)))
                .when(foldable, |d| d.child(icon(if folded { ph!("caret-right") } else { ph!("caret-left") }, 12., p.subtle)))
                .when(lane == "needs_you" && count > 0, |d| d.bg(p.amber.opacity(if p.dark { 0.08 } else { 0.07 })))
                .child(lane_indicator)
                .child(div().when(!folded, gpui::Styled::flex_1).min_w_0().truncate().text_size(z(if folded { TXT_SM } else { TXT_MD })).font_weight(FontWeight::SEMIBOLD).text_color(if count > 0 { p.text } else { p.muted }).child(i.t(&format!("lane-{lane}"))))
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
                            .child(icon(ph!("plus"), 11., p.subtle))
                            .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("watcher-button")))
                            .on_click(cx.listener(|this, _, _, cx| this.watcher_toggle_panel(cx))),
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
                    .map(|d| if folded { d.flex_none().w(z(PAUSED_STRIP_W)) } else { d.flex_1().min_w(z(224.)) })
                    .h_full()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(z(RAD_LG))
                    .bg(p.chrome.opacity(if p.dark { 0.62 } else { 0.72 }))
                    .border_1()
                    .border_color(if lane == "needs_you" && count > 0 { p.amber.opacity(0.32) } else { p.line })
                    .drag_over::<DragCard>(move |st, _, _, _| st.bg(p.sel).border_color(p.acc.opacity(0.6)))
                    .on_drop(cx.listener({
                        let project = project.to_path_buf();
                        move |this, d: &DragCard, _, cx| {
                        // A member dragged out of its bundle: dropped on the inbox it leaves the bundle; a member never moves lane by itself.
                        if d.pack.is_some() {
                            if let Some(op) = drop_out_on_lane(d.dragged(), lane) {
                                this.board_act(&project, BoardAct::Bundle(op), cx);
                            } else {
                                tracing::info!(card = d.id, lane, "a member of a bundle stays in it unless it is dropped on the inbox");
                            }
                            return;
                        }
                        if let Err(e) = this.board_move_card(d.id, lane, cx) {
                            tracing::warn!(card = d.id, lane, error = %e, "card not moved");
                        }
                        }
                    }))
                    .child(lane_header)
                    .when(!folded, |d| d.child(list)),
            );
        }

        let pick = self.design_pick_view(shell, &p, cx);
        let watcher_panel = self.watcher_panel_view(shell, project, &p, cx);
        let pack_detail = self.pack_detail_view(shell, &p, cx);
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
            .when_some(pack_detail, gpui::ParentElement::child)
            .into_any_element()
    }

    fn picker_button<V: ShellReads + ShellActions>(&self, shell: &V, project: &Path, id: &'static str, which: Picker, view: &PickerView, text: Hsla, p: &Pal, cx: &Context<V>) -> AnyElement {
        let p = *p;
        let (entity, proj) = (cx.entity(), project.to_path_buf());
        let _ = shell;
        Button::new(id)
            .ghost()
            .small()
            .child(
                h_flex()
                    .gap(z(SP_1))
                    .items_center()
                    .when_some(view.icon.clone(), |d, code| d.child(img(format!("agents/{code}.svg")).size(z(SP_3)).flex_none()))
                    .child(div().text_size(z(TXT_SM)).text_color(text).child(view.label.clone()))
                    .child(icon(ph!("caret-down"), 11., p.subtle)),
            )
            .moe_dropdown(move |menu, _, cx| {
                let entries = entity.read(cx).board_picker_entries(&proj, which);
                let menu = fill_menu(menu.min_w(z(230.)), &entity, &proj, entries);
                if which == Picker::Orchestrator {
                    menu.max_h(z(420.)).scrollable(true)
                } else {
                    menu
                }
            })
            .into_any_element()
    }

    fn board_header<V: ShellReads + ShellActions>(&self, shell: &V, project: &Path, head: &BoardHead, details: bool, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let i = shell.i18n();
        let mono = cx.theme().mono_font_family.clone();
        let (waiting, wip) = (head.waiting, head.wip);
        let orch_picker = self.picker_button(shell, project, "board-orch-engine", Picker::Orchestrator, &head.orchestrator, p.text, &p, cx);
        let workers_picker = self.picker_button(shell, project, "board-worker-engine", Picker::Workers, &head.workers, p.muted, &p, cx);
        let reviewers_picker = self.picker_button(shell, project, "board-reviewer-engine", Picker::Reviewers, &head.reviewers, p.muted, &p, cx);

        // ---- Autopilot button: opens the settings dialog (Autopilot, gate, agent council) ----
        let auto_on = head.auto_on;
        let extras_tip = i.t("autopilot-extras");
        let proj_ap = project.to_path_buf();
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
            .child(crate::morph::tracker(crate::autopilot_dialog::TRIGGER))
            .on_click(cx.listener(move |this, _, window, cx| this.open_autopilot_dialog(&proj_ap, window, cx)))
            .child(icon(ph!("lightning"), 13., if auto_on { p.acc } else { p.subtle }))
            .child(i.t(if auto_on { "autopilot-on" } else { "autopilot-off" }))
            .when(head.extras_on, |d| {
                d.child(div().id("board-autopilot-extras").size(z(SP_2)).rounded_full().bg(p.acc).tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(extras_tip.clone()).build(window, cx)))
            });
        let wip_label = i.ta("board-wip", &[("n", wip.into()), ("max", head.wip_max.into()), ("waiting", waiting.into()), ("gates", head.gates.into()), ("gates_max", head.gates_max.into())]);
        let m = head.machine;
        let wip_label = if m.cap > 0 && (m.held > 0 || m.waiting > 0) {
            format!("{wip_label} · {}", i.ta("board-machine", &[("n", m.held.into()), ("max", m.cap.into()), ("waiting", m.waiting.into())]))
        } else {
            wip_label
        };
        let wip_label = match &head.machine_workers {
            Some(w) => format!("{wip_label} · {}", i.ta("board-machine-workers", &[("machine", w.name.clone().into()), ("n", w.running.into()), ("max", w.limit.into()), ("waiting", w.waiting.into())])),
            None => wip_label,
        };
        // The run_task queues apart, one per kind (card #824): `Build 2/3 · Test 1 na fila · Deploy livre`.
        let queues: Vec<String> = shell.tasks_chip().map_or_else(Vec::new, |c| c.queues.iter().map(|q| crate::tasks_chip::queue_line(i, q)).collect());
        let wip_label = if queues.is_empty() { wip_label } else { format!("{wip_label} · {}", queues.join(" · ")) };
        let (running, proj_btn) = (head.status.running, project.to_path_buf());
        h_flex()
            .w_full()
            .items_center()
            .gap(z(SP_2))
            .flex_wrap()
            .child(project_badge(project, head.icon_file.clone(), &p))
            .child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(head.name.clone()))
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
                    .child(div().size(z(SP_2)).rounded_full().bg(if waiting > 0 { p.amber } else if wip > 0 { p.acc } else { p.subtle }))
                    .child(div().font_family(mono).text_size(z(TXT_SM)).text_color(if waiting > 0 { p.amber } else { p.muted }).child(wip_label)),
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
                    .bg(if running { p.chrome } else { p.acc })
                    .border_1()
                    .border_color(if running { p.border } else { p.acc })
                    .text_size(z(TXT_MD))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if running { p.text } else { p.on_acc() })
                    .hover(move |st| if running { st.bg(p.hover).border_color(p.acc.opacity(0.5)) } else { st.bg(p.acc.opacity(0.88)) })
                    .child(icon(ph!("tree-structure"), 14., if running { p.acc } else { p.on_acc() }))
                    .child(if running { i.t("orch-open") } else { i.t("orch-start") })
                    .on_click(cx.listener(move |this, _, _, cx| this.board_open_orchestrator(proj_btn.clone(), cx))),
            )
            .into_any_element()
    }

    /// The project's watchers as compact rows at the top of the inbox: state dot, target, state, pause/resume and remove (card #571).
    fn watcher_row_views<V: ShellReads + ShellActions>(&self, shell: &V, project: &Path, p: &Pal, cx: &mut Context<V>) -> Vec<AnyElement> {
        let p = *p;
        let i = shell.i18n();
        shell
            .watcher_rows_of(project)
            .into_iter()
            .enumerate()
            .map(|(n, w)| {
                let (id, paused) = (w.id.clone(), w.state == "paused");
                let ended = w.state == "ended";
                let dot = match w.state.as_str() {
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
                                .on_click(cx.listener(move |this, _, _, cx| this.watcher_pause(pid.clone(), !paused, cx))),
                        )
                    })
                    .child(
                        div()
                            .id(eid("watcher-remove", n as i64))
                            .flex_none()
                            .cursor_pointer()
                            .child(icon(ph!("x"), 12., p.subtle))
                            .on_click(cx.listener(move |this, _, _, cx| this.watcher_remove(rid.clone(), cx))),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The Watcher panel's "Vigiar Pull Request" command: paste a URL or `owner/repo#n`, tick the triggers, and watch (card #571, ADR 0070).
    fn watcher_panel_view<V: ShellReads + ShellActions>(&self, shell: &V, project: &Path, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        let p = *p;
        let i = shell.i18n();
        let panel = self.board.watcher_panel.as_ref()?;
        let project = project.to_path_buf();
        let triggers = WATCHER_TRIGGERS.iter().enumerate().map(|(n, code)| {
            let on = panel.triggers[n];
            h_flex()
                .id(eid("watcher-trigger", n as i64))
                .gap(z(SP_2))
                .items_center()
                .cursor_pointer()
                .child(div().flex_none().size(z(SP_3)).rounded(z(RAD_SM)).border_1().border_color(if on { p.acc } else { p.border }).bg(if on { p.acc } else { p.chrome }))
                .child(div().text_size(z(TXT_SM)).text_color(p.text).child(i.t(&format!("watcher-trigger-{code}"))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(panel) = this.ui_mut().board.watcher_panel.as_mut() {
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
                        .child(div().id("watcher-close").cursor_pointer().child(icon(ph!("x"), 13., p.subtle)).on_click(cx.listener(|this, _, _, cx| {
                            this.ui_mut().board.watcher_panel = None;
                            cx.notify();
                        }))),
                )
                .child(
                    v_flex()
                        .p(z(SP_3))
                        .gap(z(SP_2))
                        .child(gpui::component::input::Input::new(shell.watcher_input()).small())
                        .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("watcher-triggers")))
                        .child(v_flex().gap(z(SP_1)).children(triggers))
                        .when_some(panel.error.clone(), |d, e| d.child(div().text_size(z(TXT_SM)).text_color(p.red).child(e)))
                        .child(
                            h_flex().justify_end().child(
                                Button::new("watcher-add")
                                    .small()
                                    .label(i.t("watcher-add"))
                                    .on_click(cx.listener(move |this, _, window, cx| this.watcher_add(&project, window, cx))),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn board_card<V: ShellReads + ShellActions>(&self, shell: &V, project: &Path, cards: &[Card], c: &Card, lane_color: Hsla, p: &Pal, cx: &mut Context<V>) -> impl IntoElement {
        let p = *p;
        let i = shell.i18n();
        let mono = cx.theme().mono_font_family.clone();
        let worker = c.worker.as_deref().and_then(|k| shell.sessions().by_key(k));
        let wid = worker.map(moe_proto::SessionRead::id);
        let (id, title) = (c.id, c.title.clone());
        // Wraps: the chips (waits for, attempt) must never push the card wider than its lane.
        let mut top_meta = h_flex().w_full().min_w_0().flex_wrap().items_center().gap(z(SP_2)).child(div().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(c.code()));
        if let Some(n) = c.issue {
            top_meta = top_meta.child(div().debug_selector(move || format!("card-issue-{id}-{n}")).font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(format!("GitHub #{n}")));
        }
        if c.urgent {
            top_meta = top_meta.child(div().px(z(SP_2)).py(z(SP_1)).rounded_full().bg(p.tint(p.red)).text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.red).child(i.t("card-urgent")));
        }
        if c.orchestrator {
            top_meta = top_meta.child(
                h_flex()
                    .debug_selector(move || format!("card-orchestrator-{id}"))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .gap(z(SP_1))
                    .items_center()
                    .rounded_full()
                    .bg(p.tint(p.acc))
                    .child(icon(ph!("tree-structure"), 11., p.acc))
                    .child(div().text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.acc).child(i.t("card-orchestrator"))),
            );
        }
        if let Some(who) = &c.person {
            let tip = i.t("card-person-tip");
            top_meta = top_meta.child(
                h_flex()
                    .id(eid("card-person", id))
                    .debug_selector(move || format!("card-person-{id}"))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .gap(z(SP_1))
                    .items_center()
                    .rounded_full()
                    .bg(p.tint(p.acc))
                    .child(icon(ph!("github-logo"), 11., p.acc))
                    .child(div().text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.acc).child(i.ta("card-person", &[("who", who.as_str().into())])))
                    .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)),
            );
        }
        if let Some(n) = shell.heavy_place(id) {
            top_meta = top_meta.child(
                div()
                    .debug_selector(move || format!("heavy-place-{id}-{n}"))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.tint(p.acc))
                    .font_family(mono.clone())
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.acc)
                    .child(i.ta("card-heavy-place", &[("n", n.into())])),
            );
        }
        if let Some(n) = c.queue_place {
            top_meta = top_meta.child(
                div()
                    .debug_selector(move || format!("queue-place-{id}-{n}"))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.tint(p.acc))
                    .font_family(mono.clone())
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.acc)
                    .child(i.ta("card-queue-place", &[("n", n.into())])),
            );
        }
        // A card waiting on the user keeps its worker's slot (`in_wip`): say so, or a full project looks stuck for no reason (card #1156).
        if c.lane == Lane::NeedsYou && c.in_wip() {
            top_meta = top_meta.child(
                div()
                    .debug_selector(move || format!("holds-slot-{id}"))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.tint(p.amber))
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.amber)
                    .child(i.t("card-holds-slot")),
            );
        }
        let blockers = &c.blockers;
        if !blockers.is_empty() && c.lane != Lane::Done {
            let refs = blockers.iter().map(|b| shell.card_code(b.id)).collect::<Vec<_>>().join(", ");
            top_meta = top_meta.child(div().px(z(SP_2)).py(z(SP_1)).rounded_full().bg(p.tint(p.amber)).text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.amber).child(i.ta("card-waits-for", &[("deps", refs.into())])));
        }
        let report = c.consequences.clone();
        let open = self.board.cq_open.contains(&id);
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
                        let open = &mut this.ui_mut().board.cq_open;
                        if !open.remove(&id) {
                            open.insert(id);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(i.t(&format!("consequences-{}", r.badge().code()))),
            );
        }
        top_meta = top_meta.child(div().flex_1());
        if let Some(m) = c.model.as_deref().filter(|m| !m.is_empty()) {
            top_meta = top_meta.child(div().px(z(SP_2)).py(z(SP_1)).rounded_full().bg(p.fill).text_size(z(TXT_SM)).text_color(p.subtle).child(crate::card_badge::model_label(m)));
        }
        if c.attempts > 1 {
            top_meta = top_meta.child(div().px(z(SP_2)).py(z(SP_1)).rounded_full().bg(p.fill).text_size(z(TXT_SM)).text_color(p.subtle).child(i.ta("card-attempt", &[("n", c.attempts.into())])));
        }
        // The external link: the owner's icon and the number, opened or copied by a click (card #732).
        if let Some(link) = c.external_id.as_deref().and_then(|e| crate::link_chip::resolve(shell, e)) {
            top_meta = top_meta.child(crate::link_chip::link_chip(&link, p, cx));
        }

        // The FigCraft frames this card implements, and whether the review checked them (ADR 0028).
        let frames = &c.frames;
        let checked = c.design_checked;
        let changed = shell.design_changed_of(id);
        let (changed_l, compare_l) = (i.t("card-design-changed"), i.t("card-design-compare"));
        let seen_l = changed.is_some().then(|| i.t("card-design-seen"));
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
                        .child(icon(ph!("bookmark-simple"), 11., p.subtle))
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
                            .child(icon(ph!("warning-circle"), 11., p.amber))
                            .child(div().text_size(z(TXT_SM)).text_color(p.amber).child(changed_l.clone()))
                            .child(div().text_size(z(TXT_SM)).text_color(p.amber).font_weight(FontWeight::MEDIUM).child(compare_l.clone()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.design_compare(doc.clone(), frame, window, cx);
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
                            .child(icon(Status::Ok.icon().unwrap_or_default(), 11., Status::Ok.color(&p)))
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
                .child(icon(ph!("git-branch"), 11., p.subtle))
                .child(div().min_w_0().truncate().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.muted).child(branch.to_string()))
        });

        // Live worker footer: agent icon, state, plan progress bar, and sanitized last line.
        let worker_footer = shell.worker_footer_of(c).map(|f| {
            let persona_tip = f.persona_tip.clone();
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
                        .text_color(if f.active { p.text } else { p.subtle })
                        .child(img(format!("agents/{}.svg", f.agent)).size(z(SP_3)).flex_none())
                        .when(f.active, |d| d.child(div().flex_none().size(z(SP_2)).rounded_full().bg(p.acc)))
                        .when(f.asleep, |d| d.child(icon(ph!("clock"), 12., p.amber)))
                        .child(
                            div()
                                .id(eid("card-persona", id))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(f.state.clone())
                                .when_some(persona_tip, |d, tip| d.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))),
                        )
                        .when_some(f.plan.filter(|(_, n)| *n > 0), |d, (done, n)| {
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
                .when(!f.last.is_empty(), |d| d.child(div().w_full().min_w_0().truncate().text_size(z(TXT_SM)).text_color(if f.last_err { p.red } else { p.subtle }).child(f.last.clone())))
        });

        // ---- A bundle (card #697): its header with the progress, and its members inside, folded or open ----
        let members: Vec<&Card> = if c.bundle { members_of(cards, id) } else { vec![] };
        let closed = self.board.pack_closed.contains(&id);
        let picked = self.board.picked.contains(&id);
        let free = join_refusal(c, &c.project, 0).is_none();
        let pack_lane = c.lane.code();
        let pack_head = c.bundle.then(|| {
            let (done_n, total) = (done_count(&members), members.len());
            h_flex()
                .id(eid("pack-head", id))
                .debug_selector(move || format!("pack-head-{id}"))
                .w_full()
                .min_w_0()
                .items_center()
                .gap(z(SP_2))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let closed = &mut this.ui_mut().board.pack_closed;
                    if !closed.remove(&id) {
                        closed.insert(id);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(icon(ph!("package"), 15., p.acc))
                .child(div().text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.acc).child(i.t("bundle-label")))
                .child(
                    div()
                        .id(eid("pack-progress", id))
                        .debug_selector(move || format!("pack-progress-{id}-{done_n}-{total}"))
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .rounded_full()
                        .bg(if total > 0 && done_n == total { p.tint(p.green) } else { p.tint(p.acc) })
                        .font_family(mono.clone())
                        .text_size(z(TXT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if total > 0 && done_n == total { p.green } else { p.acc })
                        .child(i.ta("bundle-progress", &[("done", done_n.into()), ("n", total.into())])),
                )
                .child(div().flex_1())
                .child(icon(if closed { ph!("caret-right") } else { ph!("caret-down") }, 12., p.subtle))
        });
        let pack_body = (c.bundle && !closed && !members.is_empty()).then(|| {
            v_flex().w_full().min_w_0().gap(z(SP_1)).children(members.iter().map(|m| {
                let state = member_state(m.lane.code(), pack_lane);
                let mid = m.id;
                let (state_icon, state_color): (AnyElement, Hsla) = match state {
                    MemberState::Done => (icon(Status::Ok.icon().unwrap_or_default(), 13., p.green).into_any_element(), p.green),
                    MemberState::Back => (icon(ph!("warning-circle"), 13., p.amber).into_any_element(), p.amber),
                    MemberState::Todo => (div().flex_none().size(z(SP_2)).rounded_full().border_1().border_color(p.subtle).into_any_element(), p.subtle),
                };
                let mtitle = m.title.clone();
                let draggable = true; // taking a member out has no rule of its own: the database judges it, as for the MCP
                let menu_entries = member_menu(i, m);
                let (entity, proj) = (cx.entity(), project.to_path_buf());
                h_flex()
                    .id(eid("member", mid))
                    .debug_selector(move || format!("member-{mid}"))
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(z(SP_2))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded(z(RAD_SM))
                    .bg(p.fill)
                    .when(draggable, |d| d.cursor_grab().hover(move |s| s.bg(p.hover)))
                    .child(div().debug_selector(move || format!("member-{mid}-{}", state.code())).flex_none().child(state_icon))
                    .child(div().flex_none().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(m.code()))
                    .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.text).child(m.title.clone()))
                    .child(div().flex_none().text_size(z(TXT_SM)).text_color(state_color).child(i.t(&format!("bundle-state-{}", state.code()))))
                    .when(draggable, |d| d.on_drag(DragCard { id: mid, code: m.code(), title: mtitle, pack: Some(id), free: false }, |d, _, _, cx| cx.new(|_| d.clone())))
                    .moe_context_menu(move |menu, _, _| fill_menu(menu, &entity, &proj, menu_entries.clone()))
            }))
        });
        let pack_foot = c.bundle.then(|| {
            h_flex().w_full().justify_end().child(
                div()
                    .id(eid("pack-detail", id))
                    .debug_selector(move || format!("pack-detail-{id}"))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded_full()
                    .bg(p.fill)
                    .hover(move |s| s.bg(p.hover))
                    .text_size(z(TXT_SM))
                    .text_color(p.subtle)
                    .child(i.t("bundle-open"))
                    .on_click(cx.listener({
                        let project = project.to_path_buf();
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.board_act(&project, BoardAct::BundleDetail(id), cx);
                        }
                    })),
            )
        });
        // The "Bundle" entries of an inbox card's menu (nothing for a card that cannot join).
        let join_entries = join_menu(i, cards, &self.board.picked, c);
        let (entity_join, project_join) = (cx.entity(), project.to_path_buf());
        let can_drop_in = c.bundle && c.lane == Lane::Inbox;
        let pack_card = c.clone();
        let project_drop = project.to_path_buf();
        let picked_tip = i.t("bundle-select-tip");

        // The start queue (card #737): the cards shown in line, the menu entries and the drop of a card dragged inside the line.
        let queued = c.queue_place.is_some();
        let line: Vec<i64> = if queued { queue_sorted(cards.iter().filter(|k| k.lane == Lane::Inbox && k.queue_place.is_some() && k.pack_id.is_none()).collect()).iter().map(|k| k.id).collect() } else { vec![] };
        let queue_menu: Vec<(String, QueueWhere)> = if queued { vec![(i.t("card-queue-now"), QueueWhere::Now), (i.t("card-queue-next"), QueueWhere::Next), (i.t("card-queue-end"), QueueWhere::End)] } else { vec![] };
        let (project_queue, line_over, project_menu) = (project.to_path_buf(), line.clone(), project.to_path_buf());
        let lanes_tr: Vec<(&'static str, String)> = Lane::ALL.iter().map(|l| (l.code(), i.t(&format!("lane-{}", l.code())))).collect();
        let move_to = i.t("card-move");
        let link_design = i.t("card-link-design");
        let public_spec = c.issue.map(|_| (i.t("card-public-spec"), c.public_spec));
        let project_public = project.to_path_buf();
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
            .border_color(if picked { p.acc } else if c.urgent { p.red.opacity(0.45) } else if c.bundle { p.acc.opacity(0.4) } else { p.border })
            .when(c.bundle, gpui::Styled::border_l_4)
            .when(picked, |d| d.bg(p.tint(p.acc)))
            .cursor_pointer()
            .hover(move |st| st.border_color(p.acc.opacity(0.65)).bg(p.card))
            .overflow_hidden()
            .when_some(pack_head, gpui::ParentElement::child)
            .child(top_meta)
            .child(div().w_full().min_w_0().text_size(z(TXT_BASE)).font_weight(FontWeight::MEDIUM).line_height(z(LEAD_SM)).text_color(p.text).line_clamp(3).child(title.clone()))
            .when_some(Some(c.note.clone()).filter(|n| !n.is_empty()), |d, n| {
                d.child(div().w_full().min_w_0().pl(z(SP_2)).border_l_2().border_color(lane_color.opacity(0.55)).text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).line_clamp(2).child(n))
            })
            .when_some(pack_body, gpui::ParentElement::child)
            .when_some(pack_foot, gpui::ParentElement::child)
            .when_some(report.filter(|_| open).map(|r| consequences_section(&r, i, &p)), gpui::ParentElement::child)
            .when_some(chips, gpui::ParentElement::child)
            .when_some(branch_pill, gpui::ParentElement::child)
            .when_some(worker_footer, gpui::ParentElement::child)
            .on_drag(DragCard { id, code: c.code(), title, pack: None, free }, |d, _, _, cx| cx.new(|_| d.clone()))
            .when(free, |d| {
                d.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(picked_tip.clone()).build(window, cx))
            })
            .when(queued && !can_drop_in, |d| {
                d.drag_over::<DragCard>(move |st, drag, _, _| if line_over.contains(&drag.id) && drag.id != id { st.border_color(p.acc) } else { st }).on_drop(cx.listener(move |this, d: &DragCard, _, cx| {
                    if let Some(order) = queue_drop(&line, d.id, Some(id)) {
                        this.board_act(&project_queue, BoardAct::QueueReorder(order), cx);
                    }
                }))
            })
            .when(can_drop_in, |d| {
                let pack_over = pack_card.clone();
                d.drag_over::<DragCard>(move |st, drag, _, _| if drop_on_bundle(&pack_over, drag.dragged()).is_some() { st.bg(p.sel).border_color(p.acc) } else { st })
                    .on_drop(cx.listener(move |this, d: &DragCard, _, cx| {
                        // A free card joins; a member dropped on a bundle is refused with the rule's reason (a toast); any other card is moved to the inbox as the lane would.
                        if let Some(op) = drop_on_bundle(&pack_card, d.dragged()).or_else(|| drop_member_on_bundle(&pack_card, d.dragged())) {
                            this.board_act(&project_drop, BoardAct::Bundle(op), cx);
                        } else if d.pack.is_none()
                            && let Err(e) = this.board_move_card(d.id, "inbox", cx)
                        {
                            tracing::warn!(card = d.id, error = %e, "card not moved");
                        }
                    }))
            })
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                // Ctrl/⌘-click picks an inbox card for the "Bundle" menu; a plain click opens the worker's session.
                if free && ev.modifiers().secondary(cx) {
                    let picked = &mut this.ui_mut().board.picked;
                    if !picked.remove(&id) {
                        picked.insert(id);
                    }
                    cx.notify();
                } else if let Some(w) = wid {
                    this.select_session(w, cx);
                }
            }))
            .moe_context_menu(move |menu, _, _| {
                let mut menu = menu;
                for (label, mode) in &queue_menu {
                    let (e, mode, project) = (entity.clone(), *mode, project_menu.clone());
                    menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| e.update(cx, |m, cx| m.board_act(&project, BoardAct::Queue { card: id, mode }, cx))));
                }
                if !queue_menu.is_empty() {
                    menu = menu.separator();
                }
                let mut menu = menu.label(move_to.clone());
                for (lane, label) in &lanes_tr {
                    let (e, lane) = (entity.clone(), *lane);
                    menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| {
                        e.update(cx, |m, cx| {
                            let _ = m.board_move_card(id, lane, cx);
                        });
                    }));
                }
                menu = menu.separator().item(PopupMenuItem::new(link_design.clone()).on_click({
                    let e = entity.clone();
                    move |_, _, cx| e.update(cx, |m, cx| m.design_pick_open(id, cx))
                }));
                if let Some((label, on)) = public_spec.clone() {
                    let (e, project) = (entity.clone(), project_public.clone());
                    menu = menu.item(PopupMenuItem::new(label).checked(on).on_click(move |_, _, cx| e.update(cx, |m, cx| m.board_act(&project, BoardAct::PublicSpec { card: id, on: !on }, cx))));
                }
                if let Some(l) = seen_l.clone() {
                    let e = entity.clone();
                    menu = menu.item(PopupMenuItem::new(l).on_click(move |_, _, cx| e.update(cx, |m, cx| m.design_seen(id, cx))));
                }
                if !join_entries.is_empty() {
                    menu = fill_menu(menu.separator(), &entity_join, &project_join, join_entries.clone());
                }
                menu
            })
    }

    /// The details of a bundle (card #697), over the board: its own spec and log, then each member's. None when closed.
    fn pack_detail_view<V: ShellReads + ShellActions>(&self, shell: &V, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        let (i, p) = (shell.i18n(), *p);
        let mono = cx.theme().mono_font_family.clone();
        let d = self.board.pack_detail.as_ref()?;
        let pack = d.pack;
        let section = |label: String| div().w_full().pt(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.subtle).child(label);
        let body = if d.parts.is_empty() {
            div().p(z(SP_3)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("bundle-detail-loading")).into_any_element()
        } else {
            v_flex()
                .id("pack-detail-list")
                .max_h(z(480.))
                .overflow_y_scroll()
                .p(z(SP_3))
                .gap(z(SP_3))
                .children(d.parts.iter().map(|part| {
                    let mut col = v_flex()
                        .w_full()
                        .min_w_0()
                        .gap(z(SP_1))
                        .child(
                            h_flex()
                                .w_full()
                                .gap(z(SP_2))
                                .child(div().flex_none().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(shell.card_code(part.id)))
                                .child(div().flex_1().min_w_0().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(part.title.clone())),
                        )
                        .child(section(i.t("bundle-detail-spec")))
                        .child(div().w_full().min_w_0().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).child(part.spec.clone()))
                        .child(section(i.t("bundle-detail-log")));
                    if part.log.is_empty() {
                        col = col.child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("bundle-detail-empty")));
                    }
                    for (kind, text) in &part.log {
                        col = col.child(div().w_full().min_w_0().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).child(format!("{kind}: {text}")));
                    }
                    col
                }))
                .into_any_element()
        };
        Some(
            v_flex()
                .id("pack-detail-panel")
                .debug_selector(|| "pack-detail-panel".into())
                .absolute()
                .top(z(60.))
                .right(z(SP_5))
                .w(z(420.))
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
                        .gap(z(SP_2))
                        .border_b_1()
                        .border_color(p.line)
                        .child(icon(ph!("package"), 14., p.acc))
                        .child(div().flex_1().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.ta("bundle-detail-title", &[("id", shell.card_code(pack).into())])))
                        .child(div().id("pack-detail-close").debug_selector(|| "pack-detail-close".into()).cursor_pointer().child(icon(ph!("x"), 13., p.subtle)).on_click(cx.listener(|this, _, _, cx| {
                            this.ui_mut().board.pack_detail = None;
                            cx.notify();
                        }))),
                )
                .child(body)
                .into_any_element(),
        )
    }

    /// The "Link design" popup, over the board; None when closed.
    fn design_pick_view<V: ShellReads + ShellActions>(&self, shell: &V, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        let p = *p;
        let i = shell.i18n();
        let (card, items) = self.board.design_pick.as_ref()?;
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
                            this.ui_mut().board.design_pick = None;
                            this.design_link(card, it.doc.clone(), it.frame, cx);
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
                        .child(div().flex_1().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.ta("card-link-design-title", &[("id", shell.card_code(card).into())])))
                        .child(div().id("design-pick-close").cursor_pointer().child(icon(ph!("x"), 13., p.subtle)).on_click(cx.listener(|this, _, _, cx| {
                            this.ui_mut().board.design_pick = None;
                            cx.notify();
                        }))),
                )
                .child(body)
                .into_any_element(),
        )
    }
}
