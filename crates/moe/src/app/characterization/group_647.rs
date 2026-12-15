//! Card #647, step 2: the group chat of the Chat tab. A message with no "@" goes to the Fujoshi; "@Projeto A ..." brings that project into the
//! same chat as a participant (a session in its folder, linked to the chat), the next one continues that session; an unknown name is a note
//! in the chat. The agent is a command that exits at once: these tests look at who was asked, not at what an agent says (the Host's
//! tests, `participants_647.rs`, run a fake agent end to end).

use gpui::TestAppContext;
use moe_core::Item;
use moe_ui::tab::MainTab;

use super::{moe, settle};

type M = gpui::Entity<super::Moe>;
type Vcx = gpui::VisualTestContext;

const PROJECT: &str = "/tmp/Projeto A";

fn group(m: &M, vcx: &mut Vcx) {
    m.update(vcx, |m, cx| {
        m.with_host(|h| h.agent_command = Some(moe_host::host::AgentCommand { bin: "/bin/sh".into(), args: vec!["-c".into(), "exit 0".into()] }));
        m.mirror.projects = vec![std::path::PathBuf::from(PROJECT)].into();
        m.set_tab(MainTab::Chat, cx);
    });
}

fn say(m: &M, vcx: &mut Vcx, text: &str) {
    let text = text.to_string();
    m.update_in(vcx, |m, window, cx| {
        m.composer.update(cx, |s, cx| s.set_value(text, window, cx));
        m.submit(window, cx);
    });
    settle(m, vcx);
}

/// (the chat's id, its user messages and errors, the helpers as (bot id, session), the folders of the orchestrators (coordinators))
type Seen = (u64, Vec<String>, Vec<String>, Vec<(String, u64)>, Vec<std::path::PathBuf>);

fn seen(m: &M, vcx: &mut Vcx) -> Seen {
    m.update(vcx, |m, _| {
        let chat = m.current_id().expect("a chat is open");
        m.with_host(move |h| {
            let items = h.session(chat).map_or_default(|s| s.t.items.to_vec());
            let users = items.iter().filter_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).collect();
            let errors = items.iter().filter_map(|i| if let Item::Error { text } = i { Some(text.clone()) } else { None }).collect();
            let helpers = h.bot_helpers.iter().filter(|b| b.main == chat).map(|b| (b.bot.clone(), b.sid)).collect();
            // Card #669: a project's participant is its orchestrator (a coordinator), not a session of the chat's own; nothing is a child of the chat.
            assert!(h.sessions.iter().all(|s| s.parent != Some(chat) || s.role != "chat"), "no project session is a child of the chat");
            let kids = h.sessions.iter().filter(|s| s.role == "coordinator").map(|s| s.cwd.clone()).collect();
            (chat, users, errors, helpers, kids)
        })
    })
}

#[gpui::test]
fn without_an_at_the_message_goes_to_the_fujoshi_in_a_chat_of_the_chats_home(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    group(&m, vcx);
    say(&m, vcx, "oi, tudo bem?");
    let (chat, users, _, helpers, kids) = seen(&m, vcx);
    assert_eq!(users, ["oi, tudo bem?"]);
    assert_eq!(helpers.iter().map(|h| h.0.as_str()).collect::<Vec<_>>(), ["fujoshi"], "the Fujoshi is the one asked");
    assert!(kids.is_empty(), "no project session");
    assert!(m.update(vcx, |m, _| m.is_group_chat(chat)), "the chat is a chat of the chats home");
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Chat);
}

#[gpui::test]
fn a_project_joins_the_same_chat_and_the_next_ask_continues_its_session(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    group(&m, vcx);
    say(&m, vcx, "@Projeto A faz isso");
    let (chat, users, _, helpers, kids) = seen(&m, vcx);
    assert_eq!(users, ["@Projeto A faz isso"], "the message is in this chat, no other chat was opened");
    assert_eq!(kids, [std::path::PathBuf::from(PROJECT)], "the project's orchestrator was made, in the project's folder");
    assert!(helpers.is_empty(), "and no Fujoshi over it: {helpers:?}");

    // The next message with the project goes to the same session.
    say(&m, vcx, "@Projeto A e agora?");
    let (chat2, users, _, helpers, kids) = seen(&m, vcx);
    assert_eq!(chat2, chat, "still the same chat");
    assert_eq!(users.len(), 2);
    assert_eq!(kids.len(), 1, "continued, not started again");
    assert!(helpers.is_empty(), "{helpers:?}");

    // A message with no "@" afterwards is the Fujoshi's again.
    say(&m, vcx, "e você, Fujoshi?");
    let (_, _, _, helpers, _) = seen(&m, vcx);
    assert!(helpers.iter().any(|h| h.0 == "fujoshi") && helpers.len() == 1, "{helpers:?}");
}

#[gpui::test]
fn an_unknown_project_is_a_note_in_the_chat_and_nobody_is_asked(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    group(&m, vcx);
    say(&m, vcx, "@Nobody faz isso");
    let (_, users, errors, helpers, kids) = seen(&m, vcx);
    assert_eq!(users, ["@Nobody faz isso"]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("Nobody") || errors[0].contains("Não há projeto"), "{errors:?}");
    assert!(helpers.is_empty() && kids.is_empty());
}

#[gpui::test]
fn the_popup_lists_the_projects_and_the_fujoshi_and_not_the_moe_bot(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    group(&m, vcx);
    let names = |m: &M, vcx: &mut Vcx, text: &str| m.update(vcx, |m, _| m.popup_of(text).map(|(_, q, _)| m.group_items(q).into_iter().map(|c| c.name).collect::<Vec<_>>()));
    assert_eq!(names(&m, vcx, "@"), Some(vec!["Projeto A".to_string(), "Fujoshi".to_string()]));
    assert_eq!(names(&m, vcx, "oi @projeto a"), Some(vec!["Projeto A".to_string()]), "a name with a space is searched whole");
    assert_eq!(names(&m, vcx, "@Moe"), None, "the Moe bot is gone from the chat");
    assert_eq!(names(&m, vcx, "@Projeto A faz"), None);
}
