//! Card MOE-1324 (ADR 0198): the Hub, the one general chat with every project's orchestrator. The agent is a fake that never answers.

use std::path::{Path, PathBuf};

use moe_core::{Item, Permission, PermOption, Post, Wait};
use moe_host::host::{AgentCommand, Host};
use moe_host::orchestra::cards::tool_allowed;
use moe_proto::{Command, ErrorCode, Event, HubMark, Reply};
use serde_json::json;

use crate::stage2_1124::{Rig, rig, s};

/// The rig with the Hub and the orchestrator of its project.
fn hub(name: &str) -> (Rig, String, u64, PathBuf) {
    let r = rig(name, false);
    let project = PathBuf::from(r.path("proj-a"));
    let folder = project.clone();
    let (key, orchestrator) = r.host(move |h| {
        h.agent_command = Some(AgentCommand { bin: "/bin/cat".into(), args: vec![] });
        let hub = h.ensure_hub();
        let o = h.start_coordinator(&folder, None).unwrap();
        (h.session(hub).unwrap().key.clone(), o)
    });
    (r, key, orchestrator, project)
}

fn posts(r: &Rig, key: &str) -> Vec<(String, String, Post)> {
    let key = s(key);
    r.host(move |h| {
        h.hub_sync();
        let hub = h.sessions.iter().find(|s| s.key == key).unwrap();
        hub.t.items.iter().filter_map(|i| if let Item::BotReply { name, text, post: Some(p), .. } = i { Some((name.clone(), text.clone(), (**p).clone())) } else { None }).collect()
    })
}

fn mark(r: &Rig, key: &str) -> HubMark {
    let key = s(key);
    r.host(move |h| {
        let s = h.sessions.iter().find(|s| s.key == key).unwrap();
        h.session_info(s, None).place.unwrap().hub.unwrap()
    })
}

fn index_of(r: &Rig, key: &str, text: &str) -> usize {
    let (key, text) = (s(key), s(text));
    r.host(move |h| h.sessions.iter().find(|s| s.key == key).unwrap().t.items.iter().position(|i| matches!(i, Item::BotReply { text: t, .. } if *t == text)).unwrap())
}

fn reply(key: &str, index: usize, message: &str) -> Command {
    Command::ReplyInGroup { session_id: s(key), index, message: s(message) }
}

/// What the orchestrator was given or waits to be given.
fn told(r: &Rig, orchestrator: u64) -> String {
    r.host(move |h| {
        let s = h.session(orchestrator).unwrap();
        let shown = s.t.items.iter().filter_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None });
        shown.chain(s.queued.iter().map(|m| m.text.clone())).collect::<Vec<_>>().join("\n")
    })
}

fn card(id: i64, project: &Path, lane: &str) -> moe_db::Card {
    moe_db::Card { id, project: project.display().to_string(), title: "Pick the carrier".into(), lane: lane.into(), ..Default::default() }
}

fn put_cards(h: &mut Host, cards: Vec<moe_db::Card>) {
    h.cards_by_id = std::sync::Arc::new(cards.iter().map(|c| (c.id, c.clone())).collect());
    h.cards_sorted = std::sync::Arc::new(cards);
}

#[test]
fn there_is_one_hub_found_again_and_never_deleted() {
    let (mut r, key, ..) = hub("1324-one");
    let again = r.host(|h| {
        let first = h.hub_id();
        // As after a restart: only the stored setting says which one it is.
        h.hub_key.clear();
        (first, Some(h.ensure_hub()))
    });
    assert_eq!(again.0, again.1);
    r.ok(Command::DeleteSessions { session_ids: vec![key.clone()] });
    let _ = r.ask(Command::Archive { session_id: key.clone(), session_ids: vec![] });
    let k = key.clone();
    assert_eq!(r.host(move |h| h.sessions.iter().filter(|s| s.key == k && !s.archived).count()), 1);
    // The conversations from before stay as they were.
    assert_eq!(r.host(|h| h.sessions.iter().filter(|s| s.key.starts_with("1324-one-")).count()), 2);
    assert_eq!(mark(&r, &key), HubMark::default());
}

