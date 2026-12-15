//! Card #647, step 1: the Chat | Code tabs. A tab switch shows the screen that tab last had, the tab is saved and comes back at
//! launch, a chat of the chats home belongs to Chat and a project's session to Code, and the sidebar draws the switcher.

use gpui::TestAppContext;
use moe_ui::nav::Screen;
use moe_ui::tab::MainTab;

use super::{add_session, moe, restart};

type M = gpui::Entity<super::Moe>;
type Vcx = gpui::VisualTestContext;

fn home() -> String {
    crate::app::tabs::chats_home().display().to_string()
}

fn persist(m: &M, vcx: &mut Vcx, ids: &[u64]) {
    let ids = ids.to_vec();
    m.update(vcx, |m, _| ids.iter().for_each(|&id| m.save(id)));
    assert!(m.update(vcx, |m, _| m.barrier()));
    moe_host::store::flush();
}

#[gpui::test]
fn each_tab_comes_back_to_the_screen_it_had(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let chat = add_session(&m, vcx, "t647-chat", "chat", &home());
    let code = add_session(&m, vcx, "t647-code", "chat", "/tmp/Projeto A");
    m.update(vcx, |m, cx| m.select(code, cx));
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Code);
    m.update(vcx, |m, cx| m.set_tab(MainTab::Chat, cx));
    assert_eq!(m.update(vcx, |m, _| m.current_screen()), Screen::NewChat, "the first time Chat is the empty chat");
    m.update(vcx, |m, cx| m.select(chat, cx));
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Chat);
    m.update(vcx, |m, cx| m.set_tab(MainTab::Code, cx));
    assert_eq!(m.update(vcx, |m, _| m.current_screen()), Screen::Session("t647-code".into()), "Code is where it was left");
    m.update(vcx, |m, cx| m.set_tab(MainTab::Chat, cx));
    assert_eq!(m.update(vcx, |m, _| m.current_screen()), Screen::Session("t647-chat".into()), "and so is Chat");
}

#[gpui::test]
fn opening_a_screen_moves_the_tab_to_its_owner(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let chat = add_session(&m, vcx, "t647-own", "chat", &home());
    m.update(vcx, |m, cx| m.select(chat, cx));
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Chat);
    m.update(vcx, |m, cx| m.open_board("/tmp/Projeto A".into(), cx));
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Code, "a board is Code");
}

#[gpui::test]
fn the_tab_is_saved_and_reopens(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.set_tab(MainTab::Chat, cx));
    assert_eq!(moe_host::store::setting(moe_ui::tab::KEY).as_deref(), Some("chat"));
    let (m2, vcx2) = restart(cx);
    assert_eq!(m2.update(vcx2, |m, _| m.tab()), MainTab::Chat, "the empty chat of the Chat tab reopens");
    m2.update(vcx2, |m, cx| m.set_tab(MainTab::Code, cx));
    let (m3, vcx3) = restart(cx);
    assert_eq!(m3.update(vcx3, |m, _| m.tab()), MainTab::Code);
}

#[gpui::test]
fn a_chat_of_the_chat_tab_reopens_on_that_tab(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let chat = add_session(&m, vcx, "t647-again", "chat", &home());
    persist(&m, vcx, &[chat]);
    m.update(vcx, |m, cx| m.select(chat, cx));
    let (m2, vcx2) = restart(cx);
    assert_eq!(m2.update(vcx2, |m, _| m.current_screen()), Screen::Session("t647-again".into()));
    assert_eq!(m2.update(vcx2, |m, _| m.tab()), MainTab::Chat);
}

#[gpui::test]
fn the_chat_tab_starts_chats_in_the_chats_home(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.set_tab(MainTab::Chat, cx));
    assert_eq!(m.update(vcx, |m, _| m.new_chat_cwd()), crate::app::tabs::chats_home());
    m.update(vcx, |m, cx| m.set_tab(MainTab::Code, cx));
    assert_eq!(m.update(vcx, |m, _| m.new_chat_cwd()), m.update(vcx, |m, _| m.cwd.clone()));
}

#[gpui::test]
fn the_sidebar_draws_the_switcher_and_the_chat_list(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let chat = add_session(&m, vcx, "t647-list", "chat", &home());
    let _code = add_session(&m, vcx, "t647-other", "chat", "/tmp/Projeto A");
    m.update(vcx, |m, cx| {
        m.sidebar_open = true;
        m.set_tab(MainTab::Chat, cx);
    });
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("sb-tabs").is_some(), "switcher drawn");
    assert!(vcx.debug_bounds("sb-tab-chat").is_some() && vcx.debug_bounds("sb-tab-code").is_some());
    assert!(m.update(vcx, |m, _| m.is_group_chat(chat)));
    assert!(!m.update(vcx, |m, _| m.is_group_chat(_code)));
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        let i = moe_i18n::I18n::new(lang);
        for k in ["tab-chat", "tab-code", "chats", "chats-empty"] {
            assert_ne!(i.t(k), k, "{} has {k}", lang.code());
        }
    }
}

/// Card #668: the switcher lives in the title bar, right of back and forward, not in the sidebar; clicking a segment switches tab.
#[gpui::test]
fn the_switcher_is_in_the_title_bar_and_a_click_switches_tab(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| {
        m.sidebar_open = true;
        m.set_tab(MainTab::Code, cx);
    });
    vcx.run_until_parked();
    let bar = vcx.debug_bounds("tb-row").expect("title bar drawn");
    let (chat, code) = (vcx.debug_bounds("sb-tab-chat").expect("chat segment"), vcx.debug_bounds("sb-tab-code").expect("code segment"));
    for (name, b) in [("chat", chat), ("code", code)] {
        assert!(b.origin.y >= bar.origin.y && b.bottom() <= bar.bottom(), "{name} inside the title bar's strip: {b:?} vs {bar:?}");
    }
    assert!(chat.origin.x < code.origin.x, "Chat first, then Code");
    let top = vcx.debug_bounds("sb-top").expect("sidebar top drawn");
    assert!(top.origin.y >= bar.bottom() - gpui::px(1.), "the search starts under the title bar, with no tab row above it");
    vcx.simulate_click(chat.center(), gpui::Modifiers::none());
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Chat);
    vcx.run_until_parked();
    let code = vcx.debug_bounds("sb-tab-code").expect("code segment");
    vcx.simulate_click(code.center(), gpui::Modifiers::none());
    assert_eq!(m.update(vcx, |m, _| m.tab()), MainTab::Code);
}
