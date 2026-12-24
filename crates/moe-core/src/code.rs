//! Card codes (ADR of card #1123): `MOE-1099` is card 1099 of the project whose code is `MOE`. The number is the card's id, so a code names a
//! card with or without its letters. Everything that reads or writes one goes through here.

use std::ops::Range;

/// The shortest and the longest project code.
const LEN: std::ops::RangeInclusive<usize> = 2..=5;

/// A card as somebody wrote it: `MOE-1099`, `moe-1099`, `#1099` or `1099`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardRef {
    /// The project code, in capitals, when it was written.
    pub code: Option<String>,
    pub id: i64,
}

/// Why a project code is refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CodeRefusal {
    #[error("a project code is 2 to 5 letters from A to Z")]
    Invalid,
    #[error("the code {0} already belongs to another project")]
    Taken(String),
}

/// `MOE-1099`; `#1099` when the project has no code.
pub fn write(code: Option<&str>, id: i64) -> String {
    match code {
        Some(c) => format!("{c}-{id}"),
        None => format!("#{id}"),
    }
}

/// A project code as it is stored, in capitals.
pub fn normalize(code: &str) -> Result<String, CodeRefusal> {
    let c = code.trim().to_ascii_uppercase();
    if LEN.contains(&c.len()) && c.bytes().all(|b| b.is_ascii_uppercase()) { Ok(c) } else { Err(CodeRefusal::Invalid) }
}

/// The whole of `s` as a card, in any of the four forms.
pub fn parse(s: &str) -> Option<CardRef> {
    let s = s.trim();
    let (code, digits) = match s.rsplit_once('-') {
        Some((c, d)) => (Some(normalize(c).ok()?), d),
        None => (None, s.strip_prefix('#').unwrap_or(s)),
    };
    let digits = Some(digits).filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))?;
    Some(CardRef { code, id: digits.parse().ok()? })
}

/// A card reference that starts at byte `at` of running text, and where it ends. A bare number is not one there, and the letters must be
/// capitals: `utf-8` is a word.
pub fn ref_at(text: &str, at: usize) -> Option<(usize, CardRef)> {
    if text[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '#' | '/' | '&' | '\\')) {
        return None;
    }
    let rest = &text[at..];
    let mark = match rest.strip_prefix('#') {
        Some(_) => 1,
        None => rest.bytes().take_while(u8::is_ascii_uppercase).count() + 1,
    };
    let digits = rest.get(mark..)?.bytes().take_while(u8::is_ascii_digit).count();
    let end = at + mark + digits;
    let glued = text[end..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_');
    (!glued && digits > 0).then(|| parse(&text[at..end]))?.map(|r| (end, r))
}

/// Every card reference in running text. It knows no Markdown: the caller leaves code and links out.
pub fn refs(text: &str) -> Vec<(Range<usize>, CardRef)> {
    let (mut out, mut from) = (vec![], 0);
    for (at, _) in text.char_indices().filter(|(_, c)| *c == '#' || c.is_ascii_uppercase()) {
        if at >= from && let Some((end, r)) = ref_at(text, at) {
            out.push((at..end, r));
            from = end;
        }
    }
    out
}

/// A code for a project called `name` that `taken` does not refuse: the initials of its words, or the start of its only word. It always finds one.
pub fn suggest(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).map(|w| w.chars().filter_map(plain).collect()).filter(|w: &String| !w.is_empty()).collect();
    let letters = words.concat();
    let whole = letters.len() <= *LEN.end();
    let first = match words.len() {
        0 | 1 => letters[..letters.len().min(if whole { 5 } else { 3 })].to_string(),
        _ => words.iter().filter_map(|w| w.chars().next()).take(*LEN.end()).collect(),
    };
    let prefixes = LEN.rev().filter_map(|n| letters.get(..n).map(str::to_string));
    // Then two letters after what there is, which is 676 more for each name, and last every code of five letters.
    let stem = if letters.is_empty() { "P" } else { &letters[..letters.len().min(3)] };
    let az = || (b'A'..=b'Z').map(char::from);
    let padded = az().flat_map(move |a| az().map(move |b| format!("{stem}{a}{b}")));
    let any = (0..26_u32.pow(5)).map(|n| (0..5).rev().map(|p| char::from(b'A' + (n / 26_u32.pow(p) % 26) as u8)).collect::<String>());
    std::iter::once(first).chain(prefixes).chain(padded).chain(any).find(|c| LEN.contains(&c.len()) && !taken(c)).unwrap_or_default()
}

