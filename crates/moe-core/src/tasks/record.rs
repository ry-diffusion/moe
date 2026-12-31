//! A run of a task as data (card #824): written by the runner process to `<id>.json`, read by the Host (state messages, the
//! composer's item, `status.txt`) and by the UI. The reason a task waits is typed here, from the queues' admission; nobody parses a
//! log line to know it.

use serde::{Deserialize, Serialize};

use super::Kind;

/// Where a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// In its queue (see [`Record::why`]).
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub const fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }

    pub const fn word(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Why a task (a run, a gate, an integrate) has not started, with the numbers the admission saw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Why {
    /// Others are ahead in the queue `queue`: this one is `place` (1 is the head); `head` is who goes first.
    Behind { queue: String, place: usize, head: Option<String>, head_card: Option<i64> },
    /// Every slot of `queue` is taken.
    Full { queue: String, held: usize, cap: usize },
    /// The machine's one-minute load is over `max`.
    Cpu { load: f64, max: f64 },
    /// Available RAM `free` is under `min` (bytes).
    Ram { free: u64, min: u64 },
    /// Free disk `free` is under `need` (bytes).
    Disk { free: u64, need: u64 },
    /// Another task of the same card runs in this queue; this one waits for it without a slot (card #837).
    SameCard { card: i64 },
    /// Moe's gate slots are taken.
    GateSlot { running: usize, cap: usize },
    /// Another gate runs and the disk only holds one.
    DiskSerial,
    /// The jobserver has no token.
    Jobserver,
    /// The user must approve it (a deploy).
    Approval,
}

/// The progress of a running task: what it does and how far, when it is known.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// `Building`, `Testing`, `Clippy`, `Checking`, `Deploying`, `Running`...
    pub phase: String,
    /// The crate or file being worked on (`moe-ui`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

impl Progress {
    /// `Building moe-ui… 120/300`, `Testing… 1840/2086`, `Deploying…`.
    pub fn line(&self) -> String {
        let item = self.item.as_ref().map_or_else(String::new, |i| format!(" {i}"));
        match (self.done, self.total) {
            (Some(d), Some(t)) => format!("{}{item}… {d}/{t}", self.phase),
            (Some(d), None) => format!("{}{item}… {d}", self.phase),
            _ => format!("{}{item}…", self.phase),
        }
    }

    /// 0.0..=1.0 when both numbers are known.
    pub fn fraction(&self) -> Option<f32> {
        match (self.done, self.total) {
            (Some(d), Some(t)) if t > 0 => Some((d as f32 / t as f32).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

/// One run of `run_task`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// The queue's directory name (`build`, `deploy-<project>`...).
    pub queue: String,
    pub cmd: String,
    /// What the caller put in the task's `${args}` (one line; empty for none, and in records of before card #855).
    #[serde(default)]
    pub args: String,
    pub cwd: String,
    /// The project root the task belongs to.
    pub project: String,
    /// The Moe session that asked (its stable key), if any.
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub card: Option<i64>,
    /// The full log (`<id>-<name>.txt`) and the summary beside it.
    pub log: String,
    pub summary: String,
    pub state: State,
    #[serde(default)]
    pub why: Option<Why>,
    #[serde(default)]
    pub progress: Option<Progress>,
    /// Seconds since the epoch.
    pub created: i64,
    #[serde(default)]
    pub started: Option<i64>,
    #[serde(default)]
    pub ended: Option<i64>,
    #[serde(default)]
    pub exit: Option<i32>,
    /// The first error lines (failed runs).
    #[serde(default)]
    pub errors: Vec<String>,
    /// The log's own result line (`2212 passed, 20 skipped`), when it has one (card #856); absent in records of before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The runner process (so a restarted Moe can tell a live run from one that died).
    #[serde(default)]
    pub pid: Option<u32>,
    /// The machine the task asked for (ADR 0124), by its name in the user's hosts file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Where `ssh` reaches it. None with a `host`: the user has not listed that name, so the run is here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The slot it took on that machine, from 1 (ADR 0124's amendment); None before it starts and for a run here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    /// What comes back from the other machine after it ended well (ADR 0150).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
    /// The run of the task it `needs`, resolved when this one was asked for (the runner reads neither tasks.toml nor the settings):
    /// this run's runner runs it first. It has a record of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed: Option<Box<Record>>,
}

impl Record {
    /// The other machine it runs on, if any.
    pub fn remote(&self) -> Option<&str> {
        self.target.as_ref().and(self.host.as_deref())
    }

    /// Seconds it ran (or has run until `now`).
    pub fn secs(&self, now: i64) -> i64 {
        let from = self.started.unwrap_or(self.created);
        (self.ended.unwrap_or(now) - from).max(0)
    }
}

/// `1m 12s`, `40s`, `2h 3m`.
pub fn duration(secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    }
}

/// Bytes as `14,6` GB with a decimal comma (the UI's `Waiting for disk… 14,6 / 18,4 GB`).
pub fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1u64 << 30) as f64).replace('.', ",")
}

