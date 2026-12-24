//! The tasks item of the composer's chin (card #824), on the line of the folder, the branch and "This computer": what the session's
//! `run_task` runs and Moe's gates of its card are doing, why one has not started yet ("Waiting for disk… 14,6 / 18,4 GB"), and the
//! state of the queues used in the last ten minutes. A click opens the list of every queue, with cancel and "open in terminal". With
//! nothing recent the item is not drawn. It reads the Host's view ([`moe_core::tasks::view::TasksView`]) through the shell only.

use std::rc::Rc;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui::{AnyElement, App, Context, Entity, FontWeight, Hsla, IntoElement, Render, SharedString, Window, div, prelude::*, relative};
use moe_core::ph;
use moe_core::tasks::Kind;
use moe_core::tasks::record::{State, Why, duration, gb};
use moe_core::tasks::view::{QueueSum, RemoteSum, TaskItem};
use moe_i18n::I18n;

use crate::kit::{IC_SM, IC_XS, icon};
use crate::scale::{RAD_MD, SP_1, SP_2, SP_3, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::ui::Ui;

/// What the item shows, as the shell gives it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TasksChip {
    /// The session's runs and its card's gates (live first, then the recent ended ones).
    pub mine: Vec<TaskItem>,
    /// The queues used recently.
    pub queues: Vec<QueueSum>,
    /// Live tasks of other sessions and projects on this machine.
    pub others: usize,
    /// The machine's heavy queue: held, cap, waiting.
    pub heavy: (usize, usize, usize),
    /// The user's other machines with a live run of any session.
    pub remotes: Vec<RemoteSum>,
}

impl TasksChip {
    /// Nothing recent: the item is not drawn.
    pub fn is_empty(&self) -> bool {
        self.mine.is_empty() && self.queues.is_empty() && self.remotes.is_empty()
    }

    /// The task the item leads with: the first running one, else the first waiting, else the last that ended.
    pub fn lead(&self) -> Option<&TaskItem> {
        self.mine.iter().find(|t| t.state == State::Running).or_else(|| self.mine.iter().find(|t| t.state == State::Queued)).or_else(|| self.mine.iter().filter(|t| t.state.ended()).min_by_key(|t| t.ended_ago))
    }

    /// The slots of one `run_task` queue: this session's running runs of that kind are "mine" (Moe's own gates hold no slot of it).
    pub fn queue_slots(&self, q: &QueueSum) -> Slots {
        let mine = self.mine.iter().filter(|t| !t.moe && t.host.is_none() && t.kind == q.kind && t.state == State::Running).count();
        Slots::new(q.running, q.cap, mine, q.waiting)
    }

    /// The slots of the machine's heavy queue (ADR 0114): this session's running heavy tasks and its card's running gates are "mine".
    pub fn machine_slots(&self) -> Slots {
        let (held, cap, waiting) = self.heavy;
        let mine = self.mine.iter().filter(|t| t.host.is_none() && t.kind.heavy() && t.state == State::Running).count();
        Slots::new(held, cap, mine, waiting)
    }
}

/// The icon of a task's state (card #855): drawn, never a text glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateIcon {
    /// Running: the app's loader.
    Spinner,
    Clock,
    Check,
    Fail,
    Slash,
}

/// Which icon a state gets: running a spinner, queued a clock, done a check, failed an x, cancelled a slash.
pub const fn state_icon(s: State) -> StateIcon {
    match s {
        State::Running => StateIcon::Spinner,
        State::Queued => StateIcon::Clock,
        State::Done => StateIcon::Check,
        State::Failed => StateIcon::Fail,
        State::Cancelled => StateIcon::Slash,
    }
}

impl StateIcon {
    /// The icon's file; None for the spinner, which is the animated loader.
    pub const fn path(self) -> Option<&'static str> {
        match self {
            Self::Spinner => None,
            Self::Clock => Some(ph!("clock")),
            Self::Check => Some(ph!("check")),
            Self::Fail => Some(ph!("x")),
            Self::Slash => Some(ph!("slash-circle")),
        }
    }

    /// A status colour only where it says something: green done, the error colour failed; the rest is neutral.
    pub fn color(self, p: &Pal) -> Hsla {
        match self {
            Self::Check => p.green,
            Self::Fail => p.red,
            Self::Spinner => p.muted,
            Self::Clock | Self::Slash => p.subtle,
        }
    }
}

/// One slot of a queue, as a square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Square {
    /// In use by this session: the accent.
    Mine,
    /// In use by another session: the accent, faded.
    Others,
    /// Free: an outline.
    Free,
}

/// More slots than this are a number (`7/16`), not a row of squares.
pub const MAX_SQUARES: usize = 12;

/// A queue's slots as the squares show them: `mine + others + free` is the cap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Slots {
    pub mine: usize,
    pub others: usize,
    pub free: usize,
    pub waiting: usize,
}

impl Slots {
    /// From the queue's counts. A count over the cap is cut to it, and "mine" to what is held: the row never grows past the cap.
    pub fn new(held: usize, cap: usize, mine: usize, waiting: usize) -> Self {
        let held = held.min(cap);
        let mine = mine.min(held);
        Self { mine, others: held - mine, free: cap - held, waiting }
    }

    pub const fn cap(&self) -> usize {
        self.mine + self.others + self.free
    }

    pub const fn held(&self) -> usize {
        self.mine + self.others
    }

    /// One square per slot: mine, then the others', then the free ones. None with no cap or with more than [`MAX_SQUARES`].
    pub fn squares(&self) -> Option<Vec<Square>> {
        let cap = self.cap();
        (1..=MAX_SQUARES).contains(&cap).then(|| {
            let mut v = vec![Square::Mine; self.mine];
            v.extend(std::iter::repeat_n(Square::Others, self.others));
            v.extend(std::iter::repeat_n(Square::Free, self.free));
            v
        })
    }
}

/// A kind's name in the UI.
pub fn kind_name(i: &I18n, k: Kind) -> String {
    i.t(&format!("tasks-kind-{}", k.queue()))
}

/// `3 min`, `40 s`, `2 h`.
pub fn ago(i: &I18n, secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        i.ta("tasks-ago-s", &[("n", s.into())])
    } else if s < 3600 {
        i.ta("tasks-ago-min", &[("n", (s / 60).into())])
    } else {
        i.ta("tasks-ago-h", &[("n", (s / 3600).into())])
    }
}

