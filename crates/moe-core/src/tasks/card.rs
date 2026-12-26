//! A run of `run_task` as the conversation shows it (card #856): found by the run's id in the tool's reply, read from the Host's tasks view
//! while it is there, else from the note that told its end. Only data and words; moved from `moe-ui` by MOE-1102 for the two interfaces.

use moe_i18n::I18n;

use super::Kind;
use super::record::{Note, State, Why, duration, gb};
use super::view::{QueueSum, SessionTasks, TaskItem};
use crate::Tool;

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

impl StateIcon {
    /// The icon's file; None for the spinner, which is the animated loader.
    pub const fn path(self) -> Option<&'static str> {
        match self {
            Self::Spinner => None,
            Self::Clock => Some(crate::ph!("clock")),
            Self::Check => Some(crate::ph!("check")),
            Self::Fail => Some(crate::ph!("x")),
            Self::Slash => Some(crate::ph!("slash-circle")),
        }
    }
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
        Self {
            mine,
            others: held - mine,
            free: cap - held,
            waiting,
        }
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

/// Why a task has not started, in short words with the numbers.
pub fn why_line(i: &I18n, w: &Why) -> String {
    match w {
        Why::Behind {
            queue, place, head, ..
        } => {
            let kind = Kind::parse(queue).map_or_else(|| queue.clone(), |k| kind_name(i, k));
            // pt-BR says `2º`, English `2nd`: both are passed, each language uses its own.
            let (place, ord) = (place.to_string(), ordinal(*place));
            match head.clone() {
                Some(b) => i.ta(
                    "tasks-why-behind-of",
                    &[
                        ("queue", kind.into()),
                        ("place", place.into()),
                        ("ord", ord.into()),
                        ("who", b.into()),
                    ],
                ),
                None => i.ta(
                    "tasks-why-behind",
                    &[
                        ("queue", kind.into()),
                        ("place", place.into()),
                        ("ord", ord.into()),
                    ],
                ),
            }
        }
        Why::Full { queue, held, cap } => {
            let kind = if queue == "heavy" {
                i.t("tasks-machine")
            } else {
                Kind::parse(queue).map_or_else(|| queue.clone(), |k| kind_name(i, k))
            };
            i.ta(
                "tasks-why-full",
                &[
                    ("queue", kind.into()),
                    ("held", (*held as i64).into()),
                    ("cap", (*cap as i64).into()),
                ],
            )
        }
        Why::Cpu { load, .. } => i.ta("tasks-why-cpu", &[("load", format!("{load:.0}").into())]),
        Why::Ram { free, min } => i.ta(
            "tasks-why-ram",
            &[("free", gb(*free).into()), ("min", gb_short(*min).into())],
        ),
        Why::Disk { free, need } => i.ta(
            "tasks-why-disk",
            &[("free", gb(*free).into()), ("need", gb(*need).into())],
        ),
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
        Some(format!(
            "{}…",
            line.chars()
                .take(ARGS_MAX - 1)
                .collect::<String>()
                .trim_end()
        ))
    } else {
        Some(line.to_string())
    }
}

/// The run a `run_task` call started, as the call itself tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub name: String,
    pub args: String,
}

/// The run of a tool call: Moe's `run_task` whose reply accepted a run (`run_task <id> `name` accepted`). None for any other call, and
/// for a `run_task` that listed, cancelled or was refused.
pub fn run_of(t: &Tool) -> Option<Run> {
    if t.server.as_deref() != Some("moe") || t.name.as_deref() != Some(crate::moe_cards::RUN_TASK) {
        return None;
    }
    let (id, name) = crate::tasks::record::accepted(&t.output)?;
    let args = t
        .input
        .as_ref()
        .and_then(|i| i.value()["args"].as_str())
        .unwrap_or_default();
    Some(Run {
        id: id.to_string(),
        name: name.to_string(),
        args: args.to_string(),
    })
}

/// At most this many error lines in the card; the rest is a count.
pub const ERR_LINES: usize = 4;

/// What the card says under its header.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// `Building proj-a` and `120/300`; the bar is filled to `fraction`, or moves on its own with no total.
    Running {
        phase: String,
        count: Option<String>,
        fraction: Option<f32>,
    },
    /// Why it waits, with the slots of its queue and of the machine where it takes one.
    Queued {
        why: String,
        queue: Option<Slots>,
        machine: Option<Slots>,
    },
    /// The log's result line (`2212 passed, 20 skipped`), when it has one.
    Done {
        result: Option<String>,
    },
    /// The first error lines, and how many more there are.
    Failed {
        errors: Vec<String>,
        more: usize,
    },
    Cancelled,
}

