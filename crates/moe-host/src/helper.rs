//! A helper: a session another one starts to do a part of its work and answer (card MOE-1510, ADR 0218). It has a name the person knows it
//! by, no card, and the folder and the permissions of who started it. Who started it asks for it again until it answers.
//!
//! Who has a name in a project, a helper or the worker of a card, is called by it (card MOE-1516): "@Lia where are you?" of the person goes to
//! her conversation and her answer comes back where she was called, and an agent sends a message to "@Lia".

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::grade::READS;
use moe_core::persona::{self, parts};
use moe_core::{HELPER, Item, Level};
use serde_json::{Value, json};

use crate::edit::{Assign, SessionEdit};
use crate::host::Host;

/// How many of one session may be at work at once.
const MOST: usize = 8;
const NAME_MAX: usize = 40;
/// The letters of an answer that comes with the notice of the end. A longer one is read when it is wanted.
const ANSWER: usize = 4000;
/// Who waits for one asks every second. When nobody did for this long, its end is told: told twice is better than never.
const WAITED: Duration = Duration::from_secs(2);

/// When somebody last asked for each helper.
#[derive(Default)]
pub struct Helpers(HashMap<u64, Instant>, Vec<Called>);

/// The person called an agent by its name in another conversation, and its answer goes there.
struct Called {
    agent: u64,
    name: String,
    from: u64,
}


impl Host {
    /// The tool `agent`. With a `prompt` the helper of this name starts, or goes on with what it did before; without one, how it is.
    pub fn helper(&mut self, from: u64, args: &Value) -> Result<Value, String> {
        let name = args["name"].as_str().map(str::trim).filter(|n| !n.is_empty() && n.chars().count() <= NAME_MAX);
        let name = name.ok_or("name is required: a short one that says what it does, for the person to know it by")?;
        let mine = || self.sessions.iter().filter(|s| s.role == HELPER && s.parent == Some(from));
        // Who started it calls it by its task, as it was given, or by its name.
        let known = mine().find(|s| parts(&s.title).1 == name).or_else(|| mine().find(|s| parts(&s.title).0.eq_ignore_ascii_case(name)));
        let known = known.map(|s| (s.id, s.working()));
        let Some(prompt) = args["prompt"].as_str().map(str::trim).filter(|p| !p.is_empty()) else {
            let (id, _) = known.ok_or_else(|| format!("you have no agent called {name}: give it a prompt"))?;
            // Who only waits asks every second, and that is never refused.
            if !(args["files"].is_null() && args["never"].is_null()) {
                let contract = self.contract_for(from, Some(id), args)?;
                if self.session(id).and_then(crate::session::Session::held).as_ref() != Some(&contract) {
                    let words = contract.words();
                    self.set_contract(id, Some(contract));
                    self.task_note(id, format!("[moe] Who started you changed what you may do. {words}"), false);
                }
            }
            // Who rests is not in memory after Moe starts again: read once for each that comes to ask, and it waits for that.
            if self.helpers.0.insert(id, Instant::now()).is_none_or(|last| last.elapsed() > WAITED) {
                self.begin_load(id);
            }
            return Ok(self.helper_is(id));
        };
        if known.is_some_and(|k| k.1) {
            return Err(format!("{name} is still at work: await agent({{name: \"{name}\"}}), or give this one another name"));
        }
        if mine().filter(|s| s.working()).count() >= MOST {
            return Err(format!("{MOST} agents of yours are at work: wait for one of them first"));
        }
        let contract = self.contract_for(from, known.map(|k| k.0), args)?;
        let asked = args["model"].as_str().map(str::trim).filter(|m| !m.is_empty());
        let id = if let Some((id, _)) = known {
            // One that only read and begins to change files is as strong as who started it.
            let read = self.session(id).and_then(crate::session::Session::held).is_some_and(|c| c.files.is_empty());
            let grows = read && !contract.files.is_empty();
            let (agent, model) = self.strength(from, asked)?;
            // Its conversation is of its engine: one of another begins under another name.
            if let Some(s) = self.session_mut(id).filter(|s| s.agent == agent && (asked.is_some() || grows)) {
                s.model = model;
            }
            id
        } else {
            self.new_helper(from, name, asked.or(contract.files.is_empty().then_some(READS)))?
        };
        let words = contract.words();
        self.set_contract(id, Some(contract));
        if let Some(s) = self.session_mut(id) {
            let before = s.preamble.take().map_or_default(|p| p + "\n\n");
            s.preamble = Some(before + &words);
        }
        self.helpers.0.insert(id, Instant::now());
        self.auto_unarchive(id);
        self.send_prompt(id, prompt.to_string(), vec![], vec![], None);
        Ok(self.helper_is(id))
    }

