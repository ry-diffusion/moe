//! Back/forward history of the screens (card #450). Pure view state, no gpui: every screen change goes through
//! [`Nav::record`], so ⌘[ / ⌘] and the toolbar ‹ › walk sessions, boards and the new-chat screen alike.
//!
//! Sessions are named by their key, not by their id: ids are assigned again on every launch, keys survive it,
//! which is what lets the history persist across restarts ([`Nav::encode`] / [`Nav::decode`]).

use std::path::PathBuf;

/// What the main area shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// A session, by key.
    Session(String),
    /// A project's kanban board.
    Board(PathBuf),
    /// The empty chat that starts a new session.
    NewChat,
    /// "What do you want to create?" (card #624).
    Create,
}

impl Screen {
    /// One line: `s<TAB>key`, `b<TAB>path` or `n`.
    pub fn encode(&self) -> String {
        match self {
            Screen::Session(k) => format!("s\t{k}"),
            Screen::Board(p) => format!("b\t{}", p.display()),
            Screen::NewChat => "n".into(),
            Screen::Create => "c".into(),
        }
    }

    /// The inverse of [`Screen::encode`]; `None` for anything unreadable.
    pub fn decode(line: &str) -> Option<Screen> {
        match line.split_once('\t') {
            Some(("s", k)) if !k.is_empty() => Some(Screen::Session(k.into())),
            Some(("b", p)) if !p.is_empty() => Some(Screen::Board(PathBuf::from(p))),
            None if line == "n" => Some(Screen::NewChat),
            None if line == "c" => Some(Screen::Create),
            _ => None,
        }
    }
}

/// Longest history kept (and saved); older entries fall off the front.
const MAX: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nav {
    entries: Vec<Screen>,
    pos: usize,
}

impl Nav {
    pub fn entries(&self) -> &[Screen] {
        &self.entries
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Notes that the user went from `current` to `to`. Does nothing when `to` is already shown; otherwise drops
    /// what was "forward" and appends `to`.
    pub fn record(&mut self, current: &Screen, to: Screen) {
        if *current == to {
            return;
        }
        self.entries.truncate(self.pos + usize::from(!self.entries.is_empty()));
        self.entries.push(to);
        if self.entries.len() > MAX {
            self.entries.remove(0);
        }
        self.pos = self.entries.len() - 1;
    }

    /// The position `back`/forward would move to, skipping screens `live` says are gone; `None` when there is none.
    pub fn step(&self, back: bool, live: impl Fn(&Screen) -> bool) -> Option<usize> {
        let mut p = self.pos;
        loop {
            p = if back { p.checked_sub(1)? } else { p + 1 };
            if live(self.entries.get(p)?) {
                return Some(p);
            }
        }
    }

    /// Moves to the entry `step` found and returns it.
    pub fn go(&mut self, back: bool, live: impl Fn(&Screen) -> bool) -> Option<Screen> {
        let p = self.step(back, live)?;
        self.pos = p;
        self.entries.get(p).cloned()
    }

    /// Forgets the entries `gone` says no longer exist (a deleted session) and keeps the position on the last one.
    pub fn forget(&mut self, gone: impl Fn(&Screen) -> bool) {
        self.entries.retain(|e| !gone(e));
        self.pos = self.entries.len().saturating_sub(1);
    }

    /// One line per entry (`s<TAB>key`, `b<TAB>path`, `n`), the position first.
    pub fn encode(&self) -> String {
        let mut out = format!("{}", self.pos);
        for e in &self.entries {
            out.push('\n');
            out.push_str(&e.encode());
        }
        out
    }

    /// The inverse of [`Nav::encode`]; anything unreadable gives an empty history.
    pub fn decode(text: &str) -> Self {
        let mut lines = text.lines();
        let pos = lines.next().and_then(|l| l.parse::<usize>().ok()).unwrap_or(0);
        let entries: Vec<Screen> = lines
            .filter_map(Screen::decode)
            .take(MAX)
            .collect();
        let pos = pos.min(entries.len().saturating_sub(1));
        Self { entries, pos }
    }

    pub fn can_go(&self, back: bool, live: impl Fn(&Screen) -> bool) -> bool {
        self.step(back, live).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(k: &str) -> Screen {
        Screen::Session(k.into())
    }

    /// The report: "the back button doesn't work". Open A, B, the board, a new chat; back walks to A, forward walks back.
    #[test]
    fn back_and_forward_walk_sessions_board_and_new_chat() {
        let mut nav = Nav::default();
        let board = Screen::Board("/p".into());
        let mut at = Screen::NewChat; // what is on screen
        for to in [s("A"), s("B"), board.clone(), Screen::NewChat] {
            nav.record(&at, to.clone());
            at = to;
        }
        let all = |_: &Screen| true;
        let mut walked = vec![];
        while let Some(e) = nav.go(true, all) {
            walked.push(e);
        }
        assert_eq!(walked, [board.clone(), s("B"), s("A")]);
        let mut forth = vec![];
        while let Some(e) = nav.go(false, all) {
            forth.push(e);
        }
        assert_eq!(forth, [s("B"), board, Screen::NewChat]);
        assert!(!nav.can_go(false, all));
    }

    #[test]
    fn showing_the_same_screen_records_nothing_and_a_new_screen_drops_the_forward_entries() {
        let mut nav = Nav::default();
        nav.record(&Screen::NewChat, s("A"));
        nav.record(&s("A"), s("A"));
        nav.record(&s("A"), s("B"));
        assert_eq!(nav.entries().len(), 2);
        nav.go(true, |_| true);
        nav.record(&s("A"), s("C"));
        assert_eq!(nav.entries(), [s("A"), s("C")]);
        assert_eq!(nav.pos(), 1);
    }

    #[test]
    fn back_skips_sessions_that_no_longer_exist_and_deleting_forgets_them() {
        let mut nav = Nav::default();
        let mut at = Screen::NewChat;
        for to in [s("A"), s("gone"), s("C")] {
            nav.record(&at, to.clone());
            at = to;
        }
        let live = |e: &Screen| *e != s("gone");
        assert_eq!(nav.go(true, live), Some(s("A")));
        assert_eq!(nav.go(true, live), None);
        nav.forget(|e| *e == s("gone"));
        assert_eq!(nav.entries(), [s("A"), s("C")]);
        assert_eq!(nav.pos(), 1);
    }

    #[test]
    fn the_history_survives_a_restart() {
        let mut nav = Nav::default();
        let mut at = Screen::NewChat;
        for to in [s("A"), Screen::Board("/some/project".into()), Screen::NewChat, s("B")] {
            nav.record(&at, to.clone());
            at = to;
        }
        nav.go(true, |_| true);
        let back = Nav::decode(&nav.encode());
        assert_eq!(back, nav);
        assert_eq!(Nav::decode("garbage\n\tx\nq"), Nav::default());
        assert_eq!(Nav::decode("9\nn").pos(), 0, "a position past the end is clamped");
    }
}
