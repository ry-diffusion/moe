//! UI strings in Fluent (`locales/*.ftl`): English and Brazilian Portuguese.
//! A test keeps both files on the same set of messages.

mod platform;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::{LanguageIdentifier, langid};

/// Argument value for [`I18n::ta`].
pub use fluent_bundle::FluentValue as Value;

const EN: &str = include_str!("../locales/en.ftl");
const PT_BR: &str = include_str!("../locales/pt-BR.ftl");
const VERBS_EN: &str = include_str!("../locales/thinking-verbs/en.txt");
const VERBS_PT_BR: &str = include_str!("../locales/thinking-verbs/pt-BR.txt");

/// How long one thinking verb stays on screen.
pub const THINKING_VERB_MS: u64 = 2500;

/// The words of a verb list: every line that is not blank or a `#` header line.
fn verb_list(src: &'static str) -> Vec<&'static str> {
    src.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    PtBr,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::PtBr => "pt-BR",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "en" => Some(Lang::En),
            "pt-BR" | "pt" => Some(Lang::PtBr),
            _ => None,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Lang::En => Lang::PtBr,
            Lang::PtBr => Lang::En,
        }
    }

    /// OS preferred language (`AppleLanguages` on macOS, `GetUserDefaultLocaleName` on Windows), then `LANG`.
    pub fn detect() -> Self {
        let tag = platform::preferred_locale().or_else(|| std::env::var("LANG").ok()).unwrap_or_default();
        let lang = if tag.to_lowercase().starts_with("pt") { Lang::PtBr } else { Lang::En };
        tracing::debug!(%tag, ?lang, "language detected");
        lang
    }

    /// The gerunds the "thinking" indicator rotates through (never empty).
    pub fn thinking_verbs(self) -> &'static [&'static str] {
        static EN_LIST: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
        static PT_LIST: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
        match self {
            Lang::En => EN_LIST.get_or_init(|| verb_list(VERBS_EN)),
            Lang::PtBr => PT_LIST.get_or_init(|| verb_list(VERBS_PT_BR)),
        }
    }

    /// The verb for step `step` (one per [`THINKING_VERB_MS`]) of the turn identified by `seed`: a seeded walk through the whole list
    /// (random start, a stride coprime to the length), so no word repeats within a cycle; the same `(seed, step)` always gives the same word.
    pub fn thinking_verb(self, seed: u64, step: u64) -> &'static str {
        fn mix(mut z: u64) -> u64 {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn gcd(a: u64, b: u64) -> u64 {
            if b == 0 { a } else { gcd(b, a % b) }
        }
        let list = self.thinking_verbs();
        let len = list.len() as u64;
        if len == 0 {
            return "Thinking";
        }
        let h = mix(seed);
        let mut stride = mix(h) % len;
        while stride == 0 || gcd(stride, len) != 1 {
            stride = (stride + 1) % len;
        }
        let at = (h % len + (step % len) * stride) % len;
        list.get(at as usize).copied().unwrap_or("Thinking")
    }

    fn source(self) -> (&'static str, LanguageIdentifier) {
        match self {
            Lang::En => (EN, langid!("en")),
            Lang::PtBr => (PT_BR, langid!("pt-BR")),
        }
    }
}

pub struct I18n {
    pub lang: Lang,
    bundle: FluentBundle<FluentResource>,
}

impl I18n {
    pub fn new(lang: Lang) -> Self {
        let (src, id) = lang.source();
        let res = FluentResource::try_new(src.to_string()).unwrap_or_else(|(res, errs)| {
            tracing::error!(?errs, lang = lang.code(), "ftl parse errors");
            res
        });
        let mut bundle = FluentBundle::new_concurrent(vec![id]);
        // No Unicode isolation marks around placeables: GPUI would draw them as boxes.
        bundle.set_use_isolating(false);
        if let Err(errs) = bundle.add_resource(res) {
            tracing::error!(?errs, "ftl duplicate messages");
        }
        I18n { lang, bundle }
    }

    /// The message, or its id when missing (logged).
    pub fn t(&self, id: &str) -> String {
        self.fmt(id, None)
    }

    /// The message, or `fallback` when there is none (text that comes from an agent).
    pub fn t_or(&self, id: &str, fallback: &str) -> String {
        if self.bundle.has_message(id) { self.fmt(id, None) } else { fallback.to_string() }
    }

    /// The message with arguments: `i.ta("worked-for", &[("secs", 12.into())])`.
    pub fn ta(&self, id: &str, args: &[(&str, FluentValue)]) -> String {
        let mut a = FluentArgs::new();
        for (k, v) in args {
            a.set(*k, v.clone());
        }
        self.fmt(id, Some(&a))
    }

    fn fmt(&self, id: &str, args: Option<&FluentArgs>) -> String {
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            tracing::warn!(id, lang = self.lang.code(), "missing translation");
            return id.to_string();
        };
        let mut errs = vec![];
        let s = self.bundle.format_pattern(pattern, args, &mut errs);
        if !errs.is_empty() {
            tracing::warn!(id, ?errs, "translation format errors");
        }
        s.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(src: &str) -> Vec<String> {
        let mut v: Vec<String> = src
            .lines()
            .filter(|l| !l.starts_with([' ', '#', '-']) && l.contains(" ="))
            .map(|l| l.split(" =").next().unwrap().trim().to_string())
            .collect();
        v.sort();
        v
    }

