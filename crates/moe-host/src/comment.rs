//! What is said on an issue (MOE-1590, docs/state-machines/comment.md): who writes, who of the council is called and who hears. The agent
//! that answers is in [`crate::member`].

use std::path::{Path, PathBuf};

use moe_core::member::{self as council, ASKS_IN_A_ROW};
use moe_db::Card;
use moe_db::comment::{Comment, FAILED, SAID, THINKING};
use moe_proto::{CardComment, CardTalk, ErrorCode, ProtoError, Reason, Reply};
use serde_json::Value;

use crate::client_write::refuse;
use crate::host::Host;
use crate::orchestra::{project_key, project_pick, set_project_pick};
use crate::relay::quoted;
use crate::store;

/// The letters a comment keeps. What is longer is cut, and says so.
pub const COMMENT_MAX: usize = 8_000;

pub const PERSON: &str = "person";
pub const ORCHESTRATOR: &str = "orchestrator";
pub const AGENT: &str = "agent";
pub const MEMBER_WHO: &str = "member";
pub const IMPACT: &str = "impact";

/// The setting of a project that keeps its agents from asking the council.
const ASK: &str = "council_ask";

pub fn comments_of(card: i64) -> Vec<Comment> {
    store::with("comments", |db| db.comments(card)).unwrap_or_default()
}

pub fn ask_off(project: &Path) -> bool {
    project_pick(project, ASK).as_deref() == Some("0")
}

pub(crate) fn cut(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(COMMENT_MAX) {
        Some((at, _)) => format!("{}… (cut)", &text[..at]),
        None => text.to_string(),
    }
}

/// The members `session` called in the comments since the person last wrote there, once for each call.
fn asks_in_a_row(all: &[Comment], session: &str, member: &str) -> usize {
    let since = all.iter().rev().find(|c| c.who == PERSON).map_or(0, |c| c.id);
    let mine: Vec<i64> = all.iter().filter(|c| c.id > since && c.session == session && matches!(c.who.as_str(), AGENT | ORCHESTRATOR)).map(|c| c.id).collect();
    all.iter().filter(|c| c.who == MEMBER_WHO && c.name == member && c.reply_to.is_some_and(|q| mine.contains(&q))).count()
}

impl Host {
    /// The card changed in what is said on it: who shows it reads it again. The card itself is the one in memory: a move it just had may still
    /// wait to be written, and a read of the database would put the old lane back.
    pub(crate) fn talk_changed(&mut self, card: i64) {
        if let Some(c) = self.cached_card(card) {
            self.card_edited(c);
        }
    }

    pub(crate) fn add_comment(&mut self, c: &Comment) -> Option<i64> {
        let c = c.clone();
        let (card, id) = (c.card_id, store::with("add comment", move |db| db.add_comment(&c))?);
        self.talk_changed(card);
        Some(id)
    }

    /// The row of the answer of each member the comment `of` calls, and their starts.
    fn call_members(&mut self, card: &Card, of: i64, members: &[&str]) {
        for member in members {
            let row = Comment { card_id: card.id, who: MEMBER_WHO.into(), name: (*member).into(), reply_to: Some(of), state: THINKING.into(), ..Comment::default() };
            if self.add_comment(&row).is_some() {
                self.member_next(card.id, member);
            }
        }
    }

    /// The person writes on an issue. `place`: the file it is about, its line and the words of it. Only what they ask to change holds anything
    /// (`Host::sent_back_by_hand`): until then it is a remark of the last round.
    pub fn comment_card(&mut self, id: i64, text: &str, reply_to: Option<i64>, place: Option<(String, Option<i64>, String)>) -> Result<Reply, ProtoError> {
        let card = self.card(id)?;
        let said = cut(text);
        if said.is_empty() {
            return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the comment is empty"));
        }
        let reply_to = reply_to.filter(|of| comments_of(id).iter().any(|c| c.id == *of));
        let mut row = Comment { card_id: id, who: PERSON.into(), text: said.clone(), reply_to, state: SAID.into(), ..Comment::default() };
        let mut heard = said.clone();
        if let Some((file, line, quote)) = place {
            heard = format!("{file}{}: {said}", line.map_or_default(|n| format!(":{n}")));
            row.round = store::with("last round", move |db| db.rounds(id)).and_then(|all| all.last().map(|r| r.n));
            (row.file, row.line, row.quote) = (file, line, quote);
        }
        let comment = self.add_comment(&row).ok_or_else(|| refuse(ErrorCode::Internal, Reason::SystemFailed, "the comment was not saved"))?;
        self.tell_who_is_on(&card, &heard);
        self.call_members(&card, comment, &council::called(&said));
        Ok(Reply::Ack)
    }

    /// Who works on the issue hears what the person wrote; with nobody on it, the orchestrator does.
    fn tell_who_is_on(&mut self, card: &Card, said: &str) {
        let note = format!("[moe] The person commented on {}:\n{}\nAnswer on the issue with board_comment when they wait for an answer.", card.code(), quoted(said));
        let worker = card.session_key.as_ref().filter(|_| matches!(card.lane.as_str(), "building" | "validating" | "needs_you"));
        match worker.and_then(|k| self.sessions.iter().find(|s| &s.key == k && !s.archived)).map(|s| s.id) {
            Some(sid) => self.task_note(sid, note, true),
            None => self.park_coordinator_note(PathBuf::from(&card.project), note),
        }
    }