/// Why a task has not started, in short words with the numbers.
pub fn why_line(i: &I18n, w: &Why) -> String {
    match w {
        Why::Behind { queue, place, head, .. } => {
            let kind = Kind::parse(queue).map_or_else(|| queue.clone(), |k| kind_name(i, k));
            // pt-BR says `2º`, English `2nd`: both are passed, each language uses its own.
            let (place, ord) = (place.to_string(), ordinal(*place));
            match head.clone() {
                Some(b) => i.ta("tasks-why-behind-of", &[("queue", kind.into()), ("place", place.into()), ("ord", ord.into()), ("who", b.into())]),
                None => i.ta("tasks-why-behind", &[("queue", kind.into()), ("place", place.into()), ("ord", ord.into())]),
            }
        }
        Why::Full { queue, held, cap } => {
            let kind = if queue == "heavy" { i.t("tasks-machine") } else { Kind::parse(queue).map_or_else(|| queue.clone(), |k| kind_name(i, k)) };
            i.ta("tasks-why-full", &[("queue", kind.into()), ("held", (*held as i64).into()), ("cap", (*cap as i64).into())])
        }
        Why::Cpu { load, .. } => i.ta("tasks-why-cpu", &[("load", format!("{load:.0}").into())]),
        Why::Ram { free, min } => i.ta("tasks-why-ram", &[("free", gb(*free).into()), ("min", gb_short(*min).into())]),
        Why::Disk { free, need } => i.ta("tasks-why-disk", &[("free", gb(*free).into()), ("need", gb(*need).into())]),
        Why::SameCard { .. } => i.t("tasks-why-same-card"),
        Why::GateSlot { .. } => i.t("tasks-why-gate-slot"),
        Why::DiskSerial => i.t("tasks-why-disk-serial"),
        Why::Jobserver => i.t("tasks-why-jobserver"),
        Why::Approval => i.t("tasks-why-approval"),
    }
}

/// `1st`, `2nd`, `11th`.
fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `2` for 2 GB, `1,5` otherwise (the RAM floor reads "2 GB").
fn gb_short(bytes: u64) -> String {
    let s = gb(bytes);
    s.strip_suffix(",0").map_or(s.clone(), str::to_string)
}

/// What a task is doing, in one line: its phase and progress, why it waits, or how long it took. The state itself is the row's icon
/// ([`state_icon`]), not a glyph in the text.
pub fn task_line(i: &I18n, t: &TaskItem) -> String {
    match t.state {
        State::Running => t.progress.as_ref().map_or_else(|| i.t("tasks-run-running"), moe_core::tasks::record::Progress::line),
        State::Queued => t.why.as_ref().map_or_else(|| i.t("tasks-queued"), |w| why_line(i, w)),
        State::Done | State::Failed => duration(t.secs),
        State::Cancelled => i.t("tasks-cancelled"),
    }
}

/// One queue summed up in plain text, for the board's header line: `Build 2/3`, `Test 1 na fila`, `Lint livre`, `Deploy ✓ 3 min`. The
/// composer's item draws [`queue_part`] instead (an icon, no glyph).
pub fn queue_line(i: &I18n, q: &QueueSum) -> String {
    let kind = kind_name(i, q.kind);
    if q.waiting > 0 {
        return i.ta("tasks-queue-waiting", &[("kind", kind.into()), ("n", (q.waiting as i64).into())]);
    }
    if q.running > 0 {
        return i.ta("tasks-queue-running", &[("kind", kind.into()), ("running", (q.running as i64).into()), ("cap", (q.cap as i64).into())]);
    }
    match q.last {
        Some((State::Done, a)) => format!("{kind} ✓ {}", ago(i, a)),
        Some((State::Failed, a)) => format!("{kind} ✗ {}", ago(i, a)),
        _ => i.ta("tasks-queue-free", &[("kind", kind.into())]),
    }
}

/// A piece of the item: an optional state icon, then its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub icon: Option<StateIcon>,
    pub text: String,
}

/// One queue as a piece: like [`queue_line`], with the last run's state as an icon (`Deploy 3 min` under a check).
pub fn queue_part(i: &I18n, q: &QueueSum) -> Part {
    match q.last {
        Some((s @ (State::Done | State::Failed), a)) if q.waiting == 0 && q.running == 0 => Part { icon: Some(state_icon(s)), text: format!("{} {}", kind_name(i, q.kind), ago(i, a)) },
        _ => Part { icon: None, text: queue_line(i, q) },
    }
}

/// The full item (the setting `tasks_full`): the lead task's line, then the other queues
/// (`Building moe-ui… 120/300 · Test 1 na fila`).
pub fn full_parts(i: &I18n, c: &TasksChip) -> Vec<Part> {
    let mut parts = Vec::new();
    let lead = c.lead().filter(|t| !t.state.ended());
    if let Some(t) = lead {
        parts.push(Part { icon: Some(state_icon(t.state)), text: task_line(i, t) });
    }
    for q in &c.queues {
        if lead.is_some_and(|t| t.kind == q.kind && q.waiting == 0) {
            continue;
        }
        parts.push(queue_part(i, q));
    }
    if parts.is_empty()
        && let Some(t) = c.lead()
    {
        parts.push(Part { icon: Some(state_icon(t.state)), text: format!("{} {}", t.label, task_line(i, t)) });
    }
    parts
}

/// The compact item (card #855, the default): a state icon, one name and one short detail, then the slot squares. Nothing in it
/// grows with the number of queues, so it is never cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compact {
    pub icon: Option<StateIcon>,
    /// The queue's name (`Build`).
    pub name: String,
    /// The other machine it runs on: drawn as the remote icon and its name, with no slot of this one.
    pub host: Option<String>,
    /// How long it has run, how long ago it ended, or `3 waiting`.
    pub detail: Option<String>,
    /// The squares of the lead's own queue. Its `waiting` is 0 when the detail already says it.
    pub queue: Option<Slots>,
    /// The squares of the machine's heavy queue, when the lead's kind takes a slot of it.
    pub machine: Option<Slots>,
}

impl Compact {
    /// `Build 1m 12s`: the words of the item, for a test and for whoever reads it aloud.
    pub fn text(&self) -> String {
        self.detail.as_ref().map_or_else(|| self.name.clone(), |d| format!("{} {d}", self.name))
    }
}

/// `3 waiting`.
fn waiting_text(i: &I18n, n: usize) -> String {
    i.ta("tasks-waiting", &[("n", (n as i64).into())])
}

/// The compact item of a chip. With no task of the session it leads with the busiest queue (one with a wait, else one running).
pub fn compact(i: &I18n, c: &TasksChip) -> Option<Compact> {
    let machine = |kind: Kind| (kind.heavy() && c.heavy.1 > 0).then(|| c.machine_slots());
    if let Some(t) = c.lead() {
        let here = t.host.is_none();
        let q = c.queues.iter().find(|q| q.kind == t.kind).filter(|_| !t.moe && here);
        let mut queue = q.map(|q| c.queue_slots(q));
        let detail = match t.state {
            State::Running => Some(duration(t.secs)),
            State::Queued => {
                // The detail says how many wait: the squares do not repeat it.
                let n = queue.as_mut().map_or(0, |s| std::mem::take(&mut s.waiting)).max(1);
                Some(waiting_text(i, n))
            }
            State::Done | State::Failed | State::Cancelled => t.ended_ago.map(|a| ago(i, a)),
        };
        return Some(Compact { icon: Some(state_icon(t.state)), name: kind_name(i, t.kind), host: t.host.clone(), detail, queue, machine: machine(t.kind).filter(|_| here) });
    }
    let Some(q) = c.queues.iter().find(|q| q.waiting > 0).or_else(|| c.queues.iter().find(|q| q.running > 0)).or_else(|| c.queues.first()) else {
        let m = c.remotes.first()?;
        return Some(Compact { icon: Some(remote_icon(m)), name: i.t("tasks-title"), host: Some(m.name.clone()), detail: None, queue: None, machine: None });
    };
    let mut slots = c.queue_slots(q);
    let waiting = std::mem::take(&mut slots.waiting);
    let (icon, detail) = if waiting > 0 { (Some(StateIcon::Clock), Some(waiting_text(i, waiting))) } else { (queue_icon(q), None) };
    Some(Compact { icon, name: kind_name(i, q.kind), host: None, detail, queue: Some(slots), machine: machine(q.kind) })
}

