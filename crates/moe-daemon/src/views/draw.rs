//! The pages agents draw in (ADR 0230): one for each agent and design, in the engine of the views and with no window. None is a view, so
//! nobody is shown it, and it takes the place of none. What the person sees of it comes by the live session of the file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Engine, Opened, SIZE, Slot, Views, heard, lock};

/// Each is the editor whole: with one more, the one unused the longest goes.
const PAGES: usize = 4;
/// Without a call, it goes.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// A command that takes longer is not waited for.
const ANSWER: Duration = Duration::from_secs(60);
/// Of an answer that comes at once: what a script says has an end.
const PIECE: usize = 1 << 19;
/// A design of the largest size there is, in base64.
const MOST: usize = 96 << 20;

pub(super) struct Drawn {
    who: String,
    /// What the others know it by.
    name: String,
    path: PathBuf,
    /// The server's copy its page went into.
    copy: String,
    page: u64,
    used: Instant,
    /// Held by the call it answers.
    one: Arc<Mutex<u64>>,
}

impl Drawn {
    fn drawing(&self, engine: Arc<dyn Engine>) -> Drawing {
        Drawing { engine, page: self.page, copy: self.copy.clone(), moved: false, one: self.one.clone() }
    }
}

/// Lets go of the ones that crashed or that nobody uses.
pub(super) fn follow(drawn: &mut Vec<Drawn>, engine: &dyn Engine) {
    drawn.retain(|d| {
        let stays = Arc::strong_count(&d.one) > 1 || (d.used.elapsed() < IDLE && !engine.crashed(d.page));
        if !stays {
            engine.close(d.page);
        }
        stays
    });
}

/// Who has a copy of a design open.
pub(crate) enum Holder {
    Person,
    /// By its name.
    Agent(String),
}

/// A page an agent draws in, for one call: while this is held, it stays.
pub(crate) struct Drawing {
    engine: Arc<dyn Engine>,
    page: u64,
    pub copy: String,
    /// It was opened for this call, and the page `who` had before it was in another copy.
    pub moved: bool,
    one: Arc<Mutex<u64>>,
}

impl Views {
    /// The page `who` has of the design at `path`.
    pub(crate) fn drawing(&self, who: &str, path: &Path) -> Option<Drawing> {
        let mut state = lock(&self.state);
        let engine = state.engine.clone().filter(|e| !e.gone())?;
        let d = state.drawn.iter_mut().find(|d| d.who == who && d.path == path && !engine.crashed(d.page))?;
        d.used = Instant::now();
        Some(d.drawing(engine))
    }

    /// The same, opened at `door` when there is none.
    pub(crate) fn draw(&self, who: &str, name: &str, path: &Path, door: impl FnOnce() -> Result<Opened, String>) -> Result<Drawing, String> {
        if let Some(there) = self.drawing(who, path) {
            return Ok(there);
        }
        // It starts the editor's server, and the engine: not with the views held.
        let opened = door()?;
        let engine = self.engine()?;
        let mut state = lock(&self.state);
        // It may have been let go since, as it had no page yet.
        let engine = state.engine.get_or_insert(engine).clone();
        // Another call of the same agent may have opened it while this one was at the door. One that crashed is nobody's.
        if let Some(at) = state.drawn.iter().position(|d| d.who == who && d.path == path) {
            if !engine.crashed(state.drawn[at].page) {
                return Ok(state.drawn[at].drawing(engine));
            }
            engine.close(state.drawn.remove(at).page);
        }
        if state.drawn.len() >= PAGES {
            let free = state.drawn.iter().enumerate().filter(|(_, d)| Arc::strong_count(&d.one) == 1).min_by_key(|(_, d)| d.used);
            let at = free.map(|(at, _)| at).ok_or("too many agents draw at the same time: call again in a moment")?;
            engine.close(state.drawn.remove(at).page);
        }
        let page = engine.open(&opened.url, SIZE, Slot::default());
        let one = Arc::new(Mutex::new(0));
        state.drawn.push(Drawn { who: who.into(), name: name.into(), path: path.into(), copy: opened.copy.clone(), page, used: Instant::now(), one: one.clone() });
        let before = state.last.insert((who.into(), path.into()), opened.copy.clone());
        Ok(Drawing { engine, page, moved: before.is_some_and(|b| b != opened.copy), copy: opened.copy, one })
    }

    /// Whether the person was not shown yet that `who` draws in this design. It is said once.
    pub(crate) fn is_news(&self, who: &str, path: &Path) -> bool {
        lock(&self.state).shown.insert((who.into(), path.into()))
    }

    /// View `no` is the one of a design that `who` draws in.
    pub(crate) fn drawn_by(&self, no: u16, who: &str) {
        let mut state = lock(&self.state);
        let Some(view) = state.views.iter_mut().find(|v| v.no == no && v.drawn.as_deref() != Some(who)) else { return };
        view.drawn = Some(who.into());
        drop(state);
        self.changed();
    }

    /// Ends the page `who` has of the design, and it knows that what it drew there and did not save is lost.
    pub(crate) fn let_go(&self, who: &str, path: &Path) {
        self.put_away(who, path);
        lock(&self.state).last.remove(&(who.to_owned(), path.to_path_buf()));
    }

    /// Ends the page `who` has of the design: its next call opens another.
    pub(crate) fn put_away(&self, who: &str, path: &Path) {
        let mut state = lock(&self.state);
        let Some(at) = state.drawn.iter().position(|d| d.who == who && d.path == path) else { return };
        let gone = state.drawn.remove(at);
        if let Some(engine) = &state.engine {
            engine.close(gone.page);
        }
    }

