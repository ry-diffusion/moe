//! The Host's half of a contract (MOE-1522): who gets which, where it is kept, and what a card hands over. The rules are pure, in
//! `moe_core::contract`; the adapter holds them at each step.

use std::path::Path;

use moe_core::HELPER;
use moe_core::contract::Contract;
use moe_core::persona::parts;
use moe_proto::{ErrorCode, ProtoError, Reason, Reply};
use serde_json::{Value, json};

use crate::client_write::refuse;
use crate::host::Host;
use crate::orchestra::{base_branch, cards::card_dir, personas::touched_files};
use crate::session::Session;
use crate::store;

/// The event of a card's log that has the contract its worker was started with.
const KIND: &str = "contract";

/// The contract of the card's last start: whoever starts it again gives the same one, as its brief.
pub fn last_of(card: i64) -> Option<Contract> {
    let log = store::read("events", |db| db.events(card)).unwrap_or_default();
    let last = log.into_iter().rev().find(|e| e.kind == KIND)?;
    // One that cannot be read lets nothing change.
    serde_json::from_str(&last.text).unwrap_or_else(|_| Some(Contract::default()))
}

/// Keeps the contract of a start in the card's log, when it is another than the last one.
pub(crate) fn keep(card: i64, contract: Option<&Contract>) {
    if last_of(card).as_ref() != contract {
        store::log_card("contract", card, KIND, &json!(contract).to_string());
    }
}

/// Whether the branch of the card changed only what its contract says. Whatever program wrote it, and with any engine. Runs git: off the actor.
pub fn handed_over(card: i64) -> Result<(), String> {
    let Some(contract) = last_of(card) else { return Ok(()) };
    let card = store::read("card", |db| db.card(card)).ok_or("no such card")?;
    let base = base_branch(Path::new(&card.project)).ok_or("the project has no base branch to compare the card with")?;
    let touched = touched_files(&card_dir(&card), &base).map_err(|e| format!("could not compare the branch with the card's contract: {e}"))?;
    let out: Vec<&str> = touched.iter().map(String::as_str).filter(|f| contract.may_change(Some(Path::new(f)), f).is_err()).collect();
    if out.is_empty() {
        return Ok(());
    }
    let more = out.len().checked_sub(10).filter(|n| *n > 0).map_or_default(|n| format!(" and {n} more"));
    Err(format!(
        "the branch changed {}{more}, and the contract of this card lets it change {}. Take that out and commit (git restore --staged --source=$(git merge-base {base} HEAD) -- <file>, as your shell cannot change the file itself), or ask the orchestrator for a contract that has it",
        out[..out.len().min(10)].join(", "),
        contract.only()
    ))
}

impl Host {
    /// The other helpers of the folder that may change something of `contract`, and what.
    fn sharers(&self, who: Option<u64>, folder: &Path, contract: &Contract) -> Vec<(u64, String)> {
        let others = self.sessions.iter().filter(|s| s.role == HELPER && Some(s.id) != who && s.cwd == folder);
        others.filter_map(|s| Some((s.id, s.held()?.shares(contract)?.to_string()))).collect()
    }

    /// The name and the task of who is at work in `folder` and may change something of `contract` too, and what.
    fn taken(&self, who: Option<u64>, folder: &Path, contract: &Contract) -> Option<(String, String)> {
        let (id, file) = self.sharers(who, folder, contract).into_iter().find(|(id, _)| self.helper_goes(*id))?;
        let (name, task) = parts(&self.session(id)?.title);
        Some((format!("{name} ({task})"), file))
    }

