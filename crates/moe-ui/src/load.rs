//! [`Load`]: the state of anything that comes from outside the interface (ADR 0135 item 3). A view matches it exhaustively, so it cannot
//! forget the loading or the failed case.

use rune::machine::Attempt;

/// Why something did not load, in the words the Host used where it gave any.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// The request never reached the Host, or its answer was lost with the connection. Asked again by itself when the connection is back.
    #[error("not connected to the Host")]
    Offline,
    #[error("{0}")]
    Refused(String),
    #[error("the answer has a shape this version cannot read: {0}")]
    Unreadable(String),
}

/// [`Attempt`] fences the answers: only the answer to the attempt the state is waiting for changes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load<T> {
    #[default]
    Idle,
    Loading {
        attempt: Attempt,
    },
    Ready(T),
    /// What was already shown stays while a newer answer is on its way.
    Refreshing {
        shown: T,
        attempt: Attempt,
    },
    Failed {
        error: LoadError,
        shown: Option<T>,
    },
}

impl<T> Load<T> {
    /// Starts (or starts again) a request. What is on screen stays on screen.
    pub fn begin(&mut self, attempt: Attempt) {
        *self = match std::mem::take(self).into_shown() {
            Some(shown) => Load::Refreshing { shown, attempt },
            None => Load::Loading { attempt },
        };
    }

    /// Takes the answer to `attempt`. False, and nothing changes, when the state is not waiting for that attempt.
    pub fn finish(&mut self, attempt: Attempt, answer: Result<T, LoadError>) -> bool {
        if self.waiting_for() != Some(attempt) {
            return false;
        }
        *self = match answer {
            Ok(value) => Load::Ready(value),
            Err(error) => Load::Failed {
                error,
                shown: std::mem::take(self).into_shown(),
            },
        };
        true
    }

    pub fn waiting_for(&self) -> Option<Attempt> {
        match self {
            Load::Loading { attempt } | Load::Refreshing { attempt, .. } => Some(*attempt),
            Load::Idle | Load::Ready(_) | Load::Failed { .. } => None,
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self, Load::Idle)
    }

    pub fn is_offline(&self) -> bool {
        matches!(
            self,
            Load::Failed {
                error: LoadError::Offline,
                ..
            }
        )
    }

    pub fn error(&self) -> Option<&LoadError> {
        match self {
            Load::Failed { error, .. } => Some(error),
            _ => None,
        }
    }

    pub fn shown(&self) -> Option<&T> {
        match self {
            Load::Ready(v) | Load::Refreshing { shown: v, .. } => Some(v),
            Load::Failed { shown, .. } => shown.as_ref(),
            Load::Idle | Load::Loading { .. } => None,
        }
    }

    pub fn shown_mut(&mut self) -> Option<&mut T> {
        match self {
            Load::Ready(v) | Load::Refreshing { shown: v, .. } => Some(v),
            Load::Failed { shown, .. } => shown.as_mut(),
            Load::Idle | Load::Loading { .. } => None,
        }
    }

    fn into_shown(self) -> Option<T> {
        match self {
            Load::Ready(v) | Load::Refreshing { shown: v, .. } => Some(v),
            Load::Failed { shown, .. } => shown,
            Load::Idle | Load::Loading { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::machine::Seq;

    #[test]
    fn a_late_answer_from_an_older_attempt_is_dropped() {
        let mut seq = Seq::new();
        let (old, new) = (seq.next(), seq.next());
        let mut load = Load::default();
        load.begin(old);
        load.begin(new);
        assert!(
            !load.finish(old, Ok("old")),
            "the late answer changes nothing"
        );
        assert_eq!(load, Load::Loading { attempt: new });
        assert!(load.finish(new, Ok("new")));
        assert_eq!(load, Load::Ready("new"));
        assert!(
            !load.finish(old, Err(LoadError::Refused("late".into()))),
            "nor does a late failure"
        );
        assert_eq!(load, Load::Ready("new"));
    }

    #[test]
    fn a_refresh_and_its_failure_keep_what_was_shown() {
        let mut seq = Seq::new();
        let mut load = Load::Ready(1);
        let a = seq.next();
        load.begin(a);
        assert_eq!(
            load,
            Load::Refreshing {
                shown: 1,
                attempt: a
            }
        );
        load.finish(a, Err(LoadError::Refused("no".into())));
        assert_eq!(load.shown(), Some(&1));
        load.begin(seq.next());
        assert_eq!(load.shown(), Some(&1), "trying again keeps it too");
    }
}
