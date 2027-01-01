//! The plan the person answers before anything of it starts (MOE-1575, `docs/specs/2027-01-01-the-person-in-control.md`): an artifact with
//! [`moe_core::artifact::Plan`]. A yes accepts the consequences of its cards, which no agent can do in the person's name.

use std::path::{Path, PathBuf};

use moe_core::Item;
use moe_core::artifact::{Plan, PlanAnswer};
use moe_proto::{Command, ErrorCode, ProtoError, Reason};
use serde_json::Value;

use crate::client_write::refuse;
use crate::edit::SessionEdit;
use crate::host::Host;
use crate::orchestra::{acknowledge_consequences, consequences::GateStep, needs_acknowledgement};
use crate::store;

/// What the agent hears when its plan is on the screen.
const WAITS: &str = " It is a plan: it is open beside the conversation and waits for the user, so end your turn now and start nothing of it. Moe tells you their answer. If they answer here in their own words, call artifact with approved: true (only for a plain yes) or approved: false.";

/// What the file of a plan says. Only one of the plans of the folder the session works in.
fn plan_file(cwd: &Path, path: Option<&str>) -> Result<String, String> {
    let ask = "a plan is a file: write it in docs/plans/<YYYY-MM-DD>-<name>.md, commit it alone and give that path, with no content";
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
    /// The plan `artifact` asks for, when it is one, with what its file says: every plan is in `docs/plans`, so what the person answers is what
    /// stays. The cards of it need their reports first: what can go wrong is in the plan.
    pub(crate) fn plan_asked(&mut self, sid: u64, a: &Value) -> Result<Option<(Plan, String)>, String> {
        let s = self.session(sid).ok_or("calling session is gone")?;
        // The new version of a plan is a plan, of the same cards when it names none.
        let before = a["id"].as_str().and_then(|of| {
            s.t.items.iter().rev().find_map(|i| match i {
                Item::Artifact { id, plan: Some(p), .. } if id == of => Some(p.cards.clone()),
                _ => None,
            })
        });
        let cards = a["cards"].as_array().map(|all| all.iter().filter_map(Value::as_i64).collect::<Vec<_>>());
        if cards.is_none() && before.is_none() && a["plan"] != true {
            return Ok(None);
        }
        let words = plan_file(&s.cwd, a["path"].as_str())?;
        let cards = cards.or(before).unwrap_or_default();
        for id in &cards {
            let card = self.cached_card(*id).ok_or_else(|| format!("no such card: {id}"))?;
            if matches!(card.lane.as_str(), "inbox" | "needs_you")
                && let GateStep::WaitForReport(why) = self.consequences_gate_step(&card)
            {
                self.consequences_request(&card, false, false, false, None);
                return Err(format!("{why} A plan says what its cards can break, so it needs the report."));
            }
        }
        Ok(Some((Plan { cards, answer: None }, words)))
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

    /// Whether the plan at `index` still takes an answer: a yes is final, a "not now" can become one, and a newer version is another plan.
    fn plan_open(&self, sid: u64, index: usize) -> Result<(), ProtoError> {
        let items = self.session(sid).map(|s| &s.t.items);
        let at = items.and_then(|i| i.get(index));
        let id = match at {
            Some(Item::Artifact { id, plan: Some(p), .. }) if p.answer.as_ref().is_none_or(|a| !a.go) => Some(id),
            _ => None,
        };
        let newer = |i: &Item| matches!(i, Item::Artifact { id: other, .. } if Some(other) == id);
        let gone = id.is_none() || items.is_some_and(|i| i.iter().skip(index + 1).any(newer));
        if gone { Err(refuse(ErrorCode::Conflict, Reason::PlanGone, "this plan is answered, or a newer version took its place")) } else { Ok(()) }
    }

    fn settle_plan(&mut self, sid: u64, index: usize, go: bool, (said, picks): (Option<String>, Vec<String>)) {
        let plan = self.session(sid).and_then(|s| match s.t.items.get(index) {
            Some(Item::Artifact { id, version, plan: Some(p) }) => Some((s.t.artifact(id, Some(*version)).map_or_default(|a| a.title.clone()), p.cards.clone())),
            _ => None,
        });
        let Some((title, cards)) = plan else { return };
        tracing::info!(sid, index, go, in_words = said.is_some(), cards = cards.len(), "plan answered");
        if go {
            let how = match &said {
                None => self.i18n.ta("plan-accepted", &[("title", title.into())]),
                Some(said) => self.i18n.ta("plan-accepted-said", &[("title", title.into()), ("said", said.clone().into())]),
            };
            for id in cards {
                // One without a report has nothing to accept: the gate asks when it comes.
                let _ = self.accept_card(id, &how);
            }
        }
        let at = u64::try_from(moe_db::now()).unwrap_or(0);
        self.edit(sid, SessionEdit::AnswerPlan { idx: index, answer: PlanAnswer { go, at, said, picks } });
        self.save(sid);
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
            store::log_card("ack", id, "decision", how);
        }
        let held = asked && c.lane == "needs_you" && c.session_key.is_none();
        if held {
            let moved = self.move_card_planned(id, "inbox", Some(how))?;
            self.park_card_moved(moved);
        }
        Ok((said, held))
    }
}
