//! Card #670: the Code tab shows nothing of the Chat tab. A group chat, the session it started in a real project's folder, a bot that helps
//! it, and the chats data folder (as a project) stay out of Code's sidebar and out of its "N working" count; the Chat tab keeps them.

use gpui::TestAppContext;
use moe_ui::tab::MainTab;

use super::{add_session, moe, sync_mirror};

const PROJECT: &str = "/tmp/Projeto 670";

fn link(m: &gpui::Entity<super::Moe>, vcx: &mut gpui::VisualTestContext, id: u64, parent: u64) {
    m.update(vcx, |m, _| m.with_host(move |h| h.session_mut(id).unwrap().parent = Some(parent)));
}

fn run(m: &gpui::Entity<super::Moe>, vcx: &mut gpui::VisualTestContext, id: u64) {
    m.update(vcx, |m, _| m.with_host(move |h| h.session_mut(id).unwrap().running = true));
}

#[gpui::test]
fn code_hides_the_chats_folder_the_chats_their_project_sessions_and_helpers(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let home = crate::app::tabs::chats_home();
    let home_s = home.display().to_string();
    let chat = add_session(&m, vcx, "t670-chat", "chat", &home_s);
    let kid = add_session(&m, vcx, "t670-kid", "chat", PROJECT);
    let helper = add_session(&m, vcx, "t670-helper", "bot", PROJECT);
    let own = add_session(&m, vcx, "t670-own", "chat", PROJECT);
    let own_helper = add_session(&m, vcx, "t670-own-helper", "bot", PROJECT);
    link(&m, vcx, kid, chat);
    link(&m, vcx, helper, kid);
    link(&m, vcx, own_helper, own);
    for id in [chat, kid, helper, own, own_helper] {
        run(&m, vcx, id);
    }
    m.update(vcx, |m, _| m.mirror.projects = vec![PROJECT.into(), home.clone()].into());
    sync_mirror(&m, vcx);
    m.update(vcx, |m, cx| m.set_tab(MainTab::Code, cx));

    let hidden: Vec<bool> = m.update(vcx, |m, _| [chat, kid, helper, own, own_helper].map(|id| m.hidden_from_code(id)).to_vec());
    assert_eq!(hidden, [true, true, true, false, false], "the chat, its project session and its helper go; a project's own session and helper stay");
    let projects = m.update(vcx, |m, _| m.code_projects());
    assert_eq!(projects, [std::path::PathBuf::from(PROJECT)], "no `chats` project");
    // "N working": the project's own session only (the helpers are side chats and never counted).
    assert_eq!(m.update(vcx, |m, _| m.code_running_count()), 1);

    // The Chat tab is untouched: its chat is still a chat.
    assert!(m.update(vcx, |m, _| m.is_group_chat(chat)));
}