    /// The engine and the model of an agent `from` starts: what the person chose for the grade it asks for, else its own engine with the
    /// model it names, or its own.
    fn strength(&self, from: u64, asked: Option<&str>) -> Result<(AgentKind, Option<String>), String> {
        let boss = self.session(from).ok_or("calling session is gone")?;
        let own = || (boss.agent, asked.map(str::to_string).or_else(|| boss.model.clone()));
        Ok(self.grade(asked, boss.agent).map_or_else(own, |g| (g.agent, g.model)))
    }

    fn new_helper(&mut self, from: u64, task: &str, model: Option<&str>) -> Result<u64, String> {
        let name = self.drawn_name(from, &[task.to_string()]).ok_or("every name is taken: archive some of the agents of this project")?;
        let there = self.at_work_with(from);
        let p = self.session(from).ok_or("calling session is gone")?;
        let (cwd, branch, mode) = (p.cwd.clone(), p.branch_name.clone(), p.perm_mode.clone());
        let (agent, model) = self.strength(from, model)?;
        let brief = format!(
            "You are {name}, and what you do is called \"{task}\". Another agent (\"{}\") started you to do this part of its work. It reads only your last message, so make it the whole answer: short, with paths and lines. You see nothing of its conversation, and nobody answers questions here: say in the answer what you could not know. Others may be at work in the same folder. Another agent of this project is asked by its name, with send_message to \"@Name\".{there}",
            p.display_title()
        );
        let id = self.insert_session(agent, cwd, Some(from), branch, Level::Off, &mode);
        self.edit(id, SessionEdit::Assign(Assign { role: Some(HELPER), title: Some(format!("{name} · {task}")), model, preamble: Some(brief), ..Assign::default() }));
        self.save(id);
        tracing::info!(sid = id, from, "a helper started");
        Ok(id)
    }

    /// Who else is at work in the project of `from`, in a sentence: a new one asks them, and leaves their files alone.
    fn at_work_with(&self, from: u64) -> String {
        let named = self.project_of(from).map_or_default(|p| self.named_agents(&p));
        let one = |(name, id): &(String, u64)| {
            let s = self.session(*id).filter(|s| s.working())?;
            let may = s.held().map_or_default(|c| format!("; may change {}", c.only()));
            Some(format!("{name} ({}{may})", parts(&s.title).1))
        };
        let all: Vec<String> = named.iter().filter_map(one).collect();
        if all.is_empty() { String::new() } else { format!(" At work now: {}.", all.join(", ")) }
    }

    /// It works, or goes on by itself: when its conversation is read, the plan of the account has room again, or after an error that is tried
    /// again.
    pub(crate) fn helper_goes(&self, id: u64) -> bool {
        let again = self.retries.get(&id).is_some_and(|r| r.due.is_some());
        again || self.session(id).is_some_and(|s| s.working() || s.transcript_loading || self.held_until(s).is_some())
    }

    fn helper_is(&self, id: u64) -> Value {
        let Some(s) = self.session(id) else { return json!({"state": "gone"}) };
        let info = self.session_info(s, None);
        let asks = info.place.as_ref().is_some_and(|p| p.waiting);
        let goes = self.helper_goes(id);
        let (name, task) = parts(&s.title);
        let unread = !goes && !s.transcript_loaded;
        let mut is = json!({"session_id": s.key, "name": name, "task": task, "state": match (goes, s.failed || unread) {
            (true, _) if asks => "asks the person",
            (true, _) => "running",
            (false, true) => "failed",
            (false, false) => "done",
        }});
        if !goes {
            let why = info.place.and_then(|p| p.failure).or_else(|| unread.then(|| "what it said could not be read".into()));
            is["said"] = why.or(info.last_message).unwrap_or_default().into();
        }
        is
    }

