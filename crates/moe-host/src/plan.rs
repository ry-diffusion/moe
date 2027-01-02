//! The plan the person answers before anything of it starts (MOE-1575, MOE-1588): an issue in draft, shown as an artifact with
//! [`moe_core::artifact::Plan`]. A yes accepts the consequences of its cards, which no agent can do in the person's name.

use std::path::{Path, PathBuf};

use moe_core::Item;
use moe_core::artifact::{Plan, PlanAnswer};
use moe_proto::{Command, ErrorCode, ProtoError, Reason};
use serde_json::Value;

use crate::client_write::refuse;
use crate::edit::SessionEdit;
use crate::host::Host;
use crate::orchestra::project_key;
use crate::orchestra::{acknowledge_consequences, consequences::GateStep, needs_acknowledgement};
use crate::store;
use crate::write::board_failure;

/// How the answer begins when the plan cannot be shown yet. It is a wait, and no failure: the person sees what goes wrong in red.
pub(crate) const NOT_YET: &str = "not shown yet, call it again in a minute: ";

/// What the agent hears when its plan is on the screen.
const WAITS: &str = " It is a plan: it is open beside the conversation and waits for the user, so end your turn now and start nothing of it. Moe tells you their answer. If they answer here in their own words, call artifact with approved: true (only for a plain yes) or approved: false.";

/// What the file of a plan says. Only one of the plans of the folder the session works in.
fn plan_file(cwd: &Path, path: Option<&str>) -> Result<String, String> {
    let ask = "a plan is an issue in draft: write it with board_add (draft: true) and give its card, with no content. A plan from before the drafts is a file of docs/plans, given by its path";
    let path = path.ok_or(ask)?;
    let folder = cwd.join("docs/plans");
    let file = cwd.join(path);
    let real = file.canonicalize().map_err(|e| format!("{path}: {e}. {ask}"))?;
    let inside = folder.canonicalize().is_ok_and(|f| real.parent() == Some(&f)) && real.extension().is_some_and(|x| x == "md");
    if !inside {
        return Err(format!("{path} is not in docs/plans: {ask}"));
    }
    let words = std::fs::read_to_string(&real).map_err(|e| format!("{path}: {e}"))?;
    if words.trim().is_empty() { Err(format!("{path} is empty")) } else { Ok(words) }
}

impl Host {
    /// The plan `artifact` asks for, when it is one, with its name and its words: an issue in draft, so what the person answers is what runs, or a
    /// file of `docs/plans` as before the drafts. Its cards need their reports first: what can go wrong is in the plan.
    pub(crate) fn plan_asked(&mut self, sid: u64, a: &Value) -> Result<Option<(Plan, (String, String))>, String> {
        let s = self.session(sid).ok_or("calling session is gone")?;
        // The new version of a plan is a plan, of the same cards when it names none.
        let before = a["id"].as_str().and_then(|of| {
            s.t.items.iter().rev().find_map(|i| match i {
                Item::Artifact { id, plan: Some(p), .. } if id == of => Some(p.cards.clone()),
                _ => None,
            })
        });
        let cards = a["cards"].as_array().map(|all| all.iter().filter_map(Value::as_i64).collect::<Vec<_>>());
        let issue = a["card"].as_i64();
        if cards.is_none() && before.is_none() && issue.is_none() && a["plan"] != true {
            return Ok(None);
        }
        let (words, mut cards) = match issue {
            Some(id) => self.draft_shown(id)?,
            None => ((String::new(), plan_file(&s.cwd, a["path"].as_str())?), before.unwrap_or_default()),
        };
        // The cards it names take the place of the ones of the version before, and go with the parts of a draft.
        if issue.is_none() {
            cards = a["cards"].as_array().map_or(cards, |_| Vec::new());
        }
        cards.extend(a["cards"].as_array().into_iter().flatten().filter_map(Value::as_i64));
        for id in &cards {
            let card = self.cached_card(*id).ok_or_else(|| format!("no such card: {id}"))?;
            if matches!(card.lane.as_str(), "inbox" | "needs_you")
                && let GateStep::WaitForReport(why) = self.consequences_gate_step(&card)
            {
                self.consequences_request(&card, false, false, false, None);
                return Err(format!("{NOT_YET}{why} A plan says what its cards can break, so it needs the report."));
            }
        }
        Ok(Some((Plan { cards, answer: None, issue }, words)))
    }

