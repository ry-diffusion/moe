//! A bot answers inside the conversation (card #616, ADR 0083). "@Bot text" does not reach the conversation's agent: the Host runs a
//! hidden helper session for the bot (role `side`, so every list that hides side chats hides it too), sends it the conversation
//! so far (`transcript_context`, cut at the #566 limit) with the bot's instructions, and when the helper's turn ends its words
//! come back to the conversation as an `Item::BotReply`. One helper lives per conversation and bot; it is reused while it stays idle.

use moe_acp::AgentKind;
use moe_core::{Item, Level};

use crate::bots::{Bot, BotTools};
use crate::edit::{Assign, SessionEdit};
use crate::host::Host;
use crate::sessions::{CONTEXT_CHARS, items_markdown, transcript_context};

/// How long after the end of a bot's turn its answer is read: a late chunk still counts.
const BOT_GRACE: std::time::Duration = std::time::Duration::from_millis(300);

/// The hidden session that answers for `bot` in conversation `main`.
#[derive(Clone, Debug)]
pub struct BotHelper {
    pub main: u64,
    pub bot: String,
    pub sid: u64,
    /// How many items of the conversation the helper has been told about.
    pub seen: usize,
    /// The helper may not call the board tools: its MCP role is `bot` (`check_role`).
    pub limited: bool,
}

/// What a bot is told the first time: who it is and the conversation, as one preamble.
pub fn first_preamble(bot: &Bot, context: &str) -> String {
    format!("{}\n\n## The conversation you were called into\n\nThe user is talking with another agent and wrote \"@{}\" to bring you in. Answer only the last request; the conversation so far is below.\n\n{context}", bot.instructions, bot.name)
}

/// What a bot is told when it comes back: what happened in the conversation since it last looked, cut to the #566 limit.
pub fn catch_up(missed: &str) -> String {
    let skip = missed.chars().count().saturating_sub(CONTEXT_CHARS);
    let missed: String = missed.chars().skip(skip).collect();
    format!("[Since your last answer the conversation continued:]\n\n{missed}\n[The new request:]\n")
}

impl Host {
    /// The bots as the Host knows them: the built-in ones, then the user's.
    pub fn all_bots(&self) -> Vec<Bot> {
        crate::bots::all(&self.bots)
    }

    /// Replaces the user's bots (Settings) after checking the list; the stored setting follows.
    pub fn set_bots(&mut self, custom: Vec<Bot>) -> Result<(), crate::bots::BotError> {
        self.bots = crate::bots::validate(custom)?;
        crate::bots::save(&self.bots);
        Ok(())
    }

    /// The MCP role of a session: `bot` for a bot's helper that has no board tools, else the session's own (`check_role`, ADR 0053).
    pub fn mcp_role_of(&self, sid: u64, role: &str) -> String {
        if self.bot_helpers.iter().any(|h| h.sid == sid && h.limited) { "bot".to_string() } else { role.to_string() }
    }

    /// "@Name text" typed in conversation `main` (`shown` is what the user wrote): the message is put in the conversation, the bot's
    /// helper is asked, and the answer lands later (`bot_turn_done`). The conversation's own agent is not called.
    pub fn bot_ask(&mut self, main: u64, bot_id: &str, shown: String, ask: String) {
        let Some(bot) = self.all_bots().into_iter().find(|b| b.id == bot_id) else {
            tracing::warn!(main, bot_id, "bot_ask: no such bot");
            return;
        };
        let Some(m) = self.session(main).filter(|m| m.transcript_loaded) else {
            tracing::warn!(main, "bot_ask: the conversation is not loaded");
            return;
        };
        if self.bot_helpers.iter().any(|h| h.main == main && h.bot == bot.id && self.session(h.sid).is_some_and(|s| s.running)) {
            self.push_item(main, Item::Error { text: format!("@{} is still answering the last request", bot.name) });
            return;
        }
        let agent = bot.agent.as_deref().and_then(AgentKind::from_code).unwrap_or(m.agent);
        let title = m.display_title().to_string();
        let context = transcript_context(m);
        let now = u64::try_from(crate::retry_host::now_secs()).unwrap_or(0);
        let main_len = m.t.items.len();
        let existing = self.bot_helpers.iter().position(|h| h.main == main && h.bot == bot.id && self.session(h.sid).is_some_and(|s| !s.archived && s.agent == agent && s.profile_id == bot.profile_id));
        let missed = existing.map(|i| items_markdown(self.session(main).map(|m| m.t.items.iter().skip(self.bot_helpers[i].seen)).into_iter().flatten()));
        self.push_item(main, Item::User { text: shown, images: vec![], files: vec![], at: now, system: None });
        let seen = self.session(main).map_or(main_len, |m| m.t.items.len());
        let (sid, text) = match (existing, missed) {
            (Some(i), Some(missed)) => {
                self.bot_helpers[i].seen = seen;
                (self.bot_helpers[i].sid, format!("{}{ask}", catch_up(&missed)))
            }
            _ => {
                let sid = self.start_bot_helper(main, &bot, agent, &title, &context);
                self.bot_helpers.retain(|h| !(h.main == main && h.bot == bot.id));
                self.bot_helpers.push(BotHelper { main, bot: bot.id.clone(), sid, seen, limited: bot.tools == BotTools::None });
                (sid, ask)
            }
        };
        tracing::info!(main, helper = sid, bot = %bot.id, "bot asked");
        self.send_prompt(sid, text, vec![], vec![], None);
    }

