//! Everything a person can do in this window, once. The menus, the buttons, the search, the shortcuts and the help are read from [`ACTIONS`];
//! none of them has words or a shortcut of its own. A new action is one entry here and its two messages, `act-<id>` and `act-<id>-help`, in each
//! language; `tests/actions.rs` refuses one without words, with a shortcut already taken, or that is not where its `path` says.

use moe_i18n::I18n;
use moe_proto::client::Link;
use rune::{KeyPlatform, Keybind, Tx};
use rune_kit::search::Fold;

use crate::app::{State, Surface};
use crate::model::{Event, Read};
use crate::tree::{Filter, Row, Tab, project_of, step_to};
use crate::view::talk_key;
use crate::writes::End;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Sessions,
    Conversation,
    Connection,
    Window,
}

impl Group {
    pub const ALL: [Group; 4] = [
        Group::Sessions,
        Group::Conversation,
        Group::Connection,
        Group::Window,
    ];

    pub fn name(self, i: &I18n) -> String {
        i.t(match self {
            Group::Sessions => "rune-sessions",
            Group::Conversation => "act-group-conversation",
            Group::Connection => "act-group-connection",
            Group::Window => "act-group-window",
        })
    }
}

/// Something an action needs, and the message that says it is missing.
pub struct Need {
    met: fn(&State) -> bool,
    pub why: &'static str,
}

const LISTED: Need = Need {
    met: |s| !s.model.listed().is_empty(),
    why: "act-no-session",
};
const CONVERSATION: Need = Need {
    met: |s| s.model.open.is_some(),
    why: "act-no-conversation",
};
const PROJECT: Need = Need {
    met: |s| project(s).is_some(),
    why: "act-no-project",
};
const GITHUB_HERE: Need = Need {
    met: |s| s.model.local,
    why: "act-github-not-here",
};
const BEFORE: Need = Need {
    met: |s| !s.model.back.is_empty(),
    why: "act-no-back",
};
const AFTER: Need = Need {
    met: |s| !s.model.forward.is_empty(),
    why: "act-no-forward",
};
const HERE: Need = Need {
    met: |s| s.model.local,
    why: "act-not-here",
};
const CAN_FOLD: Need = Need {
    met: |s| row(s).is_some_and(|r| r.folded().is_some()),
    why: "act-no-fold",
};
const CAN_GO_UP: Need = Need {
    met: |s| moved(s, false).is_some(),
    why: "act-no-up",
};
const CAN_GO_DOWN: Need = Need {
    met: |s| moved(s, true).is_some(),
    why: "act-no-down",
};
const DONE: Need = Need {
    met: |s| last_done(s).is_some(),
    why: "act-nothing-done",
};
const AWAY: Need = Need {
    met: |s| !s.at_end,
    why: "act-at-end",
};
const OTHERS: Need = Need {
    met: |s| s.connections.len() > 1,
    why: "act-no-other-connection",
};
const REFUSED: Need = Need {
    met: |s| matches!(s.model.link, Some(Link::Refused(_))),
    why: "act-not-refused",
};
const NOT_OPENING: Need = Need {
    met: |s| s.model.opening.is_none(),
    why: "rune-opening-moe",
};
const CLOSED_HOST: Need = Need {
    met: |s| {
        let host = s.connections.get(s.model.connection);
        s.model.link == Some(Link::Absent) && host.is_some_and(|c| c.open_host.is_some())
    },
    why: "act-not-closed",
};

/// The project of the open conversation, when it is one of the Host's.
fn project(s: &State) -> Option<String> {
    let all = s.model.grouped()?;
    let path = project_of(s.model.session(s.model.open.as_deref()?)?, Some(all));
    all.projects.contains(&path).then_some(path)
}

/// The row the keyboard was on last, while it is in the list.
fn row(s: &State) -> Option<&Row> {
    let key = s.at_row.as_ref()?;
    s.model.rows.iter().find(|r| r.key() == *key)
}

fn moved(s: &State, down: bool) -> Option<moe_proto::Command> {
    let key = s.at_row.as_ref()?;
    step_to(&s.model.rows, s.model.listed(), key, down)
}

fn last_done(s: &State) -> Option<u64> {
    let done = |n: &&crate::writes::Notice| matches!(n.end, End::Done { .. });
    s.model.notices.iter().find(done).map(|n| n.id)
}

/// The row goes, and stays in sight and under the keyboard.
fn go(s: &mut State, tx: &mut Tx, down: bool) {
    if let Some(cmd) = moved(s, down) {
        s.send(tx.clock(), Event::Write(cmd));
    }
    if let Some(key) = &s.at_row {
        tx.scroll_into_view(key.clone());
        tx.focus(key.clone(), true);
    }
}