    /// An issue in draft as it is now: its name and its text, and the cards a yes is about, its parts among them.
    fn draft_shown(&mut self, id: i64) -> Result<((String, String), Vec<i64>), String> {
        // From the database: the board may not have read yet what the agent just wrote.
        let read = store::with("draft", move |db| {
            let parts = db.parts_of(id)?.into_iter().map(|p| db.card(p)).collect::<moe_db::Result<Vec<_>>>()?;
            Ok((db.card(id)?, parts))
        });
        let (card, parts) = read.ok_or_else(|| format!("no such card: {id}"))?;
        if !card.draft {
            return Err(format!("card {} is no draft. To change what the user approved, write it again with board_add (card and spec): it waits for their yes again", card.code()));
        }
        if card.spec.trim().is_empty() {
            return Err(format!("card {} has no text: the user reads its spec", card.code()));
        }
        let all = std::iter::once(id).chain(parts.iter().filter(|p| p.draft).map(|p| p.id)).collect();
        for c in parts.iter().chain([&card]) {
            self.put_card_in_cache(c);
        }
        Ok(((card.title, card.spec), all))
    }

    /// Keeps the answer on the draft of a plan. A yes ends it, with its parts. The cards that left the draft.
    fn answer_draft(&mut self, id: i64, answer: &PlanAnswer) -> Vec<i64> {
        let (go, json) = (answer.go, serde_json::to_string(answer).unwrap_or_default());
        let left = store::with("answer draft", move |db| {
            let left = db.answer_draft(id, go, &json)?;
            left.iter().chain([&id]).map(|c| db.card(*c)).collect::<moe_db::Result<Vec<_>>>()
        });
        for c in left.iter().flatten() {
            self.put_card_in_cache(c);
        }
        self.board_dirty();
        self.autopilot_soon();
        left.unwrap_or_default().into_iter().filter(|_| go).map(|c| c.id).collect()
    }

    /// `EditParts`: the steps of a draft in the order the person gave them, without the ones they took out.
    pub(crate) fn order_parts(&mut self, id: i64, parts: Vec<i64>) -> Result<(), String> {
        let later = PlanAnswer { go: false, at: u64::try_from(moe_db::now()).unwrap_or(0), said: None, picks: vec![] };
        let json = serde_json::to_string(&later).unwrap_or_default();
        let changed = store::with("order parts", move |db| Ok(db.order_parts(id, &parts, &json).and_then(|all| all.into_iter().map(|c| db.card(c)).collect::<moe_db::Result<Vec<_>>>()).map_err(|e| e.to_string())));
        for c in &changed.ok_or("the database is not answering")?? {
            self.put_card_in_cache(c);
        }
        self.board_dirty();
        Ok(())
    }

    /// The last part of an issue is done: so is the issue, when nobody works on it.
    pub(crate) fn whole_done(&mut self, part: &moe_db::Card) {
        let Some(of) = part.part_of.filter(|_| part.lane == "done") else { return };
        // The database knows every part, and the cache has the moves that are still on their way to it.
        let parts = store::with("parts", move |db| db.parts_of(of)?.into_iter().map(|p| db.card(p)).collect::<moe_db::Result<Vec<_>>>());
        let Some(parts) = parts else { return };
        let done = |c: &moe_db::Card| c.id == part.id || self.cached_card(c.id).map_or(c.lane == "done", |k| k.lane == "done");
        let whole = self.cached_card(of).filter(|w| parts.iter().all(done) && w.lane != "done" && w.session_key.is_none());
        if let Some(w) = whole {
            let note = self.i18n.t("draft-parts-done");
            match self.move_card_planned(w.id, "done", Some(&note)) {
                Ok(moved) => self.park_card_moved(moved),
                Err(why) => tracing::warn!(card = w.id, %why, "the issue of these parts was not closed"),
            }
        }
    }

