//! The one ANSI escape stripper (terminal tool output, gate logs).

/// Removes terminal escape sequences, keeping every other character untouched.
///
/// Handles CSI (`ESC [ … final`), OSC (`ESC ] … BEL|ST`, so OSC 8 hyperlinks), the string
/// sequences DCS/SOS/PM/APC (`ESC P|X|^|_ … ST`), nF sequences (`ESC ( B`) and two-byte
/// escapes (`ESC 7`, `ESC c`). An ESC followed by something that cannot continue a sequence
/// (newline, a control, non-ASCII) loses only the ESC; a lone ESC at the end is dropped.
pub(crate) fn strip_ansi(s: &str) -> String {
    if !s.contains('\x1b') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    // Set when an escape aborted a string sequence: that ESC starts the next sequence.
    let mut pending_esc = false;
    loop {
        let c = if std::mem::take(&mut pending_esc) {
            '\x1b'
        } else if let Some(c) = it.next() {
            c
        } else {
            break;
        };
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match it.peek().copied() {
            None => {}
            Some('[') => {
                it.next();
                for ch in it.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            Some(k @ (']' | 'P' | 'X' | '^' | '_')) => {
                it.next();
                // Only OSC may end on BEL; every string ends on ST (`ESC \`).
                while let Some(ch) = it.next() {
                    if ch == '\x07' && k == ']' {
                        break;
                    }
                    if ch == '\x1b' {
                        if it.peek() == Some(&'\\') {
                            it.next();
                            break;
                        }
                        // A new escape aborts the string; reprocess it without recursing.
                        pending_esc = true;
                        break;
                    }
                }
            }
            Some(' '..='/') => {
                while it.next_if(|ch| (' '..='/').contains(ch)).is_some() {}
                it.next_if(|ch| ('0'..='~').contains(ch));
            }
            Some('0'..='~') => {
                it.next();
            }
            Some(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip_ansi;

    #[test]
    fn csi_colors() {
        assert_eq!(strip_ansi("\x1b[31m✘ \x1b[41;97mERROR\x1b[0m failed"), "✘ ERROR failed");
    }

    #[test]
    fn osc8_hyperlink() {
        assert_eq!(strip_ansi("\x1b]8;;http://x.io\x1b\\link\x1b]8;;\x1b\\ ok"), "link ok");
        assert_eq!(strip_ansi("\x1b]8;;http://x.io\x07link\x1b]8;;\x07!"), "link!");
    }

    #[test]
    fn dcs_and_apc_strings() {
        assert_eq!(strip_ansi("a\x1bP1$r0m\x1b\\b"), "ab");
        assert_eq!(strip_ansi("a\x1b_Gi=1;payload\x1b\\b"), "ab");
        // BEL does not end a DCS.
        assert_eq!(strip_ansi("a\x1bPq\x07still\x1b\\b"), "ab");
    }

    #[test]
    fn unknown_escape_keeps_following_text() {
        assert_eq!(strip_ansi("a\x1b\nb"), "a\nb");
        assert_eq!(strip_ansi("a\x1b(Bb\x1b7c"), "abc");
        assert_eq!(strip_ansi("a\x1bébc"), "aébc");
    }

    #[test]
    fn repeated_aborting_escapes_do_not_recurse() {
        let s = format!("a{}b", "\x1bP".repeat(100_000));
        // The last DCS never terminates, so it swallows the trailing "b".
        assert_eq!(strip_ansi(&s), "a");
        assert_eq!(strip_ansi(&format!("{}\x1b[0mz", "\x1b]".repeat(100_000))), "z");
    }

    #[test]
    fn lone_escape_at_end() {
        assert_eq!(strip_ansi("abc\x1b"), "abc");
        assert_eq!(strip_ansi("abc\x1b[31"), "abc");
    }

    #[test]
    fn plain_utf8_untouched() {
        assert_eq!(strip_ansi("plain text — ação 日本語 🦀\r\n"), "plain text — ação 日本語 🦀\r\n");
    }
}
