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

/// "512 B", "1.5 KB", "3.0 GB": a byte count for a person.
pub fn fmt_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024. && i < U.len() - 1 {
        v /= 1024.;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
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