/// The capital letter A to Z of `c`, without its accent.
fn plain(c: char) -> Option<char> {
    let c = c.to_uppercase().next()?;
    Some(match c {
        'A'..='Z' => c,
        'À'..='Å' => 'A',
        'Ç' => 'C',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ñ' => 'N',
        'Ò'..='Ö' => 'O',
        'Ù'..='Ü' => 'U',
        _ => return None,
    })
}

/// Which of `n` colours a project has: it depends on its folder only, so a new code keeps the colour.
pub fn colour_of(project: &str, n: usize) -> usize {
    let h = project.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    (h % n.max(1) as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(code: Option<&str>, id: i64) -> CardRef {
        CardRef { code: code.map(str::to_string), id }
    }

    #[test]
    fn the_four_forms_name_the_same_card() {
        for s in ["ZED-1099", "zed-1099", " Zed-1099 "] {
            assert_eq!(parse(s), Some(card(Some("ZED"), 1099)), "{s}");
        }
        for s in ["1099", "#1099"] {
            assert_eq!(parse(s), Some(card(None, 1099)), "{s}");
        }
        for s in ["", "#", "ZED", "ZED-", "-5", "Z-5", "ZEDZED-5", "Z3D-5", "#ZED-5", "ZED-+5", "5a", "ZED-99999999999999999999"] {
            assert_eq!(parse(s), None, "{s}");
        }
        assert_eq!((write(Some("ZED"), 7), write(None, 7)), ("ZED-7".into(), "#7".into()));
        assert_eq!(parse(&write(Some("ZED"), 7)), Some(card(Some("ZED"), 7)));
    }

    #[test]
    fn running_text_gives_codes_and_old_numbers_and_nothing_glued_to_a_word() {
        let text = "Veja ZED-12, (#7) e ação ZED-3. Não: utf-8, 12, XZED-1a, a#5, /ZED-4, ZED-9x, ##8, pré-ZED-5, zed-6";
        let found: Vec<&str> = refs(text).into_iter().map(|(r, _)| &text[r]).collect();
        assert_eq!(found, ["ZED-12", "#7", "ZED-3"]);
    }

    #[test]
    fn a_suggestion_comes_from_the_name_and_a_taken_one_gives_another() {
        let free = |name: &str| suggest(name, |_| false);
        for (name, code) in [("zed", "ZED"), ("Lanterna", "LAN"), ("app.zed", "AZ"), ("ação já", "AJ"), ("casa-azul_do sol", "CADS"), ("x", "XAA"), ("99", "PAA"), ("", "PAA")] {
            assert_eq!(free(name), code, "{name:?}");
        }
        let mut taken = std::collections::BTreeSet::new();
        for _ in 0..800 {
            let c = suggest("zed", |c| taken.contains(c));
            assert_eq!(normalize(&c).as_ref(), Ok(&c));
            assert!(taken.insert(c.clone()), "{c} twice");
        }
    }

    #[test]
    fn an_invalid_code_is_refused() {
        assert_eq!(normalize(" zed "), Ok("ZED".into()));
        for c in ["", "Z", "ZEDZED", "Z3D", "AÇÃO", "Z-D"] {
            assert_eq!(normalize(c), Err(CodeRefusal::Invalid), "{c}");
        }
    }

    #[test]
    fn the_colour_is_the_projects() {
        assert_eq!(colour_of("/p/zed", 8), colour_of("/p/zed", 8));
        let used: std::collections::BTreeSet<usize> = (0..64).map(|i| colour_of(&format!("/p/{i}"), 8)).collect();
        assert_eq!(used.len(), 8);
    }
}
