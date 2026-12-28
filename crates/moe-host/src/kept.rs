//! The sessions of a Host, each with the copy that was last published of it (card MOE-1253): most are archived and never change, and to copy
//! them all took most of the actor's time while an agent worked.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::session::Session;

/// A session and its published copy, which falls with the first borrow that may change it.
pub struct Kept {
    session: Session,
    copy: OnceLock<Arc<Session>>,
    rev: u64,
}

fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Kept {
    /// Another one after each borrow that may change it, and of no other session.
    pub(crate) const fn rev(&self) -> u64 {
        self.rev
    }

    pub(crate) fn published(&self) -> Arc<Session> {
        self.copy.get_or_init(|| Arc::new(self.session.read_copy())).clone()
    }
}

impl From<Session> for Kept {
    fn from(session: Session) -> Self {
        Self { session, copy: OnceLock::new(), rev: next() }
    }
}

impl Deref for Kept {
    type Target = Session;
    fn deref(&self) -> &Session {
        &self.session
    }
}

impl DerefMut for Kept {
    fn deref_mut(&mut self) -> &mut Session {
        self.copy.take();
        self.rev = next();
        &mut self.session
    }
}

#[derive(Default)]
pub struct Sessions(Vec<Kept>);

impl Sessions {
    pub fn push(&mut self, session: Session) {
        self.0.push(session.into());
    }

    pub fn insert(&mut self, at: usize, session: impl Into<Kept>) {
        self.0.insert(at, session.into());
    }

    pub fn extend(&mut self, sessions: impl IntoIterator<Item = Session>) {
        self.0.extend(sessions.into_iter().map(Kept::from));
    }
}

impl FromIterator<Session> for Sessions {
    fn from_iter<T: IntoIterator<Item = Session>>(sessions: T) -> Self {
        Self(sessions.into_iter().map(Kept::from).collect())
    }
}

impl From<Vec<Session>> for Sessions {
    fn from(sessions: Vec<Session>) -> Self {
        sessions.into_iter().collect()
    }
}

impl Deref for Sessions {
    type Target = Vec<Kept>;
    fn deref(&self) -> &Vec<Kept> {
        &self.0
    }
}

impl DerefMut for Sessions {
    fn deref_mut(&mut self) -> &mut Vec<Kept> {
        &mut self.0
    }
}

impl<'a> IntoIterator for &'a Sessions {
    type Item = &'a Kept;
    type IntoIter = std::slice::Iter<'a, Kept>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a mut Sessions {
    type Item = &'a mut Kept;
    type IntoIter = std::slice::IterMut<'a, Kept>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}
