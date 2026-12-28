//! The Hub (ADR 0198): the one group chat with every project's orchestrator. It is a group chat like the others (`participants`,
//! `chat_ask`); this module adds the posts: an agent's `hub_post`, and Moe's own post for each thing that waits for the person.
//! (`hub.rs` is another thing: the transport of the clients.)

use moe_core::group_chat::{Quote, participant_id, snippet, split_quote, with_quote};
use moe_core::{Item, Level, Permission, Post, PostCard, Wait};
use moe_proto::{Answers, ErrorCode, HubMark, ProtoError, Reply};
use serde_json::Value;

use crate::host::Host;
use crate::session::Session;

/// The stored key of the Hub's session, and how much of it the person saw.
const HUB_KEY: &str = "hub";
const HUB_SEEN: &str = "hub_seen";
/// The waiting cards that share one post of their project, by id.
const HUB_JOINED: &str = "hub_joined";

/// An orchestrator posts at most this many times in [`BURST_SECS`], and this many in an hour.
const BURST: usize = 3;
const BURST_SECS: u64 = 600;
const PER_HOUR: usize = 6;
pub const MAX_POST_CHARS: usize = 2000;
const MAX_OPTIONS: usize = 4;
const MAX_OPTION_CHARS: usize = 60;
/// More cards of one project than this, found waiting at once, share one post: the first start of the Hub finds dozens.
const ALONE: usize = 3;
const NAMED: usize = 8;
/// A permission or question that waits is near the end of its transcript: the agent is stopped on it.
pub const ASK_TAIL: usize = 50;

fn now() -> u64 {
    u64::try_from(crate::retry_host::now_secs()).unwrap_or(0)
}

fn post_of(it: &Item) -> Option<&Post> {
    match it {
        Item::BotReply { post, .. } => post.as_deref(),
        _ => None,
    }
}

/// A post that still asks for an answer.
fn open(p: &Post) -> bool {
    p.done.is_none() && (p.wait.is_some() || !p.options.is_empty())
}

fn said(bot: String, name: String, text: String, post: Post) -> Item {
    Item::BotReply { bot, name, avatar: None, text, at: now(), tools: 0, post: Some(Box::new(post)) }
}

/// The buttons of a request: its allow and reject answers, or the labels of its one single-choice question.
fn choices(p: &Permission) -> Vec<String> {
    let all: Vec<String> = match p.questions.as_slice() {
        [] => p.options.iter().map(|o| o.name.clone()).collect(),
        [q] if !q.multi => q.options.iter().map(|o| o.0.clone()).collect(),
        _ => Vec::new(),
    };
    all.into_iter().take(MAX_OPTIONS).collect()
}

fn asked(p: &Permission) -> String {
    match (p.questions.as_slice(), p.command.as_deref()) {
        ([], Some(command)) => format!("{}\n```\n{command}\n```", p.title),
        ([], None) => p.title.clone(),
        (all, _) => all.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join("\n"),
    }
}

impl Host {
    pub fn hub_id(&self) -> Option<u64> {
        self.sessions.iter().find(|s| !self.hub_key.is_empty() && s.key == self.hub_key).map(|s| s.id)
    }

    /// The Hub, made at the first start and found again after. Runs when the stored sessions are in.
    pub fn ensure_hub(&mut self) -> u64 {
        if self.hub_key.is_empty() {
            self.hub_key = crate::store::setting(HUB_KEY).unwrap_or_default();
            self.hub_seen = crate::store::setting(HUB_SEEN).and_then(|v| v.parse().ok()).unwrap_or(0);
            self.hub_joined = crate::store::setting(HUB_JOINED).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        }
        if let Some(id) = self.hub_id() {
            if let Some(s) = self.session_mut(id) {
                s.archived = false;
            }
            return id;
        }
        let home = crate::settings::data_dir().join("chats");
        if let Err(e) = std::fs::create_dir_all(&home) {
            tracing::warn!(error = %e, "the folder of the chats was not made");
        }
        let id = self.insert_session(self.new_session.agent, home, None, None, Level::Off, "default");
        if let Some(s) = self.session_mut(id) {
            s.role = "chat".into();
            s.title = "Hub".into();
            s.transcript_loaded = true;
            self.hub_key = s.key.clone();
        }
        self.hub_seen = 0;
        crate::store::set_setting("hub", HUB_KEY, &self.hub_key);
        crate::store::set_setting("hub_seen", HUB_SEEN, "0");
        self.save(id);
        tracing::info!(id, "the Hub was made");
        id
    }

