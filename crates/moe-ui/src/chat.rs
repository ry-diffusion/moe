//! The chat screen as `impl Ui` (card #656, first cut by screen): the list bookkeeping (which rows the list holds, which just arrived, which
//! were a queued bubble), the reveal's frame, and the chat's own chrome (find bar, "latest" button, queued message's buttons, older header).
//! What needs the shell's data (sessions, textures, markdown, avatars) stays in the shell and hands this module what it reads; what the
//! chat asks of the shell goes through [`ShellActions`].

use crate::time::Instant;
use std::collections::HashSet;
use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui::{
    div, prelude::*, AnimationExt as _, AnyElement, Context, ElementId, Entity, FollowMode, ListState, Stateful, Div,
};
use moe_core::{Decision, Img, Item, ToolStatus};
use moe_i18n::I18n;
use moe_proto::client::ItemWindow;
use moe_proto::SessionRead;

use crate::kit::{key, secs_text, step_in, thinking_glyph, thinking_verb_label};
use crate::motion;
use crate::shimmer::ShimmerText;
use crate::reveal::{next_shown, Reveal, FADE_TAIL, MIN_DT};
use crate::shell::{QueueOp, ShellActions, ShellReads};
use crate::theme::{z, Pal, RAD_MD, RAD_SM, ROW_LIST, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_BASE, TXT_SM};
use crate::ui::{TranscriptView, Ui};

/// Normal icon size of the shell (`IC_MD`).
const IC_MD: f32 = 17.;

fn icon(path: &'static str, size: f32, color: gpui::Hsla) -> gpui::Svg {
    gpui::svg().path(path).size(z(size)).flex_none().text_color(color)
}

fn eid(name: &'static str, n: u64) -> ElementId {
    ElementId::NamedInteger(name.into(), n)
}

