use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, div,
    img};
use gpui::component::{h_flex, v_flex};

use crate::app::Moe;
use crate::ph;
use moe_host::session::ago;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_5, RAD_SM, RAD_MD, ROW_LIST, ROW_MAIN, TXT_SM, TXT_MD, TXT_BASE, GLYPH_MD, GLYPH_LG};
use super::*;
use super::session_index::{NO_BRANCH, SessionIndex};
use moe_ui::sidebar_list::{AgentGroup, DragSession, archived_newest_first, archived_rows_to_build, drawn_order, hash, live_cwds, order_agent_groups, plain_card_name, project_icon, pulse_animation, should_load_next_page, trailing_with_actions};

/// The old sidebar structure (separate Archived/Settings rows, "+" menu, no recency headers, `#id` card names) stays
/// reachable with `MOE_SIDEBAR=classic` until the redesign (card #623) passes review.
fn classic() -> bool {
    std::env::var("MOE_SIDEBAR").is_ok_and(|v| v == "classic")
}

impl Moe {
    /// Records the hover state of a row with hover-only actions; repaints only on change.
    fn track_row_hover(&mut self, key: (&'static str, u64), hovered: bool, cx: &mut Context<Self>) {
        if self.row_hover.insert(key, hovered).unwrap_or(false) != hovered {
            cx.notify();
        }
    }
}

impl Moe {
    // ---- sidebar: projects → branches → sessions --------------------------

    pub(super) fn session_row(&self, s: &dyn SessionRead, indent: f32, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        self.session_row_inner(s, indent, None, true, visible, p, cx)
    }

    fn session_row_inner(&self, s: &dyn SessionRead, indent: f32, title_override: Option<String>, show_badge: bool, visible: &Arc<Vec<u64>>, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.current_id() == Some(s.id());
        let multi_on = self.selected_sessions.contains(&s.id());
        let id = s.id();
        let title = title_override.unwrap_or_else(|| if s.display_title().is_empty() { self.i18n.t("untitled") } else { s.display_title().to_string() });
        let running = s.working();
        let status = if running { p.acc } else if s.failed() { p.red } else if s.transcript().usage.turns > 0 { p.green } else { p.subtle };
        let indicator = div().size(z(SP_1)).flex_none().rounded_full().bg(status);
        let indicator = if running {
            indicator.with_animation(eid("pulse", id), pulse_animation(), gpui::Styled::opacity).into_any_element()
        } else {
            indicator.into_any_element()
        };
        let badge = show_badge.then(|| self.card_badge(s, &p)).flatten();
        let vis = visible.clone();
        let bulk_ids: Option<Vec<u64>> = (multi_on && self.selected_sessions.len() > 1).then(|| self.selected_sessions.iter().copied().collect());
        h_flex()
            .id(eid("srow", id))
            .relative()
            .w_full()
            .h(z(ROW_H))
            .pl(z(indent))
            .pr(z(SP_2))
            .gap(z(SP_2))
            .rounded(z(RAD_SM))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .when(multi_on, |d| d.bg(p.sel).border_1().border_color(p.acc.opacity(0.45)).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!multi_on && on, |d| d.bg(p.sel).text_color(p.text).font_weight(FontWeight::MEDIUM)
                .child(div().absolute().left(z(1.)).top(z(SP_2)).bottom(z(SP_2)).w(z(2.)).rounded_full().bg(p.acc)))
            .when(!multi_on && !on, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
            .child(if multi_on {
                icon_slot(div().size(z(SP_4)).rounded(z(RAD_SM)).bg(p.acc).flex().items_center().justify_center().child(icon(ph!("check"), 10.5, gpui::white()))).into_any_element()
            } else {
                icon_slot(img(format!("agents/{}.svg", s.agent_code())).size(z(SP_4))).into_any_element()
            })
            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            .when_some(badge, gpui::ParentElement::child)
            .when_some(self.sleeping_until(id), |d, until| d.child(h_flex().flex_none().gap(z(SP_1)).items_center().text_size(z(TXT_SM)).text_color(p.amber)
                .child(icon(ph!("clock"), 11., p.amber)).child(Self::sleep_clock(until))))
            .when(s.has_activity(), |d| d.child(div().flex_none().text_right().text_size(z(TXT_SM)).text_color(if (on || multi_on) && !classic() { p.muted } else { p.subtle }).child(ago(s.last_activity()))))
            .child(indicator)
            .when_some(leading_card_id(s).and_then(|cid| self.card_popover_for(cid)), |d, pop| {
                d.tooltip(move |_, cx| cx.new(|_| pop.clone()).into())
            })
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                this.click_session(id, ev.modifiers(), &vis, cx);
            }))
            // Drag a row onto another to reorder; the order is remembered.
            .on_drag(DragSession { id, title: title.clone() }, |d, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<DragSession>(move |st, _, _, _| st.border_t_2().border_color(p.acc))
            .on_drop(cx.listener(move |this, d: &DragSession, _, cx| this.move_session(d.id, id, cx)))
            .context_menu(self.session_menu(s, bulk_ids, cx))
    }

