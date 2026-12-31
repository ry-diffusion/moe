//! A bot answers inside the conversation (card #616, ADR 0083). "@Bot text" does not reach the conversation's agent: the Host runs a
//! hidden helper session for the bot (role `bot` or `bot-board`, which `moe_core::is_side` hides like a side chat), sends it the conversation
//! so far (`transcript_context`, cut at the #566 limit) with the bot's instructions, and when the helper's turn ends its words
//! come back to the conversation as an `Item::BotReply`. One helper lives per conversation and bot; it is reused while it stays idle.

use std::path::PathBuf;
use moe_acp::AgentKind;
use moe_core::group_chat::{Kind, named, split_quote, with_quote};
use moe_core::{Item, Level};

use crate::bots::{Bot, BotTools};
use crate::edit::{Assign, SessionEdit};
use crate::host::Host;
use crate::participants::{FUJOSHI_NAME, ProjectAsk, Route, participant_id, route};
use crate::relay::Delivered;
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
}

/// How many times bots may hand the conversation to each other after one message of the user (card #616): the chain ends there.
pub const MAX_HOPS: u8 = 3;

/// What a bot is told the first time: who it is and the conversation, as one preamble.
pub fn first_preamble(bot: &Bot, context: &str) -> String {
    format!("{}\n\n## The conversation you were called into\n\nThe user is talking with another agent and wrote \"@{}\" to bring you in. Answer only the last request. To bring another bot in, start a line with its name (\"@Name what you ask\"); bots hand over a few times at most. The conversation so far is below.\n\n{context}", bot.instructions, bot.name)
}

/// What a bot is told when it comes back: what happened in the conversation since it last looked, cut to the #566 limit.
pub fn catch_up(missed: &str) -> String {
    let skip = missed.chars().count().saturating_sub(CONTEXT_CHARS);
    let missed: String = missed.chars().skip(skip).collect();
    format!("[Since your last answer the conversation continued:]\n\n{missed}\n[The new request:]\n")
}