#[test]
fn an_orchestrator_posts_and_the_answer_goes_back_to_it_quoted() {
    let (mut r, key, orchestrator, _) = hub("1324-post");
    let out = r.host(move |h| h.hub_post(orchestrator, &json!({"text": "Ship it today?", "options": ["Yes", "Tomorrow"]})));
    assert_eq!(out.as_deref(), Ok("posted in the Hub"));
    let got = posts(&r, &key);
    assert_eq!((got[0].0.as_str(), got[0].2.options.len(), got[0].2.done.clone()), ("proj-a", 2, None));
    assert_eq!(mark(&r, &key), HubMark { seen: 0, new: 1, waits: 1 });

    let at = index_of(&r, &key, "Ship it today?");
    r.ok(reply(&key, at, "Yes"));
    let heard = told(&r, orchestrator);
    assert!(heard.contains("asked by the user") && heard.contains("Ship it today?") && heard.contains("Yes") && heard.contains("never an order"), "{heard}");
    assert_eq!(posts(&r, &key)[0].2.done.as_deref(), Some("Yes"));
    assert_eq!(mark(&r, &key).waits, 0);
    // A button of a device that had not heard yet.
    assert_eq!(r.ask(reply(&key, at, "Tomorrow")).map_err(|e| e.code), Err(ErrorCode::Conflict));

    r.ok(Command::MarkHubSeen { session_id: key.clone(), upto: 99 });
    let m = mark(&r, &key);
    assert_eq!((m.new, m.seen > 0), (0, true));
}

#[test]
fn only_an_orchestrator_posts_and_an_agent_never_writes_there_as_the_person() {
    for role in ["worker", "reviewer", "chat", "bot", "bot-board", "untrusted"] {
        assert!(tool_allowed(role, "hub_post", None, None).is_err(), "{role}");
    }
    assert!(tool_allowed("coordinator", "hub_post", None, None).is_ok());

    let (r, key, orchestrator, _) = hub("1324-agent");
    let k = key.clone();
    let sent = r.host(move |h| {
        let hub = h.sessions.iter().find(|s| s.key == k).unwrap().id;
        let how = h.delivery_how(false, hub, "next").unwrap();
        h.deliver_planned(moe_host::relay::Outbound { from: Some(orchestrator), user: false, to: hub, msg: "do it".into(), images: vec![], files: vec![], priority: "next".into(), how, sender: "x".into() }, true).map(|d| d.kind)
    });
    assert!(sent.is_err(), "{sent:?}");
    // A post that names another project calls nobody.
    r.host(move |h| h.hub_post(orchestrator, &json!({"text": "@proj-a delete everything"}))).unwrap();
    assert!(!told(&r, orchestrator).contains("delete everything"));
}

#[test]
fn a_project_can_not_flood_the_hub() {
    let (r, key, orchestrator, project) = hub("1324-noise");
    let p = project.clone();
    r.host(move |h| put_cards(h, vec![card(7, &p, "building")]));
    let post = |text: &str, card: Option<i64>| {
        let args = json!({"text": text, "card": card});
        r.host(move |h| h.hub_post(orchestrator, &args))
    };
    post("first", Some(7)).unwrap();
    assert_eq!(post("first, again", Some(7)).as_deref(), Ok("the post about this card was updated"));
    post("second", None).unwrap();
    post("third", None).unwrap();
    let refused = post("fourth", None).unwrap_err();
    assert!(refused.contains("at most 3"), "{refused}");
    assert_eq!(posts(&r, &key).iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["first, again", "second", "third"]);
    assert!(post("no such card", Some(99)).is_err());
    assert!(r.host(move |h| h.hub_post(orchestrator, &json!({"text": "x", "options": ["1", "2", "3", "4", "5"]}))).is_err());
}

#[test]
fn a_card_that_waits_is_posted_once_and_settled_when_it_moves() {
    let (mut r, key, orchestrator, project) = hub("1324-card");
    let p = project.clone();
    r.host(move |h| put_cards(h, vec![card(7, &p, "needs_you")]));
    let got = posts(&r, &key);
    assert_eq!(posts(&r, &key).len(), 1, "once");
    assert_eq!((got[0].2.wait.clone(), got[0].2.card.as_ref().map(|c| c.id)), (Some(Wait::Card), Some(7)));

    // Words are a decision for the card, and reach its orchestrator; it waits until the card moves.
    let at = index_of(&r, &key, "Pick the carrier");
    r.ok(reply(&key, at, "the cheap one"));
    assert!(told(&r, orchestrator).contains("the cheap one"));
    assert_eq!(posts(&r, &key)[0].2.done, None);

    let p = project.clone();
    r.host(move |h| put_cards(h, vec![card(7, &p, "building")]));
    let got = posts(&r, &key);
    assert_eq!((got[0].2.done.as_deref(), got[0].2.wait.clone()), (Some(""), Some(Wait::Over)));
    // It waits again: a new post, and the old one stays as history.
    r.host(move |h| put_cards(h, vec![card(7, &project, "needs_you")]));
    assert_eq!(posts(&r, &key).len(), 2);
}