/// Transcript rows as item ranges: a run of tool calls is one row ("Worked for …"), turn ends have none. `own_card` says whether a tool
/// call is one of Moe's own cards (its own row, and it ends the group of other tools before it).
pub fn rows_in(items: ItemWindow<'_>, own_card: impl Fn(&Item) -> bool) -> Vec<(usize, usize)> {
    let mut rows = vec![];
    let mut i = items.base();
    while i < items.len() {
        let start = i;
        let plain = |it: &Item| matches!(it, Item::Tool(_)) && !own_card(it);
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
pub fn joined_in(items: ItemWindow<'_>, start: usize, end: usize) -> Item {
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
pub fn list_splice(old: usize, new: usize) -> Option<(usize, usize, usize)> {
    if old == new {
        return None;
    }
    let keep = old.min(new).saturating_sub(1);
    Some((keep, old, new - keep))
}

/// The most rows that arriving together still count as live messages (more is a catch-up: a refetch, a paste of history).
pub const MAX_ARRIVALS: usize = 2;

/// The row indices (footer excluded) that a list going from `old` to `new` rows (footer included) just gained at its tail, when that
/// is a live arrival worth a rise; `None` for a reset, a shrink, no change or a catch-up of many rows.
pub fn arrivals(old: usize, new: usize) -> Option<std::ops::Range<usize>> {
    (old >= 1 && new > old && new - old <= MAX_ARRIVALS).then(|| old - 1..new - 1)
}

/// What an item that starts a row is, for the rise and the settle of a message that just landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// Something you wrote (not a system note).
    User,
    /// A system note in the user's place.
    SystemUser,
    Other,
}

impl RowKind {
    pub fn of(it: &Item) -> Self {
        match it {
            Item::User { system: None, .. } => Self::User,
            Item::User { .. } => Self::SystemUser,
            _ => Self::Other,
        }
    }
}

/// What one frame of the chat knows about the transcript, read by the shell and handed to [`Ui::sync_chat_list`].
pub struct ChatFrame<'a> {
    pub sid: u64,
    pub key: (u64, bool, TranscriptView),
    /// The rows came from the mirror's window (not the session's own items).
    pub from_mirror: bool,
    /// The transcript revision.
    pub rev: u64,
    pub rows: &'a [(usize, usize)],
    /// How many items the window holds (where an empty list's head is).
    pub items_len: usize,
    /// What the items that start the last [`MAX_ARRIVALS`] rows are (the only ones a live arrival can be), by item index.
    pub tail_kinds: Vec<(usize, RowKind)>,
    /// Messages of yours waiting in the queue now.
    pub queued_now: usize,
    /// The items whose drawn text moved this frame (the reveal).
    pub revealed: Vec<usize>,
}

/// A transcript with at least this many rows folds the step groups the person left open once they are scrolled away (card #677).
pub const LONG_TRANSCRIPT_ROWS: usize = 40;
/// Rows on each side of the top row that keep their open groups open.
pub const KEEP_OPEN_ROWS: usize = 12;

/// The disclosure key of the step group that starts at item `from` (groups share the row's transcript index, so they get their own).
pub fn group_key(from: usize) -> usize {
    usize::MAX - 4 - from
}

/// The rows (by index) whose open step groups fold: far from the rows on screen (`top` to `bottom`) in a long transcript, in `Normal`
/// view only (Verbose opens everything, and it wins). A window of short rows shows more than `KEEP_OPEN_ROWS` of them (card #774).
pub fn rows_to_fold(view: TranscriptView, top: usize, bottom: usize, rows: usize, is_open_group: impl Fn(usize) -> bool) -> Vec<usize> {
    if view != TranscriptView::Normal || rows < LONG_TRANSCRIPT_ROWS {
        return Vec::new();
    }
    (0..rows).filter(|&ix| (ix + KEEP_OPEN_ROWS < top || ix > bottom + KEEP_OPEN_ROWS) && is_open_group(ix)).collect()
}

impl Ui {
    /// Folds the open step groups far from the top row and opens them again when the list returns. Only `folded` changes: the person's
    /// own open flag stays, so the group is as they left it when they come back. Rows whose drawing changed are redrawn.
    pub fn sync_folds(&mut self, list: &ListState, sid: u64, view: TranscriptView, rows: &[(usize, usize)], top: usize, is_open_group: impl Fn(usize) -> bool) {
        // The last row on screen: the list says which rows start above its bottom edge.
        let bottom = (top..rows.len()).take_while(|&ix| list.item_is_below_viewport(ix) == Some(false)).last().unwrap_or(top);
        let want: HashSet<(u64, usize)> = rows_to_fold(view, top, bottom, rows.len(), |ix| is_open_group(rows[ix].0)).into_iter().map(|ix| (sid, group_key(rows[ix].0))).collect();
        let was: HashSet<(u64, usize)> = self.folded.iter().filter(|k| k.0 == sid).copied().collect();
        if want == was {
            return;
        }
        for (ix, &(start, _)) in rows.iter().enumerate() {
            let k = (sid, group_key(start));
            if want.contains(&k) != was.contains(&k) && ix < list.item_count() {
                list.splice(ix..ix + 1, 1);
            }
        }
        self.folded.retain(|k| k.0 != sid);
        self.folded.extend(want);
    }

    /// Bytes of `text` (the answer at `idx`) to draw: all of it unless a reveal is under way.
    pub fn revealed_len(&self, sid: u64, idx: usize, text: &str) -> usize {
        let len = text.len();
        let Some(r) = self.reveals.borrow().get(&(sid, idx)).copied() else { return len };
        let mut n = r.shown.min(len);
        while !text.is_char_boundary(n) {
            n += 1;
        }
        n
    }

    /// One frame of every answer being revealed in the open session (`working`: its turn is still on). Returns the items whose drawn text
    /// moved. `reveal_pending` says whether another frame is wanted.
    pub fn tick_reveals(&self, sid: u64, working: bool, win: ItemWindow<'_>, reduce: bool, now: Instant) -> Vec<usize> {
        if !self.reveal_on || reduce {
            self.reveals.borrow_mut().clear();
            self.reveal_pending.set(false);
            return vec![];
        }
        let finishing = !working;
        let last = (0..win.len()).rev().find(|&i| matches!(win.get(i), Some(Item::Agent { .. })));
        let last_reply = (0..win.len()).rev().find(|&i| matches!(win.get(i), Some(Item::BotReply { .. })));
        let mut reveals = self.reveals.take();
        reveals.retain(|&(id, idx), _| id == sid && matches!(win.get(idx), Some(Item::Agent { .. } | Item::BotReply { .. })));
        if let Some(i) = last {
            // First sight of an answer: drawn whole (an old session opens without animating).
            if let Some(Item::Agent { text, .. }) = win.get(i) {
                reveals.entry((sid, i)).or_insert_with(|| Reveal::whole(text.len(), now));
            }
        }
        // A participant's reply arrives whole (card #647): the one that came in while the chat is open is revealed like an answer that
        // streams; the ones the chat already had when it was opened, or showed before, are drawn whole.
        // `seen` holds one past the index of the newest reply this chat has shown (0: none yet), from its first frame on.
        let now_seen = last_reply.map_or(0, |i| i + 1);
        let was = self.reveal_replies.borrow_mut().insert(sid, now_seen);
        if let Some(i) = last_reply
            && let Some(Item::BotReply { text, .. }) = win.get(i)
        {
            if was.is_some_and(|w| now_seen > w) {
                reveals.insert((sid, i), Reveal { shown: 0, len: text.len(), at: now, tail_until: now });
            } else {
                reveals.entry((sid, i)).or_insert_with(|| Reveal::whole(text.len(), now));
            }
        }
        let mut moved = vec![];
        let mut pending = false;
        for (&(_, idx), r) in &mut reveals {
            let Some(Item::Agent { text, .. } | Item::BotReply { text, .. }) = win.get(idx) else { continue };
            let finishing = finishing && matches!(win.get(idx), Some(Item::Agent { .. }));
            let len = text.len();
            if len < r.len {
                // The text was replaced by a shorter one: draw it whole.
                *r = Reveal::whole(len, now);
            } else if len > r.len {
                if r.shown == r.len {
                    r.at = now; // idle until now: the pace starts with this chunk
                }
                r.len = len;
            }
            // Another render in the same frame (dt ~ 0) does not move the pace on: time does, not the number of renders.
            let dt = now.saturating_duration_since(r.at);
            if r.shown < r.len && dt >= MIN_DT {
                let to = next_shown(text, r.shown, dt, finishing);
                if to != r.shown {
                    r.shown = to;
                    moved.push(idx);
                    r.tail_until = now + FADE_TAIL;
                }
                r.at = now;
            }
            pending |= r.pending(now);
        }
        self.reveals.replace(reveals);
        self.reveal_pending.set(pending);
        moved
    }

    /// Brings the list to this frame's rows and records what arrived: the splice rules of cards #620, #645 and #648. `now` is the clock the
    /// fresh and dequeued rows are stamped with.
    pub fn sync_chat_list(&mut self, list: &ListState, f: ChatFrame<'_>) {
        let ChatFrame { sid, key, from_mirror, rev, rows, items_len, tail_kinds, queued_now, revealed } = f;
        let kind_of = |start: usize| tail_kinds.iter().find(|k| k.0 == start).map_or(RowKind::Other, |k| k.1);
        let count = rows.len() + 1; // + the footer (working indicator, queued messages)
        let dequeued = self.queued_seen.borrow_mut().insert(sid, queued_now).is_some_and(|was| was > queued_now);
        let head = (from_mirror, rows.first().map_or(items_len, |r| r.0));
        if self.list_key != Some(key) || self.list_head.0 != from_mirror {
            self.list_key = Some(key);
            list.reset(count);
            list.set_follow_mode(FollowMode::Tail);
        } else if head.1 < self.list_head.1 {
            // An older page entered the window: its rows go in before the first one, and the list keeps the row it was showing where it
            // was (the splice moves the scroll anchor), so the reading position does not move.
            let added = rows.iter().take_while(|r| r.0 < self.list_head.1).count();
            list.splice(0..0, added);
            if let Some((at, old, new)) = list_splice(list.item_count(), count) {
                list.splice(at..old, new);
            }
        } else if let Some((at, old, new)) = list_splice(list.item_count(), count) {
            if let Some(gained) = arrivals(old, count) {
                // A message of yours or the agent's that just landed rises in; tool rows and the rest appear as before.
                let now = Instant::now();
                self.fresh_rows.borrow_mut().retain(|_, t| now.duration_since(*t) < motion::ENTER_WINDOW);
                for &(start, _) in gained.filter_map(|ix| rows.get(ix)) {
                    if kind_of(start) == RowKind::User && dequeued {
                        // It was a queued bubble a frame ago: it stays where it was and only loses the fade (card #648).
                        self.dequeued_rows.borrow_mut().insert((sid, start), now);
                    // Only your messages rise in: an answer arrives as its first chunk and grows, and a row wrapped in the rise kept
                    // showing that first chunk (card #645).
                    } else if kind_of(start) != RowKind::Other {
                        self.fresh_rows.borrow_mut().insert((sid, start), now);
                    }
                }
            }
            list.splice(at..old, new);
        } else if self.list_rev != rev && count >= 2 {
            // Same rows, new text: the list keeps a row's element until it is spliced, so an answer that grew in place stayed drawn at
            // its first chunk (card #645). Redraw the last row and the footer.
            list.splice(count - 2..count, 2);
        }
        // Card #621: a frame of every answer being revealed; the row of one whose drawn text moved is redrawn (the list keeps a row's element).
        for idx in revealed {
            if let Some(ix) = rows.iter().position(|&(start, end)| start <= idx && idx < end).filter(|&ix| ix < list.item_count()) {
                list.splice(ix..ix + 1, 1);
            }
        }
        self.list_rev = rev;
        self.list_head = head;
    }

    /// The ⌘F bar over the chat, when it is open.
    pub fn chat_find_bar<V: ShellActions>(&self, input: &Entity<gpui::component::input::InputState>, p: &Pal, cx: &mut Context<V>) -> Option<Stateful<Div>> {
        let p = *p;
        self.chat_find_open.then(|| {
            let total = self.chat_find_matches.len();
            let count_txt = if total == 0 { "0 / 0".to_string() } else { format!("{} / {total}", self.chat_find_idx + 1) };
            let button = |id: &'static str, glyph: &'static str| {
                div()
                    .id(id)
                    .size(z(SP_5))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(z(RAD_SM))
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.hover))
                    .child(icon(glyph, 12., p.muted))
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
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow(p.card_shadow())
                .on_key_down(cx.listener(|this: &mut V, ev: &gpui::KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        this.close_chat_find(window, cx);
                    }
                }))
                .child(div().flex_1().min_w_0().child(gpui::component::input::Input::new(input).small().appearance(false)))
                .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(count_txt))
                .child(button("find-prev", moe_core::ph!("arrow-up")).on_click(cx.listener(|this: &mut V, _, _, cx| this.step_chat_find(false, cx))))
                .child(button("find-next", moe_core::ph!("arrow-down")).on_click(cx.listener(|this: &mut V, _, _, cx| this.step_chat_find(true, cx))))
                .child(button("find-close", moe_core::ph!("x")).on_click(cx.listener(|this: &mut V, _, window, cx| this.close_chat_find(window, cx))))
        })
    }

    /// The round "latest" button, shown while the chat is not following the tail.
    pub fn chat_latest_button<V: ShellActions>(&self, tip: String, p: &Pal, cx: &mut Context<V>) -> Option<Div> {
        let p = *p;
        (!self.follow).then(|| {
            h_flex().absolute().bottom(z(SP_3)).left_0().right_0().justify_center().child(
                div()
                    .id("chat-latest")
                    .debug_selector(|| "chat-latest".into())
                    .size(z(ROW_LIST))
                    .rounded_full()
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow(p.card_shadow())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.hover).border_color(p.subtle))
                    .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                    .child(icon(moe_core::ph!("arrow-down"), IC_MD, p.text))
                    .on_click(cx.listener(|this: &mut V, _, _, cx| this.jump_to_latest(cx))),
            )
        })
    }

    /// The buttons and the label under a queued message (card #648): send now, edit, remove. They show on hover and when one has the keyboard focus.
    pub fn queued_controls<V: ShellActions>(&self, i: &I18n, sid: u64, mid: u64, changing: bool, steering: bool, group: String, p: &Pal, cx: &mut Context<V>) -> Div {
        // The controls are pills when the style's buttons are (card #756).
        let pills = self.look().pill_buttons && self.chat_look;
        let act = |id: &'static str, label: &str, tip: &str, op: QueueOp, cx: &mut Context<V>| {
            let (label, tip) = (label.to_string(), tip.to_string());
            div().debug_selector(move || format!("{id}-{mid}")).child(
                Button::new(eid(id, mid))
                    .ghost()
                    .xsmall()
                    .when(pills, gpui::Styled::rounded_full)
                    .label(label)
                    .disabled(changing)
                    .opacity(0.)
                    .group_hover(group.clone(), |s| s.opacity(1.))
                    .focus_visible(|s| s.opacity(1.))
                    .tooltip(tip)
                    .on_click(cx.listener(move |this: &mut V, _, window, cx| this.queue_action(sid, mid, op, window, cx))),
            )
        };
        h_flex()
            .gap(z(SP_1))
            .items_center()
            // A steer is already on its way into the turn: "send now" has nothing left to do (card #695).
            .when(!steering, |d| d.child(act("queue-now", &i.t("queue-now"), &i.t("queue-now-tip"), QueueOp::SendNow, cx)))
            .child(act("queue-edit", &i.t("queue-edit"), &i.t("queue-edit-tip"), QueueOp::Edit, cx))
            .child(act("queue-remove", &i.t("queue-remove"), &i.t("queue-remove-tip"), QueueOp::Remove, cx))
            .child(div().pl(z(SP_1)).text_size(z(TXT_SM)).text_color(p.muted).child(i.t(if steering { "queue-joining" } else { "queue-label" })))
    }

    /// The top row of a window that is not the whole transcript, with "older messages load as you scroll" over it.
    pub fn chat_older_header(&self, i: &I18n, row: AnyElement, p: &Pal) -> AnyElement {
        v_flex().w_full().child(div().h(z(SP_4)).flex().justify_center().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("chat-older"))).child(row).into_any_element()
    }
}