/// A queue's own icon in the list: running, else waiting, else how its last run ended. None for a free queue with no history.
pub fn queue_icon(q: &QueueSum) -> Option<StateIcon> {
    if q.running > 0 {
        Some(StateIcon::Spinner)
    } else if q.waiting > 0 {
        Some(StateIcon::Clock)
    } else {
        q.last.map(|(s, _)| state_icon(s))
    }
}

/// Another machine's icon: something runs there, else it only has runs waiting.
const fn remote_icon(m: &RemoteSum) -> StateIcon {
    if m.running > 0 { StateIcon::Spinner } else { StateIcon::Clock }
}

/// The side of a slot square in the chin, and in the list.
pub(crate) const SQ: f32 = 7.;
const SQ_LIST: f32 = 8.;

fn square(sq: Square, size: f32, p: &Pal) -> gpui::Div {
    let d = div().flex_none().size(z(size)).rounded(z(2.));
    match sq {
        Square::Mine => d.bg(p.acc),
        Square::Others => d.bg(p.acc.opacity(0.4)),
        Square::Free => d.border_1().border_color(p.muted.opacity(0.55)),
    }
}

/// A queue's slots as a row of squares; `2/16` in words when there are too many to draw; nothing with no cap.
fn squares(s: &Slots, size: f32, p: &Pal) -> Option<gpui::Div> {
    match s.squares() {
        Some(v) => Some(h_flex().flex_none().items_center().gap(z(2.)).children(v.into_iter().map(|sq| square(sq, size, p)))),
        None if s.cap() > 0 => Some(div().flex_none().text_color(p.subtle).child(format!("{}/{}", s.held(), s.cap()))),
        None => None,
    }
}

/// A state's icon in a fixed box, so rows line up whether it is the spinner or a drawn icon.
pub(crate) fn state_el(ic: Option<StateIcon>, id: impl Into<gpui::ElementId>, size: f32, p: &Pal) -> gpui::Div {
    let slot = div().flex_none().size(z(size)).flex().items_center().justify_center();
    match ic {
        None => slot,
        Some(ic) => match ic.path() {
            Some(path) => slot.child(icon(path, size, ic.color(p))),
            None => slot.child(crate::spinner::ispinner(id, size, ic.color(p))),
        },
    }
}

/// The squares of the chin, with `+2` after them while tasks wait.
pub(crate) fn chin_squares(s: &Slots, p: &Pal) -> Option<gpui::Div> {
    let row = squares(s, SQ, p)?;
    Some(h_flex().flex_none().items_center().gap(z(SP_1)).child(row).when(s.waiting > 0, |d| d.child(div().flex_none().text_color(p.subtle).child(format!("+{}", s.waiting)))))
}

/// What the chin's button holds: the compact item, or the full line when the setting asks for it. Both end in the slot squares.
pub fn chin_row(c: &TasksChip, i: &I18n, p: &Pal, full: bool) -> gpui::Div {
    let lead = c.lead();
    let failed = lead.is_some_and(|t| t.state == State::Failed);
    let fraction = lead.filter(|t| t.state == State::Running).and_then(|t| t.progress.as_ref()).and_then(moe_core::tasks::record::Progress::fraction);
    let Some(k) = compact(i, c) else { return div() };
    let tone = if failed { p.red } else { p.muted };
    let mut row = h_flex().gap(z(SP_1)).items_center().text_size(z(TXT_SM)).text_color(tone).whitespace_nowrap();
    if full {
        let mut line = h_flex().min_w_0().max_w(z(320.)).overflow_hidden().gap(z(SP_1)).items_center();
        for (n, part) in full_parts(i, c).into_iter().enumerate() {
            if n > 0 {
                line = line.child(div().flex_none().text_color(p.subtle).child("·"));
            }
            if part.icon.is_some() {
                line = line.child(state_el(part.icon, ("composer-tasks-sp", n), IC_XS, p));
            }
            line = line.child(div().flex_none().child(part.text));
        }
        row = row.child(line);
    } else {
        row = row
            .child(state_el(k.icon, "composer-tasks-sp", IC_XS, p))
            .child(div().flex_none().debug_selector(|| "composer-tasks-name".into()).child(k.name.clone()))
            .children(k.host.clone().map(|h| h_flex().flex_none().gap(z(2.)).items_center().child(icon(ph!("globe-simple"), IC_XS, p.muted)).child(h)))
            .children(k.detail.clone().map(|d| div().flex_none().text_color(if failed { p.red } else { p.subtle }).child(d)));
    }
    let (queue, machine) = (k.queue.as_ref().and_then(|s| chin_squares(s, p)), k.machine.as_ref().and_then(|s| chin_squares(s, p)));
    let both = queue.is_some() && machine.is_some();
    row = row
        .children(queue.map(|q| q.pl(z(2.)).debug_selector(|| "composer-tasks-queue-slots".into())))
        // A hairline between the queue's slots and the machine's.
        .when(both, |d| d.child(div().flex_none().w(gpui::px(1.)).h(z(SQ + 2.)).bg(p.line)))
        .children(machine.map(|m| m.debug_selector(|| "composer-tasks-machine-slots".into())));
    v_flex().gap(z(1.)).child(row).children(fraction.map(|f| thin(p, f)))
}

/// What a row's two buttons do: open the run in a terminal tab, cancel it.
#[derive(Clone)]
pub struct RowActions {
    pub open: Rc<dyn Fn(&str, &mut Window, &mut App)>,
    pub cancel: Rc<dyn Fn(&str, &mut App)>,
}

/// One queue's heading in the list: its icon, its name, then its slots and how many wait (or how long ago it last ran).
fn queue_head(c: &TasksChip, kind: Kind, i: &I18n, p: &Pal) -> gpui::Div {
    let q = c.queues.iter().find(|q| q.kind == kind);
    let slots = q.map(|q| c.queue_slots(q));
    let note = q.and_then(|q| {
        if q.waiting > 0 {
            Some(waiting_text(i, q.waiting))
        } else if q.running == 0 {
            q.last.map(|(_, a)| i.ta("tasks-ago", &[("t", ago(i, a).into())]))
        } else {
            None
        }
    });
    h_flex()
        .pt(z(SP_1))
        .gap(z(SP_2))
        .items_center()
        .child(state_el(q.and_then(queue_icon), ("tasks-queue-sp", kind.rank()), IC_SM, p))
        .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(p.text).child(kind_name(i, kind)))
        .children(slots.as_ref().and_then(|s| squares(s, SQ_LIST, p)))
        .children(note.map(|n| div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(n)))
}

