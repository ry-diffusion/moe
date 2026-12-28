//! What of what waits on the person is worth a notification of the system, and what the app's badge counts: a turn that ended, a card in
//! `needs_you`, a permission or question. [`step`] is the pure rule; each interface asks its own system (ADR 0177). Polled, so no hook at
//! each place a turn ends or a card moves.

use std::collections::{BTreeSet, HashMap, HashSet};

use moe_core::Item;
use moe_proto::SessionsRead;

pub use crate::tray::CardRow;

#[derive(Clone, Debug, PartialEq)]
pub struct Sess {
    pub id: u64,
    pub title: String,
    pub running: bool,
    /// What each unanswered permission or question says.
    pub pending: Vec<String>,
    /// The agent's last message.
    pub last: String,
    /// A worker or reviewer of an Autopilot project, or its orchestrator answering a [moe] note: its turn ending is not news.
    pub autopilot_worker: bool,
}

pub struct Input {
    pub enabled: bool,
    /// The Moe window is the focused one.
    pub focused: bool,
    /// The session on screen.
    pub current: Option<u64>,
    pub sessions: Vec<Sess>,
    pub needs_you: Vec<CardRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Session(u64),
    Card(i64),
    /// The closed-lid warning: nothing to open (card #459).
    Lid,
}

