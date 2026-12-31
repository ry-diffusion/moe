//! The person's account, in the page the central server has at /app (card MOE-1387): what it says, and what is asked of it. The session is the
//! cookie of that page, which nothing here can read: the page asks ([`Door`]) and says what came. A window of a computer has no door, and the
//! account is changed in the browser there.

use std::sync::mpsc::{Receiver, Sender, channel};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::app::State;
use crate::model::Event;
use crate::settings::{Page, form};
use crate::writes::ACCOUNT;

/// Asks this of the server: a method, `photo` (the person picks one) or `finger` (Face ID or Touch ID), the path and what goes there. The answer
/// is JSON, or the word the server refused with.
pub type Door = Box<dyn Fn(&str, &str, Option<&str>, Told)>;
pub type Told = Box<dyn FnOnce(Result<String, String>)>;

#[derive(Debug, Deserialize)]
pub struct Me {
    /// `None`: nobody is in.
    pub account: Option<Who>,
    /// The other sites this server takes people from.
    pub offered: Vec<String>,
    #[serde(default)]
    pub ways: Vec<Thing>,
    #[serde(default)]
    pub passkeys: Vec<Thing>,
    #[serde(default)]
    pub devices: Vec<Thing>,
    #[serde(default)]
    pub machines: Vec<Thing>,
}

#[derive(Debug, Deserialize)]
pub struct Who {
    pub id: String,
    pub name: String,
    pub photo: Option<i64>,
    pub owner: bool,
}

/// A way in, a device or a computer. Times are in milliseconds.
#[derive(Debug, Deserialize)]
pub struct Thing {
    pub id: String,
    pub label: String,
    pub at: i64,
    #[serde(default)]
    pub here: bool,
    #[serde(default)]
    pub on: bool,
}

#[derive(Debug, Deserialize)]
pub struct Everybody {
    pub accounts: Vec<Person>,
    pub invites: Vec<Code>,
}

#[derive(Debug, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub owner: bool,
    pub seen: Option<i64>,
    pub codes: Vec<Code>,
}

#[derive(Debug, Deserialize)]
pub struct Code {
    pub id: String,
    pub until: i64,
}

/// A code just made: the server has only its hash, so it is here until the page is left.
#[derive(Debug, Deserialize)]
pub struct Given {
    /// Whose it is. `None`: an invite.
    pub account: Option<String>,
    pub code: String,
}

/// What is asked about before it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loss {
    Computer { id: String, name: String },
    Person { id: String, name: String },
}

/// What an answer is of.
enum Of {
    Me,
    Everybody,
    /// A change, and the start of the names of the fields it took.
    Change(&'static str),
    Out,
}

pub struct Account {
    door: Option<Door>,
    /// This browser can keep a way in by Face ID or Touch ID.
    pub finger: bool,
    /// The page is opened as soon as there is a window: the person came back from another site, where they went from it.
    pub opens: bool,
    pub me: Option<Me>,
    pub everybody: Option<Everybody>,
    pub given: Option<Given>,
    /// The first look did not come, and why.
    pub lost: Option<String>,
    /// A change is on its way. There is one at a time.
    pub busy: bool,
    told: (Sender<Came>, Receiver<Came>),
}

type Came = (Of, Result<String, String>);

impl Default for Account {
    fn default() -> Self {
        Self {
            door: None,
            finger: false,
            opens: false,
            me: None,
            everybody: None,
            given: None,
            lost: None,
            busy: false,
            told: channel(),
        }
    }
}

impl Account {
    pub fn by(&mut self, door: Door) {
        self.door = Some(door);
    }