/// The longest args a row shows; the row cuts what does not fit before that.
const ARGS_MAX: usize = 60;

/// A run's args as its row shows them, so three runs of one task are not three rows that only say `test`: the first line, cut.
/// None with no args.
pub fn args_detail(t: &TaskItem) -> Option<String> {
    args_line(&t.args)
}

/// [`args_detail`] of args that are not in a [`TaskItem`] (the input of a `run_task` call).
pub fn args_line(args: &str) -> Option<String> {
    let line = args.lines().next().unwrap_or_default().trim();
    if line.is_empty() {
        None
    } else if line.chars().count() > ARGS_MAX {
        Some(format!("{}…", line.chars().take(ARGS_MAX - 1).collect::<String>().trim_end()))
    } else {
        Some(line.to_string())
    }
}

/// A row's time, at its right: how long so far for a live run; how long it took and how long ago it ended for an ended one
/// (`39s · 3 min ago`), so runs with no args still differ.
pub fn row_time(i: &I18n, t: &TaskItem) -> String {
    let since = t.ended_ago.map(|a| i.ta("tasks-ago", &[("t", ago(i, a).into())]));
    match (t.state, since) {
        (State::Running | State::Queued, _) => duration(t.secs),
        (State::Done | State::Failed, Some(s)) => format!("{} · {s}", duration(t.secs)),
        (State::Done | State::Failed, None) => duration(t.secs),
        (State::Cancelled, Some(s)) => s,
        (State::Cancelled, None) => i.t("tasks-cancelled"),
    }
}

/// The session's runs of one queue in the order the list shows them: live first (running, then waiting), then the ended ones,
/// newest first.
pub fn rows_of(c: &TasksChip, kind: Kind) -> Vec<&TaskItem> {
    let mut rows: Vec<&TaskItem> = c.mine.iter().filter(|t| t.host.is_none() && t.kind == kind).collect();
    live_first(&mut rows);
    rows
}

/// The session's runs on one of the user's other machines, in the same order.
pub fn rows_on<'a>(c: &'a TasksChip, host: &str) -> Vec<&'a TaskItem> {
    let mut rows: Vec<&TaskItem> = c.mine.iter().filter(|t| t.runs_on(host)).collect();
    live_first(&mut rows);
    rows
}

fn live_first(rows: &mut [&TaskItem]) {
    rows.sort_by_key(|t| {
        let rank = match t.state {
            State::Running => 0,
            State::Queued => 1,
            State::Done | State::Failed | State::Cancelled => 2,
        };
        (rank, t.ended_ago.unwrap_or(0))
    });
}

/// The machines the list has a section for: the ones with a live run of any session, and the ones this session used recently.
pub fn hosts_of(c: &TasksChip) -> Vec<&str> {
    let mut names: Vec<&str> = c.remotes.iter().map(|m| m.name.as_str()).chain(c.mine.iter().filter_map(|t| t.host.as_deref())).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// One run of the session under its queue: icon, name, its args, its time and the two buttons; a live run says under them what it
/// is doing or why it waits.
fn task_row(t: &TaskItem, i: &I18n, p: &Pal, acts: &RowActions) -> gpui::Div {
    let live = !t.state.ended();
    let fraction = t.progress.as_ref().and_then(moe_core::tasks::record::Progress::fraction).filter(|_| t.state == State::Running);
    let (open, cancel, id1, id2) = (acts.open.clone(), acts.cancel.clone(), t.id.clone(), t.id.clone());
    v_flex()
        .pl(z(SP_2))
        .gap(z(2.))
        .child(
            h_flex()
                .gap(z(SP_2))
                .items_center()
                .child(state_el(Some(state_icon(t.state)), SharedString::from(format!("task-sp-{}", t.id)), IC_SM, p))
                .child(div().flex_none().text_color(p.text).child(t.label.clone()))
                .children(t.slot.map(|n| div().flex_none().text_size(z(TXT_SM)).text_color(p.muted).child(i.ta("tasks-slot", &[("n", (n as i64).into())]))))
                .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.muted).children(args_detail(t)))
                .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(row_time(i, t)))
                .when(!t.moe && t.log.is_some(), |d| {
                    d.child(Button::new(SharedString::from(format!("task-open-{}", t.id))).ghost().xsmall().icon(Icon::empty().path(ph!("terminal-window"))).tooltip(i.t("tasks-open-terminal")).on_click(move |_, window, cx| open(&id1, window, cx)))
                })
                .when(live && !t.moe, |d| d.child(Button::new(SharedString::from(format!("task-cancel-{}", t.id))).ghost().xsmall().icon(Icon::empty().path(ph!("x"))).tooltip(i.t("tasks-cancel")).on_click(move |_, _, cx| cancel(&id2, cx)))),
        )
        // Under the name: the phase and progress, or the reason it has not started.
        .when(live, |d| d.child(div().pl(z(IC_SM + SP_2)).min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.muted).child(task_line(i, t))))
        .children(fraction.map(|f| thin(p, f)))
}

/// The machine's heavy queue, at the bottom of the list: its squares, how many wait, and the live tasks of other sessions.
fn machine_row(c: &TasksChip, i: &I18n, p: &Pal) -> gpui::Div {
    let slots = c.machine_slots();
    h_flex()
        .gap(z(SP_2))
        .items_center()
        .child(div().flex_none().size(z(IC_SM)).flex().items_center().justify_center().child(icon(ph!("laptop"), IC_SM, p.muted)))
        .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.t("tasks-machine-name")))
        .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.subtle).children((c.others > 0).then(|| i.ta("tasks-others", &[("n", (c.others as i64).into())]))))
        .children(squares(&slots, SQ_LIST, p))
        .when(slots.waiting > 0, |d| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(waiting_text(i, slots.waiting))))
}

/// Another machine's heading: the remote icon, its name, the word that says it is remote, and how many of its runs run and wait.
fn remote_head(c: &TasksChip, name: &str, i: &I18n, p: &Pal) -> gpui::Div {
    let (running, cap, waiting) = c.remotes.iter().find(|m| m.name == name).map_or((0, 0, 0), |m| (m.running, m.cap, m.waiting));
    let mut counts = Vec::new();
    if running > 0 {
        let n = if cap > 1 { format!("{running}/{cap}") } else { running.to_string() };
        counts.push(i.ta("tasks-running-n", &[("n", n.into())]));
    }
    if waiting > 0 {
        counts.push(waiting_text(i, waiting));
    }
    h_flex()
        .debug_selector(|| "composer-tasks-remote".into())
        .gap(z(SP_2))
        .items_center()
        .child(div().flex_none().size(z(IC_SM)).flex().items_center().justify_center().child(icon(ph!("globe-simple"), IC_SM, p.muted)))
        .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(p.text).child(name.to_string()))
        .child(div().flex_1().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("tasks-remote")))
        .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(counts.join(" · ")))
}