    /// The person says what an agent may change. They are over the contract of who made it.
    pub(crate) fn client_contract(&mut self, key: &str, files: &[String]) -> Result<Reply, ProtoError> {
        let sid = self.sid(key)?;
        let of = self.session(sid).and_then(|s| Some((s.held()?, s.cwd.clone(), s.card_id.filter(|_| s.role == "worker"), s.running)));
        let (before, folder, card, running) = of.ok_or_else(|| refuse(ErrorCode::Conflict, Reason::NothingToChange, "this agent has no contract"))?;
        let next = Contract::new(files, &before.never).map_err(|e| refuse(ErrorCode::BadRequest, Reason::Refused, e))?;
        if let Some((who, file)) = self.taken(Some(sid), &folder, &next) {
            return Err(refuse(ErrorCode::Conflict, Reason::FilesTaken, format!("{who}: {file}")));
        }
        if next == before {
            return Ok(Reply::Ack);
        }
        let said = format!("[moe] The person changed what you may do. {}", next.words());
        if let Some(card) = card {
            keep(card, Some(&next));
        }
        self.set_contract(sid, Some(next));
        if running {
            self.task_note(sid, said, false);
        } else if let Some(s) = self.session_mut(sid) {
            // It reads it with its next message.
            s.preamble = Some(s.preamble.take().map_or_default(|p| p + "\n\n") + &said);
            self.save(sid);
        }
        Ok(Reply::Ack)
    }

    /// What the helper `who`, or a new one, gets when `from` asks it with `args`: at most what `from` has, and nothing that another one at
    /// work in the folder has.
    pub(crate) fn contract_for(&self, from: u64, who: Option<u64>, args: &Value) -> Result<Contract, String> {
        let boss = self.session(from).ok_or("calling session is gone")?;
        let it = who.and_then(|id| self.session(id));
        let before = it.and_then(Session::held).unwrap_or_default();
        let mut next = Contract::asked(args, &before)?.unwrap_or(before);
        if let Some(mine) = boss.held() {
            let more: Vec<String> = mine.never.iter().filter(|r| !next.never.contains(r)).cloned().collect();
            next.never.extend(more);
            next.inside(&mine)?;
        }
        if let Some((who, file)) = self.taken(who, it.map_or(&boss.cwd, |s| &s.cwd), &next) {
            return Err(format!("{who} is at work and may change {file}: wait for it, or give other files"));
        }
        Ok(next)
    }

    /// What `sid` may change, from its next step on. The helpers of the folder that rest give up what a helper gets: whoever wakes them, no
    /// two have the same file.
    pub(crate) fn set_contract(&mut self, sid: u64, contract: Option<Contract>) {
        let Some(s) = self.session_mut(sid).filter(|s| s.contract != contract) else { return };
        s.contract.clone_from(&contract);
        let folder = (s.role == HELPER).then(|| s.cwd.clone());
        self.save(sid);
        self.tell_contract(sid);
        let Some((folder, contract)) = folder.zip(contract) else { return };
        for (other, _) in self.sharers(Some(sid), &folder, &contract) {
            let left = self.session(other).and_then(Session::held).map(|c| c.without(&contract));
            self.set_contract(other, left);
        }
    }

    /// The same to its agent, when there is one that can hold it.
    pub(crate) fn tell_contract(&self, sid: u64) {
        let Some(s) = self.session(sid).filter(|s| crate::script_only::has(s.agent)) else { return };
        let (Some(contract), Some(client), Some(acp)) = (s.held(), &s.client, &s.acp_id) else { return };
        let told = client.contract(acp, &json!(contract));
        self.runtime
            .spawn(async move {
                if let Err(e) = moe_acp::flat(told.await) {
                    tracing::warn!(sid, error = %e, "the agent does not hold its contract; it does from its next start on");
                }
            })
            .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_contract_stays_in_the_log_of_the_card_until_a_start_without_one() {
        let id = store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: "/work/contract".into(), title: "t".into(), ..Default::default() })).unwrap();
        let one = Contract { files: vec!["docs".into()], never: vec!["Bash(git push*)".into()] };
        let kept = |c: Option<&Contract>| {
            keep(id, c);
            store::flush();
            let lines = store::with("test: events", |db| db.events(id)).unwrap().iter().filter(|e| e.kind == KIND).count();
            (last_of(id), lines)
        };
        assert_eq!(kept(None), (None, 0), "a card that never had one says nothing");
        assert_eq!(kept(Some(&one)), (Some(one.clone()), 1));
        assert_eq!(kept(Some(&one)), (Some(one.clone()), 1), "the same is not said twice");
        assert_eq!(kept(None), (None, 2));
        store::with("test: log", |db| db.log(id, KIND, "broken"));
        assert_eq!(last_of(id), Some(Contract::default()), "one that cannot be read lets nothing change");
    }
}
