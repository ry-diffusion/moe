//! The Chat | Code tabs (card #647). The tab is state of the window, saved as the `main_tab` setting when it changes and read at
//! launch. A chat belongs to the Chat tab when its folder is the chats home; everything else (a project's sessions, its board) is
//! Code. `MOE_CHAT_TAB=0` turns the tabs off: the window is the single screen it was before, always on Code.

use gpui::Context;
use moe_ui::nav::Screen;
use moe_ui::tab::{self, MainTab};

use super::*;

/// Whether the tabs are on (the rollback variable is read once per call: it is a launch-time switch, a call is a string compare).
pub(crate) fn enabled() -> bool {
    tab::tabs_enabled(std::env::var(tab::ROLLBACK_ENV).ok().as_deref())
}

/// The folder group chats run in.
pub(crate) fn chats_home() -> PathBuf {
    tab::chats_home(&moe_host::settings::data_dir())
}

impl Moe {
    /// The tab on screen; Code when the tabs are off.
    pub fn tab(&self) -> MainTab {
        if enabled() { self.tab } else { MainTab::Code }
    }

    /// The folder a chat started from the empty screen runs in: the chats home on the Chat tab, the picked folder on Code.
    pub(crate) fn new_chat_cwd(&self) -> PathBuf {
        if self.tab() == MainTab::Chat {
            let home = chats_home();
            if let Err(e) = std::fs::create_dir_all(&home) {
                tracing::warn!(error = %e, dir = %home.display(), "cannot create the chats folder");
            }
            home
        } else {
            self.cwd.clone()
        }
    }

    /// Whether a session is a chat of the Chat tab.
    pub(crate) fn is_group_chat(&self, id: u64) -> bool {
        self.sessions().get(id).is_some_and(|s| tab::tab_of_cwd(s.cwd(), &chats_home()) == MainTab::Chat && s.role() == "chat" && s.parent().is_none())
    }

    /// Whether a session is Chat-tab material that Code must not list: the single filter behind the Code sidebar, its "N working" count and
    /// its search (card #670). Always false with the tabs off, where the one screen shows everything.
    pub(crate) fn hidden_from_code(&self, id: u64) -> bool {
        enabled() && tab::hidden_from_code(id, &chats_home(), |i| self.sessions().get(i).map(|s| tab::Node { cwd: s.cwd(), parent: s.parent() }))
    }

    /// The "N working" of the Code sidebar: unarchived, not a side chat, and not Chat-tab material.
    pub(crate) fn code_running_count(&self) -> usize {
        self.sessions().all().filter(|s| s.working() && !s.archived() && !moe_core::is_side(s.role()) && !self.hidden_from_code(s.id())).count()
    }

    /// The projects Code lists: the mirror's, without the chats folder (a data folder, not a project).
    pub(crate) fn code_projects(&self) -> Vec<PathBuf> {
        let home = chats_home();
        self.projects().iter().filter(|p| !(enabled() && p.starts_with(&home))).cloned().collect()
    }

    /// The tab a screen belongs to; the empty chat belongs to whichever tab is open.
    fn tab_of(&self, screen: &Screen) -> MainTab {
        match screen {
            Screen::Session(key) => self.sessions().by_key(key).map_or(self.tab, |s| tab::tab_of_cwd(s.cwd(), &chats_home())),
            Screen::Board(_) | Screen::Create => MainTab::Code,
            Screen::NewChat => self.tab,
        }
    }

    /// After the screen changed: the tab follows it, and the screen is remembered for its tab. Writes the setting only when the tab changed.
    pub(crate) fn sync_tab(&mut self) {
        if !enabled() {
            return;
        }
        let screen = self.current_screen();
        let now = self.tab_of(&screen);
        self.tab_screens.insert(now, screen);
        if now != self.tab {
            self.tab = now;
            moe_host::store::set_setting("main tab", tab::KEY, now.encode());
        }
    }

    /// The tab switcher: shows `to`'s last screen (the empty chat the first time).
    pub fn set_tab(&mut self, to: MainTab, cx: &mut Context<Self>) {
        if !enabled() || self.tab == to {
            return;
        }
        tracing::info!(tab = to.encode(), "tab switched");
        let here = self.current_screen();
        self.tab_screens.insert(self.tab, here);
        self.tab = to;
        moe_host::store::set_setting("main tab", tab::KEY, to.encode());
        let target = self.tab_screens.get(&to).filter(|s| self.screen_is_live(s) && self.tab_of(s) == to).cloned().unwrap_or(Screen::NewChat);
        self.navigate(target, cx);
        cx.notify();
    }
}