    /// The turn of `sid` ended. A helper has nothing to do until it is asked again, so its agent goes and gives its memory back; and who
    /// started it is told, unless it waits for the answer.
    pub(crate) fn helper_turn_done(&mut self, sid: u64) {
        if !self.helper_goes(sid) {
            self.answer_calls(sid);
        }
        let Some(s) = self.session(sid).filter(|s| s.role == HELPER) else { return };
        if self.helper_goes(sid) {
            return;
        }
        let (name, task) = parts(&s.title);
        let (parent, name, task, failed) = (s.parent, name.to_string(), task.to_string(), s.failed);
        let said = self.helper_is(sid)["said"].as_str().unwrap_or_default().trim().to_string();
        if let Some(s) = self.session_mut(sid) {
            s.halt_agent();
        }
        self.save(sid);
        let waited = self.helpers.0.remove(&sid).is_some_and(|at| at.elapsed() < WAITED);
        if let Some(parent) = parent.filter(|_| !waited) {
            let how = if failed { "failed" } else { "ended" };
            let answer = match said.chars().count() {
                1..=ANSWER => format!("\n{}", crate::relay::quoted(&said)),
                _ => format!(" await agent({{name: \"{task}\"}})"),
            };
            self.task_note(parent, format!("[moe] {name} ({task}), the agent you started, {how}. Its answer:{answer}"), true);
        }
    }

