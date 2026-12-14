//! The plugin boundary of toasts: the wasmtime-generated notification types become the neutral ones in `moe_core::notice`
//! (which `moe_ui::toast` holds). Every variant is matched, no catch-all, so a new WIT variant fails to compile here instead of
//! being drawn wrong.

use moe_core::notice::{Button, Color, NoteOp, Notification, Progress};
use moe_plugins::wit_ui;

pub fn color(c: wit_ui::Color) -> Color {
    match c {
        wit_ui::Color::Accent => Color::Accent,
        wit_ui::Color::Red => Color::Red,
        wit_ui::Color::Amber => Color::Amber,
        wit_ui::Color::Green => Color::Green,
        wit_ui::Color::Muted => Color::Muted,
    }
}

pub fn progress(p: wit_ui::Progress) -> Progress {
    match p {
        wit_ui::Progress::None => Progress::None,
        wit_ui::Progress::Indeterminate => Progress::Indeterminate,
        wit_ui::Progress::Fraction(f) => Progress::Fraction(f),
    }
}

pub fn notification(n: wit_ui::Notification) -> Notification {
    let wit_ui::Notification { title, body, color: c, progress: p, sticky, buttons } = n;
    Notification {
        title,
        body,
        color: color(c),
        progress: progress(p),
        sticky,
        buttons: buttons.into_iter().map(|b| Button { label: b.label, action: b.action }).collect(),
    }
}

pub fn note_op(op: moe_plugins::NoteOp) -> NoteOp {
    match op {
        moe_plugins::NoteOp::Set { plugin, id, n } => NoteOp::Set { plugin, id, n: notification(n) },
        moe_plugins::NoteOp::Dismiss { plugin, id } => NoteOp::Dismiss { plugin, id },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toast::{Route, route};

    #[test]
    fn conversion_keeps_every_field_and_route_follows() {
        let wit = |progress, buttons| wit_ui::Notification { title: "T".into(), body: Some("b".into()), color: wit_ui::Color::Amber, progress, sticky: true, buttons };
        let n = notification(wit(wit_ui::Progress::Fraction(0.25), vec![]));
        assert_eq!((n.title.as_str(), n.body.as_deref(), n.color, n.progress, n.sticky, n.buttons.len()), ("T", Some("b"), Color::Amber, Progress::Fraction(0.25), true, 0));
        assert_eq!(route(&n, true), Route::Bar, "progress without buttons: the bar (ADR 0059)");
        let with_button = notification(wit(wit_ui::Progress::Indeterminate, vec![wit_ui::Button { label: "Open".into(), action: "open".into() }]));
        assert_eq!(with_button.buttons, [Button { label: "Open".into(), action: "open".into() }]);
        assert_eq!(route(&with_button, true), Route::Toast, "buttons stay a toast");
        assert_eq!(progress(wit_ui::Progress::None), Progress::None);
        assert_eq!(progress(wit_ui::Progress::Indeterminate), Progress::Indeterminate);
        for (w, c) in [(wit_ui::Color::Accent, Color::Accent), (wit_ui::Color::Red, Color::Red), (wit_ui::Color::Green, Color::Green), (wit_ui::Color::Muted, Color::Muted)] {
            assert_eq!(color(w), c);
        }
        let op = note_op(moe_plugins::NoteOp::Dismiss { plugin: "p".into(), id: "i".into() });
        assert_eq!(op, NoteOp::Dismiss { plugin: "p".into(), id: "i".into() });
    }
}
