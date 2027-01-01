//! What "/" and "@" open over the box: the commands, and the files, bots or projects that the Host finds for what was typed. What opens it and
//! how it is ordered are rules of both apps, in [`moe_core::slash`] and [`moe_core::mention`].

use moe_core::{Cmd, mention, slash, suggest};
use rune::machine::{Attempt, Effects};

use crate::columns::Of;
use crate::load::LoadError;
use crate::model::{Effect, Fetch, Model, Patience, Read};
use crate::view::is_group;

/// What was found for "@". One question at a time: what was typed meanwhile is asked when the answer comes.
#[derive(Debug, Default)]
pub struct Names {
    session: String,
    /// What was asked last, and what the names that are here answer.
    query: String,
    of: String,
    found: Fetch<Vec<Cmd>>,
}

/// The line the keyboard is on, for the words that opened the list. `None`: it was closed, until something else is typed.
#[derive(Debug, Default)]
pub struct Pointed {
    of: String,
    at: Option<usize>,
}

/// The list over the box. With no `rows` there is something to say in their place.
#[derive(Debug)]
pub struct Offered {
    pub mark: char,
    pub rows: Vec<Cmd>,
    pub at: usize,
    /// Why there are none.
    pub failed: Option<LoadError>,
}

/// What is being completed: the "/" or "@" at this place of the text, and what follows it up to the caret.
struct Typed<'a> {
    mark: char,
    at: usize,
    query: &'a str,
}

impl Model {
    fn before_caret(&self) -> Option<&str> {
        let text = &self.draft()?.text;
        let here = text.text.get(..text.focus);
        here.filter(|_| text.anchor == text.focus)
    }

