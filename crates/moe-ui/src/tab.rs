//! The two tabs of the window (card #647): **Chat** (group chats with the Fujoshi and the projects mentioned) and **Code** (the
//! Moe of before: projects, conversations per project, orchestrator and board). Pure state, no gpui: the choice is a small
//! setting (`main_tab`), written when the tab changes and read at launch.

use std::path::{Path, PathBuf};

/// The setting that remembers the tab across restarts.
pub const KEY: &str = "main_tab";

/// Environment switch that goes back to today's single screen. It leaves in a later card, once the user approves the tabs.
pub const ROLLBACK_ENV: &str = "MOE_CHAT_TAB";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MainTab {
    Chat,
    #[default]
    Code,
}

impl MainTab {
    pub const ALL: [Self; 2] = [Self::Chat, Self::Code];

    pub fn encode(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Code => "code",
        }
    }

    /// The inverse of [`MainTab::encode`]; `None` for anything else.
    pub fn decode(text: &str) -> Option<Self> {
        match text.trim() {
            "chat" => Some(Self::Chat),
            "code" => Some(Self::Code),
            _ => None,
        }
    }
}

/// The tabs are on unless the rollback variable says `0` (or `off`/`false`).
pub fn tabs_enabled(env: Option<&str>) -> bool {
    !matches!(env.map(str::trim), Some("0" | "off" | "false"))
}

/// The tab at launch: the saved one when the tabs are on, else always Code (today's screen).
pub fn initial(saved: Option<&str>, enabled: bool) -> MainTab {
    if !enabled {
        return MainTab::Code;
    }
    saved.and_then(MainTab::decode).unwrap_or_default()
}

/// A group chat lives in the chats home: a session whose folder is that directory belongs to the Chat tab, any other to Code.
pub fn tab_of_cwd(cwd: &Path, chats_home: &Path) -> MainTab {
    if cwd == chats_home { MainTab::Chat } else { MainTab::Code }
}

/// What the Chat-tab filter needs to know of a session: its folder and the session that started it.
#[derive(Clone, Copy, Debug)]
pub struct Node<'a> {
    pub cwd: &'a Path,
    pub parent: Option<u64>,
}

/// Whether a session belongs to the Chat tab and so stays out of Code's lists (sidebar, "N working" count, search; card #670). The one rule:
/// a session whose folder is the chats home or inside it, or whose root (following `parent`) is a chat of the chats home, so the project
/// sessions a group chat started and the bots helping it go with their chat even though their folder is a real project.
pub fn hidden_from_code<'a>(id: u64, chats_home: &Path, node: impl Fn(u64) -> Option<Node<'a>>) -> bool {
    let mut at = id;
    // The bound is a guard against a parent cycle, no real chain is this long.
    for _ in 0..64 {
        let Some(n) = node(at) else { return false };
        if n.cwd.starts_with(chats_home) {
            return true;
        }
        match n.parent {
            Some(p) => at = p,
            None => return false,
        }
    }
    false
}

/// Where group chats run: one folder under the app's data directory (no project, nothing to commit).
pub fn chats_home(data_dir: &Path) -> PathBuf {
    data_dir.join("chats")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_round_trips_and_garbage_is_nothing() {
        for t in MainTab::ALL {
            assert_eq!(MainTab::decode(t.encode()), Some(t));
        }
        assert_eq!(MainTab::decode(""), None);
        assert_eq!(MainTab::decode("board"), None);
    }

    #[test]
    fn the_rollback_variable_turns_the_tabs_off() {
        assert!(tabs_enabled(None));
        assert!(tabs_enabled(Some("1")));
        assert!(!tabs_enabled(Some("0")));
        assert_eq!(initial(Some("chat"), true), MainTab::Chat);
        assert_eq!(initial(Some("chat"), false), MainTab::Code, "rolled back: today's screen");
        assert_eq!(initial(None, true), MainTab::Code);
        assert_eq!(initial(Some("zzz"), true), MainTab::Code);
    }

    #[test]
    fn a_session_of_a_chat_is_hidden_from_code_wherever_its_folder_is() {
        let home = chats_home(Path::new("/d"));
        let all = [(1, home.clone(), None), (2, PathBuf::from("/p/a"), Some(1)), (3, PathBuf::from("/p/a"), Some(2)), (4, PathBuf::from("/p/a"), None), (5, home.join("x"), None)];
        let hidden = |id| hidden_from_code(id, &home, |i| all.iter().find(|a| a.0 == i).map(|a| Node { cwd: &a.1, parent: a.2 }));
        assert!([1, 2, 3, 5].into_iter().all(hidden), "the chat, its project session, a helper of that, a folder inside the home");
        assert!(!hidden(4) && !hidden(99), "a project's own session and an unknown one stay");
    }

    #[test]
    fn a_folder_names_its_tab() {
        let home = chats_home(Path::new("/d"));
        assert_eq!(tab_of_cwd(&home, &home), MainTab::Chat);
        assert_eq!(tab_of_cwd(Path::new("/p/a"), &home), MainTab::Code);
    }
}