/// What the three squares mean.
fn legend(i: &I18n, p: &Pal) -> gpui::Div {
    let item = |sq: Square, key: &str| h_flex().flex_none().gap(z(SP_1)).items_center().child(square(sq, SQ, p)).child(i.t(key));
    h_flex()
        .gap(z(SP_3))
        .items_center()
        .text_size(z(TXT_SM))
        .text_color(p.subtle)
        .child(item(Square::Mine, "tasks-legend-mine"))
        .child(item(Square::Others, "tasks-legend-others"))
        .child(item(Square::Free, "tasks-legend-free"))
}

/// The list the item opens: one group per queue (its slots, then the session's runs under it), the machine's row and the legend.
pub fn list_body(c: &TasksChip, i: &I18n, p: &Pal, acts: &RowActions) -> gpui::Div {
    let mut kinds: Vec<Kind> = c.mine.iter().filter(|t| t.host.is_none()).map(|t| t.kind).chain(c.queues.iter().map(|q| q.kind)).collect();
    kinds.sort_by_key(|k| k.rank());
    kinds.dedup();
    let mut list = v_flex()
        .w(z(360.))
        .p(z(SP_3))
        .gap(z(SP_2))
        .rounded(z(RAD_MD))
        .bg(p.card)
        .border_1()
        .border_color(p.border)
        .shadow(p.card_shadow())
        .text_size(z(TXT_MD))
        .debug_selector(|| "composer-tasks-list".into())
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i.t("tasks-title")));
    for kind in kinds {
        list = list.child(queue_head(c, kind, i, p));
        for t in rows_of(c, kind) {
            list = list.child(task_row(t, i, p, acts));
        }
    }
    let section = || v_flex().mt(z(SP_1)).pt(z(SP_2)).gap(z(SP_2)).border_t_1().border_color(p.line);
    list = list.child(section().child(machine_row(c, i, p)).child(legend(i, p)));
    for name in hosts_of(c) {
        list = list.child(section().child(remote_head(c, name, i, p)).children(rows_on(c, name).into_iter().map(|t| task_row(t, i, p, acts))));
    }
    list
}

/// The popover: every queue with its slots and tasks, cancel and "open in terminal"; the machine's row under it.
pub struct TasksList<V: 'static> {
    pub shell: Entity<V>,
}

impl<V: ShellActions + ShellReads> Render for TasksList<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let (s1, s2) = (self.shell.clone(), self.shell.clone());
        let acts = RowActions {
            open: Rc::new(move |id, window, cx| s1.update(cx, |this, cx| this.task_open_terminal(id, window, cx))),
            cancel: Rc::new(move |id, cx| s2.update(cx, |this, cx| this.task_cancel(id, cx))),
        };
        let reader = self.shell.read(cx);
        let chip = reader.tasks_chip().unwrap_or_default();
        list_body(&chip, reader.i18n(), &p, &acts)
    }
}

pub(crate) fn thin(p: &Pal, f: f32) -> gpui::Div {
    div().w_full().h(z(2.)).rounded_full().bg(p.fill).overflow_hidden().child(div().h_full().w(relative(f.clamp(0., 1.))).bg(p.muted))
}

impl Ui {
    /// The item for the chin: `None` when nothing is recent. Compact unless the setting `tasks_full` is on (card #855): the compact one
    /// keeps its width and is never squeezed; the full line may be cut, as before.
    pub fn tasks_chip<V: ShellActions + ShellReads>(&self, shell: &V, entity: &Entity<V>, p: &Pal) -> Option<AnyElement> {
        let chip = shell.tasks_chip().filter(|c| !c.is_empty())?;
        let full = self.tasks_full;
        let trigger = Button::new("composer-tasks").ghost().small().child(chin_row(&chip, shell.i18n(), p, full));
        let list = entity.clone();
        Some(
            div()
                .map(|d| if full { d.flex_shrink(1.).min_w_0() } else { d.flex_none() })
                .debug_selector(|| "composer-tasks".into())
                .child(
                    gpui::component::popover::Popover::new("composer-tasks-popover").anchor(gpui::Anchor::BottomLeft).appearance(false).trigger(trigger).content(move |_, _, cx| {
                        let shell = list.clone();
                        let view = cx.new(|cx| {
                            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
                            TasksList { shell }
                        });
                        crate::motion::leaving(gpui::div().child(view), "composer-tasks-in", crate::motion::Kind::Slide, true, cx)
                    }),
                )
                .into_any_element(),
        )
    }
}

/// The item and its list with fictitious data, for the pictures (card #855): the compact chin, the full one, and the open list.
#[cfg(any(test, feature = "snapshot"))]
pub mod demo {
    use super::*;
    use moe_core::tasks::record::Progress;

    fn item(id: &str, label: &str, kind: Kind, state: State) -> TaskItem {
        TaskItem { id: id.into(), label: label.into(), args: String::new(), kind, state, why: None, progress: None, secs: 72, ended_ago: state.ended().then_some(180), session: Some("proj-a".into()), card: None, host: None, slot: None, moe: false, log: Some("proj-a/build.txt".into()), result: None, errors: vec![] }
    }

    /// A session of proj-a: a build running, a test waiting, a lint that failed, a deploy done and a format cancelled.
    pub fn chip() -> TasksChip {
        let mut build = item("t1", "build", Kind::Build, State::Running);
        build.progress = Some(Progress { phase: "Building".into(), item: Some("proj-a".into()), done: Some(120), total: Some(300) });
        let mut test = item("t2", "test", Kind::Test, State::Queued);
        test.why = Some(Why::Behind { queue: "test".into(), place: 2, head: Some("example.com".into()), head_card: None });
        test.args = "-p proj-a".into();
        // Three runs of the same task: the args (or, with none, the times) tell them apart.
        let mut test_done = item("t6", "test", Kind::Test, State::Done);
        (test_done.args, test_done.secs, test_done.ended_ago) = ("--test composer_live".into(), 39, Some(45));
        let mut test_failed = item("t7", "test", Kind::Test, State::Failed);
        (test_failed.secs, test_failed.ended_ago) = (13, Some(600));
        TasksChip {
            mine: vec![build, test, test_done, test_failed, item("t3", "lint", Kind::Lint, State::Failed), item("t4", "deploy", Kind::Deploy, State::Done), item("t5", "format", Kind::Format, State::Cancelled)],
            queues: vec![
                QueueSum { kind: Kind::Build, running: 2, cap: 3, waiting: 0, last: None },
                QueueSum { kind: Kind::Test, running: 3, cap: 3, waiting: 3, last: None },
                QueueSum { kind: Kind::Lint, running: 0, cap: 4, waiting: 0, last: Some((State::Failed, 180)) },
                QueueSum { kind: Kind::Format, running: 0, cap: 4, waiting: 0, last: Some((State::Cancelled, 180)) },
                QueueSum { kind: Kind::Deploy, running: 0, cap: 1, waiting: 0, last: Some((State::Done, 180)) },
            ],
            others: 5,
            heavy: (4, 5, 3),
            remotes: vec![RemoteSum { name: "box".into(), running: 1, cap: 1, waiting: 1 }],
        }
    }