    /// A deleted key's leftover line (a stray `}`) only shows up as a runtime "ftl parse errors" log.
    #[test]
    fn locales_parse_without_errors() {
        for lang in [Lang::En, Lang::PtBr] {
            if let Err((_, errs)) = FluentResource::try_new(lang.source().0.to_string()) {
                panic!("{lang:?}: {errs:?}");
            }
        }
    }

    #[test]
    fn no_message_id_is_declared_twice() {
        // A second declaration silently overrides the first one (card #824 reused "tasks-running").
        for lang in [Lang::En, Lang::PtBr] {
            let mut seen = std::collections::HashSet::new();
            for line in lang.source().0.lines() {
                if let Some((id, _)) = line.split_once(" =") && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                    assert!(seen.insert(id.to_owned()), "{lang:?}: {id} is declared twice");
                }
            }
        }
    }

    #[test]
    fn thinking_verbs_are_loaded_from_the_lists() {
        for lang in [Lang::En, Lang::PtBr] {
            let v = lang.thinking_verbs();
            assert!(v.len() > 1000, "{lang:?}: {}", v.len());
            assert!(v.iter().all(|w| !w.starts_with('#') && w.trim() == *w));
        }
        assert!(Lang::En.thinking_verbs().contains(&"Thinking") && Lang::PtBr.thinking_verbs().contains(&"Pensando"));
        // The old fixed key is gone: the list is the only source.
        assert!(!ids(EN).contains(&"thinking-verbs".to_string()) && !ids(PT_BR).contains(&"thinking-verbs".to_string()));
    }

    #[test]
    fn thinking_verb_is_deterministic_and_varies() {
        for lang in [Lang::En, Lang::PtBr] {
            assert_eq!(lang.thinking_verb(7, 3), lang.thinking_verb(7, 3));
            let n = lang.thinking_verbs().len() as u64;
            let words: std::collections::HashSet<_> = (0..n).map(|n| lang.thinking_verb(7, n)).collect();
            assert_eq!(words.len() as u64, n, "{lang:?}: a full cycle visits every word once");
            let other: Vec<_> = (0..10).map(|n| lang.thinking_verb(8, n)).collect();
            assert_ne!(other, (0..10).map(|n| lang.thinking_verb(7, n)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn thinking_lists_have_a_license_header_and_no_forbidden_words() {
        assert!(VERBS_EN.starts_with("# ") && VERBS_EN.contains("/usr/share/dict/words"));
        assert!(VERBS_PT_BR.starts_with("# ") && VERBS_PT_BR.contains("MIT") && VERBS_PT_BR.contains("Copyright"));
        // A short list of words that must never be shown (the filter's full list is not in the repo).
        let banned = [
            "killing", "murdering", "dying", "raping", "slaughtering", "lynching", "torturing", "strangling", "suffocating", "molesting",
            "matando", "morrendo", "estuprando", "assassinando", "torturando", "enforcando", "afogando", "sufocando", "violentando", "linchando",
            "niggling", "fagoting", "retarding", "unsexing", "aleijando", "prostituindo", "judiando", "denegrindo",
        ];
        for lang in [Lang::En, Lang::PtBr] {
            for w in lang.thinking_verbs() {
                assert!(!banned.contains(&w.to_lowercase().as_str()), "{lang:?}: {w}");
            }
        }
    }

    #[test]
    fn both_languages_have_the_same_messages() {
        assert_eq!(ids(EN), ids(PT_BR));
        assert!(ids(EN).len() > 20);
    }

    #[test]
    fn every_message_formats_cleanly() {
        for lang in [Lang::En, Lang::PtBr] {
            let i = I18n::new(lang);
            for id in ids(lang.source().0) {
                let s = i.ta(&id, &[("n", 2.into()), ("secs", 12.into()), ("what", "x".into()), ("done", 1.into()), ("total", 3.into()), ("name", "x".into()), ("step", "x".into()), ("waiting", 1.into()), ("gates", 1.into()), ("gates_max", 1.into()), ("g", 1.into()), ("gl", 1.into()), ("workers", 1.into()), ("reason", "x".into()), ("title", "x".into())]);
                assert_ne!(s, id, "{id} missing in {lang:?}");
            }
        }
        assert_eq!(I18n::new(Lang::PtBr).ta("worked-for", &[("secs", "12s".into())]), "Trabalhou por 12s");
        let wip = |w: usize, g: usize| I18n::new(Lang::PtBr).ta("board-wip", &[("n", 3.into()), ("max", 3.into()), ("waiting", w.into()), ("gates", g.into()), ("gates_max", 2.into())]);
        assert_eq!(wip(0, 0), "3/3 trabalhando");
        assert_eq!(wip(1, 0), "3/3 trabalhando · 1 esperando você");
        assert_eq!(wip(0, 2), "3/3 trabalhando · gates 2/2");
        let machine = |w: usize| I18n::new(Lang::PtBr).ta("board-machine", &[("n", 5.into()), ("max", 5.into()), ("waiting", w.into())]);
        assert_eq!(machine(0), "máquina 5/5");
        assert_eq!(machine(2), "máquina 5/5 · 2 na fila");
        let workers = |w: usize| {
            I18n::new(Lang::PtBr).ta(
                "board-machine-workers",
                &[
                    ("machine", "devbox".into()),
                    ("n", 6.into()),
                    ("max", 6.into()),
                    ("waiting", w.into()),
                ],
            )
        };
        assert_eq!(workers(0), "devbox 6/6 agentes");
        assert_eq!(workers(1), "devbox 6/6 agentes · 1 esperando vaga");
    }
}