    /// What a list says of the Hub's session; `None` for every other.
    pub(crate) fn hub_mark(&self, s: &Session) -> Option<HubMark> {
        if self.hub_key.is_empty() || s.key != self.hub_key {
            return None;
        }
        let seen = self.hub_seen.min(s.t.items.len());
        // Agents talking among themselves is not news for the person.
        let new = s.t.items.iter().skip(seen).filter(|it| matches!(it, Item::BotReply { .. }) && post_of(it).is_none_or(|p| p.to.is_none())).count();
        let waits = s.t.items.iter().filter(|it| post_of(it).is_some_and(open)).count();
        Some(HubMark { seen, new, waits })
    }

    pub(crate) fn hub_saw(&mut self, sid: u64, upto: usize) -> Result<Reply, ProtoError> {
        if self.hub_id() != Some(sid) {
            return Err(ProtoError::new(ErrorCode::Conflict, "it is not the Hub"));
        }
        let upto = upto.min(self.session(sid).map_or(0, |s| s.t.items.len()));
        if upto > self.hub_seen {
            self.hub_seen = upto;
            crate::store::set_setting("hub_seen", HUB_SEEN, &upto.to_string());
            self.changes.notify(crate::host::Change::Sessions);
        }
        Ok(Reply::Ack)
    }

