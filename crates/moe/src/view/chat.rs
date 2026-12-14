use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, ElementId, FontWeight, Hsla, IntoElement, ObjectFit, div,
    img, relative};
use crate::shimmer::ShimmerText;
use gpui::component::button::Button;
use gpui::component::{h_flex, v_flex};
use moe_core::{Decision, Img, Item, ToolStatus};

use crate::app::Moe;
use moe_host::queue::QueueAction;
use crate::ph;
use crate::spinner::ispinner;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_5, RAD_SM, RAD_MD, RAD_LG, ROW_LIST, TXT_SM, TXT_MD, TXT_BASE, TXT_HEAD, LEAD_BASE};
use super::*;
use moe_proto::client::ItemWindow;

/// Transcript rows as item ranges: a run of tool calls is one row ("Worked for …"), turn ends have none.
#[cfg(test)]
pub(crate) fn transcript_rows(items: &moe_core::Items) -> Vec<(usize, usize)> {
    rows_in(ItemWindow::whole(items))
}

/// [`transcript_rows`] over a window: the rows of the items it holds, with absolute indices. A window that does not start at 0
/// can begin with the tail of a row whose head is older; the caller decides what to do with that first row.
pub(crate) fn rows_in(items: ItemWindow<'_>) -> Vec<(usize, usize)> {
    let mut rows = vec![];
    let mut i = items.base();
    while i < items.len() {
        let start = i;
        // A Moe card is its own row; it also ends the group of other tools before it.
        let plain = |it: &Item| matches!(it, Item::Tool(t) if !moe_host::moe_cards::is_card(t.server.as_deref(), t.name.as_deref()));
        if matches!(items[i], Item::Tool(_)) {
            if plain(&items[i]) {
                while i < items.len() && plain(&items[i]) {
                    i += 1;
                }
            } else {
                i += 1;
            }
            rows.push((start, i));
            continue;
        }
        if matches!(items[i], Item::Agent { .. }) {
            i = agent_run_end(items, i);
            rows.push((start, i));
            continue;
        }
        if !matches!(items[i], Item::TurnEnd { .. }) {
            rows.push((start, i + 1));
        }
        i += 1;
    }
    rows
}

/// Where the answer that starts at `from` (an `Item::Agent`) ends. One answer can be stored as two or more
/// `Item::Agent`s (a late chunk after the turn's end opens a new one); only items that draw nothing sit
/// between them, so the pieces are one markdown, not two (card #574). Old, already split transcripts qualify too.
fn agent_run_end(items: ItemWindow<'_>, from: usize) -> usize {
    let invisible = |it: &Item| matches!(it, Item::TurnEnd { .. } | Item::Orchestrator { decision: Decision::Done, .. });
    let mut end = from + 1;
    let mut j = end;
    while j < items.len() && invisible(&items[j]) {
        j += 1;
    }
    while j < items.len() && matches!(items[j], Item::Agent { .. }) {
        end = j + 1;
        j = end;
        while j < items.len() && invisible(&items[j]) {
            j += 1;
        }
    }
    end
}

/// The text and images of the `Item::Agent`s of one row, as one item (a row of a single item is that item).
#[cfg(test)]
pub(super) fn joined_agent(items: &moe_core::Items, start: usize, end: usize) -> Item {
    joined_in(ItemWindow::whole(items), start, end)
}

/// [`joined_agent`] over a window.
pub(super) fn joined_in(items: ItemWindow<'_>, start: usize, end: usize) -> Item {
    let (mut text, mut images) = (String::new(), vec![]);
    for it in items.range(start..end) {
        if let Item::Agent { text: t, images: im } = it {
            text.push_str(t);
            images.extend(im.iter().cloned());
        }
    }
    Item::Agent { text, images }
}

/// How to bring a list of `old` rows to `new`: `(at, old_end, new_count)` for `ListState::splice`
/// (the footer row is always replaced), or `None` when nothing changed.
pub(crate) fn list_splice(old: usize, new: usize) -> Option<(usize, usize, usize)> {
    if old == new {
        return None;
    }
    let keep = old.min(new).saturating_sub(1);
    Some((keep, old, new - keep))
}

/// The most rows that arriving together still count as live messages (more is a catch-up: a refetch, a paste of history).
const MAX_ARRIVALS: usize = 2;

/// The row indices (footer excluded) that a list going from `old` to `new` rows (footer included) just gained at its tail, when that
/// is a live arrival worth a rise; `None` for a reset, a shrink, no change or a catch-up of many rows.
pub(crate) fn arrivals(old: usize, new: usize) -> Option<std::ops::Range<usize>> {
    (old >= 1 && new > old && new - old <= MAX_ARRIVALS).then(|| old - 1..new - 1)
}

