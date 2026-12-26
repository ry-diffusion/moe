//! Card MOE-1224: the group chat, a conversation that starts by calling a bot, and an app from an idea, through a real client of the hub.
//! The agent is a fake that never answers, and every folder is the test's own.

use moe_core::Item;
use moe_host::host::AgentCommand;
use moe_host::settings::data_dir;
use moe_proto::{Command, ErrorCode, Group, ProjectCreated, ProjectPlan, ProjectSetup, Reason, Reply, SessionStarted};

use crate::stage2_1124::{Rig, rig, s};

/// The rig with an agent that takes every prompt and says nothing; its second chat is a group chat.
fn group(name: &str) -> (Rig, String) {
    let r = rig(name, false);
    let key = format!("{name}-2");
    let mine = key.clone();
    r.host(move |h| {
        h.agent_command = Some(AgentCommand { bin: "/bin/cat".into(), args: vec![] });
        let chat = h.sessions.iter_mut().find(|s| s.key == mine).unwrap();
        chat.cwd = data_dir().join("chats");
        chat.t.items.push(Item::BotReply { bot: "fujoshi".into(), name: "Fujoshi".into(), avatar: None, text: "Which\none?".into(), tools: 0, at: 2, post: None });
    });
    (r, key)
}

fn members(r: &mut Rig, key: &str) -> Group {
    match r.ask(Command::GetGroup { session_id: s(key) }) {
        Ok(Reply::Group(g)) => g,
        other => panic!("{other:?}"),
    }
}

fn users(r: &Rig, key: &str) -> Vec<String> {
    let key = s(key);
    r.host(move |h| h.sessions.iter().find(|s| s.key == key).unwrap().t.items.iter().filter_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).collect())
}

#[test]
fn the_members_of_a_group_are_listed_with_who_is_at_work() {
    let (mut r, key) = group("1224-group");
    let g = members(&mut r, &key).members;
    assert_eq!(g.iter().map(|m| (m.id.as_str(), m.working)).collect::<Vec<_>>(), [("you", false), ("fujoshi", false)]);
    let project = r.path("proj-a");
    let (chat, folder) = (key.clone(), project.clone());
    let orchestrator = r.host(move |h| {
        let sid = h.sessions.iter().find(|s| s.key == chat).unwrap().id;
        let id = h.start_coordinator(std::path::Path::new(&folder), None).unwrap();
        let o = h.session_mut(id).unwrap();
        o.handling_chats = vec![sid];
        o.key.clone()
    });
    let g = members(&mut r, &key).members;
    let m = g.last().unwrap();
    assert_eq!((m.id.as_str(), m.name.as_str(), m.working, m.session_id.as_deref()), (format!("project:{project}").as_str(), "proj-a", true, Some(orchestrator.as_str())));
    r.refused(Command::GetGroup { session_id: s("1224-group-1") }, ErrorCode::Conflict, Reason::NotAGroup);
    r.refused(Command::GetGroup { session_id: s("nobody") }, ErrorCode::NotFound, Reason::SessionNotFound);
}

#[test]
fn a_reply_quotes_the_message_it_answers() {
    let (mut r, key) = group("1224-reply");
    let reply = |key: &str, index, message: &str| Command::ReplyInGroup { session_id: s(key), index, message: s(message) };
    r.ok(reply(&key, 2, "the first"));
    assert_eq!(users(&r, &key).last().unwrap(), "> ↪ Fujoshi: Which one?\nthe first");
    r.refused(reply(&key, 1, "x"), ErrorCode::NotFound, Reason::MessageNotFound);
    r.refused(reply(&key, 99, "x"), ErrorCode::NotFound, Reason::MessageNotFound);
    r.refused(reply(&key, 2, "  "), ErrorCode::BadRequest, Reason::EmptyMessage);
    r.refused(reply("1224-reply-1", 0, "x"), ErrorCode::Conflict, Reason::NotAGroup);
}

