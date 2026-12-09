//! The one place that cuts text with an ellipsis (char-based). Byte-based cutting for the MCP
//! tool replies stays in `app/mcp.rs::cut_text`, which has its own char-boundary test.

/// At most `max` chars of `s` (trimmed), then "…" when something was dropped. Trailing space
/// before the ellipsis is removed.
pub fn cut_chars(s: &str, max: usize) -> String {
    let s = s.trim();
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_none() { head } else { format!("{}…", head.trim_end()) }
}

/// `s` (trimmed) fitting in `max` chars including the ellipsis.
pub fn ellipsize(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max { s.to_string() } else { cut_chars(s, max.saturating_sub(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_chars_counts_chars_not_bytes() {
        assert_eq!(cut_chars("日本語です", 3), "日本語…");
        assert_eq!(cut_chars("  short  ", 10), "short");
        assert_eq!(cut_chars("hello world", 6), "hello…");
        assert_eq!(cut_chars("abc", 0), "…");
        assert_eq!(cut_chars("", 0), "");
    }

    #[test]
    fn ellipsize_includes_the_ellipsis_in_the_budget() {
        assert_eq!(ellipsize("abcdef", 6), "abcdef");
        assert_eq!(ellipsize("abcdefg", 6), "abcde…");
        assert_eq!(ellipsize("é".repeat(30).as_str(), 24).chars().count(), 24);
    }
}
