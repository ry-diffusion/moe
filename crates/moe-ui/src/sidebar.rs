//! The sidebar (cards #481, #492, #623, #647, #668; drawn here since #683): projects → branches → sessions on the Code tab, the chats on the
//! Chat tab, the search, the archive, the bulk bar and the footer. `impl Ui`-style: the state it owns is in [`Ui`], the data it reads comes
//! through [`ShellReads`] and what a click does goes through [`ShellActions`]. The menus (a row's, a project's) are built by the shell
//! (`ShellActions::session_menu`, `project_menu`): they are the shell's own commands in a popup.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::component::{Sizable as _, h_flex, v_flex};
use gpui::{AnimationExt as _, AnyElement, Context, FontWeight, IntoElement, div, img, prelude::*};
use moe_core::ph;
use moe_proto::SessionRead;

use crate::menu::{MoeContextMenuExt as _};
use crate::card_badge::leading_card_id;
use crate::group_column::{Activity, GroupFilter};
use crate::kit::{IC_MD, IC_SM, IC_XS, cds_icon_btn, eid, icon, icon_slot};
use crate::session_index::{NO_BRANCH, SessionIndex};
use crate::shell::{ShellActions, ShellReads};
use crate::sidebar_list::{
    AgentGroup, DragProject, DragSession, archived_newest_first, archived_rows_to_build, drawn_order, hash, live_cwds, order_agent_groups, plain_card_name, pulse_animation,
    should_load_next_page, trailing_with_actions,
};
use crate::sidebar_measures::{ITEM_GAP, ITEM_RADIUS, PROJECT_ICON, SECTION_H, selected_fill};
use gpui::component::menu::PopupMenuItem;
use moe_core::sidebar_layout::{LayoutOp, Section, Slot, project_folded};
use crate::tab::MainTab;
use crate::tasks::{SubEntry, SubKey, fold_subs};
use crate::theme::{GLYPH_LG, Pal, RAD_MD, RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_BASE, TXT_MD, TXT_SM, z};
use crate::ui::Ui;

/// The sidebar's width, and the title bar's height it leaves room for.
pub const SIDEBAR_W: f32 = 248.;

/// What the open sidebar takes of the window: its own width, plus the group column's when that is on (card #771).
pub fn left_width(ui: &Ui) -> f32 {
    SIDEBAR_W + if ui.group_column { crate::group_column::COL_W } else { 0. }
}
pub const BAR_H: f32 = crate::chrome::BAR_H;
const ROW_H: f32 = ROW_LIST;
/// The row of a card's agent: the task's name over its model, state and time (card #973). The two lines take 44 units, so this leaves
/// 5 above and below them.
const AGENT_ROW_H: f32 = 54.;

/// The menu body of a row, as the shell builds it.
pub type MenuFn = Rc<dyn Fn(gpui::component::menu::PopupMenu, &mut gpui::Window, &mut Context<gpui::component::menu::PopupMenu>) -> gpui::component::menu::PopupMenu>;

