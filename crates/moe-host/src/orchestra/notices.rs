//! Which [moe] notices wake the orchestrator at once and which wait for a digest (card #214).
//! Every notice is a turn that rereads the whole context, so routine ones are batched.

use std::path::Path;
use std::time::Duration;

use super::project_key;
use crate::store;

/// Minutes a pending digest waits for a waking notice before it goes alone.
pub const DEFAULT_BATCH_MINUTES: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    Now,
    Later,
}

/// A routine event kept for the digest; a newer one with the same `key` replaces the older.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routine {
    pub key: String,
    pub line: String,
}

/// Whether a card move needs the orchestrator now. `worker_alive`: the card's worker was still
/// open before the move, so a card sent back to building reaches it, not the orchestrator.
pub fn move_wake(
    before: &str,
    after: &str,
    has_note: bool,
    worker_alive: bool,
    urgent_inbox: bool,
) -> Wake {
    let back_unattended = after == "building"
        && matches!(before, "validating" | "ready" | "done")
        && has_note
        && !worker_alive;
    if after == "needs_you" || urgent_inbox || back_unattended {
        Wake::Now
    } else {
        Wake::Later
    }
}

/// "Since the last notice: #145 → done, #202 → validating". Keeps first-seen order, last line per key.
pub fn digest(items: &[Routine]) -> String {
    let mut out: Vec<&Routine> = vec![];
    for r in items {
        match out.iter_mut().find(|o| o.key == r.key) {
            Some(o) => *o = r,
            None => out.push(r),
        }
    }
    format!(
        "Since the last notice: {}",
        out.iter()
            .map(|r| r.line.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// Batching off (`None`): the untouched original text goes out at once (`Err`).
pub fn route(delay: Option<Duration>, full: String) -> Result<Duration, String> {
    delay.ok_or(full)
}

fn batch_setting(project: &Path) -> Option<String> {
    store::setting(&format!("notice_batch:{}", project_key(project)))
}

/// How long routine notices of the project may wait; `None` = send everything at once.
pub fn batch_delay(project: &Path) -> Option<Duration> {
    let mins = store::read("notice minutes", |db| db.setting("role:notice_minutes"))
        .flatten()
        .and_then(|v| v.parse().ok());
    delay_from(batch_setting(project).as_deref(), mins)
}

fn delay_from(stored: Option<&str>, minutes: Option<u64>) -> Option<Duration> {
    (stored != Some("0")).then(|| {
        Duration::from_secs(60 * minutes.filter(|m| *m > 0).unwrap_or(DEFAULT_BATCH_MINUTES))
    })
}

pub fn batching_enabled(project: &Path) -> bool {
    batch_setting(project).as_deref() != Some("0")
}

pub fn set_batching(project: &Path, on: bool) {
    tracing::info!(project = %project.display(), on, "notice batching toggled");
    store::set_setting(
        "notice batch",
        &format!("notice_batch:{}", project_key(project)),
        if on { "1" } else { "0" },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routine_moves_wait() {
        for (b, a) in [
            ("building", "validating"),
            ("validating", "ready"),
            ("ready", "done"),
            ("inbox", "building"),
        ] {
            assert_eq!(
                move_wake(b, a, true, true, false),
                Wake::Later,
                "{b} -> {a}"
            );
        }
    }

    #[test]
    fn actionable_moves_wake() {
        assert_eq!(
            move_wake("validating", "needs_you", true, true, false),
            Wake::Now
        );
        assert_eq!(
            move_wake("validating", "building", true, false, false),
            Wake::Now
        );
        assert_eq!(
            move_wake("ready", "building", true, false, false),
            Wake::Now
        );
        assert_eq!(
            move_wake("building", "inbox", false, false, true),
            Wake::Now
        );
    }

    #[test]
    fn returned_to_a_live_worker_waits() {
        assert_eq!(
            move_wake("validating", "building", true, true, false),
            Wake::Later
        );
        assert_eq!(
            move_wake("building", "inbox", false, false, false),
            Wake::Later
        );
    }

    #[test]
    fn digest_keeps_last_state_per_card_in_first_seen_order() {
        let r = |k: &str, l: &str| Routine {
            key: k.into(),
            line: l.into(),
        };
        let d = digest(&[
            r("#145", "#145 → validating"),
            r("#202", "#202 → validating"),
            r("#145", "#145 → done"),
        ]);
        assert_eq!(d, "Since the last notice: #145 → done, #202 → validating");
    }

    #[test]
    fn batching_off_sends_the_original_text() {
        let full = "card #1 \"t\" moved building → validating".to_string();
        let sent = route(delay_from(Some("0"), None), full.clone()).unwrap_err();
        assert_eq!(sent, full);
        let m =
            crate::moe_cards::moved(&format!("[moe] {sent}")).expect("card-move chip still parses");
        assert_eq!(
            (m.id, m.title.as_str(), m.from.as_str(), m.to.as_str()),
            (1, "t", "building", "validating")
        );
        assert!(route(delay_from(None, None), "x".into()).is_ok());
    }

    #[test]
    fn delay_defaults_and_off() {
        assert_eq!(delay_from(None, None), Some(Duration::from_mins(30)));
        assert_eq!(
            delay_from(Some("1"), Some(5)),
            Some(Duration::from_secs(300))
        );
        assert_eq!(delay_from(None, Some(0)), Some(Duration::from_mins(30)));
        assert_eq!(delay_from(Some("0"), Some(5)), None);
    }
}