    /// The card-state badge of a worker or reviewer row: the board's lane label and colour.
    fn card_badge(&self, s: &dyn SessionRead, p: &Pal) -> Option<AnyElement> {
        let card_id = leading_card_id(s)?;
        self.badge_for_card(card_id, s.role(), p)
    }

    fn badge_for_card(&self, card_id: i64, role: &str, p: &Pal) -> Option<AnyElement> {
        use moe_ui::card_badge::{Badge, badge_kind};
        let (lane_code, back, reviewing, integrating) = self.card_badge_state(card_id)?;
        let kind = badge_kind(role, &lane_code, back, integrating, reviewing)?;
        let lane = |l: &str| (self.i18n.t(&format!("lane-{l}")), crate::board_view::lane_accent(l, p));
        let (ic, (label, color)) = match kind {
            Badge::Building => (ph!("wrench"), lane("building")),
            Badge::Validating => (ph!("list-checks"), lane("validating")),
            Badge::Review => (ph!("shield"), (self.i18n.t("badge-review"), crate::board_view::lane_accent("validating", p))),
            Badge::Ready => (moe_ui::status::Status::Ok.icon().unwrap_or_default(), lane("ready")),
            Badge::NeedsYou => (ph!("chat-circle"), lane("needs_you")),
            Badge::Integrating => (ph!("git-merge"), (self.i18n.t("badge-integrating"), crate::board_view::lane_accent("ready", p))),
            Badge::Failed => (moe_ui::status::Status::Failed.icon().unwrap_or_default(), (self.i18n.t("badge-failed"), moe_ui::status::Status::Failed.color(p))),
        };
        // Icon-sized rows; the hover card carries the full lane label. Review keeps its word.
        Some(
            h_flex()
                .flex_none()
                .gap(z(SP_1))
                .child(icon(ic, 12., color))
                .when(kind == Badge::Review, |d| d.child(div().text_size(z(TXT_SM)).text_color(color).child(label)))
                .into_any_element(),
        )
    }

    fn branch_row(&self, key_n: u64, branch: &str, main: bool, last: Option<std::time::SystemTime>, dir: PathBuf, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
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
                last.map(|t| div().text_size(z(TXT_SM)).text_color(p.subtle).child(ago(t)).into_any_element()),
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
            .on_hover(cx.listener(move |this, h: &bool, _, cx| this.track_row_hover(("branch", key_n), *h, cx)))
    }