    /// Who the agent of `session` is on an issue: the orchestrator or another, and the name it is called by.
    pub(crate) fn writes_as(&self, session: &crate::session::Session) -> (&'static str, String) {
        (if session.role == "coordinator" { ORCHESTRATOR } else { AGENT }, self.name_of(session).unwrap_or_default())
    }

    /// The tool `board_comment`: an agent writes on an issue, and "@Conselho/UX" in its words asks that member. It returns at once; the answer
    /// comes to it as a message.
    pub(crate) fn board_comment(&mut self, from: u64, args: &Value) -> Result<String, String> {
        let id = args["card"].as_i64().ok_or("card is required")?;
        let card = store::with("comment: card", |db| db.card(id)).ok_or("no such card")?;
        let session = self.session(from).ok_or("calling session is gone")?;
        let (key, (who, name)) = (session.key.clone(), self.writes_as(session));
        if self.project_of(from).is_none_or(|p| project_key(&p) != card.project) {
            return Err(format!("{} is of another project", card.code()));
        }
        let said = cut(args["text"].as_str().ok_or("text is required")?);
        if said.is_empty() {
            return Err("text is empty".into());
        }
        let called = council::called(&said);
        if !called.is_empty() && ask_off(Path::new(&card.project)) {
            return Err("the person turned off asking the council in this project: write the comment without @, or ask them".into());
        }
        let all = comments_of(id);
        let (ask, full): (Vec<&str>, Vec<&str>) = called.into_iter().partition(|m| asks_in_a_row(&all, &key, m) < ASKS_IN_A_ROW);
        let reply_to = args["reply_to"].as_i64().filter(|of| all.iter().any(|c| c.id == *of));
        let row = Comment { card_id: id, who: who.into(), name, text: said, reply_to, state: SAID.into(), session: key, ..Comment::default() };
        let comment = self.add_comment(&row).ok_or("the comment was not saved")?;
        self.call_members(&card, comment, &ask);
        let named = |all: &[&str]| all.iter().map(|m| council::handle(m)).collect::<Vec<_>>().join(", ");
        let mut out = format!("written on {}", card.code());
        if !ask.is_empty() {
            out += &format!(". Asked {}: the answer comes to you as a message. Go on with the rest meanwhile", named(&ask));
        }
        if !full.is_empty() {
            out += &format!(
                ". You asked {} {ASKS_IN_A_ROW} times in a row here, so this one was not asked: the doubt is the person's now. It is on the issue for them; if you cannot go on, move your card to needs_you with the question",
                named(&full)
            );
        }
        Ok(out)
    }

    /// The comments as they are shown: an answer whose agent stopped without one is one that could not.
    pub fn card_talk(&mut self, id: i64) -> Result<CardTalk, ProtoError> {
        let card = self.card(id)?;
        let all = comments_of(id);
        let mut members = store::with("card members", |db| db.card_members(id)).unwrap_or_default();
        members.retain(|m| council::name_of(m).is_some());
        let comments = all
            .into_iter()
            .map(|c| {
                let asks = crate::review::asks(&c).filter(|(_, said)| said.is_none()).map_or_default(|(member, _)| member.to_string());
                let state = if c.state == THINKING && self.member_gone(&c) { FAILED.to_string() } else { c.state };
                CardComment { id: c.id, at: c.at, who: c.who, name: c.name, text: c.text, reply_to: c.reply_to, state, lacks: c.lacks, round: c.round, file: c.file, line: c.line, quote: c.quote, mark: c.mark, answer: c.answer, asks }
            })
            .collect();
        Ok(CardTalk { card: id, comments, members, impact: self.impact_state(&card).map(str::to_string) })
    }

    pub fn mark_card_member(&mut self, id: i64, member: &str, on: bool) -> Result<Reply, ProtoError> {
        let card = self.card(id)?;
        if council::name_of(member).is_none() && member != crate::review::ADVERSARY {
            return Err(refuse(ErrorCode::BadRequest, Reason::RoleUnknown, format!("no council member {member:?}")));
        }
        let m = member.to_string();
        store::with("mark card", move |db| db.mark_card(id, &m, on)).ok_or_else(|| refuse(ErrorCode::Internal, Reason::SystemFailed, "the mark was not saved"))?;
        self.ask_answered(id, member, on);
        self.talk_changed(id);
        self.members_ensure(std::slice::from_ref(&card));
        Ok(Reply::Ack)
    }

    /// Tries again the answer a member could not give, or the reading of the impact.
    pub fn retry_comment(&mut self, id: i64, comment: Option<i64>) -> Result<Reply, ProtoError> {
        let card = self.card(id)?;
        let Some(comment) = comment else {
            self.retry_impact(&card);
            return Ok(Reply::Ack);
        };
        let found = comments_of(id).into_iter().find(|c| c.id == comment && c.who == MEMBER_WHO);
        let mut row = found.filter(|c| c.state == FAILED || (c.state == THINKING && self.member_gone(c))).ok_or_else(|| refuse(ErrorCode::Conflict, Reason::Refused, "there is nothing to try again"))?;
        (row.state, row.text, row.session, row.at) = (THINKING.into(), String::new(), String::new(), moe_db::now());
        let (member, saved) = (row.name.clone(), row.clone());
        store::with("retry comment", move |db| db.update_comment(&saved));
        self.talk_changed(id);
        self.member_next(id, &member);
        Ok(Reply::Ack)
    }

    pub(crate) fn set_member_ask(project: &Path, on: bool) {
        set_project_pick(project, ASK, (!on).then_some("0"));
    }
}
