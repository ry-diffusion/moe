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

/// `/bin/zsh -lc 'cargo test'` or `/bin/zsh -c 'ls'` → `cargo test` / `ls`: the shell wrapper is noise in the UI.
pub fn display_command(c: &str) -> String {
    let Some((exe, args)) = c.split_once(char::is_whitespace) else { return c.to_string() };
    let shell = exe.trim_matches(['\'', '"']).rsplit(['/', '\\']).next().unwrap_or(exe);
    let prefixes: &[&str] = match shell {
        "sh" | "bash" | "zsh" | "fish" | "dash" => &["-lc ", "-c ", "-l -c "],
        "cmd" | "cmd.exe" => &["/D /S /C ", "/d /s /c ", "/C ", "/c "],
        "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe" => &["-Command ", "-NoProfile -Command ", "-NoProfile -NonInteractive -Command "],
        _ => return c.to_string(),
    };
    for prefix in prefixes {
        if let Some(rest) = args.trim_start().strip_prefix(prefix) {
            let r = rest.trim();
            return r.strip_prefix('\'').and_then(|x| x.strip_suffix('\''))
                .or_else(|| r.strip_prefix('"').and_then(|x| x.strip_suffix('"')))
                .unwrap_or(r).to_string();
        }
    }
    c.to_string()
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

/// [`fmt_bytes`] as the language writes it: "2,9 GB" in pt-BR, and a whole number with no decimals ("420 MB").
pub fn fmt_bytes_in(b: u64, lang: moe_i18n::Lang) -> String {
    let said = fmt_bytes(b).replace(".0 ", " ");
    match lang {
        moe_i18n::Lang::PtBr => said.replace('.', ","),
        moe_i18n::Lang::En => said,
    }
}

/// Strips raw inline markdown (`**`, `__`, `` ` ``, leading `# `) from a single-line status
/// snippet and detects legacy `Error:` / `Erro:` prefixes so raw `**Error:**` never leaks.
pub fn clean_status_line(raw: &str) -> (String, bool) {
    let line = raw
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim();
    if line.is_empty() {
        return (String::new(), false);
    }
    let cleaned = line
        .trim_start_matches('#')
        .trim_start()
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    let trimmed = cleaned.trim();
    for prefix in ["Error:", "Erro:", "ERROR:", "ERRO:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (rest.trim().to_string(), true);
        }
    }
    (trimmed.to_string(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_written_as_the_language_writes_numbers() {
        use moe_i18n::Lang::{En, PtBr};
        let gb = 3_113_851_290;
        assert_eq!((fmt_bytes_in(gb, PtBr).as_str(), fmt_bytes_in(gb, En).as_str()), ("2,9 GB", "2.9 GB"));
        assert_eq!((fmt_bytes_in(420 << 20, PtBr).as_str(), fmt_bytes_in(512, En).as_str()), ("420 MB", "512 B"));
    }

    #[test]
    fn clean_status_line_strips_markdown_and_detects_errors() {
        assert_eq!(
            clean_status_line("**Error:** You've hit your 5-hour limit"),
            ("You've hit your 5-hour limit".into(), true)
        );
        assert_eq!(
            clean_status_line("line 1\n\n### Working on `auth.rs` now"),
            ("Working on auth.rs now".into(), false)
        );
        assert_eq!(clean_status_line("   \n  "), (String::new(), false));
    }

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

/// "<1m", "18m", "11h", "3d": how long ago `seconds` is (no ticking seconds, so it is not read as a running timer). Both interfaces say it.
pub fn elapsed(seconds: u64) -> String {
    match seconds {
        0..60 => "<1m".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// The model's short name for a chip (card #745): "claude-opus-5-5" → "Opus 5.5", "opus" → "Opus", "sonnet[1m]" → "Sonnet (1M)"; an id of another
/// engine (`gpt-5`) is shown as it is.
pub fn model_label(id: &str) -> String {
    let (base, ctx) = id.split_once('[').map_or((id, None), |(b, r)| (b, Some(r.trim_end_matches(']').to_uppercase())));
    let Some(base) = base.strip_prefix("claude-").or_else(|| matches!(base, "opus" | "sonnet" | "haiku" | "fable").then_some(base)) else { return id.to_string() };
    let mut parts = base.split('-');
    let family = parts.next().unwrap_or(base);
    let version: Vec<&str> = parts.take_while(|p| p.chars().all(|c| c.is_ascii_digit()) && p.len() <= 2).collect();
    let mut name = family.chars().next().map_or_default(|c| c.to_uppercase().collect::<String>() + &family[c.len_utf8()..]);
    if !version.is_empty() && family != "fable" {
        name = format!("{name} {}", version.join("."));
    }
    ctx.map_or(name.clone(), |c| format!("{name} ({c})"))
}