    /// The chin's item in both modes over the chat's surface, and the list open under them.
    pub struct Demo {
        pub lang: moe_i18n::Lang,
    }

    impl Render for Demo {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = Pal::of(cx);
            let i = I18n::new(self.lang);
            let c = chip();
            let acts = RowActions { open: Rc::new(|_, _, _| {}), cancel: Rc::new(|_, _| {}) };
            let done = TasksChip { mine: c.mine.iter().filter(|t| t.state == State::Done).cloned().collect(), ..c.clone() };
            let chin = |c: &TasksChip, full: bool| h_flex().flex_none().px(z(SP_2)).py(z(SP_1)).child(chin_row(c, &i, &p, full));
            v_flex()
                .size_full()
                .items_start()
                .p(z(SP_3))
                .gap(z(SP_3))
                .bg(p.content)
                .text_color(p.text)
                .child(chin(&c, false))
                .child(chin(&done, false))
                .child(chin(&c, true))
                .child(list_body(&c, &i, &p, &acts))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_core::tasks::record::Progress;

    fn item(id: &str, kind: Kind, state: State) -> TaskItem {
        TaskItem { id: id.into(), label: format!("{}_a", kind.queue()), args: String::new(), kind, state, why: None, progress: None, secs: 72, ended_ago: Some(180), session: Some("k".into()), card: None, host: None, slot: None, moe: false, log: Some("/tmp/x.txt".into()), result: None, errors: vec![] }
    }

    const STATES: [State; 5] = [State::Queued, State::Running, State::Done, State::Failed, State::Cancelled];

