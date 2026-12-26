//! Card MOE-1335 (ADR 0200): before a conversation goes to another engine, the agent that leaves writes down all it knows, and that goes
//! whole to the next. The agents are shell scripts; one that writes waits for the file `go`, so each step is seen.
#![cfg(unix)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

use moe_acp::{AgentKind, Client};
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::limits::{LimitWindow, PlanLimits};
use moe_host::session::Session;
use serde_json::json;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

const SUMMARY: &str = "This session is being continued.\n\nSummary:\n1. The user wants the blue door.\n2. Never open the vault.\nContinue the conversation from where it left off without asking.";

struct Case {
    dir: moe_tmp::TempPath,
    client: std::sync::Arc<Client>,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
    actor: Option<HostActor>,
}

impl Case {
    fn new(name: &str, agent: AgentKind, tokens: u64, set: impl FnOnce(&mut Host)) -> Self {
        let dir = moe_tmp::TempPath::new(&format!("moe-1335-{name}"), "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
n=3
while read l; do
  case "$l" in *session/cancel*) continue;; esac
  echo "$l" >> prompts.txt
  while [ ! -e go ] && [ ! -e refuse ]; do sleep 0.02; done
  if [ -e refuse ]; then echo '{"jsonrpc":"2.0","id":'$n',"error":{"code":-32000,"message":"no"}}'; else echo '{"jsonrpc":"2.0","id":'$n',"result":{"stopReason":"end_turn"}}'; fi
  n=$((n+1))
done"#;
        std::fs::write(dir.join("agent.sh"), script).unwrap();
        let (tx, events) = futures::channel::mpsc::unbounded();
        let client = Client::spawn_command_with_env("/bin/sh", &[dir.join("agent.sh").display().to_string()], &dir, tx, &[]).unwrap();
        let (acp, _) = futures::executor::block_on(client.open_session(&dir, vec![], json!({}))).unwrap();
        let mut host = Host::new();
        // The one that comes starts nothing real.
        host.agent_command = Some(moe_host::host::AgentCommand { bin: "/bin/cat".into(), args: vec![] });
        let mut s = Session::new(1, agent, dir.to_path_buf(), Level::Off);
        (s.key, s.role, s.transcript_loaded) = (format!("leaving-{name}"), "chat".into(), true);
        (s.client, s.acp_id) = (Some(client.clone()), Some(acp));
        s.t.usage.ctx_used = tokens;
        s.t.push_user("Paint the door".into(), vec![]);
        host.sessions.push(s);
        set(&mut host);
        Self { dir, client, _events: events, actor: Some(HostActor::start_with_budget(host, Duration::from_secs(120))) }
    }

    fn h(&self) -> HostHandle {
        self.actor.as_ref().unwrap().handle()
    }