impl Target {
    pub fn id(&self) -> String {
        match self {
            Target::Session(n) => format!("s:{n}"),
            Target::Card(n) => format!("c:{n}"),
            Target::Lid => "lid".into(),
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        if id == "lid" {
            return Some(Target::Lid);
        }
        match id.split_once(':')? {
            ("s", n) => n.parse().ok().map(Target::Session),
            ("c", n) => n.parse().ok().map(Target::Card),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub target: Target,
}

/// What the previous tick saw: notifications fire on changes, not on levels.
#[derive(Default)]
pub struct State {
    primed: bool,
    running: HashSet<u64>,
    pending: HashMap<u64, usize>,
    needs: HashSet<i64>,
    /// Sessions whose finished turn the user has not looked at yet.
    unseen: BTreeSet<u64>,
}

/// How much of an agent's last message a notification input keeps.
const LAST_CHARS: usize = 1000;

fn short(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(140) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

/// The notifications this tick raises and the Dock badge count. The first tick only learns the state.
pub fn step(st: &mut State, inp: &Input) -> (Vec<Note>, usize) {
    let on_screen = |id: u64| inp.focused && inp.current == Some(id);
    let mut notes = vec![];
    for s in &inp.sessions {
        let was_running = st.running.contains(&s.id);
        if was_running && !s.running {
            st.unseen.insert(s.id);
            if !on_screen(s.id) && !s.autopilot_worker {
                notes.push(Note { title: s.title.clone(), body: short(&s.last), target: Target::Session(s.id) });
            }
        }
        // `Item::Permission` covers both permissions and AskUserQuestion.
        if s.pending.len() > st.pending.get(&s.id).copied().unwrap_or(0) && !on_screen(s.id) {
            notes.push(Note { title: s.title.clone(), body: short(s.pending.last().map_or("", String::as_str)), target: Target::Session(s.id) });
        }
    }
    for c in inp.needs_you.iter().filter(|c| !st.needs.contains(&c.id)) {
        if !c.session.is_some_and(on_screen) {
            notes.push(Note { title: c.title.clone(), body: String::new(), target: Target::Card(c.id) });
        }
    }
    st.running = inp.sessions.iter().filter(|s| s.running).map(|s| s.id).collect();
    st.pending = inp.sessions.iter().map(|s| (s.id, s.pending.len())).collect();
    st.needs = inp.needs_you.iter().map(|c| c.id).collect();
    st.unseen.retain(|id| !on_screen(*id) && inp.sessions.iter().any(|s| s.id == *id));
    let badge = inp.needs_you.len() + inp.sessions.iter().map(|s| s.pending.len()).sum::<usize>() + st.unseen.len();
    let first = !std::mem::replace(&mut st.primed, true);
    if first || !inp.enabled {
        // Learned silently; what was already waiting at launch is not news. Badge off when disabled.
        st.unseen.clear();
        return (vec![], if inp.enabled { badge } else { 0 });
    }
    (notes, badge)
}

/// Side chats live in a panel and are never `current`: they would stay "off screen" and "unseen" forever.
fn listed(archived: bool, role: &str) -> bool {
    !archived && !moe_core::is_side(role)
}

/// Whose turn end Autopilot makes routine: workers and reviewers, and the orchestrator when the
/// turn began with a [moe] note (its integrates and spawns), not with something the user typed.
fn silent_turn(role: &str, turn_started_by: Option<&str>) -> bool {
    matches!(role, "worker" | "reviewer") || (role == "coordinator" && turn_started_by == Some("note"))
}

/// The messages of the Hub the person has not seen. The ones Moe posted for what waits are left out: the wait itself is told.
fn unread<'a>(items: impl Iterator<Item = &'a Item>, seen: usize) -> Vec<String> {
    items
        .skip(seen)
        .filter_map(|it| match it {
            Item::BotReply { name, text, post, .. } if post.as_ref().is_none_or(|p| p.wait.is_none() && p.to.is_none()) => Some(format!("{name}: {text}")),
            _ => None,
        })
        .collect()
}

/// What is there to tell. `hub`: the Hub's session and how much of it was seen. `autopilot`: whether the project of this session is on Autopilot.
pub fn input(all: &dyn SessionsRead, cards: &[moe_db::Card], (enabled, focused): (bool, bool), current: Option<u64>, hub: Option<(u64, usize)>, autopilot: impl Fn(u64) -> bool) -> Input {
    let sessions = all
        .all()
        .filter(|s| listed(s.archived(), s.role()))
        .map(|s| Sess {
            id: s.id(),
            autopilot_worker: silent_turn(s.role(), s.transcript().items.iter().rev().find_map(|it| if let Item::User { system, .. } = it { Some(system.as_deref()) } else { None }).flatten())
                && autopilot(s.id()),
            title: s.title().to_string(),
            running: s.running(),
            pending: match hub {
                // What is new in the Hub counts as waiting to be read.
                Some((id, seen)) if id == s.id() => unread(s.transcript().items.iter(), seen),
                _ => s
                    .transcript()
                    .items
                    .skip_to(s.transcript().items.len().saturating_sub(moe_host::hub_chat::ASK_TAIL))
                    .filter_map(|it| match it {
                        Item::Permission(p) if p.answer.is_none() => Some(p.questions.first().map_or_else(|| p.command.clone().unwrap_or_else(|| p.title.clone()), |q| q.question.clone())),
                        _ => None,
                    })
                    .collect(),
            },
            // Only the start is ever shown (`short`), so a long answer is not cloned in full every tick.
            last: s.transcript().items.iter().rev().find_map(|it| if let Item::Agent { text, .. } = it { Some(text.chars().take(LAST_CHARS).collect()) } else { None }).unwrap_or_default(),
        })
        .collect();
    Input { enabled, focused, current, sessions, needs_you: crate::tray::needs_you(all, cards) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sess(id: u64, running: bool, pending: &[&str]) -> Sess {
        Sess { id, title: format!("t{id}"), running, pending: pending.iter().map(ToString::to_string).collect(), last: "all done".into(), autopilot_worker: false }
    }

    fn input(focused: bool, current: Option<u64>, sessions: Vec<Sess>, needs_you: Vec<CardRow>) -> Input {
        Input { enabled: true, focused, current, sessions, needs_you }
    }

    fn primed(i: &Input) -> State {
        let mut st = State::default();
        step(&mut st, i);
        st
    }

    #[test]
    fn only_the_unseen_messages_of_the_hub_that_moe_did_not_post_for_a_wait_are_news() {
        let said = |text: &str, wait| Item::BotReply { bot: "project:/p".into(), name: "p".into(), avatar: None, text: text.into(), at: 0, tools: 0, post: Some(Box::new(moe_core::Post { wait, ..Default::default() })) };
        let all = [said("old", None), said("new", None), said("waits", Some(moe_core::Wait::Card))];
        assert_eq!(unread(all.iter(), 1), ["p: new"]);
    }

    #[test]
    fn first_tick_is_silent_but_counts() {
        let i = input(false, None, vec![sess(1, false, &["Run rm?"])], vec![CardRow { id: 7, code: "ZED-7".into(), title: "c".into(), session: None }]);
        assert_eq!(step(&mut State::default(), &i), (vec![], 2));
    }

    #[test]
    fn an_autopilot_worker_ending_a_turn_is_silent_but_its_questions_are_not() {
        let w = |running, pending: &[&str]| Sess { autopilot_worker: true, ..sess(1, running, pending) };
        let mut st = primed(&input(false, None, vec![w(true, &[])], vec![]));
        assert_eq!(step(&mut st, &input(false, None, vec![w(false, &[])], vec![])).0, vec![]);
        let mut st = primed(&input(false, None, vec![w(true, &[])], vec![]));
        assert_eq!(step(&mut st, &input(false, None, vec![w(true, &["Run rm?"])], vec![])).0.len(), 1);
    }

    #[test]
    fn the_orchestrator_is_silent_only_for_turns_a_moe_note_started() {
        assert!(silent_turn("coordinator", Some("note")));
        assert!(!silent_turn("coordinator", None), "the user typed it");
        assert!(!silent_turn("coordinator", Some("orchestrator")));
        assert!(silent_turn("worker", None) && silent_turn("reviewer", None));
        assert!(!silent_turn("chat", Some("note")));
    }

    #[test]
    fn turn_end_notifies_off_screen_only() {
        let run = input(true, Some(1), vec![sess(1, true, &[]), sess(2, true, &[])], vec![]);
        let done = |focused, current| input(focused, current, vec![sess(1, false, &[]), sess(2, true, &[])], vec![]);
        let mut st = primed(&run);
        let (n, badge) = step(&mut st, &done(true, Some(1)));
        assert!(n.is_empty(), "on screen and focused");
        assert_eq!(badge, 0, "seen at once");
        let mut st = primed(&run);
        let (n, badge) = step(&mut st, &done(false, Some(1)));
        assert_eq!(n, vec![Note { title: "t1".into(), body: "all done".into(), target: Target::Session(1) }]);
        assert_eq!(badge, 1);
        // Another session on screen: still notifies; the badge clears once the user opens it.
        let mut st = primed(&run);
        assert_eq!(step(&mut st, &done(true, Some(2))).0.len(), 1);
        assert_eq!(step(&mut st, &done(true, Some(1))), (vec![], 0));
    }

    #[test]
    fn a_new_question_notifies_once_and_counts_until_answered() {
        let mut st = primed(&input(true, Some(1), vec![sess(2, true, &[])], vec![]));
        let asked = input(true, Some(1), vec![sess(2, true, &["Which one?"])], vec![]);
        let (n, badge) = step(&mut st, &asked);
        assert_eq!(n, vec![Note { title: "t2".into(), body: "Which one?".into(), target: Target::Session(2) }]);
        assert_eq!(badge, 1);
        assert_eq!(step(&mut st, &asked), (vec![], 1));
        assert_eq!(step(&mut st, &input(true, Some(1), vec![sess(2, true, &[])], vec![])), (vec![], 0));
    }

    #[test]
    fn a_card_reaching_needs_you_notifies_unless_its_session_is_on_screen() {
        let card = |session| vec![CardRow { id: 7, code: "ZED-7".into(), title: "Pick".into(), session }];
        let mut st = primed(&input(true, Some(1), vec![sess(1, true, &[])], vec![]));
        let (n, badge) = step(&mut st, &input(true, Some(1), vec![sess(1, true, &[])], card(Some(1))));
        assert_eq!(n, vec![]);
        assert_eq!(badge, 1);
        let mut st = primed(&input(true, Some(1), vec![], vec![]));
        let (n, _) = step(&mut st, &input(true, Some(1), vec![], card(None)));
        assert_eq!(n, vec![Note { title: "Pick".into(), body: String::new(), target: Target::Card(7) }]);
        assert_eq!(step(&mut st, &input(true, Some(1), vec![], card(None))).0, vec![]);
    }

    #[test]
    fn side_chats_and_archived_sessions_are_not_listed() {
        assert!(listed(false, "worker") && listed(false, "main"));
        assert!(!listed(false, "side") && !listed(true, "main"));
    }

    #[test]
    fn disabled_is_silent_and_badgeless() {
        let mut st = primed(&input(false, None, vec![sess(1, true, &[])], vec![]));
        let mut i = input(false, None, vec![sess(1, false, &["q"])], vec![]);
        i.enabled = false;
        assert_eq!(step(&mut st, &i), (vec![], 0));
    }

    #[test]
    fn bodies_are_one_short_line_and_ids_round_trip() {
        let long = format!("a\n\nb {}", "x".repeat(300));
        let b = short(&long);
        assert!(b.starts_with("a b xxx") && b.ends_with('…') && b.chars().count() == 141);
        for t in [Target::Session(3), Target::Card(9), Target::Lid] {
            assert_eq!(Target::parse(&t.id()), Some(t));
        }
        assert_eq!(Target::parse("x:1"), None);
    }
}
