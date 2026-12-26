//! What the composer's tasks item reads (card #824): the runs of the session and the machine's queues, already as data. The Host
//! builds it from the run records and its own gates; the UI only draws it (and words the reasons with Fluent).

use serde::{Deserialize, Serialize};

use super::Kind;
use super::record::{Progress, State, Why};

/// One task in the item: a `run_task` run, or a gate or integrate Moe runs itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskItem {
    /// The run's id, or `gate-<n>` for Moe's own tasks.
    pub id: String,
    /// `test_This`, `gate #824`, `integrate #749`.
    pub label: String,
    /// The run's args (card #855), so runs of one task can be told apart; empty for none and for Moe's own tasks.
    #[serde(default)]
    pub args: String,
    pub kind: Kind,
    pub state: State,
    pub why: Option<Why>,
    pub progress: Option<Progress>,
    /// Seconds it has run (or ran).
    pub secs: i64,
    /// Seconds since it ended (ended runs only).
    pub ended_ago: Option<i64>,
    /// The session that asked (its key); None for Moe's own tasks.
    pub session: Option<String>,
    pub card: Option<i64>,
    /// The machine it runs on, by its name in the user's hosts file (card #917); None: this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Its slot on that machine, from 1, when its project has more than one there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    /// A gate or integrate of Moe (no cancel, no terminal).
    pub moe: bool,
    pub log: Option<String>,
    /// The log's result line of an ended run (`2212 passed, 20 skipped`) and the first error lines of a failed one (card #856).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

impl TaskItem {
    /// Whether it runs (or waits to run) on the user's machine `name`.
    pub fn runs_on(&self, name: &str) -> bool {
        self.host.as_deref() == Some(name)
    }

    /// How far it is, in hundredths, when it says so.
    pub fn percent(&self) -> Option<u8> {
        self.progress.as_ref()?.fraction().map(|f| (f.clamp(0.0, 1.0) * 100.0) as u8)
    }
}

/// A task as the list of the machines says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnMachine {
    pub label: String,
    pub card: Option<i64>,
    /// The session that asked (its key).
    pub session: Option<String>,
    pub waits: bool,
    /// What it waits for ([`crate::machines::task_wait`]).
    pub wait: Option<&'static str>,
    /// Seconds it has run, and how far it is in hundredths when it says so; `None` while it waits.
    pub secs: Option<i64>,
    pub percent: Option<u8>,
}

/// One queue as the item sums it up: `Build 2/3`, `Test 1 waiting`, `Deploy ✓ 3 min`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueSum {
    pub kind: Kind,
    pub running: usize,
    pub cap: usize,
    pub waiting: usize,
    /// The last run that ended: its state and how long ago (seconds).
    pub last: Option<(State, i64)>,
}

/// What one of the user's other machines is doing (card #1030): every session's live runs there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSum {
    /// Its name in the user's hosts file.
    pub name: String,
    pub running: usize,
    /// The slots there of the projects with a live run (each project has its own, ADR 0124).
    #[serde(default)]
    pub cap: usize,
    pub waiting: usize,
}

/// Everything the item shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasksView {
    pub items: Vec<TaskItem>,
    pub queues: Vec<QueueSum>,
    /// The machine-wide heavy queue: slots held of the cap, and tasks waiting (every project's).
    pub heavy: (usize, usize, usize),
    /// The other machines with a live run, by name.
    #[serde(default)]
    pub remotes: Vec<RemoteSum>,
}

/// The tasks as one session sees them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionTasks {
    /// The session's runs and its card's gates: the running ones first, then the waiting, then the ended ones, newest first.
    pub mine: Vec<TaskItem>,
    /// Live tasks of other sessions and projects on this machine.
    pub others: usize,
    pub queues: Vec<QueueSum>,
    pub heavy: (usize, usize, usize),
    pub remotes: Vec<RemoteSum>,
}

impl TasksView {
    /// [`Self::for_session`] in the order it is shown, with the machine's queues.
    pub fn of_session(self, key: &str, card: Option<i64>) -> SessionTasks {
        let (mine, others) = self.for_session(Some(key), card);
        let mut mine: Vec<TaskItem> = mine.into_iter().cloned().collect();
        mine.sort_by_key(|t| (match t.state {
            State::Running => 0,
            State::Queued => 1,
            _ => 2,
        }, t.ended_ago.unwrap_or(0)));
        SessionTasks { mine, others, queues: self.queues, heavy: self.heavy, remotes: self.remotes }
    }

    /// The items of one session (its runs), then Moe's own tasks of its card, for the item; the rest of this machine is a count. A run
    /// nobody's session or card asked for (Autopilot's rebuild, ADR 0150) is in every item, so anyone can follow and cancel it.
    pub fn for_session(&self, key: Option<&str>, card: Option<i64>) -> (Vec<&TaskItem>, usize) {
        let mine: Vec<&TaskItem> = self.items.iter().filter(|i| (key.is_some() && i.session.as_deref() == key) || (i.moe && card.is_some() && i.card == card) || (!i.moe && i.session.is_none() && i.card.is_none())).collect();
        let others = self.items.iter().filter(|i| !i.state.ended() && i.host.is_none() && !mine.iter().any(|m| m.id == i.id)).count();
        (mine, others)
    }

    /// What runs on the user's machine `name` now, and then what waits for it.
    pub fn on_machine(&self, name: &str) -> Vec<OnMachine> {
        self.on_host(Some(name))
    }

    /// The same, of this computer with `None`.
    pub fn on_host(&self, host: Option<&str>) -> Vec<OnMachine> {
        let name = host.unwrap_or_default();
        let of = |state| self.items.iter().filter(move |t| t.state == state && t.host.as_deref() == host);
        let all = of(State::Running).chain(of(State::Queued));
        // The label ends in the machine's name, which whoever shows this says already.
        let short = |label: &str| label.strip_suffix(name).and_then(|l| l.strip_suffix(" · ")).unwrap_or(label).to_string();
        let one = |t: &TaskItem| {
            let waits = t.state == State::Queued;
            OnMachine { label: short(&t.label), card: t.card, session: t.session.clone(), waits, wait: waits.then(|| crate::machines::task_wait(t.why.as_ref())), secs: (!waits).then_some(t.secs), percent: (!waits).then(|| t.percent()).flatten() }
        };
        all.map(one).collect()
    }

    /// Whether anything is worth showing (else the item is not drawn).
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
