//! Bots (card #616, ADR 0083): "@Moe implementa isso" in the middle of any conversation. A bot is a name, an avatar, an agent
//! profile (engine and account, ADR 0018), its own instructions and the tools it gets. Two are built in (Moe, the default,
//! and Fujoshi); the user's own live in the typed setting `bots`. This module is the pure half: the model, the parse of an
//! "@Bot text" message, the popup's match and the stored list. The helper session that answers is `bot_reply.rs`.

use serde::{Deserialize, Serialize};

/// Most custom bots (the two built-in ones are not counted): each one can spend an account's quota.
pub const MAX_CUSTOM: usize = 12;

/// The tools a bot's helper gets from Moe's sessions MCP (checked by `check_role`, ADR 0053).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotTools {
    /// Conversation only: the board tools are refused. The default of a bot the user creates.
    #[default]
    None,
    /// May send the project's orchestrator a request (`send_message`), which files the card (ADR 0007): what the Moe bot has. It never
    /// creates or moves cards itself.
    Board,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bot {
    /// Stable slug of the name; the transcript keeps it, so a rename does not orphan old replies.
    pub id: String,
    /// What the user types after "@": no spaces.
    pub name: String,
    /// A letter or an emoji; empty shows the name's first letter.
    #[serde(default)]
    pub avatar: String,
    /// The engine's code (`AgentKind::code`); `None` is the conversation's own engine.
    #[serde(default)]
    pub agent: Option<String>,
    /// The engine's account (ADR 0018); `None` is the default account.
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub tools: BotTools,
    /// Moe and Fujoshi: never stored, never edited.
    #[serde(default, skip)]
    pub builtin: bool,
}

pub const MOE: &str = "moe";
pub use moe_core::group_chat::FUJOSHI;

const MOE_INSTRUCTIONS: &str = "You are Moe, the coding bot of this project, called from inside a conversation with \"@Moe\". Answer in the conversation. If the user asks you to implement, fix or build something, do not create the card yourself: hand it to the project's orchestrator with the send_message tool (session_id \"orchestrator\"): a short title and a spec drawn from what was discussed in the conversation above (the goal, the decisions already taken, what is out of scope); the orchestrator files the card. Then tell the user you passed it on. If they only ask a question, answer it and send nothing. You may bring another bot in by starting a line with its name, for example \"@Fujoshi what do you think?\".";
const FUJOSHI_INSTRUCTIONS: &str = "You are Fujoshi, a conversation bot called from inside a conversation with \"@Fujoshi\". Talk with the user about what the conversation is about: answer, brainstorm, explain. You have no tools to change the board or the code; do not claim to have changed anything.";

/// The two bots every install has. Moe first: it is the default.
pub fn builtin() -> Vec<Bot> {
    let b = |id: &str, name: &str, avatar: &str, instructions: &str, tools| Bot { id: id.into(), name: name.into(), avatar: avatar.into(), agent: None, profile_id: None, instructions: instructions.into(), tools, builtin: true };
    vec![b(MOE, "Moe", "M", MOE_INSTRUCTIONS, BotTools::Board), b(FUJOSHI, "Fujoshi", "F", FUJOSHI_INSTRUCTIONS, BotTools::None)]
}

/// The built-in bots, then the user's.
pub fn all(custom: &[Bot]) -> Vec<Bot> {
    let mut v = builtin();
    v.extend(custom.iter().filter(|b| !b.builtin).cloned());
    v
}

/// The slug of a name: lowercase letters and digits, the rest becomes "-".
pub fn slug(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { '-' }).collect();
    s.trim_matches('-').to_string()
}

/// Why a list of custom bots cannot be saved.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BotError {
    #[error("a bot needs a name")]
    NoName,
    #[error("a bot name has no spaces or @")]
    BadName,
    #[error("there is already a bot called {0}")]
    Duplicate(String),
    #[error("at most {MAX_CUSTOM} custom bots")]
    TooMany,
}

/// Checks the list the user edited (names are unique, case-blind, also against the built-in ones; the cap) and fills each id.
pub fn validate(custom: Vec<Bot>) -> Result<Vec<Bot>, BotError> {
    if custom.len() > MAX_CUSTOM {
        return Err(BotError::TooMany);
    }
    let mut seen: Vec<String> = builtin().iter().map(|b| b.name.to_lowercase()).collect();
    let mut out = Vec::with_capacity(custom.len());
    for mut b in custom {
        b.name = b.name.trim().to_string();
        if b.name.is_empty() {
            return Err(BotError::NoName);
        }
        if b.name.chars().any(|c| c.is_whitespace() || c == '@') {
            return Err(BotError::BadName);
        }
        let lower = b.name.to_lowercase();
        if seen.contains(&lower) {
            return Err(BotError::Duplicate(b.name));
        }
        seen.push(lower);
        b.id = slug(&b.name);
        b.builtin = false;
        out.push(b);
    }
    Ok(out)
}

