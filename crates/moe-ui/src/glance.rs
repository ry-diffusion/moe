//! What goes on in a project, counted once: who works, what waits for the person, the plans at work and what was delivered. The list, the line over
//! the conversation, the page and the item of the menu bar (`moe-app/src/tray.rs`) all read it from here, so that none says another number.
//! Plain data: it asks for nothing and knows no clock.

use std::collections::{BTreeMap, HashMap};

use moe_proto::{Diary, DiaryEntry, Lane, ProjectsReply, SessionInfo};

use crate::cards::Card;
use crate::tree::{Going, archived, hidden, in_chats, project_of, running};

/// What an agent is stopped at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asks {
    #[default]
    Nothing,
    /// A question or a permission, in the middle of its work.
    Answer,
    /// It showed a plan and stopped, as it was told to.
    Plan,
}

impl Asks {
    /// From what a Host says of a conversation. An agent that shows a plan is not at work, and one that asks is.
    pub fn of(waiting: bool, works: bool) -> Self {
        match (waiting, works) {
            (false, _) => Asks::Nothing,
            (true, true) => Asks::Answer,
            (true, false) => Asks::Plan,
        }
    }
}

/// What is known of a conversation. Who makes these leaves out the archived ones and the hidden ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Talk {
    pub id: String,
    /// `None`: it is of no project.
    pub project: Option<String>,
    pub card: Option<i64>,
    pub works: bool,
    /// Its account is at the limit, and it goes on by itself when that ends.
    pub asleep: bool,
    pub asks: Asks,
}

impl Talk {
    /// `None`: no list shows it.
    pub(crate) fn listed(
        s: &SessionInfo,
        projects: Option<&ProjectsReply>,
        going: Option<&Going>,
    ) -> Option<Self> {
        if hidden(s) || archived(s) {
            return None;
        }
        let place = s.place.as_ref();
        Some(Talk {
            id: s.session_id.clone(),
            project: (!in_chats(s)).then(|| project_of(s, projects)),
            card: place.and_then(|p| p.card),
            works: running(s) && going.is_none(),
            asleep: going.is_none() && place.is_some_and(|p| p.asleep_until.is_some()),
            asks: match going {
                None => Asks::of(place.is_some_and(|p| p.waiting), running(s)),
                // The person says whether it goes on or comes back.
                Some(Going::Stuck) => Asks::Answer,
                Some(_) => Asks::Nothing,
            },
        })
    }
}

/// What is known of an issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub id: i64,
    pub project: String,
    pub lane: Lane,
    pub urgent: bool,
    /// It is a draft, and the person answered nothing.
    pub open_draft: bool,
    pub draft: bool,
    pub part_of: Option<i64>,
    pub part_pos: Option<i64>,
    pub worker: Option<String>,
}

impl Issue {
    /// `None`: it ended, and no plan has it.
    pub(crate) fn listed(c: &Card) -> Option<Self> {
        (c.lane != Lane::Done || c.part_of.is_some()).then(|| Issue {
            id: c.id,
            project: c.project.clone(),
            lane: c.lane,
            urgent: c.urgent,
            open_draft: c.draft && c.answer.is_none(),
            draft: c.draft,
            part_of: c.part_of,
            part_pos: c.part_pos,
            worker: c.worker.clone(),
        })
    }

    /// A draft is asked about as a whole, and one that was put aside waits for nobody.
    fn waits(&self) -> bool {
        let whole = self.open_draft && self.part_of.is_none() && self.lane == Lane::Inbox;
        whole || self.lane == Lane::NeedsYou
    }

    fn is_of(&self, t: &Talk) -> bool {
        t.card == Some(self.id) || self.worker.as_ref() == Some(&t.id)
    }
}

/// One thing that waits for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    Talk(String),
    /// With the conversation that asks the same thing, when one does.
    Issue(i64, Option<String>),
}

impl Wait {
    /// It is the same thing, whichever conversation asks it.
    pub(crate) fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Wait::Issue(a, _), Wait::Issue(b, _)) => a == b,
            (Wait::Talk(a), Wait::Talk(b)) => a == b,
            _ => false,
        }
    }
}

/// An issue that was approved and has parts, with something of it begun.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: i64,
    pub done: usize,
    /// What is not done of it, in its order.
    pub left: Vec<i64>,
}

