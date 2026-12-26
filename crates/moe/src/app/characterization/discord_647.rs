//! Card #647, step 3: the group chat looks like a channel. Messages of one author less than five minutes apart run together (no repeated
//! initial or name), another author or a gap starts a new run, a message has its hover bar, and a quote reads back as a reply. The rows are
//! measured by the selectors `gm-face-N` (the author's initial or icon), `gm-head-N` (name and hour), `gm-row-N` and `gm-bar-N`.

use gpui::TestAppContext;
use moe_core::Item;
use moe_ui::tab::MainTab;

use super::{add_session, moe, settle, sync_mirror_of};

type M = gpui::Entity<super::Moe>;
type Vcx = gpui::VisualTestContext;

fn user(text: &str, at: u64) -> Item {
    Item::User { text: text.into(), images: vec![], files: vec![], at, system: None }
}

fn reply(bot: &str, name: &str, text: &str, at: u64, tools: u32) -> Item {
    Item::BotReply { bot: bot.into(), name: name.into(), avatar: None, text: text.into(), at, tools, post: None }
}

fn open(m: &M, vcx: &mut Vcx, key: &str, items: Vec<Item>) -> u64 {
    let id = add_session(m, vcx, key, "chat", &crate::app::tabs::chats_home().display().to_string());
    m.update(vcx, |m, cx| {
        m.session_mut(id).expect("session").t.items.extend(items);
        m.sidebar_open = false;
        m.set_tab(MainTab::Chat, cx);
        m.select(id, cx);
    });
    sync_mirror_of(m, vcx, &[key]);
    settle(m, vcx);
    vcx.run_until_parked();
    id
}

#[gpui::test]
fn messages_of_one_author_run_together_and_a_gap_or_another_author_starts_a_run(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let t = 1_700_000_000;
    open(
        &m,
        vcx,
        "d647-runs",
        vec![
            user("first", t),
            user("second, a minute later", t + 60),
            user("third, ten minutes later", t + 660),
            reply("fujoshi", "Fujoshi", "hello", t + 700, 0),
            reply("fujoshi", "Fujoshi", "and more", t + 710, 0),
        ],
    );
    let has = |vcx: &mut Vcx, sel: String| vcx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some();
    assert!(has(vcx, "gm-face-0".into()) && has(vcx, "gm-head-0".into()), "the first message has its author's initial and name");
    assert!(!has(vcx, "gm-face-1".into()) && !has(vcx, "gm-head-1".into()), "the next one from the same author, a minute later, repeats neither");
    assert!(has(vcx, "gm-face-2".into()), "ten minutes later is a new run");
    assert!(has(vcx, "gm-face-3".into()), "another author starts a run");
    assert!(!has(vcx, "gm-face-4".into()), "and the second from the Fujoshi runs with the first");
    // Everything is on the left: the rows start at the left edge of the column and fill its width.
    let r0 = vcx.debug_bounds("gm-row-0").expect("row 0");
    let r3 = vcx.debug_bounds("gm-row-3").expect("row 3");
    assert_eq!(r0.left(), r3.left(), "yours and the Fujoshi's start at the same place");
    assert!(r0.size.width > gpui::px(500.), "the row uses the width of the window: {r0:?}");
    // The hover bar is there (drawn invisible until the pointer comes).
    assert!(has(vcx, "gm-bar-0".into()));
}

#[gpui::test]
fn a_project_reply_with_tools_folds_them_and_a_quote_reads_as_a_reply(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let path = "/tmp/Projeto A";
    let id = moe_host::participants::participant_id(std::path::Path::new(path));
    let quote = moe_ui::group_chat::with_quote(&moe_ui::group_chat::Quote { name: "Projeto A".into(), snippet: "I changed the build".into() }, "thanks!");
    open(&m, vcx, "d647-quote", vec![user("@Projeto A fix the build", 100), reply(&id, "Projeto A", "I changed the build", 120, 5), user(&quote, 130)]);
    assert!(vcx.debug_bounds("gm-face-1").is_some(), "the project has its mark");
    assert!(vcx.debug_bounds("face-icon").is_some(), "which is its icon");
    let (who, _) = m.update(vcx, |m, _| m.ui.who_of(m, &reply(&id, "Projeto A", "x", 1, 0)).expect("author"));
    assert_eq!(who.kind, moe_ui::group_chat::Kind::Project(path.into()));
    // The quote is split off the text, so the reply shows the thin line and then only what was written.
    let (q, rest) = moe_ui::group_chat::split_quote(&quote);
    assert_eq!((q.map(|q| q.name), rest), (Some("Projeto A".to_string()), "thanks!"));
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        let i = moe_i18n::I18n::new(lang);
        for k in ["group-placeholder", "group-new-chat", "group-copy", "group-reply", "group-open-code", "group-replying", "group-typing-many"] {
            assert_ne!(i.t(k), k, "{} has {k}", lang.code());
        }
        assert!(i.ta("group-tools", &[("n", 5u64.into())]).contains('5'));
        assert!(i.ta("group-typing-one", &[("name", "Projeto A".into())]).contains("Projeto A"));
    }
}