    /// `hub_post` from orchestrator `sid`. Posts never hand the chat to another agent: only the person's answer goes on.
    pub fn hub_post(&mut self, sid: u64, args: &Value) -> Result<String, String> {
        let text = args["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("text is required")?.to_string();
        if text.chars().count() > MAX_POST_CHARS {
            return Err(format!("text is over {MAX_POST_CHARS} characters; shorten it and call hub_post again"));
        }
        let options = match &args["options"] {
            Value::Null => Vec::new(),
            v => v.as_array().ok_or("options is a list of short texts")?.iter().map(|o| o.as_str().map(str::trim).filter(|o| !o.is_empty() && o.chars().count() <= MAX_OPTION_CHARS).map(String::from)).collect::<Option<Vec<_>>>().ok_or_else(|| format!("each option is a text of at most {MAX_OPTION_CHARS} characters"))?,
        };
        if options.len() > MAX_OPTIONS {
            return Err(format!("at most {MAX_OPTIONS} options"));
        }
        let project = self.project_of(sid).ok_or("calling session is gone")?;
        let card = match args["card"].as_i64() {
            None => None,
            Some(id) => {
                let c = self.cached_card(id).filter(|c| std::path::Path::new(&c.project) == project).ok_or("no card of this project has that number")?;
                Some(PostCard { id, code: c.code() })
            }
        };
        let hub = self.ensure_hub();
        let (bot, name) = (participant_id(&project), self.project_name(&project));
        let at = now();
        // This project's own posts, newest first, with when each was made.
        let mine: Vec<(usize, u64, &Post)> = self
            .session(hub)
            .into_iter()
            .flat_map(|s| s.t.items.iter().enumerate().rev())
            .filter_map(|(i, it)| match it {
                Item::BotReply { bot: by, at, post: Some(p), .. } if *by == bot && p.wait.is_none() && p.to.is_none() => Some((i, *at, &**p)),
                _ => None,
            })
            .take_while(|(_, then, _)| at.saturating_sub(*then) < 3600)
            .collect();
        let same = card.as_ref().and_then(|c| mine.iter().find(|(_, then, p)| p.done.is_none() && p.card.as_ref() == Some(c) && at.saturating_sub(*then) < BURST_SECS)).map(|m| m.0);
        if same.is_none() {
            let lately = mine.iter().filter(|m| at.saturating_sub(m.1) < BURST_SECS).count();
            if lately >= BURST || mine.len() >= PER_HOUR {
                return Err(format!("not posted: the Hub takes at most {BURST} posts of a project in 10 minutes and {PER_HOUR} in an hour. Keep this for later and join it with the rest, or leave it on the card."));
            }
        }
        let post = Post { card, options, ..Post::default() };
        match same {
            Some(i) => {
                if let Some(Item::BotReply { text: was, post: p, .. }) = self.session_mut(hub).and_then(|s| s.t.items.get_mut(i)) {
                    (*was, *p) = (text, Some(Box::new(post)));
                }
                self.save(hub);
            }
            None => self.push_item(hub, said(bot, name, text, post)),
        }
        self.changes.notify(crate::host::Change::Sessions);
        Ok(if same.is_some() { "the post about this card was updated" } else { "posted in the Hub" }.into())
    }

    /// A message of an agent of one project to a session of another, once it was delivered (ADR 0198): the Hub shows it, and nothing
    /// there calls the person or the limit of `hub_post`. Inside one project nothing is written.
    pub(crate) fn hub_relay(&mut self, from: u64, to: u64, msg: &str) {
        let listed = |p: &std::path::PathBuf| self.projects.contains(p);
        let (Some(a), Some(b)) = (self.project_of(from).filter(listed), self.project_of(to).filter(listed)) else { return };
        if a == b {
            return;
        }
        let hub = self.ensure_hub();
        let (bot, other) = (participant_id(&a), participant_id(&b));
        let (name, addressed) = (self.project_name(&a), self.project_name(&b));
        let cut = msg.chars().count() > MAX_POST_CHARS;
        let mut text = msg.trim().to_string();
        if cut {
            text = format!("{}…", text.chars().take(MAX_POST_CHARS).collect::<String>().trim_end());
        }
        // An answer shows what it answers: the last words between the two, when they were the other's.
        let last = self.session(hub).into_iter().flat_map(|s| s.t.items.iter().rev()).find_map(|it| match it {
            Item::BotReply { bot: by, text, post: Some(p), .. } if (*by == bot && p.to.as_ref() == Some(&addressed)) || (*by == other && p.to.as_ref() == Some(&name)) => Some((*by == other, snippet(split_quote(text).1))),
            _ => None,
        });
        if let Some((true, snippet)) = last {
            text = with_quote(&Quote { name: addressed.clone(), snippet }, &text);
        }
        let card = self.session(from).and_then(|s| s.card_id).and_then(|id| self.cached_card(id)).map(|c| PostCard { id: c.id, code: c.code() });
        let open = self.session(to).filter(|_| cut).map(|s| s.key.clone());
        self.push_item(hub, said(bot, name, text, Post { card, to: Some(addressed), open, ..Post::default() }));
        self.changes.notify(crate::host::Change::Sessions);
    }

    /// The orchestrator of the project called `name`, for `send_message`'s "@name".
    pub(crate) fn orchestrator_called(&self, name: &str) -> Result<u64, String> {
        let names: Vec<_> = self.projects.iter().map(|p| (self.project_name(p), p)).collect();
        let found: Vec<_> = names.iter().filter(|(n, _)| n.to_lowercase() == name.to_lowercase()).collect();
        let [(_, path)] = found.as_slice() else {
            let all = names.iter().map(|(n, _)| format!("@{n}")).collect::<Vec<_>>().join(", ");
            let why = if found.is_empty() { "no project is called" } else { "more than one project is called" };
            return Err(format!("{why} {name:?}; the projects are {all}"));
        };
        self.coordinator(path).ok_or_else(|| format!("@{name} has no orchestrator running; address a session by its session_id from list_sessions"))
    }

    /// Posts what newly waits for the person (the same as the Inbox: cards in `needs_you`, unanswered permissions and questions) and marks
    /// the posts whose wait is over. Cheap, and run before the state is published, so there is no hook at each place a wait starts or ends.
    pub fn hub_sync(&mut self) {
        let Some(hub) = self.hub_id() else { return };
        let Some(h) = self.session(hub).filter(|h| h.transcript_loaded) else { return };
        // Moe's posts that still stand for their wait. A card's stays one after it is answered, until the card leaves `needs_you`.
        let waiting: Vec<(usize, Wait, Option<i64>, bool)> = h.t.items.iter().enumerate().filter_map(|(i, it)| {
            let p = post_of(it)?;
            let wait = p.wait.clone().filter(|w| *w != Wait::Over && (*w == Wait::Card || p.done.is_none()))?;
            Some((i, wait, p.card.as_ref().map(|c| c.id), p.done.is_some()))
        }).collect();
        // What each wait that is over ended with.
        let mut over: Vec<(usize, String)> = Vec::new();
        for (i, wait, card, _) in &waiting {
            match wait {
                Wait::Card => {
                    if card.and_then(|id| self.cards_by_id.get(&id)).is_none_or(|c| c.lane != "needs_you") {
                        over.push((*i, String::new()));
                    }
                }
                Wait::Ask { session, index } => {
                    let of = self.sessions.iter().find(|s| s.key == *session);
                    match of.map(|s| (s, s.t.items.get(*index))) {
                        // Not read yet: nobody knows.
                        Some((s, _)) if !s.transcript_loaded && !s.archived => {}
                        Some((s, Some(Item::Permission(p)))) if p.answer.is_none() && !s.archived => {}
                        Some((_, Some(Item::Permission(p)))) => over.push((*i, p.answer.clone().unwrap_or_default())),
                        _ => over.push((*i, String::new())),
                    }
                }
                Wait::Over => {}
            }
        }

        let mut new: Vec<Item> = Vec::new();
        let mut joined = self.hub_joined.clone();
        joined.retain(|id| self.cards_by_id.get(id).is_some_and(|c| c.lane == "needs_you"));
        let mut fresh: Vec<&moe_db::Card> = self.cards_sorted.iter().filter(|c| c.lane == "needs_you" && !joined.contains(&c.id) && !waiting.iter().any(|(_, w, id, _)| *w == Wait::Card && *id == Some(c.id))).collect();
        for project in fresh.iter().map(|c| c.project.clone()).collect::<std::collections::BTreeSet<_>>() {
            let crowd: Vec<&moe_db::Card> = fresh.iter().filter(|c| c.project == project).copied().collect();
            if crowd.len() <= ALONE {
                continue;
            }
            joined.extend(crowd.iter().map(|c| c.id));
            fresh.retain(|c| c.project != project);
            let codes = crowd.iter().take(NAMED).map(|c| c.code()).collect::<Vec<_>>().join(", ");
            let text = self.i18n.ta("hub-many-wait", &[("n", crowd.len().into()), ("codes", codes.into()), ("rest", crowd.len().saturating_sub(NAMED).into())]);
            let project = std::path::PathBuf::from(project);
            new.push(said(participant_id(&project), self.project_name(&project), text, Post::default()));
        }
        for c in fresh {
            let project = std::path::PathBuf::from(&c.project);
            let note = c.note.as_deref().map(|n| format!("\n\n{}", snippet(n))).unwrap_or_default();
            let gated = crate::orchestra::needs_acknowledgement(c);
            let options = if gated { vec![self.i18n.t("hub-accept")] } else { Vec::new() };
            let post = Post { card: Some(PostCard { id: c.id, code: c.code() }), options, wait: Some(Wait::Card), ..Post::default() };
            new.push(said(participant_id(&project), self.project_name(&project), format!("{}{note}", c.title), post));
        }
        // Only an agent that is there can be waiting for an answer.
        for s in self.sessions.iter().filter(|s| !s.archived && s.id != hub && (s.running || s.client.is_some()) && !moe_core::is_side(&s.role)) {
            let from = s.t.items.len().saturating_sub(ASK_TAIL);
            for (index, it) in s.t.items.iter().enumerate().skip(from) {
                let Item::Permission(p) = it else { continue };
                let wait = Wait::Ask { session: s.key.clone(), index };
                if p.answer.is_some() || waiting.iter().any(|(_, w, ..)| *w == wait) {
                    continue;
                }
                // A conversation about no project speaks by its own title.
                let project = self.project_of(s.id).filter(|p| *p != crate::settings::data_dir().join("chats"));
                let (bot, name) = match &project {
                    Some(project) => (participant_id(project), self.project_name(project)),
                    None => ("moe".to_string(), s.display_title().to_string()),
                };
                let card = s.card_id.and_then(|id| self.cards_by_id.get(&id)).map(|c| PostCard { id: c.id, code: c.code() });
                new.push(said(bot, name, asked(p), Post { card, options: choices(p), wait: Some(wait), ..Post::default() }));
            }
        }

        if joined != self.hub_joined {
            crate::store::set_setting("hub_joined", HUB_JOINED, &serde_json::to_string(&joined).unwrap_or_default());
            self.hub_joined = joined;
        }
        if over.is_empty() && new.is_empty() {
            return;
        }
        let Some(h) = self.session_mut(hub) else { return };
        for (i, answer) in over {
            if let Some(Item::BotReply { post: Some(p), .. }) = h.t.items.get_mut(i) {
                if p.wait == Some(Wait::Card) {
                    p.wait = Some(Wait::Over);
                }
                p.done.get_or_insert(answer);
            }
        }
        for item in new {
            h.t.items.push(item);
        }
        self.save(hub);
        self.changes.notify(crate::host::Change::Sessions);
    }

    /// The person answered the post at `index` of the Hub with `message` (a button or a reply). `true`: that was all of it; `false`: the
    /// words still go to who posted, as any reply.
    pub(crate) fn hub_answer(&mut self, sid: u64, index: usize, message: &str) -> Result<bool, ProtoError> {
        if self.hub_id() != Some(sid) {
            return Ok(false);
        }
        let Some(post) = self.session(sid).and_then(|s| s.t.items.get(index)).and_then(post_of).cloned() else { return Ok(false) };
        let pressed = post.options.iter().any(|o| o == message);
        if post.done.is_some() {
            // A button of a device that had not heard yet.
            return if pressed { Err(ProtoError::new(ErrorCode::Conflict, "already answered")) } else { Ok(false) };
        }
        let whole = match &post.wait {
            Some(Wait::Ask { session, index: at }) => {
                let at = *at;
                let p = self.sessions.iter().find(|s| s.key == *session).and_then(|s| match s.t.items.get(at) {
                    Some(Item::Permission(p)) if p.answer.is_none() => Some(p.clone()),
                    _ => None,
                });
                let Some(p) = p else { return Ok(false) };
                let (option, answers) = match p.questions.as_slice() {
                    [] => (p.options.iter().find(|o| o.name == message).map(|o| o.id.clone()), None),
                    [q] => (None, Some([(q.question.clone(), message.to_string())].into_iter().collect::<Answers>())),
                    _ => (None, None),
                };
                if option.is_none() && answers.is_none() {
                    return Ok(false);
                }
                let i = moe_i18n::I18n::new(self.i18n.lang);
                self.answer_permission(session, None, at, option, answers, None, i.t("ask-skipped"), &i)?;
                true
            }
            Some(Wait::Card) => {
                let Some(card) = post.card.as_ref().map(|c| c.id) else { return Ok(false) };
                if pressed {
                    self.acknowledge_card(card).map_err(crate::write::board_failure)?;
                    true
                } else {
                    // The card keeps the decision; its orchestrator is told below, and the post waits until the card moves.
                    self.decide_card(card, message)?;
                    return Ok(false);
                }
            }
            // Any reply to a question with buttons answers it.
            None if !post.options.is_empty() => false,
            Some(Wait::Over) | None => return Ok(false),
        };
        if let Some(Item::BotReply { post: Some(p), .. }) = self.session_mut(sid).and_then(|s| s.t.items.get_mut(index)) {
            p.done = Some(message.to_string());
        }
        self.save(sid);
        self.changes.notify(crate::host::Change::Sessions);
        Ok(whole)
    }
}
