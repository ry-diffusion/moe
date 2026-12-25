//! What can be pressed in this window, by key, for the rules of every screen (`moe_kit::check`). A button of an action of the registry is known by
//! its place there. Any other is here, and a new one comes here too: a button that is in neither stops the tests.

use moe_kit::check::Part;

use crate::actions::ACTIONS;

/// Buttons that answer what is open, or do to one row what an action does to another. The whole key.
const OTHERS: &[Part] = &[
    Part::new("card-close"),
    // The X of every dialog.
    Part::new("close"),
    // The questions and the dialogs.
    Part::new("delete-no"),
    Part::new("delete-yes"),
    Part::new("replace-no"),
    Part::new("replace-yes"),
    Part::new("remove-project-no"),
    Part::new("remove-project-yes"),
    Part::new("project-cancel"),
    Part::new("project-save"),
    Part::new("project-icon-pick"),
    Part::new("project-icon-auto"),
    Part::new("group-cancel"),
    Part::new("group-save"),
    Part::new("github-preview"),
    Part::new("github-on"),
    Part::new("github-off"),
    Part::new("github-save"),
    Part::new("move-pinned"),
    Part::new("move-none"),
    // Asking again for what did not come.
    Part::new("sessions-retry"),
    Part::new("projects-retry"),
    Part::new("conversation-retry"),
    Part::new("cards-retry"),
    Part::new("read-retry"),
    Part::new("github-retry"),
    Part::new("dry-run-retry"),
    // An action of the registry in another place.
    Part::new("connection-retry"),
    Part::new("connection-open"),
    Part::new("bulk-archive"),
    Part::new("bulk-delete"),
    Part::new("latest"),
];

/// The same, one for each of many: how the key starts.
const MANY: &[Part] = &[
    // The arrows on the row do the same.
    Part::small("fold-"),
    Part::new("project-more-"),
    Part::new("group-more-"),
    Part::new("new-in-"),
    Part::theirs("branch-"),
    Part::theirs("switch-"),
    Part::theirs("move-group-"),
    Part::theirs("connection-"),
    Part::new("undo-"),
    Part::new("dismiss-"),
    Part::theirs("told-"),
];

/// The part with this key. Its name is from the source, so it can be logged: the key has folders and branches in it.
pub fn part(key: &str) -> Option<Part> {
    let mut places = ACTIONS.iter().flat_map(|a| a.path);
    let action = places.find(|p| **p == key).map(|p| Part::new(p));
    let one = || OTHERS.iter().find(|p| p.name == key).copied();
    let many = || MANY.iter().find(|p| key.starts_with(p.name)).copied();
    action.or_else(one).or_else(many)
}
