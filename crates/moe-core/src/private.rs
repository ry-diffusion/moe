//! What must not leave this computer in a text somebody else will read (ADR 0146). [`find`] is the only judge: whatever publishes a text asks it
//! first, and refuses the whole text on a hit. It names the kind of what it found, never the text, so the refusal itself can be shown and logged.

use std::net::{Ipv4Addr, Ipv6Addr};

/// The kind of private data a text has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Private {
    #[error("a private network address")]
    Address,
    #[error("the name of a private machine")]
    Machine,
    #[error("an e-mail address")]
    Email,
    #[error("a person's home folder")]
    Home,
    #[error("a word of the private list")]
    Word,
}

impl Private {
    /// Its name in the messages: `private-<code>`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Machine => "machine",
            Self::Email => "email",
            Self::Home => "home",
            Self::Word => "word",
        }
    }
}

/// The words of a private list: one on each line, `#` starts a comment line.
pub fn words(list: &str) -> Vec<String> {
    list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect()
}

/// The first private thing in `text`; `words` are the user's own (companies, private folders).
pub fn find(text: &str, words: &[String]) -> Option<Private> {
    if has_address(text) {
        return Some(Private::Address);
    }
    if text.to_lowercase().contains(".ts.net") {
        return Some(Private::Machine);
    }
    if has_email(text) {
        return Some(Private::Email);
    }
    let home = |mark: &str| text.match_indices(mark).any(|(at, _)| text[at + mark.len()..].starts_with(char::is_alphanumeric));
    if ["/Users/", "/home/", "\\Users\\"].into_iter().any(home) {
        return Some(Private::Home);
    }
    let chars: Vec<char> = text.chars().collect();
    words.iter().any(|w| has_word(&chars, w)).then_some(Private::Word)
}

fn has_address(text: &str) -> bool {
    let v4 = text.split(|c: char| !c.is_ascii_digit() && c != '.').any(|run| {
        let parts: Vec<&str> = run.split('.').collect();
        parts.windows(4).any(|p| p.join(".").parse().is_ok_and(private_v4))
    });
    v4 || text.split(|c: char| !c.is_ascii_hexdigit() && c != ':').any(|run| {
        // `fd00::1:` at the end of a sentence.
        let run = if run.ends_with("::") { run } else { run.trim_end_matches(':') };
        run.parse().is_ok_and(|a: Ipv6Addr| a.is_unique_local() || a.is_unicast_link_local())
    })
}

fn private_v4(a: Ipv4Addr) -> bool {
    let [x, y, ..] = a.octets();
    // 100.64.0.0/10 is where Tailscale puts its machines.
    a.is_private() || a.is_link_local() || (x == 100 && (64..128).contains(&y))
}

fn has_email(text: &str) -> bool {
    text.match_indices('@').any(|(at, _)| {
        let user = text[..at].rsplit(|c: char| !c.is_alphanumeric() && !"._%+-".contains(c)).next().unwrap_or_default();
        let host = text[at + 1..].split(|c: char| !c.is_alphanumeric() && !".-".contains(c)).next().unwrap_or_default().trim_end_matches('.');
        let top = host.rsplit_once('.').map(|(_, t)| t).unwrap_or_default();
        // `git@github.com:o/r` is an address of git, the same for everybody.
        !user.is_empty() && user != "git" && top.len() >= 2 && top.chars().all(char::is_alphabetic)
    })
}

/// `word` in `text` whatever the case, as a word of its own: also in `acme-api`, `acme_api` and `AcmeApi`, not in `placement` for `lace`.
fn has_word(text: &[char], word: &str) -> bool {
    let word: Vec<char> = word.chars().collect();
    let edge = |a: Option<&char>, b: Option<&char>| match (a, b) {
        (Some(a), Some(b)) => !a.is_alphanumeric() || !b.is_alphanumeric() || (a.is_lowercase() && b.is_uppercase()),
        _ => true,
    };
    !word.is_empty()
        && text.windows(word.len()).enumerate().any(|(at, w)| {
            let end = at + word.len();
            w.iter().zip(&word).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())) && edge(at.checked_sub(1).map(|i| &text[i]), w.first()) && edge(w.last(), text.get(end))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_private_networks_are_found_and_public_ones_are_not() {
        for t in ["ssh 10.1.2.3", "http://192.168.0.9:8080/x", "(172.16.4.4)", "100.64.0.1", "100.127.255.254.", "169.254.1.1", "::ffff:10.0.0.1", "[fd7a:115c:a1e0::1]:22", "at fe80::1:", "v1.10.0.0.1"] {
            assert_eq!(find(t, &[]), Some(Private::Address), "{t}");
        }
        for t in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "version 1.2.3", "2001:db8::1", "at 10:30: go", "a::b", "std::fs", "0.0.0.0"] {
            assert_eq!(find(t, &[]), None, "{t}");
        }
    }

    #[test]
    fn machines_emails_and_home_folders_are_found() {
        for (t, want) in [
            ("https://box.tail0000.TS.net/x", Private::Machine),
            ("write to ana.b+x@example.com.", Private::Email),
            ("<a@example.org>", Private::Email),
            ("open /Users/someone/x", Private::Home),
            ("/home/someone", Private::Home),
            ("C:\\Users\\someone", Private::Home),
        ] {
            assert_eq!(find(t, &[]), Some(want), "{t}");
        }
        for t in ["ask @ana", "actions/checkout@v4", "serde@1.0", "git@github.com:o/r.git", "/Users/<name>/x", "$HOME/x", "/usr/home"] {
            assert_eq!(find(t, &[]), None, "{t}");
        }
    }

    #[test]
    fn words_of_the_list_are_found_as_words_in_any_case() {
        let list = words("# companies\nAcme\n\n  /.lab/ \nção\n");
        assert_eq!(list, ["Acme", "/.lab/", "ção"]);
        for t in ["the ACME server", "acme-api", "acme_api", "AcmeApi", "myAcme", "see /.lab/notes.md", "x/.lab/y", "a ÇÃO b", "acme"] {
            assert_eq!(find(t, &list), Some(Private::Word), "{t}");
        }
        for t in ["acmeology", "pacme", "the lab", "ação", ""] {
            assert_eq!(find(t, &list), None, "{t}");
        }
        assert!(!find("Acme", &list).unwrap().to_string().contains("Acme"), "a refusal does not repeat what it found");
    }
}
