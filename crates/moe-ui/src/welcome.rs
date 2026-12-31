//! How to begin, on a Moe nobody used yet (MOE-1550): the engine of the agents, the first project, and the phone. What it looks like is in
//! `view/welcome.rs`.

use moe_proto::{Command, EngineAccounts, Preference};
use rune::{Tx, WakeKey};

use crate::app::State;
use crate::model::{Event, Read, WELCOME_AFTER};
use crate::settings::Ask;

const AGAIN: WakeKey = WakeKey::new(9);

#[derive(Default)]
pub struct Welcome {
    /// The person opened it or went on from it. `None`: as the Host says.
    pub(crate) open: Option<bool>,
    /// The engine they picked here.
    pub(crate) engine: Option<String>,
    /// The command that was copied last.
    pub(crate) copied: Option<String>,
    asked: bool,
    /// When the computer is looked at again, for what is being installed.
    again_at: f64,
}

pub fn is_open(s: &State) -> bool {
    s.welcome.open == Some(true)
}

/// It is installed and somebody is signed in.
pub(crate) fn works(e: &EngineAccounts) -> bool {
    e.path.is_some() && e.signed_in.is_some()
}

/// The engine new conversations get from here: the one picked, or the one of the settings when it works, or the first that does.
pub(crate) fn picked(s: &State) -> Option<&EngineAccounts> {
    let all = &s.model.set.accounts.load.shown()?.engines;
    let named = |name: &str| all.iter().find(|e| e.agent == name);
    if let Some(picked) = &s.welcome.engine {
        return named(picked);
    }
    let prefs = s.model.set.prefs.load.shown();
    let now = prefs.and_then(|p| named(&p.default_agent));
    let first = || all.iter().find(|e| works(e));
    now.filter(|e| works(e)).or_else(first).or(now)
}

fn look(s: &mut State, now: f64) {
    s.welcome.again_at = now + WELCOME_AFTER;
    s.send(now, Event::Again(Read::Settings(Ask::Accounts)));
}

pub(crate) fn open(s: &mut State, now: f64) {
    s.welcome = Welcome {
        open: Some(true),
        asked: true,
        ..Welcome::default()
    };
    s.home = true;
    s.send(now, Event::Again(Read::Settings(Ask::Preferences)));
    look(s, now);
}

/// Asks once whether this Moe is new, when it has no project; and while an engine is on its way, whether it is there.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let empty = s.model.grouped().is_some_and(|p| p.projects.is_empty());
    if empty && !s.welcome.asked {
        s.welcome.asked = true;
        s.send(now, Event::Again(Read::Settings(Ask::Preferences)));
        return true;
    }
    let new = |s: &State| s.model.set.prefs.load.shown().is_some_and(|p| p.welcome);
    if s.welcome.asked && s.welcome.open.is_none() && new(s) {
        s.welcome.open = Some(true);
        look(s, now);
        return true;
    }
    if !is_open(s) || picked(s).is_none_or(works) {
        return false;
    }
    if now >= s.welcome.again_at {
        look(s, now);
    }
    tx.wake_at_key(AGAIN, s.welcome.again_at);
    false
}

/// Goes on: the engine is the one of new conversations, and this does not come by itself again.
pub(crate) fn done(s: &mut State, tx: &mut Tx) {
    let engine = picked(s).filter(|e| works(e)).map(|e| e.agent.clone());
    let now = s.model.set.prefs.load.shown();
    let same = now.is_some_and(|p| Some(&p.default_agent) == engine.as_ref());
    let engine = engine.filter(|_| !same).map(Preference::DefaultAgent);
    for preference in engine.into_iter().chain([Preference::Welcomed(true)]) {
        let set = Command::SetPreference { preference };
        s.send(tx.clock(), Event::Write(set));
    }
    s.welcome.open = Some(false);
}

pub(crate) fn copy(s: &mut State, tx: &mut Tx, command: String) {
    tx.copy(command.clone());
    s.welcome.copied = Some(command);
}
