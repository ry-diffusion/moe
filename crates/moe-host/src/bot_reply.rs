//! A bot answers inside the conversation (card #616, ADR 0083). "@Bot text" does not reach the conversation's agent: the Host runs a
//! hidden helper session for the bot (role `bot` or `bot-board`, which `moe_core::is_side` hides like a side chat), sends it the conversation
//! so far (`transcript_context`, cut at the #566 limit) with the bot's instructions, and when the helper's turn ends its words
//! come back to the conversation as an `Item::BotReply`. One helper lives per conversation and bot; it is reused while it stays idle.

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use std::path::PathBuf;

use crate::bots::{Bot, BotTools};
use crate::edit::{Assign, SessionEdit};
use crate::host::Host;
use crate::participants::{Mentionable, ProjectAsk, Route, participant_id, route};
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
    /// A project that joined the chat (card #647): its own visible session (a child of the chat, in the project's folder) answers, and this
    /// stands in for the [`Bot`] it is not. `None` for a bot.
    pub participant: Option<Bot>,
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
            self.push_item(main, Item::Error { text: self.i18n.ta("bot-still-answering", &[("name", bot.name.clone().into())]) });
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
            self.bot_helpers.push(BotHelper { main, bot: bot.id.clone(), sid, seen, participant: None });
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
        let Some(bot) = h.participant.clone().or_else(|| self.all_bots().into_iter().find(|b| b.id == h.bot)) else { return };
        let Some(helper) = self.session(sid) else { return };
        let from = helper.t.items.iter().rposition(|i| matches!(i, Item::User { .. })).map_or(0, |i| i + 1);
        let (mut said, mut failed, mut tools) = (Vec::new(), Vec::new(), 0u32);
        for it in helper.t.items.iter().skip(from) {
            match it {
                Item::Tool(_) => tools += 1,
                Item::Agent { text, .. } if !text.trim().is_empty() => said.push(text.trim().to_string()),
                Item::Error { text } => failed.push(text.clone()),
                _ => {}
            }
        }
        let item = if said.is_empty() {
            Item::Error { text: self.i18n.ta("bot-failed", &[("name", bot.name.clone().into()), ("why", failed.first().cloned().unwrap_or_else(|| self.i18n.t("bot-no-answer")).into())]) }
        } else {
            Item::BotReply { bot: bot.id.clone(), name: bot.name.clone(), avatar: Some(bot.avatar.clone()).filter(|a| !a.is_empty()), text: said.join("\n\n"), at: u64::try_from(crate::retry_host::now_secs()).unwrap_or(0), tools }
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
        let ments: Vec<Mentionable> = self.projects.iter().map(|p| Mentionable { path: p.clone(), name: self.project_name(p) }).collect();
        reply.lines().filter(|l| l.trim_start().starts_with('@')).find_map(|l| match route(l, &ments) {
            Route::Projects(v) => v.into_iter().find(|a| participant_id(&a.path) != from_id && !a.ask.is_empty()),
            _ => None,
        })
    }

    /// A bot's answer that starts a line with "@Other request" hands the conversation to that bot: bots talk to each other, at most
    /// [`MAX_HOPS`] times after one message of the user, and never the same ask three times (the guard of #560, `LoopGuard`).
    fn bot_chain(&mut self, main: u64, from: &Bot, reply: &str) {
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

/// The permission mode of a project's session in a group chat: it approves its own tools (see `Host::project_ask`).
pub const PROJECT_PERM_MODE: &str = "bypassPermissions";

/// What a project is told the first time it is brought into a chat: where it is and the conversation, as one preamble.
pub fn project_preamble(name: &str, context: &str) -> String {
    format!("You were brought into a group chat by the user with \"@{name}\". You work in this project's folder. Answer in the chat: the user sees your final words there, and your tool calls stay folded. Answer only the last request. To bring another participant in, start a line with its name (\"@Name what you ask\"). The conversation so far is below.\n\n{context}")
}

impl Host {
    /// A project joins chat `main` (card #647): "@Project text". Its agent is a normal session in the project's folder, a child of the chat;
    /// the first ask starts it with the chat so far, the next ones go to the same session with what the chat did since. Its answer lands in
    /// the chat under the project's name (`bot_collect`). `shown` is the user's message to put in the chat (`None` for a hand-over).
    pub fn project_ask(&mut self, main: u64, project: PathBuf, name: String, shown: Option<String>, ask: String) {
        if shown.is_some() {
            self.bot_hops.remove(&main);
        }
        let id = participant_id(&project);
        let who = Bot { id: id.clone(), name: name.clone(), avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: BotTools::None, builtin: false };
        let Some(m) = self.session(main).filter(|m| m.transcript_loaded) else {
            tracing::warn!(main, "project_ask: the chat is not loaded");
            return;
        };
        let (agent, context) = (m.agent, transcript_context(m));
        let existing = self.project_session(main, &id, &project);
        if let Some((sid, _)) = existing
            && self.session(sid).is_some_and(|s| s.running)
        {
            self.push_item(main, Item::Error { text: self.i18n.ta("bot-still-answering", &[("name", name.clone().into())]) });
            return;
        }
        let now = u64::try_from(crate::retry_host::now_secs()).unwrap_or(0);
        let missed = existing.map(|(_, seen)| items_markdown(self.session(main).map(|m| m.t.items.iter().skip(seen)).into_iter().flatten()));
        if let Some(shown) = shown {
            self.push_item(main, Item::User { text: shown, images: vec![], files: vec![], at: now, system: None });
        }
        let seen = self.session(main).map_or(0, |m| m.t.items.len());
        self.bot_helpers.retain(|h| !(h.main == main && h.bot == id));
        // The user's call (2026-12-14): a project in a group chat approves its own tools. Nobody watches its session there, so a prompt
        // would hang the chat on "typing" forever. A session made before this is switched when it is asked again.
        let (sid, text) = if let (Some((sid, _)), Some(missed)) = (existing, missed) {
            if let Some(s) = self.session_mut(sid) {
                s.perm_mode = PROJECT_PERM_MODE.into();
            }
            (sid, format!("{}{ask}", catch_up(&missed)))
        } else {
            let sid = self.insert_session(agent, project.clone(), Some(main), None, Level::default(), PROJECT_PERM_MODE);
            let summary: String = ask.lines().next().unwrap_or_default().chars().take(60).collect();
            self.edit(sid, SessionEdit::Assign(Assign { title: Some(format!("{name}: {summary}")), preamble: Some(project_preamble(&name, &context)), ..Assign::default() }));
            (sid, ask)
        };
        self.bot_helpers.push(BotHelper { main, bot: id, sid, seen, participant: Some(who) });
        tracing::info!(main, session = sid, project = %project.display(), "project asked in the chat");
        self.send_prompt(sid, text, vec![], vec![], None);
    }

    /// The session that answers for the project in chat `main`, and how many of the chat's items it has been told about: the one in use, or,
    /// after a restart, the chat's child session in that folder (told about the chat up to the project's last reply).
    fn project_session(&self, main: u64, id: &str, project: &std::path::Path) -> Option<(u64, usize)> {
        if let Some(h) = self.bot_helpers.iter().find(|h| h.main == main && h.bot == id)
            && self.session(h.sid).is_some_and(|s| !s.archived)
        {
            return Some((h.sid, h.seen));
        }
        let sid = self.sessions.iter().find(|s| s.parent == Some(main) && s.role == "chat" && !s.archived && s.cwd == project)?.id;
        let seen = self.session(main).and_then(|m| m.t.items.iter().rposition(|i| matches!(i, Item::BotReply { bot, .. } if bot == id))).map_or(0, |i| i + 1);
        Some((sid, seen))
    }

    /// Puts the user's message and a note in chat `main`, with nobody asked: an unknown name, an empty ask.
    pub fn group_note(&mut self, main: u64, shown: String, note: String) {
        let now = u64::try_from(crate::retry_host::now_secs()).unwrap_or(0);
        self.push_item(main, Item::User { text: shown, images: vec![], files: vec![], at: now, system: None });
        self.push_item(main, Item::Error { text: note });
        self.changes.notify(crate::host::Change::Sessions);
    }
}
