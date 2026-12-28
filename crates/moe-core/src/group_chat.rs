//! The look of the group chat (card #647), as pure rules: which messages run together under one avatar and name, how a reply that quotes
//! another message is written into the text and read back, and a stable hue for a participant. Both interfaces draw it from here.

use std::path::{Path, PathBuf};

use crate::Item;

/// The Fujoshi's bot id, and her name as the user types it.
pub const FUJOSHI: &str = "fujoshi";
pub const FUJOSHI_NAME: &str = "Fujoshi";

/// The id a project has as a participant in a chat's transcript (`Item::BotReply::bot`).
pub fn participant_id(path: &Path) -> String {
    format!("project:{}", path.display())
}

/// The project a participant id names, if it is one.
pub fn project_of(id: &str) -> Option<PathBuf> {
    id.strip_prefix("project:").map(PathBuf::from)
}

/// Whether `it` is a message of a group chat, which has a row of its own there; anything else keeps the ordinary row.
pub fn is_message(it: &Item) -> bool {
    matches!(it, Item::User { system: None, .. } | Item::BotReply { .. } | Item::Error { .. })
}

/// The author of a message, and when it was written. `you` is the name of the person.
pub fn who_of(it: &Item, you: &str) -> Option<(Who, u64)> {
    match it {
        Item::User { system: None, at, .. } => Some((Who { id: "you".into(), name: you.into(), kind: Kind::You }, *at)),
        Item::BotReply { bot, name, at, .. } => {
            let kind = match project_of(bot) {
                Some(path) => Kind::Project(path),
                None if bot == FUJOSHI => Kind::Fujoshi,
                None => Kind::Other,
            };
            Some((Who { id: bot.clone(), name: name.clone(), kind }, *at))
        }
        _ => None,
    }
}

/// The participant called `name` (a quote keeps the name, not the id), looked for among the authors of `items`.
pub fn named<'a>(name: &str, you: &str, mut items: impl Iterator<Item = &'a Item>) -> Who {
    let is = |id: String, kind| Who { id, name: name.into(), kind };
    if name.eq_ignore_ascii_case(you) {
        return is("you".into(), Kind::You);
    }
    if name.eq_ignore_ascii_case(FUJOSHI_NAME) {
        return is(FUJOSHI.into(), Kind::Fujoshi);
    }
    let path = items.find_map(|it| match it {
        Item::BotReply { bot, name: n, .. } if n == name => project_of(bot),
        _ => None,
    });
    match path {
        Some(p) => is(participant_id(&p), Kind::Project(p)),
        None => is(name.to_lowercase(), Kind::Other),
    }
}

/// What a reply is answering: set by the "reply" action on a message, shown above the composer until sent or dismissed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyTo {
    pub sid: u64,
    /// The author's participant id (`you`, `fujoshi`, `project:<path>`): a reply with no "@" goes to that project.
    pub author: String,
    pub name: String,
    pub snippet: String,
}

/// Who wrote a message of the chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    You,
    Fujoshi,
    Project(PathBuf),
    Other,
}

/// Messages of one author closer than this many seconds run together: no avatar or name is repeated (Discord's five minutes).
pub const RUN_SECS: u64 = 300;

/// Whether a message continues the run of the one before it: the same author, and fewer than [`RUN_SECS`] between them. A message with no
/// time (`at == 0`, replayed history) cannot be told apart in time, so the same author's neighbour continues it.
pub fn continues(prev: Option<(&str, u64)>, author: &str, at: u64) -> bool {
    let Some((who, was)) = prev else { return false };
    if who != author {
        return false;
    }
    was == 0 || at == 0 || at.saturating_sub(was) < RUN_SECS
}

/// A quoted message: who wrote it and how it begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub name: String,
    pub snippet: String,
}

/// The mark that opens a reply's first line, so it reads as a quote in Markdown too (an agent that sees the text sees what was answered).
const MARK: &str = "> ↪ ";

/// Longest quoted snippet, in characters.
pub const SNIPPET_CHARS: usize = 80;

