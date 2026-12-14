//! Where the chibis (card #626) live in the shell: the working line, the last answer, the sidebar footer and the
//! empty screen. The drawing and the state machine are in `moe_ui::avatar`; this file decides *which* character and
//! *which mood*, from what the session is doing, and keeps one live view per place so only the newest answer animates.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{AnyElement, AppContext as _, Context, Entity, Hsla, IntoElement as _};
use moe_core::Item;
use moe_proto::SessionRead;
use moe_ui::avatar::{AvatarView, Character, Mood, still};

use crate::app::Moe;

/// A place an avatar can be on screen; each has its own live view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    Hero,
    Footer,
    /// Beside the newest answer of a session.
    Voice(u64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Quiet,
    Thinking,
    Speaking,
}

/// What the shell remembers of a session between two renders, to tell an edge from a level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Memory {
    working: bool,
    /// Index and length of the newest answer text.
    voice: Option<(usize, usize)>,
    phase: Phase,
}

/// What a render sees of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    pub working: bool,
    pub voice: Option<(usize, usize)>,
    /// The newest item is that answer (no tool, thought or card after it).
    pub voice_is_last: bool,
    /// The turn that just ended ended in an error card.
    pub errored: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cue {
    Mood(Mood),
    Speak(usize),
}

/// The cues to give the avatars of a session now: thinking while it works, the mouth as text grows, happy when a turn
/// ends well, sad when it ends in an error. Nothing for a session that is merely open.
pub(crate) fn drive(m: &mut Memory, now: Seen) -> Vec<Cue> {
    let mut out = Vec::new();
    if now.working {
        let grew = match (m.voice, now.voice) {
            (Some((i, l)), Some((j, k))) if i == j => k.saturating_sub(l),
            (_, Some((_, k))) => k,
            _ => 0,
        };
        if grew > 0 && now.voice_is_last {
            out.push(Cue::Speak(grew));
            m.phase = Phase::Speaking;
        } else if m.phase == Phase::Quiet || (m.phase == Phase::Speaking && !now.voice_is_last) {
            out.push(Cue::Mood(Mood::Thinking));
            m.phase = Phase::Thinking;
        }
    } else if m.working {
        out.push(Cue::Mood(if now.errored { Mood::Sad } else { Mood::Happy }));
        m.phase = Phase::Quiet;
    }
    m.working = now.working;
    m.voice = now.voice;
    out
}

/// Moe and Fujoshi are drawn; any other bot keeps its letter or emoji.
pub(crate) fn is_chibi(bot: &str) -> bool {
    let b = bot.trim().trim_start_matches('@');
    b.eq_ignore_ascii_case("moe") || b.eq_ignore_ascii_case("fujoshi")
}

#[derive(Default)]
pub(crate) struct Avatars {
    views: RefCell<HashMap<Slot, Entity<AvatarView>>>,
    memory: RefCell<HashMap<u64, Memory>>,
    /// The slots drawn in the current frame and their size, to pick the one that animates (card #636).
    shown: RefCell<Vec<(Slot, f32)>>,
}

/// With several chibis on screen only one animates (blinks, tilts, dreams): the biggest; on a tie the one of a
/// conversation (its answer) beats the footer. Active moods (thinking, speaking, happy, sad) are
/// not affected: parking only holds the rest frame.
pub(crate) fn lead(shown: &[(Slot, f32)]) -> Option<Slot> {
    let rank = |s: Slot| match s {
        Slot::Hero => 3,
        Slot::Voice(_) => 2,
        Slot::Footer => 1,
    };
    shown.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1).then(rank(a.0).cmp(&rank(b.0)))).map(|(s, _)| s)
}

impl Moe {
    /// The live view for `slot`, created on first use. `who` and `accent` follow the conversation.
    pub(super) fn avatar_view(&self, slot: Slot, who: Character, accent: Hsla, size: f32, cx: &mut Context<Self>) -> Entity<AvatarView> {
        {
            let mut shown = self.avatars.shown.borrow_mut();
            if shown.is_empty() {
                // First chibi of the frame: once the frame is built, see who leads.
                let this = cx.entity();
                cx.defer(move |cx| {
                    this.update(cx, |m, cx| m.avatar_lead(cx));
                });
            }
            shown.retain(|(s, _)| *s != slot);
            shown.push((slot, size));
        }
        let existing = self.avatars.views.borrow().get(&slot).cloned();
        if let Some(v) = existing {
            v.update(cx, |v, cx| v.set_character(who, accent, cx));
            return v;
        }
        let v = cx.new(|cx| AvatarView::new(who, accent, size, cx));
        // A view born mid-turn starts where the turn is; the empty screen greets you.
        let start = match slot {
            Slot::Hero => Some(Mood::Happy),
            Slot::Voice(sid) => match self.avatars.memory.borrow().get(&sid).map(|m| m.phase) {
                Some(Phase::Thinking) => Some(Mood::Thinking),
                Some(Phase::Speaking) => Some(Mood::Speaking),
                _ => None,
            },
            Slot::Footer => None,
        };
        if let Some(m) = start {
            v.update(cx, |v, cx| v.set_mood(m, cx));
        }
        self.avatars.views.borrow_mut().insert(slot, v.clone());
        v
    }