/// Detects legacy saved duplicate error strings (`"{msg}\n\n**Error:** {msg}"` or `"**Error:** {msg}"`).
pub fn legacy_error_text(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("**Error:** ") {
        let rest = rest.trim();
        return (!rest.is_empty()).then_some(rest);
    }
    let (before, after) = trimmed.split_once("\n\n**Error:** ")?;
    let (before, after) = (before.trim(), after.trim());
    (before == after && !after.is_empty()).then_some(after)
}

/// What a row of the transcript still has to warm before it draws: images without a texture, answers without cut markdown.
#[derive(Default)]
pub struct RowWarmth {
    pub sid: u64,
    pub imgs: Vec<Img>,
    /// `(item index, text)` of the answers whose segments are not cached for this text.
    pub segs: Vec<(usize, String)>,
    /// Presented paths the shell has not looked at yet (card #699).
    pub present: Vec<String>,
}

impl Ui {
    /// Reads what rows `start..end` of session `sid` need warmed (nothing is written: `warm_row` does that).
    pub fn row_warmth(&self, reads: &impl ShellReads, sid: u64, start: usize, end: usize) -> RowWarmth {
        let mut w = RowWarmth { sid, ..RowWarmth::default() };
        let Some(s) = reads.sessions().get(sid) else { return w };
        let win = reads.items_of(s);
        let joined = (end - start > 1 && matches!(win[start], Item::Agent { .. })).then(|| joined_in(win, start, end));
        for (idx, it) in (start..end).zip(win.range(start..end)) {
            let it = if idx == start { joined.as_ref().unwrap_or(it) } else if joined.is_some() { continue } else { it };
            match it {
                Item::User { images, .. } => w.imgs.extend(images.iter().cloned()),
                Item::Agent { text, images } => {
                    w.imgs.extend(images.iter().cloned());
                    if legacy_error_text(text).is_none() && !self.has_cached_segments(sid, idx, text.len()) {
                        w.segs.push((idx, text.clone()));
                    }
                }
                Item::Tool(t) => w.imgs.extend(t.images.iter().cloned()),
                Item::Files { files, .. } => {
                    w.imgs.extend(files.iter().filter_map(|f| match self.presented.get(&f.path) {
                        Some(crate::present::Presented::Image(im)) => Some(im.clone()),
                        _ => None,
                    }));
                    for path in self.unprobed(files) {
                        if !w.present.contains(&path) {
                            w.present.push(path);
                        }
                    }
                }
                _ => {}
            }
        }
        w.imgs.retain(|im| self.texture_cached(im).is_none());
        w
    }