    fn host<T: Send + 'static>(&self, f: impl FnOnce(&mut Host) -> T + Send + 'static) -> T {
        self.h().test_call("case", f).unwrap()
    }

    fn goes_to(&self, agent: AgentKind) {
        self.host(move |h| h.migrate_session(1, agent, None, None));
    }

    fn tells(&self, update: serde_json::Value) {
        self.host(move |h| h.session_mut(1).unwrap().t.apply(&json!({"update": update})));
    }

    fn file(&self, name: &str) {
        std::fs::write(self.dir.join(name), "").unwrap();
    }

    fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.join("prompts.txt")).unwrap_or_default()
    }

    fn agent(&self) -> AgentKind {
        self.host(|h| h.session(1).unwrap().agent)
    }

    fn items(&self) -> Vec<Item> {
        self.host(|h| h.session(1).unwrap().t.items.iter().cloned().collect())
    }

    /// What the next agent is told, once it was.
    fn handoff(&self) -> String {
        let told = || self.items().into_iter().find_map(|it| if let Item::User { text, system: Some(k), .. } = it { (k == "migrate").then_some(text) } else { None });
        until("the handoff", || told().is_some());
        told().unwrap()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        self.client.terminate();
        self.actor.take();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn used(share: f32, status: Option<&str>) -> impl FnOnce(&mut Host) {
    let five_hour = Some(LimitWindow { utilization: share, resets_at: Some(moe_db::now() + 3600), status: status.map(Into::into) });
    move |h| {
        h.profile_limits.insert((AgentKind::Claude, None), PlanLimits { five_hour, ..PlanLimits::default() });
    }
}

#[test]
fn claude_compacts_before_it_leaves_and_the_whole_summary_goes_to_the_next() {
    let _one = one();
    let c = Case::new("whole", AgentKind::Claude, 200_000, |_| ());
    c.goes_to(AgentKind::Codex);
    until("the order to write", || c.prompts().contains("/compact Another agent"));
    assert_eq!(c.agent(), AgentKind::Claude, "it is still here while it writes");
    assert!(c.items().iter().any(|it| matches!(it, Item::Compact { done: false, leaving: Some(to), .. } if to == "Codex")), "the screen says for whom: {:?}", c.items());
    c.tells(json!({"sessionUpdate": "compaction", "status": "completed", "preTokens": 200_000, "postTokens": 9_000}));
    c.tells(json!({"sessionUpdate": "compaction", "status": "summary", "text": SUMMARY}));
    c.file("go");
    let told = c.handoff();
    assert!(told.contains("The user wants the blue door.") && told.contains("Never open the vault."), "{told}");
    assert!(!told.contains("Continue the conversation from where"), "{told}");
    assert_eq!(c.agent(), AgentKind::Codex);
    assert_eq!(c.prompts().lines().count(), 1, "one order, once: {}", c.prompts());
}

/// The guard puts the account to sleep at 97% so that this turn still fits; one that is spent, or refused, has none left.
#[test]
fn it_writes_at_the_guard_of_the_limit_and_not_when_the_quota_is_gone() {
    let _one = one();
    let c = Case::new("guard", AgentKind::Claude, 200_000, |h| {
        used(0.97, None)(h);
        h.quota_hit(AgentKind::Claude, None, moe_db::now());
    });
    assert!(c.host(|h| h.sleep_until_of(h.session(1).unwrap()).is_some()), "97% is the end of it for everything else");
    c.goes_to(AgentKind::Codex);
    until("the order to write", || c.prompts().contains("/compact"));
    c.file("go");
    c.handoff();
    drop(c);
    for (name, share, status) in [("spent", 1.0, None), ("refused", 0.5, Some("rejected"))] {
        let c = Case::new(name, AgentKind::Claude, 200_000, used(share, status));
        c.goes_to(AgentKind::Codex);
        assert!(c.handoff().contains("Paint the door"), "with what there is");
        assert_eq!(c.prompts(), "", "{name}: nothing was asked of it");
    }
}

#[test]
fn a_small_conversation_a_refusal_and_a_second_press_never_hold_the_switch() {
    let _one = one();
    let c = Case::new("small", AgentKind::Claude, 3_000, |_| ());
    c.goes_to(AgentKind::Codex);
    c.handoff();
    assert_eq!(c.prompts(), "");
    drop(c);

    let c = Case::new("refuses", AgentKind::Claude, 200_000, |_| ());
    c.file("refuse");
    c.goes_to(AgentKind::Codex);
    assert!(c.handoff().contains("Paint the door"));
    drop(c);

    let c = Case::new("twice", AgentKind::Claude, 200_000, |_| ());
    c.goes_to(AgentKind::Codex);
    until("the order to write", || c.prompts().contains("/compact"));
    c.goes_to(AgentKind::Codex);
    c.handoff();
    assert_eq!(c.agent(), AgentKind::Codex);
    assert!(!c.items().iter().any(|it| matches!(it, Item::Compact { .. })), "nothing half made stays: {:?}", c.items());
}

/// The turn that runs is stopped first, and the next agent goes on with it.
#[test]
fn a_turn_in_the_middle_is_stopped_then_written_down_then_goes_on() {
    let _one = one();
    let c = Case::new("busy", AgentKind::Claude, 200_000, |h| {
        let s = h.session_mut(1).unwrap();
        (s.running, s.turn_started) = (true, Some(Instant::now()));
    });
    c.goes_to(AgentKind::Codex);
    assert_eq!(c.prompts(), "", "not on top of the turn");
    c.host(|h| h.turn_done(1, Ok(json!({"stopReason": "cancelled"}))));
    until("the order to write", || c.prompts().contains("/compact"));
    c.file("go");
    assert!(c.handoff().contains("work was in progress"));
}

/// Codex keeps its own compaction to itself, so it is asked in words. Its answer is for the next agent, not for the person.
#[test]
fn an_agent_with_no_compaction_of_its_own_is_asked_and_its_answer_is_kept_as_the_summary() {
    let _one = one();
    let c = Case::new("codex", AgentKind::Codex, 200_000, |_| ());
    c.goes_to(AgentKind::Claude);
    until("the order to write", || c.prompts().contains("Another agent"));
    assert!(!c.prompts().contains("/compact"), "{}", c.prompts());
    c.tells(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "The key is under the mat."}}));
    c.file("go");
    assert!(c.handoff().contains("The key is under the mat."));
    let items = c.items();
    assert!(items.iter().any(|it| matches!(it, Item::Compact { done: true, summary: Some(s), .. } if s == "The key is under the mat.")), "{items:?}");
    assert!(!items.iter().any(|it| matches!(it, Item::Agent { .. })), "{items:?}");
}