/// The start of `text` as a one-line snippet: whitespace folded, cut at [`SNIPPET_CHARS`] with an ellipsis.
pub fn snippet(text: &str) -> String {
    // The words, without the signs of Markdown: one line draws none of them, and a cut leaves half of a pair.
    let begins = |line: &str| {
        let line = line.trim_start().trim_start_matches(['#', '>']).trim_start();
        line.strip_prefix("- ").or(line.strip_prefix("* ")).unwrap_or(line).to_string()
    };
    let bare = text.lines().map(begins).collect::<Vec<_>>().join(" ").replace("**", "").replace('`', "");
    let one: String = bare.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= SNIPPET_CHARS {
        return one;
    }
    let cut: String = one.chars().take(SNIPPET_CHARS).collect();
    format!("{}…", cut.trim_end())
}

/// `reply` with the quote of `name`'s message written above it.
pub fn with_quote(quote: &Quote, reply: &str) -> String {
    format!("{MARK}{}: {}\n{reply}", quote.name, quote.snippet.replace('\n', " "))
}

/// The inverse of [`with_quote`]: the quote on the first line, if there is one, and the rest.
pub fn split_quote(text: &str) -> (Option<Quote>, &str) {
    let Some((first, rest)) = text.split_once('\n') else { return (None, text) };
    let Some(q) = first.strip_prefix(MARK) else { return (None, text) };
    let Some((name, snippet)) = q.split_once(": ") else { return (None, text) };
    if name.is_empty() {
        return (None, text);
    }
    (Some(Quote { name: name.into(), snippet: snippet.into() }), rest)
}

/// The hues the sidebar's project squares use, so a project is the same colour in both places.
const HUES: [f32; 8] = [0.02, 0.08, 0.13, 0.33, 0.52, 0.6, 0.75, 0.9];

/// A hue in 0..1 for a participant id: the same participant is always the same colour.
pub fn hue_of(id: &str) -> f32 {
    // FNV-1a: stable across runs and platforms (the std hasher is not promised to be).
    let mut h: u32 = 0x811c_9dc5;
    for b in id.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    HUES[h as usize % HUES.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_the_same_author_under_five_minutes() {
        assert!(!continues(None, "you", 100));
        assert!(continues(Some(("you", 100)), "you", 399));
        assert!(!continues(Some(("you", 100)), "you", 400), "five minutes apart starts a new run");
        assert!(!continues(Some(("you", 100)), "fujoshi", 101), "another author never continues");
        assert!(continues(Some(("you", 0)), "you", 0), "replayed history has no time: same author runs together");
        assert!(continues(Some(("fujoshi", 500)), "fujoshi", 100), "a clock that went back is not a break");
    }

    #[test]
    fn a_quote_round_trips_and_plain_text_has_none() {
        let q = Quote { name: "Projeto A".into(), snippet: snippet("  the first line\nand the second ") };
        assert_eq!(q.snippet, "the first line and the second");
        let text = with_quote(&q, "ok, go on");
        assert_eq!(split_quote(&text), (Some(q), "ok, go on"));
        assert_eq!(split_quote("just text"), (None, "just text"));
        assert_eq!(split_quote("> a plain quote\nnot a reply"), (None, "> a plain quote\nnot a reply"));
        assert_eq!(split_quote("> ↪ no colon\nx"), (None, "> ↪ no colon\nx"));
    }

    #[test]
    fn a_long_snippet_is_cut_with_an_ellipsis() {
        let long = "word ".repeat(40);
        let s = snippet(&long);
        assert!(s.chars().count() <= SNIPPET_CHARS + 1 && s.ends_with('…'), "{s}");
        assert_eq!(snippet("short"), "short");
        assert_eq!(snippet("## Menu\n- **É bug**: `NavLink` - veja\n> 2 > 1"), "Menu É bug: NavLink - veja 2 > 1");
        assert_eq!(snippet("Pergunta: **isto no men…"), "Pergunta: isto no men…");
    }

    #[test]
    fn a_participant_keeps_its_hue() {
        assert_eq!(hue_of("project:/p/a"), hue_of("project:/p/a"));
        assert!((0.0..1.0).contains(&hue_of("fujoshi")));
    }
}