fn look_for(s: &mut State, tx: &mut Tx, only_sessions: bool) {
    s.query.replace_text("");
    s.send(tx.clock(), Event::Find(String::new()));
    s.pointed = None;
    s.only_sessions = only_sessions;
    s.surface = Some(Surface::Search);
}

pub struct Action {
    pub id: &'static str,
    pub group: Group,
    /// As [`Keybind::new`] reads it: `mod` is Cmd on a Mac and Ctrl elsewhere. Empty: no shortcut.
    pub keys: &'static str,
    /// The keys of what is clicked to get there, at most two. With two, the first opens a menu, and the action is in it because it says so here.
    pub path: &'static [&'static str],
    pub needs: &'static [Need],
    /// For a choice: whether it is the one in use.
    pub on: Option<fn(&State) -> bool>,
    run: fn(&mut State, &mut Tx),
}

const fn act(
    id: &'static str,
    group: Group,
    keys: &'static str,
    path: &'static [&'static str],
    needs: &'static [Need],
    run: fn(&mut State, &mut Tx),
) -> Action {
    Action {
        id,
        group,
        keys,
        path,
        needs,
        on: None,
        run,
    }
}

impl Action {
    const fn on(mut self, on: fn(&State) -> bool) -> Self {
        self.on = Some(on);
        self
    }

    pub fn name(&self, i: &I18n) -> String {
        i.t(&format!("act-{}", self.id))
    }

    pub fn help(&self, i: &I18n) -> String {
        i.t(&format!("act-{}-help", self.id))
    }

    pub fn keybind(&self) -> Keybind {
        Keybind::new(self.keys)
    }

    /// The shortcut, one label for each key: `⌘` `K` or `Ctrl` `K`.
    pub fn keycaps(&self, on: KeyPlatform) -> Vec<String> {
        let keys = self.keybind();
        keys.chords_on(on)
            .first()
            .map(|c| c.keycaps_on(on))
            .unwrap_or_default()
    }

    /// Why it cannot be done now; `None` when it can.
    pub fn blocked(&self, s: &State) -> Option<String> {
        let missing = self.needs.iter().find(|n| !(n.met)(s))?;
        Some(s.i18n.t(missing.why))
    }

    /// Does it, when it can be done. Whatever menu or dialog is open closes; asking for the one that is open only closes it.
    pub fn press(&self, s: &mut State, tx: &mut Tx) {
        if self.blocked(s).is_some() {
            return;
        }
        tracing::debug!(id = self.id, "action");
        let was = s.surface.take();
        (self.run)(s, tx);
        if was.is_some() && s.surface == was {
            s.surface = None;
        }
    }
}