#[gpui::test]
fn the_composer_says_where_you_are_talking_and_typing_shows_who_is_in_a_turn(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = open(&m, vcx, "d647-typing", vec![user("hi", 100)]);
    m.update(vcx, |m, _| m.session_mut(id).expect("chat").title = "Planning".into());
    m.update(vcx, |m, _| assert!(m.group_placeholder().contains("Planning") || m.group_placeholder().contains("Conversar")));
    assert!(m.update(vcx, |m, _| m.ui.typing_in(m, id).is_empty()), "nobody is in a turn");
    // A project's orchestrator that is busy with its own work is not "typing" (card #669): only one answering this chat is.
    let coord = add_session(&m, vcx, "d647-typing-coord", "coordinator", "/tmp/Projeto A");
    m.update(vcx, |m, _| m.session_mut(coord).expect("coordinator").running = true);
    sync_mirror_of(&m, vcx, &["d647-typing", "d647-typing-coord"]);
    assert!(m.update(vcx, |m, _| m.ui.typing_in(m, id).is_empty()), "busy with something else");
    m.update(vcx, |m, _| m.session_mut(coord).expect("coordinator").handling_chats = vec![id]);
    sync_mirror_of(&m, vcx, &["d647-typing", "d647-typing-coord"]);
    assert_eq!(m.update(vcx, |m, _| m.ui.typing_in(m, id)), ["Projeto A"], "its turn is the answer to this chat");
}

/// Step 4: the members at the right (you, the Fujoshi, each project that joined, with a status dot), folded away by the inspector's toggle; and the
/// Chat tab's sidebar as channels, each with the small initials and icons of its participants.
#[gpui::test]
fn the_members_list_and_the_channel_sidebar(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = open(&m, vcx, "d647-members", vec![user("hi", 100)]);
    m.update(vcx, |m, _| m.sidebar_open = true);
    // The project is in the chat because its orchestrator is answering it (a reply of its own would also bring it in).
    let coord = add_session(&m, vcx, "d647-members-coord", "coordinator", "/tmp/Projeto A");
    m.update(vcx, |m, cx| {
        m.session_mut(coord).expect("orchestrator").handling_chats = vec![id];
        cx.notify();
    });
    sync_mirror_of(&m, vcx, &["d647-members", "d647-members-coord"]);
    settle(&m, vcx);
    vcx.run_until_parked();
    let names: Vec<String> = m.update(vcx, |m, _| m.ui.members_of(m, id).into_iter().map(|(w, _)| w.name).collect());
    assert_eq!(names.len(), 3, "you, the Fujoshi and the project: {names:?}");
    assert_eq!(names[1], "Fujoshi");
    assert_eq!(names[2], "Projeto A");
    assert!(vcx.debug_bounds("members").is_some(), "the members list is at the right");
    assert!(vcx.debug_bounds("face-F").is_some() && vcx.debug_bounds("face-icon").is_some(), "the Fujoshi is her initial, the project its icon");
    for n in 0..3 {
        let sel: &'static str = Box::leak(format!("member-dot-{n}").into_boxed_str());
        assert!(vcx.debug_bounds(sel).is_some(), "member {n} has its dot");
    }
    let (list, win) = (vcx.debug_bounds("members").unwrap(), vcx.debug_bounds("gm-row-0").expect("a message"));
    assert!(list.left() >= win.right() - gpui::px(1.), "the members sit beside the messages, not over them: {list:?} {win:?}");
    // The sidebar lists the chat as a channel.
    let ch: &'static str = Box::leak(format!("channel-{id}").into_boxed_str());
    assert!(vcx.debug_bounds(ch).is_some(), "the chat is a channel in the sidebar");
    // The inspector's toggle folds the list away.
    m.update(vcx, super::Moe::toggle_inspector);
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("members").is_none(), "folded");
    m.update(vcx, super::Moe::toggle_inspector);
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("members").is_some(), "and back");
}