/// The reason in English, for the model and `status.txt` (the UI words it with Fluent from the same data).
pub fn why_text(w: &Why) -> String {
    match w {
        Why::Behind { queue, place, head, .. } => {
            let who = head.as_ref().map_or_else(String::new, |h| format!(" (behind {h})"));
            format!("In the {queue} queue: {}{who}", ordinal(*place))
        }
        Why::Full { queue, held, cap } => format!("Waiting for a {queue} slot… {held}/{cap} busy"),
        Why::Cpu { load, .. } => format!("Waiting for CPU… load {load:.0}"),
        Why::Ram { free, min } => format!("Waiting for RAM… {} / {} GB", gb(*free), gb(*min)),
        Why::Disk { free, need } => format!("Waiting for disk… {} / {} GB", gb(*free), gb(*need)),
        Why::SameCard { .. } => "Waiting for another task of this card".into(),
        Why::GateSlot { running, cap } => format!("Waiting for gate slot… {running}/{cap}"),
        Why::DiskSerial => "Waiting for another gate (disk)…".into(),
        Why::Jobserver => "Waiting for jobserver…".into(),
        Why::Approval => "Waiting for the user's approval…".into(),
    }
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

// ---- the messages the model gets -------------------------------------------------------------------------------------------

/// The reply of `run_task`: the id, where it waits and the paths (the model is told not to poll).
pub fn queued_message(r: &Record) -> String {
    let wait = r.why.as_ref().map_or_else(|| format!("queued in {}", r.kind.queue()), why_text);
    format!(
        "run_task {id} `{name}` accepted{on}: {wait}.\ncmd: {cmd}\nlog: {log}\nsummary: {summary}\nMoe sends you a short message when it starts and when it ends (with the first error lines). Do not poll; end your turn if you have nothing else to do.",
        id = r.id,
        name = r.name,
        cmd = r.cmd,
        log = r.log,
        summary = r.summary,
        on = r.remote().map_or_else(String::new, |h| format!(" on {h}")),
    )
}

/// Where a run of before is, in the words of [`queued_message`]: the call is drawn as the run too.
pub fn found_message(r: &Record) -> String {
    format!("run_task {} `{}` accepted before: {}.\nlog: {}\nsummary: {}", r.id, r.name, r.state.word(), r.log, r.summary)
}

/// The short message for a change of state (None: nothing worth saying, e.g. still queued).
pub fn state_message(r: &Record, now: i64) -> Option<String> {
    let head = format!("[moe] task {} `{}`", r.id, r.name);
    Some(match r.state {
        State::Queued => return None,
        State::Running => format!("{head} started (`{}`). log: {}", r.cmd, r.log),
        State::Done => {
            let result = r.result.as_ref().map_or_else(String::new, |x| format!(" ({x})"));
            format!("{head} finished OK in {}{result}. summary: {} · log: {}", duration(r.secs(now)), r.summary, r.log)
        }
        State::Failed => {
            let exit = r.exit.map_or_else(|| "no exit code".to_string(), |c| format!("exit {c}"));
            let errors = if r.errors.is_empty() { String::new() } else { format!("\n{}", r.errors.join("\n")) };
            format!("{head} FAILED ({exit}) in {}.{errors}\nsummary: {}\nfull log: {}", duration(r.secs(now)), r.summary, r.log)
        }
        State::Cancelled => format!("{head} was cancelled after {}. log: {}", duration(r.secs(now)), r.log),
    })
}

/// The id and the name of the run a `run_task` reply accepted (`run_task <id> `name` accepted: …`, see [`queued_message`]). None for
/// any other reply (a refusal, `list`, `cancel`).
pub fn accepted(reply: &str) -> Option<(&str, &str)> {
    let rest = &reply[reply.find("run_task ")? + "run_task ".len()..];
    let (id, rest) = rest.split_once(" `")?;
    let (name, rest) = rest.split_once('`')?;
    (!id.is_empty() && !id.contains(char::is_whitespace) && !name.is_empty() && rest.starts_with(" accepted")).then_some((id, name))
}

/// One [`state_message`] read back (card #856): the chat draws it as a short line, and the run's card reads its end from it once the
/// run has left the Host's view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub name: String,
    /// `Running` for "started".
    pub state: State,
    /// How long it took, as the message says it (`1m 12s`); None for "started".
    pub time: Option<String>,
    /// The log's result line of a run that ended well (`2212 passed, 20 skipped`).
    pub result: Option<String>,
    /// The first error lines of a failed run.
    pub errors: Vec<String>,
}