pub static ACTIONS: &[Action] = &[
    act(
        "session-open",
        Group::Sessions,
        "mod+o",
        &["sessions"],
        &[LISTED],
        |s, tx| look_for(s, tx, true),
    ),
    act(
        "filter-all",
        Group::Sessions,
        "",
        &["filter", "filter-all"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::All));
        },
    )
    .on(|s| s.model.filter == Filter::All),
    act(
        "filter-waiting",
        Group::Sessions,
        "",
        &["filter", "filter-waiting"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Waiting));
        },
    )
    .on(|s| s.model.filter == Filter::Waiting),
    act(
        "filter-running",
        Group::Sessions,
        "",
        &["filter", "filter-running"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Running));
        },
    )
    .on(|s| s.model.filter == Filter::Running),
    act(
        "filter-idle",
        Group::Sessions,
        "",
        &["filter", "filter-idle"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Idle));
        },
    )
    .on(|s| s.model.filter == Filter::Idle),
    act(
        "filter-archived",
        Group::Sessions,
        "",
        &["filter", "filter-archived"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Filter(Filter::Archived));
        },
    )
    .on(|s| s.model.filter == Filter::Archived),
    act(
        "tabs-switch",
        Group::Sessions,
        "mod+e",
        &["tabs"],
        &[],
        |s, tx| {
            let to = match s.model.tab {
                Tab::Chats => Tab::Code,
                Tab::Code => Tab::Chats,
            };
            s.send(tx.clock(), Event::Tab(to));
        },
    ),
    act(
        "row-fold",
        Group::Sessions,
        "",
        &["more", "more-fold"],
        &[CAN_FOLD],
        |s, tx| {
            if let Some(key) = s.at_row.clone() {
                s.send(tx.clock(), Event::Fold(key));
            }
        },
    ),
    act(
        "row-up",
        Group::Sessions,
        "alt+up",
        &["more", "more-up"],
        &[HERE, CAN_GO_UP],
        |s, tx| go(s, tx, false),
    ),
    act(
        "row-down",
        Group::Sessions,
        "alt+down",
        &["more", "more-down"],
        &[HERE, CAN_GO_DOWN],
        |s, tx| go(s, tx, true),
    ),
    act(
        "sessions-reload",
        Group::Sessions,
        "mod+r",
        &["more", "more-reload"],
        &[],
        |s, tx| {
            s.send(tx.clock(), Event::Again(Read::Sessions));
        },
    ),
    act(
        "conversation-latest",
        Group::Conversation,
        "mod+down",
        &["talk-more", "talk-latest"],
        &[CONVERSATION, AWAY],
        |s, tx| {
            if let Some(key) = &s.model.open {
                tx.scroll_to_bottom(talk_key(key));
            }
        },
    ),
    act(
        "conversation-reload",
        Group::Conversation,
        "mod+shift+r",
        &["talk-more", "talk-reload"],
        &[CONVERSATION],
        |s, tx| {
            if let Some(key) = s.model.open.clone() {
                s.send(tx.clock(), Event::Again(Read::Conversation(key)));
            }
        },
    ),
    act(
        "conversation-summary",
        Group::Conversation,
        "mod+i",
        &["talk-more", "talk-summary"],
        &[CONVERSATION],
        |s, tx| {
            if let Some(key) = s.model.open.clone() {
                s.look_at(tx.clock(), &key, "talk-more".into());
            }
        },
    ),
    act(
        "conversation-github",
        Group::Conversation,
        "",
        &["talk-more", "talk-github"],
        &[CONVERSATION, PROJECT, GITHUB_HERE],
        |s, tx| {
            if let Some(project) = project(s) {
                s.open_github(tx.clock(), project);
            }
        },
    ),
    act(
        "nav-back",
        Group::Conversation,
        "mod+[",
        &["back"],
        &[BEFORE],
        |s, tx| {
            s.send(tx.clock(), Event::Back);
        },
    ),
    act(
        "nav-forward",
        Group::Conversation,
        "mod+]",
        &["forward"],
        &[AFTER],
        |s, tx| {
            s.send(tx.clock(), Event::Forward);
        },
    ),
    act(
        "connection-pick",
        Group::Connection,
        "",
        &["connections"],
        &[OTHERS],
        |_, tx| tx.focus_next_in("connections", true),
    ),
    act(
        "connection-retry",
        Group::Connection,
        "",
        &["more", "more-connection-retry"],
        &[REFUSED],
        |s, tx| {
            s.send(tx.clock(), Event::Connect(s.model.connection));
        },
    ),
    act(
        "host-open",
        Group::Connection,
        "",
        &["more", "more-host-open"],
        &[NOT_OPENING, CLOSED_HOST],
        |s, tx| {
            s.send(tx.clock(), Event::OpenHost);
        },
    ),
    act(
        "search",
        Group::Window,
        "mod+k",
        &["search"],
        &[],
        |s, tx| look_for(s, tx, false),
    ),
    act(
        "sidebar",
        Group::Window,
        "mod+b",
        &["sidebar-toggle"],
        &[],
        |s, _| {
            s.peek = None;
            s.sidebar_hidden = !s.sidebar_hidden;
        },
    ),
    act(
        "undo",
        Group::Window,
        "mod+z",
        &["more", "more-undo"],
        &[DONE],
        |s, tx| {
            if let Some(id) = last_done(s) {
                s.send(tx.clock(), Event::Undo(id));
            }
        },
    ),
    act("help", Group::Window, "mod+/", &["help"], &[], |s, _| {
        s.surface = Some(Surface::Help)
    }),
];

pub fn find(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// The menu whose trigger is keyed `trigger`.
pub fn menu(trigger: &str) -> Vec<&'static Action> {
    let here = |a: &&Action| a.path.len() == 2 && a.path[0] == trigger;
    ACTIONS.iter().filter(here).collect()
}

/// Whether a text has every word of `query`, whatever the accents and the case.
pub fn has_words(query: &str) -> impl Fn(&str) -> bool {
    let query: String = query.chars().map(plain).collect();
    move |text| {
        query
            .split_whitespace()
            .all(|w| Fold::default().contains(text, w))
    }
}

/// The actions with every word of `query` in their name or explanation; the ones with all of them in the name come first.
pub fn search(i: &I18n, query: &str) -> Vec<&'static Action> {
    let all = has_words(query);
    let mut found: Vec<_> = ACTIONS
        .iter()
        .filter(|a| all(&format!("{} {}", a.name(i), a.help(i))))
        .collect();
    found.sort_by_key(|a| !all(&a.name(i)));
    found
}

/// [`Fold`] finds `sessão` for `sessao`, but takes an accent that was typed at its word; here a wrong one must not hide anything. It is enough for
/// the languages of the interface.
fn plain(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    }
}