    pub fn is_here(&self) -> bool {
        self.door.is_some()
    }
}

fn ask(s: &State, of: Of, what: &str, path: &str, body: Option<&str>) {
    let (to, waker) = (s.account.told.0.clone(), s.waker.clone());
    let Some(door) = &s.account.door else { return };
    let told = move |answer| {
        // The window may be gone: nobody is left to tell.
        let _ = to.send((of, answer));
        if let Some(waker) = waker {
            waker();
        }
    };
    door(what, path, body, Box::new(told));
}

/// Reads it again: the page was opened, or something changed.
pub(crate) fn look(s: &mut State) {
    s.account.lost = None;
    ask(s, Of::Me, "GET", "/api/me", None);
}

/// Changes something of it. `fields`: how the names of the fields start whose words went.
pub(crate) fn change(
    s: &mut State,
    fields: &'static str,
    (what, path): (&str, &str),
    body: Option<&str>,
) {
    if !std::mem::replace(&mut s.account.busy, true) {
        ask(s, Of::Change(fields), what, path, body);
    }
}

/// This browser leaves the account.
pub(crate) fn leave(s: &mut State, device: &str) {
    s.account.busy = true;
    let path = format!("/api/devices/{device}");
    ask(s, Of::Out, "DELETE", &path, None);
}

/// The person said yes.
pub(crate) fn lose(s: &mut State, loss: &Loss) {
    let path = match loss {
        Loss::Computer { id, .. } => format!("/api/machines/{id}"),
        Loss::Person { id, .. } => format!("/api/accounts/{id}"),
    };
    change(s, "", ("DELETE", &path), None);
}

fn read<T: DeserializeOwned>(answer: &str) -> Result<T, String> {
    serde_json::from_str(answer).map_err(|error| {
        tracing::warn!(%error, "an answer of the account was not understood");
        "broken".into()
    })
}

/// Before each frame: what came. True when the screen changed.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let mut changed = std::mem::take(&mut s.account.opens);
    if changed {
        form::open(s, now, Some(Page::Account));
        s.settings.inside = true;
    }
    while let Ok((of, answer)) = s.account.told.1.try_recv() {
        changed = true;
        if let Err(no) = took(s, of, answer) {
            // Nobody is in any more: there is one place to come in, and it leads back.
            if no == "out" {
                go(s, "/account?app");
            } else if s.account.me.is_none() {
                s.account.lost = Some(no);
            } else {
                let why = why(s, &no);
                s.send(now, Event::Failed(ACCOUNT, why));
            }
        }
    }
    changed
}

fn took(s: &mut State, of: Of, answer: Result<String, String>) -> Result<(), String> {
    if matches!(of, Of::Change(_) | Of::Out) {
        s.account.busy = false;
    }
    let answer = answer?;
    match of {
        Of::Me => {
            let me: Me = read(&answer)?;
            let owns = me.account.as_ref().ok_or("out")?.owner;
            s.account.me = Some(me);
            if owns {
                ask(s, Of::Everybody, "GET", "/api/accounts", None);
            }
        }
        Of::Everybody => s.account.everybody = Some(read(&answer)?),
        Of::Change(fields) => {
            if !fields.is_empty() {
                s.settings.give_up(fields);
            }
            // Only a code that was made answers with one.
            if let Ok(given) = serde_json::from_str(&answer) {
                s.account.given = Some(given);
            }
            look(s);
        }
        Of::Out => go(s, "/"),
    }
    Ok(())
}

fn go(s: &State, path: &str) {
    if let Some((_, go)) = &s.web {
        go(path);
    }
}

/// Goes to another site to add it as a way in, and comes back to this page.
pub(crate) fn add_way(s: &State, way: &str) {
    ask(s, Of::Everybody, "go", &format!("/go/{way}"), None);
}

/// Why something was refused, in words.
pub(crate) fn why(s: &State, no: &str) -> String {
    const KNOWN: [&str; 9] = [
        "refused", "taken", "passkey", "last", "big", "photo", "name", "gone", "net",
    ];
    let no = if KNOWN.contains(&no) { no } else { "broken" };
    s.i18n.t(&format!("own-no-{no}"))
}
