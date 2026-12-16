//! Plain-text matching over transcript items: shared by the host's search and the client's in-chat find (card #613).

use crate::Item;

/// Extracts searchable plain text from a transcript item.
pub fn item_text(it: &Item) -> Option<String> {
    match it {
        Item::User { text, system: None, .. } | Item::Agent { text, .. } | Item::Thought { text, .. } | Item::Error { text } => {
            (!text.is_empty()).then(|| text.clone())
        }
        Item::Tool(t) => {
            let mut parts = vec![t.title.as_str()];
            if let Some(cmd) = t.command.as_deref() {
                parts.push(cmd);
            }
            if !t.output.is_empty() {
                parts.push(t.output.as_str());
            }
            let joined = parts.join("\n");
            (!joined.is_empty()).then_some(joined)
        }
        _ => None,
    }
}

/// Case-insensitive substring test without allocating. `needle_lower` must already be lowercase
/// (`str::to_lowercase`). ASCII needles scan bytes in place; others fall back to lowercasing the
/// haystack. (Only exotic folds differ from the fallback: U+212A KELVIN SIGN and U+0130 are not
/// matched by ASCII `k`/`i` on the fast path.)
pub fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    if !needle_lower.is_ascii() {
        return hay.to_lowercase().contains(needle_lower);
    }
    let n = needle_lower.as_bytes();
    let Some((&first, rest)) = n.split_first() else {
        return true;
    };
    let h = hay.as_bytes();
    if h.len() < n.len() {
        return false;
    }
    let last_start = h.len() - n.len();
    let mut i = 0;
    while i <= last_start {
        if h[i].to_ascii_lowercase() == first && h[i + 1..i + n.len()].iter().zip(rest).all(|(a, b)| a.to_ascii_lowercase() == *b) {
            return true;
        }
        i += 1;
    }
    false
}

/// True when any searchable text of `it` contains `q_lower`, without cloning item text.
pub fn item_matches(it: &Item, q_lower: &str) -> bool {
    match it {
        Item::User { text, system: None, .. } | Item::Agent { text, .. } | Item::Thought { text, .. } | Item::Error { text } => contains_ci(text, q_lower),
        Item::Tool(t) => {
            if q_lower.contains('\n') {
                // The query may span the joined parts; take the allocating path.
                return item_text(it).is_some_and(|txt| contains_ci(&txt, q_lower));
            }
            contains_ci(&t.title, q_lower) || t.command.as_deref().is_some_and(|c| contains_ci(c, q_lower)) || contains_ci(&t.output, q_lower)
        }
        _ => false,
    }
}