/// The card of one run.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskCard {
    pub id: String,
    pub icon: StateIcon,
    pub name: String,
    /// The args cut to one line.
    pub args: Option<String>,
    /// How long it has run or waited, or how long it took.
    pub time: Option<String>,
    pub body: Body,
    /// "Open in terminal" (the run is still in the Host's list) and "Cancel" (it is live).
    pub terminal: bool,
    pub cancel: bool,
}

fn failed(errors: &[String]) -> Body {
    let lines: Vec<String> = errors
        .iter()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.trim().is_empty())
        .collect();
    let more = lines.len().saturating_sub(ERR_LINES);
    Body::Failed {
        errors: lines.into_iter().take(ERR_LINES).collect(),
        more,
    }
}

/// What the tools say of a run in English, in the person's language: the step it is on and its count at the end. A word it does not know stays.
pub fn in_words(i: &I18n, said: &str) -> String {
    if i.lang != moe_i18n::Lang::PtBr {
        return said.to_string();
    }
    let one = |w: &str| {
        let bare = w.trim_end_matches([',', '.', ';']);
        let own = match bare {
            "passed" => "passaram",
            "failed" => "falharam",
            "skipped" => "pulados",
            "ignored" => "ignorados",
            "slow" => "lentos",
            "Testing" => "Testando",
            "Building" | "Compiling" => "Compilando",
            "Checking" => "Conferindo",
            "Linting" => "Revisando",
            "Formatting" => "Formatando",
            "Bundling" => "Montando",
            "Deploying" => "Publicando",
            "Migrating" => "Migrando",
            "Benchmarking" => "Medindo",
            "Running" => "Rodando",
            _ => return w.to_string(),
        };
        format!("{own}{}", &w[bare.len()..])
    };
    said.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

/// The card of a run the Host's view has: live, or ended in the last minutes.
pub fn from_item(i: &I18n, t: &TaskItem, c: &SessionTasks) -> TaskCard {
    let body = match t.state {
        State::Running => match &t.progress {
            Some(p) => Body::Running {
                phase: p
                    .item
                    .as_ref()
                    .map_or_else(|| p.phase.clone(), |item| format!("{} {item}", p.phase)),
                count: match (p.done, p.total) {
                    (Some(d), Some(t)) => Some(format!("{d}/{t}")),
                    (Some(d), None) => Some(d.to_string()),
                    _ => None,
                },
                fraction: p.fraction(),
            },
            None => Body::Running {
                phase: i.t("tasks-run-running"),
                count: None,
                fraction: None,
            },
        },
        State::Queued => Body::Queued {
            why: t
                .why
                .as_ref()
                .map_or_else(|| i.t("tasks-queued"), |w| why_line(i, w)),
            queue: c
                .queues
                .iter()
                .find(|q| q.kind == t.kind)
                .filter(|_| !t.moe && t.host.is_none())
                .map(|q| c.queue_slots(q)),
            machine: (t.host.is_none() && t.kind.heavy() && c.heavy.1 > 0)
                .then(|| c.machine_slots()),
        },
        State::Done => Body::Done {
            result: t.result.clone(),
        },
        State::Failed => failed(&t.errors),
        State::Cancelled => Body::Cancelled,
    };
    TaskCard {
        id: t.id.clone(),
        icon: state_icon(t.state),
        name: t.label.clone(),
        args: args_detail(t),
        time: Some(duration(t.secs)),
        body,
        terminal: !t.moe && t.log.is_some(),
        cancel: !t.moe && !t.state.ended(),
    }
}

/// The card of a run the view no longer has, from the note that told its end. None for a note that is not an end.
pub fn from_note(run: &Run, n: &Note) -> Option<TaskCard> {
    let body = match n.state {
        State::Done => Body::Done {
            result: n.result.clone(),
        },
        State::Failed => failed(&n.errors),
        State::Cancelled => Body::Cancelled,
        State::Queued | State::Running => return None,
    };
    Some(TaskCard {
        id: run.id.clone(),
        icon: state_icon(n.state),
        name: run.name.clone(),
        args: args_line(&run.args),
        time: n.time.clone(),
        body,
        terminal: false,
        cancel: false,
    })
}

/// The card of a run: from the tasks view while it is there, else from its end note. None: neither knows the run, and the generic
/// row is drawn.
pub fn card_for(
    i: &I18n,
    run: &Run,
    chip: Option<&SessionTasks>,
    end: impl FnOnce() -> Option<Note>,
) -> Option<TaskCard> {
    let live = chip.and_then(|c| {
        c.mine
            .iter()
            .find(|t| !t.moe && t.id == run.id)
            .map(|t| from_item(i, t, c))
    });
    live.or_else(|| end().and_then(|n| from_note(run, &n)))
}

/// A note's line: the run's state icon and `nextest finished in 3m 31s`. That it started is something that happened, whatever became of it: a
/// spinner there would turn for ever.
pub fn note_line(i: &I18n, n: &Note) -> (StateIcon, String) {
    let time = n.time.clone().unwrap_or_default();
    let key = match n.state {
        State::Queued | State::Running => "task-note-started",
        State::Done => "task-note-done",
        State::Failed => "task-note-failed",
        State::Cancelled => "task-note-cancelled",
    };
    let icon = if matches!(n.state, State::Running) {
        StateIcon::Clock
    } else {
        state_icon(n.state)
    };
    (
        icon,
        i.ta(
            key,
            &[("name", n.name.clone().into()), ("time", time.into())],
        ),
    )
}

impl SessionTasks {
    /// Nothing recent: the item is not drawn.
    pub fn is_empty(&self) -> bool {
        self.mine.is_empty() && self.queues.is_empty() && self.remotes.is_empty()
    }

    /// The task the item leads with: the first running one, else the first waiting, else the last that ended.
    pub fn lead(&self) -> Option<&TaskItem> {
        self.mine
            .iter()
            .find(|t| t.state == State::Running)
            .or_else(|| self.mine.iter().find(|t| t.state == State::Queued))
            .or_else(|| {
                self.mine
                    .iter()
                    .filter(|t| t.state.ended())
                    .min_by_key(|t| t.ended_ago)
            })
    }

    /// The slots of one `run_task` queue: this session's running runs of that kind are "mine" (Moe's own gates hold no slot of it).
    pub fn queue_slots(&self, q: &QueueSum) -> Slots {
        let mine = self
            .mine
            .iter()
            .filter(|t| !t.moe && t.host.is_none() && t.kind == q.kind && t.state == State::Running)
            .count();
        Slots::new(q.running, q.cap, mine, q.waiting)
    }

    /// The slots of the machine's heavy queue (ADR 0114): this session's running heavy tasks and its card's running gates are "mine".
    pub fn machine_slots(&self) -> Slots {
        let (held, cap, waiting) = self.heavy;
        let mine = self
            .mine
            .iter()
            .filter(|t| t.host.is_none() && t.kind.heavy() && t.state == State::Running)
            .count();
        Slots::new(held, cap, mine, waiting)
    }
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

/// What a task is doing, in one line: its phase and progress, why it waits, or how long it took. The state itself is the row's icon
/// ([`state_icon`]), not a glyph in the text.
pub fn task_line(i: &I18n, t: &TaskItem) -> String {
    match t.state {
        State::Running => t
            .progress
            .as_ref()
            .map_or_else(|| i.t("tasks-run-running"), super::record::Progress::line),
        State::Queued => t
            .why
            .as_ref()
            .map_or_else(|| i.t("tasks-queued"), |w| why_line(i, w)),
        State::Done | State::Failed => duration(t.secs),
        State::Cancelled => i.t("tasks-cancelled"),
    }
}

/// One queue summed up in plain text, for the board's header line: `Build 2/3`, `Test 1 na fila`, `Lint livre`, `Deploy ✓ 3 min`. The
/// composer's item draws [`queue_part`] instead (an icon, no glyph).
pub fn queue_line(i: &I18n, q: &QueueSum) -> String {
    let kind = kind_name(i, q.kind);
    if q.waiting > 0 {
        return i.ta(
            "tasks-queue-waiting",
            &[("kind", kind.into()), ("n", (q.waiting as i64).into())],
        );
    }
    if q.running > 0 {
        return i.ta(
            "tasks-queue-running",
            &[
                ("kind", kind.into()),
                ("running", (q.running as i64).into()),
                ("cap", (q.cap as i64).into()),
            ],
        );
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
        Some((s @ (State::Done | State::Failed), a)) if q.waiting == 0 && q.running == 0 => Part {
            icon: Some(state_icon(s)),
            text: format!("{} {}", kind_name(i, q.kind), ago(i, a)),
        },
        _ => Part {
            icon: None,
            text: queue_line(i, q),
        },
    }
}

/// The full item (the setting `tasks_full`): the lead task's line, then the other queues
/// (`Building moe-ui… 120/300 · Test 1 na fila`).
pub fn full_parts(i: &I18n, c: &SessionTasks) -> Vec<Part> {
    let mut parts = Vec::new();
    let lead = c.lead().filter(|t| !t.state.ended());
    if let Some(t) = lead {
        parts.push(Part {
            icon: Some(state_icon(t.state)),
            text: task_line(i, t),
        });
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
        parts.push(Part {
            icon: Some(state_icon(t.state)),
            text: format!("{} {}", t.label, task_line(i, t)),
        });
    }
    parts
}