    #[test]
    fn both_languages_have_the_words() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = I18n::new(lang);
            for k in [
                "tasks-title",
                "tasks-cancel",
                "tasks-open-terminal",
                "tasks-run-running",
                "tasks-queued",
                "tasks-cancelled",
                "tasks-machine",
                "tasks-machine-name",
                "tasks-remote",
                "tasks-legend-mine",
                "tasks-legend-others",
                "tasks-legend-free",
                "tasks-why-gate-slot",
                "tasks-why-disk-serial",
                "tasks-why-jobserver",
                "tasks-why-approval",
                "set-tasks-full",
                "set-tasks-full-hint",
            ] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
            for k in Kind::ALL {
                assert_ne!(kind_name(&i, k), format!("tasks-kind-{}", k.queue()), "{} names {k:?}", lang.code());
            }
        }
        let (en, pt) = (I18n::new(moe_i18n::Lang::En), I18n::new(moe_i18n::Lang::PtBr));
        assert_eq!((waiting_text(&en, 3), waiting_text(&pt, 3)), ("3 waiting".into(), "3 na fila".into()));
        assert_eq!(en.ta("tasks-ago", &[("t", "3 min".into())]), "3 min ago");
        assert_eq!(pt.ta("tasks-ago", &[("t", "3 min".into())]), "há 3 min");
        assert_eq!(pt.ta("tasks-others", &[("n", 5.into())]), "5 de outras sessões");
    }

    #[test]
    fn the_reasons_read_with_their_numbers() {
        let pt = I18n::new(moe_i18n::Lang::PtBr);
        assert_eq!(why_line(&pt, &Why::Disk { free: 15_676_630_630, need: 19_756_849_561 }), "Waiting for disk… 14,6 / 18,4 GB");
        assert_eq!(why_line(&pt, &Why::Cpu { load: 31.0, max: 15.0 }), "Waiting for CPU… load 31");
        assert_eq!(why_line(&pt, &Why::Ram { free: 1_288_490_189, min: 2 << 30 }), "Waiting for RAM… 1,2 / 2 GB");
        assert_eq!(why_line(&pt, &Why::Behind { queue: "build".into(), place: 2, head: Some("ZED-749".into()), head_card: Some(749) }), "Na fila de Build: 2º (atrás do ZED-749)");
        assert_eq!(why_line(&pt, &Why::SameCard { card: 837 }), "Esperando outra tarefa deste card");
        assert_eq!(why_line(&pt, &Why::GateSlot { running: 2, cap: 2 }), "Waiting for gate slot…");
        assert_eq!(why_line(&pt, &Why::Jobserver), "Waiting for jobserver…");
        let en = I18n::new(moe_i18n::Lang::En);
        assert_eq!(why_line(&en, &Why::Behind { queue: "build".into(), place: 2, head: Some("ZED-749".into()), head_card: Some(749) }), "In the Build queue: 2nd (behind ZED-749)");
    }

    #[test]
    fn every_state_has_its_icon_and_only_running_is_the_spinner() {
        assert_eq!(STATES.map(state_icon), [StateIcon::Clock, StateIcon::Spinner, StateIcon::Check, StateIcon::Fail, StateIcon::Slash]);
        assert_eq!(STATES.map(|s| state_icon(s).path()), [Some("phosphor/clock.svg"), None, Some("phosphor/check.svg"), Some("phosphor/x.svg"), Some("phosphor/slash-circle.svg")]);
        // Every drawn icon is a file of Moe's set.
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        for path in STATES.iter().filter_map(|s| state_icon(*s).path()) {
            assert!(assets.join(path).exists(), "{path} is bundled");
        }
        // Failed is the error colour, done the green; the others stay neutral.
        let p = Pal::new(false);
        assert_eq!(StateIcon::Fail.color(&p), p.red);
        assert_eq!(StateIcon::Check.color(&p), p.green);
        for ic in [StateIcon::Clock, StateIcon::Slash, StateIcon::Spinner] {
            assert!(![p.red, p.green, p.acc].contains(&ic.color(&p)), "{ic:?} is neutral");
        }
    }

    #[test]
    fn a_queue_is_one_square_per_slot_mine_then_others_then_free() {
        use Square::{Free, Mine, Others};
        let s = Slots::new(2, 3, 1, 4);
        assert_eq!(s, Slots { mine: 1, others: 1, free: 1, waiting: 4 });
        assert_eq!(s.squares(), Some(vec![Mine, Others, Free]));
        assert_eq!((s.cap(), s.held()), (3, 2));
        assert_eq!(Slots::new(0, 4, 0, 0).squares(), Some(vec![Free; 4]), "all free");
        assert_eq!(Slots::new(5, 5, 0, 2).squares(), Some(vec![Others; 5]), "full with other sessions");
        // Counts that disagree never draw more squares than the cap, nor more of mine than is held.
        assert_eq!(Slots::new(7, 3, 9, 0).squares(), Some(vec![Mine; 3]));
        assert_eq!(Slots::new(1, 3, 2, 0).squares(), Some(vec![Mine, Free, Free]));
        // No cap: nothing to draw. Too many: a number instead.
        assert_eq!(Slots::new(0, 0, 0, 0).squares(), None);
        assert_eq!(Slots::new(3, MAX_SQUARES, 0, 0).squares().map(|v| v.len()), Some(MAX_SQUARES));
        assert_eq!(Slots::new(3, MAX_SQUARES + 1, 0, 0).squares(), None);
    }

    #[test]
    fn the_chip_tells_its_own_slots_from_the_other_sessions() {
        let c = demo::chip();
        let slots = |k: Kind| c.queue_slots(c.queues.iter().find(|q| q.kind == k).unwrap());
        assert_eq!(slots(Kind::Build), Slots { mine: 1, others: 1, free: 1, waiting: 0 }, "one of the two running builds is this session's");
        assert_eq!(slots(Kind::Test), Slots { mine: 0, others: 3, free: 0, waiting: 3 }, "a waiting test holds no slot");
        assert_eq!(slots(Kind::Deploy), Slots { mine: 0, others: 0, free: 1, waiting: 0 }, "an ended run holds none");
        assert_eq!(c.machine_slots(), Slots { mine: 1, others: 3, free: 1, waiting: 3 }, "the build takes a slot of the machine");
        // A gate of the session's card: a slot of the machine, none of the run_task Test queue.
        let mut gate = item("gate-1", Kind::Test, State::Running);
        gate.moe = true;
        let g = TasksChip { mine: vec![gate], queues: vec![QueueSum { kind: Kind::Test, running: 1, cap: 3, waiting: 0, last: None }], others: 0, heavy: (2, 5, 0), ..TasksChip::default() };
        assert_eq!(g.queue_slots(&g.queues[0]).mine, 0);
        assert_eq!(g.machine_slots(), Slots { mine: 1, others: 1, free: 3, waiting: 0 });
        // Lint is not heavy work: it is not counted on the machine.
        let l = TasksChip { mine: vec![item("t9", Kind::Lint, State::Running)], heavy: (1, 5, 0), ..TasksChip::default() };
        assert_eq!(l.machine_slots().mine, 0);
    }

    #[test]
    fn a_run_on_another_machine_takes_no_slot_here_and_has_its_section_in_every_session() {
        let en = I18n::new(moe_i18n::Lang::En);
        let mut far = item("t1", Kind::Test, State::Running);
        far.host = Some("box".into());
        let queue = QueueSum { kind: Kind::Test, running: 3, cap: 3, waiting: 4, last: None };
        let remotes = vec![RemoteSum { name: "box".into(), running: 1, cap: 1, waiting: 1 }];
        let c = TasksChip { mine: vec![far], queues: vec![queue], others: 0, heavy: (1, 2, 3), remotes: remotes.clone() };
        assert_eq!((c.queue_slots(&c.queues[0]).mine, c.machine_slots().mine), (0, 0));
        assert_eq!(rows_of(&c, Kind::Test), Vec::<&TaskItem>::new(), "it is under its machine, not under this one's queue");
        assert_eq!((hosts_of(&c), rows_on(&c, "box").len()), (vec!["box"], 1));
        let k = compact(&en, &c).unwrap();
        assert_eq!((k.host.as_deref(), k.queue, k.machine), (Some("box"), None, None));
        // A session that runs nothing there sees the machine too, even with no queue of this one in use.
        let other = TasksChip { remotes, ..TasksChip::default() };
        assert!(!other.is_empty());
        assert_eq!((hosts_of(&other), rows_on(&other, "box").len()), (vec!["box"], 0));
        assert_eq!(compact(&en, &other).unwrap().host.as_deref(), Some("box"));
    }

    #[test]
    fn the_compact_item_is_an_icon_a_name_and_one_detail() {
        let (pt, en) = (I18n::new(moe_i18n::Lang::PtBr), I18n::new(moe_i18n::Lang::En));
        let c = demo::chip();
        // Running leads: the queue's name and how long it has run, its queue's squares and the machine's.
        let k = compact(&en, &c).unwrap();
        assert_eq!((k.icon, k.text().as_str()), (Some(StateIcon::Spinner), "Build 1m 12s"));
        assert_eq!(k.queue, Some(Slots { mine: 1, others: 1, free: 1, waiting: 0 }));
        assert_eq!(k.machine, Some(Slots { mine: 1, others: 3, free: 1, waiting: 3 }));
        // Waiting leads when nothing runs: "N waiting" is the detail, and the squares do not say it again.
        let waiting = TasksChip { mine: c.mine.iter().filter(|t| t.state != State::Running).cloned().collect(), ..c.clone() };
        let k = compact(&pt, &waiting).unwrap();
        assert_eq!((k.icon, k.text().as_str()), (Some(StateIcon::Clock), "Test 3 na fila"));
        assert_eq!(k.queue.map(|s| (s.others, s.waiting)), Some((3, 0)));
        // Ended: how long ago. Lint takes no slot of the machine, so only its own squares show.
        for (state, icon) in [(State::Done, StateIcon::Check), (State::Failed, StateIcon::Fail), (State::Cancelled, StateIcon::Slash)] {
            let one = TasksChip { mine: vec![item("t", Kind::Lint, state)], queues: vec![QueueSum { kind: Kind::Lint, running: 0, cap: 4, waiting: 0, last: Some((state, 180)) }], others: 0, heavy: (0, 5, 0), ..TasksChip::default() };
            let k = compact(&en, &one).unwrap();
            assert_eq!((k.icon, k.text().as_str(), k.machine), (Some(icon), "Lint 3 min", None), "{state:?}");
            assert_eq!(k.queue.and_then(|s| s.squares()).map(|v| v.len()), Some(4));
        }
        // A gate of the card has no run_task queue: the machine's squares only.
        let mut gate = item("gate-1", Kind::Test, State::Running);
        gate.moe = true;
        let g = TasksChip { mine: vec![gate], queues: vec![], others: 0, heavy: (2, 5, 0), ..TasksChip::default() };
        let k = compact(&en, &g).unwrap();
        assert_eq!((k.text().as_str(), k.queue, k.machine.map(|s| s.mine)), ("Test 1m 12s", None, Some(1)));
        // No task of this session: the queue with a wait leads.
        let none = TasksChip { mine: vec![], ..c.clone() };
        let k = compact(&en, &none).unwrap();
        assert_eq!((k.icon, k.text().as_str()), (Some(StateIcon::Clock), "Test 3 waiting"));
        assert_eq!(compact(&en, &TasksChip::default()), None);
        // Short whatever the chip holds: at most three words, and never the list of queues.
        for chip in [&c, &waiting, &none, &g] {
            for i in [&pt, &en] {
                let text = compact(i, chip).unwrap().text();
                assert!(text.split(' ').count() <= 4 && text.chars().count() <= 24, "{text}");
                assert!(!text.contains('·'), "{text}");
            }
        }
    }

    #[test]
    fn the_full_item_leads_with_the_running_task_then_sums_up_the_queues() {
        let pt = I18n::new(moe_i18n::Lang::PtBr);
        let mut b = item("t1", Kind::Build, State::Running);
        b.progress = Some(Progress { phase: "Building".into(), item: Some("moe-ui".into()), done: Some(120), total: Some(300) });
        let t = item("t2", Kind::Test, State::Queued);
        let d = item("t3", Kind::Deploy, State::Done);
        let chip = TasksChip {
            mine: vec![b, t, d],
            queues: vec![
                QueueSum { kind: Kind::Build, running: 2, cap: 3, waiting: 0, last: None },
                QueueSum { kind: Kind::Test, running: 0, cap: 3, waiting: 1, last: None },
                QueueSum { kind: Kind::Lint, running: 0, cap: 4, waiting: 0, last: None },
                QueueSum { kind: Kind::Deploy, running: 0, cap: 1, waiting: 0, last: Some((State::Done, 180)) },
            ],
            others: 3,
            heavy: (5, 5, 2),
            ..TasksChip::default()
        };
        let part = |icon, text: &str| Part { icon, text: text.into() };
        assert_eq!(full_parts(&pt, &chip), vec![part(Some(StateIcon::Spinner), "Building moe-ui… 120/300"), part(None, "Test 1 na fila"), part(None, "Lint livre"), part(Some(StateIcon::Check), "Deploy 3 min")]);
        assert_eq!(chip.lead().map(|t| t.id.as_str()), Some("t1"));
        let failed = TasksChip { mine: vec![item("t4", Kind::Test, State::Failed)], queues: vec![], ..TasksChip::default() };
        assert_eq!(full_parts(&pt, &failed), vec![part(Some(StateIcon::Fail), "test_a 1m 12s")]);
        assert!(TasksChip::default().is_empty(), "nothing recent: no item");
        // The board's header keeps its plain-text line (it draws no icons).
        assert_eq!(chip.queues.iter().map(|q| queue_line(&pt, q)).collect::<Vec<_>>(), ["Build 2/3", "Test 1 na fila", "Lint livre", "Deploy ✓ 3 min"]);
    }

    #[test]
    fn no_text_glyph_stands_for_a_state_in_the_item_or_its_list() {
        let glyphs = ['✓', '✗', '✔', '✘', '⏱', '⊘'];
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = I18n::new(lang);
            let c = demo::chip();
            let mut texts: Vec<String> = full_parts(&i, &c).into_iter().map(|p| p.text).collect();
            texts.push(compact(&i, &c).unwrap().text());
            for state in STATES {
                let t = item("t", Kind::Build, state);
                texts.push(task_line(&i, &t));
                texts.push(row_time(&i, &t));
                let one = TasksChip { mine: vec![t], queues: vec![QueueSum { kind: Kind::Build, running: 0, cap: 3, waiting: 0, last: Some((state, 60)) }], ..TasksChip::default() };
                texts.push(compact(&i, &one).unwrap().text());
                texts.extend(full_parts(&i, &one).into_iter().map(|p| p.text));
                texts.push(queue_part(&i, &one.queues[0]).text);
            }
            for t in texts {
                assert!(!t.contains(glyphs), "{t}");
            }
        }
    }

    #[test]
    fn runs_of_one_task_are_told_apart_by_their_args_or_their_times() {
        let en = I18n::new(moe_i18n::Lang::En);
        let c = demo::chip();
        let rows = rows_of(&c, Kind::Test);
        assert!(rows.iter().all(|t| t.label == "test"), "three runs of the same task");
        // Live first, then the ended ones, newest first.
        assert_eq!(rows.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t2", "t6", "t7"]);
        let seen: Vec<(Option<String>, String)> = rows.iter().map(|t| (args_detail(t), row_time(&en, t))).collect();
        assert_eq!(seen, [(Some("-p proj-a".into()), "1m 12s".into()), (Some("--test composer_live".into()), "39s · 45 s ago".into()), (None, "13s · 10 min ago".into())]);
        // The order does not depend on the order the shell gave: running, waiting, then ended by how recent.
        let mut mixed = c.clone();
        mixed.mine.reverse();
        let mut run = mixed.mine.iter().find(|t| t.id == "t2").unwrap().clone();
        (run.id, run.state) = ("t8".into(), State::Running);
        mixed.mine.insert(0, run);
        assert_eq!(rows_of(&mixed, Kind::Test).iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t8", "t2", "t6", "t7"]);
        // Args are one line, cut.
        let mut t = c.mine[0].clone();
        t.args = "  --test a\n--test b ".into();
        assert_eq!(args_detail(&t).as_deref(), Some("--test a"));
        t.args = "x".repeat(200);
        assert_eq!(args_detail(&t).map(|s| s.chars().count()), Some(ARGS_MAX));
        t.args = "  ".into();
        assert_eq!(args_detail(&t), None);
        // A cancelled run with no args: how long ago.
        let mut x = c.mine.iter().find(|t| t.state == State::Cancelled).unwrap().clone();
        assert_eq!(row_time(&en, &x), "3 min ago");
        x.ended_ago = None;
        assert_eq!(row_time(&en, &x), "Cancelled");
    }

    #[test]
    fn a_queue_s_icon_is_what_it_is_doing() {
        let q = |running, waiting, last| QueueSum { kind: Kind::Build, running, cap: 3, waiting, last };
        assert_eq!(queue_icon(&q(1, 2, None)), Some(StateIcon::Spinner));
        assert_eq!(queue_icon(&q(0, 2, Some((State::Done, 5)))), Some(StateIcon::Clock));
        assert_eq!(queue_icon(&q(0, 0, Some((State::Failed, 5)))), Some(StateIcon::Fail));
        assert_eq!(queue_icon(&q(0, 0, None)), None);
    }

    /// The picture of card #855 (fictitious data: proj-a, example.com): the compact item, the full one and the open list draw in both
    /// themes, with the accent of the slot squares and the status colours of the icons on them.
    #[test]
    fn the_item_and_its_list_draw_offscreen_in_both_themes() {
        use crate::snapshot::{Frame, Theme, snapshot};
        let near = |px: &[u8; 4], c: Hsla| {
            let c = gpui::Rgba::from(c);
            let want = [c.r, c.g, c.b].map(|v| (v * 255.).round() as i32);
            want.iter().zip(px).all(|(w, g)| (w - i32::from(*g)).abs() <= 2)
        };
        for (theme, p) in [(Theme::Light, Pal::new(false)), (Theme::Dark, Pal::new(true))] {
            let shot = snapshot(Frame { width: 520, height: 800, scale: 2, theme }, |_, cx| cx.new(|_| demo::Demo { lang: moe_i18n::Lang::En })).expect("offscreen render");
            assert!(shot.distinct_colors(256) > 32, "{theme:?}: text, icons and squares");
            let pixels = shot.rgba.as_chunks::<4>().0;
            let accent = pixels.iter().filter(|px| near(px, p.acc)).count();
            assert!(accent > 400, "{theme:?}: the squares in use are the accent ({accent} px)");
            // The icons are thin strokes, so their pixels are blends with the surface: count by hue, not by the exact token.
            let rgb = |px: &[u8; 4]| (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
            let reddish = pixels.iter().filter(|px| { let (r, g, b) = rgb(px); r > g + 40 && r > b + 40 }).count();
            let greenish = pixels.iter().filter(|px| { let (r, g, b) = rgb(px); g > r + 25 && g > b + 25 }).count();
            assert!(reddish > 40, "{theme:?}: the failed runs' icons are the error colour ({reddish} px)");
            assert!(greenish > 40, "{theme:?}: the done runs' icons are green ({greenish} px)");
        }
    }
}