/// Card MOE-1334: from an account of Claude to Codex and back. `kept`: whether Claude still has its conversation on the disk.
fn there_and_back(name: &str, kept: bool) -> (Case, String) {
    let config = moe_tmp::TempPath::new(&format!("moe-1334-{name}"), "");
    let _ = std::fs::remove_dir_all(&config);
    if kept {
        std::fs::create_dir_all(config.join("projects/-p")).unwrap();
        std::fs::write(config.join("projects/-p/c-1.jsonl"), "{}").unwrap();
    }
    let folder = config.to_path_buf();
    let c = Case::new(name, AgentKind::Claude, 3_000, move |h| {
        h.agent_profiles.push(moe_host::accounts::AgentProfile { id: "work".into(), agent: "claude".into(), label: "Work".into(), config_dir: folder });
        let s = h.session_mut(1).unwrap();
        (s.profile_id, s.t.resume) = (Some("work".into()), Some("c-1".into()));
    });
    c.goes_to(AgentKind::Codex);
    assert!(c.handoff().contains("Paint the door"));
    c.host(|h| {
        assert_eq!(h.session(1).unwrap().t.resume, None, "a conversation of Claude is nothing to Codex");
        h.session_mut(1).unwrap().t.push_user("And the window".into(), vec![]);
        h.migrate_session(1, AgentKind::Claude, Some("work".into()), None);
    });
    until("it is back", || c.agent() == AgentKind::Claude);
    let told = || c.items().into_iter().rev().find_map(|it| if let Item::User { text, system: Some(k), .. } = it { (k == "migrate").then_some(text) } else { None });
    until("what it missed", || told().is_some_and(|t| t.contains("And the window")));
    let told = told().unwrap();
    let _ = std::fs::remove_dir_all(&config);
    (c, told)
}

#[test]
fn an_agent_that_comes_back_takes_up_its_own_conversation_and_hears_only_what_it_missed() {
    let _one = one();
    let (c, told) = there_and_back("back", true);
    assert!(told.contains("You are back") && !told.contains("Paint the door"), "{told}");
    assert_eq!(c.host(|h| h.session(1).unwrap().t.resume.clone()).as_deref(), Some("c-1"));
    // Going back in time forgets it: what Claude has goes further than that.
    c.host(|h| h.rewind_session(1, 0));
    assert!(!c.items().iter().any(|it| matches!(it, Item::Migrated { left: Some(_), .. })));
    drop(c);

    let (c, told) = there_and_back("gone", false);
    assert!(told.contains("Session migrated") && !told.contains("You are back"), "{told}");
    assert_eq!(c.host(|h| h.session(1).unwrap().t.resume.clone()), None, "it starts anew");
}

#[test]
fn a_conversation_is_looked_for_where_each_engine_keeps_it() {
    use moe_host::migrate::still_there;
    let dir = moe_tmp::TempPath::dir("moe-1334-where");
    let day = dir.path().join("sessions/2026/12/26");
    std::fs::create_dir_all(&day).unwrap();
    std::fs::write(day.join("rollout-2026-12-26T15-47-00-0199-ab.jsonl"), "").unwrap();
    assert!(still_there(AgentKind::Codex, Some(dir.path()), "0199-ab"));
    assert!(!still_there(AgentKind::Codex, Some(dir.path()), "0199-ac"));
    assert!(!still_there(AgentKind::Claude, Some(dir.path()), "../../0199-ab"), "no path of a token is ever followed");
}