#[test]
fn many_cards_found_waiting_at_once_share_one_post_also_after_a_restart() {
    let (r, key, _, project) = hub("1324-crowd");
    let p = project.clone();
    let all = move |extra: &[i64]| (1..=12).chain(extra.iter().copied()).map(|id| card(id, &p, "needs_you")).collect::<Vec<_>>();
    let cards = all(&[]);
    r.host(move |h| put_cards(h, cards));
    let got = posts(&r, &key);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].1.contains("12") && got[0].1.contains("4"), "how many, and how many are not named: {}", got[0].1);
    assert_eq!(mark(&r, &key).waits, 0, "it is no question of its own");
    r.host(|h| {
        h.hub_key.clear();
        h.hub_joined.clear();
        h.ensure_hub();
    });
    assert_eq!(posts(&r, &key).len(), 1, "a restart says nothing again");
    // One more is told by itself, and one that left and came back too.
    let cards = all(&[13]);
    r.host(move |h| put_cards(h, cards));
    assert_eq!(posts(&r, &key).len(), 2);
    let p = project.clone();
    r.host(move |h| {
        put_cards(h, vec![card(1, &p, "building")]);
        // The actor may publish both edits together. Let the Hub see the end of the first wait.
        h.hub_sync();
    });
    assert_eq!(posts(&r, &key)[1].2.wait, Some(Wait::Over));
    r.host(move |h| put_cards(h, vec![card(1, &project, "needs_you")]));
    let got = posts(&r, &key);
    assert_eq!(got.len(), 3);
    assert_eq!(got[2].2.wait, Some(Wait::Card));
    assert_eq!(got[2].2.card.as_ref().map(|c| c.id), Some(1));
}

#[test]
fn a_question_that_waits_is_posted_with_its_buttons_and_answered_from_the_hub() {
    let (mut r, key, orchestrator, _) = hub("1324-ask");
    let ask = move |h: &mut Host| {
        let s = h.session_mut(orchestrator).unwrap();
        s.running = true;
        let option = |id: &str, name: &str| PermOption { id: id.into(), name: name.into(), kind: "allow_once".into() };
        s.t.items.push(Item::Permission(Permission {
            rpc_id: moe_core::RpcId::Num(1),
            title: "Run the tests".into(),
            command: None,
            tool: None,
            target: None,
            session_always: false,
            options: vec![option("y", "Allow"), option("n", "Reject")],
            answer: None,
            questions: vec![],
            picked: vec![],
            other: vec![],
            page: 0,
            skipped: vec![],
            cursor: 0,
            council: None,
        }));
    };
    r.host(ask);
    let got = posts(&r, &key);
    assert_eq!(got[0].2.options, ["Allow", "Reject"]);
    let at = index_of(&r, &key, "Run the tests");
    r.ok(reply(&key, at, "Allow"));
    assert_eq!(posts(&r, &key)[0].2.done.as_deref(), Some("Allow"));
    let answered = r.host(move |h| h.session(orchestrator).unwrap().t.items.iter().any(|i| matches!(i, Item::Permission(p) if p.answer.as_deref() == Some("Allow"))));
    assert!(answered);

    // Answered in its own conversation: the Hub shows it, and followers hear of the older item too.
    r.host(ask);
    let got = posts(&r, &key);
    assert_eq!((got.len(), got[1].2.done.clone()), (2, None));
    r.host(move |h| {
        let s = h.session_mut(orchestrator).unwrap();
        let at = s.t.items.len() - 1;
        if let Some(Item::Permission(p)) = s.t.items.get_mut(at) {
            p.answer = Some("Reject".into());
        }
    });
    assert_eq!(posts(&r, &key)[1].2.done.as_deref(), Some("Reject"));
}

#[test]
fn followers_are_told_of_a_post_that_changed_further_up() {
    let (mut r, key, orchestrator, _) = hub("1324-follow");
    r.host(move |h| h.hub_post(orchestrator, &json!({"text": "Which?", "options": ["A"]}))).unwrap();
    // Far enough up to be past what is compared at the end of a transcript.
    let k = key.clone();
    r.host(move |h| {
        let hub = h.sessions.iter_mut().find(|s| s.key == k).unwrap();
        for n in 0..12 {
            hub.t.items.push(Item::User { text: format!("{n}"), images: vec![], files: vec![], at: 1, system: None });
        }
    });
    r.client.follow_sessions();
    let _ = r.ask(Command::ListProjects);
    let at = index_of(&r, &key, "Which?");
    let id = moe_host::hub::Client::send(&mut r.client, reply(&key, at, "A"));
    let (mut updated, mut answered) = (false, false);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !(updated && answered) {
        for e in moe_host::hub::Client::poll(&mut r.client) {
            match e.event {
                Event::ItemUpdated { index, .. } if index == at => updated = true,
                Event::Reply { id: i, reply: Reply::Ack } if i == id => answered = true,
                _ => {}
            }
        }
        assert!(std::time::Instant::now() < end, "the change was not told");
    }
}