/// Reads one [`state_message`]. None for any other text.
pub fn note(text: &str) -> Option<Note> {
    let rest = text.strip_prefix("[moe] task ")?;
    let (id, rest) = rest.split_once(" `")?;
    let (name, rest) = rest.split_once("` ")?;
    let (first, tail) = rest.split_once('\n').unwrap_or((rest, ""));
    let mut n = Note { id: id.to_string(), name: name.to_string(), state: State::Running, time: None, result: None, errors: vec![] };
    // `1m 12s` ends at the first full stop, or at the ` (` of a result.
    let time = |s: &str| Some(s[..s.find(['.', '('])?].trim().to_string()).filter(|t| !t.is_empty());
    if let Some(r) = first.strip_prefix("finished OK in ") {
        (n.state, n.time) = (State::Done, time(r));
        n.result = r.split_once(" (").and_then(|(_, x)| x.split_once("). summary: ")).map(|(x, _)| x.to_string());
    } else if let Some(r) = first.strip_prefix("FAILED (") {
        (n.state, n.time) = (State::Failed, r.split_once(") in ").and_then(|(_, t)| time(t)));
        n.errors = tail.lines().take_while(|l| !l.starts_with("summary: ")).map(str::to_string).collect();
    } else if let Some(r) = first.strip_prefix("was cancelled after ") {
        (n.state, n.time) = (State::Cancelled, time(r));
    } else if !first.starts_with("started") {
        return None;
    }
    Some(n)
}

/// The pieces of one transcript row, each read as a [`state_message`]: notes that waited together are one text joined by a line
/// break. A piece that is something else (a card that moved) is None.
pub fn each_note(text: &str) -> impl Iterator<Item = Option<Note>> + '_ {
    text.split("\n[moe] ").enumerate().map(|(n, seg)| if n == 0 { note(seg) } else { note(&format!("[moe] {seg}")) })
}

/// The notes of a row whose every piece is a [`state_message`]; None for any other row.
pub fn notes(text: &str) -> Option<Vec<Note>> {
    each_note(text).collect()
}

/// The `.summary.txt` of an ended run: state, duration, exit code and the first error lines.
pub fn summary_text(r: &Record, now: i64) -> String {
    let mut s = format!(
        "task: {} ({})\nqueue: {}\ncmd: {}\ncwd: {}\nstate: {}\nduration: {}\nexit: {}\nlog: {}\n",
        r.name,
        r.id,
        r.kind.queue(),
        r.cmd,
        r.cwd,
        r.state.word(),
        duration(r.secs(now)),
        r.exit.map_or_else(|| "-".to_string(), |c| c.to_string()),
        r.log
    );
    if !r.errors.is_empty() {
        s.push_str("\nerrors:\n");
        for e in &r.errors {
            s.push_str(e);
            s.push('\n');
        }
    }
    s
}
