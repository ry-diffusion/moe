//! The artifacts of the open conversation, and the one its pane shows (`moe-ui`, `artifacts.rs`).

use moe_core::Artifact;
use moe_core::tiles::Pane;
use moe_proto::Item;

use crate::app::State;
use crate::panel;

/// Each with its place among the items, in the order they were made. One an older Host only names is left out: there is nothing to show of it.
pub fn all(s: &State) -> Vec<(usize, &Artifact)> {
    let talk = s.model.conversation().and_then(|(_, f)| f.load.shown());
    let Some(talk) = talk else { return Vec::new() };
    let window = talk.window();
    let items = (0..window.len()).filter_map(|at| match window.get(at)? {
        Item::Artifact { id, version } => Some((at, talk.artifact(id, *version)?)),
        _ => None,
    });
    items.collect()
}

/// The one the pane shows: what was chosen, in the version that was or in its newest, or else the last one made.
pub fn shown(s: &State) -> Option<(usize, &Artifact)> {
    let all = all(s);
    let chosen = panel::layout(s).and_then(|l| l.artifact.as_ref());
    let chosen = chosen.and_then(|(id, version)| {
        let mut newest = all.iter().rev().filter(|(_, a)| a.id == *id);
        newest.find(|(_, a)| version.is_none_or(|v| v == a.version))
    });
    chosen.or(all.last()).copied()
}

/// The newest of each, the last one made first: what can be switched to.
pub fn newest(s: &State) -> Vec<&Artifact> {
    let mut out: Vec<&Artifact> = Vec::new();
    for (_, a) in all(s).into_iter().rev() {
        if !out.iter().any(|b| b.id == a.id) {
            out.push(a);
        }
    }
    out
}

/// The versions of the one on screen, the newest first.
pub fn versions(s: &State) -> Vec<u32> {
    let Some((_, now)) = shown(s) else {
        return Vec::new();
    };
    let mut out: Vec<u32> = Vec::new();
    for (_, a) in all(s).into_iter().rev().filter(|(_, a)| a.id == now.id) {
        if !out.contains(&a.version) {
            out.push(a.version);
        }
    }
    out
}

/// Shows this one beside the conversation, in its newest version without one.
pub fn show(s: &mut State, id: String, version: Option<u32>) {
    if let Some(l) = panel::layout_mut(s) {
        l.artifact = Some((id, version));
        panel::show(s, Pane::Artifact);
    }
}