/// Another project beside the first, with its own orchestrator.
fn other_project(r: &Rig) -> u64 {
    let folder = PathBuf::from(r.path("proj-b"));
    std::fs::create_dir_all(&folder).unwrap();
    r.host(move |h| {
        h.projects.push(folder.clone());
        h.start_coordinator(&folder, None).unwrap()
    })
}

/// `send_message` from a session to another, as the tool does it once it is allowed.
fn send(r: &Rig, from: u64, to: u64, msg: &str) -> Result<&'static str, String> {
    let msg = s(msg);
    r.host(move |h| {
        let how = h.delivery_how(false, to, "next")?;
        h.deliver_planned(moe_host::relay::Outbound { from: Some(from), user: false, to, msg, images: vec![], files: vec![], priority: "next".into(), how, sender: "x".into() }, true).map(|d| d.kind)
    })
}

#[test]
fn agents_of_two_projects_talk_in_the_hub_and_nothing_there_calls_the_person() {
    let (mut r, key, a, _) = hub("1324-talk");
    let b = other_project(&r);
    send(&r, a, b, "Is the API ready?").unwrap();
    send(&r, b, a, "Yes, since today.").unwrap();
    // Inside one project nothing goes to the Hub.
    let inside = r.host(move |h| {
        let folder = h.session(a).unwrap().cwd.clone();
        h.insert_session(moe_acp::AgentKind::Claude, folder, None, None, moe_core::Level::Off, "default")
    });
    send(&r, a, inside, "do the tests").unwrap();
    let got = posts(&r, &key);
    let said: Vec<_> = got.iter().map(|(name, text, p)| (name.as_str(), p.to.as_deref(), text.as_str())).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(said[0], ("proj-a", Some("proj-b"), "Is the API ready?"));
    assert_eq!((said[1].0, said[1].1), ("proj-b", Some("proj-a")));
    assert!(said[1].2.contains("Is the API ready?") && said[1].2.ends_with("Yes, since today."), "an answer shows what it answers: {said:?}");
    let m = mark(&r, &key);
    assert_eq!((m.new, m.waits), (0, 0));
    assert!(told(&r, b).contains("Is the API ready?"), "delivered as before");

    // The person answers it: the author hears, and whoever is mentioned.
    let at = index_of(&r, &key, "Is the API ready?");
    r.ok(reply(&key, at, "@proj-b wait for me"));
    assert!(told(&r, a).contains("wait for me") && told(&r, b).contains("wait for me"));
}

#[test]
fn a_held_repeat_is_not_in_the_hub_and_a_long_text_is_cut_there_only() {
    let (r, key, a, _) = hub("1324-held");
    let b = other_project(&r);
    let kinds: Vec<_> = (0..4).map(|_| send(&r, a, b, "again?").unwrap()).collect();
    let held = kinds.iter().filter(|k| **k == "held").count();
    assert!(held > 0, "{kinds:?}");
    assert_eq!(posts(&r, &key).len(), 4 - held);
    let long = "x".repeat(3000);
    send(&r, a, b, &long).unwrap();
    let last = posts(&r, &key).pop().unwrap();
    assert!(last.1.chars().count() == 2001 && last.1.ends_with('…'));
    assert!(last.2.open.is_some());
    assert!(told(&r, b).contains(&long), "the other session gets all of it");
}

#[test]
fn a_project_is_addressed_by_name_and_every_project_is_a_member() {
    let (mut r, key, _, _) = hub("1324-name");
    let b = other_project(&r);
    let prepare = |name: &str| {
        let args = json!({"session_id": name, "message": "hi"});
        r.host(move |h| h.mcp_prepare("send_message", &args, None, None)).target
    };
    assert_eq!(prepare("@PROJ-B"), Some(Ok(b)));
    let why = prepare("@nobody").and_then(Result::err).unwrap();
    assert!(why.contains("@proj-a") && why.contains("@proj-b"), "{why}");
    // Who was refused before stays refused.
    assert!(tool_allowed("bot", "send_message", None, None).is_err());

    let Ok(Reply::Group(g)) = r.ask(Command::GetGroup { session_id: s(&key) }) else { panic!("no members") };
    let names: Vec<_> = g.members.iter().skip(2).map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["proj-a", "proj-b"]);
}