impl Plan {
    pub fn of(&self) -> usize {
        self.done + self.left.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glance {
    /// The agents that are stopped first, then the issues: the urgent, and the newest.
    pub waits: Vec<Wait>,
    /// The conversations at work that wait for nobody, in the order they came.
    pub works: Vec<String>,
    pub asleep: Vec<String>,
    /// The newest first.
    pub plans: Vec<Plan>,
}

impl Glance {
    /// Nothing goes on and nobody is waited for.
    pub fn is_quiet(&self) -> bool {
        self.waits.is_empty() && self.works.is_empty() && self.asleep.is_empty()
    }
}

/// What goes on in each project, and under `None` in the conversations of none.
pub type Glances = HashMap<Option<String>, Glance>;

/// Of each project with something going on. The conversations of no project are under `None`.
pub fn by_project(talks: &[Talk], issues: &[Issue]) -> Glances {
    let mut all: BTreeMap<Option<&str>, (Vec<&Talk>, Vec<&Issue>)> = BTreeMap::new();
    for t in talks {
        all.entry(t.project.as_deref()).or_default().0.push(t);
    }
    for i in issues {
        all.entry(Some(&i.project)).or_default().1.push(i);
    }
    let all = all.into_iter();
    let all = all.map(|(of, (talks, issues))| (of.map(String::from), one(&talks, &issues)));
    all.filter(|(_, g)| *g != Glance::default()).collect()
}

fn one(talks: &[&Talk], issues: &[&Issue]) -> Glance {
    let mut asked: Vec<&Issue> = issues.iter().copied().filter(|i| i.waits()).collect();
    asked.sort_unstable_by_key(|i| (!i.urgent, std::cmp::Reverse(i.id)));
    let mut asked: Vec<(&Issue, Option<&Talk>)> = asked.into_iter().map(|i| (i, None)).collect();
    let mut stopped = Vec::new();
    for t in talks.iter().filter(|t| t.asks != Asks::Nothing) {
        let own = asked.iter().position(|(i, _)| i.is_of(t));
        // The lists do not say which plan a conversation shows. A plan is a draft of its project, so the two are the same wait.
        let shown = || {
            let free = |(i, by): &(&Issue, Option<&Talk>)| i.open_draft && by.is_none();
            asked.iter().position(free)
        };
        let same = own.or_else(|| (t.asks == Asks::Plan).then(shown).flatten());
        match same {
            Some(at) => asked[at].1 = asked[at].1.or(Some(t)),
            None => stopped.push(Wait::Talk(t.id.clone())),
        }
    }
    let asked = asked
        .into_iter()
        .map(|(i, by)| Wait::Issue(i.id, by.map(|t| t.id.clone())));
    let free = || talks.iter().filter(|t| t.asks == Asks::Nothing);
    let ids = |t: &&Talk| t.id.clone();
    Glance {
        waits: stopped.into_iter().chain(asked).collect(),
        works: free().filter(|t| t.works && !t.asleep).map(ids).collect(),
        asleep: free().filter(|t| t.asleep).map(ids).collect(),
        plans: plans(issues),
    }
}

fn plans(issues: &[&Issue]) -> Vec<Plan> {
    let mut parts: HashMap<i64, Vec<&Issue>> = HashMap::new();
    for i in issues {
        if let Some(of) = i.part_of {
            parts.entry(of).or_default().push(i);
        }
    }
    let at_work = |i: &&&Issue| !i.draft && !matches!(i.lane, Lane::Done | Lane::Paused);
    let mut all: Vec<Plan> = issues
        .iter()
        .filter(at_work)
        .filter_map(|i| {
            let mut parts = parts.remove(&i.id)?;
            let begun = |p: &&Issue| !matches!(p.lane, Lane::Inbox | Lane::Paused);
            if !parts.iter().any(begun) {
                return None;
            }
            parts.sort_unstable_by_key(|p| (p.part_pos.unwrap_or(i64::MAX), p.id));
            let all = parts.len();
            let left = parts.iter().filter(|p| p.lane != Lane::Done).map(|p| p.id);
            let left: Vec<i64> = left.collect();
            Some(Plan {
                id: i.id,
                done: all - left.len(),
                left,
            })
        })
        .collect();
    all.sort_unstable_by_key(|p| std::cmp::Reverse(p.id));
    all
}

/// What was delivered from `since` on, the last first. The Diary is of one project, and only the page asks for it.
pub fn delivered(diary: &Diary, since: i64) -> Vec<&DiaryEntry> {
    let done = |e: &&DiaryEntry| e.kind == "done" && e.at >= since;
    let mut all: Vec<&DiaryEntry> = diary.entries.iter().filter(done).collect();
    all.sort_by_key(|e| std::cmp::Reverse(e.at));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk(id: &str, project: &str) -> Talk {
        Talk {
            id: id.into(),
            project: Some(project.into()),
            ..Talk::default()
        }
    }

    fn issue(id: i64, lane: Lane) -> Issue {
        Issue {
            id,
            project: "a".into(),
            lane,
            urgent: false,
            open_draft: false,
            draft: false,
            part_of: None,
            part_pos: None,
            worker: None,
        }
    }

    fn draft(id: i64) -> Issue {
        Issue {
            open_draft: true,
            draft: true,
            ..issue(id, Lane::Inbox)
        }
    }

    fn part(id: i64, of: i64, lane: Lane) -> Issue {
        Issue {
            part_of: Some(of),
            ..issue(id, lane)
        }
    }

    fn a(talks: &[Talk], issues: &[Issue]) -> Glance {
        let mut all = by_project(talks, issues);
        all.remove(&Some("a".into())).unwrap_or_default()
    }

    #[test]
    fn who_works_is_counted_in_its_project_and_who_asks_is_not_at_work() {
        let works = |id, of| Talk {
            works: true,
            ..talk(id, of)
        };
        let asks = Talk {
            asks: Asks::Answer,
            ..works("s2", "a")
        };
        let sleeps = Talk {
            asleep: true,
            ..works("s3", "a")
        };
        let of_none = Talk {
            project: None,
            ..works("s5", "")
        };
        let all = [
            works("s1", "a"),
            asks,
            sleeps,
            works("s4", "b"),
            of_none,
            talk("s6", "c"),
        ];
        let by = by_project(&all, &[]);
        let here = &by[&Some("a".to_string())];
        assert_eq!(here.works, ["s1"]);
        assert_eq!(here.waits, [Wait::Talk("s2".into())]);
        assert_eq!(here.asleep, ["s3"]);
        assert_eq!(by[&Some("b".to_string())].works, ["s4"]);
        assert_eq!(by[&None].works, ["s5"]);
        assert!(!by.contains_key(&Some("c".to_string())), "nothing goes on");
    }

    #[test]
    fn one_thing_that_waits_is_counted_once() {
        let asks = |id: &str, asks| Talk {
            asks,
            ..talk(id, "a")
        };
        let by_card = Talk {
            card: Some(7),
            ..asks("s1", Asks::Answer)
        };
        let by_worker = Issue {
            worker: Some("s2".into()),
            ..issue(8, Lane::NeedsYou)
        };
        let all = a(
            &[by_card, asks("s2", Asks::Answer), asks("s3", Asks::Answer)],
            &[issue(7, Lane::NeedsYou), by_worker],
        );
        let of = |id, by: &str| Wait::Issue(id, Some(by.into()));
        assert_eq!(
            all.waits,
            [Wait::Talk("s3".into()), of(8, "s2"), of(7, "s1")]
        );

        // A plan that is shown is the draft, and only one of them. A question is never taken for a plan.
        let all = a(
            &[
                asks("s1", Asks::Plan),
                asks("s2", Asks::Plan),
                asks("s3", Asks::Answer),
            ],
            &[draft(9)],
        );
        let talk = |id: &str| Wait::Talk(id.into());
        assert_eq!(all.waits, [talk("s2"), talk("s3"), of(9, "s1")]);
    }

    #[test]
    fn a_draft_waits_as_a_whole_until_it_is_answered_or_put_aside() {
        let answered = Issue {
            open_draft: false,
            ..draft(2)
        };
        let step = Issue {
            part_of: Some(1),
            ..draft(3)
        };
        let aside = Issue {
            lane: Lane::Paused,
            ..draft(4)
        };
        let urgent = Issue {
            urgent: true,
            ..issue(0, Lane::NeedsYou)
        };
        let all = a(&[], &[draft(1), answered, step, aside, urgent]);
        assert_eq!(all.waits, [Wait::Issue(0, None), Wait::Issue(1, None)]);
    }

    #[test]
    fn an_agent_of_an_issue_that_waits_still_works() {
        let on = Talk {
            card: Some(7),
            works: true,
            ..talk("s1", "a")
        };
        let all = a(&[on], &[issue(7, Lane::NeedsYou)]);
        assert_eq!((all.works.len(), all.waits.len()), (1, 1));
        assert!(!all.is_quiet());
    }

    #[test]
    fn a_plan_is_at_work_from_its_first_part_to_its_last() {
        let second = Issue {
            part_pos: Some(1),
            ..part(13, 10, Lane::Inbox)
        };
        let first = Issue {
            part_pos: Some(2),
            ..part(12, 10, Lane::Building)
        };
        let all = [
            issue(10, Lane::Inbox),
            part(11, 10, Lane::Done),
            first,
            second,
            // Nothing of it began.
            issue(20, Lane::Inbox),
            part(21, 20, Lane::Inbox),
            // It ended, it is still a draft, and it has no parts.
            issue(30, Lane::Done),
            part(31, 30, Lane::Done),
            draft(40),
            part(41, 40, Lane::Done),
            issue(50, Lane::Building),
        ];
        let plan = Plan {
            id: 10,
            done: 1,
            left: vec![13, 12],
        };
        assert_eq!(plan.of(), 3);
        assert_eq!(a(&[], &all).plans, [plan]);
    }

    #[test]
    fn what_was_delivered_is_of_the_day_and_the_last_is_first() {
        let entry = |at, kind: &str| DiaryEntry {
            at,
            day_only: false,
            kind: kind.into(),
            text: String::new(),
            card: Some(at),
            path: None,
        };
        let diary = Diary {
            entries: vec![
                entry(99, "done"),
                entry(100, "done"),
                entry(150, "note"),
                entry(200, "done"),
            ],
            more: false,
        };
        let at: Vec<i64> = delivered(&diary, 100).iter().map(|e| e.at).collect();
        assert_eq!(at, [200, 100]);
    }
}