    /// Who besides `who` is in this copy of a design now: the person before any agent, as only they can close a View.
    pub(crate) fn holder(&self, who: &str, copy: &str) -> Option<Holder> {
        let state = lock(&self.state);
        if state.views.iter().any(|v| v.page.is_some() && v.design.is_some() && v.copy == copy) {
            return Some(Holder::Person);
        }
        state.drawn.iter().find(|d| d.who != who && d.copy == copy).map(|d| Holder::Agent(d.name.clone()))
    }
}

impl Drawing {
    /// Asks the page's own channel: `method` with `params`, and what it answers. All of it is data on both ways: the scripts are the same
    /// whatever is asked. What they say has a mark in front, as the engine takes an object that a script says for something to do.
    pub(crate) fn ask(&self, method: &str, params: &Value) -> Result<Value, String> {
        // One at a time, each with its number: what comes late for the one before is not taken for this one's.
        let mut number = lock(&self.one);
        *number += 1;
        let until = Instant::now() + ANSWER;
        let say = |body: &str| heard(self.engine.as_ref(), self.page, self.engine.run(self.page, body), until);
        let asked = Value::from(json!({ "number": *number, "method": method, "params": params }).to_string());
        let ask = format!(
            r#"const said = document.documentElement.dataset;
if (said.moeReady === undefined) return "-";
delete said.moeSaid;
said.moeAsked = {asked};
document.dispatchEvent(new Event("moe-ask"));
return "+";"#
        );
        // A page that is still loading has nobody to hear it.
        while say(&ask) != "+" {
            if self.engine.gone() || self.engine.crashed(self.page) || Instant::now() >= until {
                return Err("the editor did not open".into());
            }
            std::thread::sleep(super::POLL);
        }
        const LENGTH: &str = r#"const said = document.documentElement.dataset;
for (let n = 0; n < 200 && said.moeSaid === undefined; n++) await new Promise((r) => setTimeout(r, 10));
return "+" + (said.moeSaid?.length ?? "");"#;
        let whole = loop {
            if let Some(whole) = say(LENGTH).strip_prefix('+').and_then(|n| n.parse::<usize>().ok()) {
                break whole;
            }
            if self.engine.gone() || self.engine.crashed(self.page) {
                return Err("the editor ended: call again, and it opens the design as the last change left it".into());
            }
            if Instant::now() >= until {
                return Err(format!("no answer after {} s: it may still be done. Read the layers before you ask it again", ANSWER.as_secs()));
            }
        };
        if whole > MOST {
            return Err("the answer is too large".into());
        }
        let (mut all, mut at) = (String::new(), 0);
        while at < whole {
            let piece = say(&format!(r#"return "+" + document.documentElement.dataset.moeSaid.slice({at}, {});"#, at + PIECE));
            all.push_str(piece.strip_prefix('+').filter(|p| !p.is_empty()).ok_or("the editor did not give the whole answer")?);
            at += PIECE;
        }
        match serde_json::from_str::<(bool, Value)>(&all).map_err(|e| e.to_string())? {
            (true, said) => Ok(said),
            (false, why) => Err(why.as_str().map_or_else(|| why.to_string(), str::to_owned)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_engine::wire::{Cast, Input, Size};

    #[derive(Default)]
    struct Closes(Mutex<Vec<u64>>);

    impl Engine for Closes {
        fn gone(&self) -> bool {
            false
        }
        fn size(&self, _: u64, _: Size) {}
        fn input(&self, _: u64, _: Input) {}
        fn watch(&self, _: u64, _: Option<Cast>) {}
        fn shot(&self, _: u64, _: u64) -> Option<(u64, Arc<str>)> {
            None
        }
        fn close(&self, page: u64) {
            lock(&self.0).push(page);
        }
        fn crashed(&self, page: u64) -> bool {
            page == 3
        }
    }

    struct Here(Arc<Closes>);

    impl super::super::Source for Here {
        fn ready(&self) -> bool {
            true
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn two_calls_of_one_agent_at_the_same_time_have_one_page() {
        let views = Views::new(Box::new(Here(Arc::default())));
        let path = Path::new("/p/a.figcraft");
        let opened = || Ok(Opened { url: "http://x/".into(), copy: "f".into() });
        // The second comes, and is done, while the first is still at the door.
        let mut second = None;
        let first = views.draw("a", "A", path, || {
            second = Some(views.draw("a", "A", path, opened)?);
            opened()
        });
        assert!(Arc::ptr_eq(&first.unwrap().one, &second.unwrap().one));
        assert_eq!(lock(&views.state).drawn.len(), 1);
    }

    #[test]
    fn a_page_nobody_draws_in_goes_after_a_while_and_one_at_work_stays() {
        let long_ago = Instant::now().checked_sub(IDLE).expect("the computer is on for longer");
        let of = |page, used| Drawn { who: "a".into(), name: "A".into(), path: "/p/a.figcraft".into(), copy: "f".into(), page, used, one: Arc::default() };
        let mut drawn = vec![of(1, Instant::now()), of(2, long_ago), of(3, Instant::now()), of(4, long_ago)];
        let at_work = drawn[3].one.clone();
        let engine = Closes::default();
        follow(&mut drawn, &engine);
        assert_eq!(*lock(&engine.0), [2, 3]);
        assert_eq!(drawn.iter().map(|d| d.page).collect::<Vec<_>>(), [1, 4]);
        drop(at_work);
        follow(&mut drawn, &engine);
        assert_eq!(*lock(&engine.0), [2, 3, 4]);
    }
}