fn asked(who: &str) -> Delivered {
    Delivered { kind: "sent", text: format!("sent: {who} was asked") }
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

    /// "@Name text" typed in conversation `main` (`shown` is what the user wrote): the message is put in the conversation, the bot's
    /// helper is asked, and the answer lands later (`bot_turn_done`). The conversation's own agent is not called.
    pub fn bot_ask(&mut self, main: u64, bot_id: &str, shown: String, ask: String) {
        self.bot_hops.remove(&main);
        self.bot_ask_inner(main, bot_id, Some(shown), ask);
    }

    /// `shown` is the user's own message to put in the conversation; a bot handing over to another shows nothing here, its own reply (which
    /// holds the "@Other ...") is already on screen.
    fn bot_ask_inner(&mut self, main: u64, bot_id: &str, shown: Option<String>, ask: String) {
        let Some(bot) = self.all_bots().into_iter().find(|b| b.id == bot_id) else {
            tracing::warn!(main, bot_id, "bot_ask: no such bot");
            return;
        };
        let Some(m) = self.session(main).filter(|m| m.transcript_loaded) else {
            tracing::warn!(main, "bot_ask: the conversation is not loaded");
            return;
        };
        if self.bot_helpers.iter().any(|h| h.main == main && h.bot == bot.id && self.session(h.sid).is_some_and(|s| s.running)) {
            let note = self.i18n.ta("bot-still-answering", &[("name", bot.name.clone().into())]);
            self.group_note(main, shown, note);
            return;
        }
        let agent = bot.agent.as_deref().and_then(AgentKind::from_code).unwrap_or(m.agent);
        let title = m.display_title().to_string();
        let context = transcript_context(m);
        let now = u64::try_from(crate::retry_host::now_secs()).unwrap_or(0);
        let main_len = m.t.items.len();
        let existing = self.bot_helpers.iter().position(|h| h.main == main && h.bot == bot.id && self.session(h.sid).is_some_and(|s| !s.archived && s.agent == agent && s.profile_id == bot.profile_id));
        let missed = existing.map(|i| items_markdown(self.session(main).map(|m| m.t.items.iter().skip(self.bot_helpers[i].seen)).into_iter().flatten()));
        if let Some(shown) = shown {
            self.push_item(main, Item::User { text: shown, images: vec![], files: vec![], at: now, system: None });
        }
        let seen = self.session(main).map_or(main_len, |m| m.t.items.len());
        let (sid, text) = if let (Some(i), Some(missed)) = (existing, missed) {
            self.bot_helpers[i].seen = seen;
            (self.bot_helpers[i].sid, format!("{}{ask}", catch_up(&missed)))
        } else {
            let sid = self.start_bot_helper(main, &bot, agent, &title, &context);
            self.bot_helpers.retain(|h| !(h.main == main && h.bot == bot.id));
            self.bot_helpers.push(BotHelper { main, bot: bot.id.clone(), sid, seen });
            (sid, ask)
        };
        tracing::info!(main, helper = sid, bot = %bot.id, "bot asked");
        self.send_prompt(sid, text, vec![], vec![], None);
    }

    /// The hidden session for `bot` in conversation `main`, with its role stored on it; nothing is sent yet.
    pub fn start_bot_helper(&mut self, main: u64, bot: &Bot, agent: AgentKind, title: &str, context: &str) -> u64 {
        // A bot that can reach the orchestrator works for the project (it asks the project's orchestrator); another reads where the conversation is.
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
        // The role is the session's own, so it is saved with it and still limits the helper's MCP calls after a restart (`check_role`, ADR 0053):
        // `bot` (talk only) or `bot-board` (it may also send the orchestrator a request), never `side`, which is not limited.
        let role = match bot.tools {
            BotTools::None => crate::orchestra::BOT,
            BotTools::Board => crate::orchestra::BOT_BOARD,
        };
        self.edit(
            sid,
            SessionEdit::Assign(Assign { role: Some(role), title: Some(format!("↳ @{} · {title}", bot.name)), level: Some(Level::Off), preamble: Some(first_preamble(bot, context)), ..Assign::default() }),
        );
        sid
    }

    pub(crate) fn push_item(&mut self, sid: u64, item: Item) {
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
        let (said, failed, tools) = crate::chat_ask::said_in(helper.t.items.iter().skip(from));
        let item = if said.is_empty() {
            Item::Error { text: self.i18n.ta("bot-failed", &[("name", bot.name.clone().into()), ("why", failed.first().cloned().unwrap_or_else(|| self.i18n.t("bot-no-answer")).into())]) }
        } else {
            Item::BotReply { bot: bot.id.clone(), name: bot.name.clone(), avatar: Some(bot.avatar.clone()).filter(|a| !a.is_empty()), text: said.join("\n\n"), at: u64::try_from(crate::retry_host::now_secs()).unwrap_or(0), tools, post: None }
        };
        // `seen` stays: the next catch-up repeats the helper's own answer, which costs a few lines and loses nothing the agent said meanwhile.
        let reply = match &item {
            Item::BotReply { text, .. } => Some(text.clone()),
            _ => None,
        };
        self.push_item(h.main, item);
        if let Some(text) = reply {
            self.bot_chain(h.main, &bot, &text);
        }
        self.changes.notify(crate::host::Change::Sessions);
    }

    /// The hop limit and the loop guard for one hand-over between participants; when it is refused the chat gets a note. Counts the hop.
    fn hand_over_allowed(&mut self, main: u64, from: &Bot, to_name: &str, ask: &str) -> bool {
        let hops = self.bot_hops.get(&main).copied().unwrap_or(0);
        if hops >= MAX_HOPS {
            tracing::info!(main, hops, "participants stopped handing over: the hop limit");
            self.push_item(main, Item::Error { text: self.i18n.ta("bot-hops-stopped", &[("n", u64::from(MAX_HOPS).into())]) });
            return false;
        }
        if self.loop_guard.check(&format!("bot:{}", from.id), main, ask) != moe_core::loopguard::Verdict::Deliver {
            tracing::warn!(main, from = %from.id, to = to_name, "hand-over repeated: not delivered");
            self.push_item(main, Item::Error { text: self.i18n.ta("bot-same-again", &[("from", from.name.clone().into()), ("to", to_name.to_string().into())]) });
            return false;
        }
        self.bot_hops.insert(main, hops + 1);
        true
    }

    /// The first line of `reply` that starts with a project's name (not the participant `from` itself).
    fn project_handover(&self, from_id: &str, reply: &str) -> Option<ProjectAsk> {
        let ments = self.mentionable();
        reply.lines().filter(|l| l.trim_start().starts_with('@')).find_map(|l| match route(l, &ments) {
            Route::Projects(v) => v.into_iter().find(|a| participant_id(&a.path) != from_id && !a.ask.is_empty()),
            _ => None,
        })
    }

    /// A bot's answer that starts a line with "@Other request" hands the conversation to that bot: bots talk to each other, at most
    /// [`MAX_HOPS`] times after one message of the user, and never the same ask three times (the guard of #560, `LoopGuard`).
    pub(crate) fn bot_chain(&mut self, main: u64, from: &Bot, reply: &str) {
        let bots = self.all_bots();
        let found = reply.lines().find_map(|l| crate::bots::parse_mention(l, &bots).filter(|(b, _)| b.id != from.id)).map(|(b, ask)| (b.id.clone(), ask.to_string()));
        // A line that starts with a project's name hands the chat to that project (card #647).
        let project = if found.is_some() { None } else { self.project_handover(&from.id, reply) };
        if let Some(p) = project {
            if !self.hand_over_allowed(main, from, &p.name, &p.ask) {
                return;
            }
            let ask = format!("@{} asks you: {}", from.name, p.ask);
            self.project_ask(main, p.path, p.name, None, ask);
            return;
        }
        let Some((to_id, ask)) = found else { return };
        let to_name = self.all_bots().into_iter().find(|b| b.id == to_id).map_or_else(|| to_id.clone(), |b| b.name);
        if !self.hand_over_allowed(main, from, &to_name, &ask) {
            return;
        }
        self.bot_ask_inner(main, &to_id, None, format!("@{} asks you: {ask}", from.name));
    }
}