    /// Puts the plan on the artifact that was just published, and what its agent hears.
    pub(crate) fn plan_published(&mut self, sid: u64, asked: Option<Plan>) -> &'static str {
        let Some(Item::Artifact { plan, .. }) = self.session_mut(sid).and_then(|s| s.t.items.last_mut()) else { return "" };
        if asked.is_some() {
            *plan = asked;
        }
        if plan.is_some() { WAITS } else { "" }
    }

    /// The person answered the last plan in the conversation. What they wrote is kept with the answer, so they see how it was taken.
    pub(crate) fn plan_said(&mut self, sid: u64, go: bool) -> Result<String, String> {
        let t = &self.session(sid).ok_or("calling session is gone")?.t;
        let (index, _) = t.shown_plan().ok_or("there is no plan in this conversation")?;
        let said = t.said_after(index).ok_or("the user wrote nothing since this plan: only they can answer it. End your turn and wait.")?;
        let said = crate::orchestra::short(said, 300);
        self.plan_open(sid, index).map_err(|e| e.message)?;
        self.settle_plan(sid, index, go, (Some(said), vec![]));
        Ok(if go { "the plan is approved: start it." } else { "the plan is put off: start nothing of it." }.into())
    }

    /// `AnswerPlan`: the message goes to the agent as any other of the person, and the answer stays on the plan.
    pub(crate) fn answer_shown_plan(&mut self, sid: u64, (key, index): (&str, usize), go: bool, message: &str, picks: Vec<String>) -> Result<(), ProtoError> {
        self.plan_open(sid, index)?;
        self.headless_deliver(&Command::Send { session_id: key.into(), message: message.into(), priority: None, images: vec![], files: vec![], uploads: vec![] })?;
        self.settle_plan(sid, index, go, (None, picks));
        Ok(())
    }

    /// `AnswerDraft`: the person answers an issue on its own page. A conversation of the project that has this text open as a plan takes the answer,
    /// so that its item changes with it; with none, the orchestrator is told and the issue keeps it. Without `go` nothing is answered.
    pub(crate) fn answer_issue(&mut self, id: i64, read: &str, go: Option<bool>, message: &str, picks: Vec<String>) -> Result<(), ProtoError> {
        let card = store::with("draft", move |db| db.card(id)).ok_or_else(|| board_failure("no such card".into()))?;
        if go.is_some() && (!card.draft || card.spec != read) {
            return Err(refuse(ErrorCode::Conflict, Reason::PlanGone, "this issue is answered, or its text is another now"));
        }
        let shown = self.plan_of(&card);
        if let (Some(go), Some((sid, key, index))) = (go, &shown) {
            return self.answer_shown_plan(*sid, (key, *index), go, message, picks);
        }
        // Before the message goes: a draft with nothing to read takes no answer.
        let cards = match go {
            Some(_) => self.draft_shown(id).map_err(board_failure)?.1,
            None => Vec::new(),
        };
        let project = PathBuf::from(&card.project);
        let to = shown.map(|(_, key, _)| key).or_else(|| {
            // A "not now" starts nobody to hear it: the issue keeps it.
            let sid = self.coordinator(&project).or_else(|| (go != Some(false)).then(|| self.ensure_coordinator(&project, self.new_session.agent)).flatten())?;
            self.session(sid).map(|s| s.key.clone())
        });
        match to {
            Some(to) => drop(self.headless_deliver(&Command::Send { session_id: to, message: message.into(), priority: None, images: vec![], files: vec![], uploads: vec![] })?),
            None if go == Some(false) => {}
            None => return Err(board_failure("the project has no orchestrator to hear it".into())),
        }
        let Some(go) = go else { return Ok(()) };
        let answer = PlanAnswer { go, at: u64::try_from(moe_db::now()).unwrap_or(0), said: None, picks };
        self.keep_answer(Some(id), &cards, &card.title, &answer);
        self.show_answer(&card, &answer);
        tracing::info!(card = id, go, "issue answered on its page");
        Ok(())
    }

    /// Whether the item at `index` is a plan of this issue with the text it has now.
    fn shows(&self, sid: u64, index: usize, card: &moe_db::Card) -> bool {
        let Some(s) = self.session(sid) else { return false };
        let Some(Item::Artifact { id, version, plan: Some(p) }) = s.t.items.get(index) else { return false };
        p.issue == Some(card.id) && s.t.artifact(id, Some(*version)).is_some_and(|a| a.content == card.spec)
    }

    /// The items of the conversations of the issue's project that show it, the orchestrator's first, the newest of each first.
    fn showing(&self, card: &moe_db::Card) -> Vec<(u64, String, usize)> {
        let mut all: Vec<_> = self.sessions.iter().filter(|s| !s.archived && project_key(&s.cwd) == card.project).collect();
        all.sort_by_key(|s| s.role != "coordinator");
        all.into_iter().flat_map(|s| (0..s.t.items.len()).rev().filter(|i| self.shows(s.id, *i, card)).map(|i| (s.id, s.key.clone(), i))).collect()
    }

    /// The conversation that has this issue's plan open, when one does.
    fn plan_of(&self, card: &moe_db::Card) -> Option<(u64, String, usize)> {
        self.showing(card).into_iter().find(|(sid, _, index)| self.plan_open(*sid, *index).is_ok())
    }

    /// Every plan that shows this text of the issue says the answer it got, wherever it was given.
    fn show_answer(&mut self, card: &moe_db::Card, answer: &PlanAnswer) {
        for (sid, _, index) in self.showing(card) {
            let open = matches!(self.session(sid).and_then(|s| s.t.items.get(index)), Some(Item::Artifact { plan: Some(p), .. }) if p.answer.as_ref().is_none_or(|a| !a.go));
            if open {
                self.edit(sid, SessionEdit::AnswerPlan { idx: index, answer: answer.clone() });
                self.save(sid);
            }
        }
    }

    /// What an answer does to the issues, wherever it was given: the draft keeps it, and a yes accepts the consequences of its cards.
    fn keep_answer(&mut self, issue: Option<i64>, cards: &[i64], title: &str, answer: &PlanAnswer) {
        let go = answer.go;
        let mut freed: Vec<i64> = Vec::new();
        for id in issue.into_iter().chain(cards.iter().copied().filter(|id| go && Some(*id) != issue)) {
            if self.cached_card(id).is_some_and(|c| c.draft) {
                freed.extend(self.answer_draft(id, answer));
            }
        }
        if !go {
            return;
        }
        let how = match &answer.said {
            None => self.i18n.ta("plan-accepted", &[("title", title.into())]),
            Some(said) => self.i18n.ta("plan-accepted-said", &[("title", title.into()), ("said", said.clone().into())]),
        };
        let more: Vec<i64> = freed.into_iter().filter(|id| !cards.contains(id)).collect();
        for id in cards.iter().copied().chain(more) {
            // One without a report has nothing to accept: the gate asks when it comes.
            let _ = self.accept_card(id, &how);
        }
    }

    /// Whether the plan at `index` still takes an answer: a yes is final, a "not now" can become one, and a newer version is another plan.
    fn plan_open(&self, sid: u64, index: usize) -> Result<(), ProtoError> {
        let items = self.session(sid).map(|s| &s.t.items);
        let at = items.and_then(|i| i.get(index));
        let id = match at {
            Some(Item::Artifact { id, plan: Some(p), .. }) if p.answer.as_ref().is_none_or(|a| !a.go) => Some(id),
            _ => None,
        };
        let newer = |i: &Item| matches!(i, Item::Artifact { id: other, .. } if Some(other) == id);
        // What they read has to be what runs: a draft that was written again is another text.
        let stale = match at {
            Some(Item::Artifact { id, version, plan: Some(Plan { issue: Some(of), .. }) }) => {
                let of = *of;
                let now = store::with("draft", move |db| db.card(of));
                let read = self.session(sid).and_then(|s| s.t.artifact(id, Some(*version)));
                now.zip(read).is_none_or(|(c, a)| !c.draft || c.spec != a.content)
            }
            _ => false,
        };
        let gone = id.is_none() || stale || items.is_some_and(|i| i.iter().skip(index + 1).any(newer));
        if gone { Err(refuse(ErrorCode::Conflict, Reason::PlanGone, "this plan is answered, or a newer version took its place")) } else { Ok(()) }
    }

    fn settle_plan(&mut self, sid: u64, index: usize, go: bool, (said, picks): (Option<String>, Vec<String>)) {
        let plan = self.session(sid).and_then(|s| match s.t.items.get(index) {
            Some(Item::Artifact { id, version, plan: Some(p) }) => Some((s.t.artifact(id, Some(*version)).map_or_default(|a| a.title.clone()), p.cards.clone(), p.issue)),
            _ => None,
        });
        let Some((title, cards, issue)) = plan else { return };
        let at = u64::try_from(moe_db::now()).unwrap_or(0);
        let answer = PlanAnswer { go, at, said: said.clone(), picks };
        tracing::info!(sid, index, go, in_words = said.is_some(), cards = cards.len(), "plan answered");
        self.keep_answer(issue, &cards, &title, &answer);
        self.edit(sid, SessionEdit::AnswerPlan { idx: index, answer: answer.clone() });
        self.save(sid);
        if let Some(card) = issue.and_then(|of| store::with("draft", move |db| db.card(of))) {
            self.show_answer(&card, &answer);
        }
    }

    /// `AcknowledgeConsequences`: the person accepts on the card itself, and the orchestrator hears that it can start.
    pub fn acknowledge_card(&mut self, id: i64) -> Result<String, String> {
        let how = self.i18n.t("card-accepted");
        let (said, held) = self.accept_card(id, &how)?;
        if held && let Some(c) = self.cached_card(id) {
            self.park_coordinator_note(PathBuf::from(&c.project), format!("The user accepted the consequences of card {}: it is back in the inbox, start it.", c.code()));
        }
        Ok(said)
    }

    /// Accepts the consequences of a card, with how on its log. One the gate held for that goes back to the inbox: `true` then.
    fn accept_card(&mut self, id: i64, how: &str) -> Result<(String, bool), String> {
        let c = self.cached_card(id).ok_or_else(|| "no such card".to_string())?;
        let asked = needs_acknowledgement(&c);
        let said = acknowledge_consequences(&c)?;
        if asked {
            store::log_decision("ack", id, how, crate::comment::PERSON, "");
        }
        let held = asked && c.lane == "needs_you" && c.session_key.is_none();
        if held {
            let moved = self.move_card_planned(id, "inbox", Some(how))?;
            self.park_card_moved(moved);
        } else {
            self.talk_changed(id);
        }
        Ok((said, held))
    }
}