    /// Starts a frame's count of the chibis on screen (call at the top of the shell's render).
    pub(super) fn avatar_frame(&self) {
        self.avatars.shown.borrow_mut().clear();
    }

    /// Parks every live chibi but the lead of the frame that was just drawn.
    fn avatar_lead(&self, cx: &mut Context<Self>) {
        let lead = lead(&self.avatars.shown.borrow());
        let views: Vec<_> = self.avatars.views.borrow().iter().map(|(s, v)| (*s, v.clone())).collect();
        for (slot, v) in views {
            v.update(cx, |v, cx| v.set_parked(Some(slot) != lead, cx));
        }
    }

    /// Feeds a session's state to its avatars (call once per render of that session).
    pub(super) fn avatar_sync(&self, s: &dyn SessionRead, cx: &mut Context<Self>) {
        let sid = s.id();
        let win = self.items_of(s);
        let n = win.len();
        let voice_idx = (0..n).rev().find(|&i| matches!(win.get(i), Some(Item::Agent { .. } | Item::BotReply { .. })));
        let voice = voice_idx.and_then(|i| match win.get(i) {
            Some(Item::Agent { text, .. } | Item::BotReply { text, .. }) => Some((i, text.len())),
            _ => None,
        });
        let last_user = (0..n).rev().find(|&i| matches!(win.get(i), Some(Item::User { system: None, .. }))).unwrap_or(0);
        let errored = (last_user..n).any(|i| matches!(win.get(i), Some(Item::Error { .. })));
        let seen = Seen { working: s.working(), voice, voice_is_last: voice_idx.is_some_and(|i| i + 1 == n), errored };
        let cues = drive(self.avatars.memory.borrow_mut().entry(sid).or_default(), seen);
        if let Some(v) = self.avatars.views.borrow().get(&Slot::Voice(sid)).cloned() {
            for cue in &cues {
                v.update(cx, |v, cx| match *cue {
                    Cue::Mood(m) => v.set_mood(m, cx),
                    Cue::Speak(n) => v.speak(n, cx),
                });
            }
        }
    }

    /// Whether the answer at `idx` is the newest one of the session (the only one whose chibi animates).
    pub(super) fn voice_is_live(&self, s: &dyn SessionRead, idx: usize) -> bool {
        let win = self.items_of(s);
        let n = win.len();
        let Some(last) = (0..n).rev().find(|&i| matches!(win.get(i), Some(Item::Agent { .. } | Item::BotReply { .. }))) else { return false };
        idx == last || (idx < last && (idx..=last).all(|i| matches!(win.get(i), Some(Item::Agent { .. }))))
    }