    fn start_bot_helper(&mut self, main: u64, bot: &Bot, agent: AgentKind, title: &str, context: &str) -> u64 {
        // A bot with the board tools works for the project (a card is filed there); another reads where the conversation is.
        let cwd = match bot.tools {
            BotTools::Board => self.project_of(main),
            BotTools::None => None,
        }
        .or_else(|| self.session(main).map(|m| m.cwd.clone()))
        .unwrap_or_default();
        let sid = self.insert_session(agent, cwd, Some(main), None, Level::Off, "default");
        if let Some(s) = self.session_mut(sid) {
            s.profile_id.clone_from(&bot.profile_id);
        }
        self.edit(
            sid,
            SessionEdit::Assign(Assign { role: Some("side"), title: Some(format!("↳ @{} · {title}", bot.name)), level: Some(Level::Off), preamble: Some(first_preamble(bot, context)), ..Assign::default() }),
        );
        sid
    }

    fn push_item(&mut self, sid: u64, item: Item) {
        if let Some(s) = self.session_mut(sid) {
            s.t.items.push(item);
        }
        self.save(sid);
    }

    /// The turn of session `sid` ended: if it was a bot's helper, its answer is collected after a short grace, because the last chunk of
    /// a reply can reach the Host after the end of the turn (card #574).
    pub fn bot_turn_done(&mut self, sid: u64) {
        if !self.bot_helpers.iter().any(|h| h.sid == sid) {
            return;
        }
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime.after(BOT_GRACE, move || me.post_named("bot_collect", move |h| h.bot_collect(sid))).detach();
    }

    /// The words the helper said since the request go into the conversation under the bot's name (or the failure does).
    pub fn bot_collect(&mut self, sid: u64) {
        let Some(h) = self.bot_helpers.iter().find(|h| h.sid == sid).cloned() else { return };
        let Some(bot) = self.all_bots().into_iter().find(|b| b.id == h.bot) else { return };
        let Some(helper) = self.session(sid) else { return };
        let from = helper.t.items.iter().rposition(|i| matches!(i, Item::User { .. })).map_or(0, |i| i + 1);
        let (mut said, mut failed) = (Vec::new(), Vec::new());
        for it in helper.t.items.iter().skip(from) {
            match it {
                Item::Agent { text, .. } if !text.trim().is_empty() => said.push(text.trim().to_string()),
                Item::Error { text } => failed.push(text.clone()),
                _ => {}
            }
        }
        let item = if !said.is_empty() {
            Item::BotReply { bot: bot.id.clone(), name: bot.name.clone(), avatar: Some(bot.avatar.clone()).filter(|a| !a.is_empty()), text: said.join("\n\n") }
        } else {
            Item::Error { text: format!("@{}: {}", bot.name, failed.first().map_or("no answer", String::as_str)) }
        };
        // `seen` stays: the next catch-up repeats the helper's own answer, which costs a few lines and loses nothing the agent said meanwhile.
        self.push_item(h.main, item);
        self.changes.notify(crate::host::Change::Sessions);
    }
}