impl Moe {
    /// The orchestrator's welcome: what it does, the board at a glance, ways to start.
    fn orchestrator_empty(&self, project: PathBuf, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let p = *p;
        let cards = self.project_cards(&project);
        let count = |l: &str| cards.iter().filter(|c| c.lane == l).count();
        let stat = |label: String, n: usize, color: Hsla| {
            v_flex()
                .items_center()
                .gap(z(SP_1))
                .px(z(SP_4))
                .py(z(SP_3))
                .rounded(z(RAD_LG))
                .bg(p.fill)
                .min_w(z(96.))
                .child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).text_color(if n > 0 { color } else { p.subtle }).child(n.to_string()))
                .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(label))
        };
        let sugs = ["orch-sug-state", "orch-sug-fix", "orch-sug-plan", "orch-sug-review"];
        let pb = project.clone();
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .px(z(GUTTER))
            // enter() spans the width: each piece centers itself inside it.
            .child(enter(
                div().flex().justify_center().child(div().size(z(64.)).rounded(z(RAD_LG)).bg(p.acc.opacity(0.14)).flex().items_center().justify_center().child(icon(ph!("tree-structure"), 30., p.acc))),
                eid("orch-e-i", 0),
            ))
            .child(enter(div().text_center().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.ta("orch-session", &[("name", self.project_name(&project).into())])), eid("orch-e-t", 0)))
            .child(enter(div().flex().justify_center().child(div().w_full().max_w(z(560.)).text_center().text_color(p.muted).child(i.t("orch-empty-sub"))), eid("orch-e-s", 0)))
            .child(enter(
                h_flex()
                    .w_full()
                    .justify_center()
                    .flex_wrap()
                    .id("orch-e-board")
                    .gap(z(SP_2))
                    .cursor_pointer()
                    .child(stat(i.t("lane-inbox"), count("inbox"), p.text))
                    .child(stat(i.t("lane-building"), count("building") + count("validating"), p.acc))
                    .child(stat(i.t("lane-needs_you"), count("needs_you"), p.amber))
                    .child(stat(i.t("lane-ready"), count("ready"), p.green))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_board(pb.clone(), cx))),
                eid("orch-e-b", 0),
            ))
            .child(h_flex().gap(z(SP_2)).flex_wrap().justify_center().max_w(z(640.)).children(sugs.iter().enumerate().map(|(n, k)| {
                let text = i.t(k);
                let fill = text.clone();
                div()
                    .id(eid("orch-sug", n as u64))
                    .px(z(SP_3))
                    .py(z(SP_2))
                    .rounded(z(999.))
                    .border_1()
                    .border_color(p.border)
                    .text_size(z(TXT_MD))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover).text_color(p.text))
                    .child(text)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let v = fill.clone();
                        this.composer.update(cx, |s, cx| {
                            s.set_value(v, window, cx);
                            s.focus(window, cx);
                        });
                    }))
            })))
            .into_any_element()
    }

    fn hero(&self, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let sugs = ["sug-build", "sug-review", "sug-audit", "sug-feature"];
        let p = *p;
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .px(z(GUTTER))
            .child(enter(div().flex().justify_center().child(self.avatar_view(super::avatars::Slot::Hero, moe_ui::avatar::Character::Moe, f32::from(z(120.)), cx)), eid("hero-i", 0)))
            .child(enter(div().text_center().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.t("hero-title")), eid("hero-t", 0)))
            .child(enter(div().text_center().text_color(p.muted).child(i.ta("hero-sub-in", &[("name", self.cwd.file_name().map_or_default(|n| n.to_string_lossy().into_owned()).into())])), eid("hero-s", 0)))
            .child(h_flex().gap(z(SP_2)).flex_wrap().justify_center().children(sugs.iter().enumerate().map(|(n, k)| {
                let text = i.t(k);
                let fill = text.clone();
                div()
                    .id(eid("sug", n as u64))
                    .px(z(SP_3))
                    .py(z(SP_2))
                    .rounded(z(999.))
                    .border_1()
                    .border_color(p.border)
                    .text_size(z(TXT_MD))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover).text_color(p.text))
                    .child(text)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let v = fill.clone();
                        this.composer.update(cx, |s, cx| {
                            s.set_value(v, window, cx);
                            s.focus(window, cx);
                        });
                    }))
                    .with_animation(eid("sug-in", n as u64), moe_ui::motion::stagger(n), gpui::Styled::opacity)
            })))
            .child(gpui::component::button::Button::new("hero-create").label(i.t("create-hero")).on_click(cx.listener(|this, _, _, cx| this.open_create(cx))))
            .into_any_element()
    }

    pub(super) fn chat(&mut self, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> AnyElement {
        // The mirror catches up with the events and pages that arrived since the last frame.
        if self.session_client.is_some() {
            if let Some(key) = self.current_id().and_then(|id| self.sessions().get(id).map(|s| s.key().to_string())) {
                self.want_items.borrow_mut().insert(key); // the open conversation: its newest page is fetched now
            }
            self.sync_session_mirror(cx);
        }
        let Some(sid) = self.current_id() else { return self.hero(p, cx) };
        let Some(s) = self.sessions().get(sid) else { return self.hero(p, cx) };
        if !s.transcript_loaded() {
            return v_flex().flex_1().items_center().justify_center().child(div().text_color(p.muted).child(self.i18n.t("loading-conversation"))).into_any_element();
        }
        self.avatar_sync(s, cx);
        let win = self.items_of(s);
        let (n_items, skey) = (win.len(), s.key().to_string());
        if win.is_empty() && !s.connecting() {
            return self.hero(p, cx);
        }
        // An orchestrator nobody has talked to yet (or just /clear-ed): its own welcome.
        if s.role() == "coordinator" && !s.running() && !s.connecting() && win.iter().all(|it| matches!(it, Item::User { system: Some(_), .. })) {
            let cwd = s.cwd().to_path_buf();
            return self.orchestrator_empty(cwd, p, cx);
        }
        let gutter_px = gutter;
        let p = *p;
        let _g = crate::slow::guard("chat render");
        let rows = {
            let _g = crate::slow::guard("transcript_rows");
            self.chat_rows(s)
        }; // once per transcript change; the row builder below reuses it
        let count = rows.len() + 1; // + the footer (working indicator, queued messages)
        let key = (sid, self.thinking_expanded, self.view_mode);
        let (from_mirror, rev) = self.items_rev(s);
        let revealed = self.tick_reveals(s, moe_ui::motion::Motion::reduce(cx), self.ui.reveal_clock.get().unwrap_or_else(std::time::Instant::now));
        let queued_now = s.queued().filter(|m| m.system.is_none()).count();
        let dequeued = self.ui.queued_seen.borrow_mut().insert(sid, queued_now).is_some_and(|was| was > queued_now);
        let head = (from_mirror, rows.first().map_or_else(|| self.items_of(s).len(), |r| r.0));
        if self.ui.list_key != Some(key) || self.ui.list_head.0 != from_mirror {
            self.ui.list_key = Some(key);
            self.list.reset(count);
            self.list.set_follow_mode(gpui::FollowMode::Tail);
        } else if head.1 < self.ui.list_head.1 {
            // An older page entered the window: its rows go in before the first one, and the list keeps the row it was showing where it
            // was (the splice moves the scroll anchor), so the reading position does not move.
            let added = rows.iter().take_while(|r| r.0 < self.ui.list_head.1).count();
            let _g = crate::slow::guard("list_prepend");
            self.list.splice(0..0, added);
            if let Some((at, old, new)) = list_splice(self.list.item_count(), count) {
                self.list.splice(at..old, new);
            }
        } else if let Some((at, old, new)) = list_splice(self.list.item_count(), count) {
            let _g = crate::slow::guard("list_splice");
            if let Some(gained) = arrivals(old, count) {
                // A message of yours or the agent's that just landed rises in; tool rows and the rest appear as before.
                let now = std::time::Instant::now();
                self.ui.fresh_rows.borrow_mut().retain(|_, t| now.duration_since(*t) < moe_ui::motion::ENTER_WINDOW);
                for &(start, _) in gained.filter_map(|ix| rows.get(ix)) {
                    if matches!(self.items_of(s)[start], Item::User { system: None, .. }) && dequeued {
                        // It was a queued bubble a frame ago: it stays where it was and only loses the fade (card #648).
                        self.ui.dequeued_rows.borrow_mut().insert((sid, start), now);
                    // Only your messages rise in: an answer arrives as its first chunk and grows, and a row wrapped in the rise kept
                    // showing that first chunk (card #645).
                    } else if matches!(self.items_of(s)[start], Item::User { .. }) {
                        self.ui.fresh_rows.borrow_mut().insert((sid, start), now);
                    }
                }
            }
            self.list.splice(at..old, new);
        } else if self.ui.list_rev != rev && count >= 2 {
            // Same rows, new text: the list keeps a row's element until it is spliced, so an answer that grew in place stayed drawn at
            // its first chunk (card #645). Redraw the last row and the footer.
            self.list.splice(count - 2..count, 2);
        }
        // Card #621: a frame of every answer being revealed; the row of one whose drawn text moved is redrawn (the list keeps a row's element).
        for idx in revealed {
            if let Some(ix) = rows.iter().position(|&(start, end)| start <= idx && idx < end).filter(|&ix| ix < self.list.item_count()) {
                self.list.splice(ix..ix + 1, 1);
            }
        }
        self.ui.list_rev = rev;
        self.ui.list_head = head;
        self.apply_restore_scroll(sid, &rows, n_items);
        if self.ui.chat_find_open && self.ui.chat_find_wait {
            // ⌘F looks through the whole transcript: fetch the older pages (one at a time) and search again when they are all here.
            if !self.ask_older(sid) {
                self.ui.chat_find_wait = false;
                self.recompute_chat_find(true, cx);
            }
        }
        // Scrolling up drops the tail-follow (list does it); reaching the bottom again brings it back.
        self.ui.follow = self.list.is_following_tail();
        if let Some(mark) = self.scroll_mark_of(&rows, n_items) {
            self.note_scroll(&skey, mark, cx);
        }
        let p_copy = p;
        let tip_latest = self.i18n.t("chat-latest");
        // Only the rows in (or near) the viewport are built, so a long transcript costs what's visible.
        let body = gpui::list(
            self.list.clone(),
            cx.processor(move |this, ix: usize, _window, cx| {
                if this.sessions().get(sid).is_none() {
                    return div().into_any_element();
                }
                tracing::trace!(row = ix, of = rows.len(), "transcript row built");
                let is_match = this.ui.chat_find_open && this.ui.chat_find_matches.contains(&ix);
                let is_active_match = this.ui.chat_find_open && this.ui.chat_find_matches.get(this.ui.chat_find_idx) == Some(&ix);
                let fresh = rows.get(ix).is_some_and(|&(start, _)| this.ui.fresh_rows.borrow().get(&(sid, start)).is_some_and(|t| t.elapsed() < moe_ui::motion::ENTER_WINDOW));
                let inner = match rows.get(ix) {
                    Some(&(start, end)) => {
                        let row = this.chat_row(sid, start, end, ix == 0, &p, cx);
                        let settling = rows.get(ix).is_some_and(|&(start, _)| this.ui.dequeued_rows.borrow().get(&(sid, start)).is_some_and(|t| t.elapsed() < moe_ui::motion::ENTER_WINDOW));
                        let row = if settling {
                            div().w_full().child(row).with_animation(eid("row-dq", sid << 32 | rows[ix].0 as u64), moe_ui::motion::timed(moe_ui::motion::PANEL), |el, v| el.opacity(0.6 + 0.4 * v)).into_any_element()
                        } else { row };
                        let row = if fresh { moe_ui::motion::enter(div().w_full().child(row), eid("row-in", sid << 32 | start as u64), moe_ui::motion::Kind::Rise, cx) } else { row };
                        // The top row of a window that is not the whole transcript: scrolling here asks for the page before it.
                        if ix == 0 && this.ask_older(sid) { this.chat_older_header(row, &p) } else { row }
                    }
                    None => this.chat_footer(sid, &p, cx),
                };
                // A group chat is a channel, not a column: its messages use the whole width (card #647).
                let wide = this.is_group_chat(sid);
                div().w_full().flex().justify_center().child(
                    v_flex()
                        .w_full()
                        .when(!wide, |d| d.max_w(z(COLUMN) + gutter_px * 2.))
                        .px(if wide { z(0.) } else { gutter_px })
                        .when(is_match, |d| {
                            d.rounded(z(RAD_MD))
                                .bg(p.amber.opacity(if is_active_match { 0.14 } else { 0.06 }))
                                .border_1()
                                .border_color(p.amber.opacity(if is_active_match { 0.55 } else { 0.22 }))
                        })
                        .child(inner),
                ).into_any_element()
            }),
        )
        .w_full()
        .h_full();
        let find_bar = self.ui.chat_find_open.then(|| {
            let total = self.ui.chat_find_matches.len();
            let count_txt = if total == 0 {
                "0 / 0".to_string()
            } else {
                format!("{} / {total}", self.ui.chat_find_idx + 1)
            };
            h_flex()
                .id("chat-find-bar")
                .absolute()
                .top(z(SP_3))
                .right(z(SP_4))
                .w(z(310.))
                .px(z(SP_2))
                .py(z(SP_1))
                .gap(z(SP_1))
                .items_center()
                .rounded(z(RAD_MD))
                .bg(p_copy.card)
                .border_1()
                .border_color(p_copy.border)
                .shadow(p_copy.card_shadow())
                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        this.close_chat_find(window, cx);
                    }
                }))
                .child(div().flex_1().min_w_0().child(gpui::component::input::Input::new(&self.chat_find).small().appearance(false)))
                .child(div().flex_none().text_size(z(TXT_SM)).text_color(p_copy.subtle).child(count_txt))
                .child(
                    div()
                        .id("find-prev")
                        .size(z(SP_5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(z(RAD_SM))
                        .cursor_pointer()
                        .hover(move |st| st.bg(p_copy.hover))
                        .child(icon(ph!("arrow-up"), 12., p_copy.muted))
                        .on_click(cx.listener(|this, _, _, cx| this.step_chat_find(false, cx))),
                )
                .child(
                    div()
                        .id("find-next")
                        .size(z(SP_5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(z(RAD_SM))
                        .cursor_pointer()
                        .hover(move |st| st.bg(p_copy.hover))
                        .child(icon(ph!("arrow-down"), 12., p_copy.muted))
                        .on_click(cx.listener(|this, _, _, cx| this.step_chat_find(true, cx))),
                )
                .child(
                    div()
                        .id("find-close")
                        .size(z(SP_5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(z(RAD_SM))
                        .cursor_pointer()
                        .hover(move |st| st.bg(p_copy.hover))
                        .child(icon(ph!("x"), 12., p_copy.muted))
                        .on_click(cx.listener(|this, _, window, cx| this.close_chat_find(window, cx))),
                )
        });
        v_flex().relative().flex_1().min_h_0()
            .child(div().id("chat").flex_1().min_h_0().child(body))
            .when_some(find_bar, gpui::ParentElement::child)
            .when(!self.ui.follow, |d| d.child(

                h_flex().absolute().bottom(z(SP_3)).left_0().right_0().justify_center().child(
                    div()
                        .id("chat-latest")
                        .size(z(ROW_LIST))
                        .rounded_full()
                        .bg(p_copy.card)
                        .border_1()
                        .border_color(p_copy.border)
                        .shadow(p_copy.card_shadow())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |st| st.bg(p_copy.hover).border_color(p_copy.subtle))
                        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip_latest.clone()).build(window, cx))
                        .child(icon(ph!("arrow-down"), IC_MD, p_copy.text))
                        .on_click(cx.listener(|this, _, _, cx| this.jump_to_latest(cx))),
                ),
            ))
            .into_any_element()
    }

    /// Builds one transcript row (an item, or a run of tool calls) after warming its images and markdown.
    fn chat_row(&mut self, sid: u64, start: usize, end: usize, first: bool, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        // Lazily warm only this row's uncached images and Agent markdown segments.
        let mut imgs: Vec<Img> = vec![];
        let mut segs: Vec<(usize, String)> = vec![];
        let Some(s) = self.sessions().get(sid) else { return div().into_any_element() };
        let win = self.items_of(s);
        let joined = (end - start > 1 && matches!(win[start], Item::Agent { .. })).then(|| joined_in(win, start, end));
        for (idx, it) in (start..end).zip(win.range(start..end)) {
            let it = if idx == start { joined.as_ref().unwrap_or(it) } else if joined.is_some() { continue } else { it };
            match it {
                Item::User { images, .. } => imgs.extend(images.iter().cloned()),
                Item::Agent { text, images } => {
                    imgs.extend(images.iter().cloned());
                    if legacy_error_text(text).is_none() && !self.has_cached_segments(sid, idx, text.len()) {
                        segs.push((idx, text.clone()));
                    }
                }
                Item::Tool(t) => imgs.extend(t.images.iter().cloned()),
                _ => {}
            }
        }
        imgs.retain(|im| self.texture_cached(im).is_none());
        for im in &imgs {
            self.texture(im);
        }
        for (idx, text) in segs {
            self.cached_segments(sid, idx, &text);
        }
        let Some(s) = self.sessions().get(sid) else { return div().into_any_element() };
        let items = self.items_of(s);
        let total = items.len();
        let animate_from = if s.running() { total.saturating_sub(2) } else { total };
        let it = &items[start];
        let group = Self::is_group_message(it) && self.is_group_chat(sid);
        let mut continued = false;
        let row = if group {
            let (row, cont) = self.group_row(sid, start, p, cx);
            continued = cont;
            row
        } else if matches!(it, Item::Tool(_)) {
            match it {
                Item::Tool(tool) if end - start == 1 => self.tool(s, start, tool, p, cx),
                _ => self.steps(s, start, end, p, cx),
            }
        } else {
            self.item(s, start, joined.as_ref().unwrap_or(it), p, cx)
        };
        let row = if start >= animate_from { enter(row, eid("row", key(sid, start))).into_any_element() } else { row };
        let top = if first { 24. } else if group { if continued { 0. } else { 14. } } else if matches!(it, Item::User { .. }) { 18. } else { 9. };
        div().pt(z(top)).child(row).into_any_element()
    }

    /// The first row with the "older messages" line over it.
    fn chat_older_header(&self, row: AnyElement, p: &Pal) -> AnyElement {
        v_flex().w_full().child(div().h(z(SP_4)).flex().justify_center().text_size(z(TXT_SM)).text_color(p.subtle).child(self.i18n.t("chat-older"))).child(row).into_any_element()
    }

    /// The seed of the thinking verbs: the session and its latest user message (by absolute index, so paging does not change it).
    pub(crate) fn thinking_seed(&self, s: &dyn moe_proto::SessionRead) -> u64 {
        let items = self.items_of(s);
        let turn = items.iter().enumerate().filter(|(_, it)| matches!(it, Item::User { .. })).map(|(n, _)| n + items.base()).last().unwrap_or(0);
        (s.id() << 32) ^ turn as u64
    }

    /// Last list row: the "thinking" indicator and queued messages.
    fn chat_footer(&self, sid: u64, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.sessions().get(sid) else { return div().into_any_element() };
        let mut col = v_flex().w_full().gap(z(SP_2)).pt(z(SP_2)).pb(z(SP_4));

        // Claude shows its own indicator only when nothing else on screen is moving:
        // not while a tool runs, thinking streams or the answer is being written.
        let busy_elsewhere = match self.items_of(s).last() {
            Some(Item::Tool(t)) => matches!(t.status, ToolStatus::Running | ToolStatus::Pending),
            Some(Item::Thought { text }) => (s.running() || s.transcript().awake.is_some()) && !text.trim().is_empty(),
            Some(Item::Agent { .. }) => s.running() || s.transcript().awake.is_some(),
            Some(Item::Permission(p)) => p.answer.is_none(),
            Some(Item::Compact { done, .. }) => !done,
            _ => false,
        };
        // Also while a background task woke the agent after its turn (no prompt of Moe's).
        if s.working() && !busy_elsewhere {
            let label = if s.connecting() { self.i18n.ta("connecting", &[("name", s.agent_name().into())]) } else { String::new() };
            let secs = s.turn_started().map_or_else(|| s.transcript().awake.map_or(0, |a| moe_core::now_ms().saturating_sub(a) / 1000), |t| t.elapsed().as_secs());
            col = col.child(enter(
                h_flex()
                    .gap(z(SP_2))
                    .text_size(z(TXT_BASE))
                    .text_color(p.subtle)
                    .child(thinking_glyph(eid("glyph", sid), p.acc))
                    .child(if s.connecting() {
                        ShimmerText::new(label).id("working").highlight_color(p.text).duration(Duration::from_millis(3000)).into_any_element()
                    } else {
                        // A random gerund from the whole dictionary every 2.6 s; the same turn always gets the same sequence.
                        thinking_verb_label(eid("verbs", sid), self.i18n.lang, self.thinking_seed(s), p.text)
                    })
                    .when(secs >= 60, |d| d.child(div().child(secs_text(secs)))),
                eid("working", sid),
            ));
        }
        for message in s.queued().filter(|m| m.system.is_none()) {
            col = col.child(self.queued_bubble(sid, &message, p, cx));
        }
        col.into_any_element()
    }

    /// A message waiting in the queue, drawn where it will land: your bubble, a little faded, "Queued" under it and its actions (card #648).
    /// The actions show on hover and when one of them has the keyboard focus. The Host's queue commands do the work.
    fn queued_bubble(&self, sid: u64, message: &moe_proto::QueuedRead<'_>, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let mid = message.id;
        let group = format!("qmsg-{mid}");
        let act = |id: &'static str, label: &str, tip: &str, action: QueueAction, cx: &mut Context<Self>| {
            let (label, tip) = (label.to_string(), tip.to_string());
            div().debug_selector(move || format!("{id}-{mid}")).child(Button::new(eid(id, mid)).ghost().xsmall().label(label).disabled(message.changing)
                .opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)).focus_visible(|s| s.opacity(1.))
                .tooltip(tip)
                .on_click(cx.listener(move |this, _, window, cx| this.queue_action(sid, mid, action, window, cx))))
        };
        v_flex().id(eid("pending-bubble", mid)).group(group.clone()).w_full().items_end().gap(z(SP_1))
            // A full-width row like a sent message's, so the bubble keeps its 85 % width and the label sits under it, not beside it.
            .child(h_flex().w_full().justify_end().opacity(0.60).child(self.user_bubble(eid("pending-text", mid), message.text, message.images, message.files, p, cx)))
            .child(h_flex().gap(z(SP_1)).items_center()
                .child(act("queue-now", &i.t("queue-now"), &i.t("queue-now-tip"), QueueAction::SendNow, cx))
                .child(act("queue-edit", &i.t("queue-edit"), &i.t("queue-edit-tip"), QueueAction::Edit, cx))
                .child(act("queue-remove", &i.t("queue-remove"), &i.t("queue-remove-tip"), QueueAction::Remove, cx))
                .child(div().pl(z(SP_1)).text_size(z(TXT_SM)).text_color(p.muted).child(i.t("queue-label"))))
            .into_any_element()
    }

    pub(super) fn user_bubble(&self, id: ElementId, text: &str, images: &[Img], files: &[moe_core::FileRef], p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let i = &self.i18n;
        v_flex()
            .debug_selector(|| "ub".into())
            .max_w(relative(0.85))
            .min_w_0()
            .gap(z(SP_2))
            .items_end()
            .when(!images.is_empty(), |d| {
                d.child(h_flex().gap(z(SP_2)).flex_wrap().justify_end().children(images.iter().map(|im| match &im.design {
                    Some(m) => self.design_chip(m, Some(im), false, None, p, cx),
                    None => self.thumb(im, 200., p),
                })))
            })
            .when(!files.is_empty(), |d| {
                d.child(h_flex().gap(z(SP_2)).flex_wrap().justify_end().children(files.iter().enumerate().map(|(n, f)| super::file_chip::file_chip(ElementId::Name(format!("{id:?}-file-{n}").into()), f, i, p, None))))
            })
            .when(!text.is_empty(), |d| {
                d.child(div().max_w_full().min_w_0().px(z(SP_4)).py(z(SP_3)).rounded(z(RAD_MD))
                    .border_1().border_color(p.acc.opacity(0.20)).bg(p.sel).text_size(z(TXT_BASE)).line_height(z(LEAD_BASE))
                    .child(self.md_view(id, text, cx)))
            })
    }

    /// The one image thumbnail: hover shows a larger preview, click opens an in-app dialog
    /// with Open (system viewer) and Download (save as).
    /// An image the decoder has no texture for falls back to the "[Image]" text.
    pub(crate) fn thumb(&self, image: &Img, max: f32, p: &Pal) -> AnyElement {
        let Some(t) = self.texture_cached(image) else {
            return div().text_color(p.muted).child(self.i18n.ta("queue-images", &[("n", 1u64.into())])).into_any_element();
        };
        let (preview, dlg_tex, pal, file) = (t.clone(), t.clone(), *p, image.clone());
        let (dlg_title, open_l, dl_l) = (self.i18n.t("img-dialog-title"), self.i18n.t("img-open"), self.i18n.t("img-download"));
        let key = (Arc::as_ptr(&image.bytes).cast::<u8>() as u64).wrapping_mul(31).wrapping_add(max as u64);
        let trigger = format!("thumb-{key}");
        let tracker = super::morph::tracker(trigger.clone());
        div().id(eid("thumb", key))
            .relative().flex_none().rounded(z(RAD_MD)).overflow_hidden().border_1().border_color(p.border).cursor_pointer()
            .child(match imagesize::blob_size(&image.bytes) {
                // The box takes the image's own proportions, so the border hugs it.
                Ok(sz) if sz.width > 0 && sz.height > 0 => {
                    let k = (max / sz.width as f32).min(max / sz.height as f32).min(1.);
                    img(t).w(z(sz.width as f32 * k)).h(z(sz.height as f32 * k))
                }
                _ => img(t).max_w(z(max)).max_h(z(max)).object_fit(ObjectFit::Contain),
            })
            .child(tracker)
            .tooltip(move |_, cx| cx.new(|_| ImgPreview(preview.clone(), pal)).into())
            .on_click(move |_, window, cx| {
                super::iobox::open_image_dialog(window, cx, &trigger, dlg_tex.clone(), file.clone(), dlg_title.clone(), open_l.clone(), dl_l.clone());
            })
            .into_any_element()
    }

    /// Startup screen while plugins compile/load.
    pub(super) fn splash(&self, p: &Pal) -> AnyElement {
        let p = *p;
        let loading = self.door_plugins_loading();
        let text = match loading {
            Some(name) => self.i18n.ta("boot-plugin", &[("name", name.into())]),
            None => self.i18n.t("boot"),
        };
        v_flex()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .bg(p.content.opacity(1.))
            .child(img("moe/mark.png").size(z(96.)).with_animation("splash-mark", moe_ui::motion::timed(moe_ui::motion::SPLASH), |el, v| el.opacity(v).size(z(96.) * (0.875 + 0.125 * v))))
            .child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child("Moe"))
            .child(ispinner("splash-spinner", 20., p.muted))
            .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(text))
            .into_any_element()
    }
}