#[test]
fn a_new_conversation_starts_by_calling_someone() {
    let (mut r, _) = group("1224-start");
    let project = r.path("proj-a");
    let start = |project: Option<&str>, message: &str| Command::StartChat { project: project.map(s), message: s(message) };
    for (project, message) in [(Some(project.as_str()), "@Moe what is on the board?"), (None, "good morning")] {
        let Ok(Reply::SessionStarted(SessionStarted { session_id, .. })) = r.ask(start(project, message)) else { panic!("{message}") };
        assert_eq!(users(&r, &session_id), [message]);
        let cwd = r.host(move |h| h.sessions.iter().find(|s| s.key == session_id).unwrap().cwd.clone());
        assert_eq!(cwd, project.map_or_else(|| data_dir().join("chats"), Into::into));
    }
    let count = |r: &Rig| r.host(|h| h.sessions.len());
    let before = count(&r);
    r.refused(start(Some(&project), "what is on the board?"), ErrorCode::BadRequest, Reason::BotNotFound);
    r.refused(start(Some(&project), "@Nobody hi"), ErrorCode::BadRequest, Reason::BotNotFound);
    r.refused(start(Some("/nowhere"), "@Moe hi"), ErrorCode::NotFound, Reason::ProjectNotFound);
    r.refused(start(None, " "), ErrorCode::BadRequest, Reason::EmptyMessage);
    assert_eq!(count(&r), before, "a refusal starts nothing");
}

#[test]
fn an_idea_is_planned_and_made_only_after_the_yes() {
    let (mut r, _) = group("1224-idea");
    let (idea, parent) = (s("um jogo no Roblox sobre gatos"), r.path("new"));
    let Ok(Reply::ProjectPlan(ProjectPlan { kind, name, parent: at, steps, cards })) = r.ask(Command::PlanProject { idea: idea.clone(), parent: Some(parent.clone()) }) else { panic!("the plan") };
    assert_eq!((kind.as_str(), name.as_str(), at.as_str(), cards.len()), ("roblox", "gatos", parent.as_str(), 3));
    assert!(steps.len() >= 4 && !steps.iter().any(|s| s.starts_with("plan-")), "{steps:?}");
    assert!(!std::path::Path::new(&parent).exists(), "nothing was written");
    r.refused(Command::PlanProject { idea: s(" "), parent: None }, ErrorCode::BadRequest, Reason::EmptyIdea);
    r.refused(Command::PlanProject { idea: idea.clone(), parent: Some(s("new")) }, ErrorCode::BadRequest, Reason::FolderMissing);

    let create = |idea: &str, parent: &str, name: &str| Command::CreateProject { idea: s(idea), parent: s(parent), name: s(name) };
    for bad in ["", "../out", "a/b", "-x", "Gatos"] {
        r.refused(create(&idea, &parent, bad), ErrorCode::BadRequest, Reason::NameInvalid);
    }
    r.refused(create(" ", &parent, "gatos"), ErrorCode::BadRequest, Reason::EmptyIdea);
    let Ok(Reply::ProjectCreated(ProjectCreated { project, cards, session_id })) = r.ask(create(&idea, &parent, "gatos")) else { panic!("the project") };
    let dir = std::path::PathBuf::from(&project);
    assert!(dir.join("default.project.json").is_file() && dir.join(".git").is_dir());
    let key = moe_host::orchestra::project_key(&dir);
    let titles: Vec<String> = moe_host::store::with("test", move |db| db.cards(Some(&key))).unwrap().into_iter().map(|c| c.title).collect();
    assert!(cards.len() == 3 && cards.iter().all(|c| titles.contains(c)), "{cards:?} {titles:?}");
    let (listed, role) = r.host(move |h| (h.projects.contains(&dir), h.sessions.iter().find(|s| s.key == session_id).map(|s| s.role.clone())));
    assert!(listed && role.as_deref() == Some("coordinator"));
    r.refused(create(&idea, &parent, "gatos"), ErrorCode::Conflict, Reason::FolderExists);

    let Ok(Reply::ProjectSetup(ProjectSetup { steps })) = r.ask(Command::GetProjectSetup { project }) else { panic!("the setup") };
    assert_eq!(steps.iter().map(|s| s.step.as_str()).collect::<Vec<_>>(), ["studio", "rojo", "plugin", "serve", "connect"]);
    assert!(steps[0].page.is_some() && steps[3].command.as_deref() == Some("rojo serve") && steps[4].state == "ask", "{steps:?}");
    let plain = r.path("proj-a");
    assert_eq!(r.ask(Command::GetProjectSetup { project: plain }), Ok(Reply::ProjectSetup(ProjectSetup::default())));
    r.refused(Command::GetProjectSetup { project: s("/nowhere") }, ErrorCode::NotFound, Reason::ProjectNotFound);
}