    /// The avatar beside an answer: live (animating) for the newest answer of a session, a still frame for the rest.
    pub(super) fn voice_avatar(&self, sid: u64, live: bool, who: Character, accent: Hsla, size: f32, cx: &mut Context<Self>) -> AnyElement {
        if live {
            let v = self.avatar_view(Slot::Voice(sid), who, accent, size, cx);
            return v.into_any_element();
        }
        still(who, Mood::Idle, accent, size).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(working: bool, voice: Option<(usize, usize)>, last: bool) -> Seen {
        Seen { working, voice, voice_is_last: last, errored: false }
    }

    #[test]
    fn a_turn_thinks_then_speaks_then_is_happy() {
        let mut m = Memory::default();
        assert_eq!(drive(&mut m, seen(true, None, false)), vec![Cue::Mood(Mood::Thinking)]);
        assert_eq!(drive(&mut m, seen(true, None, false)), vec![], "no repeat while nothing changes");
        assert_eq!(drive(&mut m, seen(true, Some((3, 10)), true)), vec![Cue::Speak(10)]);
        assert_eq!(drive(&mut m, seen(true, Some((3, 25)), true)), vec![Cue::Speak(15)], "only the new text");
        assert_eq!(drive(&mut m, seen(true, Some((3, 25)), false)), vec![Cue::Mood(Mood::Thinking)], "a tool after the text: thinking again");
        assert_eq!(drive(&mut m, seen(false, Some((3, 25)), false)), vec![Cue::Mood(Mood::Happy)]);
        assert_eq!(drive(&mut m, seen(false, Some((3, 25)), false)), vec![], "idle sessions get no cues");
    }

    #[test]
    fn an_error_makes_her_sad() {
        let mut m = Memory::default();
        drive(&mut m, seen(true, None, false));
        let out = drive(&mut m, Seen { errored: true, ..seen(false, None, false) });
        assert_eq!(out, vec![Cue::Mood(Mood::Sad)]);
    }

    #[test]
    fn opening_a_finished_session_cues_nothing() {
        let mut m = Memory::default();
        assert_eq!(drive(&mut m, seen(false, Some((5, 400)), true)), Vec::<Cue>::new());
    }

    #[test]
    fn only_moe_and_fujoshi_are_drawn() {
        assert!(is_chibi("Moe") && is_chibi("@fujoshi") && is_chibi(" FUJOSHI "));
        assert!(!is_chibi("Kira"));
        assert_eq!(Character::of_bot("Fujoshi"), Character::Fujoshi);
        assert_eq!(Character::of_bot("Moe"), Character::Moe);
    }

    #[test]
    fn the_biggest_chibi_leads_and_a_conversation_beats_the_footer() {
        assert_eq!(lead(&[]), None);
        assert_eq!(lead(&[(Slot::Footer, 26.), (Slot::Hero, 144.)]), Some(Slot::Hero));
        assert_eq!(lead(&[(Slot::Footer, 30.), (Slot::Voice(3), 30.)]), Some(Slot::Voice(3)));
        assert_eq!(lead(&[(Slot::Footer, 26.)]), Some(Slot::Footer));
    }

    /// Hero and footer are both on the empty screen: only the big one blinks; the footer holds its rest frame.
    #[gpui::test]
    fn with_two_chibis_in_view_only_one_animates(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let get = |slot| m.read_with(vcx, |m, _| m.avatars.views.borrow().get(&slot).cloned());
        let (hero, footer) = (get(Slot::Hero).expect("hero chibi"), get(Slot::Footer).expect("footer chibi"));
        assert!(!hero.read_with(vcx, |v, _| v.is_parked()) && footer.read_with(vcx, |v, _| v.is_parked()), "the big one leads");
        // The hero greets (happy), so the footer is the idle one here: it must hold still all through.
        let (h0, f0) = (hero.read_with(vcx, |v, _| v.frames()), footer.read_with(vcx, |v, _| v.frames()));
        for _ in 0..(40 * 15) {
            vcx.executor().advance_clock(Duration::from_millis(66));
            vcx.run_until_parked();
        }
        let (h1, f1) = (hero.read_with(vcx, |v, _| v.frames()) - h0, footer.read_with(vcx, |v, _| v.frames()) - f0);
        assert!(h1 > 10, "the lead blinks and tilts: {h1}");
        assert!(f1 <= 20, "the parked one only settles, got {f1} frames");
        assert!(footer.read_with(vcx, |v, _| v.is_resting()), "and holds its rest frame");
    }

    /// The footer carries a live chibi where the letter used to be, and it is the only thing ticking on an idle screen.
    #[gpui::test]
    fn the_footer_chibi_is_alive_and_stops_under_reduce_motion(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let footer = m.read_with(vcx, |m, _| m.avatars.views.borrow().get(&Slot::Footer).cloned()).expect("footer chibi");
        // On the empty screen the hero leads and the footer is parked, but it still reacts: a finished turn makes it happy.
        footer.update(vcx, |v, cx| v.set_mood(Mood::Happy, cx));
        let f0 = footer.read_with(vcx, |v, _| v.frames());
        for _ in 0..60 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        let f1 = footer.read_with(vcx, |v, _| v.frames());
        assert!((54..=66).contains(&(f1 - f0)), "an active mood runs at about 30 fps, got {} frames in 2 s", f1 - f0);
        vcx.update(|_, cx| moe_ui::motion::Motion::set_reduce(cx, true));
        footer.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let f2 = footer.read_with(vcx, |v, _| v.frames());
        for _ in 0..30 {
            vcx.executor().advance_clock(Duration::from_millis(66));
            vcx.run_until_parked();
        }
        assert!(footer.read_with(vcx, |v, _| v.frames()) - f2 <= 1, "Reduce motion: no timer, no redraw");
    }

    /// A pointer over the footer mascot makes it hop once, even while it is parked; under Reduce motion nothing moves.
    #[gpui::test]
    fn hovering_the_footer_mascot_hops_it_once(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        let footer = m
            .read_with(vcx, |m, _| {
                m.avatars.views.borrow().get(&Slot::Footer).cloned()
            })
            .expect("footer mascot");
        assert!(
            footer.read_with(vcx, |v, _| v.is_parked()),
            "the hero leads, the footer is parked"
        );
        let f0 = footer.read_with(vcx, |v, _| v.frames());
        footer.update(vcx, moe_ui::avatar::AvatarView::poke);
        for _ in 0..40 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        let hopped = footer.read_with(vcx, |v, _| v.frames()) - f0;
        assert!(
            (5..=14).contains(&hopped),
            "about 10 frames of 33 ms, got {hopped}"
        );
        assert!(
            footer.read_with(vcx, |v, _| v.is_resting()),
            "and back to the rest frame"
        );
        vcx.update(|_, cx| moe_ui::motion::Motion::set_reduce(cx, true));
        footer.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let f1 = footer.read_with(vcx, |v, _| v.frames());
        footer.update(vcx, moe_ui::avatar::AvatarView::poke);
        for _ in 0..20 {
            vcx.executor().advance_clock(Duration::from_millis(33));
            vcx.run_until_parked();
        }
        assert_eq!(
            footer.read_with(vcx, |v, _| v.frames()),
            f1,
            "Reduce motion: no hop"
        );
    }
}