    /// Warms what [`Self::row_warmth`] read.
    pub fn warm_row(&mut self, w: RowWarmth) {
        for im in &w.imgs {
            self.texture(im);
        }
        for (idx, text) in w.segs {
            self.cached_segments(w.sid, idx, &text);
        }
    }
}

/// The seed of the thinking verbs: the session and its latest user message (by absolute index, so paging does not change it).
pub fn thinking_seed(items: ItemWindow<'_>, sid: u64) -> u64 {
    let turn = items.iter().enumerate().filter(|(_, it)| matches!(it, Item::User { .. })).map(|(n, _)| n + items.base()).last().unwrap_or(0);
    (sid << 32) ^ turn as u64
}

/// Something else on screen is already moving, so the footer's own "thinking" indicator stays quiet: a tool runs, thinking streams or the
/// answer is being written.
pub fn busy_elsewhere(s: &dyn SessionRead, last: Option<&Item>) -> bool {
    match last {
        Some(Item::Tool(t)) => matches!(t.status, ToolStatus::Running | ToolStatus::Pending),
        Some(Item::Thought { text, .. }) => (s.running() || s.transcript().awake.is_some()) && !text.trim().is_empty(),
        Some(Item::Agent { .. }) => s.running() || s.transcript().awake.is_some(),
        Some(Item::Permission(p)) => p.answer.is_none(),
        Some(Item::Compact { done, .. }) => !done,
        _ => false,
    }
}