#[cfg(test)]
mod list_tests {
    use super::*;
    use moe_core::Tool;

    pub(super) fn tool() -> Item {
        Item::Tool(Tool { id: String::new(), title: String::new(), kind: String::new(), status: ToolStatus::Pending, command: None, output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] })
    }

    #[test]
    fn tool_runs_group_and_turn_end_has_no_row() {
        let items = vec![Item::Chapter { title: "a".into() }, tool(), tool(), Item::Chapter { title: "b".into() }, tool(), Item::TurnEnd { secs: 1, stop: String::new() }];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 1), (1, 3), (3, 4), (4, 5)]);
    }

    pub(super) fn named(server: &str, name: &str) -> Item {
        let Item::Tool(mut t) = tool() else { unreachable!() };
        t.server = Some(server.into());
        t.name = Some(name.into());
        Item::Tool(t)
    }

    #[test]
    fn moe_cards_are_their_own_rows_and_split_groups() {
        let bash = || named("shell", "bash");
        let items = vec![bash(), bash(), named("moe", "board_add"), bash(), bash()];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 2), (2, 3), (3, 5)]);
        let items = vec![named("moe", "board_add"), named("moe", "board_move")];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 1), (1, 2)]);
        // Unmapped moe tools and other servers' tools keep grouping.
        let items = vec![named("moe", "nope"), named("other", "board_add"), named("moe", "board_add")];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 2), (2, 3)]);
    }

    fn agent(t: &str) -> Item {
        Item::Agent { text: t.into(), images: vec![] }
    }

    fn end() -> Item {
        Item::TurnEnd { secs: 1, stop: String::new() }
    }

    #[test]
    fn an_answer_stored_in_two_items_is_one_row() {
        // The shape seen in #574: the table's first lines, the turn end, then the rest of the same answer.
        let items = vec![agent("a\n\n| x |\n|---|\n|"), end(), agent(" 1 |"), end()];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 3)]);
        let joined = joined_agent(&items.clone().into(), 0, 3);
        assert!(matches!(&joined, Item::Agent { text, .. } if text == "a\n\n| x |\n|---|\n| 1 |"));
        // Silent Done decisions are as invisible as the turn end.
        let done = Item::Orchestrator { decision: moe_core::Decision::Done, sent: false };
        assert_eq!(transcript_rows(&vec![agent("a"), done, agent("b")].into()), vec![(0, 3)]);
    }

    #[test]
    fn what_the_user_sees_between_two_answers_keeps_them_apart() {
        let thought = Item::Thought { text: "hm".into() };
        assert_eq!(transcript_rows(&vec![agent("a"), tool(), agent("b")].into()), vec![(0, 1), (1, 2), (2, 3)]);
        assert_eq!(transcript_rows(&vec![agent("a"), thought, agent("b")].into()), vec![(0, 1), (1, 2), (2, 3)]);
        let user = Item::User { text: "q".into(), images: vec![], files: vec![], at: 0, system: None };
        assert_eq!(transcript_rows(&vec![agent("a"), end(), user, agent("b")].into()), vec![(0, 1), (2, 3), (3, 4)]);
        // A lone answer, with or without its turn end, is a single row as before.
        assert_eq!(transcript_rows(&vec![agent("a"), end()].into()), vec![(0, 1)]);
    }

    #[test]
    fn splice_replaces_footer_and_new_rows() {
        assert_eq!(list_splice(5, 5), None);
        assert_eq!(list_splice(5, 7), Some((4, 5, 3)));
        assert_eq!(list_splice(5, 3), Some((2, 5, 1)));
        assert_eq!(list_splice(0, 1), Some((0, 0, 1)));
    }

    #[test]
    fn only_a_live_arrival_at_the_tail_is_animated() {
        // 5 → 6: the old footer slot (row 4) became a row.
        assert_eq!(arrivals(5, 6), Some(4..5));
        assert_eq!(arrivals(5, 7), Some(4..6), "a message and the answer together");
        assert_eq!(arrivals(5, 5), None);
        assert_eq!(arrivals(5, 3), None, "a shrink");
        assert_eq!(arrivals(5, 30), None, "a catch-up is not a live message");
        assert_eq!(arrivals(0, 3), None);
    }
}