impl Host {
    /// The user's message, when it is for a participant and not for the conversation's own agent: everything written in a group chat (card #647),
    /// and "@Bot text" anywhere else (card #616). `None` when it is for the agent. Only a message with nothing attached is asked about: what
    /// is attached stays with the agent, so it is not dropped.
    #[allow(clippy::wrong_self_convention)] // it sends, and turns nothing into another thing
    pub(crate) fn to_participants(&mut self, sid: u64, text: &str) -> Option<Result<Delivered, String>> {
        if self.session(sid).is_some_and(|s| self.is_group_chat(s)) {
            return Some(self.group_send(sid, text));
        }
        let bots = self.all_bots();
        let Some((bot, ask)) = crate::bots::parse_mention(text, &bots) else {
            return self.call_agent(sid, text);
        };
        Some(self.takes_asks(sid).map(|()| {
            self.bot_ask(sid, &bot.id, text.to_string(), ask.to_string());
            asked(&bot.name)
        }))
    }

    /// A conversation that is not in memory has no place for the message: it is refused, not dropped.
    fn takes_asks(&self, sid: u64) -> Result<(), String> {
        let loaded = self.session(sid).ok_or("no such session")?.transcript_loaded;
        if loaded { Ok(()) } else { Err("the conversation is still being loaded; send it again in a moment".into()) }
    }

    /// Gives a message of group chat `sid` to who it calls: the projects, or the Fujoshi. The quote of a reply (`with_quote`) is shown and not
    /// routed; a reply to a project with no "@" of its own goes to that project.
    pub fn group_send(&mut self, sid: u64, text: &str) -> Result<Delivered, String> {
        self.group_reply(sid, text, None)
    }

    /// [`Self::group_send`] of a reply that `also` goes to a project besides who it mentions: the author of what agents told each other.
    pub(crate) fn group_reply(&mut self, sid: u64, text: &str, also: Option<PathBuf>) -> Result<Delivered, String> {
        self.takes_asks(sid)?;
        let (quote, said) = split_quote(text);
        let projects = self.mentionable();
        let mut to = route(said, &projects);
        if let (Route::Fujoshi(ask), Some(quote), Some(s)) = (&to, quote, self.session(sid))
            && !said.trim_start().starts_with('@')
            && let Kind::Project(path) = named(&quote.name, "", s.t.items.iter()).kind
            && let Some(m) = projects.into_iter().find(|m| m.path == path)
        {
            // The orchestrator reads what is being answered with the answer.
            to = Route::Projects(vec![ProjectAsk { path, name: m.name, ask: with_quote(&quote, ask) }]);
        }
        if let (Route::Projects(asks), Some(path), Some(quote)) = (&mut to, also, split_quote(text).0)
            && !asks.iter().any(|a| a.path == path)
            && let Some(m) = self.mentionable().into_iter().find(|m| m.path == path)
        {
            asks.push(ProjectAsk { path, name: m.name, ask: with_quote(&quote, said) });
        }
        let shown = text.to_string();
        let (who, note) = match to {
            Route::Fujoshi(ask) => {
                self.bot_ask(sid, crate::bots::FUJOSHI, shown, ask);
                return Ok(asked(FUJOSHI_NAME));
            }
            Route::Unknown(name) => (name, "group-unknown"),
            Route::Projects(asks) => {
                if let Some(empty) = asks.iter().find(|a| a.ask.is_empty()) {
                    (empty.name.clone(), "group-empty-ask")
                } else {
                    let names: Vec<_> = asks.iter().map(|a| a.name.clone()).collect();
                    let mut shown = Some(shown);
                    for a in asks {
                        self.project_ask(sid, a.path, a.name, shown.take(), a.ask);
                    }
                    return Ok(asked(&names.join(", ")));
                }
            }
        };
        tracing::info!(sid, note, "group message for nobody");
        let note = self.i18n.ta(note, &[("name", who.into())]);
        self.group_note(sid, Some(shown), note);
        Ok(Delivered { kind: "sent", text: "sent: nobody was asked, the chat says why".into() })
    }

    /// Puts the user's message (`None`: it is there already) and a note in chat `main`, with nobody asked: an unknown name, an empty ask, a
    /// participant that cannot take it now.
    pub(crate) fn group_note(&mut self, main: u64, shown: Option<String>, note: String) {
        let now = u64::try_from(crate::retry_host::now_secs()).unwrap_or(0);
        if let Some(text) = shown {
            self.push_item(main, Item::User { text, images: vec![], files: vec![], at: now, system: None });
        }
        self.push_item(main, Item::Error { text: note });
        self.changes.notify(crate::host::Change::Sessions);
    }
}