/// Whether `it` is a message of a group chat (what the Discord rows draw); anything else keeps the ordinary row.
pub fn is_group_message(it: &Item) -> bool {
    matches!(it, Item::User { system: None, .. } | Item::BotReply { .. } | Item::Error { .. })
}

impl Ui {
    /// One transcript row (an item, or a run of tool calls). Its images and markdown were warmed by the shell first ([`Self::warm_row`]).
    pub fn chat_row<V: ShellActions + ShellReads>(&self, shell: &V, i: &I18n, sid: u64, start: usize, end: usize, first: bool, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let Some(s) = shell.sessions().get(sid) else { return div().into_any_element() };
        let items = shell.items_of(s);
        let joined = (end - start > 1 && matches!(items[start], Item::Agent { .. })).then(|| joined_in(items, start, end));
        let total = items.len();
        let animate_from = if s.running() { total.saturating_sub(2) } else { total };
        let it = &items[start];
        let group = is_group_message(it) && shell.is_group_chat(sid);
        let mut continued = false;
        let row = if group {
            let (row, cont) = shell.group_row(sid, start, p, cx);
            continued = cont;
            row
        } else if matches!(it, Item::Tool(_)) {
            match it {
                Item::Tool(tool) if end - start == 1 => self.tool(i, shell, s, start, tool, p, cx),
                _ => self.steps(i, shell, s, start, end, p, cx),
            }
        } else {
            self.item(i, shell, s, start, joined.as_ref().unwrap_or(it), p, cx)
        };
        let row = if start >= animate_from { step_in(row, eid("row", key(sid, start))).into_any_element() } else { row };
        let top = row_gap(first, group, continued, self.look().row_gap);
        div().pt(z(top)).child(row).into_any_element()
    }

