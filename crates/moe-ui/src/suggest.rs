//! The dimmed next-message suggestion of an empty composer: which text it shows and when Tab / → accept it.
//! Claude Code sends one after each turn (`_meta.moe.suggestion`); a fresh session shows a fixed example per
//! language; Codex sends none, so after its turns nothing shows. No extra model call is made for it.

/// What the composer suggests: the agent's guess if it sent one, else the fixed example while the
/// session has no messages yet, else nothing.
pub fn choose<'a>(agent: Option<&'a str>, fresh: bool, example: &'a str) -> Option<&'a str> {
    agent.filter(|s| !s.trim().is_empty()).or_else(|| fresh.then_some(example).filter(|s| !s.is_empty()))
}

/// Tab / → take the suggestion only when there is one, nothing is typed and the "/" popup is closed (it wins).
pub fn accepts(typed: &str, popup_open: bool, suggestion: Option<&str>) -> bool {
    suggestion.is_some() && typed.is_empty() && !popup_open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_suggestion_wins_and_example_only_for_fresh_sessions() {
        assert_eq!(choose(Some("run the tests"), false, "ex"), Some("run the tests"));
        assert_eq!(choose(Some("run the tests"), true, "ex"), Some("run the tests"));
        assert_eq!(choose(None, true, "ex"), Some("ex"));
        assert_eq!(choose(None, false, "ex"), None);
        assert_eq!(choose(Some("  "), false, "ex"), None);
        assert_eq!(choose(None, true, ""), None);
    }

    #[test]
    fn accept_needs_an_empty_composer_and_no_popup() {
        assert!(accepts("", false, Some("x")));
        assert!(!accepts("", false, None));
        assert!(!accepts("a", false, Some("x")));
        assert!(!accepts("", true, Some("x")));
    }
}
