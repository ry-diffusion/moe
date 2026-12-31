//! The files an agent that another one made may change, as the person writes them (MOE-1522).

use moe_core::contract::Contract;
use moe_proto::Command;
use rune::TextEdit;

use crate::app::{State, Surface};
use crate::model::Event;
use crate::project::Asked;

/// The contract of the open conversation, when it has one.
pub(crate) fn open(s: &State) -> Option<&Contract> {
    let of = s.model.session(s.model.open.as_deref()?)?;
    of.place.as_ref()?.contract.as_ref()
}

pub(crate) fn ask(s: &mut State) {
    let Some(files) = open(s).map(|c| c.files.join(", ")) else {
        return;
    };
    s.asked = Asked {
        name: TextEdit::new(files),
        ..Asked::default()
    };
    s.surface = Some(Surface::Contract);
}

/// The files that are written there. None: one of them is not a file or folder of the project.
/// shortcut: a name with a comma cannot be written, until a project has one.
pub(crate) fn typed(s: &State) -> Option<Vec<String>> {
    let all = s.asked.name.text.split(',').map(str::trim);
    let all: Vec<String> = all.filter(|f| !f.is_empty()).map(Into::into).collect();
    Contract::new(&all, &[]).ok().map(|c| c.files)
}

pub(crate) fn save(s: &mut State, now: f64) {
    let (Some(files), Some(session_id)) = (typed(s), s.model.open.clone()) else {
        return;
    };
    s.surface = None;
    if open(s).is_some_and(|c| c.files != files) {
        s.send(
            now,
            Event::Write(Command::SetContract { session_id, files }),
        );
    }
}