    /// Last list row: the "thinking" indicator and queued messages.
    pub fn chat_footer<V: ShellActions + ShellReads>(&self, shell: &V, i: &I18n, sid: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let Some(s) = shell.sessions().get(sid) else { return div().into_any_element() };
        let mut col = v_flex().w_full().gap(z(SP_2)).pt(z(SP_2)).pb(z(SP_4));

        // Claude shows its own indicator only when nothing else on screen is moving:
        // not while a tool runs, thinking streams or the answer is being written.
        let busy_elsewhere = busy_elsewhere(s, shell.items_of(s).last());
        // Also while a background task woke the agent after its turn (no prompt of Moe's).
        if s.working() && !busy_elsewhere {
            let label = if s.connecting() { i.ta("connecting", &[("name", s.agent_name().into())]) } else { String::new() };
            let secs = s.turn_started().map_or_else(|| s.transcript().awake.map_or(0, |a| moe_core::now_ms().saturating_sub(a) / 1000), |t| t.elapsed().as_secs());
            col = col.child(step_in(
                h_flex()
                    .gap(z(SP_2))
                    .text_size(z(TXT_BASE))
                    .text_color(p.subtle)
                    .child(thinking_glyph(eid("glyph", sid), p.acc))
                    .child(if s.connecting() {
                        ShimmerText::new(label).id("working").highlight_color(p.text).duration(Duration::from_millis(3000)).into_any_element()
                    } else {
                        // A random gerund from the whole dictionary every 2.6 s; the same turn always gets the same sequence.
                        thinking_verb_label(eid("verbs", sid), i.lang, thinking_seed(shell.items_of(s), sid), p.text)
                    })
                    .when(secs >= 60, |d| d.child(div().child(secs_text(secs)))),
                eid("working", sid),
            ));
        }
        for message in s.queued().filter(|m| m.system.is_none()) {
            col = col.child(self.queued_bubble(i, sid, &message, p, cx));
        }
        col.into_any_element()
    }

    /// A message waiting in the queue, drawn where it will land: your bubble, a little faded, "Queued" under it and its actions (card #648).
    /// The actions show on hover and when one of them has the keyboard focus. The Host's queue commands do the work.
    fn queued_bubble<V: ShellActions>(&self, i: &I18n, sid: u64, message: &moe_proto::QueuedRead<'_>, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let mid = message.id;
        let group = format!("qmsg-{mid}");
        v_flex().id(eid("pending-bubble", mid)).group(group.clone()).w_full().items_end().gap(z(SP_1))
            // A full-width row like a sent message's, so the bubble keeps its 85 % width and the label sits under it, not beside it.
            .child(h_flex().w_full().justify_end().opacity(0.60).child(self.user_bubble(i, eid("pending-text", mid), message.text, message.images, message.files, None, p, cx)))
            .child(self.queued_controls(i, sid, mid, message.changing, message.steering, group, p, cx))
            .into_any_element()
    }
}