/// Records the hover state of a row with hover-only actions; repaints only on change.
fn track_row_hover<S: ShellActions>(this: &mut S, key: (&'static str, u64), hovered: bool, cx: &mut Context<S>) {
    if this.ui_mut().row_hover.insert(key, hovered).unwrap_or(false) != hovered {
        cx.notify();
    }
}

/// The orchestrator's agents the sidebar lists (running first, then newest; at most `SUBS_SHOWN` unless opened) and how many are folded under "More".
fn shown_agents<S: ShellReads>(reads: &S, ix: &SessionIndex<'_>, cid: u64) -> (Vec<u64>, usize) {
    let all = ix.agents(cid).map(|w| SubEntry { key: SubKey::Session(w.id()), running: w.working(), at: w.last_activity() }).collect();
    let (rows, hidden) = fold_subs(all, reads.agents_open(cid));
    (rows.into_iter().filter_map(|e| if let SubKey::Session(id) = e.key { Some(id) } else { None }).collect(), hidden)
}

/// The orchestrator's agents exactly as the sidebar draws them: grouped by card, and inside a card worker, then reviewer, then the rest.
/// Render and Shift-range both use it.
fn agent_groups<S: ShellReads>(reads: &S, ix: &SessionIndex<'_>, cid: u64) -> Vec<AgentGroup> {
    let items: Vec<(u64, Option<i64>, &str)> = shown_agents(reads, ix, cid).0.iter().filter_map(|id| ix.get(*id).map(|s| (s.id(), leading_card_id(s), s.role()))).collect();
    order_agent_groups(&items)
}

/// The dot of a group in the group column (card #771), from what the sidebar already reads: the sessions it lists under the group's
/// projects (the orchestrator, its agents, the chats and what they started) and the lane of the card each one works on. No new query.
fn group_activity<S: ShellReads>(reads: &S, ix: &SessionIndex<'_>, projects: &[String]) -> Option<Activity> {
    let mut facts: Vec<(bool, bool)> = vec![];
    let mut note = |s: &dyn SessionRead| {
        if !s.archived() {
            let waiting = leading_card_id(s).and_then(|card| reads.card_badge_state(card)).is_some_and(|(lane, ..)| lane == "needs_you");
            facts.push((s.working(), waiting));
        }
    };
    for key in projects {
        let proj = PathBuf::from(key);
        if let Some(c) = reads.coordinator(&proj).and_then(|c| ix.get(c)) {
            note(c);
            ix.agents(c.id()).for_each(&mut note);
        }
        let wts = reads.worktrees_of(&proj);
        let dirs: Vec<&std::path::Path> = wts.iter().map(|(d, _)| d.as_path()).collect();
        for (dir, branch, _) in ix.chat_groups(&proj, &dirs) {
            for s in ix.chats_in_group(&dir, &branch) {
                note(*s);
                ix.children(s.id()).iter().copied().for_each(&mut note);
            }
        }
    }
    Activity::of(facts)
}

/// Where a project row sits and what its hover counter shows (card #735).
pub struct RowPlace {
    pub slot: Slot,
    /// The folder as the Host stores it: the key the layout uses.
    pub key: String,
    /// Work folders with no session yet, shown as a count while the row is hovered.
    pub other_folders: usize,
    pub other_open: bool,
}

// A quota deadline belongs to the whole account. Only show it on rows with work.
fn row_reset(reads: &impl ShellReads, session: &dyn SessionRead) -> Option<i64> {
    if !has_reset_work(session.archived(), session.working(), session.sleep_cut(), session.has_unsent()) {
        return None;
    }
    reads.sleeping_until(session.id()).filter(|&until| until > reads.now_zoned().timestamp().as_second())
}

fn has_reset_work(archived: bool, working: bool, interrupted: bool, pending: bool) -> bool {
    !archived && (working || interrupted || pending)
}

#[test]
fn sidebar_reset_is_local_to_the_session_even_on_a_shared_account() {
    assert!(!has_reset_work(false, false, false, false));
    assert!(has_reset_work(false, true, false, false));
    assert!(has_reset_work(false, false, true, false));
    assert!(has_reset_work(false, false, false, true));
    assert!(!has_reset_work(true, true, true, true));
}

/// The "working" mark of a project row: a small pulsing dot, quiet next to the old orange text.
fn working_dot(id: gpui::ElementId, p: Pal) -> impl IntoElement {
    div().size(z(SP_1)).flex_none().rounded_full().bg(p.acc).with_animation(id, pulse_animation(), gpui::Styled::opacity)
}

impl Ui {
    pub fn session_row<S: ShellActions + ShellReads>(&self, reads: &S, s: &dyn SessionRead, indent: f32, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
        // Card #973: a card's agent gives its first line to the task's name; the model, the state and the time go under it.
        // An archived row keeps one line: that list is laid out by a fixed row height.
        let two_lines = !s.archived() && matches!(s.role(), "worker" | "reviewer");
        self.session_row_inner(reads, s, indent, None, true, two_lines, visible, p, cx)
    }

    /// [`Self::session_row`] always on one line, for the inspector's short list.
    pub fn session_row_compact<S: ShellActions + ShellReads>(&self, reads: &S, s: &dyn SessionRead, indent: f32, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
        self.session_row_inner(reads, s, indent, None, true, false, visible, p, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn session_row_inner<S: ShellActions + ShellReads>(
        &self,
        reads: &S,
        s: &dyn SessionRead,
        indent: f32,
        title_override: Option<String>,
        show_badge: bool,
        two_lines: bool,
        visible: &Arc<Vec<u64>>,
        p: Pal,
        cx: &mut Context<S>,
    ) -> impl IntoElement + use<S> {
        let on = reads.current_id() == Some(s.id());
        let selected = reads.selected_sessions();
        let multi_on = selected.contains(&s.id());
        let id = s.id();
        let title = title_override.unwrap_or_else(|| if s.display_title().is_empty() { reads.i18n().t("untitled") } else { s.display_title().to_string() });
        let running = s.working();
        let status = if running { p.acc } else if s.failed() { p.red } else if s.transcript().usage.turns > 0 { p.green } else { p.subtle };
        let indicator = div().size(z(SP_1)).flex_none().rounded_full().bg(status);
        let indicator = if running {
            indicator.with_animation(eid("pulse", id), pulse_animation(), gpui::Styled::opacity).into_any_element()
        } else {
            indicator.into_any_element()
        };
        let badge = show_badge.then(|| leading_card_id(s).and_then(|card_id| crate::card_badge::badge_element(reads, card_id, s.role(), &p))).flatten();
        // Card #745: a worker row shows the model it runs on.
        // On two lines it is quiet text: a filled chip in every row was as tall as the space it had.
        let model = s.model().filter(|m| s.role() == "worker" && !m.is_empty());
        let reset = row_reset(reads, s).map(|until| h_flex().flex_none().gap(z(SP_1)).items_center().text_size(z(TXT_SM)).text_color(p.amber).child(icon(ph!("clock"), 11., p.amber)).child(reads.sleep_clock(until)));
        let ago = s.has_activity().then(|| div().flex_none().text_right().text_size(z(TXT_SM)).text_color(if on || multi_on { p.on_sel() } else { p.subtle }).child(reads.ago(s.last_activity())));
        let name = div().debug_selector(move || format!("srow-title-{id}")).min_w_0().truncate().child(title.clone());
        let body = if two_lines {
            // The dot and the time share the right edge, one on each line.
            let line = || h_flex().w_full().gap(z(SP_2)).items_center();
            let color = if on || multi_on { p.on_sel() } else { p.subtle };
            let model = model.map(|m| div().min_w_0().truncate().text_size(z(TXT_SM)).font_weight(FontWeight::NORMAL).text_color(color).child(crate::card_badge::model_label(m)));
            let meta = line().debug_selector(move || format!("srow-meta-{id}")).children(model).children(badge).children(reset).child(div().flex_1()).children(ago);
            v_flex().flex_1().min_w_0().gap(z(SP_1 / 2.)).child(line().child(name.flex_1()).child(indicator)).child(meta)
        } else {
            let model_chip = crate::card_badge::model_chip(model, &p);
            h_flex().flex_1().min_w_0().gap(z(SP_2)).child(name.flex_1()).children(model_chip).children(badge).children(reset).children(ago).child(indicator)
        };
        let vis = visible.clone();
        let bulk_ids: Option<Vec<u64>> = (multi_on && selected.len() > 1).then(|| selected.iter().copied().collect());
        let menu = reads.session_menu(id, bulk_ids, cx);
        h_flex()
            .id(eid("srow", id))
            .debug_selector(move || format!("srow-{id}"))
            .relative()
            .w_full()
            .h(z(if two_lines { AGENT_ROW_H } else { ROW_H }))
            .pl(z(indent))
            .pr(z(SP_2))
            .gap(z(SP_2))
            .rounded(z(ITEM_RADIUS))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .when(multi_on, |d| d.bg(p.sel).border_1().border_color(p.acc.opacity(0.45)).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!multi_on && on, |d| {
                d.bg(selected_fill(p)).text_color(p.text).font_weight(FontWeight::MEDIUM).child(div().absolute().left(z(1.)).top(z(SP_2)).bottom(z(SP_2)).w(z(2.)).rounded_full().bg(p.acc))
            })
            .when(!multi_on && !on, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
            .child(if multi_on {
                icon_slot(div().size(z(SP_4)).rounded(z(RAD_SM)).bg(p.acc).flex().items_center().justify_center().child(icon(ph!("check"), 10.5, gpui::white()))).into_any_element()
            } else {
                icon_slot(img(format!("agents/{}.svg", s.agent_code())).size(z(SP_4))).into_any_element()
            })
            .child(body)
            .when_some(leading_card_id(s).and_then(|cid| reads.card_popover(cid)), |d, pop| d.tooltip(move |_, cx| pop(cx)))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                this.click_session(id, ev.modifiers(), &vis, cx);
            }))
            // Drag a row onto another to reorder; the order is remembered.
            .on_drag(DragSession { id, title: title.clone() }, |d, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<DragSession>(move |st, _, _, _| st.border_t_2().border_color(p.acc))
            .on_drop(cx.listener(move |this, d: &DragSession, _, cx| this.move_session(d.id, id, cx)))
            .moe_context_menu(move |m, w, c| menu(m, w, c))
    }

    #[allow(clippy::too_many_arguments)]
    fn branch_row<S: ShellActions + ShellReads>(&self, key_n: u64, branch: &str, main: bool, last: Option<std::time::SystemTime>, dir: PathBuf, reads: &S, p: Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
        let hover = self.row_hover.get(&("branch", key_n)).copied();
        h_flex()
            .id(eid("branch", key_n))
            .w_full()
            .h(z(GLYPH_LG))
            .pl(z(SP_3))
            .pr(z(SP_2))
            .gap(z(SP_2))
            .rounded(z(RAD_SM))
            .text_size(z(TXT_SM))
            .text_color(p.subtle)
            .hover(move |st| st.bg(p.hover).text_color(p.muted))
            .child(icon(ph!("git-branch"), IC_SM, p.subtle))
            .child(div().min_w_0().truncate().child(branch.to_string()))
            .when(main, |d| d.child(icon(ph!("house"), IC_SM, p.subtle)))
            .child(div().flex_1())
            .child(trailing_with_actions(
                ("branch-t", key_n),
                hover,
                last.map(|t| div().text_size(z(TXT_SM)).text_color(p.subtle).child(reads.ago(t)).into_any_element()),
                vec![div()
                    .id(eid("branch-new", key_n))
                    .cursor_pointer()
                    .child(icon(ph!("plus"), IC_SM, p.muted))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.new_in(dir.clone(), window, cx);
                    }))
                    .into_any_element()],
                IC_SM,
            ))
            .on_hover(cx.listener(move |this, h: &bool, _, cx| track_row_hover(this, ("branch", key_n), *h, cx)))
    }

    /// One chat as a channel: its name and the small initials and icons of who is in it (the Fujoshi and the projects that joined).
    fn channel_row<S: ShellActions + ShellReads>(&self, reads: &S, s: &dyn SessionRead, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
        let (id, on) = (s.id(), reads.current_id() == Some(s.id()));
        let title = if s.display_title().is_empty() { reads.i18n().t("group-new-chat") } else { s.display_title().to_string() };
        let vis = visible.clone();
        let faces = self.channel_faces(reads, id, &p);
        let menu = reads.session_menu(id, None, cx);
        h_flex()
            .id(("channel", id as usize))
            .debug_selector(move || format!("channel-{id}"))
            .w_full()
            .h(z(ROW_H))
            .px(z(SP_2))
            .gap(z(SP_2))
            .items_center()
            .rounded(z(ITEM_RADIUS))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .when(on, |d| d.bg(selected_fill(p)).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
            .child(icon(ph!("chat-circle"), 15., if on { p.text } else { p.subtle }))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(faces)
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| this.click_session(id, ev.modifiers(), &vis, cx)))
            .moe_context_menu(move |m, w, c| menu(m, w, c))
    }

    /// The Chat tab's list: every unarchived chat of the chats home, newest activity first as the list keeps them.
    fn chat_channels<S: ShellActions + ShellReads>(&self, reads: &S, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<S>) -> gpui::Div {
        let mut list = v_flex().gap(z(ITEM_GAP));
        let chats: Vec<&dyn SessionRead> = reads.sessions().all().filter(|s| !s.archived() && reads.is_group_chat(s.id())).collect();
        if chats.is_empty() {
            return list.child(div().px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(reads.i18n().t("chats-empty")));
        }
        for s in chats {
            list = list.child(self.channel_row(reads, s, visible, p, cx));
        }
        list
    }

    /// The project's row: the orchestrator, with its fold caret, icon, time or working glyph and the hover actions.
    #[allow(clippy::too_many_arguments)]
    fn project_row<S: ShellActions + ShellReads>(&self, reads: &S, n: usize, proj: &std::path::Path, coord: Option<&dyn SessionRead>, folded: bool, place: RowPlace, p: Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
        let i = reads.i18n();
        let name = reads.project_name(proj);
        let busy = coord.is_some_and(SessionRead::working);
        let on = coord.is_some_and(|c| reads.current_id() == Some(c.id()));
        let (pa, pb, pcb) = (proj.to_path_buf(), proj.to_path_buf(), proj.to_path_buf());
        let menu = reads.project_menu(cx.entity(), proj, coord.is_some());
        let RowPlace { slot, key, other_folders, other_open: _ } = place;
        let drag = DragProject { project: key.clone(), name: name.clone() };
        let (drop_key, drop_slot, fold_key) = (key.clone(), slot, key.clone());
        let pw = proj.to_path_buf();
        h_flex()
            .id(eid("proj", n as u64))
            .debug_selector(move || format!("proj-row-{n}"))
            .w_full()
            .h(z(ROW_H))
            .px(z(SP_2))
            .gap(z(SP_2))
            .rounded(z(ITEM_RADIUS))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .text_color(p.text)
            .when(on, |d| d.bg(selected_fill(p)))
            .when(!on, |d| d.hover(move |st| st.bg(p.hover)))
            .child(
                div()
                    .id(eid("proj-fold", n as u64))
                    .flex_none()
                    .w(z(SP_3))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip({
                        let t = i.t(if folded { "proj-expand" } else { "proj-collapse" });
                        move |window, cx| gpui::component::tooltip::Tooltip::new(t.clone()).build(window, cx)
                    })
                    .child(icon(if folded { ph!("caret-right") } else { ph!("caret-down") }, 10., p.subtle))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        // The user's word wins over the quiet default: opening a project with no recent session keeps it open.
                        this.edit_layout(LayoutOp::SetOpened(fold_key.clone(), folded), cx);
                        if this.is_collapsed(&pcb) == folded {
                            this.toggle_project(pcb.clone(), cx);
                        }
                    })),
            )
            .child(div().relative().debug_selector(move || format!("proj-icon-{n}")).size(z(PROJECT_ICON)).flex_none().child(reads.project_icon(proj, &p, PROJECT_ICON)))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when_some(coord.and_then(|s| row_reset(reads, s)), |d, until| {
                d.child(h_flex().flex_none().gap(z(SP_1)).items_center().text_size(z(TXT_SM)).font_weight(FontWeight::NORMAL).text_color(p.amber).child(icon(ph!("clock"), 11., p.amber)).child(reads.sleep_clock(until)))
            })
            .when(coord.is_some_and(|c| c.failed() && !busy), |d| d.child(div().size(z(SP_1)).flex_none().rounded_full().bg(p.red)))
            // Busy: the working glyph replaces the time (kept as its tooltip); idle: the time.
            // Time/glyph and the hover actions share one cell: flush right, sliding left on hover.
            .child({
                let meta: Option<AnyElement> = match (coord.filter(|c| c.has_activity()).map(SessionRead::last_activity), busy) {
                    (Some(t), true) => {
                        let tip = reads.ago(t);
                        Some(
                            div()
                                .id(eid("proj-glyph-tip", n as u64))
                                .flex_none()
                                .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                                .child(working_dot(eid("proj-glyph", n as u64), p))
                                .into_any_element(),
                        )
                    }
                    (Some(t), false) => Some(div().flex_none().text_size(z(TXT_SM)).font_weight(FontWeight::NORMAL).text_color(p.subtle).child(reads.ago(t)).into_any_element()),
                    (None, true) => Some(div().flex_none().child(working_dot(eid("proj-glyph", n as u64), p)).into_any_element()),
                    (None, false) => None,
                };
                let (pc, pa) = (proj.to_path_buf(), pa.clone());
                let board = div()
                    .id(eid("proj-board", n as u64))
                    .tooltip({
                        let t = format!("{} (⌘B)", i.t("m-board"));
                        move |window, cx| gpui::component::tooltip::Tooltip::new(t.clone()).build(window, cx)
                    })
                    .child(icon(ph!("columns"), IC_MD, p.muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_board(pc.clone(), cx);
                    }))
                    .into_any_element();
                let new = div()
                    .id(eid("proj-new", n as u64))
                    .tooltip({
                        let t = i.t("new-session");
                        move |window, cx| gpui::component::tooltip::Tooltip::new(t.clone()).build(window, cx)
                    })
                    .child(icon(ph!("plus"), IC_MD, p.muted))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.select_project(pa.clone(), window, cx);
                    }))
                    .into_any_element();
                // The other work folders are a small count that only exists while the row is hovered; it opens them inline under the project.
                let mut actions = vec![];
                if other_folders > 0 {
                    let tip = i.ta("sb-folders-tip", &[("n", other_folders.into())]);
                    let pw = pw.clone();
                    actions.push(
                        div()
                            .id(eid("proj-wt", n as u64))
                            .debug_selector(move || format!("proj-wt-{n}"))
                            .px(z(SP_1))
                            .rounded(z(RAD_SM))
                            .text_size(z(TXT_SM))
                            .text_color(p.muted)
                            .hover(move |st| st.bg(p.hover).text_color(p.text))
                            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                            .child(other_folders.to_string())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_worktrees_shown(pw.clone(), cx);
                            }))
                            .into_any_element(),
                    );
                }
                actions.extend([board, new]);
                trailing_with_actions(("proj-t", n as u64), self.row_hover.get(&("proj", n as u64)).copied(), meta, actions, IC_MD)
            })
            .on_hover(cx.listener(move |this, h: &bool, _, cx| track_row_hover(this, ("proj", n as u64), *h, cx)))
            // Drag a project onto another row to put it before that one, in its group or across groups; the order is saved by the Host.
            .on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<DragProject>(move |st, _, _, _| st.border_t_2().border_color(p.acc))
            .on_drop(cx.listener(move |this, d: &DragProject, _, cx| {
                this.edit_layout(LayoutOp::MoveProject { project: d.project.clone(), to: drop_slot, before: Some(drop_key.clone()) }, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                // The project row is its orchestrator: open it (or start one).
                this.start_orchestrator(pb.clone(), cx);
            }))
            .moe_context_menu(move |m, w, c| menu(m, w, c))
    }

    /// A section's header line (card #735): small grey text, the fold arrow after it, a count at the right. A click folds it (saved by the
    /// Host); a project dropped on it goes last in the section; a group's context menu renames, deletes and reorders it.
    fn section_header<S: ShellActions + ShellReads>(&self, reads: &S, sec: &Section, p: Pal, cx: &mut Context<S>) -> AnyElement {
        let i = reads.i18n();
        let slot = sec.slot;
        let name = sec.name.clone().unwrap_or_else(|| i.t(if slot == Slot::Pinned { "grp-pinned" } else { "grp-none" }));
        let id = match slot {
            Slot::Pinned => u64::MAX,
            Slot::Ungrouped => u64::MAX - 1,
            Slot::Group(g) => g as u64,
        };
        let count = sec.projects.len();
        let tip = i.t(if sec.folded { "grp-unfold" } else { "grp-fold" });
        let head = h_flex()
            .id(eid("grp", id))
            .debug_selector(move || format!("grp-{id}"))
            .w_full()
            .h(z(SECTION_H))
            .mt(z(SP_2))
            .px(z(SP_2))
            .gap(z(SP_1))
            .items_center()
            .rounded(z(RAD_SM))
            .cursor_pointer()
            .text_size(z(TXT_SM))
            .text_color(p.subtle)
            .hover(move |st| st.text_color(p.muted))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .child(div().min_w_0().truncate().child(name))
            .child(icon(if sec.folded { ph!("caret-right") } else { ph!("caret-down") }, 10., p.subtle))
            .child(div().flex_1())
            .when(sec.folded && count > 0, |d| d.child(div().flex_none().child(count.to_string())))
            .on_click(cx.listener(move |this, _, _, cx| this.edit_layout(LayoutOp::ToggleFold(slot), cx)))
            .drag_over::<DragProject>(move |st, _, _, _| st.bg(p.hover))
            .on_drop(cx.listener(move |this, d: &DragProject, _, cx| this.edit_layout(LayoutOp::MoveProject { project: d.project.clone(), to: slot, before: None }, cx)));
        let Slot::Group(g) = slot else { return head.into_any_element() };
        let entity = cx.entity();
        let tr = (i.t("grp-rename"), i.t("grp-delete"), i.t("grp-up"), i.t("grp-down"));
        let current = sec.name.clone().unwrap_or_default();
        head.moe_context_menu(move |m, _, _| {
            let (e1, e2, e3, e4, cur) = (entity.clone(), entity.clone(), entity.clone(), entity.clone(), current.clone());
            m.item(PopupMenuItem::new(tr.0.clone()).on_click(move |_, window, cx| {
                let cur = cur.clone();
                e1.update(cx, |s, cx| crate::dialogs::group_name(s, Some((g, cur)), window, cx));
            }))
            .item(PopupMenuItem::new(tr.2.clone()).on_click(move |_, _, cx| e3.update(cx, |s, cx| crate::group_column::edit_groups(s, LayoutOp::MoveGroup(g, -1), cx))))
            .item(PopupMenuItem::new(tr.3.clone()).on_click(move |_, _, cx| e4.update(cx, |s, cx| crate::group_column::edit_groups(s, LayoutOp::MoveGroup(g, 1), cx))))
            .separator()
            .item(PopupMenuItem::new(tr.1.clone()).on_click(move |_, _, cx| e2.update(cx, |s, cx| crate::group_column::edit_groups(s, LayoutOp::DeleteGroup(g), cx))))
        })
        .into_any_element()
    }

    /// The whole sidebar: its width animates with `ShellReads::sidebar_open`.
    pub fn sidebar<S: ShellActions + ShellReads>(&self, reads: &S, p: &Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
        let i = reads.i18n();
        let (open, w) = (reads.sidebar_open(), SIDEBAR_W);
        let p = *p;
        // Pre-collect visible session order so Shift+Click selects the exact contiguous visual range.
        let mut vis_ids: Vec<u64> = vec![];
        // The Chat tab lists chats, not projects (card #647).
        let chat_tab = reads.tab() == MainTab::Chat;
        // The group column (card #771) is about the Code projects whatever the tab, so with it on they are read in the Chat tab too.
        let column_on = self.group_column;
        let code_projects = if chat_tab && !column_on { vec![] } else { reads.code_projects() };
        let projects: &[PathBuf] = if chat_tab { &[] } else { &code_projects };
        // Code leaves out what belongs to the Chat tab: the chats folder, the chats, their project sessions and helpers (card #670).
        let ix = SessionIndex::build(reads.sessions().all().filter(|s| chat_tab || !reads.hidden_from_code(s.id())));
        let wts_of: HashMap<&PathBuf, Vec<(PathBuf, String)>> = projects.iter().map(|proj| (proj, reads.worktrees_of(proj))).collect();
        // The groups the user made, then which projects are folded (a project with no recent session starts folded, card #735).
        let layout = reads.sidebar_layout();
        let keys: Vec<String> = projects.iter().map(|p| p.display().to_string()).collect();
        let sections = layout.sections(&keys);
        // With the column on, the list is one section: the filter's. Off, the filter is never read and the list is the one of before.
        let filter = if column_on && !chat_tab { self.group_filter.resolve(&layout) } else { GroupFilter::All };
        let sections: Vec<Section> = if filter == GroupFilter::All { sections } else { sections.into_iter().filter(|s| filter.keeps(s.slot)).collect() };
        let by_key: HashMap<String, &PathBuf> = projects.iter().map(|p| (p.display().to_string(), p)).collect();
        let folded_of: HashMap<&PathBuf, bool> = projects
            .iter()
            .map(|proj| {
                let wts: Vec<&std::path::Path> = wts_of[proj].iter().map(|(d, _)| d.as_path()).collect();
                let recent = reads.coordinator(proj).is_some() || !ix.chat_groups(proj, &wts).is_empty();
                (proj, project_folded(reads.is_collapsed(proj), layout.is_opened(&proj.display().to_string()), recent))
            })
            .collect();
        let drawn: Vec<&PathBuf> = sections.iter().filter(|s| !(s.header && s.folded)).flat_map(|s| s.projects.iter().filter_map(|k| by_key.get(k).copied())).collect();
        for proj in drawn {
            if folded_of[proj] {
                continue;
            }
            if let Some(cid) = reads.coordinator(proj) {
                vis_ids.extend(drawn_order(&agent_groups(reads, &ix, cid)));
            }
            let wts: Vec<&std::path::Path> = wts_of[proj].iter().map(|(d, _)| d.as_path()).collect();
            for (dir, b, _) in ix.chat_groups(proj, &wts) {
                for s in ix.chats_in_group(&dir, &b) {
                    vis_ids.push(s.id());
                    vis_ids.extend(ix.children(s.id()).iter().map(|c| c.id()));
                }
            }
        }
        // The archived ids drawn: search hits while a query is active, else the newest; bounded by the pages loaded (#326).
        let aq = reads.archived_search().read(cx).value().trim().to_string();
        let show_archived = reads.show_archived();
        let archived_ids: Vec<u64> = if !show_archived {
            vec![]
        } else if aq.is_empty() {
            archived_newest_first(reads.sessions().all().filter(|s| s.archived() && (chat_tab || !reads.hidden_from_code(s.id()))).map(SessionRead::id))
        } else {
            archived_newest_first(reads.arch_search().view(&aq).0.iter().map(|h| h.sid).filter(|&sid| chat_tab || !reads.hidden_from_code(sid)))
        };
        let archived_shown = archived_rows_to_build(archived_ids.len(), reads.archived_pages());
        vis_ids.extend(archived_ids.iter().take(archived_shown));
        let visible = Arc::new(vis_ids);
        let mut list = v_flex().gap(z(ITEM_GAP));
        // Once per render, not per worktree × session: that scan was ~25% of the main thread while agents animate.
        let now = reads.now_zoned();
        let live = live_cwds(reads.sessions().all().map(|s| (s.cwd(), s.archived())));
        let mut count = 0usize;
        for sec in &sections {
            if sec.header {
                list = list.child(self.section_header(reads, sec, p, cx));
                if sec.folded {
                    continue;
                }
                if sec.projects.is_empty() {
                    list = list.child(div().pl(z(SP_5)).h(z(SECTION_H)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t(if filter == GroupFilter::All { "grp-empty" } else { "gcol-empty" })));
                }
            }
        for proj in sec.projects.iter().filter_map(|k| by_key.get(k).copied()) {
            let n = count;
            count += 1;
            let folded = folded_of[proj];
            let coord = reads.coordinator(proj).and_then(|c| ix.get(c));
            // Work folders nobody opened a session in yet: a count on the row (hover only) that opens them inline, not a row of its own.
            let wts = &wts_of[proj];
            let unused: Vec<&(PathBuf, String)> = wts.iter().filter(|(d, _)| !live.contains(d.as_path())).collect();
            let shown = reads.worktrees_shown(proj);
            let place = RowPlace { slot: sec.slot, key: proj.display().to_string(), other_folders: unused.len(), other_open: shown };
            // The project row is the orchestrator: its context menu continues with the orchestrator's items.
            list = list.child(self.project_row(reads, n, proj, coord, folded, place, p, cx));
            if folded {
                continue;
            }
            // The project's agents (workers, reviewers) sit under its row, outside any branch.
            if let Some(c) = coord {
                let cid = c.id();
                let hidden = shown_agents(reads, &ix, cid).1;
                for group in agent_groups(reads, &ix, cid) {
                    match group {
                        AgentGroup::Single(sid) => {
                            if let Some(w) = ix.get(sid) {
                                list = list.child(self.session_row(reads, w, 26., &visible, p, cx));
                            }
                        }
                        AgentGroup::Card { card_id, sessions } => {
                            let first = sessions.first().and_then(|sid| ix.get(*sid)).map(|s| s.display_title().to_string());
                            let card_title = plain_card_name(&reads.card_code(card_id), reads.card_title(card_id).as_deref(), first.as_deref());
                            let badge = crate::card_badge::badge_element(reads, card_id, "worker", &p).or_else(|| crate::card_badge::badge_element(reads, card_id, "reviewer", &p));
                            let first_sid = sessions.first().copied();
                            list = list.child(
                                h_flex()
                                    .id(eid("card-grp", card_id as u64))
                                    .w_full()
                                    .h(z(ROW_H) - gpui::px(2.))
                                    .pl(z(SP_5))
                                    .pr(z(SP_2))
                                    .gap(z(SP_2))
                                    .rounded(z(RAD_SM))
                                    .cursor_pointer()
                                    .text_size(z(TXT_MD))
                                    .text_color(p.muted)
                                    .hover(move |st| st.bg(p.hover).text_color(p.text))
                                    .child(div().flex_1().min_w_0().truncate().child(card_title))
                                    .when_some(badge, gpui::ParentElement::child)
                                    .when_some(reads.card_popover(card_id), |d, pop| d.tooltip(move |_, cx| pop(cx)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(sid) = first_sid {
                                            this.select_session(sid, cx);
                                        }
                                    })),
                            );
                            for sid in sessions {
                                if let Some(w) = ix.get(sid) {
                                    let role_name = match w.role() {
                                        // A worker with a persona shows its name instead of "Worker" (ADR 0046).
                                        "worker" => reads.persona_name(card_id).unwrap_or_else(|| i.t("role-worker")),
                                        "reviewer" => i.t("role-reviewer"),
                                        other if !other.is_empty() => other.to_string(),
                                        _ => w.display_title().to_string(),
                                    };
                                    list = list.child(self.session_row_inner(reads, w, 40., Some(role_name), false, false, &visible, p, cx));
                                }
                            }
                        }
                    }
                }
                let open = reads.agents_open(cid);
                if hidden > 0 || open {
                    let label = if open { i.t("agents-less") } else { i.ta("agents-more", &[("n", hidden.into())]) };
                    list = list.child(
                        h_flex()
                            .id(eid("agents-more", cid))
                            .w_full()
                            .h(z(ROW_H))
                            .pl(z(49.))
                            .text_size(z(TXT_BASE))
                            .text_color(p.subtle)
                            .cursor_pointer()
                            .hover(move |st| st.text_color(p.text))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_agents_open(cid, cx))),
                    );
                }
            }
            if shown {
                for (k, (path, branch)) in unused.iter().enumerate() {
                    list = list.child(self.branch_row(hash(&path.display().to_string()) ^ k as u64, branch, false, None, path.clone(), reads, p, cx));
                }
            }
            // Sessions grouped by (folder, branch): the main checkout first, then worktrees.
            let groups = ix.chat_groups(proj, &wts.iter().map(|(d, _)| d.as_path()).collect::<Vec<_>>());
            for (dir, b, main) in groups {
                let in_group = ix.chats_in_group(&dir, &b);
                let last = in_group.iter().filter(|s| s.has_activity()).map(|s| s.last_activity()).max();
                if b != NO_BRANCH || !main {
                    list = list.child(self.branch_row(hash(&format!("{}{b}", dir.display())), &b, main, last, dir.clone(), reads, p, cx));
                }
                let marks = crate::sidebar_recent::headers(&now, &in_group.iter().map(|s| s.has_activity().then(|| s.last_activity())).collect::<Vec<_>>());
                for (row, &s) in in_group.iter().enumerate() {
                    if let Some((_, r)) = marks.iter().find(|(at, _)| *at == row) {
                        list = list.child(
                            div()
                                .px(z(if b == NO_BRANCH && main { SP_3 } else { SP_5 }))
                                .pt(if row == 0 { z(SP_1) } else { z(SP_2) })
                                .pb(z(SP_1))
                                .text_size(z(TXT_SM))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.subtle)
                                .child(i.t(r.key())),
                        );
                    }
                    list = list.child(self.session_row(reads, s, if b == NO_BRANCH && main { 12. } else { 24. }, &visible, p, cx));
                    for &child in ix.children(s.id()) {
                        list = list.child(self.session_row(reads, child, 44., &visible, p, cx));
                    }
                }
            }
        }
        }
        if filter == GroupFilter::Pinned && sections.is_empty() {
            // Nothing is pinned: the Pinned section is not drawn at all (card #735), so the filter says why the list is empty.
            list = list.child(div().debug_selector(|| "gcol-no-pinned".into()).px(z(SP_2)).pt(z(SP_3)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("gcol-no-pinned")));
        }
        if chat_tab {
            list = self.chat_channels(reads, &visible, p, cx);
        }
        let column = column_on.then(|| {
            let col_keys: Vec<String> = code_projects.iter().map(|p| p.display().to_string()).collect();
            let entries = crate::group_column::entries(&layout, &layout.sections(&col_keys), (i.t("gcol-all"), i.t("grp-pinned")), |projects| group_activity(reads, &ix, projects));
            crate::group_column::column(entries, if chat_tab { None } else { Some(filter) }, p, cx)
        });
        let col_w = if column_on { crate::group_column::COL_W } else { 0. };
        let running_n = if chat_tab {
            reads.sessions().all().filter(|s| s.working() && !s.archived() && !moe_core::is_side(s.role())).count()
        } else {
            reads.code_running_count()
        };
        let selected = reads.selected_sessions();
        let sel_count = selected.len();
        let sel_ids: Vec<u64> = selected.iter().copied().collect();
        let scroll = reads.projects_scroll();
        let content = v_flex()
            .w(z(w))
            .h_full()
            .flex_none()
            .px(z(SP_2))
            .pt(z(BAR_H + SP_2))
            .gap(z(SP_1))
            .border_r_1()
            .border_color(p.line)
            .child({
                let q_now = reads.sidebar_search().read(cx).value().to_string();
                let plus = crate::sidebar_top::new_button("sb-new", i.t("new-menu"), p, crate::sidebar_top::new_menu(cx.entity()));
                let search_focus = gpui::Focusable::focus_handle(reads.sidebar_search().read(cx), cx);
                let search_box = h_flex()
                    .w_full()
                    .id("sb-search-wrap")
                    .debug_selector(|| "sb-search-wrap".into())
                    .track_focus(&search_focus)
                    .h(z(ROW_MAIN))
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded(z(RAD_SM))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .hover(move |st| st.bg(p.hover))
                    .in_focus(move |st| st.bg(p.fill).border_color(p.acc))
                    .child(icon_slot(icon(ph!("magnifying-glass"), IC_MD, p.muted)))
                    .child(div().flex_1().min_w_0().child(gpui::component::input::Input::new(reads.sidebar_search()).small().appearance(false)))
                    .when(!q_now.is_empty(), |d| {
                        d.child(
                            div()
                                .id("sb-search-clear")
                                .cursor_pointer()
                                .p(z(SP_1))
                                .rounded(z(RAD_SM))
                                .hover(move |st| st.bg(p.hover))
                                .child(icon(ph!("x"), 11., p.subtle))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.sidebar_search().clone().update(cx, |s, cx| s.set_value("", window, cx));
                                    cx.notify();
                                })),
                        )
                    });
                crate::sidebar_top::top_row(search_box, plus)
            })
            .child({
                let q_raw = reads.sidebar_search().read(cx).value().to_string();
                let q = q_raw.trim().to_string();
                if q.is_empty() {
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .child(
                            {
                                let head = h_flex()
                                    .id("sb-projects-head")
                                    .pl(z(SP_2))
                                    .pr(z(SP_2))
                                    .pt(z(SP_2))
                                    .pb(z(SP_1))
                                    .items_center()
                                    .text_size(z(TXT_MD))
                                    .text_color(p.muted)
                                    .child(div().flex_1().child(i.t(if chat_tab { "chats" } else { "projects" })))
                                    .when(running_n > 0, |d| {
                                        // Quiet: a small dot and a grey count instead of orange text.
                                        d.child(
                                            h_flex()
                                                .id("sb-running")
                                                .flex_none()
                                                .gap(z(SP_1))
                                                .items_center()
                                                .text_size(z(TXT_SM))
                                                .text_color(p.subtle)
                                                .child(working_dot("sb-running-glyph".into(), p))
                                                .child(i.ta("sb-running", &[("n", running_n.into())])),
                                        )
                                    });
                                if chat_tab {
                                    head.into_any_element()
                                } else {
                                    // "New group…" sits in the Projects section's context menu.
                                    let (entity, label) = (cx.entity(), i.t("grp-new"));
                                    head.moe_context_menu(move |m, _, _| {
                                        let e = entity.clone();
                                        m.item(PopupMenuItem::new(label.clone()).on_click(move |_, window, cx| e.update(cx, |s, cx| crate::dialogs::group_name(s, None, window, cx))))
                                    })
                                    .into_any_element()
                                }
                            },
                        )
                        .child(
                            div()
                                .id("projects")
                                .track_scroll(scroll)
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .pb(z(SP_3))
                                // Archived replaces the project list: appended below it, it opened off-screen and the click looked dead.
                                .when(!show_archived, |d| d.child(list))
                                .when(show_archived, |d| {
                                    let ids = &archived_ids;
                                    let shown = archived_shown;
                                    // Lazy load: near the end of the scroll the next page is appended, no button.
                                    // `max` is last frame's layout: 0 on the first frame after opening (no page is loaded then), and a
                                    // page is only loaded again once the content has grown past the max seen at the previous load.
                                    let max = f32::from(scroll.max_offset().y);
                                    let remaining = f32::from((scroll.max_offset().y + scroll.offset().y).max(gpui::px(0.)));
                                    let last_visible = shown.saturating_sub((remaining / ROW_H).ceil() as usize);
                                    if max > reads.archived_load_guard() && should_load_next_page(shown, ids.len(), last_visible) {
                                        let this = cx.entity();
                                        cx.defer(move |cx| {
                                            this.update(cx, |this, cx| this.archived_load_more(max, cx));
                                        });
                                    }
                                    let search_focus = gpui::Focusable::focus_handle(reads.archived_search().read(cx), cx);
                                    let mut arch = v_flex().pt(z(SP_3)).child(div().px(z(SP_2)).pb(z(SP_1)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("archived"))).child(
                                        h_flex()
                                            .id("archived-search-wrap")
                                            .track_focus(&search_focus)
                                            // Esc reaches the wrapper as the input's `Escape` action (the input does not consume it when empty of popups).
                                            .on_action(cx.listener(|this, _: &gpui::component::input::Escape, window, cx| {
                                                this.archived_search().clone().update(cx, |s, cx| s.set_value("", window, cx));
                                                cx.stop_propagation();
                                            }))
                                            .w_full()
                                            .h(z(ROW_H))
                                            .px(z(SP_2))
                                            .mb(z(SP_1))
                                            .gap(z(SP_2))
                                            .items_center()
                                            .rounded(z(RAD_SM))
                                            .border_1()
                                            .border_color(gpui::transparent_black())
                                            .hover(move |st| st.bg(p.hover))
                                            .in_focus(move |st| st.bg(p.fill).border_color(p.acc))
                                            .child(icon_slot(icon(ph!("magnifying-glass"), IC_MD, p.muted)))
                                            .child(div().flex_1().min_w_0().child(gpui::component::input::Input::new(reads.archived_search()).small().appearance(false)))
                                            .when(!aq.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .id("archived-search-clear")
                                                        .cursor_pointer()
                                                        .p(z(SP_1))
                                                        .rounded(z(RAD_SM))
                                                        .hover(move |st| st.bg(p.hover))
                                                        .child(icon(ph!("x"), 11., p.subtle))
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.archived_search().clone().update(cx, |s, cx| s.set_value("", window, cx));
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    );
                                    if !aq.is_empty() && ids.is_empty() {
                                        arch = arch.child(div().px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("search-no-results")));
                                    }
                                    for id in ids.iter().take(shown) {
                                        if let Some(s) = ix.get(*id) {
                                            arch = arch.child(self.session_row(reads, s, 10., &visible, p, cx));
                                        }
                                    }
                                    d.child(arch)
                                }),
                        )
                        .into_any_element()
                } else {
                    // Cached by `sidebar_search_changed` (debounced); render never searches (#284).
                    let (hits, searching) = reads.sb_search().view(&q);
                    let hits: Vec<_> = hits.iter().filter(|h| chat_tab || !reads.hidden_from_code(h.sid)).collect();
                    let mut res = v_flex().id("sb-search-results").flex_1().min_h_0().overflow_y_scroll().gap(z(SP_1)).pb(z(SP_3));
                    if hits.is_empty() && searching {
                        // Debounce window: nothing to show yet.
                    } else if hits.is_empty() {
                        res = res.child(div().px(z(SP_3)).py(z(SP_4)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("search-no-results")));
                    } else {
                        for h in hits.into_iter().cloned() {
                            let (hit_sid, hit_q) = (h.sid, q.clone());
                            let active = reads.current_id() == Some(h.sid) && !reads.board_open();
                            res = res.child(
                                v_flex()
                                    .id(eid("sb-hit", h.sid))
                                    .w_full()
                                    .px(z(SP_2))
                                    .py(z(SP_2))
                                    .gap(z(SP_1))
                                    .rounded(z(RAD_MD))
                                    .cursor_pointer()
                                    .when(active, |d| d.bg(p.sel))
                                    .hover(move |st| st.bg(p.hover))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .gap(z(SP_2))
                                            .items_center()
                                            .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(h.title))
                                            .when(h.archived, |d| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("archived"))))
                                            .when(h.match_count > 0, |d| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.acc).child(h.match_count.to_string()))),
                                    )
                                    .when_some(h.snippet, |d, sn| d.child(div().w_full().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.muted).child(sn)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_search_hit(hit_sid, hit_q.clone(), window, cx);
                                    })),
                            );
                        }
                    }
                    res.into_any_element()
                }
            })
            .when(sel_count > 0, |d| {
                let (ids_arch, ids_del) = (sel_ids.clone(), sel_ids.clone());
                d.child(
                    h_flex()
                        .w_full()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .gap(z(SP_2))
                        .items_center()
                        .rounded(z(RAD_MD))
                        .border_1()
                        .border_color(p.acc.opacity(0.35))
                        .bg(p.card)
                        .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.ta("sel-count", &[("n", sel_count.into())])))
                        .child(
                            cds_icon_btn("bulk-archive", ph!("bookmark-simple"), IC_SM, false, true, i.t("m-archive"), p)
                                .size(z(SP_5))
                                .on_click(cx.listener(move |this, _, _, cx| this.archive_via_client(ids_arch.clone(), cx))),
                        )
                        .child(
                            div()
                                .id("bulk-delete")
                                .size(z(SP_5))
                                .rounded(z(RAD_SM))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |st| st.bg(p.red.opacity(0.14)))
                                .tooltip({
                                    let tip = i.t("m-delete");
                                    move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                                })
                                .child(icon(ph!("x"), IC_SM, p.red))
                                .on_click(cx.listener(move |this, _, _, cx| this.delete_sessions(ids_del.clone(), cx))),
                        )
                        .child(
                            cds_icon_btn("bulk-clear", ph!("arrow-clockwise"), IC_XS, false, true, i.t("sel-clear"), p)
                                .size(z(SP_5))
                                .on_click(cx.listener(|this, _, _, cx| this.clear_session_selection(cx))),
                        ),
                )
            })
            // The account footer: the reference's is 54 points tall with a 1-point rule on top (card #732).
            .child(v_flex().flex_none().h(z(crate::chrome::BAR_H)).justify_center().border_t_1().border_color(p.line).child(crate::sidebar_footer::sidebar_footer(reads, p, cx)));
        // Off, the column adds no element and no style: the tree is the one of before (card #771).
        div().flex_none().h_full().overflow_hidden().when(column_on, |d| d.flex().flex_row()).children(column).child(content).with_animation(eid("sidebar", reads.sidebar_anim()), crate::motion::timed(crate::motion::PANEL), move |el, v| {
            let t = if open { v } else { 1. - v };
            el.w(z((w + col_w) * t)).opacity(t)
        })
    }
}
