//! Breaks sender→receiver message loops and spots a pending question (card #160).
//! Pure: `LoopGuard` remembers the last delivered messages per pair; `question` is the
//! heuristic for "this agent message waits for an answer".

use std::collections::{HashMap, VecDeque};

/// A message equal to this many previous ones from the same pair is not delivered.
const REPEATS: usize = 2;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Deliver,
    /// The third identical send: the sender is told to change approach.
    Block,
    /// The fourth and later: a human has to look.
    Escalate,
}

#[derive(Default)]
pub struct LoopGuard {
    last: HashMap<(String, u64), VecDeque<String>>,
    blocked: HashMap<(String, u64), usize>,
}

/// Trimmed, whitespace collapsed, case-folded.
pub fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

impl LoopGuard {
    /// `from` names the sender (a session key, or "moe"); `to` is the receiver's session id.
    pub fn check(&mut self, from: &str, to: u64, msg: &str) -> Verdict {
        let pair = (from.to_string(), to);
        let n = normalize(msg);
        let q = self.last.entry(pair.clone()).or_default();
        if q.len() == REPEATS && q.iter().all(|m| *m == n) {
            let b = self.blocked.entry(pair).or_default();
            *b += 1;
            return if *b == 1 { Verdict::Block } else { Verdict::Escalate };
        }
        self.blocked.remove(&pair);
        if q.len() == REPEATS {
            q.pop_front();
        }
        q.push_back(n);
        Verdict::Deliver
    }
}

const ASKS: [&str; 8] = ["let me know", "which one", "how should i", "should i ", "do you want", "your call", "awaiting your", "waiting for your"];

/// The question or ask a message ends with: its last paragraph when that ends with "?"
/// or contains a clear ask for a decision.
pub fn question(text: &str) -> Option<String> {
    let last = text.trim().rsplit("\n\n").next()?.trim();
    if last.is_empty() {
        return None;
    }
    let l = last.to_lowercase();
    let asks = last.trim_end_matches(['*', '_', ')', '`', ' ']).ends_with('?') || ASKS.iter().any(|a| l.contains(a));
    asks.then(|| last.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_identical_send_is_blocked_and_fourth_escalates() {
        let mut g = LoopGuard::default();
        assert_eq!(g.check("a", 1, "Run  the check"), Verdict::Deliver);
        assert_eq!(g.check("a", 1, "run the CHECK\n"), Verdict::Deliver);
        assert_eq!(g.check("a", 1, "run the check"), Verdict::Block);
        assert_eq!(g.check("a", 1, "run the check"), Verdict::Escalate);
    }

    #[test]
    fn a_different_message_or_pair_resets() {
        let mut g = LoopGuard::default();
        for _ in 0..2 {
            g.check("a", 1, "x");
        }
        assert_eq!(g.check("b", 1, "x"), Verdict::Deliver);
        assert_eq!(g.check("a", 2, "x"), Verdict::Deliver);
        assert_eq!(g.check("a", 1, "y"), Verdict::Deliver);
        assert_eq!(g.check("a", 1, "x"), Verdict::Deliver);
    }

    #[test]
    fn question_heuristic() {
        assert_eq!(question("Did the work.\n\nWhich branch should I use?").as_deref(), Some("Which branch should I use?"));
        assert!(question("Done.\n\nLet me know if you want X.").is_some());
        assert!(question("Is it done? Yes.\n\nAll finished.").is_none());
        assert!(question("   ").is_none());
    }
}