    /// A name nobody in the project of `sid` has, and that is none of `not`. `None`: they are all taken.
    pub(crate) fn drawn_name(&self, sid: u64, not: &[String]) -> Option<&'static str> {
        let taken: Vec<String> = self.named_agents(&self.project_of(sid)?).into_iter().map(|n| n.0).chain(not.iter().cloned()).collect();
        persona::draw(&taken)
    }

    /// The name an agent is called by: a helper's own, the one of who works on a card, or the one a conversation began with.
    pub(crate) fn name_of(&self, s: &crate::session::Session) -> Option<String> {
        match s.card_id {
            _ if s.role == HELPER => Some(parts(&s.title).0.to_string()),
            _ if s.role == moe_core::MEMBER => Some(Host::member_name(s)),
            Some(card) if s.role == "worker" => self.personas_by_card.get(&card).map(|p| p.name.clone()),
            None if s.role == "chat" && s.parent.is_none() => persona::named(&s.title).map(str::to_string),
            _ => None,
        }
    }

    /// Who has a name in `project`, the newest first.
    pub(crate) fn named_agents(&self, project: &Path) -> Vec<(String, u64)> {
        let here = self.sessions.iter().filter(|s| !s.archived);
        here.filter_map(|s| Some((self.name_of(s)?, s.id))).filter(|(_, id)| self.project_of(*id).as_deref() == Some(project)).collect()
    }

    /// The one called `name` in `project`. `None`: nobody is.
    pub(crate) fn agent_called(&self, project: &Path, name: &str) -> Option<Result<u64, String>> {
        let all: Vec<u64> = self.named_agents(project).into_iter().filter(|(n, _)| n.to_lowercase() == name.trim().to_lowercase()).map(|(_, id)| id).collect();
        match all[..] {
            [] => None,
            [one] => Some(Ok(one)),
            _ => {
                let who = all.iter().filter_map(|id| self.session(*id)).map(|s| format!("{} ({})", s.key, s.display_title())).collect::<Vec<_>>().join(", ");
                Some(Err(format!("more than one agent here is called {name}: {who}")))
            }
        }
    }

    /// "@Lia where are you?" of the person in conversation `from`: her conversation gets it as the person's words. `None`: nobody is called.
    pub(crate) fn call_agent(&mut self, from: u64, text: &str) -> Option<Result<crate::relay::Delivered, String>> {
        let said = text.trim_start();
        let named = self.named_agents(&self.project_of(from)?);
        let names: Vec<&str> = named.iter().map(|n| n.0.as_str()).collect();
        let (who, at) = moe_core::mention::calls(said, &names).into_iter().next().filter(|(_, at)| at.start == 0)?;
        let ask = said[at.end..].trim_start_matches([',', ':', ' ']).trim().to_string();
        let name = named[who].0.clone();
        let id = match self.agent_called(&self.project_of(from)?, &name)? {
            Ok(id) if id == from || ask.is_empty() => return None,
            Ok(id) => id,
            Err(e) => return Some(Err(e)),
        };
        if !self.session(from)?.transcript_loaded {
            return Some(Err("the conversation is still being loaded; send it again in a moment".into()));
        }
        self.push_item(from, Item::User { text: text.to_string(), images: vec![], files: vec![], at: moe_db::now() as u64, system: None });
        self.helpers.1.retain(|c| (c.agent, c.from) != (id, from));
        self.helpers.1.push(Called { agent: id, name: name.clone(), from });
        self.auto_unarchive(id);
        let how = match self.delivery_how(true, id, "next") {
            Ok(how) => how,
            Err(e) => return Some(Err(e)),
        };
        let out = crate::relay::Outbound { from: None, user: true, to: id, msg: ask, images: vec![], files: vec![], priority: "next".into(), how, sender: String::new() };
        Some(self.deliver_planned(out, false).map(|_| crate::relay::Delivered { kind: "asked", text: format!("asked @{name}") }))
    }

    /// The turn of `sid` ended: its answer goes to where the person called it.
    fn answer_calls(&mut self, sid: u64) {
        let (mine, others) = std::mem::take(&mut self.helpers.1).into_iter().partition(|c| c.agent == sid);
        self.helpers.1 = others;
        let mine: Vec<Called> = mine;
        let Some(s) = self.session(sid).filter(|_| !mine.is_empty()) else { return };
        let from = s.t.items.iter().rposition(|i| matches!(i, Item::User { system: None, .. })).map_or(0, |i| i + 1);
        let (said, failed, tools) = crate::chat_ask::said_in(s.t.items.iter().skip(from));
        let bot = format!("agent:{}", s.key);
        for c in mine {
            let item = if said.is_empty() {
                let why = failed.first().cloned().unwrap_or_else(|| self.i18n.t("bot-no-answer"));
                Item::Error { text: self.i18n.ta("bot-failed", &[("name", c.name.into()), ("why", why.into())]) }
            } else {
                Item::BotReply { bot: bot.clone(), name: c.name, avatar: None, text: said.join("\n\n"), at: moe_db::now() as u64, tools, post: None }
            };
            self.push_item(c.from, item);
        }
    }

    /// Who started them was stopped: they stop too.
    pub(crate) fn stop_helpers(&mut self, of: u64) {
        let all: Vec<u64> = self.sessions.iter().filter(|s| s.role == HELPER && s.parent == Some(of) && s.working()).map(|s| s.id).collect();
        for id in all {
            // Its end is no news for who was stopped.
            self.helpers.0.insert(id, Instant::now());
            self.cancel_turn(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use moe_core::contract::Contract;
    use moe_proto::Reason;

    use super::*;

    fn host() -> (Host, u64) {
        let mut h = Host::new();
        let boss = h.insert_session(AgentKind::Claude, "/work/demo".into(), None, None, Level::Off, "acceptEdits");
        h.edit(boss, SessionEdit::Assign(Assign { role: Some("worker"), title: Some("O card".into()), model: Some("opus".into()), ..Assign::default() }));
        (h, boss)
    }

    fn of(h: &Host, name: &str) -> u64 {
        h.sessions.iter().find(|s| parts(&s.title).1 == name).unwrap().id
    }

    #[test]
    fn a_helper_has_the_name_the_folder_and_the_permissions_it_was_given() {
        let (mut h, boss) = host();
        assert!(h.helper(boss, &json!({"prompt": "x"})).unwrap_err().contains("name is required"));
        assert!(h.helper(boss, &json!({"name": "Conta"})).unwrap_err().contains("no agent called Conta"));
        h.helper(boss, &json!({"name": " Conta ", "prompt": "conte", "model": "sonnet"})).unwrap();
        let ada = of(&h, "Conta");
        let s = h.session(ada).unwrap();
        assert_eq!((s.role.as_str(), s.parent, s.perm_mode.as_str(), s.model.as_deref()), (HELPER, Some(boss), "acceptEdits", Some("sonnet")));
        assert_eq!(h.project_of(ada), h.project_of(boss));
        let runs = |h: &Host, name: &str| h.session(of(h, name)).unwrap().model.clone().unwrap();
        h.helper(boss, &json!({"name": "Leia", "prompt": "leia"})).unwrap();
        assert_eq!(runs(&h, "Leia"), "haiku", "it only reads");
        h.helper(boss, &json!({"name": "Muda", "prompt": "mude", "files": ["src/a.rs"]})).unwrap();
        assert_eq!(runs(&h, "Muda"), "opus", "the model of who started it");
        h.helper(boss, &json!({"name": "Pensa", "prompt": "pense", "model": "Extreme"})).unwrap();
        assert_eq!(runs(&h, "Pensa"), "claude-fable-5-2");
        // It read, and is asked to change what it found.
        let s = h.session(of(&h, "Leia")).unwrap().id;
        h.session_mut(s).unwrap().halt_agent();
        (h.session_mut(s).unwrap().running, h.session_mut(s).unwrap().connecting) = (false, false);
        h.helper(boss, &json!({"name": "Leia", "prompt": "agora mude", "files": ["src/b.rs"]})).unwrap();
        assert_eq!(runs(&h, "Leia"), "opus");
        // Nobody else has it.
        let other = h.insert_session(AgentKind::Claude, "/work/demo".into(), None, None, Level::Off, "default");
        assert!(h.helper(other, &json!({"name": "Conta"})).is_err());
    }

    /// MOE-1557: after Moe starts again nothing of who rests is in memory.
    #[test]
    fn an_answer_that_is_not_in_memory_is_waited_for_and_never_empty() {
        let (mut h, boss) = host();
        h.helper(boss, &json!({"name": "Conta", "prompt": "conte"})).unwrap();
        let ada = of(&h, "Conta");
        let s = h.session_mut(ada).unwrap();
        (s.running, s.connecting, s.transcript_loaded, s.transcript_loading) = (false, false, false, true);
        assert_eq!(h.helper(boss, &json!({"name": "Conta"})).unwrap()["state"], "running");
        h.session_mut(ada).unwrap().transcript_loading = false;
        let is = h.helper_is(ada);
        assert_eq!((is["state"].as_str(), is["said"].as_str()), (Some("failed"), Some("what it said could not be read")));
    }

    #[test]
    fn its_answer_is_its_last_message_and_its_agent_goes() {
        let (mut h, boss) = host();
        h.helper(boss, &json!({"name": "Conta", "prompt": "conte"})).unwrap();
        let ada = of(&h, "Conta");
        h.session_mut(ada).unwrap().running = true;
        assert_eq!(h.helper(boss, &json!({"name": "Conta"})).unwrap()["state"], "running");
        assert!(h.helper(boss, &json!({"name": "Conta", "prompt": "mais"})).unwrap_err().contains("still at work"));
        let s = h.session_mut(ada).unwrap();
        s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "São 3."}}}));
        (s.running, s.connecting) = (false, false);
        h.helper_turn_done(ada);
        let is = h.helper(boss, &json!({"name": "Conta"})).unwrap();
        assert_eq!((is["state"].as_str(), is["said"].as_str()), (Some("done"), Some("São 3.")));
        let told = |h: &Host| h.session(boss).unwrap().queued.iter().any(|q| q.text.contains("(Conta), the agent you started, ended"));
        assert!(!told(&h), "it was waited for");
        // The person calls it from another conversation, and has the answer there.
        let chat = h.insert_session(AgentKind::Claude, "/work/demo".into(), None, None, Level::Off, "default");
        h.session_mut(chat).unwrap().transcript_loaded = true;
        let name = h.name_of(h.session(ada).unwrap()).unwrap();
        assert_eq!(h.session(ada).unwrap().title, format!("{name} · Conta"));
        assert!(h.call_agent(chat, "@Ninguem, oi").is_none() && h.call_agent(chat, &format!("olhe a @{name}")).is_none() && h.call_agent(chat, &format!("@{name}")).is_none());
        assert_eq!(h.call_agent(chat, &format!("@{}, onde você está?", name.to_lowercase())).unwrap().unwrap().text, format!("asked @{name}"));
        assert!(h.session(ada).unwrap().t.items.iter().any(|i| matches!(i, Item::User { text, system: None, .. } if text == "onde você está?")) || h.session(ada).unwrap().queued.iter().any(|q| q.text == "onde você está?"));
        let s = h.session_mut(ada).unwrap();
        s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Em src."}}}));
        (s.running, s.connecting) = (false, false);
        h.helper_turn_done(ada);
        let back = |h: &Host| h.session(chat).unwrap().t.items.iter().filter(|i| matches!(i, Item::BotReply { name: n, .. } if *n == name)).count();
        assert_eq!(back(&h), 1);
        h.helper_turn_done(ada);
        assert_eq!(back(&h), 1, "once");
        // An agent of the same project calls it by its name, and one of another does not.
        assert_eq!(h.agent_called(Path::new("/work/demo"), &name.to_uppercase()), Some(Ok(ada)));
        assert_eq!(h.agent_called(Path::new("/work/other"), &name), None);
        // Nobody waits for it any more: who started it is told.
        h.session_mut(boss).unwrap().queued.clear();
        h.session_mut(boss).unwrap().running = true;
        h.helpers.0.clear();
        h.helper_turn_done(ada);
        assert!(told(&h));
        // The same name goes on: it is the same session.
        h.helper(boss, &json!({"name": "Conta", "prompt": "mais"})).unwrap();
        assert_eq!(h.sessions.iter().filter(|s| s.role == HELPER).count(), 1);
    }

    fn files(h: &Host, id: u64) -> Vec<String> {
        h.session(id).unwrap().held().unwrap().files
    }

    /// MOE-1522: it starts with no file, answers with what it would change, and gets the files under the same name.
    #[test]
    fn a_contract_starts_with_no_file_and_who_started_it_says_which() {
        let (mut h, boss) = host();
        h.helper(boss, &json!({"name": "Ler", "prompt": "leia"})).unwrap();
        let ada = of(&h, "Ler");
        assert!(files(&h, ada).is_empty());
        let told = |h: &mut Host| {
            let s = h.session_mut(ada).unwrap();
            (s.running, s.connecting) = (false, false);
            format!("{:?}{:?}", s.preamble.take(), std::mem::take(&mut s.queue))
        };
        let said = told(&mut h);
        assert!(said.contains("You are ") && said.contains("you may change NO file. Answer with what you would change"), "{said}");
        h.helper(boss, &json!({"name": "Ler", "prompt": "mude", "files": ["./docs/specs/"], "never": ["Bash(git stash*)"]})).unwrap();
        assert_eq!(h.session(ada).unwrap().held(), Some(Contract { files: vec!["docs/specs".into()], never: vec!["Bash(git stash*)".into()] }));
        assert!(told(&mut h).contains("you may change docs/specs only"));
        h.helper(boss, &json!({"name": "Ler", "prompt": "mais"})).unwrap();
        assert_eq!(files(&h, ada), ["docs/specs"], "it stays until another is given");
        // At work: a prompt is refused and changes nothing; the files alone hold from the next step.
        h.session_mut(ada).unwrap().running = true;
        assert!(h.helper(boss, &json!({"name": "Ler", "prompt": "x", "files": ["src"]})).unwrap_err().contains("still at work"));
        assert_eq!(files(&h, ada), ["docs/specs"]);
        h.helper(boss, &json!({"name": "Ler", "files": ["src"]})).unwrap();
        assert_eq!(files(&h, ada), ["src"]);
        let notes = |h: &Host| h.session(ada).unwrap().queued.iter().filter(|q| q.text.contains("changed what you may do") && q.text.contains("src only")).count();
        assert_eq!(notes(&h), 1);
        h.helper(boss, &json!({"name": "Ler"})).unwrap();
        assert_eq!(notes(&h), 1, "who only waits changes nothing");
        // A wrong one starts nobody.
        for bad in [json!(["../x"]), json!(["/etc"]), json!(["src/*.rs"]), json!("src")] {
            assert!(h.helper(boss, &json!({"name": "Outro", "prompt": "x", "files": bad})).is_err());
        }
        assert_eq!(h.sessions.iter().filter(|s| s.role == HELPER).count(), 1);
    }

    #[test]
    fn a_contract_gives_at_most_what_who_made_it_has() {
        let (mut h, boss) = host();
        h.session_mut(boss).unwrap().contract = Some(Contract { files: vec!["docs".into()], never: vec!["Bash(git push*)".into()] });
        let e = h.helper(boss, &json!({"name": "Mudar", "prompt": "x", "files": ["docs/specs", "src"]})).unwrap_err();
        assert_eq!(e, "you cannot give src: your own contract lets you change docs only");
        h.helper(boss, &json!({"name": "Mudar", "prompt": "x", "files": ["docs/specs"], "never": ["Bash(rm*)"]})).unwrap();
        let it = h.session(of(&h, "Mudar")).unwrap().held().unwrap();
        assert_eq!((it.files, it.never), (vec!["docs/specs".to_string()], vec!["Bash(rm*)".to_string(), "Bash(git push*)".into()]), "what it never does goes for this one too");
    }

    #[test]
    fn a_contract_is_of_one_alone_in_a_folder() {
        let (mut h, boss) = host();
        h.helper(boss, &json!({"name": "Um", "prompt": "x", "files": ["docs", "src/a.rs"]})).unwrap();
        let um = of(&h, "Um");
        h.session_mut(um).unwrap().running = true;
        let name = h.name_of(h.session(um).unwrap()).unwrap();
        // Another conversation of the same folder has the same files.
        let other = h.insert_session(AgentKind::Claude, "/work/demo".into(), None, None, Level::Off, "default");
        let e = h.helper(other, &json!({"name": "Dois", "prompt": "x", "files": ["docs/specs"]})).unwrap_err();
        assert_eq!(e, format!("{name} (Um) is at work and may change docs/specs: wait for it, or give other files"));
        assert!(!h.sessions.iter().any(|s| s.title.ends_with("Dois")));
        h.helper(other, &json!({"name": "Dois", "prompt": "x", "files": ["crates"]})).unwrap();
        let away = h.insert_session(AgentKind::Claude, "/work/other".into(), None, None, Level::Off, "default");
        h.helper(away, &json!({"name": "Longe", "prompt": "x", "files": ["docs"]})).unwrap();
        // It rests: another one gets the file, and it has it no more, whoever wakes it.
        h.session_mut(um).unwrap().running = false;
        h.session_mut(um).unwrap().connecting = false;
        h.helper(other, &json!({"name": "Tres", "prompt": "x", "files": ["docs/specs"]})).unwrap();
        assert_eq!((files(&h, um), files(&h, of(&h, "Longe"))), (vec!["src/a.rs".to_string()], vec!["docs".to_string()]));
    }

    /// MOE-1522: the person is over the contract of who made it, but not over another one at work.
    #[test]
    fn the_person_says_what_an_agent_may_change() {
        let (mut h, boss) = host();
        h.session_mut(boss).unwrap().contract = Some(Contract { files: vec!["docs".into()], never: vec!["Bash(git push*)".into()] });
        h.helper(boss, &json!({"name": "Um", "prompt": "x", "files": ["docs/a.md"]})).unwrap();
        h.helper(boss, &json!({"name": "Dois", "prompt": "x", "files": ["docs/b.md"]})).unwrap();
        let (um, dois) = (of(&h, "Um"), of(&h, "Dois"));
        let key = |h: &Host, id: u64| h.session(id).unwrap().key.clone();
        let say = |h: &mut Host, id: u64, files: &[&str]| {
            let (key, files) = (key(h, id), files.iter().map(ToString::to_string).collect::<Vec<_>>());
            h.client_contract(&key, &files).map_err(|e| e.reason)
        };
        for id in [um, dois] {
            let s = h.session_mut(id).unwrap();
            (s.running, s.connecting) = (true, false);
        }
        assert_eq!(say(&mut h, um, &["docs", "src"]), Err(Some(Reason::FilesTaken)));
        assert_eq!(say(&mut h, um, &["../x"]), Err(Some(Reason::Refused)));
        say(&mut h, um, &["src", "docs/a.md"]).unwrap();
        let held = h.session(um).unwrap().held().unwrap();
        assert_eq!((held.files, held.never), (vec!["src".to_string(), "docs/a.md".into()], vec!["Bash(git push*)".to_string()]), "more than who made it has, and what it never does stays");
        assert!(h.session(um).unwrap().queued.iter().any(|q| q.text.contains("The person changed what you may do. Your contract: you may change src, docs/a.md only")));
        // One that rests reads it with its next message.
        h.session_mut(dois).unwrap().running = false;
        h.session_mut(dois).unwrap().preamble = None;
        say(&mut h, dois, &[]).unwrap();
        assert!(h.session(dois).unwrap().preamble.as_ref().unwrap().contains("you may change NO file"));
        let plain = h.insert_session(AgentKind::Claude, "/work/demo".into(), None, None, Level::Off, "default");
        assert_eq!(say(&mut h, plain, &["src"]), Err(Some(Reason::NothingToChange)));
    }

    #[test]
    fn a_new_one_knows_who_is_at_work_and_an_answer_comes_with_the_notice_of_its_end() {
        let (mut h, boss) = host();
        h.helper(boss, &json!({"name": "Um", "prompt": "x", "files": ["docs"]})).unwrap();
        let um = of(&h, "Um");
        h.session_mut(um).unwrap().running = true;
        let name = h.name_of(h.session(um).unwrap()).unwrap();
        h.helper(boss, &json!({"name": "Dois", "prompt": "x"})).unwrap();
        let brief = h.session(of(&h, "Dois")).unwrap().preamble.clone().unwrap_or_default() + &format!("{:?}", h.session(of(&h, "Dois")).unwrap().queue);
        assert!(brief.contains(&format!("At work now: {name} (Um; may change docs only).")), "{brief}");
        let end = |h: &mut Host, said: &str| {
            let s = h.session_mut(um).unwrap();
            s.t.push_user("x".into(), vec![]);
            s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": said}}}));
            (s.running, s.connecting) = (false, false);
            h.session_mut(boss).unwrap().queued.clear();
            h.session_mut(boss).unwrap().running = true;
            h.helpers.0.clear();
            h.helper_turn_done(um);
            h.session(boss).unwrap().queued.iter().map(|q| q.text.clone()).collect::<String>()
        };
        assert!(end(&mut h, "São 3.").ends_with("(Um), the agent you started, ended. Its answer:\n> São 3."));
        assert!(end(&mut h, &"a".repeat(ANSWER + 1)).ends_with("Its answer: await agent({name: \"Um\"})"));
    }

    /// Moe started again while it was at work: the end of its turn comes for a prompt this Moe did not send.
    #[test]
    fn one_that_ends_after_a_restart_tells_who_started_it() {
        let (mut h, boss) = host();
        h.helper(boss, &json!({"name": "Um", "prompt": "x"})).unwrap();
        let um = of(&h, "Um");
        h.helpers.0.clear();
        h.session_mut(boss).unwrap().running = true;
        let s = h.session_mut(um).unwrap();
        (s.running, s.connecting) = (true, false);
        s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "São 3."}}}));
        h.take_agent_event_ending_turns(um, moe_acp::Event::Orphan(json!({"result": {"stopReason": "end_turn"}})), moe_i18n::Lang::En);
        let told: String = h.session(boss).unwrap().queued.iter().map(|q| q.text.clone()).collect();
        assert!(told.contains("(Um), the agent you started, ended. Its answer:\n> São 3."), "{told}");
    }

    #[test]
    fn it_starts_nobody_and_there_is_an_end_to_how_many() {
        let (mut h, boss) = host();
        for n in 0..MOST {
            h.helper(boss, &json!({"name": format!("A{n}"), "prompt": "x"})).unwrap();
            let id = of(&h, &format!("A{n}"));
            h.session_mut(id).unwrap().running = true;
        }
        assert!(h.helper(boss, &json!({"name": "mais um", "prompt": "x"})).unwrap_err().contains("wait for one"));
        let may = |role: &str, tool: &str| crate::orchestra::cards::tool_allowed(role, tool, None, None).is_ok();
        assert!(may("worker", "agent") && may("coordinator", "agent") && may(HELPER, "run_task") && may(HELPER, "symbols"));
        for tool in ["agent", "start_session", "board_move", "board_add", "integrate", "adr"] {
            assert!(!may(HELPER, tool), "{tool}");
        }
        assert!(!may("untrusted", "agent"));
    }
}

