//! The task manager (`moe-ui`, `taskmgr.rs`): how its lines are put in order, which are open and what is asked before one of them ends.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use moe_core::resources::HOT_CPU;
use moe_kit::beside::Column;
use moe_proto::{MachineUse, OwnerKind, OwnerUse, ProcessUse, WorktreeInfo};

use crate::app::State;
use crate::beside::Ask;
use crate::inside::{Doubt, ask};
use crate::model::{Event, Read};

/// `None` is the name.
pub type Sort = Option<Column>;

pub struct Form {
    pub by: Sort,
    /// The other way round than the column starts.
    pub flipped: bool,
    /// The owners whose processes show, by [`key_of`].
    pub open: HashSet<String>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            by: Some(Column::Cpu),
            flipped: false,
            open: HashSet::new(),
        }
    }
}

impl Form {
    /// Names start A to Z and numbers the largest first; a second press turns it round.
    pub fn sort(&mut self, by: Sort) {
        self.flipped = self.by == by && !self.flipped;
        self.by = by;
    }

    pub fn is_down(&self) -> bool {
        self.by.is_some() != self.flipped
    }

    /// Two lines by their names and their numbers. Lines that are the same go by name, so the list never jumps between two samples.
    pub fn order(&self, a: (&str, f64), b: (&str, f64)) -> Ordering {
        let names = a.0.to_lowercase().cmp(&b.0.to_lowercase());
        let order = match self.by {
            None => names,
            Some(_) => a.1.total_cmp(&b.1).then(names),
        };
        if self.is_down() {
            order.reverse()
        } else {
            order
        }
    }

    pub(crate) fn turn(&mut self, key: &str) {
        if !self.open.remove(key) {
            self.open.insert(key.to_string());
        }
    }
}

/// The same owner in two samples.
pub fn key_of(o: &OwnerUse) -> String {
    let first = o.processes.first().map_or(0, |p| p.pid);
    let of = o.session_id.as_deref().unwrap_or_default();
    match o.kind {
        OwnerKind::Session => format!("session-{of}"),
        OwnerKind::Terminal => format!("terminal-{of}-{}", o.tab.as_deref().unwrap_or_default()),
        OwnerKind::Moe => "moe".into(),
        OwnerKind::Jobs => "jobs".into(),
        OwnerKind::Figcraft => "figcraft".into(),
        OwnerKind::Stray | OwnerKind::Unknown => format!("stray-{first}"),
    }
}

/// How many samples in a row each owner has kept the processor busy, with this one.
pub fn streaks(before: &HashMap<String, u32>, now: &MachineUse) -> HashMap<String, u32> {
    let busy = now.owners.iter().filter(|o| o.cpu >= HOT_CPU);
    let more = |key: String| {
        let n = before.get(&key).copied().unwrap_or(0) + 1;
        (key, n)
    };
    busy.map(|o| more(key_of(o))).collect()
}

/// How many end with the process at `at`: itself and everything below it.
pub fn count(all: &[ProcessUse], at: usize) -> usize {
    let Some(first) = all.get(at) else { return 0 };
    let below = all[at + 1..].iter();
    1 + below.take_while(|p| p.depth > first.depth).count()
}

pub(crate) fn end(s: &mut State, p: &ProcessUse, shown: String, count: usize) {
    let (pid, name) = (p.pid, p.name.clone());
    ask(
        s,
        Doubt::End {
            pid,
            name,
            shown,
            count,
        },
    );
}

pub(crate) fn stop(s: &mut State, o: &OwnerUse) {
    if let Some(session) = o.session_id.clone() {
        let title = o.name.clone();
        ask(s, Doubt::Stop { session, title });
    }
}

pub(crate) fn remove(s: &mut State, w: &WorktreeInfo) {
    let (card, code) = (w.card, w.code.clone());
    ask(s, Doubt::Remove { card, code });
}

/// It may take minutes, so nothing but the person starts it.
pub(crate) fn measure(s: &mut State, now: f64) {
    s.send(now, Event::Again(Read::Beside(Ask::Disk)));
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