    pub(super) fn sidebar(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let i = &self.i18n;
        let (open, w) = (self.sidebar_open, SIDEBAR_W);
        let p = *p;
        // Pre-collect visible session order so Shift+Click selects the exact contiguous visual range.
        let mut vis_ids: Vec<u64> = vec![];
        // The Chat tab lists chats, not projects (card #647).
        let chat_tab = self.tab() == moe_ui::tab::MainTab::Chat;
        let code_projects = if chat_tab { vec![] } else { self.code_projects() };
        let projects: &[PathBuf] = &code_projects;
        // Code leaves out what belongs to the Chat tab: the chats folder, the chats, their project sessions and helpers (card #670).
        let ix = SessionIndex::build(self.sessions().all().filter(|s| chat_tab || !self.hidden_from_code(s.id())));
        for proj in projects {
            if self.collapsed.contains(proj) {
                continue;
            }
            if let Some(cid) = self.coordinator(proj) {
                vis_ids.extend(drawn_order(&self.agent_groups(&ix, cid)));
            }
            let wts = self.worktrees_of(proj);
            for (dir, b, _) in ix.chat_groups(proj, &wts.iter().map(|w| w.path.as_path()).collect::<Vec<_>>()) {
                for s in ix.chats_in_group(&dir, &b) {
                    vis_ids.push(s.id());
                    vis_ids.extend(ix.children(s.id()).iter().map(|c| c.id()));
                }
            }
        }
        // The archived ids drawn: search hits while a query is active, else the newest; bounded by the pages loaded (#326).
        let aq = self.archived_search.read(cx).value().trim().to_string();
        let archived_ids: Vec<u64> = if !self.show_archived {
            vec![]
        } else if aq.is_empty() {
            archived_newest_first(self.sessions().all().filter(|s| s.archived() && (chat_tab || !self.hidden_from_code(s.id()))).map(moe_proto::SessionRead::id))
        } else {
            archived_newest_first(self.arch_search.view(&aq).0.iter().map(|h| h.sid).filter(|&sid| chat_tab || !self.hidden_from_code(sid)))
        };
        let archived_shown = archived_rows_to_build(archived_ids.len(), self.archived_pages);
        vis_ids.extend(archived_ids.iter().take(archived_shown));
        let visible = Arc::new(vis_ids);
        let mut list = v_flex().gap(z(SP_1));
        // Once per render, not per worktree × session: that scan was ~25% of the main thread while agents animate.
        let now = jiff::ZonedDateTime::now();
        let live = live_cwds(self.sessions().all().map(|s| (s.cwd(), s.archived())));
        for (n, proj) in projects.iter().enumerate() {
            let name = self.project_name(proj);
            let folded = self.collapsed.contains(proj);
            let (busy, on) = {
                let c = self.coordinator(proj).and_then(|c| ix.get(c));
                (c.is_some_and(moe_proto::SessionRead::working), c.is_some_and(|c| self.current_id() == Some(c.id())))
            };
            let (pa, pb, pcb) = (proj.clone(), proj.clone(), proj.clone());
            let coord = self.coordinator(proj).and_then(|c| ix.get(c));
            // The project row is the orchestrator: its context menu continues with the orchestrator's items.
            list = list.child(
                h_flex()
                    .id(eid("proj", n as u64))
                    .w_full()
                    .h(z(ROW_MAIN))
                    .mt(if n == 0 { gpui::px(0.) } else { z(SP_3) })
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .rounded(z(RAD_MD))
                    .cursor_pointer()
                    .text_size(z(TXT_BASE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(on, |d| d.bg(p.sel))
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
                                this.toggle_project(pcb.clone(), cx);
                            })),
                    )
                    .child(
                        div()
                            .relative()
                            .size(z(GLYPH_MD))
                            .flex_none()
                            .child(project_icon(proj, self.project_icon_file(proj).as_ref(), &p)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when_some(self.sleeping_until(coord.map_or(0, moe_proto::SessionRead::id)).filter(|_| coord.is_some()), |d, until| {
                        d.child(h_flex().flex_none().gap(z(SP_1)).items_center().text_size(z(TXT_SM)).font_weight(FontWeight::NORMAL).text_color(p.amber).child(icon(ph!("clock"), 11., p.amber)).child(Self::sleep_clock(until)))
                    })
                    .when(coord.is_some_and(|c| c.failed() && !busy), |d| d.child(div().size(z(SP_1)).flex_none().rounded_full().bg(p.red)))
                    // Busy: the working glyph replaces the time (kept as its tooltip); idle: the time.
                    // Time/glyph and the hover actions share one cell: flush right, sliding left on hover.
                    .child({
                        let meta: Option<AnyElement> = match (coord.filter(|c| c.has_activity()).map(moe_proto::SessionRead::last_activity), busy) {
                            (Some(t), true) => {
                                let tip = ago(t);
                                Some(
                                    div()
                                        .id(eid("proj-glyph-tip", n as u64))
                                        .flex_none()
                                        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                                        .child(thinking_glyph(eid("proj-glyph", n as u64), p.acc))
                                        .into_any_element(),
                                )
                            }
                            (Some(t), false) => Some(div().flex_none().text_size(z(TXT_SM)).font_weight(FontWeight::NORMAL).text_color(p.subtle).child(ago(t)).into_any_element()),
                            (None, true) => Some(div().flex_none().child(thinking_glyph(eid("proj-glyph", n as u64), p.acc)).into_any_element()),
                            (None, false) => None,
                        };
                        let (pc, pa) = (proj.clone(), pa.clone());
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
                        trailing_with_actions(("proj-t", n as u64), self.row_hover.get(&("proj", n as u64)).copied(), meta, vec![board, new], IC_MD)
                    })
                    .on_hover(cx.listener(move |this, h: &bool, _, cx| this.track_row_hover(("proj", n as u64), *h, cx)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The project row is its orchestrator: open it (or start one), like the old "Orchestrator" row.
                        this.start_orchestrator(pb.clone(), cx);
                    }))
                    .context_menu(Self::project_menu(cx.entity(), proj, coord.is_some())),
            );
            if folded {
                continue;
            }
            // The project's agents (workers, reviewers) sit under its row, outside any branch.
            {
                if let Some(c) = coord {
                    let cid = c.id();
                    let hidden = self.shown_agents(&ix, cid).1;
                    for group in self.agent_groups(&ix, cid) {
                        match group {
                            AgentGroup::Single(sid) => {
                                if let Some(w) = ix.get(sid) {
                                    list = list.child(self.session_row(w, 26., &visible, p, cx));
                                }
                            }
                            AgentGroup::Card { card_id, sessions } => {
                                let card_title = if classic() {
                                    self.card_title(card_id)
                                        .map(|title| format!("#{card_id} {title}"))
                                        .or_else(|| sessions.first().and_then(|sid| ix.get(*sid)).map(|s| s.display_title().to_string()))
                                        .unwrap_or_else(|| format!("#{card_id}"))
                                } else {
                                    let first = sessions.first().and_then(|sid| ix.get(*sid)).map(|s| s.display_title().to_string());
                                    plain_card_name(card_id, self.card_title(card_id).as_deref(), first.as_deref())
                                };
                                let badge = self.badge_for_card(card_id, "worker", &p).or_else(|| self.badge_for_card(card_id, "reviewer", &p));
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
                                        .when_some(self.card_popover_for(card_id), |d, pop| {
                                            d.tooltip(move |_, cx| cx.new(|_| pop.clone()).into())
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(sid) = first_sid {
                                                this.select(sid, cx);
                                            }
                                        })),
                                );
                                for sid in sessions {
                                    if let Some(w) = ix.get(sid) {
                                        let role_name = match w.role() {
                                            // A worker with a persona shows its name instead of "Worker" (ADR 0046).
                                            "worker" => self.persona_name(card_id).unwrap_or_else(|| self.i18n.t("role-worker")),
                                            "reviewer" => self.i18n.t("role-reviewer"),
                                            other if !other.is_empty() => other.to_string(),
                                            _ => w.display_title().to_string(),
                                        };
                                        list = list.child(self.session_row_inner(w, 40., Some(role_name), false, &visible, p, cx));
                                    }
                                }
                            }
                        }
                    }
                    let open = self.panels.agents_open.contains(&cid);
                    if hidden > 0 || open {
                        let label = if open { self.i18n.t("agents-less") } else { self.i18n.ta("agents-more", &[("n", hidden.into())]) };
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
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.panels.agents_open.remove(&cid) {
                                        this.panels.agents_open.insert(cid);
                                    }
                                    cx.notify();
                                })),
                        );
                    }
                }
            }
            // Worktrees nobody opened a session in yet stay folded, like Claude's "Hiding N worktrees".
            let wts = self.worktrees_of(proj);
            let unused: Vec<_> = wts.iter().filter(|w| !live.contains(w.path.as_path())).cloned().collect();
            if !unused.is_empty() {
                let shown = self.show_worktrees.contains(proj);
                let pc = proj.clone();
                list = list.child(
                    h_flex()
                        .id(eid("wt-hidden", n as u64))
                        .h(z(GLYPH_LG))
                        .pl(z(SP_3))
                        .gap(z(SP_2))
                        .cursor_pointer()
                        .text_size(z(TXT_MD))
                        .text_color(p.subtle)
                        .hover(move |st| st.text_color(p.muted))
                        .child(icon(if shown { ph!("caret-down") } else { ph!("caret-right") }, IC_SM, p.subtle))
                        .child(div().truncate().child(if classic() {
                            i.ta(if shown { "wt-showing" } else { "wt-hidden" }, &[("n", unused.len().into())])
                        } else if shown {
                            i.t("sb-more-folders-open")
                        } else {
                            i.ta("sb-more-folders", &[("n", unused.len().into())])
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.show_worktrees.remove(&pc) {
                                this.show_worktrees.insert(pc.clone());
                            }
                            cx.notify();
                        })),
                );
                if shown {
                    for (k, w) in unused.iter().enumerate() {
                        list = list.child(self.branch_row(hash(&w.path.display().to_string()) ^ k as u64, &w.branch, false, None, w.path.clone(), p, cx));
                    }
                }
            }
            // Sessions grouped by (folder, branch): the main checkout first, then worktrees.
            let groups = ix.chat_groups(proj, &wts.iter().map(|w| w.path.as_path()).collect::<Vec<_>>());
            for (dir, b, main) in groups {
                let in_group = ix.chats_in_group(&dir, &b);
                let last = in_group.iter().filter(|s| s.has_activity()).map(|s| s.last_activity()).max();
                if b != NO_BRANCH || !main {
                    list = list.child(self.branch_row(hash(&format!("{}{b}", dir.display())), &b, main, last, dir.clone(), p, cx));
                }
                let marks = if classic() { vec![] } else { moe_ui::sidebar_recent::headers(&now, &in_group.iter().map(|s| s.has_activity().then(|| s.last_activity())).collect::<Vec<_>>()) };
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
                    list = list.child(self.session_row(s, if b == NO_BRANCH && main { 12. } else { 24. }, &visible, p, cx));
                    for &child in ix.children(s.id()) {
                        list = list.child(self.session_row(child, 44., &visible, p, cx));
                    }
                }
            }
        }
        if chat_tab {
            list = self.chat_channels(&ix, &visible, p, cx);
        }
        let running_n = if chat_tab {
            self.sessions().all().filter(|s| s.working() && !s.archived() && !moe_core::is_side(s.role())).count()
        } else {
            self.code_running_count()
        };
        let sel_count = self.selected_sessions.len();
        let sel_ids: Vec<u64> = self.selected_sessions.iter().copied().collect();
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
                let q_now = self.sidebar_search.read(cx).value().to_string();
                let plus = moe_ui::sidebar_top::new_button("sb-new", i.t("new-menu"), p, moe_ui::sidebar_top::new_menu(cx.entity()));
                let search_focus = gpui::Focusable::focus_handle(self.sidebar_search.read(cx), cx);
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
                    .child(div().flex_1().min_w_0().child(gpui::component::input::Input::new(&self.sidebar_search).small().appearance(false)))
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
                                    this.sidebar_search.update(cx, |s, cx| s.set_value("", window, cx));
                                    cx.notify();
                                })),
                        )
                    });
                moe_ui::sidebar_top::top_row(search_box, plus)
            })
            .child({
                let q_raw = self.sidebar_search.read(cx).value().to_string();
                let q = q_raw.trim().to_string();
                if q.is_empty() {
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .child(
                            h_flex()
                                .pl(z(SP_2))
                                .pr(z(SP_2))
                                .pt(z(SP_2))
                                .pb(z(SP_1))
                                .items_center()
                                .text_size(z(TXT_MD))
                                .text_color(p.muted)
                                .child(div().flex_1().child(i.t(if chat_tab { "chats" } else { "projects" })))
                                .when(!classic() && running_n > 0, |d| {
                                    d.child(
                                        h_flex()
                                            .id("sb-running")
                                            .flex_none()
                                            .gap(z(SP_1))
                                            .items_center()
                                            .text_size(z(TXT_SM))
                                            .text_color(p.acc)
                                            .child(thinking_glyph("sb-running-glyph".into(), p.acc))
                                            .child(i.ta("sb-running", &[("n", running_n.into())])),
                                    )
                                }),
                        )
                        .child(div().id("projects").track_scroll(&self.projects_scroll).flex_1().min_h_0().overflow_y_scroll().pb(z(SP_3))
                        // Archived replaces the project list: appended below it, it opened off-screen and the click looked dead.
                        .when(!self.show_archived, |d| d.child(list)).when(self.show_archived, |d| {
                            let ids = &archived_ids;
                            let shown = archived_shown;
                            // Lazy load: near the end of the scroll the next page is appended, no button.
                            // `max` is last frame's layout: 0 on the first frame after opening (no page is loaded then), and a
                            // page is only loaded again once the content has grown past the max seen at the previous load.
                            let max = f32::from(self.projects_scroll.max_offset().y);
                            let remaining = f32::from((self.projects_scroll.max_offset().y + self.projects_scroll.offset().y).max(gpui::px(0.)));
                            let last_visible = shown.saturating_sub((remaining / ROW_H).ceil() as usize);
                            if max > self.archived_load_guard && should_load_next_page(shown, ids.len(), last_visible) {
                                let this = cx.entity();
                                cx.defer(move |cx| {
                                    this.update(cx, |this, cx| {
                                        this.archived_load_guard = max;
                                        this.archived_pages += 1;
                                        cx.notify();
                                    });
                                });
                            }
                            let search_focus = gpui::Focusable::focus_handle(self.archived_search.read(cx), cx);
                            let mut arch = v_flex().pt(z(SP_3)).child(div().px(z(SP_2)).pb(z(SP_1)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("archived"))).child(
                                h_flex()
                                    .id("archived-search-wrap")
                                    .track_focus(&search_focus)
                                    // Esc reaches the wrapper as the input's `Escape` action (the input does not consume it when empty of popups).
                                    .on_action(cx.listener(|this, _: &gpui::component::input::Escape, window, cx| {
                                        this.archived_search.update(cx, |s, cx| s.set_value("", window, cx));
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
                                    .child(div().flex_1().min_w_0().child(gpui::component::input::Input::new(&self.archived_search).small().appearance(false)))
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
                                                    this.archived_search.update(cx, |s, cx| s.set_value("", window, cx));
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
                                    arch = arch.child(self.session_row(s, 10., &visible, p, cx));
                                }
                            }
                            d.child(arch)
                        }))
                        .into_any_element()
                } else {
                    // Cached by `sidebar_search_changed` (debounced); render never searches (#284).
                    let (hits, searching) = self.sb_search.view(&q);
                    let hits: Vec<_> = hits.iter().filter(|h| chat_tab || !self.hidden_from_code(h.sid)).collect();
                    let mut res = v_flex().id("sb-search-results").flex_1().min_h_0().overflow_y_scroll().gap(z(SP_1)).pb(z(SP_3));
                    if hits.is_empty() && searching {
                        // Debounce window: nothing to show yet.
                    } else if hits.is_empty() {
                        res = res.child(div().px(z(SP_3)).py(z(SP_4)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("search-no-results")));
                    } else {
                        for h in hits.into_iter().cloned() {
                            let (hit_sid, hit_q) = (h.sid, q.clone());
                            let active = self.current_id() == Some(h.sid) && self.board.is_none();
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
                                    .when_some(h.snippet, |d, sn| {
                                        d.child(div().w_full().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.muted).child(sn))
                                    })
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
            .when(!classic(), |d| d.child(v_flex().py(z(SP_2)).border_t_1().border_color(p.line).child(moe_ui::sidebar_footer::sidebar_footer(self, p, cx))))
            .when(classic(), |d| d.child(
                v_flex()
                    .py(z(SP_2))
                    .border_t_1()
                    .border_color(p.line)
                    .when(self.sessions().all().any(moe_proto::SessionRead::archived), |d| {
                        let n = self.sessions().all().filter(|s| s.archived()).count();
                        d.child(
                            h_flex()
                                .id("archived-toggle")
                                .h(z(ROW_LIST))
                                .px(z(SP_2))
                                .gap(z(SP_2))
                                .rounded(z(RAD_MD))
                                .cursor_pointer()
                                .text_size(z(TXT_BASE))
                                .text_color(p.muted)
                                .hover(move |st| st.bg(p.hover))
                                .when(self.show_archived, |d| d.bg(p.sel).text_color(p.text))
                                .child(icon_slot(icon(ph!("bookmark-simple"), IC_MD, p.muted)))
                                .child(i.ta("archived-n", &[("n", n.into())]))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_archived = !this.show_archived;
                                    this.archived_pages = 1;
                                    this.archived_load_guard = 0.;
                                    this.projects_scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        h_flex()
                            .id("sidebar-settings")
                            .h(z(ROW_LIST))
                            .px(z(SP_2))
                            .gap(z(SP_2))
                            .rounded(z(RAD_MD))
                            .cursor_pointer()
                            .text_size(z(TXT_BASE))
                            .text_color(p.muted)
                            .hover(move |st| st.bg(p.hover))
                            .child(icon_slot(icon(ph!("gear-six"), IC_MD, p.muted)))
                            .child(i.t("settings"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
                    ),
            ));
        div().flex_none().h_full().overflow_hidden().child(content).with_animation(
            eid("sidebar", self.sidebar_anim),
            moe_ui::motion::timed(moe_ui::motion::PANEL),
            move |el, v| {
                let t = if open { v } else { 1. - v };
                el.w(z(w * t)).opacity(t)
            },
        )
    }
}

impl Moe {
    /// The orchestrator's agents the sidebar lists (running first, then newest; at most
    /// `SUBS_SHOWN` unless opened) and how many are folded under "More".
    fn shown_agents(&self, ix: &SessionIndex<'_>, cid: u64) -> (Vec<u64>, usize) {
        use crate::panels::{SubEntry, SubKey, fold_subs};
        let all = ix.agents(cid).map(|w| SubEntry { key: SubKey::Session(w.id()), running: w.working(), at: w.last_activity() }).collect();
        let (rows, hidden) = fold_subs(all, self.panels.agents_open.contains(&cid));
        (rows.into_iter().filter_map(|e| if let SubKey::Session(id) = e.key { Some(id) } else { None }).collect(), hidden)
    }

    /// The orchestrator's agents exactly as the sidebar draws them: grouped by card, and
    /// inside a card worker, then reviewer, then the rest. Render and Shift-range both use it.
    fn agent_groups(&self, ix: &SessionIndex<'_>, cid: u64) -> Vec<AgentGroup> {
        let items: Vec<(u64, Option<i64>, &str)> = self.shown_agents(ix, cid).0.iter().filter_map(|id| ix.get(*id).map(|s| (s.id(), leading_card_id(s), s.role()))).collect();
        order_agent_groups(&items)
    }
}