    fn typed(&self) -> Option<Typed<'_>> {
        let before = self.before_caret()?;
        let here = &self.boxes.pointed;
        if here.at.is_none() && here.of == before && !before.is_empty() {
            return None;
        }
        let one_word = |(mark, query): (char, _)| Typed {
            mark,
            at: before.len() - str::len(query) - 1,
            query,
        };
        let popup = slash::popup(before).map(one_word);
        let group = self.open.as_deref().and_then(|id| self.session(id));
        if !group.is_some_and(is_group) {
            return popup;
        }
        // The name of a project may have spaces: only the Host knows when it ended.
        let name = |(at, query)| Typed {
            mark: '@',
            at,
            query,
        };
        let command = popup.filter(|t| t.mark == '/');
        command.or_else(|| slash::at_query(before).map(name))
    }

    /// The names that are here for `query`. While its own answer does not come, those of the last one that still fit.
    fn names(&self, query: &str) -> Vec<Cmd> {
        let here = |n: &&Names| Some(&n.session) == self.open.as_ref();
        let Some(n) = self.boxes.names.as_ref().filter(here) else {
            return Vec::new();
        };
        let found = n.found.load.shown().map_or(&[][..], Vec::as_slice);
        if n.of == query {
            return found.to_vec();
        }
        let names: Vec<String> = found.iter().map(|c| c.name.clone()).collect();
        let fit = mention::filter(&names, query);
        let of = |name: &String| found.iter().find(|c| c.name == *name).cloned();
        fit.into_iter().filter_map(of).collect()
    }

    pub fn offered(&self) -> Option<Offered> {
        let typed = self.typed()?;
        let mut failed = None;
        let rows = if typed.mark == '/' {
            let all = self.about.as_ref().map_or(&[][..], |a| &a.commands);
            // Moe's own work on all that is written, so they are offered when "/" starts it.
            let whole = typed.at == 0;
            let own = |c: &Cmd| slash::MOE_COMMANDS.iter().any(|m| m.0 == c.name);
            let all: Vec<Cmd> = all.iter().filter(|c| whole || !own(c)).cloned().collect();
            let fit = slash::filter(&all, typed.query);
            fit.into_iter().cloned().collect()
        } else {
            self.names(typed.query)
        };
        if rows.is_empty() {
            let names = self.boxes.names.as_ref().filter(|_| typed.mark == '@')?;
            failed = names.found.load.error().cloned();
            if failed.is_none() && !names.slow() {
                return None;
            }
        }
        let here = &self.boxes.pointed;
        let same = self.before_caret() == Some(&here.of);
        let at = here.at.filter(|_| same).unwrap_or(0);
        let at = at.min(rows.len().saturating_sub(1));
        Some(Offered {
            mark: typed.mark,
            rows,
            at,
            failed,
        })
    }

    /// Puts the keyboard on this line. `None` closes the list, until something else is typed.
    pub fn point(&mut self, at: Option<usize>) {
        let of = self.before_caret().unwrap_or_default().to_string();
        self.boxes.pointed = Pointed { of, at };
    }

    /// Moves it, from the last line to the first and back.
    pub(crate) fn point_by(&mut self, by: isize) {
        let Some(last) = self.offered().and_then(|o| o.rows.len().checked_sub(1)) else {
            return;
        };
        let at = self.offered().map_or(0, |o| o.at);
        let to = at.checked_add_signed(by).unwrap_or(last);
        self.point(Some(if to > last { 0 } else { to }));
    }

    /// Completes what was typed with this line, and sends nothing: a command may take an argument, and `/clear` is for good.
    pub fn pick(&mut self, at: usize) {
        let Some(name) = self.offered().and_then(|o| o.rows.into_iter().nth(at)) else {
            return;
        };
        let Some((from, mark)) = self.typed().map(|t| (t.at, t.mark)) else {
            return;
        };
        if let Some(draft) = self.draft_mut() {
            draft.text.set_selection(from, draft.text.focus);
            draft.text.insert(&format!("{mark}{} ", name.name));
        }
        self.point(None);
    }

    /// What the agent thinks comes next, or an example in a conversation with nothing in it: shown in the empty box.
    pub fn suggested<'a>(&'a self, example: &'a str) -> Option<&'a str> {
        self.here()?.suggested(example)
    }

    /// Asks for the names when others were typed and nothing is on its way.
    pub(crate) fn look_for_names(&mut self, now: f64) -> Effects<Effect> {
        let query = self.typed().filter(|t| t.mark == '@');
        let query = query.map(|t| t.query.to_string());
        let (Some(query), Some(session)) = (query, self.open.clone()) else {
            // The next "@" may find other files.
            self.boxes.names = None;
            return Effects::none();
        };
        if self.cut_off() {
            return Effects::none();
        }
        if let Some(n) = self.boxes.names.as_ref().filter(|n| n.session == session) {
            let load = &n.found.load;
            let known = n.query == query && !load.is_offline();
            // More letters do not find what fewer did not.
            let none = load.error().is_none()
                && load.shown().is_some_and(Vec::is_empty)
                && query.starts_with(&n.of);
            if load.waiting_for().is_some() || known || none {
                return Effects::none();
            }
        }
        self.ask(now, Read::Names(session, query))
    }
}

impl<'a> Of<'a> {
    /// What its agent thinks comes next, or an example in a conversation with nothing in it: shown in the empty box.
    pub fn suggested(self, example: &'a str) -> Option<&'a str> {
        let said = self.about().as_ref()?.suggestion.as_deref();
        let fresh = self.shown().is_some_and(|c| c.end() == 0);
        suggest::choose(said, fresh, example)
    }
}

impl Names {
    /// The names for `query` were asked for. The old ones stay meanwhile, unless they are of another conversation.
    pub(crate) fn begin<'a>(
        of: &'a mut Option<Self>,
        session: &str,
        query: &str,
    ) -> &'a mut Fetch<Vec<Cmd>> {
        let mut names = of
            .take()
            .filter(|n| n.session == session)
            .unwrap_or_default();
        names.session = session.into();
        names.query = query.into();
        &mut of.insert(names).found
    }

    pub(crate) fn finish(&mut self, attempt: Attempt, names: Result<Vec<Cmd>, LoadError>) -> bool {
        // They answer what was asked last.
        if names.is_ok() && self.found.load.waiting_for() == Some(attempt) {
            self.of.clone_from(&self.query);
        }
        self.found.load.finish(attempt, names)
    }

    pub(crate) fn tick(&mut self, now: f64) -> bool {
        self.found.tick(now)
    }

    pub(crate) fn due(&self) -> Option<f64> {
        self.found.due()
    }

    fn slow(&self) -> bool {
        self.found.load.waiting_for().is_some() && self.found.patience != Patience::Quiet
    }
}

#[cfg(test)]
#[path = "complete_tests.rs"]
mod tests;