/// The width of the chat's column: Claude Desktop's 48 rem (card #678).
pub const COLUMN: f32 = 768.;

/// Space above a chat row, in design units: the list's top inset for the first row, nothing for a message that continues its
/// author's run in a group chat, else `gap` (the style's: half a line, [`crate::scale::ROW_GAP`], by default) for every row, whoever spoke before.
pub fn row_gap(first: bool, group: bool, continued: bool, gap: f32) -> f32 {
    if first {
        24.
    } else if group && continued {
        0.
    } else {
        gap
    }
}

impl Ui {
    /// The chat of the open session: the hero, the loading or the orchestrator's welcome when there is nothing to list, else the list of rows
    /// (built lazily: only those in or near the viewport) with the ⌘F bar and the "latest" button over it.
    pub fn chat<V: ShellActions + ShellReads>(shell: &mut V, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<V>) -> AnyElement {
        shell.ui().frame_stats.count_region("chat");
        // The mirror catches up with the events and pages that arrived since the last frame.
        shell.sync_open_session_mirror(cx);
        let hero = |shell: &V, cx: &mut Context<V>| shell.ui().hero(shell.i18n(), shell.cwd_name(), p, cx);
        let Some(sid) = shell.current_id() else { return hero(shell, cx) };
        let Some(s) = shell.sessions().get(sid) else { return hero(shell, cx) };
        if !s.transcript_loaded() {
            return v_flex().flex_1().items_center().justify_center().child(div().text_color(p.muted).child(shell.i18n().t("loading-conversation"))).into_any_element();
        }
        shell.ui().avatar_sync(&*shell, s, cx);
        let win = shell.items_of(s);
        let (n_items, skey) = (win.len(), s.key().to_string());
        if win.is_empty() && !s.connecting() {
            return hero(shell, cx);
        }
        // An orchestrator nobody has talked to yet (or just /clear-ed): its own welcome.
        if s.role() == "coordinator" && !s.running() && !s.connecting() && win.iter().all(|it| matches!(it, Item::User { system: Some(_), .. })) {
            let cwd = s.cwd().to_path_buf();
            return shell.ui().orchestrator_empty(shell.i18n(), &*shell, cwd.clone(), shell.project_name(&cwd), p, cx);
        }
        let gutter_px = gutter;
        let p = *p;
        let _g = crate::slow::guard("chat render");
        let rows = {
            let _g = crate::slow::guard("transcript_rows");
            shell.chat_rows(s)
        }; // once per transcript change; the row builder below reuses it
        let key = (sid, shell.thinking_expanded(), shell.view_mode());
        // The step groups the person has open (by their first item): what may fold when the list is scrolled away.
        let open_groups: HashSet<usize> = {
            let items = shell.items_of(s);
            rows.iter().map(|r| r.0).filter(|&start| matches!(items.get(start), Some(Item::Tool(_))) && shell.is_open(sid, group_key(start))).collect()
        };
        let (from_mirror, rev) = shell.items_rev(s);
        shell.ui().refresh_gallery((sid, from_mirror, rev), shell.items_of(s).iter(), shell.i18n());
        let ui = shell.ui();
        let revealed = ui.tick_reveals(sid, s.working(), shell.items_of(s), motion::Motion::reduce(cx), ui.reveal_clock.get().unwrap_or_else(Instant::now));
        let queued_now = s.queued().filter(|m| m.system.is_none()).count();
        let list = shell.list().clone();
        {
            let _g = crate::slow::guard("list_sync");
            let items = shell.items_of(s);
            let tail_kinds = rows.iter().rev().take(MAX_ARRIVALS).map(|&(start, _)| (start, RowKind::of(&items[start]))).collect();
            let items_len = items.len();
            shell.ui_mut().sync_chat_list(&list, ChatFrame { sid, key, from_mirror, rev, rows: &rows, items_len, tail_kinds, queued_now, revealed });
        }
        shell.apply_restore_scroll(sid, &rows, n_items);
        {
            let top = list.logical_scroll_top().item_ix;
            let view = shell.view_mode();
            shell.ui_mut().sync_folds(&list, sid, view, &rows, top, |start| open_groups.contains(&start));
        }
        if shell.ui().chat_find_open && shell.ui().chat_find_wait {
            // ⌘F looks through the whole transcript: fetch the older pages (one at a time) and search again when they are all here.
            if !shell.ask_older(sid) {
                shell.ui_mut().chat_find_wait = false;
                shell.recompute_chat_find(true, cx);
            }
        }
        // Scrolling up drops the tail-follow (list does it); reaching the bottom again brings it back.
        shell.ui_mut().follow = list.is_following_tail();
        if let Some(mark) = crate::last_view::scroll_mark_of(&list, &rows, n_items) {
            shell.note_scroll(&skey, mark, cx);
        }
        let tip_latest = shell.i18n().t("chat-latest");
        // Only the rows in (or near) the viewport are built, so a long transcript costs what's visible.
        let body = gpui::list(
            list,
            cx.processor(move |this: &mut V, ix: usize, _window, cx| {
                if this.sessions().get(sid).is_none() {
                    return div().into_any_element();
                }
                tracing::trace!(row = ix, of = rows.len(), "transcript row built");
                let is_match = this.ui().chat_find_open && this.ui().chat_find_matches.contains(&ix);
                let is_active_match = this.ui().chat_find_open && this.ui().chat_find_matches.get(this.ui().chat_find_idx) == Some(&ix);
                let fresh = rows.get(ix).is_some_and(|&(start, _)| this.ui().fresh_rows.borrow().get(&(sid, start)).is_some_and(|t| t.elapsed() < motion::ENTER_WINDOW));
                let inner = match rows.get(ix) {
                    Some(&(start, end)) => {
                        // Lazily warm only this row's uncached images and Agent markdown segments (the `Ui` reads what is missing and keeps what it warms).
                        let mut warmth = this.ui().row_warmth(&*this, sid, start, end);
                        let unprobed = std::mem::take(&mut warmth.present);
                        this.ui_mut().warm_row(warmth);
                        if !unprobed.is_empty() {
                            this.present_probe(sid, unprobed, cx);
                        }
                        let row = this.ui().chat_row(&*this, this.i18n(), sid, start, end, ix == 0, &p, cx);
                        let settling = rows.get(ix).is_some_and(|&(start, _)| this.ui().dequeued_rows.borrow().get(&(sid, start)).is_some_and(|t| t.elapsed() < motion::ENTER_WINDOW));
                        let row = if settling {
                            div().w_full().child(row).with_animation(eid("row-dq", sid << 32 | rows[ix].0 as u64), motion::timed(motion::PANEL), |el, v| el.opacity(0.6 + 0.4 * v)).into_any_element()
                        } else { row };
                        let row = if fresh { motion::enter(div().w_full().child(row), eid("row-in", sid << 32 | start as u64), motion::Kind::Rise, cx) } else { row };
                        // The top row of a window that is not the whole transcript: scrolling here asks for the page before it.
                        if ix == 0 && this.ask_older(sid) { this.ui().chat_older_header(this.i18n(), row, &p) } else { row }
                    }
                    None => this.ui().chat_footer(&*this, this.i18n(), sid, &p, cx),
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
        let find_bar = shell.ui().chat_find_bar(shell.chat_find_input(), &p, cx);
        let latest = shell.ui().chat_latest_button(tip_latest, &p, cx);
        v_flex().relative().flex_1().min_h_0()
            .child(div().id("chat").flex_1().min_h_0().child(body))
            .when_some(find_bar, gpui::ParentElement::child)
            .when_some(latest, gpui::ParentElement::child)
            .into_any_element()
    }
}

#[cfg(test)]
mod row_rhythm_tests {
    use super::*;
    use crate::theme::{LEAD_BASE, ROW_GAP};

    /// Card #678: every row sits half an answer line under the one before, whoever spoke; only the first row and a continued
    /// run in a group chat differ.
    #[test]
    fn rows_are_half_a_line_apart() {
        assert_eq!(COLUMN, 768.);
        assert_eq!(ROW_GAP, 10.5);
        assert_eq!(ROW_GAP * 2., LEAD_BASE);
        // (first, group, continued)
        for (group, continued) in [(false, false), (true, false), (true, true)] {
            let g = row_gap(false, group, continued, ROW_GAP);
            assert_eq!(g, if group && continued { 0. } else { ROW_GAP }, "group={group} continued={continued}");
        }
        assert_eq!(row_gap(true, false, false, ROW_GAP), 24., "the list's top inset");
        assert_eq!(row_gap(true, true, true, ROW_GAP), 24., "the first row keeps the inset even in a group");
    }

    /// The face beside an answer is centred in a box as tall as the answer's line; both read `LEAD_BASE`, so they cannot drift.
    #[test]
    fn the_answer_line_is_21() {
        assert_eq!(LEAD_BASE, 21.);
    }
}