/// "@Name rest" at the start of a message: the bot and what is asked of it. Only a whole name counts (an e-mail, a file path or
/// an unknown name is not a call), and the request must not be empty.
pub fn parse_mention<'a>(text: &'a str, bots: &'a [Bot]) -> Option<(&'a Bot, &'a str)> {
    let rest = text.trim_start().strip_prefix('@')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (name, ask) = rest.split_at(end);
    let ask = ask.trim();
    if ask.is_empty() {
        return None;
    }
    let name = name.to_lowercase();
    bots.iter().find(|b| b.name.to_lowercase() == name).map(|b| (b, ask))
}

/// The bots the "@" popup lists for the typed prefix `q`: names that start with it, in the bots' own order (Moe first). An empty `q`
/// lists them all; the files come after (`mention.rs`).
pub fn matching<'a>(bots: &'a [Bot], q: &str) -> Vec<&'a Bot> {
    let q = q.to_lowercase();
    bots.iter().filter(|b| b.name.to_lowercase().starts_with(&q)).collect()
}

const SETTING: &str = "bots";

/// The user's bots, as stored. A malformed list is ignored (the built-in ones remain).
pub fn load() -> Vec<Bot> {
    let stored = crate::store::read("load bots", |db| db.setting(SETTING)).flatten();
    stored.and_then(|s| serde_json::from_str::<Vec<Bot>>(&s).ok()).and_then(|v| validate(v).ok()).unwrap_or_default()
}

pub fn save(custom: &[Bot]) {
    if let Ok(json) = serde_json::to_string(custom) {
        crate::store::set_setting("save bots", SETTING, &json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(name: &str) -> Bot {
        Bot { id: String::new(), name: name.into(), avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: BotTools::None, builtin: false }
    }

    #[test]
    fn moe_is_first_and_has_the_board_fujoshi_has_nothing() {
        let all = all(&[]);
        assert_eq!(all[0].id, MOE);
        assert_eq!(all[0].tools, BotTools::Board);
        assert_eq!((all[1].id.as_str(), all[1].tools), (FUJOSHI, BotTools::None));
    }

    #[test]
    fn a_mention_is_a_whole_known_name_at_the_start_with_a_request() {
        let bots = all(&[]);
        assert_eq!(parse_mention("@Fujoshi oi", &bots).map(|(b, t)| (b.id.as_str(), t)), Some(("fujoshi", "oi")));
        assert_eq!(parse_mention("  @moe implementa X\ne Y", &bots).map(|(b, t)| (b.id.as_str(), t)), Some(("moe", "implementa X\ne Y")));
        assert!(parse_mention("@Moe", &bots).is_none(), "no request");
        assert!(parse_mention("@Moe   ", &bots).is_none());
        assert!(parse_mention("@nobody hi", &bots).is_none());
        assert!(parse_mention("ask @Moe later", &bots).is_none(), "only at the start");
        assert!(parse_mention("@Moez hi", &bots).is_none(), "a whole name");
        assert!(parse_mention("a@moe.com", &bots).is_none());
    }

    #[test]
    fn the_popup_lists_bots_by_prefix_and_none_when_nothing_matches() {
        let bots = all(&[custom("Zeca")]);
        let names = |q: &str| matching(&bots, q).into_iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(""), ["Moe", "Fujoshi", "Zeca"]);
        assert_eq!(names("f"), ["Fujoshi"]);
        assert_eq!(names("Z"), ["Zeca"]);
        assert!(names("src/ma").is_empty(), "a file prefix matches no bot, so the file results stay as they are");
    }

    #[test]
    fn validation_fills_ids_and_refuses_duplicates_bad_names_and_too_many() {
        let ok = validate(vec![custom("Zeca"), custom("Ana")]).unwrap();
        assert_eq!(ok.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["zeca", "ana"]);
        assert_eq!(validate(vec![custom("moe")]), Err(BotError::Duplicate("moe".into())), "a built-in name is taken");
        assert_eq!(validate(vec![custom("Ana"), custom("ANA")]), Err(BotError::Duplicate("ANA".into())));
        assert_eq!(validate(vec![custom("  ")]), Err(BotError::NoName));
        assert_eq!(validate(vec![custom("a b")]), Err(BotError::BadName));
        assert_eq!(validate(vec![custom("@a")]), Err(BotError::BadName));
        assert_eq!(validate((0..=MAX_CUSTOM).map(|i| custom(&format!("b{i}"))).collect()), Err(BotError::TooMany));
        assert!(validate((0..MAX_CUSTOM).map(|i| custom(&format!("b{i}"))).collect()).is_ok());
    }

    #[test]
    fn a_stored_bot_without_the_newer_fields_still_reads() {
        let b: Bot = serde_json::from_str(r#"{"id":"x","name":"X"}"#).unwrap();
        assert_eq!((b.tools, b.agent, b.avatar.as_str()), (BotTools::None, None, ""));
    }
}
